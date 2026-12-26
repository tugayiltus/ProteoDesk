#!/usr/bin/env python3
"""Checks the profile of a Windows client and prepares the source for its build.

    client_profile.py FOLDER            check only, print the settings that go into the program
    client_profile.py FOLDER --apply    also put the name and the pictures into the source and, on GitHub Actions,
                                        set PROTEODESK_PROFILE, CLIENT_NAME and CLIENT_CONNECTIONS

FOLDER holds profile.json and, if wanted, logo.png and icon.ico. The fields are in README.md of this folder.
"""
import argparse
import base64
import binascii
import hashlib
import json
import os
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FIELDS = {"name", "server", "relay", "api", "key", "connections", "defaults", "fixed"}
REQUIRED = {"name", "server", "key"}
PICTURES = {
    "logo.png": (b"\x89PNG\r\n\x1a\n", ("flutter/assets/logo.png",)),
    "icon.ico": (
        b"\x00\x00\x01\x00",
        ("flutter/windows/runner/resources/app_icon.ico", "res/icon.ico", "res/tray-icon.ico"),
    ),
}
MAX_PICTURE_BYTES = 1024 * 1024
PUBLIC_KEY_BYTES = 32
# The name becomes a folder, a service, a registry key and part of commands. So: no spaces and no special characters.
# A client with such a name would share folders and services with ProteoDesk or RustDesk.
TAKEN_NAMES = ("proteodesk", "rustdesk")
NAME = re.compile(r"[A-Za-z][A-Za-z0-9-]{1,30}[A-Za-z0-9]")
HOST = re.compile(r"(?=.{1,253}(:|$))[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?(:[0-9]{1,5})?")
CONNECTIONS = {"both": "", "incoming": "incoming", "outgoing": "outgoing"}
# A name that is not in this list is refused, so passwords, proxies and folders cannot get into a profile.
YES_NO = {"Y", "N"}
SETTINGS = {
    **dict.fromkeys(
        (
            "enable-keyboard", "enable-clipboard", "enable-file-transfer", "enable-camera", "enable-terminal",
            "enable-remote-printer", "enable-audio", "enable-tunnel", "enable-remote-restart",
            "enable-record-session", "enable-block-input", "enable-privacy-mode", "enable-lan-discovery",
            "enable-abr", "enable-hwcodec", "allow-remote-config-modification", "allow-auto-disconnect",
            "allow-only-conn-window-open", "allow-remove-wallpaper", "allow-auto-record-incoming", "disable-udp",
            "hide-general-settings", "hide-security-settings", "hide-network-settings", "hide-server-settings",
            "hide-proxy-settings", "hide-tray", "hide-stop-service",
        ),
        YES_NO,
    ),
    "access-mode": {"custom", "full", "view"},
    "approve-mode": {"password", "click", "password-click"},
    "verification-method": {"use-temporary-password", "use-permanent-password", "use-both-passwords"},
    "temporary-password-length": {"6", "8", "10"},
}


RESOURCES = ROOT / "flutter/windows/runner/Runner.rc"


class Refused(Exception):
    pass


def text(profile, field):
    value = profile[field]
    if not isinstance(value, str):
        raise Refused(f"{field}: must be a text")
    return value


def host(profile, field):
    value = text(profile, field)
    if not HOST.fullmatch(value) or ".." in value:
        raise Refused(f"{field}: must be a host name or address, with a port if needed")
    return value


def public_key(profile):
    try:
        raw = base64.b64decode(text(profile, "key"), validate=True)
    except (binascii.Error, ValueError):
        raise Refused("key: must be base64") from None
    if len(raw) != PUBLIC_KEY_BYTES:
        raise Refused(f"key: must be the public key of the server ({PUBLIC_KEY_BYTES} bytes), never the private key")
    return profile["key"]


def settings(profile, field):
    values = profile.get(field, {})
    if not isinstance(values, dict):
        raise Refused(f"{field}: must be an object")
    for name, value in values.items():
        if name not in SETTINGS:
            raise Refused(f"{field}: {name} is not allowed in a profile")
        if not isinstance(value, str) or value not in SETTINGS[name]:
            raise Refused(f"{field}: {name} must be one of {', '.join(sorted(SETTINGS[name]))}")
    return dict(values)


