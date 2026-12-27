use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
};

#[cfg(target_os = "linux")]
use std::{
    sync::{Mutex, PoisonError, mpsc},
    thread,
    time::Duration,
};

use keyring_core::{CredentialStore, Entry, Error as KeyringError};
use zeroize::Zeroizing;

use crate::{
    backend::{Backend, BackendFuture},
    error::{ErrorKind, SecureStorageError},
    identity,
    keyring_store::map_error,
    options::PlatformOptions,
};

#[cfg(target_os = "linux")]
mod prompt;

const RESERVED: &str = "nsh-secure-storage";
const DELETED: &str = "nsh-secure-storage-deleted";
const CLEARED: &str = "nsh-secure-storage-cleared";

pub struct LinuxBackend {
    source: Arc<Source>,
}

enum Source {
    Fixed(Arc<CredentialStore>),
    #[cfg(target_os = "linux")]
    SecretService(Mutex<Option<Arc<CredentialStore>>>),
}

impl LinuxBackend {
    pub fn with_store(store: Arc<CredentialStore>) -> Self {
        Self {
            source: Arc::new(Source::Fixed(store)),
        }
    }

    #[cfg(target_os = "linux")]
    pub fn system() -> Self {
        Self {
            source: Arc::new(Source::SecretService(Mutex::new(None))),
        }
    }

    fn call<R: Send + 'static>(
        &self,
        options: &PlatformOptions,
        work: impl Fn(&CredentialStore, &Names) -> Result<R, SecureStorageError> + Send + 'static,
    ) -> BackendFuture<'static, Result<R, SecureStorageError>> {
        let names = Names::from_options(options);
        let source = Arc::clone(&self.source);
        Box::pin(async move {
            let names = names?;
            nsh_core::prelude::blocking(move || source.run(names, work))
                .await
                .map_err(|_| SecureStorageError::new(ErrorKind::Backend))?
        })
    }
}

