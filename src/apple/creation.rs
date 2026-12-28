use std::{
    ptr,
    time::{SystemTime, UNIX_EPOCH},
};

use core_foundation::base::{CFType, CFTypeRef, TCFType};
use security_framework_sys::{
    base::{SecKeychainAttribute, SecKeychainAttributeList},
    item::{kSecMatchLimit, kSecReturnRef},
    keychain_item::SecKeychainItemModifyAttributesAndData,
};

use super::{
    ops::{Dict, bool_value, constant, copy_matching, put},
    status::from_status,
    sys::{ERR_SEC_ITEM_NOT_FOUND, kSecMatchLimitOne},
};
use crate::error::SecureStorageError;

const CREATION_DATE_TAG: [u8; 4] = *b"cdat";

pub(super) fn apply(mut query: Dict, date: SystemTime) -> Result<(), SecureStorageError> {
    // SAFETY: Security's constants are initialized by the framework before this code runs.
    let (return_ref, limit, one) = unsafe { (kSecReturnRef, kSecMatchLimit, kSecMatchLimitOne) };
    put(&mut query, return_ref, bool_value(true));
    put(&mut query, limit, constant(one));
    let mut found: CFTypeRef = ptr::null();
    match copy_matching(&query, Some(&mut found)) {
        0 => {}
        ERR_SEC_ITEM_NOT_FOUND => return Ok(()),
        status => return Err(from_status(status)),
    }
    // SAFETY: a successful SecItemCopyMatching returns a retained reference the caller owns.
    let item = unsafe { CFType::wrap_under_create_rule(found) };
    let mut text = keychain_time(date).into_bytes();
    let mut attribute = SecKeychainAttribute {
        tag: u32::from_be_bytes(CREATION_DATE_TAG),
        length: u32::try_from(text.len()).unwrap_or(u32::MAX),
        data: text.as_mut_ptr().cast(),
    };
    let list = SecKeychainAttributeList {
        count: 1,
        attr: &mut attribute,
    };
    // SAFETY: the query asked for a file keychain item reference, and the list, the attribute
    // and its bytes outlive the call. No data is passed, so the value is left as it is.
    let status = unsafe {
        SecKeychainItemModifyAttributesAndData(item.as_CFTypeRef() as _, &list, 0, ptr::null())
    };
    match status {
        0 => Ok(()),
        status => Err(from_status(status)),
    }
}

fn keychain_time(date: SystemTime) -> String {
    let seconds = match date.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).unwrap_or(i64::MAX),
        Err(error) => {
            let before = error.duration();
            let whole = i64::try_from(before.as_secs()).unwrap_or(i64::MAX);
            -whole - i64::from(before.subsec_nanos() > 0)
        }
    };
    let (days, time) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let (hour, minute, second) = (time / 3_600, time / 60 % 60, time % 60);
    format!("{year:04}{month:02}{day:02}{hour:02}{minute:02}{second:02}Z\0")
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::keychain_time;

    #[test]
    fn dates_are_written_the_way_the_file_keychain_stores_them() {
        let after = |seconds| keychain_time(UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(after(0), "19700101000000Z\0");
        assert_eq!(after(951_827_696), "20000229123456Z\0");
        assert_eq!(after(1_000_000_000), "20010909014640Z\0");
        assert_eq!(
            keychain_time(UNIX_EPOCH - Duration::from_millis(1)),
            "19691231235959Z\0"
        );
    }
}
