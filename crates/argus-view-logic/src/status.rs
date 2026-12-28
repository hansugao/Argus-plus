//! System readings for the status bar and tray.

use argus_core::Snapshot;
use argus_core::hardware::{BatteryStats, GpuStats, Hardware};

/// Keep unknown capacity separate from a measured zero load. Round only
/// for display, after the tray has checked the user's thresholds.
pub fn used_percent(used: u64, total: u64) -> Option<f64> {
    if total == 0 {
        return None;
    }
    Some(used as f64 / total as f64 * 100.)
}

/// Windows reports one system lifetime, even with several batteries installed.
pub fn runtime(hardware: &Hardware) -> Option<(&BatteryStats, u32)> {
    hardware.batteries.iter().find_map(|battery| {
        let seconds = battery.remaining?;
        (battery.state == "discharging" && !battery.plugged_in && (1..u32::MAX).contains(&seconds))
            .then_some((battery, seconds))
    })
}

/// Follow the monitor's default GPU even when another engine becomes busier.
pub fn dedicated(hardware: &Hardware) -> Option<&GpuStats> {
    crate::monitor_projection::main_gpu(hardware)
        .filter(|gpu| gpu.info.dedicated_total > 0 && !gpu.low_power)
}

pub fn started(snapshot: &Snapshot) -> Option<i64> {
    let uptime = i64::try_from(snapshot.system.uptime_ms).ok()?;
    snapshot.timestamp.checked_sub(uptime).filter(|ms| *ms > 0)
}

#[cfg(test)]
mod tests {
    use super::{dedicated, runtime, started, used_percent};
    use argus_core::Snapshot;
    use argus_core::hardware::{BatteryStats, GpuStats, Hardware};

    #[test]
    fn usage_keeps_fractions_and_distinguishes_missing_capacity() {
        assert_eq!(used_percent(0, 0), None);
        assert_eq!(used_percent(0, 8), Some(0.));
        assert_eq!(used_percent(3, 8), Some(37.5));
    }

    #[test]
    fn lifetime_is_one_valid_system_estimate_while_on_battery() {
        let mut hw = Hardware::default();
        assert!(runtime(&hw).is_none());
        let battery = |remaining| BatteryStats {
            state: "discharging",
            remaining,
            ..Default::default()
        };
        hw.batteries = vec![
            battery(None),
            battery(Some(0)),
            battery(Some(u32::MAX)),
            BatteryStats {
                plugged_in: true,
                ..battery(Some(900))
            },
            BatteryStats {
                state: "charging",
                ..battery(Some(900))
            },
        ];
        assert!(runtime(&hw).is_none());
        hw.batteries
            .extend([battery(Some(9070)), battery(Some(9070))]);
        assert_eq!(runtime(&hw).unwrap().1, 9070);
    }

    #[test]
    fn gpu_requires_a_known_capacity_and_stays_on_one_card() {
        let mut hw = Hardware::default();
        hw.gpus.push(GpuStats {
            util: 99.,
            ..Default::default()
        });
        assert!(dedicated(&hw).is_none());
        hw.gpus.push(GpuStats {
            dedicated_used: 3 << 30,
            ..Default::default()
        });
        std::sync::Arc::get_mut(&mut hw.gpus[1].info)
            .unwrap()
            .dedicated_total = 8 << 30;
        assert_eq!(dedicated(&hw).unwrap().dedicated_used, 3 << 30);
        hw.gpus[1].low_power = true;
        assert!(dedicated(&hw).is_none());
    }

    #[test]
    fn boot_time_uses_the_sample_clock_even_when_paused() {
        let mut snapshot = Snapshot {
            timestamp: 100_000,
            ..Default::default()
        };
        snapshot.system.uptime_ms = 80_000;
        assert_eq!(started(&snapshot), Some(20_000));
        snapshot.system.uptime_ms = u64::MAX;
        assert_eq!(started(&snapshot), None);
    }
}
