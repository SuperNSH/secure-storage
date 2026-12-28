use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    ops::{Deref, DerefMut},
    path::{Path, PathBuf},
};

use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};

use super::keystore::{Protection, Sealed};
use crate::error::{ErrorKind, SecureStorageError};

const DIR: &str = "nsh-secure-storage";
const LEGACY_ALIAS: u32 = 1;
const NAMED_ALIAS: u32 = 2;

pub(crate) type Entries = BTreeMap<String, Sealed>;

#[derive(Default)]
pub(crate) struct Stored {
    pub(crate) alias: Option<String>,
    pub(crate) generation: u32,
    pub(crate) protection: Option<Protection>,
    pub(crate) entries: Entries,
}

impl Deref for Stored {
    type Target = Entries;

    fn deref(&self) -> &Entries {
        &self.entries
    }
}

impl DerefMut for Stored {
    fn deref_mut(&mut self) -> &mut Entries {
        &mut self.entries
    }
}

pub(crate) fn path(root: &Path, namespace: &str) -> PathBuf {
    root.join(DIR)
        .join(format!("{}.json", BASE64_URL_SAFE_NO_PAD.encode(namespace)))
}

#[derive(Serialize, Deserialize)]
struct Wire {
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    alias: Option<String>,
    #[serde(default)]
    generation: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    protection: Option<Protection>,
    entries: BTreeMap<String, WireEntry>,
}

#[derive(Serialize, Deserialize)]
struct WireEntry {
    iv: String,
    data: String,
}

pub(crate) fn load(path: &Path) -> Result<Stored, SecureStorageError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Stored::default()),
        Err(_) => return Err(SecureStorageError::new(ErrorKind::Backend)),
    };
    let corrupt = || SecureStorageError::new(ErrorKind::Corrupt);
    let wire: Wire = serde_json::from_slice(&bytes).map_err(|_| corrupt())?;
    let expected = if wire.alias.is_some() {
        NAMED_ALIAS
    } else {
        LEGACY_ALIAS
    };
    if wire.version != expected {
        return Err(corrupt());
    }
    let entries = wire
        .entries
        .into_iter()
        .map(|(encoded, entry)| {
            let key = BASE64_URL_SAFE_NO_PAD
                .decode(encoded)
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .ok_or_else(corrupt)?;
            let iv = BASE64_STANDARD.decode(entry.iv).map_err(|_| corrupt())?;
            let data = BASE64_STANDARD.decode(entry.data).map_err(|_| corrupt())?;
            Ok((key, Sealed { iv, data }))
        })
        .collect::<Result<_, _>>()?;
    Ok(Stored {
        alias: wire.alias,
        generation: wire.generation,
        protection: wire.protection,
        entries,
    })
}

pub(crate) fn save(path: &Path, stored: &Stored) -> Result<(), SecureStorageError> {
    if stored.entries.is_empty() && stored.alias.is_none() {
        return remove(path);
    }
    let io = || SecureStorageError::new(ErrorKind::Backend);
    let dir = path.parent().ok_or_else(io)?;
    fs::create_dir_all(dir).map_err(|_| io())?;
    let wire = Wire {
        version: if stored.alias.is_some() {
            NAMED_ALIAS
        } else {
            LEGACY_ALIAS
        },
        alias: stored.alias.clone(),
        generation: stored.generation,
        protection: stored.protection,
        entries: stored
            .entries
            .iter()
            .map(|(key, sealed)| {
                let entry = WireEntry {
                    iv: BASE64_STANDARD.encode(&sealed.iv),
                    data: BASE64_STANDARD.encode(&sealed.data),
                };
                (BASE64_URL_SAFE_NO_PAD.encode(key), entry)
            })
            .collect(),
    };
    let bytes = serde_json::to_vec(&wire).map_err(|_| io())?;
    let temporary = path.with_extension("json.tmp");
    let written = File::create(&temporary).and_then(|mut file| {
        file.write_all(&bytes)?;
        file.sync_all()
    });
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
        return Err(io());
    }
    fs::rename(&temporary, path).map_err(|_| {
        let _ = fs::remove_file(&temporary);
        io()
    })
}

pub(crate) fn remove(path: &Path) -> Result<(), SecureStorageError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(SecureStorageError::new(ErrorKind::Backend)),
    }
}
