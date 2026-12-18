//! Explicit, per-live-session PC-control consent.
//!
//! This module does not perform input injection, capture, or shell execution.
//! It is the deny-by-default grant store. Actions must not call `allowed`
//! directly: they go through `lib.rs::pc_control_allowed`, which additionally
//! requires the PTY to still be running.

use dashmap::DashSet;

#[derive(Default)]
pub struct PcControlStore {
    granted: DashSet<String>,
}

impl PcControlStore {
    pub fn set(&self, session_id: &str, enabled: bool) -> bool {
        if enabled {
            self.granted.insert(session_id.to_string());
        } else {
            self.granted.remove(session_id);
        }
        self.granted.contains(session_id)
    }

    pub fn revoke(&self, session_id: &str) {
        self.granted.remove(session_id);
    }

    #[allow(dead_code)]
    pub fn allowed(&self, session_id: &str) -> bool {
        self.granted.contains(session_id)
    }
}

/// One line of the self-test report.
#[derive(serde::Serialize)]
pub struct Check {
    pub ok: bool,
    pub detail: String,
}

/// What PC control can do on this machine, found by trying it: take one screenshot, and name the tool that would
/// inject input and run its version/help output to prove it starts (nothing is clicked or typed).
#[derive(serde::Serialize)]
pub struct SelfTest {
    pub platform: String,
    pub screenshot: Check,
    pub input: Check,
}

pub fn selftest() -> SelfTest {
    let screenshot = match crate::capture::primary_screen() {
        Ok(c) => Check { ok: true, detail: format!("Captured the primary screen ({}x{}).", c.source_width, c.source_height) },
        Err(e) => Check { ok: false, detail: e.to_string() },
    };
    #[cfg(windows)]
    let input: anyhow::Result<String> = Ok("Windows SendInput".to_string());
    #[cfg(not(windows))]
    let input: anyhow::Result<String> = crate::pc_tools::probe_backend();
    let input = match input {
        Ok(tool) => Check { ok: true, detail: format!("Mouse and keyboard are driven with {tool}.") },
        Err(e) => Check { ok: false, detail: e.to_string() },
    };
    SelfTest { platform: std::env::consts::OS.to_string(), screenshot, input }
}

#[cfg(test)]
mod tests {
    use super::PcControlStore;

    #[test]
    fn permission_is_off_until_an_explicit_grant_and_revocable() {
        let store = PcControlStore::default();
        assert!(!store.allowed("p1"));
        assert!(store.set("p1", true));
        assert!(store.allowed("p1"));
        assert!(!store.set("p1", false));
        assert!(!store.allowed("p1"));
    }
}
