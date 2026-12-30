#!/usr/bin/env bash
# Makes the demo video from scratch: builds Cantara, operates it on a private
# screen, records it, and puts the film together. See README.md.
#
#   docs/demo-video/make.sh            everything
#   docs/demo-video/make.sh build      only build the programs
#   docs/demo-video/make.sh stage      only set the stage and keep it (needs a build)
#   docs/demo-video/make.sh record     only record (needs a build)
#   docs/demo-video/make.sh render     only cut (needs a recording)
#   docs/demo-video/make.sh encode     only write the video file again, say with another CRF
#
# Everything on the way goes to target/demo-video. Nothing here touches your
# own Cantara, its settings or your network.
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
W="$ROOT/target/demo-video"
export HERE ROOT W PYTHONDONTWRITEBYTECODE=1
mkdir -p "$W"
cd "$W"

say() { printf '\n\033[1m%s\033[0m\n' "$*"; }
die() { printf '%s\n' "$*" >&2; exit 1; }
need() { for c in "$@"; do command -v "$c" >/dev/null || die "Missing: $c (see docs/demo-video/README.md)"; done; }
# until <seconds> <what> <command...>
until_ok() {
    local limit=$((SECONDS + $1)) what=$2; shift 2
    until "$@" >/dev/null 2>&1; do
        [ $SECONDS -lt $limit ] || die "$what did not come up, see the logs in $W/run"
        sleep .3
    done
}

# ── What this script starts, it stops ─────────────────────────────────────────
declare -A PIDS=()
SOCKET_DIR=""
start() { # name command...
    local name=$1; shift
    setsid "$@" >"run/$name.log" 2>&1 &
    PIDS[$name]=$!
}
stop() { # name [signal]
    local pid=${PIDS[$1]:-}
    [ -n "$pid" ] || return 0
    kill "-${2:-TERM}" -- "-$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    unset "PIDS[$1]"
}
cleanup() {
    for name in devices app server screen2 screen1 namespace; do stop $name; done
    stop database INT
    [ -z "$SOCKET_DIR" ] || rm -rf "$SOCKET_DIR"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

build() {
    say "Building Cantara"
    need cargo node
    [ -d "$ROOT/node_modules" ] || (cd "$ROOT" && npm ci)
    "$HERE/stage/build.sh"
}

material() {
    say "Preparing songs, sermon and background"
    need typst python3
    rm -rf library designs; mkdir -p library designs
    cp "$HERE"/library/* library/
    typst compile --font-path "$HERE/material/fonts" "$HERE/material/sermon.typ" library/Sermon.pdf
    python3 "$HERE/material/dawn.py" designs/Dawn.jpg
}

set_stage() {
    need unshare nsenter ip kwin_wayland Xwayland xrandr dbus-run-session ffmpeg openssl curl python3 node
    [ -x app/cantara ] && [ -x app/cantara-server ] && [ -f web/index.html ] || die "Nothing built yet: run '$0 build' first."
    locale -a | grep -i '^en_US.utf-\?8$' >/dev/null || die "Missing: the locale en_US.UTF-8"
    fc-list | grep -i georgia >/dev/null || echo "Note: the font Georgia is missing, another serif takes its place."
    PG=$(ls -d /usr/lib/postgresql/*/bin 2>/dev/null | sort -V | tail -1 || true); PG=${PG:-$(dirname "$(command -v initdb || die 'Missing: PostgreSQL')")}
    CHROMIUM=$(cd "$ROOT" && node -p "require('@playwright/test').chromium.executablePath()")
    [ -x "$CHROMIUM" ] || die "Missing: Chromium. Run 'npx playwright install chromium'."
    export CHROMIUM
    material

    say "Setting the stage"
    rm -rf run home pg blobs cap; mkdir -p run home/.config/cantara blobs cap; chmod 700 run
    # A unix socket's path must be short, so it cannot live in target/.
    SOCKET_DIR=$(mktemp -d); export SOCKET_DIR
    openssl rand -hex 12 > run/demo-pass
    "$PG/initdb" -D pg -U cantara -A trust --locale=C.UTF-8 >/dev/null
    start database "$PG/postgres" -D "$W/pg" -c listen_addresses= -c unix_socket_directories="$SOCKET_DIR" -c port=5499 -c fsync=off
    until_ok 20 "The database" "$PG/createdb" -h "$SOCKET_DIR" -p 5499 -U cantara cantara

    local inside="$HERE/stage/inside.sh"
    start namespace unshare -rnm "$HERE/stage/namespace.sh"
    until_ok 20 "The private screen" test -S run/wayland-demo
    # The laptop with the projector beside it, and the screen of the other devices.
    start screen1 "$inside" env WAYLAND_DISPLAY=wayland-demo Xwayland :77 -geometry 6720x2160 -shm -ac -noreset
    start screen2 "$inside" env WAYLAND_DISPLAY=wayland-demo Xwayland :78 -geometry 8080x1720 -shm -ac -noreset
    until_ok 20 "The first screen" "$inside" xrandr --display :77
    until_ok 20 "The second screen" "$inside" xrandr --display :78
    "$inside" xrandr --setmonitor eDP-1 2880/300x1720/180+0+0 none
    "$inside" xrandr --setmonitor HDMI-1 3840/600x2160/340+2880+0 none

    start server "$inside" "$HERE/stage/server.sh"
    until_ok 30 "The server" "$inside" curl -fs http://cantara.example.org/
    "$inside" "$HERE/stage/login.sh"
    python3 "$HERE/stage/settings.py"
    start app "$inside" env -C "$W/app" GDK_BACKEND=x11 GDK_SCALE=2 NO_AT_BRIDGE=1 GTK_THEME=Adwaita ./cantara
    sleep 6

}

