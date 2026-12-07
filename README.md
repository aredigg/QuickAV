# QuickAV

©️ 2026 Are Digranes

A quick and easy media server for MPEG-4 video and music, with native clients.

- **`quickavd`** — the server, written in Rust. Runs on Alpine Linux, FreeBSD and macOS.
  It serves the original files without transcoding; clients announce which codecs they can
  play, and the server marks the rest as not playable. DLNA is supported on a best-effort basis.
- **QuickAV for Apple platforms** — tvOS, macOS, iOS and iPadOS app in Swift.
- **Client framework** for Windows, Android and Linux *(planned, later)*.

The plan and all design decisions are in [`Implementation.md`](Implementation.md); progress is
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

**Files that are not MP4 are deleted without warning**, and so are files whose media data
is already in the library. You are responsible for what you copy into the import folder:
keep your own copy until you have checked the result. Damaged MP4 files are deleted too, with
a warning in the server log.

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
