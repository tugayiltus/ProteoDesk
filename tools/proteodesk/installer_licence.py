#!/usr/bin/env python3
"""Writes the text that the Windows installer shows, res/msi/Package/License.rtf, from LICENCE.

With --check it changes nothing and fails when the file does not belong to LICENCE.
"""

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LICENCE = ROOT / "LICENCE"
INSTALLER_TEXT = ROOT / "res/msi/Package/License.rtf"
NOTICE = """ProteoDesk is free software under the GNU Affero General Public License, version 3. The full text follows.

ProteoDesk is a changed version of the RustDesk client. The copyright of each part stays with its authors, see the source code.

Source code: https://github.com/tugayiltus/ProteoDesk
"""
# The lines of the license have up to 80 characters: a small font with a fixed width keeps them whole.
START = r"{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0\fmodern\fcharset0 Courier New;}}\f0\fs14"


def to_rtf(text):
    # RTF needs an escape for other characters. A wrong text is worse than an error.
    text.encode("ascii")
    for character in "\\{}":
        text = text.replace(character, "\\" + character)
    return START + "\n" + "".join(f"{line}\\par\n" for line in text.splitlines()) + "}\n"


def installer_text():
    return to_rtf(NOTICE + "\n" + LICENCE.read_text(encoding="utf-8"))


def main():
    if sys.argv[1:] == ["--check"]:
        if INSTALLER_TEXT.read_text(encoding="ascii") != installer_text():
            sys.exit(f"{INSTALLER_TEXT.relative_to(ROOT)} does not belong to LICENCE: run {Path(__file__).name}")
    elif sys.argv[1:]:
        sys.exit(__doc__)
    else:
        INSTALLER_TEXT.write_bytes(installer_text().encode("ascii"))


if __name__ == "__main__":
    main()
