# QuickShow — Work Log & Remaining Work

Date: 2026-12-05 · Branch: `production`
Status: **Phases 0 and 1 done** (core, media, library). 128 tests green on macOS and Alpine. The plan and every decision are in
[`Implementation.md`](Implementation.md) (Decisions log); this file records the work done, the
dependencies admitted, and what is still open.

---

## 1. Done

### 1.1 Phase 0 — repository and tooling

- [x] `server/` Cargo workspace: edition 2024, resolver 3, `rust-version = 1.88`, one version
      for every crate (`[workspace.package]`).
- [x] Eight crates from the plan, each with module documentation: `quickshow-core`, `-media`,
      `-library`, `-http`, `-api`, `-dlna`, `-server`, and the `quickshowd` binary.
- [x] Lints enforced for the whole workspace: `missing_docs` + clippy
      `missing_docs_in_private_items` (every item documented, tests included), `unsafe_code`
      forbidden, no printing from libraries (`print_stdout`/`print_stderr`/`dbg_macro`), no
      `unwrap`/`expect` outside tests, clippy pedantic.
- [x] `quickshow-core::build_info`: single source of name and version (from `Cargo.toml`).
- [x] `quickshowd --version`; command decoding unit-tested.
- [x] Every crate has a test checking its version equals the workspace version.
- [x] `justfile`: `test`, `lint`, `doc`, `deny`, `fmt`, `check`, `test-alpine`, `test-freebsd`,
      `test-all`, `version`.
- [x] `scripts/vm-test.sh`: rsync the workspace to a VM over SSH and run the tests there.
- [x] `deny.toml`: licenses, advisories, crates.io only.

### 1.2 Phase 1 — domain model (`quickshow-core`)

- [x] Tracks with exact RFC 6381 codec strings: AVC, HEVC (ISO/IEC 14496-15 Annex E), AV1
      (short form), Dolby Vision (incl. base-entry mapping `dvh1`→`hvc1`), AAC/MP3/AC-3/
      E-AC-3/AC-4/ALAC/FLAC/Opus, `tx3g`/`wvtt`/`stpp`.
- [x] Dynamic range: PQ → HDR10, HLG, Dolby Vision on top of its base layer.
- [x] ViDL tag vocabulary (`Metadata`, `stik`/`hdvd`/`rtng`, freeform tags, artwork refs).
- [x] Category rules (Music, Channels, Shows, Movies, Standalone), table-tested.

### 1.3 Phase 1 — MP4 parser (`quickshow-media`)

- [x] Own zero-copy ISO-BMFF parser; reads box headers, `ftyp` and `moov` only.
- [x] Codec configs: `avcC`, `hvcC`, `av1C`, `dvcC`/`dvvC`/`dvwC`, `colr`, `mdcv`, `clli`,
      `pasp`, `btrt`, `esds` (incl. explicit **and implicit** HE-AAC/HE-AACv2), `dac3`,
      `dec3` (Atmos/JOC), `dOps`, `dfLa`, `alac`; QuickTime sound v1/v2 and `wave`.
- [x] Sample tables: frame rate (dominant delta), derived bitrates, sample locations.
- [x] Fragmented MP4: duration and frame rate from `moof`/`tfdt`/`trun` (+`trex` defaults).
- [x] iTunes/ViDL metadata incl. whole-number `tves`/`tvsn`, UTF-16, ID3 `gnre`, cover-art
      offsets; Nero `chpl` and QuickTime chapter tracks (chapter tracks are not listed).
- [x] Safety: bounds-checked reads, entry counts checked against data present, limits on
      `moov` size, top-level boxes, tracks, chapters; property tests (random and corrupted
      input never panics).
- [x] Fixtures: `scripts/fixtures/make.sh` (ffmpeg + `tag.py` for ViDL tags), 11 files,
      436 KB, committed; expectations cross-checked with `ffprobe`.

### 1.4 Phase 1 — library (`quickshow-library`)

- [x] `FileSystem` trait (real `OsFileSystem`, in-memory `MemoryFileSystem` with symlinks
      and mtimes) and an injectable `Clock`.
- [x] `Scanner`: several roots, `.mp4`/`.m4v`/`.m4a`, hidden entries skipped, symlinks
      followed only inside the roots, loops and duplicate links detected, real paths win.
- [x] SQLite index (system `libsqlite3`, ≥ 3.35 checked at open, schema versioned via
      `user_version`, WAL): items with stable `AUTOINCREMENT` IDs, raw-byte paths
      (non-UTF-8 safe), stored `MediaInfo` JSON, indexed view columns, failure memory,
      change log.
- [x] Reconciliation: unchanged files not re-probed (size + mtime), in-place changes keep
      their ID, renames/moves/restores matched by fingerprint (SHA-256 of `moov` + size),
      vanished items kept 30 days then purged, duplicates reported and hideable, parallel
      probing without holding the database lock.
