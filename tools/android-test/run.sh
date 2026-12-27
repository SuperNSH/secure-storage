#!/bin/sh
set -eu

sh "$(dirname "$0")/host.sh"
cd "$(dirname "$0")/../device-app"
watcher=""

finish() {
  status=$?
  if [ -n "$watcher" ]; then
    kill "$watcher" 2>/dev/null || true
    adb shell locksettings clear --old 1234 >/dev/null 2>&1 || true
  fi
  if [ "$status" -ne 0 ]; then
    adb shell dumpsys window | grep mCurrentFocus || true
    adb logcat -d -t 300 '*:W' || true
  fi
  exit "$status"
}
trap finish EXIT

nsh test --target android tests/round-trip.test.tsx
nsh test --target android tests/no-lock-screen.test.tsx

adb shell locksettings set-pin 1234
(
  while :; do
    if adb shell dumpsys window | grep -Eq 'mCurrentFocus=.*(Biometric|ConfirmDevice|ConfirmLock)'; then
      sleep 1
      adb shell input text 1234
      adb shell input keyevent 66
      sleep 2
    fi
    sleep 1
  done
) &
watcher=$!
nsh test --target android tests/pin.test.tsx
