# QuickShow

©️ 2026 Are Digranes

A quick and easy media server for MPEG-4 video and music, with native clients.

- **`quickshowd`** — the server, written in Rust. Runs on Alpine Linux, FreeBSD and macOS.
  It serves the original files without transcoding; clients announce which codecs they can
  play, and the server marks the rest as not playable. DLNA is supported on a best-effort basis.
- **QuickShow for Apple platforms** — tvOS, macOS, iOS and iPadOS app in Swift *(planned)*.
- **Client framework** for Windows, Android and Linux *(planned, later)*.

The plan and all design decisions are in [`Implementation.md`](Implementation.md); progress is
logged in [`TODO.md`](TODO.md).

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
