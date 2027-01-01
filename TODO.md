# QuickAV — Work Log & Remaining Work

Updated: 2027-01-01 · Branch: `production`

The plan and every technical decision are in [`Implementation.md`](Implementation.md)
(Decisions log); the apps' UI/UX and its decisions are in [`Design.md`](Design.md);
this file records the work done, the dependencies admitted, and what is still open. The
phase table is updated whenever a phase (or a part of one) is completed.

| Phase | Content | Status |
|---|---|---|
| 0 | Repository, lints, toolchains, test runners | **Done** |
| 1 | `core`, `media` (MP4 parser), `library` | **Done** (open: real AV1/DV/7.1 files, fuzzing — §3.3) |
| 2 | HTTP, API, capabilities, server, `quickavd`, PIN, admin, Bonjour, fixtures | **Done** |
| 2b | DLNA (best effort) | **Done** — checked by the user with an LG TV (2026-12-07) |
| 3 | Apple: `QuickAVKit` + apps | **Nearly done** — macOS app and iPhone checked by the user; open: Apple TV device incl. Top Shelf (§1.15) |
| 3b | Import folder for new media (requested 2026-12-07) | **Done** (§1.16) |
| 4 | Windows/Android/Linux client framework | Postponed (decided) |
| 5 | Packaging (rc.d, OpenRC), docs, soak | **Nearly done** — install, packages, macOS app, README risks, release checklist, soak passed; open: macOS service and app tried by the user (§1.17) |
| UX | UI/UX rework of the apps ([`Design.md`](Design.md), Q-UX-1…47) | **In progress** — design written and answered; server steps 1–8 done (§1.18); apps steps 1–7 done (QuickAVKit models, app shell, server and profile screens, Home, category screens, detail page, music screen; §1.19), and layout B (first version); next: trying it all with real files on devices, then the list of changes |

Tests: 343 server tests green on macOS (arm64) and FreeBSD 15.1 (amd64), 306 on Alpine 3.25
(aarch64, now at `dev@192.168.64.19`; UTM hands out a new address now and then); 114
QuickAVKit tests; UI tests on iPhone (18, layout A), iPad held sideways (18, layout B) and
Apple TV (10) simulators.

UI/UX rework started 2026-12-17 (Q-UX-1): the design is written in [`Design.md`](Design.md)
first, with each item marked implemented or not; then the apps follow it.

---

## 1. Done

### 1.1 Phase 0 — repository and tooling

- [x] `server/` Cargo workspace: edition 2024, resolver 3, `rust-version = 1.88`, one version
      for every crate (`[workspace.package]`).
- [x] Eight crates from the plan, each with module documentation: `quickav-core`, `-media`,
      `-library`, `-http`, `-api`, `-dlna`, `-server`, and the `quickavd` binary.
- [x] Lints enforced for the whole workspace: `missing_docs` + clippy
      `missing_docs_in_private_items` (every item documented, tests included), `unsafe_code`
      forbidden, no printing from libraries (`print_stdout`/`print_stderr`/`dbg_macro`), no
      `unwrap`/`expect` outside tests, clippy pedantic.
- [x] `quickav-core::build_info`: single source of name and version (from `Cargo.toml`).
- [x] `quickavd --version`; command decoding unit-tested.
- [x] Every crate has a test checking its version equals the workspace version.
- [x] `justfile`: `test`, `lint`, `doc`, `deny`, `fmt`, `check`, `test-alpine`, `test-freebsd`,
      `test-all`, `version`.
- [x] `scripts/vm-test.sh`: rsync the workspace to a VM over SSH and run the tests there.
- [x] `deny.toml`: licenses, advisories, crates.io only.

### 1.2 Phase 1 — domain model (`quickav-core`)

- [x] Tracks with exact RFC 6381 codec strings: AVC, HEVC (ISO/IEC 14496-15 Annex E), AV1
      (short form), Dolby Vision (incl. base-entry mapping `dvh1`→`hvc1`), AAC/MP3/AC-3/
      E-AC-3/AC-4/ALAC/FLAC/Opus, `tx3g`/`wvtt`/`stpp`.
- [x] Dynamic range: PQ → HDR10, HLG, Dolby Vision on top of its base layer.
- [x] ViDL tag vocabulary (`Metadata`, `stik`/`hdvd`/`rtng`, freeform tags, artwork refs).
- [x] Category rules (Music, Channels, Shows, Movies, Standalone), table-tested.

### 1.3 Phase 1 — MP4 parser (`quickav-media`)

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

### 1.4 Phase 1 — library (`quickav-library`)

- [x] `FileSystem` trait (real `OsFileSystem`, in-memory `MemoryFileSystem` with symlinks
      and mtimes) and an injectable `Clock`.
- [x] `Scanner`: several roots, `.mp4`/`.m4v`/`.m4a`, hidden entries skipped, symlinks
      followed only inside the roots, loops and duplicate links detected, real paths win.
- [x] SQLite index (system `libsqlite3`, ≥ 3.35 checked at open, schema versioned via
      `user_version`, WAL): items with stable `AUTOINCREMENT` IDs, raw-byte paths
      (non-UTF-8 safe), stored `MediaInfo` JSON, indexed view columns, failure memory,
      change log.
- [x] Reconciliation: unchanged files not re-probed (size + mtime), in-place changes keep
      their ID, renames/moves/restores matched by fingerprint (SHA-256 of sampled media data),
      vanished items kept 30 days then purged, fingerprints sampled from the media data so
      retag + move keeps the ID (Q-LIB-12), duplicates reported and hideable, parallel
      probing without holding the database lock.
- [x] Views: category counts, Movies/Standalone grids, Show → Season → Episode, Channel →
      groupings/episodes, albums/tracks, artists, music videos, recently added, search.
- [x] Change detection: `Watch` with OS notifications (FSEvents/inotify/kqueue via
      `notify`), debounced batches, rescan on lost events, periodic fallback, daily safety
      net; real-filesystem test passes on macOS and Alpine.

### 1.5 Phase 2 — HTTP server (`quickav-http`)

- [x] Own HTTP/1.1 server on tokio: incremental parser (64 KiB header cap, lenient line
      endings, UPnP methods, no obsolete folding), case- and order-preserving headers,
      percent-decoded paths and queries, `Content-Length` request bodies only (chunked
      refused against smuggling), `Expect: 100-continue`.
- [x] Responses: empty, bytes, file ranges streamed from disk in 256 KiB chunks, bounded
      streams (chunked on HTTP/1.1 keep-alive, raw + close otherwise); automatic `Date`
      (own IMF-fixdate formatter), `Server`, `Content-Length`, `Connection`.
- [x] Single byte ranges incl. suffix ranges, 416 for unsatisfiable, 64-bit sizes.
- [x] Keep-alive and pipelining, `Connection: close` and HTTP/1.0 honoured, request
      timeouts, connection cap with backpressure, peer filter, separate IPv4/IPv6-only
      listeners, `stop()` aborts every connection and frees the port.

### 1.6 Phase 2 — capabilities and profiles

- [x] `ClientCapabilities` / `Playability` in core: exact codec-string membership, display
      limits (size, frame rate), Dolby Vision with base-layer fallback, reasons per track.
- [x] Library schema v2 (migrated in place, codecs backfilled): profiles (no passwords,
      case-insensitive unique names), per-profile resume/watched/favourite with the 95 %
      watched rule, continue watching, up next, favourites, the library codec set.

