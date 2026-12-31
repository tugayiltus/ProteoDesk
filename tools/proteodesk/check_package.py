#!/usr/bin/env python3
"""Check the names, files and icons in a built package: deb (Linux), app (macOS) or apk (Android)."""

import argparse
import configparser
import hashlib
import os
import plistlib
import re
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

from check_mentions import NAMES

ROOT = Path(__file__).resolve().parents[2]
NAME = "ProteoDesk"
LOWER_NAME = "proteodesk"
IDENTIFIER = "io.github.tugayiltus.proteodesk"
RUN_TIMEOUT_SECONDS = 60

DEB_ICONS = {
    "usr/share/icons/hicolor/256x256/apps/proteodesk.png": "res/128x128@2x.png",
    "usr/share/icons/hicolor/scalable/apps/proteodesk.svg": "res/scalable.svg",
}
DEB_FILES = [
    "usr/share/proteodesk/proteodesk",
    "usr/share/proteodesk/proteodesk-update",
    "usr/share/proteodesk/lib/libproteodesk.so",
    "usr/lib/proteodesk/libdrmtap.so.0",
]
DEB_TEXTS = {
    "desktop": "usr/share/applications/proteodesk.desktop",
    "link": "usr/share/applications/proteodesk-link.desktop",
    "service": "usr/share/proteodesk/files/systemd/proteodesk.service",
}
APP_FILES = [
    "Contents/MacOS/ProteoDesk",
    "Contents/MacOS/service",
    "Contents/MacOS/proteodesk-update",
    "Contents/Frameworks/liblibproteodesk.dylib",
]
APP_ICON = "Contents/Resources/AppIcon.icns"
APK_LIBRARY = "lib/arm64-v8a/libproteodesk.so"
APK_UPDATE = "lib/arm64-v8a/libproteodesk_update.so"
APK_RESOURCES = "flutter/android/app/src/main/res"
APK_DENSITIES = ["mdpi", "hdpi", "xhdpi", "xxhdpi", "xxxhdpi"]


class Report:
    def __init__(self):
        self.passed = []
        self.errors = []

    def true(self, what, result, detail=""):
        if result:
            self.passed.append(what)
        else:
            self.errors.append(f"{what}: {detail}" if detail else what)

    def equal(self, what, actual, expected):
        self.true(what, actual == expected, f"expected {expected!r}, got {actual!r}")

    def none(self, what, found):
        self.true(what, not found, ", ".join(sorted(found)[:10]))


def client_version():
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    return re.search(r'^version = "([^"]+)"', text, re.MULTILINE).group(1)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def run(*command):
    return subprocess.run(
        command, check=True, capture_output=True, text=True, timeout=RUN_TIMEOUT_SECONDS
    ).stdout


def files_below(folder):
    return [str(path.relative_to(folder)) for path in folder.rglob("*") if path.is_symlink() or path.is_file()]


def old_names(texts):
    return [text for text in texts if NAMES.search(text)]


# deb


def parse_ini(text):
    parser = configparser.ConfigParser(interpolation=None, strict=False)
    parser.optionxform = str
    parser.read_string(text)
    return {section: dict(parser[section]) for section in parser.sections()}


def read_deb(package):
    with tempfile.TemporaryDirectory() as folder:
        content, control = Path(folder, "content"), Path(folder, "control")
        run("dpkg-deb", "-x", str(package), str(content))
        run("dpkg-deb", "-e", str(package), str(control))
        files = files_below(content)
        texts = {key: (content / path).read_text() for key, path in DEB_TEXTS.items() if path in files}
        scripts = {path.name: path.read_text() for path in control.iterdir() if path.name != "md5sums"}
        icons = {path: digest((content / path).read_bytes()) for path in DEB_ICONS if path in files}
    return {
        "package": run("dpkg-deb", "-f", str(package), "Package").strip(),
        "version": run("dpkg-deb", "-f", str(package), "Version").strip(),
        "files": files,
        "texts": texts,
        "scripts": scripts,
        "icons": icons,
    }


def check_deb(facts, version, icons):
    report = Report()
    report.equal("package name", facts["package"], LOWER_NAME)
    report.equal("package version", facts["version"], version)
    report.none("required files", {*DEB_FILES, *DEB_TEXTS.values(), *DEB_ICONS} - set(facts["files"]))
    report.none("no path with an old name", old_names(facts["files"]))
    report.none("no path without the own name", [path for path in facts["files"] if LOWER_NAME not in path])
    texts = {**facts["texts"], **facts["scripts"]}
    report.none("no old name in the control and desktop files", [key for key, text in texts.items() if NAMES.search(text)])
    parsed = {key: parse_ini(text) for key, text in facts["texts"].items()}
    for key in ("desktop", "link"):
        entry = parsed.get(key, {}).get("Desktop Entry", {})
        report.equal(f"{key} file: name", entry.get("Name"), NAME)
        report.equal(f"{key} file: command", entry.get("Exec"), f"{LOWER_NAME} %u")
        report.equal(f"{key} file: icon", entry.get("Icon"), LOWER_NAME)
    link = parsed.get("link", {}).get("Desktop Entry", {})
    report.equal("scheme", link.get("MimeType"), f"x-scheme-handler/{LOWER_NAME};")
    service = parsed.get("service", {})
    report.equal("service: command", service.get("Service", {}).get("ExecStart"), f"/usr/bin/{LOWER_NAME} --service")
    report.equal("service: description", service.get("Unit", {}).get("Description"), NAME)
    report.equal("icons", facts["icons"], icons)
    return report


# app


