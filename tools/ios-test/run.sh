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
    if m.get("reason") == "compiler-message":
        sys.stderr.write(m["message"]["rendered"] or "")
    if m.get("reason") == "compiler-artifact" and m.get("executable") and m["target"]["name"] == sys.argv[1]:
        print(m["executable"])' "$test")
  xcrun simctl spawn "$udid" "$binary" --test-threads=1 || failed=1
done

probe="$work/probe"
mkdir -p "$probe/src"
: > "$probe/src/lib.rs"
printf '[package]\nname = "probe"\nversion = "0.0.0"\nedition = "2024"\n[dependencies]\nnsh-platform-ios = "=0.12.0"\n[workspace]\n' > "$probe/Cargo.toml"
nsh=$(cargo metadata --format-version 1 --manifest-path "$probe/Cargo.toml" --filter-platform aarch64-apple-ios-sim \
  | python3 -I -c 'import json,os,sys
print(next(os.path.dirname(p["manifest_path"]) for p in json.load(sys.stdin)["packages"] if p["name"] == "nsh-platform-ios"))')
sdk=$(xcrun --sdk iphonesimulator --show-sdk-path)
host="$root/native/ios/SecureStorageHost.swift"
xcrun --sdk iphonesimulator swiftc -typecheck -parse-as-library -sdk "$sdk" -target arm64-apple-ios17.0-simulator \
  -I "$nsh/include" "$nsh/swift/NativeShell.swift" "$host" || failed=1
xcrun --sdk iphonesimulator swiftc -parse-as-library -D SECURE_STORAGE_HOST_TEST -sdk "$sdk" -target arm64-apple-ios17.0-simulator \
  -Xlinker -sectcreate -Xlinker __TEXT -Xlinker __entitlements -Xlinker "$root/tools/ios-test/test.xcent" \
  -Xlinker -sectcreate -Xlinker __TEXT -Xlinker __ents_der -Xlinker "$work/test.der" \
  "$host" "$root/tools/ios-test/HostTest.swift" -o "$work/host-test"
xcrun simctl spawn "$udid" "$work/host-test" || failed=1
exit "$failed"
