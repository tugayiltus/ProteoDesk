//! Signs updates for tests. Every key is made during the test.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::Ed25519KeyPair;
use jiff::{SignedDuration, Timestamp};
use tough::editor::RepositoryEditor;
use tough::editor::signed::{PathExists, SignedRole};
use tough::key_source::{KeySource, LocalKeySource};
use tough::schema::{KeyHolder, RoleKeys, RoleType, Root};

pub const DAY: SignedDuration = SignedDuration::from_hours(24);

/// The metadata has the same version in every role.
pub struct Signing<'a> {
    pub key: &'a str,
    pub root: u64,
    pub version: u64,
    pub lasts: SignedDuration,
}

impl Signing<'_> {
    pub fn new(version: u64) -> Self {
        Self {
            key: "daily",
            root: 1,
            version,
            lasts: DAY,
        }
    }
}

fn number(number: u64) -> NonZeroU64 {
    NonZeroU64::new(number).unwrap()
}

pub struct Publisher {
    folder: PathBuf,
}

impl Publisher {
    /// Knows the keys `root`, `daily` and `next`. The second root of trust takes `daily` away.
    pub async fn new(folder: &Path) -> Self {
        let publisher = Self::open(folder);
        for name in ["root", "daily", "next"] {
            let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
            std::fs::write(publisher.path(name), key.as_ref()).unwrap();
        }
        publisher.write_root(1, "daily").await;
        publisher.write_root(2, "next").await;
        publisher
    }

    /// The publisher whose keys are already in this folder.
    pub fn open(folder: &Path) -> Self {
        Self { folder: folder.to_owned() }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    fn key(&self, name: &str) -> Box<dyn KeySource> {
        Box::new(LocalKeySource { path: self.path(name) })
    }

    pub fn root(&self, version: u64) -> PathBuf {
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

    /// Signs the files of a folder and writes the folders `metadata` and `targets` to `incoming`.
    pub async fn sign(&self, signing: &Signing<'_>, files: &Path, incoming: &Path) {
        let (version, expires) = (number(signing.version), Timestamp::now() + signing.lasts);
        let mut editor = RepositoryEditor::new(self.root(signing.root)).await.unwrap();
        editor.targets_version(version).unwrap().targets_expires(expires).unwrap();
        editor.snapshot_version(version).snapshot_expires(expires);
        editor.timestamp_version(version).timestamp_expires(expires);
        for file in std::fs::read_dir(files).unwrap() {
            editor.add_target_path(file.unwrap().path()).await.unwrap();
        }
        let signed = editor.sign(&[self.key(signing.key)]).await.unwrap();
        let (metadata, targets) = (incoming.join("metadata"), incoming.join("targets"));
        signed.write(&metadata).await.unwrap();
        for version in 1..signing.root {
            std::fs::copy(self.root(version), metadata.join(format!("{version}.root.json"))).unwrap();
        }
        std::fs::create_dir_all(&targets).unwrap();
        signed.copy_targets(files, &targets, PathExists::Fail).await.unwrap();
    }
}
