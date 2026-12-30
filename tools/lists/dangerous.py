#!/usr/bin/env python3
"""Turn a list of phishing and malware domains into the app's own format.

Usage: dangerous.py <source.txt> <output.bin>

The output is what `pb_shields::DangerousSites::parse` reads: the bytes
`PBSITES1`, then the first 8 bytes of each domain's SHA-256, in ascending
order (ADR 0032). It depends only on the input, whose hash is pinned in
`tools/lists/dangerous-sites.pin`.
"""

import hashlib
import re
import sys
from pathlib import Path

MAGIC = b"PBSITES1"

# Fewer or more than this means the download is not the list we know.
MIN_SITES = 50_000
MAX_SITES = 1_000_000

DOMAIN = re.compile(r"^(?=.{4,253}$)([a-z0-9_]([a-z0-9_-]{0,61}[a-z0-9_])?\.)+[a-z0-9-]{2,63}$")
IPV4 = re.compile(r"^\d{1,3}(\.\d{1,3}){3}$")

# Always listed, so tests and curious users can see the warning. `.test`
# names never exist (RFC 6761).
TEST_SITE = "dangerous-site.test"

# Sites where a mistake upstream would hurt most people: a listing of the
# whole site is left out. Pages hosted under them can still be listed.
NEVER = frozenset(
    """
    amazon.com apple.com archive.org bing.com bit.ly brave.com chatgpt.com
    claude.ai cloudflare.com discord.com dropbox.com duckduckgo.com ebay.com
    facebook.com github.com gmail.com google.com google.com.vn icloud.com
    instagram.com linkedin.com live.com messenger.com microsoft.com mojeek.com
    momo.vn mozilla.org netflix.com office.com outlook.com paypal.com
    pinterest.com reddit.com shopee.vn spotify.com startpage.com t.me
    techcombank.com telegram.org tiki.vn tiktok.com twitter.com
    vietcombank.com.vn vnexpress.net whatsapp.com wikipedia.org x.com
    yahoo.com youtu.be youtube.com zalo.me zoom.us
    """.split()
)


class ListError(Exception):
    """Not a list this script can use. The build stops."""


def domains(text):
    """The usable domains of a list with one domain per line."""
    found = {TEST_SITE}
    for line in text.splitlines():
        name = line.strip().lower().rstrip(".")
        if not name or name.startswith("#"):
            continue
        # The core looks sites up without `www.`.
        if name.startswith("www.") and name.count(".") > 1:
            name = name[4:]
        if name not in NEVER and (DOMAIN.match(name) or IPV4.match(name)):
            found.add(name)
    return found


def encode(names):
    entries = {hashlib.sha256(name.encode("ascii")).digest()[:8] for name in names}
    return MAGIC + b"".join(sorted(entries))


def main(source, output):
    names = domains(Path(source).read_text(encoding="utf-8"))
    if not MIN_SITES <= len(names) <= MAX_SITES:
        raise ListError(f"{len(names)} sites is not a number to trust")
    output = Path(output)
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_bytes(encode(names))
    print(f"dangerous sites: OK ({len(names)})")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("usage: dangerous.py <source.txt> <output.bin>")
    try:
        main(*sys.argv[1:])
    except (ListError, OSError, UnicodeDecodeError) as error:
        sys.exit(f"dangerous.py: {error}")
