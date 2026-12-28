use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

use zeroize::Zeroizing;

use super::{
    file::{self, Stored},
    keystore::{Keystore, Policy, Protection, Sealed, VaultError},
};
use crate::error::{ErrorKind, SecureStorageError};

static LOCKS: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = LazyLock::new(Mutex::default);

fn lock_of(path: &Path) -> Arc<Mutex<()>> {
    let mut locks = LOCKS.lock().unwrap_or_else(PoisonError::into_inner);
    locks.entry(path.to_owned()).or_default().clone()
}

macro_rules! locked {
    ($path:ident) => {
        let lock = lock_of(&$path);
        let _held = lock.lock().unwrap_or_else(PoisonError::into_inner);
    };
}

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

fn current_key(
    keystore: &dyn Keystore,
    wanted: &Policy,
    stored: &Stored,
) -> Result<Option<Policy>, VaultError> {
    let named = wanted.with_alias(stored.alias.clone());
    if !keystore.has_key(&named)? {
        return Ok(None);
    }
    let protection = match stored.protection {
        Some(protection) => protection,
        None => keystore.protection(&named)?,
    };
    Ok(Some(named.with_protection(protection)))
}

fn unlocking<T>(
    keystore: &dyn Keystore,
    policy: &Policy,
    op: impl Fn() -> Result<T, VaultError>,
) -> Result<T, VaultError> {
    match op() {
        Err(VaultError::Locked) if policy.user_auth => {
            keystore.authenticate(policy)?;
            op()
        }
        other => other,
    }
}

fn authenticated<T>(
    keystore: &dyn Keystore,
    policy: &Policy,
    op: impl Fn() -> Result<T, VaultError>,
) -> Result<T, VaultError> {
    if policy.user_auth && policy.per_operation {
        keystore.authenticate(policy)?;
        return op();
    }
    unlocking(keystore, policy, op)
}

fn rekey(
    keystore: &dyn Keystore,
    path: &Path,
    stored: &Stored,
    from: &Policy,
    to: Protection,
) -> Result<(Stored, Policy), VaultError> {
    let generation = stored.generation.wrapping_add(1);
    let new = from
        .with_alias(Some(from.generation_alias(generation)))
        .with_protection(to);
    let mut values = Vec::new();
    if !stored.entries.is_empty() {
        if from.user_auth && (from.per_operation || !to.covers(from.protection())) {
            keystore.authenticate(from)?;
        }
        for (key, sealed) in &stored.entries {
            let aad = aad(from.namespace(), key);
            let value = unlocking(keystore, from, || keystore.open(from, &aad, sealed))?;
            values.push((key, value));
        }
    }
    keystore.delete_key(&new)?;
    keystore.create_key(&new)?;
    let moved = (|| {
        if new.per_operation && !values.is_empty() {
            keystore.authenticate(&new)?;
        }
        let mut next = Stored {
            alias: Some(new.alias()),
            generation,
            protection: Some(to),
            entries: BTreeMap::new(),
        };
        for (key, value) in &values {
            let aad = aad(new.namespace(), key);
            let sealed = unlocking(keystore, &new, || keystore.seal(&new, &aad, value))?;
            next.entries.insert((*key).clone(), sealed);
        }
        file::save(path, &next).map_err(|_| VaultError::Failed)?;
        Ok(next)
    })();
    match moved {
        Ok(next) => {
            let _ = keystore.delete_key(from);
            Ok((next, new))
        }
        Err(error) => {
            let _ = keystore.delete_key(&new);
            Err(error)
        }
    }
}

