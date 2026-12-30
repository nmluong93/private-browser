#!/usr/bin/env python3
"""Turn downloaded filter lists into the ones that ship in the Android app.

Usage: prepare.py <source-dir> <output-dir>

The uBlock Origin lists use directives and options that adblock-rust does
not read. This resolves them once, at build time, so the app parses plain
lists and pays nothing for it on the phone:

- `!#include` lines are replaced by the file they name.
- `!#if` blocks are kept or dropped for what this app is (see TOKENS).
- `denyallow=` becomes the same condition written with `to=`.
- Rules the app cannot use, and comments, are left out. The comments at the
  top of each list stay: they carry its title and license.

The output depends only on the input files, whose hashes are pinned in
`scripts/fetch-filter-lists.sh`.
"""

import re
import sys
from pathlib import Path

# Output name -> source file. Lists ending in `-cookies.txt` are used only
# while "hide cookie banners" is on (FilterLists.kt).
LISTS = {
    "easylist.txt": "easylist.txt",
    "easyprivacy.txt": "easyprivacy.txt",
    "easylist-cookies.txt": "easylist-cookies.txt",
    "ublock-filters.txt": "filters.txt",
    "ublock-privacy.txt": "privacy.txt",
    "ublock-badware.txt": "badware.txt",
    "ublock-quick-fixes.txt": "quick-fixes.txt",
    "ublock-unbreak.txt": "unbreak.txt",
    "ublock-cookies.txt": "annoyances-cookies.txt",
    "adguard-mobile.txt": "adguard-mobile.txt",
    "abpvn.txt": "abpvn.txt",
}

# What is true about this app. Any other name is false, so a block for a
# feature nobody has looked at is never used.
TOKENS = {"env_firefox", "env_mobile", "cap_user_stylesheet"}

MAX_DEPTH = 4

IF = re.compile(r"^!#if\s+(.+)$")
INCLUDE = re.compile(r"^!#include\s+(\S+)\s*$")
TOKEN = re.compile(r"\s*(&&|\|\||!|\(|\)|[A-Za-z_][A-Za-z0-9_]*)")

# Scriptlets need a script library the app does not ship (ADR 0012), and
# `##^` rules need the page's HTML before it is parsed. `#%#` is AdGuard's
# scriptlet syntax.
UNUSABLE = re.compile(r"#@?#(\+js\(|\^)|#@?%#")
DENYALLOW = re.compile(r"(?<=[$,])denyallow=([^,]+)")


class ListError(Exception):
    """A list this script cannot read. The build stops."""


def evaluate(expression):
    """Whether an `!#if` expression is true for this app."""
    tokens, at = [], 0
    text = expression.strip()
    while at < len(text):
        match = TOKEN.match(text, at)
        if not match:
            raise ListError(f"cannot read condition: {expression}")
        tokens.append(match.group(1))
        at = match.end()

    def term():
        if not tokens:
            raise ListError(f"cannot read condition: {expression}")
        token = tokens.pop(0)
        if token == "!":
            return not term()
        if token == "(":
            value = either()
            if not tokens or tokens.pop(0) != ")":
                raise ListError(f"cannot read condition: {expression}")
            return value
        if token in (")", "&&", "||"):
            raise ListError(f"cannot read condition: {expression}")
        return token in TOKENS

    def both():
        value = term()
        while tokens and tokens[0] == "&&":
            tokens.pop(0)
            value = term() and value
        return value

    def either():
        value = both()
        while tokens and tokens[0] == "||":
            tokens.pop(0)
            value = both() or value
        return value

    value = either()
    if tokens:
        raise ListError(f"cannot read condition: {expression}")
    return value


def resolve(path, depth=0):
    """The lines of a list with its directives applied."""
    if depth > MAX_DEPTH:
        raise ListError(f"includes nested too deep: {path.name}")
    # One entry per open `!#if`: whether its current branch is used.
    branches = []
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        condition = IF.match(line)
        if condition:
            branches.append(evaluate(condition.group(1)))
        elif line == "!#else":
            if not branches:
                raise ListError(f"!#else without !#if: {path.name}")
            branches[-1] = not branches[-1]
        elif line == "!#endif":
            if not branches:
                raise ListError(f"!#endif without !#if: {path.name}")
            branches.pop()
        elif not all(branches):
            continue
        elif include := INCLUDE.match(line):
            name = include.group(1)
            # Only a file next to this one: never a path out of the folder.
            if "/" in name or "\\" in name:
                raise ListError(f"include outside the list folder: {name}")
            yield from resolve(path.with_name(name), depth + 1)
        else:
            yield line
    if branches:
        raise ListError(f"!#if without !#endif: {path.name}")


def is_comment(line):
    return line.startswith(("!", "[Adblock", "# ")) or line == "#"


def rewrite(rule):
    """The rule as the app can use it, or None to leave it out."""
    if UNUSABLE.search(rule):
        return None
    if "##" in rule or "#@#" in rule or "#?#" in rule:
        return rule
    if "to=" not in rule.replace("denyallow=", ""):
        rule = DENYALLOW.sub(
            lambda m: "to=" + "|".join(f"~{d}" for d in m.group(1).split("|")), rule
        )
    return rule


def prepare(path):
    """The text of one list for the app."""
    header, rules, seen = [], [], set()
    for line in resolve(path):
        if not line:
            continue
        if is_comment(line):
            if not rules:
                header.append(line)
            continue
        rule = rewrite(line)
        if rule is not None and rule not in seen:
            seen.add(rule)
            rules.append(rule)
    if not rules:
        raise ListError(f"no rules: {path.name}")
    return "\n".join(header + rules) + "\n"


def main(source, output):
    source, output = Path(source), Path(output)
    # All of them before any is written: a failure leaves no partial set.
    texts = {name: prepare(source / file) for name, file in LISTS.items()}
    output.mkdir(parents=True, exist_ok=True)
    for old in output.glob("*.txt"):
        if old.name not in texts:
            old.unlink()
    for name, text in texts.items():
        (output / name).write_text(text, encoding="utf-8")
    print(f"filter lists: OK ({len(texts)})")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("usage: prepare.py <source-dir> <output-dir>")
    try:
        main(*sys.argv[1:])
    except (ListError, OSError, UnicodeDecodeError) as error:
        sys.exit(f"prepare.py: {error}")
