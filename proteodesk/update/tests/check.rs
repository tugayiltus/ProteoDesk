//! Which updates the client takes. Every key is made during the test.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::Ed25519KeyPair;
use jiff::{SignedDuration, Timestamp};
use proteodesk_update::{Checked, Problem, Request, check};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tough::editor::RepositoryEditor;
use tough::editor::signed::{PathExists, SignedRole};
use tough::key_source::{KeySource, LocalKeySource};
use tough::schema::{KeyHolder, RoleKeys, RoleType, Root};

const VERSION: &str = "1.5.6";
const INSTALLED: &str = "1.5.5";
const PACKAGE: &str = "ProteoDesk-1.5.6.msi";
const CONTENT: &[u8] = b"synthetic package";
const DAY: SignedDuration = SignedDuration::from_hours(24);
const NOT_TRUSTED: &str = "The update is not complete, was changed or is not signed with a trusted key";
const WRONG_MANIFEST: &str = "The release manifest is not valid";

fn manifest() -> Value {
    json!({
        "format": 1,
        "product": "proteodesk",
        "version": VERSION,
        "channel": "stable",
        "updates_from": "1.5.0",
        "packages": [
            { "platform": "macos", "architecture": "x86_64", "kind": "msi", "file": "other.msi" },
            { "platform": "windows", "architecture": "aarch64", "kind": "msi", "file": "other.msi" },
            { "platform": "windows", "architecture": "x86_64", "kind": "exe", "file": "other.exe" },
            { "platform": "windows", "architecture": "x86_64", "kind": "msi", "file": PACKAGE },
        ],
        "from_a_later_format": true,
    })
}

fn number(number: u64) -> NonZeroU64 {
    NonZeroU64::new(number).unwrap()
}

/// The publisher with its keys, and a device that downloads from it.
struct Lab {
    folder: TempDir,
}

/// What happens to one downloaded file after it was signed.
type Change = fn(&Path);

/// The metadata has the same version in every role.
struct Update<'a> {
    key: &'a str,
    root: u64,
    version: u64,
    lasts: SignedDuration,
    manifest: Value,
}

impl Update<'_> {
    fn new(version: u64) -> Self {
        Self {
            key: "daily",
            root: 1,
            version,
            lasts: DAY,
            manifest: manifest(),
        }
    }
}

