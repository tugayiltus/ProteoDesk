//! Updates from the management service (ADR-0025). The service decides when and which version, this module downloads
//! the files with proven requests, and a separate program next to the client checks their signatures. Nothing that
//! the service says gives trust: names and sizes from its lists only tell what to download.

use hbb_common::{
    anyhow::{anyhow, Context as _},
    bail,
    bytes::Bytes,
    ResultType,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    io::{ErrorKind, Write as _},
    path::{Path, PathBuf},
};

const INCOMING: &str = "incoming";
const METADATA: &str = "metadata";
const TARGETS: &str = "targets";
/// The version whose installation began. The next start reads from it what to report.
const STARTED: &str = "started.json";
const MAX_METADATA_BYTES: u64 = 4 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_PACKAGE_BYTES: u64 = 1024 * 1024 * 1024;
/// Each change of the keys adds one root of trust.
const MAX_ROOTS: u32 = 100;
const MAX_NAME: usize = 200;
const SHA256_DIGITS: usize = 64;

/// This client, as the service has to know it to choose a package.
#[derive(Serialize)]
struct Machine {
    version: &'static str,
    platform: &'static str,
    architecture: &'static str,
    kind: &'static str,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Offer {
    version: String,
    file: String,
}

#[derive(Serialize, Deserialize)]
struct Started {
    version: String,
    /// Written by the installer of Android when it cannot install the package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// The management service.
trait Service {
    type Body: Body;
    /// The answer to a proven request, `None` when the service does not know what it is about.
    async fn ask(&self, purpose: &str, body: &Value) -> ResultType<Option<Self::Body>>;
}

trait Body {
    async fn next(&mut self) -> ResultType<Option<Bytes>>;
}

/// One plain name, so that it can never lead out of its folder.
fn is_file_name(name: &str) -> bool {
    name.len() <= MAX_NAME
        && name.starts_with(|first: char| first.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

async fn read(mut body: impl Body, limit: u64) -> ResultType<Vec<u8>> {
    let mut content = Vec::new();
    while let Some(part) = body.next().await? {
        if (content.len() + part.len()) as u64 > limit {
            bail!("The answer of the management service is too long");
        }
        content.extend_from_slice(&part);
    }
    Ok(content)
}

/// The version that the service offers this client now.
async fn offered(service: &impl Service, machine: &Machine) -> ResultType<Option<Offer>> {
    let body = serde_json::to_value(machine)?;
    let Some(answer) = service.ask("update-check", &body).await? else {
        return Ok(None);
    };
    let answer: Value = serde_json::from_slice(&read(answer, MAX_METADATA_BYTES).await?)?;
    if answer["updates"] != "available" {
        return Ok(None);
    }
    let offer: Offer = serde_json::from_value(answer)?;
    if !is_file_name(&offer.version) || !is_file_name(&offer.file) {
        bail!("The management service offered an update with a wrong name");
    }
    Ok(Some(offer))
}

async fn report(service: &impl Service, version: &str, failure: Option<&str>) -> ResultType<()> {
    let body = match failure {
        Some(reason) => json!({ "version": version, "result": "failed", "reason": reason }),
        None => json!({ "version": version, "result": "installed" }),
    };
    // A service that does not know this offer any more does not need the result.
    service.ask("update-result", &body).await?;
    Ok(())
}

fn remove(folder: &Path) -> ResultType<()> {
    match fs::remove_dir_all(folder) {
        Err(err) if err.kind() != ErrorKind::NotFound => {
            Err(err).with_context(|| format!("Cannot remove {}", folder.display()))
        }
        _ => Ok(()),
    }
}

/// Reports how the last installation ended. Until the service has the report, the note stays.
async fn report_started(service: &impl Service, folder: &Path, installed: &str) -> ResultType<()> {
    let note = folder.join(STARTED);
    let started: Started = match fs::read(&note) {
        Ok(content) => serde_json::from_slice(&content)?,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    let failure = if started.version == installed {
        None
    } else if started.error.is_none() && cfg!(target_os = "android") {
        // The user has not agreed yet, or has said no.
        return Ok(());
    } else {
        Some(
            started
                .error
                .unwrap_or_else(|| format!("The installation ended with version {installed}")),
        )
    };
    report(service, &started.version, failure.as_deref()).await?;
    remove(&folder.join(INCOMING))?;
    Ok(fs::remove_file(note)?)
}

struct Download<'a, S> {
    service: &'a S,
    folder: PathBuf,
    version: &'a str,
}

impl<S: Service> Download<'_, S> {
    async fn ask(&self, part: &str, name: &str) -> ResultType<Option<S::Body>> {
        let wish = json!({ "version": self.version, "part": part, "name": name });
        self.service.ask("update-file", &wish).await
    }

    /// Downloads a file of the metadata and returns its content, `None` when the service does not have it.
    async fn metadata(&self, name: &str) -> ResultType<Option<Vec<u8>>> {
        let Some(answer) = self.ask(METADATA, name).await? else {
            return Ok(None);
        };
        let content = read(answer, MAX_METADATA_BYTES).await?;
        fs::write(self.folder.join(METADATA).join(name), &content)?;
        Ok(Some(content))
    }

    async fn list(&self, name: &str) -> ResultType<Value> {
        let content = self.metadata(name).await?;
        let content = content.ok_or_else(|| anyhow!("The service does not have {name}"))?;
        Ok(serde_json::from_slice(&content)?)
    }

    /// Downloads a file that the list names, and returns the name under which it is stored.
    async fn target(&self, list: &Value, name: &str, limit: u64) -> ResultType<String> {
        let entry = &list["signed"]["targets"][name];
        let hash = entry["hashes"]["sha256"].as_str().unwrap_or_default();
        let length = entry["length"].as_u64().unwrap_or(u64::MAX);
        if hash.len() != SHA256_DIGITS || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            bail!("The signed list does not have {name}");
        }
        if length > limit {
            bail!("{name} is too long");
        }
        let stored = format!("{hash}.{name}");
        let place = self.folder.join(TARGETS).join(&stored);
        // Complete from an earlier check, for example when a session kept back the installation.
        if fs::metadata(&place).is_ok_and(|file| file.len() == length) {
            return Ok(stored);
        }
        let mut answer = self
            .ask(TARGETS, &stored)
            .await?
            .ok_or_else(|| anyhow!("The service does not have {name}"))?;
        let mut file = fs::File::create(&place)?;
        let mut received = 0;
        while let Some(part) = answer.next().await? {
            received += part.len() as u64;
            if received > length {
                bail!("{name} is longer than the signed list says");
            }
            file.write_all(&part)?;
        }
        if received != length {
            bail!("The download of {name} is not complete");
        }
        Ok(stored)
    }
}

/// Downloads the metadata, the manifest and the package of the offer.
async fn download(service: &impl Service, folder: PathBuf, offer: &Offer) -> ResultType<()> {
    remove(&folder.join(METADATA))?;
    for part in [METADATA, TARGETS] {
        fs::create_dir_all(folder.join(part))?;
    }
    let download = Download {
        service,
        folder,
        version: &offer.version,
    };
    for number in 1..=MAX_ROOTS {
        if download
            .metadata(&format!("{number}.root.json"))
            .await?
            .is_none()
        {
            break;
        }
    }
    let mut list = download.list("timestamp.json").await?;
    for name in ["snapshot.json", "targets.json"] {
        let Some(number) = list["signed"]["meta"][name]["version"].as_u64() else {
            bail!("The signed metadata does not name {name}");
        };
        list = download.list(&format!("{number}.{name}")).await?;
    }
    let manifest = format!("release-{}.json", offer.version);
    let wanted = HashSet::from([
        download
            .target(&list, &manifest, MAX_MANIFEST_BYTES)
            .await?,
        download
            .target(&list, &offer.file, MAX_PACKAGE_BYTES)
            .await?,
    ]);
    // Packages of earlier offers.
    for file in fs::read_dir(download.folder.join(TARGETS))? {
        let file = file?;
        if !file
            .file_name()
            .to_str()
            .is_some_and(|name| wanted.contains(name))
        {
            fs::remove_file(file.path())?;
        }
    }
    Ok(())
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
pub(crate) use install::check_update;
#[cfg(target_os = "linux")]
pub(crate) use install::start;
#[cfg(target_os = "android")]
pub(crate) use install::start_with;

#[cfg(any(
    target_os = "windows",
    target_os = "linux",
    target_os = "macos",
    target_os = "android"
))]
mod install {
    use super::*;
    use crate::hbbs_http::device_requests;
    use hbb_common::{
        config::Config,
        log,
        tokio::{self, io::AsyncWriteExt as _, process::Command, time::timeout},
    };
    use std::{process::Stdio, time::Duration};

