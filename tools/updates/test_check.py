#!/usr/bin/env python3
"""Tests for check.py, without a network. Run: python3 tools/updates/test_check.py"""

import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check  # noqa: E402

CATALOG = """[versions]
geckoview = "162.0.20261218144139"
jna = "5.19.1"
[libraries]
jna = { module = "net.java.dev.jna:jna", version.ref = "jna" }
compose = { module = "androidx.compose.material3:material3" }
"""

CLASSPATH = """releaseRuntimeClasspath - Runtime classpath of /release.
+--- org.jetbrains.kotlin:kotlin-stdlib:2.4.0 -> 2.5.0
|    \\--- org.jetbrains:annotations:13.0 -> 23.0.0 (*)
+--- project :adapters
+--- androidx.compose.material3:material3 -> 1.5.0
+--- androidx.core:core:{strictly 1.19.1} -> 1.19.1 (c)
\\--- net.java.dev.jna:jna:5.19.1

(c) - A dependency constraint, not a dependency.
"""


def problem(name, *fixes, ecosystem="crates.io", informational=None, **more):
    events = [{"introduced": "0"}, *[{"fixed": f} for f in fixes]]
    return {
        "id": "RUSTSEC-1",
        "affected": [
            {
                "package": {"ecosystem": ecosystem, "name": name},
                "ranges": [{"type": "SEMVER", "events": events}],
                "database_specific": {"informational": informational},
            }
        ],
        **more,
    }


class Versions(unittest.TestCase):
    def test_versions_sort_by_number(self):
        order = ["99.0.1", "162.0.20261214", "162.0.20261218", "163.0.1"]
        self.assertEqual(sorted(reversed(order), key=check.key), order)
        self.assertLess(check.key("1.2-rc1"), check.key("1.2"))
        self.assertEqual(check.key("1.2.0"), check.key("1.2"))

    def test_the_newest_engine_is_not_the_last_one_listed(self):
        xml = "<metadata><versions><version>162.0.2</version><version>99.0.3</version></versions></metadata>"
        self.assertEqual(check.newest_gecko(xml), "162.0.2")
        with self.assertRaises(check.UpdateError):
            check.newest_gecko("<metadata/>")

    def test_the_lowest_version_that_fixes_everything_wins(self):
        problems = [problem("a", "0.9.9", "1.0.5", "2.0.0"), problem("a", "1.1.0")]
        self.assertEqual(check.fixed_version(problems, "crates.io", "a", "1.0.0"), "1.1.0")

    def test_no_fix_or_a_fix_for_something_else_is_none(self):
        for problems in ([problem("a")], [problem("b", "2.0")], [problem("a", "1.1"), problem("a")]):
            self.assertIsNone(check.fixed_version(problems, "crates.io", "a", "1.0.0"))

    def test_a_version_that_could_break_out_of_a_file_is_refused(self):
        bad = [problem("a", '2.0"\nevil = "1')]
        self.assertIsNone(check.fixed_version(bad, "crates.io", "a", "1.0.0"))


class Files(unittest.TestCase):
    def test_only_the_named_version_moves(self):
        out = check.set_catalog(CATALOG, "geckoview", "163.0.1")
        self.assertEqual(out, CATALOG.replace("162.0.20261218144139", "163.0.1"))
        with self.assertRaises(check.UpdateError):
            check.set_catalog(CATALOG, "missing", "1")

    def test_the_catalog_entry_of_a_library(self):
        self.assertEqual(check.catalog_name(CATALOG, "net.java.dev.jna:jna"), "jna")
        self.assertIsNone(check.catalog_name(CATALOG, "androidx.compose.material3:material3"))

    def test_our_exact_pins_move_and_others_stay(self):
        cargo = 'url = "=2.5.9"\npsl = "=2.1.282"\nadblock = { version = "=0.13.11", x = 1 }\n'
        self.assertIn('url = "=2.6.0"\npsl = "=2.1.282"', check.set_crate_pin(cargo, "url", "2.6.0"))
        self.assertIn('{ version = "=0.14.0", x', check.set_crate_pin(cargo, "adblock", "0.14.0"))
        self.assertEqual(check.set_crate_pin(cargo, "sl", "9"), cargo)

    def test_old_checksums_go_and_others_stay(self):
        part = '      <component group="{0}" name="{1}" version="1">\n         <artifact/>\n      </component>\n'
        keep = part.format("org.mozilla.geckoview", "other") + part.format("a", "geckoview")
        text = part.format("org.mozilla.geckoview", "geckoview") + keep
        self.assertEqual(
            check.forget_checksums(text, "org.mozilla.geckoview", "geckoview"), keep
        )

    def test_reads_gradles_list_with_the_versions_it_chose(self):
        self.assertEqual(
            check.libraries(CLASSPATH),
            [
                ("androidx.compose.material3:material3", "1.5.0"),
                ("androidx.core:core", "1.19.1"),
                ("net.java.dev.jna:jna", "5.19.1"),
                ("org.jetbrains.kotlin:kotlin-stdlib", "2.5.0"),
                ("org.jetbrains:annotations", "23.0.0"),
            ],
        )
        with self.assertRaises(check.UpdateError):
            check.libraries("BUILD FAILED")

    def test_reads_the_real_files(self):
        lock = (check.ROOT / check.LOCK).read_text(encoding="utf-8")
        names = [name for name, _ in check.crates(lock)]
        self.assertIn("adblock", names)
        self.assertNotIn("pb-api", names)
        catalog = (check.ROOT / check.CATALOG).read_text(encoding="utf-8")
        self.assertIn("geckoview", check.catalog_versions(catalog))


