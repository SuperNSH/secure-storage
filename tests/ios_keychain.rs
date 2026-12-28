#![cfg(target_os = "ios")]

use std::{future::Future, ptr};

use core_foundation::{
    base::{CFType, CFTypeRef, TCFType},
    boolean::CFBoolean,
    dictionary::{CFDictionary, CFMutableDictionary},
    number::CFNumber,
    string::{CFString, CFStringRef},
};
use nsh_secure_storage::{
    AccessControlFlag, DeleteAllOptions, DeleteOptions, ErrorKind, KeychainAccessibility,
    PlatformOptions, ReadAllOptions, ReadOptions, SecureStorage, SecureStorageOptions,
    WriteOptions,
};
use security_framework_sys::{
    item::{
        kSecAttrAccessControl, kSecAttrAccount, kSecAttrService, kSecAttrSynchronizable,
        kSecAttrSynchronizableAny, kSecClass, kSecClassGenericPassword, kSecReturnAttributes,
    },
    keychain_item::SecItemCopyMatching,
};

fn run<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime for the blocking pool")
        .block_on(future)
}

fn storage_at(account: &str, accessibility: KeychainAccessibility) -> SecureStorage {
    let mut platform = PlatformOptions::default();
    platform.ios.apple.account_name = account.to_owned();
    platform.ios.apple.accessibility = accessibility;
    let mut options = SecureStorageOptions::default();
    options.platform = platform;
    SecureStorage::new(options)
}

fn storage(account: &str) -> SecureStorage {
    storage_at(account, KeychainAccessibility::UnlockedThisDevice)
}

fn clean(storage: SecureStorage) {
    run(storage.delete_all(&DeleteAllOptions::default())).expect("delete_all");
}

#[test]
fn ios_write_read_update_delete() {
    let store = storage("nsh-ios-round-trip");
    clean(store);
    let write = WriteOptions::default();
    let read = ReadOptions::default();
    run(store.write("k", Some("first"), &write)).expect("write");
    assert_eq!(
        run(store.read("k", &read))
            .expect("read")
            .as_deref()
            .map(String::as_str),
        Some("first")
    );
    run(store.write("k", Some("second"), &write)).expect("update");
    assert_eq!(
        run(store.read("k", &read))
            .expect("read")
            .as_deref()
            .map(String::as_str),
        Some("second")
    );
    assert!(run(store.contains_key("k", &Default::default())).expect("contains"));
    run(store.delete("k", &DeleteOptions::default())).expect("delete");
    assert!(run(store.read("k", &read)).expect("read").is_none());
    assert!(!run(store.contains_key("k", &Default::default())).expect("contains"));
}

#[test]
fn ios_read_all_and_delete_all_stay_in_their_account() {
    let (mine, other) = (storage("nsh-ios-mine"), storage("nsh-ios-other"));
    clean(mine);
    clean(other);
    let write = WriteOptions::default();
    run(mine.write("a", Some("1"), &write)).expect("write");
    run(mine.write("b/ü é", Some(""), &write)).expect("write");
    run(other.write("c", Some("3"), &write)).expect("write");
    let read = ReadAllOptions::default();
    let all = run(mine.read_all(&read)).expect("read_all");
    assert_eq!(all.len(), 2);
    assert_eq!(
        all.get("b/ü é").map(|v| v.as_str()),
        Some(""),
        "an empty string is a value"
    );
    run(mine.delete_all(&DeleteAllOptions::default())).expect("delete_all");
    assert!(run(mine.read_all(&read)).expect("read_all").is_empty());
    assert_eq!(run(other.read_all(&read)).expect("read_all").len(), 1);
    clean(other);
}

#[test]
fn ios_finds_an_item_across_accessibility_levels() {
    let first = storage_at("nsh-ios-levels", KeychainAccessibility::Unlocked);
    let other = storage_at(
        "nsh-ios-levels",
        KeychainAccessibility::FirstUnlockThisDevice,
    );
    clean(first);
    run(first.write("k", Some("v"), &WriteOptions::default())).expect("write");
    let found = run(other.read("k", &ReadOptions::default())).expect("read");
    assert_eq!(found.as_deref().map(String::as_str), Some("v"));
    clean(first);
}

#[test]
fn ios_long_value_round_trips() {
    let store = storage("nsh-ios-long");
    clean(store);
    let value = "x".repeat(1024 * 1024);
    run(store.write("k", Some(&value), &WriteOptions::default())).expect("write");
    let got = run(store.read("k", &ReadOptions::default()))
        .expect("read")
        .expect("a value");
    assert_eq!(got.len(), value.len());
    clean(store);
}

fn security_constant(value: CFStringRef) -> CFString {
    // SAFETY: Security's constants live as long as the process.
    unsafe { CFString::wrap_under_get_rule(value) }
}