    /// Also for a package over a slow connection.
    const REQUEST_TIMEOUT: Duration = Duration::from_secs(60 * 60);
    const VERIFIER_TIMEOUT: Duration = Duration::from_secs(60 * 10);
    /// Installed next to the client, where only administrators can write.
    #[cfg(target_os = "windows")]
    const VERIFIER: &str = "proteodesk-update.exe";
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    const VERIFIER: &str = "proteodesk-update";
    /// Android installs, and lets an app start, only files that are named like a library.
    #[cfg(target_os = "android")]
    const VERIFIER: &str = "libproteodesk_update.so";
    /// The exit code of the verifier for an update that must not be installed.
    const REFUSED: i32 = 2;

    #[cfg(any(target_os = "linux", target_os = "android"))]
    const FIRST_CHECK: Duration = Duration::from_secs(30);
    /// Short, so that a check meets a maintenance window.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const CHECK_INTERVAL: Duration = Duration::from_secs(60 * 30);

    /// The folder of the programs that Android installed with the app.
    #[cfg(target_os = "android")]
    static PROGRAMS: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    /// How long a user who did not agree to an update is not asked again.
    #[cfg(target_os = "android")]
    const ASK_AGAIN: Duration = Duration::from_secs(60 * 60 * 24);

    /// Checks for updates until the program ends. Only for a client with a build profile: the package of the stock
    /// client is updated by its user.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub(crate) fn start() {
        if !crate::common::has_build_profile() {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("proteodesk-update".to_owned())
            .spawn(|| {
                std::thread::sleep(FIRST_CHECK);
                loop {
                    if let Err(err) = check_update() {
                        log::error!("Error checking for updates: {err:#}");
                    }
                    std::thread::sleep(CHECK_INTERVAL);
                }
            });
        if let Err(err) = spawned {
            log::error!("Failed to start the check for updates: {err}");
        }
    }

