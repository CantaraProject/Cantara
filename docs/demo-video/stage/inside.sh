#!/usr/bin/env bash
# Runs a command inside the namespace, on its first screen.
exec nsenter -t "$(cat "$W/run/ns.pid")" -U -n -m --preserve-credentials --wdns="$PWD" \
    env -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$W/run" HOME="$W/home" DISPLAY=:77 \
    DBUS_SESSION_BUS_ADDRESS="$(cat "$W/run/dbus")" \
    LANGUAGE=en LC_MESSAGES=en_US.UTF-8 LANG=en_US.UTF-8 LC_ALL=en_US.UTF-8 "$@"
