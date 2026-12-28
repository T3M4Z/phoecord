#!/usr/bin/env bash
# Sign the release's .rpm with PhoeCord's OpenPGP key and check the signature against the committed
# public key alone (rpm 6 refuses a package without a signature).
# Usage: bash scripts/sign-rpm.sh <file.rpm>
#   RPM_SIGNING_KEY         the armored private key. Empty: the package stays unsigned with a notice,
#                           except on a tag, where that is an error.
#   RPM_SIGNING_PASSPHRASE  its passphrase
#   RPM_PUBLIC_KEY          the public key file, default packaging/phoecord-rpm.asc
# Never `set -x` here: it would print the key.
set -euo pipefail

rpm_file=${1:?usage: sign-rpm.sh <file.rpm>}
pub=${RPM_PUBLIC_KEY:-$(dirname "$0")/../packaging/phoecord-rpm.asc}
key=${RPM_SIGNING_KEY:-}
passphrase=${RPM_SIGNING_PASSPHRASE:-}
# Nothing started from here gets them from the environment.
unset RPM_SIGNING_KEY RPM_SIGNING_PASSPHRASE

fail() { echo "::error::$*"; exit 1; }

[ -f "$rpm_file" ] || fail "no such file: $rpm_file"
if [ -z "$key" ]; then
  if [ "${GITHUB_REF_TYPE:-}" = tag ]; then
    fail "the secret RPM_SIGNING_KEY is missing or empty: a release .rpm must be signed (docs/RUNBOOK.md)"
  fi
  echo "::notice::no RPM_SIGNING_KEY in this run: $(basename "$rpm_file") is not signed"
  exit 0
fi
[ -s "$pub" ] || fail "the public key $pub is missing: commit it (docs/RUNBOOK.md), the .rpm is not signed without it"

work=$(mktemp -d)
cleanup() {
  GNUPGHOME="$work/gnupg" gpgconf --kill all >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT
export GNUPGHOME="$work/gnupg"
(
  umask 077
  mkdir "$GNUPGHOME" "$work/db"
  printf '%s\n' "$passphrase" > "$GNUPGHOME/passphrase"
  # In gpg.conf, so that it holds for the gpg rpmsign starts, whatever rpm's own macros pass.
  printf 'batch\npinentry-mode loopback\npassphrase-file %s\n' "$GNUPGHOME/passphrase" > "$GNUPGHOME/gpg.conf"
)
printf '%s\n' "$key" | gpg --quiet --import || fail "RPM_SIGNING_KEY is not an armored private key"
fingerprint=$(gpg --list-secret-keys --with-colons | awk -F: '$1 == "fpr" { print $10; exit }')
[ -n "$fingerprint" ] || fail "RPM_SIGNING_KEY holds no private key"

rpmsign --define "_gpg_name $fingerprint" --define "_gpg_digest_algo sha256" --addsign "$rpm_file" </dev/null \
  || fail "rpmsign failed: is RPM_SIGNING_PASSPHRASE the key's passphrase?"

# A keyring of its own with the committed key and nothing else: a package without a signature, or
# with another key's, does not pass.
rpmkeys --dbpath "$work/db" --import "$pub" || fail "rpm cannot import $pub"
rpmkeys --dbpath "$work/db" --define "_pkgverify_level all" -Kv "$rpm_file" \
  || fail "$(basename "$rpm_file") is not signed by the key in $pub"
echo "signed with $fingerprint and checked against $(basename "$pub")"
