use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    future::Future,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicUsize, Ordering},
    },
};

use aes_gcm::{
    Aes256Gcm,
    aead::{Aead, KeyInit, Payload},
};
use zeroize::Zeroizing;

use super::{
    AndroidBackend, context, file,
    keystore::{Keystore, Policy, Protection, Sealed, VaultError},
};
use crate::{
    AndroidOptions, ReadOptions, SecureStorage, SecureStorageError, SecureStorageOptions,
    WriteOptions, options::PlatformOptions,
};

#[derive(Default)]
struct State {
    keys: BTreeMap<String, [u8; 32]>,
    protections: BTreeMap<String, Protection>,
    invalid: BTreeSet<String>,
    hidden: bool,
    fail_has_key: Option<VaultError>,
    fail_seal: Option<VaultError>,
    fail_open: Option<VaultError>,
    invalid_on_create: bool,
    fail_dir: bool,
    panic_on_seal: bool,
    created: usize,
    deleted: usize,
    nonce: u64,
    unlocked: bool,
    prompts: usize,
    outcomes: VecDeque<Result<(), VaultError>>,
}

struct Fake {
    dir: PathBuf,
    state: Mutex<State>,
}

impl Fake {
    fn new(dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            dir,
            state: Mutex::new(State::default()),
        })
    }

    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let mut state: MutexGuard<'_, State> = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f(&mut state)
    }
}

fn iv_for(counter: u64) -> [u8; 12] {
    let mut iv = [0_u8; 12];
    iv[4..].copy_from_slice(&counter.to_be_bytes());
    iv
}

impl Keystore for Fake {
    fn no_backup_dir(&self) -> Result<PathBuf, VaultError> {
        self.with(|s| {
            if s.fail_dir {
                Err(VaultError::Failed)
            } else {
                Ok(self.dir.clone())
            }
        })
    }

    fn has_key(&self, policy: &Policy) -> Result<bool, VaultError> {
        let alias = policy.alias();
        self.with(|s| {
            if let Some(error) = s.fail_has_key {
                return Err(error);
            }
            Ok(!s.hidden && s.keys.contains_key(&alias))
        })
    }

    fn create_key(&self, policy: &Policy) -> Result<(), VaultError> {
        if policy.strongbox {
            return Err(VaultError::NoStrongBox);
        }
        let alias = policy.alias();
        self.with(|s| {
            s.created += 1;
            let fill = u8::try_from(s.created).unwrap_or(u8::MAX);
            s.keys.insert(alias.clone(), [fill; 32]);
            s.protections.insert(alias.clone(), policy.protection());
            s.invalid.remove(&alias);
            if s.invalid_on_create {
                s.invalid.insert(alias);
            }
            Ok(())
        })
    }

    fn delete_key(&self, policy: &Policy) -> Result<(), VaultError> {
        let alias = policy.alias();
        self.with(|s| {
            if s.keys.remove(&alias).is_some() {
                s.deleted += 1;
            }
            s.invalid.remove(&alias);
            Ok(())
        })
    }

    fn protection(&self, policy: &Policy) -> Result<Protection, VaultError> {
        let alias = policy.alias();
        self.with(|s| s.protections.get(&alias).copied().ok_or(VaultError::Failed))
    }

    fn authenticate(&self, _policy: &Policy) -> Result<(), VaultError> {
        self.with(|s| {
            s.prompts += 1;
            let outcome = s.outcomes.pop_front().unwrap_or(Ok(()));
            if outcome.is_ok() {
                s.unlocked = true;
            }
            outcome
        })
    }

    fn seal(&self, policy: &Policy, aad: &[u8], plaintext: &[u8]) -> Result<Sealed, VaultError> {
        let alias = policy.alias();
        let (key, iv) = self.with(|s| {
            if s.panic_on_seal {
                panic!("the fake keystore panics on purpose");
            }
            if policy.user_auth && !s.unlocked {
                return Err(VaultError::Locked);
            }
            if let Some(error) = s.fail_seal {
                return Err(error);
            }
            if s.invalid.contains(&alias) {
                return Err(VaultError::Invalidated);
            }
            let key = *s.keys.get(&alias).ok_or(VaultError::Failed)?;
            s.nonce += 1;
            Ok((key, iv_for(s.nonce)))
        })?;
        let data = Aes256Gcm::new(&key.into())
            .encrypt(
                &iv.into(),
                Payload {
                    msg: plaintext,
                    aad,
                },
            )
            .map_err(|_| VaultError::Failed)?;
        Ok(Sealed {
            iv: iv.to_vec(),
            data,
        })
    }

