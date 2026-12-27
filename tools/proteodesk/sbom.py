#!/usr/bin/env python3
"""Writes and checks the list of components (SBOM, CycloneDX) of a client package.

Run it in the root of the source, on the computer that has just built the package. Needs Python 3.10."""

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from urllib.parse import quote, unquote, urlparse

FLUTTER = "3.24.5"
UPDATE = Path("proteodesk/update")
TARGETS = {
    "deb": "x86_64-unknown-linux-gnu",
    "app": "x86_64-apple-darwin",
    "apk": "aarch64-linux-android",
    "msi": "x86_64-pc-windows-msvc",
}
# Written by hand, so a list that was collected wrongly is noticed too.
NEEDED = {"tokio", "hbb_common", "scrap", "rust-std", "flutter-engine", "window_manager", "provider", "libvpx", "opus", "aom", "libyuv"}
NEEDED_IN = {
    "deb": {"ffmpeg"},
    "app": {"ffmpeg", "FMDB"},
    "apk": {"ffmpeg", "androidx.media:media"},
    "msi": {"ffmpeg", "tough", "usbmmidd_v2", "printer-driver", "printer-driver-adapter"},
}
# Their Cargo.toml has no license, but their LICENSE file has one.
READ_LICENCES = {"allo-isolate 0.1.25": "Apache-2.0", "ring 0.16.20": "ISC AND MIT AND OpenSSL", "webpki 0.22.0": "ISC"}
# Neither their Cargo.toml nor a file in their source names a license.
NO_LICENCE = {"default_net", "hbb_common", "hwcodec", "impersonate_system"}
# Parts that the Windows workflow downloads as finished files, with the version in their address.
WINDOWS_PARTS = {"usbmmidd_v2": "2", "printer-driver": "4-1.4", "printer-driver-adapter": "unversioned"}
UNKNOWN = {"name": "proteodesk:license", "value": "not stated by the source"}
# A sentence of each license text, the more special ones first.
LICENCE_TEXTS = (
    ("Mozilla Public License Version 2.0", "MPL-2.0"),
    ("Apache License Version 2.0", "Apache-2.0"),
    ("Permission is hereby granted, free of charge", "MIT"),
    ("Neither the name of", "BSD-3-Clause"),
    ("Redistribution and use in source and binary forms", "BSD-2-Clause"),
    ("This is free and unencumbered software", "Unlicense"),
)


def component(name: str, version: str, purl: str, licence: str) -> dict:
    result = {"type": "library", "bom-ref": purl, "name": name, "version": version, "purl": purl}
    if licence:
        result["licenses"] = [{"expression": licence}]
    else:
        result["properties"] = [UNKNOWN]
    return result


def run(*command: str, folder: Path = Path()) -> str:
    return subprocess.run(command, cwd=folder, check=True, stdout=subprocess.PIPE, text=True, encoding="utf-8").stdout


def cargo(target: str, features: str, folder: Path = Path(), toolchain: tuple[str, ...] = ()) -> list[dict]:
    options = ["--features", features] if features else []
    listed = run(
        *("cargo", *toolchain, "tree", "--locked", "--target", target, *options, "--edges", "normal,no-proc-macro"),
        *("--prefix", "none", "--no-dedupe", "--format", "{p}|{l}"),
        folder=folder,
    )
    found = []
    for line in sorted(set(filter(None, listed.splitlines()))):
        package, licence = line.rsplit("|", 1)
        name, version, *source = package.split(" ", 2)
        version = version.removeprefix("v")
        purl = f"pkg:cargo/{name}@{quote(version)}"
        inside = False
        if source and source[0].startswith("(https://"):
            purl += "?vcs_url=" + quote("git+" + source[0].strip("()"), safe="")
        elif source:
            inside = name != "hbb_common"
        licence = READ_LICENCES.get(f"{name} {version}", licence.replace("MIT/X11", "MIT").replace("/", " OR "))
        if not licence and inside:
            licence = "AGPL-3.0-only"  # A part of this source.
        if not licence and name not in NO_LICENCE:
            sys.exit(f"error: {name} {version} names no license. Read its source and add it to sbom.py")
        found.append(component(name, version, purl, licence))
    return found


