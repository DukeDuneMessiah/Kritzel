#!/bin/sh
# Records the README scenes without a window and builds docs/media/ from them (details in README.md next to this
# script).
#   tools/readme/record.sh            all scenes
#   tools/readme/record.sh tables     only the scenes whose test name starts with readme_media_tables
#
# Anonymous by construction: the tests make up their notebooks, and they run with an empty config folder and home,
# so no stored sign-in (OneDrive, Nextcloud), Nextcloud client folder, setting or path of this machine can appear in
# a picture. Still look at every picture before committing it.
set -eu
repo=$(cd "$(dirname "$0")/../.." && pwd)
clean=$(mktemp -d)
trap 'rm -rf "$clean"' EXIT
mkdir -p "$clean/config" "$clean/home"
# Cargo and rustup stay where they are; only the app sees the empty home.
cargo_home=${CARGO_HOME:-$HOME/.cargo}
rustup_home=${RUSTUP_HOME:-$HOME/.rustup}
if [ $# -eq 0 ]; then
    rm -rf "$repo/target/readme-media"
fi
cd "$repo"
# The made-up notebooks go to /tmp/kritzel-readme-<scene>/Studies, a path that may show up in dialogs.
CARGO_HOME="$cargo_home" RUSTUP_HOME="$rustup_home" HOME="$clean/home" XDG_CONFIG_HOME="$clean/config" \
    APPDATA="$clean/config" TMPDIR=/tmp \
    cargo test -p kritzel-desktop --lib "readme_media_${1:-}" -- --ignored --test-threads=1
"$repo/tools/readme/make_media.sh"
# Texts on the pictures that still look German (the README is English): translate them, then record again.
for report in "$repo"/target/readme-media/*/german.txt; do
    [ -f "$report" ] || continue
    echo "German text in $(basename "$(dirname "$report")"):"
    sed 's/^/    /' "$report"
done
