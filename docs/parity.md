# Parity with flutter_secure_storage

The reference is `flutter_secure_storage` 11.2.0. Names are upstream's, in camelCase in TSX and snake_case in Rust. `docs/upstream-triage.md` records which upstream issues and pull requests each difference answers.

## Operations

| Upstream | Here (TSX) | Here (Rust) | Notes |
|---|---|---|---|
| `read(key)` | `read({ key })` | `read(key, &ReadOptions)` | `null` / `None` when absent. |
| `write(key, value)` | `write({ key, value })` | `write(key, Some(value), &WriteOptions)` | A `null` value deletes the key, as upstream. |
| `delete(key)` | `delete({ key })` | `delete(key, &DeleteOptions)` | An absent key is not an error. |
| `deleteAll()` | `deleteAll()` | `delete_all(&DeleteAllOptions)` | Scoped to this store. |
| `readAll()` | `readAll()` | `read_all(&ReadAllOptions)` | Entries in key order. |
| `containsKey(key)` | `containsKey({ key })` | `contains_key(key, &ContainsKeyOptions)` | Does not open the value on Android. |
| `registerListener(key, listener)` | `registerListener({ key, listener })` | `register_listener(key, listener)` | Per handle, not global. Returns a stop. |
| `unregisterListener` | `unregisterListener({ key, listener })` | — | The returned stop ends one listener. |
| `unregisterAllListenersForKey` | `unregisterAllListenersForKey({ key })` | `unregister_all_listeners_for_key(key)` | |
| `unregisterAllListeners` | `unregisterAllListeners()` | `unregister_all_listeners()` | |
| `isCupertinoProtectedDataAvailable()` | `isCupertinoProtectedDataAvailable()` | `is_protected_data_available()` | Always `true` off iOS. |
| `onCupertinoProtectedDataAvailabilityChanged(listener)` | same | `on_protected_data_change(listener)` | The Rust backend has no event source, so the TSX Rust backend reports it as unavailable. |
| `setMockInitialValues(values)` | `SecureStorage.memory(values)` | `SecureStorage::with_initial_values(values)` | For tests. |

The TypeScript methods take one object, so options and keys cannot be confused. The crate takes per-call options, as upstream does.

## Additions here

- `useSecureValue(key, { storage })`: a reactive read with `value()`, `state()`, `error()` and `refresh()`. A binding wakes only for its own key, and a write during a slow read wins.
- `nsh-secure-storage/host`: a backend for signed TSX packages over the documented `secureStorage.*` protocol.
- `nsh-secure-storage/memory`: an explicit memory backend, so a bundle never pulls in a platform by accident.
- `SecureStorage` is a `Copy` handle in Rust. Two handles on one store share a lock.

## Deliberate differences

- `resetOnError` defaults to `false`, where upstream defaults to `true`. Silently deleting a user's data on a transient error is worse than reporting it.
- Android offers one cipher. Upstream's `keyCipherAlgorithm`, `storageCipherAlgorithm`, migration options, `preferencesKeyPrefix` and `migrateWithBackup` are not offered; a new NSH app has no legacy data to migrate.
- Web's `useSessionStorage` cannot apply to a key in IndexedDB, so it returns `ERR_SECURE_STORAGE_NOT_AVAILABLE` instead of silently changing the protection.
- On Apple, the embedding host refuses access-control flags, access groups and prompts it does not build, rather than ignoring them. The Rust crate implements them.
- Errors keep a stable code and the key's name, never a value. A host rejection puts the code first in its text (`ERR_SECURE_STORAGE_LOCKED: text`), and the TSX side drops the text.
