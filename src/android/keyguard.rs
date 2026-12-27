use std::{
    future::Future,
    pin::pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::{self, Thread},
    time::{Duration, Instant},
};

use nsh::{
    activity::{self, ActivityError},
    jni::objects::{JObject, JValue},
};

use super::keystore::VaultError;

const LIMIT: Duration = Duration::from_secs(120);

struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn wait<F: Future>(future: F) -> Option<F::Output> {
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    let deadline = Instant::now() + LIMIT;
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return Some(output);
        }
        let left = deadline.checked_duration_since(Instant::now())?;
        thread::park_timeout(left);
    }
}

pub(super) fn confirm(title: &str, description: &str) -> Result<(), VaultError> {
    let answer = nsh::with_env(|env| {
        let application = ndk_context::android_context().context();
        // SAFETY: ndk_context holds a global reference to the application for the life of the process.
        let application = unsafe { JObject::from_raw(application.cast()) };
        let service = env.new_string("keyguard")?;
        let keyguard = env
            .call_method(
                &application,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[JValue::Object(&service)],
            )?
            .l()?;
        let title = env.new_string(title)?;
        let description = env.new_string(description)?;
        let intent = env
            .call_method(
                &keyguard,
                "createConfirmDeviceCredentialIntent",
                "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/Intent;",
                &[JValue::Object(&title), JValue::Object(&description)],
            )?
            .l()?;
        if intent.is_null() {
            return Ok(None);
        }
        // why: NSH's future borrows the env and the intent, so it is awaited before they go.
        Ok(Some(wait(activity::start_for_result(env, &intent))))
    })
    .map_err(|_| VaultError::Failed)?
    .ok_or(VaultError::Unavailable)?;
    match answer {
        Some(Ok(result)) if result.code == activity::RESULT_OK => Ok(()),
        Some(Ok(_)) => Err(VaultError::Cancelled),
        Some(Err(
            ActivityError::NotStarted | ActivityError::NoActivity(_) | ActivityError::NotFound,
        )) => Err(VaultError::Unavailable),
        Some(Err(_)) => Err(VaultError::Failed),
        None => Err(VaultError::AuthFailed),
    }
}
