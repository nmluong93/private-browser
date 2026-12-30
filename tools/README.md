# tools

- `perf/budgets.toml`: time budgets for every core benchmark, checked by
  `scripts/check_bench_budgets.py` after `cargo bench` (tests:
  `scripts/test_check_bench_budgets.py`).

- `lists/prepare.py`: turns the downloaded filter lists into the ones in the
  Android app: resolves `!#if` and `!#include`, leaves out what the app
  cannot use (ADR 0030; tests: `lists/test_prepare.py`). Called by
  `scripts/fetch-filter-lists.sh`.

Planned: the filter-list builder (download, verify, sign bundles) and
on-device startup and memory measurements for the shells.
