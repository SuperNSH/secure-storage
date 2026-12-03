use std::{collections::BTreeMap, path::PathBuf};

use zeroize::Zeroizing;

use super::{
    file,
    keystore::{Keystore, Policy, Sealed, VaultError},
};
use crate::error::{ErrorKind, SecureStorageError};

fn aad(namespace: &str, key: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + namespace.len() + key.len());
    out.extend_from_slice(&(namespace.len() as u32).to_be_bytes());
    out.extend_from_slice(namespace.as_bytes());
    out.extend_from_slice(&(key.len() as u32).to_be_bytes());
    out.extend_from_slice(key.as_bytes());
    out
}

fn file_of(keystore: &dyn Keystore, policy: &Policy) -> Result<PathBuf, SecureStorageError> {
    let root = keystore.no_backup_dir().map_err(VaultError::error)?;
    Ok(file::path(&root, policy.namespace()))
}

fn key_exists(
    keystore: &dyn Keystore,
    policy: &Policy,
    key: &str,
) -> Result<bool, SecureStorageError> {
    keystore
        .has_key(policy)
        .map_err(|error| error.error().with_key(key))
}

fn create_key(
    keystore: &dyn Keystore,
    policy: &Policy,
    key: &str,
) -> Result<(), SecureStorageError> {
    keystore
        .create_key(policy)
        .map_err(|error| error.error().with_key(key))
}

fn authenticated<T>(
    keystore: &dyn Keystore,
    policy: &Policy,
    op: impl Fn() -> Result<T, VaultError>,
) -> Result<T, VaultError> {
    if !policy.user_auth {
        return op();
    }
    if policy.per_operation {
        keystore.authenticate(policy)?;
        return op();
    }
    match op() {
        Err(VaultError::Locked) => {
            keystore.authenticate(policy)?;
            op()
        }
        other => other,
    }
}

fn open_entry(
    keystore: &dyn Keystore,
    policy: &Policy,
    key: &str,
    sealed: &Sealed,
    prompt: bool,
) -> Result<Zeroizing<String>, SecureStorageError> {
    if !key_exists(keystore, policy, key)? {
        return Err(SecureStorageError::new(ErrorKind::KeyMissing).with_key(key));
    }
    let aad = aad(policy.namespace(), key);
    let opened = if prompt {
        authenticated(keystore, policy, || keystore.open(policy, &aad, sealed))
    } else {
        keystore.open(policy, &aad, sealed)
    };
    let bytes = opened.map_err(|error| error.error().with_key(key))?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| SecureStorageError::new(ErrorKind::Corrupt).with_key(key))?;
    Ok(Zeroizing::new(text.to_owned()))
}

pub(crate) fn write(
    keystore: &dyn Keystore,
    policy: &Policy,
    key: &str,
    value: &str,
) -> Result<(), SecureStorageError> {
    let path = file_of(keystore, policy)?;
    let mut entries = file::load(&path).map_err(|error| error.with_key(key))?;
    if !key_exists(keystore, policy, key)? {
        if !entries.is_empty() {
            return Err(SecureStorageError::new(ErrorKind::KeyMissing).with_key(key));
        }
        create_key(keystore, policy, key)?;
    }
    let aad = aad(policy.namespace(), key);
    let sealed = authenticated(keystore, policy, || {
        keystore.seal(policy, &aad, value.as_bytes())
    })
    .map_err(|error| error.error().with_key(key))?;
    entries.insert(key.to_owned(), sealed);
    file::save(&path, &entries).map_err(|error| error.with_key(key))
}

pub(crate) fn read(
    keystore: &dyn Keystore,
    policy: &Policy,
    key: &str,
) -> Result<Option<Zeroizing<String>>, SecureStorageError> {
    let path = file_of(keystore, policy)?;
    let entries = file::load(&path).map_err(|error| error.with_key(key))?;
    match entries.get(key) {
        Some(sealed) => open_entry(keystore, policy, key, sealed, true).map(Some),
        None => Ok(None),
    }
}

pub(crate) fn contains_key(
    keystore: &dyn Keystore,
    policy: &Policy,
    key: &str,
) -> Result<bool, SecureStorageError> {
    let path = file_of(keystore, policy)?;
    let entries = file::load(&path).map_err(|error| error.with_key(key))?;
    Ok(entries.contains_key(key))
}

pub(crate) fn delete(
    keystore: &dyn Keystore,
    policy: &Policy,
    key: &str,
) -> Result<(), SecureStorageError> {
    let path = file_of(keystore, policy)?;
    let mut entries = file::load(&path).map_err(|error| error.with_key(key))?;
    if policy.per_operation && entries.contains_key(key) {
        keystore
            .authenticate(policy)
            .map_err(|error| error.error().with_key(key))?;
    }
    if entries.remove(key).is_some() {
        file::save(&path, &entries).map_err(|error| error.with_key(key))?;
    }
    Ok(())
}

pub(crate) fn read_all(
    keystore: &dyn Keystore,
    policy: &Policy,
) -> Result<BTreeMap<String, Zeroizing<String>>, SecureStorageError> {
    let path = file_of(keystore, policy)?;
    let entries = file::load(&path)?;
    if policy.per_operation && !entries.is_empty() {
        keystore.authenticate(policy).map_err(VaultError::error)?;
    }
    let mut all = BTreeMap::new();
    for (key, sealed) in &entries {
        let value = open_entry(keystore, policy, key, sealed, !policy.per_operation)?;
        all.insert(key.clone(), value);
    }
    Ok(all)
}

pub(crate) fn reset(keystore: &dyn Keystore, policy: &Policy) -> Result<(), SecureStorageError> {
    let path = file_of(keystore, policy)?;
    file::remove(&path)?;
    keystore.delete_key(policy).map_err(VaultError::error)
}
