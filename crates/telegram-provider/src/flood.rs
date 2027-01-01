//! Flood-wait aware retry gate shared by all Telegram calls.

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use rustidrive_app_core::{RustDriveError, Result};

/// Minimum spacing between requests after a flood wait was observed.
const THROTTLE_QUIET_MS: u64 = 60_000;
const MIN_INTERVAL_MS: u64 = 250;

pub struct FloodGate {
    blocked_until_ms: AtomicI64,
    throttle_until_ms: AtomicI64,
    next_slot_ms: AtomicI64,
}

impl Default for FloodGate {
    fn default() -> Self {
        Self::new()
    }
}

impl FloodGate {
    pub fn new() -> Self {
        Self { blocked_until_ms: AtomicI64::new(0), throttle_until_ms: AtomicI64::new(0), next_slot_ms: AtomicI64::new(0) }
    }

    fn now() -> i64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
    }

    /// Waits until the gate allows a request, pacing requests while throttled.
    pub async fn wait_turn(&self) -> Result<()> {
        loop {
            let now = Self::now();
            let blocked = self.blocked_until_ms.load(Ordering::SeqCst);
            let throttle = self.throttle_until_ms.load(Ordering::SeqCst);
            let mut target = blocked.min(now + 3_600_000);
            if throttle > now {
                let slot = self.next_slot_ms.load(Ordering::SeqCst);
                if slot > now {
                    target = target.max(slot);
                }
                self.next_slot_ms.store(now.max(slot) + MIN_INTERVAL_MS as i64, Ordering::SeqCst);
            }
            if target <= now {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis((target - now).clamp(50, 60_000) as u64)).await;
        }
    }

    /// Records a flood wait of `seconds` and returns the error to surface if retrying is pointless.
    pub fn record(&self, seconds: u64) -> RustDriveError {
        let now = Self::now();
        let until = now + (seconds as i64 + 1) * 1000;
        self.blocked_until_ms.fetch_max(until, Ordering::SeqCst);
        self.throttle_until_ms.fetch_max(until + THROTTLE_QUIET_MS as i64, Ordering::SeqCst);
        RustDriveError::FloodWait(seconds)
    }
}

/// Classifies an `InvocationError`: flood waits become [`RustDriveError::FloodWait`], everything
/// else becomes a provider error with the message redacted by the caller.
pub fn classify(e: &grammers_mtsender::InvocationError, gate: &FloodGate) -> RustDriveError {
    if let grammers_mtsender::InvocationError::Rpc(rpc) = e {
        let secs = crate::limits::flood_wait_seconds(&rpc.name).or_else(|| rpc.value.map(|v| v as u64));
        if rpc.name.starts_with("FLOOD") {
            if let Some(s) = secs {
                return gate.record(s);
            }
        }
        return RustDriveError::Provider(format!("Telegram {}: {}", rpc.name, rpc.code));
    }
    RustDriveError::Provider(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn gate_opens_after_wait() {
        let g = FloodGate::new();
        g.wait_turn().await.unwrap();
        let err = g.record(0);
        assert!(matches!(err, RustDriveError::FloodWait(0)));
        // record(0) sets blocked_until = now + 1000ms; wait_turn must eventually pass.
        tokio::time::timeout(Duration::from_secs(5), g.wait_turn()).await.unwrap().unwrap();
    }
}