class Problems(unittest.TestCase):
    def ask(self, *details):
        answers = {d["id"]: d for d in details}

        def get(url, body=None):
            if body is None:
                return json.dumps(answers[url.rsplit("/", 1)[1]])
            vulns = [{"id": i} for i in answers]
            return json.dumps({"results": [{"vulns": vulns}, {}]})

        return check.known_problems("crates.io", [("a", "1.0.0"), ("b", "1")], get)

    def test_real_problems_count_and_notes_do_not(self):
        real = {**problem("a", "2.0"), "id": "R1"}
        note = {**problem("a", informational="unmaintained"), "id": "R2"}
        gone = {**problem("a", "2.0", withdrawn="2026-01-01"), "id": "R3"}
        self.assertEqual(self.ask(real, note, gone), {("a", "1.0.0"): [real]})
        self.assertEqual(self.ask(note, gone), {})

    def test_a_short_answer_is_an_error_not_good_news(self):
        with self.assertRaises(check.UpdateError):
            check.known_problems("crates.io", [("a", "1")], lambda *_: '{"results": []}')


class Whole(unittest.TestCase):
    def test_a_library_we_cannot_move_is_reported(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / check.CATALOG).parent.mkdir(parents=True)
            (root / check.CATALOG).write_text(CATALOG, encoding="utf-8")
            found = {
                ("net.java.dev.jna:jna", "5.19.1"): [
                    problem("net.java.dev.jna:jna", "5.20.0", ecosystem="Maven")
                ],
                ("a:b", "1"): [problem("a:b", "2", ecosystem="Maven")],
            }
            report = check.Report()
            with mock.patch.object(check, "known_problems", return_value=found):
                check.update_libraries(root, CLASSPATH, report)
            self.assertIn('jna = "5.20.0"', (root / check.CATALOG).read_text(encoding="utf-8"))
            self.assertIn("5.19.1 to 5.20.0", report.text())
            self.assertIn("Needs a person", report.text())
            self.assertEqual(len(report.stuck), 1)

    def test_the_mirror_is_asked_when_the_lists_project_is_gone(self):
        asked = []

        def newest(repo):
            asked.append(repo)
            if "github.com" in repo:
                raise check.subprocess.CalledProcessError(128, "git")
            return "a" * 40

        commit, url, digest = check.newest_sites(newest, lambda _: b"list")
        self.assertEqual(len(asked), 2)
        self.assertEqual(commit, "a" * 40)
        self.assertTrue(url.startswith("https://gitlab.com/hagezi/mirror/-/raw/" + commit))
        self.assertEqual(digest, check.hashlib.sha256(b"list").hexdigest())

    def test_without_any_source_the_list_stays_and_the_rest_goes_on(self):
        def gone(_):
            raise OSError("404")

        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / check.PIN).parent.mkdir(parents=True)
            (root / check.PIN).write_text("old https://a.example/\n", encoding="utf-8")
            report = check.Report()
            check.update_sites(root, report, lambda: check.newest_sites(lambda _: "a" * 40, gone))
            self.assertEqual((root / check.PIN).read_text(encoding="utf-8"), "old https://a.example/\n")
            self.assertTrue(report.sites_missing)
            self.assertIn("no source of the list answered", report.text())


if __name__ == "__main__":
    unittest.main()
