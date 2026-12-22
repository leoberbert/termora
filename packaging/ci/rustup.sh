#!/bin/sh
# Installs the stable Rust toolchain (Cargo.toml rust-version is newer than the
# toolchains shipped by Debian, Ubuntu and Fedora).
set -eu
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
