# Platforms

What each platform's store protects, what survives uninstall, reinstall, backup and device transfer, the size limits, and what was run here. Plain statements only. Everything here is checked by reading the source and by the CI runs on GitHub Actions (this repo builds and tests there, not on a developer's machine). A claim that no run backs is marked unverified.

Status as of 2026-12-08. Upstream's issues that these rows answer are listed in [`upstream-triage.md`](upstream-triage.md) (R23).

## What was run here

| Platform | What was built | What was run | What was not run |
|---|---|---|---|
| macOS, Rust crate | `cargo test` for the crate, Apple backend on a file keychain | The crate's 1 MiB round trip (`large_value_round_trips_on_every_platform`) on a throwaway file keychain: passed. The TSX package's 22 tests on the memory and host backends: passed. The Rust store through the Native Shell runner on a GitHub macOS runner: passed (see below). | The same runner test on a developer's Mac: a save fails with `ERR_SECURE_STORAGE_BACKEND` on the throwaway keychain (see below). |
| iOS, Rust crate | `cargo test --target aarch64-apple-ios-sim --test ios_keychain` in the `ios-keychain` CI job | The four `tests/ios_keychain.rs` tests on a booted simulator with a throwaway entitlement: write/update/delete, account-scoped `read_all`/`delete_all`, accessibility levels and a 1 MiB value | A device run, and the `biometryAny` and Face ID prompts |
| iOS embedding host | `tools/ios-test/run.sh` typechecks it with NSH's Swift sources and builds a test program | Its Keychain calls, on a simulator | A host app run |
| Android embedding host | `tools/android-test/host.sh` compiles it with a test program | Its file and AndroidKeyStore code, on API 29 and 35 emulators | A host app run |
| Android, Rust crate | Store and biometric-prompt logic in `cargo test` on every host, against a fake Keystore that really seals with AES-GCM (`src/android/tests.rs`). `cargo clippy --target aarch64-linux-android` is a CI job | `tools/device-app` on API 29 and 35 emulators: round trip, and re-keying behind a screen-lock PIN | A device run, and biometrics |
| Linux | `cargo test` against `keyring-core`'s mock store on every host. The real Secret Service tests (`tests/linux_secret_service.rs`, `linux_locked_keyring.rs`, `linux_no_service.rs`) run in the CI `rust (ubuntu-latest)` job under `dbus-run-session` and gnome-keyring | Round trip, scoped `read_all` and `delete_all`, special characters, 1 MiB, a locked keyring and no service, on that runner | Other keyrings (KWallet, KeePassXC), and a Flatpak or Snap sandbox |
| Windows | `cargo test` in the CI `rust (windows-latest)` job | The mock-store tests, and a round trip through the real Credential Manager (`tests/windows_system.rs`) | A person's desktop session |
| Web | `cargo clippy --target wasm32-unknown-unknown` is a CI job. The browser app in `tools/web-app` | `nsh test --target web` on `tools/web-app`, in the CI job `runner test (web, headless Chrome)`: write, read, list, list with slow page timers, contains, delete, empty value, several writes at once, delete all, a NUL key, and a reload | Two tabs racing first writes, an insecure context, and the IndexedDB bytes read for plaintext: no test does these |

The TSX package's tests use a memory store and a fake host (the `secureStorage.*` handlers are written in the test). They prove the TypeScript behavior, not any platform's store.

## The Rust store through the runner on macOS

`nsh test` on the test app (`tools/keychain-app`) builds the crate into the runner and saves, reads and removes a value in a throwaway file keychain. On a developer's Mac that save failed with `ERR_SECURE_STORAGE_BACKEND`, and the cause was never found. The CI job `runner test (macos, keychain app)` makes a fresh keychain with `security create-keychain` and runs the same test on a GitHub macOS runner: it passes (run 44401010857, https://github.com/SuperNSH/secure-storage/actions/runs/44401010857). So the crate and the runner work together; the failure is specific to that developer's machine (its keychain setup or the old path), and is not reproduced. Not investigated further.

