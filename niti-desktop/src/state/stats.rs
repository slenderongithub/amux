//! Days and streaks for the all-time view (niti-app/.../lib/stats.ts): consecutive active days,
//! today not yet counting against you. Dates are local calendar days, "YYYY-MM-DD".

use crate::core::types::DayStat;
use std::collections::HashSet;

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn key(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn parse(k: &str) -> Option<i64> {
    let mut it = k.split('-').map(|p| p.parse::<i64>().ok());
    Some(days_from_civil(it.next()??, it.next()??, it.next()??))
}

/// Today as a local day number.
pub fn today() -> i64 {
    let secs = crate::core::types::now_ms() / 1000;
    let tt: libc::time_t = secs as libc::time_t;
    // SAFETY: localtime_r writes into our own zeroed `tm`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&tt, &mut tm) };
    days_from_civil(tm.tm_year as i64 + 1900, tm.tm_mon as i64 + 1, tm.tm_mday as i64)
}

/// Day of the week, 0 = Sunday.
pub fn weekday(day: i64) -> i64 {
    (day + 4).rem_euclid(7)
}

pub fn month_short(m: i64) -> &'static str {
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][((m - 1).clamp(0, 11)) as usize]
}

pub struct Streaks {
    pub current: usize,
    pub longest: usize,
    pub active_days: usize,
}

pub fn streaks(per_day: &[DayStat], today: i64) -> Streaks {
    let active: HashSet<i64> = per_day.iter().filter(|d| d.tokens > 0.0 || d.msgs > 0.0).filter_map(|d| parse(&d.date)).collect();
    let mut sorted: Vec<i64> = active.iter().copied().collect();
    sorted.sort();
    let (mut longest, mut run, mut prev) = (0, 0, None::<i64>);
    for d in sorted {
        run = if prev == Some(d - 1) { run + 1 } else { 1 };
        longest = longest.max(run);
        prev = Some(d);
    }
    let mut cur = if active.contains(&today) { today } else { today - 1 };
    let mut current = 0;
    while active.contains(&cur) {
        current += 1;
        cur -= 1;
    }
    Streaks { current, longest, active_days: active.len() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        let d = days_from_civil(2026, 11, 27);
        assert_eq!(key(d), "2026-11-27");
        assert_eq!(parse("2026-11-27"), Some(d));
        assert_eq!(weekday(days_from_civil(2026, 11, 27)), 5); // a Friday
    }

    #[test]
    fn streak_counts() {
        let t = days_from_civil(2026, 11, 27);
        let mk = |d: i64| DayStat { date: key(d), tokens: 1.0, msgs: 1.0 };
        let s = streaks(&[mk(t - 1), mk(t - 2), mk(t - 5)], t);
        assert_eq!(s.current, 2);
        assert_eq!(s.longest, 2);
        assert_eq!(s.active_days, 3);
    }
}
