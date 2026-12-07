use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use keyring_core::Error as KeyringError;

use crate::error::{ErrorKind, SecureStorageError};

pub(crate) fn map_error(error: KeyringError) -> SecureStorageError {
    let kind = match &error {
        KeyringError::NoStorageAccess(inner) => no_storage_access(inner.as_ref()),
        KeyringError::PlatformFailure(inner) => platform_failure(inner.as_ref()),
        KeyringError::BadEncoding(_)
        | KeyringError::BadDataFormat(..)
        | KeyringError::BadStoreFormat(_)
        | KeyringError::Ambiguous(_) => ErrorKind::Corrupt,
        KeyringError::TooLong(..)
        | KeyringError::NoDefaultStore
        | KeyringError::NotSupportedByStore(_) => ErrorKind::NotAvailable,
        _ => ErrorKind::Backend,
    };
    SecureStorageError::new(kind)
}

fn no_storage_access(inner: &(dyn std::error::Error + Send + Sync + 'static)) -> ErrorKind {
    #[cfg(target_os = "linux")]
    if let Some(kind) = secret_service_kind(inner) {
        return kind;
    }
    let _ = inner;
    ErrorKind::Locked
}

fn platform_failure(inner: &(dyn std::error::Error + Send + Sync + 'static)) -> ErrorKind {
    #[cfg(target_os = "linux")]
    if let Some(kind) = secret_service_kind(inner) {
        return kind;
    }
    let _ = inner;
    ErrorKind::Backend
}

#[cfg(target_os = "linux")]
fn secret_service_kind(
    inner: &(dyn std::error::Error + Send + Sync + 'static),
) -> Option<ErrorKind> {
    use secret_service::Error as Service;
    use zbus::{Error as Zbus, fdo::Error as Fdo};

    Some(match inner.downcast_ref::<Service>()? {
        Service::Locked => ErrorKind::Locked,
        Service::NoResult | Service::Unavailable => ErrorKind::NotAvailable,
        Service::Prompt => ErrorKind::Locked,
        Service::PromptDisconnected => ErrorKind::Backend,
        Service::Zbus(Zbus::Connection(..)) => ErrorKind::NotAvailable,
        Service::ZbusFdo(
            Fdo::ServiceUnknown(_) | Fdo::NameHasNoOwner(_) | Fdo::AccessDenied(_),
        ) => ErrorKind::NotAvailable,
        _ => ErrorKind::Backend,
    })
}

pub(crate) fn encode_name(name: &str) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(name.as_bytes())
}

pub(crate) fn decode_name(encoded: &str) -> Option<String> {
    let bytes = BASE64_URL_SAFE_NO_PAD.decode(encoded).ok()?;
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::{decode_name, encode_name};

    #[test]
    fn encoded_names_are_safe_and_reverse() {
        for name in ["a/b\\c:d", "..", "ünï 🔑", "", "with spaces and \"quotes\""] {
            let encoded = encode_name(name);
            assert!(
                encoded
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                "{encoded:?} has only path-safe characters"
            );
            assert_eq!(decode_name(&encoded).as_deref(), Some(name));
        }
        assert_eq!(decode_name("not base64!"), None);
    }
}
