use crate::*;
use local_events::EventOccurrence;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

thread_local! {
    static CARDS:RefCell<Vec<HWND>>=const {RefCell::new(Vec::new())};
}

const PULSE_TIMER: usize = 2;
const PULSE_FRAME: usize = 3;
const PULSE_INTERVAL: u32 = 10_000;
const PULSE_DURATION: Duration = Duration::from_millis(380);
const STACK_MARGIN: i32 = 16;
const STACK_GAP: i32 = 11;

const CLASS: &str = "GahYarEventToast";
const PAGE_TIMER: usize = 1;
const PAGE_TIMER_INTERVAL: u32 = 100;
const SHOW_TIME: Duration = Duration::from_millis(6500);
const TEXT_FLAGS: u32 = DT_RIGHT | DT_RTLREADING | DT_NOPREFIX | DT_WORDBREAK;

struct PageTimeout {
    remaining: Duration,
    last_tick: Instant,
    hovered: bool,
}

impl PageTimeout {
    fn new(now: Instant) -> Self {
        Self {
            remaining: SHOW_TIME,
            last_tick: now,
            hovered: false,
        }
    }

    fn expired(&mut self, now: Instant, hovered: bool) -> bool {
        if !self.hovered && !hovered {
            self.remaining = self.remaining.saturating_sub(now - self.last_tick);
        }
        self.last_tick = now;
        self.hovered = hovered;
        !hovered && self.remaining.is_zero()
    }
}

struct Toast {
    pages: VecDeque<String>,
    title: String,
    details: Option<String>,
    occurrences: Option<Vec<EventOccurrence>>,
    resting: Option<RECT>,
    pulse: Option<Instant>,
    timeout: Option<PageTimeout>,
    read_details: bool,
    work: RECT,
    reminder: bool,
    width: i32,
    scale: u32,
    owner: HWND,
    fonts: Fonts,
    palette: Palette,
}

unsafe fn measure(dc: HDC, text: &str, width: i32, font: HFONT) -> (i32, i32) {
    unsafe {
        let previous = SelectObject(dc, font as _);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: 0,
        };
        DrawTextW(
            dc,
            wide(text).as_ptr(),
            -1,
            &mut rect,
            TEXT_FLAGS | DT_CALCRECT | DT_EDITCONTROL,
        );
        SelectObject(dc, previous);
        (rect.right - rect.left, rect.bottom.max(0))
    }
}

// Split at a line break if possible and at a character boundary for unusually long lines.
fn pages(mut text: &str, fits: impl Fn(&str) -> bool) -> VecDeque<String> {
    let mut result = VecDeque::new();
    while !text.is_empty() {
        if fits(text) {
            result.push_back(text.to_owned());
            break;
        }
        let mut boundaries: Vec<_> = text.char_indices().map(|(i, _)| i).collect();
        boundaries.push(text.len());
        let last = boundaries
            .partition_point(|&i| fits(&text[..i]))
            .saturating_sub(1)
            .max(1);
        let prefix = &text[..boundaries[last]];
        let split = prefix
            .rfind('\n')
            .filter(|&i| i > 0)
            .or_else(|| prefix.rfind(' ').filter(|&i| i > 0))
            .unwrap_or(prefix.len());
        result.push_back(text[..split].trim_end().to_owned());
        text = text[split..].trim_start();
    }
    if result.is_empty() {
        result.push_back(String::new());
    }
    result
}

impl Toast {
    unsafe fn height(&self, hwnd: HWND) -> i32 {
        unsafe {
            let dc = GetDC(hwnd);
            let (_, height) = measure(
                dc,
                &self.pages[0],
                self.width - scaled(44, self.scale),
                self.fonts.regular,
            );
            ReleaseDC(hwnd, dc);
            scaled(
                if self.details.is_some() || self.reminder {
                    122
                } else {
                    88
                },
                self.scale,
            ) + height
        }
    }

