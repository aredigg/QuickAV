#!/usr/bin/env bash
# Runs the server test suite inside a test VM.
#
# Usage: scripts/vm-test.sh <ssh-host>
#
# Copies the server workspace (without build output) to ~/quickav on the VM with rsync, then
# runs `cargo test` there, so Linux/musl and FreeBSD behavior (sockets, multicast, file
# watching) is tested on the real OS. The VM needs rust (via rustup or the OS package), rsync
# and an SSH login set up in ~/.ssh/config. See TODO.md, "Test VMs".
set -euo pipefail

host="${1:?usage: $0 <ssh-host>}"
root="$(cd "$(dirname "$0")/.." && pwd)"

# rsync does not create missing parent directories on the remote side.
ssh "$host" 'mkdir -p quickav/server quickav/protocol'

# Sync the sources; build output stays on the VM between runs so rebuilds are incremental.
rsync -az --delete --exclude target/ "$root/server/" "$host:quickav/server/"
# The API tests compare against the golden files shared with the clients.
rsync -az --delete "$root/protocol/" "$host:quickav/protocol/"

# Make sure the tests run on exactly this checkout: compare a digest of every source file
# (path order, content hashes only) on both sides and stop if they differ. (A mistyped
# destination once sent a copy elsewhere while rsync reported success.)
tree_digest='
    hash() { if command -v sha256sum >/dev/null; then sha256sum "$@"; elif command -v sha256 >/dev/null; then sha256 -r "$@"; else shasum -a 256 "$@"; fi; }
    find server protocol -type f -not -path "server/target/*" | LC_ALL=C sort | while read -r f; do hash "$f"; done | awk "{print \$1}" | (if command -v sha256sum >/dev/null; then sha256sum; elif command -v sha256 >/dev/null; then sha256; else shasum -a 256; fi) | awk "{print \$1}"'
local_digest="$(cd "$root" && sh -c "$tree_digest")"
remote_digest="$(ssh "$host" "cd quickav && sh -c '$(printf %s "$tree_digest" | sed "s/'/'\\\\''/g")'")"
if [ "$local_digest" != "$remote_digest" ]; then
    echo "vm-test: the copy on $host differs from this checkout (sync failed)" >&2
    exit 1
fi

# Run the tests with the same flags as `just test`; the exit status is passed through.
ssh "$host" 'cd quickav/server && cargo test --workspace --all-targets'
