#!/bin/sh
# Build Paneline for macOS (universal: Apple silicon + Intel, ad-hoc signed), package it
# into dist/ (zip + dmg), install it to /Applications, and remove the copy left in the
# build folder so Launchpad/Spotlight show a single Paneline.
#   scripts/build-mac.sh            build, package, install
#   scripts/build-mac.sh --no-install
set -eu
cd "$(dirname "$0")/.."
INSTALL=1; [ "${1:-}" = "--no-install" ] && INSTALL=0

VERSION=$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' src-tauri/tauri.conf.json | head -1)
TARGET_DIR=src-tauri/target.noindex
APP="$TARGET_DIR/universal-apple-darwin/release/bundle/macos/Paneline.app"
LSR=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

echo "== building Paneline $VERSION (universal)"
# The project-local Tauri CLI (devDependency), so CI needs no `cargo install tauri-cli`.
npx tauri build --target universal-apple-darwin
codesign --verify --deep --strict "$APP"

echo "== packaging into dist/"
mkdir -p dist
rm -f "dist/Paneline-$VERSION-universal.zip" "dist/Paneline-$VERSION-universal.dmg"
ditto -c -k --keepParent "$APP" "dist/Paneline-$VERSION-universal.zip"
STAGE=$(mktemp -d)
ditto "$APP" "$STAGE/Paneline.app"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname Paneline -srcfolder "$STAGE" -ov -format UDZO \
  "dist/Paneline-$VERSION-universal.dmg" 2>&1 | grep -v -i deprecated || true
rm -rf "$STAGE"

if [ "$INSTALL" = 1 ]; then
  echo "== installing to /Applications"
  osascript -e 'tell application "Paneline" to quit' 2>/dev/null || true
  i=0; while pgrep -f "Paneline.app/Contents/MacOS/paneline" >/dev/null && [ $i -lt 10 ]; do sleep 1; i=$((i+1)); done
  rm -rf /Applications/Paneline.app
  ditto "$APP" /Applications/Paneline.app
fi

# Drop the build-folder copy: it would show up as a second Paneline in Launchpad.
"$LSR" -u "$APP" 2>/dev/null || true
rm -rf "$APP"

ls -la dist
if [ "$INSTALL" = 1 ]; then echo "installed: /Applications/Paneline.app"; fi
