use crate::calendar::{CalendarKind, Date, add_day, convert, days_in_month, weekday_saturday};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    #[default]
    Once,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Repeat {
    pub const ALL: [Self; 5] = [
        Self::Once,
        Self::Daily,
        Self::Weekly,
        Self::Monthly,
        Self::Yearly,
    ];
    pub const LABELS: [&'static str; 5] = ["بدون تکرار", "روزانه", "هفتگی", "ماهانه", "سالانه"];
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&item| item == self).unwrap()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct ReminderTime {
    pub hour: u8,
    pub minute: u8,
}

impl ReminderTime {
    pub fn new(hour: u8, minute: u8) -> Option<Self> {
        (hour < 24 && minute < 60).then_some(Self { hour, minute })
    }

    pub fn label(self) -> String {
        crate::persian_digits(format!("{:02}:{:02}", self.hour, self.minute))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PersonalEvent {
    #[serde(default)]
    pub id: u64,
    pub title: String,
    pub description: String,
    pub start: Date,
    pub calendar: CalendarKind,
    pub repeat: Repeat,
    #[serde(default)]
    pub reminder: Option<ReminderTime>,
    #[serde(default)]
    pub remind_from: Option<Date>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct EventOccurrence {
    pub event: PersonalEvent,
    pub date: Date,
}

impl PersonalEvent {
    pub fn due(&self, date: Date, time: ReminderTime) -> bool {
        self.reminder == Some(time)
            && self.remind_from.is_none_or(|first| date >= first)
            && self.occurs(date)
    }

    // Keep the original recurrence anchor (e.g. the 31st even after a short month).
    pub fn schedule_from(&self, today: Date, now: ReminderTime) -> Result<Date, &'static str> {
        let past_time = self.reminder.is_some_and(|time| time < now);
        if self.repeat == Repeat::Once
            && (self.gregorian() < today || (self.gregorian() == today && past_time))
        {
            return Err("موعد این رویداد گذشته است؛ تاریخ یا ساعت آینده‌ای انتخاب کنید.");
        }
        Ok(if past_time {
            add_day(CalendarKind::Gregorian, today, 1)
        } else {
            today
        })
    }

    pub fn prepare_save(
        &mut self,
        original: Option<&Self>,
        today: Date,
        now: ReminderTime,
    ) -> Result<(), &'static str> {
        if let Some(old) = original.filter(|old| {
            old.start == self.start
                && old.calendar == self.calendar
                && old.repeat == self.repeat
                && old.reminder == self.reminder
        }) {
            // Editing text must not reschedule alarms or invalidate completed events.
            self.remind_from = old.remind_from;
        } else {
            let from = self.schedule_from(today, now)?;
            self.remind_from = self.reminder.map(|_| from);
        }
        Ok(())
    }

    pub fn next_occurrence(&self, from: Date) -> Option<Date> {
        let mut date = from.max(self.gregorian());
        // The longest interval is one year in the supported calendars.
        for _ in 0..=366 {
            if self.occurs(date) {
                return Some(date);
            }
            date = add_day(CalendarKind::Gregorian, date, 1);
        }
        None
    }

    pub fn expired(&self, occurrence: Date, today: Date, time: ReminderTime) -> bool {
        occurrence < today
            || (occurrence == today && self.reminder.is_some_and(|reminder| reminder < time))
    }

    pub fn gregorian(&self) -> Date {
        convert(self.start, self.calendar, CalendarKind::Gregorian)
    }

    pub fn occurs(&self, gregorian: Date) -> bool {
        let start = self.gregorian();
        if gregorian < start {
            return false;
        }
        let date = convert(gregorian, CalendarKind::Gregorian, self.calendar);
        match self.repeat {
            Repeat::Once => gregorian == start,
            Repeat::Daily => true,
            Repeat::Weekly => weekday_saturday(gregorian) == weekday_saturday(start),
            Repeat::Monthly => {
                date.day
                    == self
                        .start
                        .day
                        .min(days_in_month(self.calendar, date.year, date.month))
            }
            Repeat::Yearly => {
                date.month == self.start.month
                    && date.day
                        == self
                            .start
                            .day
                            .min(days_in_month(self.calendar, date.year, date.month))
            }
        }
    }
}

pub fn date_bounds(kind: CalendarKind) -> (i32, i32) {
    match kind {
        CalendarKind::Jalali => (1200, 1600),
        CalendarKind::Gregorian => (1821, 2222),
        CalendarKind::Hijri => (1236, 1652),
    }
}
pub fn valid_date(date: Date, kind: CalendarKind) -> bool {
    let (min, max) = date_bounds(kind);
    (min..=max).contains(&date.year)
        && (1..=12).contains(&date.month)
        && (1..=days_in_month(kind, date.year, date.month)).contains(&date.day)
}

fn assign_ids(items: &mut [PersonalEvent], mut next: u64) {
    let mut seen = std::collections::HashSet::new();
    for event in items.iter_mut() {
        if !seen.insert(event.id) {
            event.id = 0;
        }
    }
    for event in items.iter_mut().filter(|event| event.id == 0) {
        while next == 0 || seen.contains(&next) {
            next = next.wrapping_add(1);
        }
        event.id = next;
        seen.insert(next);
    }
}

#[derive(Default)]
pub struct Store {
    items: Vec<PersonalEvent>,
    load_error: Option<String>,
    #[cfg(test)]
    test_file: Option<PathBuf>,
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("GahYar")
}

impl Store {
    #[cfg(test)]
    pub(crate) fn fixture(mut items: Vec<PersonalEvent>) -> Self {
        assign_ids(&mut items, 1);
        Self {
            items,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(crate) fn test_file(path: PathBuf) -> Self {
        Self {
            test_file: Some(path),
            ..Self::default()
        }
    }

    pub fn load() -> Self {
        Self::read(&data_dir().join("personal-events.json"))
    }

    fn read(path: &Path) -> Self {
        match fs::read(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::default(),
            result => match result.and_then(|bytes| {
                let mut items: Vec<PersonalEvent> = serde_json::from_slice(&bytes)?;
                assign_ids(&mut items, 1);
                if items.iter().any(|e| {
                    !valid_date(e.start, e.calendar)
                        || e.reminder
                            .is_some_and(|t| ReminderTime::new(t.hour, t.minute).is_none())
                        || e.remind_from
                            .is_some_and(|d| !valid_date(d, CalendarKind::Gregorian))
                }) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Invalid event date or reminder time",
                    ));
                }
                Ok(items)
            }) {
                Ok(items) => Self {
                    items,
                    ..Self::default()
                },
                Err(error) => Self {
                    load_error: Some(error.to_string()),
                    ..Self::default()
                },
            },
        }
    }

    pub fn items(&self) -> &[PersonalEvent] {
        &self.items
    }
    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }
    pub fn on(&self, date: Date) -> impl Iterator<Item = &PersonalEvent> {
        self.items.iter().filter(move |event| event.occurs(date))
    }

    pub fn change(&mut self, change: impl FnOnce(&mut Vec<PersonalEvent>)) -> io::Result<()> {
        if let Some(error) = &self.load_error {
            return Err(io::Error::new(io::ErrorKind::InvalidData, error.clone()));
        }
        let mut next = self.items.clone();
        change(&mut next);
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |duration| duration.as_nanos() as u64);
        assign_ids(&mut next, id);
        let bytes = serde_json::to_vec_pretty(&next)?;
        let path = data_dir().join("personal-events.json");
        #[cfg(test)]
        let path = self.test_file.clone().unwrap_or(path);
        save(&path, &bytes)?;
        self.items = next;
        Ok(())
    }
}

