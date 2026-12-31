#!/usr/bin/env python3
"""Look for security updates to what ships in the app, and apply them.

Usage: check.py <classpath.txt> <report.md>

`classpath.txt` is Gradle's list of the libraries in the Android app
(`:app:dependencies --configuration releaseRuntimeClasspath`). Run weekly by
.github/workflows/weekly-update.yml, which turns the edits into a pull
request (ADR 0033). Three things are looked at:

- GeckoView: always moves to Mozilla's newest release, because nearly every
  one fixes security problems.
- Rust crates and Android libraries: move only when the version in the app
  has a known problem (osv.dev) and a fixed version exists.
- The list of phishing and malware sites: always moves to the newest.

Only names and versions of public packages are sent anywhere.
"""

import hashlib
import json
import os
import re
import subprocess
import sys
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CATALOG = "shells/android/gradle/libs.versions.toml"
METADATA = "shells/android/gradle/verification-metadata.xml"
CARGO = "core/Cargo.toml"
LOCK = "core/Cargo.lock"
PIN = "tools/lists/dangerous-sites.pin"

GECKO = "https://maven.mozilla.org/maven2/org/mozilla/geckoview/geckoview/maven-metadata.xml"
OSV = "https://api.osv.dev/v1"
# The list's own project, then its author's mirror: either can be down.
SITES = (
    (
        "https://github.com/hagezi/dns-blocklists",
        "https://raw.githubusercontent.com/hagezi/dns-blocklists/{}/wildcard/tif.medium-onlydomains.txt",
    ),
    (
        "https://gitlab.com/hagezi/mirror",
        "https://gitlab.com/hagezi/mirror/-/raw/{}/dns-blocklists/wildcard/tif.medium-onlydomains.txt",
    ),
)

MAX_BYTES = 50_000_000
VERSION = re.compile(r"\d+(\.\d+)*")
COMMIT = re.compile(r"[0-9a-f]{40}")


class UpdateError(Exception):
    """The check could not run. Nothing should be proposed."""


def fetch(url, body=None):
    data = None if body is None else json.dumps(body).encode()
    headers = {"User-Agent": "weekly-update"}
    if data is not None:
        headers["Content-Type"] = "application/json"
    request = urllib.request.Request(url, data=data, headers=headers)
    with urllib.request.urlopen(request, timeout=60) as answer:
        content = answer.read(MAX_BYTES + 1)
    if len(content) > MAX_BYTES:
        raise UpdateError(f"too large: {url}")
    return content


def newest_commit(repo):
    out = subprocess.run(
        ["git", "ls-remote", repo, "refs/heads/main"],
        check=True, capture_output=True, text=True, timeout=60,
        # A repository that is gone asks for a password.
        env={**os.environ, "GIT_TERMINAL_PROMPT": "0"},
    ).stdout
    commit = out.split("\t")[0]
    if not COMMIT.fullmatch(commit):
        raise UpdateError(f"no newest revision for {repo}")
    return commit


def key(version):
    """Sorts plain versions. A pre-release (`1.2-rc1`) comes before `1.2`."""
    numbers = VERSION.match(version)
    if not numbers:
        return ((), 0)
    parts = [int(n) for n in numbers.group().split(".")]
    while parts and parts[-1] == 0:
        parts.pop()
    rest = version[numbers.end() :].split("+")[0]
    return (tuple(parts), 0 if rest.startswith("-") else 1)


# ---- GeckoView


def newest_gecko(metadata):
    versions = [v.text or "" for v in ET.fromstring(metadata).iter("version")]
    versions = [v for v in versions if VERSION.fullmatch(v)]
    if not versions:
        raise UpdateError("no GeckoView versions")
    return max(versions, key=key)


def catalog_versions(catalog):
    return dict(re.findall(r'^([A-Za-z][\w-]*) = "([^"]+)"$', catalog, re.M))


def set_catalog(catalog, name, version):
    pattern = re.compile(rf'^({re.escape(name)} = ")[^"]+(")$', re.M)
    changed, count = pattern.subn(rf"\g<1>{version}\g<2>", catalog)
    if count != 1:
        raise UpdateError(f"{name} is not in the version catalog once")
    return changed


