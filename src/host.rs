use nsh_core::JsonValue;

use crate::{
    error::{ErrorKind, SecureStorageError},
    options::{CallOptions, PlatformOptions},
    store::SecureStorage,
};

pub const HOST_CALLS: [&str; 7] = [
    "secureStorage.read",
    "secureStorage.write",
    "secureStorage.delete",
    "secureStorage.containsKey",
    "secureStorage.readAll",
    "secureStorage.deleteAll",
    "secureStorage.protectedDataAvailable",
];

#[cfg(target_os = "windows")]
const PLATFORM: &str = "windows";
#[cfg(target_os = "macos")]
const PLATFORM: &str = "macos";
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const PLATFORM: &str = "linux";

pub async fn answer_host_call(
    storage: SecureStorage,
    name: &str,
    data: &JsonValue,
) -> Result<JsonValue, String> {
    answer(storage, name, data)
        .await
        .map_err(|error| error.to_string())
}

async fn answer(
    storage: SecureStorage,
    name: &str,
    data: &JsonValue,
) -> Result<JsonValue, SecureStorageError> {
    let options = call_options(storage, data)?;
    Ok(match name {
        "secureStorage.read" => {
            let value = storage.read(key_of(data)?, &options).await?;
            serde_json::json!({ "value": value.as_ref().map(|value| value.as_str()) })
        }
        "secureStorage.write" => {
            let value = data["value"]
                .as_str()
                .ok_or_else(|| SecureStorageError::new(ErrorKind::Backend))?;
            storage.write(key_of(data)?, Some(value), &options).await?;
            JsonValue::Null
        }
        "secureStorage.delete" => {
            storage.delete(key_of(data)?, &options).await?;
            JsonValue::Null
        }
        "secureStorage.containsKey" => {
            let present = storage.contains_key(key_of(data)?, &options).await?;
            serde_json::json!({ "present": present })
        }
        "secureStorage.readAll" => {
            let entries: Vec<JsonValue> = storage
                .read_all(&options)
                .await?
                .iter()
                .map(|(key, value)| serde_json::json!({ "key": key, "value": value.as_str() }))
                .collect();
            serde_json::json!({ "entries": entries })
        }
        "secureStorage.deleteAll" => {
            storage.delete_all(&options).await?;
            JsonValue::Null
        }
        "secureStorage.protectedDataAvailable" => {
            serde_json::json!({ "available": storage.protected_data_available().await })
        }
        _ => return Err(SecureStorageError::new(ErrorKind::NotAvailable)),
    })
}

fn key_of(data: &JsonValue) -> Result<&str, SecureStorageError> {
    data["key"]
        .as_str()
        .ok_or_else(|| SecureStorageError::new(ErrorKind::InvalidKey))
}

fn call_options(
    storage: SecureStorage,
    data: &JsonValue,
) -> Result<CallOptions, SecureStorageError> {
    let mut options = CallOptions::default();
    let mut platform: PlatformOptions = storage.resolve(&options);
    if let Some(name) = data["options"]["storeName"].as_str() {
        platform = platform.with_store_name(name);
    }
    if let Some(block) = data["options"][PLATFORM].as_object() {
        for (name, value) in block {
            match (name.as_str(), value.as_str()) {
                _ if value.is_null() => {}
                ("accountName", Some(account)) => platform = platform.with_store_name(account),
                ("appId", Some(app)) => {
                    platform.linux.app_id = Some(app.to_owned());
                    platform.windows.app_id = Some(app.to_owned());
                    platform.macos.app_id = Some(app.to_owned());
                }
                _ => return Err(SecureStorageError::new(ErrorKind::NotAvailable)),
            }
        }
    }
    options.platform = Some(platform);
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(storage: SecureStorage, name: &str, data: JsonValue) -> Result<JsonValue, String> {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("a runtime")
            .block_on(answer_host_call(storage, name, &data))
    }

    #[test]
    fn the_host_calls_are_answered_in_the_shape_the_host_backend_reads() {
        let storage = SecureStorage::memory();
        let write = serde_json::json!({ "key": "k", "value": "v" });
        assert_eq!(run(storage, HOST_CALLS[1], write), Ok(JsonValue::Null));
        let key = serde_json::json!({ "key": "k" });
        assert_eq!(
            run(storage, HOST_CALLS[0], key.clone()),
            Ok(serde_json::json!({ "value": "v" }))
        );
        assert_eq!(
            run(storage, HOST_CALLS[3], key.clone()),
            Ok(serde_json::json!({ "present": true }))
        );
        assert_eq!(
            run(storage, HOST_CALLS[4], JsonValue::Null),
            Ok(serde_json::json!({ "entries": [{ "key": "k", "value": "v" }] }))
        );
        assert_eq!(
            run(storage, HOST_CALLS[5], JsonValue::Null),
            Ok(JsonValue::Null)
        );
        assert_eq!(
            run(storage, HOST_CALLS[0], key),
            Ok(serde_json::json!({ "value": null }))
        );
        assert_eq!(
            run(storage, HOST_CALLS[6], JsonValue::Null),
            Ok(serde_json::json!({ "available": true }))
        );
    }

    #[test]
    fn a_failure_carries_its_code_first() {
        let storage = SecureStorage::memory();
        let error = run(storage, HOST_CALLS[0], serde_json::json!({ "key": "" })).unwrap_err();
        assert!(
            error.starts_with("ERR_SECURE_STORAGE_INVALID_KEY: "),
            "{error}"
        );
        let options =
            serde_json::json!({ "key": "k", "options": { PLATFORM: { "keychainPath": "x" } } });
        let error = run(storage, HOST_CALLS[0], options).unwrap_err();
        assert!(
            error.starts_with("ERR_SECURE_STORAGE_NOT_AVAILABLE: "),
            "{error}"
        );
    }
}
