#!/usr/bin/env bash
# The other devices: one browser window on the second private screen, with the
# stage monitor, two phones and a tablet side by side. $1 = address for the tablet.
local=http://192.168.1.20:8420
home=$(python3 -c "import urllib.parse,sys;print(urllib.parse.quote(sys.argv[1],safe=''))" "$1")
rm -rf "$W/run/chrome"
exec env DISPLAY=:78 "$CHROMIUM" --no-sandbox --user-data-dir="$W/run/chrome" --no-first-run --disable-infobars \
    --test-type --ozone-platform=x11 --ignore-certificate-errors \
    --host-resolver-rules="MAP cdn.jsdelivr.net 127.0.0.1:8443" \
    --kiosk --force-device-scale-factor=2 --window-position=0,0 --window-size=2800,860 --hide-scrollbars \
    --autoplay-policy=no-user-gesture-required \
    "file://$HERE/stage/devices.html?stage=$local/stage&phone=$local/&ctl=$local/console&home=$home"