    /// The service of Android can start more than once in one process.
    #[cfg(target_os = "android")]
    pub(crate) fn start_with(programs: PathBuf) {
        if PROGRAMS.set(programs).is_ok() {
            start();
        }
    }

    fn verifier() -> ResultType<PathBuf> {
        #[cfg(target_os = "android")]
        let folder = PROGRAMS
            .get()
            .context("The folder of the programs is not known")?;
        #[cfg(target_os = "android")]
        return Ok(folder.join(VERIFIER));
        #[cfg(not(target_os = "android"))]
        return Ok(std::env::current_exe()?.with_file_name(VERIFIER));
    }

    /// Whether the user was asked for this version a short time ago.
    #[cfg(target_os = "android")]
    fn was_asked(folder: &Path, version: &str) -> ResultType<bool> {
        let note = folder.join(STARTED);
        if !note.exists() {
            return Ok(false);
        }
        let started: Started = serde_json::from_slice(&fs::read(&note)?)?;
        // A clock that was set back gives an error: ask again.
        let is_recent = fs::metadata(&note)?
            .modified()?
            .elapsed()
            .is_ok_and(|age| age < ASK_AGAIN);
        Ok(started.version == version && is_recent)
    }

    struct Server {
        address: String,
    }

    impl Service for Server {
        type Body = reqwest::Response;

