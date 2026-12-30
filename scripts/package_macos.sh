#!/usr/bin/env bash
set -euo pipefail

target=${1:?missing Rust target}
arch=${2:?missing package architecture}
: "${VERSION:?missing version}" "${MACOSX_DEPLOYMENT_TARGET:?missing minimum macOS version}"
case "$target/$arch" in
    x86_64-apple-darwin/x64) cpu=x86_64 ;;
    aarch64-apple-darwin/arm64) cpu=arm64 ;;
    *) echo "Unexpected macOS target and architecture: $target/$arch" >&2; exit 1 ;;
esac

contents=RuShell.app/Contents
icons=AppIcon.iconset
image="dist/RuShell-$VERSION-macos-$arch.dmg"
mkdir -p dist
mkdir RuShell.app "$icons"
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 "target/$target/release/fs-app" "$contents/MacOS/RuShell"
lipo "$contents/MacOS/RuShell" -verify_arch "$cpu"
cp -R assets "$contents/MacOS/"

for size in 16 32 128 256 512; do
    sips -z "$size" "$size" assets/images/logo.png --out "$icons/icon_${size}x${size}.png"
    double=$((size * 2))
    sips -z "$double" "$double" assets/images/logo.png --out "$icons/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$icons" -o "$contents/Resources/AppIcon.icns"

cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key><string>RuShell</string>
    <key>CFBundleIdentifier</key><string>com.johnny5826.rushell</string>
    <key>CFBundleName</key><string>RuShell</string>
    <key>CFBundleDisplayName</key><string>RuShell</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSPrincipalClass</key><string>NSApplication</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
</dict>
</plist>
PLIST
plutil -lint "$contents/Info.plist"
codesign --force --deep --sign - RuShell.app
codesign --verify --deep --strict --verbose=2 RuShell.app
hdiutil create -volname "RuShell $VERSION" -srcfolder RuShell.app -ov -format UDZO -fs HFS+ "$image"
hdiutil verify "$image"
ls -lh "$image"
