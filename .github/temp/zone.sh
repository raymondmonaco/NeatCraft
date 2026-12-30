#!/usr/bin/env bash
# Temporary: a worldwide zone watching military aircraft, so something new does turn up.
exe="$1"; mkdir -p shots-out
if [ "$RUNNER_OS" = Windows ]; then state="$APPDATA/NeatCraft/state.json"; else state="$HOME/Library/Application Support/NeatCraft/state.json"; fi
mkdir -p "$(dirname "$state")"
echo '{"settings":{"auto_update_check":false,"intel_zones":[{"name":"Test zone","lat":40,"lon":-95,"km":20040,"watch":["military","quakes"]}]}}' > "$state"
"$exe" --page intel & pid=$!
for i in $(seq 150); do grep -q "New in Test zone" "$state" && break; sleep 2; done
sleep 2
if [ "$RUNNER_OS" = Windows ]; then powershell -NoProfile -File .github/temp/screen.ps1 shots-out/zone.png; else screencapture -x shots-out/zone.png; fi
kill $pid; echo "after $((i*2)) s"; grep -A3 '"title": "New in' "$state" | head; grep -q "New in Test zone" "$state"