def forget_checksums(metadata, group, name):
    """Drop the old checksums of one library; Gradle writes the new ones."""
    pattern = re.compile(
        rf' *<component group="{re.escape(group)}" name="{re.escape(name)}" '
        r'version="[^"]*">.*?</component>\n',
        re.S,
    )
    return pattern.sub("", metadata)


# ---- known problems


def crates(lock):
    """(name, version) of every crate from crates.io."""
    found = []
    for block in lock.split("[[package]]")[1:]:
        fields = dict(re.findall(r'^(name|version|source) = "([^"]+)"$', block, re.M))
        if fields.get("source", "").startswith("registry+"):
            found.append((fields["name"], fields["version"]))
    if not found:
        raise UpdateError("no crates in the lockfile")
    return found


def libraries(classpath):
    """(group:name, version) of every library Gradle resolved."""
    line = re.compile(
        r"[+\\]--- ([\w.-]+:[\w.-]+)(?::([\w.+-]+))?(?::\{[^}]*\})?(?: -> ([\w.+-]+))?(?: \([*c]\))?\s*$"
    )
    found = set()
    for text in classpath.splitlines():
        match = line.search(text)
        if match and (match[3] or match[2]):
            found.add((match[1], match[3] or match[2]))
    if not found:
        raise UpdateError("no libraries in Gradle's list")
    return sorted(found)


def known_problems(ecosystem, packages, get=fetch):
    """{(name, version): [problem]} from osv.dev."""
    problems = {}
    queries = [
        {"package": {"ecosystem": ecosystem, "name": name}, "version": version}
        for name, version in packages
    ]
    for start in range(0, len(queries), 500):
        batch = queries[start : start + 500]
        results = json.loads(get(f"{OSV}/querybatch", {"queries": batch}))["results"]
        if len(results) != len(batch):
            raise UpdateError("osv.dev left out an answer")
        for package, result in zip(packages[start : start + 500], results):
            # Enough to act on: a second page only adds more problems.
            ids = [v["id"] for v in (result or {}).get("vulns", [])]
            details = [json.loads(get(f"{OSV}/vulns/{i}")) for i in ids]
            details = [d for d in details if counts(d, ecosystem, package[0])]
            if details:
                problems[package] = details
    return problems


def affected(problem, ecosystem, name):
    for entry in problem.get("affected", []):
        package = entry.get("package", {})
        if package.get("ecosystem") == ecosystem and package.get("name") == name:
            yield entry


def counts(problem, ecosystem, name):
    """Not withdrawn, and more than a note such as "unmaintained"."""
    if problem.get("withdrawn"):
        return False
    entries = list(affected(problem, ecosystem, name))
    return not entries or any(
        not (e.get("database_specific") or {}).get("informational") for e in entries
    )


def fixed_version(problems, ecosystem, name, current):
    """The lowest version that fixes every problem, or None."""
    wanted = []
    for problem in problems:
        fixes = [
            event["fixed"]
            for entry in affected(problem, ecosystem, name)
            for r in entry.get("ranges", [])
            if r.get("type") != "GIT"
            for event in r.get("events", [])
            if VERSION.match(event.get("fixed", "")) and key(event["fixed"]) > key(current)
        ]
        if not fixes:
            return None
        wanted.append(min(fixes, key=key))
    best = max(wanted, key=key)
    # It goes into files and command lines.
    return best if re.fullmatch(r"[\w.+-]+", best) else None


def set_crate_pin(cargo, name, version):
    """Move our own exact pin, if we have one for this crate."""
    pattern = re.compile(rf'^({re.escape(name)} = (?:\{{ version = )?"=)[^"]+(")', re.M)
    return pattern.sub(rf"\g<1>{version}\g<2>", cargo)


def catalog_name(catalog, module):
    """The version entry in the catalog for `group:name`, or None."""
    match = re.search(
        rf'module = "{re.escape(module)}", version\.ref = "([^"]+)"', catalog
    )
    return match and match[1]


# ---- the whole check


