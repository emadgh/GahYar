#![windows_subsystem = "windows"]

mod calendar;
mod color_picker;
mod date_picker;
mod event_toast;
mod event_window;
mod events;
mod local_events;
mod message_window;
mod notifications;
mod popup_motion;
mod settings;
mod settings_panel;
mod settings_window;
mod theme;
mod time_picker;
mod update;

use std::ffi::c_void;
use std::fs;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

use calendar::{
    CalendarKind, Date, WEEKDAYS_SHORT, add_day, add_month, convert, days_in_month,
    first_weekday_saturday, from_gregorian, month_name, month_name_fa, to_gregorian,
};
use events::EventStore;
use settings::{Settings, Theme, set_autostart};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::LibraryLoader::{
    FindResourceW, GetModuleHandleW, LoadResource, LockResource, SizeofResource,
};
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const APP_NAME: &str = "GahYar";
const WEBSITE_URL: &str = "https://emadghasemi.ir";
const GITHUB_URL: &str = "https://github.com/emadgh/GahYar";
const APP_ICON_ID: usize = 1;
const MAIN_CLASS: &str = "GahYarMain";
const ABOUT_CLASS: &str = "GahYarAbout";
const CONFIRM_CLASS: &str = "GahYarConfirm";
const BASE_WIDTH: i32 = 430;
const BASE_HEIGHT_CALENDAR: i32 = 517;
const BASE_EVENTS_HEIGHT: i32 = 136;
const BASE_FOOTER_HEIGHT: i32 = 30;
const BASE_UPDATE_HEIGHT: i32 = 42;
const BASE_SETTINGS_HEIGHT: i32 = 966;
const BASE_HEIGHT_COMPACT: i32 = 126;
const BASE_ABOUT_WIDTH: i32 = 380;
const BASE_ABOUT_HEIGHT: i32 = 300;
const ABOUT_CHANGELOG_BUTTON: RECT = RECT {
    left: 70,
    top: 139,
    right: 310,
    bottom: 175,
};
const BASE_CONFIRM_WIDTH: i32 = 430;
const BASE_CONFIRM_HEIGHT: i32 = 350;

const GRID_LEFT: i32 = 18;
const GRID_TOP: i32 = 159;
const GRID_CONTENT_TOP_PADDING: i32 = 4;
const DAY_DOT_TOP: i32 = 48;
const DAY_DOT_BOTTOM: i32 = 52;
const CELL_WIDTH: i32 = 56;
const CELL_HEIGHT: i32 = 54;
const GRID_WIDTH: i32 = CELL_WIDTH * 7;
const GRID_BOTTOM_PADDING: i32 = 10;
const EVENTS_TOP: i32 = 503;
const COMPACT_EVENTS_TOP: i32 = 116;

const WM_TRAY: u32 = WM_APP + 1;
const WM_SHOW_EXISTING: u32 = WM_APP + 2;
const WM_UPDATE_STATUS: u32 = WM_APP + 3;
const WM_APPLY_UPDATE: u32 = WM_APP + 4;
const WM_MOUSE_LEAVE: u32 = 0x02A3;
const WM_DISMISS_POPUPS: u32 = WM_APP + 10;
const TRAY_ID: u32 = 1;
const CMD_OPEN: usize = 1001;
const CMD_SETTINGS: usize = 1002;
const CMD_ABOUT: usize = 1003;
const CMD_UPDATE: usize = 1004;
const CMD_PERSONAL: usize = 1006;
const CMD_EXIT: usize = 1005;
const DATE_REFRESH_TIMER_ID: usize = 1;
const UPDATE_CHECK_TIMER_ID: usize = 2;
const UPDATE_CHECK_INTERVAL_MS: u32 = 6 * 60 * 60 * 1000;
const CF_UNICODETEXT_FORMAT: u32 = 13;
const INSTANCE_MUTEX_NAME: &str = "Local\\GahYar.SingleInstance";
const FONT_RESOURCE_ID: usize = 101;
const RCDATA_RESOURCE_TYPE: usize = 10;

static STATE: OnceLock<Mutex<AppState>> = OnceLock::new();
static EXITING: AtomicBool = AtomicBool::new(false);
static MANUAL_UPDATE_REQUEST: AtomicBool = AtomicBool::new(false);
static ABOUT_HWND: AtomicIsize = AtomicIsize::new(0);
static CONFIRM_HWND: AtomicIsize = AtomicIsize::new(0);
static CUSTOM_TRAY_ICON: AtomicIsize = AtomicIsize::new(0);
static TRAY_ICON_REFRESH_PENDING: AtomicBool = AtomicBool::new(false);
static FONT_RESOURCE_HANDLE: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewMode {
    Calendar,
    Settings,
}

struct AppState {
    settings: Settings,
    events: EventStore,
    personal: local_events::Store,
    today_gregorian: Date,
    year: i32,
    month: u32,
    selected_day: Option<u32>,
    event_day_chosen: bool,
    event_scroll: usize,
    hovered_cell: Option<i32>,
}

struct ConfirmDialogState {
    title: String,
    message: String,
    reminder: Option<String>,
    accept_label: String,
    destructive: bool,
    accepted: bool,
}

impl AppState {
    fn new() -> Self {
        let mut local: SYSTEMTIME = unsafe { zeroed() };
        unsafe { GetLocalTime(&mut local) };
        let today_gregorian = Date::new(local.wYear as i32, local.wMonth as u32, local.wDay as u32);
        let settings = Settings::load();
        let today_main = from_gregorian(settings.main_calendar, today_gregorian);
        Self {
            settings,
            events: EventStore::load(),
            personal: local_events::Store::load(),
            today_gregorian,
            year: today_main.year,
            month: today_main.month,
            selected_day: Some(today_main.day),
            event_day_chosen: false,
            event_scroll: 0,
            hovered_cell: None,
        }
    }

    fn official_events(&self, jalali: Date) -> Vec<&events::CalendarEvent> {
        if self.settings.show_official_events {
            self.events
                .events_for_day(jalali.year, jalali.month, jalali.day)
        } else {
            Vec::new()
        }
    }

    fn is_official_holiday(&self, jalali: Date) -> bool {
        self.settings.show_official_events
            && self
                .events
                .is_official_holiday(jalali.year, jalali.month, jalali.day)
    }

    fn personal_events(&self, primary: Date) -> impl Iterator<Item = &local_events::PersonalEvent> {
        self.personal
            .on(to_gregorian(self.settings.main_calendar, primary))
    }

    fn base_height(&self) -> i32 {
        self.base_height_for(ViewMode::Calendar)
    }

    fn base_height_for(&self, view: ViewMode) -> i32 {
        let update_height = if !self.settings.auto_update && update::banner_visible() {
            BASE_UPDATE_HEIGHT
        } else {
            0
        };
        (if view == ViewMode::Settings {
            BASE_SETTINGS_HEIGHT + BASE_FOOTER_HEIGHT
        } else {
            (if self.settings.compact_day {
                BASE_HEIGHT_COMPACT
            } else {
                BASE_HEIGHT_CALENDAR
            }) + if self.settings.show_events {
                BASE_EVENTS_HEIGHT
            } else {
                0
            } + BASE_FOOTER_HEIGHT
        }) + update_height
    }

    fn scale(&self) -> u32 {
        self.settings.ui_scale
    }

    fn today_main(&self) -> Date {
        from_gregorian(self.settings.main_calendar, self.today_gregorian)
    }

    fn refresh_today(&mut self) -> bool {
        let mut local: SYSTEMTIME = unsafe { zeroed() };
        unsafe { GetLocalTime(&mut local) };
        let today = Date::new(local.wYear as i32, local.wMonth as u32, local.wDay as u32);
        self.refresh_date(today)
    }

    fn refresh_date(&mut self, today: Date) -> bool {
        if today == self.today_gregorian {
            return false;
        }
        let previous = self.today_main();
        let following_today = self.year == previous.year
            && self.month == previous.month
            && self.selected_day == Some(previous.day);
        self.today_gregorian = today;
        if following_today {
            let next = self.today_main();
            self.year = next.year;
            self.month = next.month;
            self.selected_day = Some(next.day);
            self.event_scroll = 0;
            self.hovered_cell = None;
        }
        true
    }

    fn set_main_calendar(&mut self, next: CalendarKind) {
        let anchor_day = self.selected_day.unwrap_or(1).min(days_in_month(
            self.settings.main_calendar,
            self.year,
            self.month,
        ));
        let anchor_g = to_gregorian(
            self.settings.main_calendar,
            Date::new(self.year, self.month, anchor_day),
        );
        self.settings.main_calendar = next;
        let converted = from_gregorian(next, anchor_g);
        self.year = converted.year;
        self.month = converted.month;
        self.selected_day = Some(converted.day);
        self.event_scroll = 0;
    }
}

fn state() -> &'static Mutex<AppState> {
    STATE.get_or_init(|| Mutex::new(AppState::new()))
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn taskbar_created_message() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe {
        let name = wide("TaskbarCreated");
        RegisterWindowMessageW(name.as_ptr())
    })
}

fn persian_digits(value: impl ToString) -> String {
    value
        .to_string()
        .chars()
        .map(|character| match character {
            '0' => '۰',
            '1' => '۱',
            '2' => '۲',
            '3' => '۳',
            '4' => '۴',
            '5' => '۵',
            '6' => '۶',
            '7' => '۷',
            '8' => '۸',
            '9' => '۹',
            other => other,
        })
        .collect()
}

fn rgb(red: u8, green: u8, blue: u8) -> COLORREF {
    red as u32 | (green as u32) << 8 | (blue as u32) << 16
}

fn scaled(value: i32, scale: u32) -> i32 {
    ((value as i64 * scale as i64 + 50) / 100) as i32
}

fn unscaled(value: i32, scale: u32) -> i32 {
    ((value as i64 * 100 + scale as i64 / 2) / scale as i64) as i32
}

fn scaled_rect(rect: RECT, scale: u32) -> RECT {
    RECT {
        left: scaled(rect.left, scale),
        top: scaled(rect.top, scale),
        right: scaled(rect.right, scale),
        bottom: scaled(rect.bottom, scale),
    }
}

fn calendar_column(column: i32, rtl: bool) -> i32 {
    if rtl { 6 - column } else { column }
}

#[derive(Clone, Copy)]
struct Palette {
    background: COLORREF,
    surface: COLORREF,
    surface_alt: COLORREF,
    calendar_panel: COLORREF,
    text: COLORREF,
    muted: COLORREF,
    faint: COLORREF,
    accent: COLORREF,
    accent_text: COLORREF,
    accent_label: COLORREF,
    holiday: COLORREF,
    border: COLORREF,
    event: COLORREF,
    selected: COLORREF,
}

impl Palette {
    fn from_colors(colors: theme::ThemeColors) -> Self {
        if !colors.is_custom() {
            return Self::from_theme(colors.theme);
        }
        let primary = colors.primary;
        let fg = theme::foreground(primary);
        // Changing only accent must retain the preset's surface hierarchy.
        let [surface, surface_alt, panel] =
            if primary == theme::ThemeColors::preset(colors.theme).primary {
                let preset = Self::from_theme(colors.theme);
                [preset.surface, preset.surface_alt, preset.calendar_panel]
                    .map(|v| [v as u8, (v >> 8) as u8, (v >> 16) as u8])
            } else {
                theme::surfaces(primary)
            };
        let mut selected = panel;
        for step in (0..=12).rev() {
            let candidate = theme::mix(panel, colors.accent, step as f32 / 100.0);
            if theme::contrast(candidate, fg) >= 4.5 {
                selected = candidate;
                break;
            }
        }
        let backgrounds = [primary, surface, surface_alt, panel, selected];
        let c = |v: [u8; 3]| rgb(v[0], v[1], v[2]);
        Self {
            background: c(primary),
            surface: c(surface),
            surface_alt: c(surface_alt),
            calendar_panel: c(panel),
            text: c(theme::readable(fg, &backgrounds)),
            muted: c(theme::readable(theme::mix(primary, fg, 0.65), &backgrounds)),
            faint: c(theme::mix(primary, fg, 0.4)),
            accent: c(colors.accent),
            accent_text: c(theme::foreground(colors.accent)),
            accent_label: c(theme::readable(colors.accent, &backgrounds)),
            holiday: c(theme::readable([230, 65, 65], &backgrounds)),
            border: c(theme::mix(primary, fg, 0.18)),
            event: c(theme::readable([60, 140, 240], &backgrounds)),
            selected: c(selected),
        }
    }

    fn from_theme(theme: Theme) -> Self {
        match theme {
            Theme::Dark => Self {
                background: rgb(30, 31, 33),
                surface: rgb(43, 45, 48),
                surface_alt: rgb(53, 56, 60),
                calendar_panel: rgb(32, 35, 39),
                text: rgb(240, 241, 243),
                muted: rgb(176, 183, 192),
                faint: rgb(91, 97, 104),
                accent: rgb(248, 211, 88),
                accent_text: rgb(24, 24, 24),
                accent_label: rgb(248, 211, 88),
                holiday: rgb(255, 104, 104),
                border: rgb(70, 70, 70),
                event: rgb(126, 180, 255),
                selected: rgb(64, 58, 38),
            },
            Theme::Light => Self {
                background: rgb(231, 233, 236),
                surface: rgb(250, 250, 250),
                surface_alt: rgb(241, 243, 246),
                calendar_panel: rgb(245, 246, 248),
                text: rgb(27, 31, 36),
                muted: rgb(91, 98, 107),
                faint: rgb(176, 181, 188),
                accent: rgb(230, 181, 43),
                accent_text: rgb(29, 25, 12),
                accent_label: rgb(230, 181, 43),
                holiday: rgb(206, 49, 49),
                border: rgb(211, 214, 219),
                event: rgb(32, 100, 191),
                selected: rgb(255, 246, 205),
            },
        }
    }
}

unsafe fn create_font(height: i32, weight: i32, family: &str) -> HFONT {
    let family = wide(family);
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            DEFAULT_PITCH as u32 | FF_DONTCARE as u32,
            family.as_ptr(),
        )
    }
}

unsafe fn fill_rect_color(hdc: HDC, rect: RECT, color: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(hdc, &rect, brush);
        DeleteObject(brush as HGDIOBJ);
    }
}

unsafe fn draw_round_fill(hdc: HDC, rect: RECT, color: COLORREF, radius: i32) {
    unsafe {
        let brush = CreateSolidBrush(color);
        let old_brush = SelectObject(hdc, brush as HGDIOBJ);
        let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN) as HGDIOBJ);
        RoundRect(
            hdc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius,
            radius,
        );
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        DeleteObject(brush as HGDIOBJ);
    }
}

unsafe fn draw_round_outline(hdc: HDC, rect: RECT, color: COLORREF, radius: i32, width: i32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, width.max(1), color);
        let old_pen = SelectObject(hdc, pen as HGDIOBJ);
        let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH) as HGDIOBJ);
        RoundRect(
            hdc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius,
            radius,
        );
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        DeleteObject(pen as HGDIOBJ);
    }
}

unsafe fn draw_text(
    hdc: HDC,
    text: &str,
    mut rect: RECT,
    color: COLORREF,
    font: HFONT,
    format: u32,
) {
    unsafe {
        let old_font = SelectObject(hdc, font as HGDIOBJ);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, color);
        let mut content = wide(text);
        DrawTextW(hdc, content.as_mut_ptr(), -1, &mut rect, format);
        SelectObject(hdc, old_font);
    }
}

