#![cfg(target_os = "ios")]

use std::{thread, time::Duration};

use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Root};
use nsh_secure_storage::SecureStorage;
use nsh_testing::Headless;
use objc2_foundation::NSNotificationCenter;
use objc2_ui_kit::UIApplicationProtectedDataWillBecomeUnavailable;

#[component]
pub fn Watcher() -> impl IntoElement {
    let heard = signal("nothing heard");
    let storage = SecureStorage::new(Default::default());
    let _subscription = storage.on_protected_data_change(move |available| {
        heard.set(if available {
            "heard available"
        } else {
            "heard unavailable"
        });
    });
    text(move || heard.get().to_owned())
}

#[test]
fn ios_a_change_posted_on_another_thread_reaches_the_listener() -> Result<(), String> {
    // why: NSH runs apps on a thread of their own, never the iOS main thread.
    thread::spawn(watch_from_an_engine_thread)
        .join()
        .map_err(|_| "the engine thread panicked".to_owned())?
}

fn watch_from_an_engine_thread() -> Result<(), String> {
    let config = EngineConfig::new(Root::of::<Watcher>());
    let mut app = Headless::start(config).map_err(|error| error.to_string())?;
    app.wait_for("nothing heard")?;
    thread::spawn(|| {
        // SAFETY: UIKit exports this name, and posting it carries no object.
        unsafe {
            NSNotificationCenter::defaultCenter()
                .postNotificationName_object(UIApplicationProtectedDataWillBecomeUnavailable, None);
        }
    })
    .join()
    .map_err(|_| "the listener panicked on the posting thread".to_owned())?;
    app.run_for(Duration::from_millis(200))?;
    app.wait_for("heard unavailable")?;
    Ok(())
}
