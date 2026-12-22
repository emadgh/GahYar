use crate::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub const TIMER: usize = 15;
pub const WM_DISMISS_FROM_CALENDAR: u32 = WM_APP + 51;
const DURATION: Duration = Duration::from_millis(100);
const DISTANCE: i32 = 50;

thread_local! {
    static MOTIONS: RefCell<HashMap<usize, Motion>> = RefCell::new(HashMap::new());
    static MODALS: RefCell<Vec<(HWND, bool)>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy)]
struct Motion {
    started: Instant,
    bounds: RECT,
    from: f32,
    to: f32,
    horizontal: bool,
}

impl Motion {
    fn progress(self) -> f32 {
        let elapsed = (self.started.elapsed().as_secs_f32() / DURATION.as_secs_f32()).min(1.0);
        self.from + (self.to - self.from) * elapsed * elapsed
    }
}

fn current(hwnd: HWND) -> Option<Motion> {
    MOTIONS.with(|motions| motions.borrow().get(&(hwnd as usize)).copied())
}

pub fn is_closing(hwnd: HWND) -> bool {
    current(hwnd).is_some_and(|motion| motion.to == 0.0)
}

pub fn target(hwnd: HWND) -> Option<RECT> {
    current(hwnd).map(|motion| motion.bounds)
}

pub unsafe fn cancel(hwnd: HWND) {
    MOTIONS.with(|motions| motions.borrow_mut().remove(&(hwnd as usize)));
    unsafe {
        KillTimer(hwnd, TIMER);
    }
}

unsafe fn frame(hwnd: HWND, motion: Motion, progress: f32, show: bool) {
    unsafe {
        let bounds = motion.bounds;
        let offset = ((1.0 - progress) * DISTANCE as f32).round() as i32;
        SetLayeredWindowAttributes(hwnd, 0, (255.0 * progress).round() as u8, LWA_ALPHA);
        SetWindowPos(
            hwnd,
            null_mut(),
            bounds.left + if motion.horizontal { offset } else { 0 },
            bounds.top + if motion.horizontal { 0 } else { offset },
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            SWP_NOACTIVATE | SWP_NOZORDER | if show { SWP_SHOWWINDOW } else { 0 },
        );
    }
}

unsafe fn begin(hwnd: HWND, motion: Motion, show: bool) -> bool {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if style & WS_EX_LAYERED as isize == 0 {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED as isize);
        }
        MOTIONS.with(|motions| motions.borrow_mut().insert(hwnd as usize, motion));
        frame(hwnd, motion, motion.from, show);
        if SetTimer(hwnd, TIMER, 10, None) != 0 {
            return true;
        }
        cancel(hwnd);
        if show {
            frame(hwnd, motion, 1.0, true);
        } else {
            ShowWindow(hwnd, SW_HIDE);
        }
        false
    }
}

pub unsafe fn open(hwnd: HWND, bounds: RECT) {
    unsafe { open_in_direction(hwnd, bounds, false) }
}

unsafe fn open_in_direction(hwnd: HWND, bounds: RECT, horizontal: bool) {
    unsafe {
        let from = current(hwnd).map_or(0.0, Motion::progress);
        begin(
            hwnd,
            Motion {
                started: Instant::now(),
                bounds,
                from,
                to: 1.0,
                horizontal,
            },
            true,
        );
    }
}

/// Returns whether the exit is in progress. The caller handles immediate close if no timer starts.
pub unsafe fn close(hwnd: HWND) -> bool {
    unsafe { close_in_direction(hwnd, false) }
}

pub unsafe fn close_in_direction(hwnd: HWND, horizontal: bool) -> bool {
    unsafe {
        if is_closing(hwnd) {
            return true;
        }
        if IsWindowVisible(hwnd) == 0 {
            return false;
        }
        let mut bounds: RECT = zeroed();
        GetWindowRect(hwnd, &mut bounds);
        let (bounds, from) =
            current(hwnd).map_or((bounds, 1.0), |motion| (motion.bounds, motion.progress()));
        begin(
            hwnd,
            Motion {
                started: Instant::now(),
                bounds,
                from,
                to: 0.0,
                horizontal,
            },
            false,
        )
    }
}

