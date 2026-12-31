# 0033. Weekly security updates and one signing key

- Status: Accepted
- Date: 2026-12-30

## Context

The app carries its own browser engine, so a hole in Gecko stays open until
the app is updated (ADR 0029). Nothing looked for such updates. CI also signed
each build with a new throwaway key, and Android refuses an update signed with
another key: people had to uninstall the app and lose their bookmarks.

## Decision

- **A workflow looks once a week** (`weekly-update.yml`,
  `tools/updates/check.py`) and opens or refreshes one pull request:
  - GeckoView moves to Mozilla's newest release every time, since nearly
    every release fixes security problems.
  - Rust crates and Android libraries move only when osv.dev knows a problem
    in the version we ship and a fix exists. A problem without a usable fix
    is named in the pull request.
  - The list of dangerous sites (ADR 0032) moves to the newest. If no source
    of it answers, the rest is still proposed, and the workflow fails so that
    somebody notices.
- **A person merges it.** GitHub starts no code review for it, and the pull
  request says so. The emulator tests run on the branch first. An
  update that breaks the browser must not reach people by itself.
- **The job that runs new code cannot write.** Building with new versions
  runs their code, so that job has read access only and hands over a patch. A
  second job applies it, only to the five files such an update changes.
  Read access does not stop it from writing to the Actions cache, so what gets
  signed is built by a job of its own that uses no cache.
- **One permanent key signs what people install.** The `sign` job in
  `android.yml` runs on main after all tests. It builds nothing, so no
  dependency's code runs where the key is.
  - The key is a secret of the GitHub environment `release`, which should be
    limited to main. Without it the job warns and signs nothing.
  - `shells/android/release-certificate.sha256` names the certificate, which
    is public. The job refuses any other key.
  - The version code comes from the workflow's run number, so each build is
    newer than the one before.
- **The app does not look for updates itself.** It would be a new request, and
  a store does it better.

## Alternatives considered

- **Dependabot.** It does not refresh Gradle's checksums for the whole build
  or move the list, and its pull requests would come one by one.
- **Merging by itself when tests pass.** Faster, but every new dependency
  version would reach people unseen.

## Consequences

- Whoever has the key can publish an update that phones accept, and if it is
  lost, no phone accepts another one. It needs a backup outside GitHub.
- Moving to the permanent key needs one last uninstall.
- People still install each version by hand until the app is in a store.
- Up to a week, plus the time to merge, passes before a fix is offered. The
  workflow can be started by hand for an urgent one.
- `android.yml` must keep its file name: a new workflow counts runs from 1,
  and phones refuse a lower version code.
