---
title: Reading and writing secrets
summary: Write, read, delete, react to changes and handle errors.
---

## Write, read, delete

Writing `null` in TSX, or `None` in Rust, deletes the key. A read of a missing key returns `null` or `None`.

```tsx
import { SecureStorage } from "nsh-secure-storage";
import { rustBackend } from "nsh-secure-storage/rust";

const storage = new SecureStorage({ backend: rustBackend });

export async function rotate(next: string) {
  const had = await storage.containsKey({ key: "token" });
  await storage.write({ key: "token", value: next });
  const all = await storage.readAll();
  await storage.delete({ key: "old-token" });
  return { had, count: all.length };
}
```

```rust
use nsh_secure_storage::{
    ContainsKeyOptions, DeleteOptions, ReadAllOptions, SecureStorage, SecureStorageError,
    WriteOptions,
};

pub async fn rotate(
    storage: SecureStorage,
    next: &str,
) -> Result<(bool, usize), SecureStorageError> {
    let had = storage
        .contains_key("token", &ContainsKeyOptions::default())
        .await?;
    storage
        .write("token", Some(next), &WriteOptions::default())
        .await?;
    let all = storage.read_all(&ReadAllOptions::default()).await?;
    storage
        .delete("old-token", &DeleteOptions::default())
        .await?;
    Ok((had, all.len()))
}
```

`SecureStorage` is `Copy` in Rust. Make one for each store and keep it, because every call to `new` allocates state that is never freed. Rust reads return the value wrapped in `Zeroizing`.

## Reactive values

`useSecureValue` reads a key and follows later writes made through the same store object. In TSX the value is `undefined` while loading.

```tsx
import { Text } from "nsh";
import { SecureStorage, useSecureValue } from "nsh-secure-storage";

const storage = SecureStorage.memory();

export function Token() {
  const token = useSecureValue("token", { storage });
  return <Text>{token.state() === "ready" && token.value() ? "Signed in" : "Signed out"}</Text>;
}
```

```rust
use nsh_core::prelude::*;
use nsh_secure_storage::{SecureStorage, use_secure_value};

pub fn token_label(storage: SecureStorage) -> impl IntoElement {
    let token = use_secure_value(storage, "token");
    text(move || {
        if token.value().is_some() {
            "Signed in"
        } else {
            "Signed out"
        }
    })
}
```

## Errors

Every TSX promise rejects with a `SecureStorageError`. In Rust, read `error.code()`.

| Code | Meaning |
| --- | --- |
| `ERR_SECURE_STORAGE_LOCKED` | The store is locked |
| `ERR_SECURE_STORAGE_NOT_AVAILABLE` | The platform cannot do this here |
| `ERR_SECURE_STORAGE_KEY_INVALIDATED` | The data's key was invalidated |
| `ERR_SECURE_STORAGE_KEY_MISSING` | The data's key is missing. The data is kept |
| `ERR_SECURE_STORAGE_RESET_FAILED` | The store was reset and still cannot be used |
| `ERR_SECURE_STORAGE_CORRUPT` | The data cannot be decoded or failed its integrity check |
| `ERR_SECURE_STORAGE_AUTH_CANCELLED` | The user cancelled the prompt |
| `ERR_SECURE_STORAGE_AUTH_FAILED` | Authentication failed |
| `ERR_SECURE_STORAGE_MISSING_ENTITLEMENT` | The app lacks the keychain access group |
| `ERR_SECURE_STORAGE_INVALID_KEY` | The key is empty or contains a NUL character |
| `ERR_SECURE_STORAGE_BACKEND` | The platform store failed |

In TSX, three host codes pass through unchanged: `ERR_ACCESS_DENIED`, `ERR_FEATURE_UNAVAILABLE_ON_PLATFORM` and `ETIMEDOUT`.