pub enum Step {
    InProgress,
    Opened,
    Closed,
    Idle,
}

pub unsafe fn tick(hwnd: HWND) -> Step {
    unsafe {
        let Some(motion) = current(hwnd) else {
            return Step::Idle;
        };
        if motion.started.elapsed() < DURATION {
            frame(hwnd, motion, motion.progress(), false);
            return Step::InProgress;
        }
        cancel(hwnd);
        if motion.to == 0.0 {
            ShowWindow(hwnd, SW_HIDE);
            // Restore the resting rectangle while hidden for the next placement.
            frame(hwnd, motion, 1.0, false);
            Step::Closed
        } else {
            frame(hwnd, motion, 1.0, false);
            Step::Opened
        }
    }
}

pub unsafe fn activate(hwnd: HWND) {
    unsafe {
        SetForegroundWindow(hwnd);
        event_toast::raise_visible();
    }
}

pub fn active_modal(calendar: HWND) -> Option<HWND> {
    MODALS.with(|modals| {
        modals
            .borrow()
            .iter()
            .rev()
            .map(|&(dialog, _)| dialog)
            .find(|&dialog| unsafe {
                IsWindow(dialog) != 0 && GetAncestor(dialog, GA_ROOTOWNER) == calendar
            })
    })
}

pub unsafe fn lock_owner(owner: HWND, dialog: HWND) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    unsafe {
        let mut class = [0; 32];
        let len = GetClassNameW(owner, class.as_mut_ptr(), class.len() as i32);
        // Keep receiving mouse input on the calendar so it can dismiss the dialog.
        let is_calendar = String::from_utf16_lossy(&class[..len.max(0) as usize]) == MAIN_CLASS;
        let disabled = !is_calendar && IsWindowEnabled(owner) != 0;
        MODALS.with(|modals| modals.borrow_mut().push((dialog, disabled)));
        if disabled {
            EnableWindow(owner, 0);
        }
    }
}

pub unsafe fn unlock_owner(owner: HWND, dialog: HWND) {
    let disabled = MODALS.with(|modals| {
        let mut modals = modals.borrow_mut();
        modals
            .iter()
            .position(|&(window, _)| window == dialog)
            .is_some_and(|index| modals.remove(index).1)
    });
    unsafe {
        if !EXITING.load(Ordering::SeqCst) && IsWindow(owner) != 0 {
            if disabled {
                EnableWindow(owner, 1);
            }
            if IsWindowVisible(owner) != 0 {
                activate(owner);
            }
        }
    }
}

pub unsafe fn show_dialog(hwnd: HWND, horizontal: bool) {
    unsafe {
        let bounds = target(hwnd).unwrap_or_else(|| {
            let mut rect = zeroed();
            GetWindowRect(hwnd, &mut rect);
            rect
        });
        open_in_direction(hwnd, bounds, horizontal);
        activate(hwnd);
    }
}

pub unsafe fn dialog_message(hwnd: HWND, msg: u32, wp: WPARAM) -> bool {
    unsafe {
        match msg {
            WM_CLOSE | WM_DISMISS_FROM_CALENDAR => {
                if !close(hwnd) {
                    DestroyWindow(hwnd);
                }
                true
            }
            WM_TIMER if wp == TIMER => {
                if matches!(tick(hwnd), Step::Closed) {
                    DestroyWindow(hwnd);
                }
                true
            }
            WM_NCDESTROY => {
                cancel(hwnd);
                false
            }
            WM_ACTIVATE if wp as u16 != WA_INACTIVE as u16 => {
                event_toast::raise_visible();
                false
            }
            _ => false,
        }
    }
}
