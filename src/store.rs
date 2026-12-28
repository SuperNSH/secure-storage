use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    panic::AssertUnwindSafe,
    rc::Rc,
    sync::{Arc, Mutex, OnceLock, Weak},
    task::Poll,
};

use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use zeroize::Zeroizing;

use crate::{
    backend::{Backend, BackendFuture},
    error::{ErrorKind, SecureStorageError},
    options::{
        CallOptions, ContainsKeyOptions, DeleteAllOptions, DeleteOptions, PlatformOptions,
        ReadAllOptions, ReadOptions, SecureStorageOptions, WriteOptions,
    },
};

#[derive(Clone, Copy)]
pub struct SecureStorage {
    surface: &'static Surface,
}

pub struct Subscription {
    stop: Option<Box<dyn FnOnce()>>,
}

impl Subscription {
    pub(crate) fn new(stop: impl FnOnce() + 'static) -> Self {
        Self {
            stop: Some(Box::new(stop)),
        }
    }

    pub fn stop(mut self) {
        if let Some(stop) = self.stop.take() {
            stop();
        }
    }
}

struct Surface {
    backend: Arc<dyn Backend>,
    defaults: PlatformOptions,
    listeners: RefCell<Vec<Listener>>,
    next_listener: Cell<u64>,
}

type ListenerCall = Rc<dyn Fn(Option<&str>)>;

#[derive(Clone)]
struct Listener {
    id: u64,
    key: String,
    call: ListenerCall,
}

impl SecureStorage {
    pub fn new(options: SecureStorageOptions) -> Self {
        Self::with_backend(platform_backend(), options)
    }

    pub fn with_backend(backend: Arc<dyn Backend>, options: SecureStorageOptions) -> Self {
        let surface = Box::leak(Box::new(Surface {
            backend,
            defaults: options.platform,
            listeners: RefCell::new(Vec::new()),
            next_listener: Cell::new(0),
        }));
        Self { surface }
    }

    pub fn memory() -> Self {
        Self::with_initial_values(BTreeMap::new())
    }

    pub fn with_initial_values(values: BTreeMap<String, String>) -> Self {
        let backend = crate::memory::MemoryBackend::with_initial_values(values);
        Self::with_backend(Arc::new(backend), SecureStorageOptions::default())
    }

    pub async fn write(
        self,
        key: &str,
        value: Option<&str>,
        options: &WriteOptions,
    ) -> Result<(), SecureStorageError> {
        check_key(key)?;
        let platform = self.resolve(options);
        match value {
            Some(value) => {
                let guard = self.lock(&platform).await;
                let backend = &*self.surface.backend;
                let stored = self
                    .with_reset(&platform, || backend.write(&platform, key, value))
                    .await
                    .map_err(|e| e.with_key(key));
                drop(guard);
                stored?;
                self.notify(key, Some(value));
                Ok(())
            }
            None => self.remove(key, &platform).await,
        }
    }

    pub async fn read(
        self,
        key: &str,
        options: &ReadOptions,
    ) -> Result<Option<Zeroizing<String>>, SecureStorageError> {
        check_key(key)?;
        let platform = self.resolve(options);
        self.wait_for_writes(&platform).await;
        let backend = &*self.surface.backend;
        self.with_reset(&platform, || backend.read(&platform, key))
            .await
            .map_err(|e| e.with_key(key))
    }

    pub async fn contains_key(
        self,
        key: &str,
        options: &ContainsKeyOptions,
    ) -> Result<bool, SecureStorageError> {
        check_key(key)?;
        let platform = self.resolve(options);
        self.wait_for_writes(&platform).await;
        let backend = &*self.surface.backend;
        self.with_reset(&platform, || backend.contains_key(&platform, key))
            .await
            .map_err(|e| e.with_key(key))
    }

    pub async fn delete(
        self,
        key: &str,
        options: &DeleteOptions,
    ) -> Result<(), SecureStorageError> {
        check_key(key)?;
        let platform = self.resolve(options);
        self.remove(key, &platform).await
    }

    pub async fn read_all(
        self,
        options: &ReadAllOptions,
    ) -> Result<BTreeMap<String, Zeroizing<String>>, SecureStorageError> {
        let platform = self.resolve(options);
        self.wait_for_writes(&platform).await;
        let backend = &*self.surface.backend;
        self.with_reset(&platform, || backend.read_all(&platform))
            .await
    }

    pub async fn delete_all(self, options: &DeleteAllOptions) -> Result<(), SecureStorageError> {
        let platform = self.resolve(options);
        let guard = self.lock(&platform).await;
        let removed = caught(self.surface.backend.delete_all(&platform)).await;
        drop(guard);
        removed?;
        for listener in self.listeners_snapshot() {
            (listener.call)(None);
        }
        Ok(())
    }

    pub fn register_listener(
        &self,
        key: &str,
        listener: impl Fn(Option<&str>) + 'static,
    ) -> Subscription {
        let surface = self.surface;
        let id = surface.next_listener.get();
        surface.next_listener.set(id + 1);
        surface.listeners.borrow_mut().push(Listener {
            id,
            key: key.to_owned(),
            call: Rc::new(listener),
        });
        Subscription::new(move || {
            surface.listeners.borrow_mut().retain(|l| l.id != id);
        })
    }

