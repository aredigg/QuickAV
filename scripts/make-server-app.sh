#!/bin/sh
# Builds "QuickAV Server.app", the menu-bar app that runs quickavd while the user is
# logged in (decision Q-PKG-12 c). Called by `make app` on macOS; no Xcode project needed.
#
# Usage: sh scripts/make-server-app.sh
#
# The app is written to build/QuickAV Server.app. It is signed with a Developer ID when one
# is in the keychain (and notarized when a notarytool keychain profile named "quickav"
# exists), otherwise with an Apple Development certificate, otherwise ad hoc. Without a
# Developer ID the app opens without warnings only on Macs of the same developer team.
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
[ "$(uname -s)" = Darwin ] || { echo "make app: macOS only" >&2; exit 1; }
. "$root/build/config.sh"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/server/Cargo.toml" | head -1)"
app="$root/build/QuickAV Server.app"
contents="$app/Contents"

# The server program.
(cd "$root/server" && "$cargo" build --release --locked -p quickavd)

# The bundle.
rm -rf "$app"
mkdir -p "$contents/MacOS" "$contents/Resources"
xcrun swiftc -O -parse-as-library -target "$(uname -m)-apple-macos27.0" \
    -framework SwiftUI -framework ServiceManagement \
    -o "$contents/MacOS/QuickAV Server" \
    "$root/clients/apple/QuickAVServer/QuickAVServerApp.swift"
cp "$root/server/target/release/quickavd" "$contents/MacOS/quickavd"

# The icon, from the placeholder icon set.
icons="$root/clients/apple/QuickAV/Assets.xcassets/AppIcon.appiconset"
iconset="$root/build/QuickAVServer.iconset"
rm -rf "$iconset" && mkdir -p "$iconset"
for size in 16 32 128 256 512; do
    cp "$icons/mac-${size}@1x.png" "$iconset/icon_${size}x${size}.png"
    cp "$icons/mac-${size}@2x.png" "$iconset/icon_${size}x${size}@2x.png"
done
iconutil -c icns -o "$contents/Resources/AppIcon.icns" "$iconset"
rm -rf "$iconset"

cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key><string>QuickAV Server</string>
	<key>CFBundleDisplayName</key><string>QuickAV Server</string>
	<key>CFBundleIdentifier</key><string>com.jackalworks.quickav.server</string>
	<key>CFBundleExecutable</key><string>QuickAV Server</string>
	<key>CFBundleIconFile</key><string>AppIcon</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleShortVersionString</key><string>$version</string>
	<key>CFBundleVersion</key><string>$version</string>
	<key>LSMinimumSystemVersion</key><string>27.0</string>
	<key>LSUIElement</key><true/>
	<key>LSApplicationCategoryType</key><string>public.app-category.entertainment</string>
	<key>NSLocalNetworkUsageDescription</key><string>QuickAV Server announces itself on your network so the QuickAV apps and TVs can find it.</string>
	<key>NSHumanReadableCopyright</key><string>© 2026 Are Digranes</string>
</dict>
</plist>
PLIST

# Signing: Developer ID, else Apple Development, else ad hoc.
identity="$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application:.*\)"/\1/p' | head -1)"
[ -n "$identity" ] || identity="$(security find-identity -v -p codesigning | sed -n 's/.*"\(Apple Development:.*\)"/\1/p' | head -1)"
[ -n "$identity" ] || identity="-"
codesign --force --options runtime --timestamp=none --sign "$identity" "$contents/MacOS/quickavd"
codesign --force --options runtime --timestamp=none --sign "$identity" "$app"
codesign --verify --strict "$app"

case "$identity" in
    "Developer ID Application:"*)
        if xcrun notarytool history --keychain-profile quickav >/dev/null 2>&1; then
            zip="$root/build/QuickAVServer.zip"
            ditto -c -k --keepParent "$app" "$zip"
            xcrun notarytool submit "$zip" --keychain-profile quickav --wait
            xcrun stapler staple "$app"
            rm -f "$zip"
            echo "make app: signed with $identity and notarized"
        else
            echo "make app: signed with $identity (not notarized: no notarytool profile \"quickav\")"
        fi
        ;;
    -) echo "make app: signed ad hoc (no signing certificate in the keychain)" ;;
    *) echo "make app: signed with an Apple Development certificate (for this team's Macs)" ;;
esac
echo "Built: $app — copy it to /Applications (make install-app)."
