use super::*;
use paint::{Style::*, *};
pub const CONNECT: u16 = 101;
pub const SETTINGS: u16 = 102;
pub const EDIT_ACCOUNT: u16 = 103;
pub const EDIT_NETWORK: u16 = 104;
pub const EDIT_IP: u16 = 105;
pub const EDIT_MANUAL: u16 = 106;
pub const TOGGLE: u16 = 107;
pub const CLEAR: u16 = 108;
pub const ALL: u16 = 109;
pub const LOG: u16 = 110;
pub const GENERAL: u16 = 201;
pub const ACCOUNTS: u16 = 202;
pub const NETWORK: u16 = 203;
pub const ADVANCED: u16 = 204;
pub const DIAGNOSTICS: u16 = 205;
pub const ABOUT: u16 = 206;
pub const BACK: u16 = 210;
pub const SAVE: u16 = 211;
pub const ADAPTER: u16 = 212;
pub const AUTO: u16 = 213;
pub const MANUAL: u16 = 214;
pub const IP: u16 = 215;
pub const ACCOUNT: u16 = 216;
pub const USERNAME: u16 = 217;
pub const PASSWORD: u16 = 218;
pub const ADD: u16 = 219;
pub const DELETE: u16 = 220;
pub const SELECT: u16 = 221;
pub const KEEP: u16 = 222;
pub const REPLACE: u16 = 223;
pub const STARTUP: u16 = 224;
pub const AUTOCONNECT: u16 = 225;
pub const REFRESH: u16 = 226;
pub const NPCAP: u16 = 227;
pub const REVEAL: u16 = 228;
pub const EXIT: u16 = 301;
pub const OPEN: u16 = 302;
const PAGES: [(&str, &str); 6] = [
    ("常规", "\u{e713}"),
    ("账号管理", "\u{e77b}"),
    ("网络设置", "\u{e774}"),
    ("高级设置", "\u{e9e9}"),
    ("诊断日志", "\u{e9d5}"),
    ("关于", "\u{e946}"),
];
pub fn state_name(state: State) -> &'static str {
    match state {
        State::Connecting => "连接中",
        State::Authenticated => "已连接",
        State::Failed(_) => "连接失败",
        State::Disconnected => "未连接",
    }
}
pub fn action(state: State) -> &'static str {
    match state {
        State::Connecting => "取消连接",
        State::Authenticated => "断开连接",
        State::Failed(_) => "重新连接",
        State::Disconnected => "连接校园网",
    }
}
fn ip(a: Option<&Adapter>) -> String {
    match a {
        Some(a) if !a.up => "已断开".into(),
        Some(a) => a
            .ipv4
            .map_or_else(|| "等待分配".into(), |ip| ip.to_string()),
        None => "—".into(),
    }
}
fn log(s: &mut Scene, b: [i32; 4], log: &VecDeque<Line>) {
    let [x, y, w, h] = b;
    if h < 32 {
        return;
    }
    s.rect(b, PAPER, LINE, 7);
    if log.is_empty() {
        s.text([x + 14, y + 3, w - 28, h - 6], "暂无运行记录", GRAY, 13)
    } else {
        s.widget(
            LOG,
            [x + 3, y + 4, w - 6, h - 8],
            "运行日志",
            Kind::Log(log.iter().cloned().collect()),
        )
    }
}
pub fn panel(ui: &Ui, w: i32, h: i32) -> Scene {
    let mut s = Scene::default();
    let m = &ui.model;
    let network = &m.settings.network;
    let pad = 17.max((w - 600) / 2);
    let width = w - 2 * pad;
    let right = w - pad;
    let (icon, accent, bg, detail) = match m.state {
        State::Disconnected => (
            "\u{e968}",
            BLUE,
            0xe0ebfa,
            if let Some(e) = ui.fatal {
                e
            } else if !m.ready {
                "正在读取本机设置…"
            } else if m.settings.selected().is_none() {
                "请先添加或选择校园网账号"
            } else if m.selected().is_none() {
                "请选择认证网卡"
            } else if !m.driver {
                "未检测到 Npcap，请查看高级设置"
            } else if let Err(e) = network.endpoint(&m.adapters) {
                e.message()
            } else {
                "网卡已就绪，可以连接校园网"
            },
        ),
        State::Connecting => ("\u{e895}", BLUE, 0xe0ebfa, "正在进行校园网认证…"),
        State::Failed(e) => ("\u{e783}", BAD, 0xfbe5e8, e.message()),
        State::Authenticated => (
            "\u{e73e}",
            GOOD,
            0xe0efeb,
            "校园网认证成功，外网检测详见日志",
        ),
    };
    let dense = (h < 430 && ui.expanded) || (network.manual_ip.is_some() && h < 360);
    let head = if dense { 64 } else { 78 };
    s.rect([pad, 9, width, head], CARD, CARD, 9);
    let y = 9 + (head - 48) / 2;
    s.rect([pad + 15, y, 48, 48], bg, bg, 24);
    s.glyph([pad + 15, y, 48, 48], icon, accent, 22);
    s.text(
        [pad + 77, y - 1, width - 85, 28],
        state_name(m.state),
        INK,
        21,
    );
    s.text(
        [pad + 77, y + 26, width - 84, 22],
        detail,
        if m.state == State::Disconnected && ui.fatal.is_none() {
            GRAY
        } else {
            accent
        },
        12,
    );
    let row_h = if dense { 27 } else { 33 };
    let mut y = head + 18;
    let mut row = |glyph: &str, label: &str, value: String, id: u16| {
        s.glyph([pad, y, 16, row_h], glyph, GRAY, 13);
        s.text([pad + 24, y, 67, row_h], label, GRAY, 13);
        s.right(
            [
                pad + 91,
                y,
                width - 91 - if id == 0 { 0 } else { 34 },
                row_h,
            ],
            value,
        );
        if id != 0 {
            s.button(
                id,
                [right - 28, y + (row_h - 26) / 2, 28, 26],
                &format!("编辑{label}"),
                "\u{e70f}",
                Edit,
            );
        }
        y += row_h;
    };
    row(
        "\u{e77b}",
        "账号",
        m.settings
            .selected()
            .map_or("未选择", |a| &a.username)
            .to_owned(),
        EDIT_ACCOUNT,
    );
    row(
        "\u{e7f4}",
        "网卡",
        m.selected()
            .map_or(
                if network.adapter.is_some() {
                    "找不到已选网卡"
                } else {
                    "未选择"
                },
                |a| &a.name,
            )
            .to_owned(),
        EDIT_NETWORK,
    );
    row("\u{e774}", "实际 IPv4", ip(m.selected()), EDIT_IP);
    if let Some(v) = network.manual_ip {
        let label = if m.active_network.as_ref().is_some_and(|old| old != network) {
            "下次认证"
        } else {
            "认证 IP"
        };
        row("\u{e774}", label, v.to_string(), EDIT_MANUAL)
    }
    let duration = m.since.map_or_else(
        || "—".into(),
        |t| {
            let n = t.elapsed().as_secs();
            format!("{:02}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
        },
    );
    row("\u{e823}", "连接时长", duration, 0);
    y += 8;
    let waiting = ui.pending == Some(CONNECT);
    s.button(
        CONNECT,
        [pad, y, width - 92, 36],
        if waiting {
            "正在处理…"
        } else {
            action(m.state)
        },
        "",
        if matches!(m.state, State::Authenticated | State::Connecting) {
            Outline
        } else {
            Primary
        },
    );
    s.enable(CONNECT, m.ready && ui.pending.is_none());
    s.button(
        SETTINGS,
        [right - 81, y, 81, 36],
        "设置",
        "\u{e713}",
        Outline,
    );
    y += 49;
    s.rect([0, y, w, h - y], CARD, CARD, 0);
    s.rect([0, y, w, 1], LINE, LINE, 0);
    s.button(
        TOGGLE,
        [pad - 3, y + 4, 98, 32],
        "运行日志",
        if ui.expanded { "\u{e70e}" } else { "\u{e70d}" },
        Quiet,
    );
    if ui.expanded {
        s.button(
            CLEAR,
            [right - 128, y + 4, 62, 32],
            "清空",
            "\u{e74d}",
            Quiet,
        );
        s.button(ALL, [right - 62, y + 4, 62, 32], "查看全部", "", Flat);
        log(&mut s, [pad, y + 40, width, h - y - 54], &ui.logs.lines);
    } else {
        s.button(ALL, [right - 65, y + 4, 65, 32], "查看全部", "", Flat);
    }
    s
}
fn entry(s: &mut Scene, id: u16, x: i32, y: i32, width: i32, value: &str) {
    s.rect([x, y, width, 38], WHITE, LINE, 7);
    s.widget(
        id,
        [x + 11, y + 8, width - 22, 22],
        value,
        Kind::Text(id == PASSWORD),
    );
}
fn segment(s: &mut Scene, b: [i32; 3], left: (u16, &str), right: (u16, &str), second: bool) {
    let [x, y, w] = b;
    s.rect([x, y, w, 40], CARD, CARD, 7);
    for (i, (id, caption)) in [left, right].into_iter().enumerate() {
        let on = (i == 1) == second;
        s.button(
            id,
            [x + 3 + i as i32 * w / 2, y + 3, w / 2 - 6, 34],
            caption,
            if on { "\u{e73e}" } else { "" },
            Choice(on),
        )
    }
}
pub fn settings(ui: &Ui, w: i32, h: i32) -> Scene {
    let mut s = Scene::default();
    let m = &ui.model;
    let d = &ui.draft;
    let side = if w < 515 { 114 } else { 128 };
    let x = side + 18;
    let width = (w - x - 18).min(640);
    let right = x + width;
    s.rect([0, 0, side, h], CARD, CARD, 0);
    for (i, (label, icon)) in PAGES.iter().enumerate() {
        let id = GENERAL + i as u16;
        s.button(
            id,
            [8, 12 + i as i32 * 44, side - 16, 40],
            label,
            icon,
            Nav(d.page == id),
        );
    }
    s.text(
        [x, 15, width, 32],
        PAGES[(d.page - GENERAL) as usize].0,
        INK,
        20,
    );
    let save = matches!(d.page, ACCOUNTS | NETWORK);
    let foot = h - 64;
    match d.page {
        NETWORK => {
            s.text([x, 54, width, 25], "认证网卡（仅显示物理网卡）", INK, 13);
            let a = m
                .adapters
                .iter()
                .find(|a| Some(&a.id) == d.adapter.as_ref());
            let idx = m
                .adapters
                .iter()
                .position(|a| Some(&a.id) == d.adapter.as_ref());
            let items = m
                .adapters
                .iter()
                .map(|a| {
                    format!(
                        "{}    ·    {}",
                        a.name,
                        if a.up { "已连接" } else { "已断开" }
                    )
                })
                .collect();
            s.widget(ADAPTER, [x, 84, width, 232], "", Kind::Combo(items, idx));
            s.rect([x, 123, width, 39], CARD, CARD, 7);
            s.glyph([x + 10, 123, 20, 39], "\u{e774}", GRAY, 14);
            s.text([x + 35, 123, 95, 39], "实际 IPv4", INK, 13);
            let actual = if d.adapter.is_some() && a.is_none() {
                "网卡暂不可用".into()
            } else {
                ip(a)
            };
            s.right([x + 126, 123, width - 139, 39], actual);
            s.text([x, 168, width, 25], "认证 IP", INK, 13);
            segment(
                &mut s,
                [x, 196, width],
                (AUTO, "自动获取"),
                (MANUAL, "手动指定"),
                d.manual,
            );
            if d.manual {
                entry(
                    &mut s,
                    IP,
                    x,
                    248,
                    width,
                    &m.settings
                        .network
                        .manual_ip
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                );
                s.text(
                    [x, 292, width, 24],
                    "下次认证时使用，不会更改系统网络设置。",
                    GRAY,
                    12,
                );
            } else {
                s.text(
                    [x, 243, width, 24],
                    "跟随网卡地址更新，无需重填账号和密码。",
                    GRAY,
                    12,
                );
            }
        }
        ACCOUNTS => {
            let list = m.settings.accounts();
            let idx = list.iter().position(|a| Some(a.id()) == d.id.as_deref());
            s.text([x, 51, width, 25], "已保存的账号", INK, 13);
            let items = list
                .iter()
                .map(|a| {
                    if Some(a) == m.settings.selected() {
                        format!("{}    ·    当前", a.username)
                    } else {
                        a.username.clone()
                    }
                })
                .collect();
            s.widget(
                ACCOUNT,
                [x, 80, width - 79, 210],
                "",
                Kind::Combo(items, idx),
            );
            s.button(ADD, [right - 70, 76, 70, 32], "添加", "\u{e710}", Outline);
            s.text([x, 116, width, 24], "校园网账号", INK, 13);
            entry(
                &mut s,
                USERNAME,
                x,
                142,
                width,
                idx.map_or("", |n| &list[n].username),
            );
            let new = d.id.is_none();
            if !new {
                segment(
                    &mut s,
                    [x, 192, width],
                    (KEEP, "保留原密码"),
                    (REPLACE, "修改密码"),
                    d.replace,
                );
            } else {
                s.text([x, 194, width, 30], "密码", INK, 13)
            }
            if d.replace || new {
                entry(&mut s, PASSWORD, x, 240, width - 92, "");
                let revealed = ui.prefs.as_ref().is_some_and(Surface::password_visible);
                s.button(
                    REVEAL,
                    [right - 84, 240, 84, 38],
                    if revealed {
                        "隐藏密码"
                    } else {
                        "显示密码"
                    },
                    "",
                    Outline,
                );
                s.enable(REVEAL, ui.pending.is_none());
            } else {
                s.text(
                    [x, 240, width, 30],
                    "保留 Windows 凭据管理器中的密码。",
                    GRAY,
                    13,
                )
            }
            if !new {
                s.button(DELETE, [x, 290, 70, 31], "删除", "\u{e74d}", Outline);
                let current = idx.is_some_and(|n| Some(&list[n]) == m.settings.selected());
                s.button(
                    SELECT,
                    [x + 80, 290, 119, 31],
                    if current {
                        "当前使用中"
                    } else {
                        "设为当前账号"
                    },
                    "",
                    Outline,
                );
                s.enable(SELECT, !current && ui.pending.is_none());
            }
        }
        GENERAL => {
            let (startup_label, startup_hint) = match m.startup {
                Startup::Off => ("已关闭", "开启后，登录 Windows 时启动当前程序。"),
                Startup::Current => ("已开启", "登录 Windows 时从当前位置启动到托盘。"),
                Startup::Other(_) => ("改用此处", "开机启动已指向另一处 JLink。"),
                Startup::Blocked => ("不可用", "同名启动项被占用或不可读，已保留原值。"),
            };
            for (id, y, on, label, title, hint) in [
                (
                    STARTUP,
                    66,
                    m.startup == Startup::Current,
                    startup_label,
                    "开机启动",
                    startup_hint,
                ),
                (
                    AUTOCONNECT,
                    159,
                    m.settings.auto_connect,
                    if m.settings.auto_connect {
                        "已开启"
                    } else {
                        "已关闭"
                    },
                    "启动后自动连接",
                    "使用当前账号和网卡尝试一次认证。",
                ),
            ] {
                s.rect([x, y, width, 81], CARD, CARD, 8);
                s.text([x + 13, y + 8, width - 115, 30], title, INK, 14);
                s.text([x + 13, y + 41, width - 20, 28], hint, GRAY, 12);
                s.button(
                    id,
                    [right - 86, y + 8, 76, 31],
                    label,
                    "",
                    if on { Primary } else { Outline },
                );
                s.enable(
                    id,
                    m.ready
                        && ui.pending.is_none()
                        && (id != STARTUP || m.startup != Startup::Blocked),
                );
            }
        }
        ADVANCED => {
            s.text([x, 61, width, 26], "网络驱动", GRAY, 13);
            s.text(
                [x, 91, width, 29],
                if m.driver {
                    "已找到 Npcap 组件"
                } else {
                    "未找到 64 位 Npcap"
                },
                if m.driver { GOOD } else { BAD },
                15,
            );
            s.button(REFRESH, [x, 133, 100, 34], "刷新状态", "\u{e72c}", Outline);
            s.button(
                NPCAP,
                [x + 110, 133, 129, 34],
                "Npcap 官网",
                "\u{e8a7}",
                Outline,
            );
            s.text([x, 190, width, 29], "连接策略", INK, 15);
            s.text(
                [x, 225, width, 25],
                "单次认证等待 10 秒，失败后手动重试。",
                GRAY,
                13,
            );
            s.text(
                [x, 252, width, 25],
                "所选网卡断开或认证地址变化后提示重连。",
                GRAY,
                13,
            );
        }
        DIAGNOSTICS => {
            s.text(
                [x, 50, width - 80, 32],
                "最近 500 条，仅保留在内存中",
                GRAY,
                12,
            );
            s.button(CLEAR, [right - 75, 49, 75, 31], "清空", "\u{e74d}", Outline);
            log(&mut s, [x, 91, width, foot - 103], &ui.logs.lines);
        }
        ABOUT => {
            s.text(
                [x, 70, width, 39],
                format!("JLink   {}", env!("CARGO_PKG_VERSION")),
                BLUE,
                21,
            );
            s.text(
                [x, 118, width, 25],
                "Windows 校园网客户端 · 预览版",
                INK,
                14,
            );
            s.text(
                [x, 161, width, 25],
                "已适配暨南大学有线网的认证响应。",
                GRAY,
                13,
            );
            s.text(
                [x, 188, width, 25],
                "认证成功后会短暂 Ping baidu.com。",
                GRAY,
                13,
            );
            s.text([x, 215, width, 25], "Windows 10 未经实际验证。", GRAY, 13);
        }
        _ => (),
    }
    s.rect([x, foot, width, 1], LINE, LINE, 0);
    if let Some((text, color)) = ui.feedback {
        s.text([x, foot - 29, width, 25], text, color, 12)
    }
    s.button(
        BACK,
        [right - if save { 169 } else { 82 }, foot + 14, 82, 35],
        "返回面板",
        "",
        Outline,
    );
    if save {
        s.button(
            SAVE,
            [right - 79, foot + 14, 79, 35],
            if ui.pending == Some(SAVE) {
                "保存中…"
            } else {
                "保存"
            },
            "",
            Primary,
        );
        s.enable(SAVE, m.ready && ui.pending.is_none());
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::Report;

    #[test]
    fn ping_results_are_shared_bounded_and_clearable_in_native_lists() {
        let mut events = RunLog::default();
        for _ in 0..500 {
            events.record("旧记录", INK);
        }
        events.ping(Report::TimedOut);
        events.ping(Report::Replies {
            received: 5,
            sum_ms: 250,
        });
        assert_eq!(events.lines.len(), 500);
        assert_eq!(events.lines[498].color, INK);
        assert_eq!(events.lines[499].color, GOOD);
        let expected = format!(
            "{}  外网可达  5/5  丢包 0%  平均 50 ms",
            events.lines[499].time
        );

        // Use two private hidden parents, without an application instance,
        // tray registration, profile, access to the user's controls or traffic.
        let mut lists = [364, 380].map(|width| {
            // SAFETY: the test thread owns the parent until Surface::drop.
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    w!("STATIC"),
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    500,
                    500,
                    null_mut(),
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                )
            };
            assert!(!hwnd.is_null());
            let mut surface = Surface::new(hwnd);
            let mut scene = Scene::default();
            log(&mut scene, [0, 0, width, 150], &events.lines);
            surface.sync(scene, 96);
            let list = surface.id(LOG);
            assert!(!list.is_null());
            // SAFETY: synchronous reads from our own list. Query the UTF-16
            // character count and allocate space for the terminating NUL.
            unsafe {
                assert_eq!(SendMessageW(list, LB_GETCOUNT, 0, 0), 500);
                let len = SendMessageW(list, LB_GETTEXTLEN, 499, 0);
                assert!((1..128).contains(&len));
                let mut buf = vec![0u16; len as usize + 1];
                let copied = SendMessageW(list, LB_GETTEXT, 499, buf.as_mut_ptr() as isize);
                assert_eq!(copied, len);
                assert_eq!(String::from_utf16_lossy(&buf[..len as usize]), expected);
            }
            surface
        });
        events.lines.clear();
        for surface in &mut lists {
            let mut scene = Scene::default();
            log(&mut scene, [0, 0, 364, 150], &events.lines);
            surface.sync(scene, 96);
            assert!(surface.id(LOG).is_null());
        }
    }
}
