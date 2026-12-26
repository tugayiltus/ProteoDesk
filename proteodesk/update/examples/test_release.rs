//! Makes a release for the test of the Windows package. Its keys are thrown away after the test.
//!
//! `test_release keys <folder>` makes the keys and the root of trust `1.root.json`.
//! `test_release sign <folder> <files> <incoming> <version>` signs the files with them. A later release needs metadata
//! with a higher version.

#[path = "../tests/publisher/mod.rs"]
mod publisher;

use std::path::Path;

use publisher::{Publisher, Signing};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match arguments.as_slice() {
        ["keys", folder] => {
            std::fs::create_dir_all(folder).unwrap();
            Publisher::new(Path::new(folder)).await;
        }
        ["sign", folder, files, incoming, version] => {
            let publisher = Publisher::open(Path::new(folder));
            publisher
                .sign(&Signing::new(version.parse().unwrap()), Path::new(files), Path::new(incoming))
                .await;
        }
        _ => panic!("usage: test_release keys <folder> | sign <folder> <files> <incoming> <version>"),
    }
}
