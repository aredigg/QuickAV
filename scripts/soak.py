#!/usr/bin/env python3
"""Soak test of a running quickavd (release check, decision Q-PKG-14).

Usage: scripts/soak.py --server HOST[:PORT] --ssh USER@HOST [--minutes 60]
                       [--large TITLE] [--import-fixture FILE]

Puts a running server under steady, mixed load and watches its memory and open files:

- clients streaming a large file completely, and others reading random ranges;
- slow clients that read a few kilobytes per second (the server must not buffer for them);
- browsing: categories, items, details, search;
- event-feed (SSE) connections that come and go;
- every few minutes a file copied into the import folder (over ssh) and removed again.

Every 30 seconds the server's resident memory and number of open files are read over ssh
(`ps` and `fstat` on FreeBSD, `/proc` on Linux). The run passes when, after a 5-minute
warm-up, memory grew by less than 32 MB and the open files are back to where they started.
A summary and the samples are printed at the end; the exit status is 0 on a pass.

Only the standard library is used.
"""

import argparse
import http.client
import json
import random
import shlex
import subprocess
import sys
import threading
import time
import urllib.parse

# How much resident memory may grow after the warm-up (bytes).
MEMORY_BUDGET = 32 * 1024 * 1024
# Warm-up before the baseline is taken (seconds): caches, SQLite pages, thread stacks.
WARM_UP = 300
# Interval between measurements (seconds).
SAMPLE_EVERY = 30


class Server:
    """The server under test: HTTP address and the ssh login used to measure it."""

    def __init__(self, address, ssh):
        host, _, port = address.partition(":")
        self.host = host
        self.port = int(port or 9393)
        self.ssh = ssh

    def connection(self, timeout=30):
        """A new HTTP connection."""
        return http.client.HTTPConnection(self.host, self.port, timeout=timeout)

    def get_json(self, path):
        """GETs a JSON document."""
        connection = self.connection()
        try:
            connection.request("GET", path)
            response = connection.getresponse()
            body = response.read()
            if response.status != 200:
                raise RuntimeError(f"GET {path}: {response.status}")
            return json.loads(body)
        finally:
            connection.close()

    def remote(self, command):
        """Runs a shell command on the server machine and returns its output."""
        result = subprocess.run(
            ["ssh", "-o", "BatchMode=yes", self.ssh, command],
            capture_output=True, text=True, timeout=60, stdin=subprocess.DEVNULL,
        )
        return result.stdout.strip()

    def measure(self):
        """Returns (resident bytes, open files) of quickavd, or None when not found."""
        script = (
            "pid=$(pgrep -x quickavd | head -1); [ -n \"$pid\" ] || exit 0; "
            "rss=$(ps -o rss= -p $pid | tr -d ' '); "
            "if [ -d /proc/$pid/fd ]; then files=$(ls /proc/$pid/fd | wc -l); "
            "else files=$(fstat -p $pid | tail -n +2 | wc -l); fi; "
            "echo $rss $files"
        )
        output = self.remote(f"doas sh -c {shlex.quote(script)} 2>/dev/null || sh -c {shlex.quote(script)}")
        parts = output.split()
        if len(parts) != 2:
            return None
        return int(parts[0]) * 1024, int(parts[1])


