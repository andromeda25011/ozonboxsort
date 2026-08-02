//! Operations calendar for simulation time.
//!
//! Sim `time` is continuous seconds from shift start. The calendar maps it to
//! **Day / Hour / Minute / Second** (24 h days). Day 1 begins at `t = 0` → 00:00:00.


// Reporting code: consumed by the `bench` CLI, which does not exist under
// wasm32 — the browser build is the GUI alone. The module still compiles for
// every target so its tests run everywhere, so on wasm it is genuinely unused
// and says so here rather than being conditionally excluded, which would take
// its tests out of the browser build with it.
use serde::{Deserialize, Serialize};

pub const SECONDS_PER_MINUTE: f64 = 60.0;
pub const SECONDS_PER_HOUR: f64 = 3_600.0;
pub const SECONDS_PER_DAY: f64 = 86_400.0;

/// Broken-down warehouse clock (Day 1 … N, 00:00:00 … 23:59:59).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SimCalendar {
    /// 1-based day of the run.
    pub day: u32,
    /// 0‥23
    pub hour: u8,
    /// 0‥59
    pub minute: u8,
    /// 0‥59 (truncated toward zero within the second)
    pub second: u8,
}

impl SimCalendar {
    /// Convert continuous sim seconds into calendar parts.
    pub fn from_seconds(t: f32) -> Self {
        Self::from_seconds_f64(t as f64)
    }

    pub fn from_seconds_f64(t: f64) -> Self {
        let t = t.max(0.0);
        let total = t.floor() as u64;
        let day_index = (total / SECONDS_PER_DAY as u64) as u32;
        let rem_day = total % SECONDS_PER_DAY as u64;
        let hour = (rem_day / SECONDS_PER_HOUR as u64) as u8;
        let rem_h = rem_day % SECONDS_PER_HOUR as u64;
        let minute = (rem_h / SECONDS_PER_MINUTE as u64) as u8;
        let second = (rem_h % SECONDS_PER_MINUTE as u64) as u8;
        Self {
            day: day_index + 1,
            hour,
            minute,
            second,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn to_seconds_f64(self) -> f64 {
        let day0 = self.day.saturating_sub(1) as f64;
        day0 * SECONDS_PER_DAY
            + self.hour as f64 * SECONDS_PER_HOUR
            + self.minute as f64 * SECONDS_PER_MINUTE
            + self.second as f64
    }

    /// `День 3  14:32:05` / `Day 3  14:32:05`
    pub fn format_long(self, ru: bool) -> String {
        if ru {
            format!(
                "День {}  {:02}:{:02}:{:02}",
                self.day, self.hour, self.minute, self.second
            )
        } else {
            format!(
                "Day {}  {:02}:{:02}:{:02}",
                self.day, self.hour, self.minute, self.second
            )
        }
    }

    /// Compact `D3 14:32:05`.
    /// Used by the bench report's JSON summary.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn format_compact(self) -> String {
        format!(
            "D{} {:02}:{:02}:{:02}",
            self.day, self.hour, self.minute, self.second
        )
    }
}

/// Duration expressed in calendar units (all fields additive).
#[derive(Debug, Clone, Copy, Default)]
pub struct CalendarDuration {
    pub days: f64,
    pub hours: f64,
    pub minutes: f64,
    pub seconds: f64,
}

impl CalendarDuration {
    /// Duration parsing is a CLI-flag concern.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn to_seconds(self) -> f64 {
        self.days * SECONDS_PER_DAY
            + self.hours * SECONDS_PER_HOUR
            + self.minutes * SECONDS_PER_MINUTE
            + self.seconds
    }

    pub fn from_seconds(t: f64) -> Self {
        let t = t.max(0.0);
        let days = (t / SECONDS_PER_DAY).floor();
        let rem = t - days * SECONDS_PER_DAY;
        let hours = (rem / SECONDS_PER_HOUR).floor();
        let rem = rem - hours * SECONDS_PER_HOUR;
        let minutes = (rem / SECONDS_PER_MINUTE).floor();
        let seconds = rem - minutes * SECONDS_PER_MINUTE;
        Self {
            days,
            hours,
            minutes,
            seconds,
        }
    }

    /// `1д 2ч 30м 0с` / `1d 2h 30m 0s` (elapsed span, not clock-of-day).
    pub fn format(self, ru: bool) -> String {
        let d = self.days as u64;
        let h = self.hours as u64;
        let m = self.minutes as u64;
        let s = self.seconds.round() as u64;
        if ru {
            format!("{d}д {h}ч {m}м {s}с")
        } else {
            format!("{d}d {h}h {m}m {s}s")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day1_midnight() {
        let c = SimCalendar::from_seconds(0.0);
        assert_eq!(c, SimCalendar { day: 1, hour: 0, minute: 0, second: 0 });
    }

    #[test]
    fn rolls_hours_and_days() {
        let c = SimCalendar::from_seconds(90_061.0); // 1d 1h 1m 1s
        assert_eq!(
            c,
            SimCalendar {
                day: 2,
                hour: 1,
                minute: 1,
                second: 1
            }
        );
        assert!((c.to_seconds_f64() - 90_061.0).abs() < 0.5);
    }

    #[test]
    fn duration_roundtrip() {
        let d = CalendarDuration {
            days: 1.0,
            hours: 2.0,
            minutes: 30.0,
            seconds: 15.0,
        };
        let secs = d.to_seconds();
        assert!((secs - (86400.0 + 7200.0 + 1800.0 + 15.0)).abs() < 1e-6);
        let back = CalendarDuration::from_seconds(secs);
        assert_eq!(back.days as u32, 1);
        assert_eq!(back.hours as u32, 2);
        assert_eq!(back.minutes as u32, 30);
        assert!((back.seconds - 15.0).abs() < 1e-6);
    }
}
