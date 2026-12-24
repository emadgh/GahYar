use crate::{calendar::weekday_saturday, *};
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
const TEXT_FLAGS: u32 = DT_RIGHT | DT_RTLREADING | DT_NOPREFIX | DT_WORDBREAK;
const EVENT_DATE_BOTTOM: i32 = 92;
const EVENT_TILE_BOTTOM: i32 = 128;
const EVENT_ROWS_TOP: i32 = EVENT_DATE_BOTTOM + 18;
const EVENT_ROW_HEIGHT: i32 = 33;
const TILE_HEADING_SHIFT: i32 = 6;
const TILE_DATE_TOP: i32 = 48;
const TILE_DATE_BOTTOM: i32 = 82;
const TILE_ROWS_TOP: i32 = 96;
const TILE_ROW_HEIGHT: i32 = 40;
const TILE_ROW_INSET: i32 = 12;
const EVENT_BOTTOM_PADDING: i32 = 19;
const EVENT_FOOTER_HEIGHT: i32 = 43;
const MAX_EVENT_CARD_HEIGHT: i32 =
    TILE_ROWS_TOP + TILE_ROW_HEIGHT * 3 + EVENT_BOTTOM_PADDING + EVENT_FOOTER_HEIGHT;

#[derive(Clone, Debug)]
pub struct EventRow {
    pub title: String,
    pub time: Option<local_events::ReminderTime>,
}

#[derive(Clone, Debug)]
pub struct EventSection {
    pub date: Date,
    pub calendar: CalendarKind,
    pub rows: Vec<EventRow>,
}

struct EventPage {
    date: Date,
    calendar: CalendarKind,
    rows: Vec<EventRow>,
    remaining: usize,
}

fn event_pages(sections: Vec<EventSection>, personal: bool) -> VecDeque<EventPage> {
    let mut pages = VecDeque::new();
    let count: usize = sections.iter().map(|section| section.rows.len()).sum();
    for section in sections {
        if personal {
            let rows: Vec<_> = section.rows.into_iter().take(3).collect();
            pages.push_back(EventPage {
                date: section.date,
                calendar: section.calendar,
                remaining: count - rows.len(),
                rows,
            });
            break;
        }
        // Keep the date visible even when there's no occasion to list.
        for rows in section
            .rows
            .chunks(4)
            .chain(section.rows.is_empty().then_some(&[][..]))
        {
            pages.push_back(EventPage {
                date: section.date,
                calendar: section.calendar,
                rows: rows.to_vec(),
                remaining: 0,
            });
        }
    }
    pages
}

struct PageTimeout {
    remaining: Duration,
    last_tick: Instant,
    hovered: bool,
}

