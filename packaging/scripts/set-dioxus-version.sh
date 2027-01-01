#!/usr/bin/env bash
# Moves everything that names a version of Dioxus to another one, together:
#
#   packaging/scripts/set-dioxus-version.sh 0.8.0
#
# A `dx` of another version than the crates builds a program whose assets do
# not resolve, and says nothing about it. `tests/dioxus_version.rs` checks that
# they agree. What has to be looked at afterwards is written down in
# docs/specs/0009-dioxus-alpha-exit.md.
set -euo pipefail

version=${1:?"usage: $0 <version>"}
if ! [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]]; then
    echo "not a version: $version" >&2
    exit 2
fi

cd "$(dirname "$0")/../.."
known=$(sed -n 's/^dioxus = { version = "=\([^"]*\)".*/\1/p' Cargo.toml)
: "${known:?"Cargo.toml does not pin dioxus"}"

# `-i.bak` is the one spelling GNU's and macOS's sed both understand.
sed -i.bak "s/${known//./\\.}/$version/g" \
    Cargo.toml Dockerfile README.md .github/workflows/dioxus.yml .github/workflows/release.yml .github/workflows/flatpak.yml
rm -f Cargo.toml.bak Dockerfile.bak README.md.bak .github/workflows/{dioxus,release,flatpak}.yml.bak

if [[ -d vendor/dioxus-vdom && $known != "$version" ]]; then
    echo "vendor/dioxus-vdom is a copy of dioxus-vdom $known: remove it, and [patch.crates-io] from Cargo.toml," >&2
    echo "or copy $version there with the same change if \`cargo test --test dioxus_placement\` fails without it." >&2
fi
echo "Dioxus $known -> $version. Now: cargo update -p dioxus -p dioxus-ssr -p dioxus-liveview"