A related finding: with a keychain path that does not exist, the crate's write reported success and the read found nothing. The item may have been written somewhere else. Use only a keychain file that exists, and make it with `security create-keychain -p "" <absolute path>`.

## Apple: macOS and iOS (Keychain)

Items are generic passwords in the Keychain, filed under the store's account name (default `nsh_secure_storage`). The default accessibility is `unlockedThisDevice`.

- **Protects against:** other apps, which cannot read the item (the Keychain returns it only to the app that wrote it, or to the access group it names), and a copy of the device's storage taken while the device is locked. Each item is readable only at the accessibility level it was written with.
- **Does not protect against:** code running inside the app, a person who unlocks the device, or a jailbroken device.
- **Survives uninstall:** iOS Keychain items are not deleted with the app. Call `deleteAll()` before uninstalling if the data should go.
- **Survives reinstall:** yes, if the app is reinstalled on the same device, the items are still there.
- **Survives backup:** `unlocked`, `firstUnlock` and the other levels without `ThisDevice` follow an encrypted backup. The `ThisDeviceOnly` levels never do.
- **Survives device transfer:** only through an encrypted backup restore, and only for the levels above. `ThisDeviceOnly` items stay on the old device.
- **Sync:** only with `synchronizable: true`, which puts the item in iCloud Keychain.
- **Size limits:** a 1 MiB value round-trips on the file keychain (tested here). Larger values, and the Keychain's own item limit, were not measured.
- **Secure Enclave:** `use_secure_enclave` encrypts each value to a key held in the enclave. Without an enclave it returns `ERR_SECURE_STORAGE_NOT_AVAILABLE`.
- **macOS signing:** a process without the entitlement uses the login keychain, unless access control flags, a group or `login_keychain_fallback: false` ask for more. It then gets `ERR_SECURE_STORAGE_MISSING_ENTITLEMENT`.

## Apple embedding host (`native/ios/SecureStorageHost.swift`)

The same Keychain, used by a host app that embeds NSH. It implements the `secureStorage.*` handlers with Security calls.

- **Protects against:** as above.
- **Writes** update the item in place, and add it only when it is missing. A failed update never removes the item.
- **Options:** account or store name, access group, accessibility, `synchronizable`, access control flags, authentication UI and prompt text. `containsKey` and listing never prompt.
- **Setup:** call `SecureStorageHost.register(on:)` with the `NshAppView`. It also sends `secureStorage.protectedDataChanged`.
- **Survives uninstall, reinstall, backup and transfer:** as the Keychain row above.
- **Tested here:** CI only, on a simulator.

## Android embedding host (`native/android/SecureStorageHost.kt`)

Values are AES-256/GCM ciphertext, under a key in AndroidKeyStore that is created once and never leaves the device's key store. The ciphertext and its IV sit in one file in the app's `no_backup` folder, written whole through a temporary file, synced and renamed. A named store has its own file and still reads what earlier versions filed in the shared one. Call `register(view)` with the `NshView`. It refuses the biometric and StrongBox options.

- **Protects against:** other apps, and a copy of the app's files taken without the device's key. Without the key the ciphertext is useless.
- **Does not protect against:** code running inside the app, or a device whose key store is compromised.
- **Survives uninstall:** no. Uninstalling removes the file, and the key goes with the app's key entries.
- **Survives reinstall:** no. The key goes with the app, so values written before the reinstall are gone.
- **Survives backup and transfer:** no. The `no_backup` folder is excluded from Auto Backup and device transfer, so no ciphertext is restored without its key.
- **Failures:** a failed AES-GCM tag or an invalidated key is reported as `ERR_SECURE_STORAGE_CORRUPT` or `ERR_SECURE_STORAGE_KEY_INVALIDATED`, and the value is kept. The value is removed only when the caller set `aOptions.resetOnError: true`. The default is `false`.
- **Size limits:** not measured here.
- **Tested here:** CI only, on emulators. Not in a host app.

## Android, Rust crate