def read_app(app):
    with open(app / "Contents/Info.plist", "rb") as file:
        info = plistlib.load(file)
    files = files_below(app)
    return {
        "bundle": app.name,
        "info": info,
        "files": files,
        "icon": digest((app / APP_ICON).read_bytes()) if APP_ICON in files else None,
        "reported": run(str(app / "Contents/MacOS" / info["CFBundleExecutable"]), "--version").strip(),
    }


def check_app(facts, version, icon):
    report = Report()
    info = facts["info"]
    report.equal("bundle", facts["bundle"], f"{NAME}.app")
    report.equal("name", info.get("CFBundleName"), NAME)
    report.equal("program", info.get("CFBundleExecutable"), NAME)
    report.equal("identifier", info.get("CFBundleIdentifier"), IDENTIFIER)
    report.equal("version", info.get("CFBundleShortVersionString"), version)
    report.equal("version that the program reports", facts["reported"], version)
    schemes = [scheme for kind in info.get("CFBundleURLTypes", []) for scheme in kind["CFBundleURLSchemes"]]
    report.equal("scheme", schemes, [LOWER_NAME])
    report.equal("icon name", info.get("CFBundleIconFile"), Path(APP_ICON).name)
    report.equal("icon", facts["icon"], icon)
    report.none("required files", set(APP_FILES) - set(facts["files"]))
    report.none("no path with an old name", old_names(facts["files"]))
    # The copyright line keeps the credit of the original project.
    texts = [f"{key}: {value}" for key, value in info.items() if key != "NSHumanReadableCopyright"]
    report.none("no old name in Info.plist", old_names(texts))
    return report


# apk


def pixels(file):
    from PIL import Image

    image = Image.open(file).convert("RGBA")
    # The packaging changes the invisible color of transparent pixels.
    visible = Image.alpha_composite(Image.new("RGBA", image.size, (0, 0, 0, 255)), image)
    return digest(repr(image.size).encode() + visible.tobytes() + image.getchannel("A").tobytes())


def source_apk_icons():
    folder = ROOT / APK_RESOURCES
    return {
        f"{density}/{name}": pixels(folder / f"mipmap-{density}" / name)
        for density in APK_DENSITIES
        for name in ("ic_launcher.png", "ic_launcher_foreground.png")
    }


def read_apk(package):
    versions = Path(os.environ["ANDROID_HOME"], "build-tools").iterdir()
    tools = max(versions, key=lambda path: [int(part) for part in re.findall(r"\d+", path.name)])
    with zipfile.ZipFile(package) as archive:
        files = archive.namelist()
        images = {pixels(archive.open(name)) for name in files if name.startswith("res/") and name.endswith(".png")}
    return {
        "badging": run(str(tools / "aapt"), "dump", "badging", str(package)),
        "manifest": run(str(tools / "aapt"), "dump", "xmltree", str(package), "AndroidManifest.xml"),
        "certificates": run(str(tools / "apksigner"), "verify", "--print-certs", str(package)),
        "files": files,
        "images": images,
    }


def check_apk(facts, version, icons):
    report = Report()
    badging, files = facts["badging"], facts["files"]
    identity = re.search(r"^package: name='([^']*)' .*versionName='([^']*)'", badging, re.MULTILINE)
    report.equal("application ID and version", identity and identity.groups(), (IDENTIFIER, version))
    labels = set(re.findall(r"^application-label(?:-[\w-]+)?:'([^']*)'", badging, re.MULTILINE))
    report.equal("label", labels, {NAME})
    activity = re.search(r"^launchable-activity: name='([^']*)'", badging, re.MULTILINE)
    report.equal("start activity", activity and activity.group(1), f"{IDENTIFIER}.MainActivity")
    shown = set(re.findall(r"^application-icon-\d+:'([^']*)'", badging, re.MULTILINE))
    report.true("icon of the application is in the package", shown and shown <= set(files), str(shown))
    report.none("icon has the pixels of the source", [key for key, value in icons.items() if value not in facts["images"]])
    schemes = re.findall(r'android:scheme\([^)]*\)="([^"]*)"', facts["manifest"])
    report.true("scheme", LOWER_NAME in schemes, str(schemes))
    report.none("no old name in the manifest", old_names(facts["manifest"].splitlines()))
    report.none("no old name in the badging", old_names(badging.splitlines()))
    report.true("native library", APK_LIBRARY in files, f"{APK_LIBRARY} is missing")
    report.true("check of updates", APK_UPDATE in files, f"{APK_UPDATE} is missing")
    report.none("no path with an old name", old_names(files))
    # The release key does not exist yet: the package has the key that the build tools make for each machine.
    report.true("signed with the debug key", "CN=Android Debug" in facts["certificates"], facts["certificates"])
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=["deb", "app", "apk"])
    parser.add_argument("package", type=Path)
    args = parser.parse_args()
    version = client_version()
    if args.kind == "deb":
        icons = {path: digest((ROOT / source).read_bytes()) for path, source in DEB_ICONS.items()}
        report = check_deb(read_deb(args.package), version, icons)
    elif args.kind == "app":
        icon = digest((ROOT / "flutter/macos/Runner/AppIcon.icns").read_bytes())
        report = check_app(read_app(args.package), version, icon)
    else:
        report = check_apk(read_apk(args.package), version, source_apk_icons())
    for what in report.passed:
        print(f"ok: {what}")
    for error in report.errors:
        print(f"FAILED: {error}")
    print(f"{len(report.passed)} checks passed, {len(report.errors)} failed.")
    return 1 if report.errors else 0


if __name__ == "__main__":
    sys.exit(main())
