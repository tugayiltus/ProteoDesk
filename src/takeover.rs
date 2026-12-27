//! `--take-over-settings [NAME] [--replace] [--service]`
//!
//! Copies the identity and the settings of an earlier installation on this computer to this client
//! (ADR-0029). Nothing calls it by itself: two programs with one identity disturb each other.
//!
//! It has to run before the first access to the settings, which creates a new identity.

use crate::identity::ORIGINAL_NAME;
use hbb_common::{
    anyhow::{anyhow, Context},
    bail,
    config::{self, Config},
    ResultType,
};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

pub const COMMAND: &str = "--take-over-settings";
const USAGE: &str = "Usage: --take-over-settings [name of the earlier program] [--replace] [--service (Windows only)]";

/// The end of the file names, see `Config::file_`. The state of the last connection and the lists
/// that a server sends again are not taken over.
const FILES: [&str; 5] = ["", "2", "_local", "_default", "_lan_peers"];
const PEERS: &str = "peers";
const MAX_FILE_SIZE: u64 = 16 * 1024 * 1024;
#[cfg(target_os = "macos")]
const EARLIER_ORGANIZATION: &str = "com.carriez";

#[derive(Debug, PartialEq)]
struct Options {
    earlier_name: String,
    replace: bool,
    service: bool,
}

struct Settings {
    folder: PathBuf,
    name: String,
}

pub fn run(args: &[String]) -> ResultType<()> {
    let options = parse(args)?;
    let name = crate::get_app_name();
    let own_folder = own_folder(options.service, &name)?;
    let earlier_folder = earlier_folder(&own_folder, &options.earlier_name)?;
    if own_folder == earlier_folder {
        bail!("{name} already uses the settings of {name}");
    }
    #[cfg(unix)]
    check_account(&own_folder)?;
    if is_running() {
        bail!("Close {name} and stop its service, then run this command again");
    }

    let earlier = Settings {
        folder: earlier_folder,
        name: options.earlier_name,
    };
    let own = Settings {
        folder: own_folder,
        name,
    };
    let backup = take_over(&earlier, &own, options.replace)?;

    println!(
        "{} has taken over the identity and the settings of {}",
        own.name, earlier.name
    );
    if let Some(backup) = backup {
        println!("The former settings are in {}", backup.display());
    }
    println!(
        "WARNING: {0} and {1} now have the same ID and the same key. Do not run {0} any more: remove it or give it a new ID",
        earlier.name, own.name
    );
    Ok(())
}

fn parse(args: &[String]) -> ResultType<Options> {
    let mut earlier_name = None;
    let mut options = Options {
        earlier_name: ORIGINAL_NAME.to_owned(),
        replace: false,
        service: false,
    };
    for arg in args {
        match arg.as_str() {
            "--replace" => options.replace = true,
            "--service" if cfg!(windows) => options.service = true,
            // The name becomes a part of a path.
            name if earlier_name.is_none()
                && name.starts_with(|c: char| c.is_ascii_alphanumeric())
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') =>
            {
                earlier_name = Some(name.to_owned())
            }
            _ => bail!(USAGE),
        }
    }
    if let Some(name) = earlier_name {
        options.earlier_name = name;
    }
    Ok(options)
}

fn own_folder(_service: bool, _name: &str) -> ResultType<PathBuf> {
    #[cfg(windows)]
    if _service {
        if !crate::platform::is_elevated(None)? && !crate::platform::is_root() {
            bail!("The settings of the service need an administrator");
        }
        return Ok(crate::platform::windows::service_settings_root()?
            .join(_name)
            .join("config"));
    }
    let folder = Config::path("");
    if folder.as_os_str().is_empty() {
        bail!("This account has no folder for settings");
    }
    // Without the separator at the end.
    Ok(folder.components().collect())
}

