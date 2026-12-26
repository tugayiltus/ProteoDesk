//! Checks an update that the client downloaded (ADR-0011, ADR-0023, ADR-0025). The management service checked it
//! too, but its word gives no trust here: only the signed metadata does, together with the root of trust in this build.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};
use tokio::fs;
use tough::error::Error as Fault;
use tough::schema::{Root, Signed};
use tough::{FilesystemTransport, IntoVec, Prefix, Repository, RepositoryLoader, TargetName};
use url::Url;

/// The major version of the manifest format that this program reads.
const FORMAT: u32 = 1;
const PRODUCT: &str = "proteodesk";
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_FILE_NAME: usize = 200;
const VERSION_PARTS: std::ops::RangeInclusive<usize> = 2..=4;
const MAX_PART_DIGITS: usize = 6;

/// The last metadata that was accepted. The protection against old metadata depends on it. Each check makes a new
/// folder with the next number, and the highest number counts.
const TRUSTED: &str = "trusted";
/// What the library works on. It deletes files before it writes them again, so an interrupted check must not count.
const DRAFT: &str = ".draft";
const FINISHED: &str = ".finished";
/// The checked package.
const PACKAGE: &str = "package";

const NOT_WRITTEN: &str = "cannot write to the folder for updates";
const NOT_READ: &str = "cannot read the accepted metadata";
const EXPIRED: &str = "The metadata of the update has expired";
const OLDER: &str = "The metadata of the update is older than the last accepted one";
const NOT_TRUSTED: &str = "The update is not complete, was changed or is not signed with a trusted key";
const NOT_SIGNED: &str = "The signed metadata does not contain this version";
const WRONG_MANIFEST: &str = "The release manifest is not valid";
const NOT_NEWER: &str = "The version is not newer than the installed one";
const STEP_MISSING: &str = "The installed version needs another update first";
const NO_PACKAGE: &str = "The release has no package for this device";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The downloaded files, in the folders `metadata` and `targets`.
    pub incoming: PathBuf,
    /// Only the operating system and administrators may write here.
    pub state: PathBuf,
    pub version: String,
    pub installed: String,
    pub platform: String,
    pub architecture: String,
    pub kind: String,
}

#[derive(Debug, Serialize)]
pub struct Checked {
    pub file: PathBuf,
    pub sha256: String,
    pub length: u64,
}

