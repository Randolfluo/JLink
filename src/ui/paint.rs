//! A small retained list of labels and native controls. No HDC survives paint.
//! Scenes are replaced outside Win32 calls so synchronous messages can re-enter.
use super::*;
use std::{cell::RefCell, collections::HashMap};
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_GETPASSWORDCHAR, EM_SETLIMITTEXT, EM_SETMARGINS, EM_SETPASSWORDCHAR,
    ODS_DISABLED, ODS_FOCUS, ODS_SELECTED,
};
pub const PAPER: u32 = 0xfcfdff;
pub const CARD: u32 = 0xf0f4fa;
pub const INK: u32 = 0x192334;
pub const BLUE: u32 = 0x125ac6;
pub const GOOD: u32 = 0x087653;
pub const BAD: u32 = 0xb72938;
pub const GRAY: u32 = 0x52647d;
pub const LINE: u32 = 0xd9e2f0;
pub const WHITE: u32 = 0xffffff;
type Box4 = [i32; 4];
#[derive(Clone, Copy, PartialEq)]
pub enum Style {
    Primary,
    Outline,
    Flat,
    Nav(bool),
    Choice(bool),
    Edit,
    Quiet,
}
#[derive(Clone, PartialEq)]
pub enum Kind {
    Button(Style, &'static str),
    Text(bool),
    Combo(Vec<String>, Option<usize>),
    Log(Vec<Line>),
}
#[derive(Clone, PartialEq)]
struct Widget {
    id: u16,
    rect: Box4,
    caption: String,
    kind: Kind,
    enabled: bool,
}
enum Shape {
    Rect(Box4, u32, u32, i32),
    Label(Box4, String, u32, i32, u32),
}
#[derive(Default)]
pub struct Scene {
    dpi: i32,
    shapes: Vec<Shape>,
    widgets: Vec<Widget>,
}
impl Scene {
    pub fn rect(&mut self, b: Box4, bg: u32, line: u32, r: i32) {
        self.shapes.push(Shape::Rect(b, bg, line, r))
    }
    pub fn text(&mut self, b: Box4, t: impl Into<String>, color: u32, size: i32) {
        self.shapes
            .push(Shape::Label(b, t.into(), color, size, DT_LEFT))
    }
    pub fn right(&mut self, b: Box4, t: impl Into<String>) {
        self.shapes
            .push(Shape::Label(b, t.into(), INK, 14, DT_RIGHT))
    }
    pub fn glyph(&mut self, b: Box4, t: &str, color: u32, size: i32) {
        self.shapes
            .push(Shape::Label(b, t.into(), color, -size, DT_CENTER))
    }
    pub fn widget(&mut self, id: u16, rect: Box4, caption: impl Into<String>, kind: Kind) {
        self.widgets.push(Widget {
            id,
            rect,
            caption: caption.into(),
            kind,
            enabled: true,
        })
    }
    pub fn button(&mut self, id: u16, b: Box4, label: &str, icon: &'static str, style: Style) {
        self.widget(id, b, label, Kind::Button(style, icon))
    }
    pub fn enable(&mut self, id: u16, enabled: bool) {
        if let Some(w) = self.widgets.iter_mut().find(|w| w.id == id) {
            w.enabled = enabled
        }
    }
}
thread_local! {
    static SCENES: RefCell<HashMap<HWND,Scene>> = RefCell::new(HashMap::new());
}
// Native EDIT also emits EN_CHANGE on initialization. Surface::sync
// temporarily detaches the scene while it updates the child controls.
pub fn scene_ready(parent: HWND) -> bool {
    SCENES.with_borrow(|m| m.contains_key(&parent))
}
fn bgr(rgb: u32) -> u32 {
    rgb.swap_bytes() >> 8
}
pub fn px(v: i32, dpi: i32) -> i32 {
    (v * dpi + 48) / 96
}
fn area([x, y, w, h]: Box4, d: i32) -> RECT {
    RECT {
        left: px(x, d),
        top: px(y, d),
        right: px(x + w, d),
        bottom: px(y + h, d),
    }
}
struct Font(HFONT);
impl Font {
    fn new(size: i32, dpi: i32) -> Self {
        let name = if size < 0 {
            w!("Segoe MDL2 Assets")
        } else {
            w!("Microsoft YaHei UI")
        };
        // SAFETY: stock font family names and a DPI-scaled em height.
        Self(unsafe {
            CreateFontW(
                -px(size.abs(), dpi),
                0,
                0,
                0,
                if size >= 18 { 700 } else { 400 },
                0,
                0,
                0,
                DEFAULT_CHARSET.into(),
                0,
                0,
                CLEARTYPE_QUALITY.into(),
                0,
                name,
            )
        })
    }
}
impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}
struct Canvas(HDC, i32);
impl Canvas {
    fn rect(&self, b: Box4, bg: u32, line: u32, r: i32) {
        let a = area(b, self.1);
        // SAFETY: all selected GDI resources are restored before deletion.
        unsafe {
            let brush = CreateSolidBrush(bgr(bg));
            let pen = CreatePen(PS_SOLID, 1, bgr(line));
            let ob = SelectObject(self.0, brush);
            let op = SelectObject(self.0, pen);
            let radius = px(2 * r, self.1);
            RoundRect(self.0, a.left, a.top, a.right, a.bottom, radius, radius);
            SelectObject(self.0, op);
            SelectObject(self.0, ob);
            DeleteObject(brush);
            DeleteObject(pen);
        }
    }
    fn label(&self, b: Box4, text: &str, color: u32, size: i32, align: u32) {
        if text.is_empty() || b[2] <= 0 {
            return;
        }
        let mut a = area(b, self.1);
        let font = Font::new(size, self.1);
        let t = wide(text);
        // SAFETY: synchronous text drawing with an owned terminated string.
        unsafe {
            let old = SelectObject(self.0, font.0);
            SetBkMode(self.0, TRANSPARENT as i32);
            SetTextColor(self.0, bgr(color));
            DrawTextW(
                self.0,
                t.as_ptr(),
                -1,
                &mut a,
                align | DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
            );
            SelectObject(self.0, old);
        }
    }
    fn button(&self, item: &Widget, style: Style, icon: &str, state: u32) {
        use Style::*;
        let [_, _, w, h] = item.rect;
        let (mut bg, line, mut ink) = match style {
            Primary => (BLUE, BLUE, WHITE),
            Outline => (PAPER, LINE, INK),
            Edit => (PAPER, PAPER, BLUE),
            Quiet => (CARD, CARD, GRAY),
            Flat => (CARD, CARD, BLUE),
            Nav(true) | Choice(true) => (WHITE, WHITE, BLUE),
            Nav(false) => (CARD, CARD, INK),
            Choice(false) => (CARD, CARD, GRAY),
        };
        if state & ODS_DISABLED != 0 {
            bg = CARD;
            ink = GRAY
        } else if state & ODS_SELECTED != 0 {
            bg = if style == Primary { 0x0b469d } else { 0xe0ebfa }
        }
        self.rect([0, 0, w, h], bg, line, 7);
        if style == Nav(true) {
            self.rect([0, (h - 22) / 2, 3, 22], BLUE, BLUE, 1)
        }
        if style == Edit {
            self.label([0, 0, w, h], icon, ink, -14, DT_CENTER)
        } else if matches!(style, Nav(_)) {
            self.label([8, 0, 20, h], icon, ink, -15, DT_CENTER);
            self.label([36, 0, w - 37, h], &item.caption, ink, 13, DT_LEFT);
        } else {
            let size = if matches!(style, Flat | Quiet | Choice(_)) {
                13
            } else {
                14
            };
            let icon_w = if icon.is_empty() { 0 } else { 22 };
            let width = icon_w + item.caption.chars().count() as i32 * size;
            let left = ((w - width) / 2).max(1);
            if icon_w > 0 {
                self.label([left, 0, 17, h], icon, ink, -14, DT_CENTER)
            }
            self.label(
                [icon_w, 0, w - icon_w, h],
                &item.caption,
                ink,
                size,
                DT_CENTER,
            );
        }
    }
}
pub fn paint(hwnd: HWND) {
    // SAFETY: pair BeginPaint/EndPaint on the window thread. Child regions
    // are excluded by WS_CLIPCHILDREN. Nothing is drawn while hidden.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        GetClientRect(hwnd, &mut rc);
        let mem = CreateCompatibleDC(dc);
        let bmp = CreateCompatibleBitmap(dc, rc.right, rc.bottom);
        let old = SelectObject(mem, bmp);
        let brush = CreateSolidBrush(bgr(PAPER));
        FillRect(mem, &rc, brush);
        DeleteObject(brush);
        SCENES.with_borrow(|scenes| {
            if let Some(s) = scenes.get(&hwnd) {
                let c = Canvas(mem, s.dpi);
                for shape in &s.shapes {
                    match shape {
                        Shape::Rect(b, bg, line, r) => c.rect(*b, *bg, *line, *r),
                        Shape::Label(b, t, color, size, align) => {
                            c.label(*b, t, *color, *size, *align)
                        }
                    }
                }
            }
        });
        BitBlt(dc, 0, 0, rc.right, rc.bottom, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        EndPaint(hwnd, &ps);
    }
}
pub fn draw(hwnd: HWND, item: &DRAWITEMSTRUCT) {
    SCENES.with_borrow(|scenes| {
        let Some(s) = scenes.get(&hwnd) else { return };
        let Some(w) = s.widgets.iter().find(|w| w.id as u32 == item.CtlID) else {
            return;
        };
        let c = Canvas(item.hDC, s.dpi);
        let mut r = item.rcItem;
        // SAFETY: owner-draw item borrows a DC only for this message.
        unsafe {
            let saved = SaveDC(item.hDC);
            let brush = CreateSolidBrush(bgr(
                if matches!(
                    w.kind,
                    Kind::Button(
                        Style::Nav(_) | Style::Choice(_) | Style::Flat | Style::Quiet,
                        _
                    )
                ) {
                    CARD
                } else {
                    PAPER
                },
            ));
            FillRect(item.hDC, &r, brush);
            DeleteObject(brush);
            match &w.kind {
                Kind::Button(style, icon) => c.button(w, *style, icon, item.itemState),
                Kind::Log(lines) => {
                    if let Some(line) = lines.get(item.itemID as usize) {
                        let y = (r.top * 96 + s.dpi / 2) / s.dpi;
                        c.label([6, y, 65, 23], &line.time, GRAY, 12, DT_LEFT);
                        c.label(
                            [69, y, 19, 23],
                            if line.color == BAD {
                                "\u{e783}"
                            } else if line.color == GOOD {
                                "\u{e73e}"
                            } else {
                                "\u{e946}"
                            },
                            line.color,
                            -12,
                            DT_CENTER,
                        );
                        c.label(
                            [93, y, (r.right * 96 / s.dpi) - 96, 23],
                            &line.text,
                            line.color,
                            13,
                            DT_LEFT,
                        );
                    }
                }
                _ => (),
            }
            if item.itemState & ODS_FOCUS != 0 {
                InflateRect(&mut r, -3, -3);
                DrawFocusRect(item.hDC, &r);
            }
            RestoreDC(item.hDC, saved);
        }
    })
}
pub struct Surface {
    pub hwnd: HWND,
    font: Option<Font>,
    dpi: i32,
    password_mask: WPARAM,
}
impl Surface {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            font: None,
            dpi: 0,
            password_mask: 0,
        }
    }
    pub fn id(&self, id: u16) -> HWND {
        unsafe { GetDlgItem(self.hwnd, id.into()) }
    }
    pub fn value(&self, id: u16) -> zeroize::Zeroizing<Vec<u16>> {
        let h = self.id(id);
        // SAFETY: local native EDIT, limited length. Wipe even on an error.
        unsafe {
            let mut buf =
                zeroize::Zeroizing::new(vec![
                    0u16;
                    GetWindowTextLengthW(h).clamp(0, 2560) as usize + 1
                ]);
            let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
            buf.truncate(n as usize);
            buf
        }
    }
    // Only change the native EDIT's mask. The scene never owns a copy of the text.
    pub fn password_visible(&self) -> bool {
        let h = self.id(PASSWORD);
        // SAFETY: the child is owned by this UI thread and queried synchronously.
        !h.is_null() && unsafe { SendMessageW(h, EM_GETPASSWORDCHAR, 0, 0) == 0 }
    }
    pub fn show_password(&self, show: bool) {
        let h = self.id(PASSWORD);
        if h.is_null() || self.password_mask == 0 || self.password_visible() == show {
            return;
        }
        // SAFETY: restore exactly the character Windows provided on creation.
        unsafe {
            SendMessageW(
                h,
                EM_SETPASSWORDCHAR,
                if show { 0 } else { self.password_mask },
                0,
            );
            InvalidateRect(h, null(), 1);
        }
    }
    pub fn choice(&self, id: u16) -> Option<usize> {
        usize::try_from(unsafe { SendMessageW(self.id(id), CB_GETCURSEL, 0, 0) }).ok()
    }
    pub fn remove(&self, id: u16) {
        let h = self.id(id);
        // SAFETY: only destroy a child owned by this UI thread.
        if !h.is_null() {
            unsafe {
                if id == PASSWORD {
                    SetWindowTextW(h, w!(""));
                }
                DestroyWindow(h);
            }
        }
    }
    pub fn sync(&mut self, mut scene: Scene, dpi: i32) {
        scene.dpi = dpi;
        let old = SCENES
            .with_borrow_mut(|m| m.remove(&self.hwnd))
            .unwrap_or_default();
        let resized = self.dpi != dpi;
        self.dpi = dpi;
        let _hold = if resized {
            self.font.replace(Font::new(14, dpi))
        } else {
            None
        };
        for w in old
            .widgets
            .iter()
            .filter(|w| !scene.widgets.iter().any(|n| w.id == n.id))
        {
            self.remove(w.id);
        }
        // SAFETY: all children are built-in Win32 classes owned by this parent.
        // Data passed via SendMessageW is only borrowed until it returns.
        unsafe {
            for w in &scene.widgets {
                let mut h = self.id(w.id);
                let prev = old.widgets.iter().find(|p| p.id == w.id);
                let new = h.is_null();
                if !new && !resized && prev == Some(w) {
                    continue;
                }
                if new {
                    let (class, style) = match w.kind {
                        Kind::Button(..) => (w!("BUTTON"), BS_OWNERDRAW as u32),
                        Kind::Text(pass) => (
                            w!("EDIT"),
                            (ES_AUTOHSCROLL | if pass { ES_PASSWORD } else { 0 }) as u32,
                        ),
                        Kind::Combo(..) => (w!("COMBOBOX"), CBS_DROPDOWNLIST as u32 | WS_VSCROLL),
                        Kind::Log(..) => (
                            w!("LISTBOX"),
                            (LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32
                                | WS_VSCROLL,
                        ),
                    };
                    h = CreateWindowExW(
                        0,
                        class,
                        wide(&w.caption).as_ptr(),
                        WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
                        0,
                        0,
                        1,
                        1,
                        self.hwnd,
                        w.id as HMENU,
                        GetModuleHandleW(null()),
                        null(),
                    );
                    if h.is_null() {
                        continue;
                    }
                    if w.id == PASSWORD {
                        self.password_mask = SendMessageW(h, EM_GETPASSWORDCHAR, 0, 0) as WPARAM;
                    }
                }
                if new || resized {
                    if let Some(font) = &self.font {
                        SendMessageW(h, WM_SETFONT, font.0 as usize, 0);
                    }
                    if let Kind::Text(pass) = w.kind {
                        SendMessageW(
                            h,
                            EM_SETLIMITTEXT,
                            if pass {
                                640
                            } else if w.id == IP {
                                15
                            } else {
                                255
                            },
                            0,
                        );
                        SendMessageW(h, EM_SETMARGINS, 3, 0);
                    }
                }
                if new || resized || prev.is_none_or(|p| p.rect != w.rect) {
                    let r = area(w.rect, dpi);
                    MoveWindow(h, r.left, r.top, r.right - r.left, r.bottom - r.top, 1);
                }
                match &w.kind {
                    Kind::Button(..) => {
                        if !new && prev.is_none_or(|p| p.caption != w.caption) {
                            SetWindowTextW(h, wide(&w.caption).as_ptr());
                        }
                    }
                    Kind::Combo(items, idx) => {
                        if new || prev.is_none_or(|p| p.kind != w.kind) {
                            SendMessageW(h, CB_RESETCONTENT, 0, 0);
                            for t in items {
                                SendMessageW(h, CB_ADDSTRING, 0, wide(t).as_ptr() as isize);
                            }
                            SendMessageW(h, CB_SETCURSEL, idx.unwrap_or(usize::MAX), 0);
                            if idx.is_none() {
                                let hint = if w.id == ADAPTER {
                                    if items.is_empty() {
                                        "未检测到物理网卡"
                                    } else {
                                        "请选择物理网卡"
                                    }
                                } else {
                                    "添加新账号"
                                };
                                SendMessageW(
                                    h,
                                    windows_sys::Win32::UI::Controls::CB_SETCUEBANNER,
                                    0,
                                    wide(hint).as_ptr() as isize,
                                );
                            }
                        }
                    }
                    Kind::Log(lines) => {
                        let top = SendMessageW(h, LB_GETTOPINDEX, 0, 0).max(0) as usize;
                        let count = SendMessageW(h, LB_GETCOUNT, 0, 0).max(0) as usize;
                        let rows = (w.rect[3] / 23).max(1) as usize;
                        SendMessageW(h, LB_SETITEMHEIGHT, 0, px(23, dpi) as isize);
                        SendMessageW(h, LB_RESETCONTENT, 0, 0);
                        for line in lines {
                            let accessible = wide(&format!("{}  {}", line.time, line.text));
                            SendMessageW(h, LB_ADDSTRING, 0, accessible.as_ptr() as isize);
                        }
                        let follow = count <= top + rows;
                        let index = if follow {
                            lines.len().saturating_sub(rows)
                        } else {
                            top
                        };
                        SendMessageW(h, LB_SETTOPINDEX, index, 0);
                    }
                    _ => (),
                }
                EnableWindow(h, w.enabled.into());
                InvalidateRect(h, null(), 0);
            }
            SCENES.with_borrow_mut(|m| m.insert(self.hwnd, scene));
            InvalidateRect(self.hwnd, null(), 0);
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        self.remove(PASSWORD);
        SCENES.with_borrow_mut(|m| m.remove(&self.hwnd));
        // SAFETY: top-level window and child controls die before their font.
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