struct Fonts {
    tiny: HFONT,
    small: HFONT,
    regular: HFONT,
    medium: HFONT,
    day: HFONT,
    title: HFONT,
    icon: HFONT,
}

impl Fonts {
    unsafe fn create(scale: u32) -> Self {
        unsafe {
            Self {
                tiny: create_font(-scaled(11, scale), FW_NORMAL as i32, "Vazirmatn"),
                small: create_font(-scaled(13, scale), FW_NORMAL as i32, "Vazirmatn"),
                regular: create_font(-scaled(15, scale), FW_NORMAL as i32, "Vazirmatn"),
                medium: create_font(-scaled(16, scale), FW_SEMIBOLD as i32, "Vazirmatn"),
                day: create_font(-scaled(22, scale), FW_SEMIBOLD as i32, "Vazirmatn"),
                title: create_font(-scaled(23, scale), FW_BOLD as i32, "Vazirmatn"),
                icon: create_font(-scaled(20, scale), FW_NORMAL as i32, "Segoe UI Symbol"),
            }
        }
    }

    unsafe fn destroy(self) {
        unsafe {
            DeleteObject(self.tiny as HGDIOBJ);
            DeleteObject(self.small as HGDIOBJ);
            DeleteObject(self.regular as HGDIOBJ);
            DeleteObject(self.medium as HGDIOBJ);
            DeleteObject(self.day as HGDIOBJ);
            DeleteObject(self.title as HGDIOBJ);
            DeleteObject(self.icon as HGDIOBJ);
        }
    }
}

fn main_date_heading(app: &AppState) -> String {
    const WEEKDAYS: [&str; 7] = [
        "شنبه",
        "یکشنبه",
        "دوشنبه",
        "سه‌شنبه",
        "چهارشنبه",
        "پنجشنبه",
        "جمعه",
    ];
    let day = heading_date(app).day;
    let weekday =
        (first_weekday_saturday(app.settings.main_calendar, app.year, app.month) + day as i32 - 1)
            .rem_euclid(7) as usize;
    let (day_text, year_text) = match app.settings.main_calendar {
        CalendarKind::Gregorian => (day.to_string(), app.year.to_string()),
        CalendarKind::Jalali | CalendarKind::Hijri => {
            (persian_digits(day), persian_digits(app.year))
        }
    };
    format!(
        "{}، {} {} {}",
        WEEKDAYS[weekday],
        day_text,
        month_name(app.settings.main_calendar, app.month),
        year_text
    )
}

fn heading_date(app: &AppState) -> Date {
    let today = app.today_main();
    let day = app.selected_day.unwrap_or_else(|| {
        if app.year == today.year && app.month == today.month {
            today.day
        } else {
            1
        }
    });
    Date::new(app.year, app.month, day)
}

fn secondary_ranges(app: &AppState) -> Vec<String> {
    if !app.settings.show_subtitles {
        return Vec::new();
    }
    let date = heading_date(app);
    [
        CalendarKind::Gregorian,
        CalendarKind::Jalali,
        CalendarKind::Hijri,
    ]
    .into_iter()
    .filter(|kind| {
        *kind != app.settings.main_calendar
            && match kind {
                CalendarKind::Gregorian => app.settings.show_gregorian,
                CalendarKind::Jalali => app.settings.show_jalali,
                CalendarKind::Hijri => app.settings.show_hijri,
            }
    })
    .map(|kind| {
        let date = convert(date, app.settings.main_calendar, kind);
        if kind == CalendarKind::Gregorian {
            format!(
                "{} {} {}",
                date.day,
                month_name(kind, date.month),
                date.year
            )
        } else {
            format!(
                "{} {} {}",
                persian_digits(date.day),
                month_name_fa(kind, date.month),
                persian_digits(date.year)
            )
        }
    })
    .collect()
}
fn adjacent_date(kind: CalendarKind, year: i32, month: u32, cell_index: i32) -> (Date, bool) {
    let first = first_weekday_saturday(kind, year, month);
    let current_days = days_in_month(kind, year, month) as i32;
    let relative = cell_index - first + 1;
    if relative >= 1 && relative <= current_days {
        return (Date::new(year, month, relative as u32), true);
    }
    if relative < 1 {
        let mut previous_year = year;
        let mut previous_month = month;
        add_month(kind, &mut previous_year, &mut previous_month, -1);
        let day = days_in_month(kind, previous_year, previous_month) as i32 + relative;
        return (Date::new(previous_year, previous_month, day as u32), false);
    }
    let mut next_year = year;
    let mut next_month = month;
    add_month(kind, &mut next_year, &mut next_month, 1);
    (
        Date::new(next_year, next_month, (relative - current_days) as u32),
        false,
    )
}

fn secondary_dates(app: &AppState, primary: Date) -> Vec<(CalendarKind, Date)> {
    let mut values = Vec::new();
    let main = app.settings.main_calendar;
    for kind in [
        CalendarKind::Jalali,
        CalendarKind::Gregorian,
        CalendarKind::Hijri,
    ] {
        let enabled = match kind {
            CalendarKind::Jalali => app.settings.show_jalali,
            CalendarKind::Gregorian => app.settings.show_gregorian,
            CalendarKind::Hijri => app.settings.show_hijri,
        };
        if enabled && kind != main {
            values.push((kind, convert(primary, main, kind)));
        }
    }
    values
}

struct EventItem<'a> {
    day: u32,
    title: &'a str,
    holiday: bool,
    source: EventSource<'a>,
}

enum EventSource<'a> {
    Personal(&'a local_events::PersonalEvent),
    Official(&'a events::CalendarEvent),
}

fn event_items_for_view(app: &AppState) -> Vec<EventItem<'_>> {
    let mut personal = Vec::new();
    let mut official = Vec::new();
    let main = app.settings.main_calendar;
    let first = app.selected_day.unwrap_or(1);
    let last = app
        .selected_day
        .unwrap_or(days_in_month(main, app.year, app.month));
    for day in first..=last {
        let primary = Date::new(app.year, app.month, day);
        personal.extend(app.personal_events(primary).map(|event| EventItem {
            day,
            title: &event.title,
            holiday: false,
            source: EventSource::Personal(event),
        }));
        let jalali = convert(primary, main, CalendarKind::Jalali);
        official.extend(
            app.official_events(jalali)
                .into_iter()
                .map(|event| EventItem {
                    day,
                    title: &event.title,
                    holiday: event.official_holiday,
                    source: EventSource::Official(event),
                }),
        );
    }
    personal.extend(official);
    personal
}

const EVENT_ROW_TOP: i32 = 38;
const EVENT_ROW_STEP: i32 = 30;
const EVENT_ROW_HEIGHT: i32 = 28;
const EVENT_ROW_COUNT: usize = 3;

fn day_events_at(app: &AppState, x: i32, y: i32) -> Option<(Vec<event_window::DayEvent>, usize)> {
    if !app.settings.show_events || !(40..=399).contains(&x) {
        return None;
    }
    let offset = y - events_top(app) - EVENT_ROW_TOP;
    if offset < 0 || offset % EVENT_ROW_STEP >= EVENT_ROW_HEIGHT {
        return None;
    }
    let row = (offset / EVENT_ROW_STEP) as usize;
    if row >= EVENT_ROW_COUNT {
        return None;
    }
    let items = event_items_for_view(app);
    let first = app
        .event_scroll
        .min(items.len().saturating_sub(EVENT_ROW_COUNT));
    let clicked = first + row;
    let day = items.get(clicked)?.day;
    let date = to_gregorian(
        app.settings.main_calendar,
        Date::new(app.year, app.month, day),
    );
    let mut selected = 0;
    let mut entries = Vec::new();
    for (index, item) in items
        .into_iter()
        .enumerate()
        .filter(|(_, item)| item.day == day)
    {
        if index == clicked {
            selected = entries.len();
        }
        entries.push(match item.source {
            EventSource::Personal(event) => {
                event_window::DayEvent::Personal(local_events::EventOccurrence {
                    event: event.clone(),
                    date,
                })
            }
            EventSource::Official(event) => event_window::DayEvent::Official(event.clone()),
        });
    }
    Some((entries, selected))
}

fn events_top(app: &AppState) -> i32 {
    if app.settings.compact_day {
        COMPACT_EVENTS_TOP
    } else {
        EVENTS_TOP
    }
}

fn move_calendar_day(app: &mut AppState, delta: i32) {
    let current = app.selected_day.unwrap_or_else(|| {
        let today = app.today_main();
        if app.year == today.year && app.month == today.month {
            today.day
        } else {
            1
        }
    });
    let next = add_day(
        app.settings.main_calendar,
        Date::new(app.year, app.month, current),
        delta,
    );
    app.year = next.year;
    app.month = next.month;
    app.selected_day = Some(next.day);
    app.event_day_chosen = true;
    app.event_scroll = 0;
}

unsafe fn paint_main(hwnd: HWND, view: ViewMode, scroll: i32) {
    unsafe {
        let mut ps: PAINTSTRUCT = zeroed();
        let window_hdc = BeginPaint(hwnd, &mut ps);
        if window_hdc.is_null() {
            return;
        }

        let app = state().lock().unwrap();
        let scale = if view == ViewMode::Settings {
            settings_window::display_scale()
        } else {
            app.scale()
        };
        let palette = Palette::from_colors(theme::ThemeColors::from_settings(&app.settings));
        let fonts = Fonts::create(scale);
        let width = scaled(
            if view == ViewMode::Settings {
                settings_panel::WIDTH
            } else {
                BASE_WIDTH
            },
            scale,
        );
        let height = scaled(
            if view == ViewMode::Settings {
                settings_panel::HEIGHT
            } else {
                app.base_height_for(view)
            },
            scale,
        );
        let hdc = CreateCompatibleDC(window_hdc);
        let bitmap = CreateCompatibleBitmap(window_hdc, width, height);
        if hdc.is_null() || bitmap.is_null() {
            if !hdc.is_null() {
                DeleteDC(hdc);
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap as HGDIOBJ);
            }
            drop(app);
            fonts.destroy();
            EndPaint(hwnd, &ps);
            return;
        }
        let old_bitmap = SelectObject(hdc, bitmap as HGDIOBJ);
        fill_rect_color(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            palette.background,
        );
        draw_round_fill(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            palette.surface,
            scaled(18, scale),
        );

        match view {
            ViewMode::Calendar => paint_calendar(hdc, &app, &palette, &fonts),
            ViewMode::Settings => settings_panel::paint(hdc, &app, &palette, &fonts, scale),
        }

        draw_round_outline(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: width - 1,
                bottom: height - 1,
            },
            palette.border,
            scaled(18, scale),
            1,
        );
        let mut client: RECT = zeroed();
        GetClientRect(hwnd, &mut client);
        BitBlt(
            window_hdc,
            0,
            0,
            width,
            client.bottom,
            hdc,
            0,
            scroll,
            SRCCOPY,
        );
        SelectObject(hdc, old_bitmap);
        DeleteObject(bitmap as HGDIOBJ);
        DeleteDC(hdc);
        drop(app);
        fonts.destroy();
        EndPaint(hwnd, &ps);
    }
}