impl Source {
    fn run<R: Send + 'static>(
        self: Arc<Self>,
        names: Names,
        work: impl Fn(&CredentialStore, &Names) -> Result<R, SecureStorageError> + Send + 'static,
    ) -> Result<R, SecureStorageError> {
        match &*self {
            Source::Fixed(store) => work(&**store, &names),
            #[cfg(target_os = "linux")]
            Source::SecretService(_) => {
                let limit = names.prompt_timeout + Duration::from_secs(30);
                let (send, receive) = mpsc::channel();
                thread::spawn(move || {
                    let _ = send.send(self.on_service(&names, work));
                });
                match receive.recv_timeout(limit) {
                    Ok(result) => result,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        Err(SecureStorageError::new(ErrorKind::Locked))
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        Err(SecureStorageError::new(ErrorKind::Backend))
                    }
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn on_service<R>(
        &self,
        names: &Names,
        work: impl Fn(&CredentialStore, &Names) -> Result<R, SecureStorageError>,
    ) -> Result<R, SecureStorageError> {
        prompt::unlock_default(names.prompt_timeout)?;
        match self.connected().and_then(|store| work(&*store, names)) {
            Err(error) if matches!(error.kind(), ErrorKind::Backend | ErrorKind::NotAvailable) => {
                self.disconnect();
                work(&*self.connected()?, names)
            }
            result => result,
        }
    }

    #[cfg(target_os = "linux")]
    fn connected(&self) -> Result<Arc<CredentialStore>, SecureStorageError> {
        match self {
            Source::Fixed(store) => Ok(Arc::clone(store)),
            Source::SecretService(cached) => {
                let mut cached = cached.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(store) = cached.as_ref() {
                    return Ok(Arc::clone(store));
                }
                let store: Arc<CredentialStore> =
                    zbus_secret_service_keyring_store::Store::new().map_err(map_error)?;
                *cached = Some(Arc::clone(&store));
                Ok(store)
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn disconnect(&self) {
        if let Source::SecretService(cached) = self {
            *cached.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }
}

struct Names {
    shared: String,
    own: String,
    deleted: String,
    marker: String,
    read_shared: bool,
    #[cfg(target_os = "linux")]
    prompt_timeout: Duration,
}

impl Names {
    fn from_options(options: &PlatformOptions) -> Result<Self, SecureStorageError> {
        let account = options.linux.account_name.clone();
        if account.is_empty() {
            return Err(SecureStorageError::new(ErrorKind::NotAvailable));
        }
        let app = app_id(options)?;
        Ok(Self {
            own: identity::scoped_name(&app, &account),
            deleted: format!("{DELETED}/{app}/{account}"),
            marker: format!("{app}/{account}"),
            read_shared: options.linux.read_shared_items,
            #[cfg(target_os = "linux")]
            prompt_timeout: Duration::from_millis(options.linux.prompt_timeout_ms.into()),
            shared: account,
        })
    }

    fn shareable(&self) -> bool {
        !self.shared.starts_with(RESERVED)
    }
}

fn app_id(options: &PlatformOptions) -> Result<String, SecureStorageError> {
    let unavailable = || SecureStorageError::new(ErrorKind::NotAvailable);
    if let Some(id) = &options.linux.app_id {
        return identity::valid(id.clone()).ok_or_else(unavailable);
    }
    #[cfg(target_os = "linux")]
    if let Some(id) = gtk4::glib::prgname().and_then(|name| identity::valid(name.to_string())) {
        return Ok(id);
    }
    if let Some(id) = identity::nsh_app_id() {
        return Ok(id);
    }
    #[cfg(target_os = "linux")]
    if let Some(id) = std::env::current_exe()
        .ok()
        .and_then(|path| identity::valid(path.file_name()?.to_str()?.to_owned()))
    {
        return Ok(id);
    }
    Err(unavailable())
}

fn entry(store: &CredentialStore, service: &str, key: &str) -> Result<Entry, SecureStorageError> {
    store.build(service, key, None).map_err(map_error)
}

fn secret(entry: &Entry) -> Result<Option<Zeroizing<Vec<u8>>>, SecureStorageError> {
    match entry.get_secret() {
        Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
        Err(KeyringError::NoEntry) => Ok(None),
        Err(error) => Err(map_error(error)),
    }
}

fn fetch(
    store: &CredentialStore,
    service: &str,
    key: &str,
) -> Result<Option<Zeroizing<Vec<u8>>>, SecureStorageError> {
    secret(&entry(store, service, key)?)
}

fn put(
    store: &CredentialStore,
    service: &str,
    key: &str,
    value: &[u8],
) -> Result<(), SecureStorageError> {
    entry(store, service, key)?
        .set_secret(value)
        .map_err(map_error)
}

fn remove(entry: &Entry) -> Result<(), SecureStorageError> {
    match entry.delete_credential() {
        Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
        Err(error) => Err(map_error(error)),
    }
}

fn shared_open(store: &CredentialStore, names: &Names) -> Result<bool, SecureStorageError> {
    Ok(names.read_shared && names.shareable() && fetch(store, CLEARED, &names.marker)?.is_none())
}

fn write(
    store: &CredentialStore,
    names: &Names,
    key: &str,
    value: &[u8],
) -> Result<(), SecureStorageError> {
    for _ in 0..2 {
        put(store, &names.own, key, value)?;
        if fetch(store, &names.own, key)?.is_some_and(|stored| stored.as_slice() == value) {
            return Ok(());
        }
    }
    Err(SecureStorageError::new(ErrorKind::Backend))
}

fn read(
    store: &CredentialStore,
    names: &Names,
    key: &str,
) -> Result<Option<Zeroizing<String>>, SecureStorageError> {
    if let Some(bytes) = fetch(store, &names.own, key)? {
        return decode(&bytes).map(Some);
    }
    if shared_open(store, names)? && fetch(store, &names.deleted, key)?.is_none() {
        if let Some(bytes) = fetch(store, &names.shared, key)? {
            return decode(&bytes).map(Some);
        }
    }
    Ok(None)
}

fn delete(store: &CredentialStore, names: &Names, key: &str) -> Result<(), SecureStorageError> {
    if names.shareable()
        && fetch(store, CLEARED, &names.marker)?.is_none()
        && fetch(store, &names.shared, key)?.is_some()
    {
        put(store, &names.deleted, key, b"deleted")?;
    }
    remove(&entry(store, &names.own, key)?)
}

fn read_all(
    store: &CredentialStore,
    names: &Names,
) -> Result<BTreeMap<String, Zeroizing<String>>, SecureStorageError> {
    let mut all = BTreeMap::new();
    if shared_open(store, names)? {
        let gone: BTreeSet<String> = stored(store, &names.deleted)?
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        all.extend(
            stored(store, &names.shared)?
                .into_iter()
                .filter(|(key, _)| !gone.contains(key)),
        );
    }
    all.extend(stored(store, &names.own)?);
    all.into_iter()
        .map(|(key, bytes)| match decode(&bytes) {
            Ok(value) => Ok((key, value)),
            Err(error) => Err(error.with_key(key)),
        })
        .collect()
}

fn delete_all(store: &CredentialStore, names: &Names) -> Result<(), SecureStorageError> {
    if names.shareable() {
        put(store, CLEARED, &names.marker, b"cleared")?;
    }
    for service in [&names.own, &names.deleted] {
        for (key, item) in items(store, service)? {
            remove(&item).map_err(|error| error.with_key(key))?;
        }
    }
    Ok(())
}

type Stored = Vec<(String, Zeroizing<Vec<u8>>)>;

fn stored(store: &CredentialStore, service: &str) -> Result<Stored, SecureStorageError> {
    let mut found = Vec::new();
    for (key, item) in items(store, service)? {
        if let Some(bytes) = secret(&item).map_err(|error| error.with_key(&key))? {
            found.push((key, bytes));
        }
    }
    Ok(found)
}

fn items(
    store: &CredentialStore,
    service: &str,
) -> Result<Vec<(String, Entry)>, SecureStorageError> {
    let spec = HashMap::from([("service", service)]);
    let found = store.search(&spec).map_err(map_error)?;
    let mut mine = Vec::new();
    for item in found {
        match item.get_specifiers() {
            Some((found, key)) if found == service => mine.push((key, item)),
            Some(_) => {}
            None => return Err(SecureStorageError::new(ErrorKind::Corrupt)),
        }
    }
    Ok(mine)
}

fn decode(bytes: &[u8]) -> Result<Zeroizing<String>, SecureStorageError> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| SecureStorageError::new(ErrorKind::Corrupt))?;
    Ok(Zeroizing::new(text.to_owned()))
}

impl Backend for LinuxBackend {
    fn store_id(&self, options: &PlatformOptions) -> String {
        match Names::from_options(options) {
            Ok(names) => format!("linux|{}", names.marker),
            Err(_) => "linux|unavailable".to_owned(),
        }
    }

    fn write<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
        value: &'a str,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>> {
        let key = key.to_owned();
        let value = Zeroizing::new(value.to_owned());
        self.call(options, move |store, names| {
            write(store, names, &key, value.as_bytes()).map_err(|error| error.with_key(&key))
        })
    }

    fn read<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
    ) -> BackendFuture<'a, Result<Option<Zeroizing<String>>, SecureStorageError>> {
        let key = key.to_owned();
        self.call(options, move |store, names| {
            read(store, names, &key).map_err(|error| error.with_key(&key))
        })
    }

    fn contains_key<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
    ) -> BackendFuture<'a, Result<bool, SecureStorageError>> {
        let key = key.to_owned();
        self.call(options, move |store, names| {
            read(store, names, &key)
                .map(|value| value.is_some())
                .map_err(|error| error.with_key(&key))
        })
    }

    fn delete<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>> {
        let key = key.to_owned();
        self.call(options, move |store, names| {
            delete(store, names, &key).map_err(|error| error.with_key(&key))
        })
    }

    fn read_all<'a>(
        &'a self,
        options: &'a PlatformOptions,
    ) -> BackendFuture<'a, Result<BTreeMap<String, Zeroizing<String>>, SecureStorageError>> {
        self.call(options, read_all)
    }

    fn delete_all<'a>(
        &'a self,
        options: &'a PlatformOptions,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>> {
        self.call(options, delete_all)
    }
}
