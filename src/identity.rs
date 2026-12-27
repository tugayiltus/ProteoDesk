//! The name of this product. Everything that shows, stores or registers a name takes it from here,
//! or from `get_app_name()` when a profile can give the client an own name.
//!
//! hbb_common starts with the names of the original project. `init` replaces them. It has to run
//! before the first access to the settings, because they are loaded from a folder with that name.

use std::sync::Once;

use hbb_common::config;

pub const PRODUCT_NAME: &str = "ProteoDesk";
/// With the name it makes the names of the settings folder and of the services on macOS.
#[cfg(target_os = "macos")]
pub const ORGANIZATION: &str = "io.github.tugayiltus";
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub const APPLICATION_ID: &str = "io.github.tugayiltus.proteodesk";
pub const REPOSITORY_URL: &str = "https://github.com/tugayiltus/ProteoDesk";

/// The name of the original project. Its settings, services and registry keys belong to another program.
pub(crate) const ORIGINAL_NAME: &str = "RustDesk";

/// Safe to call more than once. A name that a profile has already set stays.
pub fn init() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let mut name = config::APP_NAME.write().unwrap();
        if *name == ORIGINAL_NAME {
            *name = PRODUCT_NAME.to_owned();
        }
        #[cfg(target_os = "macos")]
        {
            *config::ORG.write().unwrap() = ORGANIZATION.to_owned();
        }
    });
}

/// The first automatic ID. RustDesk makes its own ones from the network card and has at most 536870911, so two programs on
/// one computer would have the same ID.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const FIRST_AUTOMATIC_ID: u64 = 0x2000_0000;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const AFTER_AUTOMATIC_IDS: u64 = 1_000_000_000;

/// The same computer and name always give the same ID: the processes of this client start side by side.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn automatic_id(name: &str, address: &[u8]) -> String {
    use hbb_common::sha2::{Digest, Sha256};

    let hash = Sha256::new()
        .chain_update(name)
        .chain_update([0u8])
        .chain_update(address)
        .finalize();
    let number = hash[..8]
        .iter()
        .fold(0u64, |number, byte| number << 8 | u64::from(*byte));
    (FIRST_AUTOMATIC_ID + number % (AFTER_AUTOMATIC_IDS - FIRST_AUTOMATIC_ID)).to_string()
}

/// Gives a new installation its ID. An installation with a settings file keeps the ID that it has.
///
/// It has to run after the name is known and before the first access to the settings: hbb_common takes the ID that it
/// finds in the file, and otherwise makes the one of RustDesk.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn choose_id() {
    use hbb_common::{log, mac_address::get_mac_address};

    let file = config::Config::file();
    let is_new = matches!(file.try_exists(), Ok(false));
    let key = config::keys::OPTION_ALLOW_HOSTNAME_AS_ID;
    if !is_new || config::option2bool(key, &crate::get_builtin_option(key)) {
        return;
    }
    // Without an address hbb_common has no ID either, and tries again later.
    let Ok(Some(address)) = get_mac_address() else {
        log::warn!("No network card to make an ID from");
        return;
    };
    let id = automatic_id(&crate::get_app_name(), &address.bytes());
    if let Err(err) = config::store_path(file, std::collections::HashMap::from([("id", id)])) {
        log::error!("Failed to store the new ID: {err}");
    }
}

