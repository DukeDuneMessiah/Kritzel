#!/usr/bin/env bash
# One-time setup of the release signing key for the Android APK (run by a maintainer, on their own machine).
#
# Android installs an update over an installed app only when both are signed with the same key. Without a fixed key
# every GitHub release was signed with a new temporary key, so testers had to uninstall (and lose their data) for
# every release. This script creates one long-lived key and stores it in the repository's Actions secrets, where
# `.github/workflows/windows-release.yml` picks it up.
#
# - Needs `openssl` and `gh` (signed in with rights to the repository's secrets). No Java needed: the key is a
#   PKCS12 keystore, which `apksigner` reads directly.
# - The passwords are typed by you and never shown or written anywhere but into the secrets.
# - The keystore stays outside the repository (default `~/.config/kritzel-signing/`). Keep a backup in a safe
#   place: losing it means every user has to reinstall once more.
# - Refuses to run when a signing key is already stored: a second key would break updates again.
set -euo pipefail

DIR="${KRITZEL_SIGNING_DIR:-$HOME/.config/kritzel-signing}"
KS="$DIR/kritzel-release.p12"
ALIAS="kritzel"

for tool in openssl gh base64; do
  command -v "$tool" >/dev/null || { echo "Missing: $tool" >&2; exit 1; }
done
if gh secret list | grep -q '^ANDROID_KEYSTORE_BASE64'; then
  echo "A signing key is already stored in the repository secrets. Nothing changed." >&2
  echo "Replacing it would make every installed APK impossible to update." >&2
  exit 1
fi
if [ -e "$KS" ]; then
  echo "$KS already exists. Using it (not creating a new key)."
else
  mkdir -p "$DIR"
  chmod 700 "$DIR"
  read -r -s -p "New keystore password (at least 8 characters): " PASS; echo
  read -r -s -p "Repeat the password: " AGAIN; echo
  [ "$PASS" = "$AGAIN" ] || { echo "The passwords differ." >&2; exit 1; }
  [ "${#PASS}" -ge 8 ] || { echo "The password is too short." >&2; exit 1; }
  TMP="$(mktemp -d)"
  trap 'rm -rf "$TMP"' EXIT
  (umask 077
   openssl req -x509 -newkey rsa:4096 -sha256 -days 36500 -nodes \
     -subj "/CN=Kritzel/O=Kritzel" -keyout "$TMP/key.pem" -out "$TMP/cert.pem" 2>/dev/null
   PASS="$PASS" openssl pkcs12 -export -inkey "$TMP/key.pem" -in "$TMP/cert.pem" -name "$ALIAS" \
     -out "$KS" -passout env:PASS)
  unset AGAIN
  echo "Keystore written to $KS. Back it up now (password manager, encrypted drive)."
fi
if [ -z "${PASS:-}" ]; then
  read -r -s -p "Password of $KS: " PASS; echo
fi
PASS="$PASS" openssl pkcs12 -in "$KS" -passin env:PASS -noout 2>/dev/null \
  || { echo "Wrong password for $KS." >&2; exit 1; }

base64 -w0 "$KS" | gh secret set ANDROID_KEYSTORE_BASE64
printf '%s' "$ALIAS" | gh secret set ANDROID_KEY_ALIAS
printf '%s' "$PASS" | gh secret set ANDROID_KEYSTORE_PASS
# In a PKCS12 keystore the key has the keystore's password.
printf '%s' "$PASS" | gh secret set ANDROID_KEY_PASS
unset PASS
echo "Done. The next release APK is signed with this key; from then on updates install over the old version."
echo "Testers have to uninstall the current APK one last time (export settings and notebooks first)."
