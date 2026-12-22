use crate::*;
use date_picker::DatePicker;
use local_events::{EventOccurrence, PersonalEvent, Repeat};
use time_picker::TimePicker;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_SETLIMITTEXT, EM_SETSEL, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED, ODT_BUTTON,
    ODT_COMBOBOX, ODT_LISTBOX,
};

const SS_RIGHT: u32 = 2;
const CLASS: &str = "GahYarLocalEvents";
const SEARCH: usize = 201;
const FILTER: usize = 202;
const SORT: usize = 203;
const LIST: usize = 204;
const SAVE: usize = IDOK as usize;
const STATUS: usize = 212;
const NEXT_OCCURRENCE: usize = 221;
const REPEAT: usize = 222;
pub(crate) const DESCRIPTION: usize = 213;
const TITLE_FIELD: usize = 217;
const EDIT: usize = 206;
const DELETE: usize = 207;
const MISSED: usize = 218;
const OCCURRENCES: usize = 219;
const PAST_REMINDERS: usize = 220;

struct Manager {
    owner: HWND,
    rows: Vec<usize>,
    search: HWND,
    filter: HWND,
    sort: HWND,
    list: HWND,
}

struct Editor {
    main: HWND,
    original: Option<PersonalEvent>,
    initial: Option<PersonalEvent>,
    preview_at: notifications::ReminderMoment,
    seed: (CalendarKind, Date),
    date_picker: Option<DatePicker>,
    title: HWND,
    description: HWND,
    repeat: HWND,
    reminder: TimePicker,
    status: HWND,
    next_occurrence: HWND,
}

struct Details {
    main: HWND,
    entries: Vec<DayEvent>,
    list: HWND,
    info: HWND,
    edit: HWND,
}

pub enum DayEvent {
    Personal(EventOccurrence),
    Official(events::CalendarEvent),
}

impl DayEvent {
    fn row(&self, kind: CalendarKind) -> String {
        let (title, date, label) = match self {
            Self::Personal(entry) => (
                entry.event.title.as_str(),
                convert(entry.date, CalendarKind::Gregorian, kind),
                entry
                    .event
                    .reminder
                    .map_or_else(|| "شخصی".into(), |time| time.label()),
            ),
            Self::Official(event) => (
                event.title.as_str(),
                convert(
                    Date::new(event.jalali_year, event.jalali_month, event.jalali_day),
                    CalendarKind::Jalali,
                    kind,
                ),
                "رسمی".into(),
            ),
        };
        format!("{title}  |  {}  |  {label}", date_label(date))
    }
}

impl Details {
    unsafe fn populate(&self, selected: usize) {
        unsafe {
            SendMessageW(self.list, LB_RESETCONTENT, 0, 0);
            let kind = state().lock().unwrap().settings.main_calendar;
            for entry in &self.entries {
                let row = entry.row(kind);
                SendMessageW(self.list, LB_ADDSTRING, 0, wide(&row).as_ptr() as isize);
            }
            if self.entries.is_empty() {
                set(self.info, "یادآوری‌ای برای نمایش وجود ندارد.");
            } else {
                SendMessageW(
                    self.list,
                    LB_SETCURSEL,
                    selected.min(self.entries.len() - 1),
                    0,
                );
            }
            self.refresh();
        }
    }
    unsafe fn selection(&self) -> Option<usize> {
        let index = unsafe { SendMessageW(self.list, LB_GETCURSEL, 0, 0) } as usize;
        (index < self.entries.len()).then_some(index)
    }
    unsafe fn refresh(&self) {
        unsafe {
            let mut can_edit = false;
            if let Some(index) = self.selection() {
                let entry = &self.entries[index];
                let app = state().lock().unwrap();
                let kind = app.settings.main_calendar;
                can_edit = matches!(entry, DayEvent::Personal(entry) if app.personal.items().iter().any(|event| event.id == entry.event.id));
                drop(app);
                let details = match entry {
                    DayEvent::Personal(entry) => {
                        let date = convert(entry.date, CalendarKind::Gregorian, kind);
                        personal_event_details(kind, date, &entry.event)
                    }
                    DayEvent::Official(event) => {
                        let status = if event.official_holiday {
                            "تعطیل رسمی"
                        } else {
                            "مناسبت تقویم"
                        };
                        if event.description.trim().is_empty() {
                            format!("{}\n\n{}", event.title, status)
                        } else {
                            format!("{}\n\n{}\n\n{}", event.title, status, event.description)
                        }
                    }
                };
                set(
                    self.info,
                    &details.replace("\r\n", "\n").replace('\n', "\r\n"),
                );
                SendMessageW(self.info, EM_SETSEL, 0, 0);
            }
            EnableWindow(self.edit, can_edit as i32);
        }
    }
    unsafe fn edit(&mut self, owner: HWND) {
        unsafe {
            let Some(row) = self.selection() else {
                return;
            };
            let DayEvent::Personal(entry) = &mut self.entries[row] else {
                return;
            };
            let id = entry.event.id;
            let current = state()
                .lock()
                .unwrap()
                .personal
                .items()
                .iter()
                .find(|event| event.id == id)
                .cloned();
            if let Some(event) = current {
                let previous = event.gregorian();
                show_editor(owner, self.main, (event.calendar, event.start), Some(event));
                let edited = state()
                    .lock()
                    .unwrap()
                    .personal
                    .items()
                    .iter()
                    .find(|event| event.id == id)
                    .cloned();
                if let Some(event) = edited {
                    if entry.date == previous {
                        entry.date = event.gregorian();
                    }
                    entry.event = event;
                    self.populate(row);
                }
            }
        }
    }
}

enum Screen {
    Manager(Manager),
    Editor(Editor),
    Details(Details),
}

struct Appearance {
    palette: Palette,
    surface: HBRUSH,
    input: HBRUSH,
    card: HBRUSH,
    caption: String,
    subtitle: String,
    cards: &'static [(i32, i32, i32, i32)],
    header: HFONT,
    small: HFONT,
    scale: u32,
}

impl Drop for Appearance {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.surface as _);
            DeleteObject(self.input as _);
            DeleteObject(self.card as _);
        }
    }
}

