#!/usr/bin/env bash
# Runs the app's UI tests on a simulator against a temporary quickavd with the fixtures.
#
# Usage: scripts/ui-test.sh ["Simulator device name"]
#
# Device names starting with "Apple TV" run the tvOS tests (Top Shelf), all others the
# iOS/iPadOS tests.
#
# The simulator cannot start host processes, so this script starts the server and hands
# its address to the tests (TEST_RUNNER_QUICKAV_TEST_SERVER). Screenshots of each screen
# are kept in the result bundle (printed at the end).
set -euo pipefail

device="${1:-iPhone 18 Pro}"
platform="iOS Simulator"
[[ "$device" == "Apple TV"* ]] && platform="tvOS Simulator"
root="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'kill "$server" 2>/dev/null || true; rm -rf "$work"' EXIT

(cd "$root/server" && cargo build -q -p quickavd)
mkdir -p "$work/media"
for name in movie_h264_aac.mp4 vidl_episode.m4v show_episode_hevc.mp4 music_alac.m4a hdr10_8k_hevc_eac3.mp4; do
    cp "$root/server/crates/quickav-media/tests/fixtures/$name" "$work/media/"
done
port=$((20000 + RANDOM % 20000))
printf '{"name": "UI Test", "media": ["%s/media"], "port": %d, "database": "%s/db/library.db", "dlna": false}' \
    "$work" "$port" "$work" > "$work/config.json"
"$root/server/target/debug/quickavd" --config "$work/config.json" > "$work/server.log" 2>&1 &
server=$!
sleep 1

results="$root/clients/apple/build/UITests-$(date +%Y%m%d-%H%M%S).xcresult"
cd "$root/clients/apple"
TEST_RUNNER_QUICKAV_TEST_SERVER="127.0.0.1:$port" xcodebuild -project QuickAV.xcodeproj -scheme QuickAV \
    -destination "platform=$platform,name=$device" -resultBundlePath "$results" -quiet test
echo "results: $results"
