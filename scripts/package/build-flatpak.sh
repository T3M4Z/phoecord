#!/usr/bin/env bash
# target/packages/PhoeCord_<version>_<arch>.flatpak from a release build, for this processor.
# Needs flatpak and flatpak-builder; the runtime is taken from Flathub (installed for this user).
# Usage, from the repository root: bash scripts/package/build-flatpak.sh
set -euo pipefail
arch=$(uname -m)
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n1)
work=target/flatpak
rm -rf "$work"
mkdir -p "$work" target/packages
cp -R packaging/flatpak "$work/src"
cp crates/phoecord-installer-gui/assets/icon/icon-256.png "$work/src/icon.png"
bash scripts/package/linux-payload.sh "$work/src/payload"

flathub=https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak remote-add --user --if-not-exists flathub "$flathub"
flatpak-builder --user --install-deps-from=flathub --force-clean --state-dir="$work/state" \
  --repo="$work/repo" "$work/build" "$work/src/dev.phoecord.PhoeCord.yml"
# --runtime-repo: installing the bundle can fetch the runtime it needs.
flatpak build-bundle --runtime-repo="$flathub" "$work/repo" \
  "target/packages/PhoeCord_${version}_$arch.flatpak" dev.phoecord.PhoeCord
