# Goals

## Goals

1. **One API over every platform's secret store.** Keychain on Apple, AndroidKeyStore on Android, Credential Manager on Windows, Secret Service on Linux, WebCrypto and IndexedDB on the web. Status: implemented; `docs/platforms.md` says what has run.
2. **Rust and TSX behave the same.** Same operations, same ordering, same error codes. Status: tested in both, with the TSX suite on the memory and host backends.
3. **No silent data loss.** A transient error never deletes or replaces a key. A reset needs a permanent signal and an explicit option. Status: tested on Apple, Android and the core.
4. **Stable, coded failures.** Every failure has an `ERR_SECURE_STORAGE_*` code, and no message, log or `Debug` output carries a value. Status: tested.
5. **Predictable ordering.** Writes serialize, reads wait for earlier writes, and a slow read loses to a newer write. Status: tested in Rust and TSX.
6. **A small surface that a signed TSX package can use.** `hostBackend` over the documented `secureStorage.*` protocol, with no Rust crate. Status: tested against a fake host; the Swift and Kotlin hosts are compiled but not run in an app.
7. **CI is the only build.** Every platform is compiled in GitHub Actions; the demo is packaged for nine targets. Status: the workflows in `.github/workflows`.

## Non-goals

- New cryptography or a new secret-store format. The library reuses the platform's store or established crates.
- Migrating data from `flutter_secure_storage`. There is no legacy data for a new NSH app.
- Running real devices or emulators in CI. CI proves compilation, the host-side store logic and the test keychains; device runs are separate work.
- Hiding the web's limits. The web has no real secret store, and `docs/platforms.md` says so.
