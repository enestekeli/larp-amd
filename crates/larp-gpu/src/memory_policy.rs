//! Optional memory policy for a 12 GiB discrete GPU and a 16 GiB host.
//! Inspired by XMEM's bounded residency reserve and the legacy Victory
//! dual-segment pressure policy. This is not XMEM's page migration engine.

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pressure {
    pub(crate) host: bool,
    pub(crate) shared: bool,
}

impl Pressure {
    pub(crate) fn update(self, physical: Option<u64>, commit: Option<u64>, shared: Option<(u64, u64)>) -> Self {
        let phys_limit = if self.host { 2560 * MIB } else { 1536 * MIB };
        let commit_limit = if self.host { 3 * GIB } else { 2 * GIB };
        let host = if physical.is_none() && commit.is_none() {
            self.host
        } else {
            physical.is_some_and(|n| n <= phys_limit) || commit.is_some_and(|n| n <= commit_limit)
                || (self.host && (physical.is_none() || commit.is_none()))
        };
        let shared = shared.filter(|&(budget, _)| budget != 0).map_or(self.shared, |(budget, used)| {
            let percent = if self.shared { 75 } else { 85 };
            u128::from(used) * 100 >= u128::from(budget) * percent
        });
        Self { host, shared }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Policy {
    pub(crate) enabled: bool,
    pub(crate) pressure: Pressure,
}

impl Policy {
    pub(crate) fn target(self, budget: u64) -> u64 {
        let margin = if !self.enabled {
            (budget / 16).max(256 * MIB)
        } else if self.pressure.host || self.pressure.shared {
            (budget / 8).max(768 * MIB)
        } else {
            (budget / 12).max(768 * MIB)
        };
        budget.saturating_sub(margin)
    }

    pub(crate) fn reserve(self, budget: u64) -> u64 {
        if self.enabled && (self.pressure.host || self.pressure.shared) {
            (budget / 32).clamp(128 * MIB, 384 * MIB)
        } else {
            (budget / 16).clamp(256 * MIB, GIB)
        }
    }

    /// Bound idle texture retention, not live textures or pending GPU work.
    pub(crate) fn kept_cap(self, budget: u64, explicit: Option<u64>) -> Option<u64> {
        if !self.enabled {
            return explicit;
        }
        let auto = if self.pressure.host || self.pressure.shared {
            (budget / 32).min(256 * MIB)
        } else {
            (budget / 8).min(GIB)
        };
        Some(explicit.map_or(auto, |cap| cap.min(auto)))
    }

    pub(crate) fn placement_limit(self, budget: u64) -> u64 {
        // A RAM-only shortage should not force more optional copies into RAM
        // while there is room on the card. Shared spill instead stays conservative.
        let percent = if self.enabled && self.pressure.host && !self.pressure.shared { 85 } else { 80 };
        (budget / 100 * percent).min(self.target(budget))
    }
}

/// A launch-time streaming limit for the explicit 12 GiB profile. Do not
/// change the title's live budget: its jobs may retry refused requests.
pub(crate) fn stream_budget(process: u64, physical: u64) -> Option<u64> {
    if physical < 10 * GIB || physical > 13 * GIB || process < 3 * GIB {
        return None;
    }
    Some((process.min(physical) / 5 * 2).min(4608 * MIB) & !0xffff)
}

/// Reserve a pool counter without transiently exceeding its cap.
pub(crate) fn reserve_counter(counter: &std::sync::atomic::AtomicU64, bytes: u64, limit: u64) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    counter.fetch_update(Relaxed, Relaxed, |used| used.checked_add(bytes).filter(|&n| n <= limit)).is_ok()
}

pub(crate) fn can_admit(used: u64, already: u64, bytes: u64, limit: u64) -> bool {
    used.checked_add(already).and_then(|n| n.checked_add(bytes)).is_some_and(|n| n <= limit)
}

pub(crate) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_MEMORY_PROFILE").is_ok_and(|s| s.trim().eq_ignore_ascii_case("rdna3-12gb")))
}

pub(crate) fn host_headroom() -> (Option<u64>, Option<u64>) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: a sized output structure for the Windows memory query.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return (None, None);
    }
    (Some(m.ullAvailPhys), Some(m.ullAvailPageFile))
}

