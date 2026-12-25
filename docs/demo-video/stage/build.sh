#!/usr/bin/env bash
# Builds what the video shows: the desktop program, the server, and the web
# build it serves. In a directory of its own, so that a Cantara running from
# `target/dx` is left alone. Called by ../make.sh.
set -euo pipefail
cd "$ROOT"
export CARGO_TARGET_DIR="$W/build"

# dx has to be the version of the `dioxus` crate (README, "Building Cantara").
want=$(sed -nE 's/^dioxus = .*"=?([0-9][^"]*)".*/\1/p' Cargo.toml | head -1)
dx=""
for candidate in "${DX:-dx}" "$ROOT/.deploy/dx-$want/bin/dx" "$W/tools/bin/dx"; do
    if [ "$("$candidate" --version 2>/dev/null | awk '{print $2}')" = "$want" ]; then dx=$candidate; break; fi
done
if [ -z "$dx" ]; then
    echo "Installing dx $want to $W/tools"
    env -u CARGO_TARGET_DIR cargo install --locked --root "$W/tools" --version "$want" dioxus-cli
    dx="$W/tools/bin/dx"
fi

# dx names its output after the worktree in some checkouts; a leftover of an
# earlier build must not be taken for this one.
rm -rf "$W"/build/dx
built() { ls -d "$W"/build/dx/{,worktree-*/}"$1" 2>/dev/null | head -1; }

# The three are independent, and each spends most of its time on one core.
desktop() {
    "$dx" build --platform linux --release --locked
}
server() {
    cargo build --release --locked -p cantara-server
}
web() {
    "$dx" build --platform web --release --locked --features server-client --base-path /
}
jobs=()
for part in desktop server web; do
    echo "$part: see $W/build-$part.log"
    $part >"$W/build-$part.log" 2>&1 & jobs+=($!)
done
failed=0
for job in "${jobs[@]}"; do wait "$job" || failed=1; done
[ $failed = 0 ] || { echo "A build failed, see the logs above." >&2; exit 1; }

rm -rf "$W/app" "$W/web"
cp -r "$(built cantara/release/linux/app)" "$W/app"
cp "$W/build/release/cantara-server" "$W/app/"
cp -r "$(built cantara/release/web/public)" "$W/web"
