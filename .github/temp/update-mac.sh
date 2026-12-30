#!/usr/bin/env bash
# Temporary: a real update on macOS, from the question to the new version opening.
set -u; T=.github/temp; mkdir -p shots-out
state="$HOME/Library/Application Support/NeatCraft/state.json"
python3 $T/feed.py dist/macos 0.1.1 > feed.log 2>&1 & sleep 2; cat feed.log
swiftc -O $T/press.swift -o press
mkdir -p ~/Applications; app=~/Applications/NeatCraft.app; ditto dist/macos/NeatCraft.app "$app"
cp target/debug/neatcraft "$app/Contents/MacOS/neatcraft"; /usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString 0.1.0" "$app/Contents/Info.plist"; codesign --force --deep --sign - "$app"
NEATCRAFT_UPDATE_FEED=http://127.0.0.1:8765/latest "$app/Contents/MacOS/neatcraft" > app.log 2>&1 &
pid=$!; sleep 8; screencapture -x shots-out/1-asks.png
./press $pid "Download and Update"; sleep 4; screencapture -x shots-out/2-ready.png
./press $pid "Install and Restart"
for i in $(seq 40); do grep -q "was updated to 0.1.1" "$state" 2>/dev/null && break; sleep 1; done
screencapture -x shots-out/3-reopened.png; cat app.log
echo "running: $(pgrep -fl neatcraft)"; /usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" "$app/Contents/Info.plist"
grep -o '"title": "[^"]*"' "$state"; ls -la ~/Applications
grep -q "was updated to 0.1.1" "$state"