unsafe fn draw_control(item: &DRAWITEMSTRUCT, appearance: &Appearance) -> bool {
    unsafe {
        let (p, scale) = (&appearance.palette, appearance.scale);
        let selected = item.itemState & ODS_SELECTED != 0;
        let font = SendMessageW(item.hwndItem, WM_GETFONT, 0, 0) as HFONT;
        let mut rect = item.rcItem;
        match item.CtlType {
            ODT_BUTTON => {
                let primary = matches!(item.CtlID as usize, SAVE | EDIT)
                    || (item.CtlID as usize == time_picker::TOGGLE_ID
                        && windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(
                            GetDlgItem(GetParent(item.hwndItem), time_picker::HOUR_ID as i32),
                        ) != 0);
                let (background, foreground) = if item.itemState & ODS_DISABLED != 0 {
                    (p.surface_alt, p.muted)
                } else if primary {
                    (p.accent, p.accent_text)
                } else {
                    (p.surface_alt, p.text)
                };
                fill_rect_color(item.hDC, rect, p.background);
                if selected {
                    InflateRect(&mut rect, -1, -1);
                }
                draw_round_fill(item.hDC, rect, background, scaled(8, scale));
                draw_text(
                    item.hDC,
                    &text(item.hwndItem),
                    rect,
                    foreground,
                    font,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_RTLREADING | DT_NOPREFIX,
                );
            }
            ODT_LISTBOX | ODT_COMBOBOX => {
                let (background, foreground) = if selected {
                    (p.accent, p.accent_text)
                } else {
                    (p.surface_alt, p.text)
                };
                fill_rect_color(item.hDC, rect, background);
                if item.itemID != u32::MAX {
                    let (len_msg, text_msg) = if item.CtlType == ODT_LISTBOX {
                        (LB_GETTEXTLEN, LB_GETTEXT)
                    } else {
                        (CB_GETLBTEXTLEN, CB_GETLBTEXT)
                    };
                    let length = SendMessageW(item.hwndItem, len_msg, item.itemID as usize, 0);
                    if length >= 0 {
                        let mut text = vec![0u16; length as usize + 1];
                        let count = SendMessageW(
                            item.hwndItem,
                            text_msg,
                            item.itemID as usize,
                            text.as_mut_ptr() as isize,
                        );
                        if count >= 0 {
                            InflateRect(&mut rect, -scaled(8, scale), 0);
                            draw_text(
                                item.hDC,
                                &String::from_utf16_lossy(&text[..count as usize]),
                                rect,
                                foreground,
                                font,
                                DT_RIGHT
                                    | DT_RTLREADING
                                    | DT_VCENTER
                                    | DT_SINGLELINE
                                    | DT_END_ELLIPSIS
                                    | DT_NOPREFIX,
                            );
                        }
                    }
                }
            }
            _ => return false,
        }
        if item.itemState & ODS_FOCUS != 0 {
            let mut focus = item.rcItem;
            InflateRect(&mut focus, -3, -3);
            DrawFocusRect(item.hDC, &focus);
        }
        true
    }
}

const DETAILS_CARDS: &[(i32, i32, i32, i32)] = &[(18, 81, 562, 224), (18, 234, 562, 418)];
const MANAGER_CARDS: &[(i32, i32, i32, i32)] = &[(18, 79, 650, 149), (18, 160, 650, 404)];
const EDITOR_CARDS: &[(i32, i32, i32, i32)] =
    &[(18, 79, 466, 151), (18, 161, 466, 286), (18, 296, 466, 390)];

const EDITOR_DATE_CARDS: &[(i32, i32, i32, i32)] = &[
    (18, 79, 466, 151),
    (18, 161, 466, 286),
    (18, 296, 466, 390),
    (18, 399, 466, 474),
];

