---
title: Rust & TSX API
summary: Public exports of nsh-secure-storage in both languages.
---

## Rust exports (`nsh_secure_storage`)

- **Store:** `SecureStorage` with `new`, `with_backend`, `memory`, `with_initial_values`, `write`, `read`, `contains_key`, `delete`, `read_all`, `delete_all`.
- **Listeners and protected data:** `register_listener`, `listener_count`, `unregister_all_listeners_for_key`, `unregister_all_listeners`, `is_protected_data_available`, `on_protected_data_change`, `Subscription`.
- **Reactive:** `use_secure_value`, `SecureValue`, `SecureValueState`.
- **Call options:** `CallOptions` and its aliases `ReadOptions`, `WriteOptions`, `ContainsKeyOptions`, `DeleteOptions`, `ReadAllOptions`, `DeleteAllOptions`.
- **Store options:** `SecureStorageOptions`, `PlatformOptions`, `IosOptions`, `MacOsOptions`, `AppleOptions`, `AndroidOptions`, `WindowsOptions`, `LinuxOptions`, `WebOptions`, `KeychainAccessibility`, `AccessControlFlag`, `AuthenticationUi`, `AndroidBiometricType`.
- **Errors:** `SecureStorageError` (`kind`, `code`, `message`, `key`, `status`), `ErrorKind`.
- **Backends:** `Backend`, `BackendFuture`, `MemoryBackend`. `LinuxBackend` and `WindowsBackend` exist outside wasm, `WebBackend` on wasm only.
- **TSX bridge:** `NativeSecureStorage`, `StoreOptions`, `StoredEntry`.

## TSX exports (`"nsh-secure-storage"`)

- **Store:** `SecureStorage` with `memory`, `write`, `read`, `containsKey`, `delete`, `readAll`, `deleteAll`, `registerListener`, `unregisterListener`, `unregisterAllListenersForKey`, `unregisterAllListeners`, `listenerCount`, `isCupertinoProtectedDataAvailable`, `onCupertinoProtectedDataAvailabilityChanged`. Types: `SecureStorageConfig`, `ValueListener`.
- **Reactive:** `useSecureValue`, `SecureValue`, `SecureValueState`, `UseSecureValueOptions`.
- **Options types:** `SecureStorageOptions`, `AppleOptions`, `IOSOptions`, `MacOSOptions`, `AndroidOptions`, `LinuxOptions`, `WindowsOptions`, `WebOptions`, `Accessibility`, `AccessControlFlag`.
- **Errors:** `SecureStorageError`, `SecureStorageErrorCode`, `storageError`, `asStorageError`, `checkKey`.
- **Backend types:** `BackendFactory`, `StorageBackend`, `StoredEntry`, `MemoryOptions`.

## Subpaths

- `nsh-secure-storage/rust`: `rustBackend`.
- `nsh-secure-storage/host`: `hostBackend`.
- `nsh-secure-storage/memory`: `memoryBackend`.

Sources: [tsx/index.ts](https://github.com/SuperNSH/secure-storage/blob/master/tsx/index.ts) and [src/lib.rs](https://github.com/SuperNSH/secure-storage/blob/master/src/lib.rs).
