#!/usr/bin/env bash
# Builds the debug APK "Kritzel Neu" (ch.kritzel.rust) without Gradle: cargo-ndk + aapt2 + apksigner.
# Requirements: NDK 27.2.12479018, build tools 35, platforms 35 and 37.0, cargo-ndk, JDK (Android Studio jbr).
set -euo pipefail
cd "$(dirname "$0")/.."
SDK="${ANDROID_HOME:-$LOCALAPPDATA/Android/Sdk}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$SDK/ndk/27.2.12479018}"
BT="$SDK/build-tools/35.0.0"
JAVA_BIN="${JAVA_HOME:+$JAVA_HOME/bin}"; JAVA_BIN="${JAVA_BIN:-/c/Program Files/Android/Android Studio/jbr/bin}"
OUT=target/android-apk; mkdir -p "$OUT"
# FAST=1: build with the android-dev profile (without LTO, much faster, for tests on the device).
if [ "${FAST:-0}" = "1" ]; then PROFILE_ARGS="--profile android-dev"; else PROFILE_ARGS="--release"; fi
cargo ndk -t arm64-v8a -o "$OUT/jni" build $PROFILE_ARGS -p kritzel-android
# App icon (Kritzel pen, same vector icon as the legacy Android app) from kritzel-android/res.
rm -rf "$OUT/res.zip"; "$BT/aapt2" compile --dir kritzel-android/res -o "$OUT/res.zip"
# Resources and manifest are linked against platform 37: older ones reject configChanges="assetsPaths" (new system
# colors, e.g. after changing the wallpaper, would otherwise recreate the activity). Min and target SDK stay as below.
"$BT/aapt2" link -o "$OUT/base.apk" "$OUT/res.zip" -I "$SDK/platforms/android-37.0/android.jar" \
  --manifest kritzel-android/AndroidManifest.xml --min-sdk-version 26 --target-sdk-version 35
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
KS="$HOME/.android/debug.keystore"
[ -f "$KS" ] || "$JAVA_BIN/keytool" -genkeypair -keystore "$KS" -storepass android -keypass android \
  -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
"$JAVA_BIN/java" -jar "$BT/lib/apksigner.jar" sign --ks "$KS" --ks-pass pass:android --key-pass pass:android \
  --out "$OUT/kritzel-neu-debug.apk" "$OUT/aligned.apk" </dev/null
echo "APK: $OUT/kritzel-neu-debug.apk"
