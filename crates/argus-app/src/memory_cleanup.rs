//! Background memory maintenance policy. Sampling only submits bounded jobs;
//! Windows calls and service RPC never run on the sampling or UI thread.
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AutoCleanup {
    pub operation: argus_core::memory_cleanup::CleanupOperation,
    pub enabled: bool,
    pub threshold: u8,
    pub cooldown_seconds: u32,
}
impl Default for AutoCleanup {
    fn default() -> Self {
        Self {
            operation: argus_core::memory_cleanup::CleanupOperation::WorkingSets,
            enabled: false,
            threshold: 90,
            cooldown_seconds: 300,
        }
    }
}
impl AutoCleanup {
    pub fn valid(self) -> bool {
        (50..=99).contains(&self.threshold) && (60..=3600).contains(&self.cooldown_seconds)
    }
}

#[derive(Default)]
struct Policy {
    config: AutoCleanup,
    high_since: Option<Instant>,
    last: Option<Instant>,
}
impl Policy {
    fn tick(&mut self, usage: f64, now: Instant) -> bool {
        if !self.config.enabled || !self.config.valid() || !usage.is_finite() {
            self.high_since = None;
            return false;
        }
        if usage < f64::from(self.config.threshold) {
            self.high_since = None;
            return false;
        }
        let since = *self.high_since.get_or_insert(now);
        if now.saturating_duration_since(since) < Duration::from_secs(10)
            || self.last.is_some_and(|last| {
                now.saturating_duration_since(last)
                    < Duration::from_secs(self.config.cooldown_seconds as u64)
            })
        {
            return false;
        }
        self.last = Some(now);
        self.high_since = None;
        true
    }
}

#[cfg(windows)]
pub struct Worker {
    policy: Policy,
    tx: std::sync::mpsc::SyncSender<AutoCleanup>,
    config: std::sync::Arc<std::sync::Mutex<AutoCleanup>>,
}
#[cfg(windows)]
impl Worker {
    pub fn spawn() -> Self {
        use argus_core::memory_cleanup::CleanupStatus;
        let (tx, rx) = std::sync::mpsc::sync_channel::<AutoCleanup>(1);
        let config = std::sync::Arc::new(std::sync::Mutex::new(AutoCleanup::default()));
        let current = config.clone();
        std::thread::Builder::new().name("argus-auto-memory-cleanup".into()).spawn(move || {
            while let Ok(requested) = rx.recv() {
                // A disabled/changed setting invalidates any queued work.
                if *current.lock().unwrap() != requested || !requested.enabled { continue; }
                let operation = requested.operation;
                let result = if argus_core::privilege::is_elevated() {
                    Some(argus_core::memory_cleanup::execute(operation))
                } else {
                    match argus_service::route(argus_service::Operation::MemoryCleanup { operation }) {
                        Ok(argus_service::Routed::Replied(reply)) => match *reply {
                            argus_service::Reply::MemoryCleanup(report) => Some(report), _ => None,
                        },
                        _ => None,
                    }
                };
                match result {
                    Some(report) => {
                        log::info!("automatic memory cleanup: threshold={}; status={:?}; elapsed_ms={}", requested.threshold, report.status, report.elapsed_ms);
                        if report.status != CleanupStatus::Succeeded {
                            argus_core::diagnostics::warn("automatic memory cleanup", format!("status={:?}", report.status));
                        }
                    }
                    None => argus_core::diagnostics::warn("automatic memory cleanup", "authorized compatible service unavailable; no local fallback"),
                }
            }
        }).expect("memory cleanup worker");
        Self {
            policy: Policy::default(),
            tx,
            config,
        }
    }
    pub fn configure(&mut self, config: AutoCleanup) {
        *self.config.lock().unwrap() = config;
        self.policy.config = config;
        self.policy.high_since = None;
        // Preserve cooldown through settings changes.
    }
    pub fn observe(&mut self, stats: &argus_core::SystemStats) {
        if stats.mem_total == 0 {
            return;
        }
        let usage = stats.mem_used as f64 / stats.mem_total as f64 * 100.;
        if self.policy.tick(usage, Instant::now()) {
            let _ = self.tx.try_send(self.policy.config);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_settings_preserve_the_auto_cleanup_configuration() {
        let settings: crate::settings::Settings = serde_json::from_str(
            r#"{"memoryCleanup":{"enabled":true,"threshold":87,"cooldownSeconds":600}}"#,
        )
        .unwrap();
        assert_eq!(
            settings.memory_cleanup,
            AutoCleanup {
                enabled: true,
                threshold: 87,
                cooldown_seconds: 600,
                operation: argus_core::memory_cleanup::CleanupOperation::WorkingSets,
            }
        );
        let restored: crate::settings::Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(restored.memory_cleanup, settings.memory_cleanup);
        assert!(!crate::settings::Settings::default().memory_cleanup.enabled);
    }
    #[test]
    fn sustained_threshold_cooldown_and_disable() {
        let now = Instant::now();
        let mut policy = Policy::default();
        assert!(!policy.tick(95., now));
        policy.config.enabled = true;
        assert!(!policy.tick(95., now));
        assert!(!policy.tick(89., now + Duration::from_secs(9)));
        assert!(!policy.tick(95., now + Duration::from_secs(10)));
        assert!(policy.tick(95., now + Duration::from_secs(20)));
        assert!(!policy.tick(95., now + Duration::from_secs(21)));
        assert!(!policy.tick(95., now + Duration::from_secs(319)));
        assert!(policy.tick(95., now + Duration::from_secs(320)));
        policy.config.enabled = false;
        assert!(!policy.tick(99., now + Duration::from_secs(1000)));
    }
    #[test]
    fn settings_round_trip_and_validation() {
        let settings: AutoCleanup =
            serde_json::from_str(r#"{"enabled":true,"threshold":85}"#).unwrap();
        assert_eq!(settings.cooldown_seconds, 300);
        assert!(settings.valid());
        assert!(
            !AutoCleanup {
                threshold: 0,
                ..settings
            }
            .valid()
        );
        assert!(
            !AutoCleanup {
                cooldown_seconds: 0,
                ..settings
            }
            .valid()
        );
    }
}