class Load:
    """The load threads and their counters."""

    def __init__(self, server, large_id, items, import_fixture, until):
        self.server = server
        self.large_id = large_id
        self.items = items
        self.import_fixture = import_fixture
        self.until = until
        self.lock = threading.Lock()
        self.counts = {"streamed_bytes": 0, "requests": 0, "errors": 0, "imports": 0}
        # Error kinds by worker, for the summary.
        self.error_kinds = {}

    def count(self, key, amount=1):
        """Adds to a counter."""
        with self.lock:
            self.counts[key] += amount

    def failed(self, worker, error):
        """Counts an error and remembers its kind."""
        key = f"{worker}: {type(error).__name__} {error}"[:120]
        with self.lock:
            self.counts["errors"] += 1
            self.error_kinds[key] = self.error_kinds.get(key, 0) + 1

    def running(self):
        """Whether the run is still on."""
        return time.monotonic() < self.until

    def stream_full(self):
        """Streams the large file from start to end, again and again."""
        while self.running():
            try:
                connection = self.server.connection(timeout=60)
                connection.request("GET", f"/api/v1/items/{self.large_id}/stream")
                response = connection.getresponse()
                while self.running():
                    chunk = response.read(1024 * 1024)
                    if not chunk:
                        break
                    self.count("streamed_bytes", len(chunk))
                connection.close()
                self.count("requests")
            except Exception as error:  # noqa: BLE001 - every failure counts, the run goes on
                self.failed("stream_full", error)
                time.sleep(1)

    def stream_ranges(self, size):
        """Reads random 1 MB ranges of the large file (seeking in a player)."""
        while self.running():
            try:
                start = random.randrange(0, max(size - 1024 * 1024, 1))
                connection = self.server.connection()
                connection.request(
                    "GET", f"/api/v1/items/{self.large_id}/stream",
                    headers={"Range": f"bytes={start}-{start + 1024 * 1024 - 1}"},
                )
                response = connection.getresponse()
                data = response.read()
                connection.close()
                if response.status != 206:
                    self.failed("stream_ranges", RuntimeError(f"status {response.status}"))
                self.count("streamed_bytes", len(data))
                self.count("requests")
            except Exception as error:  # noqa: BLE001 - every failure counts, the run goes on
                self.failed("stream_ranges", error)
                time.sleep(1)

    def stream_slowly(self):
        """Reads the large file at about 8 KB/s for a minute, then starts over."""
        while self.running():
            try:
                connection = self.server.connection(timeout=120)
                connection.request("GET", f"/api/v1/items/{self.large_id}/stream")
                response = connection.getresponse()
                stop = time.monotonic() + 60
                while self.running() and time.monotonic() < stop:
                    chunk = response.read(8 * 1024)
                    if not chunk:
                        break
                    self.count("streamed_bytes", len(chunk))
                    time.sleep(1)
                connection.close()
                self.count("requests")
            except Exception as error:  # noqa: BLE001 - every failure counts, the run goes on
                self.failed("stream_slowly", error)
                time.sleep(1)

    def browse(self):
        """Lists categories and items, opens details and searches, like an app: over one
        kept-alive connection (opening hundreds of new connections per second exhausts the
        client's ports against the server's TIME_WAIT, which is not a server fault)."""
        paths = ["/api/v1/server", "/api/v1/categories", "/api/v1/recent?limit=30"]
        for category in ["movies", "shows", "channels", "standalone", "music"]:
            paths.append(f"/api/v1/categories/{category}/items?limit=100")
        connection = self.server.connection()
        while self.running():
            try:
                path = random.choice(paths)
                if random.random() < 0.3 and self.items:
                    path = f"/api/v1/items/{random.choice(self.items)}"
                elif random.random() < 0.1:
                    path = "/api/v1/search?" + urllib.parse.urlencode({"q": random.choice(["test", "a", "movie"])})
                connection.request("GET", path)
                response = connection.getresponse()
                body = response.read()
                if response.status != 200:
                    raise RuntimeError(f"GET {path}: {response.status}")
                json.loads(body)
                self.count("requests")
            except Exception as error:  # noqa: BLE001 - every failure counts, the run goes on
                self.failed("browse", error)
                connection.close()
                connection = self.server.connection()
            time.sleep(0.2)
        connection.close()

    def events(self):
        """Opens the event feed, reads it for a while, closes it, repeats."""
        while self.running():
            try:
                connection = self.server.connection(timeout=60)
                connection.request("GET", "/api/v1/events", headers={"Accept": "text/event-stream"})
                response = connection.getresponse()
                stop = time.monotonic() + random.uniform(5, 40)
                while self.running() and time.monotonic() < stop:
                    if not response.fp.readline():
                        break
                connection.close()
                self.count("requests")
            except Exception as error:  # noqa: BLE001 - every failure counts, the run goes on
                self.failed("events", error)
                time.sleep(1)

    def imports(self):
        """Every 3 minutes: copies a file into the import folder, then removes it again."""
        if not self.import_fixture:
            return
        source, folder = self.import_fixture
        while self.running():
            for _ in range(180):
                if not self.running():
                    return
                time.sleep(1)
            name = f"soak-{int(time.time())}.mp4"
            self.server.remote(f"cp {shlex.quote(source)} {shlex.quote(folder + '/Import/' + name)}")
            self.count("imports")