pub(crate) fn save(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    fs::create_dir_all(path.parent().unwrap())?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, bytes)?;
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    if unsafe {
        MoveFileExW(
            wide(&temporary).as_ptr(),
            wide(path).as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        let error = io::Error::last_os_error();
        let _ = fs::remove_file(temporary);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> PersonalEvent {
        PersonalEvent {
            id: 1,
            title: "تست".into(),
            description: String::new(),
            start: Date::new(2026, 1, 1),
            calendar: CalendarKind::Gregorian,
            repeat: Repeat::Once,
            reminder: ReminderTime::new(9, 0),
            remind_from: Some(Date::new(2026, 1, 1)),
        }
    }

    #[test]
    fn invalid_reminder_cannot_overwrite_existing_data() {
        let path = PathBuf::from(format!(
            "target/test-invalid-event-{}.json",
            std::process::id()
        ));
        let mut event = sample();
        event.reminder = Some(ReminderTime {
            hour: 24,
            minute: 0,
        });
        let original = serde_json::to_vec(&[event]).unwrap();
        save(&path, &original).unwrap();
        let mut store = Store::read(&path);
        store.test_file = Some(path.clone());
        assert!(store.load_error().is_some());
        assert!(store.change(|events| events.push(sample())).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn text_edits_preserve_schedule_but_time_edits_are_validated() {
        let old = sample();
        let mut edited = old.clone();
        edited.title.push('۱');
        edited.remind_from = None;
        let now = ReminderTime::new(10, 0).unwrap();
        edited.prepare_save(Some(&old), old.start, now).unwrap();
        assert_eq!(edited.remind_from, old.remind_from);
        edited.reminder = ReminderTime::new(9, 30);
        assert!(edited.prepare_save(Some(&old), old.start, now).is_err());
        edited.repeat = Repeat::Weekly;
        edited.prepare_save(Some(&old), old.start, now).unwrap();
        assert!(!edited.due(old.start, edited.reminder.unwrap()));
        assert_eq!(
            edited.next_occurrence(edited.remind_from.unwrap()),
            Some(Date::new(2026, 1, 8))
        );
    }

    #[test]
    fn duplicate_and_legacy_ids_do_not_collide() {
        let mut items = [sample(), sample(), sample(), sample()];
        items[2].id = 0;
        items[3].id = 2;
        assign_ids(&mut items, 1);
        assert_eq!(items.map(|e| e.id), [1, 3, 4, 2]);
    }

    #[test]
    fn last_day_repeats_match_all_three_calendars() {
        for (kind, year) in [
            (CalendarKind::Jalali, 1403),
            (CalendarKind::Gregorian, 2024),
            (CalendarKind::Hijri, 1445),
        ] {
            for month in 1..=12 {
                let start = Date::new(year, month, days_in_month(kind, year, month));
                let mut event = PersonalEvent {
                    calendar: kind,
                    start,
                    repeat: Repeat::Monthly,
                    ..sample()
                };
                let from = add_day(CalendarKind::Gregorian, event.gregorian(), 1);
                for (repeat, y, m) in [
                    (
                        Repeat::Monthly,
                        year + i32::from(month == 12),
                        month % 12 + 1,
                    ),
                    (Repeat::Yearly, year + 1, month),
                ] {
                    event.repeat = repeat;
                    let expected = Date::new(y, m, start.day.min(days_in_month(kind, y, m)));
                    assert_eq!(
                        event.next_occurrence(from),
                        Some(convert(expected, kind, CalendarKind::Gregorian)),
                        "{kind:?} {start:?} {repeat:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn past_one_off_is_rejected_and_repeat_does_not_catch_up_before_its_first_reminder() {
        let date = Date::new(2026, 1, 31);
        let time = ReminderTime { hour: 9, minute: 0 };
        let now = ReminderTime {
            hour: 10,
            minute: 0,
        };
        let mut event = PersonalEvent {
            id: 1,
            title: String::new(),
            description: String::new(),
            start: date,
            calendar: CalendarKind::Gregorian,
            repeat: Repeat::Once,
            reminder: Some(time),
            remind_from: None,
        };
        assert!(event.schedule_from(date, now).is_err());
        assert!(event.schedule_from(date, time).is_ok());
        event.repeat = Repeat::Daily;
        let from = event.schedule_from(date, now).unwrap();
        event.remind_from = Some(from);
        assert!(!event.due(date, time));
        assert!(event.due(Date::new(2026, 2, 1), time));
        assert_eq!(event.next_occurrence(from), Some(Date::new(2026, 2, 1)));
        event.repeat = Repeat::Monthly;
        assert_eq!(event.next_occurrence(from), Some(Date::new(2026, 2, 28)));
        assert_eq!(
            event.next_occurrence(Date::new(2026, 3, 1)),
            Some(Date::new(2026, 3, 31))
        );
    }

    #[test]
    fn recurring_events_keep_the_original_calendar_and_start_date() {
        let mut event = PersonalEvent {
            id: 1,
            title: "آزمایش".into(),
            description: "".into(),
            start: Date::new(1404, 6, 31),
            calendar: CalendarKind::Jalali,
            repeat: Repeat::Monthly,
            reminder: ReminderTime::new(9, 30),
            remind_from: None,
        };
        let greg = |y, m, d| {
            convert(
                Date::new(y, m, d),
                CalendarKind::Jalali,
                CalendarKind::Gregorian,
            )
        };
        assert!(!event.occurs(greg(1404, 5, 31)));
        assert!(event.occurs(greg(1404, 7, 30)));
        assert!(!event.occurs(greg(1404, 7, 29)));
        assert!(event.due(greg(1404, 7, 30), ReminderTime::new(9, 30).unwrap()));
        assert!(!event.due(greg(1404, 7, 30), ReminderTime::new(9, 31).unwrap()));
        assert!(!event.due(greg(1404, 7, 29), ReminderTime::new(9, 30).unwrap()));
        let mut previous_event = serde_json::to_value(&event).unwrap();
        previous_event.as_object_mut().unwrap().remove("reminder");
        let migrated: PersonalEvent = serde_json::from_value(previous_event).unwrap();
        assert_eq!(migrated.reminder, None);
        event.repeat = Repeat::Weekly;
        assert!(event.occurs(crate::calendar::add_day(
            CalendarKind::Gregorian,
            event.gregorian(),
            7
        )));
        assert!(!event.occurs(crate::calendar::add_day(
            CalendarKind::Gregorian,
            event.gregorian(),
            8
        )));
        event.repeat = Repeat::Yearly;
        assert!(event.occurs(greg(1405, 6, 31)));
        event.repeat = Repeat::Daily;
        assert!(event.occurs(greg(1405, 1, 1)));
        event.repeat = Repeat::Once;
        assert!(event.occurs(greg(1404, 6, 31)));
        assert!(!event.occurs(greg(1405, 6, 31)));
    }
}
