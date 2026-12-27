#![cfg(target_os = "macos")]

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Once,
};

use core_foundation::string::CFStringRef;
use core_foundation::{
    base::{CFType, CFTypeRef, TCFType},
    date::CFDate,
};
use nsh_secure_storage::{
    AccessControlFlag, AuthenticationUi, ErrorKind, KeychainAccessibility, MacOsOptions,
    PlatformOptions, ReadOptions, SecureStorage, SecureStorageOptions, WriteOptions,
};
use security_framework::{
    item::{ItemClass, ItemSearchOptions, Limit, SearchResult},
    os::macos::keychain::{CreateOptions, SecKeychain},
};

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecAttrCreationDate: CFStringRef;
}

fn no_dialogs() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let guard = SecKeychain::disable_user_interaction().expect("interaction can be turned off");
        std::mem::forget(guard);
        assert!(!SecKeychain::user_interaction_allowed().expect("interaction state is readable"));
    });
}

struct ScratchKeychain {
    path: PathBuf,
}

impl ScratchKeychain {
    fn create(name: &str) -> Self {
        no_dialogs();
        if let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) {
            for entry in entries.flatten() {
                let file = entry.file_name();
                let file = file.to_string_lossy();
                let own = format!("-{}.keychain-db", std::process::id());
                if file.starts_with("nsh-secure-storage-")
                    && file.ends_with(".keychain-db")
                    && !file.ends_with(&own)
                {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        let path = std::env::temp_dir().join(format!(
            "nsh-secure-storage-{name}-{}.keychain-db",
            std::process::id()
        ));
        CreateOptions::new()
            .password("throwaway-test-password")
            .create(&path)
            .expect("the throwaway keychain is created");
        Self { path }
    }
}

impl Drop for ScratchKeychain {
    fn drop(&mut self) {
        let _ = Command::new("security")
            .arg("delete-keychain")
            .arg(&self.path)
            .output();
        let _ = std::fs::remove_file(&self.path);
    }
}

fn options(keychain: &Path, service: &str) -> PlatformOptions {
    let mut platform = PlatformOptions::default();
    platform.macos = MacOsOptions::default();
    platform.macos.uses_data_protection_keychain = false;
    platform.macos.keychain_path = Some(keychain.to_path_buf());
    platform.macos.apple.account_name = service.to_owned();
    platform
}

fn store(keychain: &Path, service: &str) -> SecureStorage {
    SecureStorage::new(with_platform(options(keychain, service)))
}

fn with_platform(platform: PlatformOptions) -> SecureStorageOptions {
    let mut options = SecureStorageOptions::default();
    options.platform = platform;
    options
}

fn run<T>(future: impl std::future::Future<Output = T>) -> T {
    no_dialogs();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime for the blocking pool")
        .block_on(future)
}

fn read(storage: SecureStorage, key: &str) -> Option<String> {
    run(storage.read(key, &ReadOptions::default()))
        .unwrap()
        .map(|value| value.to_string())
}

fn write(storage: SecureStorage, key: &str, value: &str) {
    run(storage.write(key, Some(value), &WriteOptions::default())).unwrap();
}

#[test]
fn macos_keychain_round_trip() {
    let scratch = ScratchKeychain::create("round-trip");
    let storage = store(&scratch.path, "nss-round-trip");
    assert_eq!(read(storage, "token"), None);
    write(storage, "token", "first");
    assert_eq!(read(storage, "token").as_deref(), Some("first"));
    assert!(run(storage.contains_key("token", &Default::default())).unwrap());
    run(storage.delete("token", &Default::default())).unwrap();
    assert_eq!(read(storage, "token"), None);
    assert!(!run(storage.contains_key("token", &Default::default())).unwrap());
}

fn creation_date(keychain: &Path, service: &str, account: &str) -> f64 {
    let keychain = SecKeychain::open(keychain).expect("the throwaway keychain opens");
    let found = ItemSearchOptions::new()
        .class(ItemClass::generic_password())
        .keychains(&[keychain])
        .service(service)
        .account(account)
        .load_attributes(true)
        .limit(Limit::All)
        .search()
        .expect("the item is searched for");
    let [SearchResult::Dict(attributes)] = found.as_slice() else {
        panic!("exactly one item is expected");
    };
    let date = attributes
        // SAFETY: Security exports this constant once the framework is loaded.
        .find(unsafe { kSecAttrCreationDate } as *const std::ffi::c_void)
        .expect("the item has a creation date");
    // SAFETY: the keychain returns a CFDate for this attribute, and the dictionary keeps it alive.
    let date = unsafe { CFType::wrap_under_get_rule(*date as CFTypeRef) };
    date.downcast::<CFDate>()
        .expect("the creation date is a CFDate")
        .abs_time()
}

#[test]
fn apple_write_overwrites_without_delete() {
    let scratch = ScratchKeychain::create("update");
    let storage = store(&scratch.path, "nss-update");
    write(storage, "k", "one");
    let created = creation_date(&scratch.path, "nss-update", "k");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    write(storage, "k", "two");
    assert_eq!(read(storage, "k").as_deref(), Some("two"));
    assert_eq!(
        creation_date(&scratch.path, "nss-update", "k"),
        created,
        "an update must keep the item: a delete then add gives it a new creation date"
    );
    let all = run(storage.read_all(&Default::default())).unwrap();
    assert_eq!(all.len(), 1, "an update must not add a second item");
}

#[test]
fn apple_transient_failure_keeps_item() {
    let scratch = ScratchKeychain::create("transient");
    write(store(&scratch.path, "nss-transient"), "k", "keep-me");
    let mut platform = options(&scratch.path, "nss-transient");
    platform.macos.apple.authentication_ui = Some(AuthenticationUi::Fail);
    let guarded = SecureStorage::new(with_platform(platform));

    lock_keychain(&scratch.path);
    let read_error = run(guarded.read("k", &ReadOptions::default())).unwrap_err();
    assert_eq!(read_error.kind(), ErrorKind::Locked);
    assert!(run(guarded.write("k", Some("replaced"), &WriteOptions::default())).is_err());
    assert!(run(guarded.delete("k", &Default::default())).is_err());
    unlock_keychain(&scratch.path);

    assert_eq!(
        read(store(&scratch.path, "nss-transient"), "k").as_deref(),
        Some("keep-me"),
        "the failed write and delete left the item alone"
    );
}

fn lock_keychain(path: &Path) {
    let status = Command::new("security")
        .arg("lock-keychain")
        .arg(path)
        .status()
        .expect("the security tool runs");
    assert!(status.success(), "the throwaway keychain locks");
}

fn unlock_keychain(path: &Path) {
    let status = Command::new("security")
        .args(["unlock-keychain", "-p", "throwaway-test-password"])
        .arg(path)
        .status()
        .expect("the security tool runs");
    assert!(status.success(), "the throwaway keychain unlocks");
}

#[test]
fn macos_read_all_is_scoped_to_the_account_name() {
    let scratch = ScratchKeychain::create("scope");
    let mine = store(&scratch.path, "nss-scope-mine");
    let other = store(&scratch.path, "nss-scope-other");
    write(mine, "a", "1");
    write(mine, "b", "2");
    write(other, "x", "9");

    let listed = run(mine.read_all(&Default::default())).unwrap();
    let keys: Vec<&str> = listed.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        ["a", "b"],
        "read_all must list only this account name"
    );

    run(mine.delete_all(&Default::default())).unwrap();
    assert!(run(mine.read_all(&Default::default())).unwrap().is_empty());
    assert_eq!(
        read(other, "x").as_deref(),
        Some("9"),
        "delete_all must not touch another service"
    );
}

#[test]
fn apple_read_finds_item_written_with_other_accessibility() {
    let scratch = ScratchKeychain::create("accessibility");
    let mut written = options(&scratch.path, "nss-accessibility");
    written.macos.apple.accessibility = KeychainAccessibility::Unlocked;
    run(SecureStorage::new(with_platform(written)).write(
        "k",
        Some("found"),
        &WriteOptions::default(),
    ))
    .unwrap();

    let mut reading = options(&scratch.path, "nss-accessibility");
    reading.macos.apple.accessibility = KeychainAccessibility::FirstUnlockThisDevice;
    let found =
        run(SecureStorage::new(with_platform(reading)).read("k", &ReadOptions::default())).unwrap();
    assert_eq!(found.as_deref().map(String::as_str), Some("found"));
}

#[test]
fn large_value_round_trips_on_every_platform() {
    let scratch = ScratchKeychain::create("values");
    let storage = store(&scratch.path, "nss-values");
    let keys = [
        "with space",
        "slash/and\\back",
        "emoji-🔐",
        "quote\"and'apostrophe",
        "..",
        "colon:and;semi",
    ];
    for key in keys {
        write(storage, key, key);
    }
    for key in keys {
        assert_eq!(read(storage, key).as_deref(), Some(key));
    }
    let long_key = "k".repeat(300);
    write(storage, &long_key, "long-key");
    assert_eq!(read(storage, &long_key).as_deref(), Some("long-key"));
    write(storage, "empty", "");
    assert_eq!(read(storage, "empty").as_deref(), Some(""));
    let long = "y".repeat(1 << 20);
    write(storage, "long", &long);
    assert_eq!(read(storage, "long").as_deref(), Some(long.as_str()));
}

#[test]
fn apple_locked_device_returns_coded_error() {
    let scratch = ScratchKeychain::create("locked");
    let mut platform = options(&scratch.path, "nss-locked");
    platform.macos.apple.authentication_ui = Some(AuthenticationUi::Fail);
    let storage = SecureStorage::new(with_platform(platform));
    write(store(&scratch.path, "nss-locked"), "k", "secret-value");

    let status = Command::new("security")
        .arg("lock-keychain")
        .arg(&scratch.path)
        .status()
        .expect("the security tool runs");
    assert!(status.success(), "the throwaway keychain locks");

    let error = run(storage.read("k", &ReadOptions::default())).unwrap_err();
    assert_eq!(
        error.kind(),
        ErrorKind::Locked,
        "a locked keychain with no prompt allowed"
    );
    assert_eq!(error.code(), "ERR_SECURE_STORAGE_LOCKED");
    assert!(!format!("{error:?}").contains("secret-value"));
}

#[test]
fn macos_data_protection_without_entitlement_names_the_fix() {
    let mut platform = PlatformOptions::default();
    platform.macos.apple.account_name = "nss-entitlement".to_owned();
    platform.macos.login_keychain_fallback = false;
    let storage = SecureStorage::new(with_platform(platform));
    let error = run(storage.write("k", Some("v"), &WriteOptions::default())).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::MissingEntitlement);
    assert_eq!(error.status(), Some(-34018));
    assert!(error.message().contains("keychain-access-groups"));
}