### 1.7 Phase 2 — native API (`quickav-api`)

- [x] All v1 endpoints (see `protocol/openapi.yaml`): server info, codecs, sessions,
      categories, shows/seasons/episodes, channels/groupings/episodes, albums/tracks,
      artists/music videos, recent, search, duplicates and hiding, item details with
      tracks/chapters/metadata/artwork/playability, original-file streaming with ranges,
      artwork, profiles and state, continue watching, up next, favourites.
- [x] Server-Sent Events: `hello`, `item` (with sequence IDs, replay via
      `Last-Event-ID`, `reset` when the log is too short), `codecs`, `profiles`, `state`,
      30 s pings.
- [x] Guards: DNS-rebinding `Host` policy (R1), JSON-only writes (R2), in-memory sessions
      with idle expiry and a cap (R6); SQLite work on the blocking pool.

### 1.8 Phase 2 — server and daemon (`quickav-server`, `quickavd`)

- [x] JSON configuration with platform defaults, unknown options rejected
      (`docs/configuration.md`).
- [x] `MediaServer`: fail-hard startup (media folders, database, port), stable server ID
      (`server.id`), initial scan, IPv4 + IPv6 listeners (IPv4-only fallback), private-
      address peer filter incl. CGNAT/ULA (R7), watcher thread → scans → `item`/`codecs`
      events, clean stop.
- [x] `quickavd`: `--config`, `--version`, `--help`; single ready line
      (`QuickAV <version> ready — serving <ip>:<port>`); opt-in logging to stderr via an
      injected logger (libraries never print); SIGINT/SIGTERM shutdown. Verified live on
      macOS.

### 1.9 Phase 2 — PIN locks

- [x] Library schema v3: `settings`, `locks`, per-item `explicit` and computed `locked`
      flags; locks only active while a PIN is set; salted SHA-256 PIN (4–8 digits);
      folder locks (canonical, inside the roots) and the explicit switch; every flip is
      logged as an `updated` change.
- [x] Every view takes an `Access` level (`Full`/`Restricted`); restricted queries add
      `locked = 0` to each visibility condition, so counts, paging, search, details,
      streams and artwork never reveal locked media.
- [x] API: `POST /unlock` (24 h in-memory tokens, 5 wrong PINs per address per minute →
      429), `X-QuickAV-Unlock`, `pinRequired`/`unlocked` in `/server`; the server
      publishes update-ID changes made by other processes (the admin tool).

### 1.10 Phase 2 — `quickav-admin`

- [x] Separate tool (Q-ADMIN-1) on the same configuration and database: `status`, `scan`,
      `duplicates list|hide|unhide|remove --yes`, `pin set|remove` (PIN from stdin),
      `lock list|add|remove|explicit on|off`; documented in `docs/admin.md`.

### 1.11 Phase 2 — Bonjour (`quickav-mdns`)

- [x] Own mDNS/DNS-SD responder: DNS message parsing with compression (loop-safe),
      PTR/SRV/TXT/A records, browse/resolve/address/enumeration answers, multicast and
      legacy-unicast replies, two announcements, goodbyes on stop, port 5353 shared via
      `SO_REUSEADDR`/`SO_REUSEPORT`.
- [x] Integrated in `MediaServer`; verified live with macOS `dns-sd -B` / `-L`.
- [ ] IPv6 (`ff02::fb`) announcements; probing/conflict renaming of the instance name
      (two servers with the same name would show twice).

### 1.12 Phase 2 — DLNA (`quickav-dlna`, best effort)

- [x] SSDP: five targets, alive burst at start and every 15 min, `M-SEARCH` answers with
      MX jitter, byebye on stop, private peers only, 10 answers/s per peer (R4).
- [x] Device description (`DMS-1.50`) and SCPDs; SOAP parsing (prefixes, entities, CDATA)
      and fault envelopes.
- [x] ContentDirectory Browse (metadata and children, paging) over the five categories:
      shows → seasons → episodes, channels, music → albums/artists, movies, standalone;
      object IDs with percent-encoded names; DIDL-Lite with classes, `protocolInfo`
      (`OP=01;CI=0`, no transcoding), size, `H:MM:SS` duration, resolution, artwork.
      Always restricted access (locked media never visible). Sort/search capabilities,
      `GetSystemUpdateID`; ConnectionManager actions.
- [x] GENA: subscribe/renew/unsubscribe, TIMEOUT clamped 60–86400, 412 for unknown SIDs,
      callbacks only to the subscriber's own IP (R3), initial and change events with
      sequence numbers, concurrent delivery with 10 s timeouts.
- [x] `/dlna/media/{id}` with `transferMode.dlna.org` / `contentFeatures.dlna.org`.
- [x] Verified live on macOS: multicast `M-SEARCH`, description, Browse.
- [ ] DLNA profile names (`DLNA.ORG_PN`) are not sent; a test with a real TV/VLC is still
      to do (devices to be chosen).

### 1.13 Phase 2 — golden fixtures

- [x] `protocol/fixtures/*.json`: 13 normalised real API responses, compared by the
      `golden_fixtures` test on every run (regenerate with `QUICKAV_UPDATE_GOLDEN=1`);
      the VM script now syncs `protocol/` too.

### 1.14 Phase 3 — `QuickAVKit` (Swift package)

