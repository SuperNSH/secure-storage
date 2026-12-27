#!/bin/sh
set -eu
udid=$1
root=$(cd "$(dirname "$0")/../.." && pwd)
work=${CARGO_TARGET_DIR:-$root/target}/ios-test
mkdir -p "$work"
derq query -f xml -i "$root/tools/ios-test/test.xcent" -o "$work/test.der" --raw
export RUSTFLAGS="-C link-arg=-Wl,-sectcreate,__TEXT,__entitlements,$root/tools/ios-test/test.xcent -C link-arg=-Wl,-sectcreate,__TEXT,__ents_der,$work/test.der"
failed=0
for test in ios_keychain ios_protected; do
  binary=$(cargo test -p nsh-secure-storage --target aarch64-apple-ios-sim --test "$test" --no-run --message-format=json \
    | python3 -I -c 'import json,sys
for line in sys.stdin:
    m = json.loads(line)
    if m.get("reason") == "compiler-artifact" and m.get("executable") and m["target"]["name"] == sys.argv[1]:
        print(m["executable"])' "$test")
  xcrun simctl spawn "$udid" "$binary" --test-threads=1 || failed=1
done
exit "$failed"
