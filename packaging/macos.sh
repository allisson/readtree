#!/bin/sh
# Makes target/packages/readtree-<version>-macos.zip, with Readtree.app for arm64 and x64.
# The app is not notarized (docs/spec.md, section 7).
set -eu
cd "$(dirname "$0")/.."
version=$(cargo pkgid -p readtree | sed 's/.*[#@]//')
targets="aarch64-apple-darwin x86_64-apple-darwin"
out=target/packages
app=$out/Readtree.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

for target in $targets; do
    cargo build --release --locked -p readtree --target "$target"
done
for name in readtree readtree-app; do
    set --
    for target in $targets; do set -- "$@" "target/$target/release/$name"; done
    lipo -create "$@" -output "$app/Contents/MacOS/$name"
done
cp assets/icon.icns "$app/Contents/Resources/icon.icns"
cp LICENSE "$app/Contents/Resources/LICENSE.txt"
for target in $targets; do
    python3 packaging/notices.py "$target" > "$app/Contents/Resources/THIRD-PARTY-$target.txt"
done
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>dev.allisson.readtree</string>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleLocalizations</key><array><string>en</string><string>pt-BR</string></array>
    <key>CFBundleName</key><string>Readtree</string>
    <key>CFBundleExecutable</key><string>readtree-app</string>
    <key>CFBundleIconFile</key><string>icon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>15.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
# Without a certificate. An arm64 Mac refuses code with no signature at all.
codesign --force --sign - "$app/Contents/MacOS/readtree"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
ditto -c -k --keepParent "$app" "$out/readtree-$version-macos.zip"
