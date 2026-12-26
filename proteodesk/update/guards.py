#!/usr/bin/env python3
"""Mutation tests: take one guard at a time out of src/lib.rs, and its test must fail. The file is put back at the end."""

import re
import subprocess
import sys
from pathlib import Path

SOURCE = Path(__file__).parent / "src/lib.rs"
KEY = "a_key_that_was_taken_away_stays_refused"
MANIFEST = "a_signed_but_wrong_manifest_is_refused"
FITS = "the_release_must_fit_the_device"
OLD = "expired_and_older_metadata_is_refused"
# The guard, what takes its place, and the test that must fail.
MUTANTS = {
    "format": ("self.format != FORMAT || ", "", MANIFEST),
    "product": ("self.product != PRODUCT || ", "", MANIFEST),
    "version of the manifest": (" || self.version != request.version", "", MANIFEST),
    "package name": ("!is_file_name(&package.file) || ", "", MANIFEST),
    "package type": (' || !package.file.ends_with(&format!(".{}", package.kind))', "", MANIFEST),
    "newer version": ("if version <= installed {", "if version < installed {", FITS),
    "numbers instead of text": ("part.parse().ok()", "part.get(..1)?.parse().ok()", FITS),
    "step in between": ("if installed < updates_from {", "if false {", FITS),
    "platform": ("package.platform == request.platform && ", "", FITS),
    "architecture": ("package.architecture == request.architecture && ", "", FITS),
    "accepted root": ("if root_version(built_in)? > root_version(&kept)? {", "if root_version(built_in)? > 0 {", KEY),
    "interrupted check": ("copy_folder(&trusted.join(accepted.to_string()), &draft).await?;", "", OLD),
    "metadata is kept": ("fs::rename(finished, trusted.join((accepted + 1).to_string()))", "fs::remove_dir_all(finished)", OLD),
}


def failed_tests() -> set[str] | None:
    """The tests that failed, None when they did not run."""
    result = subprocess.run(
        ["cargo", "test", "--locked", "--test", "check"], cwd=SOURCE.parents[1], capture_output=True, text=True, timeout=600
    )
    if "\ntest result: " not in result.stdout:
        print(result.stderr[-2000:])
        return None
    return set(re.findall(r"^test (\w+) \.\.\. FAILED$", result.stdout, re.MULTILINE))


def main() -> int:
    original = SOURCE.read_text(encoding="utf-8")
    problems = [f"STALE {name}" for name, (guard, _, _) in MUTANTS.items() if original.count(guard) != 1]
    if "--check" in sys.argv or problems:
        print("\n".join(problems) or f"{len(MUTANTS)} guards are in the source")
        return bool(problems)
    try:
        for name, (guard, replacement, test) in MUTANTS.items():
            SOURCE.write_text(original.replace(guard, replacement), encoding="utf-8")
            failed = failed_tests()
            result = "NO BUILD" if failed is None else "caught" if test in failed else "SURVIVED"
            print(result, name, flush=True)
            if result != "caught":
                problems.append(name)
    finally:
        SOURCE.write_text(original, encoding="utf-8")
    return bool(problems)


if __name__ == "__main__":
    sys.exit(main())