def without_doubles(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise Refused("a field is there twice")
    return result


def check(content):
    """Returns the settings in the form that the client reads."""
    try:
        profile = json.loads(content, object_pairs_hook=without_doubles)
    except ValueError as error:
        raise Refused(f"not valid JSON: {error}") from None
    if not isinstance(profile, dict):
        raise Refused("must be an object")
    if unknown := profile.keys() - FIELDS:
        raise Refused(f"unknown fields: {', '.join(sorted(unknown))}")
    if missing := REQUIRED - profile.keys():
        raise Refused(f"missing fields: {', '.join(sorted(missing))}")
    name = text(profile, "name")
    if not NAME.fullmatch(name) or name.lower().startswith(TAKEN_NAMES):
        raise Refused("name: 3 to 32 letters, digits and dashes, starting with a letter, not with ProteoDesk or RustDesk")
    fixed = settings(profile, "fixed")
    defaults = settings(profile, "defaults")
    if both := fixed.keys() & defaults.keys():
        raise Refused(f"in defaults and in fixed: {', '.join(sorted(both))}")
    if any(name.startswith("enable-") for name in fixed):
        # The other access modes ignore the single permissions, so a user could switch a fixed one off.
        if "access-mode" in defaults or fixed.setdefault("access-mode", "custom") != "custom":
            raise Refused("access-mode: must be fixed to custom, or left out, when an enable- setting is fixed")
    fixed["custom-rendezvous-server"] = host(profile, "server")
    fixed["key"] = public_key(profile)
    if "relay" in profile:
        fixed["relay-server"] = host(profile, "relay")
    if "api" in profile:
        address = text(profile, "api")
        if not address.startswith("https://") or not HOST.fullmatch(address.removeprefix("https://")):
            raise Refused("api: must be https:// and a host name, with a port if needed")
        fixed["api-server"] = address
    connections = profile.get("connections", "both")
    if not isinstance(connections, str) or connections not in CONNECTIONS:
        raise Refused(f"connections: must be one of {', '.join(CONNECTIONS)}")
    result = {"app-name": name, "default-settings": defaults, "override-settings": fixed}
    if CONNECTIONS[connections]:
        result["conn-type"] = CONNECTIONS[connections]
    return result


def pictures(folder):
    found = []
    for name, (start, targets) in PICTURES.items():
        source = folder / name
        if not source.exists():
            continue
        if source.is_symlink() or source.stat().st_size > MAX_PICTURE_BYTES:
            raise Refused(f"{name}: must be a normal file of at most {MAX_PICTURE_BYTES} bytes")
        if not source.read_bytes().startswith(start):
            raise Refused(f"{name}: is not a picture of this kind")
        found += [(source, ROOT / target) for target in targets]
    return found


def name_resources(resources, name):
    """Puts the name into the file properties. Company and copyright stay: they name the product and the author of the source."""
    for field, old, new in (
        ("FileDescription", "ProteoDesk Remote Desktop", name),
        ("InternalName", "proteodesk", name),
        ("OriginalFilename", "proteodesk.exe", f"{name}.exe"),
        ("ProductName", "ProteoDesk", name),
    ):
        before = f'VALUE "{field}", "{old}" '
        if resources.count(before) != 1:
            raise Refused(f"Runner.rc has no {field} to replace")
        resources = resources.replace(before, f'VALUE "{field}", "{new}" ')
    return resources


def main():
    parser = argparse.ArgumentParser(description="Check the profile of a Windows client.")
    parser.add_argument("folder", type=Path)
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    try:
        result = check((args.folder / "profile.json").read_text(encoding="utf-8"))
        copies = pictures(args.folder)
        with open(RESOURCES, encoding="utf-8", newline="") as file:
            resources = name_resources(file.read(), result["app-name"]) if args.apply else None
    except (Refused, OSError, UnicodeDecodeError) as error:
        sys.exit(f"profile refused: {error}")
    # One line in a fixed order: the same profile always gives the same program.
    line = json.dumps(result, sort_keys=True, separators=(",", ":"))
    print(line)
    print(f"sha256 {hashlib.sha256(line.encode()).hexdigest()}", file=sys.stderr)
    if args.apply:
        for source, target in copies:
            shutil.copyfile(source, target)
        with open(RESOURCES, "w", encoding="utf-8", newline="") as file:
            file.write(resources)
        if environment := os.environ.get("GITHUB_ENV"):
            with open(environment, "a", encoding="utf-8", newline="\n") as out:
                out.write(f"PROTEODESK_PROFILE={line}\nCLIENT_NAME={result['app-name']}\n")
                out.write(f"CLIENT_CONNECTIONS={result.get('conn-type', '')}\n")


if __name__ == "__main__":
    main()
