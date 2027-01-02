#!/usr/bin/env bash
# target/packages/PhoeCord_<version>_<arch>.AppImage from a release build, for this processor.
# Needs curl; appimagetool and the AppImage runtime are fetched by pinned hash.
# Usage, from the repository root: bash scripts/package/build-appimage.sh
set -euo pipefail
arch=$(uname -m)
case "$arch" in
  x86_64)
    tool_sha=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
    runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
    ;;
  aarch64)
    tool_sha=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
    runtime_sha=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444
    ;;
  *) echo "no AppImage for $arch" >&2; exit 1 ;;
esac
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n1)
work=target/appimage
rm -rf "$work"
mkdir -p "$work" target/packages

fetch() {
  curl -fsSL --retry 3 -o "$2" "$1"
  echo "$3  $2" | sha256sum -c --quiet
}
fetch "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage" "$work/appimagetool" "$tool_sha"
fetch "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch" "$work/runtime" "$runtime_sha"
chmod +x "$work/appimagetool"

app=$work/PhoeCord.AppDir
bash scripts/package/linux-payload.sh "$app/usr/lib/phoecord"
install -m755 packaging/appimage/AppRun "$app/AppRun"
# The window's menu entry and icon, where appimagetool and AppImage tools look for them.
sed 's/^Exec=.*/Exec=AppRun/' crates/phoecord-installer-gui/assets/linux/phoecord-installer.desktop > "$app/phoecord-installer.desktop"
cp crates/phoecord-installer-gui/assets/icon/icon-256.png "$app/phoecord-installer.png"

# No FUSE is assumed on the machine that builds.
ARCH=$arch APPIMAGE_EXTRACT_AND_RUN=1 "$work/appimagetool" --no-appstream --runtime-file "$work/runtime" \
  "$app" "target/packages/PhoeCord_${version}_$arch.AppImage"
