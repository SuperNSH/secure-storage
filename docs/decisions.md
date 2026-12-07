# Decisions

Written by the agent that builds the Rust core. Each entry says what was chosen and why.

## Existing crates versus our own backends

The brief asks whether an existing crate covers each platform. The keyring crates were read at source.

| Platform | Decision | Why |
|---|---|---|
| Apple (iOS, macOS) | Own backend on `security-framework` 3.7.0 and `security-framework-sys` 2.17.0 | `apple-native-keyring-store` uses the same library, but it has no per-item label, comment, description or invisible flags, and no operation prompt text. Upstream's options need those. |
| Windows | Built on `keyring-core` with `windows-native-keyring-store` | Built on `keyring-core` 1.0.1: one AES key in Credential Manager, values in an AES-GCM file (size limit of Credential Manager). |
| Linux | Built on `keyring-core` with `zbus-secret-service-keyring-store` | Built on `keyring-core` with the Secret Service, one item per key. |
| Android | Own JNI backend (AndroidKeyStore AES-GCM, `no_backup` folder) | `android-native-keyring-store` keeps data in SharedPreferences, which Auto Backup includes by default. It has no biometric prompt, and it needs Kotlin start-up code. |
| Web | Own backend (non-extractable WebCrypto key in IndexedDB) | No secret store exists on the web, so no crate changes what the page can read. |

The `Backend` trait in `src/backend.rs` is the seam. It stays as it is for the other platforms.

## Store handle and listeners

- `SecureStorage` is a `Copy` handle to a small allocation that is kept for the life of the process. Make one handle per store.
- Listeners belong to a handle, so two engines do not share a listener map.
- Two handles on one store share a lock, found by the store's identity (the backend's `store_id`), so their writes run in order.

## Ordering: writes wait, reads wait for earlier writes

- Writes and deletes hold the store's lock while they run.
- A read waits for the writes queued before it, then runs without the lock. A write issued during a slow read lands at once.
- The reactive read drops an answer that started before a write or refresh (its revision check). This is the rule "a write made during a read wins". With a lock held for reads too, the rule could never be reached, so reads do not hold it.
- Break test: removing the revision check fails `a_write_during_a_slow_read_wins`.

## Keys and values

- A key must not be empty and must not contain NUL. Other characters are allowed.
- Empty strings and long values are values. `write(key, None)` deletes the key, as upstream does.
- Values are held in `Zeroizing<String>`. The `Debug` output of `Zeroizing` in zeroize 1.9.1 prints no contents, and no library type stores a value in `Debug`.

## Upstream differences

- `reset_on_error` defaults to `false` on Android (upstream defaults to `true`). A silent reset loses the user's data. Only an explicit, permanent signal can reset, and only when the caller asks for it.
- `read_all` on Apple returns at most `result_limit` items. `None` returns all of them.
- `use_secure_enclave` is accepted, but not built. A call that sets it fails with `ERR_SECURE_STORAGE_NOT_AVAILABLE`. It never falls back to a weaker mode in silence.
- `should_return_persistent_reference` is accepted and has no effect, since persistent references are not exposed.
- `creation_date` and `last_modified_date` are accepted and not sent: the keychain sets them.
- `operation_prompt` is an option of its own, for the prompt text (`kSecUseOperationPrompt`).

## Apple: what each option does

