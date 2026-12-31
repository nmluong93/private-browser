#!/usr/bin/env python3
"""Tests for prepare.py. Run: python3 tools/lists/test_prepare.py"""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import prepare  # noqa: E402


class Prepare(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)

    def rules(self, text, **others):
        (self.dir / "list.txt").write_text(text, encoding="utf-8")
        for name, content in others.items():
            (self.dir / f"{name}.txt").write_text(content, encoding="utf-8")
        return prepare.prepare(self.dir / "list.txt").splitlines()

    def test_conditions_follow_what_the_app_is(self):
        for expression, expected in {
            "env_firefox": True,
            "!env_firefox": False,
            "env_chromium": False,
            "env_mobile && env_firefox": True,
            "env_chromium || env_mobile": True,
            "!(env_chromium || env_safari)": True,
            "(ext_ublock || adguard)": False,
            "env_mobile || env_firefox && nothing": True,
            "something_new": False,
        }.items():
            self.assertIs(prepare.evaluate(expression), expected, expression)

    def test_unreadable_conditions_stop_the_build(self):
        for bad in ["", "&&", "a &&", "(a", "a b", "a & b", "a)"]:
            with self.assertRaises(prepare.ListError, msg=bad):
                prepare.evaluate(bad)

    def test_only_the_matching_branch_is_kept(self):
        self.assertEqual(
            self.rules(
                "||a^\n!#if env_mobile\n||b^\n!#if env_chromium\n||c^\n!#else\n||d^\n"
                "!#endif\n!#else\n||e^\n!#if env_firefox\n||f^\n!#endif\n!#endif\n||g^\n"
            ),
            ["||a^", "||b^", "||d^", "||g^"],
        )

    def test_unbalanced_blocks_stop_the_build(self):
        for bad in ["||a^\n!#if env_mobile", "||a^\n!#endif", "||a^\n!#else"]:
            with self.assertRaises(prepare.ListError, msg=bad):
                self.rules(bad)

    def test_includes_are_inserted_only_in_a_used_branch(self):
        text = "||a^\n!#include more.txt\n!#if env_chromium\n!#include missing.txt\n!#endif"
        self.assertEqual(self.rules(text, more="! note\n||b^"), ["||a^", "||b^"])

    def test_includes_stay_in_the_folder_and_end(self):
        for bad in ["../secret.txt", "/etc/passwd", "a\\b.txt"]:
            with self.assertRaises(prepare.ListError, msg=bad):
                self.rules(f"||a^\n!#include {bad}")
        with self.assertRaises(prepare.ListError):
            self.rules("||a^\n!#include list.txt")

    def test_the_title_and_license_stay_and_other_comments_go(self):
        self.assertEqual(
            self.rules("! Title: T\n! License: L\n||a^\n! why\n||b^\n||a^"),
            ["! Title: T", "! License: L", "||a^", "||b^"],
        )

    def test_rules_the_app_cannot_use_are_left_out(self):
        self.assertEqual(
            self.rules("a.com##+js(x)\na.com#@#+js(x)\na.com##^script\na.com#%#//scriptlet('x')\na.com##.ad\n###ad"),
            ["a.com##.ad", "###ad"],
        )

    def test_denyallow_becomes_a_condition_adblock_reads(self):
        self.assertEqual(
            self.rules("*$script,denyallow=a.com|b.com,domain=c.com\n||x^$to=y.com\n##.a,denyallow=b"),
            ["*$script,to=~a.com|~b.com,domain=c.com", "||x^$to=y.com", "##.a,denyallow=b"],
        )

    def test_a_list_without_rules_stops_the_build(self):
        with self.assertRaises(prepare.ListError):
            self.rules("! Title: T\n!#if env_chromium\n||a^\n!#endif")


if __name__ == "__main__":
    unittest.main()
