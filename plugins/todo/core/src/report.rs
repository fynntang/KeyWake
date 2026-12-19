//! A report is a local snapshot. It retains task titles and dates only.
use crate::Item;
use jiff::{Timestamp, ToSpan, civil::Date, tz::TimeZone};
use std::{cmp::Reverse, collections::HashSet, fmt::Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Day,
    Week,
    Month,
}

pub struct Entry {
    pub id: u64,
    pub title: String,
    pub done: bool,
    pub date: Date,
}

pub struct Report {
    entries: Vec<Entry>,
    excluded: HashSet<u64>,
    today: Date,
    anchor: Date,
    period: Period,
    pub undated: usize,
}

impl Report {
    pub fn new(items: Vec<Item>) -> Self {
        Self::at(items, TimeZone::system(), Timestamp::now())
    }

    fn at(items: Vec<Item>, zone: TimeZone, now: Timestamp) -> Self {
        let today = zone.to_datetime(now).date();
        let mut entries = Vec::new();
        let mut undated = 0;
        for item in items {
            let seconds = if item.done {
                item.completed_at
            } else {
                Some(item.created_at)
            };
            let Some(time) = seconds
                .and_then(|v| i64::try_from(v).ok())
                .and_then(|s| Timestamp::from_second(s).ok())
            else {
                undated += 1;
                continue;
            };
            entries.push(Entry {
                id: item.id,
                title: item.title,
                done: item.done,
                date: zone.to_datetime(time).date(),
            });
        }
        entries.sort_by_key(|r| (!r.done, Reverse(r.date), Reverse(r.id)));
        Self {
            entries,
            excluded: HashSet::new(),
            today,
            anchor: today,
            period: Period::Day,
            undated,
        }
    }

    pub fn period(&self) -> Period {
        self.period
    }

    pub fn range(&self) -> (Date, Date) {
        let d = self.anchor;
        let (start, end) = match self.period {
            Period::Day => (d, d),
            Period::Week => {
                let start = d.saturating_sub(d.weekday().to_monday_zero_offset().days());
                (start, start.saturating_add(6.days()))
            }
            Period::Month => (d.first_of_month(), d.last_of_month()),
        };
        (start, end.min(self.today))
    }

    pub fn dates(&self) -> String {
        let (first, last) = self.range();
        if first == last {
            first.to_string()
        } else {
            format!("{first} – {last}")
        }
    }

    pub fn current(&self) -> bool {
        self.range().1 == self.today
    }

    pub fn select(&mut self, period: Period) {
        self.anchor = self.today;
        self.period = period;
        self.excluded.clear();
    }

    pub fn shift(&mut self, forward: bool) {
        if forward && self.current() {
            return;
        }
        let (first, last) = self.range();
        self.anchor = if forward {
            last.saturating_add(1.day())
        } else {
            first.saturating_sub(1.day())
        };
        self.excluded.clear();
    }

    pub fn rows(&self) -> impl Iterator<Item = &Entry> {
        let (first, last) = self.range();
        // Completion is period-specific. Carry open tasks forward until done.
        self.entries
            .iter()
            .filter(move |r| r.date <= last && (!r.done || r.date >= first))
    }

    pub fn included(&self, id: u64) -> bool {
        !self.excluded.contains(&id)
    }

    pub fn toggle(&mut self, id: u64) {
        if !self.excluded.remove(&id) {
            self.excluded.insert(id);
        }
    }

    pub fn select_all(&mut self, include: bool) {
        self.excluded = if include {
            HashSet::new()
        } else {
            self.rows().map(|r| r.id).collect()
        };
    }

    pub fn summary(&self, title: &str, done: &str, pending: &str) -> String {
        let mut result = String::new();
        for (status, label) in [(true, done), (false, pending)] {
            let tasks: Vec<_> = self
                .rows()
                .filter(|r| r.done == status && self.included(r.id))
                .collect();
            if tasks.is_empty() {
                continue;
            }
            if result.is_empty() {
                let _ = write!(result, "{title}  {}", self.dates());
            }
            let _ = write!(result, "\n\n{label} ({})", tasks.len());
            for row in tasks {
                let _ = write!(result, "\n• {}", row.title);
                if row.done {
                    let _ = write!(result, "  ({})", row.date);
                }
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    fn task(id: u64, title: &str, created: u64, completed: Option<u64>) -> Item {
        Item {
            id,
            title: title.to_owned(),
            note: "private".into(),
            done: completed.is_some(),
            group: None,
            created_at: created,
            completed_at: completed,
        }
    }
    fn seconds(d: Date) -> u64 {
        TimeZone::UTC
            .to_timestamp(d.at(12, 0, 0, 0))
            .unwrap()
            .as_second() as u64
    }

    #[test]
    fn periods_use_calendar_boundaries_and_stop_at_today() {
        let today = date(2024, 3, 1);
        let now = TimeZone::UTC.to_timestamp(today.at(10, 0, 0, 0)).unwrap();
        let mut report = Report::at(vec![], TimeZone::UTC, now);
        assert_eq!(report.range(), (today, today));
        report.select(Period::Week);
        assert_eq!(report.range(), (date(2024, 2, 26), today));
        report.shift(false);
        assert_eq!(report.range(), (date(2024, 2, 19), date(2024, 2, 25)));
        report.select(Period::Month);
        report.shift(false);
        assert_eq!(report.range(), (date(2024, 2, 1), date(2024, 2, 29)));
        report.shift(true);
        report.shift(true);
        assert_eq!(report.range(), (today, today));
    }

    #[test]
    fn completion_date_not_creation_selects_done_tasks_and_open_work_carries_over() {
        let today = date(2025, 1, 1);
        let before = seconds(date(2024, 12, 29));
        let now = seconds(today);
        let mut report = Report::at(
            vec![
                task(1, "complete", before, Some(now)),
                task(2, "earlier", before, Some(before)),
                task(3, "carry", before, None),
                task(4, "new", now, None),
                task(5, "invalid", now, Some(u64::MAX)),
            ],
            TimeZone::UTC,
            Timestamp::from_second(now as i64).unwrap(),
        );
        assert_eq!(report.undated, 1);
        assert_eq!(report.rows().map(|r| r.id).collect::<Vec<_>>(), [1, 4, 3]);
        report.toggle(4);
        let text = report.summary("Daily", "Done", "Open");
        assert_eq!(
            text,
            "Daily  2025-01-01\n\nDone (1)\n• complete  (2025-01-01)\n\nOpen (1)\n• carry"
        );
        report.select_all(false);
        assert!(report.summary("Daily", "Done", "Open").is_empty());
        report.select(Period::Month);
        report.shift(false);
        assert_eq!(report.rows().map(|r| r.id).collect::<Vec<_>>(), [2, 3]);
    }
}
