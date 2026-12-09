# Changelog

## [Unreleased]

- Require NSH 0.9.0.
- Require NSH 0.8.1 and use the root package layout; the Rust crate name and the TSX imports are unchanged.
- Export `asStorageError`, `checkKey` and `storageError` from `nsh-secure-storage`.
- Keep the Rust store's `ERR_SECURE_STORAGE_KEY_MISSING` and `ERR_SECURE_STORAGE_RESET_FAILED` codes in TSX instead of reporting them as `ERR_SECURE_STORAGE_BACKEND`.
- Apply the Rust backend's Apple options to iOS as well as macOS, and its Android `resetOnError` option through the TSX wrapper.
- Declare `USE_BIOMETRIC` and a default `NSFaceIDUsageDescription` for the biometric options.
- Refresh the checked-in Android biometric dex so the reproducibility check compares the current `d8` output.

## [0.1.0] - 2026-11-24

- First release on crates.io.