#[test]
fn macos_access_control_is_refused_on_the_file_keychain() {
    let scratch = ScratchKeychain::create("access-control");
    let mut platform = options(&scratch.path, "nss-access-control");
    platform.macos.apple.access_control_flags = vec![AccessControlFlag::UserPresence];
    let storage = SecureStorage::new(with_platform(platform));
    let error = run(storage.write("guarded", Some("v"), &WriteOptions::default())).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotAvailable);
}

#[test]
fn store_names_isolate_data() {
    let scratch = ScratchKeychain::create("names");
    let first = store(&scratch.path, "nss-names-first");
    let second = store(&scratch.path, "nss-names-second");
    write(first, "same", "from-first");
    write(second, "same", "from-second");
    assert_eq!(read(first, "same").as_deref(), Some("from-first"));
    assert_eq!(read(second, "same").as_deref(), Some("from-second"));
}

#[test]
fn apple_default_accessibility_is_this_device_only() {
    assert_eq!(
        nsh_secure_storage::AppleOptions::default().accessibility,
        KeychainAccessibility::UnlockedThisDevice
    );
    assert_eq!(
        nsh_secure_storage::IosOptions::default()
            .apple
            .accessibility,
        KeychainAccessibility::UnlockedThisDevice
    );
}

#[test]
fn macos_delete_all_ignores_the_result_limit() {
    let scratch = ScratchKeychain::create("limit");
    let mut platform = options(&scratch.path, "nss-limit");
    platform.macos.apple.result_limit = Some(1);
    let limited = SecureStorage::new(with_platform(platform));
    let plain = store(&scratch.path, "nss-limit");
    for key in ["a", "b", "c"] {
        write(plain, key, key);
    }
    assert_eq!(
        run(limited.read_all(&Default::default())).unwrap().len(),
        1,
        "the limit still shortens read_all"
    );
    run(limited.delete_all(&Default::default())).unwrap();
    assert!(run(plain.read_all(&Default::default())).unwrap().is_empty());
}

