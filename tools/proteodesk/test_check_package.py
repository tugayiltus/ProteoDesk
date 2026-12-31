#!/usr/bin/env python3
"""Tests of check_package.py: a right package passes, and each wrong fact fails its own check."""

import copy
import unittest

import check_package as cp

VERSION = "1.2.3"


def deb():
    desktop = "[Desktop Entry]\nName=ProteoDesk\nExec=proteodesk %u\nIcon=proteodesk\n"
    return {
        "package": "proteodesk",
        "version": VERSION,
        "files": [*cp.DEB_FILES, *cp.DEB_TEXTS.values(), *cp.DEB_ICONS],
        "texts": {
            "desktop": desktop,
            "link": desktop + "MimeType=x-scheme-handler/proteodesk;\n",
            "service": "[Unit]\nDescription=ProteoDesk\n[Service]\nExecStart=/usr/bin/proteodesk --service\n",
        },
        "scripts": {"control": "Package: proteodesk\n", "postinst": "systemctl start proteodesk\n"},
        "icons": {path: "right" for path in cp.DEB_ICONS},
    }


def app():
    return {
        "bundle": "ProteoDesk.app",
        "info": {
            "CFBundleName": "ProteoDesk",
            "CFBundleExecutable": "ProteoDesk",
            "CFBundleIdentifier": cp.IDENTIFIER,
            "CFBundleShortVersionString": VERSION,
            "CFBundleIconFile": "AppIcon.icns",
            "CFBundleURLTypes": [{"CFBundleURLSchemes": ["proteodesk"]}],
            "NSHumanReadableCopyright": "Purslane",
        },
        "files": [*cp.APP_FILES, cp.APP_ICON],
        "icon": "right",
        "reported": VERSION,
    }


def apk():
    return {
        "badging": f"package: name='{cp.IDENTIFIER}' versionCode='1' versionName='{VERSION}' x='1'\n"
        "application-label:'ProteoDesk'\napplication-label-de:'ProteoDesk'\n"
        "application-icon-160:'res/a.xml'\n"
        f"launchable-activity: name='{cp.IDENTIFIER}.MainActivity'  label=''\n",
        "manifest": 'A: android:scheme(0x01010027)="proteodesk" (Raw: "proteodesk")\n',
        "certificates": "Signer #1 certificate DN: C=US, O=Android, CN=Android Debug\n",
        "files": [cp.APK_LIBRARY, cp.APK_UPDATE, "res/a.xml", "res/b.png"],
        "images": {"right", "other"},
    }


def replace(key, old, new):
    def change(facts):
        assert old in facts[key]
        facts[key] = facts[key].replace(old, new)

    return change


def put(*path_and_value):
    *path, key, value = path_and_value

    def change(facts):
        for part in path:
            facts = facts[part]
        facts[key] = value

    return change


def add_file(name):
    return lambda facts: facts["files"].append(name)


def drop_file(name):
    return lambda facts: facts["files"].remove(name)


class PackageTests(unittest.TestCase):
    def check(self, check, facts, expected, cases):
        good = check(facts, VERSION, expected)
        self.assertEqual(good.errors, [])
        failed = set()
        for what, change in cases:
            with self.subTest(what=what):
                wrong = copy.deepcopy(facts)
                change(wrong)
                errors = [error for error in check(wrong, VERSION, expected).errors if error.startswith(f"{what}: ")]
                self.assertTrue(errors, "the check did not fail")
                failed.add(what)
        self.assertEqual(set(good.passed) - failed, set(), "checks without a case that fails")

    def test_deb(self):
        def text(key, old, new):
            def change(facts):
                assert old in facts["texts"][key]
                facts["texts"][key] = facts["texts"][key].replace(old, new)

            return change

        self.check(cp.check_deb, deb(), {path: "right" for path in cp.DEB_ICONS}, [
            ("package name", put("package", "rustdesk")),
            ("package version", put("version", "1.2.2")),
            ("required files", drop_file(cp.DEB_FILES[0])),
            ("no path with an old name", add_file("usr/share/proteodesk/lib/librustdesk.so")),
            ("no path without the own name", add_file("usr/bin/other")),
            ("no old name in the control and desktop files", put("scripts", "prerm", "systemctl stop rustdesk")),
            ("desktop file: name", text("desktop", "Name=ProteoDesk", "Name=Other")),
            ("desktop file: command", text("desktop", "Exec=proteodesk", "Exec=other")),
            ("desktop file: icon", text("desktop", "Icon=proteodesk", "Icon=other")),
            ("link file: name", text("link", "Name=ProteoDesk", "Name=Other")),
            ("link file: command", text("link", "Exec=proteodesk", "Exec=other")),
            ("link file: icon", text("link", "Icon=proteodesk", "Icon=other")),
            ("scheme", text("link", "x-scheme-handler/proteodesk", "x-scheme-handler/other")),
            ("service: command", text("service", "/usr/bin/proteodesk", "/usr/bin/other")),
            ("service: description", text("service", "Description=ProteoDesk", "Description=Other")),
            ("icons", put("icons", next(iter(cp.DEB_ICONS)), "wrong")),
        ])

    def test_app(self):
        self.check(cp.check_app, app(), "right", [
            ("bundle", put("bundle", "RustDesk.app")),
            ("name", put("info", "CFBundleName", "Other")),
            ("program", put("info", "CFBundleExecutable", "Other")),
            ("identifier", put("info", "CFBundleIdentifier", "com.carriez.rustdesk")),
            ("version", put("info", "CFBundleShortVersionString", "1.2.2")),
            ("version that the program reports", put("reported", "")),
            ("scheme", put("info", "CFBundleURLTypes", [{"CFBundleURLSchemes": ["proteodesk", "rustdesk"]}])),
            ("icon name", put("info", "CFBundleIconFile", "Other.icns")),
            ("icon", put("icon", "wrong")),
            ("required files", drop_file("Contents/MacOS/service")),
            ("no path with an old name", add_file("Contents/Frameworks/liblibrustdesk.dylib")),
            ("no old name in Info.plist", put("info", "Other", "com.carriez")),
        ])

    def test_apk(self):
        self.check(cp.check_apk, apk(), {"mdpi/ic_launcher.png": "right"}, [
            ("application ID and version", replace("badging", f"name='{cp.IDENTIFIER}' ", "name='com.other' ")),
            ("application ID and version", replace("badging", VERSION, "1.2.2")),
            ("label", replace("badging", "label-de:'ProteoDesk'", "label-de:'Other'")),
            ("start activity", replace("badging", ".MainActivity", ".Other")),
            ("icon of the application is in the package", drop_file("res/a.xml")),
            ("icon has the pixels of the source", put("images", {"other"})),
            ("scheme", replace("manifest", '"proteodesk"', '"other"')),
            ("no old name in the manifest", put("manifest", 'android:scheme(0x0)="proteodesk"\nrustdesk')),
            ("no old name in the badging", replace("badging", "x='1'", "x='flutter_hbb'")),
            ("native library", drop_file(cp.APK_LIBRARY)),
            ("check of updates", drop_file(cp.APK_UPDATE)),
            ("no path with an old name", add_file("lib/arm64-v8a/librustdesk.so")),
            ("signed with the debug key", put("certificates", "CN=Release")),
        ])


if __name__ == "__main__":
    unittest.main()
