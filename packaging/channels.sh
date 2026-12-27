#!/bin/sh
# Makes the files that Homebrew and winget need, for the packages that are in target/packages:
# channels/Casks/readtree.rb and channels/winget. README.md says where they go.
#
#     packaging/channels.sh [address of the folder with the packages]
set -eu
cd "$(dirname "$0")/.."
version=$(cargo pkgid -p readtree | sed 's/.*[#@]//')
from=${1:-https://github.com/allisson/readtree/releases/download/v$version}
out=target/packages/channels
rm -rf "$out"

hash_of() { openssl dgst -sha256 -r "$1" | cut -c1-64; }

package=target/packages/readtree-$version-macos.zip
if [ -f "$package" ]; then
    mkdir -p "$out/Casks"
    cat > "$out/Casks/readtree.rb" <<CASK
cask "readtree" do
  version "$version"
  sha256 "$(hash_of "$package")"

  url "$(echo "$from" | sed "s/$version/#{version}/")/readtree-#{version}-macos.zip"
  name "Readtree"
  desc "Read-only browser for code, documentation and Git changes"
  homepage "https://github.com/allisson/readtree"

  depends_on macos: :sequoia

  app "Readtree.app"
  binary "#{appdir}/Readtree.app/Contents/MacOS/readtree"

  zap trash: "~/Library/Application Support/readtree"

  caveats <<~EOS
    Readtree is not notarized by Apple, so macOS blocks it the first time.
    Open Readtree once, then go to System Settings > Privacy & Security and
    choose "Open Anyway". An update may ask for it again.
  EOS
end
CASK
fi

package=target/packages/readtree-$version-windows-x64.exe
if [ -f "$package" ]; then
    mkdir -p "$out/winget"
    # An old version of the format, so that an old winget can also check the files.
    common="PackageIdentifier: Allisson.Readtree
PackageVersion: $version"
    format=1.10.0
    # winget warns when this line is missing.
    schema="# yaml-language-server: \$schema=https://aka.ms/winget-manifest"
    cat > "$out/winget/Allisson.Readtree.yaml" <<YAML
$schema.version.$format.schema.json

$common
DefaultLocale: en-US
ManifestType: version
ManifestVersion: $format
YAML
    # The product code is the AppId of windows.iss, with the ending that Inno Setup adds.
    cat > "$out/winget/Allisson.Readtree.installer.yaml" <<YAML
$schema.installer.$format.schema.json

$common
Platform:
- Windows.Desktop
MinimumOSVersion: 10.0.22000.0
InstallerType: inno
Scope: user
UpgradeBehavior: install
Commands:
- readtree
ProductCode: '{4B0C2E8A-6D0F-4C1B-9E57-2F1B7C3A9D64}_is1'
Installers:
- Architecture: x64
  InstallerUrl: $from/readtree-$version-windows-x64.exe
  InstallerSha256: $(hash_of "$package" | tr a-f A-F)
ManifestType: installer
ManifestVersion: $format
YAML
    cat > "$out/winget/Allisson.Readtree.locale.en-US.yaml" <<YAML
$schema.defaultLocale.$format.schema.json

$common
PackageLocale: en-US
Publisher: Allisson Azevedo
PublisherUrl: https://github.com/allisson
PackageName: Readtree
PackageUrl: https://github.com/allisson/readtree
License: MIT
LicenseUrl: https://github.com/allisson/readtree/blob/v$version/LICENSE
ShortDescription: A read-only browser for code, documentation and Git changes.
Moniker: readtree
Tags:
- code
- diff
- git
- markdown
- viewer
ManifestType: defaultLocale
ManifestVersion: $format
YAML
fi
find "$out" -type f
