mod layout;
mod paint;
mod windows;
use crate::app::{Client, Command, Model, Update};
use crate::startup::Status as Startup;
use jlink::{
    accounts::{Network, PasswordChange},
    auth::State,
    network::{Adapter, usable},
};
use layout::*;
use paint::{BAD, GOOD, INK, Surface};
use std::{
    borrow::Cow,
    collections::VecDeque,
    ptr::{null, null_mut},
    time::Instant,
};
use windows::*;
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetLocalTime, Threading::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};
use zeroize::Zeroizing;

fn wide(t: &str) -> Vec<u16> {
    t.encode_utf16().chain([0]).collect()
}
pub fn alert(t: &str) {
    unsafe {
        MessageBoxW(null_mut(), wide(t).as_ptr(), w!("JLink"), MB_ICONERROR);
    }
}
#[derive(Clone, PartialEq)]
struct Line {
    time: String,
    text: Cow<'static, str>,
    color: u32,
}
#[derive(Default)]
struct Draft {
    page: u16,
    id: Option<String>,
    replace: bool,
    adapter: Option<String>,
    manual: bool,
}
struct Ui {
    client: Client,
    tray: Tray,
    main: Surface,
    prefs: Option<Surface>,
    model: Model,
    draft: Draft,
    expanded: bool,
    logs: RunLog,
    feedback: Option<(&'static str, u32)>,
    fatal: Option<&'static str>,
    pending: Option<u16>,
    timer: bool,
    hidden: Option<Instant>,
    tray_ok: bool,
}
#[derive(Default)]
struct RunLog {
    lines: VecDeque<Line>,
}
impl RunLog {
    fn record(&mut self, text: impl Into<Cow<'static, str>>, color: u32) {
        let text = text.into();
        if text.is_empty() {
            return;
        }
        let mut t = SYSTEMTIME::default();
        unsafe {
            GetLocalTime(&mut t);
        }
        if self.lines.len() >= 500 {
            self.lines.pop_front();
        }
        self.lines.push_back(Line {
            time: format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond),
            text,
            color,
        });
    }
    fn ping(&mut self, report: crate::probe::Report) {
        let color = if report.reachability() == jlink::auth::Reachability::Reachable {
            GOOD
        } else {
            INK
        };
        self.record(report.message(), color);
    }
}
impl Ui {
    fn update(&mut self, u: Update) {
        let (model, note, ack) = match u {
            Update::Message { model, note, ack } => (model, note, ack),
            Update::PingStarted => {
                self.logs.record("正在 Ping baidu.com…", INK);
                return;
            }
            Update::Ping(report) => {
                self.logs.ping(report);
                return;
            }
        };
        let last = self.model.state;
        let first = !self.model.ready;
        let old_manual = self.model.settings.network.manual_ip.is_some();
        self.model = *model;
        let (text, color) = match note {
            Ok(t) => (
                t,
                if ack || self.model.state == State::Authenticated {
                    GOOD
                } else {
                    INK
                },
            ),
            Err(e) => (e, BAD),
        };
        if !self.model.ready {
            self.fatal = Some(text)
        }
        if first && self.draft.page != 0 {
            self.page(self.draft.page)
        }
        self.logs.record(text, color);
        if ack {
            let cmd = self.pending.take();
            // Only account edits need a fresh form (including clearing the
            // password). Recreating the IP editor would discard focus and input.
            if note.is_ok()
                && matches!(cmd, Some(SAVE | SELECT | DELETE))
                && self.draft.page == ACCOUNTS
            {
                let old = self.draft.id.clone();
                self.page(self.draft.page);
                if cmd == Some(SAVE) {
                    self.draft.id = old.or_else(|| {
                        self.model
                            .settings
                            .accounts()
                            .last()
                            .map(|a| a.id().to_owned())
                    });
                }
            }
            self.feedback = Some((text, color));
        }
        if last != self.model.state {
            self.tray_ok =
                self.tray.sync(self.model.state, false) || self.tray.sync(self.model.state, true);
        }
        if color == BAD && !self.expanded {
            self.expanded = true;
            self.adjust();
        } else if !self.expanded && old_manual != self.model.settings.network.manual_ip.is_some() {
            self.adjust()
        }
    }
    fn adjust(&self) {
        place_panel(
            self.main.hwnd,
            self.expanded,
            self.model.settings.network.manual_ip.is_some(),
            false,
        )
    }
    fn timer(&mut self) {
        let need = visible(self.main.hwnd) && self.model.since.is_some();
        if need != self.timer {
            unsafe {
                if need {
                    SetTimer(self.main.hwnd, 1, 1000, None);
                } else {
                    KillTimer(self.main.hwnd, 1);
                }
            }
            self.timer = need;
        }
    }
    fn render_panel(&mut self) {
        if visible(self.main.hwnd) {
            let (w, h, d) = size(self.main.hwnd);
            let scene = layout::panel(self, w, h);
            self.main.sync(scene, d);
        }
    }
    fn render(&mut self) {
        self.timer();
        self.render_panel();
        if let Some(p) = &self.prefs
            && self.draft.page != 0
            && visible(p.hwnd)
        {
            let (w, h, d) = size(p.hwnd);
            let scene = layout::settings(self, w, h);
            if let Some(p) = &mut self.prefs {
                p.sync(scene, d);
            }
        }
    }
    fn show_panel(&mut self) {
        let h = self.main.hwnd;
        if unsafe { IsWindowVisible(h) } == 0 {
            place_panel(
                h,
                self.expanded,
                self.model.settings.network.manual_ip.is_some(),
                true,
            )
        }
        self.hidden = None;
        show(h);
    }
    fn hide(&mut self) {
        if self.tray_ok {
            unsafe {
                ShowWindow(self.main.hwnd, SW_HIDE);
            }
            self.hidden = Some(Instant::now());
        } else {
            unsafe {
                ShowWindow(self.main.hwnd, SW_MINIMIZE);
            }
        }
        self.timer();
    }
    fn reset_account(&self) {
        if let Some(p) = &self.prefs {
            p.remove(USERNAME);
            p.remove(PASSWORD);
        }
    }
    fn page(&mut self, page: u16) {
        self.feedback = None;
        self.reset_account();
        if let Some(p) = &self.prefs {
            p.remove(IP)
        }
        let m = &self.model.settings;
        self.draft = Draft {
            page,
            id: m
                .selected()
                .or_else(|| m.accounts().first())
                .map(|a| a.id().to_owned()),
            adapter: m.network.adapter.clone(),
            manual: m.network.manual_ip.is_some(),
            replace: false,
        };
    }
    fn open(&mut self, page: u16) {
        if self.prefs.is_none() {
            match create(true) {
                Ok(p) => self.prefs = Some(p),
                Err(e) => {
                    alert(e);
                    return;
                }
            }
        }
        if let Some(p) = &self.prefs
            && unsafe { IsWindowVisible(p.hwnd) } == 0
        {
            place_settings(p.hwnd, self.main.hwnd);
        }
        if self.draft.page != page {
            self.page(page)
        }
        if let Some(p) = &self.prefs {
            show(p.hwnd)
        }
    }
    fn close_prefs(&mut self) {
        if let Some(p) = &mut self.prefs {
            // Retain at most one empty top-level host. Release every editor,
            // log list and native child as soon as the user closes settings.
            unsafe {
                ShowWindow(p.hwnd, SW_HIDE);
            }
            p.sync(paint::Scene::default(), dpi(p.hwnd));
        }
        self.draft = Draft::default();
        self.feedback = None;
        if visible(self.main.hwnd) {
            show(self.main.hwnd)
        }
    }
    fn submit(&mut self, id: u16, cmd: Command) {
        if self.pending.is_some() {
            self.feedback = Some(("正在处理上一项操作", INK));
            return;
        }
        if self.client.send(cmd) {
            self.pending = Some(id);
            self.feedback = Some(("正在处理…", INK))
        } else {
            self.feedback = Some(("后台不可用，请重启 JLink", BAD))
        }
    }
    fn save(&self) -> Result<Command, &'static str> {
        let p = self.prefs.as_ref().ok_or("请打开设置")?;
        let d = &self.draft;
        if d.page == NETWORK {
            let manual_ip = if d.manual {
                Some(
                    String::from_utf16_lossy(&p.value(IP))
                        .trim()
                        .parse()
                        .ok()
                        .filter(|ip| usable(*ip))
                        .ok_or("请输入有效的单播 IPv4 地址")?,
                )
            } else {
                None
            };
            Ok(Command::Network(Network {
                adapter: d.adapter.clone(),
                manual_ip,
            }))
        } else {
            let name = String::from_utf16_lossy(&p.value(USERNAME));
            if name.trim().is_empty() {
                return Err("请输入校园网账号");
            }
            let change = if d.replace || d.id.is_none() {
                let utf = p.value(PASSWORD);
                if utf.is_empty() {
                    return Err("请输入密码");
                }
                let mut bytes = Zeroizing::new(Vec::with_capacity(utf.len() * 3));
                for c in char::decode_utf16(utf.iter().copied()) {
                    let mut buf = Zeroizing::new([0u8; 4]);
                    bytes.extend_from_slice(
                        c.map_err(|_| "密码包含无效字符")?
                            .encode_utf8(&mut *buf)
                            .as_bytes(),
                    );
                }
                PasswordChange::Replace(bytes)
            } else {
                PasswordChange::Keep
            };
            Ok(Command::Edit(d.id.clone(), name, change))
        }
    }
    fn click(&mut self, id: u16) {
        if self.pending.is_some() && !matches!(id, OPEN | EXIT | TOGGLE | CLEAR | BACK) {
            self.feedback = Some(("正在处理上一项操作", INK));
            return;
        }
        if matches!(id, SAVE | SELECT | DELETE)
            && let Some(p) = &self.prefs
        {
            p.show_password(false);
        }
        self.feedback = None;
        match id {
            OPEN => self.show_panel(),
            CONNECT if self.model.ready => match self.model.state {
                State::Connecting | State::Authenticated => self.submit(id, Command::Disconnect),
                _ if self.model.settings.selected().is_none() => self.open(ACCOUNTS),
                _ if self.model.selected().is_none() => self.open(NETWORK),
                _ if !self.model.driver => self.open(ADVANCED),
                _ => self.submit(id, Command::Connect),
            },
            SETTINGS | EDIT_IP | EDIT_NETWORK | EDIT_MANUAL => self.open(NETWORK),
            EDIT_ACCOUNT => self.open(ACCOUNTS),
            ALL => self.open(DIAGNOSTICS),
            TOGGLE => {
                self.expanded = !self.expanded;
                self.adjust()
            }
            CLEAR => self.logs.lines.clear(),
            GENERAL..=ABOUT if self.draft.page != id => self.page(id),
            BACK => {
                self.close_prefs();
                self.show_panel()
            }
            SAVE => match self.save() {
                Ok(c) => self.submit(id, c),
                Err(e) => self.feedback = Some((e, BAD)),
            },
            AUTO | MANUAL => self.draft.manual = id == MANUAL,
            KEEP | REPLACE => self.draft.replace = id == REPLACE,
            REVEAL => {
                if let Some(p) = &self.prefs {
                    p.show_password(!p.password_visible());
                }
            }
            ADAPTER => {
                self.draft.adapter = self
                    .prefs
                    .as_ref()
                    .and_then(|p| p.choice(id))
                    .and_then(|n| self.model.adapters.get(n))
                    .map(|a| a.id.clone())
            }
            ACCOUNT | ADD => {
                let idx = if id == ADD {
                    None
                } else {
                    self.prefs.as_ref().and_then(|p| p.choice(id))
                };
                self.reset_account();
                self.draft.id = idx
                    .and_then(|n| self.model.settings.accounts().get(n))
                    .map(|a| a.id().to_owned());
                self.draft.replace = false;
            }
            SELECT | DELETE => {
                if let (Some(key), Some(p)) = (self.draft.id.clone(), &self.prefs) {
                    if id == SELECT {
                        self.submit(id, Command::Select(key))
                    } else if unsafe {
                        MessageBoxW(
                            p.hwnd,
                            w!("删除所选账号及其保存的密码？"),
                            w!("JLink"),
                            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
                        )
                    } == IDYES
                    {
                        self.submit(id, Command::Delete(key))
                    }
                }
            }
            STARTUP => {
                let Some(prefs) = &self.prefs else { return };
                if matches!(self.model.startup, Startup::Other(_)) {
                    // SAFETY: modal confirmation belongs to our settings window.
                    if unsafe {
                        MessageBoxW(
                            prefs.hwnd,
                            w!("开机启动已指向另一处 JLink。改为登录 Windows 时启动当前程序？"),
                            w!("更改开机启动路径"),
                            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                        )
                    } != IDYES
                    {
                        return;
                    }
                }
                self.submit(id, Command::Startup(self.model.startup.clone()))
            }
            AUTOCONNECT => self.submit(id, Command::Auto(!self.model.settings.auto_connect)),
            REFRESH => self.submit(id, Command::Refresh),
            NPCAP => {
                // SAFETY: fixed HTTPS target. Only on an explicit user action.
                let rc = unsafe {
                    windows_sys::Win32::UI::Shell::ShellExecuteW(
                        self.main.hwnd,
                        w!("open"),
                        w!("https://npcap.com/"),
                        null(),
                        null(),
                        SW_SHOWNORMAL,
                    )
                };
                if rc as usize <= 32 {
                    self.feedback = Some(("无法打开浏览器，请访问 npcap.com", BAD))
                }
            }
            EXIT => unsafe { PostQuitMessage(0) },
            _ => (),
        }
    }
    fn event(&mut self, e: Event) -> bool {
        let main = self.main.hwnd;
        let prefs = self.prefs.as_ref().map_or(null_mut(), |w| w.hwnd);
        match e {
            Event::Click(h, id) if h == main || h == prefs => self.click(id),
            // Discard an old validation or success message as soon as a field
            // changes. Ignore notifications queued by clearing a deleted editor.
            Event::Edited(h, id, child)
                if h == prefs
                    && self.pending.is_none()
                    && self.prefs.as_ref().is_some_and(|p| p.id(id) == child) =>
            {
                return self.feedback.take().is_some();
            }
            Event::Deactivated(h) if h == prefs => {
                if let Some(p) = &self.prefs {
                    p.show_password(false);
                }
            }
            Event::Close(h) if h == main => {
                if self.tray_ok {
                    self.hide()
                } else {
                    self.click(EXIT)
                }
            }
            Event::Escape(h) if h == main => self.hide(),
            Event::Close(h) | Event::Escape(h) if h == prefs => self.close_prefs(),
            Event::Show => self.show_panel(),
            Event::External => {
                if self.tray_ok
                    && visible(main)
                    && unsafe { GetForegroundWindow() } != main
                    && unsafe { GetForegroundWindow() } != prefs
                {
                    self.hide()
                }
            }
            Event::Tray(WM_LBUTTONUP) => {
                if visible(main) {
                    self.hide()
                } else if self.hidden.is_none_or(|t| t.elapsed().as_millis() > 220) {
                    self.show_panel()
                }
            }
            Event::Tray(WM_RBUTTONUP) => {
                let id = self.tray.menu(self.model.state);
                self.click(id)
            }
            Event::Taskbar => {
                self.tray_ok = self.tray.sync(self.model.state, true)
                    || self.tray.sync(self.model.state, false);
                if !self.tray_ok {
                    self.show_panel()
                }
            }
            Event::Resize(h) if h == main || h == prefs => {
                if h == prefs
                    && !visible(h)
                    && let Some(p) = &self.prefs
                {
                    p.show_password(false);
                }
            }
            Event::Tick if self.timer => {
                self.render_panel();
                return false;
            }
            _ => return false,
        }
        true
    }
    fn messages(&mut self) -> Result<(), &'static str> {
        let mut msg = MSG::default();
        let mut dirty = true;
        loop {
            while let Ok(update) = self.client.updates.try_recv() {
                self.update(update);
                dirty = true
            }
            while let Some(e) = next() {
                dirty |= self.event(e)
            }
            if dirty {
                self.render();
                dirty = false;
            }
            // SAFETY: every HWND belongs to this UI thread. Keyboard handling
            // precedes dialog navigation so Escape is scoped to the active form.
            unsafe {
                match GetMessageW(&mut msg, null_mut(), 0, 0) {
                    0 => return Ok(()),
                    -1 => return Err("Windows 消息循环异常"),
                    _ => (),
                }
                if msg.message == WM_KEYDOWN {
                    let root = GetAncestor(msg.hwnd, GA_ROOT);
                    if msg.wParam == VK_ESCAPE as usize {
                        if !matches!(GetDlgCtrlID(msg.hwnd) as u16, ADAPTER | ACCOUNT)
                            || SendMessageW(msg.hwnd, CB_GETDROPPEDSTATE, 0, 0) == 0
                        {
                            self.event(Event::Escape(root));
                            dirty = true;
                            continue;
                        }
                    } else if msg.wParam == VK_RETURN as usize {
                        let id = GetDlgCtrlID(msg.hwnd) as u16;
                        if matches!(id, USERNAME | PASSWORD | IP) {
                            self.click(SAVE);
                            dirty = true;
                            continue;
                        }
                        if id != 0 && !matches!(id, ADAPTER | ACCOUNT | LOG) {
                            SendMessageW(msg.hwnd, BM_CLICK, 0, 0);
                            continue;
                        }
                    } else if msg.wParam == VK_TAB as usize && IsDialogMessageW(root, &msg) != 0 {
                        continue;
                    }
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
struct Instance(HANDLE);
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub fn run() -> Result<(), &'static str> {
    // SAFETY: one session-local mutex, released after the UI and worker exit.
    let _instance = unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = Instance(CreateMutexW(null(), 0, w!("Local\\JLink.Client.v1")));
        if instance.0.is_null() {
            return Err("无法检查已有实例");
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let prev = FindWindowW(PANEL_CLASS, null());
            if !prev.is_null() {
                PostMessageW(prev, RAISE, 0, 0);
            }
            return Ok(());
        }
        instance
    };
    register()?;
    let main = create(false)?;
    // Consume STARTUPINFO's initial show disposition before any tray restore.
    unsafe {
        ShowWindow(main.hwnd, SW_HIDE);
    }
    let hwnd = main.hwnd as usize;
    let mut tray = Tray::new(main.hwnd);
    let tray_ok = tray.sync(State::Disconnected, true);
    let client = Client::start(move || unsafe {
        PostMessageW(hwnd as HWND, UPDATE, 0, 0);
    })?;
    let mut ui = Ui {
        client,
        tray,
        main,
        prefs: None,
        model: Model::default(),
        draft: Draft::default(),
        expanded: true,
        logs: RunLog::default(),
        feedback: None,
        fatal: None,
        pending: None,
        timer: false,
        hidden: None,
        tray_ok,
    };
    ui.logs.record("JLink 已启动", INK);
    if !tray_ok {
        ui.logs.record("托盘不可用，Esc 最小化，关闭将退出", BAD)
    }
    if !tray_ok || !std::env::args_os().skip(1).any(|a| a == "--tray") {
        ui.show_panel()
    }
    ui.messages()
}
