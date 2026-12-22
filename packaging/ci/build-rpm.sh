#!/bin/sh
# Builds the .rpm from a dist tarball inside a Fedora container.
# Usage: build-rpm.sh dist/termora-VERSION-vendored.tar.gz OUTDIR
set -eu
tarball=$(realpath "$1"); out=$(realpath -m "$2"); mkdir -p "$out"
here=$(cd "$(dirname "$0")" && pwd)
dnf install -y -q rpm-build gcc just libxkbcommon-devel desktop-file-utils libappstream-glib curl tar gzip >/dev/null
"$here/rustup.sh"
. "$HOME/.cargo/env"
top=$(mktemp -d); mkdir -p "$top/SOURCES"
# The spec expects the vendored tarball and vendor.tar inside it.
cp "$tarball" "$top/SOURCES/"
rpmbuild -bb --nodeps --define "_topdir $top" "$here/../fedora/termora.spec"
cp "$top"/RPMS/*/*.rpm "$out"/