fn attributes(service: &str, account: &str) -> CFDictionary<CFString, CFType> {
    // SAFETY: Security exports these constants once the framework is loaded.
    let (class, generic, name, user, sync, any, wanted) = unsafe {
        (
            kSecClass,
            kSecClassGenericPassword,
            kSecAttrService,
            kSecAttrAccount,
            kSecAttrSynchronizable,
            kSecAttrSynchronizableAny,
            kSecReturnAttributes,
        )
    };
    let mut query = CFMutableDictionary::<CFString, CFType>::new();
    query.set(
        security_constant(class),
        security_constant(generic).into_CFType(),
    );
    query.set(
        security_constant(name),
        CFString::new(service).into_CFType(),
    );
    query.set(
        security_constant(user),
        CFString::new(account).into_CFType(),
    );
    query.set(
        security_constant(sync),
        security_constant(any).into_CFType(),
    );
    query.set(
        security_constant(wanted),
        CFBoolean::true_value().into_CFType(),
    );
    let mut found: CFTypeRef = ptr::null();
    // SAFETY: the query is a live dictionary, and `found` is a slot for the result.
    let status = unsafe { SecItemCopyMatching(query.as_concrete_TypeRef() as _, &mut found) };
    assert_eq!(status, 0, "the item is found");
    // SAFETY: a successful query for one item's attributes returns a retained dictionary.
    unsafe { CFDictionary::wrap_under_create_rule(found as _) }
}

fn synchronized(service: &str, account: &str) -> bool {
    // SAFETY: Security exports this constant once the framework is loaded.
    let name = security_constant(unsafe { kSecAttrSynchronizable });
    attributes(service, account)
        .find(&name)
        .and_then(|value| value.downcast::<CFNumber>())
        .and_then(|value| value.to_i64())
        .is_some_and(|value| value != 0)
}

#[test]
fn ios_write_applies_a_new_synchronizable_setting_to_an_old_item() {
    let service = "nsh-ios-sync-change";
    let before = storage_at(service, KeychainAccessibility::FirstUnlock);
    clean(before);
    run(before.write("k", Some("v"), &WriteOptions::default())).expect("write");
    assert!(!synchronized(service, "k"));
    let mut platform = PlatformOptions::default();
    platform.ios.apple.account_name = service.to_owned();
    platform.ios.apple.accessibility = KeychainAccessibility::FirstUnlock;
    platform.ios.apple.synchronizable = true;
    let mut options = SecureStorageOptions::default();
    options.platform = platform;
    let synced = SecureStorage::new(options);
    run(synced.write("k", Some("w"), &WriteOptions::default())).expect("update");
    assert!(synchronized(service, "k"), "the old item now synchronizes");
    run(before.write("k", Some("x"), &WriteOptions::default())).expect("update");
    assert!(!synchronized(service, "k"), "and can stop again");
    assert_eq!(
        run(before.read_all(&Default::default()))
            .expect("read_all")
            .len(),
        1
    );
    clean(before);
}

#[test]
fn ios_write_adds_access_control_to_an_old_item() {
    let service = "nsh-ios-protect";
    let plain = storage(service);
    clean(plain);
    run(plain.write("k", Some("v"), &WriteOptions::default())).expect("write");
    // SAFETY: Security exports this constant once the framework is loaded.
    let name = security_constant(unsafe { kSecAttrAccessControl });
    let before = attributes(service, "k")
        .find(&name)
        .map(|value| value.clone());
    let mut platform = PlatformOptions::default();
    platform.ios.apple.account_name = service.to_owned();
    platform.ios.apple.access_control_flags = vec![AccessControlFlag::UserPresence];
    let mut options = SecureStorageOptions::default();
    options.platform = platform;
    let guarded = SecureStorage::new(options);
    run(guarded.write("k", Some("w"), &WriteOptions::default())).expect("update");
    let after = attributes(service, "k")
        .find(&name)
        .map(|value| value.clone());
    assert_ne!(before, after, "the item's access control changed");
    clean(plain);
}

#[test]
fn ios_protected_data_is_available_off_the_main_thread() {
    let store = storage("nsh-ios-protected");
    assert!(store.is_protected_data_available());
    assert!(run(store.protected_data_available()));
}

#[test]
fn ios_items_under_a_previous_name_are_read() {
    let old = storage("nsh-ios-previous-old");
    clean(old);
    run(old.write("k", Some("old"), &WriteOptions::default())).expect("write");
    let mut platform = PlatformOptions::default();
    platform.ios.apple.account_name = "nsh-ios-previous-new".to_owned();
    platform.ios.apple.previous_account_name = Some("nsh-ios-previous-old".to_owned());
    let mut options = SecureStorageOptions::default();
    options.platform = platform;
    let new = SecureStorage::new(options);
    let found = run(new.read("k", &ReadOptions::default())).expect("read");
    assert_eq!(found.as_deref().map(String::as_str), Some("old"));
    clean(new);
    assert!(
        run(old.read("k", &ReadOptions::default()))
            .expect("read")
            .is_none()
    );
}

#[test]
fn ios_secure_enclave_round_trips_or_says_it_is_not_available() {
    let service = "nsh-ios-enclave";
    let plain = storage(service);
    clean(plain);
    let mut platform = PlatformOptions::default();
    platform.ios.apple.account_name = service.to_owned();
    platform.ios.apple.use_secure_enclave = true;
    let mut options = SecureStorageOptions::default();
    options.platform = platform;
    let enclave = SecureStorage::new(options);
    match run(enclave.write("k", Some("sealed"), &WriteOptions::default())) {
        Ok(()) => {
            eprintln!("this simulator has a Secure Enclave");
            for store in [enclave, plain] {
                let found = run(store.read("k", &ReadOptions::default())).expect("read");
                assert_eq!(found.as_deref().map(String::as_str), Some("sealed"));
            }
            clean(plain);
        }
        Err(error) => {
            eprintln!("no Secure Enclave here: {error}");
            assert_eq!(error.kind(), ErrorKind::NotAvailable, "{error}");
        }
    }
}
