#![cfg(target_os = "windows")]

use std::future::Future;

use nsh_secure_storage::{
    PlatformOptions, ReadOptions, SecureStorage, SecureStorageOptions, WriteOptions,
};

fn block_on<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime for the blocking pool")
        .block_on(future)
}

fn storage(app: &str) -> SecureStorage {
    let mut platform = PlatformOptions::default();
    platform.windows.app_id = Some(app.to_owned());
    let mut options = SecureStorageOptions::default();
    options.platform = platform;
    SecureStorage::new(options)
}

#[test]
fn windows_credential_manager_round_trip() {
    if std::env::var_os("NSH_SECURE_STORAGE_WINDOWS_TESTS").is_none() {
        eprintln!("skipped: it writes to Credential Manager, so only CI runs it");
        return;
    }
    let app = format!("dev.supernsh.securestorage.test.{}", std::process::id());
    let store = storage(&app);
    let read = |key: &str| {
        block_on(storage(&app).read(key, &ReadOptions::default()))
            .expect("read")
            .map(|value| value.to_string())
    };
    block_on(store.write("token", Some("first"), &WriteOptions::default())).expect("write");
    block_on(store.write("other", Some(""), &WriteOptions::default())).expect("write");
    assert_eq!(read("token").as_deref(), Some("first"));
    let all = block_on(store.read_all(&Default::default())).expect("read_all");
    assert_eq!(all.len(), 2);
    assert_eq!(
        block_on(storage("dev.supernsh.another").read("token", &ReadOptions::default()))
            .expect("read")
            .map(|value| value.to_string()),
        None
    );
    block_on(store.delete("token", &Default::default())).expect("delete");
    assert_eq!(read("token"), None);
    block_on(store.delete_all(&Default::default())).expect("delete_all");
    assert_eq!(read("other"), None);
}