Values are AES-256-GCM ciphertext under one key per store in AndroidKeyStore (alias `nsh-secure-storage.<namespace>`, or a numbered one after its protection changed). The IV and ciphertext of each value sit in one JSON file in the app's `no_backup/nsh-secure-storage/` folder, written to a temporary file, synced and renamed. Each value is sealed with its store and key name as additional data, so an entry moved to another key fails its tag. All the AES runs in the Keystore through JNI.

- **Protects against:** other apps, and a copy of the app's files taken without the device's key.
- **Does not protect against:** code inside the app, or a compromised key store. `require_strong_box` puts the key in StrongBox, and a device without one gets `ERR_SECURE_STORAGE_NOT_AVAILABLE`.
- **Survives uninstall and reinstall:** no. The file and the key go with the app. A reinstall starts empty.
- **Survives backup and transfer:** no. `no_backup` is outside Auto Backup and device transfer, so ciphertext is never restored without its key. If a file somehow comes back without its key, reads return `ERR_SECURE_STORAGE_KEY_MISSING` with the key name, the file is kept, and no new key is made.
- **Errors:** a transient Keystore failure is `ERR_SECURE_STORAGE_BACKEND`, a locked keystore is `ERR_SECURE_STORAGE_LOCKED`, and neither replaces a key. Only `KeyPermanentlyInvalidatedException` or a failed AEAD tag is permanent, and only `reset_on_error: true` (default `false`) may then delete the file and key, once per call.
- **Size limits:** not measured on a device.
- **Biometrics.** The crate declares `USE_BIOMETRIC` through `[package.metadata.nsh.android]`; an app that packages the crate gets the permission. With `require_biometrics_per_operation` the store shows the system prompt before every read, write and delete (one prompt covers a whole `read_all`; `contains_key` never prompts). With `enforce_biometrics` it prompts when a call finds the key locked, then tries once more. The key stays usable for 5 seconds (per operation) or 30 seconds after a prompt, so this is a prompt on every call, not a cipher bound to each use. Turning protection or StrongBox on for a stored value re-encrypts every value under a new key, and a failure leaves the old ones as they were. A cancel, the negative button or a timeout is `ERR_SECURE_STORAGE_AUTH_CANCELLED`, a lockout is `ERR_SECURE_STORAGE_AUTH_FAILED`, and no sensor or enrollment is `ERR_SECURE_STORAGE_NOT_AVAILABLE`. An invalidated key reports `ERR_SECURE_STORAGE_KEY_INVALIDATED`, and `reset_on_error` recovers it. The prompt is `native/android/java/.../BiometricGate.java`, built into `native/android/classes.dex` by `build-dex.sh` and loaded through `InMemoryDexClassLoader`. Below API 30 the default type confirms with the screen lock (`KeyguardManager`), and `strongBiometricOnly` needs API 28.
- **Tested here:** the store logic and the prompt rules on any host, against a fake Keystore and a scripted prompt (`per_operation_biometric_prompts_every_call`, `biometric_cancel_resolves_once`, `invalidated_biometric_key_reports_then_recovers_on_opt_in` and others). CI runs the JNI Keystore on emulators, rebuilds the dex and fails if the checked-in one differs, and checks the demo APK's libraries for 16 KB alignment (R32). **Not run:** enrolled biometrics, and any real device. The Java side's one-outcome guard (first callback wins) has no test, since no Java test runner exists here.

## Linux

Each key is one Secret Service item through `keyring-core` and `zbus-secret-service-keyring-store`. The item's `service` attribute is `nsh-secure-storage/<app>/<account>` and its `username` is the key. Items that earlier versions filed under the account name alone are still read and are never deleted, because another app may own them. An unlock prompt left open for `prompt_timeout_ms` (2 minutes) returns `ERR_SECURE_STORAGE_LOCKED`. There is no libsecret schema or label to relabel, so upstream's relabel problem cannot arise.

