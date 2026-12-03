#!/bin/sh
set -eu

export KEYRING_PASSWORD=throwaway-test-password
export NSH_SECURE_STORAGE_LINUX_TESTS=1

for command in "$@"; do
    dbus-run-session -- sh -c '
        printf "%s" "$KEYRING_PASSWORD" | gnome-keyring-daemon --unlock --components=secrets >/dev/null
        eval "$1"
    ' sh "$command"
done
