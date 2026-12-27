
use nsh_secure_storage::{ReadOptions, SecureStorage, SecureStorageError, WriteOptions};

pub async fn save_token(
    storage: SecureStorage,
    token: &str,
) -> Result<Option<String>, SecureStorageError> {
    storage
        .write("token", Some(token), &WriteOptions::default())
        .await?;
    let saved = storage.read("token", &ReadOptions::default()).await?;
    Ok(saved.map(|value| value.to_string()))
}
