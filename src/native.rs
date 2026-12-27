use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nsh_core::prelude::*;

use crate::{
    AccessControlFlag, AndroidBiometricType, AppleOptions, AuthenticationUi, KeychainAccessibility,
    SecureStorage, SecureStorageError, SecureStorageOptions,
};

#[derive(JsObject, Clone, Debug, Default)]
pub struct StoreOptions {
    pub account_name: Option<String>,
    pub group_id: Option<String>,
    pub reset_on_error: Option<bool>,
    pub accessibility: Option<String>,
    pub synchronizable: Option<bool>,
    pub access_control_flags: Option<Vec<String>>,
    pub authentication_ui: Option<String>,
    pub operation_prompt: Option<String>,
    pub uses_data_protection_keychain: Option<bool>,
    pub keychain_path: Option<String>,
    pub store_name: Option<String>,
    pub ios: Option<AppleStoreOptions>,
    pub macos: Option<AppleStoreOptions>,
    pub android: Option<AndroidStoreOptions>,
    pub windows: Option<WindowsStoreOptions>,
    pub linux: Option<LinuxStoreOptions>,
    pub web: Option<WebStoreOptions>,
}

#[derive(JsObject, Clone, Debug, Default)]
pub struct AppleStoreOptions {
    pub account_name: Option<String>,
    pub group_id: Option<String>,
    pub accessibility: Option<String>,
    pub synchronizable: Option<bool>,
    pub access_control_flags: Option<Vec<String>>,
    pub authentication_ui: Option<String>,
    pub operation_prompt: Option<String>,
    pub label: Option<String>,
    pub description: Option<String>,
    pub comment: Option<String>,
    pub is_invisible: Option<bool>,
    pub is_negative: Option<bool>,
    pub result_limit: Option<u32>,
    pub creation_date: Option<f64>,
    pub last_modified_date: Option<f64>,
    pub should_return_persistent_reference: Option<bool>,
    pub use_secure_enclave: Option<bool>,
    pub previous_account_name: Option<String>,
    pub previous_group_id: Option<String>,
    pub uses_data_protection_keychain: Option<bool>,
    pub keychain_path: Option<String>,
    pub app_id: Option<String>,
    pub login_keychain_fallback: Option<bool>,
}

#[derive(JsObject, Clone, Debug, Default)]
pub struct AndroidStoreOptions {
    pub reset_on_error: Option<bool>,
    pub enforce_biometrics: Option<bool>,
    pub require_biometrics_per_operation: Option<bool>,
    pub require_strong_box: Option<bool>,
    pub biometric_type: Option<String>,
    pub require_biometric_confirmation: Option<bool>,
    pub storage_namespace: Option<String>,
    pub biometric_prompt_title: Option<String>,
    pub biometric_prompt_subtitle: Option<String>,
    pub biometric_prompt_negative_button: Option<String>,
}

#[derive(JsObject, Clone, Debug, Default)]
pub struct WindowsStoreOptions {
    pub app_id: Option<String>,
    pub account_name: Option<String>,
    pub reset_on_error: Option<bool>,
}

#[derive(JsObject, Clone, Debug, Default)]
pub struct LinuxStoreOptions {
    pub app_id: Option<String>,
    pub account_name: Option<String>,
    pub read_shared_items: Option<bool>,
    pub prompt_timeout_ms: Option<u32>,
}

#[derive(JsObject, Clone, Debug, Default)]
pub struct WebStoreOptions {
    pub db_name: Option<String>,
    pub use_session_storage: Option<bool>,
}

#[derive(JsObject, Clone, Debug, PartialEq, Eq)]
pub struct StoredEntry {
    pub key: String,
    pub value: String,
}

#[class]
pub struct NativeSecureStorage {
    store: SecureStorage,
}

#[class]
impl NativeSecureStorage {
    pub fn new(options: Option<StoreOptions>) -> Result<NativeSecureStorage, String> {
        let options = match options {
            Some(options) => to_store_options(&options)?,
            None => SecureStorageOptions::default(),
        };
        Ok(NativeSecureStorage {
            store: SecureStorage::new(options),
        })
    }

    pub fn memory() -> NativeSecureStorage {
        NativeSecureStorage {
            store: SecureStorage::memory(),
        }
    }

    pub async fn write(
        this: Instance<Self>,
        key: String,
        value: Option<String>,
    ) -> Result<(), JsError> {
        let store = this.with(|native| native.store);
        store
            .write(&key, value.as_deref(), &Default::default())
            .await
            .map_err(into_js)
    }

