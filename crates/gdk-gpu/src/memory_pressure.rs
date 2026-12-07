//! Cache policy for the native Metal backend. No platform calls here so
//! pressure transitions and retention limits can be tested on every host.

#![cfg_attr(not(windows), allow(dead_code))]

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Pressure {
    #[default]
    Normal,
    Low,
    Critical,
}

impl Pressure {
    /// Leave room for CPU allocations and other applications sharing unified
    /// memory. This requests cache reclamation; it never rejects a live allocation.
    pub(crate) fn update_gpu(self, allocated: u64, working_set: u64) -> Self {
        if working_set == 0 {
            return Self::Normal;
        }
        let low = working_set / 3 * 2;
        let critical = working_set / 4 * 3;
        let recovered = working_set / 5 * 3;
        if allocated >= critical || (self == Self::Critical && allocated >= low) {
            Self::Critical
        } else if allocated >= low || (self != Self::Normal && allocated >= recovered) {
            Self::Low
        } else {
            Self::Normal
        }
    }

    /// macOS's reclaimable memory, with hysteresis so caches do not refill
    /// each time the available count crosses a single threshold.
    pub(crate) fn update(self, available: u64, total: u64) -> Self {
        if total == 0 {
            return Self::Normal;
        }
        // The native probe converts macOS's whole-percent count to bytes.
        // Round up here so that conversion does not turn 15% into 14%.
        let percent = available.min(total).saturating_mul(100).div_ceil(total);
        if percent < 8 || (self == Self::Critical && percent < 12) {
            Self::Critical
        } else if percent < 15 || (self != Self::Normal && percent < 20) {
            Self::Low
        } else {
            Self::Normal
        }
    }

    /// Free 8 MiB upload chunks and free 64 KiB descriptor chunks to retain.
    pub(crate) fn staging_limits(self) -> (usize, usize) {
        match self {
            Self::Normal => (32, 256),
            Self::Low => (4, 32),
            Self::Critical => (0, 0),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TextureTrim {
    pub(crate) keep_unused: u64,
    pub(crate) min_age: u64,
    pub(crate) max_count: usize,
}

/// Normal budgets preserve the warm cache. Under pressure, only idle,
/// CPU-fed textures are candidates, and each pass stays bounded.
pub(crate) fn texture_trim(
    ws: u64,
    console_ram: u64,
    live: u64,
    unused: u64,
    pressure: Pressure,
) -> Option<TextureTrim> {
    let (unused_high, unused_low, total_high, hard_high) = if ws > 0 {
        let uh = (console_ram / 4).min(ws / 8).clamp(1 << 30, 3 << 30);
        let th = (console_ram * 3 / 4).min(ws / 4).clamp(4 << 30, 10 << 30);
        (
            uh,
            uh / 2,
            th,
            th.saturating_add(2 << 30).min(ws * 3 / 8).max(th),
        )
    } else {
        let uh = (console_ram / 4).clamp(1 << 30, 3 << 30);
        let th = (console_ram * 3 / 4).clamp(4 << 30, 10 << 30);
        (uh, uh / 2, th, th.saturating_add(2 << 30))
    };
    let trim = match pressure {
        Pressure::Critical => TextureTrim {
            keep_unused: 0,
            min_age: 0,
            max_count: 4096,
        },
        Pressure::Low => TextureTrim {
            keep_unused: 128 << 20,
            min_age: 2,
            max_count: 4096,
        },
        Pressure::Normal => {
            let total = live.saturating_add(unused);
            if unused <= unused_high && total <= total_high {
                return None;
            }
            let hard = total > hard_high;
            let floor = if hard {
                0
            } else {
                (unused_low / 2).min(256 << 20)
            };
            TextureTrim {
                keep_unused: unused_low.min(total_high.saturating_sub(live)).max(floor),
                min_age: if total > total_high { 60 } else { 300 },
                max_count: if hard { usize::MAX } else { 256 },
            }
        }
    };
    (unused > trim.keep_unused).then_some(trim)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressure_recovers_with_hysteresis_and_missing_counts_fail_open() {
        let p = Pressure::Normal.update(14, 100);
        assert_eq!(p, Pressure::Low);
        assert_eq!(p.update(18, 100), Pressure::Low);
        assert_eq!(p.update(20, 100), Pressure::Normal);
        let p = p.update(7, 100);
        assert_eq!(p, Pressure::Critical);
        assert_eq!(p.update(11, 100), Pressure::Critical);
        assert_eq!(p.update(12, 100), Pressure::Low);
        assert_eq!(p.update(0, 0), Pressure::Normal);
        let total = 36 << 30;
        let available = |percent| total / 100 * percent;
        assert_eq!(Pressure::Normal.update(available(15), total), Pressure::Normal);
        assert_eq!(Pressure::Normal.update(available(8), total), Pressure::Low);
        assert_eq!(Pressure::Low.update(available(20), total), Pressure::Normal);
    }

    #[test]
    fn idle_textures_are_trimmed_under_pressure_below_normal_budget() {
        let (ws, ram, live, unused) = (28 << 30, 8 << 30, 2 << 30, 512 << 20);
        assert!(texture_trim(ws, ram, live, unused, Pressure::Normal).is_none());
        let low = texture_trim(ws, ram, live, unused, Pressure::Low).unwrap();
        assert_eq!(
            (low.keep_unused, low.min_age, low.max_count),
            (128 << 20, 2, 4096)
        );
        let critical = texture_trim(ws, ram, live, unused, Pressure::Critical).unwrap();
        assert_eq!(
            (critical.keep_unused, critical.min_age, critical.max_count),
            (0, 0, 4096)
        );
        assert!(texture_trim(ws, ram, live, 0, Pressure::Critical).is_none());
        assert!(texture_trim(ws, ram, live, 128 << 20, Pressure::Low).is_none());
    }

    #[test]
    fn normal_budget_keeps_a_warm_cache_and_bounds_total_bytes() {
        let p = texture_trim(28 << 30, 8 << 30, 5 << 30, 3 << 30, Pressure::Normal).unwrap();
        assert_eq!((p.keep_unused, p.min_age, p.max_count), (1 << 30, 60, 256));
        let p = texture_trim(0, 8 << 30, 9 << 30, 1 << 30, Pressure::Normal).unwrap();
        assert_eq!((p.keep_unused, p.max_count), (0, usize::MAX));
    }

    #[test]
    fn free_staging_retention_falls_with_pressure() {
        assert_eq!(Pressure::Normal.staging_limits(), (32, 256));
        assert_eq!(Pressure::Low.staging_limits(), (4, 32));
        assert_eq!(Pressure::Critical.staging_limits(), (0, 0));
    }

    #[test]
    fn gpu_allocations_trigger_reclamation_before_the_working_set_limit() {
        let ws = 30 << 30;
        assert_eq!(Pressure::Normal.update_gpu(19 << 30, ws), Pressure::Normal);
        assert_eq!(Pressure::Normal.update_gpu(20 << 30, ws), Pressure::Low);
        assert_eq!(Pressure::Low.update_gpu(23 << 30, ws), Pressure::Critical);
        assert_eq!(Pressure::Critical.update_gpu(21 << 30, ws), Pressure::Critical);
        assert_eq!(Pressure::Critical.update_gpu(19 << 30, ws), Pressure::Low);
        assert_eq!(Pressure::Low.update_gpu(17 << 30, ws), Pressure::Normal);
        assert_eq!(Pressure::Critical.update_gpu(23 << 30, 0), Pressure::Normal);
    }
}