def rust(answer: str) -> dict:
    version = answer.split()[1]
    return component("rust-std", version, f"pkg:generic/rust-std@{version}", "MIT OR Apache-2.0")


def licence_of_text(folder: Path) -> str:
    for file in sorted(folder.glob("LICEN[SC]E*")):
        text = " ".join(file.read_text(encoding="utf-8", errors="replace").split())
        for sentence, licence in LICENCE_TEXTS:
            if sentence.lower() in text.lower():
                return licence
    return ""


def dart() -> list[dict]:
    config = Path("flutter/.dart_tool/package_config.json").resolve()
    folders = {}
    for package in json.loads(config.read_text(encoding="utf-8"))["packages"]:
        address = urlparse(package["rootUri"])
        path = unquote(address.path)
        if os.name == "nt" and address.scheme == "file":
            path = path.lstrip("/")
        folders[package["name"]] = Path(path) if address.scheme == "file" else config.parent / path
    flutter = "flutter.bat" if os.name == "nt" else "flutter"
    listed = run(flutter, "pub", "deps", "--no-dev", "--style=compact", folder=Path("flutter"))
    found = []
    for name, version in sorted(set(re.findall(r"^- (\w+) (\d\S*)", listed, re.MULTILINE))):
        # Version 0.0.0 is the mark of the parts that Flutter itself brings.
        licence = "BSD-3-Clause" if version == "0.0.0" else licence_of_text(folders[name])
        found.append(component(name, version, f"pkg:pub/{name}@{quote(version)}", licence))
    return found


def vcpkg(installed: Path) -> list[dict]:
    found = []
    for file in sorted(installed.glob("share/*/vcpkg.spdx.json")):
        if file.parent.name.startswith("vcpkg-"):  # A helper of the build.
            continue
        port = next(item for item in json.loads(file.read_text(encoding="utf-8"))["packages"] if item["SPDXID"] == "SPDXRef-port")
        licence = port.get("licenseConcluded", "NOASSERTION")
        found.append(
            component(
                port["name"],
                port["versionInfo"],
                f"pkg:generic/{port['name']}@{quote(port['versionInfo'])}",
                "" if licence in ("NOASSERTION", "NONE") else licence,
            )
        )
    return found


def gradle() -> list[dict]:
    listed = run("./gradlew", "-q", "app:dependencies", "--configuration", "releaseRuntimeClasspath", folder=Path("flutter/android"))
    found = {}
    for group, name, rest in re.findall(r"--- ([\w.-]+):([\w.-]+)(.*)$", listed, re.MULTILINE):
        if rest.endswith("(c)"):  # Only a rule for the version of a package that is listed elsewhere.
            continue
        version = rest.removesuffix(" (*)").rpartition("-> ")[2].lstrip(":")
        item = component(f"{group}:{name}", version, f"pkg:maven/{group}/{name}@{quote(version)}", "")
        for pom in Path.home().glob(f".gradle/caches/modules-2/files-2.1/{group}/{name}/{version}/*/{name}-{version}.pom"):
            names = re.findall(r"<license>\s*<name>\s*(.*?)\s*</name>", pom.read_text(encoding="utf-8", errors="replace"), re.DOTALL)
            if names:
                item["licenses"] = [{"license": {"name": text}} for text in sorted(set(names))]
                item.pop("properties", None)
        found[item["bom-ref"]] = item
    return list(found.values())


def pods() -> list[dict]:
    text = Path("flutter/macos/Podfile.lock").read_text(encoding="utf-8")
    remote = re.search(r"SPEC REPOS:\n  trunk:\n((?:    - .*\n)+)", text)[1]
    found = []
    for name in re.findall(r"- (\S+)", remote):
        version = re.search(rf"^  - {re.escape(name)} \(([^)]+)\)", text, re.MULTILINE)[1]
        found.append(component(name, version, f"pkg:cocoapods/{name}@{version}", {"FMDB": "MIT"}.get(name, "")))
    return found


