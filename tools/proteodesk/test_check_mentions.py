#!/usr/bin/env python3
"""Tests of the check of mentions."""

import unittest

from check_mentions import check, read_rules

RULES = """# Credit
NOTICE  The RustDesk Authors
.*  rustdesk-org
# Later (open)
docs/.+  .+
""".splitlines()
USED = [("NOTICE", "The RustDesk Authors, rustdesk-org")]


class CheckMentions(unittest.TestCase):
    def errors(self, *files):
        return check([*USED, *files], read_rules(RULES))

    def test_allowed_places_pass(self):
        self.assertEqual(self.errors(("docs/a.md", "RustDesk"), ("src/a.rs", "ProteoDesk")), [])

    def test_a_new_mention_fails(self):
        for text in ("RustDesk", "librustdesk", "com.carriez.x", "flutter_hbb", "Rust Desk"):
            self.assertEqual(self.errors(("src/a.rs", f"\n{text}")), [f"src/a.rs:2: {text}"])

    def test_a_mention_beside_an_allowed_one_fails(self):
        self.assertEqual(len(self.errors(("a.toml", "https://github.com/rustdesk-org/rustdesk"))), 1)

    def test_a_rule_counts_for_its_files_only(self):
        self.assertEqual(len(self.errors(("src/NOTICE", "The RustDesk Authors"))), 1)

    def test_a_file_name_is_a_mention(self):
        self.assertEqual(self.errors(("res/rustdesk.png", "")), ["res/rustdesk.png:0: res/rustdesk.png"])

    def test_a_rule_without_a_match_fails_unless_it_is_open(self):
        errors = check([], read_rules(RULES))
        self.assertEqual(len(errors), 2)
        self.assertFalse([error for error in errors if "docs/" in error])

    def test_a_rule_needs_a_reason_and_two_expressions(self):
        for lines in (["a  b"], ["# reason", "a b"], ["# reason", "a  "]):
            with self.assertRaises(ValueError):
                read_rules(lines)


if __name__ == "__main__":
    unittest.main()
