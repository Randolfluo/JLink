use super::*;
use paint::{Surface, px};
use std::cell::RefCell;
use windows_sys::Win32::UI::Shell::*;
pub const TRAY: u32 = WM_APP + 10;
pub const UPDATE: u32 = WM_APP + 11;
pub const RAISE: u32 = WM_APP + 12;
pub const PANEL_CLASS: *const u16 = w!("JLink.Panel.v1");
const PREF_CLASS: *const u16 = w!("JLink.Settings.v1");

pub enum Event {
    Click(HWND, u16),
    Edited(HWND, u16, HWND),
    Deactivated(HWND),
    Close(HWND),
    Escape(HWND),
    Resize(HWND),
    External,
    Show,
    Tray(u32),
    Taskbar,
    Tick,
}
thread_local! {
    static EVENTS:RefCell<VecDeque<Event>>=const{RefCell::new(VecDeque::new())};
    static TASKBAR:u32=unsafe{RegisterWindowMessageW(w!("TaskbarCreated"))};
}
pub fn next() -> Option<Event> {
    EVENTS.with_borrow_mut(|q| q.pop_front())
}
fn emit(e: Event) {
    let wake = EVENTS.with_borrow_mut(|q| {
        let first = q.is_empty();
        q.push_back(e);
        first
    });
    // A synchronous SendMessage can run inside GetMessage without returning
    // to the outer loop. One posted wake also covers such an activation.
    if wake {
        unsafe {
            PostMessageW(null_mut(), WM_NULL, 0, 0);
        }
    }
}
pub fn dpi(h: HWND) -> i32 {
    unsafe { GetDpiForWindow(h).max(96) as i32 }
}
pub fn size(h: HWND) -> (i32, i32, i32) {
    let d = dpi(h);
    let mut r = RECT::default();
    unsafe {
        GetClientRect(h, &mut r);
    }
    ((r.right * 96 + d / 2) / d, (r.bottom * 96 + d / 2) / d, d)
}
pub fn bounds(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(h, &mut r);
    }
    r
}
fn frame(w: i32, h: i32, d: i32) -> (i32, i32) {
    let mut r = RECT {
        right: px(w, d),
        bottom: px(h, d),
        ..Default::default()
    };
    // SAFETY: valid local rectangle for this exact window style.
    unsafe {
        AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, 0, 0, d as u32);
    }
    (r.right - r.left, r.bottom - r.top)
}
fn work(m: HMONITOR) -> RECT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetMonitorInfoW(m, &mut info);
    }
    info.rcWork
}
fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p);
    }
    p
}
pub fn current_work(h: HWND) -> RECT {
    work(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) })
}
fn cursor_work() -> RECT {
    work(unsafe { MonitorFromPoint(cursor(), MONITOR_DEFAULTTONEAREST) })
}
pub fn visible(h: HWND) -> bool {
    unsafe { IsWindowVisible(h) != 0 && IsIconic(h) == 0 }
}
pub fn show(h: HWND) {
    // SAFETY: never restore a maximized window unless minimized.
    unsafe {
        ShowWindow(
            h,
            if IsIconic(h) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(h);
    }
}
pub fn fit(work: RECT, pos: (i32, i32), size: (i32, i32)) -> [i32; 4] {
    let w = size.0.min(work.right - work.left).max(1);
    let h = size.1.min(work.bottom - work.top).max(1);
    [
        pos.0.clamp(work.left, (work.right - w).max(work.left)),
        pos.1.clamp(work.top, (work.bottom - h).max(work.top)),
        w,
        h,
    ]
}
fn place(h: HWND, [x, y, w, ht]: [i32; 4]) {
    unsafe {
        SetWindowPos(h, null_mut(), x, y, w, ht, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}
pub fn panel_height(expanded: bool, manual: bool) -> i32 {
    if expanded {
        486
    } else {
        327 + if manual { 33 } else { 0 }
    }
}
pub fn place_panel(h: HWND, expanded: bool, manual: bool, fresh: bool) {
    // SAFETY: position first in the target monitor so Windows reports its DPI.
    unsafe {
        if IsZoomed(h) != 0 || IsIconic(h) != 0 {
            return;
        }
        let work = if fresh {
            cursor_work()
        } else {
            current_work(h)
        };
        if fresh {
            place(
                h,
                fit(work, (work.right - 420, work.bottom - 540), (414, 532)),
            )
        }
        let d = dpi(h);
        let r = bounds(h);
        let (w, ht) = frame(398, panel_height(expanded, manual), d);
        let (x, y, width) = if fresh {
            (work.right - w - px(8, d), work.bottom - ht - px(6, d), w)
        } else {
            (r.left, r.bottom - ht, r.right - r.left)
        };
        place(h, fit(work, (x, y), (width, ht)));
    }
}
pub fn place_settings(h: HWND, main: HWND) {
    let work = current_work(main);
    let r = if unsafe { IsIconic(main) } != 0 {
        RECT {
            left: work.right - px(420, dpi(main)),
            top: work.top + 8,
            right: work.right,
            bottom: work.bottom,
        }
    } else {
        bounds(main)
    };
    let d = dpi(main);
    let (w, ht) = frame(536, 486, d);
    let gap = px(2, d); // native resize borders add visual space on both sides
    let pos = if r.left - w - gap >= work.left {
        (r.left - w - gap, r.top)
    } else if r.right + w + gap <= work.right {
        (r.right + gap, r.top)
    } else {
        (work.left, r.top)
    };
    place(h, fit(work, pos, (w, ht)));
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: standard message parameters are consumed synchronously. All
    // application mutations run in the outer message loop, never on re-entry.
    unsafe {
        match msg {
            WM_PAINT => {
                paint::paint(h);
                return 0;
            }
            WM_ERASEBKGND => return 1,
            WM_DRAWITEM if lp != 0 => {
                paint::draw(h, &*(lp as *const _));
                return 1;
            }
            WM_CLOSE => {
                emit(Event::Close(h));
                return 0;
            }
            WM_ENDSESSION if wp != 0 => {
                PostQuitMessage(0);
                return 0;
            }
            WM_COMMAND => {
                let id = wp as u16;
                let code = (wp >> 16) as u32;
                if code == EN_CHANGE
                    && paint::scene_ready(h)
                    && matches!(id, IP | USERNAME | PASSWORD)
                    && lp != 0
                    && GetDlgItem(h, id as i32) == lp as HWND
                {
                    emit(Event::Edited(h, id, lp as HWND));
                    return 0;
                }
                if lp != 0
                    && GetDlgItem(h, id as i32) == lp as HWND
                    && (if matches!(id, ADAPTER | ACCOUNT) {
                        code == CBN_SELCHANGE
                    } else {
                        code == BN_CLICKED
                    })
                {
                    emit(Event::Click(h, id));
                }
                return 0;
            }
            WM_GETMINMAXINFO if lp != 0 => {
                let prefs = GetClassLongPtrW(h, GCW_ATOM) == PREF_ATOM.get() as usize;
                let d = dpi(h);
                let (w, ht) = if prefs {
                    frame(454, 426, d)
                } else {
                    frame(330, 327, d)
                };
                let area = current_work(h);
                (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                    x: w.min(area.right - area.left),
                    y: ht.min(area.bottom - area.top),
                };
                return 0;
            }
            WM_DPICHANGED if lp != 0 => {
                let r = *(lp as *const RECT);
                place(h, [r.left, r.top, r.right - r.left, r.bottom - r.top]);
                emit(Event::Resize(h));
                return 0;
            }
            WM_SIZE | WM_SHOWWINDOW => emit(Event::Resize(h)),
            WM_ACTIVATE if wp as u16 == WA_INACTIVE as u16 => emit(Event::Deactivated(h)),
            WM_ACTIVATEAPP if wp == 0 => emit(Event::External),
            WM_TIMER if wp == 1 => emit(Event::Tick),
            TRAY => emit(Event::Tray(lp as u32)),
            RAISE => emit(Event::Show),
            UPDATE => return 0,
            _ if msg != 0 && TASKBAR.with(|v| *v == msg) => emit(Event::Taskbar),
            _ => (),
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}
thread_local! {static PREF_ATOM:std::cell::Cell<u16>=const{std::cell::Cell::new(0)};}
pub fn register() -> Result<(), &'static str> {
    unsafe {
        for (index, name) in [PANEL_CLASS, PREF_CLASS].into_iter().enumerate() {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: GetModuleHandleW(null()),
                lpszClassName: name,
                hIcon: icon(101),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..Default::default()
            };
            let atom = RegisterClassW(&wc);
            if atom == 0 {
                return Err("无法注册窗口类");
            }
            if index == 1 {
                PREF_ATOM.set(atom)
            }
        }
    }
    Ok(())
}
pub fn create(prefs: bool) -> Result<Surface, &'static str> {
    let (name, title) = if prefs {
        (PREF_CLASS, w!("JLink   设置"))
    } else {
        (PANEL_CLASS, w!("JLink"))
    };
    // SAFETY: registered application class, no borrowed creation data.
    let h = unsafe {
        CreateWindowExW(
            0,
            name,
            title,
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            540,
            540,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    };
    if h.is_null() {
        return Err("无法创建窗口");
    }
    Ok(Surface::new(h))
}
fn icon(id: usize) -> HICON {
    // SAFETY: shared application resources loaded by ordinal, no DestroyIcon.
    unsafe { LoadIconW(GetModuleHandleW(null()), id as *const u16) }
}
pub struct Tray {
    data: NOTIFYICONDATAW,
}
impl Tray {
    pub fn new(h: HWND) -> Self {
        Self {
            data: NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: h,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: TRAY,
                ..Default::default()
            },
        }
    }
    pub fn sync(&mut self, state: State, add: bool) -> bool {
        self.data.hIcon = icon(match state {
            State::Disconnected => 102,
            State::Authenticated => 103,
            State::Failed(_) => 104,
            State::Connecting => 105,
        });
        let tip = wide(&format!("JLink · {}", state_name(state)));
        self.data.szTip[..tip.len()].copy_from_slice(&tip);
        unsafe { Shell_NotifyIconW(if add { NIM_ADD } else { NIM_MODIFY }, &self.data) != 0 }
    }
    pub fn menu(&self, state: State) -> u16 {
        // SAFETY: temporary menu lives only through the modal system call.
        unsafe {
            let h = self.data.hWnd;
            let p = cursor();
            let menu = CreatePopupMenu();
            for (id, label) in [
                (OPEN, "打开面板"),
                (CONNECT, action(state)),
                (SETTINGS, "设置"),
                (EXIT, "退出 JLink"),
            ] {
                if id == EXIT {
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                }
                AppendMenuW(menu, MF_STRING, id as usize, wide(label).as_ptr());
            }
            SetForegroundWindow(h);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                h,
                null(),
            );
            PostMessageW(h, WM_NULL, 0, 0);
            DestroyMenu(menu);
            id as u16
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.data);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fit_negative_monitor_and_narrow_work_area() {
        let area = RECT {
            left: -1280,
            right: 0,
            top: 35,
            bottom: 813,
        };
        for dpi in [96, 120, 144, 192] {
            let [x, y, w, h] = fit(area, (-1900, 65), (px(536, dpi), px(530, dpi)));
            assert!(x >= area.left && y >= area.top && x + w <= area.right && y + h <= area.bottom);
        }
    }
}
