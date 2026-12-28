#!/usr/bin/env python3
"""Tests for check_bench_budgets.py. Run: python3 scripts/test_check_bench_budgets.py"""

from __future__ import annotations

import io
import json
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_bench_budgets as cbb  # noqa: E402


def write_result(root: Path, name: str, median_ns: float, group: str | None = None) -> None:
    base = root / group / name if group else root / name
    (base / "new").mkdir(parents=True)
    (base / "new" / "estimates.json").write_text(
        json.dumps({"median": {"point_estimate": median_ns}}), encoding="utf-8"
    )


class CheckBenchBudgets(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.criterion = self.root / "criterion"
        self.budgets = self.root / "budgets.toml"

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def run_check(self, budgets: str) -> tuple[int, str]:
        self.budgets.write_text(budgets, encoding="utf-8")
        out = io.StringIO()
        with redirect_stdout(out):
            code = cbb.main(["--criterion", str(self.criterion), "--budgets", str(self.budgets)])
        return code, out.getvalue()

    def test_results_under_budget_pass(self) -> None:
        write_result(self.criterion, "fast", 50)
        write_result(self.criterion, "slow", 9_000_000, group="build")
        code, out = self.run_check(
            "[benchmarks.fast]\nbudget_ns = 100\n[benchmarks.slow]\nbudget_ns = 10_000_000\n"
        )
        self.assertEqual(code, 0, out)
        self.assertIn("OK (2 benchmarks)", out)

    def test_a_result_over_budget_fails(self) -> None:
        write_result(self.criterion, "fast", 150)
        code, out = self.run_check("[benchmarks.fast]\nbudget_ns = 100\n")
        self.assertEqual(code, 1)
        self.assertIn("FAIL fast: 150 ns is over its budget of 100 ns", out)

    def test_a_benchmark_without_a_budget_fails(self) -> None:
        write_result(self.criterion, "new_path", 10)
        write_result(self.criterion, "fast", 10)
        code, out = self.run_check("[benchmarks.fast]\nbudget_ns = 100\n")
        self.assertEqual(code, 1)
        self.assertIn("new_path: no budget", out)

    def test_a_budget_without_a_result_fails(self) -> None:
        write_result(self.criterion, "fast", 10)
        code, out = self.run_check(
            "[benchmarks.fast]\nbudget_ns = 100\n[benchmarks.gone]\nbudget_ns = 100\n"
        )
        self.assertEqual(code, 1)
        self.assertIn("gone: budgeted but no result", out)

    def test_bad_budgets_are_an_error_not_a_pass(self) -> None:
        write_result(self.criterion, "fast", 10)
        code, _ = self.run_check("[benchmarks.fast]\nbudget_ns = -1\n")
        self.assertEqual(code, 2)
        code, _ = self.run_check("not toml [")
        self.assertEqual(code, 2)
        code, _ = self.run_check("[benchmarks]\nfast = 5\n")
        self.assertEqual(code, 2)

    def test_no_results_or_no_budgets_never_pass(self) -> None:
        self.criterion.mkdir()
        code, _ = self.run_check("[benchmarks.fast]\nbudget_ns = 100\n")
        self.assertEqual(code, 2)
        write_result(self.criterion, "fast", 10)
        code, _ = self.run_check("")
        self.assertEqual(code, 2)

    def test_a_nan_median_is_an_error(self) -> None:
        base = self.criterion / "fast" / "new"
        base.mkdir(parents=True)
        (base / "estimates.json").write_text('{"median": {"point_estimate": NaN}}')
        code, _ = self.run_check("[benchmarks.fast]\nbudget_ns = 100\n")
        self.assertEqual(code, 2)

    def test_the_same_name_in_two_groups_is_an_error(self) -> None:
        write_result(self.criterion, "dup", 10, group="a")
        write_result(self.criterion, "dup", 10, group="b")
        code, _ = self.run_check("[benchmarks.dup]\nbudget_ns = 100\n")
        self.assertEqual(code, 2)

    def test_the_repository_budgets_file_is_valid(self) -> None:
        budgets = cbb.load_budgets(cbb.DEFAULT_BUDGETS)
        self.assertGreaterEqual(len(budgets), 16)

    def test_every_benchmark_in_the_code_has_a_budget(self) -> None:
        import re

        budgets = cbb.load_budgets(cbb.DEFAULT_BUDGETS)
        names = set()
        for bench in (cbb.ROOT / "core").glob("*/benches/*.rs"):
            names |= set(re.findall(r'bench_function\(\s*"([^"]+)"', bench.read_text()))
        self.assertTrue(names)
        self.assertEqual(sorted(names - budgets.keys()), [], "benchmarks without a budget")
        self.assertEqual(sorted(budgets.keys() - names), [], "budgets for benchmarks that no longer exist")

    def test_times_are_shown_in_readable_units(self) -> None:
        self.assertEqual(cbb.fmt(42), "42 ns")
        self.assertEqual(cbb.fmt(1_500), "1.50 µs")
        self.assertEqual(cbb.fmt(2_000_000), "2.00 ms")


if __name__ == "__main__":
    unittest.main()
