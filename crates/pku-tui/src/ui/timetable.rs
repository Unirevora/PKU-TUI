//! Beijing time, main campus. The portal exposes class slots, not a live attendance feed.
//! Calendar and periods: https://www.pku.edu.cn/detail/3377.html
use crate::domain::CourseTableEntry;
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};

const PERIODS: [(u32, u32); 12] = [
    (800, 850),
    (900, 950),
    (1010, 1100),
    (1110, 1200),
    (1300, 1350),
    (1400, 1450),
    (1510, 1600),
    (1610, 1700),
    (1710, 1800),
    (1840, 1930),
    (1940, 2030),
    (2040, 2130),
];

pub(super) fn hours(entry: &CourseTableEntry) -> Option<String> {
    let start = PERIODS.get(usize::from(entry.start.checked_sub(1)?))?.0;
    let end = PERIODS.get(usize::from(entry.end.checked_sub(1)?))?.1;
    Some(format!(
        "{:02}:{:02}–{:02}:{:02}",
        start / 100,
        start % 100,
        end / 100,
        end % 100
    ))
}

pub(super) struct Clock {
    pub day: u8,
    pub period: Option<u8>,
    week: Option<u8>,
}

impl Clock {
    pub fn now(view_week: u8) -> Self {
        let monday = std::env::var("PKU_TUI_TERM_START")
            .ok()
            .and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok())
            .filter(|d| d.weekday() == chrono::Weekday::Mon);
        Self::at(crate::domain::beijing_now(), view_week, monday)
    }

    pub(super) fn at(time: NaiveDateTime, view_week: u8, custom: Option<NaiveDate>) -> Self {
        let date = time.date();
        let term = |start: NaiveDate| {
            let days = (date - start).num_days();
            (0..112).contains(&days).then_some((days / 7 + 1) as u8)
        };
        // The published teaching calendar excludes reading and exam weeks.
        let week = if let Some(start) = custom {
            let days = (date - start).num_days();
            (0..140).contains(&days).then_some((days / 7 + 1) as u8)
        } else {
            [(2026, 9, 7), (2027, 2, 22)]
                .into_iter()
                .filter_map(|(y, m, d)| NaiveDate::from_ymd_opt(y, m, d))
                .find_map(term)
        }
        .filter(|w| view_week == 0 || view_week == *w);
        let holiday = custom.is_none()
            && matches!(
                (date.year(), date.month(), date.day()),
                (2026, 9, 25) | (2026, 10, 1..=7) | (2027, 5, 1..=7)
            );
        let hhmm = time.hour() * 100 + time.minute();
        let period = week
            .filter(|_| !holiday)
            .and_then(|_| PERIODS.iter().position(|&(a, b)| (a..b).contains(&hhmm)))
            .map(|i| i as u8 + 1);
        let day = if view_week == 0 || week.is_some() {
            date.weekday().number_from_monday() as u8
        } else {
            0
        };
        Self { day, week, period }
    }

    pub fn live(&self, entry: &CourseTableEntry) -> bool {
        entry.day == self.day
            && self
                .period
                .is_some_and(|p| (entry.start..=entry.end).contains(&p))
            && self
                .week
                .is_some_and(|w| crate::app::runs_in_week(entry.weeks.as_deref(), w))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_period_observes_week_breaks_holidays_and_term_boundaries() {
        let entry = CourseTableEntry {
            title: "课".into(),
            location: None,
            day: 1,
            start: 1,
            end: 2,
            weeks: Some("1, 3–6周".into()),
        };
        let live = |s: &str, view| {
            Clock::at(
                NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap(),
                view,
                None,
            )
            .live(&entry)
        };
        assert!(live("2026-09-07 08:00", 0));
        assert!(live("2026-09-21 09:49", 3));
        assert!(!live("2026-09-07 08:50", 1));
        assert!(!live("2026-09-07 08:35", 3));
        assert!(!live("2026-09-14 08:35", 0));
        assert!(!live("2026-10-05 09:00", 0));
        assert!(!live("2026-12-28 09:00", 0));
        assert!(live("2027-02-22 09:00", 0));
        assert_eq!(hours(&entry).as_deref(), Some("08:00–09:50"));
    }
}
