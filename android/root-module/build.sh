#!/usr/bin/env bash
# The two files of PhoeCord for rooted phones, from libraries already built:
#   build.sh <libpcl.so> <libphoecord_zygisk.so> <version> <out folder>
# writes phoecord-zygisk-<version>.zip (Magisk, KernelSU, APatch) and, when the Android SDK is
# there (ANDROID_HOME), phoecord-lsposed-<version>.apk. The APK is signed with a key made for this
# build and thrown away: a newer one installs after the old one is removed.
set -euo pipefail

if [[ $# != 4 ]]; then
   echo "usage: build.sh <libpcl.so> <libphoecord_zygisk.so> <version> <out folder>" >&2
   exit 2
fi
pcl=$(realpath "$1")
zygisk=$(realpath "$2")
version=$3
mkdir -p "$4"
out=$(realpath "$4")
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# 1.6.25 is 10625: it only has to grow.
IFS=. read -r major minor patch <<<"${version%%-*}"
code=$((10#$major * 10000 + 10#$minor * 100 + 10#$patch))

magisk="$work/magisk"
mkdir -p "$magisk/zygisk" "$magisk/lib"
sed -e "s/@VERSION@/v$version/" -e "s/@CODE@/$code/" "$here/magisk/module.prop" >"$magisk/module.prop"
cp "$here/magisk/customize.sh" "$magisk/customize.sh"
cp "$zygisk" "$magisk/zygisk/arm64-v8a.so"
cp "$pcl" "$magisk/lib/libpcl.so"
rm -f "$out/phoecord-zygisk-$version.zip"
(cd "$magisk" && zip -qr -X "$out/phoecord-zygisk-$version.zip" .)
echo "$out/phoecord-zygisk-$version.zip"

sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
if [[ -z "$sdk" ]]; then
   echo "no Android SDK: the LSPosed module is not built" >&2
   exit 0
fi
tools=$(find "$sdk/build-tools" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -n1)
jar=$(find "$sdk/platforms" -mindepth 2 -maxdepth 2 -name android.jar | sort -V | tail -n1)
src="$here/lsposed"
apk="$work/apk"
mkdir -p "$apk/classes" "$apk/dex" "$apk/files/lib/arm64-v8a" "$apk/files/assets"
"$tools/aapt2" compile --dir "$src/res" -o "$apk/res.zip"
"$tools/aapt2" link -I "$jar" --manifest "$src/AndroidManifest.xml" --min-sdk-version 28 \
   --target-sdk-version 34 --version-code "$code" --version-name "$version" \
   -o "$apk/unsigned.apk" "$apk/res.zip"
javac -nowarn --release 8 -classpath "$jar" -d "$apk/classes" \
   $(find "$src/java" "$src/stubs" -name '*.java')
# Only our own class goes in: the stubs are there to compile against.
"$tools/d8" --min-api 28 --classpath "$apk/classes" --lib "$jar" --output "$apk/dex" \
   "$apk"/classes/dev/phoecord/lsposed/*.class
cp "$apk/dex/classes.dex" "$apk/files/classes.dex"
cp "$pcl" "$apk/files/lib/arm64-v8a/libpcl.so"
cp "$src/assets/xposed_init" "$apk/files/assets/xposed_init"
(cd "$apk/files" && zip -qr -X "$apk/unsigned.apk" classes.dex assets && zip -q -X -0 "$apk/unsigned.apk" lib/arm64-v8a/libpcl.so)
"$tools/zipalign" -f -P 16 4 "$apk/unsigned.apk" "$apk/aligned.apk"
pass=$(head -c 24 /dev/urandom | base64 | tr -d '/+=')
keytool -genkeypair -keystore "$apk/key.p12" -storetype PKCS12 -storepass "$pass" -alias phoecord \
   -keyalg RSA -keysize 3072 -validity 10000 -dname "CN=PhoeCord LSPosed module" >/dev/null 2>&1
"$tools/apksigner" sign --ks "$apk/key.p12" --ks-pass "pass:$pass" \
   --out "$out/phoecord-lsposed-$version.apk" "$apk/aligned.apk"
"$tools/apksigner" verify "$out/phoecord-lsposed-$version.apk"
rm -f "$out/phoecord-lsposed-$version.apk.idsig"
echo "$out/phoecord-lsposed-$version.apk"
