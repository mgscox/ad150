//! How many requests were blocked, or cookie banners handled, on each day. Numbers only, never
//! sites.

use serde_json::{Map, Value};
use std::collections::BTreeMap;
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::{SystemInformation::GetLocalTime, Time::SystemTimeToFileTime},
};

const KEPT: usize = 30;

/// A day where this PC is, as the number of days since 1601, which is where Windows starts.
pub type Day = u64;

pub fn today() -> Day {
    const DAY: u64 = 24 * 60 * 60 * 10_000_000;
    let (mut now, mut time) = (SYSTEMTIME::default(), FILETIME::default());
    // SAFETY: each is somewhere to write one time.
    unsafe {
        GetLocalTime(&mut now);
        SystemTimeToFileTime(&now, &mut time);
    }
    (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)) / DAY
}

#[derive(Default, Debug, PartialEq, Clone)]
pub struct History {
    counts: BTreeMap<Day, u64>,
    /// The blocker counts from its own start, so only what it adds is new.
    last_total: u64,
}

impl History {
    pub fn blocker_started(&mut self) {
        self.last_total = 0;
    }

    pub fn record(&mut self, total: u64, today: Day) {
        let new = total.saturating_sub(self.last_total);
        self.last_total = total;
        if new == 0 {
            return;
        }
        *self.counts.entry(today).or_default() += new;
        while self.counts.len() > KEPT {
            self.counts.pop_first();
        }
    }

    /// Over so many days, ending today.
    pub fn sum(&self, days: u64, today: Day) -> u64 {
        self.counts.range(today.saturating_sub(days - 1)..=today).map(|(_, count)| count).sum()
    }

    pub fn save(&self) -> Value {
        self.counts
            .iter()
            .map(|(day, count)| (day.to_string(), Value::from(*count)))
            .collect::<Map<_, _>>()
            .into()
    }

    pub fn read(saved: &Value) -> Self {
        let counts = saved.as_object().into_iter().flatten();
        let counts = counts.filter_map(|(day, count)| Some((day.parse().ok()?, count.as_u64()?))).collect();
        Self { counts, last_total: 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_by_the_day_across_restarts_of_the_blocker() {
        let mut history = History::default();
        history.record(5, 100);
        history.record(5, 100);
        history.record(7, 101);
        history.blocker_started();
        history.record(3, 101);
        assert_eq!((history.sum(1, 101), history.sum(7, 101)), (5, 10));
        assert_eq!((history.sum(7, 106), history.sum(7, 107)), (10, 5));
        assert_eq!(History::read(&history.save()).save(), history.save());
        assert_eq!(History::read(&Value::Null), History::default());
    }

    #[test]
    fn forgets_what_is_old() {
        let mut history = History::default();
        for day in 0..100 {
            history.record(day + 1, day);
        }
        assert_eq!(history.counts.len(), KEPT);
        assert_eq!(history.sum(100, 99), KEPT as u64);
    }

    #[test]
    fn knows_what_day_it_is() {
        // 1 January 2026.
        assert!(today() > 155_227);
    }
}