class Report:
    def __init__(self):
        self.updated, self.stuck, self.sites = [], [], None
        self.sites_missing = False

    def problem(self, name, version, fix, problems):
        ids = ", ".join(sorted(re.sub(r"[^\w-]", "", p["id"]) for p in problems))
        if fix:
            self.updated.append(f"`{name}` {version} to {fix}, which fixes {ids}")
        else:
            self.stuck.append(f"`{name}` {version} has {ids}")

    def text(self):
        out = ["## What and why", ""]
        out.append(
            "The weekly check for security updates (ADR 0033). "
            "Merging this builds a new version of the app."
        )
        if self.updated:
            out += ["", "**Updated**", "", *[f"- {u}" for u in self.updated]]
        if self.sites:
            out += ["", f"**Dangerous sites:** the newest list, revision `{self.sites[:12]}`."]
        if self.sites_missing:
            out += ["", "**Dangerous sites:** no source of the list answered, so it stays as it was."]
        if self.stuck:
            out += ["", "**Needs a person.** These have a known problem and no update that this check can make:"]
            out += ["", *[f"- {s}" for s in self.stuck]]
        out += [
            "", "## Tests", "",
            "The Android and CI workflows run on this branch. Merge only when both are green.",
            "", "GitHub starts no code review for this pull request by itself. Ask Claude to "
            "review it before merging, the changed checksums and lockfile above all.",
        ]
        return "\n".join(out) + "\n"


def update_gecko(root, report):
    path = root / CATALOG
    catalog = path.read_text(encoding="utf-8")
    current = catalog_versions(catalog)["geckoview"]
    newest = newest_gecko(fetch(GECKO))
    if key(newest) <= key(current):
        return
    path.write_text(set_catalog(catalog, "geckoview", newest), encoding="utf-8")
    checksums = root / METADATA
    old = checksums.read_text(encoding="utf-8")
    checksums.write_text(
        forget_checksums(old, "org.mozilla.geckoview", "geckoview"), encoding="utf-8"
    )
    report.updated.append(f"The browser engine, GeckoView, {current} to {newest}")


def update_crates(root, report):
    packages = crates((root / LOCK).read_text(encoding="utf-8"))
    for (name, version), problems in known_problems("crates.io", packages).items():
        fix = fixed_version(problems, "crates.io", name, version)
        if fix:
            manifest = root / CARGO
            before = manifest.read_text(encoding="utf-8")
            manifest.write_text(set_crate_pin(before, name, fix), encoding="utf-8")
            done = subprocess.run(
                ["cargo", "update", "-p", f"{name}@{version}", "--precise", fix],
                cwd=root / "core", capture_output=True,
            )
            if done.returncode != 0:
                # Another crate holds the old version.
                manifest.write_text(before, encoding="utf-8")
                fix = None
        report.problem(name, version, fix, problems)


def update_libraries(root, classpath, report):
    packages = libraries(classpath)
    for (module, version), problems in known_problems("Maven", packages).items():
        path = root / CATALOG
        catalog = path.read_text(encoding="utf-8")
        entry = catalog_name(catalog, module)
        fix = entry and fixed_version(problems, "Maven", module, version)
        if fix:
            path.write_text(set_catalog(catalog, entry, fix), encoding="utf-8")
        report.problem(module, version, fix, problems)


def newest_sites(newest=newest_commit, get=fetch):
    """(revision, address, SHA-256) from the first source that answers, or None."""
    for repo, address in SITES:
        try:
            commit = newest(repo)
            url = address.format(commit)
            return commit, url, hashlib.sha256(get(url)).hexdigest()
        except (UpdateError, OSError, subprocess.SubprocessError) as error:
            print(f"{repo}: {type(error).__name__}", file=sys.stderr)
    return None


def update_sites(root, report, newest=newest_sites):
    path = root / PIN
    found = newest()
    if found is None:
        # The engine's updates must not wait for the list.
        report.sites_missing = True
        return
    commit, url, digest = found
    if path.read_text(encoding="utf-8").split()[0] == digest:
        return
    path.write_text(f"{digest} {url}\n", encoding="utf-8")
    report.sites = commit


def main(classpath, output):
    report = Report()
    update_gecko(ROOT, report)
    update_crates(ROOT, report)
    update_libraries(ROOT, Path(classpath).read_text(encoding="utf-8"), report)
    update_sites(ROOT, report)
    Path(output).write_text(report.text(), encoding="utf-8")
    print(report.text())
    if report.sites_missing:
        # Tells the workflow to fail once the rest is proposed.
        Path(output).with_name("no-list").touch()


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("usage: check.py <classpath.txt> <report.md>")
    try:
        main(*sys.argv[1:])
    except (UpdateError, OSError, KeyError, ValueError, ET.ParseError) as error:
        sys.exit(f"check.py: {type(error).__name__}: {error}")