- **Protects against:** other users, and a copy of the disk, while the keyring is locked. It needs a running Secret Service (for example gnome-keyring). Any process of the same user that can reach the unlocked service can read the items.
- **Failures:** a missing service, a locked keyring and a refused call each return a coded error, never an absent value. After a write the item is read back and compared. A store that keeps other bytes is retried once, then reported.
- **Survives uninstall:** yes, items remain until deleted. **Backup and sync:** depends on the keyring's own storage.
- **Size limits:** 1 MiB round-trips (tested on the CI runner).
- **Sandboxes:** a Flatpak app needs the `--talk-name=org.freedesktop.secrets` permission. This is untested.

## Windows

One AES-256 key per store sits in Credential Manager, through `keyring-core` and `windows-native-keyring-store`. Values are in one AES-256-GCM file per store under `%LOCALAPPDATA%`, in a folder named for the app, because Credential Manager limits value size. The app is the process's AppUserModelID (from `nsh.json`'s `id`), or `windows.app_id`, or else the NSH app id. `windows.reset_on_error` deletes the store when its key is lost. The file is written to a temporary file and renamed, a locked file is retried and then reported, and a failed write never truncates it.

- **Protects against:** other Windows users, and a copy of the values file without the Credential Manager key.
- **Does not protect against:** code running as the same user, which can read the key.
- **Survives uninstall:** Credential Manager entries and the values file stay until deleted. **Backup and transfer:** per machine, not synced.
- **Verified:** in CI on a Windows runner, the file logic on `keyring-core`'s mock store and a round trip through the real Credential Manager.

## Web

Values are AES-256-GCM sealed under one non-extractable WebCrypto key per store. The key and the values are kept in IndexedDB, not `localStorage`. Read this plainly: **the web has no real secret store. Any script that runs on the page can call the key to decrypt, though it cannot export it, and the browser may clear site storage at any time.** This protects the stored files, not the page.

- **Secure context:** the backend refuses to run without `crypto.subtle` or outside a secure context (HTTPS or localhost), with `ERR_SECURE_STORAGE_NOT_AVAILABLE`.
- **Damaged entries** return `ERR_SECURE_STORAGE_CORRUPT`. Entries whose key is gone return `ERR_SECURE_STORAGE_KEY_MISSING`, and no new key is made until `delete_all`.
- **First writes:** a new key is added with a check-and-store in one IndexedDB request, so two tabs cannot end with two keys.
- **`use_session_storage`** cannot hold for a key in IndexedDB, so it returns `ERR_SECURE_STORAGE_NOT_AVAILABLE`.
- **Survives:** a reload (tested in a browser). Clearing site data removes everything. Nothing is backed up or synced.
- **Not verified:** the two-tab race and the insecure-context error have no browser test.

## Requirement status (audit 2026-11-19)

Read from the source, not from earlier claims. "Test" is the named test of `docs/requirements.md`.

| Status | Requirements |
|---|---|
| Done, with a named test | R2, R3, R4, R7, R9, R10, R11, R12, R13, R14, R15, R16, R17, R18, R19, R20 (as `windows_file_is_written_atomically`), R21, R22, R23, R24, R25, R26, R28, R31 |
| Done in code, no browser test | R1, R29, R30 (web) |
| Done by design | R8: no libsecret schema or label exists, so `linux_schema_attribute_follows_relabel` has nothing to test. The locked, missing and refused cases are tested |
| Done on the host, not on a device | R5, R6 (per-operation), R27: the store's prompt rules are tested against a scripted prompt. The real `BiometricPrompt` and enrolled biometrics have not been run (needs an emulator or phone with enrolled biometrics) |
| Done by a CI step | R32: the `demo (android)` job reads every LOAD segment of the APK's libraries |

Gates are CI's. The macOS runner test (`nsh test` on `tools/keychain-app`, throwaway file keychain) passes on a GitHub macOS runner, so the earlier `ERR_SECURE_STORAGE_BACKEND` seen on a developer's machine is not reproduced there (see the open item above). The current gate results are the CI runs on `master` and on pull requests.

## Limits that apply everywhere

- Keys must not be empty and must not contain a NUL character.
- An empty string is a value, distinct from an absent key.
- Errors and logs carry the code and the key's name, never a value.
- A value is never written to disk outside the platform's store, unencrypted, on any platform.
