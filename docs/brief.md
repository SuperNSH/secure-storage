# Brief

`nsh-secure-storage` is the Native Shell version of [`flutter_secure_storage`](https://github.com/juliansteenbakker/flutter_secure_storage) 11.2.0: one key-value API over each platform's own secret store, in Rust and TSX.

The product exists because the upstream package's design and bug reports show what a secure store must not do: lose data on a transient error, reset a key silently, return a value in an error, or let two first writes create two keys. `docs/upstream-triage.md` reads all 721 upstream issues and 578 pull requests, and `docs/requirements.md` turns what applies into numbered requirements with named tests.

## Scope

- One Rust crate, `nsh-secure-storage`, with a backend per platform behind one `Backend` trait.
- One TSX package with four imports: the store, the Rust backend, the host backend and the memory backend.
- Embedding hosts in Swift and Kotlin for signed TSX packages that have no Rust crate.
- Examples and test harnesses that run in CI, never on a developer's machine.

## Where the detail lives

- `docs/requirements.md`: what each upstream failure requires here, with the test that proves it.
- `docs/decisions.md`: the backend and API choices, and why.
- `docs/platforms.md`: what each platform protects, what survives uninstall, backup and transfer, and what has actually run.
- `docs/parity.md`: the upstream API mapped to this one.
- `docs/brief-*.md`: the original per-area build briefs, kept as research records.

## Constraints

- Values never appear in an error, a log or a `Debug` output.
- A transient failure never deletes or replaces data; only a permanent signal, and only when the caller opts in, may reset.
- The Rust and TypeScript APIs keep the same semantics.
- Tests use the memory backend, a throwaway keychain or a device made for testing. They never touch the user's own keychain or keyring.
