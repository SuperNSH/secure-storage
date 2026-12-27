mod crypto;
mod db;

use std::collections::BTreeMap;

use zeroize::Zeroizing;

use crate::{
    backend::{Backend, BackendFuture},
    error::{ErrorKind, SecureStorageError},
    options::PlatformOptions,
};

fn backend_error() -> SecureStorageError {
    SecureStorageError::new(ErrorKind::Backend)
}

fn unavailable() -> SecureStorageError {
    SecureStorageError::new(ErrorKind::NotAvailable)
}

pub struct WebBackend;

fn prepare(options: &PlatformOptions) -> Result<&str, SecureStorageError> {
    if options.web.use_session_storage {
        return Err(SecureStorageError::new(ErrorKind::NotAvailable));
    }
    crypto::require_secure_context()?;
    Ok(&options.web.db_name)
}

impl Backend for WebBackend {
    fn store_id(&self, options: &PlatformOptions) -> String {
        format!("web:{}", options.web.db_name)
    }

    fn write<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
        value: &'a str,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>> {
        Box::pin(async move {
            let store = prepare(options)?;
            let db = db::Db::open(store).await?;
            let cipher_key = crypto::load_or_create_key(&db, store)
                .await
                .map_err(|error| error.with_key(key))?;
            let record =
                crypto::seal(&cipher_key, &crypto::aad(store, key), value.as_bytes()).await?;
            db.put_entry(store, key, &record).await
        })
    }

    fn read<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
    ) -> BackendFuture<'a, Result<Option<Zeroizing<String>>, SecureStorageError>> {
        Box::pin(async move {
            let store = prepare(options)?;
            let db = db::Db::open(store).await?;
            read_one(&db, store, key).await
        })
    }

    fn contains_key<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
    ) -> BackendFuture<'a, Result<bool, SecureStorageError>> {
        Box::pin(async move {
            let store = prepare(options)?;
            let db = db::Db::open(store).await?;
            Ok(db.get_entry(store, key).await?.is_some())
        })
    }

    fn delete<'a>(
        &'a self,
        options: &'a PlatformOptions,
        key: &'a str,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>> {
        Box::pin(async move {
            let store = prepare(options)?;
            let db = db::Db::open(store).await?;
            db.delete_entry(store, key).await
        })
    }

    fn read_all<'a>(
        &'a self,
        options: &'a PlatformOptions,
    ) -> BackendFuture<'a, Result<BTreeMap<String, Zeroizing<String>>, SecureStorageError>> {
        Box::pin(async move {
            let store = prepare(options)?;
            let db = db::Db::open(store).await?;
            let entries = db.entries(store).await?;
            let mut values = BTreeMap::new();
            if entries.is_empty() {
                return Ok(values);
            }
            let cipher_key = db.get_key(store).await?;
            for (key, record) in entries {
                let value = open_record(cipher_key.as_ref(), store, &key, &record).await?;
                values.insert(key, value);
            }
            Ok(values)
        })
    }

    fn delete_all<'a>(
        &'a self,
        options: &'a PlatformOptions,
    ) -> BackendFuture<'a, Result<(), SecureStorageError>> {
        Box::pin(async move {
            let store = prepare(options)?;
            let db = db::Db::open(store).await?;
            db.delete_entries(store).await
        })
    }
}

async fn read_one(
    db: &db::Db,
    store: &str,
    key: &str,
) -> Result<Option<Zeroizing<String>>, SecureStorageError> {
    let Some(record) = db.get_entry(store, key).await? else {
        return Ok(None);
    };
    let cipher_key = db.get_key(store).await?;
    open_record(cipher_key.as_ref(), store, key, &record)
        .await
        .map(Some)
}

async fn open_record(
    cipher_key: Option<&web_sys::CryptoKey>,
    store: &str,
    key: &str,
    record: &[u8],
) -> Result<Zeroizing<String>, SecureStorageError> {
    let cipher_key =
        cipher_key.ok_or_else(|| SecureStorageError::new(ErrorKind::KeyMissing).with_key(key))?;
    crypto::open(cipher_key, &crypto::aad(store, key), record)
        .await
        .ok_or_else(|| SecureStorageError::new(ErrorKind::Corrupt).with_key(key))
}
