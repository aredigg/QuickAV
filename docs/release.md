# Release checklist

Everything here must pass before a version is called a release (decision Q-PKG-14).

1. **Version**: set it in `server/Cargo.toml` (workspace) and `MARKETING_VERSION` in
   `clients/apple/QuickAV.xcodeproj`; port and APKBUILD `DISTVERSION`/`pkgver`; regenerate
   the golden files (`QUICKAV_UPDATE_GOLDEN=1 cargo test -p quickav-api` in `server/`).
2. **Server tests on all systems**: `just lint` and `just test-all` (macOS, Alpine VM,
   FreeBSD machine) — all green, no warnings.
3. **Apple**: `just lint-apple`, `just test-apple`, `just build-apple` (no warnings),
   `just ui-test-apple` and `just ui-test-tv`.
4. **Install cycle** on FreeBSD and Alpine: `./configure && make && make install`, check the
   service and log, `make install` again (upgrade keeps the configuration),
   `make uninstall KEEP_DATA=1`, `make install`, `make uninstall` (media kept).
5. **Packages**: build the FreeBSD port and the APKBUILD; install, start and remove them.
6. **macOS**: `make app`; start *QuickAV Server.app*, add a media folder, play from an app;
   `sudo make install` on a test Mac for the system service.
7. **Soak**: at least an hour on the FreeBSD machine with a large file and a long file:
   `scripts/soak.py --server HOST --ssh USER@HOST --minutes 75 --import-fixture FILE
   MEDIA_FOLDER` — memory growth below the budget, open files back to the start, no errors.
8. **Devices**: play on an iPhone, iPad, Apple TV (including the Top Shelf), a Mac, and a
   DLNA renderer.
9. **Notes**: `TODO.md` phase table and work log; decisions in `Implementation.md` and `Design.md`.
