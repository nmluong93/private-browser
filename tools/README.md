# tools

- `perf/budgets.toml`: time budgets for every core benchmark, checked by
  `scripts/check_bench_budgets.py` after `cargo bench` (tests:
  `scripts/test_check_bench_budgets.py`).

- `lists/prepare.py`: turns the downloaded filter lists into the ones in the
  Android app: resolves `!#if` and `!#include`, leaves out what the app
  cannot use (ADR 0030; tests: `lists/test_prepare.py`). Called by
  `scripts/fetch-filter-lists.sh`.

- `lists/dangerous.py`: turns the list of phishing and malware sites named in
  `lists/dangerous-sites.pin` into the app's format (ADR 0032; tests:
  `lists/test_dangerous.py`). Called by `scripts/fetch-dangerous-sites.sh`.
- `updates/check.py`: looks for security updates to what ships in the app
  (ADR 0033; tests: `updates/test_check.py`). Run weekly by
  `.github/workflows/weekly-update.yml`.

Planned: the filter-list builder (download, verify, sign bundles) and
on-device startup and memory measurements for the shells.