def main():
    """Runs the soak test."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--server", required=True, help="HOST[:PORT] of quickavd")
    parser.add_argument("--ssh", required=True, help="ssh login on the server machine")
    parser.add_argument("--minutes", type=float, default=60)
    parser.add_argument("--large", default="Soak Large", help="title of the large file")
    parser.add_argument("--import-fixture", nargs=2, metavar=("FILE", "MEDIA_FOLDER"),
                        help="a file on the server to copy into MEDIA_FOLDER/Import regularly")
    args = parser.parse_args()

    server = Server(args.server, args.ssh)
    found = server.get_json("/api/v1/search?" + urllib.parse.urlencode({"q": args.large}))
    large = next((item for item in found if item.get("title") == args.large), None)
    if large is None:
        sys.exit(f"soak: no item titled {args.large!r} on the server")
    connection = server.connection()
    connection.request("HEAD", f"/api/v1/items/{large['id']}/stream")
    response = connection.getresponse()
    size = int(response.getheader("Content-Length", "0"))
    connection.close()
    items = []
    for category in ["movies", "shows", "channels", "standalone", "music"]:
        items += [item["id"] for item in server.get_json(f"/api/v1/categories/{category}/items?limit=100")]
    print(f"soak: {args.minutes:g} min against {args.server}; large file {size / 1e9:.1f} GB, {len(items)} items")

    until = time.monotonic() + args.minutes * 60
    load = Load(server, large["id"], items, args.import_fixture, until)
    workers = (
        [load.stream_full] * 2 + [lambda: load.stream_ranges(size)] * 3 + [load.stream_slowly] * 4
        + [load.browse] * 3 + [load.events] * 3 + [load.imports]
    )
    threads = [threading.Thread(target=worker, daemon=True) for worker in workers]
    for thread in threads:
        thread.start()

    started = time.monotonic()
    samples = []
    while time.monotonic() < until:
        sample = server.measure()
        elapsed = time.monotonic() - started
        if sample:
            samples.append((elapsed, *sample))
            with load.lock:
                counts = dict(load.counts)
            print(f"  {elapsed / 60:6.1f} min  rss {sample[0] / 2**20:7.1f} MB  files {sample[1]:4d}"
                  f"  streamed {counts['streamed_bytes'] / 1e9:8.1f} GB  requests {counts['requests']:7d}"
                  f"  errors {counts['errors']}", flush=True)
        else:
            print(f"  {elapsed / 60:6.1f} min  quickavd not found", flush=True)
        time.sleep(SAMPLE_EVERY)
    for thread in threads:
        thread.join(timeout=150)
    time.sleep(10)
    final = server.measure()

    baseline = [s for s in samples if s[0] >= WARM_UP]
    if not baseline or final is None:
        sys.exit("soak: too short or the server disappeared")
    start_rss, start_files = baseline[0][1], baseline[0][2]
    peak_rss = max(s[1] for s in baseline)
    growth = final[0] - start_rss
    print(f"soak: memory after warm-up {start_rss / 2**20:.1f} MB, peak {peak_rss / 2**20:.1f} MB, "
          f"end {final[0] / 2**20:.1f} MB (growth {growth / 2**20:+.1f} MB, budget {MEMORY_BUDGET / 2**20:.0f} MB)")
    print(f"soak: open files after warm-up {start_files}, end {final[1]}")
    print(f"soak: streamed {load.counts['streamed_bytes'] / 1e9:.1f} GB in {load.counts['requests']} requests, "
          f"{load.counts['errors']} errors, {load.counts['imports']} imports")
    for kind, count in sorted(load.error_kinds.items(), key=lambda entry: -entry[1]):
        print(f"soak: error x{count}: {kind}")
    passed = growth < MEMORY_BUDGET and final[1] <= start_files
    print("soak: PASS" if passed else "soak: FAIL")
    sys.exit(0 if passed else 1)


if __name__ == "__main__":
    main()