#[derive(Debug)]
pub enum Problem {
    /// The update must not be installed.
    Refused(&'static str),
    /// The metadata is too old. The same update can be good with newer metadata.
    Outdated(&'static str),
    /// A fault on this computer.
    Internal(anyhow::Error),
}

impl From<anyhow::Error> for Problem {
    fn from(error: anyhow::Error) -> Self {
        Self::Internal(error)
    }
}

impl From<Fault> for Problem {
    fn from(fault: Fault) -> Self {
        match &fault {
            Fault::ExpiredMetadata { .. } => Self::Outdated(EXPIRED),
            Fault::OlderMetadata { .. } | Fault::OlderSnapshotInTimestamp { .. } | Fault::SnapshotRoleRollback { .. } => {
                Self::Outdated(OLDER)
            }
            Fault::DatastoreInit { .. }
            | Fault::DatastoreCreate { .. }
            | Fault::DatastoreOpen { .. }
            | Fault::DatastoreRemove { .. }
            | Fault::FileWrite { .. }
            | Fault::NamedTempFileCreate { .. }
            | Fault::NamedTempFilePersist { .. }
            | Fault::SystemTimeSteppedBackward { .. } => Self::Internal(fault.into()),
            _ => Self::Refused(NOT_TRUSTED),
        }
    }
}

#[derive(Deserialize)]
struct Package {
    platform: String,
    architecture: String,
    kind: String,
    file: String,
}

#[derive(Deserialize)]
struct Manifest {
    format: u32,
    product: String,
    version: String,
    updates_from: String,
    #[serde(default)]
    packages: Vec<Package>,
}

/// The numbers of a version like `1.5.4` or `1.5.4-2`, in the order in which they count.
fn numbers(version: &str) -> Option<Vec<u32>> {
    let parts: Vec<_> = version.split(['.', '-']).collect();
    let is_part = |part: &&str| (1..=MAX_PART_DIGITS).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit());
    if !VERSION_PARTS.contains(&parts.len()) || !parts.iter().all(is_part) {
        return None;
    }
    parts.iter().map(|part| part.parse().ok()).collect()
}

/// One plain name, so that it can never lead out of its folder.
fn is_file_name(name: &str) -> bool {
    name.len() <= MAX_FILE_NAME
        && name.starts_with(|first: char| first.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

impl Manifest {
    /// The file for this device, when the release may follow the installed version.
    fn package_for(&self, request: &Request) -> Result<&str, Problem> {
        if self.format != FORMAT || self.product != PRODUCT || self.version != request.version {
            return Err(Problem::Refused(WRONG_MANIFEST));
        }
        let version = numbers(&self.version).ok_or(Problem::Refused(WRONG_MANIFEST))?;
        let updates_from = numbers(&self.updates_from).ok_or(Problem::Refused(WRONG_MANIFEST))?;
        let installed = numbers(&request.installed).context("the installed version is not valid")?;
        if version <= installed {
            return Err(Problem::Refused(NOT_NEWER));
        }
        if installed < updates_from {
            return Err(Problem::Refused(STEP_MISSING));
        }
        let fits = |package: &&Package| {
            package.platform == request.platform && package.architecture == request.architecture && package.kind == request.kind
        };
        let package = self.packages.iter().find(fits).ok_or(Problem::Refused(NO_PACKAGE))?;
        if !is_file_name(&package.file) || !package.file.ends_with(&format!(".{}", package.kind)) {
            return Err(Problem::Refused(WRONG_MANIFEST));
        }
        Ok(&package.file)
    }
}

fn root_version(root: &[u8]) -> anyhow::Result<u64> {
    let root: Signed<Root> = serde_json::from_slice(root).context("the root of trust is not valid")?;
    Ok(root.signed.version.get())
}

async fn remove(folder: &Path) -> anyhow::Result<()> {
    match fs::remove_dir_all(folder).await {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error).context(NOT_WRITTEN),
        _ => Ok(()),
    }
}

/// Copies the files of one folder and waits until they are on the disk.
async fn copy_folder(from: &Path, to: &Path) -> anyhow::Result<()> {
    remove(to).await?;
    fs::create_dir(to).await.context(NOT_WRITTEN)?;
    let mut files = fs::read_dir(from).await.context(NOT_READ)?;
    while let Some(file) = files.next_entry().await.context(NOT_READ)? {
        let copy = to.join(file.file_name());
        fs::copy(file.path(), &copy).await.context(NOT_WRITTEN)?;
        // Windows flushes only a file that is open for writing.
        let copy = fs::OpenOptions::new().write(true).open(copy).await.context(NOT_WRITTEN)?;
        copy.sync_all().await.context(NOT_WRITTEN)?;
    }
    Ok(())
}

/// The number of the last accepted metadata, 0 before the first check.
async fn accepted(trusted: &Path) -> anyhow::Result<u64> {
    let mut last = 0;
    let mut folders = fs::read_dir(trusted).await.context(NOT_READ)?;
    while let Some(folder) = folders.next_entry().await.context(NOT_READ)? {
        last = last.max(folder.file_name().to_str().and_then(|name| name.parse().ok()).unwrap_or(0));
    }
    Ok(last)
}

/// The newest root of trust. The library keeps the last accepted one but does not read it again. Without it here,
/// an update that leaves out the change of a key could use the key that was taken away.
async fn newest_root(built_in: &[u8], trusted: &Path, accepted: u64) -> anyhow::Result<Vec<u8>> {
    if accepted == 0 {
        return Ok(built_in.to_vec());
    }
    let kept = fs::read(trusted.join(accepted.to_string()).join("root.json"))
        .await
        .context("cannot read the accepted root of trust")?;
    Ok(if root_version(built_in)? > root_version(&kept)? {
        built_in.to_vec()
    } else {
        kept
    })
}

/// The signed content of the download, after the checks of signatures, expiry and versions.
async fn open(root: &[u8], request: &Request) -> Result<Repository, Problem> {
    let trusted = request.state.join(TRUSTED);
    fs::create_dir_all(&trusted).await.context(NOT_WRITTEN)?;
    let accepted = accepted(&trusted).await?;
    let root = newest_root(root, &trusted, accepted).await?;
    let draft = trusted.join(DRAFT);
    if accepted == 0 {
        remove(&draft).await?;
        fs::create_dir(&draft).await.context(NOT_WRITTEN)?;
    } else {
        copy_folder(&trusted.join(accepted.to_string()), &draft).await?;
    }
    let url = |name: &str| {
        Url::from_directory_path(request.incoming.join(name)).map_err(|()| anyhow::anyhow!("the folder needs an absolute path"))
    };
    let loader = RepositoryLoader::new(&root, url("metadata")?, url("targets")?)
        .transport(FilesystemTransport)
        .datastore(&draft);
    let opened = loader.load().await.map_err(Problem::from);
    // Refused metadata can still bring a new root of trust. After a local fault the draft is not complete.
    if !matches!(opened, Err(Problem::Internal(_))) && fs::try_exists(draft.join("root.json")).await.context(NOT_READ)? {
        let finished = trusted.join(FINISHED);
        copy_folder(&draft, &finished).await?;
        fs::rename(finished, trusted.join((accepted + 1).to_string()))
            .await
            .context(NOT_WRITTEN)?;
        if accepted > 0 {
            remove(&trusted.join(accepted.to_string())).await?;
        }
    }
    opened
}

/// Checks the downloaded update against the root of trust and copies its package to the folder `package`.
pub async fn check(root: &[u8], request: &Request) -> Result<Checked, Problem> {
    let folder = request.state.join(PACKAGE);
    remove(&folder).await?;
    let update = open(root, request).await?;
    let targets = &update.targets().signed.targets;
    let name = TargetName::new(format!("release-{}.json", request.version))?;
    if targets.get(&name).ok_or(Problem::Refused(NOT_SIGNED))?.length > MAX_MANIFEST_BYTES {
        return Err(Problem::Refused(WRONG_MANIFEST));
    }
    let content = update
        .read_target(&name)
        .await?
        .ok_or(Problem::Refused(NOT_SIGNED))?
        .into_vec()
        .await?;
    let manifest: Manifest = serde_json::from_slice(&content).map_err(|_| Problem::Refused(WRONG_MANIFEST))?;
    let file = manifest.package_for(request)?;
    let name = TargetName::new(file)?;
    let signed = targets.get(&name).ok_or(Problem::Refused(NOT_SIGNED))?;
    fs::create_dir_all(&folder).await.context(NOT_WRITTEN)?;
    update.save_target(&name, &folder, Prefix::None).await?;
    Ok(Checked {
        file: folder.join(file),
        sha256: signed.hashes.sha256.iter().map(|byte| format!("{byte:02x}")).collect(),
        length: signed.length,
    })
}
