//! Power state: battery presence and metered-network hints where available.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerState {
    pub on_battery: bool,
    pub battery_percent: Option<u8>,
}

/// Best-effort battery reading. Returns `None` when the platform exposes nothing.
pub fn power_state() -> Option<PowerState> {
    #[cfg(target_os = "linux")]
    {
        let supply = std::path::Path::new("/sys/class/power_supply");
        let mut on_battery = false;
        let mut percent = None;
        for entry in std::fs::read_dir(supply).ok()? {
            let e = entry.ok()?;
            let kind = std::fs::read_to_string(e.path().join("type")).unwrap_or_default();
            if kind.trim() == "Battery" {
                if let Ok(status) = std::fs::read_to_string(e.path().join("status")) {
                    on_battery = status.trim() != "Charging" && status.trim() != "Full";
                }
                if let (Ok(cap), Ok(full)) = (std::fs::read_to_string(e.path().join("energy_now")), std::fs::read_to_string(e.path().join("energy_full"))) {
                    let c: f64 = cap.trim().parse().ok()?;
                    let f: f64 = full.trim().parse().ok()?;
                    if f > 0.0 {
                        percent = Some(((c / f) * 100.0).min(100.0) as u8);
                    }
                }
            }
        }
        if !on_battery && percent.is_none() {
            return Some(PowerState { on_battery: false, battery_percent: None });
        }
        Some(PowerState { on_battery, battery_percent: percent })
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn power_state_does_not_panic() {
        let _ = super::power_state();
    }
}
