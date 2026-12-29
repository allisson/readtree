#!/bin/sh
# Makes the deb and the rpm in target/packages, for the processor of this computer.
# Run it on Ubuntu 24.04: a newer system would need a newer glibc from everyone.
set -eu
cd "$(dirname "$0")/.."
version=$(cargo pkgid -p readtree | sed 's/.*[#@]//')
summary="Read the code of a project without changing it"
root=$PWD
out=$root/target/packages
files=$out/files
rm -rf "$files"
mkdir -p "$files/DEBIAN" "$out/debian"

cargo build --release --locked -p readtree
install -Dm755 -t "$files/usr/bin" target/release/readtree target/release/readtree-app
install -Dm644 packaging/readtree.desktop -t "$files/usr/share/applications"
install -Dm644 assets/icon.svg "$files/usr/share/icons/hicolor/scalable/apps/readtree.svg"
install -Dm644 LICENSE "$files/usr/share/doc/readtree/copyright"
python3 packaging/notices.py "$(rustc -vV | sed -n 's/host: //p')" > "$out/THIRD-PARTY.txt"
install -Dm644 "$out/THIRD-PARTY.txt" -t "$files/usr/share/doc/readtree"

# Vulkan is loaded by name when the app starts, so neither tool finds it in the executable. The
# fonts are the ones the app falls back to: with none of them installed, it does not start.
printf 'Source: readtree\n\nPackage: readtree\nArchitecture: any\n' > "$out/debian/control"
libraries=$(cd "$out" && dpkg-shlibdeps -O files/usr/bin/readtree-app files/usr/bin/readtree | sed 's/shlibs:Depends=//')
cat > "$files/DEBIAN/control" <<CONTROL
Package: readtree
Version: $version
Architecture: $(dpkg --print-architecture)
Maintainer: Allisson Azevedo <allisson@gmail.com>
Section: devel
Priority: optional
Homepage: https://github.com/allisson/readtree
Depends: $libraries, libvulkan1, fonts-dejavu-core
Recommends: mesa-vulkan-drivers
Description: $summary
 A desktop app that shows the files, the documents and the Git changes of a
 project, and changes a file only when you allow it and save it.
CONTROL
dpkg-deb --build --root-owner-group "$files" "$out"

rm -rf "$files/DEBIAN"
cat > "$out/readtree.spec" <<SPEC
Name: readtree
Version: $version
Release: 1
Summary: $summary
License: MIT
URL: https://github.com/allisson/readtree
Requires: libvulkan.so.1()(64bit), font(dejavusans), font(dejavusansmono)
Recommends: mesa-vulkan-drivers
%description
A desktop app that shows the files, the documents and the Git changes of a
project, and changes a file only when you allow it and save it.
%install
cp -a $files/. %{buildroot}
%files
/usr/bin/readtree
/usr/bin/readtree-app
/usr/share/applications/readtree.desktop
/usr/share/icons/hicolor/scalable/apps/readtree.svg
/usr/share/doc/readtree
SPEC
# Without the first two, it would look for debug symbols and change the executables.
rpmbuild -bb --define 'debug_package %{nil}' --define '__strip /bin/true' \
    --define "_topdir $out/rpm" --define "_rpmdir $out" \
    --define '_rpmfilename %{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}.rpm' "$out/readtree.spec"
