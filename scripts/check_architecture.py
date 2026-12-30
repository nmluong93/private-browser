#!/usr/bin/env python3
"""Fail if the core's crate dependency graph breaks the architecture rules.

The allowed edges below mirror CLAUDE.md. Adding an edge requires an ADR in
docs/adr/ and an update here, so the change is visible in review.

Run from anywhere: python3 scripts/check_architecture.py
"""

import json
import subprocess
import sys
from pathlib import Path

CORE = Path(__file__).resolve().parent.parent / "core"

# crate -> crates of ours it may depend on (normal dependencies only).
ALLOWED = {
    "pb-ffi": {"pb-api"},
    "pb-api": {"pb-state", "pb-shields", "pb-privacy", "pb-data", "pb-media", "pb-ports"},
    "pb-state": {"pb-ports"},
    "pb-shields": {"pb-ports"},
    "pb-data": {"pb-ports"},
    "pb-privacy": set(),
    "pb-media": set(),
    "pb-ports": set(),
}


def main() -> int:
    meta = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=CORE
        )
    )
    ours = {p["name"] for p in meta["packages"]}
    errors = []

    unknown = ours - ALLOWED.keys()
    for name in sorted(unknown):
        errors.append(f"{name}: new crate is not in ALLOWED; add it with an ADR")

    for pkg in meta["packages"]:
        name = pkg["name"]
        for dep in pkg["dependencies"]:
            if dep["name"] not in ours or dep.get("kind") == "dev":
                continue
            if dep["name"] not in ALLOWED.get(name, set()):
                errors.append(f"{name} -> {dep['name']}: dependency edge not allowed")

    for err in errors:
        print(f"architecture: {err}", file=sys.stderr)
    if not errors:
        print(f"architecture: OK ({len(ours)} crates)")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