    pub async fn read(this: Instance<Self>, key: String) -> Result<Option<String>, JsError> {
        let store = this.with(|native| native.store);
        let value = store
            .read(&key, &Default::default())
            .await
            .map_err(into_js)?;
        Ok(value.map(|value| value.to_string()))
    }

    pub async fn contains_key(this: Instance<Self>, key: String) -> Result<bool, JsError> {
        let store = this.with(|native| native.store);
        store
            .contains_key(&key, &Default::default())
            .await
            .map_err(into_js)
    }

    pub async fn delete(this: Instance<Self>, key: String) -> Result<(), JsError> {
        let store = this.with(|native| native.store);
        store
            .delete(&key, &Default::default())
            .await
            .map_err(into_js)
    }

    pub async fn read_all(this: Instance<Self>) -> Result<Vec<StoredEntry>, JsError> {
        let store = this.with(|native| native.store);
        let all = store.read_all(&Default::default()).await.map_err(into_js)?;
        Ok(all
            .into_iter()
            .map(|(key, value)| StoredEntry {
                key,
                value: value.to_string(),
            })
            .collect())
    }

    pub async fn delete_all(this: Instance<Self>) -> Result<(), JsError> {
        let store = this.with(|native| native.store);
        store.delete_all(&Default::default()).await.map_err(into_js)
    }

    pub fn is_protected_data_available(&self) -> bool {
        self.store.is_protected_data_available()
    }

    pub async fn protected_data_available(this: Instance<Self>) -> bool {
        let store = this.with(|native| native.store);
        store.protected_data_available().await
    }

    pub fn on_protected_data_change(&self, #[args(value)] listener: Callback<bool>) -> Stop {
        let subscription = self
            .store
            .on_protected_data_change(move |available| listener.post(available));
        Stop::new(move || subscription.stop())
    }

    pub fn on_change(
        &self,
        key: String,
        #[args(value)] listener: Callback<Option<String>>,
    ) -> Stop {
        let subscription = self.store.register_listener(&key, move |value| {
            listener.post(value.map(str::to_owned));
        });
        Stop::new(move || subscription.stop())
    }
}

fn into_js(error: SecureStorageError) -> JsError {
    let message = match error.key() {
        Some(key) => format!("{} (key {key:?})", error.message()),
        None => error.message().to_owned(),
    };
    JsError::Error(message).with_code(error.code())
}

fn set<T: Clone>(target: &mut T, value: &Option<T>) {
    if let Some(value) = value {
        target.clone_from(value);
    }
}

fn keep<T: Clone>(target: &mut Option<T>, value: &Option<T>) {
    if value.is_some() {
        target.clone_from(value);
    }
}

fn accessibility(level: &str) -> Result<KeychainAccessibility, String> {
    Ok(match level {
        "passcode" => KeychainAccessibility::Passcode,
        "unlocked" => KeychainAccessibility::Unlocked,
        "unlockedThisDevice" => KeychainAccessibility::UnlockedThisDevice,
        "firstUnlock" => KeychainAccessibility::FirstUnlock,
        "firstUnlockThisDevice" => KeychainAccessibility::FirstUnlockThisDevice,
        other => return Err(format!("accessibility: unknown level {other:?}")),
    })
}

fn access_control_flag(flag: &str) -> Result<AccessControlFlag, String> {
    Ok(match flag {
        "devicePasscode" => AccessControlFlag::DevicePasscode,
        "biometryAny" => AccessControlFlag::BiometryAny,
        "biometryCurrentSet" => AccessControlFlag::BiometryCurrentSet,
        "userPresence" => AccessControlFlag::UserPresence,
        "watch" => AccessControlFlag::Watch,
        "or" => AccessControlFlag::Or,
        "and" => AccessControlFlag::And,
        "applicationPassword" => AccessControlFlag::ApplicationPassword,
        "privateKeyUsage" => AccessControlFlag::PrivateKeyUsage,
        other => return Err(format!("accessControlFlags: unknown flag {other:?}")),
    })
}

fn date(name: &str, millis: Option<f64>) -> Result<Option<SystemTime>, String> {
    millis
        .map(|millis| {
            Duration::try_from_secs_f64(millis / 1000.0)
                .ok()
                .and_then(|since| UNIX_EPOCH.checked_add(since))
                .ok_or_else(|| format!("{name}: {millis} is not a time in milliseconds"))
        })
        .transpose()
}

