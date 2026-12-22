//! Date selection in the active display calendar.
use crate::*;

pub const YEAR: usize = 214;
pub const MONTH: usize = 215;
pub const DAY: usize = 216;

pub struct DatePicker {
    kind: CalendarKind,
    year: HWND,
    month: HWND,
    day: HWND,
    first_year: i32,
}

impl DatePicker {
    pub unsafe fn create(
        make: impl Fn(&str, &str, usize, u32, (i32, i32, i32, i32)) -> HWND,
        kind: CalendarKind,
        date: Date,
    ) -> Self {
        unsafe {
            let style = WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32;
            let year = make("COMBOBOX", "", YEAR, style, (30, 433, 128, 220));
            let month = make("COMBOBOX", "", MONTH, style, (170, 433, 143, 220));
            let day = make("COMBOBOX", "", DAY, style, (325, 433, 127, 220));
            let (min, max) = local_events::date_bounds(kind);
            let first_year = min.min(date.year);
            for value in first_year..=max.max(date.year) {
                SendMessageW(
                    year,
                    CB_ADDSTRING,
                    0,
                    wide(&persian_digits(value)).as_ptr() as isize,
                );
            }
            for value in 1..=12 {
                SendMessageW(
                    month,
                    CB_ADDSTRING,
                    0,
                    wide(month_name_fa(kind, value)).as_ptr() as isize,
                );
            }
            SendMessageW(year, CB_SETCURSEL, (date.year - first_year) as usize, 0);
            SendMessageW(month, CB_SETCURSEL, (date.month - 1) as usize, 0);
            let picker = Self {
                kind,
                year,
                month,
                day,
                first_year,
            };
            picker.update_days(date.day);
            picker
        }
    }

    unsafe fn year_month(&self) -> (i32, u32) {
        unsafe {
            (
                self.first_year + SendMessageW(self.year, CB_GETCURSEL, 0, 0).max(0) as i32,
                SendMessageW(self.month, CB_GETCURSEL, 0, 0).max(0) as u32 + 1,
            )
        }
    }

    unsafe fn update_days(&self, previous: u32) {
        unsafe {
            let (year, month) = self.year_month();
            let count = days_in_month(self.kind, year, month);
            SendMessageW(self.day, CB_RESETCONTENT, 0, 0);
            for day in 1..=count {
                SendMessageW(
                    self.day,
                    CB_ADDSTRING,
                    0,
                    wide(&persian_digits(day)).as_ptr() as isize,
                );
            }
            SendMessageW(
                self.day,
                CB_SETCURSEL,
                (previous.min(count) - 1) as usize,
                0,
            );
        }
    }

    pub unsafe fn changed_month_or_year(&self) {
        unsafe {
            self.update_days(SendMessageW(self.day, CB_GETCURSEL, 0, 0).max(0) as u32 + 1);
        }
    }

    pub unsafe fn date_in(&self, kind: CalendarKind) -> Date {
        unsafe {
            let (year, month) = self.year_month();
            let day = SendMessageW(self.day, CB_GETCURSEL, 0, 0).max(0) as u32 + 1;
            convert(Date::new(year, month, day), self.kind, kind)
        }
    }
}
