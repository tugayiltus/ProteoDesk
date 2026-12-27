#!/usr/bin/env python3
"""Tests of client_profile.py: python3 tools/proteodesk/test_client_profile.py"""
import base64
import json
import re
import tempfile
import unittest
from pathlib import Path

import client_profile
from client_profile import ROOT, Refused, check

TEST_PROFILE = Path(__file__).parent / "profiles/test/profile.json"


class ProfileTest(unittest.TestCase):
    def setUp(self):
        self.profile = json.loads(TEST_PROFILE.read_text(encoding="utf-8"))

    def refused(self, reason, **fields):
        with self.assertRaisesRegex(Refused, reason):
            check(json.dumps({**self.profile, **fields}))

    def test_the_settings_of_the_client(self):
        self.assertEqual(
            check(json.dumps(self.profile)),
            {
                "app-name": "TestDesk",
                "default-settings": {"enable-audio": "N"},
                "override-settings": {
                    "custom-rendezvous-server": "id.example.com",
                    "relay-server": "relay.example.com:21117",
                    "api-server": "https://desk.example.com",
                    "key": self.profile["key"],
                    "enable-tunnel": "N",
                    "access-mode": "custom",
                    "approve-mode": "password",
                },
            },
        )
        incoming = check(json.dumps({**self.profile, "connections": "incoming"}))
        self.assertEqual(incoming["conn-type"], "incoming")

    def test_names(self):
        taken = ("RustDesk", "rustdesk-2", "ProteoDesk", "proteodeskTest")
        for name in ("", "ab", "Acme Desk", "Acme&calc", "Acme\nDesk", "../Acme", "1Acme", "Acme-", *taken, "a" * 33, 5):
            self.refused("name", name=name)

    def test_addresses(self):
        for server in ("", "https://id.example.com", "id.example.com/x", "user@id.example.com", "a..b", "a b", "a;b", "a:b", None):
            self.refused("server", server=server)
            self.refused("relay", relay=server)
        for api in ("http://desk.example.com", "https://user:pw@desk.example.com", "https://desk.example.com/x", "desk.example.com"):
            self.refused("api", api=api)

    def test_the_private_key_is_refused(self):
        self.refused("never the private key", key=base64.b64encode(bytes(64)).decode())
        self.refused("base64", key="not base64!")

    def test_secrets_folders_and_unknown_fields(self):
        for name in ("preset-address-book-password", "default-connect-password", "proxy-password",
                     "windows-service-video-save-directory", "allow-insecure-tls-fallback", "key"):
            self.refused("not allowed", fixed={name: "Y"})
            self.refused("not allowed", defaults={name: "Y"})
        self.refused("unknown fields: password", password="x")
        self.refused("must be one of", fixed={"enable-audio": "maybe"})
        self.refused("in defaults and in fixed", fixed={"enable-audio": "N"})
        self.refused("connections", connections="none")

    def test_the_access_mode_cannot_undo_a_fixed_permission(self):
        self.refused("access-mode", defaults={"access-mode": "custom"})
        for mode in ("full", "view"):
            self.refused("access-mode", fixed={"enable-tunnel": "N", "access-mode": mode})
        free = check(json.dumps({**self.profile, "fixed": {}, "defaults": {"access-mode": "view"}}))
        self.assertNotIn("access-mode", free["override-settings"])

    def test_missing_and_double_fields(self):
        for field in ("name", "server", "key"):
            with self.assertRaisesRegex(Refused, "missing"):
                check(json.dumps({k: v for k, v in self.profile.items() if k != field}))
        with self.assertRaisesRegex(Refused, "twice"):
            check('{"name": "Acme", "name": "Other"}')
        for content in ("", "[]", '"x"'):
            with self.assertRaises(Refused):
                check(content)

    def test_every_setting_exists_in_the_client(self):
        known = set(re.findall(r'"([^"]+)"', (ROOT / "libs/base/src/config/keys.rs").read_text(encoding="utf-8")))
        self.assertEqual(set(client_profile.SETTINGS) - known, set())

    def test_pictures(self):
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name)
            self.assertEqual(client_profile.pictures(folder), [])
            (folder / "logo.png").write_bytes(b"MZ not a picture")
            with self.assertRaisesRegex(Refused, "logo.png"):
                client_profile.pictures(folder)
            (folder / "logo.png").write_bytes((ROOT / "res/icon.png").read_bytes())
            (folder / "icon.ico").write_bytes((ROOT / "res/icon.ico").read_bytes())
            copies = client_profile.pictures(folder)
            self.assertEqual(len(copies), 4)
            for _, target in copies:
                self.assertTrue(target.parent.is_dir(), target)

    def test_the_file_properties(self):
        with open(client_profile.RESOURCES, encoding="utf-8", newline="") as file:
            before = file.read()
        after = client_profile.name_resources(before, "Acme")
        self.assertIn('"ProductName", "Acme" ', after)
        self.assertIn('"OriginalFilename", "Acme.exe" ', after)
        copyright_line = re.search(r'VALUE "LegalCopyright".*', before).group()
        self.assertIn(copyright_line, after)


if __name__ == "__main__":
    unittest.main()
