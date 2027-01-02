#!/usr/bin/env bash
# The files the AppImage and the Flatpak carry, from a release build.
# Usage, from the repository root: bash scripts/package/linux-payload.sh <folder>
set -euo pipefail
out=$1
rm -rf "$out"
mkdir -p "$out"
cp target/release/phoecord target/release/phoecord-installer target/release/libphoecord_loader.so "$out/"
# Without libpcl.so the window has no Android page, like the other packages of a local build.
if [ -f target/android/libpcl.so ]; then cp target/android/libpcl.so "$out/"; fi
cp LICENSE NOTICE docs/TERMS.md docs/TERMS.ru.md "$out/"
cp -R LICENSES "$out/"
cp packaging/linux/unpack.sh "$out/"
chmod 755 "$out/unpack.sh"