unsafe fn paint_surface(hwnd: HWND, appearance: &Appearance) {
    unsafe {
        let mut ps: PAINTSTRUCT = zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut bounds: RECT = zeroed();
        GetClientRect(hwnd, &mut bounds);
        FillRect(dc, &bounds, appearance.surface);
        let s = appearance.scale;
        let p = &appearance.palette;
        let mut outline = bounds;
        InflateRect(&mut outline, -1, -1);
        draw_round_outline(dc, outline, p.border, scaled(17, s), 1);
        for &(left, top, right, bottom) in appearance.cards {
            draw_round_fill(
                dc,
                scaled_rect(
                    RECT {
                        left,
                        top,
                        right,
                        bottom,
                    },
                    s,
                ),
                p.calendar_panel,
                scaled(10, s),
            );
        }
        let right = unscaled(bounds.right, s) - 22;
        draw_text(
            dc,
            &appearance.caption,
            scaled_rect(
                RECT {
                    left: 68,
                    top: 16,
                    right,
                    bottom: 55,
                },
                s,
            ),
            p.text,
            appearance.header,
            DT_RIGHT | DT_RTLREADING | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text(
            dc,
            &appearance.subtitle,
            scaled_rect(
                RECT {
                    left: 24,
                    top: 54,
                    right,
                    bottom: 76,
                },
                s,
            ),
            p.muted,
            appearance.small,
            DT_RIGHT | DT_RTLREADING | DT_SINGLELINE,
        );
        EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn combo_paint(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(combo_paint), id);
        }
        if msg == WM_PAINT {
            let appearance = GetWindowLongPtrW(GetParent(hwnd), 0) as *const Appearance;
            if let Some(colors) = appearance.as_ref() {
                let mut ps: PAINTSTRUCT = zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut rect: RECT = zeroed();
                GetClientRect(hwnd, &mut rect);
                let p = &colors.palette;
                FillRect(dc, &rect, colors.input);
                let enabled =
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(hwnd) != 0;
                let font = SendMessageW(hwnd, WM_GETFONT, 0, 0) as HFONT;
                let selected = SendMessageW(hwnd, CB_GETCURSEL, 0, 0);
                if selected >= 0 {
                    let length = SendMessageW(hwnd, CB_GETLBTEXTLEN, selected as usize, 0);
                    if length >= 0 {
                        let mut buffer = vec![0u16; length as usize + 1];
                        SendMessageW(
                            hwnd,
                            CB_GETLBTEXT,
                            selected as usize,
                            buffer.as_mut_ptr() as isize,
                        );
                        let value = String::from_utf16_lossy(&buffer[..length as usize]);
                        let text_rect = RECT {
                            left: scaled(22, colors.scale),
                            right: rect.right - scaled(5, colors.scale),
                            ..rect
                        };
                        draw_text(
                            dc,
                            &value,
                            text_rect,
                            if enabled { p.text } else { p.muted },
                            font,
                            DT_CENTER
                                | DT_VCENTER
                                | DT_SINGLELINE
                                | DT_RTLREADING
                                | DT_NOPREFIX
                                | DT_END_ELLIPSIS,
                        );
                    }
                }
                let chevron = RECT {
                    right: scaled(23, colors.scale),
                    ..rect
                };
                draw_text(
                    dc,
                    "⌄",
                    chevron,
                    p.muted,
                    font,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                if windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus() == hwnd {
                    draw_round_outline(dc, rect, p.accent, scaled(7, colors.scale), 1);
                }
                EndPaint(hwnd, &ps);
                return 0;
            }
        }
        let result = DefSubclassProc(hwnd, msg, wp, lp);
        if matches!(
            msg,
            CB_SETCURSEL | WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE | WM_KEYDOWN | WM_MOUSEWHEEL
        ) {
            InvalidateRect(hwnd, null(), 0);
        }
        result
    }
}

unsafe fn control(
    parent: HWND,
    class: &str,
    text: &str,
    id: usize,
    style: u32,
    area: (i32, i32, i32, i32),
    font: HFONT,
    scale: u32,
) -> HWND {
    unsafe {
        let (x, y, w, h) = area;
        let hwnd = CreateWindowExW(
            WS_EX_RTLREADING | WS_EX_RIGHT,
            wide(class).as_ptr(),
            wide(text).as_ptr(),
            WS_CHILD
                | WS_VISIBLE
                | match class {
                    "BUTTON" => (style & !0xf) | BS_OWNERDRAW as u32,
                    "COMBOBOX" => style | CBS_OWNERDRAWFIXED as u32 | CBS_HASSTRINGS as u32,
                    "LISTBOX" => style | LBS_OWNERDRAWFIXED as u32 | LBS_HASSTRINGS as u32,
                    _ => style,
                },
            scaled(x, scale),
            scaled(y, scale),
            scaled(w, scale),
            scaled(h, scale),
            parent,
            id as HMENU,
            GetModuleHandleW(null()),
            null(),
        );
        SendMessageW(hwnd, WM_SETFONT, font as usize, 1);
        if class == "COMBOBOX" {
            SetWindowSubclass(hwnd, Some(combo_paint), 1, 0);
            SendMessageW(hwnd, CB_SETITEMHEIGHT, 0, scaled(24, scale) as isize);
            SendMessageW(
                hwnd,
                CB_SETITEMHEIGHT,
                usize::MAX,
                scaled(23, scale) as isize,
            );
        } else if class == "LISTBOX" {
            SendMessageW(hwnd, LB_SETITEMHEIGHT, 0, scaled(27, scale) as isize);
        }
        if matches!(class, "EDIT" | "COMBOBOX" | "LISTBOX") {
            let mut bounds: RECT = zeroed();
            GetClientRect(hwnd, &mut bounds);
            let radius = scaled(8, scale);
            let mask =
                CreateRoundRectRgn(0, 0, bounds.right + 1, bounds.bottom + 1, radius, radius);
            if SetWindowRgn(hwnd, mask, 1) == 0 {
                DeleteObject(mask as _);
            }
        }
        hwnd
    }
}
unsafe fn text(hwnd: HWND) -> String {
    unsafe {
        let mut value = vec![0u16; GetWindowTextLengthW(hwnd) as usize + 1];
        let count = GetWindowTextW(hwnd, value.as_mut_ptr(), value.len() as i32);
        String::from_utf16_lossy(&value[..count as usize])
    }
}
unsafe fn set(hwnd: HWND, value: &str) {
    unsafe {
        SetWindowTextW(hwnd, wide(value).as_ptr());
    }
}
unsafe fn selection(hwnd: HWND) -> usize {
    unsafe { SendMessageW(hwnd, CB_GETCURSEL, 0, 0).max(0) as usize }
}
unsafe fn choices(hwnd: HWND, labels: &[&str]) {
    unsafe {
        for label in labels {
            SendMessageW(hwnd, CB_ADDSTRING, 0, wide(label).as_ptr() as isize);
        }
        SendMessageW(hwnd, CB_SETCURSEL, 0, 0);
    }
}
fn date_label(date: Date) -> String {
    persian_digits(format!(
        "{:04}/{:02}/{:02}",
        date.year, date.month, date.day
    ))
}

impl Manager {
    unsafe fn populate(&mut self, selected: Option<usize>) {
        unsafe {
            let query = text(self.search).trim().to_lowercase();
            let filter = selection(self.filter);
            let sort = selection(self.sort);
            let app = state().lock().unwrap();
            let items = app.personal.items();
            self.rows = items
                .iter()
                .enumerate()
                .filter(|(_, event)| {
                    (filter == 0 || event.repeat.index() + 1 == filter)
                        && (event.title.to_lowercase().contains(&query)
                            || event.description.to_lowercase().contains(&query))
                })
                .map(|(index, _)| index)
                .collect();
            self.rows.sort_by(|&a, &b| match sort {
                1 => items[a].gregorian().cmp(&items[b].gregorian()),
                2 => items[a]
                    .title
                    .to_lowercase()
                    .cmp(&items[b].title.to_lowercase()),
                _ => items[b].gregorian().cmp(&items[a].gregorian()),
            });
            SendMessageW(self.list, LB_RESETCONTENT, 0, 0);
            for &index in &self.rows {
                let event = &items[index];
                let reminder = event
                    .reminder
                    .map_or(String::new(), |time| format!("  |  {}", time.label()));
                let line = format!(
                    "{}  |  {} ({})  |  {}{}",
                    event.title,
                    date_label(event.start),
                    event.calendar.title(),
                    Repeat::LABELS[event.repeat.index()],
                    reminder
                );
                SendMessageW(self.list, LB_ADDSTRING, 0, wide(&line).as_ptr() as isize);
            }
            if !self.rows.is_empty() {
                let row = self
                    .rows
                    .iter()
                    .position(|&index| Some(index) == selected)
                    .unwrap_or(0);
                SendMessageW(self.list, LB_SETCURSEL, row, 0);
            } else {
                SendMessageW(
                    self.list,
                    LB_ADDSTRING,
                    0,
                    wide("رویدادی پیدا نشد.").as_ptr() as isize,
                );
            }
        }
    }

    unsafe fn selected(&self) -> Option<usize> {
        let row = unsafe { SendMessageW(self.list, LB_GETCURSEL, 0, 0) } as usize;
        self.rows.get(row).copied()
    }

    unsafe fn remove(&mut self, hwnd: HWND, index: usize) {
        unsafe {
            if !confirm_action(
                hwnd,
                "حذف رویداد",
                "این رویداد و همهٔ تکرارهای آن حذف شود؟",
                None,
                "حذف رویداد",
                true,
            ) {
                return;
            }
            let mut app = state().lock().unwrap();
            let result = app.personal.change(|items| {
                items.remove(index);
            });
            app.event_scroll = 0;
            drop(app);
            if result.is_ok() {
                self.populate(None);
                InvalidateRect(self.owner, null(), 0);
            } else {
                show_message(
                    hwnd,
                    "رویدادهای من",
                    "حذف رویداد ممکن نشد.",
                    MB_OK | MB_ICONERROR,
                );
            }
        }
    }
}

impl Editor {
    unsafe fn draft(&self) -> PersonalEvent {
        unsafe {
            PersonalEvent {
                id: self.original.as_ref().map_or(0, |e| e.id),
                title: text(self.title).trim().to_owned(),
                description: text(self.description).trim().to_owned(),
                calendar: self.seed.0,
                start: self
                    .date_picker
                    .as_ref()
                    .map_or(self.seed.1, |picker| picker.date_in(self.seed.0)),
                repeat: Repeat::ALL[selection(self.repeat)],
                reminder: self.reminder.value(),
                remind_from: None,
            }
        }
    }

    unsafe fn update_preview(&mut self) {
        unsafe {
            set(self.status, "");
            self.refresh_preview(notifications::ReminderMoment::now());
        }
    }

    unsafe fn refresh_preview(&mut self, now: notifications::ReminderMoment) {
        unsafe {
            self.preview_at = now;
            let event = self.draft();
            if event.repeat == Repeat::Once
                || !local_events::valid_date(event.start, event.calendar)
            {
                set(self.next_occurrence, "");
                return;
            }
            let Some(next) = event
                .schedule_from(now.date, now.time)
                .ok()
                .and_then(|from| event.next_occurrence(from))
            else {
                set(self.next_occurrence, "نوبت بعدی در بازهٔ تقویم پیدا نشد.");
                return;
            };
            let kind = state().lock().unwrap().settings.main_calendar;
            let date = convert(next, CalendarKind::Gregorian, kind);
            let days = calendar::days_between_gregorian(now.date, next);
            let distance = if days == 0 {
                "امروز".into()
            } else {
                format!("{} روز دیگر", persian_digits(days))
            };
            let time = event
                .reminder
                .map_or(String::new(), |time| format!("، ساعت {}", time.label()));
            set(
                self.next_occurrence,
                &format!(
                    "نوبت بعدی: {} {} {}{} ({})",
                    persian_digits(date.day),
                    month_name_fa(kind, date.month),
                    persian_digits(date.year),
                    time,
                    distance
                ),
            );
        }
    }

    unsafe fn save(&self) -> bool {
        unsafe {
            let mut event = self.draft();
            if event.title.is_empty() {
                set(self.status, "عنوان رویداد را بنویسید.");
                SetFocus(self.title);
                return false;
            }
            if !local_events::valid_date(event.start, event.calendar) {
                set(
                    self.status,
                    "تاریخ انتخاب‌شده خارج از بازهٔ قابل پشتیبانی است.",
                );
                return false;
            }
            let now = notifications::ReminderMoment::now();
            if let Err(message) = event.prepare_save(self.original.as_ref(), now.date, now.time) {
                set(self.status, message);
                return false;
            }
            let mut app = state().lock().unwrap();
            let index = self
                .original
                .as_ref()
                .and_then(|old| app.personal.items().iter().position(|e| e == old));
            if self.original.is_some() && index.is_none() {
                drop(app);
                set(
                    self.status,
                    "رویداد تغییر کرده یا حذف شده است. دوباره آن را باز کنید.",
                );
                return false;
            }
            let result = app.personal.change(|items| {
                if let Some(index) = index {
                    items[index] = event;
                } else {
                    items.push(event);
                }
            });
            if result.is_err() {
                set(
                    self.status,
                    "ذخیره ممکن نشد. فایل رویدادهای محلی را بررسی کنید.",
                );
                return false;
            }
            app.event_scroll = 0;
            drop(app);
            InvalidateRect(self.main, null(), 0);
            notifications::check_reminders(self.main);
            true
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == popup_motion::WM_DISMISS_FROM_CALENDAR {
            let screen = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Screen;
            if let Some(Screen::Editor(editor)) = screen.as_ref() {
                if editor
                    .initial
                    .as_ref()
                    .is_some_and(|initial| *initial != editor.draft())
                {
                    set(
                        editor.status,
                        "تغییرات ذخیره نشده‌اند. «ذخیره» یا «انصراف» را بزنید.",
                    );
                    popup_motion::activate(hwnd);
                    return 0;
                }
            }
        }
        if popup_motion::dialog_message(hwnd, msg, wp) {
            return 0;
        }
        let appearance = GetWindowLongPtrW(hwnd, 0) as *mut Appearance;
        if !appearance.is_null() {
            let colors = &*appearance;
            match msg {
                WM_PAINT => {
                    paint_surface(hwnd, colors);
                    return 0;
                }
                WM_ERASEBKGND => return 1,
                WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                    let dc = wp as HDC;
                    let (color, brush) = if msg == WM_CTLCOLORSTATIC {
                        if matches!(GetDlgCtrlID(lp as HWND) as usize, STATUS | NEXT_OCCURRENCE) {
                            (colors.palette.surface, colors.surface)
                        } else {
                            (colors.palette.calendar_panel, colors.card)
                        }
                    } else {
                        (colors.palette.surface_alt, colors.input)
                    };
                    SetTextColor(dc, colors.palette.text);
                    SetBkColor(dc, color);
                    return brush as isize;
                }
                WM_NCHITTEST => {
                    let mut point = POINT {
                        x: lp as i16 as i32,
                        y: (lp >> 16) as i16 as i32,
                    };
                    ScreenToClient(hwnd, &mut point);
                    if point.y >= 0
                        && point.y < scaled(56, colors.scale)
                        && point.x >= scaled(58, colors.scale)
                    {
                        return HTCAPTION as isize;
                    }
                }
                WM_DRAWITEM if lp != 0 => {
                    if draw_control(&*(lp as *const DRAWITEMSTRUCT), colors) {
                        return 1;
                    }
                }
                WM_NCDESTROY => {
                    KillTimer(hwnd, NEXT_OCCURRENCE);
                    SetWindowLongPtrW(hwnd, 0, 0);
                    drop(Box::from_raw(appearance));
                }
                _ => {}
            }
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Screen;
        if msg == WM_TIMER && wp == NEXT_OCCURRENCE && !ptr.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if let Screen::Editor(editor) = &mut *ptr {
                let now = notifications::ReminderMoment::now();
                if now != editor.preview_at {
                    editor.refresh_preview(now);
                }
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
            return 0;
        }
        if msg == WM_COMMAND && popup_motion::is_closing(hwnd) {
            return 0;
        }
        if msg == WM_COMMAND && !ptr.is_null() {
            if (wp >> 16) as u32 == CBN_SELCHANGE && lp != 0 {
                InvalidateRect(lp as HWND, null(), 0);
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            match (wp & 0xffff, (wp >> 16) as u32, &mut *ptr) {
                (2, _, _) => {
                    SendMessageW(hwnd, WM_CLOSE, 0, 0);
                    return 0;
                }
                (SEARCH, EN_CHANGE, Screen::Manager(m))
                | (FILTER | SORT, CBN_SELCHANGE, Screen::Manager(m)) => m.populate(m.selected()),
                (EDIT, BN_CLICKED, Screen::Manager(m)) | (LIST, LBN_DBLCLK, Screen::Manager(m)) => {
                    if let Some(index) = m.selected() {
                        let event = state().lock().unwrap().personal.items().get(index).cloned();
                        if let Some(event) = event {
                            show_editor(hwnd, m.owner, (event.calendar, event.start), Some(event));
                            m.populate(Some(index));
                        }
                    }
                }
                (id @ (MISSED | PAST_REMINDERS), BN_CLICKED, Screen::Manager(m)) => {
                    let (title, status) = if id == MISSED {
                        (
                            "یادآوری‌های ازدست‌رفته",
                            notifications::ReminderStatus::Missed,
                        )
                    } else {
                        ("یادآوری‌های گذشته", notifications::ReminderStatus::Past)
                    };
                    show_occurrences(
                        hwnd,
                        m.owner,
                        title,
                        notifications::reminder_history(status),
                    );
                    m.populate(m.selected());
                }
                (OCCURRENCES, LBN_SELCHANGE, Screen::Details(details)) => details.refresh(),
                (EDIT, BN_CLICKED, Screen::Details(details)) => details.edit(hwnd),
                (DELETE, BN_CLICKED, Screen::Manager(m)) => {
                    if let Some(index) = m.selected() {
                        m.remove(hwnd, index);
                    }
                }
                (date_picker::YEAR | date_picker::MONTH, CBN_SELCHANGE, Screen::Editor(editor)) => {
                    if let Some(picker) = &editor.date_picker {
                        picker.changed_month_or_year();
                    }
                    editor.update_preview();
                }
                (time_picker::TOGGLE_ID, BN_CLICKED, Screen::Editor(editor)) => {
                    editor.reminder.toggle();
                    editor.update_preview();
                }
                (
                    date_picker::DAY | REPEAT | time_picker::HOUR_ID | time_picker::MINUTE_ID,
                    CBN_SELCHANGE,
                    Screen::Editor(editor),
                ) => editor.update_preview(),
                (SAVE, BN_CLICKED, Screen::Editor(editor)) => {
                    if editor.save() {
                        SendMessageW(hwnd, WM_CLOSE, 0, 0);
                        return 0;
                    }
                }
                _ => {}
            }
            if IsWindow(hwnd) != 0 {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
            }
            return 0;
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

unsafe fn create(
    owner: HWND,
    title: &str,
    subtitle: &str,
    width: i32,
    height: i32,
    cards: &'static [(i32, i32, i32, i32)],
) -> Option<(HWND, u32, Fonts)> {
    unsafe {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
        if IsWindowEnabled(owner) == 0 {
            return None;
        }
        let instance = GetModuleHandleW(null());
        let class = wide(CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: load_app_icon(instance),
            cbWndExtra: size_of::<isize>() as i32,
            style: CS_DROPSHADOW,
            ..zeroed()
        };
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return None;
        }
        let mut monitor: MONITORINFO = zeroed();
        monitor.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(
            MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        ) == 0
        {
            return None;
        }
        let work = monitor.rcWork;
        let scale = state()
            .lock()
            .unwrap()
            .scale()
            .min(((work.right - work.left - 32) * 100 / width).max(1) as u32)
            .min(((work.bottom - work.top - 55) * 100 / height).max(1) as u32)
            .max(1);
        let style = WS_POPUP;
        let exstyle = WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT;
        let mut size = RECT {
            left: 0,
            top: 0,
            right: scaled(width, scale),
            bottom: scaled(height, scale),
        };
        AdjustWindowRectEx(&mut size, style, 0, exstyle);
        let (width, height) = (size.right - size.left, size.bottom - size.top);
        let hwnd = CreateWindowExW(
            exstyle,
            class.as_ptr(),
            wide(title).as_ptr(),
            style,
            work.left + (work.right - work.left - width) / 2,
            work.top + (work.bottom - work.top - height) / 2,
            width,
            height,
            owner,
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return None;
        }
        let palette = Palette::from_colors(theme::ThemeColors::from_settings(
            &state().lock().unwrap().settings,
        ));
        let fonts = Fonts::create(scale);
        let appearance = Box::new(Appearance {
            surface: CreateSolidBrush(palette.surface),
            input: CreateSolidBrush(palette.surface_alt),
            card: CreateSolidBrush(palette.calendar_panel),
            palette,
            scale,
            caption: title.into(),
            subtitle: subtitle.into(),
            cards,
            header: fonts.title,
            small: fonts.small,
        });
        SetWindowLongPtrW(hwnd, 0, Box::into_raw(appearance) as isize);
        let radius = scaled(18, scale);
        let mask = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
        if SetWindowRgn(hwnd, mask, 1) == 0 {
            DeleteObject(mask as _);
        }
        Some((hwnd, scale, fonts))
    }
}

unsafe fn run(owner: HWND, hwnd: HWND, focus: HWND, mut screen: Screen, fonts: Fonts) {
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut screen as *mut Screen as isize);
        popup_motion::lock_owner(owner, hwnd);
        popup_motion::show_dialog(hwnd, false);
        SetFocus(focus);
        let mut msg: MSG = zeroed();
        while IsWindow(hwnd) != 0 {
            let result = GetMessageW(&mut msg, null_mut(), 0, 0);
            if result <= 0 {
                if IsWindow(hwnd) != 0 {
                    DestroyWindow(hwnd);
                }
                if result == 0 {
                    PostQuitMessage(msg.wParam as i32);
                }
                break;
            }
            let description_enter = msg.message == WM_KEYDOWN
                && msg.wParam == 13
                && msg.hwnd == GetDlgItem(hwnd, DESCRIPTION as i32);
            if description_enter || IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        fonts.destroy();
        popup_motion::unlock_owner(owner, hwnd);
    }
}

pub fn show_manager(owner: HWND) {
    settings_window::close();
    unsafe {
        let Some((hwnd, scale, fonts)) = create(
            owner,
            "رویدادهای من",
            "جست‌وجو، مرتب‌سازی و مدیریت رویدادهای شخصی",
            668,
            459,
            MANAGER_CARDS,
        ) else {
            return;
        };
        let make = |class, caption, id, style, area| {
            control(hwnd, class, caption, id, style, area, fonts.regular, scale)
        };
        let label = |caption, area| {
            make("STATIC", caption, 0, SS_RIGHT, area);
        };
        let combo = |id, area| {
            make(
                "COMBOBOX",
                "",
                id,
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                area,
            )
        };
        make("BUTTON", "×", 2, WS_TABSTOP, (20, 20, 32, 32));
        label("جست‌وجو در عنوان و توضیحات", (337, 85, 301, 22));
        label("تکرار", (181, 85, 142, 22));
        label("مرتب‌سازی", (29, 85, 140, 22));
        let search = make(
            "EDIT",
            "",
            SEARCH,
            WS_TABSTOP | ES_RIGHT as u32 | ES_AUTOHSCROLL as u32,
            (337, 109, 301, 28),
        );
        let filter = combo(FILTER, (181, 109, 142, 180));
        let sort = combo(SORT, (29, 109, 140, 150));
        let mut filters = vec!["همهٔ رویدادها"];
        filters.extend(Repeat::LABELS);
        choices(filter, &filters);
        choices(sort, &["تاریخ نزولی", "تاریخ صعودی", "عنوان"]);
        let list = make(
            "LISTBOX",
            "",
            LIST,
            WS_TABSTOP | WS_VSCROLL | LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32,
            (29, 172, 609, 220),
        );
        for (id, label, x) in [(EDIT, "ویرایش", 526), (DELETE, "حذف", 397), (2, "بستن", 18)]
        {
            make(
                "BUTTON",
                label,
                id,
                WS_TABSTOP | BS_PUSHBUTTON as u32,
                (x, 414, 124, 34),
            );
        }
        make(
            "BUTTON",
            "ازدست‌رفته‌ها",
            MISSED,
            WS_TABSTOP,
            (151, 414, 114, 34),
        );
        make(
            "BUTTON",
            "گذشته",
            PAST_REMINDERS,
            WS_TABSTOP,
            (273, 414, 114, 34),
        );
        let mut manager = Manager {
            owner,
            rows: Vec::new(),
            search,
            filter,
            sort,
            list,
        };
        manager.populate(None);
        run(owner, hwnd, search, Screen::Manager(manager), fonts);
    }
}

pub fn show_occurrences(owner: HWND, main: HWND, title: &str, entries: Vec<EventOccurrence>) {
    show_day_events(
        owner,
        main,
        title,
        entries.into_iter().map(DayEvent::Personal).collect(),
        0,
    );
}

pub fn show_day_events(
    owner: HWND,
    main: HWND,
    title: &str,
    entries: Vec<DayEvent>,
    selected: usize,
) {
    settings_window::close();
    unsafe {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
        let owner = if let Some(dialog) = popup_motion::active_modal(owner) {
            if popup_motion::is_closing(dialog) {
                return;
            }
            dialog
        } else if IsWindowEnabled(owner) == 0 {
            let popup = GetLastActivePopup(owner);
            if popup.is_null() || IsWindowEnabled(popup) == 0 {
                return;
            }
            popup
        } else {
            owner
        };
        let subtitle = if entries.is_empty() {
            "سابقهٔ یادآوری‌ها".to_owned()
        } else {
            format!(
                "{} رویداد • برای دیدن توضیحات، یک مورد را انتخاب کنید",
                persian_digits(entries.len())
            )
        };
        let Some((hwnd, scale, fonts)) = create(owner, title, &subtitle, 580, 478, DETAILS_CARDS)
        else {
            return;
        };
        let make = |class: &str, caption: &str, id, style, area| {
            control(hwnd, class, caption, id, style, area, fonts.regular, scale)
        };
        make("BUTTON", "×", 2, WS_TABSTOP, (20, 20, 32, 32));
        let list = make(
            "LISTBOX",
            "",
            OCCURRENCES,
            WS_TABSTOP | WS_VSCROLL | LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32,
            (28, 92, 524, 120),
        );
        let info = make(
            "EDIT",
            "",
            0,
            WS_TABSTOP
                | WS_VSCROLL
                | ES_MULTILINE as u32
                | ES_AUTOVSCROLL as u32
                | ES_RIGHT as u32
                | ES_READONLY as u32,
            (28, 245, 524, 160),
        );
        let edit = make(
            "BUTTON",
            "ویرایش رویداد",
            EDIT,
            WS_TABSTOP,
            (392, 433, 160, 34),
        );
        make("BUTTON", "بستن", 2, WS_TABSTOP, (20, 433, 120, 34));
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let details = Details {
            main,
            entries,
            list,
            info,
            edit,
        };
        details.populate(selected);
        run(owner, hwnd, list, Screen::Details(details), fonts);
    }
}

pub fn show_add(owner: HWND, seed: (CalendarKind, Date)) {
    settings_window::close();
    if state().lock().unwrap().personal.load_error().is_some() {
        unsafe {
            show_message(
                owner,
                "رویدادهای من",
                "فایل رویدادها خوانده نشد. برای حفظ اطلاعات، ذخیره غیرفعال است. فایل personal-events.json را بررسی کنید و برنامه را دوباره باز کنید.",
                MB_OK | MB_ICONERROR,
            );
        }
        return;
    }
    show_editor(owner, owner, seed, None);
}

fn show_editor(
    owner: HWND,
    main: HWND,
    seed: (CalendarKind, Date),
    existing: Option<PersonalEvent>,
) {
    unsafe {
        let caption = if existing.is_some() {
            "ویرایش رویداد"
        } else {
            "افزودن رویداد"
        };
        let date = format!(
            "{} {} {} ({})",
            persian_digits(seed.1.day),
            month_name_fa(seed.0, seed.1.month),
            persian_digits(seed.1.year),
            seed.0.title()
        );
        let editing = existing.is_some();
        let kind = state().lock().unwrap().settings.main_calendar;
        let visible_date = convert(seed.1, seed.0, kind);
        let (subtitle, height, cards) = if editing {
            (
                "تاریخ شروع را از تاریخ‌پیکر تغییر دهید",
                577,
                EDITOR_DATE_CARDS,
            )
        } else {
            (date.as_str(), 493, EDITOR_CARDS)
        };
        let Some((hwnd, scale, fonts)) = create(owner, caption, subtitle, 484, height, cards)
        else {
            return;
        };
        let make = |class: &str, text: &str, id, style, area| {
            control(hwnd, class, text, id, style, area, fonts.regular, scale)
        };
        let label = |text: &str, area| make("STATIC", text, 0, SS_RIGHT, area);
        make("BUTTON", "×", 2, WS_TABSTOP, (20, 20, 32, 32));
        label("عنوان رویداد", (30, 85, 422, 22));
        let title = make(
            "EDIT",
            "",
            TITLE_FIELD,
            WS_TABSTOP | ES_RIGHT as u32 | ES_AUTOHSCROLL as u32,
            (30, 110, 422, 27),
        );
        SendMessageW(title, EM_SETLIMITTEXT, 120, 0);
        label("توضیحات", (30, 170, 422, 22));
        let description = make(
            "EDIT",
            "",
            DESCRIPTION,
            WS_TABSTOP
                | WS_VSCROLL
                | ES_MULTILINE as u32
                | ES_WANTRETURN as u32
                | ES_AUTOVSCROLL as u32
                | ES_RIGHT as u32,
            (30, 196, 422, 76),
        );
        SendMessageW(description, EM_SETLIMITTEXT, 4000, 0);
        label("تکرار", (328, 302, 124, 22));
        let repeat = make(
            "COMBOBOX",
            "",
            REPEAT,
            WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            (328, 335, 124, 160),
        );
        choices(repeat, &Repeat::LABELS);
        label("زمان یادآوری", (30, 302, 290, 22));
        let initial = existing
            .as_ref()
            .map_or(Some(time_picker::DEFAULT), |event| event.reminder);
        let reminder = TimePicker::create(make, 30, 335, initial);
        let date_picker = editing.then(|| {
            label(
                &format!("تاریخ شروع ({})", kind.title()),
                (30, 404, 422, 22),
            );
            DatePicker::create(make, kind, visible_date)
        });
        let bottom = if editing { 84 } else { 0 };
        let next_occurrence = make(
            "STATIC",
            "",
            NEXT_OCCURRENCE,
            SS_RIGHT,
            (18, 395 + bottom, 448, 24),
        );
        let status = make("STATIC", "", STATUS, SS_RIGHT, (18, 420 + bottom, 448, 25));
        make(
            "BUTTON",
            "ذخیره",
            SAVE,
            WS_TABSTOP,
            (320, 449 + bottom, 144, 33),
        );
        make(
            "BUTTON",
            "انصراف",
            2,
            WS_TABSTOP,
            (20, 449 + bottom, 124, 33),
        );
        if let Some(event) = &existing {
            set(title, &event.title);
            set(
                description,
                &event
                    .description
                    .replace("\r\n", "\n")
                    .replace('\n', "\r\n"),
            );
            SendMessageW(repeat, CB_SETCURSEL, event.repeat.index(), 0);
        }
        let mut editor = Editor {
            main,
            original: existing,
            initial: None,
            preview_at: notifications::ReminderMoment::now(),
            seed,
            date_picker,
            title,
            description,
            repeat,
            reminder,
            status,
            next_occurrence,
        };
        editor.initial = Some(editor.draft());
        editor.update_preview();
        SetTimer(hwnd, NEXT_OCCURRENCE, 1000, None);
        run(owner, hwnd, title, Screen::Editor(editor), fonts);
    }
}

#[cfg(test)]
mod edit_flow_tests {
    use super::*;

    #[test]
    #[ignore = "exercises validation and the recurrence preview in the real add form"]
    fn past_once_stays_unsaved_and_daily_preview_shows_a_future_occurrence() {
        use std::sync::atomic::AtomicUsize;
        static STEP: AtomicUsize = AtomicUsize::new(0);
        static TIME: AtomicUsize = AtomicUsize::new(0);
        static ERROR_SHOWN: AtomicBool = AtomicBool::new(false);
        static PREVIEW_SHOWN: AtomicBool = AtomicBool::new(false);
        unsafe extern "system" fn submit(_: HWND, _: u32, timer: usize, _: u32) {
            unsafe {
                let hwnd = FindWindowW(wide(CLASS).as_ptr(), wide("افزودن رویداد").as_ptr());
                if hwnd.is_null() {
                    KillTimer(null_mut(), timer);
                    PostQuitMessage(1);
                    return;
                }
                if STEP.fetch_add(1, Ordering::SeqCst) == 0 {
                    set(GetDlgItem(hwnd, TITLE_FIELD as i32), "آزمایش");
                    let time = TIME.load(Ordering::SeqCst);
                    SendMessageW(
                        GetDlgItem(hwnd, time_picker::HOUR_ID as i32),
                        CB_SETCURSEL,
                        time / 60,
                        0,
                    );
                    SendMessageW(
                        GetDlgItem(hwnd, time_picker::MINUTE_ID as i32),
                        CB_SETCURSEL,
                        time % 60,
                        0,
                    );
                } else {
                    KillTimer(null_mut(), timer);
                    ERROR_SHOWN.store(
                        text(GetDlgItem(hwnd, STATUS as i32)).contains("موعد این رویداد گذشته است")
                            && state().lock().unwrap().personal.items().is_empty(),
                        Ordering::SeqCst,
                    );
                    let repeat = GetDlgItem(hwnd, REPEAT as i32);
                    SendMessageW(repeat, CB_SETCURSEL, 1, 0);
                    SendMessageW(
                        hwnd,
                        WM_COMMAND,
                        REPEAT | ((CBN_SELCHANGE as usize) << 16),
                        repeat as isize,
                    );
                    let preview = text(GetDlgItem(hwnd, NEXT_OCCURRENCE as i32));
                    PREVIEW_SHOWN.store(
                        preview.contains("نوبت بعدی") && !preview.is_empty(),
                        Ordering::SeqCst,
                    );
                }
                PostMessageW(hwnd, WM_COMMAND, SAVE, 0);
            }
        }
        unsafe extern "system" fn timeout(_: HWND, _: u32, _: usize, _: u32) {
            unsafe {
                PostQuitMessage(1);
            }
        }
        unsafe {
            let now = notifications::ReminderMoment::now();
            let minute = usize::from(now.time.hour) * 60 + usize::from(now.time.minute);
            let (day, time) = if minute > 0 {
                (now.date, minute - 1)
            } else {
                (add_day(CalendarKind::Gregorian, now.date, -1), 1439)
            };
            TIME.store(time, Ordering::SeqCst);
            let path = PathBuf::from(format!(
                "target/test-past-event-{}.json",
                std::process::id()
            ));
            state().lock().unwrap().personal = local_events::Store::test_file(path.clone());
            let owner = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Event schedule test").as_ptr(),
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
            assert_ne!(SetTimer(owner, 20, 5000, Some(timeout)), 0);
            assert_ne!(SetTimer(null_mut(), 0, 180, Some(submit)), 0);
            show_add(owner, (CalendarKind::Gregorian, day));
            DestroyWindow(owner);
            assert!(ERROR_SHOWN.load(Ordering::SeqCst));
            assert!(PREVIEW_SHOWN.load(Ordering::SeqCst));
            let [event]: [PersonalEvent; 1] =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let _ = fs::remove_file(path);
            assert_eq!(event.repeat, Repeat::Daily);
            assert!(!event.due(day, event.reminder.unwrap()));
        }
    }

    #[test]
    #[ignore = "opens the real add and edit forms and saves to a disposable fixture"]
    fn saves_a_reminder_and_moves_it_using_the_main_calendar_picker() {
        static DIRTY_ADD: AtomicBool = AtomicBool::new(false);
        static DIRTY_EDIT: AtomicBool = AtomicBool::new(false);
        unsafe extern "system" fn submit(_: HWND, _: u32, timer: usize, _: u32) {
            unsafe {
                KillTimer(null_mut(), timer);
                let add = FindWindowW(wide(CLASS).as_ptr(), wide("افزودن رویداد").as_ptr());
                if !add.is_null() {
                    SetWindowTextW(
                        GetDlgItem(add, TITLE_FIELD as i32),
                        wide("آزمون ذخیره").as_ptr(),
                    );
                    SendMessageW(
                        GetDlgItem(add, time_picker::HOUR_ID as i32),
                        CB_SETCURSEL,
                        11,
                        0,
                    );
                    SendMessageW(
                        GetDlgItem(add, time_picker::MINUTE_ID as i32),
                        CB_SETCURSEL,
                        15,
                        0,
                    );
                    SendMessageW(add, popup_motion::WM_DISMISS_FROM_CALENDAR, 0, 0);
                    DIRTY_ADD.store(
                        !popup_motion::is_closing(add)
                            && text(GetDlgItem(add, STATUS as i32)).contains("ذخیره نشده‌اند"),
                        Ordering::SeqCst,
                    );
                    PostMessageW(add, WM_COMMAND, SAVE, 0);
                } else {
                    let edit = FindWindowW(wide(CLASS).as_ptr(), wide("ویرایش رویداد").as_ptr());
                    if !edit.is_null() {
                        SendMessageW(
                            GetDlgItem(edit, date_picker::DAY as i32),
                            CB_SETCURSEL,
                            29,
                            0,
                        );
                        SendMessageW(edit, popup_motion::WM_DISMISS_FROM_CALENDAR, 0, 0);
                        DIRTY_EDIT.store(
                            !popup_motion::is_closing(edit)
                                && text(GetDlgItem(edit, STATUS as i32)).contains("ذخیره نشده‌اند"),
                            Ordering::SeqCst,
                        );
                        PostMessageW(edit, WM_COMMAND, SAVE, 0);
                    } else {
                        PostQuitMessage(1);
                    }
                }
            }
        }
        unsafe {
            let path = PathBuf::from(format!(
                "target/test-event-picker-{}.json",
                std::process::id()
            ));
            {
                let mut app = state().lock().unwrap();
                app.personal = local_events::Store::test_file(path.clone());
                app.settings.main_calendar = CalendarKind::Gregorian;
            }
            let owner = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Event editor test").as_ptr(),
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
            let year = notifications::ReminderMoment::now().date.year + 1;
            let date = convert(
                Date::new(year, 12, 29),
                CalendarKind::Gregorian,
                CalendarKind::Jalali,
            );
            let deadline = |hwnd: HWND| SetTimer(hwnd, 20, 5000, Some(stop_test));
            unsafe extern "system" fn stop_test(_: HWND, _: u32, _: usize, _: u32) {
                unsafe {
                    PostQuitMessage(1);
                }
            }
            assert_ne!(deadline(owner), 0);
            assert_ne!(SetTimer(null_mut(), 0, 200, Some(submit)), 0);
            show_add(owner, (CalendarKind::Jalali, date));
            let [saved]: [PersonalEvent; 1] =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(saved.start, date);
            assert_eq!(saved.reminder, local_events::ReminderTime::new(11, 15));
            assert_ne!(saved.id, 0);

            assert_ne!(SetTimer(null_mut(), 0, 200, Some(submit)), 0);
            show_editor(
                owner,
                owner,
                (saved.calendar, saved.start),
                Some(saved.clone()),
            );
            let [edited]: [PersonalEvent; 1] =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            unsafe extern "system" fn check_details(_: HWND, _: u32, timer: usize, _: u32) {
                unsafe {
                    KillTimer(null_mut(), timer);
                    let window = FindWindowW(
                        wide(CLASS).as_ptr(),
                        wide("آزمایش اطلاعات چند رویداد").as_ptr(),
                    );
                    if window.is_null() {
                        PostQuitMessage(1);
                        return;
                    }
                    let edit = GetDlgItem(window, EDIT as i32);
                    let list = GetDlgItem(window, OCCURRENCES as i32);
                    let official_selected = SendMessageW(list, LB_GETCURSEL, 0, 0) == 1
                        && windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(edit)
                            == 0;
                    SendMessageW(list, LB_SETCURSEL, 0, 0);
                    SendMessageW(
                        window,
                        WM_COMMAND,
                        OCCURRENCES | ((LBN_SELCHANGE as usize) << 16),
                        list as isize,
                    );
                    HAS_DETAILS.store(
                        SendMessageW(list, LB_GETCOUNT, 0, 0) == 2
                            && official_selected
                            && windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(
                                edit,
                            ) != 0
                            && GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION == 0,
                        Ordering::SeqCst,
                    );
                    PostMessageW(window, WM_CLOSE, 0, 0);
                }
            }
            static HAS_DETAILS: AtomicBool = AtomicBool::new(false);
            assert_ne!(SetTimer(null_mut(), 0, 200, Some(check_details)), 0);
            let date = edited.gregorian();
            show_day_events(
                owner,
                owner,
                "آزمایش اطلاعات چند رویداد",
                vec![
                    DayEvent::Personal(EventOccurrence {
                        event: edited.clone(),
                        date,
                    }),
                    DayEvent::Official(events::CalendarEvent {
                        jalali_year: edited.start.year,
                        jalali_month: edited.start.month,
                        jalali_day: edited.start.day,
                        title: "مناسبت آزمایشی".into(),
                        description: String::new(),
                        category: String::new(),
                        official_holiday: false,
                    }),
                ],
                1,
            );
            assert!(HAS_DETAILS.load(Ordering::SeqCst));
            assert!(DIRTY_ADD.load(Ordering::SeqCst));
            assert!(DIRTY_EDIT.load(Ordering::SeqCst));
            DestroyWindow(owner);
            let _ = fs::remove_file(&path);
            assert_eq!(edited.id, saved.id);
            assert_eq!(edited.reminder, saved.reminder);
            assert_eq!(edited.calendar, CalendarKind::Jalali);
            assert_eq!(edited.gregorian(), Date::new(year, 12, 30));
        }
    }
}
