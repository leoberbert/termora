#!/bin/sh
# Builds the Arch package from a dist tarball inside an archlinux container.
# Usage: build-arch.sh dist/termora-VERSION-vendored.tar.gz OUTDIR
set -eu
tarball=$(realpath "$1"); out=$(realpath -m "$2"); mkdir -p "$out"
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d); cp "$here/../arch/PKGBUILD" "$work/"
# makepkg runs unprivileged and cannot install dependencies itself.
deps=$(cd "$work" && . ./PKGBUILD && echo "${depends[*]} ${makedepends[*]}")
pacman -Syu --noconfirm --needed base-devel $deps >/dev/null
useradd -m builder 2>/dev/null || true
version=$(sed -n 's/^_release=//p' "$work/PKGBUILD")
# Same layout as the GitHub tag archive: termora-VERSION/.
cp "$tarball" "$work/termora-$version.tar.gz"
chown -R builder "$work"
su builder -c "cd '$work' && makepkg --noconfirm --skipchecksums"
cp "$work"/*.pkg.tar.zst "$out"/
