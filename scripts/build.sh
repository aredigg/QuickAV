#!/bin/sh
# Builds the release programs (`make`) or runs the server tests (`make check`), with the
# cargo found by ./configure.
#
# Usage: sh scripts/build.sh [check]
set -eu
root="$(cd "$(dirname "$0")/.." && pwd)"
. "$root/build/config.sh"
cd "$root/server"
if [ "${1:-}" = check ]; then
    "$cargo" test --workspace --locked
else
    "$cargo" build --release --locked -p quickavd -p quickav-admin
    echo "Built server/target/release/quickavd and quickav-admin. Next: make install (as root)."
fi