- [x] Views: category counts, Movies/Standalone grids, Show → Season → Episode, Channel →
      groupings/episodes, albums/tracks, artists, music videos, recently added, search.
- [x] Change detection: `Watch` with OS notifications (FSEvents/inotify/kqueue via
      `notify`), debounced batches, rescan on lost events, periodic fallback, daily safety
      net; real-filesystem test passes on macOS and Alpine.

## 2. Dependencies admitted

Rule (Q-RUST-2): strictly well-known crates only; each one is listed here with its reason.

| Crate | Used by | Why |
|---|---|---|
| `thiserror` 2 | `quickshow-media` | Derives `std::error::Error`/`Display` for error enums; de-facto standard, no runtime cost. |
| `proptest` 1 (dev) | `quickshow-media` | Property tests: the parser must never panic on hostile bytes. Default features off. |
| `sha2` 0.11 | `quickshow-media` | SHA-256 content fingerprints (RustCrypto). |
| `serde` 1 + `serde_json` 1 | `quickshow-core`, `quickshow-library` | Stores probe results in the index; will also serve the JSON API. |
| `rusqlite` 0.43 | `quickshow-library` | SQLite access, linked to the system `libsqlite3` (decision Q-LIB-11). |
| `notify` 9 | `quickshow-library` | OS file notifications (FSEvents, inotify, kqueue). License CC0-1.0; pulls `xxhash-rust` (BSL-1.0) — both added to the `deny.toml` allow list. |
| `tempfile` 3 (dev) | `quickshow-library` | Temporary directories for real-filesystem tests. |

## 3. Open / next

### 3.1 Test VMs

- [x] **Alpine 3.25 (aarch64)** at `dev@192.168.64.5` (UTM): `apk add rust cargo rust-clippy
      rustfmt gcc musl-dev sqlite-dev pkgconf rsync` — Rust 1.100.1, SQLite 3.54.1;
      `just test-alpine` green.
- [ ] **FreeBSD (latest, aarch64)** — not set up yet.

Setup steps for a VM:

1. Install UTM; create an **Alpine Linux (latest, aarch64)** VM and a **FreeBSD (latest,
   aarch64)** VM.
2. In each: create a user, enable `sshd`, install `rust` + `cargo` (Alpine: `apk add rust cargo
   rsync`; FreeBSD: `pkg install rust rsync`, or rustup for the latest stable), and check that
   `rustc --version` is ≥ 1.88.
3. Add `Host quickshow-alpine` / `Host quickshow-freebsd` entries to `~/.ssh/config` (or set
   `QS_ALPINE_VM` / `QS_FREEBSD_VM`).
4. `just test-all` must pass on all three systems.

### 3.2 Toolchain notes

- The dev Mac has a standalone **nightly** Rust (1.102, no rustup), so `rust-toolchain.toml`
  is ignored there. Code must stay on stable features; the VMs use stable, which checks this.
- Without rustup there are no cross targets on the Mac. x86_64 production builds: build
  natively on an x86_64 host, or install rustup later and add the
  `x86_64-unknown-linux-musl` / `x86_64-unknown-freebsd` targets (decide in Phase 5).
- `just` and `cargo-deny` were installed with `cargo install --locked` (no Homebrew).

### 3.3 Known gaps (media)

- **AV1 and Dolby Vision** are covered by hand-built byte tests only (no encoder on the
  dev Mac). Verify with real files from the test media set.
- **E-AC-3 `chan_loc` bit order** (7.1 via dependent substream) follows the spec table but
  is unverified against a real 7.1 file.
- **HDR10+** cannot be told from HDR10 without reading SEI from the stream (not in `moov`).
- **Forced subtitles**: only the `tx3g` "all samples forced" flag is read.
- **Fuzzing** with `cargo-fuzz` (nightly) not set up yet; property tests run in every test.
- AVC bit depth/chroma for high profiles without the `avcC` extension stays unknown (would
  need SPS parsing).

### 3.4 Known gaps (library)

- **Duplicate removal command** (`quickshowd duplicates --list/--remove`) belongs to the
  daemon (Phase 2); the library already lists and hides duplicates.
- **Retag + move in one step** (ViDL's retag changes `moov`) is seen as remove + add: the
  item gets a new ID. Path-only renames and content-only changes are handled.
- **Search** uses substring matching; FTS5 can replace it if libraries get very large.
- **Per-device state** (resume, watched, favourites) tables come with the API in Phase 2.
- **FreeBSD** watcher (kqueue / inotify on 15+) is untested until the FreeBSD VM exists.

### 3.5 Next

Phase 2 — HTTP server, native JSON API, capability matching, `MediaServer`, `quickshowd`;
starts with its Q&A step.