#[test]
fn macos_a_keychain_file_that_does_not_exist_is_an_error() {
    let missing = std::env::temp_dir().join(format!(
        "nsh-secure-storage-missing-{}.keychain-db",
        std::process::id()
    ));
    let storage = store(&missing, "nss-missing");
    let error = run(storage.write("k", Some("v"), &WriteOptions::default())).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotAvailable);
    let error = run(storage.read("k", &ReadOptions::default())).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotAvailable);
}

#[test]
fn macos_a_keychain_path_with_the_data_protection_keychain_is_refused() {
    let scratch = ScratchKeychain::create("ignored-path");
    let mut platform = options(&scratch.path, "nss-ignored-path");
    platform.macos.uses_data_protection_keychain = true;
    let storage = SecureStorage::new(with_platform(platform));
    let error = run(storage.write("k", Some("v"), &WriteOptions::default())).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotAvailable);
}

#[test]
fn apple_creation_date_is_applied() {
    let scratch = ScratchKeychain::create("dates");
    let mut platform = options(&scratch.path, "nss-dates");
    platform.macos.apple.creation_date =
        Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000));
    let storage = SecureStorage::new(with_platform(platform));
    let apple_epoch = 978_307_200.0;
    let applied = |key: &str| {
        let found = creation_date(&scratch.path, "nss-dates", key);
        assert!(
            (found - (1_000_000_000.0 - apple_epoch)).abs() < 1.0,
            "{key}: {found}"
        );
    };
    write(storage, "added", "v");
    applied("added");
    write(store(&scratch.path, "nss-dates"), "updated", "one");
    write(storage, "updated", "two");
    applied("updated");
    assert_eq!(read(storage, "updated").as_deref(), Some("two"));
}

