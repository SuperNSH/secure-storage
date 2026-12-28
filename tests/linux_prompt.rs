#![cfg(target_os = "linux")]

use std::{
    future::Future,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use nsh_secure_storage::{
    LinuxBackend, PlatformOptions, ReadOptions, SecureStorage, SecureStorageOptions, WriteOptions,
};
use zbus::zvariant::ObjectPath;

static ASKED: AtomicBool = AtomicBool::new(false);

struct SilentPrompter;

#[zbus::interface(name = "org.gnome.keyring.internal.Prompter")]
impl SilentPrompter {
    fn begin_prompting(&self, _callback: ObjectPath<'_>) {
        ASKED.store(true, Ordering::SeqCst);
    }

    fn stop_prompting(&self, _callback: ObjectPath<'_>) {}
}

fn block_on<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime for the blocking pool")
        .block_on(future)
}

#[test]
fn linux_prompt_that_nobody_answers_ends_as_locked() {
    if std::env::var_os("NSH_SECURE_STORAGE_LINUX_TESTS").as_deref() != Some("1".as_ref()) {
        eprintln!("skipped: set NSH_SECURE_STORAGE_LINUX_TESTS=1 inside the Docker image");
        return;
    }
    let _prompter = zbus::blocking::connection::Builder::session()
        .expect("a session bus")
        .name("org.gnome.keyring.SystemPrompter")
        .expect("a bus name")
        .serve_at("/org/gnome/keyring/Prompter", SilentPrompter)
        .expect("an object")
        .build()
        .expect("the fake prompter starts");

    let mut platform = PlatformOptions::default();
    platform.linux.app_id = Some("com.example.test".to_owned());
    platform.linux.prompt_timeout_ms = 3_000;
    let mut options = SecureStorageOptions::default();
    options.platform = platform;
    let store = SecureStorage::with_backend(Arc::new(LinuxBackend::system()), options);
    block_on(store.write("k", Some("v"), &WriteOptions::default())).unwrap();

    let locked = Command::new("dbus-send")
        .args([
            "--session",
            "--print-reply",
            "--dest=org.freedesktop.secrets",
            "/org/freedesktop/secrets",
            "org.freedesktop.Secret.Service.Lock",
            "array:objpath:/org/freedesktop/secrets/collection/login",
        ])
        .status()
        .expect("dbus-send runs");
    assert!(locked.success(), "the collection is locked");

    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let storage = SecureStorage::with_backend(Arc::new(LinuxBackend::system()), {
            let mut platform = PlatformOptions::default();
            platform.linux.app_id = Some("com.example.test".to_owned());
            platform.linux.prompt_timeout_ms = 3_000;
            let mut options = SecureStorageOptions::default();
            options.platform = platform;
            options
        });
        let result = block_on(storage.read("k", &ReadOptions::default()));
        let _ = send.send(result.map(|_| ()).map_err(|error| error.code()));
    });
    let result = receive
        .recv_timeout(Duration::from_secs(60))
        .expect("the read ends although the prompt is never answered");
    assert_eq!(result, Err("ERR_SECURE_STORAGE_LOCKED"));
    assert!(
        ASKED.load(Ordering::SeqCst),
        "a prompt was really requested"
    );
}
