use std::{
    ffi::c_void,
    panic::{UnwindSafe, catch_unwind},
    ptr::NonNull,
};

use super::keystore::VaultError;

pub(crate) fn resolve(
    read: impl FnOnce() -> *mut c_void + UnwindSafe,
) -> Result<NonNull<c_void>, VaultError> {
    // `ndk_context::android_context()` panics if the host has not initialized it.
    let raw = catch_unwind(read).map_err(|_| VaultError::Failed)?;
    NonNull::new(raw).ok_or(VaultError::Failed)
}

pub(crate) fn vm_ptr() -> Result<NonNull<c_void>, VaultError> {
    resolve(|| ndk_context::android_context().vm())
}

pub(crate) fn context_ptr() -> Result<NonNull<c_void>, VaultError> {
    resolve(|| ndk_context::android_context().context())
}
