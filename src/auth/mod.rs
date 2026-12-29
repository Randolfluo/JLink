//! Connection policy and protocol, independent of the UI and device driver.
pub mod exchange;
use crate::{
    accounts::Network,
    network::{Adapter, usable},
};
use std::net::Ipv4Addr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    NoAdapter,
    LinkDown,
    NoAddress,
    Rejected,
    Timeout,
    DriverUnavailable,
    AddressChanged,
    Credentials,
    Unsupported,
    Algorithm,
}
impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoAdapter => "请选择可用网卡",
            Self::LinkDown => "所选网卡已断开，请检查网络连接",
            Self::NoAddress => "暂未获得可用的 IPv4 地址",
            Self::Rejected => "认证未通过，请检查校园网账号设置",
            Self::Timeout => "认证超时，请检查所选网卡后重试",
            Self::DriverUnavailable => "无法打开网络驱动，请检查 Npcap 和访问权限",
            Self::Credentials => "请添加或选择账号，并检查已保存的密码",
            Self::Unsupported => "该网卡不支持以太网认证",
            Self::Algorithm => "系统不支持当前认证方法",
            Self::AddressChanged => "网卡地址已变化，请重新连接",
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub adapter: String,
    pub ip: Ipv4Addr,
}
impl Network {
    pub fn endpoint(&self, adapters: &[Adapter]) -> Result<Endpoint, Failure> {
        let a = adapters
            .iter()
            .find(|a| Some(&a.id) == self.adapter.as_ref())
            .ok_or(Failure::NoAdapter)?;
        if !a.up {
            return Err(Failure::LinkDown);
        }
        let ip = self
            .manual_ip
            .or(a.ipv4)
            .filter(|v| usable(*v))
            .ok_or(Failure::NoAddress)?;
        Ok(Endpoint {
            adapter: a.id.clone(),
            ip,
        })
    }
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum State {
    #[default]
    Disconnected,
    Connecting,
    Authenticated,
    Failed(Failure),
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Reachability {
    #[default]
    Unknown,
    Reachable,
    Unreachable,
}
#[derive(Default)]
pub struct Session {
    state: State,
    generation: u64,
    active: Option<Endpoint>,
    reachability: Reachability,
}
impl Session {
    pub fn state(&self) -> State {
        self.state
    }
    pub fn reachability(&self) -> Reachability {
        self.reachability
    }
    pub fn begin(&mut self, target: Result<Endpoint, Failure>) -> Option<u64> {
        if self.active.is_some() {
            return None;
        }
        self.reachability = Reachability::Unknown;
        match target {
            Err(e) => {
                self.state = State::Failed(e);
                None
            }
            Ok(endpoint) => {
                self.generation = self.generation.wrapping_add(1);
                self.active = Some(endpoint);
                self.state = State::Connecting;
                Some(self.generation)
            }
        }
    }
    pub fn result(&mut self, id: u64, result: Result<(), Failure>) {
        if self.generation != id || self.state != State::Connecting {
            return;
        }
        match result {
            Ok(()) => self.state = State::Authenticated,
            Err(e) => self.end(State::Failed(e)),
        }
    }
    pub fn connection_lost(&mut self, id: u64, error: Failure) {
        if self.generation == id && self.active.is_some() {
            self.end(State::Failed(error));
        }
    }
    pub fn observed(&mut self, id: u64, value: Reachability) {
        if self.generation == id && self.state == State::Authenticated {
            self.reachability = value;
        }
    }
    /// The caller stops the transport for the returned generation.
    /// Never start an authentication attempt in response to a system event.
    pub fn refresh(&mut self, target: Result<Endpoint, Failure>) -> Option<u64> {
        let old = self.active.as_ref()?;
        let error = match target {
            Ok(new) if &new == old => return None,
            Ok(_) => Failure::AddressChanged,
            Err(e) => e,
        };
        self.end(State::Failed(error));
        Some(self.generation)
    }
    fn end(&mut self, state: State) {
        self.state = state;
        self.active = None;
        self.reachability = Reachability::Unknown;
    }
    pub fn disconnect(&mut self) -> Option<u64> {
        let cancel = self.active.is_some().then_some(self.generation);
        self.end(State::Disconnected);
        cancel
    }
}
