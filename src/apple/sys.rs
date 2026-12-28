use core_foundation::string::CFStringRef;
use core_foundation_sys::base::OSStatus;

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    #[cfg(target_os = "macos")]
    pub fn SecKeychainGetStatus(keychain: *const std::ffi::c_void, status: *mut u32) -> OSStatus;
    pub static kSecAttrAccessible: CFStringRef;
    pub static kSecAttrCreationDate: CFStringRef;
    pub static kSecAttrModificationDate: CFStringRef;
    pub static kSecAttrIsInvisible: CFStringRef;
    pub static kSecAttrIsNegative: CFStringRef;
    pub static kSecMatchLimitOne: CFStringRef;
    pub static kSecUseOperationPrompt: CFStringRef;
    #[cfg(target_os = "macos")]
    pub static kSecUseDataProtectionKeychain: CFStringRef;
    pub static kSecUseAuthenticationUIAllow: CFStringRef;
    pub static kSecUseAuthenticationUIFail: CFStringRef;
}

pub const ERR_SEC_USER_CANCELED: OSStatus = -128;
pub const ERR_SEC_NOT_AVAILABLE: OSStatus = -25291;
pub const ERR_SEC_AUTH_FAILED: OSStatus = -25293;
pub const ERR_SEC_NO_SUCH_KEYCHAIN: OSStatus = -25294;
pub const ERR_SEC_DUPLICATE_ITEM: OSStatus = -25299;
pub const ERR_SEC_ITEM_NOT_FOUND: OSStatus = -25300;
pub const ERR_SEC_INTERACTION_NOT_ALLOWED: OSStatus = -25308;
pub const ERR_SEC_DECODE: OSStatus = -26275;
pub const ERR_SEC_MISSING_ENTITLEMENT: OSStatus = -34018;

#[cfg(target_os = "macos")]
pub const K_SEC_UNLOCK_STATE_STATUS: u32 = 1;
