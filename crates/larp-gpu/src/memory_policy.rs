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

    pub(crate) fn placement_limit(self, budget: u64) -> u64 {
        // A RAM-only shortage should not force more optional copies into RAM
        // while there is room on the card. Shared spill instead stays conservative.
        let percent = if self.enabled && self.pressure.host && !self.pressure.shared { 85 } else { 80 };
        (budget / 100 * percent).min(self.target(budget))
    }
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
    fn admission_rejects_budget_overflow_and_exactly_honors_limit() {
        assert!(can_admit(10, 20, 30, 60));
        assert!(!can_admit(10, 20, 31, 60));
        assert!(!can_admit(u64::MAX, 1, 0, u64::MAX));
    }
}
