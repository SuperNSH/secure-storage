---
title: Overview & Installation
summary: Key-value storage for secrets, backed by each platform store, in Rust and TSX.
---

## What it is

`nsh-secure-storage` stores, reads, lists and deletes string values in the platform's own secret store. It is the Native Shell version of Flutter's `flutter_secure_storage`.

- In the Rust store, which `rustBackend` uses, writes run in order and a read waits for the writes before it.
- Failures carry a stable code. A message may name the key, never the value.
- Keys must not be empty or contain a NUL character. An empty string is a valid value.

## Installation

For a TSX app:

```bash
nsh add nsh-secure-storage
```

For a Rust app:

```bash
cargo add nsh-secure-storage
```

TSX imports come from `nsh-secure-storage`, `nsh-secure-storage/rust`, `nsh-secure-storage/host` and `nsh-secure-storage/memory`.

## Quick start

In TSX you choose the backend. In Rust, `SecureStorage::new` picks the platform's store. Call it once at startup and pass the `SecureStorage` to the code that needs it, because every call keeps a new store for the life of the app.

```tsx
import { SecureStorage } from "nsh-secure-storage";
import { rustBackend } from "nsh-secure-storage/rust";

const storage = new SecureStorage({ backend: rustBackend });

export async function saveToken(token: string) {
  await storage.write({ key: "token", value: token });
  return storage.read({ key: "token" });
}
```

```rust
use nsh_secure_storage::{ReadOptions, SecureStorage, SecureStorageError, WriteOptions};

pub async fn save_token(
    storage: SecureStorage,
    token: &str,
) -> Result<Option<String>, SecureStorageError> {
    storage
        .write("token", Some(token), &WriteOptions::default())
        .await?;
    let saved = storage.read("token", &ReadOptions::default()).await?;
    Ok(saved.map(|value| value.to_string()))
}
```

## Platform support

| Platform | Store | What has been run |
| --- | --- | --- |
| macOS | Keychain | Tested in CI on a temporary file keychain |
| iOS | Keychain | Tested in CI on a simulator, not on a device |
| Android | AndroidKeyStore and a file in `no_backup` | Tested against a fake Keystore, not on a device |
| Windows | Credential Manager key and an encrypted file | Tested against a mock store, not the real Credential Manager |
| Linux | Secret Service | Tested in CI against gnome-keyring |
| Web | WebCrypto and IndexedDB | Basic calls tested in headless Chrome |

## Limits

- **The web has no real secret store.** Any script on the page can use the key to decrypt, and the browser may clear site storage. It needs HTTPS or localhost.
- iOS Keychain items stay after the app is uninstalled. Android values do not survive a reinstall.
- Linux needs a running Secret Service, such as gnome-keyring. Any process of the same user can read an unlocked store.
- On Windows, code running as the same user can read the key.

The [platform notes](https://github.com/SuperNSH/secure-storage/blob/master/docs/platforms.md) say what each store protects and what survives uninstall, backup and device transfer.
