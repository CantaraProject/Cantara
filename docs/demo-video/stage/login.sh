#!/usr/bin/env bash
# Logs the desktop program in to the demo server, by the device flow.
set -e; cd "$W"; W=.
U=http://cantara.example.org; J=$W/run/cookies
curl -s -c $J -H 'content-type: application/json' -d "{\"email\":\"media@example.org\",\"password\":\"$(cat $W/run/demo-pass)\"}" $U/api/v1/auth/login > $W/run/login.json
curl -s -H 'content-type: application/json' -d '{"client_id":"cantara-desktop","device_name":"Church laptop"}' $U/api/v1/auth/device > $W/run/dev.json
C=$(python3 -c "import json;print(json.load(open('$W/run/dev.json'))['user_code'])"); D=$(python3 -c "import json;print(json.load(open('$W/run/dev.json'))['device_code'])")
curl -s -b $J -H "origin: $U" --data-urlencode "user_code=$C" -d decision=allow $U/device > $W/run/allow.html
curl -s -H 'content-type: application/json' -d "{\"device_code\":\"$D\"}" $U/api/v1/auth/device/token > $W/run/token.json
curl -s -b $J $U/api/v1/me > $W/run/me.json
python3 -c "import json;json.load(open('$W/run/token.json'))['access_token']" || { echo "The login did not work, see run/token.json" >&2; exit 1; }
