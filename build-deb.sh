#!/usr/bin/env bash
# Build the buri .deb package: release binaries plus the desktop
# entry, polkit policy and distribution configuration. cargo-deb
# stages everything declared in the [package.metadata.deb] assets
# table of Cargo.toml and resolves the shared-library dependencies
# itself ($auto -> dpkg-shlibdeps).
#
# Output: target/debian/buri_<version>-<rev>_amd64.deb
set -euo pipefail
cd "$(dirname "$0")"

cargo build --release

# --no-build: the release binaries above are fresh; cargo-deb would
# rebuild them otherwise.
cargo deb --no-build