unsafe fn paint_calendar(hdc: HDC, app: &AppState, palette: &Palette, fonts: &Fonts) {
    unsafe {
        let scale = app.scale();
        let sr = |rect| scaled_rect(rect, scale);

        // Navigation, title and utility buttons.
        draw_round_fill(
            hdc,
            sr(RECT {
                left: 14,
                top: 12,
                right: 66,
                bottom: 44,
            }),
            palette.surface_alt,
            scaled(12, scale),
        );
        draw_text(
            hdc,
            "‹",
            sr(RECT {
                left: 14,
                top: 8,
                right: 66,
                bottom: 44,
            }),
            palette.accent_label,
            fonts.icon,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_round_fill(
            hdc,
            sr(RECT {
                left: 364,
                top: 12,
                right: 416,
                bottom: 44,
            }),
            palette.surface_alt,
            scaled(12, scale),
        );
        draw_text(
            hdc,
            "›",
            sr(RECT {
                left: 364,
                top: 8,
                right: 416,
                bottom: 44,
            }),
            palette.accent_label,
            fonts.icon,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let today = app.today_main();
        let today_is_active = app.year == today.year
            && app.month == today.month
            && app.selected_day == Some(today.day);
        let date_block_offset = if today_is_active { 5 } else { 0 };

        draw_text(
            hdc,
            &main_date_heading(app),
            sr(RECT {
                left: 72,
                top: 7 + date_block_offset,
                right: 358,
                bottom: 43 + date_block_offset,
            }),
            palette.accent_label,
            fonts.medium,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
        );

        let compact = app.settings.compact_day;
        let ranges = secondary_ranges(app);
        if let Some(first) = ranges.first() {
            draw_text(
                hdc,
                first,
                sr(RECT {
                    left: 58,
                    top: 44 + date_block_offset,
                    right: 372,
                    bottom: 62 + date_block_offset,
                }),
                palette.text,
                fonts.small,
                DT_CENTER
                    | DT_VCENTER
                    | DT_SINGLELINE
                    | if first.is_ascii() { 0 } else { DT_RTLREADING },
            );
        }
        if let Some(second) = ranges.get(1) {
            draw_text(
                hdc,
                second,
                sr(RECT {
                    left: 58,
                    top: 62 + date_block_offset,
                    right: 372,
                    bottom: 80 + date_block_offset,
                }),
                palette.muted,
                fonts.small,
                DT_CENTER
                    | DT_VCENTER
                    | DT_SINGLELINE
                    | if second.is_ascii() { 0 } else { DT_RTLREADING },
            );
        }

        draw_round_fill(
            hdc,
            sr(RECT {
                left: 16,
                top: 57,
                right: 50,
                bottom: 89,
            }),
            palette.surface_alt,
            scaled(11, scale),
        );
        draw_text(
            hdc,
            "ⓘ",
            sr(RECT {
                left: 16,
                top: 56,
                right: 50,
                bottom: 88,
            }),
            palette.muted,
            fonts.icon,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_round_fill(
            hdc,
            sr(RECT {
                left: 380,
                top: 57,
                right: 414,
                bottom: 89,
            }),
            palette.surface_alt,
            scaled(11, scale),
        );
        draw_text(
            hdc,
            "⚙",
            sr(RECT {
                left: 380,
                top: 55,
                right: 414,
                bottom: 89,
            }),
            palette.muted,
            fonts.icon,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        if !app.personal.items().is_empty() {
            let bounds = sr(MANAGE_EVENTS_BUTTON);
            draw_round_fill(hdc, bounds, palette.surface_alt, scaled(11, scale));
            draw_text(
                hdc,
                "≡",
                bounds,
                palette.muted,
                fonts.icon,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
        for (rect, label) in calendar_actions(app)
            .into_iter()
            .zip(["برو به امروز", "افزودن رویداد"])
        {
            if let Some(rect) = rect {
                let rect = sr(rect);
                draw_round_fill(hdc, rect, palette.accent, scaled(10, scale));
                draw_text(
                    hdc,
                    label,
                    rect,
                    palette.accent_text,
                    fonts.tiny,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
                );
            }
        }

        if !compact {
            // Weekday header.
            draw_round_fill(
                hdc,
                sr(RECT {
                    left: GRID_LEFT,
                    top: 116,
                    right: GRID_LEFT + GRID_WIDTH,
                    bottom: 150,
                }),
                palette.accent,
                scaled(10, scale),
            );
            for (index, weekday) in WEEKDAYS_SHORT.iter().enumerate() {
                let visual_column = calendar_column(index as i32, app.settings.calendar_rtl);
                let left = GRID_LEFT + visual_column * CELL_WIDTH;
                draw_text(
                    hdc,
                    weekday,
                    sr(RECT {
                        left,
                        top: 116,
                        right: left + CELL_WIDTH,
                        bottom: 150,
                    }),
                    palette.accent_text,
                    fonts.medium,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
                );
            }

            // Calendar grid.
            draw_round_fill(
                hdc,
                sr(RECT {
                    left: GRID_LEFT,
                    top: GRID_TOP,
                    right: GRID_LEFT + GRID_WIDTH,
                    bottom: GRID_TOP + CELL_HEIGHT * 6 + GRID_BOTTOM_PADDING,
                }),
                palette.calendar_panel,
                scaled(14, scale),
            );

            let now = notifications::ReminderMoment::now();
            for cell in 0..42 {
                let row = cell / 7;
                let column = cell % 7;
                let visual_column = calendar_column(column, app.settings.calendar_rtl);
                let (primary, in_current_month) =
                    adjacent_date(app.settings.main_calendar, app.year, app.month, cell);
                let gregorian = to_gregorian(app.settings.main_calendar, primary);
                let jalali = from_gregorian(CalendarKind::Jalali, gregorian);
                let is_today = gregorian == app.today_gregorian;
                let is_selected = in_current_month && app.selected_day == Some(primary.day);
                let is_friday = column == 6;
                let official_holiday = app.is_official_holiday(jalali);
                let has_events = !app.official_events(jalali).is_empty();

                let left = GRID_LEFT + visual_column * CELL_WIDTH;
                let top = GRID_TOP + GRID_CONTENT_TOP_PADDING + row * CELL_HEIGHT;
                let cell_rect = sr(RECT {
                    left: left + 3,
                    top: top + 3,
                    right: left + CELL_WIDTH - 3,
                    bottom: top + CELL_HEIGHT,
                });
                if is_selected {
                    draw_round_fill(hdc, cell_rect, palette.selected, scaled(9, scale));
                    draw_round_outline(
                        hdc,
                        cell_rect,
                        palette.accent,
                        scaled(9, scale),
                        scaled(2, scale),
                    );
                } else if is_today {
                    draw_round_outline(
                        hdc,
                        cell_rect,
                        palette.accent,
                        scaled(9, scale),
                        scaled(2, scale),
                    );
                }

                if app.hovered_cell == Some(cell) {
                    draw_round_outline(
                        hdc,
                        sr(RECT {
                            left: left + 1,
                            top: top + 1,
                            right: left + CELL_WIDTH - 1,
                            bottom: top + CELL_HEIGHT,
                        }),
                        rgb(170, 170, 170),
                        scaled(10, scale),
                        scaled(1, scale).max(1),
                    );
                }
                let primary_color = if !in_current_month {
                    palette.faint
                } else if is_friday || official_holiday {
                    palette.holiday
                } else {
                    palette.text
                };
                draw_text(
                    hdc,
                    &secondary_day_text(app.settings.main_calendar, primary.day),
                    sr(RECT {
                        left: left + 5,
                        top: top + 4,
                        right: left + CELL_WIDTH - 5,
                        bottom: top + 31,
                    }),
                    primary_color,
                    fonts.day,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
                );

                let secondary = secondary_dates(app, primary);
                let secondary_color = if in_current_month {
                    palette.muted
                } else {
                    palette.faint
                };
                if secondary.len() == 1 {
                    let (kind, date) = secondary[0];
                    draw_text(
                        hdc,
                        &secondary_day_text(kind, date.day),
                        sr(RECT {
                            left: left + 3,
                            top: top + 32,
                            right: left + CELL_WIDTH - 3,
                            bottom: top + 49,
                        }),
                        secondary_color,
                        fonts.tiny,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
                    );
                } else if secondary.len() >= 2 {
                    let (first_kind, first_date) = secondary[0];
                    let (second_kind, second_date) = secondary[1];
                    draw_text(
                        hdc,
                        &secondary_day_text(first_kind, first_date.day),
                        sr(RECT {
                            left: left + 3,
                            top: top + 32,
                            right: left + CELL_WIDTH / 2 + 1,
                            bottom: top + 49,
                        }),
                        secondary_color,
                        fonts.tiny,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
                    );
                    draw_text(
                        hdc,
                        &secondary_day_text(second_kind, second_date.day),
                        sr(RECT {
                            left: left + CELL_WIDTH / 2 - 1,
                            top: top + 32,
                            right: left + CELL_WIDTH - 3,
                            bottom: top + 49,
                        }),
                        secondary_color,
                        fonts.tiny,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
                    );
                }

                let mut personal = app.personal_events(primary).peekable();
                let has_personal = personal.peek().is_some();
                let active = personal.any(|event| !event.expired(gregorian, now.date, now.time));
                if has_events || has_personal {
                    let dot_color = if official_holiday {
                        palette.holiday
                    } else {
                        palette.event
                    };
                    let center = left + CELL_WIDTH / 2;
                    let dot = |x: i32, color| {
                        draw_round_fill(
                            hdc,
                            sr(RECT {
                                left: x - 2,
                                right: x + 3,
                                top: top + DAY_DOT_TOP,
                                bottom: top + DAY_DOT_BOTTOM,
                            }),
                            color,
                            scaled(3, scale),
                        );
                    };
                    if has_events {
                        dot(center - if has_personal { 4 } else { 0 }, dot_color);
                    }
                    if has_personal {
                        dot(
                            center + if has_events { 4 } else { 0 },
                            personal_event_color(palette, !active),
                        );
                    }
                }
            }
        }

        paint_day_tooltip(hdc, app, palette, fonts);

        if app.settings.show_events {
            paint_events(hdc, app, palette, fonts);
        }
        paint_footer(hdc, app, palette, fonts, ViewMode::Calendar);
    }
}

unsafe fn paint_day_tooltip(hdc: HDC, app: &AppState, palette: &Palette, fonts: &Fonts) {
    if app.settings.compact_day {
        return;
    }
    let Some(cell) = app.hovered_cell else {
        return;
    };
    let (primary, _) = adjacent_date(app.settings.main_calendar, app.year, app.month, cell);
    let jalali = convert(primary, app.settings.main_calendar, CalendarKind::Jalali);
    let official = app.official_events(jalali);
    let lines: Vec<_> = app
        .personal_events(primary)
        .map(|e| format!("• شخصی: {}", e.title))
        .take(3)
        .chain(official.iter().map(|e| format!("• {}", e.title)))
        .take(3)
        .collect();
    if lines.is_empty() {
        return;
    }
    let row = cell / 7;
    let logical_column = cell % 7;
    let visual_column = calendar_column(logical_column, app.settings.calendar_rtl);
    let width = 286;
    let height = 34 + lines.len() as i32 * 22;
    let center = GRID_LEFT + visual_column * CELL_WIDTH + CELL_WIDTH / 2;
    let left = (center - width / 2).clamp(12, BASE_WIDTH - width - 12);
    let top = if row <= 2 {
        GRID_TOP + (row + 1) * CELL_HEIGHT + 4
    } else {
        GRID_TOP + row * CELL_HEIGHT - height - 4
    };
    unsafe {
        let scale = app.scale();
        let rect = scaled_rect(
            RECT {
                left,
                top,
                right: left + width,
                bottom: top + height,
            },
            scale,
        );
        draw_round_fill(hdc, rect, palette.surface_alt, scaled(10, scale));
        draw_round_outline(hdc, rect, palette.accent, scaled(10, scale), 1);
        for (index, line) in lines.iter().enumerate() {
            let y = top + 10 + index as i32 * 22;
            draw_text(
                hdc,
                line,
                scaled_rect(
                    RECT {
                        left: left + 12,
                        top: y,
                        right: left + width - 12,
                        bottom: y + 22,
                    },
                    scale,
                ),
                palette.text,
                fonts.small,
                DT_RIGHT
                    | DT_VCENTER
                    | DT_SINGLELINE
                    | DT_END_ELLIPSIS
                    | DT_RTLREADING
                    | DT_NOPREFIX,
            );
        }
    }
}

unsafe fn update_day_hover(hwnd: HWND, x: i32, y: i32) {
    let changed = {
        let mut app = state().lock().unwrap();
        let x = unscaled(x, app.scale());
        let y = unscaled(y, app.scale());
        let next = if let Some(cell) =
            grid_cell_at_point(app.settings.compact_day, app.settings.calendar_rtl, x, y)
        {
            let (primary, _) = adjacent_date(app.settings.main_calendar, app.year, app.month, cell);
            let jalali = convert(primary, app.settings.main_calendar, CalendarKind::Jalali);
            (!app.official_events(jalali).is_empty()
                || app.personal_events(primary).next().is_some())
            .then_some(cell)
        } else {
            None
        };
        let changed = app.hovered_cell != next;
        app.hovered_cell = next;
        changed
    };
    if changed {
        unsafe {
            InvalidateRect(hwnd, null(), 0);
        }
    }
}

fn grid_cell_at_point(compact: bool, rtl: bool, x: i32, y: i32) -> Option<i32> {
    let first_row = GRID_TOP + GRID_CONTENT_TOP_PADDING;
    if compact
        || !(GRID_LEFT..GRID_LEFT + GRID_WIDTH).contains(&x)
        || !(first_row..first_row + CELL_HEIGHT * 6).contains(&y)
    {
        return None;
    }
    Some((y - first_row) / CELL_HEIGHT * 7 + calendar_column((x - GRID_LEFT) / CELL_WIDTH, rtl))
}

fn secondary_day_text(kind: CalendarKind, day: u32) -> String {
    match kind {
        CalendarKind::Gregorian => day.to_string(),
        CalendarKind::Jalali | CalendarKind::Hijri => persian_digits(day),
    }
}

unsafe fn paint_events(hdc: HDC, app: &AppState, palette: &Palette, fonts: &Fonts) {
    unsafe {
        let scale = app.scale();
        let sr = |rect| scaled_rect(rect, scale);
        let top = events_top(app);
        let bottom = top + BASE_EVENTS_HEIGHT - 8;
        draw_round_fill(
            hdc,
            sr(RECT {
                left: 18,
                top,
                right: 412,
                bottom,
            }),
            palette.surface_alt,
            scaled(13, scale),
        );

        let section_title = if let Some(day) = app.selected_day {
            format!("رویدادهای روز {}", persian_digits(day))
        } else {
            "رویدادهای این ماه".to_string()
        };
        draw_text(
            hdc,
            &section_title,
            sr(RECT {
                left: 30,
                top: top + 8,
                right: 400,
                bottom: top + 34,
            }),
            palette.text,
            fonts.medium,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
        );

        let items = event_items_for_view(app);
        if items.is_empty() {
            let message = if !app.settings.show_official_events {
                "برای این بازه رویداد شخصی ثبت نشده است."
            } else if app.events.source_year
                == convert(
                    Date::new(app.year, app.month, 1),
                    app.settings.main_calendar,
                    CalendarKind::Jalali,
                )
                .year
            {
                "برای این بازه مناسبتی ثبت نشده است."
            } else {
                "فایل رویداد پیوست فقط اطلاعات سال ۱۴۰۵ را دارد."
            };
            draw_text(
                hdc,
                message,
                sr(RECT {
                    left: 30,
                    top: top + 39,
                    right: 398,
                    bottom: bottom - 8,
                }),
                palette.muted,
                fonts.small,
                DT_RIGHT | DT_VCENTER | DT_WORDBREAK | DT_RTLREADING,
            );
            return;
        }

        let now = notifications::ReminderMoment::now();
        let item_count = items.len();
        let max_scroll = item_count.saturating_sub(EVENT_ROW_COUNT);
        let start = app.event_scroll.min(max_scroll);
        let mut y = top + EVENT_ROW_TOP;
        for item in items.into_iter().skip(start).take(EVENT_ROW_COUNT) {
            let item_bottom = y + EVENT_ROW_HEIGHT;
            let (badge_color, title_color) = if let EventSource::Personal(event) = item.source {
                let date = to_gregorian(
                    app.settings.main_calendar,
                    Date::new(app.year, app.month, item.day),
                );
                let color = personal_event_color(palette, event.expired(date, now.date, now.time));
                draw_round_fill(
                    hdc,
                    sr(RECT {
                        left: 40,
                        top: y + 1,
                        right: 351,
                        bottom: item_bottom - 1,
                    }),
                    palette.calendar_panel,
                    scaled(8, scale),
                );
                (color, color)
            } else if item.holiday {
                (palette.holiday, palette.holiday)
            } else {
                (palette.event, palette.text)
            };
            let badge = sr(RECT {
                left: 356,
                top: y + 2,
                right: 399,
                bottom: item_bottom,
            });
            draw_round_fill(hdc, badge, palette.calendar_panel, scaled(10, scale));
            draw_text(
                hdc,
                &persian_digits(item.day),
                badge,
                badge_color,
                fonts.small,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
            );
            draw_text(
                hdc,
                item.title,
                sr(RECT {
                    left: 44,
                    top: y,
                    right: 344,
                    bottom: item_bottom,
                }),
                title_color,
                fonts.small,
                DT_RIGHT
                    | DT_VCENTER
                    | DT_SINGLELINE
                    | DT_END_ELLIPSIS
                    | DT_RTLREADING
                    | DT_NOPREFIX,
            );
            y += EVENT_ROW_STEP;
        }

        if item_count > 3 {
            let track_top = top + 40;
            let track_bottom = bottom - 10;
            let track_height = track_bottom - track_top;
            let thumb_height = ((track_height * 3) / item_count as i32).max(18);
            let max_offset = track_height - thumb_height;
            let thumb_offset = if max_scroll == 0 {
                0
            } else {
                max_offset * start as i32 / max_scroll as i32
            };
            draw_round_fill(
                hdc,
                sr(RECT {
                    left: 22,
                    top: track_top,
                    right: 27,
                    bottom: track_bottom,
                }),
                palette.border,
                scaled(3, scale),
            );
            draw_round_fill(
                hdc,
                sr(RECT {
                    left: 21,
                    top: track_top + thumb_offset,
                    right: 28,
                    bottom: track_top + thumb_offset + thumb_height,
                }),
                palette.accent,
                scaled(4, scale),
            );
        }
    }
}

unsafe fn paint_footer(hdc: HDC, app: &AppState, palette: &Palette, fonts: &Fonts, view: ViewMode) {
    unsafe {
        let scale = app.scale();
        let top = app.base_height_for(view) - BASE_FOOTER_HEIGHT;
        paint_update_banner(hdc, app, palette, fonts, top);
        draw_text(
            hdc,
            "عماد قاسمی - emadghasemi.ir",
            scaled_rect(
                RECT {
                    left: 184,
                    top,
                    right: BASE_WIDTH - 12,
                    bottom: top + BASE_FOOTER_HEIGHT - 3,
                },
                scale,
            ),
            palette.accent_label,
            fonts.tiny,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
        );
        draw_text(
            hdc,
            "|",
            scaled_rect(
                RECT {
                    left: 172,
                    top,
                    right: 184,
                    bottom: top + BASE_FOOTER_HEIGHT - 3,
                },
                scale,
            ),
            palette.muted,
            fonts.tiny,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text(
            hdc,
            &format!("گاه‌یار نسخه {}", persian_digits(env!("CARGO_PKG_VERSION"))),
            scaled_rect(
                RECT {
                    left: 10,
                    top,
                    right: 172,
                    bottom: top + BASE_FOOTER_HEIGHT - 3,
                },
                scale,
            ),
            palette.accent_label,
            fonts.tiny,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
        );
    }
}

unsafe fn paint_update_banner(
    hdc: HDC,
    app: &AppState,
    palette: &Palette,
    fonts: &Fonts,
    footer_top: i32,
) {
    if app.settings.auto_update {
        return;
    }
    let status = update::status();
    let (text, color) = match status {
        update::UpdateStatus::Available(info) => (
            format!(
                "نسخه جدید {} منتشر شده — برای بروزرسانی کلیک کنید",
                persian_digits(info.version)
            ),
            palette.accent,
        ),
        update::UpdateStatus::Downloading => {
            ("در حال دریافت و نصب نسخه جدید…".to_string(), palette.event)
        }
        update::UpdateStatus::Failed(_) => (
            "بروزرسانی خودکار ناموفق بود — دانلود دستی".to_string(),
            palette.holiday,
        ),
        _ => return,
    };
    unsafe {
        let scale = app.scale();
        let top = footer_top - BASE_UPDATE_HEIGHT;
        draw_round_fill(
            hdc,
            scaled_rect(
                RECT {
                    left: 18,
                    top: top + 4,
                    right: BASE_WIDTH - 18,
                    bottom: footer_top - 3,
                },
                scale,
            ),
            palette.surface_alt,
            scaled(11, scale),
        );
        draw_text(
            hdc,
            &text,
            scaled_rect(
                RECT {
                    left: 28,
                    top: top + 4,
                    right: BASE_WIDTH - 28,
                    bottom: footer_top - 3,
                },
                scale,
            ),
            color,
            fonts.small,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
        );
    }
}

fn point_from_lparam(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam as u32 & 0xffff) as i16 as i32;
    let y = ((lparam as u32 >> 16) & 0xffff) as i16 as i32;
    (x, y)
}

fn calendar_actions(app: &AppState) -> [Option<RECT>; 2] {
    let today = app.today_main();
    let back_to_today = !app.settings.compact_day
        && (app.year != today.year
            || app.month != today.month
            || app.selected_day != Some(today.day));
    let add_event = app.event_day_chosen && app.selected_day.is_some();
    let button = |center| RECT {
        left: center - 44,
        top: 84,
        right: center + 44,
        bottom: 108,
    };
    let center = BASE_WIDTH / 2;
    match (back_to_today, add_event) {
        (true, true) => [Some(button(center - 49)), Some(button(center + 49))],
        (true, false) => [Some(button(center)), None],
        (false, true) => [None, Some(button(center))],
        (false, false) => [None, None],
    }
}

const MANAGE_EVENTS_BUTTON: RECT = RECT {
    left: 341,
    top: 57,
    right: 375,
    bottom: 89,
};

fn personal_event_color(palette: &Palette, expired: bool) -> COLORREF {
    let background = palette.calendar_panel;
    let background = [
        background as u8,
        (background >> 8) as u8,
        (background >> 16) as u8,
    ];
    let colors = if expired {
        [[159, 159, 159], [111, 111, 111], [79, 79, 79]]
    } else {
        [[255, 215, 66], [149, 104, 0], [110, 75, 0]]
    };
    let [r, g, b] = colors
        .into_iter()
        .find(|&color| theme::contrast(color, background) >= 4.5)
        .unwrap_or(if expired {
            [219, 219, 219]
        } else {
            [255, 230, 122]
        });
    rgb(r, g, b)
}

fn personal_event_details(
    kind: CalendarKind,
    date: Date,
    event: &local_events::PersonalEvent,
) -> String {
    let gregorian = to_gregorian(kind, date);
    let now = notifications::ReminderMoment::now();
    let status = if event.expired(gregorian, now.date, now.time) {
        "گذشته"
    } else {
        "در پیش"
    };
    let mut details = format!(
        "{} {} {} ({})  •  {}",
        persian_digits(date.day),
        month_name_fa(kind, date.month),
        persian_digits(date.year),
        kind.title(),
        status
    );
    if let Some(time) = event.reminder {
        details.push_str(&format!("\nساعت یادآوری: {}", time.label()));
    }
    if event.repeat != local_events::Repeat::Once {
        details.push_str(&format!(
            "\nتکرار: {}",
            local_events::Repeat::LABELS[event.repeat.index()]
        ));
    }
    details.push_str("\n\n");
    details.push_str(if event.description.trim().is_empty() {
        "توضیحی ثبت نشده است."
    } else {
        &event.description
    });
    details
}

fn point_in(rect: RECT, x: i32, y: i32) -> bool {
    (rect.left..rect.right).contains(&x) && (rect.top..rect.bottom).contains(&y)
}

fn event_seed(app: &AppState) -> (CalendarKind, Date) {
    let date = app.selected_day.map_or_else(
        || app.today_main(),
        |day| Date::new(app.year, app.month, day),
    );
    (app.settings.main_calendar, date)
}

unsafe fn handle_main_click(hwnd: HWND, x: i32, y: i32) {
    let mut add_event = None;
    let event_details;
    let mut manage_events = false;
    let mut open_settings = false;
    let mut show_about_dialog = false;
    let mut open_website_link = false;
    let mut open_github_link = false;
    let mut start_update = false;
    let mut update_release_url = None;
    {
        let mut app = state().lock().unwrap();
        let x = unscaled(x, app.scale());
        let y = unscaled(y, app.scale());
        let [today_button, add_button] = calendar_actions(&app);
        event_details = day_events_at(&app, x, y);
        let footer_top = app.base_height() - BASE_FOOTER_HEIGHT;
        if event_details.is_some() {
            // The event row owns this click.
        } else if y >= footer_top {
            if x >= 178 {
                open_website_link = true;
            } else {
                open_github_link = true;
            }
        } else if !app.settings.auto_update
            && update::banner_visible()
            && y >= footer_top - BASE_UPDATE_HEIGHT
        {
            match update::status() {
                update::UpdateStatus::Available(_) => start_update = true,
                update::UpdateStatus::Failed(info) => update_release_url = Some(info.release_url),
                _ => {}
            }
        } else {
            if y >= 8 && y <= 48 && x <= 75 {
                if app.settings.compact_day {
                    move_calendar_day(&mut app, -1);
                } else {
                    let kind = app.settings.main_calendar;
                    let (mut year, mut month) = (app.year, app.month);
                    add_month(
                        kind,
                        &mut year,
                        &mut month,
                        if app.settings.calendar_rtl { 1 } else { -1 },
                    );
                    app.year = year;
                    app.month = month;
                    app.selected_day = None;
                    app.event_day_chosen = false;
                    app.event_scroll = 0;
                }
            } else if y >= 8 && y <= 48 && x >= 355 {
                if app.settings.compact_day {
                    move_calendar_day(&mut app, 1);
                } else {
                    let kind = app.settings.main_calendar;
                    let (mut year, mut month) = (app.year, app.month);
                    add_month(
                        kind,
                        &mut year,
                        &mut month,
                        if app.settings.calendar_rtl { -1 } else { 1 },
                    );
                    app.year = year;
                    app.month = month;
                    app.selected_day = None;
                    app.event_day_chosen = false;
                    app.event_scroll = 0;
                }
            } else if (54..=94).contains(&y) && x <= 62 {
                show_about_dialog = true;
            } else if (54..=94).contains(&y) && x >= 379 {
                open_settings = true;
            } else if today_button.is_some_and(|rect| point_in(rect, x, y)) {
                let today = app.today_main();
                let today_is_active = app.year == today.year
                    && app.month == today.month
                    && app.selected_day == Some(today.day);
                if !today_is_active {
                    app.year = today.year;
                    app.month = today.month;
                    app.selected_day = Some(today.day);
                    app.event_day_chosen = false;
                    app.event_scroll = 0;
                }
            } else if add_button.is_some_and(|rect| point_in(rect, x, y)) {
                add_event = Some(event_seed(&app));
            } else if point_in(MANAGE_EVENTS_BUTTON, x, y) && !app.personal.items().is_empty() {
                manage_events = true;
            } else if let Some(cell) =
                grid_cell_at_point(app.settings.compact_day, app.settings.calendar_rtl, x, y)
            {
                let (clicked, in_current) =
                    adjacent_date(app.settings.main_calendar, app.year, app.month, cell);
                if !in_current {
                    app.year = clicked.year;
                    app.month = clicked.month;
                }
                app.selected_day = if in_current
                    && app.event_day_chosen
                    && app.selected_day == Some(clicked.day)
                {
                    None
                } else {
                    Some(clicked.day)
                };
                app.event_day_chosen = app.selected_day.is_some();
                app.event_scroll = 0;
            } else if app.settings.show_events
                && (16..=36).contains(&x)
                && (events_top(&app) + 36..=events_top(&app) + BASE_EVENTS_HEIGHT - 8).contains(&y)
            {
                let count = event_items_for_view(&app).len();
                let max_scroll = count.saturating_sub(3);
                if max_scroll > 0 {
                    let event_top = events_top(&app);
                    let track_top = event_top + 40;
                    let track_bottom = event_top + BASE_EVENTS_HEIGHT - 18;
                    let relative = (y - track_top).clamp(0, track_bottom - track_top);
                    app.event_scroll = (relative as usize * max_scroll
                        / (track_bottom - track_top) as usize)
                        .min(max_scroll);
                }
            }
        }
    }
    unsafe {
        InvalidateRect(hwnd, null(), 0);
    }
    settings_window::repaint_all();
    if let Some((entries, selected)) = event_details {
        event_window::show_day_events(hwnd, hwnd, "رویدادهای روز", entries, selected);
    }
    if let Some(seed) = add_event {
        event_window::show_add(hwnd, seed);
    }
    if manage_events {
        event_window::show_manager(hwnd);
    }
    if open_settings {
        settings_window::show(hwnd);
    }
    if show_about_dialog {
        unsafe {
            show_about(hwnd);
        }
    }
    if open_website_link {
        unsafe {
            open_website(hwnd);
        }
    }
    if open_github_link {
        unsafe {
            open_github(hwnd);
        }
    }
    if start_update {
        update::start_download(hwnd, WM_UPDATE_STATUS, WM_APPLY_UPDATE);
    }
    if let Some(url) = update_release_url {
        unsafe {
            open_url(hwnd, &url);
        }
    }
}

unsafe fn install_embedded_font(instance: HINSTANCE) {
    unsafe {
        let resource = FindResourceW(
            instance,
            FONT_RESOURCE_ID as *const u16,
            RCDATA_RESOURCE_TYPE as *const u16,
        );
        if resource.is_null() {
            return;
        }
        let size = SizeofResource(instance, resource);
        let loaded = LoadResource(instance, resource);
        if size == 0 || loaded.is_null() {
            return;
        }
        let data = LockResource(loaded);
        if data.is_null() {
            return;
        }
        let mut fonts_added = 0u32;
        let handle = AddFontMemResourceEx(data, size, null(), &mut fonts_added);
        if !handle.is_null() && fonts_added > 0 {
            FONT_RESOURCE_HANDLE.store(handle as isize, Ordering::SeqCst);
        }
    }
}

unsafe fn uninstall_embedded_font() {
    let handle = FONT_RESOURCE_HANDLE.swap(0, Ordering::SeqCst) as HANDLE;
    if !handle.is_null() {
        unsafe {
            RemoveFontMemResourceEx(handle);
        }
    }
}

fn clipboard_date(kind: CalendarKind, date: Date) -> String {
    let value = format!("{:04}/{:02}/{:02}", date.year, date.month, date.day);
    if kind == CalendarKind::Gregorian {
        value
    } else {
        persian_digits(value)
    }
}

unsafe fn copy_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return false;
        }
        if EmptyClipboard() == 0 {
            CloseClipboard();
            return false;
        }
        let content = wide(text);
        let byte_len = content.len() * size_of::<u16>();
        let memory = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if memory.is_null() {
            CloseClipboard();
            return false;
        }
        let target = GlobalLock(memory) as *mut u16;
        if target.is_null() {
            GlobalFree(memory);
            CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(content.as_ptr(), target, content.len());
        GlobalUnlock(memory);
        let accepted = !SetClipboardData(CF_UNICODETEXT_FORMAT, memory as HANDLE).is_null();
        if !accepted {
            GlobalFree(memory);
        }
        CloseClipboard();
        accepted
    }
}

unsafe fn copy_date_at_point(hwnd: HWND, x: i32, y: i32) {
    let text = {
        let app = state().lock().unwrap();
        let x = unscaled(x, app.scale());
        let y = unscaled(y, app.scale());
        let Some(cell) =
            grid_cell_at_point(app.settings.compact_day, app.settings.calendar_rtl, x, y)
        else {
            return;
        };
        let (date, _) = adjacent_date(app.settings.main_calendar, app.year, app.month, cell);
        clipboard_date(app.settings.main_calendar, date)
    };
    unsafe {
        copy_text_to_clipboard(hwnd, &text);
    }
}

unsafe fn load_app_icon(instance: HINSTANCE) -> HICON {
    unsafe { LoadIconW(instance, APP_ICON_ID as *const u16) }
}

unsafe fn create_tray_day_icon(
    day: u32,
    english_digits: bool,
    white_text: bool,
    accent_background: bool,
    accent: [u8; 3],
) -> HICON {
    unsafe {
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return null_mut();
        }
        let color_dc = CreateCompatibleDC(screen);
        let mask_dc = CreateCompatibleDC(screen);
        let color = CreateCompatibleBitmap(screen, 32, 32);
        let mask = CreateBitmap(32, 32, 1, 1, null());
        if color_dc.is_null() || mask_dc.is_null() || color.is_null() || mask.is_null() {
            if !color_dc.is_null() {
                DeleteDC(color_dc);
            }
            if !mask_dc.is_null() {
                DeleteDC(mask_dc);
            }
            if !color.is_null() {
                DeleteObject(color as HGDIOBJ);
            }
            if !mask.is_null() {
                DeleteObject(mask as HGDIOBJ);
            }
            ReleaseDC(null_mut(), screen);
            return null_mut();
        }

        let old_color_bitmap = SelectObject(color_dc, color as HGDIOBJ);
        fill_rect_color(
            color_dc,
            RECT {
                left: 0,
                top: 0,
                right: 32,
                bottom: 32,
            },
            if accent_background {
                rgb(accent[0], accent[1], accent[2])
            } else {
                rgb(0, 0, 0)
            },
        );

        // White pixels in the monochrome mask are transparent; black pixels are opaque.
        // The yellow mode keeps the rounded tile. Transparent modes only mark glyphs opaque.
        let old_mask_bitmap = SelectObject(mask_dc, mask as HGDIOBJ);
        PatBlt(mask_dc, 0, 0, 32, 32, WHITENESS);
        if accent_background {
            let old_mask_brush = SelectObject(mask_dc, GetStockObject(BLACK_BRUSH) as HGDIOBJ);
            let old_mask_pen = SelectObject(mask_dc, GetStockObject(BLACK_PEN) as HGDIOBJ);
            RoundRect(mask_dc, 1, 1, 31, 31, 5, 5);
            SelectObject(mask_dc, old_mask_pen);
            SelectObject(mask_dc, old_mask_brush);
        }

        let day_text = if english_digits {
            day.to_string()
        } else {
            persian_digits(day)
        };
        let text_format = if english_digits {
            DT_CENTER | DT_VCENTER | DT_SINGLELINE
        } else {
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING
        };
        let text_rect = if english_digits {
            RECT {
                left: 2,
                top: -1,
                right: 30,
                bottom: 28,
            }
        } else {
            RECT {
                left: 0,
                top: 3,
                right: 32,
                bottom: 33,
            }
        };
        let transparent_style = !accent_background;
        let font = if english_digits {
            // English digits use a bold weight. Transparent modes get a larger glyph.
            create_font(
                if transparent_style { -26 } else { -22 },
                FW_BOLD as i32,
                "Segoe UI",
            )
        } else {
            // Persian digits stay bold. Transparent modes get a larger glyph.
            create_font(
                if transparent_style { -28 } else { -24 },
                FW_BOLD as i32,
                "Vazirmatn",
            )
        };
        if english_digits {
            // Segoe UI plus slight negative tracking keeps two-digit days compact and centered.
            SetTextCharacterExtra(color_dc, -2);
            SetTextCharacterExtra(mask_dc, -2);
        }
        let text_color = if white_text {
            rgb(255, 255, 255)
        } else {
            rgb(0, 0, 0)
        };
        draw_text(
            color_dc,
            &day_text,
            text_rect,
            text_color,
            font,
            text_format,
        );
        if !accent_background {
            draw_text(
                mask_dc,
                &day_text,
                text_rect,
                rgb(0, 0, 0),
                font,
                text_format,
            );
        }
        DeleteObject(font as HGDIOBJ);
        SelectObject(color_dc, old_color_bitmap);
        SelectObject(mask_dc, old_mask_bitmap);
        DeleteDC(color_dc);
        DeleteDC(mask_dc);
        ReleaseDC(null_mut(), screen);

        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info);
        DeleteObject(mask as HGDIOBJ);
        DeleteObject(color as HGDIOBJ);
        icon
    }
}
unsafe fn selected_tray_icon(app: &AppState) -> (HICON, bool) {
    unsafe {
        if app.settings.tray_day_icon {
            let today = from_gregorian(app.settings.main_calendar, app.today_gregorian);
            let icon = create_tray_day_icon(
                today.day,
                app.settings.tray_english_digits,
                app.settings.tray_text_white,
                app.settings.tray_accent_background,
                theme::ThemeColors::from_settings(&app.settings).accent,
            );
            if !icon.is_null() {
                return (icon, true);
            }
        }
        (load_app_icon(GetModuleHandleW(null())), false)
    }
}

unsafe fn open_website(hwnd: HWND) {
    unsafe {
        open_url(hwnd, WEBSITE_URL);
    }
}

unsafe fn open_github(hwnd: HWND) {
    unsafe {
        open_url(hwnd, GITHUB_URL);
    }
}

unsafe fn open_url(hwnd: HWND, address: &str) {
    unsafe {
        let operation = wide("open");
        let url = wide(address);
        ShellExecuteW(
            hwnd,
            operation.as_ptr(),
            url.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

fn installed_executable_path() -> Option<PathBuf> {
    std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .map(|path| path.join("GahYar").join("GahYar.exe"))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InstallationState {
    NotInstalled,
    InstalledCurrent,
    UpdateAvailable,
    InstalledOtherUpToDate,
}

fn same_executable_path(left: &Path, right: &Path) -> bool {
    let left = fs::canonicalize(left).unwrap_or_else(|_| left.to_path_buf());
    let right = fs::canonicalize(right).unwrap_or_else(|_| right.to_path_buf());
    left.to_string_lossy()
        .eq_ignore_ascii_case(&right.to_string_lossy())
}

fn executable_version(path: &Path) -> Option<(u16, u16, u16, u16)> {
    unsafe {
        let path_wide = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let mut ignored = 0u32;
        let size = GetFileVersionInfoSizeW(path_wide.as_ptr(), &mut ignored);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(
            path_wide.as_ptr(),
            0,
            size,
            data.as_mut_ptr() as *mut c_void,
        ) == 0
        {
            return None;
        }
        let root = wide("\\");
        let mut version_pointer: *mut c_void = null_mut();
        let mut version_size = 0u32;
        if VerQueryValueW(
            data.as_ptr() as *const c_void,
            root.as_ptr(),
            &mut version_pointer,
            &mut version_size,
        ) == 0
            || version_pointer.is_null()
            || version_size < size_of::<VS_FIXEDFILEINFO>() as u32
        {
            return None;
        }
        let info = &*(version_pointer as *const VS_FIXEDFILEINFO);
        if info.dwSignature != 0xFEEF04BD {
            return None;
        }
        Some((
            (info.dwFileVersionMS >> 16) as u16,
            info.dwFileVersionMS as u16,
            (info.dwFileVersionLS >> 16) as u16,
            info.dwFileVersionLS as u16,
        ))
    }
}

fn running_version_is_newer(current: &Path, installed: &Path) -> bool {
    matches!(
        (executable_version(current), executable_version(installed)),
        (Some(current), Some(installed)) if current > installed
    )
}

fn installation_state() -> InstallationState {
    let Some(installed) = installed_executable_path().filter(|path| path.is_file()) else {
        return InstallationState::NotInstalled;
    };
    let Some(current) = std::env::current_exe().ok() else {
        return InstallationState::InstalledOtherUpToDate;
    };
    if same_executable_path(&current, &installed) {
        InstallationState::InstalledCurrent
    } else if running_version_is_newer(&current, &installed) {
        InstallationState::UpdateAvailable
    } else {
        InstallationState::InstalledOtherUpToDate
    }
}

unsafe fn show_message(hwnd: HWND, title: &str, message: &str, _flags: u32) -> i32 {
    unsafe { message_window::show(hwnd, title, message) }
}
unsafe fn confirm_state(hwnd: HWND) -> Option<&'static mut ConfirmDialogState> {
    let pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut ConfirmDialogState;
    unsafe { pointer.as_mut() }
}

unsafe fn paint_confirm(hwnd: HWND) {
    unsafe {
        let Some(dialog) = confirm_state(hwnd) else {
            return;
        };
        let mut ps: PAINTSTRUCT = zeroed();
        let window_hdc = BeginPaint(hwnd, &mut ps);
        if window_hdc.is_null() {
            return;
        }

        let app = state().lock().unwrap();
        let scale = app.scale();
        let palette = Palette::from_colors(theme::ThemeColors::from_settings(&app.settings));
        let fonts = Fonts::create(scale);
        let width = scaled(BASE_CONFIRM_WIDTH, scale);
        let height = scaled(BASE_CONFIRM_HEIGHT, scale);
        let hdc = CreateCompatibleDC(window_hdc);
        let bitmap = CreateCompatibleBitmap(window_hdc, width, height);
        if hdc.is_null() || bitmap.is_null() {
            if !hdc.is_null() {
                DeleteDC(hdc);
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap as HGDIOBJ);
            }
            drop(app);
            fonts.destroy();
            EndPaint(hwnd, &ps);
            return;
        }

        let old_bitmap = SelectObject(hdc, bitmap as HGDIOBJ);
        fill_rect_color(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            palette.background,
        );
        draw_round_fill(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            palette.surface,
            scaled(18, scale),
        );
        draw_text(
            hdc,
            &dialog.title,
            scaled_rect(
                RECT {
                    left: 28,
                    top: 20,
                    right: 402,
                    bottom: 58,
                },
                scale,
            ),
            palette.accent_label,
            fonts.title,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
        );
        let message_bottom = if dialog.reminder.is_some() { 188 } else { 276 };
        draw_text(
            hdc,
            &dialog.message,
            scaled_rect(
                RECT {
                    left: 28,
                    top: 68,
                    right: 402,
                    bottom: message_bottom,
                },
                scale,
            ),
            palette.text,
            fonts.regular,
            DT_RIGHT | DT_WORDBREAK | DT_RTLREADING,
        );
        if let Some(reminder) = dialog.reminder.as_deref() {
            let reminder_rect = scaled_rect(
                RECT {
                    left: 28,
                    top: 198,
                    right: 402,
                    bottom: 276,
                },
                scale,
            );
            draw_round_fill(hdc, reminder_rect, palette.selected, scaled(11, scale));
            draw_round_outline(hdc, reminder_rect, palette.accent, scaled(11, scale), 1);
            draw_text(
                hdc,
                reminder,
                scaled_rect(
                    RECT {
                        left: 40,
                        top: 204,
                        right: 390,
                        bottom: 270,
                    },
                    scale,
                ),
                palette.text,
                fonts.small,
                DT_RIGHT | DT_WORDBREAK | DT_RTLREADING,
            );
        }

        let cancel_rect = scaled_rect(
            RECT {
                left: 26,
                top: 292,
                right: 204,
                bottom: 332,
            },
            scale,
        );
        let accept_rect = scaled_rect(
            RECT {
                left: 226,
                top: 292,
                right: 404,
                bottom: 332,
            },
            scale,
        );
        draw_round_fill(hdc, cancel_rect, palette.surface_alt, scaled(12, scale));
        draw_round_outline(hdc, cancel_rect, palette.border, scaled(12, scale), 1);
        draw_text(
            hdc,
            "انصراف",
            cancel_rect,
            palette.text,
            fonts.medium,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
        );
        let accept_color = if dialog.destructive {
            palette.holiday
        } else {
            palette.accent
        };
        let accept_text_color = if dialog.destructive {
            rgb(255, 255, 255)
        } else {
            palette.accent_text
        };
        draw_round_fill(hdc, accept_rect, accept_color, scaled(12, scale));
        draw_text(
            hdc,
            &dialog.accept_label,
            accept_rect,
            accept_text_color,
            fonts.medium,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
        );
        draw_round_outline(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: width - 1,
                bottom: height - 1,
            },
            palette.border,
            scaled(18, scale),
            1,
        );

        BitBlt(window_hdc, 0, 0, width, height, hdc, 0, 0, SRCCOPY);
        SelectObject(hdc, old_bitmap);
        DeleteObject(bitmap as HGDIOBJ);
        DeleteDC(hdc);
        drop(app);
        fonts.destroy();
        EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn confirm_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if unsafe { popup_motion::dialog_message(hwnd, msg, wparam) } {
        return 0;
    }
    match msg {
        WM_LBUTTONUP | WM_KEYDOWN if popup_motion::is_closing(hwnd) => 0,
        WM_NCCREATE => {
            let create = lparam as *const CREATESTRUCTW;
            if create.is_null() {
                return 0;
            }
            let pointer = unsafe { (*create).lpCreateParams } as *mut ConfirmDialogState;
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, pointer as isize);
            }
            CONFIRM_HWND.store(hwnd as isize, Ordering::SeqCst);
            1
        }
        WM_PAINT => {
            unsafe {
                paint_confirm(hwnd);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_LBUTTONUP => {
            let (x, y) = point_from_lparam(lparam);
            let scale = state().lock().unwrap().scale();
            let x = unscaled(x, scale);
            let y = unscaled(y, scale);
            if (226..=404).contains(&x) && (292..=332).contains(&y) {
                if let Some(dialog) = unsafe { confirm_state(hwnd) } {
                    dialog.accepted = true;
                }
                unsafe {
                    SendMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            } else if (26..=204).contains(&x) && (292..=332).contains(&y) {
                unsafe {
                    SendMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
            0
        }
        WM_KEYDOWN => {
            match wparam as u32 {
                0x0D => {
                    if let Some(dialog) = unsafe { confirm_state(hwnd) } {
                        dialog.accepted = true;
                    }
                    unsafe {
                        SendMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                }
                0x1B => unsafe {
                    SendMessageW(hwnd, WM_CLOSE, 0, 0);
                },
                _ => {}
            }
            0
        }
        WM_NCDESTROY => {
            CONFIRM_HWND.store(0, Ordering::SeqCst);
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe fn confirm_action(
    owner: HWND,
    title: &str,
    message: &str,
    reminder: Option<&str>,
    accept_label: &str,
    destructive: bool,
) -> bool {
    settings_window::close();
    unsafe {
        let instance = GetModuleHandleW(null());
        let class_name = wide(CONFIRM_CLASS);
        let window_title = wide(title);
        let scale = state().lock().unwrap().scale();
        let width = scaled(BASE_CONFIRM_WIDTH, scale);
        let height = scaled(BASE_CONFIRM_HEIGHT, scale);
        let mut owner_rect: RECT = zeroed();
        GetWindowRect(owner, &mut owner_rect);
        let x = owner_rect.left + (owner_rect.right - owner_rect.left - width) / 2;
        let y = owner_rect.top + (owner_rect.bottom - owner_rect.top - height) / 2;
        let mut dialog = ConfirmDialogState {
            title: title.to_owned(),
            message: message.to_owned(),
            reminder: reminder.map(str::to_owned),
            accept_label: accept_label.to_owned(),
            destructive,
            accepted: false,
        };
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class_name.as_ptr(),
            window_title.as_ptr(),
            WS_POPUP,
            x,
            y,
            width,
            height,
            owner,
            null_mut(),
            instance,
            &mut dialog as *mut ConfirmDialogState as *mut _,
        );
        if hwnd.is_null() {
            return false;
        }

        let region = CreateRoundRectRgn(
            0,
            0,
            width + 1,
            height + 1,
            scaled(18, scale),
            scaled(18, scale),
        );
        SetWindowRgn(hwnd, region, 1);
        popup_motion::lock_owner(owner, hwnd);
        popup_motion::show_dialog(hwnd, false);
        SetFocus(hwnd);

        let mut message: MSG = zeroed();
        while IsWindow(hwnd) != 0 {
            let result = GetMessageW(&mut message, null_mut(), 0, 0);
            if result <= 0 {
                if result == 0 {
                    PostQuitMessage(message.wParam as i32);
                }
                DestroyWindow(hwnd);
                break;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }

        popup_motion::unlock_owner(owner, hwnd);
        dialog.accepted
    }
}

fn quoted_argument(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

unsafe fn launch_elevated_script(hwnd: HWND, script: &Path, arguments: &str) -> bool {
    unsafe {
        let operation = wide("runas");
        let executable = wide("powershell.exe");
        let parameters = wide(&format!(
            "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File {} {}",
            quoted_argument(script),
            arguments,
        ));
        ShellExecuteW(
            hwnd,
            operation.as_ptr(),
            executable.as_ptr(),
            parameters.as_ptr(),
            null(),
            SW_SHOWNORMAL,
        ) as isize
            > 32
    }
}

fn install_script() -> &'static str {
    r#"param([int]$TargetPid, [string]$Source, [string]$Destination)
Wait-Process -Id $TargetPid -ErrorAction SilentlyContinue
$folder = Split-Path -Parent $Destination
$installed = $false
for ($attempt = 0; $attempt -lt 20; $attempt++) {
    try {
        New-Item -ItemType Directory -Path $folder -Force | Out-Null
        Copy-Item -LiteralPath $Source -Destination $Destination -Force -ErrorAction Stop
        $identity = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
        $acl = Get-Acl -LiteralPath $folder
        $rule = New-Object System.Security.AccessControl.FileSystemAccessRule($identity, 'Modify', 'ContainerInherit,ObjectInherit', 'None', 'Allow')
        $acl.SetAccessRule($rule)
        Set-Acl -LiteralPath $folder -AclObject $acl
        $installed = $true
        break
    } catch {
        Start-Sleep -Milliseconds 500
    }
}
if ($installed) {
    $runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    $runValue = Get-ItemProperty -Path $runKey -Name 'GahYar' -ErrorAction SilentlyContinue
    if ($null -ne $runValue) {
        Set-ItemProperty -Path $runKey -Name 'GahYar' -Value ('"' + $Destination + '"')
    }
    Start-Process -FilePath $Destination
} else {
    Start-Process -FilePath $Source
}
Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
"#
}

fn uninstall_script() -> &'static str {
    r#"param([int]$TargetPid, [string]$Destination, [int]$OpenGithub)
Wait-Process -Id $TargetPid -ErrorAction SilentlyContinue
$removed = $false
for ($attempt = 0; $attempt -lt 20; $attempt++) {
    try {
        Remove-Item -LiteralPath $Destination -Force -ErrorAction Stop
        $removed = -not (Test-Path -LiteralPath $Destination)
        if ($removed) { break }
    } catch {
        Start-Sleep -Milliseconds 500
    }
}
$folder = Split-Path -Parent $Destination
if ($removed) {
    Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'GahYar' -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $folder -Force -ErrorAction SilentlyContinue
    if ($OpenGithub -eq 1) {
        Start-Process 'https://github.com/emadgh/GahYar'
    }
} elseif (Test-Path -LiteralPath $Destination) {
    Start-Process -FilePath $Destination
}
Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
"#
}

unsafe fn request_install(hwnd: HWND) -> bool {
    unsafe {
        let Some(destination) = installed_executable_path() else {
            show_message(
                hwnd,
                "نصب گاه‌یار",
                "مسیر Program Files پیدا نشد.",
                MB_OK | MB_ICONERROR,
            );
            return false;
        };
        let Ok(source) = std::env::current_exe() else {
            show_message(
                hwnd,
                "نصب گاه‌یار",
                "مسیر فایل اجرایی فعلی پیدا نشد.",
                MB_OK | MB_ICONERROR,
            );
            return false;
        };
        let installation = if destination.is_file() {
            if same_executable_path(&source, &destination) {
                InstallationState::InstalledCurrent
            } else if running_version_is_newer(&source, &destination) {
                InstallationState::UpdateAvailable
            } else {
                InstallationState::InstalledOtherUpToDate
            }
        } else {
            InstallationState::NotInstalled
        };
        if matches!(
            installation,
            InstallationState::InstalledCurrent | InstallationState::InstalledOtherUpToDate
        ) {
            let message = if installation == InstallationState::InstalledCurrent {
                "گاه‌یار هم‌اکنون در Program Files نصب شده است."
            } else {
                "نسخهٔ نصب‌شده با نسخهٔ فعلی یکسان یا از آن جدیدتر است و نیازی به بروزرسانی ندارد."
            };
            show_message(hwnd, "نصب گاه‌یار", message, MB_OK | MB_ICONINFORMATION);
            return false;
        }
        let updating = installation == InstallationState::UpdateAvailable;
        let title = if updating {
            "بروزرسانی گاه‌یار"
        } else {
            "نصب گاه‌یار"
        };
        let message = if updating {
            "نسخه‌ای که اکنون اجرا کرده‌اید با نسخهٔ داخل Program Files متفاوت است.\n\nآیا فایل نصب‌شده با فایل فعلی جایگزین شود؟\n\nبرنامه بسته می‌شود و پس از بروزرسانی دوباره از مسیر نصب‌شده اجرا خواهد شد."
        } else {
            "آیا گاه‌یار در Program Files نصب شود؟\n\nبرنامه بسته می‌شود و پس از نصب دوباره اجرا خواهد شد.\n\nاگر مایل بودید، خوشحال می‌شویم گاه‌یار را به دوستانتان و در شبکه‌های اجتماعی پیشنهاد دهید."
        };
        if !confirm_action(
            hwnd,
            title,
            message,
            if updating {
                None
            } else {
                Some(
                    "یادآوری: گاه‌یار یک برنامهٔ پورتابل است و برای کارکردن نیازی به نصب در Program Files ندارد. انتقال آن به این پوشه فقط کمک می‌کند فایل برنامه اتفاقی حذف نشود و محل نگهداری مطمئن‌تری داشته باشد.",
                )
            },
            if updating {
                "بروزرسانی برنامه"
            } else {
                "نصب برنامه"
            },
            false,
        ) {
            return false;
        }
        let script =
            std::env::temp_dir().join(format!("GahYar-install-{}.ps1", std::process::id()));
        if fs::write(&script, install_script()).is_err() {
            show_message(
                hwnd,
                "نصب گاه‌یار",
                "ساخت فایل موقت نصب ناموفق بود.",
                MB_OK | MB_ICONERROR,
            );
            return false;
        }
        let arguments = format!(
            "-TargetPid {} -Source {} -Destination {}",
            std::process::id(),
            quoted_argument(&source),
            quoted_argument(&destination),
        );
        if launch_elevated_script(hwnd, &script, &arguments) {
            true
        } else {
            let _ = fs::remove_file(script);
            show_message(
                hwnd,
                title,
                if updating {
                    "بروزرسانی آغاز نشد یا اجازه دسترسی صادر نشد."
                } else {
                    "نصب آغاز نشد یا اجازه دسترسی صادر نشد."
                },
                MB_OK | MB_ICONWARNING,
            );
            false
        }
    }
}

unsafe fn request_uninstall(hwnd: HWND) -> bool {
    unsafe {
        let Some(destination) = installed_executable_path().filter(|path| path.is_file()) else {
            show_message(
                hwnd,
                "حذف گاه‌یار",
                "نسخه‌ای از گاه‌یار در Program Files نصب نشده است.",
                MB_OK | MB_ICONINFORMATION,
            );
            return false;
        };
        if !confirm_action(
            hwnd,
            "حذف گاه‌یار",
            "آیا مطمئن هستید که می‌خواهید گاه‌یار را حذف کنید؟\n\nاز اینکه این مدت از گاه‌یار استفاده کردید خوشحالیم. اگر مایل بودید، همیشه می‌توانید برنامه را دوباره از GitHub دانلود کنید.\n\nخوشحال می‌شویم بازخوردتان را بشنویم.",
            None,
            "حذف برنامه",
            true,
        ) {
            return false;
        }
        let open_github = confirm_action(
            hwnd,
            "بازخورد و دانلود مجدد",
            "آیا پس از حذف، صفحه GitHub برای دانلود دوباره یا ارسال بازخورد باز شود؟",
            None,
            "باز کردن GitHub",
            false,
        );
        let script =
            std::env::temp_dir().join(format!("GahYar-uninstall-{}.ps1", std::process::id()));
        if fs::write(&script, uninstall_script()).is_err() {
            show_message(
                hwnd,
                "حذف گاه‌یار",
                "ساخت فایل موقت حذف ناموفق بود.",
                MB_OK | MB_ICONERROR,
            );
            return false;
        }
        let arguments = format!(
            "-TargetPid {} -Destination {} -OpenGithub {}",
            std::process::id(),
            quoted_argument(&destination),
            if open_github { 1 } else { 0 },
        );
        if launch_elevated_script(hwnd, &script, &arguments) {
            true
        } else {
            let _ = fs::remove_file(script);
            show_message(
                hwnd,
                "حذف گاه‌یار",
                "حذف آغاز نشد یا اجازه دسترسی صادر نشد.",
                MB_OK | MB_ICONWARNING,
            );
            false
        }
    }
}

unsafe fn add_tray_icon(hwnd: HWND) {
    unsafe {
        let (icon, custom) = selected_tray_icon(&state().lock().unwrap());
        let mut data: NOTIFYICONDATAW = zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = TRAY_ID;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = icon;
        let tip = wide(&tray_tooltip(&state().lock().unwrap()));
        let count = tip.len().min(data.szTip.len());
        data.szTip[..count].copy_from_slice(&tip[..count]);
        Shell_NotifyIconW(NIM_ADD, &data);
        let previous = CUSTOM_TRAY_ICON
            .swap(if custom { icon as isize } else { 0 }, Ordering::SeqCst)
            as HICON;
        if !previous.is_null() {
            DestroyIcon(previous);
        }
    }
}

fn tray_tooltip(app: &AppState) -> String {
    if !app.settings.show_tray_date {
        return APP_NAME.to_string();
    }
    const WEEKDAYS: [&str; 7] = [
        "شنبه",
        "یکشنبه",
        "دوشنبه",
        "سه‌شنبه",
        "چهارشنبه",
        "پنجشنبه",
        "جمعه",
    ];
    let jalali = from_gregorian(CalendarKind::Jalali, app.today_gregorian);
    let gregorian = app.today_gregorian;
    let weekday = (first_weekday_saturday(CalendarKind::Jalali, jalali.year, jalali.month)
        + jalali.day as i32
        - 1)
    .rem_euclid(7) as usize;
    format!(
        "گاه‌یار — {}، {} {} {} | {:04}/{:02}/{:02}",
        WEEKDAYS[weekday],
        persian_digits(jalali.day),
        month_name(CalendarKind::Jalali, jalali.month),
        persian_digits(jalali.year),
        gregorian.year,
        gregorian.month,
        gregorian.day,
    )
}

unsafe fn refresh_tray_tooltip(hwnd: HWND) {
    unsafe {
        let mut data: NOTIFYICONDATAW = zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = TRAY_ID;
        data.uFlags = NIF_TIP;
        let tip = wide(&tray_tooltip(&state().lock().unwrap()));
        let count = tip.len().min(data.szTip.len());
        data.szTip[..count].copy_from_slice(&tip[..count]);
        Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

// Keep a minute watchdog for clock/timezone changes, but align the final tick
// with local midnight instead of waiting up to another minute after rollover.
fn date_refresh_interval(local: &SYSTEMTIME) -> u32 {
    let elapsed = ((local.wHour as u32 * 60 + local.wMinute as u32) * 60 + local.wSecond as u32)
        * 1000
        + local.wMilliseconds as u32;
    (86_400_000 - elapsed + 50).min(60_000)
}
unsafe fn schedule_date_refresh(hwnd: HWND) {
    let mut local: SYSTEMTIME = unsafe { zeroed() };
    unsafe {
        GetLocalTime(&mut local);
        SetTimer(
            hwnd,
            DATE_REFRESH_TIMER_ID,
            date_refresh_interval(&local),
            None,
        );
    }
}
unsafe fn refresh_current_date(hwnd: HWND, force: bool) {
    let changed = state().lock().unwrap().refresh_today();
    if changed {
        notifications::today_changed(hwnd);
    }
    if changed || force || TRAY_ICON_REFRESH_PENDING.load(Ordering::SeqCst) {
        unsafe {
            refresh_tray_tooltip(hwnd);
            refresh_tray_icon(hwnd);
            InvalidateRect(hwnd, null(), 0);
        }
        settings_window::repaint_all();
    }
    unsafe {
        schedule_date_refresh(hwnd);
    }
}

unsafe fn refresh_tray_icon(hwnd: HWND) {
    unsafe {
        let (icon, custom) = selected_tray_icon(&state().lock().unwrap());
        let mut data: NOTIFYICONDATAW = zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = TRAY_ID;
        data.uFlags = NIF_ICON;
        data.hIcon = icon;
        if Shell_NotifyIconW(NIM_MODIFY, &data) == 0 {
            TRAY_ICON_REFRESH_PENDING.store(true, Ordering::SeqCst);
            if custom {
                DestroyIcon(icon);
            }
            return;
        }
        TRAY_ICON_REFRESH_PENDING.store(false, Ordering::SeqCst);
        let previous = CUSTOM_TRAY_ICON
            .swap(if custom { icon as isize } else { 0 }, Ordering::SeqCst)
            as HICON;
        if !previous.is_null() {
            DestroyIcon(previous);
        }
    }
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    unsafe {
        let mut data: NOTIFYICONDATAW = zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = TRAY_ID;
        Shell_NotifyIconW(NIM_DELETE, &data);
        let custom = CUSTOM_TRAY_ICON.swap(0, Ordering::SeqCst) as HICON;
        if !custom.is_null() {
            DestroyIcon(custom);
        }
    }
}

unsafe fn resize_main_window(hwnd: HWND, preserve_bottom: bool) {
    unsafe {
        let app = state().lock().unwrap();
        let width = scaled(BASE_WIDTH, app.scale());
        let height = scaled(app.base_height(), app.scale());
        let radius = scaled(18, app.scale());
        drop(app);

        let mut rect: RECT = zeroed();
        if let Some(target) = popup_motion::target(hwnd) {
            rect = target;
            if !popup_motion::is_closing(hwnd) {
                popup_motion::cancel(hwnd);
                SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
            } else {
                return;
            }
        } else {
            GetWindowRect(hwnd, &mut rect);
        }
        let x = rect.left;
        let y = if preserve_bottom {
            rect.bottom - height
        } else {
            rect.top
        };
        SetWindowPos(
            hwnd,
            null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
        SetWindowRgn(hwnd, region, 1);
        settings_window::reposition();
    }
}

unsafe fn show_popup(hwnd: HWND) {
    unsafe {
        if let Some(dialog) = popup_motion::active_modal(hwnd) {
            popup_motion::activate(dialog);
            return;
        }
        if windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(hwnd) == 0 {
            popup_motion::activate(GetLastActivePopup(hwnd));
            return;
        }
        if IsWindowVisible(hwnd) != 0 && !popup_motion::is_closing(hwnd) {
            popup_motion::activate(hwnd);
            return;
        }
        refresh_current_date(hwnd, false);
        let app = state().lock().unwrap();
        let width = scaled(BASE_WIDTH, app.scale());
        let height = scaled(app.base_height(), app.scale());
        let radius = scaled(18, app.scale());
        drop(app);

        let mut cursor: POINT = zeroed();
        GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let work = info.rcWork;
        let mut x = cursor.x - width / 2;
        x = x.max(work.left + 8).min(work.right - width - 8);
        let y = work.bottom - height - 8;
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
        SetWindowRgn(hwnd, region, 1);
        popup_motion::open(
            hwnd,
            RECT {
                left: x,
                top: y,
                right: x + width,
                bottom: y + height,
            },
        );
        popup_motion::activate(hwnd);
        InvalidateRect(hwnd, null(), 0);
        settings_window::reposition();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrayAction {
    None,
    Show,
    Hide,
}

fn tray_left_button(press: &AtomicU8, message: u32, visible: bool) -> TrayAction {
    match message {
        WM_LBUTTONDOWN => {
            press.store(if visible { 2 } else { 1 }, Ordering::Relaxed);
            TrayAction::None
        }
        WM_LBUTTONDBLCLK => {
            press.store(3, Ordering::Relaxed);
            TrayAction::None
        }
        WM_LBUTTONUP => match press.swap(0, Ordering::Relaxed) {
            3 => TrayAction::None,
            2 => TrayAction::Hide,
            1 => TrayAction::Show,
            _ if visible => TrayAction::Hide,
            _ => TrayAction::Show,
        },
        _ => TrayAction::None,
    }
}

unsafe fn hide_popup(hwnd: HWND) {
    unsafe {
        settings_window::close();
        if !popup_motion::close(hwnd) {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

fn pointer_on_tray(hwnd: HWND) -> bool {
    unsafe {
        let id = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: hwnd,
            uID: TRAY_ID,
            ..zeroed()
        };
        let mut rect: RECT = zeroed();
        let mut point: POINT = zeroed();
        Shell_NotifyIconGetRect(&id, &mut rect) == 0
            && GetCursorPos(&mut point) != 0
            && point_in(rect, point.x, point.y)
    }
}

fn request_manual_update(hwnd: HWND) {
    MANUAL_UPDATE_REQUEST.store(true, Ordering::SeqCst);
    match update::status() {
        update::UpdateStatus::Available(_) | update::UpdateStatus::Failed(_) => {
            if update::start_download(hwnd, WM_UPDATE_STATUS, WM_APPLY_UPDATE) {
                MANUAL_UPDATE_REQUEST.store(false, Ordering::SeqCst);
            }
        }
        update::UpdateStatus::Checking | update::UpdateStatus::Downloading => {}
        _ => {
            update::start_check(hwnd, WM_UPDATE_STATUS);
        }
    }
}

unsafe fn show_tray_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let open = wide("باز کردن گاه‌یار");
        let settings_text = wide("تنظیمات");
        let about = wide("درباره گاه‌یار");
        let update_text = wide("بررسی بروزرسانی");
        let exit = wide("خروج");
        AppendMenuW(menu, MF_STRING, CMD_OPEN, open.as_ptr());
        AppendMenuW(menu, MF_STRING, CMD_SETTINGS, settings_text.as_ptr());
        if !state().lock().unwrap().personal.items().is_empty() {
            AppendMenuW(menu, MF_STRING, CMD_PERSONAL, wide("رویدادهای من").as_ptr());
        }
        AppendMenuW(menu, MF_STRING, CMD_ABOUT, about.as_ptr());
        AppendMenuW(menu, MF_STRING, CMD_UPDATE, update_text.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, CMD_EXIT, exit.as_ptr());
        let mut point: POINT = zeroed();
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        match command as usize {
            CMD_OPEN => show_popup(hwnd),
            CMD_SETTINGS => {
                show_popup(hwnd);
                settings_window::show(hwnd);
            }
            CMD_PERSONAL => event_window::show_manager(hwnd),
            CMD_ABOUT => show_about(hwnd),
            CMD_UPDATE => request_manual_update(hwnd),
            CMD_EXIT => {
                EXITING.store(true, Ordering::SeqCst);
                DestroyWindow(hwnd);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn main_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    static DISMISS_CLICK: AtomicBool = AtomicBool::new(false);
    let modal = popup_motion::active_modal(hwnd);
    match msg {
        WM_MOUSEACTIVATE if modal.is_some() => return MA_NOACTIVATE as isize,
        WM_LBUTTONDOWN => {
            let dismiss = modal.is_some() || settings_window::is_open();
            DISMISS_CLICK.store(dismiss, Ordering::Relaxed);
            if let Some(dialog) = modal {
                unsafe { SendMessageW(dialog, popup_motion::WM_DISMISS_FROM_CALENDAR, 0, 0) };
                return 0;
            }
            if dismiss {
                settings_window::close();
                return 0;
            }
        }
        WM_LBUTTONUP | WM_LBUTTONDBLCLK
            if modal.is_some() || DISMISS_CLICK.load(Ordering::Relaxed) =>
        {
            return 0;
        }
        WM_KEYDOWN | WM_MOUSEWHEEL | WM_MOUSEMOVE | WM_CLOSE if modal.is_some() => return 0,
        _ => {}
    }
    match msg {
        WM_CREATE => {
            unsafe {
                add_tray_icon(hwnd);
                schedule_date_refresh(hwnd);
                SetTimer(hwnd, UPDATE_CHECK_TIMER_ID, UPDATE_CHECK_INTERVAL_MS, None);
                resize_main_window(hwnd, false);
            }
            notifications::start(hwnd);
            update::start_check(hwnd, WM_UPDATE_STATUS);
            0
        }
        WM_PAINT => {
            unsafe {
                paint_main(hwnd, ViewMode::Calendar, 0);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_UPDATE_STATUS => {
            let status = update::status();
            let manual = MANUAL_UPDATE_REQUEST.load(Ordering::SeqCst);
            if matches!(status, update::UpdateStatus::Available(_))
                && (state().lock().unwrap().settings.auto_update || manual)
                && update::start_download(hwnd, WM_UPDATE_STATUS, WM_APPLY_UPDATE)
            {
                MANUAL_UPDATE_REQUEST.store(false, Ordering::SeqCst);
            } else if matches!(
                status,
                update::UpdateStatus::UpToDate
                    | update::UpdateStatus::Idle
                    | update::UpdateStatus::Failed(_)
            ) {
                MANUAL_UPDATE_REQUEST.store(false, Ordering::SeqCst);
            }
            unsafe {
                resize_main_window(hwnd, true);
                InvalidateRect(hwnd, null(), 0);
                let about = ABOUT_HWND.load(Ordering::SeqCst) as HWND;
                if !about.is_null() && IsWindow(about) != 0 {
                    InvalidateRect(about, null(), 0);
                }
            }
            0
        }
        WM_APPLY_UPDATE => {
            EXITING.store(true, Ordering::SeqCst);
            unsafe {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = point_from_lparam(lparam);
            unsafe {
                handle_main_click(hwnd, x, y);
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = point_from_lparam(lparam);
            unsafe {
                copy_date_at_point(hwnd, x, y);
            }
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = point_from_lparam(lparam);
            unsafe {
                update_day_hover(hwnd, x, y);
                let mut tracking = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tracking);
            }
            0
        }
        WM_MOUSE_LEAVE => {
            let changed = {
                let mut app = state().lock().unwrap();
                let changed = app.hovered_cell.take().is_some();
                changed
            };
            if changed {
                unsafe {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_TIMER if wparam == popup_motion::TIMER => {
            if matches!(
                unsafe { popup_motion::tick(hwnd) },
                popup_motion::Step::Opened
            ) {
                settings_window::reposition();
            }
            0
        }
        WM_TIMER if wparam == notifications::REMINDER_TIMER_ID => {
            notifications::check_reminders(hwnd);
            0
        }
        WM_TIMER if wparam == notifications::TIMER_ID => {
            notifications::tick(hwnd);
            0
        }
        WM_TIMER if wparam == DATE_REFRESH_TIMER_ID => {
            unsafe {
                refresh_current_date(hwnd, false);
            }
            0
        }
        WM_TIMECHANGE | WM_SETTINGCHANGE => {
            unsafe {
                refresh_current_date(hwnd, true);
                notifications::check_reminders(hwnd);
            }
            0
        }
        WM_POWERBROADCAST
            if matches!(
                wparam as u32,
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL
            ) =>
        {
            unsafe {
                refresh_current_date(hwnd, true);
                notifications::check_reminders(hwnd);
            }
            1
        }
        WM_TIMER if wparam == UPDATE_CHECK_TIMER_ID => {
            update::start_check(hwnd, WM_UPDATE_STATUS);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xffff) as i16 as i32;
            let mut app = state().lock().unwrap();
            if app.settings.show_events {
                let count = event_items_for_view(&app).len();
                let max_scroll = count.saturating_sub(3);
                if delta < 0 {
                    app.event_scroll = (app.event_scroll + 1).min(max_scroll);
                } else {
                    app.event_scroll = app.event_scroll.saturating_sub(1);
                }
            }
            drop(app);
            unsafe {
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_KEYDOWN => {
            match wparam as u32 {
                0x1B => unsafe {
                    hide_popup(hwnd);
                },
                0x74 => {
                    state().lock().unwrap().events = EventStore::load();
                    unsafe {
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
                0x25 | 0x27 => {
                    let left = wparam as u32 == 0x25;
                    let mut app = state().lock().unwrap();
                    {
                        if app.settings.compact_day {
                            move_calendar_day(&mut app, if left { -1 } else { 1 });
                        } else {
                            let delta = match (left, app.settings.calendar_rtl) {
                                (true, true) | (false, false) => 1,
                                _ => -1,
                            };
                            let kind = app.settings.main_calendar;
                            let (mut year, mut month) = (app.year, app.month);
                            add_month(kind, &mut year, &mut month, delta);
                            app.year = year;
                            app.month = month;
                            app.selected_day = None;
                            app.event_day_chosen = false;
                            app.event_scroll = 0;
                        }
                    }
                    drop(app);
                    unsafe {
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
                _ => {}
            }
            0
        }
        WM_ACTIVATE => {
            if (wparam as u32 & 0xffff) == WA_INACTIVE && !pointer_on_tray(hwnd) {
                unsafe {
                    PostMessageW(hwnd, WM_DISMISS_POPUPS, 0, 0);
                }
            } else if wparam as u16 != WA_INACTIVE as u16 {
                event_toast::raise_visible();
            }
            0
        }
        WM_DISMISS_POPUPS => {
            settings_window::dismiss_if_outside(hwnd);
            0
        }
        WM_CLOSE => {
            unsafe {
                hide_popup(hwnd);
            }
            0
        }
        WM_SHOW_EXISTING => {
            unsafe {
                resize_main_window(hwnd, true);
                show_popup(hwnd);
            }
            0
        }
        WM_TRAY if lparam as u32 == NIN_BALLOONUSERCLICK => {
            notifications::open_details(hwnd);
            0
        }
        WM_TRAY if matches!(lparam as u32, NIN_BALLOONHIDE | NIN_BALLOONTIMEOUT) => {
            notifications::dismissed(hwnd);
            0
        }
        WM_TRAY if color_picker::is_open() => 0,
        WM_TRAY
            if modal.is_some()
                || unsafe {
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(hwnd) == 0
                } =>
        {
            if matches!(lparam as u32, WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU) {
                unsafe {
                    popup_motion::activate(modal.unwrap_or_else(|| GetLastActivePopup(hwnd)))
                };
            }
            0
        }
        WM_TRAY => {
            match lparam as u32 {
                WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK => unsafe {
                    static PRESS: AtomicU8 = AtomicU8::new(0);
                    match tray_left_button(&PRESS, lparam as u32, IsWindowVisible(hwnd) != 0) {
                        TrayAction::Show => show_popup(hwnd),
                        TrayAction::Hide => hide_popup(hwnd),
                        TrayAction::None => {}
                    }
                },
                WM_RBUTTONUP | WM_CONTEXTMENU => unsafe {
                    show_tray_menu(hwnd);
                },
                _ => {}
            }
            0
        }
        _ if msg == taskbar_created_message() => {
            unsafe {
                add_tray_icon(hwnd);
                refresh_current_date(hwnd, true);
                notifications::check_reminders(hwnd);
            }
            0
        }
        WM_DESTROY => {
            unsafe {
                popup_motion::cancel(hwnd);
                KillTimer(hwnd, notifications::TIMER_ID);
                KillTimer(hwnd, notifications::REMINDER_TIMER_ID);
                KillTimer(hwnd, DATE_REFRESH_TIMER_ID);
                KillTimer(hwnd, UPDATE_CHECK_TIMER_ID);
                remove_tray_icon(hwnd);
                PostQuitMessage(0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe fn show_about(owner: HWND) {
    unsafe {
        let existing = ABOUT_HWND.load(Ordering::SeqCst) as HWND;
        if !existing.is_null() && IsWindow(existing) != 0 {
            popup_motion::activate(existing);
            return;
        }
        settings_window::close();
        let instance = GetModuleHandleW(null());
        let class_name = wide(ABOUT_CLASS);
        let title = wide("درباره گاه‌یار");
        let scale = state().lock().unwrap().scale();
        let width = scaled(BASE_ABOUT_WIDTH, scale);
        let height = scaled(BASE_ABOUT_HEIGHT, scale);
        let mut owner_rect: RECT = zeroed();
        if IsWindowVisible(owner) != 0 {
            owner_rect = popup_motion::target(owner).unwrap_or_else(|| {
                GetWindowRect(owner, &mut owner_rect);
                owner_rect
            });
        } else {
            let mut cursor = zeroed();
            GetCursorPos(&mut cursor);
            let mut info: MONITORINFO = zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(
                MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST),
                &mut info,
            );
            owner_rect = info.rcWork;
        }
        let x = owner_rect.left + (owner_rect.right - owner_rect.left - width) / 2;
        let y = owner_rect.top + (owner_rect.bottom - owner_rect.top - height) / 2;
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            x,
            y,
            width,
            height,
            owner,
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        ABOUT_HWND.store(hwnd as isize, Ordering::SeqCst);
        let region = CreateRoundRectRgn(
            0,
            0,
            width + 1,
            height + 1,
            scaled(18, scale),
            scaled(18, scale),
        );
        SetWindowRgn(hwnd, region, 1);
        popup_motion::lock_owner(owner, hwnd);
        popup_motion::show_dialog(hwnd, false);
        SetFocus(hwnd);
    }
}

unsafe fn paint_about(hwnd: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        if hdc.is_null() {
            return;
        }
        let app = state().lock().unwrap();
        let scale = app.scale();
        let palette = Palette::from_colors(theme::ThemeColors::from_settings(&app.settings));
        let fonts = Fonts::create(scale);
        let width = scaled(BASE_ABOUT_WIDTH, scale);
        let height = scaled(BASE_ABOUT_HEIGHT, scale);
        fill_rect_color(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            palette.surface,
        );
        draw_round_fill(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            palette.surface,
            scaled(18, scale),
        );
        draw_text(
            hdc,
            "گاه‌یار،",
            scaled_rect(
                RECT {
                    left: 50,
                    top: 14,
                    right: 330,
                    bottom: 52,
                },
                scale,
            ),
            palette.accent_label,
            fonts.title,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
        );
        draw_text(
            hdc,
            "عماد قاسمی - emadghasemi.ir",
            scaled_rect(
                RECT {
                    left: 34,
                    top: 58,
                    right: 346,
                    bottom: 94,
                },
                scale,
            ),
            palette.accent_label,
            fonts.regular,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
        );
        draw_text(
            hdc,
            "github.com/emadgh/GahYar",
            scaled_rect(
                RECT {
                    left: 34,
                    top: 96,
                    right: 346,
                    bottom: 132,
                },
                scale,
            ),
            palette.event,
            fonts.small,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        let changelog_button = scaled_rect(ABOUT_CHANGELOG_BUTTON, scale);
        draw_round_fill(
            hdc,
            changelog_button,
            palette.surface_alt,
            scaled(12, scale),
        );
        draw_text(
            hdc,
            &format!(
                "نسخه {}  ·  تغییرات نسخه",
                persian_digits(env!("CARGO_PKG_VERSION"))
            ),
            changelog_button,
            palette.accent_label,
            fonts.small,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
        );
        let update_text = match update::status() {
            update::UpdateStatus::Checking => "در حال بررسی…",
            update::UpdateStatus::Downloading => "در حال بروزرسانی…",
            update::UpdateStatus::UpToDate => "برنامه بروز است",
            update::UpdateStatus::Available(_) => "دریافت نسخه جدید",
            update::UpdateStatus::Failed(_) => "تلاش دوباره برای بروزرسانی",
            _ => "بررسی بروزرسانی",
        };
        draw_round_fill(
            hdc,
            scaled_rect(
                RECT {
                    left: 70,
                    top: 184,
                    right: 310,
                    bottom: 224,
                },
                scale,
            ),
            palette.surface_alt,
            scaled(12, scale),
        );
        draw_text(
            hdc,
            update_text,
            scaled_rect(
                RECT {
                    left: 70,
                    top: 184,
                    right: 310,
                    bottom: 224,
                },
                scale,
            ),
            palette.accent_label,
            fonts.small,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
        );
        draw_round_fill(
            hdc,
            scaled_rect(
                RECT {
                    left: 110,
                    top: 242,
                    right: 270,
                    bottom: 280,
                },
                scale,
            ),
            palette.accent,
            scaled(12, scale),
        );
        draw_text(
            hdc,
            "بستن",
            scaled_rect(
                RECT {
                    left: 110,
                    top: 242,
                    right: 270,
                    bottom: 280,
                },
                scale,
            ),
            palette.accent_text,
            fonts.medium,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING,
        );
        draw_round_outline(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: width - 1,
                bottom: height - 1,
            },
            palette.border,
            scaled(18, scale),
            1,
        );
        drop(app);
        fonts.destroy();
        EndPaint(hwnd, &ps);
    }
}

unsafe fn show_about_changelog(owner: HWND) {
    let title = format!(
        "تغییرات گاه‌یار {}",
        persian_digits(env!("CARGO_PKG_VERSION"))
    );
    unsafe {
        message_window::show_changelog(owner, &title, &notifications::current_release_notes())
    };
}

unsafe extern "system" fn about_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if unsafe { popup_motion::dialog_message(hwnd, msg, wparam) } {
        return 0;
    }
    match msg {
        WM_NCHITTEST if !popup_motion::is_closing(hwnd) => unsafe {
            let (x, y) = point_from_lparam(lparam);
            let mut point = POINT { x, y };
            ScreenToClient(hwnd, &mut point);
            let scale = state().lock().unwrap().scale();
            if (0..scaled(52, scale)).contains(&point.y) {
                HTCAPTION as isize
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        },
        WM_PAINT => {
            unsafe {
                paint_about(hwnd);
            }
            0
        }
        WM_LBUTTONUP if !popup_motion::is_closing(hwnd) => {
            let (x, y) = point_from_lparam(lparam);
            let scale = state().lock().unwrap().scale();
            let x = unscaled(x, scale);
            let y = unscaled(y, scale);
            if (30..=350).contains(&x) && (54..=96).contains(&y) {
                unsafe {
                    open_website(hwnd);
                }
            } else if (30..=350).contains(&x) && (96..=136).contains(&y) {
                unsafe {
                    open_github(hwnd);
                }
            } else if point_in(ABOUT_CHANGELOG_BUTTON, x, y) {
                unsafe { show_about_changelog(hwnd) };
            } else if (60..=320).contains(&x) && (178..=232).contains(&y) {
                let owner = unsafe { GetWindow(hwnd, GW_OWNER) };
                if !owner.is_null() {
                    request_manual_update(owner);
                }
                unsafe {
                    InvalidateRect(hwnd, null(), 0);
                }
            } else if (100..=280).contains(&x) && (236..=288).contains(&y) {
                unsafe {
                    SendMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
            0
        }
        WM_KEYDOWN if wparam as u32 == 0x1B => {
            unsafe {
                SendMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            0
        }
        WM_KEYDOWN if matches!(wparam, 13 | 32) && !popup_motion::is_closing(hwnd) => {
            unsafe { show_about_changelog(hwnd) };
            0
        }
        WM_DESTROY => {
            ABOUT_HWND.store(0, Ordering::SeqCst);
            unsafe {
                let owner = GetWindow(hwnd, GW_OWNER);
                popup_motion::unlock_owner(owner, hwnd);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn register_window_classes(instance: HINSTANCE) -> bool {
    unsafe {
        let main_class_name = wide(MAIN_CLASS);
        let about_class_name = wide(ABOUT_CLASS);
        let confirm_class_name = wide(CONFIRM_CLASS);
        let main_class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DROPSHADOW | CS_DBLCLKS,
            lpfnWndProc: Some(main_window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: load_app_icon(instance),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: main_class_name.as_ptr(),
        };
        let about_class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DROPSHADOW,
            lpfnWndProc: Some(about_window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: load_app_icon(instance),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: about_class_name.as_ptr(),
        };
        let confirm_class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DROPSHADOW,
            lpfnWndProc: Some(confirm_window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: load_app_icon(instance),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: confirm_class_name.as_ptr(),
        };
        RegisterClassW(&main_class) != 0
            && RegisterClassW(&about_class) != 0
            && RegisterClassW(&confirm_class) != 0
    }
}

unsafe fn activate_existing_instance() {
    let class_name = wide(MAIN_CLASS);
    for _ in 0..20 {
        let hwnd = unsafe { FindWindowW(class_name.as_ptr(), null()) };
        if !hwnd.is_null() {
            unsafe {
                PostMessageW(hwnd, WM_SHOW_EXISTING, 0, 0);
            }
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

fn main() {
    unsafe {
        let mutex_name = wide(INSTANCE_MUTEX_NAME);
        let instance_mutex = CreateMutexW(null(), 0, mutex_name.as_ptr());
        if instance_mutex.is_null() {
            return;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            activate_existing_instance();
            CloseHandle(instance_mutex);
            return;
        }

        let instance = GetModuleHandleW(null());
        install_embedded_font(instance);
        if !register_window_classes(instance) {
            uninstall_embedded_font();
            CloseHandle(instance_mutex);
            return;
        }
        let class_name = wide(MAIN_CLASS);
        let window_title = wide(APP_NAME);
        let app = state().lock().unwrap();
        let width = scaled(BASE_WIDTH, app.scale());
        let height = scaled(app.base_height(), app.scale());
        drop(app);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class_name.as_ptr(),
            window_title.as_ptr(),
            WS_POPUP,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }

        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        uninstall_embedded_font();
        CloseHandle(instance_mutex);
    }
}

#[cfg(test)]
mod layout_tests {
    #[test]
    fn recurring_events_are_visible_and_take_priority_over_official_occasions() {
        use super::*;
        let mut app = AppState {
            settings: Settings::default(),
            events: EventStore::load(),
            personal: local_events::Store::fixture(vec![local_events::PersonalEvent {
                id: 1,
                title: "دیدار هفتگی".into(),
                description: String::new(),
                calendar: CalendarKind::Jalali,
                start: Date::new(1405, 1, 1),
                repeat: local_events::Repeat::Weekly,
                reminder: None,
                remind_from: None,
            }]),
            today_gregorian: to_gregorian(CalendarKind::Jalali, Date::new(1405, 1, 1)),
            year: 1405,
            month: 1,
            selected_day: None,
            event_day_chosen: false,
            event_scroll: 0,
            hovered_cell: None,
        };
        app.settings.main_calendar = CalendarKind::Jalali;
        assert!(app.personal_events(Date::new(1405, 1, 1)).next().is_some());
        assert!(app.personal_events(Date::new(1405, 1, 8)).next().is_some());
        assert!(app.personal_events(Date::new(1405, 1, 9)).next().is_none());
        let entries = event_items_for_view(&app);
        let personal_dates: Vec<_> = entries
            .iter()
            .take_while(|item| matches!(item.source, EventSource::Personal(_)))
            .map(|item| item.day)
            .collect();
        assert_eq!(personal_dates, [1, 8, 15, 22, 29]);
        assert!(
            entries
                .iter()
                .skip(5)
                .any(|item| matches!(item.source, EventSource::Official(_)))
        );
        app.selected_day = Some(1);
        let (events, selected) =
            day_events_at(&app, 150, events_top(&app) + EVENT_ROW_TOP + EVENT_ROW_STEP).unwrap();
        assert_eq!(selected, 1);
        assert!(matches!(&events[0], event_window::DayEvent::Personal(_)));
        assert!(
            matches!(&events[selected], event_window::DayEvent::Official(event) if event.jalali_day == 1)
        );
        app.selected_day = None;
        app.settings.show_official_events = false;
        assert_eq!(event_items_for_view(&app).len(), 5);
        assert!(!app.is_official_holiday(Date::new(1405, 1, 1)));
        app.event_scroll = 1;
        let (entries, selected) =
            day_events_at(&app, 150, events_top(&app) + EVENT_ROW_TOP).unwrap();
        let [event_window::DayEvent::Personal(entry)] = entries.as_slice() else {
            panic!("expected only personal events from the clicked date");
        };
        assert_eq!(selected, 0);
        let occurrence = entry.date;
        assert_eq!(
            occurrence,
            to_gregorian(CalendarKind::Jalali, Date::new(1405, 1, 8))
        );
        let event = &entry.event;
        let noon = local_events::ReminderTime {
            hour: 12,
            minute: 0,
        };
        assert!(!event.expired(occurrence, occurrence, noon));
        assert!(event.expired(
            occurrence,
            add_day(CalendarKind::Gregorian, occurrence, 1),
            noon
        ));
        assert!(!event.expired(
            occurrence,
            add_day(CalendarKind::Gregorian, occurrence, -1),
            noon
        ));
        let mut timed = event.clone();
        timed.reminder = local_events::ReminderTime::new(11, 5);
        assert!(timed.expired(occurrence, occurrence, noon));
    }

    #[test]
    fn tray_click_keeps_the_initial_intent_when_focus_changes() {
        use super::*;
        let press = AtomicU8::new(0);
        assert_eq!(
            tray_left_button(&press, WM_LBUTTONDOWN, true),
            TrayAction::None
        );
        assert_eq!(
            tray_left_button(&press, WM_LBUTTONUP, false),
            TrayAction::Hide
        );
        assert_eq!(
            tray_left_button(&press, WM_LBUTTONDBLCLK, false),
            TrayAction::None
        );
        assert_eq!(
            tray_left_button(&press, WM_LBUTTONUP, false),
            TrayAction::None
        );
        assert_eq!(
            tray_left_button(&press, WM_LBUTTONDOWN, false),
            TrayAction::None
        );
        assert_eq!(
            tray_left_button(&press, WM_LBUTTONUP, false),
            TrayAction::Show
        );
    }

    #[test]
    fn date_timer_aligns_with_midnight_and_keeps_clock_watchdog() {
        use super::*;
        let mut local: SYSTEMTIME = unsafe { zeroed() };
        assert_eq!(date_refresh_interval(&local), 60_000);
        local.wHour = 23;
        local.wMinute = 59;
        local.wSecond = 30;
        assert_eq!(date_refresh_interval(&local), 30_050);
        local.wSecond = 59;
        local.wMilliseconds = 999;
        assert_eq!(date_refresh_interval(&local), 51);
    }

    #[test]
    fn day_rollover_tracks_today_without_changing_browsed_dates() {
        use super::*;
        for (old, next) in [
            (Date::new(2026, 10, 5), Date::new(2026, 10, 6)),
            (Date::new(2026, 12, 31), Date::new(2027, 1, 1)),
            (Date::new(2026, 3, 20), Date::new(2026, 3, 21)),
        ] {
            for main in [
                CalendarKind::Jalali,
                CalendarKind::Gregorian,
                CalendarKind::Hijri,
            ] {
                let primary = from_gregorian(main, old);
                let mut app = AppState {
                    settings: Settings {
                        main_calendar: main,
                        tray_day_icon: true,
                        ..Settings::default()
                    },
                    events: EventStore::load(),
                    personal: local_events::Store::default(),
                    today_gregorian: old,
                    year: primary.year,
                    month: primary.month,
                    selected_day: Some(primary.day),
                    event_day_chosen: false,
                    event_scroll: 2,
                    hovered_cell: Some(1),
                };
                assert!(app.refresh_date(next));
                assert_eq!(app.today_gregorian, next);
                assert_eq!(heading_date(&app), from_gregorian(main, next));
                assert_eq!(app.event_scroll, 0);
                assert!(!app.refresh_date(next));
                app.year = 1400;
                app.month = 1;
                app.selected_day = Some(2);
                assert!(app.refresh_date(old)); // Also supports moving the system clock backwards.
                assert_eq!((app.year, app.month, app.selected_day), (1400, 1, Some(2)));
            }
        }
    }

    #[test]
    fn header_dates_follow_selected_day_in_every_main_calendar() {
        use super::*;
        let gregorian = Date::new(2026, 10, 5);
        let mut app = AppState {
            settings: Settings::default(),
            events: EventStore::load(),
            personal: local_events::Store::default(),
            today_gregorian: gregorian,
            year: 1405,
            month: 7,
            selected_day: Some(13),
            event_day_chosen: false,
            event_scroll: 0,
            hovered_cell: None,
        };
        for main in [
            CalendarKind::Jalali,
            CalendarKind::Gregorian,
            CalendarKind::Hijri,
        ] {
            app.settings.main_calendar = main;
            let primary = from_gregorian(main, gregorian);
            app.year = primary.year;
            app.month = primary.month;
            app.selected_day = Some(primary.day);
            assert_eq!(heading_date(&app), primary);
            let lines = secondary_ranges(&app);
            assert_eq!(lines.len(), 2);
            if main != CalendarKind::Gregorian {
                assert_eq!(lines[0], "5 October 2026");
            }
            app.selected_day = None;
            assert_eq!(heading_date(&app), primary);
            add_month(main, &mut app.year, &mut app.month, 1);
            assert_eq!(heading_date(&app).day, 1);
        }
        app.settings.show_subtitles = false;
        assert!(secondary_ranges(&app).is_empty());
    }
    #[test]
    fn calendar_grid_hits_match_event_dots_and_are_disabled_in_compact_view() {
        use super::*;
        for rtl in [false, true] {
            for row in 0..6 {
                for column in 0..7 {
                    let x = GRID_LEFT + column * CELL_WIDTH + 10;
                    let top = GRID_TOP + GRID_CONTENT_TOP_PADDING + row * CELL_HEIGHT;
                    for y in [top + 10, top + DAY_DOT_BOTTOM - 1] {
                        assert_eq!(grid_cell_at_point(true, rtl, x, y), None);
                        assert_eq!(
                            grid_cell_at_point(false, rtl, x, y),
                            Some(row * 7 + calendar_column(column, rtl))
                        );
                    }
                }
            }
        }
        assert_eq!(
            grid_cell_at_point(false, true, GRID_LEFT, GRID_TOP - 1),
            None
        );
    }
    use super::{calendar_column, executable_version};

    #[test]
    fn calendar_columns_follow_selected_direction() {
        assert_eq!(calendar_column(0, true), 6);
        assert_eq!(calendar_column(6, true), 0);
        assert_eq!(calendar_column(0, false), 0);
        assert_eq!(calendar_column(6, false), 6);
        for column in 0..7 {
            assert_eq!(calendar_column(calendar_column(column, true), true), column);
        }
    }

    #[test]
    fn executable_version_resource_is_readable() {
        let executable = std::env::current_exe().expect("test executable path");
        let version = executable_version(&executable).expect("embedded file version");
        let expected = env!("CARGO_PKG_VERSION")
            .split('.')
            .map(|part| part.parse::<u16>().expect("numeric package version"))
            .collect::<Vec<_>>();
        assert_eq!(version, (expected[0], expected[1], expected[2], 0));
    }
}
