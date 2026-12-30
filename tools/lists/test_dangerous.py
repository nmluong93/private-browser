#!/usr/bin/env python3
"""Tests for dangerous.py. Run: python3 tools/lists/test_dangerous.py"""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import dangerous  # noqa: E402


class Dangerous(unittest.TestCase):
    def test_writes_the_bytes_the_core_reads(self):
        # The same entry as in core/shields/src/dangerous.rs.
        self.assertEqual(
            dangerous.encode({"example.com"}), b"PBSITES1" + bytes.fromhex("a379a6f6eeafb9a5")
        )

    def test_entries_are_sorted_and_unique(self):
        body = dangerous.encode({f"s{i}.test" for i in range(500)})[8:]
        entries = [body[i : i + 8] for i in range(0, len(body), 8)]
        self.assertEqual(entries, sorted(set(entries)))
        self.assertEqual(len(entries), 500)

    def test_comments_and_things_that_are_no_domain_are_left_out(self):
        text = "# Title: x\n\nWWW.Evil.Example.\n||ads.example^\nno-dot\na b.example\n192.0.2.7\n"
        self.assertEqual(
            dangerous.domains(text), {"evil.example", "192.0.2.7", dangerous.TEST_SITE}
        )

    def test_www_stays_where_it_is_part_of_the_name(self):
        self.assertIn("www.example", dangerous.domains("www.example\n"))

    def test_a_big_site_is_never_listed_but_pages_hosted_there_can_be(self):
        names = dangerous.domains("google.com\nevil.google.com\n")
        self.assertNotIn("google.com", names)
        self.assertIn("evil.google.com", names)

    def test_a_list_of_the_wrong_size_stops_the_build(self):
        with tempfile.TemporaryDirectory() as folder:
            source, output = Path(folder, "in.txt"), Path(folder, "out.bin")
            source.write_text("evil.example\n", encoding="utf-8")
            with self.assertRaises(dangerous.ListError):
                dangerous.main(source, output)
            self.assertFalse(output.exists())


if __name__ == "__main__":
    unittest.main()
