//! Native Windows Shell notifications attached to the existing tray icon.
use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const REMINDER_TIMER_ID: usize = 4;

use crate::event_toast::{EventRow, EventSection};
use crate::local_events::{EventOccurrence, PersonalEvent, ReminderTime};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub(crate) struct ReminderMoment {
    pub date: crate::Date,
    pub time: ReminderTime,
}

impl ReminderMoment {
    pub fn now() -> Self {
        use crate::{Date, GetLocalTime, SYSTEMTIME};
        let mut clock: SYSTEMTIME = unsafe { std::mem::zeroed() };
        unsafe {
            GetLocalTime(&mut clock);
        }
        Self {
            date: Date::new(
                i32::from(clock.wYear),
                u32::from(clock.wMonth),
                u32::from(clock.wDay),
            ),
            time: ReminderTime {
                hour: clock.wHour as u8,
                minute: clock.wMinute as u8,
            },
        }
    }
}

const CATCHUP_DAYS: i32 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct ReminderKey {
    event_id: u64,
    moment: ReminderMoment,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReminderStatus {
    Missed,
    // Prior versions only stored missed reminders after they had been shown.
    #[default]
    Past,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct MissedReminder {
    #[serde(flatten)]
    occurrence: EventOccurrence,
    #[serde(default)]
    status: ReminderStatus,
}

impl MissedReminder {
    fn matches(&self, key: ReminderKey) -> bool {
        self.occurrence.event.id == key.event_id
            && self.occurrence.date == key.moment.date
            && self.occurrence.event.reminder == Some(key.moment.time)
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ReminderHistory {
    checked_day: Option<crate::Date>,
    delivered: Vec<ReminderKey>,
    #[serde(default)]
    missed: Vec<MissedReminder>,
    #[serde(skip)]
    needs_save: bool,
}

impl ReminderHistory {
    fn load() -> Self {
        #[cfg(not(test))]
        if let Ok(bytes) = fs::read(crate::local_events::data_dir().join("reminder-history.json")) {
            return serde_json::from_slice(&bytes).unwrap_or_default();
        }
        Self::default()
    }

    fn save(&mut self) {
        #[cfg(not(test))]
        {
            self.needs_save = serde_json::to_vec(self)
                .and_then(|bytes| {
                    crate::local_events::save(
                        &crate::local_events::data_dir().join("reminder-history.json"),
                        &bytes,
                    )
                    .map_err(serde_json::Error::io)
                })
                .is_err();
        }
    }

    fn pending<'a>(
        &mut self,
        now: ReminderMoment,
        events: &'a [PersonalEvent],
    ) -> Vec<(ReminderKey, &'a PersonalEvent)> {
        use crate::{CalendarKind, add_day};
        let oldest = add_day(CalendarKind::Gregorian, now.date, -CATCHUP_DAYS);
        self.delivered.retain(|item| item.moment.date >= oldest);
        self.missed.retain(|item| item.occurrence.date >= oldest);
        let last_checked = self
            .checked_day
            .filter(|&day| crate::local_events::valid_date(day, CalendarKind::Gregorian))
            .unwrap_or(now.date);
        let first_unread = self
            .missed
            .iter()
            .filter(|item| item.status == ReminderStatus::Missed)
            .map(|item| item.occurrence.date)
            .min()
            .unwrap_or(now.date);
        let mut day = last_checked.min(first_unread).clamp(oldest, now.date);
        let mut pending = Vec::new();
        loop {
            for event in events {
                let Some(time) = event.reminder else {
                    continue;
                };
                let key = ReminderKey {
                    event_id: event.id,
                    moment: ReminderMoment { date: day, time },
                };
                if key.moment <= now
                    && event.due(day, time)
                    && !self.delivered.contains(&key)
                    && !self
                        .missed
                        .iter()
                        .any(|item| item.status == ReminderStatus::Past && item.matches(key))
                {
                    pending.push((key, event));
                }
            }
            if day == now.date {
                break;
            }
            day = add_day(CalendarKind::Gregorian, day, 1);
        }
        // Put current alarms first so short previews cannot hide them behind catch-up.
        pending.sort_by_key(|(key, _)| (key.moment < now, key.moment));
        pending
    }

    fn record(&mut self, day: crate::Date, keys: Vec<ReminderKey>) {
        if self.checked_day != Some(day) || !keys.is_empty() {
            self.checked_day = Some(day);
            for item in &mut self.missed {
                if keys.iter().any(|&key| item.matches(key)) {
                    item.status = ReminderStatus::Past;
                }
            }
            self.delivered.extend(keys);
            self.needs_save = true;
        }
        if self.needs_save {
            self.save();
        }
    }

    fn remember_missed(
        &mut self,
        now: ReminderMoment,
        keys: &[ReminderKey],
        occurrences: &[EventOccurrence],
    ) -> bool {
        let mut changed = false;
        for (&key, occurrence) in keys.iter().zip(occurrences) {
            if key.moment < now && !self.missed.iter().any(|item| item.matches(key)) {
                self.missed.push(MissedReminder {
                    occurrence: occurrence.clone(),
                    status: ReminderStatus::Missed,
                });
                changed = true;
            }
        }
        changed
    }

    fn list_and_review(
        &mut self,
        status: ReminderStatus,
        oldest: crate::Date,
    ) -> Vec<EventOccurrence> {
        let mut entries = Vec::new();
        for item in &mut self.missed {
            if item.occurrence.date >= oldest && item.status == status {
                entries.push(item.occurrence.clone());
                if status == ReminderStatus::Missed {
                    item.status = ReminderStatus::Past;
                }
            }
        }
        if status == ReminderStatus::Missed && !entries.is_empty() {
            self.save();
        }
        entries.sort_by_key(|item| std::cmp::Reverse((item.date, item.event.reminder)));
        entries
    }
}

struct ReminderDelivery {
    history: ReminderHistory,
    last_scan: Option<ReminderMoment>,
}

fn reminder_delivery() -> &'static Mutex<ReminderDelivery> {
    static DELIVERED: OnceLock<Mutex<ReminderDelivery>> = OnceLock::new();
    DELIVERED.get_or_init(|| {
        Mutex::new(ReminderDelivery {
            history: ReminderHistory::load(),
            last_scan: None,
        })
    })
}

pub fn reminder_history(status: ReminderStatus) -> Vec<EventOccurrence> {
    let now = ReminderMoment::now();
    let oldest = crate::add_day(crate::CalendarKind::Gregorian, now.date, -CATCHUP_DAYS);
    reminder_delivery()
        .lock()
        .unwrap()
        .history
        .list_and_review(status, oldest)
}

pub fn check_reminders(hwnd: HWND) {
    scan_reminders(hwnd, false);
}

fn scan_reminders(hwnd: HWND, startup: bool) {
    use crate::{CalendarKind, convert, month_name_fa, persian_digits};
    let now = ReminderMoment::now();
    let mut delivery = reminder_delivery().lock().unwrap();
    let minute_changed = delivery.last_scan.replace(now) != Some(now);
    let (native, has_reminders, keys, mut occurrences, mut body, upcoming, calendar) = {
        let app = crate::state().lock().unwrap();
        // A failed read is not an empty schedule. Preserve the last successful
        // scan day so catch-up can resume after the file is restored.
        if app.personal.load_error().is_some() {
            return;
        }
        let events = app.personal.items();
        let pending = delivery.history.pending(now, events);
        let main = app.settings.main_calendar;
        let mut body = String::new();
        let mixed = pending.first().is_some_and(|(key, _)| key.moment == now)
            && pending.last().is_some_and(|(key, _)| key.moment < now);
        let mut last_date = None;
        let mut past = false;
        for (key, event) in &pending {
            let moment = key.moment;
            if mixed && !past && moment < now {
                body.push_str("\n\nیادآوری‌های ازدست‌رفته\n");
                past = true;
                last_date = None;
            }
            if last_date != Some(moment.date) {
                if last_date.is_some() {
                    body.push_str("\n\n");
                }
                if moment.date == now.date {
                    body.push_str(if mixed && !past {
                        "هم‌اکنون"
                    } else {
                        "امروز"
                    });
                } else {
                    let date = convert(moment.date, CalendarKind::Gregorian, main);
                    body.push_str(&format!(
                        "{} {} {}",
                        persian_digits(date.day),
                        month_name_fa(main, date.month),
                        persian_digits(date.year)
                    ));
                }
                last_date = Some(moment.date);
            }
            body.push_str(&format!("\n{}  •  {}", moment.time.label(), event.title));
        }
        let upcoming = if startup && app.settings.notify_today {
            today_personal_events(&app, now, &pending)
        } else {
            Vec::new()
        };
        (
            app.settings.native_notifications,
            events.iter().any(|event| event.reminder.is_some()),
            pending.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
            pending
                .into_iter()
                .map(|(key, event)| EventOccurrence {
                    event: event.clone(),
                    date: key.moment.date,
                })
                .collect::<Vec<_>>(),
            body,
            upcoming,
            main,
        )
    };
    unsafe {
        if has_reminders {
            SetTimer(hwnd, REMINDER_TIMER_ID, 1000, None);
            if minute_changed && IsWindowVisible(hwnd) != 0 {
                crate::InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        } else {
            KillTimer(hwnd, REMINDER_TIMER_ID);
        }
    }
    if keys.is_empty() {
        delivery.history.record(now.date, keys);
        if let Some(notice) = personal_notice(&upcoming, calendar) {
            queue().lock().unwrap().pending.push_back(notice);
        }
        return;
    }
    let missed = keys.iter().all(|key| key.moment < now);
    let title = if !upcoming.is_empty() {
        "رویدادها و یادآوری‌های من"
    } else if missed {
        "یادآوری‌های ازدست‌رفته"
    } else {
        "یادآوری رویداد شخصی"
    };
    if let Some(summary) = personal_notice(&upcoming, calendar) {
        if missed {
            body = format!("یادآوری‌های ازدست‌رفته\n{body}");
        }
        body.push_str("\n\nرویدادهای امروز\n");
        body.push_str(&summary.body);
        occurrences.extend(upcoming);
    }
    let new_missed = delivery.history.remember_missed(now, &keys, &occurrences);
    let notice = Notice {
        title: title.into(),
        body,
        update: false,
        details: true,
        sections: personal_sections(&occurrences, calendar),
        events: occurrences,
    };
    let accepted =
        if native && unsafe { Shell_NotifyIconW(NIM_MODIFY, &native_data(hwnd, &notice)) } != 0 {
            let mut queue = queue().lock().unwrap();
            queue.current = Some(notice.clone());
            if !queue.pending.is_empty() {
                unsafe {
                    SetTimer(hwnd, TIMER_ID, 35_000, None);
                }
            }
            true
        } else {
            show_card(hwnd, &notice)
        };
    if accepted {
        delivery.history.record(now.date, keys);
    } else if new_missed || delivery.history.needs_save {
        delivery.history.save();
    }
}
pub const TIMER_ID: usize = 3;
#[derive(Clone, Debug)]
struct Notice {
    title: String,
    body: String,
    update: bool,
    details: bool,
    events: Vec<EventOccurrence>,
    sections: Vec<EventSection>,
}
#[derive(Default)]
struct Queue {
    pending: VecDeque<Notice>,
    current: Option<Notice>,
    failures: u8,
}
static QUEUE: OnceLock<Mutex<Queue>> = OnceLock::new();
fn queue() -> &'static Mutex<Queue> {
    QUEUE.get_or_init(|| Mutex::new(Queue::default()))
}
#[derive(serde::Serialize, serde::Deserialize)]
struct UpdateNotes {
    version: String,
    body: String,
}
const RELEASE_NOTES: &str = include_str!("../RELEASE_NOTES.md");

pub fn current_release_notes() -> String {
    release_body(RELEASE_NOTES)
}
fn directory() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("GahYar")
}
pub fn prepare_update(version: &str, body: &str) -> std::io::Result<()> {
    let dir = directory();
    fs::create_dir_all(&dir)?;
    let notes = UpdateNotes {
        version: version.into(),
        body: body.into(),
    };
    fs::write(dir.join("update-notes.json"), serde_json::to_vec(&notes)?)
}
fn release_body(body: &str) -> String {
    let text = body
        .lines()
        .map(|line| {
            line.trim()
                .trim_start_matches('#')
                .trim()
                .replace("**", "")
                .replace('`', "")
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if text.is_empty() {
        "نسخهٔ جدید با موفقیت نصب شد.".into()
    } else {
        text
    }
}
fn update_notice(
    previous: Option<&str>,
    pending: Option<&UpdateNotes>,
    current: &str,
) -> Option<Notice> {
    if previous == Some(current) {
        return None;
    }
    let body = if let Some(notes) = pending.filter(|n| n.version == current) {
        notes.body.as_str()
    } else if previous.is_some_and(|p| crate::update::is_newer(current, p)) {
        RELEASE_NOTES
    } else {
        return None;
    };
    Some(Notice {
        title: format!(
            "گاه‌یار به نسخهٔ {} بروزرسانی شد",
            crate::persian_digits(current)
        ),
        body: release_body(body),
        update: true,
        details: true,
        events: Vec::new(),
        sections: Vec::new(),
    })
}
fn today_notice(app: &crate::AppState) -> Notice {
    use crate::calendar::{CalendarKind, first_weekday_saturday, from_gregorian, month_name};
    let date = from_gregorian(CalendarKind::Jalali, app.today_gregorian);
    let weekdays = [
        "شنبه",
        "یکشنبه",
        "دوشنبه",
        "سه‌شنبه",
        "چهارشنبه",
        "پنجشنبه",
        "جمعه",
    ];
    let weekday =
        (first_weekday_saturday(CalendarKind::Jalali, date.year, date.month) + date.day as i32 - 1)
            .rem_euclid(7) as usize;
    let mut body = format!(
        "امروز {}، {} {} {} است.\n",
        weekdays[weekday],
        crate::persian_digits(date.day),
        month_name(CalendarKind::Jalali, date.month),
        crate::persian_digits(date.year)
    );
    let events = app.official_events(date);
    let mut titles = Vec::new();
    if app.settings.show_official_events {
        if app.is_official_holiday(date) {
            titles.push("تعطیل رسمی".to_owned());
        }
        if date.year != app.events.source_year {
            titles.push("دادهٔ مناسبت‌های این سال در دسترس نیست.".to_owned());
        } else if events.is_empty() {
            titles.push("برای امروز مناسبتی ثبت نشده است.".to_owned());
        } else {
            titles.extend(events.iter().map(|event| event.title.clone()));
        }
    }
    if !titles.is_empty() {
        body.push_str("\nمناسبت‌های تقویم\n");
        body.push_str(&titles.join("\n"));
    }
    Notice {
        title: "تاریخ و مناسبت‌های امروز — گاه‌یار".into(),
        body,
        update: false,
        details: false,
        events: Vec::new(),
        sections: vec![EventSection {
            date: app.today_gregorian,
            calendar: CalendarKind::Jalali,
            rows: titles
                .into_iter()
                .map(|title| EventRow { title, time: None })
                .collect(),
        }],
    }
}

fn today_personal_events(
    app: &crate::AppState,
    now: ReminderMoment,
    pending: &[(ReminderKey, &PersonalEvent)],
) -> Vec<EventOccurrence> {
    let mut entries: Vec<_> = app
        .personal
        .on(now.date)
        .filter(|event| !event.expired(now.date, now.date, now.time))
        .filter(|event| {
            !pending
                .iter()
                .any(|(key, _)| key.event_id == event.id && key.moment.date == now.date)
        })
        .map(|event| EventOccurrence {
            event: event.clone(),
            date: now.date,
        })
        .collect();
    entries.sort_by_key(|entry| (entry.event.reminder.is_none(), entry.event.reminder));
    entries
}

fn personal_sections(
    entries: &[EventOccurrence],
    calendar: crate::CalendarKind,
) -> Vec<EventSection> {
    let mut sections: Vec<EventSection> = Vec::new();
    for entry in entries {
        if sections
            .last()
            .is_none_or(|section| section.date != entry.date)
        {
            sections.push(EventSection {
                date: entry.date,
                calendar,
                rows: Vec::new(),
            });
        }
        sections.last_mut().unwrap().rows.push(EventRow {
            title: entry.event.title.clone(),
            time: entry.event.reminder,
        });
    }
    sections
}

fn personal_notice(entries: &[EventOccurrence], calendar: crate::CalendarKind) -> Option<Notice> {
    if entries.is_empty() {
        return None;
    }
    let body = entries
        .iter()
        .map(|entry| {
            let event = &entry.event;
            match event.reminder {
                Some(time) => format!("• {}  —  {}", time.label(), event.title),
                None => format!("• {}", event.title),
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    Some(Notice {
        title: "رویدادهای امروز من".into(),
        body,
        update: false,
        details: true,
        events: entries.to_vec(),
        sections: personal_sections(entries, calendar),
    })
}

pub fn start(hwnd: HWND) {
    let current = env!("CARGO_PKG_VERSION");
    let dir = directory();
    let previous = fs::read_to_string(dir.join("notification-version.txt")).ok();
    let notes = fs::read(dir.join("update-notes.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<UpdateNotes>(&bytes).ok());
    let update = update_notice(previous.as_deref().map(str::trim), notes.as_ref(), current);
    if update.is_none() {
        let _ = fs::create_dir_all(&dir);
        let _ = fs::write(dir.join("notification-version.txt"), current);
    }
    {
        let mut q = queue().lock().unwrap();
        if let Some(notice) = update {
            q.pending.push_back(notice);
        }
        let app = crate::state().lock().unwrap();
        if app.settings.notify_today {
            q.pending.push_back(today_notice(&app));
        }
    }
    scan_reminders(hwnd, true);
    let q = queue().lock().unwrap();
    if q.current.is_none() && !q.pending.is_empty() {
        unsafe {
            SetTimer(hwnd, TIMER_ID, 1500, None);
        }
    }
}
pub fn today_changed(hwnd: HWND) {
    let notices = {
        let app = crate::state().lock().unwrap();
        app.settings.notify_today.then(|| {
            (
                today_notice(&app),
                personal_notice(
                    &today_personal_events(&app, ReminderMoment::now(), &[]),
                    app.settings.main_calendar,
                ),
            )
        })
    };
    if let Some((official, personal)) = notices {
        let mut q = queue().lock().unwrap();
        q.pending.retain(|n| n.update);
        q.pending.push_back(official);
        q.pending.extend(personal);
        unsafe {
            let delay = if q.current.is_some() { 35_000 } else { 1500 };
            SetTimer(hwnd, TIMER_ID, delay, None);
        }
    }
}
// UTF-16 bounds include a terminator; never split a surrogate pair.
fn copy_text<const N: usize>(destination: &mut [u16; N], text: &str) {
    destination.fill(0);
    let mut used = 0;
    for ch in text.chars().filter(|c| *c != '\0') {
        let mut encoded = [0; 2];
        let units = ch.encode_utf16(&mut encoded);
        if used + units.len() >= N {
            break;
        }
        destination[used..used + units.len()].copy_from_slice(units);
        used += units.len();
    }
}
fn preview(body: &str, allow_details: bool) -> String {
    if body.encode_utf16().count() < 256 {
        return body.into();
    }
    let mut prefix = [0; 215];
    copy_text(&mut prefix, body);
    let end = prefix.iter().position(|c| *c == 0).unwrap();
    let prefix = String::from_utf16_lossy(&prefix[..end]);
    if allow_details {
        format!("{prefix}…\nبرای متن کامل کلیک کنید.")
    } else {
        format!("{prefix}…")
    }
}
fn native_data(hwnd: HWND, notice: &Notice) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = crate::TRAY_ID;
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
    copy_text(&mut data.szInfoTitle, &notice.title);
    copy_text(&mut data.szInfo, &preview(&notice.body, notice.details));
    data
}

fn show_card(hwnd: HWND, notice: &Notice) -> bool {
    if notice.sections.is_empty() {
        crate::event_toast::show(hwnd, &notice.title, &notice.body, notice.update)
    } else {
        let occurrences = (!notice.events.is_empty()).then(|| notice.events.clone());
        crate::event_toast::show_events(hwnd, &notice.title, notice.sections.clone(), occurrences)
    }
}

pub fn tick(hwnd: HWND) {
    unsafe {
        KillTimer(hwnd, TIMER_ID);
    }
    // Read the switch at delivery time, so turning it off cancels queued daily notices.
    let (enabled, native) = {
        let app = crate::state().lock().unwrap();
        (app.settings.notify_today, app.settings.native_notifications)
    };
    let mut q = queue().lock().unwrap();
    q.pending.retain(|n| n.update || enabled);
    // GahYar cards can stack. The shell tray icon serves one balloon at a time.
    while let Some(notice) = q.pending.front() {
        let shown = if native {
            let data = native_data(hwnd, notice);
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) != 0 }
        } else {
            show_card(hwnd, notice)
        };
        if !shown {
            q.failures += 1;
            if q.failures < 3 {
                unsafe {
                    SetTimer(hwnd, TIMER_ID, 3000, None);
                }
            }
            return;
        }
        let notice = q.pending.pop_front().unwrap();
        q.failures = 0;
        if notice.update {
            let dir = directory();
            if fs::write(
                dir.join("notification-version.txt"),
                env!("CARGO_PKG_VERSION"),
            )
            .is_ok()
            {
                let _ = fs::remove_file(dir.join("update-notes.json"));
            }
        }
        q.current = native.then_some(notice);
        if native {
            if !q.pending.is_empty() {
                unsafe {
                    SetTimer(hwnd, TIMER_ID, 35_000, None);
                }
            }
            return;
        }
    }
}
pub fn dismissed(hwnd: HWND) {
    let mut q = queue().lock().unwrap();
    q.current = None;
    if !q.pending.is_empty() {
        unsafe {
            SetTimer(hwnd, TIMER_ID, 1500, None);
        }
    }
}
pub fn open_details(hwnd: HWND) {
    let notice = queue().lock().unwrap().current.take();
    dismissed(hwnd);
    if let Some(n) = notice.filter(|n| n.details) {
        if n.update {
            unsafe { crate::message_window::show_changelog(hwnd, &n.title, &n.body) };
        } else if n.events.is_empty() {
            unsafe {
                crate::show_message(hwnd, &n.title, &n.body, MB_OK | MB_ICONINFORMATION);
            }
        } else {
            crate::event_window::show_occurrences(hwnd, hwnd, &n.title, n.events);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "opens the two startup cards on a Windows desktop"]
    fn startup_stacks_separate_official_and_personal_cards() {
        use crate::*;
        unsafe {
            let now = ReminderMoment::now();
            let yesterday = add_day(CalendarKind::Gregorian, now.date, -1);
            let timed = PersonalEvent {
                id: 1,
                title: "یادآوری دیروز".into(),
                description: String::new(),
                start: yesterday,
                calendar: CalendarKind::Gregorian,
                repeat: local_events::Repeat::Once,
                reminder: ReminderTime::new(9, 15),
                remind_from: None,
            };
            let today = PersonalEvent {
                id: 2,
                title: "رویداد امروز".into(),
                start: now.date,
                reminder: None,
                ..timed.clone()
            };
            {
                let mut app = state().lock().unwrap();
                app.today_gregorian = now.date;
                app.settings.native_notifications = false;
                app.settings.notify_today = true;
                app.personal = local_events::Store::fixture(vec![timed, today]);
                queue()
                    .lock()
                    .unwrap()
                    .pending
                    .push_back(today_notice(&app));
            }
            reminder_delivery().lock().unwrap().history.checked_day = Some(yesterday);
            let owner = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!owner.is_null());
            scan_reminders(owner, true);
            tick(owner);
            let find =
                |name: &str| FindWindowW(wide("GahYarEventToast").as_ptr(), wide(name).as_ptr());
            let official = find("تاریخ و مناسبت‌های امروز — گاه‌یار");
            let personal = find("رویدادها و یادآوری‌های من");
            assert_ne!(IsWindowVisible(official), 0);
            assert_ne!(IsWindowVisible(personal), 0);
            assert!(reminder_history(ReminderStatus::Missed).is_empty());
            assert_eq!(reminder_history(ReminderStatus::Past).len(), 1);
            DestroyWindow(official);
            DestroyWindow(personal);
            DestroyWindow(owner);
        }
    }

    #[test]
    fn reminder_catches_up_today_on_first_run_and_across_days_after_restart() {
        use crate::{CalendarKind, Date, local_events::Repeat};
        let day = Date::new(2026, 12, 29);
        let time = ReminderTime { hour: 9, minute: 0 };
        let timed = PersonalEvent {
            id: 12,
            title: "Reminder".into(),
            description: String::new(),
            calendar: CalendarKind::Gregorian,
            start: day,
            repeat: Repeat::Daily,
            reminder: Some(time),
            remind_from: None,
        };
        let now = ReminderMoment {
            date: day,
            time: ReminderTime {
                hour: 10,
                minute: 0,
            },
        };
        let events = [timed];
        let mut history = ReminderHistory::default();
        let pending = history.pending(now, &events);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].0.moment, ReminderMoment { date: day, time });
        let keys = pending.into_iter().map(|(key, _)| key).collect::<Vec<_>>();
        assert!(history.remember_missed(
            now,
            &keys,
            &[EventOccurrence {
                event: events[0].clone(),
                date: day,
            }]
        ));
        assert_eq!(history.missed[0].status, ReminderStatus::Missed);
        history.record(day, keys);
        let mut resumed: ReminderHistory =
            serde_json::from_slice(&serde_json::to_vec(&history).unwrap()).unwrap();
        assert!(resumed.pending(now, &events).is_empty());
        assert!(
            resumed
                .list_and_review(ReminderStatus::Missed, day)
                .is_empty()
        );
        let past = resumed.list_and_review(ReminderStatus::Past, day);
        assert_eq!(past.len(), 1);
        assert_eq!(past[0].event.id, 12);
        assert_eq!(past[0].date, day);
        let next = ReminderMoment {
            date: Date::new(2026, 12, 31),
            ..now
        };
        let pending = resumed.pending(next, &events);
        assert_eq!(
            pending
                .iter()
                .map(|(key, _)| key.moment.date.day)
                .collect::<Vec<_>>(),
            [30, 31]
        );
    }

    #[test]
    fn reviewing_a_missed_occurrence_survives_restart_without_muting_its_next_occurrence() {
        use crate::{CalendarKind, Date, local_events::Repeat};
        let date = Date::new(2026, 12, 22);
        let time = ReminderTime::new(9, 0).unwrap();
        let now = ReminderMoment {
            date,
            time: ReminderTime::new(10, 0).unwrap(),
        };
        let event = PersonalEvent {
            id: 10,
            title: "تمرین روزانه".into(),
            description: String::new(),
            start: date,
            calendar: CalendarKind::Gregorian,
            repeat: Repeat::Daily,
            reminder: Some(time),
            remind_from: None,
        };
        let events = [event.clone()];
        let mut history = ReminderHistory::default();
        let key = history.pending(now, &events)[0].0;
        let occurrence = EventOccurrence { event, date };
        assert!(history.remember_missed(now, &[key], &[occurrence.clone()]));
        assert_eq!(
            history.list_and_review(ReminderStatus::Missed, date).len(),
            1
        );
        assert!(
            history
                .list_and_review(ReminderStatus::Missed, date)
                .is_empty()
        );
        let mut resumed: ReminderHistory =
            serde_json::from_slice(&serde_json::to_vec(&history).unwrap()).unwrap();
        assert!(resumed.pending(now, &events).is_empty());
        let next = ReminderMoment {
            date: Date::new(2026, 12, 23),
            time,
        };
        let pending = resumed.pending(next, &events);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].0.moment, next);
        let legacy: MissedReminder =
            serde_json::from_value(serde_json::to_value(occurrence).unwrap()).unwrap();
        assert_eq!(legacy.status, ReminderStatus::Past);
    }

    #[test]
    fn simultaneous_reminders_precede_missed_and_rescheduling_fires_once() {
        use crate::{CalendarKind, Date, local_events::Repeat};
        let date = Date::new(2026, 12, 22);
        let now = ReminderMoment {
            date,
            time: ReminderTime::new(11, 15).unwrap(),
        };
        let event = PersonalEvent {
            id: 1,
            title: "اول".into(),
            description: String::new(),
            calendar: CalendarKind::Gregorian,
            start: date,
            repeat: Repeat::Daily,
            reminder: Some(now.time),
            remind_from: None,
        };
        let mut events = [
            PersonalEvent {
                id: 3,
                reminder: ReminderTime::new(9, 0),
                ..event.clone()
            },
            PersonalEvent {
                id: 2,
                ..event.clone()
            },
            event,
        ];
        let mut history = ReminderHistory::default();
        let keys: Vec<_> = history
            .pending(now, &events)
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        assert_eq!(
            keys.iter().map(|k| k.event_id).collect::<Vec<_>>(),
            [2, 1, 3]
        );
        history.record(date, keys);
        events[2].reminder = ReminderTime::new(11, 17);
        assert!(history.pending(now, &events).is_empty());
        let later = ReminderMoment {
            date,
            time: events[2].reminder.unwrap(),
        };
        let pending = history.pending(later, &events);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].0.event_id, 1);
        history.record(date, vec![pending[0].0]);
        assert!(history.pending(later, &events).is_empty());
    }

    #[test]
    #[ignore = "waits for a real local clock minute and displays a Windows desktop reminder"]
    fn reminder_reaches_a_real_visible_window_at_the_scheduled_minute() {
        use crate::*;
        const PROBE: usize = 90;
        const DEADLINE: usize = 91;
        const TITLE: &str = "یادآوری رویداد شخصی";
        static RESULT: AtomicBool = AtomicBool::new(false);
        static MISSED: AtomicBool = AtomicBool::new(false);

        unsafe extern "system" fn receiver(
            hwnd: HWND,
            msg: u32,
            wp: WPARAM,
            lp: LPARAM,
        ) -> LRESULT {
            unsafe {
                if msg == WM_TIMER {
                    match wp {
                        REMINDER_TIMER_ID => return main_window_proc(hwnd, msg, wp, lp),
                        PROBE => {
                            let card = FindWindowW(
                                wide("GahYarEventToast").as_ptr(),
                                wide(if MISSED.load(Ordering::SeqCst) {
                                    "یادآوری‌های ازدست‌رفته"
                                } else {
                                    TITLE
                                })
                                .as_ptr(),
                            );
                            let mut process = 0;
                            if !card.is_null() && IsWindowVisible(card) != 0 {
                                GetWindowThreadProcessId(card, &mut process);
                                let mut alpha = 0;
                                if process == std::process::id()
                                    && GetLayeredWindowAttributes(
                                        card,
                                        null_mut(),
                                        &mut alpha,
                                        null_mut(),
                                    ) != 0
                                    && alpha == 255
                                {
                                    RESULT.store(true, Ordering::SeqCst);
                                    DestroyWindow(card);
                                    PostQuitMessage(0);
                                }
                            }
                            return 0;
                        }
                        DEADLINE => {
                            PostQuitMessage(1);
                            return 0;
                        }
                        _ => {}
                    }
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }

        unsafe {
            let now = ReminderMoment::now();
            let next = (u16::from(now.time.hour) * 60 + u16::from(now.time.minute) + 1) % 1440;
            let date = if next == 0 {
                add_day(CalendarKind::Gregorian, now.date, 1)
            } else {
                now.date
            };
            let time = ReminderTime {
                hour: (next / 60) as u8,
                minute: (next % 60) as u8,
            };
            let fixture = PersonalEvent {
                id: 1,
                title: "آزمون زمان واقعی گاه‌یار".into(),
                description: String::new(),
                start: date,
                calendar: CalendarKind::Gregorian,
                repeat: local_events::Repeat::Once,
                reminder: Some(time),
                remind_from: None,
            };
            {
                let mut app = state().lock().unwrap();
                app.personal = local_events::Store::fixture(vec![fixture]);
                app.settings.native_notifications = false;
            }
            let class = wide("GahYarReminderClockFixture");
            let instance = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(receiver),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..zeroed()
            };
            assert_ne!(RegisterClassW(&wc), 0);
            let owner = CreateWindowExW(
                0,
                class.as_ptr(),
                wide("آزمون زمان‌بندی").as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!owner.is_null());
            check_reminders(owner);
            assert_ne!(SetTimer(owner, PROBE, 100, None), 0);
            assert_ne!(SetTimer(owner, DEADLINE, 65_000, None), 0);
            let mut msg: MSG = zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            assert!(
                RESULT.load(Ordering::SeqCst),
                "expected a visible opaque reminder at the actual scheduled minute"
            );
            assert_eq!(ReminderMoment::now(), ReminderMoment { date, time });
            if next > 0 {
                let earlier = ReminderTime {
                    hour: ((next - 1) / 60) as u8,
                    minute: ((next - 1) % 60) as u8,
                };
                state().lock().unwrap().personal =
                    local_events::Store::fixture(vec![PersonalEvent {
                        id: 2,
                        title: "آزمون یادآوری گذشته".into(),
                        description: String::new(),
                        start: date,
                        calendar: CalendarKind::Gregorian,
                        repeat: local_events::Repeat::Once,
                        reminder: Some(earlier),
                        remind_from: None,
                    }]);
                MISSED.store(true, Ordering::SeqCst);
                RESULT.store(false, Ordering::SeqCst);
                assert_ne!(SetTimer(owner, DEADLINE, 5000, None), 0);
                check_reminders(owner);
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                assert!(
                    RESULT.load(Ordering::SeqCst),
                    "expected the past reminder to open the missed list"
                );
            }
            DestroyWindow(owner);
        }
    }

    #[test]
    #[ignore = "sends a native Windows test notification"]
    fn native_shell_accepts_notification() {
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                crate::wide("STATIC").as_ptr(),
                crate::wide("GahYar notification integration test").as_ptr(),
                0,
                0,
                0,
                10,
                10,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let notice = Notice { title: "آزمایش اعلان گاه‌یار".into(),
                body: "این یک اعلان آزمایشی Windows است؛ تاریخ و مناسبت‌های امروز هنگام اجرای برنامه نمایش داده می‌شوند.".into(), update: false, details:false, events:Vec::new(), sections:Vec::new() };
            let mut data = native_data(hwnd, &notice);
            data.uFlags = NIF_ICON | NIF_TIP;
            data.hIcon = LoadIconW(std::ptr::null_mut(), IDI_INFORMATION);
            copy_text(&mut data.szTip, "آزمایش گاه‌یار");
            let added = Shell_NotifyIconW(NIM_ADD, &data);
            let sent = if added != 0 {
                Shell_NotifyIconW(NIM_MODIFY, &native_data(hwnd, &notice))
            } else {
                0
            };
            std::thread::sleep(std::time::Duration::from_secs(3));
            Shell_NotifyIconW(NIM_DELETE, &data);
            DestroyWindow(hwnd);
            assert_ne!(added, 0, "Windows rejected the temporary tray icon");
            assert_ne!(sent, 0, "Windows rejected the native notification");
        }
    }

    #[test]
    fn utf16_limits_and_overflow_preserve_valid_text() {
        for text in ["💛".repeat(200), "مناسبت امروز ".repeat(50), "abc".into()] {
            let mut buffer = [0; 256];
            copy_text(&mut buffer, &preview(&text, true));
            let end = buffer.iter().position(|c| *c == 0).unwrap();
            assert!(String::from_utf16(&buffer[..end]).is_ok());
            if text.encode_utf16().count() >= 256 {
                assert!(
                    String::from_utf16(&buffer[..end])
                        .unwrap()
                        .contains("کلیک کنید")
                );
            }
        }
    }
    #[test]
    fn upgrade_only_once_and_never_on_first_install_or_downgrade() {
        assert!(update_notice(None, None, "2.9.2").is_none());
        assert!(update_notice(Some("2.9.2"), None, "2.9.2").is_none());
        assert!(update_notice(Some("3.0.0"), None, "2.9.2").is_none());
        assert!(update_notice(Some("2.9.1"), None, "2.9.2").is_some());
        let notes = UpdateNotes {
            version: "2.9.2".into(),
            body: "**اصلاح اعلان**".into(),
        };
        assert_eq!(
            update_notice(None, Some(&notes), "2.9.2").unwrap().body,
            "اصلاح اعلان"
        );
        assert!(update_notice(Some("2.9.2"), Some(&notes), "2.9.2").is_none());
        assert!(update_notice(None, Some(&notes), "2.9.1").is_none());
    }
    #[test]
    fn today_ignores_selected_date_and_display_preferences() {
        let mut app = crate::AppState {
            settings: crate::Settings::default(),
            events: crate::EventStore::load(),
            personal: crate::local_events::Store::default(),
            today_gregorian: crate::calendar::Date::new(2026, 3, 21),
            year: 1405,
            month: 1,
            selected_day: None,
            event_day_chosen: false,
            event_scroll: 0,
            hovered_cell: None,
        };
        let date = app.today_gregorian;
        let event = |id, title: &str, reminder| PersonalEvent {
            id,
            title: title.into(),
            description: String::new(),
            start: date,
            calendar: crate::CalendarKind::Gregorian,
            repeat: crate::local_events::Repeat::Once,
            reminder,
            remind_from: None,
        };
        app.personal = crate::local_events::Store::fixture(vec![
            event(1, "تمرین", ReminderTime::new(15, 30)),
            event(2, "نوبت گذشته", ReminderTime::new(8, 0)),
            event(3, "خرید", None),
        ]);
        app.year = 1404;
        app.month = 5;
        app.selected_day = Some(10);
        app.settings.show_events = false;
        let n = today_notice(&app);
        assert!(n.body.contains("۱ فروردین ۱۴۰۵"), "{}", n.body);
        assert!(n.body.contains("نوروز"), "{}", n.body);
        assert!(n.body.contains("تعطیل رسمی"));
        assert!(!n.body.contains("تمرین"));
        assert!(!n.body.contains("نوبت گذشته"));
        assert!(!n.body.contains("خرید"));
        let now = ReminderMoment {
            date,
            time: ReminderTime::new(10, 0).unwrap(),
        };
        let mut history = ReminderHistory::default();
        let pending = history.pending(now, app.personal.items());
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].1.title, "نوبت گذشته");
        let summary = personal_notice(
            &today_personal_events(&app, now, &pending),
            app.settings.main_calendar,
        )
        .unwrap();
        assert!(summary.body.contains("۱۵:۳۰  —  تمرین"));
        assert!(summary.body.contains("• خرید"));
        assert!(!summary.body.contains("نوروز"));
        assert!(!summary.body.contains("نوبت گذشته"));
        app.today_gregorian = crate::calendar::Date::new(2027, 4, 1);
        assert!(today_notice(&app).body.contains("در دسترس نیست"));
    }
}
