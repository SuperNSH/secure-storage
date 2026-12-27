#![cfg(target_os = "linux")]

use std::{
    future::Future,
    io::Write as _,
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::Duration,
};

use nsh_secure_storage::{
    LinuxBackend, PlatformOptions, ReadOptions, SecureStorage, SecureStorageOptions, WriteOptions,
};

fn block_on<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime for the blocking pool")
        .block_on(future)
}

fn restart_daemon() {
    let killed = Command::new("pkill")
        .args(["-f", "gnome-keyring-daemon"])
        .status()
        .expect("pkill runs");
    assert!(killed.success(), "a daemon was running");
    thread::sleep(Duration::from_secs(1));
    let password = std::env::var("KEYRING_PASSWORD").expect("the throwaway password");
    let mut daemon = Command::new("gnome-keyring-daemon")
        .args(["--unlock", "--components=secrets"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("the daemon starts");
    daemon
        .stdin
        .take()
        .expect("a pipe")
        .write_all(password.as_bytes())
        .expect("the password is sent");
    daemon.wait().expect("the daemon detaches");
    thread::sleep(Duration::from_secs(1));
}

#[test]
fn linux_restart_of_the_keyring_daemon_is_survived() {
    if std::env::var_os("NSH_SECURE_STORAGE_LINUX_TESTS").as_deref() != Some("1".as_ref()) {
        eprintln!("skipped: set NSH_SECURE_STORAGE_LINUX_TESTS=1 inside the Docker image");
        return;
    }
    let mut platform = PlatformOptions::default();
    platform.linux.app_id = Some("com.example.test".to_owned());
    platform.linux.account_name = format!("nsh-test-restart-{}", std::process::id());
    let mut options = SecureStorageOptions::default();
    options.platform = platform;
    let store = SecureStorage::with_backend(Arc::new(LinuxBackend::system()), options);
    block_on(store.write("k", Some("v"), &WriteOptions::default())).unwrap();
    restart_daemon();
    let value = block_on(store.read("k", &ReadOptions::default()))
        .expect("the store reconnects")
        .map(|value| value.to_string());
    assert_eq!(value.as_deref(), Some("v"));
    block_on(store.delete_all(&Default::default())).unwrap();
}