    fn open(
        &self,
        policy: &Policy,
        aad: &[u8],
        sealed: &Sealed,
    ) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        let alias = policy.alias();
        let key = self.with(|s| {
            if policy.user_auth && !s.unlocked {
                return Err(VaultError::Locked);
            }
            if let Some(error) = s.fail_open {
                return Err(error);
            }
            if s.invalid.contains(&alias) {
                return Err(VaultError::Invalidated);
            }
            s.keys.get(&alias).copied().ok_or(VaultError::Failed)
        })?;
        let iv: [u8; 12] = sealed
            .iv
            .as_slice()
            .try_into()
            .map_err(|_| VaultError::Tag)?;
        let plain = Aes256Gcm::new(&key.into())
            .decrypt(
                &iv.into(),
                Payload {
                    msg: &sealed.data,
                    aad,
                },
            )
            .map_err(|_| VaultError::Tag)?;
        Ok(Zeroizing::new(plain))
    }
}

struct Harness {
    fake: Arc<Fake>,
    dir: PathBuf,
    reset_on_error: bool,
    enforce_biometrics: bool,
    per_operation: bool,
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

impl Harness {
    fn new(reset_on_error: bool) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("nsh-android-test-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a folder for the test");
        Self {
            fake: Fake::new(dir.clone()),
            dir,
            reset_on_error,
            enforce_biometrics: false,
            per_operation: false,
        }
    }

    fn enforced() -> Self {
        let mut harness = Self::new(false);
        harness.enforce_biometrics = true;
        harness
    }

    fn per_operation(reset_on_error: bool) -> Self {
        let mut harness = Self::new(reset_on_error);
        harness.per_operation = true;
        harness
    }

    fn script(&self, outcomes: impl IntoIterator<Item = Result<(), VaultError>>) {
        self.fake.with(|s| s.outcomes.extend(outcomes));
    }

    fn prompts(&self) -> usize {
        self.fake.with(|s| s.prompts)
    }

    fn relock(&self) {
        self.fake.with(|s| s.unlocked = false);
    }

    fn store(&self, namespace: Option<&str>) -> SecureStorage {
        let android = AndroidOptions {
            reset_on_error: self.reset_on_error,
            enforce_biometrics: self.enforce_biometrics,
            require_biometrics_per_operation: self.per_operation,
            storage_namespace: namespace.map(str::to_owned),
            ..AndroidOptions::default()
        };
        let platform = PlatformOptions {
            android,
            ..PlatformOptions::default()
        };
        SecureStorage::with_backend(
            Arc::new(AndroidBackend::with_keystore(self.fake.clone())),
            SecureStorageOptions { platform },
        )
    }

    fn s(&self) -> SecureStorage {
        self.store(None)
    }

    fn file(&self) -> PathBuf {
        file::path(&self.dir, "nsh_secure_storage")
    }

    fn alias(&self) -> String {
        Policy::from_options(&PlatformOptions::default()).alias()
    }

    fn invalidate(&self) {
        let alias = self.alias();
        self.fake.with(|s| {
            s.invalid.insert(alias);
        });
    }

    fn counts(&self) -> (usize, usize) {
        self.fake.with(|s| (s.created, s.deleted))
    }

