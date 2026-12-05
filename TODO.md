# QuickShow — Work Log & Remaining Work

Date: 2026-12-05 · Branch: `production`
Status: **Phase 0 (skeleton) in progress.** The plan and every decision are in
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

## 2. Dependencies admitted

Rule (Q-RUST-2): strictly well-known crates only; each one is listed here with its reason.

| Crate | Used by | Why |
|---|---|---|
| — | — | Phase 0 has no external dependencies. |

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

### 3.3 Next phase

Phase 1 — `quickshow-core` domain model, `quickshow-media` MP4 parser, `quickshow-library`;
starts with its Q&A step (see `Implementation.md` §9).
