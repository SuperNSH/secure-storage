use std::{path::PathBuf, time::SystemTime};

#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SecureStorageOptions {
    pub platform: PlatformOptions,
}

#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallOptions {
    pub platform: Option<PlatformOptions>,
}

pub type WriteOptions = CallOptions;
pub type ReadOptions = CallOptions;
pub type ContainsKeyOptions = CallOptions;
pub type DeleteOptions = CallOptions;
pub type ReadAllOptions = CallOptions;
pub type DeleteAllOptions = CallOptions;

#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlatformOptions {
    pub ios: IosOptions,
    pub macos: MacOsOptions,
    pub android: AndroidOptions,
    pub windows: WindowsOptions,
    pub linux: LinuxOptions,
    pub web: WebOptions,
}

impl PlatformOptions {
    #[must_use]
    pub fn with_store_name(mut self, name: &str) -> Self {
        self.ios.apple.account_name = name.to_owned();
        self.macos.apple.account_name = name.to_owned();
        self.android.storage_namespace = Some(name.to_owned());
        self.windows.account_name = name.to_owned();
        self.linux.account_name = name.to_owned();
        self.web.db_name = name.to_owned();
        self
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum KeychainAccessibility {
    Passcode,
    Unlocked,
    #[default]
    UnlockedThisDevice,
    FirstUnlock,
    FirstUnlockThisDevice,
}

#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccessControlFlag {
    DevicePasscode,
    BiometryAny,
    BiometryCurrentSet,
    UserPresence,
    Watch,
    Or,
    And,
    ApplicationPassword,
    PrivateKeyUsage,
}

#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuthenticationUi {
    Allow,
    Fail,
    Skip,
}

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppleOptions {
    pub account_name: String,
    pub group_id: Option<String>,
    pub accessibility: KeychainAccessibility,
    pub synchronizable: bool,
    pub access_control_flags: Vec<AccessControlFlag>,
    pub operation_prompt: Option<String>,
    pub label: Option<String>,
    pub description: Option<String>,
    pub comment: Option<String>,
    pub is_invisible: Option<bool>,
    pub is_negative: Option<bool>,
    pub result_limit: Option<usize>,
    pub creation_date: Option<SystemTime>,
    pub last_modified_date: Option<SystemTime>,
    pub should_return_persistent_reference: Option<bool>,
    pub authentication_ui: Option<AuthenticationUi>,
    pub use_secure_enclave: bool,
    pub previous_account_name: Option<String>,
    pub previous_group_id: Option<String>,
}

impl Default for AppleOptions {
    fn default() -> Self {
        Self {
            account_name: "nsh_secure_storage".to_owned(),
            group_id: None,
            accessibility: KeychainAccessibility::default(),
            synchronizable: false,
            access_control_flags: Vec::new(),
            operation_prompt: None,
            label: None,
            description: None,
            comment: None,
            is_invisible: None,
            is_negative: None,
            result_limit: None,
            creation_date: None,
            last_modified_date: None,
            should_return_persistent_reference: None,
            authentication_ui: None,
            use_secure_enclave: false,
            previous_account_name: None,
            previous_group_id: None,
        }
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IosOptions {
    pub apple: AppleOptions,
}

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacOsOptions {
    pub apple: AppleOptions,
    pub uses_data_protection_keychain: bool,
    pub keychain_path: Option<PathBuf>,
    pub app_id: Option<String>,
    pub login_keychain_fallback: bool,
}

impl Default for MacOsOptions {
    fn default() -> Self {
        Self {
            apple: AppleOptions::default(),
            uses_data_protection_keychain: true,
            keychain_path: None,
            app_id: None,
            login_keychain_fallback: true,
        }
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidOptions {
    pub reset_on_error: bool,
    pub enforce_biometrics: bool,
    pub require_strong_box: bool,
    pub require_biometrics_per_operation: bool,
    pub biometric_type: AndroidBiometricType,
    pub require_biometric_confirmation: bool,
    pub storage_namespace: Option<String>,
    pub biometric_prompt_title: Option<String>,
    pub biometric_prompt_subtitle: Option<String>,
    pub biometric_prompt_negative_button: Option<String>,
}

impl Default for AndroidOptions {
    fn default() -> Self {
        Self {
            reset_on_error: false,
            enforce_biometrics: false,
            require_strong_box: false,
            require_biometrics_per_operation: false,
            biometric_type: AndroidBiometricType::default(),
            require_biometric_confirmation: true,
            storage_namespace: None,
            biometric_prompt_title: None,
            biometric_prompt_subtitle: None,
            biometric_prompt_negative_button: None,
        }
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AndroidBiometricType {
    StrongBiometricOnly,
    #[default]
    BiometricOrDeviceCredential,
}

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsOptions {
    pub app_id: Option<String>,
    pub account_name: String,
    pub reset_on_error: bool,
}

impl Default for WindowsOptions {
    fn default() -> Self {
        Self {
            app_id: None,
            account_name: "nsh_secure_storage".to_owned(),
            reset_on_error: false,
        }
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinuxOptions {
    pub account_name: String,
    pub app_id: Option<String>,
    pub read_shared_items: bool,
    pub prompt_timeout_ms: u32,
}

impl Default for LinuxOptions {
    fn default() -> Self {
        Self {
            account_name: "nsh_secure_storage".to_owned(),
            app_id: None,
            read_shared_items: true,
            prompt_timeout_ms: 120_000,
        }
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebOptions {
    pub db_name: String,
    pub use_session_storage: bool,
}

impl Default for WebOptions {
    fn default() -> Self {
        Self {
            db_name: "nsh_secure_storage".to_owned(),
            use_session_storage: false,
        }
    }
}