- [x] Swift 6.4, macOS/iOS/tvOS 27, no third-party packages.
- [x] Codable models for every API shape, verified against `protocol/fixtures` (which caught a
      bug in the server's golden-file normaliser: category IDs were overwritten).
- [x] `APIClient` actor: per-segment percent-encoding, typed errors, session and unlock
      headers, transparent re-registration on `unknown_session`, stream/artwork URLs.
- [x] `EventStream`: SSE parser, reconnect with backoff, `Last-Event-ID` resume.
- [x] `ServerDiscovery` (Network.framework Bonjour, TXT `id`, IPv4 resolution),
      `CapabilityProbe` (`AVURLAsset.isPlayableExtendedMIMEType` per codec string),
      `ServerStore` (`UserDefaults`), `KeychainStore` (unlock tokens).
- [x] 16 swift-testing tests incl. an end-to-end suite against the real `quickavd`.
- [x] `scripts/check-swift-docs.py`: every Swift declaration documented (members, not
      locals); `just test-apple`, `just lint-apple` (also builds for iOS and tvOS).

### 1.15 Phase 3 — the app (first pass)

- [x] Multiplatform SwiftUI target (macOS, iOS, iPadOS, tvOS) builds warning-free on all
      platforms: server picker (Bonjour + address), profile picker, sidebar/tab library
      (Home, Movies, Shows, Channels, Standalone, Music, Settings, Search).
- [x] Home rows (continue watching, up next, recently added), category grids with paging,
      Show → Season → Episode, Channel with grouping filter, Albums/Artists, search,
      settings (server, profile, PIN unlock, hide-unplayable, duplicates).
- [x] Item detail: artwork, description, technical details, "can't play" reasons, play /
      resume / start over / watched / favourite, chapters.
- [x] Video: system player (audio/subtitle selection, chapters, PiP, AirPlay; tvOS
      display-criteria matching), resume, progress saved every 10 s, watched at end.
- [x] Music: queue, shuffle, repeat, background audio, Now Playing + remote commands, mini
      player.
- [x] Verified on iPhone, iPad and Apple TV simulators (screenshots); UI test target
      (`QuickAVUITests`) drives home → movies → detail → player and search, run by
      `just ui-test-apple` against a temporary server; launch arguments `-QuickAVServer`,
      `-QuickAVProfile` for automation.
- [x] iPhone uses four tabs (Home, Library list, Search, Settings); iPad/Mac/TV keep the
      sidebar with one tab per category (SwiftUI mis-selects a search tab in the iPhone
      "More" overflow).
- [x] Placeholder icons (`scripts/make-placeholder-icons.py` writes `Assets.xcassets`):
      iOS/iPadOS 1024 px, macOS rounded square in all sizes, tvOS layered icon (front/back
      for parallax), App Store icon and static Top Shelf images. Replace with real artwork.
- [x] tvOS Top Shelf (Q-SHELF-1): `QuickAVTopShelf` extension (generic
      `com.apple.product-type.app-extension`; the old `tv-app-extension` type links
      `_TVExtensionMain`, which exits with status 3 on tvOS 27) on `TopShelfFeed` and
      `DeepLink` in QuickAVKit (tested, incl. "locked media never shown while the app is
      unlocked"); the app handles `quickav://` links (details, or play/resume) and refreshes
      the shelf when its rows change. `just ui-test-tv` checks the shelf and opening an item
      from it on the Apple TV simulator. Extension logs: category `TopShelf`.
- [x] Closing and sleeping (Q-LIFE-1): the player saves the position when the app leaves
      the foreground (with background time on iOS/tvOS) and before Cmd-Q on macOS; in the
      background the app drops the event connection and on return catches up (PIN unlock
      re-checked, profiles, home rows, open screens reloaded, events resumed from the last
      update ID). Fixed: the event stream missed changes after a reconnect when it had not
      seen an item event yet; a `quickav://` link that launched the app was dropped (task
      cancelled itself). Tests: `LifecycleTests` (server restarts while "asleep", file
      added meanwhile, unlock lost) and UI tests `testClosingSavesPosition`,
      `testReturningFromBackgroundCatchesUp` (iOS, tvOS); `ui-test.sh` generates a 60 s
      "Long Movie" and limits each test to 3 minutes.
- [x] Music crash fixed: the mini player (a safe-area inset) did not see the
      `MusicPlayer` environment and crashed as soon as music played; the environment is now
      the outermost modifier, and screens opened from links have their own mini player.
      The play/pause state follows the player (`timeControlStatus`), so system pauses
      (calls, headphones, Siri) and stalls show correctly; audio sessions are activated
      asynchronously. UI test `testPlayMusic` (iOS, tvOS) plays the ALAC fixture.
- [x] Subtitle and audio track switching (Phase 3 exit criterion): new fixture
      `movie_two_audio.mp4` (English + Norwegian AAC in one alternate group, English
      `mov_text`), probed in `fixtures.rs`; `MediaSelectionTests` streams it from
      `quickavd` through AVFoundation and checks the audio and subtitle options the system
      player shows, and that selecting Norwegian works. On `blackduck` and in the UI test
      server as "Two Languages" for checks on devices.
- [x] From the user's simulator logs (2026-12-07):
      - Playback stayed paused after leaving and returning to the app (the system pauses
        video in the background); the player now remembers whether it was playing when the
        app left the foreground and continues on return. UI test
        `testPlaybackContinuesAfterReturning` (iOS, tvOS) failed before the fix.
      - A saved server at an old address (DHCP change, here the VM's move to .6) made the
        app wait up to 60 s and fail: the first contact now times out after 5 s, and the
        same server is then found by its ID with Bonjour, its new address saved and the
        profile kept; otherwise the server picker shows. Tests `MovedServerTests`.
      - The player's info panel (tvOS swipe-down, iOS) gets the title, subtitle and
        description as external metadata.
- [x] From the user's macOS log (2026-12-07): grids could show an item twice (SwiftUI
      "ID occurs multiple times"): overlapping page loads, or a page arriving after a reload,
      appended the same page again. Paging moved to `ItemPager` (QuickAVKit): one load at a
      time, stale pages dropped, IDs de-duplicated; tests fail (not hang) on the old
      behaviour. The macOS player view now starts at the sheet's size (AVKit reported
      conflicting constraints and a layout recursion at size zero). The rest of that log is
      system noise (sandbox lookups, AirPlay probing, translation, Fig/VRP internals;
      `onChange(of: Double)` comes from AVKit's controls, not QuickAV).
- [ ] macOS UI tests (incl. `testQuittingSavesPosition`) not run yet: they take over the
      Mac's screen and need the Accessibility permission for the test runner.
- [ ] Top Shelf on a real Apple TV (part of the device check): App Group signing with the
      team, local network access from the extension, artwork loading over plain HTTP.
- [x] macOS app and the iPhone app checked by the user on real hardware against the
      servers (2026-12-07).
- [ ] Apple TV device check by the user, including the Top Shelf.

### 1.16 Import folder (Q-IMP-1…5) and version 0.5.0

- [x] Version 0.5.0 (server and apps).
- [x] `Probe::verify` (quickav-media): strict integrity check — boxes past the end,
      missing/unreadable codec configuration (avcC, hvcC, av1C, esds, ALAC), samples past the
      end or not all located, NAL (AVC/HEVC) and OBU (AV1) framing per video sample. Tests
      make damaged copies of the fixtures for AVC, HEVC, AV1, AAC and ALAC (truncated,
      missing configuration, broken framing); a check with the framing disabled fails them.
- [x] New fixture `av1_aac.mp4` (SVT-AV1 on the Alpine VM, Q-TEST-3).
- [x] `Importer` (quickav-library): `Import` in the first media folder, left out of the
      library; waits 10 s after the last write; not MP4 → deleted silently; damaged →
      deleted with a log warning after 10 min untouched (until then it may be a copy still
      arriving); same fingerprint as a present item → deleted silently; otherwise moved to
      `Movies/…`, `Shows/…`, `Channels/…`, `Music/…`, `Standalone/…` by tags, wrong
      extensions fixed; name clashes renumber all files ` (1)`, ` (2)`, … by metadata date,
      then file date, then clock (library keeps the item IDs through the renames); moves
      across filesystems copy → sync → verify → rename → delete; dotfiles untouched,
      emptied subfolders removed. Tests: `tests/import.rs` (8) and a server test.
- [x] Server: import thread woken by the watcher (idle otherwise; every minute without OS
      notifications); moved files are scanned at once. Checked on `blackduck` with the
      ZFS media folder (imported, duplicate and non-MP4 deleted).
- [x] Docs: README (non-MP4 files are deleted without warning), configuration guide.

### 1.17 Phase 5 — packaging

- [x] `./configure` (no questions; detects FreeBSD/Alpine/macOS; checks Rust ≥ 1.88, make,
      pkgconf, SQLite, cc; prints the install command for anything missing; `--prefix`,
      `--sysconfdir`, `--localstatedir`) and a Makefile for BSD and GNU make (`all`, `check`,
      `install`, `uninstall` with `KEEP_DATA=1`, `app`, `install-app`, `clean`; `DESTDIR`).
- [x] `scripts/install.sh`: programs, docs, service, log rotation, default config only if
      none, service user (removed on uninstall only if install created it), folders,
      enable + (re)start; uninstall never deletes media. Services: FreeBSD rc.d with
      daemon(8) + newsyslog, Alpine OpenRC supervise-daemon + logrotate, macOS LaunchDaemon.
      Tested on blackduck (install, upgrade) and the Alpine VM (full cycle); macOS staged.
- [x] FreeBSD port and Alpine APKBUILD for local packages (built and installed/removed on
      both machines).
- [x] QuickAV Server.app (`make app`): menu-bar app bundling quickavd, media folders,
      log, Start at Login; signed with the best available identity.
- [x] Soak test passed on blackduck (2026-12-07): 75 min, 220 GB in 77 598 requests
      (full and range streams of a 6.8 GB file, slow readers, browsing, SSE churn, 24
      imports), memory 38.8 → 45.2 MB after warm-up (+6.5 MB, budget 32), open files 48 →
      30, no server errors. The 17 client errors (0.02 %) were connection resets/timeouts
      from opening a new TCP connection per browse request (~250/s): the Mac's ports wrap
      faster than the servers' 60 s TIME_WAIT. Kept-alive connections gave 0 errors in
      1.07 M requests (Alpine VM) and 99 000 (blackduck); the soak now browses over kept-
      alive connections like the apps, and reports error kinds.
- [ ] User checks: the macOS system service (`sudo make install` on a Mac) and the app.
- [ ] Log rotation on macOS (newsyslog cannot truncate a file the server keeps open).
- [x] README security section (accepted risks) and `docs/release.md` (release checklist).

### 1.18 UI/UX rework — server groundwork (Design.md Q-UX-…)

Six steps before the apps change: (1) new tags, (2) background images and their import,
(3) profile emoji, (4) season and channel posters, (5) sorting and filters, (6) the detail
API with ready-made tag values.

- [x] Step 1 — new tags (Q-MEDIA-6, Q-MEDIA-7): work, movement name, movement number and
      count, "show work and movement" (`©wrk`, `©mvn`, `©mvi`, `©mvc`, `shwm`); the content
      rating from `iTunEXTC` (`mpaa|R|400|` → `R`); cast and crew from the `iTunMOVI`
      property list (cast with an optional `character`/`role` key, directors, co-directors,
      producers, screenwriters); music credits from `involvedpeople` (`Role:Name;…`) and
      `performer` (`Name (instrument)` lines). Freeform tags with several values keep them
      all (joined by newlines); tag names are matched without regard to case. Audio bit
      depth (ALAC) was already read. A small property-list reader of our own
      (`quickav-media/src/plist.rs`, no new crate, property-tested against panics); the XML
      unescaping moved from DLNA to `quickav_core::xml` to be shared. Schema version 4:
      every file is read again on the first scan after the upgrade (same IDs and state).
      Not in the API yet (step 6). Not verified with real files carrying these tags yet.
- [x] Step 2 — background images (Q-MEDIA-2c, Q-IMP-6): looked up when asked for
      (`quickav-library/src/background.rs`; no index, no rescan): for an item its own
      `<name>.background.jpg|jpeg|webp`, then `background.*` in its folder and the folder
      above; for a show/channel/album only the folder images; for an artist the folder above
      the album. Never a shared `background.*` in a media root; symlinks only inside the
      root; locked items have none. `GET /api/v1/items/{id}/background?for=item|show|
      channel|album|artist` (OpenAPI updated). The importer moves images with their media
      (own image takes the new name; folder image to the show/channel/album folder, or the
      single movie's own image), lets them wait for their media, remembers moves for an
      hour, deletes orphans, and renumbers library files' own images in name clashes.
      Docs: `docs/configuration.md` (import table, "Background images"), README.
- [x] Step 3 — profile emoji (Q-STATE-3): schema version 5 adds `profiles.emoji`; existing
      profiles get a random one from a set of 32 (animals and things); a new profile gets the
      chosen emoji or a random one. Exactly one emoji is accepted (ZWJ sequences, skin tones,
      flags; no text, no two emoji). `POST /profiles` takes an optional `emoji`; `PATCH
      /profiles/{id}` changes name, emoji or both, all or nothing (`update_profile`);
      `invalid_emoji` (422). Golden `profile.json` and OpenAPI updated. The Swift model
      follows with the apps.
- [x] Step 4 — season and channel posters (Q-LIB-13): schema version 6 adds `released`
      (the date tag reduced to `YYYY[-MM[-DD]]`, filled from the stored descriptions; index
      for sorting by date). One episode order everywhere — episode number, then release
      date, then title (`index::episode_order`): show posters are the first regular episode
      (specials, season 0, last), season and channel posters their first episode; season
      and channel episode lists and "up next" use the same order. The API needed no change:
      groups already carry the `representative` item whose artwork is the poster. A test
      helper turns a fresh database into any older schema version for migration tests.
- [x] Step 5 — sorting and filters (Q-API-8): schema version 7 adds the genre, the size of
      the largest video track, an HDR flag (HDR10, HLG or Dolby Vision) and a `people`
      table (from `iTunMOVI`, rewritten whenever a file is read; filled from the stored
      descriptions on upgrade). `ListOptions` (`quickav-library/src/lists.rs`): sort by
      title or release date (missing dates last), reverse; filters genre and person (ASCII
      case ignored), 4K (longer side ≥ 3500, so vertical video counts by its height), HDR,
      decade, unwatched and favourites (these two need a profile: `profile_required`, 400).
      All in the query, before paging. Shows and channels are listed when any episode
      matches (count stays the whole show; date = first release). The old list methods
      now use the same queries. API: `sort`, `reverse`, `genre`, `uhd`, `hdr`, `person`,
      `decade`, `unwatched`, `favorites` on category items, `/shows`, season episodes,
      `/channels` and channel episodes; `GET /categories/{id}/filters` gives a category's
      genres, decades, people and whether it has 4K/HDR (golden `filters.json`). OpenAPI
      updated.
- [x] Step 6 — detail API with tag values (Q-API-9): the tag rules of Design.md §5.5.3
      live in `quickav_core::tags` (unit-tested): shape from the display aspect ratio
      (pixel aspect applied), resolution class by width or height when vertical, whole
      frame rate, HDR kind (Dolby Vision first; HDR10+ shows as HDR10), codec names, sample
      rate as shown in kHz, bit depth (12/16/20/24/32 only), Dolby Atmos, and language plus
      a two-letter country from the language tag. `GET /items/{id}` gives each track a
      `tags` object with these values, the item `tags` (grouping; rating, or `Explicit`),
      and in `metadata` the rating, work, movement (number, count, show), people (job,
      name, character) and music credits. Albums carry `explicit` (any track), total
      `durationSeconds` and `genre`. `playable=only` now drops unplayable items before
      paging (category items, channel episodes, recent, search), so pages are full. Golden
      fixtures and OpenAPI updated. The apps spell out languages and map the codes to
      their texts.
- [x] Step 7 — for the category screens (added 2026-12-20 with apps step 5): list
      entries carry the genre (items, and shows/channels: the first alphabetically among
      their episodes); `GET /shows/{show}/episodes` lists a show's episodes across seasons
      (regular seasons, then specials; sorted and filtered like other lists); `POST
      /profiles/{id}/state` `{items, watched}` marks many items at once (watched resets
      positions, unknown items skipped, answers `{marked}`) and sends one `state` event
      without an item. Summary column offsets now follow `SUMMARY_COLUMN_COUNT`. Golden
      fixtures and OpenAPI updated. QuickAVKit: `Item.genre`, `Group.genre`,
      `showEpisodes`, `markWatched`, `backgroundURL(item:for:)`, `ListKind` (season and
      "All episodes" lists keep their own choices); the `state` event's item is optional.

- [x] Step 8 — for the music screen (added 2026-12-20 with apps step 7, Q-UX-46): list
      entries carry `explicit`, `work`, `movement`, `movementNumber`, `movementCount`,
      `showMovement` and `composer` (left out when empty), so an album's tracks load in one
      request. Schema version 8 adds the columns, filled from the stored descriptions on
      upgrade (no rescan); OpenAPI updated. Tests `music_facts_in_track_lists`,
      `migration_to_v8_fills_music_columns`, `music_facts_in_lists`.

### 1.19 UI/UX rework — the apps (Design.md)

Seven steps, in this order, the iPhone (layout A) first and every platform kept building
(decided 2026-12-19): (1) QuickAVKit models, (2) app shell, (3) server and profile
screens, (4) Home, (5) category screens, (6) detail page, (7) music screen.

- [x] Step 1 — QuickAVKit models: profile emoji (`createProfile(named:emoji:)`,
      `updateProfile`), albums with `explicit`, length and genre, `FilterChoices` and
      `filters(for:)`, `ListOptions` (sort, reverse, the seven filters, `isFiltering`,
      query) sent by `items`, `shows`, `channels`, `episodes` and `channelEpisodes`, and
      kept per category on the device (`ListOptionsStore`); track `TrackTags`, item
      `ItemTags`, rating, work and movement, `Person` (with `role`: character or job) and
      `Credit`. `StreamTags` turns the server's values into the tag texts of Design.md
      §5.5.3: video and audio lines in order, the four-column subtitle table, language
      names in the device's language with the country flag; unknown codes are left out.
      Tests decode the updated golden fixtures. The end-to-end test helpers wait on the
      process termination handler instead of `waitUntilExit()`, which sometimes hung the
      run after the server had exited.
- [x] Step 2 — app shell: the tabs Home, Current/Last (only once something has been
      played) and Search on every device; no Library or Settings tab (Settings and the
      duplicates list are gone). The top-right buttons on every library screen: PIN unlock
      (only with a server PIN; a PIN pad sheet), mute (`AppAudio`, applied to the music and
      video players), server and profile (their screens open inside the library and go
      back; the current server and profile are marked). Home is titled "Home" and lists
      the categories until its tiles come (step 4). Unplayable items are always hidden:
      `APIClient(hidesUnplayable:)` asks for `playable=only` on every item list, and the
      app's preference is gone. Last = the most recent in Continue Watching, opened and
      played; Current while music plays shows the artwork and mini player until the music
      screen (step 7). Fixed on the way: after a PIN unlock the client registers a new
      capability session (one registered while everything was locked claimed no codecs,
      so everything was hidden as unplayable); the server attaches profile state to list
      entries by item ID (with `playable=only` a dropped item shifted the states onto the
      wrong items). UI test `testShell`.
- [x] Step 3 — server and profile screens: `Tile` (Design.md §3.1: a 16:9 rounded
      rectangle with a large symbol or emoji, the name below, left-aligned; the current
      one outlined in the accent colour). Servers: only the ones found by Bonjour, no
      address field; while none is found, the server symbol and an activity indicator;
      the current server marked, and choosing it goes back without changing. A server
      used before brings back the profile chosen on it (`connect(to:profileID:)` looks it
      up by server ID). The profile screen of the first start has a server button that
      opens the server screen without forgetting the server. Profiles: emoji tiles; the
      last tile has a random emoji, tapped to open the emoji grid (`ProfileEmoji`: the
      server's 32 defaults first, then 64 more; our own grid on every platform, since
      apps cannot open a system emoji picker on iPhone, iPad or Apple TV — decided
      2026-12-19), and a name field. iPhone/iPad: swipe to delete, long press for Rename;
      Apple TV: long-press menu with Rename and Delete; Mac: pencil and trash icons at the
      right of the name. Rename is a system alert with a field (decided 2026-12-19).
      Deleting the current profile goes to the profile screen and forgets it on this
      device. The profile button shows the profile's emoji. Kit tests `managesProfiles`,
      `knownServerRestoresItsProfile`, `ProfileEmojiTests` (the first 32 are checked
      against the server's source); UI tests `testProfiles`, `testServers`.
- [x] Step 4 — Home: the first tile, then one tile per category with something in it;
      the rows (Continue Watching, Up Next, Recently Added) are gone from the screen.
      Current: music shows its artwork (opens the Current tab); a video closed while
      playing goes on in the tile (`NowPlaying`, `VideoSurface`) and the tile opens its
      player again; closed while paused, playback ends with the position saved and Last
      shows (decided 2026-12-20; replaced on 2026-12-22, see below). One thing plays at a
      time. Last: a frame at the saved position, taken from the stream by the app
      (`FrameGrabber`, AVFoundation) and kept in the caches folder (`FrameStore`, one per
      item); music, or a stream without a frame, shows the artwork. The Current tab shows
      the video going on too. Profiles also get "Change Emoji" (long-press menu; Mac: a
      smiley icon). `Tile` split into `TileLabel`, `TileFace` and `TileIconView` so links
      and live content can use it.
      Kit tests `FrameStoreTests`, `FrameGrabberTests`; UI test `testHome` (iPhone).
- [x] Step 5 — category screens (server groundwork in §1.18 step 7): the sort and filter
      button (`SortFilterMenu`: a system menu with the order, Reverse, and the filters
      with values in the list; filled while filtering; "Clear Filters") on Movies,
      Standalone, the Shows and Channels grids, a season and a channel's "All Episodes"
      (where the grouping is a filter); choices kept per list on the device. Movie cards
      read year · genre · length. Shows and channels use the movie card size with
      year · genre. The show page: the watched toggle (`WatchedToggle`, marking what the
      view lists in one request — decided 2026-12-20), the next episode (large, Play or
      Resume), a row with every episode not yet played (frames 5 minutes in, or the
      middle under 10 minutes, kept in their own cache; code, title, length, progress;
      choosing one plays it) and the seasons; the background image behind the page. The
      channel page: the toggle, the next episode, the next 10, and "All Episodes". The
      player presentation is shared (`videoPlayer`). Not yet: shows and channels with
      nothing playable are still listed; background images not seen with real files.
      UI tests `testShowPage`, `testChannelPage`.
- [x] Step 6 — detail page, layout A on every platform for now (layout B later, decided
      2026-12-20): the artwork full width at its own shape, the title (the show's or
      channel's for episodes), `Season 2 · Episode title` or the episode title, length ·
      genre · year (`DetailText` in QuickAVKit), the Play line (Play or Resume, the episode
      code, then start over, watched, favourite and info as icons), the chapters as a row
      that plays from a chapter's start, "can't play" with the reason, and the background
      image behind the page. The info button opens a sheet (decided 2026-12-20) with the
      description, the stream tags (wrapping lines; the subtitle table), the network and
      the cast and crew. The show and channel pages show their next episode in the same
      layout, with the show's or channel's description. Open pages follow state changes
      from other devices (`AppModel.stateVersion`, bumped by the profile's `state`
      events). UI test `testDetailPage`. Not yet seen with real cast, network or rating
      tags.
- [x] Step 7 — music screen, layout A on every platform for now (decisions Q-UX-46,
      2026-12-20): an album (or a track from a link or search, via `ItemDestination`)
      opens the music screen without playing; the artwork, or the track list in its place
      (`list.bullet`); the disc, work or grouping, the track (movement names with Roman
      numerals when "show work and movement" is set; `Explicit`), artist and composer,
      length · genre · year (`MusicText` in QuickAVKit); the position slider (a bar on
      Apple TV); previous, play/pause, stop, next; shuffle, repeat, info (the stream tags
      in a sheet) and the list button; the volume as in Apple's apps (system slider on
      iPhone and iPad, the app's own on the Mac, none on Apple TV). The track list has
      disc and work/grouping headings, the playing track marked, and the credits and
      copyright of the track shown at the end. The queue rules (order, next and back,
      repeat, shuffle keeping the playing track) moved into `PlayQueue` in QuickAVKit,
      unit-tested; shuffle and repeat are kept from album to album. The mini player is
      removed; Current shows the music screen while music plays. UI test
      `testMusicScreen`. Not yet seen with real classical tags, credits or copyright.
- [x] After the first try on an iPhone (2026-12-20, Q-UX-47): episodes are written out
      (`Season 2 · Episode 4` on cards and rows, `Episode 12` for channels, only
      `Episode 4` beside Play), never `S2 E4` or `#12` (`DetailText.episodeLabel`).
- [x] Layout B, first version (2026-12-20, Design.md §2.1): the layout follows the
      window's shape (width ≥ height → B; Apple TV always B), measured at the root and
      passed down (`screenLayout`). Server and profile tiles in a grid (2 columns on a
      phone held sideways, 3 on iPad and Mac, 4 on Apple TV; Delete in the profile
      long-press menu, since a grid cannot be swiped); Home's Current/Last as a wide band
      with the name over its corner and the categories in one row; the detail page with
      text on the left and artwork on the right, everything on the page (no info button);
      the show and channel pages' next episode the same way; the music screen with the
      artwork (or track list) on the left and the album, track and controls on the right
      (`MusicText.albumFacts`, `albumIsExplicit`). The iPad UI tests run held sideways, in
      layout B. Not yet: the Mac's hover highlight; a phone held sideways keeps the
      system's bottom tab bar; judged only in the simulator so far (Q-UX-B2).
- [x] Home stayed on "No media" when the app started while the server was still scanning:
      items added between loading Home and connecting to the event feed sent no events,
      and the first `hello` did not reload. Every `hello` now reloads (test
      `firstHelloReloads`).
- [x] After the first try on the Apple TV (2026-12-22), bugs fixed:
    - A new profile was not created when the keyboard screen was left with Menu (only
      its Done submitted): leaving it in any way with a name typed now creates the
      profile, once. UI test `testProfilesWithTheRemote` (Apple TV) creates a profile,
      changes its emoji, renames and deletes it with the remote. On `blackduck`, creating
      a profile and changing an emoji also failed because its server predated profile
      emoji (built 2026-12-07, also reporting 0.5.0; it rejected the `emoji` field); that
      server was updated on 2026-12-22 (§3.1).
    - Closing the video player stops the video, also while it plays (decided 2026-12-22,
      Q-UX-48): the video no longer goes on in Home's Current tile (`NowPlaying`,
      `VideoSurface` and the player's resume path removed); Current is only music. UI
      tests `testHome` (Last after closing while playing) and
      `testClosingThePlayerStopsTheVideo` (iPhone and Apple TV: no saves after closing).
    - Apple TV: in light mode, pages opened from a link or the Top Shelf were black text
      on a black cover; the cover has the system background now. The toolbar buttons
      showed their titles cut to "…"; they are icons only (image labels with spoken
      names). Moving the focus along the tab bar over Last started playing it (Apple TV
      chooses a tab as soon as it has the focus); there Last only opens the page. The
      music screen opened with the focus on Shuffle; Play has it now. Before anything
      plays, the remaining time is the shown track's length (it was -0:00). Apple TV
      starts in layout B (it measured A first and built its screens twice). UI tests
      `testScreensInLightMode` (the texts' contrast in screenshots, the toolbar buttons'
      width, Play's focus) and `testFocusOverLastDoesNotPlay`.
    - Reloads: Home was reloaded (four requests in a row) on every server event, this
      device's own position saves included, so during playback it reloaded every 10
      seconds, asked tvOS to reload the Top Shelf and took a new frame for Home's Last
      tile from the stream each time. The model now ignores the state events of the video
      this device plays (`playingItem`) and gathers library events (a scan sends one per
      file) into one reload a second; Home's own second reload and the unused Recently
      Added request are gone, the rest load at once, and unchanged values are not set
      again. A category grid refreshes in place when the library changes instead of
      emptying and starting at the top (`ItemPager.refresh`). Kit tests
      `burstOfLibraryEventsReloadsOnce`, `ownPlaybackSavesReloadNothing`,
      `refreshKeepsItsPlace`.
    - The Top Shelf test opened the test runner's empty Top Shelf: it finds QuickAV on
      the home screen by position, and the app had been reinstalled after the runner.
      `scripts/ui-test.sh` now removes the runner before Apple TV runs, so xcodebuild
      installs it again after the app.
    - Artwork was kept as downloaded and decoded at full size wherever it was shown: an
      embedded cover thousands of pixels wide takes tens of megabytes decoded, for a
      card a few hundred pixels wide (Apple TV ends apps that use too much memory). The
      cache (`ArtworkCache`, now in QuickAVKit) keeps pictures decoded at the size they
      are shown at (cards 800 pixels, backgrounds 1280, large pictures 1600), decodes
      them away from the main thread, stays within 128 MB (the least recently used go
      first) and loads a picture several views ask for once. Kit tests
      `ArtworkCacheTests` (6).
    - The video player: AVKit read the file's metadata before it was loaded ("metadata
      has not yet been loaded: this is the caller's responsibility!" in the device log);
      it is now loaded before playback starts. The info panel and the system's Now
      Playing had no artwork (MediaRemote's "Code=15" errors in the log); the item's
      artwork joins them once loaded, without holding up playback. Music's Now Playing
      shows the track's artwork too (the picture the music screen shows, loaded once).
      The same walkthrough on the Apple TV before and after: the metadata message went
      from 2 to 0, the Code=15 errors from 11 to 6, all six for a video without artwork.
    - The rest of the Apple TV log is the system's, checked line by line in that
      walkthrough and in the user's own session on `blackduck` the same evening (each
      message's text found in the Apple library that writes it, in the tvOS simulator's
      shared cache): the player's own views (the key window scene, TextKit 1, a
      collection view cell's constraints), Core Media and Core Audio state (an audio
      route change on HDMI), backlight and ProRes probes, one read of the App Group's
      settings per launch (shared with the Top Shelf), the keyboard (TextInputUI's
      suggestions while typing, UIKit's snapshots of it), the tab bar's switch animation
      (SwiftUI's "_UIReplicantView" fault, at tab switches), the snapshot errors on
      leaving the app, and Xcode's UI-testing support ("Error loading automation support
      library", only on a device set up for UI tests). MediaRemote's Code=15 errors came
      only for the videos without artwork (the system's Now Playing asks for a picture
      there is none of). "glassEffect() tried to update multiple times per frame"
      (SwiftUI) comes once per toolbar button when the app is snapshotted on leaving: the
      system's glass behind the top-right buttons (simulator: none on the server screen,
      3 on Home, 4 with the PIN button); it goes away only if those buttons leave the
      toolbar (a design question).
- [x] After watching on the Apple TV (reported 2026-12-31), bugs fixed:
    - The sound stopped after 1-5 minutes while the picture went on, until paused and
      resumed. Reproduced on the Apple TV with sound over AirPlay: with chunks of one to
      five samples (our test files and all five real files looked at) AVPlayer decodes the
      sound 80-147 s ahead once and never again; at the same point, 5 of about 14 runs lost
      picture and sound for good after 25 s. The same report, with the same cure:
      <https://developer.apple.com/forums/thread/866788>. The server now sends such videos
      in half-second groups (Q-HTTP-2). On the Apple TV with the old files and the new
      server: sound decoded to 354 s at 226 s (4K AV1) and to 294 s at 166 s (H.264), and
      13 of 13 runs without a stop. Measured in the app, not yet listened to with a real
      film. `preferredForwardBufferDuration`, no volume fade and the `.longFormAudio`
      policy did not help. Tests in `regroup.rs` and `streams_and_artwork`.
    - Videos close at their end; the sound fades in and out, and a video that starts waits
      for the one before it (`VideoPlayback`, now in QuickAVKit). Kit tests
      `VideoPlaybackTests` with real video from a real server; UI test
      `testVideoClosesAtItsEnd`.
    - A video played from the Last tab was followed by the next one: the tab played
      whichever item became the last one. Only the one that was last when the tab was
      chosen starts now. UI test `testLastStartsNothingAfterTheEnd`.
    - `scripts/device-playback.sh` plays a video for minutes on a real device and checks
      picture and sound; simulators and the Mac show none of the AirPlay faults.
      `QUICKAV_TMP` puts the scripts' builds and temporary files on another drive.

- **Turning the iPhone froze the app** (reported 2027-01-01: the video partly off the
  screen, the app dead, the video playing on). The page behind the player turns too; in
  layout B its artwork took its width from `containerRelativeFrame`, which reads the scroll
  view's size, and during a turn the two changed each other forever. 15 watchdog reports on
  the iPhone from 2026-12-31 show the app stuck in page layout, one of them inside the
  rotation itself.
  Detail page and music screen now use `TwoColumns` (`Layout.swift`), whose widths come only
  from the proposed width. UI test `testTurningThePhone` (pages with little and much on
  them, while playing, music) froze before the fix; `scripts/fixtures/full_movie.py` makes
  its movie with real files' amount of metadata. To be confirmed on the iPhone.

## 2. Dependencies admitted

Rule (Q-RUST-2): strictly well-known crates only; each one is listed here with its reason.

| Crate | Used by | Why |
|---|---|---|
| `thiserror` 2 | `quickav-media` | Derives `std::error::Error`/`Display` for error enums; de-facto standard, no runtime cost. |
| `proptest` 1 (dev) | `quickav-media` | Property tests: the parser must never panic on hostile bytes. Default features off. |
| `sha2` 0.11 | `quickav-media` | SHA-256 content fingerprints (RustCrypto). |
| `serde` 1 + `serde_json` 1 | `quickav-core`, `quickav-library` | Stores probe results in the index; will also serve the JSON API. |
| `rusqlite` 0.43 | `quickav-library` | SQLite access, linked to the system `libsqlite3` (decision Q-LIB-11). |
| `notify` 9 | `quickav-library` | OS file notifications (FSEvents, inotify, kqueue). License CC0-1.0; pulls `xxhash-rust` (BSL-1.0) — both added to the `deny.toml` allow list. |
| `tempfile` 3 (dev) | `quickav-library`, `quickav-http` | Temporary directories for real-filesystem tests. |
| `tokio` 1 | `quickav-http` (and later the server) | Async runtime (decision Q-RUST-1): sockets, files, timers, channels. |
| `socket2` 0.6 | `quickav-http` | Socket options std/tokio do not expose: `IPV6_V6ONLY` and address reuse before `bind`. |

## 3. Open / next

### 3.1 Test machines

- [x] **Alpine 3.25 (aarch64)** at `dev@192.168.64.5` (UTM): `apk add rust cargo rust-clippy
      rustfmt gcc musl-dev sqlite-dev pkgconf rsync` — Rust 1.100.1, SQLite 3.54.1;
      `just test-alpine` green (226 tests). End-to-end on 2026-12-06: release `quickavd`
      on the VM (`~/quickav/run/config.json`, port 9393, fixtures in `~/quickav/media`)
      is found by Bonjour (`dns-sd -B _quickav._tcp`) and SSDP from the Mac, and the iOS
      UI tests pass against it (`TEST_RUNNER_QUICKAV_TEST_SERVER=192.168.64.5:9393`).
      Note: an SSDP search from the Mac must go out of the VM bridge (192.168.64.1), not
      the default interface.
- [x] **FreeBSD 15.1 (amd64)**, the machine `quickav@blackduck` (10.10.10.19, on the real
      network, so the Apple devices can use it): `pkg install rust sqlite3 pkgconf rsync` —
      Rust 1.98.1, SQLite 3.54.1; `just test-freebsd` green on 2026-12-07 (226 tests) and
      2026-12-22 (306 tests).
      Storage: the 16 TB disk (`ada0`, single disk, no redundancy) is the ZFS pool
      `zstorage` (GPT label `gpt/zstorage0`, ashift 12, lz4, atime off) with the dataset
      `zstorage/quickav-media` (recordsize 1M) at `/zstorage/quickav-media`, owned by
      `quickav`. The server is installed with `make install` (the rc.d service `quickavd`,
      under `daemon(8)`; configuration `/usr/local/etc/quickav/quickavd.json`, database
      `/var/db/quickav`): media `/zstorage/quickav-media` plus the test fixtures in
      `~/quickav/fixtures`, port 9393, DLNA on; found by Bonjour from the Mac. To update
      it, copy the checkout to `~/quickav-src` (rsync without `.git`, `target/`, `clients/`
      and `build/`) and run `./configure`, `make` and `doas make install` there. Updated on
      2026-12-22 (database schema 3 → 8, which an older server cannot open; the old
      programs, configuration and database are kept in `~/quickav-backup-2026-12-22`);
      on 2027-01-01 to the server with regrouped streams (Q-HTTP-2; 310 tests green there
      first, same database schema, backup in `~/quickav-backup-2027-01-01`).

Setup steps for a new test machine:

1. Install UTM; create an **Alpine Linux (latest, aarch64)** VM and a **FreeBSD (latest,
   aarch64)** VM.
2. In each: create a user, enable `sshd`, install `rust` + `cargo` (Alpine: `apk add rust cargo
   rsync`; FreeBSD: `pkg install rust rsync`, or rustup for the latest stable), and check that
   `rustc --version` is ≥ 1.88.
3. Add `Host quickav-alpine` / `Host quickav-freebsd` entries to `~/.ssh/config` (or set
   `QUICKAV_ALPINE_VM` / `QUICKAV_FREEBSD_VM`).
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

- **Duplicate removal** goes into the separate `quickav-admin` tool (decision Q-ADMIN-1);
  the library already lists and hides duplicates.
- **Search** uses substring matching; FTS5 can replace it if libraries get very large.
- Profile state (Q-STATE-1) was added with the API in Phase 2.
- Fixed 2026-12-07 (found in the servers' debug logs): the watcher treated reads (open,
  read, close without writing) as changes on Linux and FreeBSD, so every client read and
  every check by the server itself (which reads the file) triggered another check — an
  endless loop every 2 s on an idle server. Reads are now skipped and do not extend the
  debounce; tests `ignores_reads`, `close_after_write_is_a_change` and the OS test
  `reading_is_not_a_change` (fails on Linux without the fix).
- Logging (2026-12-07): lines carry a UTC timestamp and level; `debug` logs every request
  (method, target, status, client, time), server errors (5xx) are logged at `info`;
  headers and bodies never.
- `scripts/vm-test.sh` compares a digest of the synced tree with the checkout, so tests can
  never run on a stale copy. (Cause of the one stale copy seen: in zsh, `$H:quickav` is
  read as `$H` with the `:q` modifier, so a hand-typed rsync went to a local folder.)
- The FreeBSD watcher is verified: `watch_os` tests pass on FreeBSD 15.1, and the live
  server on `blackduck` picks up files added to and removed from the ZFS media folder
  within seconds.
- **The server stood still for minutes** (fixed and installed on `blackduck` 2027-01-01).
  Two faults: every read and write shared one database connection behind a mutex, so one
  long read stopped everything; and the channel list for clients without PIN access (DLNA
  always) searched by the index on `locked`, going through all 61 000 items once per
  channel. Reads now have up to 16 read-only connections of their own (`readers.rs`, WAL),
  and the condition is `+locked = 0`. On a copy of `blackduck`'s database on the Mac the
  DLNA channel list went from 23.4 s to about 0.1 s, and small requests beside it from 23 s
  to 2 ms at most. Tests: `concurrency_tests.rs` (two of them failed before).
- **The server answers at once after a start** (2027-01-01): it opens its port with the
  library it knows, and the change-detection thread does the startup scan, while watching
  already runs. Before, `blackduck` refused connections for about 22 s per restart; now for
  0.4 s, with the scan (26 s) behind it. Importing waits for that scan (a duplicate could
  look new until then), and stopping ends a scan without keeping any of it. What a scan
  finds arrives as a `library` event; on a server's very first start the library is empty
  until then. Tests: `answers_during_the_first_scan`, `stops_during_the_first_scan` (both
  failed before), `a_stopped_scan_changes_nothing`.
- **Very long videos did not start on the Apple TV** (reported, fixed and
  installed on `blackduck` 2027-01-01). Videos of 4½ and 9 hours had an index (`moov`) of 25 and
  47 MB, most of it the place of every single frame (`stsc`, `co64`). AVPlayer keeps the
  index in memory, had no room left for media, fetched the same pieces again and again, and
  then stopped asking. Regrouped streams (Q-HTTP-2) now list each half-second group once:
  8 and 15 MB. Measured on the Apple TV: both start and play without stalls; the 9-hour one
  has 1-20 s buffered. Test: `the_index_lists_groups`.
- Working out the order of one long video held up the start of every other stream (one
  lock); only requests for the same file wait now. Test: `other_files_do_not_wait`.
- Videos of 50-70 hours kept an index over 100 MB and never started, and "Japan in 8K HDR"
  (8K, 60 fps, 49 Mbit/s) stalled every 4 s. Both now play in segments (HLS, Q-API-10;
  `quickav_media::Segmented`), like all videos from three hours or 25 Mbit/s (1814 now).
  On the Apple TV: 65 and 70 hours start at once, also 55 hours in, with 10-15 minutes
  buffered; 8K HDR has 50 s buffered and no stalls; Dolby Vision, HDR10 and E-AC-3 5.1 with
  subtitles play. 86 of them, of all 26 codec combinations, answered without an error
  (preparing one takes 0.7 s, at most 6.5 s).
- blackduck runs this server since 2027-01-01 15:47 (backup `quickav-backup-2027-01-01e`).
- What Apple's player needs of segments, found by the tests: the `roll` boxes, or AAC is 44 ms
  off; a picture output, or it never fetches pictures (tests must add one); an HDR screen for
  HDR10 (else the app plays the file); and chapters set by the app
  (`navigationMarkerGroups`, Apple TV only). On iPhone and Mac the player shows no chapters
  for these videos; the detail page does.
- Tests: server `hls/tests.rs` (every sample, time and playlist), `streams_in_segments`,
  `segments_only_where_they_help`; apps `SegmentTests` (pictures and sound across segments
  and jumps, sound to the millisecond, languages, subtitles, lock, fallback, three hours).
- Devices learn when to use segments (Q-API-11; `quickav-library/src/playback.rs`, schema 9,
  `VideoPlayback.stalled`). Checked on the Apple TV with a relay that choked a 16 Mbit/s video
  to 5 Mbit/s: it went on in segments at the same place and had 50 s buffered soon after the
  connection was back (16 s from the file before). Tests: `playback.rs`,
  `devices_learn_from_trouble`, `StallTests`. An older server cannot open a schema 9 database.
  Installed on `blackduck` 2027-01-01 18:44 UTC (schema 8 backup `quickav-backup-2027-01-01f`).
- Lists with `?playable=only` still decode the description of every item before paging
  (`/recent`: 0.9 s on the Mac with 61 000 items); it no longer holds anyone else up.

### 3.5 Older Apple interfaces replaced (2027-01-01)

The apps need OS 27, so nothing older is kept where Apple has a successor:

- Streams of locked media: the unlock token goes as a cookie (`AVURLAssetHTTPCookiesKey`)
  instead of the undocumented header option; the server takes either (`MediaStream`).
- Lock screen and remote controls: the `NowPlaying` framework (`MediaSession`) instead of
  `MPNowPlayingInfoCenter` and `MPRemoteCommandCenter`. The music player moved into
  QuickAVKit (`MusicPlayback`) and has tests against a real server. The Mac now gets
  artwork there too. Simulators do not show Now Playing at all: check on a device.
- Finding servers: `NetworkBrowser` and `NetworkConnection`. Found on the way, and older
  than this change: on a Mac on cable and Wi-Fi at once, connecting to a found server could
  fail, because the system stayed with a network where the server is heard but not
  reachable. All networks it was found on are now tried at once.
- Players are followed with Swift's Observation (`ObservablePlayer`), and audio
  interruptions with typed messages. Notifications without a typed form stay as they are.
- Kept: `MPVolumeView` (the only system volume slider, not deprecated), and the
  completion-handler form in the Top Shelf extension, since TVServices' content types are
  not `Sendable` (tried again with SDK 27.3: the `async` form does not compile).

### 3.6 Next

1. Phase 3: Apple TV device check (user), macOS UI tests when convenient.
2. Phase 5: soak test result; macOS system service and QuickAV Server.app tried by the
   user (installing a system service on the dev Mac needs root); README accepted risks.
3. UI/UX rework: answer the open questions in `Design.md`, describe layout B, then
   implement (TDD with UI tests).
