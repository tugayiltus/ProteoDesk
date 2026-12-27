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
