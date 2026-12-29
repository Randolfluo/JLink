//! One blocking worker owns configuration, credentials, IP Helper and Npcap.
//! The UI never receives secrets, raw packets or system error strings.
use crate::{
    driver::{self, Device},
    probe::{Pending, Report},
    startup,
};
use jlink::{
    accounts::{Network, PasswordChange, Profiles, Result, Saved, Settings},
    auth::{
        Failure, Session, State,
        exchange::{Action, Exchange},
    },
    network::{self, Adapter, Watch},
    vault::WindowsVault,
};
use std::{
    path::PathBuf,
    ptr::null,
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::*, System::Threading::*};
#[derive(Clone, Default)]
pub struct Model {
    pub settings: Settings,
    pub adapters: Vec<Adapter>,
    pub state: State,
    pub since: Option<Instant>,
    pub active_network: Option<Network>,
    pub startup: startup::Status,
    pub driver: bool,
    pub ready: bool,
}
impl Model {
    // A saved override is for the next login. IP notifications still
    // compare against the policy used to start the ongoing exchange.
    fn session_network(&self) -> &Network {
        self.active_network
            .as_ref()
            .unwrap_or(&self.settings.network)
    }
    /// Saving only an address must not depend on the adapter being plugged in.
    /// Changing adapters, however, requires a fresh, available selection.
    fn validate_network_change(&self, next: &Network) -> Result<()> {
        if next.adapter == self.settings.network.adapter {
            return Ok(());
        }
        if self.active_network.is_some() {
            return Err("切换网卡前请先断开，修改认证 IP 无需断开");
        }
        if !self
            .adapters
            .iter()
            .any(|a| Some(&a.id) == next.adapter.as_ref())
        {
            return Err("请选择可用网卡");
        }
        Ok(())
    }
    // A manual authentication override is not necessarily assigned to this PC.
    fn ping_source(&self) -> Option<std::net::Ipv4Addr> {
        self.selected().filter(|a| a.up).and_then(|a| a.ipv4)
    }
    pub fn selected(&self) -> Option<&Adapter> {
        self.adapters
            .iter()
            .find(|a| Some(&a.id) == self.settings.network.adapter.as_ref())
    }
}
pub enum Command {
    Edit(Option<String>, String, PasswordChange),
    Delete(String),
    Select(String),
    Network(Network),
    Startup(startup::Status),
    Auto(bool),
    Connect,
    Disconnect,
    Refresh,
    Exit,
}
pub enum Update {
    Message {
        model: Box<Model>,
        note: Result<&'static str>,
        ack: bool,
    },
    PingStarted,
    Ping(Report),
}
struct Wake(HANDLE);
// SAFETY: a kernel event allows concurrent SetEvent and Wait operations.
// Arc holds it open until every callback is cancelled and every sender dropped.
unsafe impl Send for Wake {}
unsafe impl Sync for Wake {}
impl Wake {
    fn signal(&self) {
        unsafe {
            SetEvent(self.0);
        }
    }
}
impl Drop for Wake {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub struct Client {
    tx: Sender<Command>,
    wake: Arc<Wake>,
    pub updates: Receiver<Update>,
    done: Receiver<()>,
}
impl Client {
    pub fn start(notify: impl Fn() + Send + 'static) -> Result<Self> {
        // SAFETY: unnamed auto-reset event, backend is the sole consumer.
        let handle = unsafe { CreateEventW(null(), 0, 0, null()) };
        if handle.is_null() {
            return Err("无法创建后台事件");
        }
        let wake = Arc::new(Wake(handle));
        let token = wake.clone();
        let (tx, rx) = mpsc::channel();
        let (out, updates) = mpsc::channel();
        let (finish, done) = mpsc::channel();
        thread::Builder::new()
            .name("jlink-worker".into())
            .spawn(move || {
                let emit = |message| {
                    if out.send(message).is_ok() {
                        notify()
                    }
                };
                let result = run(token, rx, &emit);
                if let Err(e) = result {
                    emit(Update::Message {
                        model: Box::default(),
                        note: Err(e),
                        ack: true,
                    })
                }
                let _ = finish.send(());
            })
            .map_err(|_| "无法启动工作线程")?;
        Ok(Self {
            tx,
            wake,
            updates,
            done,
        })
    }
    pub fn send(&self, c: Command) -> bool {
        if self.tx.send(c).is_err() {
            return false;
        }
        self.wake.signal();
        true
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.send(Command::Exit);
        // The message loop has already ended. Do not hang shutdown on a driver.
        let _ = self.done.recv_timeout(Duration::from_secs(3));
    }
}
struct Active {
    device: Device,
    exchange: Exchange,
    generation: u64,
    auth_deadline: Option<Instant>,
    ping: Option<Pending>,
}
struct Worker<'a> {
    profiles: Profiles<WindowsVault>,
    model: Model,
    session: Session,
    active: Option<Active>,
    wake: Arc<Wake>,
    emit: &'a dyn Fn(Update),
}
fn saved(s: Saved) -> &'static str {
    match s {
        Saved::Complete => "账号已保存",
        Saved::OldCredentialPendingRemoval => "配置已保存，旧凭据清理失败",
    }
}
impl Worker<'_> {
    fn post(&self, note: Result<&'static str>, ack: bool) {
        (self.emit)(Update::Message {
            model: Box::new(self.model.clone()),
            note,
            ack,
        });
    }
    fn stop(&mut self) {
        self.model.active_network = None;
        if let Some(mut a) = self.active.take() {
            drop(a.ping.take());
            let result = a.device.send(&a.exchange.logoff());
            if result.is_err() {
                self.post(Err("未能发送注销，已关闭本地会话"), false)
            }
        }
        self.model.since = None;
    }
    fn refresh(&mut self, explicit: bool) -> Result<&'static str> {
        self.model.driver = driver::installed();
        let list = network::adapters().map_err(|_| "无法读取网卡，请刷新")?;
        let before = self.model.selected().cloned();

        self.model.adapters = list;
        let target = self.model.session_network().endpoint(&self.model.adapters);
        if self.session.refresh(target).is_some() {
            self.stop();
            self.model.state = self.session.state();
            if let State::Failed(e) = self.model.state {
                return Err(e.message());
            }
        }
        Ok(if explicit {
            "已刷新网卡和驱动状态"
        } else if before.as_ref() != self.model.selected() {
            "所选网卡状态已更新"
        } else {
            ""
        })
    }
    fn connect(&mut self) -> Result<&'static str> {
        if self.active.is_some() {
            return Err("当前已有会话");
        }
        let prefs = self.profiles.settings();
        let outcome = (|| {
            let account = prefs.selected().ok_or(Failure::Credentials)?;
            let nic = prefs.network.adapter.as_deref().ok_or(Failure::NoAdapter)?;
            let (list, link) = network::inspect(Some(nic)).map_err(|_| Failure::NoAdapter)?;
            self.model.adapters = list;
            let endpoint = prefs.network.endpoint(&self.model.adapters)?;
            let link = link.ok_or(Failure::Unsupported)?;
            self.model.driver = driver::installed();
            if !self.model.driver {
                return Err(Failure::DriverUnavailable);
            }
            let secret = self
                .profiles
                .current_password()
                .map_err(|_| Failure::Credentials)?;
            let exchange = Exchange::new(link, endpoint.ip, account.username.clone(), secret)?;
            let device = Device::open(nic, link.mac)?;
            device.send(&exchange.start())?;
            Ok((endpoint, device, exchange))
        })();
        let (endpoint, device, exchange) = match outcome {
            Ok(v) => v,
            Err(e) => {
                self.session.begin(Err(e));
                return Err(e.message());
            }
        };
        let generation = self.session.begin(Ok(endpoint)).ok_or("已有认证请求")?;
        self.model.active_network = Some(prefs.network.clone());
        self.active = Some(Active {
            device,
            exchange,
            generation,
            auth_deadline: Some(Instant::now() + Duration::from_secs(10)),
            ping: None,
        });
        Ok("正在查找认证服务器…")
    }
    fn apply(&mut self, cmd: Command) -> Result<&'static str> {
        if self.active.is_some()
            && matches!(
                cmd,
                Command::Select(_) | Command::Delete(_) | Command::Edit(..)
            )
        {
            return Err("请先断开再修改账号或认证网络");
        }
        let p = &mut self.profiles;
        match cmd {
            Command::Edit(id, name, secret) => p.edit(id.as_deref(), &name, secret).map(saved),
            Command::Delete(id) => p.delete(&id).map(|s| {
                if s == Saved::Complete {
                    "账号已删除"
                } else {
                    saved(s)
                }
            }),
            Command::Select(id) => {
                p.select(&id)?;
                Ok("已切换账号")
            }
            Command::Network(n) => {
                self.model.validate_network_change(&n)?;
                let missing = !self
                    .model
                    .adapters
                    .iter()
                    .any(|a| Some(&a.id) == n.adapter.as_ref());
                p.update_network(n)?;
                Ok(if missing {
                    "已保存认证 IP 设置，连接前请确认网卡"
                } else if self.active.is_some() {
                    "已保存，下次连接时生效"
                } else {
                    "已保存，账号和密码未改动"
                })
            }
            Command::Auto(b) => {
                if b && (p.settings().selected().is_none()
                    || p.settings().network.adapter.is_none())
                {
                    return Err("请先设置账号和网卡");
                }
                p.auto_connect(b)?;
                Ok("已更新自动连接偏好")
            }
            Command::Startup(observed) => {
                let result = startup::change(&observed);
                self.model.startup = startup::status();
                result?;
                Ok("已更新当前用户启动项")
            }
            Command::Connect => self.connect(),
            Command::Disconnect => {
                self.stop();
                self.session.disconnect();
                Ok("已主动断开")
            }
            Command::Refresh => self.refresh(true),
            Command::Exit => Ok(""),
        }
    }
    fn handle(&mut self, cmd: Command) {
        let result = self.apply(cmd);
        self.model.settings = self.profiles.settings().clone();
        self.model.state = self.session.state();
        self.post(result, true);
    }
    fn fail(&mut self, e: Failure) {
        if let Some(a) = self.active.take() {
            self.model.active_network = None;
            self.session.connection_lost(a.generation, e);
            self.model.state = self.session.state();
            self.model.since = None;
            self.post(Err(e.message()), false);
        }
    }
    fn ping_report(&mut self, report: Report) {
        let Some(active) = &mut self.active else {
            return;
        };
        active.ping = None;
        self.session
            .observed(active.generation, report.reachability());
        (self.emit)(Update::Ping(report));
    }
    fn start_ping(&mut self) {
        let source = self.model.ping_source();
        let wake = self.wake.clone();
        let Some(active) = &mut self.active else {
            return;
        };
        match Pending::start(source, move || wake.signal()) {
            Ok(ping) => {
                active.ping = Some(ping);
                (self.emit)(Update::PingStarted);
            }
            Err(report) => self.ping_report(report),
        }
    }
    fn read(&mut self) -> std::result::Result<(), Failure> {
        for _ in 0..32 {
            let Some(a) = &mut self.active else { break };
            let Some(frame) = a.device.receive()? else {
                break;
            };
            let note = match a.exchange.receive(frame)? {
                Action::Ignore => continue,
                Action::Identity(f) => {
                    a.device.send(&f)?;
                    "已响应身份请求"
                }
                Action::Challenge(f) => {
                    a.device.send(&f)?;
                    "正在验证密码…"
                }
                Action::Accepted => {
                    self.session.result(a.generation, Ok(()));
                    self.model.state = self.session.state();
                    a.auth_deadline = None;
                    self.model.since = Some(Instant::now());
                    self.post(Ok("校园网认证成功"), false);
                    self.start_ping();
                    continue;
                }
            };
            self.post(Ok(note), false);
        }
        Ok(())
    }
}
fn run(wake: Arc<Wake>, rx: Receiver<Command>, emit: &dyn Fn(Update)) -> Result<()> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("无法定位用户目录")?)
        .join("JLink/settings.json");
    let profiles = Profiles::open(&path, WindowsVault)?;
    let model = Model {
        settings: profiles.settings().clone(),
        startup: startup::status(),
        ready: true,
        ..Default::default()
    };
    let mut worker = Worker {
        profiles,
        model,
        session: Session::default(),
        active: None,
        wake: wake.clone(),
        emit,
    };
    let token = wake.clone();
    let watch = Watch::with_wake(move || token.signal()).ok();
    let init = worker.refresh(true);
    worker.post(init, false);
    if watch.is_none() {
        worker.post(Err("无法订阅网卡变化，请在高级设置中刷新"), false)
    }
    if worker.model.settings.auto_connect {
        let result = worker.connect();
        worker.model.state = worker.session.state();
        worker.post(result, false);
    }
    loop {
        let mut events = [wake.0, std::ptr::null_mut()];
        let mut wait = INFINITE;
        let mut count = 1;
        if let Some(a) = &worker.active {
            events[1] = a.device.event;
            count = 2;
            // Re-evaluate both deadlines on WAIT_TIMEOUT. Only an
            // authentication timeout may fail the session.
            if let Some(t) = a.auth_deadline {
                let Some(left) = t.checked_duration_since(Instant::now()) else {
                    worker.fail(Failure::Timeout);
                    continue;
                };
                wait = left.as_millis() as u32 + 1;
            } else if let Some(ping) = &a.ping {
                let now = Instant::now();
                let source = worker.model.ping_source();
                if let Some(report) = ping.poll(source, now) {
                    worker.ping_report(report);
                    continue;
                }
                wait = ping.deadline.saturating_duration_since(now).as_millis() as u32 + 1;
            }
        }
        // SAFETY: all event owners live through the wait. Only this thread can
        // close the device. The UI never blocks and always wins over packet I/O.
        let reason = unsafe { WaitForMultipleObjects(count, events.as_ptr(), 0, wait) };
        if reason == WAIT_OBJECT_0 {
            for c in rx.try_iter() {
                if matches!(c, Command::Exit) {
                    worker.stop();
                    return Ok(());
                }
                worker.handle(c);
            }
            if watch.as_ref().is_some_and(|w| w.events.try_recv().is_ok()) {
                let previous = worker.model.adapters.clone();
                let note = worker.refresh(false);
                if note.is_err() || previous != worker.model.adapters {
                    worker.post(note, false)
                }
            }
        } else if reason == WAIT_OBJECT_0 + 1 {
            if let Err(e) = worker.read() {
                worker.fail(e)
            }
        } else if reason != WAIT_TIMEOUT {
            worker.stop();
            return Err("等待系统事件失败，请重新启动");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_can_be_saved_before_plugging_in_but_never_authenticates_alone() {
        let mut m = Model::default();
        for adapter in [None, Some("missing".to_owned())] {
            m.settings.network.adapter = adapter.clone();
            let mut next = Network {
                adapter,
                manual_ip: Some("192.0.2.87".parse().unwrap()),
            };
            assert!(m.validate_network_change(&next).is_ok());
            assert!(matches!(
                next.endpoint(&m.adapters),
                Err(Failure::NoAdapter)
            ));
            next.adapter = Some("stale".into());
            assert!(m.validate_network_change(&next).is_err());
        }
    }
    #[test]
    fn filtered_saved_interface_cannot_redirect_authentication() {
        let mut model = Model::default();
        model.settings.network.adapter = Some("previous-virtual".into());
        model.settings.network.manual_ip = Some("192.0.2.13".parse().unwrap());
        model.adapters.push(Adapter {
            id: "wired".into(),
            name: "test".into(),
            up: true,
            ipv4: Some("192.0.2.14".parse().unwrap()),
        });
        assert!(model.selected().is_none());
        let mut config = model.settings.network.clone();
        assert!(matches!(
            config.endpoint(&model.adapters),
            Err(Failure::NoAdapter)
        ));
        config.manual_ip = None;
        assert!(model.validate_network_change(&config).is_ok());
        config.adapter = Some("wired".into());
        assert!(model.validate_network_change(&config).is_ok());
        assert!(config.endpoint(&model.adapters).is_ok());
    }

    #[test]
    fn active_session_allows_a_new_ip_but_never_silently_changes_adapter() {
        let mut m = Model::default();
        m.settings.network.adapter = Some("wired".into());
        m.active_network = Some(m.settings.network.clone());
        m.adapters.push(Adapter {
            id: "other".into(),
            name: "test".into(),
            up: true,
            ipv4: None,
        });
        let mut next = m.settings.network.clone();
        next.manual_ip = Some("192.0.2.88".parse().unwrap());
        assert!(m.validate_network_change(&next).is_ok());
        next.adapter = Some("other".into());
        assert!(m.validate_network_change(&next).is_err());
        m.active_network = None;
        assert!(m.validate_network_change(&next).is_ok());
    }
    #[test]
    fn ping_uses_only_selected_actual_ipv4_even_with_manual_override() {
        let mut model = Model::default();
        model.settings.network.adapter = Some("wired".into());
        model.settings.network.manual_ip = Some("192.0.2.50".parse().unwrap());
        model.adapters.push(Adapter {
            id: "other".into(),
            name: "other".into(),
            up: true,
            ipv4: Some("192.0.2.10".parse().unwrap()),
        });
        assert_eq!(model.ping_source(), None);
        model.adapters.push(Adapter {
            id: "wired".into(),
            name: "wired".into(),
            up: true,
            ipv4: None,
        });
        assert!(model.settings.network.endpoint(&model.adapters).is_ok());
        assert_eq!(model.ping_source(), None);
        let actual = "192.0.2.11".parse().unwrap();
        model.adapters[1].ipv4 = Some(actual);
        assert_eq!(model.ping_source(), Some(actual));
        model.adapters[1].up = false;
        assert_eq!(model.ping_source(), None);
    }
    #[test]
    fn pending_override_does_not_retarget_current_session() {
        let mut m = Model::default();
        m.settings.network = Network {
            adapter: Some("fixture".into()),
            manual_ip: None,
        };
        m.active_network = Some(m.settings.network.clone());
        m.settings.network.manual_ip = Some("192.0.2.88".parse().unwrap());
        assert!(m.session_network().manual_ip.is_none());
        m.active_network = None;
        assert_eq!(m.session_network().manual_ip, m.settings.network.manual_ip);
    }
}