- Items are generic passwords. The service is `account_name` (default `nsh_secure_storage`). `read_all` and `delete_all` touch only that service.
- Searches match synchronizable and local items (on the data protection keychain), and any accessibility level. An item written at one level is found by a read that names another (upstream #1269).
- A write updates the item in place when one exists, and adds it otherwise. A failed update never removes the item. Changing the access control of an existing item is not done by an update: delete the item first.
- `AuthenticationUi::Fail` and `Skip` never open a dialog. For a file keychain the system ignores `kSecUseAuthenticationUI` and still asks, so the library turns keychain interaction off for the length of the call (a counted guard, restored when the last call ends). It also checks the keychain's lock state first, and a locked file keychain returns `ERR_SECURE_STORAGE_LOCKED`.
- `AuthenticationUi::Allow` and an unset option may show the system's own prompt. That is the platform's normal unlock flow for the app's own items.
- The file keychain (macOS, `uses_data_protection_keychain: false`) has these limits: access control is refused up front (`ERR_SECURE_STORAGE_NOT_AVAILABLE`, since the keychain returns `errSecParam`), no iCloud sync, and `read_all` and `delete_all` act one item at a time (one query cannot read attributes and data together, and one delete can leave matches behind).
- The data protection keychain on macOS needs the keychain access group entitlement. An unsigned binary gets `ERR_SECURE_STORAGE_MISSING_ENTITLEMENT`, with a message that says what to add.
- `security-framework-sys` 2.17.0 does not export some Security constants (`kSecAttrAccessible`, `kSecAttrIsInvisible`, `kSecAttrIsNegative`, `kSecMatchLimitOne`, `kSecUseOperationPrompt`, the two auth-UI values, and `kSecUseDataProtectionKeychain` on macOS). They are declared in `src/apple/sys.rs`, with the same names as the SDK.
- The status-code mapping is in `src/apple/status.rs`. Break test: changing `errSecInteractionNotAllowed` to `Backend` fails `macos_locked_keychain_gives_locked`.

## Test process: no system dialogs

- A test run must never open a system dialog on the owner's machine. `tests/apple.rs` turns keychain interaction off for the whole test process, once, before any keychain call. It also removes leftover `nsh-secure-storage-*.keychain-db` files from earlier runs.
- Each Keychain test uses a throwaway keychain file in the temp folder, never the login keychain.
- An earlier run opened a dialog through `security lock-keychain` followed by a read. That is why the locked case now uses the library's own check, and no longer depends on the system prompt.

## Platform protection, stated plainly

- Apple: items are protected by the Keychain, at the accessibility level given. `ThisDeviceOnly` levels do not migrate to another device.
- Web: there is no secret store on the web, so a script that runs on the page can read what the page can read. The web backend's docs say so.

## Error codes against docs/requirements.md

Codes follow the brief: `ERR_SECURE_STORAGE_*`. The requirements file uses short names. They map as follows: `locked` is `ERR_SECURE_STORAGE_LOCKED`; `entitlement_missing` is `ERR_SECURE_STORAGE_MISSING_ENTITLEMENT`; `keychain_error` and `store_unavailable` are `ERR_SECURE_STORAGE_BACKEND`; `backend_unavailable` is `ERR_SECURE_STORAGE_BACKEND`; `key_invalidated` is `ERR_SECURE_STORAGE_KEY_INVALIDATED`; `insecure_context` (web) is `ERR_SECURE_STORAGE_NOT_AVAILABLE`.

## What each platform protects, and what survives

Each row is the platform's design. `docs/platforms.md` says what was run for each.

| Platform | Protects against | Survives uninstall | Survives backup | Survives sync |
|---|---|---|---|---|
| Apple (iOS, macOS) | Other apps and other devices, while the device is locked, at the chosen accessibility level | iOS Keychain items are not removed by uninstall, so `deleteAll` before uninstalling | `Unlocked` and `FirstUnlock` levels follow an encrypted backup; `ThisDeviceOnly` levels never do | Only with `synchronizable: true` (iCloud Keychain) |
| Android | Other apps, and a copy of the data taken without the device's key (AES-GCM key in AndroidKeyStore) | Uninstall removes the data and the key | Values sit in `no_backup`, so backup and transfer exclude them; a restored ciphertext without its key is reported and kept | No sync |
| Windows | Other Windows users, and a copy of the values file without the Credential Manager key | Uninstall leaves Credential Manager entries in place | Not backed up (values are per machine) | No sync |
| Linux | Other users, through the Secret Service, which needs a running service such as gnome-keyring | Secret Service items remain until deleted | Depends on the keyring's own storage | No sync |
| Web | Nothing secret: the key sits in the page's own IndexedDB, so any script on the page can read what the page reads. The browser may clear site storage at any time | Clearing site data removes everything | Not backed up | No sync |

## Android: keys, the store file, and resets

- **Keys.** One AES-256-GCM key per store, in AndroidKeyStore, under the alias `nsh-secure-storage.<namespace>`. The Keystore picks each IV. The store file keeps the IV and the ciphertext (tag included) per key. No cipher code of ours runs on device.
- **Additional data.** Each entry is sealed with its store name and key name, length-prefixed. An entry moved to another key or store fails its tag (`ciphertext_moved_to_another_key_fails_its_tag`).
- **File.** One JSON file per store in `no_backup/nsh-secure-storage/`, named after the base64url namespace. Keys are base64url in the file, so any key name is safe. A write goes to a temporary file, is synced, then renamed over the old one. The file holds no plaintext.
- **Permanent signals.** Only `KeyPermanentlyInvalidatedException` and a failed AEAD tag are permanent. Only these may reset, and only when `reset_on_error` is true (default `false`, unlike upstream). A reset deletes the store file, then its key, makes one fresh key, and retries the write once. A second failure is reported as `ERR_SECURE_STORAGE_KEY_INVALIDATED`. A dedicated `reset_failed` code would need a variant in `error.rs`, which the core owns, so it is not added.
- **Transient errors.** A failed lookup of the key is an error, never "no key", so it cannot make a new key. A locked keystore is `ERR_SECURE_STORAGE_LOCKED`, and never reaches the reset path.
- **Missing key.** If the file has entries and the key does not exist (a restore brought the ciphertext back alone), reads and writes return `ERR_SECURE_STORAGE_KEY_INVALIDATED` with the key name. The file is kept, and no key is made.
- **`delete_all`** removes this store's file and key, and nothing of any other store. A store whose key was invalidated is therefore usable again after `delete_all`, without `reset_on_error`.
- **`contains_key`** checks the file for an entry and never opens it, so it never shows a biometric prompt. It agrees with `read` except when the entry cannot be opened.
- **Options.** `require_strong_box` (upstream #655) keeps the key in StrongBox. A device without one returns `ERR_SECURE_STORAGE_NOT_AVAILABLE`, with no silent fallback. Upstream's cipher options (`keyCipherAlgorithm`, `storageCipherAlgorithm`), its migration options, `preferencesKeyPrefix` and `migrateWithBackup` are not offered: there is one cipher, and NSH has no legacy data to migrate.
- **Dependencies.** Android only: `jni` 0.22.4, `libc` 0.2.191, `base64` 0.23.1, `serde` 1.0.229, `serde_json` 1.0.154. `aes-gcm` 0.11.1 is a dev-dependency, used only by the host fake that seals for the tests. `getrandom` and `zeroize`'s extra features are not needed.
- **Biometrics (R5, R6, R27).** The prompt is asked before the Keystore call, not bound to a `CryptoObject`: `BiometricGate` (Java, loaded from `native/android/classes.dex` by `InMemoryDexClassLoader`) blocks the blocking-pool thread on a latch until the first callback, and later callbacks are ignored, so the RegisterNatives wiring the brief sketched is not needed and each call resolves once. A per-operation key is made with a 5 second validity window and the store prompts before every call, so the window only has to outlast one call. A prompt that nobody answers ends as a cancel after 120 seconds. The store's rules (`authenticated` in `store.rs`) run on any host against a scripted prompt; the Java class and the real prompt run only on a device.
- **Host tests.** `src/android/tests.rs` runs the store logic against a fake Keystore on any host. The Keystore itself is only on a device, so JNI and the emulator are checked separately.

## Core rules: reset, panics, and the blocking pool

- **Reset is the core's rule (R3).** `reset_on_error` is read by `SecureStorage`, not by a backend. A permanent `KeyInvalidated` with the option on makes the core call `Backend::reset_store` once and retry once. A second `KeyInvalidated`, or a failed reset, returns `ERR_SECURE_STORAGE_RESET_FAILED` (`ErrorKind::ResetFailed`). A transient error never resets and is never retried. Test: `reset_on_error_runs_at_most_once`.
- **A panic is a coded error (R10).** Every backend call is polled inside a `catch_unwind`. A panic returns `ERR_SECURE_STORAGE_BACKEND` with the key, drops the call's future, and so releases the store lock. Test: `backend_load_failure_is_coded_error`.
- **Keychain work leaves the engine thread (R26).** Each Apple call runs through one helper, `run`, which uses `nsh_core::blocking`. The core cannot do this for every backend: a backend returns an async future, which cannot be moved to a blocking pool. So each native backend routes its synchronous work through its own helper, and web stays async. Test: `backend_calls_run_off_engine_thread` (unit test in `src/apple/mod.rs`).
- **Two handles, one store (R9).** Writes take the store's lock, and a read waits for the writes queued before it. The test queues a write, a read, and a second write on three handles, and checks the order.
- **Keychain timestamps are whole seconds (R12).** A delete then an add gives a new creation date only when the two writes are at least a second apart, so `apple_write_overwrites_without_delete` waits 1.1 seconds. The date is read in-process from the file keychain.
- **A locked keychain blocks deletes too (R2).** Removing the lock check from `delete` makes `SecItemDelete` return success on a locked file keychain, so the check is what keeps the item. Test: `apple_transient_failure_keeps_item`.
- **The no-prompt guard is counted (R2, Apple).** `apple/prompt.rs` restores the saved setting only when the last guard drops. Test: `concurrent_no_prompt_guards_restore_interaction` runs eight threads of guards.

## iOS simulator run: what works and what does not

- **Build workaround (upstream bug, gone in 0.6.0).** The 0.6.0 `nsh-platform-ios` source has no `#[path]` include of `nsh-platform-macos` (checked in `crates/nsh-platform-ios/src`), so the workaround below is no longer needed; no iOS build was rerun on 0.6.0 here. NSH 0.4.0 on crates.io does not package a file that `nsh-platform-ios` includes (`#[path = "../../nsh-platform-macos/src/speech.rs"]`). Every iOS build fails with `couldn't find file`. The workaround is a `.cargo/config.toml` in the demo app with `[patch.crates-io]` pointing every `nsh-*` crate at the installed NSH source. `nsh` runs cargo from inside the app folder, so the config applies to its generated host crates too. This is an upstream NSH packaging bug, not a problem in this library.
- **What runs.** `nsh test --target ios` builds the Rust crates and the development host, and the app launches in the simulator `nsh-secure-ios`. `nsh package App.tsx --target ios-simulator` produces an ad hoc signed app that also launches.
- **Keychain result through the NSH demo host.** A write from the demo app returns `ERR_SECURE_STORAGE_MISSING_ENTITLEMENT` (`errSecMissingEntitlement`, -34018). The iOS data protection keychain needs a `keychain-access-groups` entitlement, and this host cannot give one to a launched app. Ad hoc signing with entitlements fails at launch: `simctl launch` reports "Process failed to launch", and `simctl spawn` reports "Security policy issue" (SimXPC code 163). This was tried with `keychain-access-groups` alone, with `application-identifier` alone, and with `get-task-allow` alone, and with a self-signed identity in a throwaway keychain. The message is the library's own, and it names the fix.
- **Crate tests on the simulator.** `tools/ios-test/run.sh` builds `tests/ios_keychain.rs` for `aarch64-apple-ios-sim` with embedded `application-identifier` and `keychain-access-groups` entitlements, then runs it with `simctl spawn`. The four tests pass in the `ios-keychain` CI job: write/update/delete, account-scoped `read_all`/`delete_all`, accessibility levels and a 1 MiB value.
- **Not verified on the simulator:** a successful Keychain write through the NSH demo/host app (it gets `ERR_SECURE_STORAGE_MISSING_ENTITLEMENT`), `biometryAny` prompts, and Face ID matching. A team-signed build would need an Apple Development identity, which this host does not provide to the agent without touching the login keychain.

## TypeScript package, host modules and examples

Written by the agent that builds the TypeScript package.

- **Backends are chosen by import, and passed as a factory.** `new SecureStorage({ backend: rustBackend, iOptions })` calls the factory with the platform options. The root `nsh-secure-storage` never imports a backend that needs a crate, so a bundle without the crate still builds.
- **The Rust wrapper is `nsh-secure-storage/rust`.** `nsh-secure-storage/native` is the crate's own `#[native_module]` specifier, so the TypeScript wrapper cannot take that name.
- **Calls take an object.** `write({ key, value })`, `read({ key })` and so on. Per-call platform options are not in the TypeScript API. The store takes them once. The crate's core takes per-call options, but its TSX class (`NativeSecureStorage`) does not expose them.
- **`useSecureValue` requires its store.** `useSecureValue(key, { storage })`. There is no implicit default store, because a default would hide which backend holds the data.
- **Listeners belong to the handle.** They hear the writes and deletes made through that `SecureStorage`, as the crate's `on_change` does. The same function registered twice counts once.
- **`readAll` returns an array of entries in key order**, as the crate does, not a map.
- **Slow reads are dropped by revision.** A read that a write or a `refresh()` overtakes drops its answer. The write's listener is what moves the value, so a slow read cannot overwrite a newer write.
- **Protected-data changes.** The crate exposes the current state, not an event. The Rust backend therefore throws `ERR_SECURE_STORAGE_NOT_AVAILABLE` from `onCupertinoProtectedDataAvailabilityChanged`. The memory store never changes. The host backend listens for `secureStorage.protectedDataChanged`, which the embedding host sends.
- **Errors keep their code, and drop the text.** A host's rejection carries `ERR_NSH_HOST_ERROR`, so the host puts the code first in its message (`ERR_SECURE_STORAGE_LOCKED: text`), and the TypeScript side keeps only the code. `ERR_ACCESS_DENIED`, `ERR_FEATURE_UNAVAILABLE_ON_PLATFORM` and `ETIMEDOUT` pass through unchanged.
- **The iOS host refuses options it does not build.** Access control flags, access groups and prompts other than `fail` or `skip` raise `ERR_SECURE_STORAGE_NOT_AVAILABLE`. Ignoring them would store the value with less protection than the caller asked for.
- **The file keychain path must be absolute.** A relative `keychainPath` resolves somewhere the library does not read back, and a path that does not exist can let a write go elsewhere. The demo's test uses an absolute path in the macOS temp folder.
- **Open on a developer's Mac:** the Rust store saved nothing through the TSX runner on a throwaway file keychain (`ERR_SECURE_STORAGE_BACKEND`), while the same calls passed in plain `cargo test` on the same file. The CI `runner test (macos, keychain app)` job passes on a fresh keychain; see `docs/platforms.md`.