        async fn ask(&self, purpose: &str, body: &Value) -> ResultType<Option<Self::Body>> {
            let answer =
                device_requests::request(&self.address, purpose, body, REQUEST_TIMEOUT).await?;
            if answer.status() == reqwest::StatusCode::NOT_FOUND {
                return Ok(None);
            }
            Ok(Some(answer.error_for_status()?))
        }
    }

    impl Body for reqwest::Response {
        async fn next(&mut self) -> ResultType<Option<Bytes>> {
            Ok(self.chunk().await?)
        }
    }

    #[derive(Deserialize)]
    struct Checked {
        file: PathBuf,
        #[cfg(target_os = "windows")]
        sha256: String,
    }

    struct Ready {
        version: String,
        package: Checked,
    }

    /// Checks the download with the program that has the root of trust. The error inside says why it was refused.
    async fn verify(
        folder: &Path,
        offer: &Offer,
        machine: &Machine,
    ) -> ResultType<Result<Checked, String>> {
        let request = json!({
            "incoming": folder.join(INCOMING),
            "state": folder,
            "version": offer.version,
            "installed": machine.version,
            "platform": machine.platform,
            "architecture": machine.architecture,
            "kind": machine.kind,
        });
        let program = verifier()?;
        let mut command = Command::new(&program);
        #[cfg(target_os = "windows")]
        command.creation_flags(winapi::um::winbase::CREATE_NO_WINDOW);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("Cannot start {}", program.display()))?;
        if let Some(mut input) = child.stdin.take() {
            input.write_all(request.to_string().as_bytes()).await?;
        }
        let output = timeout(VERIFIER_TIMEOUT, child.wait_with_output()).await??;
        if output.status.success() {
            return Ok(Ok(serde_json::from_slice(&output.stdout)?));
        }
        let reason = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        if output.status.code() == Some(REFUSED) {
            return Ok(Err(reason));
        }
        bail!("The update was not checked: {reason}");
    }

    #[tokio::main(flavor = "current_thread")]
    async fn prepare(folder: &Path, machine: &Machine) -> ResultType<Option<Ready>> {
        let address = crate::common::get_api_server(
            Config::get_option("api-server"),
            Config::get_option("custom-rendezvous-server"),
        );
        if address.is_empty() || crate::is_public(&address) {
            return Ok(None);
        }
        let service = Server { address };
        report_started(&service, folder, machine.version).await?;
        let Some(offer) = offered(&service, machine).await? else {
            return Ok(None);
        };
        #[cfg(target_os = "android")]
        if was_asked(folder, &offer.version)? {
            return Ok(None);
        }
        download(&service, folder.join(INCOMING), &offer).await?;
        let package = match verify(folder, &offer, machine).await? {
            Ok(package) => package,
            Err(reason) => {
                report(&service, &offer.version, Some(&reason)).await?;
                remove(&folder.join(INCOMING))?;
                bail!("Version {} was refused: {reason}", offer.version);
            }
        };
        // During a long download the maintenance window can end, or somebody can pause the release.
        if offered(&service, machine).await?.as_ref() != Some(&offer) {
            return Ok(None);
        }
        Ok(Some(Ready {
            version: offer.version,
            package,
        }))
    }

    /// The type of the package that installed this client, `None` when no package of the service fits.
    fn installed_kind() -> ResultType<Option<&'static str>> {
        #[cfg(target_os = "windows")]
        let kind = Some(if crate::platform::is_msi_installed()? {
            "msi"
        } else {
            "exe"
        });
        #[cfg(target_os = "linux")]
        let kind = crate::platform::linux::is_installed_from_deb()?.then_some("deb");
        #[cfg(target_os = "macos")]
        let kind = Some("dmg");
        #[cfg(target_os = "android")]
        let kind = Some("apk");
        Ok(kind)
    }

    /// On Linux and macOS the sessions belong to other processes than the service that updates.
    fn no_session_is_open() -> bool {
        #[cfg(target_os = "windows")]
        return crate::updater::has_no_active_conns();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        return crate::updater::has_no_active_conns_ipc();
        // Sessions to other devices do not count: the user of this device decides when to install.
        #[cfg(target_os = "android")]
        return crate::Connection::alive_conns().is_empty();
    }

    #[cfg(target_os = "windows")]
    fn install(kind: &str, version: &str, package: &Checked) -> ResultType<()> {
        crate::updater::update_new_version(kind == "msi", version, &package.file, &package.sha256);
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn install(_kind: &str, _version: &str, package: &Checked) -> ResultType<()> {
        crate::platform::linux::install_deb_as_root(&package.file)
    }

    #[cfg(target_os = "macos")]
    fn install(_kind: &str, version: &str, package: &Checked) -> ResultType<()> {
        crate::platform::update_from_dmg_as_root(&package.file.to_string_lossy(), version)
    }

    /// Android asks the user. The app writes into the note when the package cannot be installed.
    #[cfg(target_os = "android")]
    fn install(_kind: &str, _version: &str, package: &Checked) -> ResultType<()> {
        scrap::android::call_main_service_set_by_name(
            "install_update",
            Some(&package.file.to_string_lossy()),
            Some(&Config::path("updates").join(STARTED).to_string_lossy()),
        )
        .map_err(|err| anyhow!("Cannot start the installation: {err}"))
    }

    pub(crate) fn check_update() -> ResultType<()> {
        let Some(kind) = installed_kind()? else {
            log::info!("This installation is not from a package that the service can update");
            return Ok(());
        };
        // Of the service account, so that no user can change the accepted metadata or a checked package.
        let folder = Config::path("updates");
        fs::create_dir_all(&folder)?;
        let machine = Machine {
            version: crate::VERSION,
            platform: std::env::consts::OS,
            architecture: std::env::consts::ARCH,
            kind,
        };
        let Some(Ready { version, package }) = prepare(&folder, &machine)? else {
            return Ok(());
        };
        if !no_session_is_open() {
            log::info!("Version {version} waits until no session is open");
            return Ok(());
        }
        let started = serde_json::to_vec(&Started {
            version: version.clone(),
            error: None,
        })?;
        fs::write(folder.join(STARTED), started)?;
        log::info!("Installing version {version}");
        let result = install(kind, &version, &package);
        if result.is_err() && !no_session_is_open() {
            // A session began meanwhile. This is no failure of the version, so the next check tries again.
            fs::remove_file(folder.join(STARTED))?;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hbb_common::tokio;
    use std::{cell::RefCell, collections::HashMap};

    const MACHINE: Machine = Machine {
        version: "1.5.5",
        platform: "windows",
        architecture: "x86_64",
        kind: "msi",
    };
    const PACKAGE: &str = "ProteoDesk-1.5.6.msi";

    /// Answers with the file of this name, or with what is stored for the purpose.
    #[derive(Default)]
    struct Fake {
        answers: HashMap<String, Vec<u8>>,
        asked: RefCell<Vec<String>>,
        down: bool,
    }

    struct Parts(Vec<Bytes>);

    impl Body for Parts {
        async fn next(&mut self) -> ResultType<Option<Bytes>> {
            Ok(self.0.pop())
        }
    }

    impl Service for Fake {
        type Body = Parts;

        async fn ask(&self, purpose: &str, body: &Value) -> ResultType<Option<Parts>> {
            if self.down {
                bail!("no answer");
            }
            let key = body["name"].as_str().unwrap_or(purpose);
            self.asked.borrow_mut().push(match purpose {
                "update-file" => key.to_owned(),
                _ => body.to_string(),
            });
            let Some(answer) = self.answers.get(key) else {
                return Ok(None);
            };
            let mut parts: Vec<_> = answer.chunks(7).map(Bytes::copy_from_slice).collect();
            parts.reverse();
            Ok(Some(Parts(parts)))
        }
    }

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let folder = std::env::temp_dir()
                .join(format!("proteodesk-{}", hbb_common::rand::random::<u64>()));
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    fn offer() -> Offer {
        Offer {
            version: "1.5.6".to_owned(),
            file: PACKAGE.to_owned(),
        }
    }

    fn entry(hash: &str, length: usize) -> Value {
        json!({ "length": length, "hashes": { "sha256": hash } })
    }

    /// A service with one release, whose signed list has this entry for the package.
    fn service(package: Value) -> Fake {
        let mut fake = Fake::default();
        let mut add = |name: String, content: String| fake.answers.insert(name, content.into());
        add("1.root.json".to_owned(), "root 1".to_owned());
        add("2.root.json".to_owned(), "root 2".to_owned());
        for (name, next, version) in [
            ("timestamp.json", "snapshot.json", 7),
            ("7.snapshot.json", "targets.json", 9),
        ] {
            let list = json!({ "signed": { "meta": { next: { "version": version } } } });
            add(name.to_owned(), list.to_string());
        }
        let targets = json!({ "release-1.5.6.json": entry(&"a".repeat(64), 8), PACKAGE: package });
        let list = json!({ "signed": { "targets": targets } });
        add("9.targets.json".to_owned(), list.to_string());
        add(
            format!("{}.release-1.5.6.json", "a".repeat(64)),
            "manifest".to_owned(),
        );
        add(
            format!("{}.{PACKAGE}", "b".repeat(64)),
            "synthetic package".to_owned(),
        );
        fake
    }

    fn names(folder: &Path) -> Vec<String> {
        let files = fs::read_dir(folder).unwrap();
        let mut names: Vec<_> = files
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn all_files_of_an_offer_are_downloaded_once() {
        let folder = Folder::new();
        let service = service(entry(&"b".repeat(64), 17));
        let targets = folder.0.join(TARGETS);
        fs::create_dir_all(&targets).unwrap();
        fs::write(targets.join("from-an-earlier-offer.msi"), "old").unwrap();
        download(&service, folder.0.clone(), &offer())
            .await
            .unwrap();
        assert_eq!(
            names(&folder.0.join(METADATA)),
            [
                "1.root.json",
                "2.root.json",
                "7.snapshot.json",
                "9.targets.json",
                "timestamp.json"
            ]
        );
        let package = format!("{}.{PACKAGE}", "b".repeat(64));
        let manifest = format!("{}.release-1.5.6.json", "a".repeat(64));
        assert_eq!(names(&targets), [manifest, package.clone()]);
        assert_eq!(
            fs::read_to_string(targets.join(&package)).unwrap(),
            "synthetic package"
        );

        download(&service, folder.0.clone(), &offer())
            .await
            .unwrap();
        let count = |name: &str| service.asked.borrow().iter().filter(|x| *x == name).count();
        assert_eq!((count(&package), count("timestamp.json")), (1, 2));

        // An interrupted download is not complete.
        fs::write(targets.join(&package), "synthetic").unwrap();
        download(&service, folder.0.clone(), &offer())
            .await
            .unwrap();
        assert_eq!(count(&package), 2);
    }

    #[tokio::test]
    async fn a_package_that_does_not_fit_the_list_is_not_kept_for_the_check() {
        for (package, reason) in [
            (entry("../b", 17), "does not have"),
            (entry(&"/".repeat(64), 17), "does not have"),
            (json!({}), "does not have"),
            (entry(&"b".repeat(64), 16), "longer than the signed list"),
            (entry(&"b".repeat(64), 18), "not complete"),
            (entry(&"b".repeat(64), 1024 * 1024 * 1024 + 1), "too long"),
            (entry(&"c".repeat(64), 17), "service does not have"),
        ] {
            let folder = Folder::new();
            let result = download(&service(package), folder.0.clone(), &offer()).await;
            let error = result.unwrap_err().to_string();
            assert!(error.contains(reason), "{reason}: {error}");
        }
    }

    #[tokio::test]
    async fn a_file_that_the_service_does_not_have_ends_the_try() {
        let package = format!("{}.{PACKAGE}", "b".repeat(64));
        let manifest = format!("{}.release-1.5.6.json", "a".repeat(64));
        for missing in [
            "timestamp.json",
            "7.snapshot.json",
            "9.targets.json",
            manifest.as_str(),
            package.as_str(),
        ] {
            let folder = Folder::new();
            let mut service = service(entry(&"b".repeat(64), 17));
            service.answers.remove(missing);
            let result = download(&service, folder.0.clone(), &offer()).await;
            let error = result.unwrap_err().to_string();
            assert!(
                error.contains("service does not have"),
                "{missing}: {error}"
            );
            let asked = service.asked.borrow();
            let count = asked.iter().filter(|name| *name == missing).count();
            assert_eq!(count, 1, "{missing} is asked for once");
            assert_eq!(asked.last().map(String::as_str), Some(missing));
        }
    }

    #[tokio::test]
    async fn an_offer_with_a_path_as_a_name_is_refused() {
        let mut service = Fake::default();
        assert_eq!(offered(&service, &MACHINE).await.unwrap(), None);
        let mut answer = |version: &str, file: &str| {
            let answer = json!({ "updates": "available", "mode": "automatic", "version": version, "file": file });
            service
                .answers
                .insert("update-check".to_owned(), answer.to_string().into());
            hbb_common::futures::executor::block_on(offered(&service, &MACHINE))
        };
        assert_eq!(answer("1.5.6", PACKAGE).unwrap(), Some(offer()));
        for (version, file) in [
            ("1.5.6", "../x.msi"),
            ("1.5.6", "C:\\x.msi"),
            ("1.5.6", ".x"),
            ("1.5.6", ""),
            ("../1.5.6", PACKAGE),
        ] {
            assert!(answer(version, file).is_err(), "{version} {file}");
        }
        for updates in ["none", "disabled"] {
            service.answers.insert(
                "update-check".to_owned(),
                json!({ "updates": updates }).to_string().into(),
            );
            assert_eq!(offered(&service, &MACHINE).await.unwrap(), None);
        }
        let machine: Value = serde_json::from_str(&service.asked.borrow()[0]).unwrap();
        assert_eq!(
            machine,
            json!({ "version": "1.5.5", "platform": "windows", "architecture": "x86_64", "kind": "msi" })
        );
    }

    #[tokio::test]
    async fn the_next_start_reports_how_the_installation_ended() {
        let folder = Folder::new();
        let note = folder.0.join(STARTED);
        let mut service = Fake::default();
        report_started(&service, &folder.0, "1.5.6").await.unwrap();
        assert!(service.asked.borrow().is_empty());

        for (installed, expected) in [
            (
                "1.5.6",
                json!({ "version": "1.5.6", "result": "installed" }),
            ),
            (
                "1.5.5",
                json!({ "version": "1.5.6", "result": "failed", "reason": "The installation ended with version 1.5.5" }),
            ),
        ] {
            fs::write(&note, r#"{"version":"1.5.6"}"#).unwrap();
            fs::create_dir_all(folder.0.join(INCOMING)).unwrap();
            service.down = true;
            assert!(report_started(&service, &folder.0, installed)
                .await
                .is_err());
            assert!(note.exists(), "the report is not lost");
            service.down = false;
            report_started(&service, &folder.0, installed)
                .await
                .unwrap();
            let sent = service.asked.borrow_mut().pop().unwrap();
            assert_eq!(serde_json::from_str::<Value>(&sent).unwrap(), expected);
            assert!(!note.exists() && !folder.0.join(INCOMING).exists());
        }
    }
}
