#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
test "$(dpkg --print-architecture)" = amd64
cargo build --release --locked
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 | tr '-' '~')
dest=$(mktemp -d)
trap 'rm -rf "$dest"' EXIT
install -Dm755 target/release/tapfold "$dest/usr/bin/tapfold"
install -Dm644 packaging/tapfold.desktop "$dest/usr/share/applications/tapfold.desktop"
install -Dm644 packaging/tapfold.svg "$dest/usr/share/icons/hicolor/scalable/apps/tapfold.svg"
for f in LICENSE GPL-3 manifest.json; do
    install -Dm644 "vendor/kanata/$f" "$dest/usr/share/doc/tapfold/kanata/$f"
done
install -Dm644 LICENSE "$dest/usr/share/doc/tapfold/copyright"
install -Dm644 README.md "$dest/usr/share/doc/tapfold/README.md"
install -Dm644 THIRD-PARTY-NOTICES.txt "$dest/usr/share/doc/tapfold/THIRD-PARTY-NOTICES.txt"
for file in docs/*.md docs/*.png assets/*.png; do
    install -Dm644 "$file" "$dest/usr/share/doc/tapfold/$file"
done
libc=$(objdump -T target/release/tapfold vendor/kanata/linux-x86_64/kanata | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1 | cut -d_ -f2)
mkdir -p "$dest/DEBIAN"
cat > "$dest/DEBIAN/control" <<META
Package: tapfold
Version: $version
Section: utils
Priority: optional
Architecture: amd64
Maintainer: Tapfold
Depends: libc6 (>= $libc), libgcc-s1, libdbus-1-3, libgdk-pixbuf-2.0-0, libxkbcommon0, libwayland-client0 | libx11-6, acl, pkexec
Recommends: librsvg2-common, gnome-keyring, fonts-noto-cjk, libglib2.0-bin, gjs
Description: Tapfold keyboard layers for Linux
 Native keyboard mapping editor with bundled Kanata and optional Gist sync.
META
dpkg-deb --root-owner-group --build "$dest" "target/tapfold_${version}_amd64.deb"
