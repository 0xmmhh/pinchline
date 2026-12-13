#!/bin/sh
# Build the release binary and wrap it in target/Pinchline.app (T-093).
# Usage: scripts/bundle.sh [--install]   (--install moves it to ~/Applications)
# PINCHLINE_TARGET=x86_64-apple-darwin builds for another CPU (release workflow).
set -eu
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
APP=target/Pinchline.app

if [ -n "${PINCHLINE_TARGET:-}" ]; then
    cargo build --release -p ui --target "$PINCHLINE_TARGET"
    BIN=target/$PINCHLINE_TARGET/release/pinchline
else
    cargo build --release -p ui
    BIN=target/release/pinchline
fi

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/pinchline"
if [ -f crates/ui/assets/AppIcon.icns ]; then
    cp crates/ui/assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
fi

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Pinchline</string>
    <key>CFBundleDisplayName</key><string>Pinchline</string>
    <key>CFBundleIdentifier</key><string>dev.pinchline.app</string>
    <key>CFBundleExecutable</key><string>pinchline</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>LSMinimumSystemVersion</key><string>13.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
PLIST

# Ad-hoc signature: enough to run locally (no Developer ID here).
codesign --force --sign - "$APP"
codesign --verify "$APP"
echo "built $APP ($VERSION)"

if [ "${1:-}" = "--install" ]; then
    mkdir -p "$HOME/Applications"
    rm -rf "$HOME/Applications/Pinchline.app"
    # The app was called Review before: take the old copy away.
    rm -rf "$HOME/Applications/Review.app"
    # Moved, not copied: a second Pinchline.app left in target/ showed up in
    # Spotlight next to the installed one (user, 2026-12-13).
    mv "$APP" "$HOME/Applications/"
    echo "installed $HOME/Applications/Pinchline.app"
fi
