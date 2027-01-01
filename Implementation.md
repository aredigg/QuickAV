# QuickAV — Implementation Plan

©️ 2026 Are Digranes

Status: **v4 — all current questions answered** (see Decisions log); later-phase questions remain
open (marked ❓ throughout, collected in §10, ✅ = answered). Each phase starts with a short Q&A step before any code is written.

This document covers code and models. The apps' UI/UX (screens, layouts, navigation, icons,
words) is in [`Design.md`](Design.md), with its own decisions (Q-UX-…).

---

## Decisions log

| Date | # | Decision |
|---|---|---|
| 2026-12-05 | Q-MEDIA-1 | Own zero-copy ISO-BMFF/MP4 parser (exact RFC 6381 codec strings, fuzzed). |
| 2026-12-05 | Q-API-1 | Native API is JSON over HTTP (REST), described with OpenAPI; shared golden fixtures. |
| 2026-12-05 | Q-FW-1 | Framework = Option A: Rust `quickav-client` core exposed through UniFFI. |
| 2026-12-05 | Q-LIB-1 / Q-LIB-2 | Library index persisted in SQLite; object IDs stable across rescans and restarts. |
| 2026-12-05 | Q-MEDIA-3 | Subtitles: embedded MP4 tracks only (`tx3g`/`wvtt`/`stpp`); no sidecar files. |
| 2026-12-05 | Q-MEDIA-2 | Metadata: embedded MP4 tags only (`udta`/`meta`/`ilst`, incl. cover art); no sidecars, no online providers. |
| 2026-12-05 | Q-API-4 | Native discovery: Bonjour/DNS-SD (`_quickav._tcp`) + manual address entry; SSDP is for DLNA only. The apps drop manual entry (Design.md Q-UX-4). |
| 2026-12-05 | Q-OPS-2 | Output: single ready line by default; opt-in structured logging (`tracing`) via flag/config. |
| 2026-12-05 | Q-DLNA-1 | DLNA renderers: list everything with real `protocolInfo`, renderer decides. Our own clients deviate from DLNA wherever useful — they use only the native API (§4.2/§5), never DLNA browse. |
| 2026-12-05 | Q-CAP-1 | Capabilities registered once per session → device/session ID; profile reusable for per-device state. |
| 2026-12-05 | Q-APPLE-1 | Apple deployment floor: macOS / iOS / iPadOS / tvOS 27, Swift 6.4. |
| 2026-12-05 | Q-OPS-1 / Q-OPS-3 | Production: x86_64 (Alpine, FreeBSD). Test VMs (Alpine + FreeBSD) run aarch64 in UTM on the Mac → build and test both archs. FreeBSD VM not set up yet (Phase 0 task). |
| 2026-12-05 | Q-RUST-1 | Async runtime: tokio. |
| 2026-12-05 | Q-RUST-2 | Dependencies: *strictly* well-known crates only (e.g. tokio, serde/serde_json, quick-xml, socket2, rusqlite, notify, thiserror, proptest); every new crate is justified in `TODO.md`. |
| 2026-12-05 | Q-HTTP-1 | HTTP: our own HTTP/1.1 server on tokio (no hyper), like ApusDLNA's own server on Network.framework. |
| 2026-12-05 | Q-REPO-1 / Q-REPO-2 | Monorepo as in §2.1; local `just` scripts (Mac + UTM VMs). GitHub Actions may come later. |
| 2026-12-05 | Q-MEDIA-4 | Music in scope: audio-only `.m4a` (same codec-capability rules as video); clients browse music by album. |
| 2026-12-05 | Q-TEST-1 | Real test media exists (for manual/release checks); ffmpeg-generated fixtures used during development and in automated tests. |
| 2026-12-05 | Q-MEDIA-2b | Tag vocabulary follows ViDL (`aredigg/ViDL`): iTunes-style `ilst` atoms + freeform `----` tags (§3.4). |
| 2026-12-05 | Q-LIB-3 | Live updates through OS file notifications where the OS supplies them; otherwise periodic rescan. |
| 2026-12-05 | Q-LIB-4 | Metadata-driven views: **Movies**, **Shows**, **Standalone**, **Music** (§3.4). |
| 2026-12-05 | Q-API-2 | Push change notifications, no polling (proposal: Server-Sent Events, §4.2). |
| 2026-12-05 | Q-API-3 | No HLS — progressive MP4 + byte ranges is enough. (Reversed for some videos: Q-API-10.) |
| 2026-12-05 | Q-APPLE-2 | All features in v1 (proposed list in §6). |
| 2026-12-05 | Q-APPLE-3 | Apple clients are pure Swift. |
| 2026-12-05 | Q-FW-2 / Q-FW-3 | Windows/Android/Linux clients come later; decisions postponed. One third-party crate/tool is OK after a quality review. |
| 2026-12-05 | Q-OPS-4 | One single, less-used TCP port for everything (API, media, DLNA) — candidate proposed in §8. |
| 2026-12-05 | Q-SEC-1 | No auth, no TLS ("quick and easy", secured environment). Cheap defense-in-depth items in §8.1. |
| 2026-12-05 | Q-LIB-7 | Five categories: Movies, Shows, **Channels** (ViDL), Standalone, Music — rules in §3.4. Standalone behaves like Movies: straight to a single item. |
| 2026-12-05 | Q-LIB-5 | File identity: path first, then `moov` fingerprint + size, so IDs/state survive renames and moves. Equal fingerprints → warning + a way to remove duplicates (see Q-LIB-9). |
| 2026-12-05 | Q-OPS-6 | Port **9393/tcp** for everything. |
| 2026-12-05 | Q-SEC-2 | All §8.1 mitigations, as long as none hurts usability (usability-tuned defaults noted in §8.1). |
| 2026-12-05 | Q-API-5 | Push via Server-Sent Events (`GET /api/v1/events`, `Last-Event-ID` resume). |
| 2026-12-05 | Q-LIB-9 | Duplicates: `quickavd duplicates --list / --remove` admin command (run with write access) + "hide duplicate" in the API/apps. Daemon stays read-only on media. |
| 2026-12-05 | Q-SEC-3 | Symlinks followed only when the target is inside a configured media root; loop detection; others skipped. |
| 2026-12-05 | Q-OPS-5 | Several media roots, merged into one library; categories come from metadata. |
| 2026-12-05 | Q-LIB-6 | Daily safety-net rescan also when OS watching works. |
| 2026-12-05 | Q-LIB-10 | Music videos (`stik` 6) go under Music, attached to the artist. |
| 2026-12-05 | Q-APPLE-4 | v1 feature list confirmed; now in [`Design.md`](Design.md) §8. |
| 2026-12-05 | Q-CAP-2 | Unplayable items shown and marked by default; clients may opt to hide them. |
| 2026-12-05 | Q-TEST-2 | MP4 fixtures generated by a script with ffmpeg on the Mac and committed (tiny files), so tests run in the VMs without ffmpeg. |
| 2026-12-05 | Q-LIB-11 | rusqlite links the system SQLite library (not bundled). |
| 2026-12-05 | Q-LIB-12 | Fingerprint = SHA-256 over sampled **media data** (three 1 MiB chunks of the `mdat` payload: start, middle, end) plus its total length. Retagging no longer changes it; files without media data fall back to `moov` + size. Supersedes the `moov`-based fingerprint of Q-LIB-5. |
| 2026-12-05 | Q-STATE-1 | User state (resume, watched, favourites) belongs to **profiles without passwords**: named profiles on the server, each client picks one and remembers it. |
| 2026-12-05 | Q-CAP-3 | Capability sessions are client-driven: a client registers its capabilities on every start (in-memory session on the server; an unknown session ID answers 404 → re-register). `GET /api/v1/server` returns server version, API version and library update ID; clients call it on start and when reconnecting, and may poll it as a lightweight heartbeat while the push channel is down. |
| 2026-12-05 | Q-OPS-7 | Configuration is a JSON file at each platform's default location: Alpine/Linux `/etc/quickav/quickavd.json`, FreeBSD `/usr/local/etc/quickav/quickavd.json`, macOS `~/Library/Application Support/QuickAV/quickavd.json`; `--config` overrides. Database defaults: `/var/lib/quickav/`, `/var/db/quickav/`, `~/Library/Application Support/QuickAV/`. |
| 2026-12-05 | Q-ADMIN-1 | Admin tasks (duplicates list/remove, rescan, stats) live in a **separate tool**, `quickav-admin`, working locally on the database and files — each binary keeps to its task, and the unauthenticated network API gets no admin endpoints. Refines Q-LIB-9. |
| 2026-12-05 | Q-STATE-2 | Any client may create, rename and delete profiles (no passwords). |
| 2026-12-05 | Q-PIN-1 | The server admin (via `quickav-admin`) can put certain media behind a **PIN**; a client must enter it at least once a day (unlock valid 24 h). Until unlocked, locked media is **hidden** everywhere (lists, search, artwork, streams). DLNA renderers cannot enter a PIN, so locked media is always hidden from DLNA. Scope: see Q-PIN-2. |
| 2026-12-05 | Q-API-6 | Bonjour: `quickavd` has its own small mDNS responder (shares UDP 5353 with any system daemon); no extra packages. |
| 2026-12-05 | Q-OPS-8 | Config JSON has no comments; options are few and explained in [`docs/configuration.md`](docs/configuration.md). |
| 2026-12-05 | Q-CAP-4 | Capability check is two-step and exact: the server lists the distinct codec strings in the library (`GET /api/v1/codecs`, incl. Dolby Vision strings); the client asks its platform about each one and registers the decodable set plus display limits. A file is playable when one video and one audio track are; Dolby Vision falls back to a compatible base layer; HDR does not decide playability (Apple platforms tone-map). |
| 2026-12-05 | Q-PIN-2 | PIN locks apply to **folders** (everything below, incl. future files), plus an optional switch that locks every item tagged **explicit** (`rtng`). **One server PIN** (4–8 digits, salted SHA-256). Locks are active only while a PIN is set. `POST /api/v1/unlock` returns a 24 h unlock token (`X-QuickAV-Unlock`), kept by the client across restarts; wrong PINs are rate-limited. DLNA always sees the restricted view. |
| 2026-12-05 | Q-API-7 | Bonjour TXT record: `api=1`, `id=<server id>`, `version=<x.y.z>`; host announced as `quickav-<8 hex of id>.local` (never the machine's own name). Discovery is a convenience: if the responder cannot start, the server logs it and keeps serving (apps can connect by address). |
| 2026-12-06 | Q-NAME-1 | The project is renamed **QuickAV** (the old name is used by other software): crates `quickav-*`, binaries `quickavd` / `quickav-admin`, headers `X-QuickAV-*`, Bonjour `_quickav._tcp`, paths `/etc/quickav`, `/var/lib/quickav`, …. |
| 2026-12-06 | Q-APPLE-5 | Apple bundle identifier prefix `com.jackalworks.quickav`; a SwiftPM package `QuickAVKit` plus one multiplatform Xcode app project; UI starts from the Apple TV app's style with system controls. |
| 2026-12-06 | Q-APPLE-6 | Apple Developer Team `GZ739A9XGT` (project-level `DEVELOPMENT_TEAM`). Placeholder icons are generated by `scripts/make-placeholder-icons.py` until real artwork exists. |
| 2026-12-06 | Q-SHELF-1 | tvOS **Top Shelf**: "Continue Watching" then "Up Next" (items already in the first row are not repeated) for the **profile last used** in the app on the last used server; may change later. Tiles open `quickav://item/<id>?server=<id>` (details) or `…&play=1` (play/resume). The extension reads the app's server store through the App Group `group.com.jackalworks.quickav` (tvOS only) and **never sends the unlock token**, so locked media never appears there. The app asks tvOS to reload the shelf when those rows change. |
| 2026-12-07 | Q-LIFE-1 | Closing and sleeping: playback position is saved whenever the app leaves the foreground (and before quitting on macOS), not only every 10 s. In the background the app stops following events; when active again it re-checks the server (PIN unlock, which a restart forgets), reloads profiles, home rows and open screens, and resumes the event feed from the last update ID so missed library changes are replayed. |
| 2026-12-07 | Q-OPS-9 | Test machines: Alpine VM (UTM, local to the Mac only) and the FreeBSD 15.1 machine `blackduck` on the real network, with the 16 TB ZFS pool `zstorage` and media in `/zstorage/quickav-media`. Real devices test against `blackduck` or `just serve` on the Mac. |
| 2026-12-07 | Q-UX-1 | UI/UX rework after all phases; moved to [`Design.md`](Design.md) with the other UI/UX decisions (started 2026-12-17). |
| 2026-12-07 | Q-IMP-0 | New feature: an import folder; media files copied there are added to the library automatically (details: Q-IMP-1…5). |
| 2026-12-07 | Q-PKG-1 | Installation from source with `./configure`, `make`, `make install` — the well-known route, without necessarily following the traditional source-installation layout. |
| 2026-12-07 | Q-PKG-2 | A FreeBSD port and an Alpine APKBUILD are provided as frameworks for local builds only; QuickAV does not distribute packages (left to maintainers if there is interest). |
| 2026-12-07 | Q-PKG-3 | macOS: the client app is built with Xcode; the server becomes a macOS app too, preferably generated by the build. |
| 2026-12-07 | Q-PKG-4 | Services run as their own user, `quickav`. |
| 2026-12-07 | Q-PKG-5 | Packaging aims to be quick and easy: no options for users except in exceptional cases. |
| 2026-12-07 | Q-IMP-1 | Files in the import folder are moved into the media folder and **sorted by their tags** (`Movies/Title (Year)`, `Shows/Show/Season NN/…`, `Channels/Channel/…`, `Music/Artist/Album/…`, `Standalone/…`). |
| 2026-12-07 | Q-IMP-2 | The import folder is a fixed `Import` folder inside the first media folder, created automatically; no option. |
| 2026-12-07 | Q-IMP-3 | Files that are not MP4 are **deleted without warning** (the library owner is responsible for what they copy in; the README says so). **Damaged** MP4 files are deleted **with a warning**. Damage detection needs test cases for the supported codecs, at least AVC, HEVC, AV1, AAC and ALAC. |
| 2026-12-07 | Q-IMP-4 | A file whose media data matches something already in the library (same fingerprint) is **deleted without warning**. |
| 2026-12-07 | Q-IMP-5 | Name clashes with different content: **all** clashing files are renamed with ` (1)`, ` (2)`, … ordered by date — the metadata date first, then the file date, then the clock — not by which was copied last. The technical points (import only finished copies; rename or copy → verify → delete; write access for the `quickav` user) are accepted. |
| 2026-12-07 | Q-PKG-6 | Install locations are the common ones for each system (no custom layout), with an option to change them. |
| 2026-12-07 | Q-PKG-7 | `./configure` checks the system and prints the command for anything missing; it never asks anything and never installs packages: it must run unattended or from other install scripts. |
| 2026-12-07 | Q-PKG-8 | `make install` installs everything, creates the `quickav` user and folders, writes a default config only if none exists, and enables and starts the service; re-running upgrades and restarts. Easy deployment is the goal; also non-interactive. |
| 2026-12-07 | Q-PKG-9 | The default media folder is the usual one for each system. |
| 2026-12-07 | Q-PKG-10 | Service logs at level `info` to `/var/log/quickav/quickavd.log`, rotated by the system's tools; no syslog for now. |
| 2026-12-07 | Q-PKG-11 | `make uninstall` is the exact opposite of `make install`, with an option to keep the config, database, logs and user. |
| 2026-12-07 | Q-PKG-13 | The FreeBSD port and Alpine APKBUILD build from the local checkout, for one's own machines. |
| 2026-12-07 | Q-PKG-14 | Release check: a soak test of at least an hour on `blackduck`, including large files (memory must stay flat). |
| 2026-12-07 | Q-PKG-15 | Version 0.5.0 now; 1.0 later. |
| 2026-12-07 | Q-TEST-3 | The AV1 fixture is generated with ffmpeg on the Alpine VM (libaom/SVT-AV1; the Mac's ffmpeg has no AV1 encoder) and committed like the others. |
| 2026-12-07 | Q-PKG-12 | macOS server, two ways, the user chooses: (a) a system service (LaunchDaemon) running at boot as the hidden user `_quickav`, installed by `make install` like on the other systems; (c) "QuickAV Server.app", a menu-bar app running while the user is logged in (as that user, with folder permissions asked through its window), generated by the build. |
| 2026-12-07 | Q-PKG-9b | Default media folder: Alpine `/srv/media`, FreeBSD `/var/db/quickav/media` (next to the database; FreeBSD has no `/srv` convention). |
| 2026-12-07 | Q-PKG-6b | `./configure --prefix=… --sysconfdir=… --localstatedir=…` (the familiar names) and `DESTDIR` for staging (port/APKBUILD); nothing else is configurable. |
| 2026-12-17 | Q-MEDIA-2c | Exception to Q-MEDIA-2: **background images** are JPEG/WebP files beside the media (embedding them is not practical), for shows, channels, movies and music; looked up when asked for (no index, no rescan) and served by the server. Naming in `Design.md` §3.4, lookup rules in `docs/configuration.md`. Everything else stays embedded-only. |
| 2026-12-17 | Q-MEDIA-6 | People (cast, directors, producers, writers) are read from the `iTunMOVI` tag (an XML property list) when a file is scanned and stored in the index, for the people filter and the detail page. |
| 2026-12-17 | Q-STATE-3 | Profiles get an `emoji` field on the server (all devices show the same); existing profiles get a random one. |
| 2026-12-17 | Q-LIB-13 | Season and channel posters are the embedded artwork of their first episode (episode number, then release date); the API exposes them so the apps need no extra requests. |
| 2026-12-17 | Q-API-8 | List sorting and filters (release date, genre, 4K, HDR incl. Dolby Vision, people, unwatched, favourites, decade, reverse) are done by the server as query parameters, so paging stays correct. |
| 2026-12-17 | Q-IMP-6 | The import folder keeps background images (Q-MEDIA-2c) named for what they belong to: `<media name>.background.jpg`/`.webp` moves with that media file; `background.jpg`/`.webp` in a folder inside `Import` moves to the folder its media is sorted into (show, channel, album). Other non-MP4 files are still deleted (Q-IMP-3). |
| 2026-12-19 | Q-MEDIA-7 | The server reads more for the detail and music screens (`Design.md` Q-UX-36…45): audio bit depth (ALAC), the content rating (`iTunEXTC`), work and movement (`©wrk`, `©mvn`, `©mvi`, `©mvc`, `shwm`), the freeform `involvedpeople` and `performer` tags, and character names in `iTunMOVI` cast entries when present (with Q-MEDIA-6). |
| 2026-12-19 | Q-API-9 | The item detail API carries what the apps' tags need, already worked out by the server: per stream the display aspect ratio, resolution, whole-number frame rate, HDR kind, codec name (`AVC`, `HEVC`, `AV1`, `AAC`, `ALAC`, `AC3`, `EAC3`), language with country, channels, sample rate, bit depth and Atmos; per item the rating, people (role, name), work/movement and credits. The apps only map them to tag texts. |
| 2027-01-01 | Q-HTTP-2 | Videos that switch between picture and sound more than five times a second are streamed with the same samples in groups of half a second: same length, no transcoding, the file untouched, only the order of the chunks in `mdat` and the tables that locate them differ (`quickav_media::Regrouped`). Each group is one chunk per track, so the index (`moov`) stays small; a `free` box fills the room it leaves. Apple's player keeps the index in memory and never started a 9-hour video with an index of 47 MB (now 15 MB). Over AirPlay, Apple's player reads the sound of such files minutes ahead once and never again, so it stops while the picture goes on. Only the native API; DLNA sends the file as it is. |
| 2027-01-01 | Q-API-10 | HLS for very long and very heavy videos (reverses Q-API-3): from three hours, or from 25 Mbit/s, the item details say `hls` and the apps play `/items/{id}/hls/main.m3u8`. Never transcoded: the same samples, packed as fragmented MP4 segments of at most six seconds when they are asked for, nothing stored. Picture, each sound track and each subtitle track (as WebVTT) have playlists of their own. Apple's player keeps the whole index of a file in memory and does not start videos whose index is too large; segments need none. Everything else plays from the file as before, and so does a video whose segments cannot be made (302) or cannot start: Apple's player refuses HDR10 playlists while the screen is not showing HDR. |
| 2027-01-01 | Q-API-11 | Devices learn when to use segments. When a video stalls from the file, the app goes on in segments at the same place, with the same sound and subtitles; not back again, as the quality is the same and the file is buffered less. The app reports how each video played (`POST /items/{id}/playback`), and the server keeps that for 30 days, per device and kind of network (wired, Wi-Fi, mobile), never shared between them. From it follow (a) a video that stalled on two days gets segments there, and (b) the limits of Q-API-10 for that device: each goes down to the length or bitrate from which segments would have been right most often, one stall weighing as much as four smooth playbacks, and only after three different videos stalled, on two days. The handshake (`POST /sessions`) tells the client its limits, and is made again when its network changes. Trouble that goes away is forgotten after 30 days. Segments cannot help when the connection stays slower than the video's bitrate: that takes transcoding, which is not done. |

---

## 0. Goals and non-goals

### Goals

1. **`quickavd`** — a media server written in Rust, serving MPEG-4 (`.mp4` / `.m4v` / `.m4a`)
   media over HTTP with byte-range support, plus a native QuickAV API and best-effort
   UPnP/DLNA MediaServer support.
2. **QuickAV for Apple platforms** — one SwiftUI app targeting tvOS, macOS, iOS and iPadOS,
   written in Swift, that discovers the server, browses the library, and plays media.
3. **A client framework for Windows, Android and Linux** — shared protocol definition and
   client-side building blocks so native apps on those platforms can be built later.

### Hard requirements

- **No transcoding, ever.** The server serves the original bytes. Instead:
  - the server *describes* each item precisely (container, codec strings, profile/level,
    resolution, frame rate, bit depth, HDR format, audio and subtitle tracks), and
  - the client *investigates and announces* what it can decode, and
  - the server marks items the client cannot play as **not playable** (still listed, not hidden —
    decided).
- Video up to **8K** (7680×4320), including large files (> 4 GiB, 64-bit box sizes, `co64`).
- **Metadata, subtitles, audio and video** tracks are all first-class.
- Server targets: **latest Alpine Linux** (musl, primary production), **latest FreeBSD**, and
  **macOS** (development).
- **Test-driven**: every behavior is introduced by a failing test first.
- **"Object-oriented" design**: behavior lives on types; collaborators are injected through traits
  (Rust) / protocols (Swift) so every component is testable in isolation.
- **Everything documented**: every type, field, method, function, trait, enum variant, module and
  constant gets a doc comment above it (`///` / `//!` in Rust, `///` DocC in Swift), including
  private and "obvious" items. This is enforced by lints, not by convention (see §2.4).
- **DLNA is best effort**, not a primary goal. The native API comes first.

### Non-goals

- Transcoding, remuxing (except into HLS segments, Q-API-10), image/photo libraries, authentication/TLS
  (decided — protected by external means; see §8.1).

---

## 1. Lineage: what we keep from ApusDLNA

ApusDLNA (`aredigg/ApusDLNA`) is the structural template. Mapping:

| ApusDLNA (Swift) | QuickAV server (Rust) | Notes |
|---|---|---|
| `ApusSrv` library + `ApusDLNA` executable | `quickav-*` library crates + `quickavd` binary | Library is reusable and fully tested; binary is a thin composition root. |
| `MediaServer` actor (lifecycle: start → scan → bind → announce → ready) | `quickav-server::MediaServer` | The scan runs after everything else, in the background, so the server always answers; same *fail-hard on startup* policy (no interface / port in use / multicast join fails → error, not silent degradation). |
| `HTTP/` (`Server`, `Request`, `Response`, `Interface`) | `quickav-http` (own HTTP/1.1 on tokio) | Keep-alive, `HEAD`, ranges, `Connection: close` honored, header cap. |
| `Concurrency/DataChannel` (bounded, backpressured pipe) | Bounded streaming bodies (tokio bounded channels feeding our own response writer) | Same invariant: a slow client throttles the file reader; nothing buffers without bound, nothing drops. Memory-bound test carried over. |
| `Concurrency/AsyncSemaphore` | `tokio::sync::Semaphore` | Used for probe concurrency cap (Apus used 8). |
| `Content/` (`ScanDirectory`, `MediaItem`, `VideoCodec`, `AudioCodec`) | `quickav-media` (MP4 parsing) + `quickav-library` (scan, index) | AVFoundation probing is replaced by a pure-Rust MP4 box parser (no AVFoundation on Linux/FreeBSD). |
| `Content/Transcoder` | **dropped** | Replaced by capability negotiation (§5). |
| `Discovery/` (SSDP) | `quickav-dlna::ssdp` | Same alive/byebye table, 15-min re-announce, best-effort UDP. |
| `DLNA/` (ContentDirectory, ConnectionManager, GENA subscriptions, device description) | `quickav-dlna` | Same SOAP/GENA behavior incl. TIMEOUT clamping (60–86400 s), 412 on unknown SID, concurrent NOTIFY with per-subscriber timeout. |
| `XML.swift` | `quickav-dlna::xml` (on `quick-xml`) | Unified escaping; typed builders. |
| `ApusInfo` (single version source) | `quickav-core::build_info` | Version from `Cargo.toml` via `env!`, single place. |
| Output discipline: exactly one ready line, no logging in the library | Same by default; opt-in `tracing` logs (decided Q-OPS-2). |
| `TODO.md` work log with decisions table | `TODO.md` maintained the same way | Decisions recorded with dates. |
| One test file per production area, swift-testing | One test module per area (`#[cfg(test)]`) + `tests/` integration suites | Same e2e lifecycle test shape (description → browse → byte-identical media → ranges → subscribe → stress). |
| Accepted-risks section in README | Same | LAN-only threat model. |

---

## 2. Repository layout and tooling (Phase 0)

### 2.1 Layout (decided)

```
QuickAV/
├── Implementation.md
├── README.md
├── TODO.md                       # work log + decisions, ApusDLNA style
├── protocol/                     # single source of truth for the native API
│   ├── openapi.yaml              # (or alternative, see Q-API-1)
│   ├── capabilities.md           # codec-capability vocabulary
│   └── fixtures/                 # golden JSON shared by server AND client tests
├── server/                       # Cargo workspace
│   ├── Cargo.toml
│   ├── rust-toolchain.toml
│   ├── crates/
│   │   ├── quickav-core/       # domain types: MediaItem, Track, CodecString, Capability…
│   │   ├── quickav-media/      # MP4/ISO-BMFF box parser + probe → domain types
│   │   ├── quickav-library/    # directory scan, index/persistence, file watching
│   │   ├── quickav-http/       # HTTP serving: ranges, streaming bodies, keep-alive
│   │   ├── quickav-api/        # native QuickAV API (browse, item detail, playability)
│   │   ├── quickav-dlna/       # SSDP, device description, CDS, CMS, GENA, DIDL-Lite
│   │   ├── quickav-server/     # MediaServer: composition + lifecycle
│   │   └── quickavd/           # binary: config, signals, ready line
│   └── fuzz/                     # cargo-fuzz targets (MP4 parser, HTTP, SOAP)
├── clients/
│   ├── apple/                    # QuickAVKit (SwiftPM) + multiplatform app (Xcode)
│   └── framework/                # Windows / Android / Linux client framework (see §7)
└── packaging/
    ├── alpine/                   # APKBUILD + OpenRC init script
    ├── freebsd/                  # port Makefile / rc.d script
    └── macos/                    # launchd plist (dev)
```

### 2.2 Rust toolchain

- Latest stable Rust pinned in `rust-toolchain.toml`, **edition 2024**, `resolver = "3"`.
- Modern language features used deliberately: `async fn` in traits, `let`-chains, `let … else`,
  RPITIT, `impl Trait` in associated positions where stable, `#[diagnostic::*]` attributes,
  `LazyLock`/`OnceLock` instead of `lazy_static`, `std::error::Error` with `thiserror`.
- Async runtime: **tokio** (works on Linux/musl, FreeBSD kqueue, macOS) — decided.
- Unsafe: `#![forbid(unsafe_code)]` in every crate except where a socket option needs it (multicast
  setup is covered by `socket2`, so likely none).

### 2.3 Platform build matrix

| Target | Purpose | How it is built/tested |
|---|---|---|
| `aarch64-apple-darwin` | Development | Native `cargo test` |
| `x86_64-unknown-linux-musl` / `aarch64-unknown-linux-musl` | Alpine production | x86_64 = production (cross-built); aarch64 = Alpine test VM in UTM |
| `x86_64-unknown-freebsd` / `aarch64-unknown-freebsd` | FreeBSD | x86_64 = production (cross-built); aarch64 = FreeBSD test VM in UTM |

Platform-sensitive areas to test on each OS: multicast join/interface enumeration, file watching
(inotify vs kqueue vs FSEvents), `sendfile`-style zero-copy (optional), large-file I/O.

### 2.4 Documentation and quality gates (enforced)

```toml
# server/Cargo.toml  [workspace.lints]
[workspace.lints.rust]
missing_docs = "deny"
unsafe_code = "forbid"
[workspace.lints.clippy]
missing_docs_in_private_items = "deny"   # private items documented too, per brief
pedantic = "warn"
undocumented_unsafe_blocks = "deny"
```

- `cargo doc --no-deps` with `-D rustdoc::all` in CI; doctests where examples help.
- Swift: DocC on everything; a test (as in ApusDLNA's print-discipline guard) or SwiftLint rule
  that fails on undocumented declarations. `xcrun docc` build in CI (deferred item in Apus — do it
  here from day one).
- `cargo fmt`, `cargo clippy -D warnings`, `cargo nextest`, `cargo deny` (licenses/advisories).
- Local `just` scripts now; GitHub Actions possibly later (decided).

### 2.5 Phase 0 deliverables

- [ ] Answers to §10 questions recorded in `TODO.md`.
- [ ] Workspace skeleton with lints, empty documented crates, one passing test per crate.
- [ ] aarch64 Alpine + FreeBSD VMs in UTM on the Mac; x86_64 cross builds for production.
- [ ] `make`/`just` targets: `test`, `test-alpine`, `test-freebsd`, `lint`, `doc`.

---

## 3. Server — domain and media layer (Phase 1)

TDD order: pure, deterministic code first; I/O last.

### 3.1 `quickav-core` — domain model

Types (all documented, all `Send + Sync`, mostly immutable values):

- `MediaItem`, `Container`, `ObjectId` (**opaque**, stable across rescans/restarts via SQLite —
  fixes Apus deferred item "base64 paths"; identity rule in §3.3).
- `Track` enum: `Video(VideoTrack)`, `Audio(AudioTrack)`, `Subtitle(SubtitleTrack)`,
  `Chapter`, `Other`.
- `VideoTrack`: codec, RFC 6381 codec string (e.g. `avc1.640033`, `hvc1.2.4.L183.B0`,
  `av01.0.16M.10`, `dvh1.08.07`), width/height, frame rate, bit depth, chroma, color primaries /
  transfer / matrix, HDR format (SDR, HDR10, HDR10+, HLG, Dolby Vision profile/level).
- `AudioTrack`: codec string (`mp4a.40.2`, `ac-3`, `ec-3`, `ac-4`, `alac`, `fLaC`, `Opus`),
  channels/layout, sample rate, Atmos/JOC flag, language.
- `SubtitleTrack`: embedded format (`tx3g`/mov_text — what ViDL writes —, `wvtt`, `stpp`),
  language, forced/SDH flags.
- `Metadata`: typed view of the ViDL tag vocabulary (§3.4), embedded tags only.
- `MediaKind`: decoded `stik` (Home Video 0, Music 1, Audiobook 2, Music Video 6, Movie 9,
  TV Show 10, …) and `Category` (Movies / Shows / Standalone / Music).
- `ClientCapabilities` and `Playability` (see §5).

### 3.2 `quickav-media` — ISO-BMFF / MP4 parser

Recommendation (the "hard route, with benefit"): **own zero-copy box parser** rather than a
generic crate, because we need deep codec-configuration parsing (`avcC`, `hvcC`, `av1C`,
`dvcC`/`dvvC`, `colr`, `mdcv`, `clli`, `esds`, `dac3`, `dec3`, `dac4`, `dOps`, `dfLa`, `alac`),
metadata (`udta`/`meta`/`ilst`), chapters, 64-bit sizes and fragmented MP4 — and we need exact
RFC 6381 codec strings for capability matching. **Decided (Q-MEDIA-1).**

Design:
- `BoxReader` trait over a `ReadAt`-style source (file, in-memory test buffer).
- Each box type is a struct with a `parse` constructor; unknown boxes skipped by size.
- Only `moov` is read — never the media data — so probing an 80 GB 8K file stays cheap
  (handles both `moov`-first and `moov`-at-end).
- Tests: hand-built byte fixtures per box (table-driven), ffmpeg-generated fixtures (H.264/HEVC/AV1, 10-bit/HDR
  metadata, multi-audio, `mov_text` subtitles, ViDL-style tags, `.m4a` music; generated by a
  script on the Mac and committed as tiny files — decided Q-TEST-2), your real test media for manual/release checks, property tests (`proptest`) for
  round-tripping, and **`cargo-fuzz`** targets — the parser handles untrusted bytes.

### 3.3 `quickav-library` — scanning and index

- `Library` object with injected `FileSystem` trait (real + in-memory fake for tests).
- Recursive scan, dot-file/non-MP4 skip (carried from Apus), concurrency-capped probing.
- Persistence (decided): SQLite via `rusqlite`, linked against the system `libsqlite3`
  (decided Q-LIB-11; the minimum SQLite version is checked at startup and in tests). One connection writes; reads have read-only connections of their own (WAL), so no
  request waits for a scan or for another read. Schema migrations versioned and tested. Also holds per-device state (resume position,
  watched, favorites) for the v1 Apple features.
- Identity (decided Q-LIB-5): match by path first; when the path is new, match a fingerprint
  (sampled media data, see Q-LIB-12) against items whose path disappeared, and carry the ID
  and per-device state over. Two *present* files with the same fingerprint are duplicates: the
  server keeps serving both, logs a warning (when logging is on), and reports them through the
  API (`GET /api/v1/duplicates`) so clients can show them. Removal (decided Q-LIB-9): the daemon has
  read-only media access (R12), so removal is a separate admin command
  (`quickav-admin duplicates --list | --remove <id>`, run by a user with write access) plus a
  "hide duplicate" flag in the API that needs no write access. The fingerprint samples the
  media data (Q-LIB-12), so ViDL retags do not change it.
- Live updates (decided): a `ChangeSource` trait with two implementations —
  `OsWatcher` (`notify` crate: inotify on Linux, kqueue on FreeBSD, FSEvents on macOS) and
  `PeriodicRescan`. The OS watcher is used when the platform and filesystem support it;
  otherwise periodic rescan. Caveats to design for: network filesystems (NFS/SMB) usually
  deliver no events; inotify has per-user watch limits; kqueue needs a file descriptor per
  watched entry (large trees can hit `kern.maxfiles`). So: start watching, and if it fails or
  is unsupported, fall back to rescan (decided Q-LIB-6: a daily safety-net rescan also runs when
  watching works). Files still being copied are debounced (size/mtime stable)
  before probing. Changes bump `SystemUpdateID` + per-container update IDs and feed the push
  channel (§4.2).
- Views (decided): metadata-driven categories, see §3.4.

### 3.4 Metadata vocabulary and views (from ViDL)

ViDL writes iTunes-style MP4 tags; QuickAV reads the same vocabulary:

| Tag | Meaning | Used for |
|---|---|---|
| `©nam` | Title | Display title |
| `©ART`, `aART` | Artist, album artist (ViDL: channel) | Music grouping; Shows/Standalone creator |
| `©alb` | Album (ViDL: channel) | Music album |
| `tvsh` | Show name | Show grouping |
| `tvsn`, `tves` | Season, episode (full integers, not the 1-byte ffmpeg form) | Show ordering |
| `tven` | Episode ID (ViDL: video ID) | Display / identity hint |
| `tvnn` | Network (ViDL: extractor) | Display |
| `stik` | Media kind | Category |
| `hdvd` | Resolution class (0 SD, 1 720p, 2 1080p, 3 2160p+) | Badge (actual resolution is taken from the track) |
| `©day` | Date `YYYY-MM-DD` | Year / sort |
| `©gen` | Genre | Filter |
| `desc`, `ldes`, `sdes` | Short / long description, show description | Detail views |
| `keyw` | Keywords (hashtags) | Search |
| `rtng` | Explicit | Badge |
| `©grp` | Grouping (ViDL: Shorts, Live, playlist) | Sub-grouping within a show |
| `covr` | Cover art | Artwork endpoint |
| `trkn`, `disk` | Track / disc number | Album track order (music) |
| `----:com.apple.iTunes:VIDEO_URL`, `CHANNEL_URL`, `CHANNEL_ID`, `UPLOAD_TIMESTAMP`, `EPISODE_ORDER` | ViDL freeform tags | Kept and exposed as extra metadata |

Category rules (decided Q-LIB-7, evaluated top to bottom; first match wins):

| Category | Rule | Navigation |
|---|---|---|
| **Music** | Audio-only file, or `stik` 1. Music videos (`stik` 6) also go here, attached to the artist (decided Q-LIB-10). | Album grid (`©alb` + `aART`) → tracks in `disk`/`trkn` order; artist as a secondary view. |
| **Channels** | Has ViDL's freeform tags (`VIDEO_URL` / `CHANNEL_ID`). | Channel (`tvsh`/`aART`) → episodes in `tves` order, optionally split by `©grp` (Videos / Shorts / Live / playlist). |
| **Shows** | `stik` 10 **and** `tvsn` set (and not ViDL). | Show (`tvsh`) → Season (`tvsn`) → Episode (`tves`). |
| **Movies** | `stik` 9. | Flat grid → item. |
| **Standalone** | Everything else that is video: Home Video (`stik` 0), `stik` 10 without a season, untagged video. | Like Movies: flat grid → straight to the single item. |

Each category also gets "Recently added" and "Continue watching" rows (per device).

---

## 4. Server — HTTP, native API, DLNA (Phase 2)

### 4.1 `quickav-http`

- **Decided (Q-HTTP-1): our own HTTP/1.1 server on tokio**, structured like ApusDLNA's
  `Server`/`Request`/`Response`. Incremental request parser (pure, table- and fuzz-tested,
  bounded to the 64 KiB header cap), response writer that **preserves header case** exactly
  (some DLNA renderers are case sensitive), tracked per-connection tasks, and `stop()` that
  cancels listener, connections and tasks and releases the port.
- Byte ranges (single-range; table-driven tests ported from Apus `parseRange`), `HEAD`,
  keep-alive, `Connection: close`, `Content-Length` for files, bounded streaming bodies,
  64 KiB header cap.
- Zero-copy file serving (`sendfile`) is a possible optimization for 8K bitrates (~100+ Mbit/s) —
  measure first.

### 4.2 `quickav-api` — native QuickAV API

- JSON over HTTP (REST), described with OpenAPI (decided Q-API-1).
- Endpoints (sketch): server info, register/announce capabilities, browse container (paged,
  sorted), item detail (tracks, metadata, playability per track), artwork, media stream, subtitle
  stream, change notifications.
- Push (decided: no polling). Decided (Q-API-5): **Server-Sent Events** (`GET /api/v1/events`,
  `text/event-stream`) — one long-lived streamed response, which our own HTTP server already
  supports via bounded streaming bodies; `URLSession.bytes(for:)` reads it natively in Swift;
  reconnect with `Last-Event-ID` so a client never misses a change. WebSocket would add an
  upgrade handshake + framing to our HTTP server and buys nothing here, since every
  client→server action is a normal request.
- Golden JSON fixtures in `protocol/fixtures/` consumed by **both** Rust and Swift tests, so the
  two sides cannot drift.
- API versioning from v1.

### 4.3 `quickav-dlna` — best effort

Port of Apus behavior (SSDP, device description with `X_DLNADOC DMS-1.50`, ContentDirectory
Browse/sort/paging, ConnectionManager, GENA), **minus** the `/mt/` transcode resource. DIDL-Lite
`<res>` carries real `protocolInfo` with DLNA profile names where one exists (e.g.
`AVC_MP4_HP_HD_AAC`); unknown → generic `http-get:*:video/mp4:*`.

"Not playable" for DLNA renderers (decided Q-DLNA-1): list everything, renderer decides. Our
own clients never use DLNA browse — the native API is free to deviate from DLNA wherever useful.
DLNA exposes the same five categories as containers.

---

## 5. Capability negotiation — the core idea (Phase 2, parallel)

```
Client                                   Server
  │  probe own decoders/display           │
  │  (codec strings, max res, fps,        │
  │   HDR modes, audio formats, subs)     │
  │── POST /api/v1/capabilities ─────────▶│  stores profile (per session/device)
  │── GET  /api/v1/browse/... ───────────▶│  each item/track annotated:
  │◀──────── playable: true|false ────────│  { playable, reasons:[…], bestTracks }
```

- **Capability vocabulary** (in `protocol/capabilities.md`): RFC 6381 codec strings + profile/
  level ceilings, max resolution and frame rate per codec, bit depth, HDR formats, audio codecs
  and channel counts, subtitle formats.
- **Matching** lives in the server (`quickav-core::Playability`) as a pure function —
  exhaustively table-tested. Granularity: an item is playable if at least one video track and one
  audio track are; per-track flags let the client pick (e.g. play video, but the TrueHD-like audio
  track is unavailable — n/a in MP4, but E-AC-3/AC-4 vs device matters).
- Apple probing: `AVURLAsset.isPlayableExtendedMIMEType("video/mp4; codecs=\"…\"")`,
  `VTIsHardwareDecodeSupported`, `AVPlayer.eligibleForHDRPlayback` / display HDR modes, screen
  size/refresh. On tvOS, the *connected display* limits (4K TV vs 8K).
- Capabilities are registered once per session (decided). Unplayable items are shown and marked by default; a client may opt to hide them
  (decided Q-CAP-2).

---

## 6. Apple clients (Phase 3)

Pure Swift (decided). Swift 6.4 strict concurrency, macOS / iOS / iPadOS / tvOS 27.

- **`QuickAVKit`** (SwiftPM): `ServerDiscovery` (Bonjour `NetworkBrowser` + manual address),
  `APIClient` (async/await, `Codable` models tested against `protocol/fixtures`),
  `EventStream` (SSE), `CapabilityProbe`, `PlaybackController` (AVPlayer/AVKit),
  `MusicPlayback` (queue, Now Playing), `Library` model (observable).
- **App**: multiplatform SwiftUI (macOS, iOS/iPadOS, tvOS). Its screens, layouts and the
  v1 feature list (Q-APPLE-4) are in [`Design.md`](Design.md).
- Tests: swift-testing, structure mirroring ApusDLNA (one file per area), `URLProtocol` stubs,
  shared golden fixtures, a local-server e2e suite against `quickavd` running on the Mac.

---

## 7. Client framework for Windows, Android, Linux (Phase 4)

**Postponed** (decided): the Windows/Android/Linux clients come later, and their remaining
decisions (depth per platform, Windows binding route) wait until then. Direction already
chosen: Option A — a Rust `quickav-client` crate (discovery, API client, models, SSE,
playability helpers) with UniFFI bindings. One third-party tool/crate is acceptable after a
documented quality review (e.g. `uniffi-bindgen-cs` for C#).

What happens *now* so the later clients are cheap: the protocol (`protocol/openapi.yaml`,
capability vocabulary, golden fixtures) is written platform-neutral, and the capability probe
is specified as an interface each platform implements (Android `MediaCodecList`, Windows Media
Foundation, Linux GStreamer/VA-API).

---

## 8. Operations and packaging (Phase 5)

- Config: TOML file (`/etc/quickav/quickav.toml`) + CLI overrides: several media roots (decided Q-OPS-5), port, friendly name, interface, DLNA on/off, logging, database path.
- **One TCP port for everything** (API, media, artwork, events, DLNA description/SOAP/GENA).
  UDP 1900 (SSDP) and 5353 (mDNS, via the OS responder) are protocol-fixed. Binding failure
  fails startup hard (as Apus).
  Port (decided Q-OPS-6): **9393/tcp** — unassigned in the IANA registry (checked
  2026-12-05) and *below* every OS ephemeral range (Linux 32768–60999, FreeBSD 10000–65535,
  macOS 49152–65535), so an outgoing connection can never be holding it when the server
  starts. Busy media-server ports avoided: 8080, 8096 (Jellyfin), 8200 (MiniDLNA), 32400 (Plex).
  Alternative: 8484 (also unassigned).
- Alpine: static musl binary, `APKBUILD`, OpenRC service, unprivileged user, read-only access
  to media, writable state directory for the database only.
- FreeBSD: `rc.d` script, port/pkg skeleton.
- macOS: `cargo run` for dev, optional launchd plist.
- Graceful shutdown on SIGTERM/SIGINT: `ssdp:byebye`, close connections, release port
  (Apus `stop()` semantics).

### 8.1 Threat model and risks (no auth, no TLS)

Usability guard: every mitigation must be invisible to normal use on a LAN/VPN; anything that
rejects a request answers with a clear reason. Accepted, by decision: anyone who can reach the port can browse and stream the whole library
and read/change per-device state; traffic is plaintext. Remaining risks worth knowing, with
the mitigations (decided Q-SEC-2: all, provided none hurts usability):

| # | Risk | Why it matters even behind a firewall | Cheap mitigation |
|---|---|---|---|
| R1 | **DNS rebinding** | A web page opened in any browser on the LAN can re-point its own hostname to the server's IP and then read the API/media (the request comes from *inside* the firewall). | Accept `Host` = any IP literal, the machine's own names, `*.local`, plus extra hostnames from config; rejection answers with a clear message naming the config key. |
| R2 | **Cross-site requests (CSRF)** | The same browser can *send* writes (resume/watched, capability registration) without reading answers. | Write endpoints require `Content-Type: application/json` (forces a CORS preflight) and no CORS headers are ever sent. |
| R3 | **GENA callback SSRF** | DLNA `SUBSCRIBE` makes the server send HTTP NOTIFYs to any URL a client gives — usable to make the server hit internal hosts. | Only accept callback hosts equal to the subscriber's own IP; cap subscriptions. |
| R4 | **SSDP reflection** | M-SEARCH replies to spoofed sources can turn the server into a UDP amplifier. | Answer only senders on a local subnet; multicast TTL 2; respect `MX`; rate-limit replies. |
| R5 | **Malicious/corrupt media files** | The MP4 parser reads every file in the library; a crafted file could panic or exhaust memory. | Never allocate from box sizes without checks, caps per box, fuzzing in CI, probes isolated per task with a timeout, failures mark the item unplayable instead of crashing. |
| R6 | **Resource exhaustion** | Now there are request bodies (Apus had none), sessions and DB writes; a buggy client can fill disk or memory. | Body size cap, cap on sessions/devices (oldest evicted), connection cap, header/idle timeouts (slowloris). |
| R7 | **Accidental exposure** | A port-forward or a later firewall change exposes everything to the internet without auth. | Never use UPnP-IGD port mapping; by default refuse non-private source addresses — the default allow list includes RFC 1918, link-local, IPv6 ULA **and CGNAT 100.64/10** so VPN/Tailscale-style clients keep working; configurable. Listen on all interfaces by default (usability), restrictable by config. |
| R8 | **Path traversal / symlinks** | A symlink inside a media root can point anywhere (`/etc`, other users' files). | IDs resolve only through the DB; never accept paths; follow symlinks only when the target is inside a media root, with loop detection (decided Q-SEC-3). |
| R9 | **Privacy of viewing state** | Any LAN client can read every device's history/resume state. | Accepted (no users). Mention in README. |
| R10 | **Range/size arithmetic** | 64-bit file sizes (8K files > 4 GiB) and range math can overflow. | Checked arithmetic + property tests on range parsing. |
| R11 | **Supply chain** | Each crate runs with server privileges. | Strictly well-known crates, `cargo deny` + `cargo audit`, pinned `Cargo.lock`. |
| R12 | **Privilege** | A bug becomes an exploit with the daemon's rights. | Unprivileged user, read-only media, no ports < 1024 needed. |

---

## 9. Phase order and exit criteria

| Phase | Content | Exit criteria |
|---|---|---|
| 0 | Q&A, repo skeleton, lints, toolchains, cross-OS test runners | Empty documented workspace green on macOS, Alpine, FreeBSD |
| 1 | `core`, `media` (MP4 parser), `library` | Probes real 8K HEVC/AV1/DV fixtures correctly; fuzzers run clean; scan of a large test tree bounded in memory |
| 2 | `http`, `api`, capability matching, `server`, `quickavd`; protocol spec + fixtures | e2e: start → browse → byte-identical streaming with ranges → playability flags; slow-client memory bound; one ready line |
| 2b | `dlna` (best effort) | Apus-equivalent e2e suite passes; manual check with a real renderer (VLC / TV; devices chosen at Phase 2b) |
| 3 | Apple: `QuickAVKit` + apps | Plays from `quickavd` on all four platforms; unplayable items shown as such; subtitles + audio track switching |
| 4 | Client framework — **postponed** | Decided when those clients start |
| 5 | Packaging, docs, README accepted-risks, release checklist (hour-scale soak) | Installable on Alpine + FreeBSD |

Each phase: questions → failing tests → implementation → docs → `TODO.md` decisions/work log.

---

## 10. Open questions (consolidated)

**Repository / process**
- ✅ Q-REPO-1: Is the proposed monorepo layout (§2.1) OK, including Swift app and framework in the
  same repo?
- ✅ Q-REPO-2: CI — GitHub Actions, or local scripts only? Is a FreeBSD VM available to you?

**Rust**
- ✅ Q-RUST-1: tokio as async runtime OK?
- ✅ Q-RUST-2: Dependency philosophy — minimal (hand-roll where reasonable) vs pragmatic use of
  well-known crates (`quick-xml`, `serde`, `thiserror`, `socket2`, `notify`, `rusqlite`)?

**Media**
- ✅ Q-MEDIA-1: Own MP4 parser (recommended) vs extending an existing crate?
- ✅ Q-MEDIA-2: Metadata sources — embedded MP4 tags only, sidecar files (`.nfo`, artwork `.jpg`),
  and/or online providers (TMDB etc.)?
- ✅ Q-MEDIA-3: Subtitles — embedded only (`tx3g`/`wvtt`), or sidecar `.srt`/`.vtt` too? Note:
  AVPlayer cannot attach sidecar subtitles to progressive MP4, so sidecars mean client-side
  rendering (or server-side SRT→WebVTT *text* conversion — is that within "no transcoding"?).
- ✅ Q-MEDIA-4: Audio-only MP4 (`.m4a`, music) in scope, or video only?
- ✅ Q-TEST-1: Do you have test media (8K, HDR, DV, multi-audio, subtitles), or should fixtures be
  generated (ffmpeg on the dev Mac) / downloaded from freely licensed sources?

**Library**
- ✅ Q-LIB-1: In-memory index (Apus) or persistent SQLite?
- ✅ Q-LIB-2: Stable object IDs across restarts/rescans required (needed for resume/favorites)?
- ✅ Q-LIB-3: Live file watching, periodic rescan, or manual?
- ✅ Q-LIB-4: Filesystem mirror or metadata-driven virtual views?

**API / discovery**
- ✅ Q-API-1: JSON/REST (OpenAPI) vs gRPC vs custom?
- ✅ Q-API-2: Change notifications: SSE, WebSocket, or polling?
- ✅ Q-API-3: Is HLS *packaging without re-encoding* (serving the MP4 as fMP4 segments + playlist)
  out of scope like transcoding? Progressive MP4 + byte ranges works with AVPlayer, so
  recommended: out of scope. Reversed by Q-API-10 for very long and very heavy videos.
- ✅ Q-API-4: Native discovery via Bonjour/DNS-SD, SSDP, or both?
- ✅ Q-HTTP-1: hyper vs hand-written HTTP/1.1?

**Capabilities**
- ✅ Q-CAP-1: Capabilities per session (registered) or per request (header)?
- ✅ Q-LIB-5: File identity across renames/moves (path, inode, or `moov` fingerprint)?
- ✅ Q-LIB-6: Safety-net rescan while OS watching works (e.g. daily)?
- ✅ Q-LIB-9: Duplicate removal — separate admin command + API "hide" flag (§3.3)?
- ✅ Q-LIB-10: Music videos (`stik` 6) — Music or Standalone?
- ✅ Q-API-5: Server-Sent Events for push?
- ✅ Q-OPS-5: One or several media roots?
- ✅ Q-OPS-6: Port 9393?
- ✅ Q-SEC-2: Which mitigations from §8.1 to include (recommended: all — each is small)?
- ✅ Q-PIN-2: What can be locked behind the PIN?
- ✅ Q-SEC-3: Symlinks — skip, or follow within media roots?
- ✅ Q-APPLE-4: Confirm the v1 feature list in §6.
- ✅ Q-CAP-2: Unplayable items always shown-but-marked, or optionally hidden?
- ✅ Q-DLNA-1: DLNA "not playable" handling — (a) list all, (b) per-renderer filtering, (c) marker?

**Apple**
- ✅ Q-APPLE-1: Deployment floor — 27 on all platforms (matches ApusDLNA's macOS 27)?
- ✅ Q-APPLE-2: v1 feature scope (browse/play only, or resume/continue watching, search, artwork
  grid…)?
- ✅ Q-APPLE-3: Pure Swift client, or Swift UI on top of a shared Rust client core?

**Framework**
- ✅ Q-FW-1: Option A / B / C in §7?
- ✅ Q-FW-2: Depth per platform in this project?
- ✅ Q-FW-3: UniFFI officially generates Kotlin (and Swift/Python); C# bindings need the third-party
  `uniffi-bindgen-cs`, which may not meet the "strictly well-known crates" rule. Windows
  alternative: plain C ABI (`cbindgen`) + hand-written C# P/Invoke wrapper. Which one?

**Operations**
- ✅ Q-OPS-1: Alpine host CPU architecture (x86_64 / aarch64)?
- ✅ Q-OPS-2: Output discipline — Apus "one ready line, then silence", or opt-in logging?
- ✅ Q-OPS-3: FreeBSD architecture/version to target?
- ✅ Q-OPS-4: Multiple media roots? Fixed port (Apus: 8080, fail hard)?
- ✅ Q-SEC-1: Confirm: no auth, no TLS, LAN-only accepted-risk model as in ApusDLNA?

**Import folder (asked 2026-12-07)**
- ✅ Q-IMP-1: What happens to a file copied into the import folder? (a) moved into the media
  folder and **sorted by its tags** — `Movies/Title (Year).mp4`, `Shows/Show/Season 02/…`,
  `Channels/Channel/…`, `Music/Artist/Album/03 Title.m4a`, `Standalone/…` (recommended);
  (b) moved unchanged into the media folder; (c) it stays there and is simply watched (this
  already works with any media folder today).
- ✅ Q-IMP-2: Where is it? (a) a fixed folder `Import` inside the first media folder, created
  automatically, no option (recommended); (b) its own config option.
- ✅ Q-IMP-3: Files QuickAV cannot use (not MP4, damaged): (a) moved to `Import/Not imported/`
  with a short text file giving the reason (recommended); (b) left where they are; (c)
  deleted.
- ✅ Q-IMP-4: A file that is already in the library (same media data): (a) moved to
  `Import/Not imported/` as a duplicate (recommended); (b) imported anyway (shown in the
  duplicates list); (c) deleted.
- ✅ Q-IMP-5: Name clash with different content at the target: add ` (2)` (recommended)?
- Decided technically unless you object: a file is imported only when its copy has
  finished (no writes for some seconds, and the close-after-write event); moves within one
  filesystem are renames, across filesystems copy → verify → delete; the server needs write
  access to the media folders (owned by the `quickav` user).

**Phase 5 — packaging (asked 2026-12-07)**
- ✅ Q-PKG-6: Install locations. Proposal (config and database paths as decided in Q-OPS-7):
  FreeBSD `/usr/local/sbin/quickavd`, `/usr/local/bin/quickav-admin`,
  `/usr/local/etc/rc.d/quickavd`, logs `/var/log/quickav/`; Alpine `/usr/sbin/quickavd`,
  `/usr/bin/quickav-admin`, `/etc/init.d/quickavd` (OpenRC), logs `/var/log/quickav/`.
  Alternative: everything under one folder such as `/opt/quickav` (non-traditional).
- ✅ Q-PKG-7: `./configure` has no options: it detects the system, checks Rust ≥ 1.88,
  SQLite and pkgconf, and prints the exact command for anything missing (it does not
  install packages itself). The one exception: `DESTDIR` for the port/APKBUILD staging.
  OK?
- ✅ Q-PKG-8: `make install` (as root) installs the files, creates the system user `quickav`
  (no login), the database and log folders, a default config only if none exists (never
  overwritten), then **enables and starts** the service; running it again upgrades and
  restarts. OK, or should enabling/starting be left to the user?
- ✅ Q-PKG-9: Default media folder in a fresh config: (a) `/srv/media` on Alpine and
  `/usr/local/quickav/media` on FreeBSD, created and owned by `quickav`; (b) one path for
  both, e.g. `/srv/quickav`; the admin then edits the config for other folders (e.g.
  `/zstorage/quickav-media`).
- ✅ Q-PKG-10: Service logging: level `info` to `/var/log/quickav/quickavd.log`, rotated by
  the system's tools (newsyslog on FreeBSD, logrotate on Alpine) (recommended), or to
  syslog?
- ✅ Q-PKG-11: `make uninstall` removes programs and the service, but keeps the config,
  database, logs and the `quickav` user. OK?
- ✅ Q-PKG-12: macOS server app. Proposal: "QuickAV Server.app", generated by `make` on
  macOS: a small menu-bar app that bundles `quickavd`, asks for the media folders on first
  start (its only setting), runs at login, and shows status, address and the log. It runs
  as the logged-in user — macOS privacy rules make a separate `quickav` user awkward for
  media in the user's folders. Signed with team GZ739A9XGT and notarized (Developer ID) so
  it opens without warnings. OK, or a headless LaunchDaemon as user `quickav` instead?
- ✅ Q-PKG-13: The port and APKBUILD build from the local checkout (no download), only for
  installing on your own machines. OK?
- ✅ Q-PKG-14: Release check: a soak test of at least an hour on `blackduck` (streaming,
  browsing, file changes; memory and open files stay flat) before Phase 5 is done. OK?
- ✅ Q-PKG-15: Version: 1.0.0 at the end of Phase 5, or stay 0.x until after the UI/UX rework?

