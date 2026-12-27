mod values;

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::Arc,
};

use keyring_core::{CredentialStore, Entry, Error as KeyringError};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::{
    backend::{Backend, BackendFuture},
    error::{ErrorKind, SecureStorageError},
    keyring_store::{encode_name, map_error},
    options::PlatformOptions,
};
use values::{ValuesFile, open, remove_file, seal};

#[cfg(windows)]
const TARGET_PREFIX: &str = "nsh-secure-storage/";
const KEY_LEN: usize = 32;
const MAX_ENCODED_NAME: usize = 200;

pub struct WindowsBackend {
    store: Arc<CredentialStore>,
    root: Option<PathBuf>,
    persistence: Option<&'static str>,
}

impl WindowsBackend {
    pub fn new(store: Arc<CredentialStore>, root: PathBuf) -> Self {
        Self {
            store,
            root: Some(root),
            persistence: None,
        }
    }

    #[cfg(windows)]
    pub fn system() -> Result<Self, SecureStorageError> {
        let config = HashMap::from([
            ("prefix", TARGET_PREFIX),
            ("divider", "/"),
            ("suffix", ""),
            ("service_no_divider", "true"),
        ]);
        let store: Arc<CredentialStore> =
            windows_native_keyring_store::Store::new_with_configuration(&config)
                .map_err(map_error)?;
        let root = std::env::var_os("LOCALAPPDATA")
            .map(|local| PathBuf::from(local).join("nsh-secure-storage"));
        Ok(Self {
            store,
            root,
            persistence: Some("Local"),
        })
    }

    fn context(&self, options: &PlatformOptions) -> Result<Context, SecureStorageError> {
        let app = options
            .windows
            .app_id
            .clone()
            .or_else(process_app_id)
            .or_else(crate::identity::nsh_app_id)
            .filter(|id| !id.is_empty())
            .ok_or_else(not_available)?;
        let account = options.windows.account_name.clone();
        let service = encode_name(&app);
        let user = encode_name(&account);
        if account.is_empty() || service.len() > MAX_ENCODED_NAME || user.len() > MAX_ENCODED_NAME {
            return Err(not_available());
        }
        let root = self.root.clone().ok_or_else(not_available)?;
        let app_dir = root.join(hex(&Sha256::digest(app.as_bytes())));
        let file = app_dir.join(format!(
            "{}.values",
            hex(&Sha256::digest(account.as_bytes()))
        ));
        Ok(Context {
            store: Arc::clone(&self.store),
            persistence: self.persistence,
            service,
            user,
            app,
            account,
            file,
        })
    }
}

#[derive(Clone)]
struct Context {
    store: Arc<CredentialStore>,
    persistence: Option<&'static str>,
    service: String,
    user: String,
    app: String,
    account: String,
    file: PathBuf,
}

impl Context {
    fn entry(&self) -> Result<Entry, SecureStorageError> {
        let modifiers = self
            .persistence
            .map(|value| HashMap::from([("persistence", value)]));
        self.store
            .build(&self.service, &self.user, modifiers.as_ref())
            .map_err(map_error)
    }

    fn key(&self, create: bool) -> Result<Option<Zeroizing<[u8; KEY_LEN]>>, SecureStorageError> {
        let entry = self.entry()?;
        match entry.get_secret() {
            Ok(bytes) => {
                let bytes = Zeroizing::new(bytes);
                let key = <[u8; KEY_LEN]>::try_from(bytes.as_slice())
                    .map_err(|_| SecureStorageError::new(ErrorKind::Corrupt))?;
                Ok(Some(Zeroizing::new(key)))
            }
            Err(KeyringError::NoEntry) if create => {
                let mut key = Zeroizing::new([0u8; KEY_LEN]);
                getrandom::fill(&mut key[..])
                    .map_err(|_| SecureStorageError::new(ErrorKind::Backend))?;
                entry.set_secret(&key[..]).map_err(map_error)?;
                Ok(Some(key))
            }
            Err(KeyringError::NoEntry) => Ok(None),
            Err(error) => Err(map_error(error)),
        }
    }

    fn existing_key(&self) -> Result<Zeroizing<[u8; KEY_LEN]>, SecureStorageError> {
        self.key(false)?
            .ok_or_else(|| SecureStorageError::new(ErrorKind::KeyInvalidated))
    }

    fn associated_data(&self, key: &str) -> Vec<u8> {
        let mut aad = Vec::new();
        for part in [self.app.as_bytes(), self.account.as_bytes(), key.as_bytes()] {
            aad.extend_from_slice(&(part.len() as u64).to_le_bytes());
            aad.extend_from_slice(part);
        }
        aad
    }
}

fn write(context: &Context, key: &str, value: &str) -> Result<(), SecureStorageError> {
    let mut file = ValuesFile::load(&context.file)?;
    let secret = if file.is_empty() {
        context.key(true)?.ok_or_else(not_available)?
    } else {
        context.existing_key()?
    };
    let record = seal(&secret, &context.associated_data(key), value.as_bytes())?;
    file.insert(key, record);
    file.save(&context.file)
}

