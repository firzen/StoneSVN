#!/usr/bin/env bash
set -euo pipefail

# Compile and sign the nested extension before Tauri seals the containing app.
source_dir=src-tauri/macos/finder
output_dir=${1:?Pass an output directory}
architecture=${2:-$(uname -m)}
case "$architecture" in
  aarch64|arm64) architecture=arm64; minimum=11.0 ;;
  x86_64) minimum=10.13 ;;
  *) echo "Unsupported Finder extension architecture: $architecture" >&2; exit 1 ;;
esac

extension="$output_dir/StoneSVNFinder.appex"
mkdir -p "$extension/Contents/MacOS" "$extension/Contents/Resources" "$output_dir/module-cache"
cp "$source_dir/Info.plist" "$extension/Contents/Info.plist"
version=$(node -p "require('./src-tauri/tauri.conf.json').version")
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $version" "$extension/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $version" "$extension/Contents/Info.plist"
for localization in "$source_dir"/*.lproj; do
  cp -R "$localization" "$extension/Contents/Resources/"
done
xcrun swiftc -O -application-extension -target "$architecture-apple-macosx$minimum" \
  -module-cache-path "$output_dir/module-cache" -Xlinker -e -Xlinker _NSExtensionMain \
  "$source_dir/FinderSync.swift" -o "$extension/Contents/MacOS/StoneSVNFinder"
codesign --force --sign "${APPLE_SIGNING_IDENTITY:--}" --options runtime \
  --entitlements "$source_dir/Entitlements.plist" "$extension"
codesign --verify --strict "$extension"
