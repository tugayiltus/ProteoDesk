//! Reads a request as JSON from the standard input and writes where the checked package is, also as JSON.

use std::io::{self, Read};
use std::process::ExitCode;

use anyhow::Context;
use proteodesk_update::{Checked, Problem, Request, check};

/// The root of trust of this build.
const ROOT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/root.json"));
/// The update itself is not good. After every other fault another try can help.
const REFUSED: u8 = 2;

async fn run() -> Result<Checked, Problem> {
    if ROOT.is_empty() {
        return Err(Problem::Refused("This build has no root of trust for updates"));
    }
    let mut text = String::new();
    io::stdin().read_to_string(&mut text).context("cannot read the request")?;
    let request: Request = serde_json::from_str(&text).context("the request is not valid")?;
    check(ROOT, &request).await
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let checked = run()
        .await
        .and_then(|checked| Ok(serde_json::to_string(&checked).context("cannot write the answer")?));
    match checked {
        Ok(answer) => {
            println!("{answer}");
            ExitCode::SUCCESS
        }
        Err(Problem::Refused(reason)) => {
            eprintln!("{reason}");
            ExitCode::from(REFUSED)
        }
        Err(Problem::Outdated(reason)) => {
            eprintln!("{reason}");
            ExitCode::FAILURE
        }
        Err(Problem::Internal(error)) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}
