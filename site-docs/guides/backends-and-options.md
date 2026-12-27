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

Embedding hosts for [iOS](https://github.com/SuperNSH/secure-storage/blob/master/native/ios/SecureStorageHost.swift) and [Android](https://github.com/SuperNSH/secure-storage/blob/master/native/android/SecureStorageHost.kt) are in the repository. CI runs them on a simulator and an emulator, not in a host app or on a device. On macOS, Windows and Linux a Rust host answers with `answer_host_call`.

## Options

TSX has `iOptions`, `mOptions`, `aOptions`, `lOptions`, `wOptions`, `webOptions` and `storeName`, a name for the store on every platform. `mOptions` values override `iOptions` values on macOS only.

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
- **Android:** set `aOptions.enforceBiometrics` or `requireBiometricsPerOperation` (`options.platform.android` in Rust).

The crate declares `USE_BIOMETRIC` on Android and a default `NSFaceIDUsageDescription` on iOS. Override the wording under `ios.infoPlist`. No biometric prompt has been run. CI runs the screen-lock PIN prompt on emulators.

## Protected data

`isCupertinoProtectedDataAvailable` asks whether protected data can be read now. `onCupertinoProtectedDataAvailabilityChanged` reports changes on iOS. Elsewhere it never fires. With the host backend the host sends the event.
