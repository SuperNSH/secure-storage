---
title: Backends and platform options
summary: Pick a TSX backend and set accessibility, biometrics and reset behaviour.
---

## TSX backends

| Import | Backend | Use it for |
| --- | --- | --- |
| `nsh-secure-storage/rust` | `rustBackend`, the crate's store | Apps built with the crate |
| `nsh-secure-storage/host` | `hostBackend`, the host app's `secureStorage.*` handlers | TSX packages embedded in another app, with no Rust crate |
| `nsh-secure-storage/memory` | `memoryBackend` | Tests |

`SecureStorage.memory()` gives the memory store with no extra import.

The host backend needs a host that answers those calls, and the app must ask for them in its `nsh.json`:

```json
{
  "capabilities": { "host": ["secureStorage.*"] }
}
```

A `capabilities` block turns off what it does not list, including HTTP and opening URLs. Add those too if your app needs them.

Embedding hosts for [iOS](https://github.com/SuperNSH/secure-storage/blob/master/native/ios/SecureStorageHost.swift) and [Android](https://github.com/SuperNSH/secure-storage/blob/master/native/android/SecureStorageHost.kt) are in the repository. Neither has been run on a device. The iOS host refuses access control flags and access groups.

## Options

The Rust backend in TSX applies the Apple options and Android's `resetOnError`. `mOptions` values override `iOptions` values when both are set. There are no TSX options for Linux, Windows or the web.

Rust options are built from `default()` and then changed field by field.

```tsx
import { SecureStorage } from "nsh-secure-storage";
import { rustBackend } from "nsh-secure-storage/rust";

export const storage = new SecureStorage({
  backend: rustBackend,
  iOptions: { accountName: "notes", accessibility: "firstUnlockThisDevice" },
  aOptions: { resetOnError: false },
});
```

```rust
use nsh_secure_storage::{KeychainAccessibility, SecureStorage, SecureStorageOptions};

pub fn open_store() -> SecureStorage {
    let mut options = SecureStorageOptions::default();
    options.platform.ios.apple.account_name = "notes".to_owned();
    options.platform.ios.apple.accessibility = KeychainAccessibility::FirstUnlockThisDevice;
    options.platform.android.reset_on_error = false;
    SecureStorage::new(options)
}
```

The default Apple accessibility is `unlockedThisDevice`. `synchronizable` puts an item in iCloud Keychain.

`resetOnError` is off by default. When it is on, an invalidated Android key makes the store delete its data and key and try once more.

## Biometric protection

- **Apple:** set `accessControlFlags` (`access_control_flags`), for example `biometryAny`.
- **Android:** only from Rust. Set `options.platform.android.enforce_biometrics` or `require_biometrics_per_operation`.

The crate declares `USE_BIOMETRIC` on Android and a default `NSFaceIDUsageDescription` on iOS. Override the wording under `ios.infoPlist`. No biometric prompt has been run on a device.

## Protected data

`isCupertinoProtectedDataAvailable` asks whether protected data can be read now. With `rustBackend`, `onCupertinoProtectedDataAvailabilityChanged` throws `ERR_SECURE_STORAGE_NOT_AVAILABLE`. The host backend sends the event from the host.