# For finding out where to click after the interface has changed.
stage() {
    set_stage
    say "The stage is set. Run commands on it with stage/inside.sh; Ctrl+C takes it down."
    printf 'export HERE=%q ROOT=%q W=%q CHROMIUM=%q\n' "$HERE" "$ROOT" "$W" "$CHROMIUM" > run/env
    echo "First: source $W/run/env"
    wait "${PIDS[app]}"
}

record() {
    set_stage
    local inside="$HERE/stage/inside.sh"
    say "First take: choosing, sharing, starting"
    "$inside" python3 "$HERE/film/take1.py"

    say "Second take: every device"
    until_ok 20 "The shared session" "$inside" "$HERE/stage/link.sh"
    start devices "$inside" "$HERE/stage/devices.sh" "$("$inside" "$HERE/stage/link.sh")"
    sleep 6
    "$inside" python3 "$HERE/film/take2.py"
    cleanup; SOCKET_DIR=""
}

render() {
    need ffmpeg python3 node
    [ -f cap/take2.json ] || die "Nothing recorded yet: run '$0 record' first."

    SOUNDFONT=${SOUNDFONT:-/usr/share/sounds/sf2/TimGM6mb.sf2}
    [ -f "$SOUNDFONT" ] || die "Missing: the sound font TimGM6mb (package timgm6mb-soundfont), or name one in SOUNDFONT."

    say "Taking the recordings apart"
    rm -rf frames; mkdir -p frames/{main1,proj1,main2,proj2,dev2,team2}
    local jobs=() d
    for d in main1 proj1 main2 proj2 dev2 team2; do
        local filter=fps=30; [ $d != proj1 ] || filter+=,scale=1920:1080:flags=area
        ffmpeg -v error -y -i cap/$d.mkv -vf $filter -q:v 2 -start_number 0 "frames/$d/%05d.jpg" & jobs+=($!)
    done
    python3 "$HERE/material/music.py" "$SOUNDFONT" music.wav 80.94 2>music.log & jobs+=($!)
    for d in "${jobs[@]}"; do wait "$d"; done
    python3 "$HERE/film/timeline.py"

    say "Drawing the film"
    rm -rf out
    node "$HERE/film/render.cjs" "$W" "$W/out" 30 "${WORKERS:-$(($(nproc) > 4 ? $(nproc) - 2 : 2))}"
    encode
}

encode() {
    say "Encoding"
    local length; length=$(python3 -c "import os;print(len(os.listdir('out'))/30)")
    ffmpeg -v error -y -framerate 30 -i out/%05d.jpg -i music.wav \
        -vf "scale=in_range=pc:out_range=tv:out_color_matrix=bt709,format=yuv420p" \
        -c:v libx264 -preset slow -crf "${CRF:-26}" -tune animation -aq-mode 3 \
        -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv \
        -af "loudnorm=I=-17:TP=-1.5,afade=t=out:st=$(python3 -c "print($length-3)"):d=3" -ar 48000 -c:a aac -b:a 160k \
        -t "$length" -map_metadata -1 -movflags +faststart "$HERE/cantara-demo.mp4"
    ffmpeg -v error -y -ss 3.4 -i "$HERE/cantara-demo.mp4" -frames:v 1 poster.png
    # The picture in the README, with a play button.
    python3 - poster.png "$HERE/poster.jpg" <<'PY'
import sys
from PIL import Image, ImageDraw
im = Image.open(sys.argv[1]).convert('RGBA'); k = 2
o = Image.new('RGBA', (im.width * k, im.height * k)); d = ImageDraw.Draw(o)
x, y, r = 960 * k, 800 * k, 84 * k
d.ellipse((x - r, y - r, x + r, y + r), fill=(13, 20, 48, 215), outline=(255, 255, 255, 235), width=6 * k)
d.polygon([(x - 26 * k, y - 42 * k), (x - 26 * k, y + 42 * k), (x + 46 * k, y)], fill=(255, 255, 255, 245))
im.alpha_composite(o.resize(im.size, Image.LANCZOS))
im.convert('RGB').resize((1280, 720), Image.LANCZOS).save(sys.argv[2], quality=86)
PY
    # One picture every two seconds, to check the result at a glance.
    ffmpeg -v error -y -i "$HERE/cantara-demo.mp4" -vf "fps=1/2,scale=440:-1,tile=6x9:padding=4" -frames:v 1 overview.png
    ls -lh "$HERE/cantara-demo.mp4"
    echo "Please look through $W/overview.png before committing."
}

case "${1:-all}" in
    all) build; record; render ;;
    build|stage|record|render|encode) "$1" ;;
    *) die "Usage: $0 [build|stage|record|render|encode]" ;;
esac
