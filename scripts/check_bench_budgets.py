#!/usr/bin/env python3
"""Check Criterion benchmark results against tools/perf/budgets.toml.

Usage: check_bench_budgets.py [--criterion DIR] [--budgets FILE]

Reads each benchmark's median from Criterion's `new/estimates.json` (in
groups too: `DIR/<group>/<name>/new/estimates.json`) and fails if one is
over its budget, if a budgeted benchmark has no result, or if a benchmark
ran without a budget (every hot path must have one). No results, no
budgets or an invalid median are errors, never a pass. Delete
`core/target/criterion` before benching so stale results cannot stand in
for benchmarks that no longer run. Prints one line per benchmark.
"""

from __future__ import annotations

import argparse
import json
import math
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_CRITERION = ROOT / "core" / "target" / "criterion"
DEFAULT_BUDGETS = ROOT / "tools" / "perf" / "budgets.toml"


@dataclass(frozen=True)
class Result:
    name: str
    median_ns: float
    budget_ns: int | None

    @property
    def over(self) -> bool:
        return self.budget_ns is not None and self.median_ns > self.budget_ns


def load_budgets(path: Path) -> dict[str, int]:
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    budgets: dict[str, int] = {}
    if not data.get("benchmarks"):
        raise ValueError("no budgets")
    for name, entry in data.get("benchmarks", {}).items():
        if not isinstance(entry, dict):
            raise ValueError(f"{name}: must be a table with budget_ns")
        budget = entry.get("budget_ns")
        if not isinstance(budget, int) or budget <= 0:
            raise ValueError(f"{name}: budget_ns must be a positive integer")
        budgets[name] = budget
    return budgets


def load_medians(criterion: Path) -> dict[str, float]:
    medians: dict[str, float] = {}
    for estimates in sorted(criterion.glob("**/new/estimates.json")):
        name = estimates.parent.parent.name
        if name in medians:
            raise ValueError(f"benchmark name {name} appears twice")
        data = json.loads(estimates.read_text(encoding="utf-8"))
        median = float(data["median"]["point_estimate"])
        if not math.isfinite(median) or median < 0:
            raise ValueError(f"{name}: median is not a valid time")
        medians[name] = median
    if not medians:
        raise ValueError(f"no results under {criterion}")
    return medians


def check(medians: dict[str, float], budgets: dict[str, int]) -> tuple[list[Result], list[str]]:
    results = [Result(n, m, budgets.get(n)) for n, m in sorted(medians.items())]
    problems = [f"{r.name}: no budget in budgets.toml" for r in results if r.budget_ns is None]
    problems += [f"{n}: budgeted but no result" for n in sorted(budgets) if n not in medians]
    problems += [
        f"{r.name}: {fmt(r.median_ns)} is over its budget of {fmt(r.budget_ns or 0)}"
        for r in results
        if r.over
    ]
    return results, problems


def fmt(ns: float) -> str:
    for unit, scale in (("s", 1e9), ("ms", 1e6), ("µs", 1e3)):
        if ns >= scale:
            return f"{ns / scale:.2f} {unit}"
    return f"{ns:.0f} ns"


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--criterion", type=Path, default=DEFAULT_CRITERION)
    parser.add_argument("--budgets", type=Path, default=DEFAULT_BUDGETS)
    args = parser.parse_args(argv)
    try:
        results, problems = check(load_medians(args.criterion), load_budgets(args.budgets))
    except (OSError, ValueError, KeyError, tomllib.TOMLDecodeError) as e:
        print(f"bench budgets: cannot read results: {e}")
        return 2
    for r in results:
        if r.budget_ns is not None:
            share = 100 * r.median_ns / r.budget_ns
            print(f"{'OVER' if r.over else 'ok  '} {r.name}: {fmt(r.median_ns)} ({share:.0f}% of budget)")
    for p in problems:
        print(f"FAIL {p}")
    if problems:
        return 1
    print(f"bench budgets: OK ({len(results)} benchmarks)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