    unsafe fn paint(&self, hwnd: HWND) {
        unsafe {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut bounds: RECT = zeroed();
            GetClientRect(hwnd, &mut bounds);
            let p = &self.palette;
            let brush = CreateSolidBrush(p.surface);
            FillRect(dc, &bounds, brush);
            DeleteObject(brush as _);
            let mut border = bounds;
            InflateRect(&mut border, -1, -1);
            let color = if self.reminder {
                personal_event_color(p, false)
            } else {
                p.border
            };
            draw_round_outline(
                dc,
                border,
                color,
                scaled(15, self.scale),
                if self.reminder { 2 } else { 1 },
            );
            let sr = |x| scaled(x, self.scale);
            let pad = sr(22);
            draw_text(
                dc,
                "×",
                RECT {
                    left: 6,
                    top: 8,
                    right: sr(42),
                    bottom: sr(42),
                },
                p.muted,
                self.fonts.icon,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            draw_text(
                dc,
                &self.title,
                RECT {
                    left: sr(44),
                    top: sr(13),
                    right: bounds.right - pad,
                    bottom: sr(52),
                },
                p.accent_label,
                self.fonts.medium,
                DT_RIGHT
                    | DT_RTLREADING
                    | DT_VCENTER
                    | DT_SINGLELINE
                    | DT_END_ELLIPSIS
                    | DT_NOPREFIX,
            );
            let bottom = bounds.bottom
                - sr(if self.details.is_some() || self.reminder {
                    57
                } else {
                    23
                });
            draw_text(
                dc,
                &self.pages[0],
                RECT {
                    left: pad,
                    top: sr(61),
                    right: bounds.right - pad,
                    bottom,
                },
                p.text,
                self.fonts.regular,
                TEXT_FLAGS | DT_EDITCONTROL,
            );
            if self.details.is_some() || self.reminder {
                let area = RECT {
                    left: pad,
                    top: bounds.bottom - sr(45),
                    right: bounds.right - pad,
                    bottom: bounds.bottom - sr(13),
                };
                draw_round_fill(dc, area, p.surface_alt, sr(8));
                draw_text(
                    dc,
                    if self.reminder {
                        "مشاهدهٔ اطلاعات رویدادها"
                    } else {
                        "نمایش متن کامل"
                    },
                    area,
                    p.text,
                    self.fonts.small,
                    DT_RTLREADING | DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            }
            EndPaint(hwnd, &ps);
        }
    }
}

unsafe fn reflow_cards() {
    unsafe {
        let mut next = HashMap::new();
        for hwnd in CARDS.with(|stack| stack.borrow().clone()) {
            let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Toast;
            let Some(toast) = raw.as_mut() else {
                continue;
            };
            let work = toast.work;
            let height = toast.height(hwnd);
            let bottom = next
                .entry((work.left, work.top, work.right, work.bottom))
                .or_insert(work.bottom - STACK_MARGIN);
            let right = work.right - STACK_MARGIN;
            let bounds = RECT {
                left: right - toast.width,
                top: *bottom - height,
                right,
                bottom: *bottom,
            };
            if IsWindow(toast.owner) == 0 {
                continue;
            }
            if popup_motion::is_closing(hwnd) {
                if let Some(old) = toast.resting {
                    *bottom = old.top - STACK_GAP;
                }
                continue;
            }
            if bounds.top < work.top + STACK_MARGIN {
                *bottom = work.top;
                if toast.resting.take().is_some() {
                    toast.pulse = None;
                    popup_motion::cancel(hwnd);
                    KillTimer(hwnd, PAGE_TIMER);
                    toast.timeout = None;
                    KillTimer(hwnd, PULSE_TIMER);
                    KillTimer(hwnd, PULSE_FRAME);
                    ShowWindow(hwnd, SW_HIDE);
                }
                continue;
            }
            *bottom = bounds.top - STACK_GAP;
            if toast.resting.is_some_and(|old| {
                old.top == bounds.top
                    && old.left == bounds.left
                    && old.bottom == bounds.bottom
                    && old.right == bounds.right
            }) {
                continue;
            }
            let already_visible = toast.resting.replace(bounds).is_some();
            let radius = scaled(16, toast.scale);
            let mask = CreateRoundRectRgn(0, 0, toast.width + 1, height + 1, radius, radius);
            if SetWindowRgn(hwnd, mask, 1) == 0 {
                DeleteObject(mask as _);
            }
            if already_visible {
                toast.pulse = None;
                KillTimer(hwnd, PULSE_FRAME);
                if popup_motion::target(hwnd).is_some() {
                    popup_motion::cancel(hwnd);
                    SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
                }
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    bounds.left,
                    bounds.top,
                    toast.width,
                    height,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            } else {
                popup_motion::open(hwnd, bounds);
                if toast.reminder {
                    SetTimer(hwnd, PULSE_TIMER, PULSE_INTERVAL, None);
                } else {
                    toast.timeout = Some(PageTimeout::new(Instant::now()));
                    SetTimer(hwnd, PAGE_TIMER, PAGE_TIMER_INTERVAL, None);
                }
            }
        }
        raise_visible();
    }
}

pub(crate) fn raise_visible() {
    CARDS.with(|stack| {
        for &hwnd in stack.borrow().iter() {
            unsafe {
                if IsWindowVisible(hwnd) != 0 {
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
            }
        }
    });
}

fn cursor_over(hwnd: HWND) -> bool {
    unsafe {
        let mut point: POINT = zeroed();
        let mut rect: RECT = zeroed();
        GetCursorPos(&mut point) != 0
            && GetWindowRect(hwnd, &mut rect) != 0
            && point_in(rect, point.x, point.y)
    }
}

unsafe fn pulse_frame(hwnd: HWND, toast: &mut Toast, stop: bool) {
    unsafe {
        let (Some(start), Some(bounds)) = (toast.pulse, toast.resting) else {
            return;
        };
        let progress = (start.elapsed().as_secs_f32() / PULSE_DURATION.as_secs_f32()).min(1.0);
        let offset = if stop || progress >= 1.0 {
            0
        } else {
            (f32::sin(std::f32::consts::PI * progress) * 6.0).round() as i32
        };
        SetWindowPos(
            hwnd,
            null_mut(),
            bounds.left,
            bounds.top - offset,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
        );
        if stop || progress >= 1.0 {
            KillTimer(hwnd, PULSE_FRAME);
            toast.pulse = None;
        }
    }
}

unsafe fn finish_close(hwnd: HWND, toast: *mut Toast) {
    unsafe {
        let toast = &mut *toast;
        let owner = toast.owner;
        let title = toast.title.clone();
        let detail = (!toast.reminder && toast.read_details)
            .then(|| toast.details.take())
            .flatten();
        DestroyWindow(hwnd);
        if let Some(body) = detail {
            message_window::show_changelog(owner, &title, &body);
        }
    }
}

unsafe fn begin_close(hwnd: HWND, toast: *mut Toast) {
    unsafe {
        KillTimer(hwnd, PAGE_TIMER);
        KillTimer(hwnd, PULSE_TIMER);
        pulse_frame(hwnd, &mut *toast, true);
        if !popup_motion::close(hwnd) {
            finish_close(hwnd, toast);
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Toast;
        if raw.is_null() {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        match msg {
            WM_PAINT => {
                (*raw).paint(hwnd);
                0
            }
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
            WM_TIMER if wp == popup_motion::TIMER => {
                if matches!(popup_motion::tick(hwnd), popup_motion::Step::Closed) {
                    finish_close(hwnd, raw);
                }
                0
            }
            WM_TIMER if wp == PULSE_TIMER => {
                let toast = &mut *raw;
                if !toast.read_details
                    && !cursor_over(hwnd)
                    && popup_motion::target(hwnd).is_none()
                    && toast.resting.is_some()
                {
                    toast.pulse = Some(Instant::now());
                    SetTimer(hwnd, PULSE_FRAME, 15, None);
                }
                0
            }
            WM_TIMER if wp == PULSE_FRAME => {
                pulse_frame(hwnd, &mut *raw, cursor_over(hwnd));
                0
            }
            WM_MOUSEMOVE if (*raw).reminder => {
                pulse_frame(hwnd, &mut *raw, true);
                0
            }
            WM_TIMER if wp == PAGE_TIMER && !(*raw).reminder => {
                if !popup_motion::is_closing(hwnd) {
                    let toast = &mut *raw;
                    let now = Instant::now();
                    if toast
                        .timeout
                        .as_mut()
                        .is_some_and(|timer| timer.expired(now, cursor_over(hwnd)))
                    {
                        if toast.pages.len() <= 1 {
                            begin_close(hwnd, raw);
                        } else {
                            toast.pages.pop_front();
                            toast.timeout = Some(PageTimeout::new(now));
                            reflow_cards();
                            InvalidateRect(hwnd, null(), 0);
                        }
                    }
                }
                0
            }
            WM_LBUTTONUP => {
                let x = lp as i16 as i32;
                let y = (lp >> 16) as i16 as i32;
                let toast = &mut *raw;
                let mut bounds: RECT = zeroed();
                GetClientRect(hwnd, &mut bounds);
                if x < scaled(42, toast.scale) && y < scaled(45, toast.scale) {
                    begin_close(hwnd, raw);
                } else if toast.reminder && !toast.read_details {
                    let owner = toast.owner;
                    let title = toast.title.clone();
                    let entries = toast.occurrences.clone().unwrap_or_default();
                    toast.read_details = true;
                    pulse_frame(hwnd, toast, true);
                    event_window::show_occurrences(owner, owner, &title, entries);
                    if IsWindow(hwnd) != 0 && GetWindowLongPtrW(hwnd, GWLP_USERDATA) == raw as isize
                    {
                        (*raw).read_details = false;
                    }
                } else if !toast.reminder
                    && y >= bounds.bottom - scaled(48, toast.scale)
                    && toast.details.is_some()
                {
                    toast.read_details = true;
                    begin_close(hwnd, raw);
                }
                0
            }
            WM_CLOSE => {
                begin_close(hwnd, raw);
                0
            }
            WM_NCDESTROY => {
                popup_motion::cancel(hwnd);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let toast = Box::from_raw(raw);
                toast.fonts.destroy();
                CARDS.with(|stack| stack.borrow_mut().retain(|&window| window != hwnd));
                reflow_cards();
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

pub fn show(owner: HWND, title: &str, body: &str, update: bool) -> bool {
    show_card(owner, title, body, update, None)
}

pub fn show_reminder(owner: HWND, title: &str, body: &str, events: Vec<EventOccurrence>) -> bool {
    show_card(owner, title, body, false, Some(events))
}

fn show_card(
    owner: HWND,
    title: &str,
    body: &str,
    update: bool,
    occurrences: Option<Vec<EventOccurrence>>,
) -> bool {
    let reminder = occurrences.is_some();
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide(CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            style: CS_DROPSHADOW,
            ..zeroed()
        };
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return false;
        }
        let mut monitor: MONITORINFO = zeroed();
        monitor.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(
            MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        ) == 0
        {
            return false;
        }
        let work = monitor.rcWork;
        let (scale, palette) = {
            let app = state().lock().unwrap();
            (
                app.scale()
                    .min(((work.right - work.left - 40) * 100 / 460).max(1) as u32)
                    .min(((work.bottom - work.top - 40) * 100 / 250).max(1) as u32)
                    .max(1),
                Palette::from_colors(theme::ThemeColors::from_settings(&app.settings)),
            )
        };
        let width = scaled(460, scale);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            class.as_ptr(),
            wide(title).as_ptr(),
            WS_POPUP,
            work.left,
            work.top,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return false;
        }
        let fonts = Fonts::create(scale);
        let dc = GetDC(hwnd);
        let body_limit = (work.bottom
            - work.top
            - 36
            - scaled(if update || reminder { 122 } else { 88 }, scale))
        .min(scaled(315, scale));
        let preview = if reminder || update {
            body.lines().take(4).collect::<Vec<_>>().join("\n")
        } else {
            body.to_owned()
        };
        let text_width = width - scaled(44, scale);
        let pages = pages(&preview, |text| {
            let (measured_width, height) = measure(dc, text, text_width, fonts.regular);
            measured_width <= text_width && height <= body_limit
        });
        ReleaseDC(hwnd, dc);
        let toast = Box::new(Toast {
            pages,
            title: title.into(),
            details: update.then(|| body.to_owned()),
            occurrences,
            resting: None,
            pulse: None,
            timeout: None,
            read_details: false,
            work,
            reminder,
            width,
            scale,
            owner,
            fonts,
            palette,
        });
        let raw = Box::into_raw(toast);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        CARDS.with(|stack| stack.borrow_mut().push(hwnd));
        reflow_cards();
        true
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "opens native windows on a Windows desktop"]
    fn native_event_windows_open_and_size_to_content() {
        use super::*;
        unsafe {
            let instance = GetModuleHandleW(null());
            let owner = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Test owner").as_ptr(),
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
            let class = wide(CLASS);
            let finish_animation = |window| {
                std::thread::sleep(std::time::Duration::from_millis(115));
                SendMessageW(window, WM_TIMER, popup_motion::TIMER, 0);
            };
            let height = |body: &str| {
                assert!(show(owner, "آزمایش اعلان", body, false));
                let window = FindWindowW(class.as_ptr(), null());
                assert!(!window.is_null());
                finish_animation(window);
                UpdateWindow(window);
                let mut rect: RECT = zeroed();
                assert_ne!(GetWindowRect(window, &mut rect), 0);
                assert_eq!(GetWindowLongW(window, GWL_STYLE) as u32 & WS_VSCROLL, 0);
                let mut monitor: MONITORINFO = zeroed();
                monitor.cbSize = size_of::<MONITORINFO>() as u32;
                GetMonitorInfoW(
                    MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
                    &mut monitor,
                );
                assert!(rect.top >= monitor.rcWork.top && rect.bottom <= monitor.rcWork.bottom);
                SendMessageW(window, WM_CLOSE, 0, 0);
                finish_animation(window);
                assert_eq!(IsWindow(window), 0);
                rect.bottom - rect.top
            };
            assert!(
                height("امروز\nرویدادهای من\n• دیدار\n\nمناسبت‌های تقویم\n• نمونه")
                    > height("امروز")
            );

            unsafe extern "system" fn close_manager(_: HWND, _: u32, _: usize, _: u32) {
                unsafe {
                    let window = FindWindowW(wide("GahYarLocalEvents").as_ptr(), null());
                    if !window.is_null() {
                        MANAGER_OPEN.store(!GetDlgItem(window, 204).is_null(), Ordering::SeqCst);
                        PostMessageW(window, WM_CLOSE, 0, 0);
                    } else {
                        PostQuitMessage(1);
                    }
                }
            }
            static MANAGER_OPEN: AtomicBool = AtomicBool::new(false);
            let timer = SetTimer(null_mut(), 0, 200, Some(close_manager));
            assert_ne!(timer, 0);
            event_window::show_manager(owner);
            KillTimer(null_mut(), timer);
            assert!(MANAGER_OPEN.load(Ordering::SeqCst));
            unsafe extern "system" fn close_add(_: HWND, _: u32, _: usize, _: u32) {
                unsafe {
                    let window = FindWindowW(
                        wide("GahYarLocalEvents").as_ptr(),
                        wide("افزودن رویداد").as_ptr(),
                    );
                    if !window.is_null() {
                        let desc = GetDlgItem(window, event_window::DESCRIPTION as i32);
                        if !TESTED_ENTER.swap(true, Ordering::SeqCst) {
                            SetWindowTextW(desc, wide("سطر اول").as_ptr());
                            SendMessageW(desc, windows_sys::Win32::UI::Controls::EM_SETSEL, 7, 7);
                            SetFocus(desc);
                            PostMessageW(desc, WM_KEYDOWN, 13, 0);
                            return;
                        }
                        let mut value = [0u16; 64];
                        let len = GetWindowTextW(desc, value.as_mut_ptr(), value.len() as i32)
                            .max(0) as usize;
                        ADD_OPEN.store(
                            GetDlgItem(window, 204).is_null()
                                && GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION == 0
                                && SendMessageW(
                                    GetDlgItem(window, time_picker::HOUR_ID as i32),
                                    CB_GETCURSEL,
                                    0,
                                    0,
                                ) == 8
                                && SendMessageW(
                                    GetDlgItem(window, time_picker::MINUTE_ID as i32),
                                    CB_GETCURSEL,
                                    0,
                                    0,
                                ) == 0
                                && String::from_utf16_lossy(&value[..len]).contains("\r\n"),
                            Ordering::SeqCst,
                        );
                        PostMessageW(window, WM_CLOSE, 0, 0);
                    } else {
                        PostQuitMessage(1);
                    }
                }
            }
            static ADD_OPEN: AtomicBool = AtomicBool::new(false);
            static TESTED_ENTER: AtomicBool = AtomicBool::new(false);
            let timer = SetTimer(null_mut(), 0, 200, Some(close_add));
            assert_ne!(timer, 0);
            event_window::show_add(owner, (CalendarKind::Jalali, Date::new(1405, 1, 1)));
            KillTimer(null_mut(), timer);
            assert!(ADD_OPEN.load(Ordering::SeqCst));
            assert!(show_reminder(
                owner,
                "یادآوری آزمایشی",
                "رویداد",
                Vec::new()
            ));
            let reminder = FindWindowW(class.as_ptr(), wide("یادآوری آزمایشی").as_ptr());
            assert!(!reminder.is_null());
            assert!(show_reminder(
                owner,
                "یادآوری آزمایشی دوم",
                "رویداد دوم",
                Vec::new()
            ));
            let second = FindWindowW(class.as_ptr(), wide("یادآوری آزمایشی دوم").as_ptr());
            assert!(!second.is_null());
            finish_animation(reminder);
            finish_animation(second);
            let mut first_bounds: RECT = zeroed();
            let mut second_bounds: RECT = zeroed();
            GetWindowRect(reminder, &mut first_bounds);
            GetWindowRect(second, &mut second_bounds);
            assert!(second_bounds.bottom < first_bounds.top);
            assert!(show(owner, "اعلان عادی آزمایشی", "کارت روز", false));
            let daily = FindWindowW(class.as_ptr(), wide("اعلان عادی آزمایشی").as_ptr());
            assert!(!daily.is_null());
            finish_animation(daily);
            let mut daily_bounds: RECT = zeroed();
            GetWindowRect(daily, &mut daily_bounds);
            assert!(daily_bounds.bottom < second_bounds.top);
            SendMessageW(daily, WM_CLOSE, 0, 0);
            finish_animation(daily);
            SendMessageW(reminder, WM_TIMER, PAGE_TIMER, 0);
            assert_ne!(IsWindow(reminder), 0);
            SendMessageW(reminder, WM_CLOSE, 0, 0);
            finish_animation(reminder);
            assert_eq!(IsWindow(reminder), 0);
            GetWindowRect(second, &mut second_bounds);
            assert_eq!(second_bounds.bottom, first_bounds.bottom);
            assert_eq!(second_bounds.right, first_bounds.right);
            SendMessageW(second, WM_CLOSE, 0, 0);
            finish_animation(second);
            assert_eq!(IsWindow(second), 0);
            DestroyWindow(owner);
        }
    }

    #[test]
    fn hovering_preserves_the_time_left_on_an_announcement() {
        use super::*;
        let start = Instant::now();
        let mut timer = PageTimeout::new(start);
        let seconds = |n| start + Duration::from_secs(n);
        assert!(!timer.expired(seconds(4), false));
        assert!(!timer.expired(seconds(5), true));
        assert!(!timer.expired(seconds(45), true));
        assert!(!timer.expired(seconds(46), false));
        assert!(!timer.expired(seconds(48), false));
        assert!(timer.expired(seconds(49), false));
    }

    #[test]
    fn pagination_preserves_unicode_with_no_spaces() {
        let text = "تقویمگاه‌یار";
        let pages = super::pages(text, |s| s.chars().count() <= 4);
        assert!(pages.iter().all(|s| s.chars().count() <= 4));
        assert_eq!(pages.into_iter().collect::<String>(), text);
    }
}
