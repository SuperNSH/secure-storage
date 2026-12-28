use std::ptr;

#[cfg(target_os = "macos")]
use super::sys::kSecUseDataProtectionKeychain;
use core_foundation::{
    base::{CFType, CFTypeRef, TCFType},
    error::CFError,
    number::CFNumber,
};
use security_framework::key::{Algorithm, SecKey};
use security_framework_sys::{
    base::SecKeyRef,
    item::{
        kSecAttrAccessControl, kSecAttrAccessGroup, kSecAttrIsPermanent, kSecAttrKeyClass,
        kSecAttrKeyClassPrivate, kSecAttrKeySizeInBits, kSecAttrKeyType,
        kSecAttrKeyTypeECSECPrimeRandom, kSecAttrLabel, kSecAttrTokenID,
        kSecAttrTokenIDSecureEnclave, kSecClass, kSecClassKey, kSecPrivateKeyAttrs, kSecReturnRef,
    },
    key::SecKeyCreateRandomKey,
};
use zeroize::Zeroizing;

use super::{
    ops::{
        Dict, Spec, access_control, bool_value, constant, copy_matching, flag_bits, put, put_str,
    },
    status::from_status,
    sys::{ERR_SEC_ITEM_NOT_FOUND, ERR_SEC_MISSING_ENTITLEMENT},
};
use crate::{
    error::{ErrorKind, SecureStorageError},
    options::AccessControlFlag,
};

const MAGIC: &[u8] = b"\xffnse1";
const ALGORITHM: Algorithm = Algorithm::ECIESEncryptionCofactorVariableIVX963SHA256AESGCM;

macro_rules! sec {
    ($constant:ident) => {
        // SAFETY: Security's constants are initialized by the framework before this code runs.
        unsafe { $constant }
    };
}

fn key_flags(spec: &Spec) -> usize {
    flag_bits(&spec.flags) | flag_bits(&[AccessControlFlag::PrivateKeyUsage])
}

pub(super) fn seal(spec: &Spec, value: &[u8]) -> Result<Vec<u8>, SecureStorageError> {
    let tag = format!(
        "nsh-secure-storage.{}.{:x}.{:?}",
        spec.service,
        key_flags(spec),
        spec.accessibility
    );
    let length =
        u16::try_from(tag.len()).map_err(|_| SecureStorageError::new(ErrorKind::NotAvailable))?;
    let key = match find(spec, &tag)? {
        Some(key) => key,
        None => create(spec, &tag)?,
    };
    let public = key
        .public_key()
        .ok_or_else(|| SecureStorageError::new(ErrorKind::Backend))?;
    let sealed = public
        .encrypt_data(ALGORITHM, value)
        .map_err(|error| failed(&error))?;
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(tag.as_bytes());
    out.extend_from_slice(&sealed);
    Ok(out)
}

pub(super) fn open(
    spec: &Spec,
    data: &[u8],
) -> Option<Result<Zeroizing<Vec<u8>>, SecureStorageError>> {
    let rest = data.strip_prefix(MAGIC)?;
    Some(unseal(spec, rest))
}

fn unseal(spec: &Spec, rest: &[u8]) -> Result<Zeroizing<Vec<u8>>, SecureStorageError> {
    let corrupt = || SecureStorageError::new(ErrorKind::Corrupt);
    let (length, rest) = rest.split_first_chunk::<2>().ok_or_else(corrupt)?;
    let (tag, sealed) = rest
        .split_at_checked(usize::from(u16::from_be_bytes(*length)))
        .ok_or_else(corrupt)?;
    let tag = std::str::from_utf8(tag).map_err(|_| corrupt())?;
    let key = find(spec, tag)?.ok_or_else(|| SecureStorageError::new(ErrorKind::KeyMissing))?;
    key.decrypt_data(ALGORITHM, sealed)
        .map(Zeroizing::new)
        .map_err(|error| failed(&error))
}

fn failed(error: &CFError) -> SecureStorageError {
    from_status(i32::try_from(error.code()).unwrap_or(-1))
}

fn base(spec: &Spec) -> Dict {
    let mut dict = Dict::new();
    if let Some(group) = &spec.group {
        put_str(&mut dict, sec!(kSecAttrAccessGroup), group);
    }
    #[cfg(target_os = "macos")]
    put(
        &mut dict,
        sec!(kSecUseDataProtectionKeychain),
        bool_value(true),
    );
    dict
}

fn find(spec: &Spec, tag: &str) -> Result<Option<SecKey>, SecureStorageError> {
    let mut query = base(spec);
    put(&mut query, sec!(kSecClass), constant(sec!(kSecClassKey)));
    put(
        &mut query,
        sec!(kSecAttrKeyClass),
        constant(sec!(kSecAttrKeyClassPrivate)),
    );
    put_str(&mut query, sec!(kSecAttrLabel), tag);
    put(&mut query, sec!(kSecReturnRef), bool_value(true));
    let mut found: CFTypeRef = ptr::null();
    match copy_matching(&query, Some(&mut found)) {
        // SAFETY: a key query that asks for a reference returns a retained SecKey.
        0 => Ok(Some(unsafe {
            SecKey::wrap_under_create_rule(found as SecKeyRef)
        })),
        ERR_SEC_ITEM_NOT_FOUND => Ok(None),
        status => Err(from_status(status)),
    }
}

fn create(spec: &Spec, tag: &str) -> Result<SecKey, SecureStorageError> {
    let mut private = Dict::new();
    put(&mut private, sec!(kSecAttrIsPermanent), bool_value(true));
    put_str(&mut private, sec!(kSecAttrLabel), tag);
    let control = access_control(spec.accessibility, key_flags(spec))?;
    put(
        &mut private,
        sec!(kSecAttrAccessControl),
        control.into_CFType(),
    );
    let mut parameters = base(spec);
    put(
        &mut parameters,
        sec!(kSecAttrKeyType),
        constant(sec!(kSecAttrKeyTypeECSECPrimeRandom)),
    );
    put(
        &mut parameters,
        sec!(kSecAttrKeySizeInBits),
        CFNumber::from(256_i32).into_CFType(),
    );
    put(
        &mut parameters,
        sec!(kSecAttrTokenID),
        constant(sec!(kSecAttrTokenIDSecureEnclave)),
    );
    put(
        &mut parameters,
        sec!(kSecPrivateKeyAttrs),
        // SAFETY: the dictionary is live, and CFType retains it.
        unsafe { CFType::wrap_under_get_rule(private.as_CFTypeRef()) },
    );
    let mut error = ptr::null_mut();
    // SAFETY: the parameters are a live dictionary, and `error` is a slot for a retained CFError.
    let key = unsafe { SecKeyCreateRandomKey(parameters.as_concrete_TypeRef() as _, &mut error) };
    if key.is_null() {
        // SAFETY: a failed SecKeyCreateRandomKey sets a retained error the caller owns.
        let status = (!error.is_null())
            .then(|| unsafe { CFError::wrap_under_create_rule(error) })
            .and_then(|error| i32::try_from(error.code()).ok());
        return Err(match status {
            Some(ERR_SEC_MISSING_ENTITLEMENT) => from_status(ERR_SEC_MISSING_ENTITLEMENT),
            Some(status) => SecureStorageError::new(ErrorKind::NotAvailable).with_status(status),
            None => SecureStorageError::new(ErrorKind::NotAvailable),
        });
    }
    // SAFETY: SecKeyCreateRandomKey returns a retained key the caller owns.
    Ok(unsafe { SecKey::wrap_under_create_rule(key) })
}
