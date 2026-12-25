# nsh-secure-storage

Secure key-value storage for [Native Shell](https://nsh.dev) apps, in Rust and TSX: one API over each platform's own secret store. It is the Native Shell version of [`flutter_secure_storage`](https://github.com/juliansteenbakker/flutter_secure_storage) 11.2.0, and it fixes the problems reported against that package.

Values are kept in the Keychain on Apple platforms, in AndroidKeyStore and the app's `no_backup` folder on Android, in Credential Manager and an encrypted file on Windows, in the Secret Service on Linux, and in WebCrypto and IndexedDB on the web. The web has no secret store: see [`docs/platforms.md`](docs/platforms.md) for what each platform protects, and what survives uninstall, backup and device transfer.

What it does:

- Stores, reads, lists and deletes key-value pairs, in Rust and in TSX.
- Keeps writes ordered and makes a slow read lose to a newer write.
- Reports failures with stable codes such as `ERR_SECURE_STORAGE_LOCKED` or `ERR_SECURE_STORAGE_CORRUPT`. A message names the key, never a value.
- Offers listeners and a reactive `useSecureValue` read in TSX.
- Serves signed TSX packages through the host's `secureStorage.*` handlers, with no Rust crate.

`docs/parity.md` maps the upstream API to this one. `docs/decisions.md` records why each backend was chosen.

## Install

In the app's directory:

```sh
nsh add nsh-secure-storage
```

Needs NSH 0.11.0 or later. In a Rust app, `cargo add nsh-secure-storage`.

The TSX imports are `nsh-secure-storage`, `nsh-secure-storage/host`, `nsh-secure-storage/memory` and `nsh-secure-storage/rust`.

## Try the demo

The demo in `examples/demo` stores a value through the host's `secureStorage.*` handlers when it is embedded, and in memory when it runs standalone. Open it on the web at https://supernsh.github.io/secure-storage/, or download a build of the latest `master`:

| Platform | Download |
|---|---|
| macOS (Apple silicon) | [secure-storage-demo-macos-arm64.zip](https://github.com/SuperNSH/secure-storage/releases/latest/download/secure-storage-demo-macos-arm64.zip) |
| macOS (Intel) | [secure-storage-demo-macos-x86_64.zip](https://github.com/SuperNSH/secure-storage/releases/latest/download/secure-storage-demo-macos-x86_64.zip) |
| Linux x86_64 | [secure-storage-demo-linux-x86_64.tar.gz](https://github.com/SuperNSH/secure-storage/releases/latest/download/secure-storage-demo-linux-x86_64.tar.gz) |
| Linux arm64 | [secure-storage-demo-linux-arm64.tar.gz](https://github.com/SuperNSH/secure-storage/releases/latest/download/secure-storage-demo-linux-arm64.tar.gz) |
| Windows x86_64 | [secure-storage-demo-windows-x86_64.zip](https://github.com/SuperNSH/secure-storage/releases/latest/download/secure-storage-demo-windows-x86_64.zip) |
| Windows arm64 | [secure-storage-demo-windows-arm64.zip](https://github.com/SuperNSH/secure-storage/releases/latest/download/secure-storage-demo-windows-arm64.zip) |
| iOS simulator | [secure-storage-demo-ios-simulator.zip](https://github.com/SuperNSH/secure-storage/releases/latest/download/secure-storage-demo-ios-simulator.zip) |
| Android (arm64) | [secure-storage-demo-android.apk](https://github.com/SuperNSH/secure-storage/releases/latest/download/secure-storage-demo-android.apk) |
| Web (static site) | [secure-storage-demo-web.tar.gz](https://github.com/SuperNSH/secure-storage/releases/latest/download/secure-storage-demo-web.tar.gz) |

**macOS:** the app is signed ad hoc, not notarized, and needs macOS 14 or later. Clear the browser quarantine before opening it: `xattr -dr com.apple.quarantine <the unzipped .app>`.
**iOS simulator:** an arm64 simulator build, so it needs Xcode with an iOS simulator runtime on an Apple silicon Mac. Unzip and install it on a booted simulator with `xcrun simctl install booted <the unzipped .app>`.

## Install and use it in Rust

```toml
[dependencies]
nsh-secure-storage = "0.4"
```

```rust
use nsh_secure_storage::{ReadOptions, SecureStorage, SecureStorageError, SecureStorageOptions, WriteOptions};

/// Stores `token` in the platform's secret store.
pub async fn save_token(token: &str) -> Result<(), SecureStorageError> {
    let store = SecureStorage::new(SecureStorageOptions::default());
    store.write("token", Some(token), &WriteOptions::default()).await
}

/// Reads the token back; `None` when nothing is stored.
pub async fn load_token() -> Result<Option<String>, SecureStorageError> {
    let store = SecureStorage::new(SecureStorageOptions::default());
    Ok(store
        .read("token", &ReadOptions::default())
        .await?
        .map(|value| value.to_string()))
}
```

Every operation takes the store by value and is `async`. `None` as the value deletes the key. A store is `Copy`; make one per secret store and keep it.

## Install and use it in TSX

After `nsh add nsh-secure-storage`, import the store and a backend by name. From a local checkout instead, add a path dependency in the app's `nsh.json`:

```json
{
  "name": "My app",
  "id": "com.example.app",
  "version": "0.1.0",
  "build": 1,
  "entry": "App.tsx",
  "dependencies": {
    "nsh-secure-storage": { "path": "path/to/secure-storage" }
  }
}
```

```tsx
import { SecureStorage } from "nsh-secure-storage";
import { rustBackend } from "nsh-secure-storage/rust";

const storage = new SecureStorage({ backend: rustBackend });
await storage.write({ key: "token", value: "the value" });
const token = await storage.read({ key: "token" });
```

`SecureStorage.memory()` is the store for tests. `examples/demo` is a complete app, `examples/tsx-app` holds the TSX test app, and `examples/rust-app` holds the Rust example and headless test.

## Backends

Each backend is chosen by an explicit import, so a bundle never pulls in a platform it does not use.

| Import | Backend | Use it for |
|---|---|---|
| `nsh-secure-storage/rust` | The crate's store, through its `#[native_module]` | Apps that list the crate under `"rust"` |
| `nsh-secure-storage/host` | The embedding app's `secureStorage.*` handlers | Signed TSX packages with no crate |
| `nsh-secure-storage/memory` | Memory, with `memoryBackend({ initialValues, readDelayMs })` | Tests, and data that should not persist |
| `nsh-secure-storage` | `SecureStorage.memory()` | The same memory store, with no extra import |

The host protocol, for anyone who writes a host in another language. Each call carries `options: { ios, macos, android }`, the store's platform options.

| Handler | Data | Reply |
|---|---|---|
| `secureStorage.read` | `{ key }` | `{ value }`, `value` `null` when absent |
| `secureStorage.write` | `{ key, value }` | nothing |
| `secureStorage.delete` | `{ key }` | nothing |
| `secureStorage.containsKey` | `{ key }` | `{ present }` |
| `secureStorage.readAll` | nothing | `{ entries: [{ key, value }] }` |
| `secureStorage.deleteAll` | nothing | nothing |
| `secureStorage.protectedDataAvailable` | nothing | `{ available }` |
| event `secureStorage.protectedDataChanged` | `{ available }` | sent by the host |

A host rejects with a message that starts with the code, as `ERR_SECURE_STORAGE_LOCKED: text`. The TypeScript side keeps the code and drops the text.

## Error codes

Every promise rejects with a `SecureStorageError` whose `code` is one of:

| Code | Meaning |
|---|---|
| `ERR_SECURE_STORAGE_LOCKED` | The store is locked. Unlock the device and retry. |
| `ERR_SECURE_STORAGE_NOT_AVAILABLE` | The platform cannot do this here. |
| `ERR_SECURE_STORAGE_KEY_INVALIDATED` | The key for the data was invalidated. |
| `ERR_SECURE_STORAGE_KEY_MISSING` | The data's key is missing; the data was kept. |
| `ERR_SECURE_STORAGE_RESET_FAILED` | The key was invalidated and the store was reset, but the data still cannot be used. |
| `ERR_SECURE_STORAGE_CORRUPT` | The data cannot be decoded or failed its integrity check. |
| `ERR_SECURE_STORAGE_AUTH_CANCELLED`, `ERR_SECURE_STORAGE_AUTH_FAILED` | The user cancelled, or authentication failed. |
| `ERR_SECURE_STORAGE_MISSING_ENTITLEMENT` | The app lacks the keychain access group it asks for. |
| `ERR_SECURE_STORAGE_INVALID_KEY` | The key is empty or contains a NUL character. |
| `ERR_SECURE_STORAGE_BACKEND` | The platform's store failed. |

A refused host capability passes through as `ERR_ACCESS_DENIED`.

## Platform support

| Platform | Store | State |
|---|---|---|
| macOS | Keychain, through the Apple backend | Built and tested on a throwaway file keychain, including a 1 MiB round trip. |
| iOS | Keychain, through the Apple backend | Run on a booted iOS simulator with a throwaway entitlement: the four `tests/ios_keychain.rs` tests cover write/update/delete, account-scoped `read_all`/`delete_all`, accessibility levels and a 1 MiB value. Not run on a device. |
| iOS embedding | `native/ios/SecureStorageHost.swift` | Typechecked against the iOS SDK. Not run in a host app. |
| Android | AndroidKeyStore and a `no_backup` file, through the crate | Store logic tested on every host against a fake Keystore; JNI code cross-checked for the Android target. Not run on a device. |
| Android embedding | `native/android/SecureStorageHost.kt` | Compiled against `android-37.0`. Not run on a device. |
| Linux | Secret Service, through the crate | Tested against a real gnome-keyring in CI: round trip, scoped `read_all` and `delete_all`, 1 MiB, locked and missing service. |
| Windows | Credential Manager and an AES-GCM file, through the crate | Tested against `keyring-core`'s mock store. The real Credential Manager has not been run. |
| Web | WebCrypto and IndexedDB, through the crate | Browser-tested for the basic calls and a reload. No real secret store: see `docs/platforms.md`. |

See [`docs/platforms.md`](docs/platforms.md) for the details behind each row.

The crate declares the platform permissions its biometric options need: `USE_BIOMETRIC` on Android and `NSFaceIDUsageDescription` on iOS. An app can override the iOS wording under `ios.infoPlist` in its `nsh.json`.

## What CI does, and what it does not

CI runs on every push to `master`, on pull requests, and on a manual dispatch:

- **Format**: `cargo fmt --all -- --check` for the root crate and `examples/rust-app`.
- **Rust** on Linux, macOS and Windows: Clippy with `-D warnings` over all targets, and the test suite. On Linux the suite runs under gnome-keyring with the real Secret Service tests.
- **Package**: `scripts/publish-crates.sh verify` and `scripts/check-nsh-add.sh`, which installs the packaged `.crate` into a fresh TSX app with `nsh add --path` and checks all four exports.
- **Cross-check** for iOS, the iOS simulator, Android and wasm: Clippy for each target.
- **TypeScript**: `nsh check`, `nsh build` with no warnings, and `nsh test` in `examples/tsx-app`, plus `nsh check` in `examples/demo`.
- **iOS keychain**: the crate's `tests/ios_keychain.rs` runs on a booted simulator with a throwaway entitlement.
- **Android dex**: `native/android/build-dex.sh` rebuilds `classes.dex`, and the job fails if it differs from the checked-in file.
- **macOS runner**: `nsh test` on `tools/keychain-app` saves, reads and removes a value through the Rust backend in a throwaway file keychain.
- **Web runner**: `nsh test --target web` on `tools/web-app` drives the Rust backend, WebCrypto and IndexedDB in headless Chrome.
- **Demo**, on `master` only (or a manual dispatch with `demo: true`): `examples/demo` is packaged for macOS, Linux and Windows (x86_64 and arm64), the iOS simulator, Android and web, and the `latest` release is replaced with those nine builds. The Apple builds are added when they are done; until then the release keeps the previous ones. The Android build's libraries are checked for 16 KB page alignment.
- **Pages**, on `master` only: the demo's web build is deployed to GitHub Pages.

No bridge has run on a real device or desktop session in CI: runtime behavior of the platform bridges stays unverified on real hardware. [`docs/platforms.md`](docs/platforms.md) tracks the evidence.

## Layout

- `src/`: the Rust crate and native module.
- `tsx/`: the TypeScript module.
- `tests/`: Rust integration tests.
- `examples/demo/`: the user-facing TSX demo, packaged for all nine targets.
- `examples/tsx-app/`: the TSX test app and `nsh test` suite.
- `examples/rust-app/`: the Rust example and `Headless` test.
- `tools/keychain-app/`: the macOS keychain test harness.
- `tools/web-app/`: the browser test harness.
- `native/`: the iOS and Android embedding hosts, and the biometric dex source.
- `docs/`: the brief, goals, parity, decisions and platform notes.

## Development

Nothing builds on a developer's machine. Compile, test and package in CI, and read the results with `gh run`. `cargo fmt` is the only local command the repo expects.

## License

MIT, as in [LICENSE](LICENSE).