#[test]
fn apple_creation_date_is_applied_or_nothing_is_stored() {
    let scratch = ScratchKeychain::create("unset-date");
    let plain = store(&scratch.path, "nss-unset-date");
    write(plain, "kept", "old");
    let mut platform = options(&scratch.path, "nss-unset-date");
    platform.macos.apple.creation_date =
        Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(400_000_000_000));
    let storage = SecureStorage::new(with_platform(platform));
    for key in ["added", "kept"] {
        let error = run(storage.write(key, Some("new"), &WriteOptions::default())).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Backend, "{key}");
    }
    assert_eq!(
        read(plain, "added"),
        None,
        "a failed first write stores nothing"
    );
    assert!(!run(plain.contains_key("added", &Default::default())).unwrap());
    assert_eq!(read(plain, "kept").as_deref(), Some("old"));
}

#[test]
fn apple_persistent_reference_is_returned_when_asked_for() {
    let scratch = ScratchKeychain::create("reference");
    write(store(&scratch.path, "nss-reference"), "k", "the-value");
    let mut platform = options(&scratch.path, "nss-reference");
    platform.macos.apple.should_return_persistent_reference = Some(true);
    let storage = SecureStorage::new(with_platform(platform));
    let reference = read(storage, "k").expect("a reference");
    assert_ne!(reference, "the-value");
    assert!(
        reference
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c)),
        "the reference is base64"
    );
}

#[test]
fn apple_items_under_a_previous_name_are_read_and_deleted() {
    let scratch = ScratchKeychain::create("previous");
    let old = store(&scratch.path, "nss-previous-old");
    write(old, "kept", "old value");
    write(old, "token", "old token");
    let mut platform = options(&scratch.path, "nss-previous-new");
    platform.macos.apple.previous_account_name = Some("nss-previous-old".to_owned());
    let new = SecureStorage::new(with_platform(platform));
    assert_eq!(read(new, "token").as_deref(), Some("old token"));
    write(new, "token", "new token");
    assert_eq!(read(new, "token").as_deref(), Some("new token"));
    assert_eq!(run(new.read_all(&Default::default())).unwrap().len(), 2);
    assert_eq!(read(old, "kept").as_deref(), Some("old value"));
    run(new.delete("token", &Default::default())).unwrap();
    assert_eq!(read(new, "token"), None, "the old copy does not come back");
    run(new.delete_all(&Default::default())).unwrap();
    assert!(run(new.read_all(&Default::default())).unwrap().is_empty());
}

#[test]
fn macos_secure_enclave_is_refused_on_the_file_keychain() {
    let scratch = ScratchKeychain::create("enclave");
    let mut platform = options(&scratch.path, "nss-enclave");
    platform.macos.apple.use_secure_enclave = true;
    let storage = SecureStorage::new(with_platform(platform));
    let error = run(storage.write("k", Some("v"), &WriteOptions::default())).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotAvailable);
}

#[test]
fn macos_unsigned_processes_use_the_login_keychain() {
    if std::env::var_os("NSH_SECURE_STORAGE_DEFAULT_KEYCHAIN_TESTS").is_none() {
        eprintln!("skipped: needs a throwaway default keychain, which CI sets up");
        return;
    }
    no_dialogs();
    let mut platform = PlatformOptions::default();
    platform.macos.app_id = Some("dev.supernsh.secure-storage-test".to_owned());
    platform.macos.apple.account_name = format!("nss-fallback-{}", std::process::id());
    let storage = SecureStorage::new(with_platform(platform.clone()));
    write(storage, "token", "first");
    write(storage, "token", "second");
    assert_eq!(read(storage, "token").as_deref(), Some("second"));
    assert!(run(storage.contains_key("token", &Default::default())).unwrap());
    assert_eq!(run(storage.read_all(&Default::default())).unwrap().len(), 1);

    let mut other = platform.clone();
    other.macos.app_id = Some("dev.supernsh.another-app".to_owned());
    assert_eq!(
        read(SecureStorage::new(with_platform(other)), "token"),
        None
    );

    run(storage.delete("token", &Default::default())).unwrap();
    assert_eq!(read(storage, "token"), None);
    write(storage, "token", "third");
    run(storage.delete_all(&Default::default())).unwrap();
    assert_eq!(read(storage, "token"), None);
}
