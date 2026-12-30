#!/usr/bin/env bash
# Deploys the Cantara server to the web server.
#
#   ./deploy-webserver.sh                  # origin/master
#   ./deploy-webserver.sh <git-ref>        # a branch, tag or commit, e.g. origin/bugfix/x
#   ./deploy-webserver.sh --rollback       # put the previous version back
#   ./deploy-webserver.sh --status         # what is running there now
#
# What it does:
#   1. Checks out the ref in a worktree of its own (.deploy/worktree), so the
#      checkout you work in is never touched, whatever state it is in.
#   2. Builds the release binary of `cantara-server` and the web app in its
#      server flavour, as the repository's Dockerfile does — but here, because
#      the server is too small to compile Rust and wasm.
#   3. Copies both to ~/cantara on the server, keeps the version before as a
#      backup, and rebuilds the `server` container. The database, .env and
#      the volumes are not touched.
#   4. Waits for /healthz. If the new version does not come up, the backup is
#      put back on its own.
#
# Needs locally: git, cargo with the wasm32 target, clang, npm, objdump, ssh
# with the server's key in the agent (`ssh-add`). dx in the
# version of the `dioxus` crate is installed to .deploy/ if it is not there.
#
# Which server is written in .deploy/webserver.env, which is not under version
# control. The least there has to be in it:
#
#   DEPLOY_HOST=webserver                  # a Host from ~/.ssh/config
#   DEPLOY_USER=me
#   PUBLIC_URL=https://cantara.example.org # checked after a deploy; may be left out

set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORK="$REPO/.deploy"

# ── Settings (.deploy/webserver.env, or the environment) ────────────────────
if [ -f "$WORK/webserver.env" ]; then
    # shellcheck source=/dev/null
    . "$WORK/webserver.env"
fi
DEPLOY_HOST="${DEPLOY_HOST:-}"
DEPLOY_USER="${DEPLOY_USER:-}"
REMOTE_DIR="${REMOTE_DIR:-cantara}"              # relative to the remote home
PUBLIC_URL="${PUBLIC_URL:-}"
KEEP_BACKUPS="${KEEP_BACKUPS:-3}"
# glibc of the runtime image (debian:trixie-slim). The binary is built here
# and must not need a newer one.
MAX_GLIBC="${MAX_GLIBC:-2.41}"
DX="${DX:-}"

WT="$WORK/worktree"
# One target directory with the checkout you work in, so that a deploy only
# compiles what changed.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$REPO/target}"

SSH=(ssh -o BatchMode=yes -o ConnectTimeout=15 -l "$DEPLOY_USER" "$DEPLOY_HOST")

