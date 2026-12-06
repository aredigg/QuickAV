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

# Run the tests with the same flags as `just test`; the exit status is passed through.
ssh "$host" 'cd quickav/server && cargo test --workspace --all-targets'