fn open_entry(
    keystore: &dyn Keystore,
    policy: &Policy,
    key: &str,
    sealed: &Sealed,
    prompt: bool,
) -> Result<Zeroizing<String>, SecureStorageError> {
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

fn readable(
    keystore: &dyn Keystore,
    wanted: &Policy,
    path: &Path,
    stored: Stored,
    key: &str,
) -> Result<(Stored, Policy), SecureStorageError> {
    let failed = |error: VaultError| error.error().with_key(key);
    let current = current_key(keystore, wanted, &stored)
        .map_err(failed)?
        .ok_or_else(|| SecureStorageError::new(ErrorKind::KeyMissing).with_key(key))?;
    let protection = current.protection();
    if protection.covers(wanted.protection()) {
        return Ok((stored, current));
    }
    rekey(
        keystore,
        path,
        &stored,
        &current,
        protection.union(wanted.protection()),
    )
    .map_err(failed)
}

pub(crate) fn write(
    keystore: &dyn Keystore,
    wanted: &Policy,
    key: &str,
    value: &str,
) -> Result<(), SecureStorageError> {
    let path = file_of(keystore, wanted)?;
    locked!(path);
    let failed = |error: VaultError| error.error().with_key(key);
    let mut stored = file::load(&path).map_err(|error| error.with_key(key))?;
    let policy = match current_key(keystore, wanted, &stored).map_err(failed)? {
        None => {
            if !stored.entries.is_empty() {
                return Err(SecureStorageError::new(ErrorKind::KeyMissing).with_key(key));
            }
            stored = Stored::default();
            keystore.create_key(wanted).map_err(failed)?;
            stored.protection = Some(wanted.protection());
            wanted.clone()
        }
        Some(current) => {
            let mut target = wanted.protection();
            target.strongbox |= current.strongbox;
            if target == current.protection() {
                stored.protection = Some(target);
                current
            } else {
                let (next, policy) =
                    rekey(keystore, &path, &stored, &current, target).map_err(failed)?;
                stored = next;
                policy
            }
        }
    };
    let aad = aad(policy.namespace(), key);
    let sealed = authenticated(keystore, &policy, || {
        keystore.seal(&policy, &aad, value.as_bytes())
    })
    .map_err(failed)?;
    stored.entries.insert(key.to_owned(), sealed);
    file::save(&path, &stored).map_err(|error| error.with_key(key))
}

pub(crate) fn read(
    keystore: &dyn Keystore,
    wanted: &Policy,
    key: &str,
) -> Result<Option<Zeroizing<String>>, SecureStorageError> {
    let path = file_of(keystore, wanted)?;
    locked!(path);
    let stored = file::load(&path).map_err(|error| error.with_key(key))?;
    if !stored.entries.contains_key(key) {
        return Ok(None);
    }
    let (stored, policy) = readable(keystore, wanted, &path, stored, key)?;
    match stored.entries.get(key) {
        Some(sealed) => open_entry(keystore, &policy, key, sealed, true).map(Some),
        None => Ok(None),
    }
}

pub(crate) fn contains_key(
    keystore: &dyn Keystore,
    policy: &Policy,
    key: &str,
) -> Result<bool, SecureStorageError> {
    let path = file_of(keystore, policy)?;
    let stored = file::load(&path).map_err(|error| error.with_key(key))?;
    Ok(stored.entries.contains_key(key))
}

pub(crate) fn delete(
    keystore: &dyn Keystore,
    wanted: &Policy,
    key: &str,
) -> Result<(), SecureStorageError> {
    let path = file_of(keystore, wanted)?;
    locked!(path);
    let mut stored = file::load(&path).map_err(|error| error.with_key(key))?;
    if !stored.entries.contains_key(key) {
        return Ok(());
    }
    let policy = match current_key(keystore, wanted, &stored).ok().flatten() {
        Some(current) if current.per_operation => current,
        _ => wanted.clone(),
    };
    if policy.per_operation {
        keystore
            .authenticate(&policy)
            .map_err(|error| error.error().with_key(key))?;
    }
    stored.entries.remove(key);
    file::save(&path, &stored).map_err(|error| error.with_key(key))
}

pub(crate) fn read_all(
    keystore: &dyn Keystore,
    wanted: &Policy,
) -> Result<BTreeMap<String, Zeroizing<String>>, SecureStorageError> {
    let path = file_of(keystore, wanted)?;
    locked!(path);
    let stored = file::load(&path)?;
    let Some(first) = stored.entries.keys().next().cloned() else {
        return Ok(BTreeMap::new());
    };
    let (stored, policy) = readable(keystore, wanted, &path, stored, &first)?;
    if policy.per_operation {
        keystore.authenticate(&policy).map_err(VaultError::error)?;
    }
    let mut all = BTreeMap::new();
    for (key, sealed) in &stored.entries {
        let value = open_entry(keystore, &policy, key, sealed, !policy.per_operation)?;
        all.insert(key.clone(), value);
    }
    Ok(all)
}

pub(crate) fn reset(keystore: &dyn Keystore, policy: &Policy) -> Result<(), SecureStorageError> {
    let path = file_of(keystore, policy)?;
    locked!(path);
    let alias = file::load(&path).ok().and_then(|stored| stored.alias);
    file::remove(&path)?;
    if alias.is_some() {
        keystore
            .delete_key(&policy.with_alias(alias))
            .map_err(VaultError::error)?;
    }
    keystore.delete_key(policy).map_err(VaultError::error)
}