/// The folder of a client with another name in the same account, see `Config::path`.
fn earlier_folder(own_folder: &Path, name: &str) -> ResultType<PathBuf> {
    let parent = |path: &Path| {
        path.parent()
            .map(Path::to_owned)
            .ok_or_else(|| anyhow!("This account has no folder for settings"))
    };
    #[cfg(windows)]
    return Ok(parent(&parent(own_folder)?)?.join(name).join("config"));
    #[cfg(target_os = "macos")]
    return Ok(parent(own_folder)?.join(format!("{EARLIER_ORGANIZATION}.{name}")));
    #[cfg(not(any(windows, target_os = "macos")))]
    return Ok(parent(own_folder)?.join(name.to_lowercase()));
}

/// `sudo` may keep the home folder of the caller. Files of root in it would lock the caller out.
#[cfg(unix)]
fn check_account(own_folder: &Path) -> ResultType<()> {
    use std::os::unix::fs::MetadataExt;

    let existing = own_folder
        .ancestors()
        .find(|path| path.exists())
        .ok_or_else(|| anyhow!("This account has no folder for settings"))?;
    if fs::metadata(existing)?.uid() != unsafe { hbb_common::libc::geteuid() } {
        bail!("The settings belong to another account. Run this command as that account, for root with sudo -H");
    }
    Ok(())
}

/// A running client holds its settings in memory and would write them back.
fn is_running() -> bool {
    ["", crate::POSTFIX_SERVICE]
        .iter()
        .any(|postfix| is_answering(&Config::ipc_path(postfix)))
}

#[cfg(unix)]
fn is_answering(path: &str) -> bool {
    match std::os::unix::net::UnixStream::connect(path) {
        Ok(_) => true,
        Err(err) => err.kind() == ErrorKind::PermissionDenied,
    }
}

#[cfg(windows)]
fn is_answering(path: &str) -> bool {
    match OpenOptions::new().read(true).write(true).open(path) {
        Ok(_) => true,
        Err(err) => err.kind() != ErrorKind::NotFound,
    }
}

/// Returns the folder with the former settings, if there were any.
fn take_over(earlier: &Settings, own: &Settings, replace: bool) -> ResultType<Option<PathBuf>> {
    let files = earlier.read(&own.name)?;
    let former = own.entries()?;
    if !former.is_empty() && !replace {
        bail!(
            "{} already has an identity or settings in {}. With --replace they are moved to a folder beside them",
            own.name,
            own.folder.display()
        );
    }
    create_private_folder(&own.folder, true)?;
    check_folder(&own.folder)?;

    let staging = own
        .folder
        .join(format!("takeover-{}", hbb_common::rand::random::<u64>()));
    create_private_folder(&staging, false)?;
    let result = stage(&files, &staging, &own.name).and_then(|_| exchange(own, &staging, &former));
    let cleanup = fs::remove_dir_all(&staging);
    let backup = result?;
    cleanup.with_context(|| format!("Failed to remove {}", staging.display()))?;
    Ok(backup)
}

impl Settings {
    /// The files of this client that exist, and the folder with the settings of its peers.
    fn entries(&self) -> ResultType<Vec<String>> {
        let mut entries = Vec::new();
        for entry in FILES
            .iter()
            .map(|end| format!("{}{end}.toml", self.name))
            .chain([PEERS.to_owned()])
        {
            match fs::symlink_metadata(self.folder.join(&entry)) {
                Ok(_) => entries.push(entry),
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(err) => return Err(err.into()),
            }
        }
        Ok(entries)
    }

    /// The content of all files, each with its path under the new name.
    fn read(&self, new_name: &str) -> ResultType<Vec<(PathBuf, Vec<u8>)>> {
        if !self.folder.exists() {
            bail!(
                "{} has no settings in this account: {}",
                self.name,
                self.folder.display()
            );
        }
        check_folder(&self.folder)?;
        let mut files = Vec::new();
        for entry in self.entries()? {
            let path = self.folder.join(&entry);
            if entry == PEERS {
                check_folder(&path)?;
                for peer in fs::read_dir(&path)? {
                    let peer = peer?;
                    if Path::new(&peer.file_name()).extension() == Some("toml".as_ref()) {
                        files.push((
                            Path::new(PEERS).join(peer.file_name()),
                            read_file(&peer.path())?,
                        ));
                    }
                }
            } else {
                let end = &entry[self.name.len()..];
                files.push((format!("{new_name}{end}").into(), read_file(&path)?));
            }
        }
        Ok(files)
    }
}

