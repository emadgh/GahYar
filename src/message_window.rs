//! Theme-aware, content-sized modal information messages.
use crate::*;
use windows_sys::Win32::UI::Controls::SetScrollInfo;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
static OPEN: AtomicIsize = AtomicIsize::new(0);
const CLASS: &str = "GahYarMessage";
pub fn is_open() -> bool {
    OPEN.load(Ordering::SeqCst) != 0
}
struct Dialog {
    title: String,
    body: String,
    scale: u32,
    text_height: i32,
    scroll: i32,
}
const WIDTH: i32 = 540;
const CHANGELOG_HEIGHT: i32 = 520;

fn dimensions(text: i32, scale: u32, work_height: i32, changelog: bool) -> (i32, i32) {
    let chrome = scaled(136, scale);
    let desired = if changelog {
        scaled(CHANGELOG_HEIGHT, scale)
    } else {
        text + chrome
    };
    let height = desired.min((work_height - 32).max(chrome + 24));
    (height, (height - chrome).max(1))
}
unsafe fn data(hwnd: HWND) -> &'static mut Dialog {
    unsafe { &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog) }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lp as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return 1;
        }
        if popup_motion::dialog_message(hwnd, msg, wp) {
            return 0;
        }
        match msg {
            WM_LBUTTONUP | WM_KEYDOWN if popup_motion::is_closing(hwnd) => 0,
            WM_PAINT => {
                let d = data(hwnd);
                let mut ps: PAINTSTRUCT = zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut r: RECT = zeroed();
                GetClientRect(hwnd, &mut r);
                let p = Palette::from_colors(theme::ThemeColors::from_settings(
                    &state().lock().unwrap().settings,
                ));
                let f = Fonts::create(d.scale);
                let brush = CreateSolidBrush(p.background);
                FillRect(dc, &r, brush);
                DeleteObject(brush as _);
                let pad = scaled(24, d.scale);
                draw_text(
                    dc,
                    &d.title,
                    RECT {
                        left: pad,
                        top: pad,
                        right: r.right - pad - 36,
                        bottom: scaled(64, d.scale),
                    },
                    p.text,
                    f.medium,
                    DT_RIGHT | DT_RTLREADING | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                draw_text(
                    dc,
                    "×",
                    RECT {
                        left: r.right - pad - 28,
                        top: pad,
                        right: r.right - pad,
                        bottom: pad + 28,
                    },
                    p.muted,
                    f.icon,
                    DT_CENTER | DT_SINGLELINE,
                );
                let saved = SaveDC(dc);
                let top = scaled(72, d.scale);
                let bottom = r.bottom - scaled(64, d.scale);
                IntersectClipRect(dc, pad, top, r.right - pad, bottom);
                draw_text(
                    dc,
                    &d.body,
                    RECT {
                        left: pad,
                        top: top - d.scroll,
                        right: r.right - pad,
                        bottom: top - d.scroll + d.text_height,
                    },
                    p.text,
                    f.regular,
                    DT_RIGHT | DT_RTLREADING | DT_WORDBREAK | DT_NOPREFIX,
                );
                RestoreDC(dc, saved);
                let button = RECT {
                    left: r.right - pad - scaled(100, d.scale),
                    top: r.bottom - scaled(48, d.scale),
                    right: r.right - pad,
                    bottom: r.bottom - scaled(14, d.scale),
                };
                draw_round_fill(dc, button, p.accent, scaled(8, d.scale));
                draw_text(
                    dc,
                    "باشه",
                    button,
                    p.accent_text,
                    f.regular,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                f.destroy();
                EndPaint(hwnd, &ps);
                0
            }
            WM_LBUTTONUP => {
                let mut r: RECT = zeroed();
                GetClientRect(hwnd, &mut r);
                let d = data(hwnd);
                let x = (lp as u32 & 0xffff) as i32;
                let y = ((lp as u32 >> 16) & 0xffff) as i32;
                let pad = scaled(24, d.scale);
                if (x >= r.right - pad - scaled(100, d.scale)
                    && x <= r.right - pad
                    && y >= r.bottom - scaled(48, d.scale)
                    && y <= r.bottom - scaled(14, d.scale))
                    || (x >= r.right - pad - 28 && y >= pad && y <= pad + 28)
                {
                    SendMessageW(hwnd, WM_CLOSE, 0, 0);
                }
                0
            }
            WM_KEYDOWN if wp == 13 || wp == 27 || wp == 32 => {
                SendMessageW(hwnd, WM_CLOSE, 0, 0);
                0
            }
            WM_MOUSEWHEEL | WM_VSCROLL | WM_KEYDOWN => {
                let d = data(hwnd);
                let mut r: RECT = zeroed();
                GetClientRect(hwnd, &mut r);
                let page = (r.bottom - scaled(136, d.scale)).max(1);
                let step = scaled(48, d.scale);
                let delta = if msg == WM_MOUSEWHEEL {
                    -((wp >> 16) as i16 as i32) / 120 * step
                } else if msg == WM_KEYDOWN {
                    match wp {
                        38 => -step,
                        40 => step,
                        33 => -page,
                        34 => page,
                        36 => -d.text_height,
                        35 => d.text_height,
                        _ => 0,
                    }
                } else {
                    match (wp & 0xffff) as i32 {
                        SB_LINEUP => -step,
                        SB_LINEDOWN => step,
                        SB_PAGEUP => -page,
                        SB_PAGEDOWN => page,
                        SB_TOP => -d.text_height,
                        SB_BOTTOM => d.text_height,
                        SB_THUMBTRACK | SB_THUMBPOSITION => {
                            let mut si: SCROLLINFO = zeroed();
                            si.cbSize = size_of::<SCROLLINFO>() as u32;
                            si.fMask = SIF_TRACKPOS;
                            GetScrollInfo(hwnd, SB_VERT, &mut si);
                            si.nTrackPos - d.scroll
                        }
                        _ => 0,
                    }
                };
                d.scroll = (d.scroll + delta).clamp(0, (d.text_height - page).max(0));
                let si = SCROLLINFO {
                    cbSize: size_of::<SCROLLINFO>() as u32,
                    fMask: SIF_POS,
                    nPos: d.scroll,
                    ..zeroed()
                };
                SetScrollInfo(hwnd, SB_VERT, &si, 1);
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_NCHITTEST => {
                let hit = DefWindowProcW(hwnd, msg, wp, lp);
                if hit == HTCLIENT as isize {
                    let mut point = POINT {
                        x: lp as i16 as i32,
                        y: (lp >> 16) as i16 as i32,
                    };
                    ScreenToClient(hwnd, &mut point);
                    let mut r: RECT = zeroed();
                    GetClientRect(hwnd, &mut r);
                    if point.y < scaled(64, data(hwnd).scale)
                        && point.x < r.right - scaled(60, data(hwnd).scale)
                    {
                        return HTCAPTION as isize;
                    }
                }
                hit
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
pub unsafe fn show(owner: HWND, title: &str, body: &str) -> i32 {
    unsafe { show_dialog(owner, title, body, false) }
}

pub unsafe fn show_changelog(owner: HWND, title: &str, body: &str) {
    unsafe { show_dialog(owner, title, body, true) };
}

unsafe fn show_dialog(owner: HWND, title: &str, body: &str, changelog: bool) -> i32 {
    settings_window::close();
    unsafe {
        let active = GetLastActivePopup(owner);
        let owner = if let Some(dialog) = popup_motion::active_modal(owner) {
            if popup_motion::is_closing(dialog) {
                return 0;
            }
            dialog
        } else if IsWindowEnabled(owner) == 0
            && !active.is_null()
            && IsWindowVisible(active) != 0
            && !popup_motion::is_closing(active)
        {
            active
        } else {
            owner
        };
        let instance = GetModuleHandleW(null());
        let class = wide(CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            style: CS_DROPSHADOW,
            lpszClassName: class.as_ptr(),
            ..zeroed()
        };
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return 0;
        }
        let mut monitor: MONITORINFO = zeroed();
        monitor.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(
            MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        );
        let work = monitor.rcWork;
        let scale = state()
            .lock()
            .unwrap()
            .scale()
            .min(((work.right - work.left - 32).max(1) * 100 / WIDTH) as u32)
            .max(1);
        let width = scaled(WIDTH, scale);
        let pad = scaled(24, scale);
        let dc = GetDC(owner);
        let fonts = Fonts::create(scale);
        let old = SelectObject(dc, fonts.regular as _);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: width - 2 * pad - GetSystemMetrics(SM_CXVSCROLL),
            bottom: 0,
        };
        let text = wide(body);
        DrawTextW(
            dc,
            text.as_ptr(),
            -1,
            &mut rect,
            DT_CALCRECT | DT_WORDBREAK | DT_RIGHT | DT_RTLREADING | DT_NOPREFIX,
        );
        SelectObject(dc, old);
        fonts.destroy();
        ReleaseDC(owner, dc);
        let text_height = (rect.bottom - rect.top).max(scaled(24, scale));
        let (height, page) = dimensions(text_height, scale, work.bottom - work.top, changelog);
        let mut d = Dialog {
            title: title.into(),
            body: body.into(),
            scale,
            text_height,
            scroll: 0,
        };
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class.as_ptr(),
            wide(title).as_ptr(),
            WS_POPUP | if text_height > page { WS_VSCROLL } else { 0 },
            work.left + (work.right - work.left - width) / 2,
            work.top + (work.bottom - work.top - height) / 2,
            width,
            height,
            owner,
            null_mut(),
            instance,
            &mut d as *mut _ as _,
        );
        if hwnd.is_null() {
            return 0;
        }
        let previous = OPEN.swap(hwnd as isize, Ordering::SeqCst);
        let si = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_PAGE,
            nMin: 0,
            nMax: text_height - 1,
            nPage: page as u32,
            ..zeroed()
        };
        SetScrollInfo(hwnd, SB_VERT, &si, 1);
        popup_motion::lock_owner(owner, hwnd);
        popup_motion::show_dialog(hwnd, false);
        SetFocus(hwnd);
        let mut msg: MSG = zeroed();
        while IsWindow(hwnd) != 0 {
            let result = GetMessageW(&mut msg, null_mut(), 0, 0);
            if result <= 0 {
                if result == 0 {
                    PostQuitMessage(msg.wParam as i32);
                }
                if IsWindow(hwnd) != 0 {
                    DestroyWindow(hwnd);
                }
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        OPEN.store(previous, Ordering::SeqCst);
        popup_motion::unlock_owner(owner, hwnd);
        IDOK
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn height_grows_and_long_text_stays_on_screen() {
        let short = dimensions(40, 100, 900, false);
        let medium = dimensions(300, 100, 900, false);
        let long = dimensions(2000, 100, 900, false);
        assert!(medium.0 > short.0);
        assert_eq!(long.0, 868);
        assert!(long.1 < 2000);
    }

    #[test]
    fn changelog_height_is_independent_of_text_length() {
        assert_eq!(dimensions(40, 100, 900, true), (520, 384));
        assert_eq!(dimensions(2000, 100, 900, true), (520, 384));
        assert_eq!(dimensions(2000, 100, 440, true), (408, 272));
    }
}