fn apply_apple(apple: &mut AppleOptions, options: &AppleStoreOptions) -> Result<(), String> {
    set(&mut apple.account_name, &options.account_name);
    keep(&mut apple.group_id, &options.group_id);
    set(&mut apple.synchronizable, &options.synchronizable);
    set(&mut apple.use_secure_enclave, &options.use_secure_enclave);
    keep(&mut apple.operation_prompt, &options.operation_prompt);
    keep(&mut apple.label, &options.label);
    keep(&mut apple.description, &options.description);
    keep(&mut apple.comment, &options.comment);
    keep(&mut apple.is_invisible, &options.is_invisible);
    keep(&mut apple.is_negative, &options.is_negative);
    keep(
        &mut apple.should_return_persistent_reference,
        &options.should_return_persistent_reference,
    );
    keep(
        &mut apple.previous_account_name,
        &options.previous_account_name,
    );
    keep(&mut apple.previous_group_id, &options.previous_group_id);
    if let Some(limit) = options.result_limit {
        apple.result_limit = Some(limit as usize);
    }
    if let Some(level) = &options.accessibility {
        apple.accessibility = accessibility(level)?;
    }
    if let Some(flags) = &options.access_control_flags {
        apple.access_control_flags = flags
            .iter()
            .map(|flag| access_control_flag(flag))
            .collect::<Result<_, _>>()?;
    }
    if let Some(ui) = &options.authentication_ui {
        apple.authentication_ui = Some(match ui.as_str() {
            "allow" => AuthenticationUi::Allow,
            "fail" => AuthenticationUi::Fail,
            "skip" => AuthenticationUi::Skip,
            other => return Err(format!("authenticationUI: unknown value {other:?}")),
        });
    }
    keep(
        &mut apple.creation_date,
        &date("creationDate", options.creation_date)?,
    );
    keep(
        &mut apple.last_modified_date,
        &date("lastModifiedDate", options.last_modified_date)?,
    );
    Ok(())
}

