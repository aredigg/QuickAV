#!/usr/bin/env bash
# Runs the app's UI tests on a simulator against a temporary quickavd with the fixtures.
#
# Usage: scripts/ui-test.sh ["Simulator device name"] [extra xcodebuild arguments...]
#
# For example `-only-testing:QuickAVUITests/QuickAVUITests/testSearch` runs one test. Each
# test may run three minutes at most, so a hang fails the test instead of the whole run.
#
# Device names starting with "Apple TV" run the tvOS tests (Top Shelf), all others the
# iOS/iPadOS tests.
#
# The simulator cannot start host processes, so this script starts the server and hands
# its address to the tests (TEST_RUNNER_QUICKAV_TEST_SERVER). Screenshots of each screen
# are kept in the result bundle (printed at the end).
set -euo pipefail

device="${1:-iPhone 18 Pro}"
shift || true
platform="iOS Simulator"
[[ "$device" == "Apple TV"* ]] && platform="tvOS Simulator"
root="$(cd "$(dirname "$0")/.." && pwd)"
# QUICKAV_TMP: where temporary files and builds go (a drive with space); default $TMPDIR.
temp="${QUICKAV_TMP:-${TMPDIR:-/tmp}}"
work="$(mktemp -d "$temp/ui-test.XXXXXX")"
trap 'kill "$server" 2>/dev/null || true; rm -rf "$work"' EXIT

(cd "$root/server" && cargo build -q -p quickavd)
mkdir -p "$work/media"
for name in movie_h264_aac.mp4 vidl_episode.m4v show_episode_hevc.mp4 music_alac.m4a hdr10_8k_hevc_eac3.mp4 movie_two_audio.mp4 playback_12s.mp4; do
    cp "$root/server/crates/quickav-media/tests/fixtures/$name" "$work/media/"
done
# A 60-second movie for the closing and background tests (the fixtures are 2 s long).
ffmpeg -v error -f lavfi -i testsrc2=size=320x180:rate=24 -f lavfi -i sine=frequency=440 -t 60 \
    -c:v h264_videotoolbox -b:v 60k -c:a aac -b:a 32k -metadata title="Long Movie" \
    -movflags +faststart "$work/media/long_movie.mp4"
# A movie with as much on its page as real files have (chapters, cast, long texts, many
# languages, a poster): pages with little on them hide layout faults.
python3 -I "$root/scripts/fixtures/full_movie.py" "$work" "$work/media/full_movie.m4v"
port=$((20000 + RANDOM % 20000))
printf '{"name": "UI Test", "media": ["%s/media"], "port": %d, "database": "%s/db/library.db", "dlna": false}' \
    "$work" "$port" "$work" > "$work/config.json"
"$root/server/target/debug/quickavd" --config "$work/config.json" > "$work/server.log" 2>&1 &
server=$!
# The server answers at once and scans in the background: wait for the media.
for _ in $(seq 100); do
    curl -s "http://127.0.0.1:$port/api/v1/server" | grep -q '"updateId":[1-9]' && break
    sleep 0.2
done

# The Top Shelf test finds QuickAV on the Apple TV home screen by position: second, after
# Settings. New apps go to the end of the row, so the test runner is removed first and
# xcodebuild installs it again after the app (if the app was ever reinstalled, the runner
# came before it).
if [[ "$platform" == "tvOS Simulator" ]]; then
    udid="$(xcrun simctl list devices available -j | python3 -I -c '
import json, sys
for runtime, devices in json.load(sys.stdin)["devices"].items():
    for found in devices:
        if found["name"] == sys.argv[1] and "tvOS" in runtime:
            print(found["udid"])
            sys.exit()
' "$device")"
    if [[ -n "$udid" ]]; then
        xcrun simctl bootstatus "$udid" -b > /dev/null
        xcrun simctl uninstall "$udid" com.jackalworks.quickav.uitests.xctrunner 2>/dev/null || true
    fi
fi

results="${QUICKAV_TMP:-$root/clients/apple/build}/UITests-$(date +%Y%m%d-%H%M%S).xcresult"
cd "$root/clients/apple"
status=0
TEST_RUNNER_QUICKAV_TEST_SERVER="127.0.0.1:$port" xcodebuild -project QuickAV.xcodeproj -scheme QuickAV \
    -destination "platform=$platform,name=$device" ${QUICKAV_TMP:+-derivedDataPath "$QUICKAV_TMP/DerivedData-${platform%% *}"} -resultBundlePath "$results" -quiet \
    -test-timeouts-enabled YES -default-test-execution-time-allowance 180 "$@" test || status=$?
echo "results: $results"
exit "$status"