say()  { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33mWarning:\033[0m %s\n' "$*" >&2; }
die()  { printf '\033[1;31mError:\033[0m %s\n' "$*" >&2; exit 1; }

# ssh, without the remote shell's warning about the locale ssh passes on.
rssh() { "${SSH[@]}" "$@" 2> >(grep -v 'setlocale' >&2); }

# Runs the part of this script that belongs on the server.
remote() { rssh "LC_ALL=C.UTF-8 bash -s -- $(printf '%q ' "$@")" < <(remote_script); }

# ── The server's side ────────────────────────────────────────────────────────
remote_script() {
cat <<'REMOTE'
set -euo pipefail
action="$1"; dir="$HOME/$2"; keep="${3:-3}"; version="${4:-}"
cd "$dir"
port="$(grep -E '^CANTARA_PORT=' .env | cut -d= -f2)"

healthy() {
    for _ in $(seq 1 30); do
        curl -fsS "http://127.0.0.1:$port/healthz" >/dev/null 2>&1 && return 0
        sleep 2
    done
    return 1
}

restart() {
    docker compose up -d --build server 2>&1 | grep -vE '^ *(#|=>)' | tail -4
}

latest_backup() { ls -1d backups/*/ 2>/dev/null | sort | tail -1 | sed 's:/$::'; }

case "$action" in
status)
    echo "Running: $(cat VERSION 2>/dev/null || echo unknown)"
    docker compose ps --format '{{.Name}}\t{{.Status}}'
    echo "Backups:"; ls -1 backups 2>/dev/null | sed 's/^/  /' || true
    ;;
install)
    [ -x .upload/cantara-server ] && [ -f .upload/web/index.html ] \
        || { echo "upload incomplete" >&2; exit 1; }
    # Only the two things the Dockerfile copies go to the Docker daemon, not
    # the backups or the uploads beside them.
    [ -f .dockerignore ] || printf '*\n!cantara-server\n!web\n' > .dockerignore

    mkdir -p backups
    backup="backups/$(date +%Y%m%d-%H%M%S)"
    mkdir "$backup"
    mv cantara-server web "$backup"/
    [ -f VERSION ] && mv VERSION "$backup"/
    mv .upload/cantara-server .upload/web .
    rmdir .upload
    echo "$version" > VERSION
    echo "Previous version kept in ~/$2/$backup"

    restart
    if healthy; then
        echo "HEALTHY"
    else
        echo "The new version does not answer /healthz; putting $backup back." >&2
        docker compose logs --tail 30 server >&2 || true
        rm -rf cantara-server web VERSION
        mv "$backup"/* . && rmdir "$backup"
        restart
        healthy && echo "Previous version is running again." >&2
        exit 1
    fi
    # Old backups go, the newest $keep stay.
    ls -1d backups/*/ | sort | head -n -"$keep" | xargs -r rm -rf
    ;;
rollback)
    backup="$(latest_backup)"
    [ -n "$backup" ] || { echo "No backup to go back to." >&2; exit 1; }
    rm -rf cantara-server web VERSION
    mv "$backup"/* . && rmdir "$backup"
    echo "Back to: $(cat VERSION 2>/dev/null || echo "$backup")"
    restart
    healthy && echo "HEALTHY" || { echo "Does not answer /healthz." >&2; exit 1; }
    ;;
esac
REMOTE
}

check_ssh() {
    [ -n "$DEPLOY_HOST" ] && [ -n "$DEPLOY_USER" ] \
        || die "Which server? Put DEPLOY_HOST and DEPLOY_USER in $WORK/webserver.env (see --help)."
    "${SSH[@]}" true 2>/dev/null || die "No SSH login as $DEPLOY_USER@$DEPLOY_HOST.
       Is the key in the agent?  See ssh-add."
}

# ── Commands without a build ─────────────────────────────────────────────────
case "${1:-}" in
-h|--help) sed -n '2,31p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
--status)   check_ssh; remote status "$REMOTE_DIR"; exit 0 ;;
--rollback) check_ssh; remote rollback "$REMOTE_DIR"; exit 0 ;;
-*) die "Unknown option $1 (see --help)" ;;
esac

REF="${1:-origin/master}"

# ── Preflight ────────────────────────────────────────────────────────────────
for tool in git cargo npm clang objdump ssh tar curl; do
    command -v "$tool" >/dev/null || die "$tool is missing."
done
rustup target list --installed 2>/dev/null | grep -qx wasm32-unknown-unknown \
    || die "The wasm32 target is missing: rustup target add wasm32-unknown-unknown"
check_ssh

say "Fetching and checking out $REF"
git -C "$REPO" fetch --quiet --prune origin
SHA="$(git -C "$REPO" rev-parse --verify --quiet "$REF^{commit}")" || die "$REF is not a commit."
mkdir -p "$WORK"
# Only ever touch the worktree itself: should it be broken (no .git of its
# own), git -C would find the checkout around it and reset that instead.
if [ ! -e "$WT/.git" ] || [ "$(git -C "$WT" rev-parse --show-toplevel 2>/dev/null)" != "$WT" ]; then
    rm -rf "$WT"
    git -C "$REPO" worktree prune
    git -C "$REPO" worktree add --quiet --detach "$WT" "$SHA"
else
    git -C "$WT" checkout --quiet --detach --force "$SHA"
    git -C "$WT" clean -fdq
fi
VERSION="$(git -C "$WT" log -1 --format='%h %cs %s' "$SHA") ($REF)"
say "Version: $VERSION"

# dx has to be the version of the `dioxus` crate (README, "Building Cantara").
want="$(grep -m1 -E '^dioxus = ' "$WT/Cargo.toml" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+[^"]*' | head -1)"
[ -n "$want" ] || die "No version of the dioxus crate found in Cargo.toml."
# The whole version, so that 0.8.0-alpha.4 does not pass for 0.8.0-alpha.40.
is_wanted_dx() { [ "$("$1" --version 2>/dev/null | awk '{print $2}')" = "$want" ]; }
if [ -z "$DX" ]; then
    # One directory per version: the dx in ~/.cargo/bin may belong to another
    # project and stays as it is.
    dx_root="$WORK/dx-$want"
    for candidate in dx dx8 "$HOME/.cargo/bin/dx" "$HOME/.cargo/bin/dx8" "$dx_root/bin/dx"; do
        if is_wanted_dx "$candidate"; then DX="$candidate"; break; fi
    done
fi
if [ -z "$DX" ]; then
    say "Installing dx $want to $dx_root"
    # The prebuilt binary if there is one that runs here, else from source.
    if command -v cargo-binstall >/dev/null; then
        cargo binstall -y --locked --root "$dx_root" "dioxus-cli@$want" \
            || warn "cargo binstall failed."
    fi
    is_wanted_dx "$dx_root/bin/dx" || {
        say "No usable prebuilt dx, compiling it (takes a while)"
        # Not in the target directory of the project.
        env -u CARGO_TARGET_DIR cargo install --locked --force --root "$dx_root" \
            --version "$want" dioxus-cli
    }
    DX="$dx_root/bin/dx"
fi
is_wanted_dx "$DX" || die "$DX is not dx $want."

# The stylesheets the app embeds come from npm; only installed again when the
# lock file changed.
lock_hash="$(sha256sum "$WT/package-lock.json" | cut -d' ' -f1)"
if [ ! -d "$WT/node_modules" ] || [ "$(cat "$WORK/npm.stamp" 2>/dev/null)" != "$lock_hash" ]; then
    say "npm ci"
    (cd "$WT" && npm ci --no-audit --no-fund --loglevel=error)
    echo "$lock_hash" > "$WORK/npm.stamp"
fi

# ── Build ────────────────────────────────────────────────────────────────────
# As the Dockerfile does. A ref from before there was such a list has no script.
if [ -f "$WT/packaging/scripts/fetch-song-directory.mjs" ]; then
    say "Fetching the list of public song repositories"
    node "$WT/packaging/scripts/fetch-song-directory.mjs"
fi

say "Building cantara-server"
(cd "$WT" && cargo build --release --locked -p cantara-server)
BIN="$CARGO_TARGET_DIR/release/cantara-server"

needed="$(objdump -T "$BIN" | grep -oE 'GLIBC_[0-9.]+' | sed 's/GLIBC_//' | sort -Vu | tail -1)"
if [ "$(printf '%s\n%s\n' "$needed" "$MAX_GLIBC" | sort -V | tail -1)" != "$MAX_GLIBC" ]; then
    die "The binary needs glibc $needed, the image has $MAX_GLIBC."
fi

say "Building the web app ($DX)"
touch "$WORK/build.stamp"
(cd "$WT" && "$DX" build --platform web --release --locked --features server-client --base-path /)
# Wherever dx put it — but only a build from just now, never an older one.
WEB=""
# Since 0.8.0-alpha.4, dx gives a git worktree a directory of its own
# (dx/worktree-<hash>/cantara).
for dir in "$CARGO_TARGET_DIR"/dx/{,worktree-*/}cantara/release/web/public \
           "$WT"/target/dx/{,worktree-*/}cantara/release/web/public; do
    if [ "$dir/index.html" -nt "$WORK/build.stamp" ]; then WEB="$dir"; break; fi
done
[ -n "$WEB" ] || die "The web build is not where it should be."
# The JavaScript the new index.html loads; compared with the live page below.
js="$(grep -oE 'cantara-dxh[0-9a-f]+\.js' "$WEB/index.html" | head -1)"
# Compressed copies for the server to send. Not there in older versions.
if [ -f "$WT/packaging/scripts/precompress-web.mjs" ]; then
    say "Compressing the web app"
    node "$WT/packaging/scripts/precompress-web.mjs" "$WEB"
fi

# ── Upload and install ───────────────────────────────────────────────────────
say "Uploading to $DEPLOY_HOST:~/$REMOTE_DIR"
rssh "rm -rf ~/$REMOTE_DIR/.upload && mkdir -p ~/$REMOTE_DIR/.upload/web"
tar -C "$(dirname "$BIN")" -cf - cantara-server | rssh "tar -C ~/$REMOTE_DIR/.upload -xf -"
tar -C "$WEB" -cf - . | rssh "tar -C ~/$REMOTE_DIR/.upload/web -xf -"

say "Installing and restarting the container"
remote install "$REMOTE_DIR" "$KEEP_BACKUPS" "$VERSION"

# ── Check from outside ───────────────────────────────────────────────────────
if [ -n "$PUBLIC_URL" ]; then
    live="$(curl -fsS "$PUBLIC_URL/" | grep -oE 'cantara-dxh[0-9a-f]+\.js' | head -1 || true)"
    if [ -n "$js" ] && [ "$live" = "$js" ]; then
        say "$PUBLIC_URL serves the new version ($js)."
    else
        warn "$PUBLIC_URL serves ${live:-nothing recognisable}, expected $js."
    fi
fi
say "Deployed: $VERSION"
