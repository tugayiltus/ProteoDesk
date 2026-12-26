//! Puts the root of trust into the program. Without `PROTEODESK_UPDATE_ROOT` the program refuses every update.

use std::path::PathBuf;
use std::{env, fs};

const SETTING: &str = "PROTEODESK_UPDATE_ROOT";

fn main() {
    println!("cargo:rerun-if-env-changed={SETTING}");
    let root = match env::var(SETTING) {
        Ok(path) if !path.is_empty() => {
            println!("cargo:rerun-if-changed={path}");
            let root = fs::read(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
            let content: serde_json::Value = serde_json::from_slice(&root).unwrap_or_else(|error| panic!("{path} is no JSON: {error}"));
            assert_eq!(content["signed"]["_type"], "root", "{path} is no root of trust");
            root
        }
        _ => Vec::new(),
    };
    let place = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR")).join("root.json");
    fs::write(&place, root).unwrap_or_else(|error| panic!("cannot write {}: {error}", place.display()));
}
