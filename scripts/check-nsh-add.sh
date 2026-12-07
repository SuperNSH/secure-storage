#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(cargo metadata --no-deps --format-version 1 | jq -er '.packages[] | select(.name == "nsh-secure-storage") | .version')
package=$PWD/target/package/nsh-secure-storage-$version
if [ ! -d "$package" ]; then
  [ -f "$package.crate" ] || { echo "missing $package.crate; run scripts/publish-crates.sh verify first" >&2; exit 1; }
  tar xzf "$package.crate" -C target/package
fi

app=$(mktemp -d)
trap 'rm -rf "$app"' EXIT
cd "$app"
echo '{ "name": "consumer", "id": "dev.supernsh.consumer", "entry": "App.tsx" }' > nsh.json
cat > App.tsx <<'TSX'
import { mount, Text } from "nsh";
import { SecureStorage } from "nsh-secure-storage";
import { hostBackend } from "nsh-secure-storage/host";
import { memoryBackend } from "nsh-secure-storage/memory";
import { rustBackend } from "nsh-secure-storage/rust";

const store = new SecureStorage({ backend: memoryBackend() });
const label = `${typeof store.write}:${typeof hostBackend}:${typeof rustBackend}`;

mount(() => <Text>{label}</Text>);
TSX
nsh init .
nsh add --path "$package"
nsh check
grep -q 'write(key: string, value?: string | null): Promise<void>' .nsh/types/nsh-secure-storage/native.d.ts
grep -q 'read(key: string): Promise<string | null>' .nsh/types/nsh-secure-storage/native.d.ts
nsh build
sed -i.bak 's/SecureStorage/SecureStoragee/g' App.tsx
if nsh check > check.log 2>&1; then echo "nsh check accepted a misspelled import" >&2; exit 1; fi
grep -q "SecureStoragee" check.log