    pub fn listener_count(&self) -> usize {
        self.surface.listeners.borrow().len()
    }

    pub fn unregister_all_listeners_for_key(&self, key: &str) {
        self.surface.listeners.borrow_mut().retain(|l| l.key != key);
    }

    pub fn unregister_all_listeners(&self) {
        self.surface.listeners.borrow_mut().clear();
    }

    pub fn is_protected_data_available(&self) -> bool {
        self.surface.backend.is_protected_data_available()
    }

    pub async fn protected_data_available(self) -> bool {
        self.surface.backend.protected_data_available().await
    }

    pub fn on_protected_data_change(&self, listener: impl Fn(bool) + 'static) -> Subscription {
        let stop = self
            .surface
            .backend
            .on_protected_data_change(Rc::new(listener));
        Subscription::new(stop)
    }

    pub(crate) fn resolve(&self, call: &CallOptions) -> PlatformOptions {
        call.platform
            .clone()
            .unwrap_or_else(|| self.surface.defaults.clone())
    }

    fn listeners_snapshot(&self) -> Vec<Listener> {
        self.surface.listeners.borrow().clone()
    }

    fn notify(&self, key: &str, value: Option<&str>) {
        let matching: Vec<Listener> = self
            .listeners_snapshot()
            .into_iter()
            .filter(|l| l.key == key)
            .collect();
        for listener in matching {
            (listener.call)(value);
        }
    }

    async fn with_reset<'a, T>(
        &self,
        platform: &'a PlatformOptions,
        call: impl Fn() -> BackendFuture<'a, Result<T, SecureStorageError>>,
    ) -> Result<T, SecureStorageError> {
        let backend = &self.surface.backend;
        match caught(call()).await {
            Err(error) if backend.resets_on(platform, error.kind()) => {
                caught(backend.reset_store(platform))
                    .await
                    .map_err(|_| SecureStorageError::new(ErrorKind::ResetFailed))?;
                caught(call()).await.map_err(|error| {
                    if error.kind() == ErrorKind::KeyInvalidated {
                        SecureStorageError::new(ErrorKind::ResetFailed)
                    } else {
                        error
                    }
                })
            }
            other => other,
        }
    }

    async fn lock(&self, platform: &PlatformOptions) -> OwnedMutexGuard<()> {
        let id = self.surface.backend.store_id(platform);
        store_lock(id).lock_owned().await
    }

    async fn wait_for_writes(&self, platform: &PlatformOptions) {
        let _ = self.lock(platform).await;
    }

    async fn remove(
        &self,
        key: &str,
        platform: &PlatformOptions,
    ) -> Result<(), SecureStorageError> {
        let guard = self.lock(platform).await;
        let removed = caught(self.surface.backend.delete(platform, key))
            .await
            .map_err(|e| e.with_key(key));
        drop(guard);
        removed?;
        self.notify(key, None);
        Ok(())
    }
}

impl std::fmt::Debug for SecureStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecureStorage")
    }
}

async fn caught<T>(
    mut call: BackendFuture<'_, Result<T, SecureStorageError>>,
) -> Result<T, SecureStorageError> {
    std::future::poll_fn(move |cx| {
        match std::panic::catch_unwind(AssertUnwindSafe(|| call.as_mut().poll(cx))) {
            Ok(Poll::Ready(result)) => Poll::Ready(result),
            Ok(Poll::Pending) => Poll::Pending,
            Err(_) => Poll::Ready(Err(SecureStorageError::new(ErrorKind::Backend))),
        }
    })
    .await
}

pub(crate) fn check_key(key: &str) -> Result<(), SecureStorageError> {
    if key.is_empty() || key.contains('\0') {
        return Err(SecureStorageError::new(ErrorKind::InvalidKey));
    }
    Ok(())
}

fn store_lock(id: String) -> Arc<AsyncMutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<String, Weak<AsyncMutex<()>>>>> = OnceLock::new();
    let locks = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut locks = locks
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    locks.retain(|_, lock| lock.strong_count() > 0);
    if let Some(lock) = locks.get(&id).and_then(Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(AsyncMutex::new(()));
    locks.insert(id, Arc::downgrade(&lock));
    lock
}

fn platform_backend() -> Arc<dyn Backend> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        Arc::new(crate::apple::AppleBackend)
    }
    #[cfg(target_os = "android")]
    {
        Arc::new(crate::android::AndroidBackend::new())
    }
    #[cfg(target_arch = "wasm32")]
    {
        Arc::new(crate::web::WebBackend)
    }
    #[cfg(target_os = "windows")]
    {
        let backend: Arc<dyn Backend> = match crate::windows::WindowsBackend::system() {
            Ok(backend) => Arc::new(backend),
            Err(_) => Arc::new(crate::unsupported::UnsupportedBackend),
        };
        backend
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(crate::linux::LinuxBackend::system())
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        target_arch = "wasm32",
        target_os = "windows",
        target_os = "linux",
        target_os = "android"
    )))]
    {
        Arc::new(crate::unsupported::UnsupportedBackend)
    }
}
