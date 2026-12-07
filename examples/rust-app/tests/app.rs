use std::time::SystemTime;

use nsh_core::prelude::*;
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_secure_storage::SecureStorage;
use nsh_testing::Headless;

#[component]
pub fn TestApp() -> impl IntoElement {
    rust_app::screen(SecureStorage::memory())
}

#[test]
fn saves_reads_and_deletes_in_memory() -> Result<(), String> {
    let config = EngineConfig {
        clock: Clock::manual(SystemTime::UNIX_EPOCH),
        ..EngineConfig::new(Root::of::<TestApp>())
    };
    let mut app = Headless::start(config).map_err(|e| format!("the engine did not start: {e}"))?;
    app.wait_for("ready")?;

    app.press("id:save").map_err(|e| e.to_string())?;
    app.wait_for("saved")?;

    app.press("id:read").map_err(|e| e.to_string())?;
    app.wait_for("read demo-value")?;

    app.press("id:delete").map_err(|e| e.to_string())?;
    app.wait_for("deleted")?;

    app.press("id:read").map_err(|e| e.to_string())?;
    app.wait_for("read absent")?;
    Ok(())
}
