//! Native Windows Shell notifications attached to the existing tray icon.
use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const TIMER_ID: usize = 3;
#[derive(Clone, Debug)]
struct Notice {
    title: String,
    body: String,
    update: bool,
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
        include_str!("../RELEASE_NOTES.md")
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
    if app
        .events
        .is_official_holiday(date.year, date.month, date.day)
    {
        body.push_str("تعطیل رسمی\n");
    }
    let events = app.events.events_for_day(date.year, date.month, date.day);
    if date.year != app.events.source_year {
        body.push_str("دادهٔ مناسبت‌های این سال در دسترس نیست.");
    } else if events.is_empty() {
        body.push_str("برای امروز مناسبتی ثبت نشده است.");
    } else {
        body.push_str(
            &events
                .iter()
                .map(|e| format!("• {}", e.title))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    Notice {
        title: "تاریخ و مناسبت‌های امروز — گاه‌یار".into(),
        body,
        update: false,
    }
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
    let mut q = queue().lock().unwrap();
    if let Some(notice) = update {
        q.pending.push_back(notice);
    }
    let app = crate::state().lock().unwrap();
    if app.settings.notify_today {
        q.pending.push_back(today_notice(&app));
    }
    if !q.pending.is_empty() {
        unsafe {
            SetTimer(hwnd, TIMER_ID, 1500, None);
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
    copy_text(&mut data.szInfo, &preview(&notice.body, notice.update));
    data
}

pub fn tick(hwnd: HWND) {
    unsafe {
        KillTimer(hwnd, TIMER_ID);
    }
    // Read the switch at delivery time, so turning it off cancels queued daily notices.
    let enabled = crate::state().lock().unwrap().settings.notify_today;
    let mut q = queue().lock().unwrap();
    q.pending.retain(|n| n.update || enabled);
    let Some(notice) = q.pending.front().cloned() else {
        return;
    };
    let data = native_data(hwnd, &notice);
    if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } != 0 {
        q.pending.pop_front();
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
        q.current = Some(notice);
        if !q.pending.is_empty() {
            unsafe {
                SetTimer(hwnd, TIMER_ID, 35_000, None);
            }
        }
    } else {
        q.failures += 1;
        if q.failures < 3 {
            unsafe {
                SetTimer(hwnd, TIMER_ID, 3000, None);
            }
        }
    }
}
pub fn dismissed(hwnd: HWND) {
    if !queue().lock().unwrap().pending.is_empty() {
        unsafe {
            SetTimer(hwnd, TIMER_ID, 1500, None);
        }
    }
}
pub fn open_details(hwnd: HWND) {
    let notice = queue().lock().unwrap().current.clone();
    if let Some(n) = notice.filter(|n| n.update) {
        unsafe {
            crate::show_message(
                hwnd,
                &n.title,
                &n.body,
                MB_OK | MB_ICONINFORMATION | MB_RTLREADING | MB_RIGHT,
            );
        }
    }
    dismissed(hwnd);
}
#[cfg(test)]
mod tests {
    use super::*;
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
                body: "این یک اعلان آزمایشی Windows است؛ تاریخ و مناسبت‌های امروز هنگام اجرای برنامه نمایش داده می‌شوند.".into(), update: false };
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
            today_gregorian: crate::calendar::Date::new(2026, 3, 21),
            year: 1405,
            month: 1,
            selected_day: None,
            event_scroll: 0,
            hovered_cell: None,
        };
        app.today_gregorian = crate::calendar::Date::new(2026, 3, 21);
        app.year = 1404;
        app.month = 5;
        app.selected_day = Some(10);
        app.settings.show_events = false;
        let n = today_notice(&app);
        assert!(n.body.contains("۱ فروردین ۱۴۰۵"), "{}", n.body);
        assert!(n.body.contains("نوروز"), "{}", n.body);
        assert!(n.body.contains("تعطیل رسمی"));
        app.today_gregorian = crate::calendar::Date::new(2027, 4, 1);
        assert!(today_notice(&app).body.contains("در دسترس نیست"));
    }
}