fn read(context: &Context, key: &str) -> Result<Option<Zeroizing<String>>, SecureStorageError> {
    let file = ValuesFile::load(&context.file)?;
    let Some(record) = file.get(key) else {
        return Ok(None);
    };
    let secret = context.existing_key()?;
    open(&secret, &context.associated_data(key), record).map(Some)
}

fn delete(context: &Context, key: &str) -> Result<(), SecureStorageError> {
    let mut file = ValuesFile::load(&context.file)?;
    if file.remove(key) {
        file.save(&context.file)?;
    }
    Ok(())
}

fn read_all(context: &Context) -> Result<BTreeMap<String, Zeroizing<String>>, SecureStorageError> {
    let file = ValuesFile::load(&context.file)?;
    if file.is_empty() {
        return Ok(BTreeMap::new());
    }
    let secret = context.existing_key()?;
    file.iter()
        .map(|(key, record)| {
            open(&secret, &context.associated_data(key), record).map(|value| (key.clone(), value))
        })
        .collect()
}

fn delete_all(context: &Context) -> Result<(), SecureStorageError> {
    remove_file(&context.file)
}

fn reset(context: &Context) -> Result<(), SecureStorageError> {
    remove_file(&context.file)?;
    match context.entry()?.delete_credential() {
        Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
        Err(error) => Err(map_error(error)),
    }
}

async fn run<R: Send + 'static>(
    work: impl FnOnce() -> R + Send + 'static,
) -> Result<R, SecureStorageError> {
    nsh_core::prelude::blocking(work)
        .await
        .map_err(|_| SecureStorageError::new(ErrorKind::Backend))
}

impl Backend for WindowsBackend {
    fn store_id(&self, options: &PlatformOptions) -> String {
        match self.context(options) {
            Ok(context) => format!("windows|{}|{}", context.service, context.user),
            Err(_) => "windows|unavailable".to_owned(),
        }
    }

    fn write<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
        value: &'a str,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>> {
        let context = self.context(options);
        let key = key.to_owned();
        let value = Zeroizing::new(value.to_owned());
        Box::pin(async move {
            let context = context?;
            run(move || write(&context, &key, &value)).await?
        })
    }

    fn read<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
    ) -> BackendFuture<'a, Result<Option<Zeroizing<String>>, SecureStorageError>> {
        let context = self.context(options);
        let key = key.to_owned();
        Box::pin(async move {
            let context = context?;
            run(move || read(&context, &key)).await?
        })
    }

    fn contains_key<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
    ) -> BackendFuture<'a, Result<bool, SecureStorageError>> {
        let context = self.context(options);
        let key = key.to_owned();
        Box::pin(async move {
            let context = context?;
            run(move || read(&context, &key).map(|value| value.is_some())).await?
        })
    }

    fn delete<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>> {
        let context = self.context(options);
        let key = key.to_owned();
        Box::pin(async move {
            let context = context?;
            run(move || delete(&context, &key)).await?
        })
    }

    fn read_all<'a>(
        &'a self,
        options: &'a PlatformOptions,
    ) -> BackendFuture<'a, Result<BTreeMap<String, Zeroizing<String>>, SecureStorageError>> {
        let context = self.context(options);
        Box::pin(async move {
            let context = context?;
            run(move || read_all(&context)).await?
        })
    }

    fn delete_all<'a>(
        &'a self,
        options: &'a PlatformOptions,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>> {
        let context = self.context(options);
        Box::pin(async move {
            let context = context?;
            run(move || delete_all(&context)).await?
        })
    }

    fn resets_on(&self, options: &PlatformOptions, kind: ErrorKind) -> bool {
        kind == ErrorKind::KeyInvalidated && options.windows.reset_on_error
    }

    fn reset_store<'a>(
        &'a self,
        options: &'a PlatformOptions,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>> {
        let context = self.context(options);
        Box::pin(async move {
            let context = context?;
            run(move || reset(&context)).await?
        })
    }
}

fn not_available() -> SecureStorageError {
    SecureStorageError::new(ErrorKind::NotAvailable)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(windows)]
fn process_app_id() -> Option<String> {
    use std::ffi::c_void;
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree, UI::Shell::GetCurrentProcessExplicitAppUserModelID,
    };

    let mut raw = std::ptr::null_mut();
    // SAFETY: on success the call sets `raw` to a string it allocated, which is freed below.
    let status = unsafe { GetCurrentProcessExplicitAppUserModelID(&mut raw) };
    if status != 0 || raw.is_null() {
        return None;
    }
    // SAFETY: `raw` is a NUL-terminated UTF-16 string that the call allocated.
    let id = unsafe {
        let length = (0..).take_while(|&i| *raw.add(i) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(raw, length));
        CoTaskMemFree(raw as *const c_void);
        text
    };
    Some(id).filter(|id| !id.is_empty())
}

#[cfg(not(windows))]
fn process_app_id() -> Option<String> {
    None
}
