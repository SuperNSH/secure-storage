#!/bin/sh
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
sdk=${ANDROID_HOME:?set ANDROID_HOME}
platform=$(ls -d "$sdk"/platforms/android-* | sort -V | tail -n 1)
tools=$(ls -d "$sdk"/build-tools/* | sort -V | tail -n 1)
nsh=$(cargo metadata --format-version 1 --manifest-path "$root/Cargo.toml" --filter-platform aarch64-linux-android |
  python3 -c 'import json, os, sys; print(next(os.path.dirname(p["manifest_path"]) for p in json.load(sys.stdin)["packages"] if p["name"] == "nsh-platform-android"))')

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

javac -nowarn --release 11 -cp "$platform/android.jar" -d "$work/nsh" $(find "$nsh/java" -name '*.java')
kotlinc -nowarn -jvm-target 11 -cp "$platform/android.jar:$work/nsh" -include-runtime -d "$work/host.jar" \
  "$root/native/android/SecureStorageHost.kt" "$root/tools/android-test/HostTest.kt"
"$tools/d8" --min-api 28 --lib "$platform/android.jar" --classpath "$work/nsh" --output "$work/dex.jar" "$work/host.jar"

adb push "$work/dex.jar" /data/local/tmp/nsh-host-test.jar
adb logcat -c
adb shell CLASSPATH=/data/local/tmp/nsh-host-test.jar app_process /system/bin HostTestKt 2>&1 | tee "$work/out"
if ! grep -q "host test passed" "$work/out"; then
  adb logcat -d -s AndroidRuntime System.err DEBUG | tail -n 80
  exit 1
fi