fn check_folder(path: &Path) -> ResultType<()> {
    let metadata = fs::symlink_metadata(path)?;
    // This also covers the junctions of Windows.
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        bail!("Not a folder, or a link: {}", path.display());
    }
    check_owner(&metadata, path)
}

/// Only the same user or an administrator. On Windows the folder is in the profile of the account.
fn check_owner(_metadata: &fs::Metadata, _path: &Path) -> ResultType<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;

        let user = unsafe { hbb_common::libc::geteuid() };
        if user != 0 && _metadata.uid() != user {
            bail!("It belongs to another account: {}", _path.display());
        }
    }
    Ok(())
}

fn read_file(path: &Path) -> ResultType<Vec<u8>> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(hbb_common::libc::O_NOFOLLOW | hbb_common::libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(winapi::um::winbase::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options
        .open(path)
        .with_context(|| format!("Failed to open, or a link: {}", path.display()))?;
    let metadata = file.metadata()?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        bail!("Not a file, or a link: {}", path.display());
    }
    check_owner(&metadata, path)?;
    let mut content = Vec::new();
    file.take(MAX_FILE_SIZE + 1).read_to_end(&mut content)?;
    if content.len() as u64 > MAX_FILE_SIZE {
        bail!("Too large: {}", path.display());
    }
    Ok(content)
}

fn create_private_folder(path: &Path, may_exist: bool) -> ResultType<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(may_exist);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(path)
        .with_context(|| format!("Failed to create {}", path.display()))
}

fn stage(files: &[(PathBuf, Vec<u8>)], staging: &Path, name: &str) -> ResultType<()> {
    for (relative, content) in files {
        let path = staging.join(relative);
        if let Some(folder) = path.parent() {
            create_private_folder(folder, true)?;
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path)?;
        file.write_all(content)?;
        file.sync_all()?;
    }
    let identity: Config = config::load_path(staging.join(format!("{name}.toml")));
    if identity.is_empty() {
        bail!("The earlier installation has no usable identity");
    }
    Ok(())
}