/// With such a name this client would use the folders, services and registry keys of RustDesk.
pub fn is_name_of_original(name: &str) -> bool {
    name.to_lowercase()
        .starts_with(&ORIGINAL_NAME.to_lowercase())
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests {
    use super::*;
    use hbb_common::config::{Config, LocalConfig};
    use std::path::{Path, PathBuf};

    const ENTRY: &str = "PROTEODESK_TEST_ENTRY";
    // A test filter without a match ends with zero and runs nothing.
    const FINISHED: i32 = 42;

    fn files(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files(&path, found);
            }
            found.push(path);
        }
    }

    /// Runs one entry point in a process of its own: the name and the settings are shared by all
    /// tests of a process. Returns the relative path of all files that it leaves in an empty home.
    fn run(test: &str, entry: &str) -> Vec<String> {
        let home = std::env::temp_dir().join(format!("identity-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&home).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &format!("identity::tests::{test}"),
                "--nocapture",
            ])
            .env(ENTRY, entry)
            .env("HOME", &home)
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_CACHE_HOME")
            .output()
            .unwrap();
        let mut found = Vec::new();
        files(&home, &mut found);
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(
            output.status.code(),
            Some(FINISHED),
            "{entry}: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        found
            .iter()
            .map(|path| path.strip_prefix(&home).unwrap().display().to_string())
            .collect()
    }

    /// The child: enters like the program does, then uses the settings.
    fn enter(entry: &str, name: &str) -> ! {
        match entry {
            "core_main" => assert!(crate::core_main::core_main().is_some()),
            "global_init" => assert!(crate::common::global_init()),
            "load_custom_client" => crate::common::load_custom_client(),
            "read_custom_client" => crate::common::read_custom_client("not a signed text"),
            "get_app_name" => drop(crate::get_app_name()),
            profile => {
                assert!(crate::common::load_build_profile(Some(profile)));
                assert!(crate::core_main::core_main().is_some());
            }
        }
        assert_eq!(*config::APP_NAME.read().unwrap(), name);
        assert_eq!(crate::get_app_name(), name);
        assert_eq!(crate::is_custom_client(), name != PRODUCT_NAME);
        assert_eq!(
            crate::get_uri_prefix(),
            format!("{}://", name.to_lowercase())
        );
        assert!(Config::ipc_path("").contains(name));
        assert!(!Config::get_id().is_empty());
        if entry == "core_main" || entry.starts_with('{') {
            let address = hbb_common::mac_address::get_mac_address().unwrap().unwrap();
            assert_eq!(Config::get_id(), automatic_id(name, &address.bytes()));
        }
        LocalConfig::set_option("identity-test".to_owned(), "x".to_owned());
        #[cfg(target_os = "macos")]
        assert_eq!(
            crate::common::get_full_name(),
            format!("{ORGANIZATION}.{name}")
        );
        std::process::exit(FINISHED);
    }

    fn check(files: &[String], entry: &str, name: &str) {
        let settings = format!("{name}.toml");
        assert!(
            files.iter().any(|file| file.ends_with(&settings)),
            "{entry}: no {settings} in {files:?}"
        );
        assert!(
            !files
                .iter()
                .any(|file| file.to_lowercase().contains("rustdesk")
                    || file.to_lowercase().contains("carriez")),
            "{entry}: {files:?}"
        );
    }

    #[test]
    fn every_entry_point_has_the_default_name_and_folder() {
        if let Ok(entry) = std::env::var(ENTRY) {
            enter(&entry, PRODUCT_NAME);
        }
        for entry in [
            "core_main",
            "global_init",
            "load_custom_client",
            "read_custom_client",
            "get_app_name",
        ] {
            let files = run("every_entry_point_has_the_default_name_and_folder", entry);
            check(&files, entry, PRODUCT_NAME);
        }
    }

    #[test]
    fn an_automatic_id_is_never_one_of_rustdesk() {
        let address = [0x02, 0x42, 0xac, 0x1f, 0xfd, 0x05];
        let id = automatic_id(PRODUCT_NAME, &address);
        assert_eq!(id, automatic_id(PRODUCT_NAME, &address));
        assert_ne!(id, automatic_id("AcmeDesk", &address));
        for last in 0..=u8::MAX {
            let id = automatic_id(PRODUCT_NAME, &[0x02, 0x42, 0xac, 0x1f, 0xfd, last]);
            assert_eq!(id.len(), 9, "{id}");
            // hbb_common keeps 29 bits of the address for the ID of RustDesk.
            assert!(id.parse::<u64>().unwrap() > 0x1FFF_FFFF, "{id}");
        }
    }

    #[test]
    fn an_existing_installation_keeps_its_id() {
        if std::env::var_os(ENTRY).is_some() {
            init();
            let file = Config::file();
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, "id = '123456789'").unwrap();
            assert!(crate::core_main::core_main().is_some());
            assert_eq!(Config::get_id(), "123456789");
            std::process::exit(FINISHED);
        }
        run("an_existing_installation_keeps_its_id", "core_main");
    }

    #[test]
    fn a_profile_can_still_take_the_name_of_the_computer() {
        if let Ok(profile) = std::env::var(ENTRY) {
            assert!(crate::common::load_build_profile(Some(&profile)));
            assert!(crate::core_main::core_main().is_some());
            let name = hbb_common::whoami::fallible::hostname().unwrap();
            assert_eq!(Config::get_id(), name.replace(' ', "-"));
            std::process::exit(FINISHED);
        }
        run(
            "a_profile_can_still_take_the_name_of_the_computer",
            r#"{"default-settings": {"allow-hostname-as-id": "Y"}}"#,
        );
    }

    #[test]
    fn a_profile_with_an_own_name_has_an_own_folder() {
        if let Ok(profile) = std::env::var(ENTRY) {
            enter(&profile, "AcmeDesk");
        }
        let profile = r#"{"app-name": "AcmeDesk"}"#;
        let files = run("a_profile_with_an_own_name_has_an_own_folder", profile);
        check(&files, profile, "AcmeDesk");
        assert!(!files
            .iter()
            .any(|file| file.to_lowercase().contains("proteodesk")));
    }

    #[test]
    fn a_custom_client_never_takes_the_name_of_the_original() {
        if let Ok(profile) = std::env::var(ENTRY) {
            enter(&profile, PRODUCT_NAME);
        }
        for name in ["RustDesk", "rustdesk", "RustDesk-Admin"] {
            let profile = format!(r#"{{"app-name": "{name}"}}"#);
            let files = run(
                "a_custom_client_never_takes_the_name_of_the_original",
                &profile,
            );
            check(&files, &profile, PRODUCT_NAME);
        }
    }
}