/// Estimate unreflected growth conservatively. A pending allocation may
/// already be visible to DXGI; temporary double counting is safer than
/// admitting another copy using the same headroom.
pub(crate) fn outstanding(grown: u64, placed: u64, pending: u64) -> u64 {
    grown.saturating_add(placed).saturating_add(pending)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dual_pressure_enters_early_and_recovers_with_hysteresis() {
        let p = Pressure::default().update(Some(GIB), Some(4 * GIB), Some((8 * GIB, 7 * GIB)));
        assert_eq!(p, Pressure { host: true, shared: true });
        assert_eq!(p.update(Some(2 * GIB), Some(4 * GIB), Some((8 * GIB, 6 * GIB))), p);
        assert_eq!(p.update(None, None, None), p);
        assert_eq!(p.update(Some(4 * GIB), Some(4 * GIB), Some((8 * GIB, 5 * GIB))), Pressure::default());
        assert!(Pressure::default().update(Some(4 * GIB), Some(GIB), None).host);
    }

    #[test]
    fn profile_preserves_headroom_without_changing_default_target() {
        let b = 11 * GIB;
        let stock = Policy::default();
        let normal = Policy { enabled: true, pressure: Pressure::default() };
        let tight = Policy { enabled: true, pressure: Pressure { host: true, shared: false } };
        assert_eq!(stock.target(b), b - b / 16);
        assert!(normal.target(b) < stock.target(b));
        assert!(tight.target(b) < normal.target(b));
        assert!(tight.reserve(b) < normal.reserve(b));
        assert!(tight.placement_limit(b) <= tight.target(b));
        assert!(tight.placement_limit(b) >= normal.placement_limit(b));
        assert_eq!(normal.target(0), 0);
    }

    #[test]
    fn idle_cache_cap_keeps_explicit_limit_and_shrinks_under_pressure() {
        let b = 11 * GIB;
        let stock = Policy::default();
        let normal = Policy { enabled: true, pressure: Pressure::default() };
        let tight = Policy { enabled: true, pressure: Pressure { host: false, shared: true } };
        assert_eq!(stock.kept_cap(b, None), None);
        assert_eq!(stock.kept_cap(b, Some(2 * GIB)), Some(2 * GIB));
        assert_eq!(normal.kept_cap(b, None), Some(GIB));
        assert_eq!(tight.kept_cap(b, None), Some(256 * MIB));
        assert_eq!(tight.kept_cap(b, Some(0)), Some(0));
        assert_eq!(normal.kept_cap(b, Some(128 * MIB)), Some(128 * MIB));
        assert_eq!(normal.kept_cap(0, None), Some(0));
    }

    #[test]
    fn pending_growth_competes_with_other_card_copies() {
        let budget = 10 * GIB;
        let used = 8 * GIB;
        let pending = outstanding(512 * MIB, 512 * MIB, 768 * MIB);
        assert!(can_admit(used, pending, 256 * MIB, budget));
        assert!(!can_admit(used, pending, 257 * MIB, budget));
        assert_eq!(outstanding(u64::MAX, 1, 1), u64::MAX);
    }

    #[test]
    fn stream_budget_is_bounded_and_only_for_12_gib_class() {
        assert_eq!(stream_budget(12 * GIB, 12 * GIB), Some(4608 * MIB));
        assert_eq!(stream_budget(10 * GIB, 12 * GIB), Some(4 * GIB));
        assert_eq!(stream_budget(0, 12 * GIB), None);
        assert_eq!(stream_budget(2 * GIB, 12 * GIB), None);
        assert_eq!(stream_budget(8 * GIB, 8 * GIB), None);
        assert_eq!(stream_budget(10 * GIB, 16 * GIB), None);
    }

    #[test]
    fn pool_counter_never_exceeds_limit_under_contention() {
        let count = std::sync::atomic::AtomicU64::new(0);
        std::thread::scope(|scope| {
            for _ in 0..16 {
                scope.spawn(|| { let _ = reserve_counter(&count, 1, 8); });
            }
        });
        assert_eq!(count.load(std::sync::atomic::Ordering::Relaxed), 8);
        assert!(!reserve_counter(&count, u64::MAX, u64::MAX));
    }

    #[test]
    fn admission_rejects_budget_overflow_and_exactly_honors_limit() {
        assert!(can_admit(10, 20, 30, 60));
        assert!(!can_admit(10, 20, 31, 60));
        assert!(!can_admit(u64::MAX, 1, 0, u64::MAX));
    }
}
