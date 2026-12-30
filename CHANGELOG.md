# Changelog

## [0.6.1] - 2026-12-30

- Require NSH 0.12.0.

## [0.6.0] - 2026-12-28

- **Breaking:** Linux files items per app. Old items are still read and never deleted, so other apps of this library can read them while `read_shared_items` is on.
- **Breaking:** Linux: an unanswered keyring prompt fails with `LOCKED` after 2 minutes. The write itself can still finish later.
- **Breaking:** macOS: a process without the data protection entitlement uses the login keychain. `loginKeychainFallback: false` restores the error, and `accessibility: "passcode"` never falls back.
- **Breaking:** web: a damaged entry is `CORRUPT` and a lost key is `KEY_MISSING`; both used to read as absent.
- **Breaking:** embedded iOS apps: `useSecureEnclave`, `shouldReturnPersistentReference`, `previousAccountName` and `previousGroupId` are `NOT_AVAILABLE` instead of being ignored.
- Apple: a write applies its access control, accessibility and `synchronizable` to an existing item. Creation date, modification date, persistent reference and Secure Enclave options work. In a macOS file keychain the system sets the modification date itself.
- Android: turning protection or StrongBox on re-encrypts stored values under a new key, and turning it off no longer sticks at `LOCKED`.
- Android: below API 30, `biometricOrDeviceCredential` confirms with the screen lock. `strongBiometricOnly` is `NOT_AVAILABLE` below API 28.
- Windows: `windows.reset_on_error` resets the store; the Android flag no longer applies there.
- TSX: store options reach every platform, `deleteAll` no longer reads first, and listeners hear null for every listened key.
- New: `storeName`, `lOptions`, `wOptions`, `webOptions` and the full Apple and Android options in TSX; `answer_host_call` for macOS, Windows and Linux embedders; `register` in the iOS and Android hosts; `protected_data_available`.
- Not tested: biometrics, and the macOS data protection keychain in a signed app.
- The iOS Keychain test passed locally in a simulator on 2026-12-28. On GitHub it reached its 30-minute limit while still building.

## [0.5.0] - 2026-12-27

- Require NSH 0.11.1.

## [0.4.1] - 2026-12-24

- Fix `read_all` (`readAll` in TSX) hanging on web when the second of its two IndexedDB requests finished before its handler was attached ([#7](https://github.com/SuperNSH/secure-storage/issues/7)). Thanks to @DMouayad for the report and the fix.
- Run the browser tests in `tools/web-app` in CI, in headless Chrome.

## [0.4.0] - 2026-12-24

- Require NSH 0.11.0.

## [0.3.2] - 2026-12-21

- Return `ERR_SECURE_STORAGE_BACKEND` instead of panicking when the Android `ndk-context` is not initialized. Thanks to @GrinZero for the patch and tests.
- Credit to @Yuze0101, whose PR was the first to raise the NSH 0.10 requirement that shipped in 0.3.0.

## [0.3.1] - 2026-12-21

- Fix every Android operation failing with `ERR_SECURE_STORAGE_BACKEND` on devices where `dlopen("libnativehelper.so")` is refused by the app linker namespace, such as Android 10 ([#4](https://github.com/SuperNSH/secure-storage/issues/4)).
- Take the `JavaVM` and the application `Context` from `ndk-context`, and drop the `libc` dependency and the hidden `ActivityThread.currentApplication()` call. Thanks to @DMouayad for the report and the verified patch.

## [0.3.0] - 2026-12-18

- Require NSH 0.10.0.

## [0.2.0] - 2026-12-09

- Require NSH 0.9.0 and use the root package layout; the Rust crate name and the TSX imports are unchanged.
- Export `asStorageError`, `checkKey` and `storageError` from `nsh-secure-storage`.
- Keep the Rust store's `ERR_SECURE_STORAGE_KEY_MISSING` and `ERR_SECURE_STORAGE_RESET_FAILED` codes in TSX instead of reporting them as `ERR_SECURE_STORAGE_BACKEND`.
- Apply the Rust backend's Apple options to iOS as well as macOS, and its Android `resetOnError` option through the TSX wrapper.
- Declare `USE_BIOMETRIC` and a default `NSFaceIDUsageDescription` for the biometric options.
- Refresh the checked-in Android biometric dex so the reproducibility check compares the current `d8` output.
- CI run [48423140071](https://github.com/SuperNSH/secure-storage/actions/runs/48423140071) passed every Linux, Windows, Android and web job; with GitHub's macOS runners unavailable, the macOS and iOS jobs' commands passed locally on 2026-12-09.

## [0.1.0] - 2026-11-24

- First release on crates.io.
