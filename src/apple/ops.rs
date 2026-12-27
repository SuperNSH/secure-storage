use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    ptr,
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine, prelude::BASE64_STANDARD};

#[cfg(target_os = "macos")]
use super::sys::kSecUseDataProtectionKeychain;
use core_foundation::{
    array::CFArray,
    base::{CFType, CFTypeRef, TCFType},
    boolean::CFBoolean,
    data::CFData,
    date::CFDate,
    dictionary::{CFDictionary, CFMutableDictionary},
    number::CFNumber,
    string::{CFString, CFStringRef},
};
use core_foundation_sys::base::OSStatus;
use security_framework::access_control::{ProtectionMode, SecAccessControl};
#[cfg(target_os = "macos")]
use security_framework_sys::item::kSecMatchSearchList;
#[cfg(target_os = "macos")]
use security_framework_sys::item::kSecUseKeychain;
use security_framework_sys::{
    access_control::{
        kSecAttrAccessibleAfterFirstUnlock, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly, kSecAttrAccessibleWhenUnlocked,
        kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
    },
    item::{
        kSecAttrAccessControl, kSecAttrAccessGroup, kSecAttrAccount, kSecAttrComment,
        kSecAttrDescription, kSecAttrLabel, kSecAttrService, kSecAttrSynchronizable,
        kSecAttrSynchronizableAny, kSecClass, kSecClassGenericPassword, kSecMatchLimit,
        kSecMatchLimitAll, kSecReturnAttributes, kSecReturnData, kSecReturnPersistentRef,
        kSecUseAuthenticationUI, kSecUseAuthenticationUISkip, kSecValueData,
    },
    keychain_item::{SecItemAdd, SecItemCopyMatching, SecItemDelete, SecItemUpdate},
};
use zeroize::Zeroizing;

use super::{
    enclave,
    status::from_status,
    sys::{
        ERR_SEC_DUPLICATE_ITEM, ERR_SEC_ITEM_NOT_FOUND, ERR_SEC_MISSING_ENTITLEMENT,
        kSecAttrAccessible, kSecAttrCreationDate, kSecAttrIsInvisible, kSecAttrIsNegative,
        kSecAttrModificationDate, kSecMatchLimitOne, kSecUseAuthenticationUIAllow,
        kSecUseAuthenticationUIFail, kSecUseOperationPrompt,
    },
};
use crate::{
    error::{ErrorKind, SecureStorageError},
    options::{
        AccessControlFlag, AppleOptions, AuthenticationUi, KeychainAccessibility, PlatformOptions,
    },
};

const SECONDS_TO_APPLE_EPOCH: f64 = 978_307_200.0;

macro_rules! sec {
    ($constant:ident) => {
        // SAFETY: Security's constants are initialized by the framework before this code runs.
        unsafe { $constant }
    };
}

