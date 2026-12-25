#!/usr/bin/env bash
# Prints the watch link of the presentation shared through the server, in the "Phones" view.
set -euo pipefail
tenant=$(python3 -c "import json;print(json.load(open('$W/run/me.json'))['tenants'][0]['tenant']['uuid'])")
curl -fs -b "$W/run/cookies" "http://cantara.example.org/api/v1/tenants/$tenant/sessions" |
    python3 -c "import json,sys,uuid;print(json.load(sys.stdin)[0]['watch_link']+'?view='+str(uuid.uuid5(uuid.NAMESPACE_DNS,'Phones')))"
