#!/usr/bin/env bash
# Run by ../make.sh inside `unshare -rnm`: a private network, a private D-Bus, a headless compositor
ip link add wlan0 type dummy; ip addr add 192.168.1.20/24 dev wlan0; ip link set wlan0 up; ip link set lo up
ip route add default via 192.168.1.1
printf "127.0.0.1 localhost cantara.example.org\n" > "$W/run/hosts"; mount --bind "$W/run/hosts" /etc/hosts
echo $$ > "$W/run/ns.pid"
export XDG_RUNTIME_DIR="$W/run" HOME="$W/home"
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
exec dbus-run-session -- bash -c 'echo "$DBUS_SESSION_BUS_ADDRESS" > "$W/run/dbus"; exec kwin_wayland --virtual --width 1280 --height 720 --socket wayland-demo --no-lockscreen --no-global-shortcuts'
