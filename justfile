# QuickAV task runner. `just` lists the recipes; every recipe is documented by the comment
# above it (shown in `just --list`).

set shell := ["bash", "-euo", "pipefail", "-c"]

# SSH logins of the test machines: the Alpine VM (UTM) and the FreeBSD machine "blackduck" (override in the environment or ~/.ssh/config).
alpine_vm := env("QUICKAV_ALPINE_VM", "dev@192.168.64.19")
freebsd_vm := env("QUICKAV_FREEBSD_VM", "quickav@blackduck")

# List the available recipes.
default:
    @just --list

# Run the whole server test suite on this machine.
test:
    cd server && cargo test --workspace --all-targets

# Format check, clippy with warnings as errors, and the documentation build.
lint:
    cd server && cargo fmt --check
    cd server && cargo clippy --workspace --all-targets -- -D warnings
    just doc

# Build the documentation of every item, private ones included; warnings are errors.
doc:
    cd server && RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items

# Check dependency licenses, advisories and sources with cargo-deny.
deny:
    cd server && cargo deny check

# Apply rustfmt to the whole workspace.
fmt:
    cd server && cargo fmt

# Everything that must pass before a commit: lint, tests, dependency checks.
check: lint test deny

# Run the test suite inside the Alpine VM (aarch64, musl).
test-alpine:
    scripts/vm-test.sh {{alpine_vm}}

# Run the test suite on the FreeBSD machine (amd64).
test-freebsd:
    scripts/vm-test.sh {{freebsd_vm}}

# Run the release server on this Mac (default configuration) for real devices; keeps the Mac awake.
serve:
    cd server && cargo build --release -p quickavd
    caffeinate -is server/target/release/quickavd

# Run the tests on macOS, Alpine and FreeBSD.
test-all: test test-alpine test-freebsd

# QuickAVKit tests on this Mac (the end-to-end tests use the debug server build).
test-apple:
    cd server && cargo build -q -p quickavd
    cd clients/apple/QuickAVKit && swift test

# Swift documentation check, and QuickAVKit builds for iOS and tvOS.
lint-apple:
    python3 -I scripts/check-swift-docs.py clients/apple
    cd clients/apple/QuickAVKit && xcodebuild -scheme QuickAVKit -destination generic/platform=iOS -quiet build
    cd clients/apple/QuickAVKit && xcodebuild -scheme QuickAVKit -destination generic/platform=tvOS -quiet build

# Build the app for macOS, iOS and tvOS (unsigned).
build-apple:
    cd clients/apple && xcodebuild -project QuickAV.xcodeproj -scheme QuickAV -destination platform=macOS -quiet CODE_SIGNING_ALLOWED=NO build
    cd clients/apple && xcodebuild -project QuickAV.xcodeproj -scheme QuickAV -destination generic/platform=iOS -quiet CODE_SIGNING_ALLOWED=NO build
    cd clients/apple && xcodebuild -project QuickAV.xcodeproj -scheme QuickAV -destination generic/platform=tvOS -quiet CODE_SIGNING_ALLOWED=NO build

# UI tests on the iPhone simulator against a temporary server with the media fixtures.
ui-test-apple device="iPhone 18 Pro":
    scripts/ui-test.sh "{{device}}"

# UI tests on the Apple TV simulator: Top Shelf content and opening an item from it.
ui-test-tv device="Apple TV 4K (4th generation)":
    scripts/ui-test.sh "{{device}}"

# Build and print the daemon version, as a smoke test of the binary.
version:
    cd server && cargo run -q -p quickavd -- --version
