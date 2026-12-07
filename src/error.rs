use std::fmt;

#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    Locked,
    NotAvailable,
    InsecureContext,
    KeyInvalidated,
    Corrupt,
    AuthCancelled,
    AuthFailed,
    MissingEntitlement,
    InvalidKey,
    ResetFailed,
    KeyMissing,
    Backend,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecureStorageError {
    kind: ErrorKind,
    key: Option<String>,
    status: Option<i32>,
}

impl SecureStorageError {
    pub fn new(kind: ErrorKind) -> Self {
        Self {
            kind,
            key: None,
            status: None,
        }
    }

    #[must_use]
    pub fn with_key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    #[must_use]
    pub fn with_status(mut self, status: i32) -> Self {
        self.status = Some(status);
        self
    }

    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    pub fn status(&self) -> Option<i32> {
        self.status
    }

    pub fn code(&self) -> &'static str {
        match self.kind {
            ErrorKind::Locked => "ERR_SECURE_STORAGE_LOCKED",
            ErrorKind::NotAvailable | ErrorKind::InsecureContext => {
                "ERR_SECURE_STORAGE_NOT_AVAILABLE"
            }
            ErrorKind::KeyInvalidated => "ERR_SECURE_STORAGE_KEY_INVALIDATED",
            ErrorKind::KeyMissing => "ERR_SECURE_STORAGE_KEY_MISSING",
            ErrorKind::Corrupt => "ERR_SECURE_STORAGE_CORRUPT",
            ErrorKind::AuthCancelled => "ERR_SECURE_STORAGE_AUTH_CANCELLED",
            ErrorKind::AuthFailed => "ERR_SECURE_STORAGE_AUTH_FAILED",
            ErrorKind::MissingEntitlement => "ERR_SECURE_STORAGE_MISSING_ENTITLEMENT",
            ErrorKind::InvalidKey => "ERR_SECURE_STORAGE_INVALID_KEY",
            ErrorKind::ResetFailed => "ERR_SECURE_STORAGE_RESET_FAILED",
            ErrorKind::Backend => "ERR_SECURE_STORAGE_BACKEND",
        }
    }

    pub fn message(&self) -> &'static str {
        match self.kind {
            ErrorKind::Locked => "The store is locked. Unlock the device and try again.",
            ErrorKind::NotAvailable => {
                "This platform cannot do this here. Check the options and the platform's support."
            }
            ErrorKind::InsecureContext => {
                "A secure context is required: open the page over HTTPS, or on localhost."
            }
            ErrorKind::KeyInvalidated => {
                "The key for this data was invalidated, so the data cannot be read. Delete the key and write it again."
            }
            ErrorKind::KeyMissing => {
                "The key for this data is missing, so the data cannot be read. The data was kept, and nothing was deleted."
            }
            ErrorKind::Corrupt => "The stored data is damaged and cannot be decoded.",
            ErrorKind::AuthCancelled => "The user cancelled the authentication prompt.",
            ErrorKind::AuthFailed => "Authentication failed.",
            ErrorKind::MissingEntitlement => {
                "The app is not signed with the keychain access group it asks for. Add that group to the app's keychain-access-groups entitlement and sign the app with it."
            }
            ErrorKind::InvalidKey => "The key must not be empty or contain a NUL character.",
            ErrorKind::ResetFailed => {
                "The key was invalidated and the store was reset, but the data still cannot be used."
            }
            ErrorKind::Backend => "The platform's secret store failed.",
        }
    }
}

impl fmt::Display for SecureStorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())?;
        if let Some(key) = &self.key {
            write!(f, " (key {key:?})")?;
        }
        if let Some(status) = self.status {
            write!(f, " (status {status})")?;
        }
        Ok(())
    }
}

impl std::error::Error for SecureStorageError {}
