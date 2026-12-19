# QuickAV

©️ 2026 Are Digranes

A quick and easy media server for MPEG-4 video and music, with native clients.

- **`quickavd`** — the server, written in Rust. Runs on Alpine Linux, FreeBSD and macOS.
  It serves the original files without transcoding; clients announce which codecs they can
  play, and the server marks the rest as not playable. DLNA is supported on a best-effort basis.
- **QuickAV for Apple platforms** — tvOS, macOS, iOS and iPadOS app in Swift.
- **Client framework** for Windows, Android and Linux *(planned, later)*.

The plan and technical decisions are in [`Implementation.md`](Implementation.md), the apps'
UI/UX in [`Design.md`](Design.md); progress is
logged in [`TODO.md`](TODO.md).

## Installing the server

```sh
./configure && make && make install    # the last step as root
```

The server then runs as a service on port 9393. Details, locations and removal:
[`docs/install.md`](docs/install.md).

## Adding media: the import folder

Copy new files into the `Import` folder inside the first media folder. QuickAV checks each
file once the copy has finished and moves it into the library, sorted by its tags
(`Movies/Title (Year).mp4`, `Shows/Show/Season 02/…`, `Music/Artist/Album/…`, …). Details:
[`docs/configuration.md`](docs/configuration.md#the-import-folder).

**Files that are not MP4 are deleted without warning** (except background images named
for their media, which move along), and so are files whose media data is already in the
library. You are responsible for what you copy into the import folder:
keep your own copy until you have checked the result. Damaged MP4 files are deleted too, with
a warning in the server log.

## Security: what QuickAV protects, and the accepted risks

QuickAV is made for a home network behind a firewall. It has **no user accounts, no
passwords and no encryption**: anyone who can reach port 9393 can browse and play
everything that is not PIN-locked, and read or change the playback state of every profile.
Protect it with the firewall; do not forward the port to the internet.

What the server does about the risks that remain on a home network:

| Risk | What QuickAV does |
|---|---|
| Exposure to the internet (a port forward, a firewall change) | Answers only private addresses (home networks, link-local, IPv6 ULA, CGNAT `100.64/10` for VPNs such as Tailscale); never opens ports on the router (no UPnP port mapping). |
| A web page in a browser on the network reading the server (DNS rebinding) | Accepts only requests addressed to an IP address, the machine's own name, `*.local`, or names listed in `hostnames`. |
| A web page sending changes (cross-site requests) | Changes need a JSON body (browsers then ask first) and no CORS headers are ever sent. |
| DLNA abuse: event callbacks to other machines, SSDP reflection | Callbacks only to the subscriber's own address; discovery answers only the local network, rate-limited. |
| Crafted or broken media files | Own MP4 parser with size checks and limits on every box; a bad file is marked unplayable, never crashes the server. |
| Overload by a buggy client | Limits on request size, connections, sessions and idle time. |
| Files outside the media folders through symlinks | Items are found by ID only; symlinks are followed only to targets inside a media folder. |

Accepted, and worth knowing:

- **Playback history is visible** to every device on the network (there are no users).
- **The PIN** keeps locked media out of sight, but it travels unencrypted, like everything
  else. It protects against curious family members, not against someone on the network.
- **The server writes to the first media folder**: files copied into its `Import` folder are
  moved into place, and files that are not MP4, damaged or already in the library are
  deleted (see below).

## Requirements

- Rust ≥ 1.88 (stable features only), edition 2024.
- [`just`](https://github.com/casey/just) and [`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny)
  (`cargo install --locked just cargo-deny`).

## Build and test

```sh
just test          # server tests on this machine
just lint          # rustfmt, clippy (warnings are errors), documentation build
just check         # lint + test + dependency check
just test-all      # also run the tests in the Alpine and FreeBSD VMs
just version       # build the daemon and print its version
```
