#!/usr/bin/env python3
"""Fail on a mention of the original product that mentions.txt does not allow."""

import argparse
import re
import subprocess
import sys
from pathlib import Path

NAMES = re.compile(r"rust[ _-]?desk|carriez|purslane|flutter_hbb", re.IGNORECASE)
LIST = Path(__file__).with_name("mentions.txt")
OPEN = "(open)"


class Rule:
    def __init__(self, reason, path, text):
        self.reason = reason
        self.path = re.compile(path)
        self.text = re.compile(text)
        self.source = f"{path}  {text}"
        self.used = False


def read_rules(lines):
    """A line "# reason" starts a group, "path-regex<two spaces>text-regex" is one rule of it."""
    rules, reason = [], None
    for number, line in enumerate(lines, 1):
        line = line.rstrip("\n")
        if not line:
            continue
        if line.startswith("# "):
            reason = line[2:]
            continue
        path, separator, text = line.partition("  ")
        if not reason or not separator or not text.strip():
            raise ValueError(f"line {number}: expected a reason above and two regular expressions")
        rules.append(Rule(reason, path, text.strip()))
    return rules


def remaining(line, rules):
    for rule in rules:
        line, count = rule.text.subn(" ", line)
        rule.used = rule.used or count > 0
    return NAMES.search(line)


def check(files, rules):
    """Return the errors for (path, content) pairs."""
    errors = []
    for path, content in files:
        own = [rule for rule in rules if rule.path.fullmatch(path)]
        # A path is checked like a line, so a file with an old name needs a reason as well.
        for number, line in enumerate([path, *content.split("\n")]):
            if NAMES.search(line) and remaining(line, own):
                errors.append(f"{path}:{number}: {line.strip()[:160]}")
    for rule in rules:
        if not rule.used and OPEN not in rule.reason:
            errors.append(f"{LIST.name}: this rule matches nothing, remove it: {rule.source}")
    return errors


def tracked_files(root):
    names = subprocess.run(
        ["git", "-C", str(root), "ls-files", "-z"], check=True, capture_output=True
    ).stdout
    for name in names.decode().split("\0"):
        file = root / name
        # A submodule is a directory here: its content belongs to another repository.
        if name and file.is_file():
            yield name, file.read_bytes().decode(errors="replace")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", nargs="?", type=Path, default=LIST.parents[2])
    root = parser.parse_args().root
    errors = check(tracked_files(root), read_rules(LIST.read_text().splitlines()))
    for error in errors:
        print(error)
    if errors:
        print(f"{len(errors)} problems. Use the names of ProteoDesk, or add a rule with its reason to {LIST.name}.")
        return 1
    print("All mentions of the original product are allowed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
