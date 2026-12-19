#!/usr/bin/env bash
# Put the Developer ID certificate in a keychain of its own, for a GitHub runner's
# release build (.github/workflows/release.yml). On your own Mac the certificate is in
# your keychain already: this isn't needed there.
#
#   scripts/ci-macos-keychain.sh <keychain>   # a path to create
#
# Reads MACOS_CERT_P12 (the exported .p12, as base64) and MACOS_CERT_PASSWORD. Prints
# MACOS_SIGN_IDENTITY=<the certificate's hash> for build-macos.sh, or nothing when there
# is no certificate (a fork): the app is then signed ad hoc.
set -euo pipefail

KEYCHAIN="${1:?usage: ci-macos-keychain.sh <keychain>}"
if [ -z "${MACOS_CERT_P12:-}" ]; then
    echo "no MACOS_CERT_P12: the app will be signed ad hoc" >&2
    exit 0
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
printf '%s' "$MACOS_CERT_P12" | base64 --decode > "$WORK/cert.p12"

# Apple's certificate between its root and ours, checked against the one expected.
G2_SHA256=f16cd3c54c7f83cea4bf1a3e6a0819c8aaa8e4a1528fd144715f350643d2df3a
curl -fsSL --retry 3 -o "$WORK/g2.cer" https://www.apple.com/certificateauthority/DeveloperIDG2CA.cer
echo "$G2_SHA256  $WORK/g2.cer" | shasum -a 256 --check --status || {
    echo "Apple's Developer ID G2 certificate isn't the one expected" >&2
    exit 1
}

PASSWORD="$(openssl rand -hex 24)"
security create-keychain -p "$PASSWORD" "$KEYCHAIN"
# (Unlocked for the whole build, which takes longer than a keychain stays so.)
security set-keychain-settings "$KEYCHAIN"
security unlock-keychain -p "$PASSWORD" "$KEYCHAIN"
security import "$WORK/g2.cer" -k "$KEYCHAIN" >&2
security import "$WORK/cert.p12" -f pkcs12 -k "$KEYCHAIN" -P "${MACOS_CERT_PASSWORD:-}" -T /usr/bin/codesign >&2
# Let codesign use the key without asking.
security set-key-partition-list -S apple-tool:,apple: -s -k "$PASSWORD" "$KEYCHAIN" > /dev/null
# codesign looks in the keychains searched.
security list-keychains -d user -s "$KEYCHAIN" "$HOME/Library/Keychains/login.keychain-db"

IDENTITY="$(security find-identity -v -p codesigning "$KEYCHAIN" | awk '/"Developer ID Application: / { print $2; exit }')"
if [ -z "$IDENTITY" ]; then
    echo "MACOS_CERT_P12 holds no valid Developer ID Application certificate with its key" >&2
    exit 1
fi
echo "MACOS_SIGN_IDENTITY=$IDENTITY"
