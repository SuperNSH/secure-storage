use nsh_core::prelude::*;

use crate::{
    AccessControlFlag, AuthenticationUi, KeychainAccessibility, SecureStorage, SecureStorageError,
    SecureStorageOptions,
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

fn to_store_options(options: &StoreOptions) -> Result<SecureStorageOptions, String> {
    let mut store = SecureStorageOptions::default();
    let mut apple = store.platform.macos.apple.clone();
    if let Some(name) = &options.account_name {
        apple.account_name = name.clone();
    }
    apple.group_id = options.group_id.clone();
    apple.operation_prompt = options.operation_prompt.clone();
    if let Some(synchronizable) = options.synchronizable {
        apple.synchronizable = synchronizable;
    }
    if let Some(level) = &options.accessibility {
        apple.accessibility = match level.as_str() {
            "passcode" => KeychainAccessibility::Passcode,
            "unlocked" => KeychainAccessibility::Unlocked,
            "unlockedThisDevice" => KeychainAccessibility::UnlockedThisDevice,
            "firstUnlock" => KeychainAccessibility::FirstUnlock,
            "firstUnlockThisDevice" => KeychainAccessibility::FirstUnlockThisDevice,
            other => return Err(format!("accessibility: unknown level {other:?}")),
        };
    }
    if let Some(flags) = &options.access_control_flags {
        apple.access_control_flags = flags
            .iter()
            .map(|flag| match flag.as_str() {
                "devicePasscode" => Ok(AccessControlFlag::DevicePasscode),
                "biometryAny" => Ok(AccessControlFlag::BiometryAny),
                "biometryCurrentSet" => Ok(AccessControlFlag::BiometryCurrentSet),
                "userPresence" => Ok(AccessControlFlag::UserPresence),
                "watch" => Ok(AccessControlFlag::Watch),
                "or" => Ok(AccessControlFlag::Or),
                "and" => Ok(AccessControlFlag::And),
                "applicationPassword" => Ok(AccessControlFlag::ApplicationPassword),
                "privateKeyUsage" => Ok(AccessControlFlag::PrivateKeyUsage),
                other => Err(format!("accessControlFlags: unknown flag {other:?}")),
            })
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
    store.platform.ios.apple = apple.clone();
    store.platform.macos.apple = apple;
    if let Some(reset) = options.reset_on_error {
        store.platform.android.reset_on_error = reset;
    }
    let mac = &mut store.platform.macos;
    if let Some(uses) = options.uses_data_protection_keychain {
        mac.uses_data_protection_keychain = uses;
    }
    mac.keychain_path = options.keychain_path.as_ref().map(Into::into);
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
}
