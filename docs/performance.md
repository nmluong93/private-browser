# Performance and memory budgets and checklist

The rules in `CLAUDE.md` are the summary. This is the checklist the
`code-reviewer` agent and human reviewers apply to PRs that touch hot paths,
startup, tabs, storage, filter lists, FFI or shell UI.

## Budgets

Proposed targets from the plan, to be confirmed against Safari and Firefox on
the same devices in Phase 0 and enforced in CI from Phase 1. A regression over
10% fails CI once the harness exists.

| Budget | iOS | macOS | Android |
| --- | --- | --- | --- |
| Download size | < 25 MB | < 25 MB | < 90 MB (engine included) |
| Cold start to usable address bar | < 400 ms | < 300 ms | < 800 ms (mid-range phone) |
| Shell memory, 1 idle tab (excluding page content) | < 60 MB | < 80 MB | < 120 MB |
| Filter rule compile | background only, never at launch | same | same |
| Scrolling | 60 fps, 120 on ProMotion | same | 60 fps on mid-range |

Core-level targets (checked with benchmarks in each crate's `benches/`).
Every benchmark has a time budget in `tools/perf/budgets.toml`, about 3x
its measured median, and `scripts/check_bench_budgets.py` fails when one
is over budget, has no budget, or no longer runs. CI runs it in the
"Performance budgets" job; locally:

```sh
cd core && rm -rf target/criterion && cargo bench -p pb-api -p pb-data -p pb-shields \
  --bench core --bench data --bench shields
python3 ../scripts/check_bench_budgets.py
```

- Request match decision: well under 0.1 ms per request, zero heap
  allocations on the match path.
- `prepare_navigation`: microseconds per URL; at most one allocation for the
  output string.
- `Core::dispatch` for tab commands: O(1) or O(log n) in the number of tabs.

## Checklist

### Startup
- [ ] Nothing new runs before the first frame unless the first frame needs it.
- [ ] New initialization is lazy or on a background task; results are cached.

### Threads
- [ ] No I/O, parsing or compiling on the UI thread; long work reports back
      through state updates.

### Allocation and complexity
- [ ] Hot paths borrow instead of cloning; collections are pre-sized; no
      `format!`/`to_string` in per-request or per-keystroke code.
- [ ] No O(n^2) over tabs, rules, history or bookmarks; per-request and
      per-keystroke lookups are indexed.

### Memory
- [ ] Every new cache, queue or list has a bound and an eviction policy.
- [ ] Large data crosses FFI as ids or diffs, not repeated full copies.
- [ ] Background tabs remain discardable; no strong references keep discarded
      engine views alive.
- [ ] Shell code removes observers/listeners; no retain cycles (Swift) or
      leaked contexts (Android).

### Binary size and dependencies
- [ ] New dependencies are small and justified; binary size impact noted in
      the PR for anything non-trivial. No async runtime without an ADR.

### Battery and network
- [ ] No timers or polling; background work is batched, at most daily, and
      skipped in low-power or metered mode where possible.

### Evidence
- [ ] Changes to a hot path include benchmark numbers before and after
      (`cargo bench -p <crate>`), run on the same machine.
- [ ] Memory-sensitive changes include a test that the bound holds (e.g. a
      cache never exceeds its limit).
