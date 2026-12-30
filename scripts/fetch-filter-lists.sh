#!/usr/bin/env bash
# Download the filter lists that ship inside the apps and make them
# ready (tools/lists/prepare.py).
#
# Usage: scripts/fetch-filter-lists.sh <output-dir>
# Every revision and hash is pinned: a changed file fails the build. To
# update, change a revision, run, and replace the hashes it reports after
# reading the list changes. Signed updates between releases are ADR 0007.
set -euo pipefail

# macOS brings shasum, and a sha256sum that cannot check a hash by itself.
sha256() {
  if command -v shasum >/dev/null; then shasum -a 256 "$1"; else sha256sum "$1"; fi | cut -d' ' -f1
}

RAW=https://raw.githubusercontent.com
UASSETS="$RAW/uBlockOrigin/uAssets/788c81d81bea058528640a15bc86f7ac345f9a41"
ADGUARD="$RAW/AdguardTeam/FiltersRegistry/4f7c2241a2baa57c5eca7b8b18d7a45973129dd1"
ABPVN="$RAW/abpvn/abpvn/3553d14dee206463743cbb07140053bbe0c1e422"
LISTS=(
  "easylist.txt aabe3c2967d2848cc13b00068a0005b9f4b4790b81b89194f9d9c737d51dd48a $UASSETS/thirdparties/easylist/easylist.txt"
  "easyprivacy.txt 6f4a2e26de01653da172d2da1a58f299c60c7bf9fbe1ba31acefbbe676062358 $UASSETS/thirdparties/easylist/easyprivacy.txt"
  "easylist-cookies.txt 814e6aad960d164195d60679a325cbdfe69277b8a412b6abfa422b60d1e8735f $UASSETS/thirdparties/easylist/easylist-cookies.txt"
  "filters.txt 1b978b4e4e5ab64042957560aef6b250d6582aa3016ca2c4add553f24a78dd38 $UASSETS/filters/filters.txt"
  "filters-general.txt d85cd8decaba0a2e78dc5f6c94b5ec5dd99397245d29e68c146e8a16b86465d5 $UASSETS/filters/filters-general.txt"
  "filters-2020.txt c641b8db2e013b4756aaf864e3e082ab89086bc7e09b4f44dc8004c0f1e7f9da $UASSETS/filters/filters-2020.txt"
  "filters-2021.txt 606663269f2f09cad2b4f065284384666b1da200d545460130b868184c9d4da1 $UASSETS/filters/filters-2021.txt"
  "filters-2022.txt 8844320322df8aca0789e39e73e6c6c6fa509217208e3e48e0a3d7d0aceffdef $UASSETS/filters/filters-2022.txt"
  "filters-2023.txt 0f516561f753dab534475e3d9f1ebd53302fe8a69f139da6fdd6c6d67d2a230e $UASSETS/filters/filters-2023.txt"
  "filters-2024.txt 428b109c3f4b6271de1aa533d81e1d26305534535520bae9fa753a44d853a394 $UASSETS/filters/filters-2024.txt"
  "filters-2025.txt 5d02d4f006142ef44bf051de457499eb807a63e51b1789cd9df3aed8dd2dee2e $UASSETS/filters/filters-2025.txt"
  "filters-2026.txt 0bab761d41ead0bf6ecf043c687883ee4ac1a65a356ca4dcaee054f1c0af13f0 $UASSETS/filters/filters-2026.txt"
  "filters-2027.txt cf175592f65321bf618d07d75fd4f37508ae4ab06c71526cc3532a03da640094 $UASSETS/filters/filters-2027.txt"
  "filters-mobile.txt d47b240a3305d4ff5d401dbe13297cac4500cb60c4758b46e33cc118e6cbe81e $UASSETS/filters/filters-mobile.txt"
  "ubo-link-shorteners.txt 8b1301e0d7c61ea1d2bbabea7839a55cbcfe19c9ab3b9ebb1bdbff5d01cfa9ca $UASSETS/filters/ubo-link-shorteners.txt"
  "privacy.txt 2122ca8973ea8fc53008ff0a2055a7fe01d477dedd328ea3fa7e73d15d03066c $UASSETS/filters/privacy.txt"
  "resource-abuse.txt 1eb1cad657f4dea835f2ccbfaefeaf780b3b3bd218c271e12435fed3fe1a7d64 $UASSETS/filters/resource-abuse.txt"
  "badware.txt a17d621d1506add8c525eded6758519f78d2140b687cd0d7f609f175a3b9aeff $UASSETS/filters/badware.txt"
  "quick-fixes.txt 552a7ad066e2c0eeed3d8fcee1e4eef595624069c579ba32a029b83bfb225f8b $UASSETS/filters/quick-fixes.txt"
  "unbreak.txt 93e9c8b3d76f4b4ced68c62159464e00a9088ba1689f8932c0b09f9da5f76e75 $UASSETS/filters/unbreak.txt"
  "annoyances-cookies.txt 386619b54a33af8933e8b5d87f47fe0ccbc49e05113cdfd8629a7c305f340347 $UASSETS/filters/annoyances-cookies.txt"
  "adguard-mobile.txt a4552695ea4779f38e8e1fe75760a422e8313609ac905350e306727a71d14cec $ADGUARD/platforms/extension/ublock/filters/11.txt"
  "abpvn.txt 76000fab46d9f760e0b24bff3a6c91f978ef0981b57f9bf9dbadeb2660c4b7b7 $ABPVN/filter/abpvn_ublock.txt"
)

here="$(cd "$(dirname "$0")" && pwd)"
out="${1:?usage: fetch-filter-lists.sh <output-dir>}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
# Kept between builds, beside the output so it never ships.
sources="$(dirname "$out")/../filter-sources"
mkdir -p "$sources"

changed=0
for entry in "${LISTS[@]}"; do
  read -r name hash url <<<"$entry"
  if [[ -f "$sources/$name" ]] && [[ "$(sha256 "$sources/$name")" == "$hash" ]]; then
    continue
  fi
  # Checked outside the source folder: only a verified list ever lands there.
  curl -sSfL --retry 4 -o "$work/$name" "$url"
  if [[ "$(sha256 "$work/$name")" != "$hash" ]]; then
    echo "$name does not match its pinned hash: $(sha256 "$work/$name")" >&2
    changed=1
    continue
  fi
  mv "$work/$name" "$sources/$name"
done
# After the loop, so an update sees every new hash at once.
[[ "$changed" == 0 ]] || exit 1

python3 -I "$here/../tools/lists/prepare.py" "$sources" "$out"
