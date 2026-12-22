#!/bin/sh
# Builds the .deb from a dist tarball inside a Debian/Ubuntu container.
# Usage: build-deb.sh dist/termora-VERSION-vendored.tar.gz OUTDIR
set -eu
tarball=$(realpath "$1"); out=$(realpath -m "$2"); mkdir -p "$out"
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends ca-certificates curl build-essential debhelper just pkg-config libxkbcommon-dev git >/dev/null
"$(dirname "$0")/rustup.sh"
. "$HOME/.cargo/env"
work=$(mktemp -d); tar xzf "$tarball" -C "$work"; cd "$work"/termora-*
# Vendored source: skip re-vendoring in clean; -d because rust comes from rustup.
VENDOR=0 dpkg-buildpackage -b -us -uc -d
cp ../*.deb "$out"/