/// Moves the former settings away and the staged ones in. After an error the former ones are back.
fn exchange(own: &Settings, staging: &Path, former: &[String]) -> ResultType<Option<PathBuf>> {
    let staged = Settings {
        folder: staging.to_owned(),
        name: own.name.clone(),
    }
    .entries()?;
    let backup = if former.is_empty() {
        None
    } else {
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
        let folder = own
            .folder
            .join(format!("before-takeover-{}", time.as_millis()));
        create_private_folder(&folder, false)?;
        Some(folder)
    };

    let mut moves = Vec::new();
    if let Some(backup) = &backup {
        moves.extend(
            former
                .iter()
                .map(|entry| (own.folder.join(entry), backup.join(entry))),
        );
    }
    moves.extend(
        staged
            .iter()
            .map(|entry| (staging.join(entry), own.folder.join(entry))),
    );
    for (done, (from, to)) in moves.iter().enumerate() {
        if let Err(err) = fs::rename(from, to) {
            for (from, to) in moves[..done].iter().rev() {
                fs::rename(to, from)
                    .with_context(|| format!("Failed to move {} back", to.display()))?;
            }
            return Err(err).with_context(|| format!("Failed to move {}", from.display()));
        }
    }
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY: &str = "id = '123456789'\nsalt = 'secret'\nkey_pair = [[1, 2], [3, 4]]\n";

    struct TestFolder(PathBuf);

    impl TestFolder {
        fn new() -> Self {
            let folder = std::env::temp_dir().join(format!("takeover-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&folder).unwrap();
            Self(folder)
        }

        fn settings(&self, name: &str) -> Settings {
            Settings {
                folder: self.0.join(name),
                name: name.to_owned(),
            }
        }

        /// An earlier installation with one file of each kind.
        fn earlier(&self) -> Settings {
            let earlier = self.settings("Earlier");
            fs::create_dir_all(earlier.folder.join(PEERS)).unwrap();
            for (file, content) in [
                ("Earlier.toml", IDENTITY),
                ("Earlier2.toml", "serial = 7\n"),
                ("Earlier_local.toml", "size = [1, 2, 3, 4]\n"),
                ("Earlier_status.toml", "not taken over"),
                ("peers/42.toml", "view_style = 'adaptive'\n"),
                ("peers/42.txt", "not taken over"),
            ] {
                fs::write(earlier.folder.join(file), content).unwrap();
            }
            earlier
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    /// Path and content of all files.
    fn content(folder: &Path) -> Vec<(String, Vec<u8>)> {
        fn add(folder: &Path, start: &Path, found: &mut Vec<(String, Vec<u8>)>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    add(&path, start, found);
                } else {
                    let relative = path.strip_prefix(start).unwrap().display().to_string();
                    found.push((relative.replace('\\', "/"), fs::read(&path).unwrap()));
                }
            }
        }
        let mut found = Vec::new();
        if folder.exists() {
            add(folder, folder, &mut found);
        }
        found.sort();
        found
    }

    fn args(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn reads_the_arguments() {
        let options = |earlier_name: &str, replace| Options {
            earlier_name: earlier_name.to_owned(),
            replace,
            service: false,
        };
        assert_eq!(parse(&[]).unwrap(), options("RustDesk", false));
        assert_eq!(
            parse(&args(&["--replace", "Test-1"])).unwrap(),
            options("Test-1", true)
        );
        for wrong in [
            &["../x"][..],
            &["a/b"],
            &["a\\b"],
            &[""],
            &["."],
            &["a", "b"],
            &["--x"],
        ] {
            assert!(parse(&args(wrong)).is_err(), "{wrong:?}");
        }
        assert_eq!(parse(&args(&["--service"])).is_ok(), cfg!(windows));
    }

    #[test]
    fn copies_the_identity_and_leaves_the_source_unchanged() {
        let test = TestFolder::new();
        let (earlier, own) = (test.earlier(), test.settings("Own"));
        let before = content(&earlier.folder);

        assert_eq!(take_over(&earlier, &own, false).unwrap(), None);

        assert_eq!(content(&earlier.folder), before);
        let expected: Vec<_> = before
            .into_iter()
            .filter(|(_, content)| content != b"not taken over")
            .map(|(file, content)| (file.replace("Earlier", "Own"), content))
            .collect();
        assert_eq!(expected.len(), 4);
        assert_eq!(content(&own.folder), expected);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&own.folder), 0o700);
            assert_eq!(mode(&own.folder.join("Own.toml")), 0o600);
        }
    }

    #[test]
    fn an_existing_identity_stays_without_replace_and_is_kept_with_it() {
        let test = TestFolder::new();
        let (earlier, own) = (test.earlier(), test.settings("Own"));
        fs::create_dir(&own.folder).unwrap();
        fs::write(own.folder.join("Own.toml"), "id = '987654321'").unwrap();
        fs::write(own.folder.join("other.txt"), "x").unwrap();
        let before = content(&own.folder);

        let error = take_over(&earlier, &own, false).unwrap_err().to_string();
        assert!(error.contains("--replace"), "{error}");
        assert_eq!(content(&own.folder), before);

        let backup = take_over(&earlier, &own, true).unwrap().unwrap();
        assert_eq!(
            fs::read(backup.join("Own.toml")).unwrap(),
            b"id = '987654321'"
        );
        assert_eq!(
            fs::read(own.folder.join("Own.toml")).unwrap(),
            IDENTITY.as_bytes()
        );
        assert!(own.folder.join("other.txt").exists());
        assert!(!content(&own.folder)
            .iter()
            .any(|(file, _)| file.starts_with("takeover-")));
    }

    #[test]
    fn a_source_without_an_identity_changes_nothing() {
        let test = TestFolder::new();
        let own = test.settings("Own");
        assert!(take_over(&test.settings("Missing"), &own, true).is_err());

        let earlier = test.earlier();
        for broken in ["", "id = '1'", "secret = [broken"] {
            fs::write(earlier.folder.join("Earlier.toml"), broken).unwrap();
            let error = take_over(&earlier, &own, true).unwrap_err();
            assert!(!format!("{error:#}").contains("secret"), "{error:#}");
            assert!(content(&own.folder).is_empty());
        }
    }

    #[test]
    fn a_failed_exchange_brings_the_former_settings_back() {
        let test = TestFolder::new();
        let own = test.settings("Own");
        fs::create_dir(&own.folder).unwrap();
        fs::write(own.folder.join("Own.toml"), "former").unwrap();
        let staging = test.0.join("staging");
        fs::create_dir(&staging).unwrap();
        fs::write(staging.join("Own.toml"), IDENTITY).unwrap();
        // The second entry is not there any more.
        let former = args(&["Own.toml", "Own2.toml"]);

        assert!(exchange(&own, &staging, &former).is_err());
        assert_eq!(fs::read(own.folder.join("Own.toml")).unwrap(), b"former");
    }

    #[cfg(unix)]
    #[test]
    fn follows_no_links() {
        use std::os::unix::fs::symlink;

        for link in ["Earlier.toml", "peers/42.toml", "peers", "", "own"] {
            let test = TestFolder::new();
            let (earlier, own) = (test.earlier(), test.settings("Own"));
            let path = match link {
                "own" => own.folder.clone(),
                link => earlier.folder.join(link).components().collect(),
            };
            let real = test.0.join("real");
            if link == "own" {
                fs::create_dir(&real).unwrap();
            } else {
                fs::rename(&path, &real).unwrap();
            }
            symlink(&real, &path).unwrap();

            let error = take_over(&earlier, &own, true).unwrap_err();
            assert!(format!("{error:#}").contains("link"), "{link}: {error:#}");
            assert!(content(&own.folder).is_empty(), "{link}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn refuses_files_of_another_account() {
        use std::os::unix::fs::MetadataExt;

        // The tests may run as root, who may read the files of every account.
        let folder = Path::new("/etc");
        let metadata = fs::metadata(folder).unwrap();
        let is_owner = metadata.uid() == unsafe { hbb_common::libc::geteuid() };
        assert_eq!(check_owner(&metadata, folder).is_ok(), is_owner);
        assert_eq!(check_account(&folder.join("x/y")).is_ok(), is_owner);
    }

    /// The whole command, in a process of its own with an empty home.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn the_command_works_on_the_folders_of_the_account() {
        const ENTRY: &str = "PROTEODESK_TEST_TAKEOVER";
        const FINISHED: i32 = 42;

        if std::env::var_os(ENTRY).is_some() {
            crate::identity::init();
            let own = own_folder(false, "").unwrap();
            let earlier = earlier_folder(&own, ORIGINAL_NAME).unwrap();
            fs::create_dir_all(&earlier).unwrap();
            fs::write(earlier.join("RustDesk.toml"), IDENTITY).unwrap();
            run(&[]).unwrap();
            assert!(own.join("ProteoDesk.toml").exists());
            assert_eq!(Config::get_id(), "123456789");
            std::process::exit(FINISHED);
        }

        let home = TestFolder::new();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "takeover::tests::the_command_works_on_the_folders_of_the_account",
                "--nocapture",
            ])
            .env(ENTRY, "1")
            .env("HOME", &home.0)
            .env_remove("XDG_CONFIG_HOME")
            .output()
            .unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.status.code(), Some(FINISHED), "{text}");
        assert!(text.contains("WARNING: RustDesk and ProteoDesk now have the same ID"));
        for secret in ["123456789", "secret"] {
            assert!(!text.contains(secret), "{text}");
        }
    }
}
