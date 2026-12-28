#!/usr/bin/env bash
# Proves scripts/sign-rpm.sh on a real .rpm with keys made here and thrown away, then installs the
# signed file in Fedora with the commands the guide gives. Run by package.yml on a Linux runner
# (needs gpg, rpm, rpmsign, python3 and docker).
# Usage: bash scripts/test-sign-rpm.sh <file.rpm>
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
source_rpm=$(realpath "${1:?usage: test-sign-rpm.sh <file.rpm>}")
work=$(mktemp -d)
server=
cleanup() {
  [ -z "$server" ] || kill "$server" 2>/dev/null || true
  for home in "$work"/keys-*; do GNUPGHOME="$home" gpgconf --kill all >/dev/null 2>&1 || true; done
  rm -rf "$work"
}
trap cleanup EXIT
mkdir "$work/tmp" "$work/serve"

pass="throwaway passphrase $RANDOM$RANDOM"
# make_key <name>: $work/<name>.sec and $work/<name>.asc
make_key() {
  local home="$work/keys-$1"
  mkdir -m 700 "$home"
  GNUPGHOME="$home" gpg --batch --quiet --pinentry-mode loopback --passphrase "$pass" \
    --quick-gen-key "PhoeCord test $1" rsa4096 sign 1d
  GNUPGHOME="$home" gpg --batch --quiet --pinentry-mode loopback --passphrase "$pass" \
    --armor --export-secret-keys > "$work/$1.sec"
  GNUPGHOME="$home" gpg --batch --quiet --armor --export > "$work/$1.asc"
}
make_key ours
make_key other
cp "$work/ours.asc" "$work/serve/phoecord-rpm.asc"

rpm_file="$work/test.rpm"
# sign <ref type> <private key file or ""> <passphrase> <public key file>; output in $work/log.
sign() {
  local key=""
  [ -z "$2" ] || key=$(cat "$2")
  cp "$source_rpm" "$rpm_file"
  GITHUB_REF_TYPE="$1" RPM_SIGNING_KEY="$key" RPM_SIGNING_PASSPHRASE="$3" RPM_PUBLIC_KEY="$4" \
    TMPDIR="$work/tmp" bash "$here/sign-rpm.sh" "$rpm_file" > "$work/log" 2>&1
}
# expect <pass|fail> <text in the output> <case> <sign's arguments...>
expect() {
  local want=$1 text=$2 name=$3 got=pass
  shift 3
  sign "$@" || got=fail
  sed 's/^/    /' "$work/log"
  [ "$got" = "$want" ] || { echo "FAILED: $name: expected $want, got $got"; exit 1; }
  grep -qF -- "$text" "$work/log" || { echo "FAILED: $name: no '$text' in the output"; exit 1; }
  if grep -qF -e "$pass" -e "PRIVATE KEY" "$work/log"; then echo "FAILED: $name: a secret is in the output"; exit 1; fi
  [ -z "$(ls -A "$work/tmp")" ] || { echo "FAILED: $name: a temporary folder stayed"; exit 1; }
  echo "ok: $name"
}

expect pass "is not signed" "no key on a branch leaves the file unsigned" branch "" "" "$work/ours.asc"
cmp "$source_rpm" "$rpm_file"
expect fail "RPM_SIGNING_KEY is missing" "no key on a tag" tag "" "" "$work/ours.asc"
expect fail "is missing: commit it" "no public key file" tag "$work/ours.sec" "$pass" "$work/nothing.asc"
expect fail "rpmsign failed" "wrong passphrase" tag "$work/ours.sec" "wrong" "$work/ours.asc"
expect fail "is not signed by the key" "signed with another key than the committed one" tag "$work/other.sec" "$pass" "$work/ours.asc"
expect pass "checked against" "signed and checked" tag "$work/ours.sec" "$pass" "$work/ours.asc"

# The check itself refuses the file as it was built.
rpmkeys --dbpath "$work/db" --import "$work/ours.asc"
if rpmkeys --dbpath "$work/db" --define "_pkgverify_level all" -K "$source_rpm"; then
  echo "FAILED: the unsigned file passed the check"; exit 1
fi
echo "ok: the unsigned file does not pass the check"

# Fedora with rpm 6, told to refuse what has no signature it can check (Fedora 45's default; 43
# itself checks only digests).
mkdir "$work/packages"
cp "$rpm_file" "$work/packages/signed.rpm"
cp "$source_rpm" "$work/packages/unsigned.rpm"
chmod 755 "$work" "$work/packages"
chmod 644 "$work/packages"/*.rpm
port=8731
python3 -I -m http.server "$port" --bind 127.0.0.1 --directory "$work/serve" >/dev/null 2>&1 &
server=$!
curl -fsS --retry 10 --retry-connrefused --retry-delay 1 -o /dev/null "http://127.0.0.1:$port/phoecord-rpm.asc"
docker run --rm --network host -e URL="http://127.0.0.1:$port/phoecord-rpm.asc" \
  -v "$work/packages:/p:ro" fedora:43 bash -euc '
    rpm --version
    echo "this image checks by default: $(rpm --eval "%{?_pkgverify_level}")"
    echo "%_pkgverify_level all" > /etc/rpm/macros.verify
    refused() { if "$@"; then echo "FAILED: installed, expected a refusal: $*"; exit 1; fi; }
    # What the package needs, installed first, so that a refusal below is about the signature.
    rpm -qpR /p/signed.rpm | grep -v "^rpmlib(" | sed "s/ .*//" | xargs -d "\n" dnf install -y >/dev/null
    refused rpm -U /p/unsigned.rpm
    refused rpm -U /p/signed.rpm
    echo "ok: without the key rpm refuses both"
    # dnf has its own rules for a file given by path: said here, not required either way.
    if dnf install -y /p/unsigned.rpm; then
      echo "note: dnf installs the unsigned file anyway"; rpm -e phoecord
    else
      echo "note: dnf refuses the unsigned file"
    fi
    rpm --import "$URL"
    refused rpm -U /p/unsigned.rpm
    dnf install -y /p/signed.rpm
    phoecord --version
    echo "ok: rpm --import of the URL, then dnf install of the signed file"
    rpm -e phoecord
    rpm -U /p/signed.rpm
    rpm -e phoecord
    rpm -U --nosignature /p/unsigned.rpm
    phoecord --version
    echo "ok: rpm -U --nosignature installs a file without a signature"
  '