impl Lab {
    /// Knows the keys `root`, `daily` and `next`. The second root of trust takes `daily` away.
    async fn new() -> Self {
        let lab = Self {
            folder: TempDir::new().unwrap(),
        };
        for name in ["root", "daily", "next"] {
            let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
            std::fs::write(lab.path(name), key.as_ref()).unwrap();
        }
        lab.write_root(1, "daily").await;
        lab.write_root(2, "next").await;
        lab
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn key(&self, name: &str) -> Box<dyn KeySource> {
        Box::new(LocalKeySource { path: self.path(name) })
    }

    fn root(&self, version: u64) -> PathBuf {
        self.path(&format!("{version}.root.json"))
    }

    async fn write_root(&self, version: u64, daily: &str) {
        let (mut keys, mut roles) = (HashMap::new(), HashMap::new());
        for (name, uses) in [
            ("root", &[RoleType::Root][..]),
            (daily, &[RoleType::Targets, RoleType::Snapshot, RoleType::Timestamp]),
        ] {
            let key = self.key(name).as_sign().await.unwrap().tuf_key();
            let id = key.key_id().unwrap();
            for role in uses {
                let role_keys = RoleKeys {
                    keyids: vec![id.clone()],
                    threshold: number(1),
                    _extra: HashMap::new(),
                };
                roles.insert(*role, role_keys);
            }
            keys.insert(id, key);
        }
        let root = Root {
            spec_version: "1.0.0".to_owned(),
            consistent_snapshot: true,
            version: number(version),
            expires: Timestamp::now() + DAY,
            keys,
            roles,
            _extra: HashMap::new(),
        };
        let signed = SignedRole::new(root.clone(), &KeyHolder::Root(root), &[self.key("root")], &SystemRandom::new())
            .await
            .unwrap();
        std::fs::write(self.root(version), signed.buffer()).unwrap();
    }

    /// Puts a signed update where the client downloads to, in place of the last one.
    async fn publish(&self, update: Update<'_>) {
        let (files, incoming) = (self.path("files"), self.path("incoming"));
        for folder in [&files, &incoming] {
            if folder.exists() {
                std::fs::remove_dir_all(folder).unwrap();
            }
        }
        std::fs::create_dir_all(&files).unwrap();
        std::fs::write(files.join(PACKAGE), CONTENT).unwrap();
        std::fs::write(files.join(format!("release-{VERSION}.json")), update.manifest.to_string()).unwrap();
        let (version, expires) = (number(update.version), Timestamp::now() + update.lasts);
        let mut editor = RepositoryEditor::new(self.root(update.root)).await.unwrap();
        editor.targets_version(version).unwrap().targets_expires(expires).unwrap();
        editor.snapshot_version(version).snapshot_expires(expires);
        editor.timestamp_version(version).timestamp_expires(expires);
        for file in std::fs::read_dir(&files).unwrap() {
            editor.add_target_path(file.unwrap().path()).await.unwrap();
        }
        let signed = editor.sign(&[self.key(update.key)]).await.unwrap();
        let (metadata, targets) = (incoming.join("metadata"), incoming.join("targets"));
        signed.write(&metadata).await.unwrap();
        for version in 1..update.root {
            std::fs::copy(self.root(version), metadata.join(format!("{version}.root.json"))).unwrap();
        }
        std::fs::create_dir_all(&targets).unwrap();
        signed.copy_targets(&files, &targets, PathExists::Fail).await.unwrap();
    }

    fn request(&self) -> Request {
        Request {
            incoming: self.path("incoming"),
            state: self.path("state"),
            version: VERSION.to_owned(),
            installed: INSTALLED.to_owned(),
            platform: "windows".to_owned(),
            architecture: "x86_64".to_owned(),
            kind: "msi".to_owned(),
        }
    }

    async fn check(&self, request: &Request) -> Result<Checked, Problem> {
        check(&std::fs::read(self.root(1)).unwrap(), request).await
    }

    async fn is_refused(&self, request: &Request, reason: &str, case: &str) {
        match self.check(request).await {
            Err(Problem::Refused(given)) => assert_eq!(given, reason, "{case}"),
            other => panic!("{case}: {other:?}"),
        }
        assert!(!self.path("state/package").join(PACKAGE).exists(), "{case}");
    }

    async fn is_outdated(&self, reason: &str) {
        match self.check(&self.request()).await {
            Err(Problem::Outdated(given)) => assert_eq!(given, reason),
            other => panic!("{reason}: {other:?}"),
        }
        assert!(!self.path("state/package").join(PACKAGE).exists(), "{reason}");
    }

    /// The only downloaded file in this folder whose name ends like this.
    fn incoming(&self, folder: &str, end: &str) -> PathBuf {
        let files = std::fs::read_dir(self.path("incoming").join(folder)).unwrap();
        let files: Vec<_> = files
            .map(|file| file.unwrap().path())
            .filter(|path| path.to_str().unwrap().ends_with(end))
            .collect();
        let [file] = files.as_slice() else { panic!("{files:?}") };
        file.clone()
    }
}

#[tokio::test]
async fn a_signed_update_is_taken() {
    let lab = Lab::new().await;
    lab.publish(Update::new(1)).await;
    let checked = lab.check(&lab.request()).await.unwrap();
    assert_eq!(checked.file, lab.path("state/package").join(PACKAGE));
    assert_eq!(std::fs::read(&checked.file).unwrap(), CONTENT);
    let hash: String = Sha256::digest(CONTENT).iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!((checked.sha256, checked.length), (hash, CONTENT.len() as u64));
    // The same update can be checked again, for example after a session kept back the installation.
    lab.check(&lab.request()).await.unwrap();
}

#[tokio::test]
async fn a_changed_download_is_refused() {
    let lab = Lab::new().await;
    let cases: [(&str, &str, &str, Change); 5] = [
        ("changed package", "targets", PACKAGE, |file| {
            std::fs::write(file, b"synthetic pAckage").unwrap()
        }),
        ("longer package", "targets", PACKAGE, |file| {
            std::fs::write(file, b"synthetic package and more").unwrap()
        }),
        ("no package", "targets", PACKAGE, |file| std::fs::remove_file(file).unwrap()),
        ("changed list", "metadata", "targets.json", |file| {
            let text = std::fs::read_to_string(file).unwrap();
            std::fs::write(file, text.replace(PACKAGE, "ProteoDesk-6.6.6.msi")).unwrap();
        }),
        ("no timestamp", "metadata", "timestamp.json", |file| {
            std::fs::remove_file(file).unwrap()
        }),
    ];
    for (case, folder, end, change) in cases {
        lab.publish(Update::new(1)).await;
        change(&lab.incoming(folder, end));
        lab.is_refused(&lab.request(), NOT_TRUSTED, case).await;
    }
    let stranger = Lab::new().await;
    stranger.publish(Update::new(1)).await;
    let request = Request {
        incoming: stranger.path("incoming"),
        ..lab.request()
    };
    lab.is_refused(&request, NOT_TRUSTED, "keys of a stranger").await;
}

#[tokio::test]
async fn expired_and_older_metadata_is_refused() {
    let lab = Lab::new().await;
    lab.publish(Update {
        lasts: -DAY,
        ..Update::new(1)
    })
    .await;
    lab.is_outdated("The metadata of the update has expired").await;
    lab.publish(Update::new(5)).await;
    lab.check(&lab.request()).await.unwrap();
    lab.publish(Update::new(4)).await;
    const OLDER: &str = "The metadata of the update is older than the last accepted one";
    lab.is_outdated(OLDER).await;
    // A check that was interrupted after files were deleted does not count.
    for file in std::fs::read_dir(lab.path("state/trusted/.draft")).unwrap() {
        std::fs::remove_file(file.unwrap().path()).unwrap();
    }
    lab.is_outdated(OLDER).await;
}

#[tokio::test]
async fn a_key_that_was_taken_away_stays_refused() {
    let lab = Lab::new().await;
    lab.publish(Update {
        key: "next",
        root: 2,
        ..Update::new(1)
    })
    .await;
    lab.check(&lab.request()).await.unwrap();
    // Somebody with the old key leaves out the second root.
    lab.publish(Update::new(9)).await;
    lab.is_refused(&lab.request(), NOT_TRUSTED, "old key").await;

    // A check that was interrupted after a file was deleted does not count.
    std::fs::remove_file(lab.path("state/trusted/.draft/root.json")).unwrap();
    std::fs::create_dir_all(lab.path("state/trusted/.finished")).unwrap();
    lab.is_refused(&lab.request(), NOT_TRUSTED, "old key after an interruption").await;

    // Without the accepted root nothing is taken, instead of starting again with the one of the build.
    let trusted = lab.path("state/trusted");
    for folder in std::fs::read_dir(&trusted).unwrap() {
        let root = folder.unwrap().path().join("root.json");
        if root.exists() {
            std::fs::remove_file(root).unwrap();
        }
    }
    assert!(matches!(lab.check(&lab.request()).await, Err(Problem::Internal(_))));
}

#[tokio::test]
async fn the_release_must_fit_the_device() {
    const NOT_NEWER: &str = "The version is not newer than the installed one";
    const NO_PACKAGE: &str = "The release has no package for this device";
    let lab = Lab::new().await;
    lab.publish(Update::new(1)).await;
    let with = |change: fn(&mut Request)| {
        let mut request = lab.request();
        change(&mut request);
        request
    };
    for (reason, change) in [
        (NOT_NEWER, (|request| request.installed = "1.5.6".to_owned()) as fn(&mut Request)),
        (NOT_NEWER, |request| request.installed = "1.5.10".to_owned()),
        ("The installed version needs another update first", |request| {
            request.installed = "1.4.9".to_owned()
        }),
        ("The signed metadata does not contain this version", |request| {
            request.version = "1.5.7".to_owned()
        }),
        (NO_PACKAGE, |request| request.platform = "linux".to_owned()),
        (NO_PACKAGE, |request| request.architecture = "x86".to_owned()),
        (NO_PACKAGE, |request| request.kind = "deb".to_owned()),
        // Named in the manifest, but not signed as a file.
        ("The signed metadata does not contain this version", |request| {
            request.kind = "exe".to_owned()
        }),
    ] {
        let request = with(change);
        let case = format!("{} {} {} {}", request.installed, request.version, request.platform, request.kind);
        lab.is_refused(&request, reason, &case).await;
    }
    lab.check(&with(|request| request.installed = "1.5.0".to_owned())).await.unwrap();
    assert!(matches!(
        lab.check(&with(|request| request.installed = "unknown".to_owned())).await,
        Err(Problem::Internal(_))
    ));
}

#[tokio::test]
async fn a_signed_but_wrong_manifest_is_refused() {
    let lab = Lab::new().await;
    let package = |file: &str| json!([{ "platform": "windows", "architecture": "x86_64", "kind": "msi", "file": file }]);
    for (version, (field, value)) in (1..).zip([
        ("format", json!(2)),
        ("product", json!("other")),
        ("version", json!("1.5.7")),
        ("updates_from", json!("first")),
        ("packages", json!("none")),
        ("packages", package("../ProteoDesk-1.5.6.msi")),
        ("packages", package(".hidden.msi")),
        ("packages", package("ProteoDesk-1.5.6.exe")),
    ]) {
        let mut manifest = manifest();
        manifest[field] = value.clone();
        lab.publish(Update {
            manifest,
            ..Update::new(version)
        })
        .await;
        lab.is_refused(&lab.request(), WRONG_MANIFEST, &format!("{field} {value}")).await;
    }
}
