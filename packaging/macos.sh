#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=13.0
for arch in aarch64 x86_64; do
  cargo build --locked --release --target "$arch-apple-darwin"
done
dir=$(mktemp -d)
trap 'rm -r "$dir"' EXIT
app="$dir/Tapfold.app"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$dir/Tapfold.iconset" dist
lipo -create target/{aarch64,x86_64}-apple-darwin/release/tapfold -output "$app/Contents/MacOS/tapfold"
lipo -verify_arch arm64 x86_64 "$app/Contents/MacOS/tapfold"
for n in 16 32 128 256 512; do
  sips -z $n $n assets/tapfold.png --out "$dir/Tapfold.iconset/icon_${n}x${n}.png" >/dev/null
  sips -z $((2*n)) $((2*n)) assets/tapfold.png --out "$dir/Tapfold.iconset/icon_${n}x${n}@2x.png" >/dev/null
done
iconutil -c icns "$dir/Tapfold.iconset" -o "$app/Contents/Resources/Tapfold.icns"
cp LICENSE THIRD-PARTY-NOTICES.txt docs/macos.md "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>tapfold</string>
<key>CFBundleIdentifier</key><string>io.github.xx299x.tapfold</string>
<key>CFBundleName</key><string>Tapfold</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>Tapfold</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSInputMonitoringUsageDescription</key><string>在你启用映射时处理快捷键和鼠标侧键。</string>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
"$app/Contents/MacOS/tapfold" --version
"$app/Contents/MacOS/tapfold" config check
ditto -c -k --keepParent "$app" dist/Tapfold-macOS-universal.zip