def collect(kind: str, features: str, installed: Path) -> dict[str, dict]:
    found = cargo(TARGETS[kind], features) + dart() + vcpkg(installed)
    found.append(rust(run("rustc", "--version")))
    found.append(component("flutter-engine", FLUTTER, f"pkg:generic/flutter-engine@{FLUTTER}", "BSD-3-Clause"))
    if kind == "apk":
        found += gradle()
    if kind == "app":
        found += pods()
    if kind == "msi":
        toolchain = f"+{os.environ['UPDATE_RUST_VERSION']}"
        found += cargo(TARGETS[kind], "", UPDATE, (toolchain,))
        found.append(rust(run("rustc", toolchain, "--version")))
        found += [component(name, version, f"pkg:generic/{name}@{version}", "") for name, version in WINDOWS_PARTS.items()]
    return {item["bom-ref"]: item for item in found}


def problems(kind: str, components: list[dict], wanted: dict[str, dict], lock: set) -> list[str]:
    listed = {item["bom-ref"]: item for item in components}
    found = [f"{key} is missing" for key in sorted(wanted.keys() - listed.keys())]
    found += [f"{key} is not in the package" for key in sorted(listed.keys() - wanted.keys())]
    found += [f"{key} differs" for key in sorted(listed.keys() & wanted.keys()) if listed[key] != wanted[key]]
    found += [f"{name} is needed" for name in sorted((NEEDED | NEEDED_IN[kind]) - {item["name"] for item in listed.values()})]
    found += [f"{key} has no version" for key, item in listed.items() if not item.get("version")]
    found += [f"{key} has no license" for key, item in listed.items() if not (item.get("licenses") or UNKNOWN in item.get("properties", []))]
    crates = {(item["name"], item["version"]) for item in listed.values() if item["purl"].startswith("pkg:cargo/")}
    return found + [f"{name} {version} is not in a Cargo.lock" for name, version in sorted(crates - lock)]


def refuses_changes(kind: str, components: list[dict], wanted: dict[str, dict], lock: set) -> bool:
    """Whether the check notices each component that is taken out, and one that is changed."""
    changed = [{**components[0], "version": "0.0.0-changed"}, *components[1:]]
    without = (components[:i] + components[i + 1 :] for i in range(len(components)))
    return all(problems(kind, items, wanted, lock) for items in (changed, *without))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=TARGETS)
    parser.add_argument("installed", type=Path, help="the folder of vcpkg with the libraries for this system")
    parser.add_argument("out", type=Path)
    parser.add_argument("--features", required=True)
    options = parser.parse_args()
    wanted = collect(options.kind, options.features, options.installed)
    version = re.search(r'^version = "(.*)"$', Path("Cargo.toml").read_text(encoding="utf-8"), re.MULTILINE)[1]
    date = run("git", "log", "-1", "--format=%cI").strip()
    about = {"type": "application", "bom-ref": "proteodesk", "name": "proteodesk", "version": version}
    bom = {"bomFormat": "CycloneDX", "specVersion": "1.6", "version": 1, "metadata": {"timestamp": date, "component": about}}
    bom["components"] = [item for _, item in sorted(wanted.items())]
    options.out.write_text(json.dumps(bom, indent=1) + "\n", encoding="utf-8")

    written = json.loads(options.out.read_text(encoding="utf-8"))["components"]
    lock = set()
    for file in (Path("Cargo.lock"), UPDATE / "Cargo.lock"):
        lock |= set(re.findall(r'^name = "(.*)"\nversion = "(.*)"$', file.read_text(encoding="utf-8"), re.MULTILINE))
    found = problems(options.kind, written, wanted, lock)
    if not found and not refuses_changes(options.kind, written, wanted, lock):
        found = ["the check does not notice a change"]
    unknown = [item["name"] for item in written if UNKNOWN in item.get("properties", [])]
    print(f"{options.out.name}: {len(written)} components, {len(unknown)} without a stated license {unknown}")
    for problem in found:
        print(f"  error: {problem}")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
