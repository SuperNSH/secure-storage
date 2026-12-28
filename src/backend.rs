use std::{collections::BTreeMap, future::Future, pin::Pin, rc::Rc};

use zeroize::Zeroizing;

use crate::{
    error::{ErrorKind, SecureStorageError},
    options::PlatformOptions,
};

pub type BackendFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

pub trait Backend: Send + Sync {
    fn store_id(&self, options: &PlatformOptions) -> String;

    fn write<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
        value: &'a str,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>>;

    fn read<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
    ) -> BackendFuture<'a, Result<Option<Zeroizing<String>>, SecureStorageError>>;

    fn contains_key<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
    ) -> BackendFuture<'a, Result<bool, SecureStorageError>>;

    fn delete<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>>;

    fn read_all<'a>(
        &'a self,
        options: &'a PlatformOptions,
    ) -> BackendFuture<'a, Result<BTreeMap<String, Zeroizing<String>>, SecureStorageError>>;

    fn delete_all<'a>(
        &'a self,
        options: &'a PlatformOptions,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>>;

    fn reset_store<'a>(
        &'a self,
        _options: &'a PlatformOptions,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>> {
        Box::pin(async { Err(SecureStorageError::new(ErrorKind::NotAvailable)) })
    }

    fn resets_on(&self, options: &PlatformOptions, kind: ErrorKind) -> bool {
        kind == ErrorKind::KeyInvalidated && options.android.reset_on_error
    }

    fn is_protected_data_available(&self) -> bool {
        true
    }

    fn protected_data_available<'a>(&'a self) -> BackendFuture<'a, bool> {
        let available = self.is_protected_data_available();
        Box::pin(async move { available })
    }

    fn on_protected_data_change(&self, _listener: Rc<dyn Fn(bool)>) -> Box<dyn FnOnce()> {
        Box::new(|| {})
    }
}