fn to_store_options(options: &StoreOptions) -> Result<SecureStorageOptions, String> {
    let mut store = SecureStorageOptions::default();
    if let Some(name) = &options.store_name {
        store.platform = store.platform.with_store_name(name);
    }
    let shared = AppleStoreOptions {
        account_name: options.account_name.clone(),
        group_id: options.group_id.clone(),
        accessibility: options.accessibility.clone(),
        synchronizable: options.synchronizable,
        access_control_flags: options.access_control_flags.clone(),
        authentication_ui: options.authentication_ui.clone(),
        operation_prompt: options.operation_prompt.clone(),
        ..AppleStoreOptions::default()
    };
    let platform = &mut store.platform;
    apply_apple(&mut platform.ios.apple, &shared)?;
    apply_apple(&mut platform.macos.apple, &shared)?;
    let mac = &mut platform.macos;
    set(
        &mut mac.uses_data_protection_keychain,
        &options.uses_data_protection_keychain,
    );
    mac.keychain_path = options.keychain_path.as_ref().map(Into::into);
    if let Some(ios) = &options.ios {
        apply_apple(&mut platform.ios.apple, ios)?;
    }
    if let Some(macos) = &options.macos {
        apply_apple(&mut mac.apple, macos)?;
        set(
            &mut mac.uses_data_protection_keychain,
            &macos.uses_data_protection_keychain,
        );
        if let Some(path) = &macos.keychain_path {
            mac.keychain_path = Some(path.into());
        }
        keep(&mut mac.app_id, &macos.app_id);
        set(
            &mut mac.login_keychain_fallback,
            &macos.login_keychain_fallback,
        );
    }
    set(
        &mut platform.android.reset_on_error,
        &options.reset_on_error,
    );
    if let Some(android) = &options.android {
        let target = &mut platform.android;
        set(&mut target.reset_on_error, &android.reset_on_error);
        set(&mut target.enforce_biometrics, &android.enforce_biometrics);
        set(
            &mut target.require_biometrics_per_operation,
            &android.require_biometrics_per_operation,
        );
        set(&mut target.require_strong_box, &android.require_strong_box);
        set(
            &mut target.require_biometric_confirmation,
            &android.require_biometric_confirmation,
        );
        keep(&mut target.storage_namespace, &android.storage_namespace);
        keep(
            &mut target.biometric_prompt_title,
            &android.biometric_prompt_title,
        );
        keep(
            &mut target.biometric_prompt_subtitle,
            &android.biometric_prompt_subtitle,
        );
        keep(
            &mut target.biometric_prompt_negative_button,
            &android.biometric_prompt_negative_button,
        );
        if let Some(kind) = &android.biometric_type {
            target.biometric_type = match kind.as_str() {
                "strongBiometricOnly" => AndroidBiometricType::StrongBiometricOnly,
                "biometricOrDeviceCredential" => AndroidBiometricType::BiometricOrDeviceCredential,
                other => return Err(format!("biometricType: unknown value {other:?}")),
            };
        }
    }
    if let Some(windows) = &options.windows {
        keep(&mut platform.windows.app_id, &windows.app_id);
        set(&mut platform.windows.account_name, &windows.account_name);
        set(
            &mut platform.windows.reset_on_error,
            &windows.reset_on_error,
        );
    }
    if let Some(linux) = &options.linux {
        keep(&mut platform.linux.app_id, &linux.app_id);
        set(&mut platform.linux.account_name, &linux.account_name);
        set(
            &mut platform.linux.read_shared_items,
            &linux.read_shared_items,
        );
        set(
            &mut platform.linux.prompt_timeout_ms,
            &linux.prompt_timeout_ms,
        );
    }
    if let Some(web) = &options.web {
        set(&mut platform.web.db_name, &web.db_name);
        set(
            &mut platform.web.use_session_storage,
            &web.use_session_storage,
        );
    }
    Ok(store)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_apple_options_reach_both_ios_and_macos() {
        let options = StoreOptions {
            account_name: Some("demo".to_owned()),
            accessibility: Some("firstUnlock".to_owned()),
            reset_on_error: Some(true),
            ..StoreOptions::default()
        };
        let store = to_store_options(&options).expect("the options are valid");
        assert_eq!(store.platform.ios.apple.account_name, "demo");
        assert_eq!(store.platform.macos.apple.account_name, "demo");
        assert!(store.platform.android.reset_on_error);
        assert_eq!(
            store.platform.ios.apple.accessibility,
            KeychainAccessibility::FirstUnlock
        );
        assert_eq!(
            store.platform.macos.apple.accessibility,
            KeychainAccessibility::FirstUnlock
        );
    }

    #[test]
    fn a_store_name_reaches_every_platform() {
        let options = StoreOptions {
            store_name: Some("cache".to_owned()),
            ..StoreOptions::default()
        };
        let platform = to_store_options(&options).expect("valid").platform;
        assert_eq!(platform.ios.apple.account_name, "cache");
        assert_eq!(platform.macos.apple.account_name, "cache");
        assert_eq!(platform.android.storage_namespace.as_deref(), Some("cache"));
        assert_eq!(platform.windows.account_name, "cache");
        assert_eq!(platform.linux.account_name, "cache");
        assert_eq!(platform.web.db_name, "cache");
    }

    #[test]
    fn each_platform_block_stays_on_its_platform() {
        let named = |name: &str| {
            Some(AppleStoreOptions {
                account_name: Some(name.to_owned()),
                ..AppleStoreOptions::default()
            })
        };
        let options = StoreOptions {
            store_name: Some("all".to_owned()),
            ios: named("phone"),
            macos: named("desk"),
            linux: Some(LinuxStoreOptions {
                account_name: Some("tux".to_owned()),
                ..LinuxStoreOptions::default()
            }),
            ..StoreOptions::default()
        };
        let platform = to_store_options(&options).expect("valid").platform;
        assert_eq!(platform.ios.apple.account_name, "phone");
        assert_eq!(platform.macos.apple.account_name, "desk");
        assert_eq!(platform.linux.account_name, "tux");
        assert_eq!(platform.windows.account_name, "all");
    }

    #[test]
    fn android_protection_options_are_passed_on() {
        let options = StoreOptions {
            android: Some(AndroidStoreOptions {
                enforce_biometrics: Some(true),
                require_strong_box: Some(true),
                biometric_type: Some("strongBiometricOnly".to_owned()),
                biometric_prompt_title: Some("Unlock".to_owned()),
                ..AndroidStoreOptions::default()
            }),
            ..StoreOptions::default()
        };
        let android = to_store_options(&options).expect("valid").platform.android;
        assert!(android.enforce_biometrics && android.require_strong_box);
        assert_eq!(
            android.biometric_type,
            AndroidBiometricType::StrongBiometricOnly
        );
        assert_eq!(android.biometric_prompt_title.as_deref(), Some("Unlock"));
    }

    #[test]
    fn an_unknown_biometric_type_is_an_error() {
        let options = StoreOptions {
            android: Some(AndroidStoreOptions {
                biometric_type: Some("face".to_owned()),
                ..AndroidStoreOptions::default()
            }),
            ..StoreOptions::default()
        };
        assert!(to_store_options(&options).is_err());
    }
}
