#!/usr/bin/env bash
# Plays one video for minutes on a real device and checks that picture and sound keep going.
#
# Usage: scripts/device-playback.sh <tvOS|iOS> <device UDID> <media file> [seconds] [usual server]
#
# Simulators and two-second fixtures cannot show what fails after minutes on a real device.
# The media is served by a temporary quickavd on this Mac; use one with (nearly) silent
# sound. The app logs what it plays every 5 seconds; this script copies the log and fails
# when the position or the decoded sound stops. The app is then connected to the usual
# server (host:port) again.
set -euo pipefail
platform="$1"; device="$2"; media="$3"; seconds="${4:-420}"; usual="${5:-}"
root="$(cd "$(dirname "$0")/.." && pwd)"
# QUICKAV_TMP: where temporary files and builds go (a drive with space); default $TMPDIR.
temp="${QUICKAV_TMP:-${TMPDIR:-/tmp}}"
work="$(mktemp -d "$temp/device-playback.XXXXXX")"
trap 'kill "$server" 2>/dev/null || true' EXIT
address="$(ipconfig getifaddr "$(route -n get default | awk '/interface:/ {print $2}')")"
port=$((20000 + RANDOM % 20000))
mkdir -p "$work/media"; ln "$media" "$work/media/" 2>/dev/null || cp "$media" "$work/media/"
printf '{"name": "Playback Test", "media": ["%s/media"], "port": %d, "database": "%s/db/library.db", "dlna": false}' \
    "$work" "$port" "$work" > "$work/config.json"
(cd "$root/server" && cargo build -q --release -p quickavd)
"$root/server/target/release/quickavd" --config "$work/config.json" > "$work/server.log" 2>&1 &
server=$!
# The server answers at once and scans in the background: wait for the media.
for _ in $(seq 100); do
    curl -s "http://127.0.0.1:$port/api/v1/server" | grep -q '"updateId":[1-9]' && break
    sleep 0.2
done
item="$(curl -s "http://127.0.0.1:$port/api/v1/recent" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)[0]["id"])')"
cd "$root/clients/apple"
status=0
TEST_RUNNER_QUICKAV_TEST_SERVER="$address:$port" TEST_RUNNER_QUICKAV_LONG_ITEM="$item" \
TEST_RUNNER_QUICKAV_LONG_SECONDS="$seconds" TEST_RUNNER_QUICKAV_USUAL_SERVER="$usual" \
    xcodebuild -project QuickAV.xcodeproj -scheme QuickAV -destination "platform=$platform,id=$device" \
    ${QUICKAV_TMP:+-derivedDataPath "$QUICKAV_TMP/DerivedData-$platform-device"} \
    -resultBundlePath "$work/run.xcresult" -allowProvisioningUpdates -quiet \
    -only-testing:QuickAVUITests/QuickAVUITests/testLongPlaybackOnADevice test > "$work/xcodebuild.log" 2>&1 || status=$?
git checkout -q QuickAV.xcodeproj/project.pbxproj
echo "results: $work (xcodebuild exit $status)"
xcrun devicectl device copy from --device "$device" --domain-type appDataContainer \
    --domain-identifier com.jackalworks.quickav --source Library/Caches/playback.log \
    --destination "$work/playback.log" > /dev/null
python3 -I - "$work/playback.log" "$seconds" <<'PY'
"""Fails when the position or the decoded sound stops for 10 seconds."""
import re, sys
rows = [dict(re.findall(r"(\w+)=(\S+)", line)) for line in open(sys.argv[1])]
rows = [r for r in rows if r["phase"] == "started"]
stopped = 0
for before, after in zip(rows, rows[1:]):
    moved = float(after["position"]) - float(before["position"])
    sound = int(after["frames"]) - int(before["frames"])
    if moved < 1 or sound < 40_000 or float(after["loudest"]) == 0:
        stopped += 1
        print(f"at {float(after['position']):.0f} s: moved {moved:.1f} s, {sound} audio frames, loudest {after['loudest']}, route {after['route']}")
played = float(rows[-1]["position"]) if rows else 0
print(f"played {played:.0f} s of {sys.argv[2]}, {stopped} of {len(rows)} intervals without picture or sound; routes {sorted({r['route'] for r in rows})}")
sys.exit(stopped > 1 or played < float(sys.argv[2]) * 0.8)
PY
