#!/usr/bin/env bash
# Builds the APK "Kritzel Neu" (ch.kritzel.rust) without Gradle: cargo-ndk + aapt2 + apksigner.
# Requirements: NDK 27.2.12479018, build tools 35, platform 35 (and 37.0/36 if available), cargo-ndk, JDK.
set -euo pipefail
cd "$(dirname "$0")/.."
SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-${LOCALAPPDATA:-}/Android/Sdk}}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$SDK/ndk/27.2.12479018}"
BT="$SDK/build-tools/35.0.0"
JAVA_BIN="${JAVA_HOME:+$JAVA_HOME/bin}"
if [ -z "$JAVA_BIN" ]; then
  if command -v javac >/dev/null 2>&1; then
    JAVA_BIN="$(dirname "$(command -v javac)")"
  else
    JAVA_BIN="/c/Program Files/Android/Android Studio/jbr/bin"
  fi
fi
OUT=target/android-apk; mkdir -p "$OUT"
# Published APKs share the GitHub release's version, ordered by major, minor and patch.
VERSION_ARGS=()
if [ -n "${KRITZEL_VERSION:-}" ]; then
  if [[ ! "$KRITZEL_VERSION" =~ ^v?([0-9]{1,4})\.([0-9]{1,3})\.([0-9]{1,3})$ ]]; then
    echo "Invalid Android release version: $KRITZEL_VERSION" >&2
    exit 1
  fi
  major=$((10#${BASH_REMATCH[1]}))
  minor=$((10#${BASH_REMATCH[2]}))
  patch=$((10#${BASH_REMATCH[3]}))
  version_code=$((major * 1000000 + minor * 1000 + patch + 2))
  if [ "$version_code" -gt 2100000000 ]; then
    echo "Android version code exceeds the Android app store limit." >&2
    exit 1
  fi
  VERSION_ARGS=(--replace-version --version-code "$version_code" --version-name "$major.$minor.$patch")
fi
# FAST=1: build with the android-dev profile (without LTO, much faster, for tests on the device).
if [ "${FAST:-0}" = "1" ]; then PROFILE_ARGS="--profile android-dev"; else PROFILE_ARGS="--release"; fi
cargo ndk -t arm64-v8a -o "$OUT/jni" build $PROFILE_ARGS -p kritzel-android
# App icon (Kritzel pen, same vector icon as the legacy Android app) from kritzel-android/res.
rm -rf "$OUT/res.zip"; "$BT/aapt2" compile --dir kritzel-android/res -o "$OUT/res.zip"
# Resources and manifest are linked against platform 37 when installed: older ones reject configChanges="assetsPaths"
# (new system colors, e.g. after changing the wallpaper, would otherwise recreate the activity). Fall back cleanly to
# android-36 or android-35 in CI when platform 37 is not yet installed.
MANIFEST="kritzel-android/AndroidManifest.xml"
if [ -f "$SDK/platforms/android-37.0/android.jar" ]; then
  LINK_JAR="$SDK/platforms/android-37.0/android.jar"
elif [ -f "$SDK/platforms/android-37/android.jar" ]; then
  LINK_JAR="$SDK/platforms/android-37/android.jar"
elif [ -f "$SDK/platforms/android-36/android.jar" ]; then
  LINK_JAR="$SDK/platforms/android-36/android.jar"
  sed 's/|assetsPaths//g' "$MANIFEST" > "$OUT/AndroidManifest.xml"
  MANIFEST="$OUT/AndroidManifest.xml"
else
  LINK_JAR="$SDK/platforms/android-35/android.jar"
  sed 's/|assetsPaths//g' "$MANIFEST" > "$OUT/AndroidManifest.xml"
  MANIFEST="$OUT/AndroidManifest.xml"
fi
# KRITZEL_APP_ID=ch.kritzel.rust.test: install next to the real app (other applicationId, own data, label "Kritzel Test").
# The Java classes keep their package; only the manifest's `package` attribute (the application id) changes.
if [ -n "${KRITZEL_APP_ID:-}" ]; then
  sed -e "s/package=\"ch.kritzel.rust\"/package=\"$KRITZEL_APP_ID\"/" \
      -e 's/android:label="Kritzel Neu"/android:label="Kritzel Test"/' "$MANIFEST" > "$OUT/AndroidManifest.appid.xml"
  MANIFEST="$OUT/AndroidManifest.appid.xml"
fi
"$BT/aapt2" link -o "$OUT/base.apk" "$OUT/res.zip" -I "$LINK_JAR" \
  --manifest "$MANIFEST" --min-sdk-version 26 --target-sdk-version 35 "${VERSION_ARGS[@]}"
# Java helper (system file picker, kritzel-android/java): javac -> d8 -> classes.dex in the APK.
rm -rf "$OUT/classes" "$OUT/dex"; mkdir -p "$OUT/classes" "$OUT/dex"
"$JAVA_BIN/javac" --release 11 -cp "$SDK/platforms/android-35/android.jar" -d "$OUT/classes" \
  $(find kritzel-android/java -name '*.java')
"$JAVA_BIN/java" -cp "$BT/lib/d8.jar" com.android.tools.r8.D8 --min-api 26 \
  --lib "$SDK/platforms/android-35/android.jar" --output "$OUT/dex" \
  $(find "$OUT/classes" -name '*.class')
(cd "$OUT" && cp -r jni/arm64-v8a . 2>/dev/null; mkdir -p lib && rm -rf lib/arm64-v8a && mv arm64-v8a lib/ && \
  "$JAVA_BIN/jar" uf base.apk lib/arm64-v8a/libkritzel_android.so && \
  (cd dex && "$JAVA_BIN/jar" uf ../base.apk classes.dex))
"$BT/zipalign" -f -p 4 "$OUT/base.apk" "$OUT/aligned.apk"
KS="${ANDROID_KEYSTORE:-$HOME/.android/debug.keystore}"
KS_PASS="${ANDROID_KEYSTORE_PASS:-android}"
KEY_PASS="${ANDROID_KEY_PASS:-android}"
KEY_ALIAS="${ANDROID_KEY_ALIAS:-androiddebugkey}"
mkdir -p "$(dirname "$KS")"
[ -f "$KS" ] || "$JAVA_BIN/keytool" -genkeypair -keystore "$KS" -storepass "$KS_PASS" -keypass "$KEY_PASS" \
  -alias "$KEY_ALIAS" -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
OUT_APK="${OUT_APK:-$OUT/kritzel-neu-debug.apk}"
"$JAVA_BIN/java" -jar "$BT/lib/apksigner.jar" sign --ks "$KS" --ks-key-alias "$KEY_ALIAS" \
  --ks-pass "pass:$KS_PASS" --key-pass "pass:$KEY_PASS" \
  --out "$OUT_APK" "$OUT/aligned.apk" </dev/null
echo "APK: $OUT_APK"
