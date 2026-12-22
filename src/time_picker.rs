//! Local reminder time selection using the event window's themed controls.
use crate::*;
use local_events::ReminderTime;

pub const HOUR_ID: usize = 208;
pub const MINUTE_ID: usize = 209;
pub const TOGGLE_ID: usize = 210;
pub const DEFAULT: ReminderTime = ReminderTime { hour: 8, minute: 0 };

pub struct TimePicker {
    hour: HWND,
    minute: HWND,
    toggle: HWND,
    enabled: bool,
}

impl TimePicker {
    pub unsafe fn create(
        make: impl Fn(&str, &str, usize, u32, (i32, i32, i32, i32)) -> HWND,
        x: i32,
        y: i32,
        initial: Option<ReminderTime>,
    ) -> Self {
        unsafe {
            let style = WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32;
            let hour = make("COMBOBOX", "", HOUR_ID, style, (x, y, 72, 230));
            let minute = make("COMBOBOX", "", MINUTE_ID, style, (x + 88, y, 72, 230));
            make("STATIC", ":", 0, SS_CENTER, (x + 72, y + 3, 16, 24));
            let toggle = make("BUTTON", "", TOGGLE_ID, WS_TABSTOP, (x + 175, y, 114, 29));
            let value = initial.unwrap_or(DEFAULT);
            for (control, count, selected) in [(hour, 24, value.hour), (minute, 60, value.minute)] {
                for number in 0..count {
                    let label = persian_digits(format!("{number:02}"));
                    SendMessageW(control, CB_ADDSTRING, 0, wide(&label).as_ptr() as isize);
                }
                SendMessageW(control, CB_SETCURSEL, selected as usize, 0);
            }
            let mut picker = Self {
                hour,
                minute,
                toggle,
                enabled: initial.is_some(),
            };
            picker.sync();
            picker
        }
    }

    unsafe fn sync(&mut self) {
        unsafe {
            EnableWindow(self.hour, self.enabled as i32);
            EnableWindow(self.minute, self.enabled as i32);
            SetWindowTextW(
                self.toggle,
                wide(if self.enabled {
                    "یادآوری روشن"
                } else {
                    "یادآوری خاموش"
                })
                .as_ptr(),
            );
            InvalidateRect(self.toggle, null(), 0);
        }
    }

    pub unsafe fn toggle(&mut self) {
        self.enabled = !self.enabled;
        unsafe {
            self.sync();
        }
    }

    pub unsafe fn value(&self) -> Option<ReminderTime> {
        if !self.enabled {
            return None;
        }
        unsafe {
            let hour = SendMessageW(self.hour, CB_GETCURSEL, 0, 0);
            let minute = SendMessageW(self.minute, CB_GETCURSEL, 0, 0);
            ReminderTime::new(u8::try_from(hour).ok()?, u8::try_from(minute).ok()?)
        }
    }
}

const SS_CENTER: u32 = 1;