pub(super) type Dict = CFMutableDictionary<CFString, CFType>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Spec {
    pub(super) service: String,
    pub(super) group: Option<String>,
    keychain_file: Option<PathBuf>,
    pub(super) data_protection: bool,
    synchronizable: bool,
    pub(super) accessibility: KeychainAccessibility,
    pub(super) flags: Vec<AccessControlFlag>,
    auth_ui: Option<AuthenticationUi>,
    operation_prompt: Option<String>,
    label: Option<String>,
    description: Option<String>,
    comment: Option<String>,
    is_invisible: Option<bool>,
    is_negative: Option<bool>,
    result_limit: Option<usize>,
    creation_date: Option<SystemTime>,
    last_modified_date: Option<SystemTime>,
    persistent_reference: bool,
    secure_enclave: bool,
    older: Vec<Older>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Older {
    spec: Spec,
    login: bool,
}

impl Spec {
    pub(crate) fn from_options(options: &PlatformOptions) -> Result<Self, SecureStorageError> {
        let unavailable = || SecureStorageError::new(ErrorKind::NotAvailable);
        #[cfg(target_os = "ios")]
        let (apple, keychain_file, data_protection) = (&options.ios.apple, None, true);
        #[cfg(target_os = "macos")]
        let (apple, keychain_file, data_protection) = {
            let mac = &options.macos;
            if mac.uses_data_protection_keychain && mac.keychain_path.is_some() {
                return Err(unavailable());
            }
            (
                &mac.apple,
                mac.keychain_path.clone(),
                mac.uses_data_protection_keychain,
            )
        };
        if keychain_file.is_some() && !apple.access_control_flags.is_empty() {
            return Err(unavailable());
        }
        if apple.use_secure_enclave && (!data_protection || apple.synchronizable) {
            return Err(unavailable());
        }
        let mut spec = Self::new(apple, keychain_file, data_protection);
        if apple.previous_account_name.is_some() || apple.previous_group_id.is_some() {
            let mut previous = spec.clone();
            if let Some(account) = &apple.previous_account_name {
                previous.service.clone_from(account);
            }
            if apple.previous_group_id.is_some() {
                previous.group.clone_from(&apple.previous_group_id);
            }
            if previous != spec {
                spec.older.push(Older {
                    spec: previous,
                    login: false,
                });
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(login) = login_fallback(&spec, &options.macos)? {
            spec.older.push(Older {
                spec: login,
                login: true,
            });
        }
        Ok(spec)
    }

    fn new(apple: &AppleOptions, keychain_file: Option<PathBuf>, data_protection: bool) -> Self {
        Self {
            service: apple.account_name.clone(),
            group: apple.group_id.clone(),
            keychain_file,
            data_protection,
            synchronizable: apple.synchronizable,
            accessibility: apple.accessibility,
            flags: apple.access_control_flags.clone(),
            auth_ui: apple.authentication_ui,
            operation_prompt: apple.operation_prompt.clone(),
            label: apple.label.clone(),
            description: apple.description.clone(),
            comment: apple.comment.clone(),
            is_invisible: apple.is_invisible,
            is_negative: apple.is_negative,
            result_limit: apple.result_limit,
            creation_date: apple.creation_date,
            last_modified_date: apple.last_modified_date,
            persistent_reference: apple.should_return_persistent_reference == Some(true),
            secure_enclave: apple.use_secure_enclave,
            older: Vec::new(),
        }
    }

    pub(crate) fn identity(&self) -> String {
        format!(
            "apple|{}|{:?}|{:?}|{}",
            self.service, self.group, self.keychain_file, self.data_protection
        )
    }

    fn in_file_keychain(&self) -> bool {
        !self.data_protection && !self.synchronizable
    }

    fn matches_any_sync(&self) -> bool {
        self.data_protection
    }

    fn has_login_fallback(&self) -> bool {
        self.older.iter().any(|older| older.login)
    }
}

#[cfg(target_os = "macos")]
fn login_fallback(
    spec: &Spec,
    mac: &crate::options::MacOsOptions,
) -> Result<Option<Spec>, SecureStorageError> {
    let eligible = mac.login_keychain_fallback
        && spec.data_protection
        && spec.group.is_none()
        && spec.flags.is_empty()
        && !spec.synchronizable
        && !spec.secure_enclave
        && spec.accessibility != KeychainAccessibility::Passcode;
    if !eligible {
        return Ok(None);
    }
    let app = match &mac.app_id {
        Some(id) => crate::identity::valid(id.clone())
            .ok_or_else(|| SecureStorageError::new(ErrorKind::NotAvailable))?,
        None => match bundle_id()
            .and_then(crate::identity::valid)
            .or_else(crate::identity::nsh_app_id)
            .or_else(executable_name)
        {
            Some(id) => id,
            None => return Ok(None),
        },
    };
    let mut login = spec.clone();
    login.service = crate::identity::scoped_name(&app, &spec.service);
    login.data_protection = false;
    login.older = Vec::new();
    Ok(Some(login))
}

#[cfg(target_os = "macos")]
fn bundle_id() -> Option<String> {
    let info = core_foundation::bundle::CFBundle::main_bundle().info_dictionary();
    let id = info.find(CFString::new("CFBundleIdentifier"))?;
    id.downcast::<CFString>().map(|id| id.to_string())
}

#[cfg(target_os = "macos")]
fn executable_name() -> Option<String> {
    let path = std::env::current_exe().ok()?;
    crate::identity::valid(path.file_name()?.to_str()?.to_owned())
}

fn unentitled(error: &SecureStorageError) -> bool {
    error.status() == Some(ERR_SEC_MISSING_ENTITLEMENT)
}

pub(crate) fn write(spec: &Spec, key: &str, value: &str) -> Result<(), SecureStorageError> {
    match write_one(spec, key, value) {
        Err(error) if unentitled(&error) => match spec.older.iter().find(|older| older.login) {
            Some(older) => write_one(&older.spec, key, value),
            None => Err(error),
        },
        result => result,
    }
}

pub(crate) fn read(
    spec: &Spec,
    key: &str,
) -> Result<Option<Zeroizing<String>>, SecureStorageError> {
    let entitled = match read_one(spec, key) {
        Ok(Some(value)) => return Ok(Some(value)),
        Ok(None) => true,
        Err(error) if unentitled(&error) && spec.has_login_fallback() => false,
        Err(error) => return Err(error),
    };
    for older in &spec.older {
        let found = match read_one(&older.spec, key) {
            Err(error) if unentitled(&error) && !older.login => None,
            found => found?,
        };
        if let Some(value) = found {
            if older.login
                && entitled
                && !spec.persistent_reference
                && write_one(spec, key, &value).is_ok()
            {
                delete_one(&older.spec, key)?;
            }
            return Ok(Some(value));
        }
    }
    Ok(None)
}

pub(crate) fn contains_key(spec: &Spec, key: &str) -> Result<bool, SecureStorageError> {
    match contains_one(spec, key) {
        Ok(true) => return Ok(true),
        Ok(false) => {}
        Err(error) if unentitled(&error) && spec.has_login_fallback() => {}
        Err(error) => return Err(error),
    }
    for older in &spec.older {
        match contains_one(&older.spec, key) {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(error) if unentitled(&error) && !older.login => {}
            Err(error) => return Err(error),
        }
    }
    Ok(false)
}

pub(crate) fn delete(spec: &Spec, key: &str) -> Result<(), SecureStorageError> {
    for older in &spec.older {
        match delete_one(&older.spec, key) {
            Err(error) if unentitled(&error) && !older.login => {}
            result => result?,
        }
    }
    match delete_one(spec, key) {
        Err(error) if unentitled(&error) && spec.has_login_fallback() => Ok(()),
        result => result,
    }
}

fn accounts(spec: &Spec, limit: Option<usize>) -> Result<BTreeSet<String>, SecureStorageError> {
    let mut all = BTreeSet::new();
    match list_accounts(spec, limit) {
        Ok(found) => all.extend(found),
        Err(error) if unentitled(&error) && spec.has_login_fallback() => {}
        Err(error) => return Err(error),
    }
    for older in &spec.older {
        match list_accounts(&older.spec, limit) {
            Ok(found) => all.extend(found),
            Err(error) if unentitled(&error) && !older.login => {}
            Err(error) => return Err(error),
        }
    }
    Ok(all)
}

pub(crate) fn read_all(
    spec: &Spec,
) -> Result<BTreeMap<String, Zeroizing<String>>, SecureStorageError> {
    let mut all = BTreeMap::new();
    let limit = spec.result_limit.unwrap_or(usize::MAX);
    for account in accounts(spec, spec.result_limit)?.into_iter().take(limit) {
        if let Some(value) = read(spec, &account)? {
            all.insert(account, value);
        }
    }
    Ok(all)
}

pub(crate) fn delete_all(spec: &Spec) -> Result<(), SecureStorageError> {
    for account in accounts(spec, None)? {
        delete(spec, &account)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
type NoPromptGuard = super::prompt::NoPrompt;
#[cfg(not(target_os = "macos"))]
type NoPromptGuard = ();

fn no_prompt_guard(spec: &Spec) -> Option<NoPromptGuard> {
    #[cfg(target_os = "macos")]
    {
        match spec.auth_ui {
            Some(AuthenticationUi::Fail | AuthenticationUi::Skip) => {
                Some(super::prompt::NoPrompt::enter())
            }
            _ => None,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = spec;
        None
    }
}

fn write_one(spec: &Spec, key: &str, value: &str) -> Result<(), SecureStorageError> {
    let _no_prompt = no_prompt_guard(spec);
    let keychain = open_keychain(spec)?;
    ensure_unlocked(spec, keychain.as_ref())?;
    let data = if spec.secure_enclave {
        CFData::from_buffer(&enclave::seal(spec, value.as_bytes())?)
    } else {
        CFData::from_buffer(value.as_bytes())
    };

    date_file_item(spec, keychain.as_ref(), key)?;
    if update_existing(spec, keychain.as_ref(), key, &data)? {
        return Ok(());
    }

    let mut add = scope(spec, keychain.as_ref(), Purpose::Add);
    put_str(&mut add, sec!(kSecAttrAccount), key);
    put(&mut add, sec!(kSecValueData), data.into_CFType());
    put_attributes(spec, &mut add, Mode::Add)?;
    if spec.data_protection || spec.synchronizable {
        put(
            &mut add,
            sec!(kSecAttrSynchronizable),
            bool_value(spec.synchronizable),
        );
    }
    match add_item(&add) {
        0 => date_file_item(spec, keychain.as_ref(), key).inspect_err(|_| {
            delete_item(&search_query(spec, keychain.as_ref(), key));
        }),
        ERR_SEC_DUPLICATE_ITEM => Err(from_status(ERR_SEC_DUPLICATE_ITEM).with_key(key)),
        status => Err(from_status(status)),
    }
}

#[cfg(target_os = "macos")]
fn date_file_item(
    spec: &Spec,
    keychain: Option<&SecKeychainHandle>,
    key: &str,
) -> Result<(), SecureStorageError> {
    match spec.creation_date {
        Some(date) if spec.in_file_keychain() => {
            super::creation::apply(search_query(spec, keychain, key), date)
        }
        _ => Ok(()),
    }
}

#[cfg(not(target_os = "macos"))]
fn date_file_item(
    _spec: &Spec,
    _keychain: Option<&SecKeychainHandle>,
    _key: &str,
) -> Result<(), SecureStorageError> {
    Ok(())
}

fn update_existing(
    spec: &Spec,
    keychain: Option<&SecKeychainHandle>,
    key: &str,
    data: &CFData,
) -> Result<bool, SecureStorageError> {
    let attributes = |protect: bool| -> Result<Dict, SecureStorageError> {
        let mut update = Dict::new();
        put(&mut update, sec!(kSecValueData), data.clone().into_CFType());
        if protect {
            put_attributes(spec, &mut update, Mode::Update)?;
        }
        Ok(update)
    };
    let found = |status: OSStatus| match status {
        0 => Ok(true),
        ERR_SEC_ITEM_NOT_FOUND => Ok(false),
        status => Err(from_status(status)),
    };
    let search = search_query(spec, keychain, key);
    if !spec.data_protection {
        return found(update_item(&search, &attributes(true)?));
    }
    let with_sync = |synchronizable: bool| {
        let mut query = search_query(spec, keychain, key);
        put(
            &mut query,
            sec!(kSecAttrSynchronizable),
            bool_value(synchronizable),
        );
        query
    };
    let same = found(update_item(
        &with_sync(spec.synchronizable),
        &attributes(true)?,
    ))?;
    let mut rest = attributes(!same)?;
    if !same {
        put(
            &mut rest,
            sec!(kSecAttrSynchronizable),
            bool_value(spec.synchronizable),
        );
    }
    let other = found(update_item(&with_sync(!spec.synchronizable), &rest))?;
    Ok(same || other)
}

fn read_one(spec: &Spec, key: &str) -> Result<Option<Zeroizing<String>>, SecureStorageError> {
    let _no_prompt = no_prompt_guard(spec);
    let keychain = open_keychain(spec)?;
    ensure_unlocked(spec, keychain.as_ref())?;
    let mut query = search_query(spec, keychain.as_ref(), key);
    let wanted = if spec.persistent_reference {
        sec!(kSecReturnPersistentRef)
    } else {
        sec!(kSecReturnData)
    };
    put(&mut query, wanted, bool_value(true));
    put(
        &mut query,
        sec!(kSecMatchLimit),
        constant(sec!(kSecMatchLimitOne)),
    );
    let mut found: CFTypeRef = ptr::null();
    match copy_matching(&query, Some(&mut found)) {
        0 => {}
        ERR_SEC_ITEM_NOT_FOUND => return Ok(None),
        status => return Err(from_status(status)),
    }
    // SAFETY: a successful SecItemCopyMatching returns a retained reference the caller owns.
    let found = unsafe { CFType::wrap_under_create_rule(found) };
    let data = found
        .downcast_into::<CFData>()
        .ok_or_else(|| SecureStorageError::new(ErrorKind::Corrupt).with_key(key))?;
    if spec.persistent_reference {
        return Ok(Some(Zeroizing::new(BASE64_STANDARD.encode(data.bytes()))));
    }
    match enclave::open(spec, data.bytes()) {
        Some(opened) => decode(&opened.map_err(|error| error.with_key(key))?, key),
        None => decode(data.bytes(), key),
    }
    .map(Some)
}

fn contains_one(spec: &Spec, key: &str) -> Result<bool, SecureStorageError> {
    let _no_prompt = no_prompt_guard(spec);
    let keychain = open_keychain(spec)?;
    ensure_unlocked(spec, keychain.as_ref())?;
    let mut query = search_query(spec, keychain.as_ref(), key);
    put(
        &mut query,
        sec!(kSecMatchLimit),
        constant(sec!(kSecMatchLimitOne)),
    );
    match copy_matching(&query, None) {
        0 => Ok(true),
        ERR_SEC_ITEM_NOT_FOUND => Ok(false),
        status => Err(from_status(status)),
    }
}

fn delete_one(spec: &Spec, key: &str) -> Result<(), SecureStorageError> {
    let _no_prompt = no_prompt_guard(spec);
    let keychain = open_keychain(spec)?;
    ensure_unlocked(spec, keychain.as_ref())?;
    let query = search_query(spec, keychain.as_ref(), key);
    match delete_item(&query) {
        0 | ERR_SEC_ITEM_NOT_FOUND => Ok(()),
        status => Err(from_status(status)),
    }
}

fn list_accounts(spec: &Spec, limit: Option<usize>) -> Result<Vec<String>, SecureStorageError> {
    let _no_prompt = no_prompt_guard(spec);
    let keychain = open_keychain(spec)?;
    ensure_unlocked(spec, keychain.as_ref())?;
    let mut query = scope(spec, keychain.as_ref(), Purpose::Search);
    apply_authentication(spec, &mut query);
    put(&mut query, sec!(kSecReturnAttributes), bool_value(true));
    let limit = match limit {
        Some(n) => CFNumber::from(i64::try_from(n).unwrap_or(i64::MAX)).into_CFType(),
        None => constant(sec!(kSecMatchLimitAll)),
    };
    put(&mut query, sec!(kSecMatchLimit), limit);

    let mut found: CFTypeRef = ptr::null();
    match copy_matching(&query, Some(&mut found)) {
        0 => {}
        ERR_SEC_ITEM_NOT_FOUND => return Ok(Vec::new()),
        status => return Err(from_status(status)),
    }
    // SAFETY: a successful SecItemCopyMatching returns a retained reference the caller owns.
    let found = unsafe { CFType::wrap_under_create_rule(found) };
    if let Some(item) = found.downcast::<CFDictionary>() {
        return Ok(account_of(&item).into_iter().collect());
    }
    let items = found
        .downcast_into::<CFArray>()
        .ok_or_else(|| SecureStorageError::new(ErrorKind::Backend))?;
    // SAFETY: the array was just checked to be a CFArray, and it outlives this borrow.
    let items: CFArray<CFType> =
        unsafe { CFArray::wrap_under_get_rule(items.as_concrete_TypeRef()) };
    Ok(items
        .iter()
        .filter_map(|item| account_of(&item.downcast::<CFDictionary>()?))
        .collect())
}

fn account_of(item: &CFDictionary) -> Option<String> {
    // SAFETY: the dictionary is a live CFDictionary for this borrow.
    let item: CFDictionary<CFType, CFType> =
        unsafe { CFDictionary::wrap_under_get_rule(item.as_concrete_TypeRef()) };
    item.find(constant(sec!(kSecAttrAccount)))
        .and_then(|account| account.downcast::<CFString>())
        .map(|account| account.to_string())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Add,
    Update,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Search,
    Add,
}

fn scope(spec: &Spec, keychain: Option<&SecKeychainHandle>, purpose: Purpose) -> Dict {
    let mut dict = Dict::new();
    put(
        &mut dict,
        sec!(kSecClass),
        constant(sec!(kSecClassGenericPassword)),
    );
    put_str(&mut dict, sec!(kSecAttrService), &spec.service);
    if let Some(group) = &spec.group {
        put_str(&mut dict, sec!(kSecAttrAccessGroup), group);
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(keychain) = keychain {
            // SAFETY: the keychain reference is alive for the call, and CFType retains it.
            let reference = unsafe { CFType::wrap_under_get_rule(keychain.as_CFTypeRef()) };
            match purpose {
                Purpose::Search => put(
                    &mut dict,
                    sec!(kSecMatchSearchList),
                    CFArray::from_CFTypes(&[reference]).into_CFType(),
                ),
                Purpose::Add => put(&mut dict, sec!(kSecUseKeychain), reference),
            }
        }
        if spec.data_protection {
            put(
                &mut dict,
                sec!(kSecUseDataProtectionKeychain),
                bool_value(true),
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (keychain, purpose);
    if spec.matches_any_sync() {
        put(
            &mut dict,
            sec!(kSecAttrSynchronizable),
            constant(sec!(kSecAttrSynchronizableAny)),
        );
    }
    dict
}

fn search_query(spec: &Spec, keychain: Option<&SecKeychainHandle>, key: &str) -> Dict {
    let mut dict = scope(spec, keychain, Purpose::Search);
    put_str(&mut dict, sec!(kSecAttrAccount), key);
    apply_authentication(spec, &mut dict);
    dict
}

fn apply_authentication(spec: &Spec, dict: &mut Dict) {
    if let Some(ui) = spec.auth_ui {
        let value = match ui {
            AuthenticationUi::Allow => sec!(kSecUseAuthenticationUIAllow),
            AuthenticationUi::Fail => sec!(kSecUseAuthenticationUIFail),
            AuthenticationUi::Skip => sec!(kSecUseAuthenticationUISkip),
        };
        put(dict, sec!(kSecUseAuthenticationUI), constant(value));
    }
    if let Some(prompt) = &spec.operation_prompt {
        put_str(dict, sec!(kSecUseOperationPrompt), prompt);
    }
}

fn put_attributes(spec: &Spec, dict: &mut Dict, mode: Mode) -> Result<(), SecureStorageError> {
    if let Some(label) = &spec.label {
        put_str(dict, sec!(kSecAttrLabel), label);
    }
    if let Some(description) = &spec.description {
        put_str(dict, sec!(kSecAttrDescription), description);
    }
    if let Some(comment) = &spec.comment {
        put_str(dict, sec!(kSecAttrComment), comment);
    }
    if let Some(invisible) = spec.is_invisible {
        put(dict, sec!(kSecAttrIsInvisible), bool_value(invisible));
    }
    if let Some(negative) = spec.is_negative {
        put(dict, sec!(kSecAttrIsNegative), bool_value(negative));
    }
    if let Some(date) = spec.creation_date.filter(|_| !spec.in_file_keychain()) {
        put(dict, sec!(kSecAttrCreationDate), date_value(date));
    }
    if let Some(date) = spec.last_modified_date {
        put(dict, sec!(kSecAttrModificationDate), date_value(date));
    }
    let flags: &[AccessControlFlag] = if spec.secure_enclave {
        &[]
    } else {
        &spec.flags
    };
    let replaces_control = mode == Mode::Update && spec.data_protection && !spec.synchronizable;
    if flags.is_empty() && !replaces_control {
        put(
            dict,
            sec!(kSecAttrAccessible),
            constant(accessible_value(spec.accessibility)),
        );
    } else {
        let control = access_control(spec.accessibility, flag_bits(flags))?;
        put(dict, sec!(kSecAttrAccessControl), control.into_CFType());
    }
    Ok(())
}

pub(super) fn access_control(
    accessibility: KeychainAccessibility,
    flags: usize,
) -> Result<SecAccessControl, SecureStorageError> {
    SecAccessControl::create_with_protection(Some(protection_mode(accessibility)), flags)
        .map_err(|error| from_status(error.code()))
}

fn date_value(date: SystemTime) -> CFType {
    let unix = match date.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    };
    CFDate::new(unix - SECONDS_TO_APPLE_EPOCH).into_CFType()
}

fn accessible_value(level: KeychainAccessibility) -> CFStringRef {
    match level {
        KeychainAccessibility::Passcode => sec!(kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly),
        KeychainAccessibility::Unlocked => sec!(kSecAttrAccessibleWhenUnlocked),
        KeychainAccessibility::UnlockedThisDevice => {
            sec!(kSecAttrAccessibleWhenUnlockedThisDeviceOnly)
        }
        KeychainAccessibility::FirstUnlock => sec!(kSecAttrAccessibleAfterFirstUnlock),
        KeychainAccessibility::FirstUnlockThisDevice => {
            sec!(kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly)
        }
    }
}

fn protection_mode(level: KeychainAccessibility) -> ProtectionMode {
    match level {
        KeychainAccessibility::Passcode => ProtectionMode::AccessibleWhenPasscodeSetThisDeviceOnly,
        KeychainAccessibility::Unlocked => ProtectionMode::AccessibleWhenUnlocked,
        KeychainAccessibility::UnlockedThisDevice => {
            ProtectionMode::AccessibleWhenUnlockedThisDeviceOnly
        }
        KeychainAccessibility::FirstUnlock => ProtectionMode::AccessibleAfterFirstUnlock,
        KeychainAccessibility::FirstUnlockThisDevice => {
            ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly
        }
    }
}

pub(super) fn flag_bits(flags: &[AccessControlFlag]) -> usize {
    flags.iter().fold(0_usize, |bits, flag| {
        bits | match flag {
            AccessControlFlag::UserPresence => 1_usize << 0,
            AccessControlFlag::BiometryAny => 1_usize << 1,
            AccessControlFlag::BiometryCurrentSet => 1_usize << 3,
            AccessControlFlag::DevicePasscode => 1_usize << 4,
            AccessControlFlag::Watch => 1_usize << 5,
            AccessControlFlag::Or => 1_usize << 14,
            AccessControlFlag::And => 1_usize << 15,
            AccessControlFlag::PrivateKeyUsage => 1_usize << 30,
            AccessControlFlag::ApplicationPassword => 1_usize << 31,
        }
    })
}

fn decode(bytes: &[u8], key: &str) -> Result<Zeroizing<String>, SecureStorageError> {
    std::str::from_utf8(bytes)
        .map(|text| Zeroizing::new(text.to_owned()))
        .map_err(|_| SecureStorageError::new(ErrorKind::Corrupt).with_key(key))
}

#[cfg(target_os = "macos")]
type SecKeychainHandle = security_framework::os::macos::keychain::SecKeychain;
#[cfg(not(target_os = "macos"))]
type SecKeychainHandle = ();

#[cfg(target_os = "macos")]
fn ensure_unlocked(
    spec: &Spec,
    keychain: Option<&SecKeychainHandle>,
) -> Result<(), SecureStorageError> {
    let (Some(keychain), Some(AuthenticationUi::Fail | AuthenticationUi::Skip)) =
        (keychain, spec.auth_ui)
    else {
        return Ok(());
    };
    if keychain_state(keychain)? & super::sys::K_SEC_UNLOCK_STATE_STATUS == 0 {
        return Err(from_status(super::sys::ERR_SEC_INTERACTION_NOT_ALLOWED));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn keychain_state(keychain: &SecKeychainHandle) -> Result<u32, SecureStorageError> {
    let mut state: u32 = 0;
    // SAFETY: the keychain reference is alive for the call, and the state is written only through `state`.
    let code = unsafe {
        super::sys::SecKeychainGetStatus(keychain.as_concrete_TypeRef() as _, &mut state)
    };
    if code != 0 {
        return Err(from_status(code));
    }
    Ok(state)
}

#[cfg(not(target_os = "macos"))]
fn ensure_unlocked(
    _spec: &Spec,
    _keychain: Option<&SecKeychainHandle>,
) -> Result<(), SecureStorageError> {
    Ok(())
}

#[cfg(target_os = "macos")]
fn open_keychain(spec: &Spec) -> Result<Option<SecKeychainHandle>, SecureStorageError> {
    let Some(path) = &spec.keychain_file else {
        return Ok(None);
    };
    let keychain = SecKeychainHandle::open(path).map_err(|error| from_status(error.code()))?;
    keychain_state(&keychain)?;
    Ok(Some(keychain))
}

#[cfg(not(target_os = "macos"))]
fn open_keychain(_spec: &Spec) -> Result<Option<SecKeychainHandle>, SecureStorageError> {
    Ok(None)
}

pub(super) fn constant(value: CFStringRef) -> CFType {
    // SAFETY: Security's constants are valid for the process, and CFType retains them.
    unsafe { CFType::wrap_under_get_rule(value as CFTypeRef) }
}

pub(super) fn bool_value(value: bool) -> CFType {
    CFBoolean::from(value).into_CFType()
}

pub(super) fn put(dict: &mut Dict, key: CFStringRef, value: CFType) {
    // SAFETY: the key is one of Security's constants, valid for the process.
    dict.set(unsafe { CFString::wrap_under_get_rule(key) }, value);
}

pub(super) fn put_str(dict: &mut Dict, key: CFStringRef, value: &str) {
    put(dict, key, CFString::new(value).into_CFType());
}

pub(super) fn copy_matching(query: &Dict, result: Option<&mut CFTypeRef>) -> OSStatus {
    let out = result.map_or(ptr::null_mut(), |result| result as *mut CFTypeRef);
    // SAFETY: the query is a live dictionary; `out` is null or a live slot for the result.
    unsafe { SecItemCopyMatching(query.as_concrete_TypeRef() as _, out) }
}

fn update_item(search: &Dict, update: &Dict) -> OSStatus {
    // SAFETY: both dictionaries are live for the call.
    unsafe {
        SecItemUpdate(
            search.as_concrete_TypeRef() as _,
            update.as_concrete_TypeRef() as _,
        )
    }
}

fn add_item(attributes: &Dict) -> OSStatus {
    // SAFETY: the dictionary is live for the call, and no result is requested.
    unsafe { SecItemAdd(attributes.as_concrete_TypeRef() as _, ptr::null_mut()) }
}

fn delete_item(query: &Dict) -> OSStatus {
    // SAFETY: the query is a live dictionary for the call.
    unsafe { SecItemDelete(query.as_concrete_TypeRef() as _) }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::{KeychainAccessibility, PlatformOptions, Spec};

    #[test]
    fn passcode_protection_has_no_login_fallback() {
        let mut options = PlatformOptions::default();
        options.macos.app_id = Some("dev.supernsh.secure-storage-test".to_owned());
        assert!(Spec::from_options(&options).unwrap().has_login_fallback());
        options.macos.apple.accessibility = KeychainAccessibility::Passcode;
        assert!(!Spec::from_options(&options).unwrap().has_login_fallback());
    }
}