    fn entries(&self) -> usize {
        file::load(&self.file()).expect("the file loads").len()
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn block_on<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime for the blocking pool")
        .block_on(future)
}

fn put(store: SecureStorage, key: &str, value: &str) -> Result<(), SecureStorageError> {
    block_on(store.write(key, Some(value), &WriteOptions::default()))
}

fn get(store: SecureStorage, key: &str) -> Result<Option<String>, SecureStorageError> {
    block_on(store.read(key, &ReadOptions::default()))
        .map(|value| value.map(|value| value.as_str().to_owned()))
}

fn holds(store: SecureStorage, key: &str, expected: Option<&str>) -> bool {
    get(store, key).expect("the read succeeds").as_deref() == expected
}

fn code(error: &SecureStorageError) -> &'static str {
    error.code()
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).expect("the folder reads").flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(files_under(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[test]
fn a_transient_keystore_error_never_replaces_the_key() {
    let h = Harness::new(true);
    put(h.s(), "token", "first").unwrap();
    h.fake.with(|s| s.fail_seal = Some(VaultError::Failed));
    assert_eq!(
        code(&put(h.s(), "token", "second").unwrap_err()),
        "ERR_SECURE_STORAGE_BACKEND"
    );
    h.fake.with(|s| {
        s.fail_seal = None;
        s.fail_has_key = Some(VaultError::Failed);
    });
    assert_eq!(
        code(&put(h.s(), "other", "x").unwrap_err()),
        "ERR_SECURE_STORAGE_BACKEND"
    );
    h.fake.with(|s| s.fail_has_key = None);
    assert_eq!(h.counts(), (1, 0));
    assert!(holds(h.s(), "token", Some("first")));
}

#[test]
fn a_locked_keystore_is_retryable() {
    let h = Harness::new(true);
    put(h.s(), "token", "first").unwrap();
    h.fake.with(|s| s.fail_open = Some(VaultError::Locked));
    let error = get(h.s(), "token").unwrap_err();
    assert_eq!(code(&error), "ERR_SECURE_STORAGE_LOCKED");
    assert_eq!(error.key(), Some("token"));
    assert_eq!(h.counts(), (1, 0));
    h.fake.with(|s| s.fail_open = None);
    assert!(holds(h.s(), "token", Some("first")));
    assert_eq!(h.entries(), 1);
}

#[test]
fn user_not_authenticated_is_locked_not_mismatch() {
    let h = Harness::new(true);
    put(h.s(), "token", "first").unwrap();
    h.fake.with(|s| s.fail_seal = Some(VaultError::Locked));
    assert_eq!(
        code(&put(h.s(), "token", "second").unwrap_err()),
        "ERR_SECURE_STORAGE_LOCKED"
    );
    assert_eq!(h.counts(), (1, 0));
    assert_eq!(h.entries(), 1);
}

#[test]
fn an_invalidated_key_has_a_code_and_keeps_the_file() {
    let h = Harness::new(false);
    put(h.s(), "token", "first").unwrap();
    h.invalidate();
    let error = get(h.s(), "token").unwrap_err();
    assert_eq!(code(&error), "ERR_SECURE_STORAGE_KEY_INVALIDATED");
    assert_eq!(error.key(), Some("token"));
    let error = put(h.s(), "token", "second").unwrap_err();
    assert_eq!(code(&error), "ERR_SECURE_STORAGE_KEY_INVALIDATED");
    assert!(h.file().exists());
    assert_eq!(h.entries(), 1);
    assert_eq!(h.counts(), (1, 0));
}

#[test]
fn reset_on_error_recovers_once_when_opted_in() {
    let h = Harness::new(true);
    put(h.s(), "token", "first").unwrap();
    h.invalidate();
    put(h.s(), "token", "second").unwrap();
    assert!(holds(h.s(), "token", Some("second")));
    assert_eq!(h.counts(), (2, 1));
    assert_eq!(h.entries(), 1);
}

#[test]
fn reset_on_error_runs_at_most_once() {
    let h = Harness::new(true);
    put(h.s(), "token", "first").unwrap();
    h.fake.with(|s| s.invalid_on_create = true);
    h.invalidate();
    let error = put(h.s(), "token", "second").unwrap_err();
    assert_eq!(code(&error), "ERR_SECURE_STORAGE_RESET_FAILED");
    assert_eq!(h.counts(), (2, 1));
}

#[test]
fn reset_on_error_defaults_to_false() {
    assert!(!AndroidOptions::default().reset_on_error);
    assert!(!Policy::from_options(&PlatformOptions::default()).reset_on_error);
}

#[test]
fn android_null_keystore_read_with_stored_data_keeps_key() {
    let h = Harness::new(true);
    put(h.s(), "token", "first").unwrap();
    h.fake.with(|s| s.hidden = true);
    assert_eq!(
        code(&get(h.s(), "token").unwrap_err()),
        "ERR_SECURE_STORAGE_KEY_MISSING"
    );
    assert_eq!(
        code(&put(h.s(), "token", "second").unwrap_err()),
        "ERR_SECURE_STORAGE_KEY_MISSING"
    );
    h.fake.with(|s| s.hidden = false);
    assert_eq!(h.counts(), (1, 0));
    assert!(holds(h.s(), "token", Some("first")));
}

#[test]
fn restored_ciphertext_without_key_is_kept_and_reported() {
    let h = Harness::new(true);
    put(h.s(), "token", "first").unwrap();
    h.fake.with(|s| s.keys.clear());
    let error = get(h.s(), "token").unwrap_err();
    assert_eq!(code(&error), "ERR_SECURE_STORAGE_KEY_MISSING");
    assert_eq!(error.key(), Some("token"));
    assert_eq!(
        code(&put(h.s(), "token", "second").unwrap_err()),
        "ERR_SECURE_STORAGE_KEY_MISSING"
    );
    assert!(h.file().exists());
    assert_eq!(h.entries(), 1);
    assert_eq!(h.counts(), (1, 0));
}

#[test]
fn ciphertext_moved_to_another_key_fails_its_tag() {
    let h = Harness::new(false);
    put(h.s(), "one", "secret-one").unwrap();
    let mut entries = file::load(&h.file()).unwrap();
    let moved = entries["one"].clone();
    entries.insert("two".to_owned(), moved);
    file::save(&h.file(), &entries).unwrap();
    let error = get(h.s(), "two").unwrap_err();
    assert_eq!(code(&error), "ERR_SECURE_STORAGE_CORRUPT");
    assert_eq!(error.key(), Some("two"));
    assert!(holds(h.s(), "one", Some("secret-one")));
    assert_eq!(h.counts(), (1, 0));
}

#[test]
fn file_written_atomically() {
    let h = Harness::new(false);
    put(h.s(), "token", "first").unwrap();
    let before = fs::read(h.file()).unwrap();
    h.fake.with(|s| s.fail_seal = Some(VaultError::Failed));
    assert_eq!(
        code(&put(h.s(), "token", "second").unwrap_err()),
        "ERR_SECURE_STORAGE_BACKEND"
    );
    assert!(fs::read(h.file()).unwrap() == before);
    h.fake.with(|s| s.fail_seal = None);
    put(h.s(), "token", "second").unwrap();
    assert!(holds(h.s(), "token", Some("second")));
    assert!(!h.file().with_extension("json.tmp").exists());
    let on_disk = fs::read(h.file()).unwrap();
    assert!(!contains(&on_disk, "second"));
    assert!(!contains(&on_disk, "first"));
}

#[test]
fn delete_all_touches_only_its_own_store() {
    let h = Harness::new(false);
    put(h.store(Some("a")), "k", "from-a").unwrap();
    put(h.store(Some("b")), "k", "from-b").unwrap();
    block_on(h.store(Some("a")).delete_all(&Default::default())).unwrap();
    assert!(holds(h.store(Some("a")), "k", None));
    assert!(holds(h.store(Some("b")), "k", Some("from-b")));
    let alias_b = Policy::from_options(&PlatformOptions {
        android: AndroidOptions {
            storage_namespace: Some("b".to_owned()),
            ..AndroidOptions::default()
        },
        ..PlatformOptions::default()
    })
    .alias();
    assert!(h.fake.with(|s| s.keys.contains_key(&alias_b)));
}

#[test]
fn store_names_isolate_data() {
    let h = Harness::new(false);
    put(h.store(Some("a")), "k", "from-a").unwrap();
    assert!(holds(h.store(Some("c")), "k", None));
    assert!(holds(h.s(), "k", None));
}

#[test]
fn reserved_key_characters_round_trip() {
    let h = Harness::new(false);
    let long = "k".repeat(300);
    let keys: [&str; 7] = ["a:b", "a/b", "a\\b", "..", "é漢", "🔐", long.as_str()];
    for (i, key) in keys.iter().enumerate() {
        put(h.s(), key, &format!("value-{i}")).unwrap();
    }
    for (i, key) in keys.iter().enumerate() {
        assert!(holds(h.s(), key, Some(&format!("value-{i}"))));
    }
    let all = block_on(h.s().read_all(&Default::default())).unwrap();
    assert_eq!(all.len(), keys.len());
    let files = files_under(&h.dir);
    assert_eq!(files.len(), 1);
    assert!(files[0].starts_with(h.dir.join("nsh-secure-storage")));
}

#[test]
fn large_value_round_trips() {
    let h = Harness::new(false);
    let big = "x".repeat(1 << 20);
    put(h.s(), "big", &big).unwrap();
    assert!(holds(h.s(), "big", Some(&big)));
}

#[test]
fn backend_load_failure_is_coded_error() {
    let h = Harness::new(true);
    h.fake.with(|s| s.fail_dir = true);
    let error = get(h.s(), "token").unwrap_err();
    assert_eq!(code(&error), "ERR_SECURE_STORAGE_BACKEND");
    h.fake.with(|s| s.fail_dir = false);
    put(h.s(), "token", "first").unwrap();
    h.fake.with(|s| s.panic_on_seal = true);
    assert_eq!(
        code(&put(h.s(), "token", "second").unwrap_err()),
        "ERR_SECURE_STORAGE_BACKEND"
    );
    h.fake.with(|s| s.panic_on_seal = false);
    assert!(holds(h.s(), "token", Some("first")));
}

#[test]
fn error_text_never_contains_the_value() {
    let h = Harness::new(false);
    put(h.s(), "token", "SECRET-VALUE-4242").unwrap();
    h.invalidate();
    let error = get(h.s(), "token").unwrap_err();
    let text = format!("{error} {error:?}");
    assert!(!text.contains("SECRET-VALUE-4242"));
    assert!(text.contains("token"));
}

#[test]
fn require_strong_box_without_strongbox_is_not_available() {
    let h = Harness::new(false);
    let android = AndroidOptions {
        require_strong_box: true,
        ..AndroidOptions::default()
    };
    let store = SecureStorage::with_backend(
        Arc::new(AndroidBackend::with_keystore(h.fake.clone())),
        SecureStorageOptions {
            platform: PlatformOptions {
                android,
                ..PlatformOptions::default()
            },
        },
    );
    let error = put(store, "token", "first").unwrap_err();
    assert_eq!(code(&error), "ERR_SECURE_STORAGE_NOT_AVAILABLE");
    assert_eq!(h.counts(), (0, 0));
    assert!(!h.file().exists());
}

#[test]
fn per_operation_biometric_prompts_every_call() {
    let h = Harness::per_operation(false);
    put(h.s(), "a", "1").unwrap();
    assert_eq!(h.prompts(), 1);
    assert!(holds(h.s(), "a", Some("1")));
    assert!(holds(h.s(), "a", Some("1")));
    assert_eq!(h.prompts(), 3);
    put(h.s(), "b", "2").unwrap();
    assert_eq!(h.prompts(), 4);
    assert_eq!(
        block_on(h.s().read_all(&Default::default())).unwrap().len(),
        2
    );
    assert!(block_on(h.s().contains_key("a", &Default::default())).unwrap());
    assert_eq!(h.prompts(), 5);
    block_on(h.s().delete("a", &Default::default())).unwrap();
    assert_eq!(h.prompts(), 6);
    block_on(h.s().delete("a", &Default::default())).unwrap();
    assert_eq!(h.prompts(), 6);
}

#[test]
fn an_unlocked_key_prompts_only_when_locked() {
    let h = Harness::enforced();
    put(h.s(), "a", "1").unwrap();
    assert_eq!(h.prompts(), 1);
    assert!(holds(h.s(), "a", Some("1")));
    assert_eq!(h.prompts(), 1);
    h.relock();
    assert!(holds(h.s(), "a", Some("1")));
    assert_eq!(h.prompts(), 2);
}

#[test]
fn a_key_without_user_authentication_never_prompts() {
    let h = Harness::new(false);
    put(h.s(), "a", "1").unwrap();
    h.fake.with(|s| s.fail_open = Some(VaultError::Locked));
    assert_eq!(
        code(&get(h.s(), "a").unwrap_err()),
        "ERR_SECURE_STORAGE_LOCKED"
    );
    assert_eq!(h.prompts(), 0);
}

#[test]
fn biometric_cancel_resolves_once() {
    let h = Harness::per_operation(true);
    h.script([Err(VaultError::Cancelled)]);
    let error = put(h.s(), "a", "1").unwrap_err();
    assert_eq!(code(&error), "ERR_SECURE_STORAGE_AUTH_CANCELLED");
    assert_eq!(h.prompts(), 1);
    assert!(!h.file().exists());
    assert_eq!(h.counts().1, 0);
    put(h.s(), "a", "1").unwrap();
    assert_eq!(h.prompts(), 2);
    h.script([Err(VaultError::Cancelled)]);
    assert_eq!(
        code(&get(h.s(), "a").unwrap_err()),
        "ERR_SECURE_STORAGE_AUTH_CANCELLED"
    );
    assert_eq!(h.prompts(), 3);
    assert_eq!(h.entries(), 1);
    assert!(holds(h.s(), "a", Some("1")));
}

#[test]
fn a_locked_key_cancelled_at_the_prompt_is_not_retried() {
    let h = Harness::enforced();
    h.script([Err(VaultError::Cancelled)]);
    assert_eq!(
        code(&put(h.s(), "a", "1").unwrap_err()),
        "ERR_SECURE_STORAGE_AUTH_CANCELLED"
    );
    assert_eq!(h.prompts(), 1);
}

#[test]
fn prompt_failures_have_their_own_codes() {
    let h = Harness::per_operation(false);
    h.script([Err(VaultError::AuthFailed), Err(VaultError::Unavailable)]);
    assert_eq!(
        code(&put(h.s(), "a", "1").unwrap_err()),
        "ERR_SECURE_STORAGE_AUTH_FAILED"
    );
    assert_eq!(
        code(&put(h.s(), "a", "1").unwrap_err()),
        "ERR_SECURE_STORAGE_NOT_AVAILABLE"
    );
    assert_eq!(h.counts().1, 0);
}

#[test]
fn invalidated_biometric_key_reports_then_recovers_on_opt_in() {
    let h = Harness::per_operation(false);
    put(h.s(), "a", "1").unwrap();
    h.invalidate();
    let error = get(h.s(), "a").unwrap_err();
    assert_eq!(code(&error), "ERR_SECURE_STORAGE_KEY_INVALIDATED");
    assert_eq!(error.key(), Some("a"));
    assert_eq!((h.entries(), h.counts()), (1, (1, 0)));

    let h = Harness::per_operation(true);
    put(h.s(), "a", "1").unwrap();
    h.invalidate();
    put(h.s(), "a", "2").unwrap();
    assert!(holds(h.s(), "a", Some("2")));
    assert_eq!(h.counts(), (2, 1));
    assert_eq!(h.prompts(), 4);
}

#[test]
fn android_context_pointer_validation_rejects_null_and_panics() {
    assert_eq!(
        context::resolve(std::ptr::null_mut),
        Err(VaultError::Failed)
    );
    assert_eq!(
        context::resolve(|| panic!("uninitialized android context")),
        Err(VaultError::Failed)
    );

    let mut slot = 1_u8;
    let raw = (&raw mut slot).cast::<std::ffi::c_void>();
    assert_eq!(context::resolve(|| raw).unwrap().as_ptr(), raw);
}

#[test]
fn uninitialized_ndk_context_returns_failed_without_panicking() {
    assert_eq!(context::vm_ptr(), Err(VaultError::Failed));
    assert_eq!(context::context_ptr(), Err(VaultError::Failed));
}

impl Harness {
    fn forget_the_record(&self) {
        let text = fs::read_to_string(self.file()).expect("the file reads");
        let mut json: serde_json::Value = serde_json::from_str(&text).expect("it is JSON");
        let fields = json.as_object_mut().expect("an object");
        fields.remove("protection");
        fields.remove("generation");
        assert_eq!(fields["version"], 1, "the old format");
        fs::write(self.file(), json.to_string()).expect("the old file is written");
    }

    fn keys(&self) -> Vec<(String, Protection)> {
        self.fake.with(|s| {
            s.keys
                .keys()
                .map(|alias| (alias.clone(), s.protections[alias]))
                .collect()
        })
    }
}

#[test]
fn turning_biometrics_on_moves_old_entries_to_a_protected_key() {
    let mut h = Harness::new(false);
    put(h.s(), "token", "first").unwrap();
    put(h.s(), "other", "second").unwrap();
    h.forget_the_record();
    assert_eq!(h.prompts(), 0);

    h.enforce_biometrics = true;
    assert!(holds(h.s(), "token", Some("first")));
    assert!(h.prompts() > 0, "the user is asked");
    let keys = h.keys();
    assert_eq!(keys.len(), 1, "the unprotected key is gone: {keys:?}");
    assert!(keys[0].1.auth);
    assert!(holds(h.s(), "other", Some("second")));
}

#[test]
fn a_write_applies_the_protection_to_entries_already_there() {
    let mut h = Harness::new(false);
    put(h.s(), "token", "first").unwrap();
    h.per_operation = true;
    put(h.s(), "new", "value").unwrap();
    assert!(h.keys()[0].1.per_operation);
    let before = h.prompts();
    assert!(holds(h.s(), "token", Some("first")));
    assert_eq!(h.prompts(), before + 1);
}

#[test]
fn a_cancelled_prompt_leaves_the_old_key_and_values() {
    let mut h = Harness::new(false);
    put(h.s(), "token", "first").unwrap();
    let before = fs::read(h.file()).unwrap();
    h.enforce_biometrics = true;
    h.script([Err(VaultError::Cancelled)]);
    assert_eq!(
        code(&get(h.s(), "token").unwrap_err()),
        "ERR_SECURE_STORAGE_AUTH_CANCELLED"
    );
    assert_eq!(fs::read(h.file()).unwrap(), before);
    assert_eq!(h.keys().len(), 1);
    h.enforce_biometrics = false;
    assert!(holds(h.s(), "token", Some("first")));
}

#[test]
fn turning_biometrics_off_asks_once_and_a_read_never_does_it() {
    let mut h = Harness::enforced();
    put(h.s(), "token", "first").unwrap();
    h.relock();
    h.enforce_biometrics = false;
    assert!(holds(h.s(), "token", Some("first")), "the key asks");
    assert!(h.keys()[0].1.auth, "a read keeps the protection");

    h.relock();
    let before = h.prompts();
    put(h.s(), "token", "second").unwrap();
    assert_eq!(h.prompts(), before + 1, "removing protection asks");
    assert!(!h.keys()[0].1.auth);
    h.relock();
    assert!(holds(h.s(), "token", Some("second")));
    assert_eq!(h.prompts(), before + 1);
}

#[test]
fn strongbox_that_the_device_lacks_is_an_error_not_a_silent_success() {
    let h = Harness::new(false);
    put(h.s(), "token", "first").unwrap();
    let platform = PlatformOptions {
        android: AndroidOptions {
            require_strong_box: true,
            ..AndroidOptions::default()
        },
        ..PlatformOptions::default()
    };
    let strong = SecureStorage::with_backend(
        Arc::new(AndroidBackend::with_keystore(h.fake.clone())),
        SecureStorageOptions { platform },
    );
    assert_eq!(
        code(&put(strong, "token", "second").unwrap_err()),
        "ERR_SECURE_STORAGE_NOT_AVAILABLE"
    );
    assert_eq!(
        code(&get(strong, "token").unwrap_err()),
        "ERR_SECURE_STORAGE_NOT_AVAILABLE"
    );
    assert!(holds(h.s(), "token", Some("first")));
}

#[test]
fn delete_all_after_a_key_change_leaves_no_key() {
    let mut h = Harness::new(false);
    put(h.s(), "token", "first").unwrap();
    h.enforce_biometrics = true;
    put(h.s(), "token", "second").unwrap();
    block_on(h.s().delete("token", &Default::default())).unwrap();
    put(h.s(), "token", "third").unwrap();
    assert_eq!(h.keys().len(), 1, "an empty store keeps its key");
    block_on(h.s().delete_all(&Default::default())).unwrap();
    assert!(h.keys().is_empty());
    assert!(!h.file().exists());
}
