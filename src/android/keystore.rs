use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    error::{ErrorKind, SecureStorageError},
    options::{AndroidBiometricType, PlatformOptions},
};

const DEFAULT_NAMESPACE: &str = "nsh_secure_storage";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VaultError {
    Invalidated,
    Tag,
    NoStrongBox,
    Locked,
    Cancelled,
    AuthFailed,
    Unavailable,
    Failed,
}

impl VaultError {
    pub(crate) fn error(self) -> SecureStorageError {
        let kind = match self {
            Self::Invalidated => ErrorKind::KeyInvalidated,
            Self::Tag => ErrorKind::Corrupt,
            Self::NoStrongBox | Self::Unavailable => ErrorKind::NotAvailable,
            Self::Cancelled => ErrorKind::AuthCancelled,
            Self::AuthFailed => ErrorKind::AuthFailed,
            Self::Locked => ErrorKind::Locked,
            Self::Failed => ErrorKind::Backend,
        };
        SecureStorageError::new(kind)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Sealed {
    pub(crate) iv: Vec<u8>,
    pub(crate) data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Protection {
    pub(crate) auth: bool,
    pub(crate) per_operation: bool,
    pub(crate) strong_only: bool,
    pub(crate) strongbox: bool,
}

impl Protection {
    pub(crate) fn covers(self, wanted: Self) -> bool {
        self.union(wanted) == self
    }

    pub(crate) fn union(self, other: Self) -> Self {
        Self {
            auth: self.auth || other.auth,
            per_operation: self.per_operation || other.per_operation,
            strong_only: self.strong_only || other.strong_only,
            strongbox: self.strongbox || other.strongbox,
        }
    }
}

pub(crate) trait Keystore: Send + Sync {
    fn no_backup_dir(&self) -> Result<PathBuf, VaultError>;

    fn has_key(&self, policy: &Policy) -> Result<bool, VaultError>;

    fn create_key(&self, policy: &Policy) -> Result<(), VaultError>;

    fn delete_key(&self, policy: &Policy) -> Result<(), VaultError>;

    fn protection(&self, policy: &Policy) -> Result<Protection, VaultError>;

    fn authenticate(&self, policy: &Policy) -> Result<(), VaultError>;

    fn seal(&self, policy: &Policy, aad: &[u8], plaintext: &[u8]) -> Result<Sealed, VaultError>;

    fn open(
        &self,
        policy: &Policy,
        aad: &[u8],
        sealed: &Sealed,
    ) -> Result<Zeroizing<Vec<u8>>, VaultError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Policy {
    namespace: String,
    alias: Option<String>,
    pub(crate) reset_on_error: bool,
    pub(crate) user_auth: bool,
    pub(crate) per_operation: bool,
    pub(crate) strong_only: bool,
    pub(crate) strongbox: bool,
    pub(crate) confirmation_required: bool,
    pub(crate) prompt_title: String,
    pub(crate) prompt_subtitle: String,
    pub(crate) prompt_negative: String,
}

impl Policy {
    pub(crate) fn from_options(options: &PlatformOptions) -> Self {
        let android = &options.android;
        let or_default = |value: &Option<String>, default: &str| {
            value
                .clone()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| default.to_owned())
        };
        Self {
            namespace: or_default(&android.storage_namespace, DEFAULT_NAMESPACE),
            alias: None,
            reset_on_error: android.reset_on_error,
            user_auth: android.enforce_biometrics || android.require_biometrics_per_operation,
            per_operation: android.require_biometrics_per_operation,
            strong_only: android.biometric_type == AndroidBiometricType::StrongBiometricOnly,
            strongbox: android.require_strong_box,
            confirmation_required: android.require_biometric_confirmation,
            prompt_title: or_default(&android.biometric_prompt_title, "Authenticate to access"),
            prompt_subtitle: or_default(
                &android.biometric_prompt_subtitle,
                "Use biometrics or device credentials",
            ),
            prompt_negative: or_default(&android.biometric_prompt_negative_button, "Cancel"),
        }
    }

    pub(crate) fn namespace(&self) -> &str {
        &self.namespace
    }

    pub(crate) fn alias(&self) -> String {
        match &self.alias {
            Some(alias) => alias.clone(),
            None => format!("nsh-secure-storage.{}", self.namespace),
        }
    }

    pub(crate) fn generation_alias(&self, generation: u32) -> String {
        format!("nsh-secure-storage#{generation}.{}", self.namespace)
    }

    pub(crate) fn with_alias(&self, alias: Option<String>) -> Self {
        Self {
            alias,
            ..self.clone()
        }
    }

    pub(crate) fn protection(&self) -> Protection {
        Protection {
            auth: self.user_auth,
            per_operation: self.per_operation,
            strong_only: self.user_auth && self.strong_only,
            strongbox: self.strongbox,
        }
    }

    pub(crate) fn with_protection(&self, protection: Protection) -> Self {
        Self {
            user_auth: protection.auth,
            per_operation: protection.per_operation,
            strong_only: if protection.auth {
                protection.strong_only
            } else {
                self.strong_only
            },
            strongbox: protection.strongbox,
            ..self.clone()
        }
    }

    pub(crate) fn store_id(&self) -> String {
        format!("android|{}", self.namespace)
    }
}