impl PageTimeout {
    fn new(now: Instant, duration: Duration) -> Self {
        Self {
            remaining: duration,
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
    events: VecDeque<EventPage>,
    date_tile: bool,
    duration: Duration,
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
    tile_font: HFONT,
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
    fn event_row_layout(&self) -> (i32, i32, i32) {
        if self.date_tile {
            (TILE_ROWS_TOP, TILE_ROW_HEIGHT, TILE_ROW_INSET)
        } else {
            (EVENT_ROWS_TOP, EVENT_ROW_HEIGHT, 1)
        }
    }

    unsafe fn paint_events(&self, dc: HDC, bounds: RECT, page: &EventPage) {
        unsafe {
            let p = &self.palette;
            let sr = |value| scaled(value, self.scale);
            let right = bounds.right - sr(18);
            let left = sr(18);
            let tile_left = right - sr(86);
            let content_right = if self.date_tile {
                tile_left - sr(13)
            } else {
                right
            };
            let rect = |left, top, right, bottom| RECT {
                left,
                top,
                right,
                bottom,
            };
            let write = |text: &str, area, font, color, flags| {
                draw_text(
                    dc,
                    text,
                    area,
                    color,
                    font,
                    flags | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
                )
            };
            let rtl = DT_RIGHT | DT_RTLREADING;
            let marker = if self.reminder {
                personal_event_color(p, false)
            } else {
                p.accent_label
            };
            let date = convert(page.date, CalendarKind::Gregorian, page.calendar);
            let day = persian_digits(date.day);
            let month = month_name_fa(page.calendar, date.month);
            let weekdays = [
                "شنبه",
                "یکشنبه",
                "دوشنبه",
                "سه‌شنبه",
                "چهارشنبه",
                "پنجشنبه",
                "جمعه",
            ];
            let weekday = weekdays[weekday_saturday(page.date).rem_euclid(7) as usize];
            let date_label = format!("{weekday}، {day} {month} {}", persian_digits(date.year));
            let heading = if self.reminder {
                &self.title
            } else if page.rows.is_empty() {
                "تاریخ امروز"
            } else {
                "مناسبت‌های امروز"
            };

            write(
                "×",
                rect(sr(7), sr(5), sr(40), sr(43)),
                self.fonts.icon,
                p.muted,
                DT_CENTER,
            );
            let heading_shift = if self.date_tile {
                TILE_HEADING_SHIFT
            } else {
                0
            };
            let icon = rect(
                content_right - sr(20),
                sr(15 + heading_shift),
                content_right,
                sr(34 + heading_shift),
            );
            let icon_top = icon.top - sr(3);
            draw_round_outline(dc, icon, marker, sr(4), sr(2).max(1));
            fill_rect_color(
                dc,
                rect(icon.left, icon.top + sr(6), icon.right, icon.top + sr(8)),
                marker,
            );
            for x in [icon.left + sr(5), icon.right - sr(7)] {
                fill_rect_color(dc, rect(x, icon_top, x + sr(2), icon.top + sr(3)), marker);
            }
            write(
                heading,
                rect(
                    sr(44),
                    sr(8 + heading_shift),
                    icon.left - sr(10),
                    sr(44 + heading_shift),
                ),
                self.fonts.medium,
                p.text,
                rtl,
            );
            if self.date_tile {
                let tile = rect(tile_left, icon_top, right, sr(EVENT_TILE_BOTTOM));
                let tile_center = (tile.top + tile.bottom) / 2;
                draw_round_fill(
                    dc,
                    tile,
                    if self.reminder {
                        p.selected
                    } else {
                        p.surface_alt
                    },
                    sr(11),
                );
                write(
                    &day,
                    rect(tile_left, tile_center - sr(45), right, tile_center + sr(12)),
                    if self.tile_font.is_null() {
                        self.fonts.title
                    } else {
                        self.tile_font
                    },
                    p.text,
                    DT_CENTER,
                );
                write(
                    month,
                    rect(tile_left, tile_center + sr(9), right, tile_center + sr(46)),
                    self.fonts.medium,
                    p.text,
                    DT_CENTER | DT_RTLREADING,
                );
                write(
                    &date_label,
                    rect(left, sr(TILE_DATE_TOP), content_right, sr(TILE_DATE_BOTTOM)),
                    self.fonts.title,
                    p.text,
                    rtl,
                );
            } else {
                let band = rect(left, sr(49), right, sr(EVENT_DATE_BOTTOM));
                draw_round_fill(
                    dc,
                    band,
                    if self.reminder {
                        p.selected
                    } else {
                        p.surface_alt
                    },
                    sr(9),
                );
                write(
                    &date_label,
                    rect(left + sr(10), band.top, right - sr(11), band.bottom),
                    self.fonts.title,
                    p.text,
                    rtl,
                );
            }
            let (rows_top, row_height, text_inset) = self.event_row_layout();
            for (index, row) in page.rows.iter().enumerate() {
                let top = sr(rows_top + index as i32 * row_height);
                fill_rect_color(dc, rect(left, top, content_right, top + 1), p.border);
                let text_left = if let Some(time) = row.time {
                    let center = top + sr((text_inset + row_height) / 2);
                    let chip = rect(left, center - sr(11), left + sr(59), center + sr(12));
                    draw_round_fill(dc, chip, p.selected, sr(8));
                    write(&time.label(), chip, self.fonts.medium, p.text, DT_CENTER);
                    chip.right + sr(10)
                } else {
                    left
                };
                write(
                    &row.title,
                    rect(
                        text_left,
                        top + sr(text_inset).max(1),
                        content_right,
                        top + sr(row_height),
                    ),
                    self.fonts.regular,
                    p.text,
                    rtl,
                );
            }
            if self.reminder {
                let footer = rect(left, bounds.bottom - sr(42), right, bounds.bottom - sr(11));
                draw_round_fill(dc, footer, p.surface_alt, sr(8));
                let label = if page.remaining > 0 {
                    format!(
                        "مشاهدهٔ همهٔ رویدادها  ·  {} مورد دیگر",
                        persian_digits(page.remaining)
                    )
                } else {
                    "مشاهدهٔ رویدادها".to_owned()
                };
                write(
                    &label,
                    footer,
                    self.fonts.small,
                    p.text,
                    DT_CENTER | DT_RTLREADING,
                );
            }
        }
    }

    unsafe fn height(&self, hwnd: HWND) -> i32 {
        unsafe {
            if let Some(page) = self.events.front() {
                let header_end = if self.date_tile {
                    EVENT_TILE_BOTTOM
                } else {
                    EVENT_DATE_BOTTOM
                };
                let (rows_top, row_height, _) = self.event_row_layout();
                let content_end = if page.rows.is_empty() {
                    header_end
                } else {
                    header_end.max(rows_top + page.rows.len() as i32 * row_height)
                };
                return scaled(
                    content_end
                        + EVENT_BOTTOM_PADDING
                        + if self.reminder {
                            EVENT_FOOTER_HEIGHT
                        } else {
                            0
                        },
                    self.scale,
                );
            }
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
            if let Some(page) = self.events.front() {
                self.paint_events(dc, bounds, page);
                EndPaint(hwnd, &ps);
                return;
            }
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
                }
                if !toast.duration.is_zero() {
                    toast.timeout = Some(PageTimeout::new(Instant::now(), toast.duration));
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
            WM_TIMER if wp == PAGE_TIMER => {
                if !popup_motion::is_closing(hwnd) {
                    let toast = &mut *raw;
                    let now = Instant::now();
                    if toast
                        .timeout
                        .as_mut()
                        .is_some_and(|timer| timer.expired(now, cursor_over(hwnd)))
                    {
                        if toast.events.len() > 1 {
                            toast.events.pop_front();
                        } else if toast.events.is_empty() && toast.pages.len() > 1 {
                            toast.pages.pop_front();
                        } else {
                            begin_close(hwnd, raw);
                            return 0;
                        }
                        toast.timeout = Some(PageTimeout::new(now, toast.duration));
                        reflow_cards();
                        InvalidateRect(hwnd, null(), 0);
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
                if !toast.tile_font.is_null() {
                    DeleteObject(toast.tile_font as HGDIOBJ);
                }
                CARDS.with(|stack| stack.borrow_mut().retain(|&window| window != hwnd));
                reflow_cards();
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

pub fn show(owner: HWND, title: &str, body: &str, update: bool) -> bool {
    show_card(owner, title, body, update, None, VecDeque::new())
}

#[cfg(test)]
pub fn show_reminder(owner: HWND, title: &str, body: &str, events: Vec<EventOccurrence>) -> bool {
    show_card(owner, title, body, false, Some(events), VecDeque::new())
}

pub fn show_events(
    owner: HWND,
    title: &str,
    sections: Vec<EventSection>,
    events: Option<Vec<EventOccurrence>>,
) -> bool {
    let pages = event_pages(sections, events.is_some());
    show_card(owner, title, "", false, events, pages)
}

fn show_card(
    owner: HWND,
    title: &str,
    body: &str,
    update: bool,
    occurrences: Option<Vec<EventOccurrence>>,
    events: VecDeque<EventPage>,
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
        let (scale, palette, date_tile, seconds) = {
            let app = state().lock().unwrap();
            (
                app.scale()
                    .min(((work.right - work.left - 40) * 100 / 460).max(1) as u32)
                    .min(
                        ((work.bottom - work.top - 40) * 100 / MAX_EVENT_CARD_HEIGHT).max(1) as u32,
                    )
                    .max(1),
                Palette::from_colors(theme::ThemeColors::from_settings(&app.settings)),
                app.settings.notification_date_tile,
                if reminder {
                    app.settings.personal_notice_seconds
                } else {
                    app.settings.notice_seconds
                },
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
        let tile_font = if date_tile && !events.is_empty() {
            create_font(-scaled(40, scale), FW_BOLD as i32, "Vazirmatn")
        } else {
            null_mut()
        };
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
            events,
            date_tile,
            duration: Duration::from_secs(u64::from(seconds)),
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
            tile_font,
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
    #[ignore = "opens both notification layouts with the Windows message loop"]
    fn event_layouts_use_the_selected_theme_and_duration() {
        use super::*;
        unsafe {
            let instance = GetModuleHandleW(null());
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
                instance,
                null(),
            );
            assert!(!owner.is_null());
            let title = "GahYar notification layout test";
            let date = Date::new(2026, 12, 24);
            let sections = vec![EventSection {
                calendar: CalendarKind::Jalali,
                date,
                rows: vec![EventRow {
                    title: "جلسهٔ طراحی".into(),
                    time: local_events::ReminderTime::new(14, 30),
                }],
            }];
            for theme in [Theme::Dark, Theme::Light] {
                for tile in [false, true] {
                    {
                        let mut app = state().lock().unwrap();
                        app.settings.theme = theme;
                        app.settings.primary = None;
                        app.settings.accent = None;
                        app.settings.notification_date_tile = tile;
                        app.settings.notice_seconds = 20;
                        app.settings.personal_notice_seconds = if tile { 30 } else { 0 };
                    }
                    for personal in [false, true] {
                        assert!(show_events(
                            owner,
                            title,
                            sections.clone(),
                            personal.then(Vec::new)
                        ));
                        let window = FindWindowW(wide(CLASS).as_ptr(), wide(title).as_ptr());
                        assert_ne!(IsWindowVisible(window), 0);
                        UpdateWindow(window);
                        let toast = &*(GetWindowLongPtrW(window, GWLP_USERDATA) as *const Toast);
                        assert_eq!(toast.date_tile, tile);
                        assert_eq!(toast.palette.surface, Palette::from_theme(theme).surface);
                        assert_eq!(toast.events[0].rows[0].time.unwrap().label(), "۱۴:۳۰");
                        assert_eq!(
                            toast.duration.as_secs(),
                            if !personal {
                                20
                            } else if tile {
                                30
                            } else {
                                0
                            },
                        );
                        assert_eq!(toast.timeout.is_none(), personal && !tile);
                        if let Some(bounds) = toast.resting {
                            assert_eq!(bounds.bottom - bounds.top, toast.height(window));
                            assert!(bounds.top > toast.work.top);
                        }
                        DestroyWindow(window);
                    }
                }
            }
            DestroyWindow(owner);
        }
    }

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
        let mut timer = PageTimeout::new(start, Duration::from_millis(6500));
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
