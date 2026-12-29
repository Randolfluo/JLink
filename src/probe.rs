//! A single post-authentication IPv4 check. No account data, persistence or retry loop.
use jlink::{auth::Reachability, network::usable};
use std::{
    net::{Ipv4Addr, SocketAddr, ToSocketAddrs},
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{GetLastError, HANDLE, INVALID_HANDLE_VALUE},
    NetworkManagement::IpHelper::*,
};

const COUNT: u32 = 5;
const INTERVAL: Duration = Duration::from_millis(250);
const TIMEOUT_MS: u32 = 1000;
const BUDGET: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    Replies { received: u32, sum_ms: u64 },
    NoAddress,
    AddressChanged,
    Dns,
    TimedOut,
    Unavailable,
}
impl Report {
    pub fn reachability(self) -> Reachability {
        // Silence or an ICMP error cannot establish that the Internet is down.
        match self {
            Self::Replies { received: 1.., .. } => Reachability::Reachable,
            _ => Reachability::Unknown,
        }
    }

    pub fn message(self) -> String {
        match self {
            Self::Replies { received: 0, .. } => format!("0/{COUNT} 回复，丢包 100%，外网未确认"),
            Self::Replies { received, sum_ms } => {
                let loss = 100 * (COUNT - received) / COUNT;
                let n = u64::from(received);
                let avg = (sum_ms + n / 2) / n;
                format!("外网可达  {received}/{COUNT}  丢包 {loss}%  平均 {avg} ms")
            }
            Self::NoAddress => "无实际 IPv4，已跳过外网检测".into(),
            Self::AddressChanged => "实际 IPv4 已变，已取消外网检测".into(),
            Self::Dns => "baidu.com 解析失败，外网未确认".into(),
            Self::TimedOut => "外网检测超时，未确认可达性".into(),
            Self::Unavailable => "无法完成 Ping，外网未确认".into(),
        }
    }
}

/// Owned by exactly one authenticated session. Dropping it closes both channels.
/// A resolver or in-flight ICMP call can then return without touching the next session.
pub struct Pending {
    pub deadline: Instant,
    source: Ipv4Addr,
    result: Receiver<Report>,
    _cancel: Sender<()>,
}
impl Pending {
    pub fn start(
        source: Option<Ipv4Addr>,
        notify: impl FnOnce() + Send + 'static,
    ) -> Result<Self, Report> {
        let source = source.filter(|ip| usable(*ip)).ok_or(Report::NoAddress)?;
        let (cancel, stop) = mpsc::channel();
        let (send, result) = mpsc::channel();
        let deadline = Instant::now() + BUDGET;
        thread::Builder::new()
            .name("jlink-ping".into())
            .spawn(move || {
                let report = check(source, &stop, deadline);
                if send.send(report).is_ok() {
                    notify();
                }
            })
            .map_err(|_| Report::Unavailable)?;
        Ok(Self {
            deadline,
            source,
            result,
            _cancel: cancel,
        })
    }

    pub fn poll(&self, current: Option<Ipv4Addr>, now: Instant) -> Option<Report> {
        if current != Some(self.source) {
            return Some(Report::AddressChanged);
        }
        if now >= self.deadline {
            return Some(Report::TimedOut);
        }
        match self.result.try_recv() {
            Ok(report) => Some(report),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Report::Unavailable),
        }
    }
}

fn check(source: Ipv4Addr, stop: &Receiver<()>, deadline: Instant) -> Report {
    // Give the access switch a moment to enable traffic before the DNS lookup.
    let wait = || matches!(stop.recv_timeout(INTERVAL), Err(RecvTimeoutError::Timeout));
    if !wait() {
        return Report::Unavailable;
    }
    let Some(target) = ("baidu.com", 0)
        .to_socket_addrs()
        .ok()
        .and_then(|mut addrs| {
            addrs.find_map(|addr| match addr {
                SocketAddr::V4(v4)
                    if usable(*v4.ip()) && !v4.ip().is_private() && *v4.ip() != source =>
                {
                    Some(*v4.ip())
                }
                _ => None,
            })
        })
    else {
        return Report::Dns;
    };
    // SAFETY: the synchronous call yields an owned ICMP handle or INVALID_HANDLE_VALUE.
    let raw = unsafe { IcmpCreateFile() };
    if raw == INVALID_HANDLE_VALUE || raw.is_null() {
        return Report::Unavailable;
    }
    let icmp = Icmp(raw);
    sample(|index| {
        if (index > 0 && !wait()) || !matches!(stop.try_recv(), Err(TryRecvError::Empty)) {
            return Err(Report::Unavailable);
        }
        if Instant::now() >= deadline {
            return Err(Report::TimedOut);
        }
        icmp.echo(source, target)
    })
}

fn sample(mut echo: impl FnMut(u32) -> Result<Option<u32>, Report>) -> Report {
    let mut received = 0;
    let mut sum_ms = 0;
    for i in 0..COUNT {
        match echo(i) {
            Ok(Some(ms)) => {
                received += 1;
                sum_ms += u64::from(ms);
            }
            Ok(None) => (),
            Err(reason) => return reason,
        }
    }
    Report::Replies { received, sum_ms }
}

struct Icmp(HANDLE);
impl Drop for Icmp {
    fn drop(&mut self) {
        // SAFETY: sole owner, no asynchronous I/O on this handle.
        unsafe {
            IcmpCloseHandle(self.0);
        }
    }
}

impl Icmp {
    fn echo(&self, source: Ipv4Addr, target: Ipv4Addr) -> Result<Option<u32>, Report> {
        let destination = u32::from_ne_bytes(target.octets());
        let payload = [0u8; 32];
        #[repr(C)]
        #[derive(Default)]
        struct Reply {
            header: ICMP_ECHO_REPLY,
            data: [u8; 32],
            error: [u8; 8],
        }
        let mut reply = Reply::default();
        // SAFETY: no event or APC, so buffers stay live for the entire operation.
        // Only the fixed address/status/RTT prefix is read. No returned pointers escape.
        let replies = unsafe {
            IcmpSendEcho2Ex(
                self.0,
                null_mut(),
                None,
                null(),
                u32::from_ne_bytes(source.octets()),
                destination,
                payload.as_ptr().cast(),
                payload.len() as u16,
                null(),
                (&raw mut reply).cast(),
                size_of::<Reply>() as u32,
                TIMEOUT_MS,
            )
        };
        if replies == 0 {
            // SAFETY: read the thread's error before any other system call.
            return match unsafe { GetLastError() } {
                IP_REQ_TIMED_OUT => Ok(None),
                _ => Err(Report::Unavailable),
            };
        }
        Ok(
            (reply.header.Status == IP_SUCCESS && reply.header.Address == destination)
                .then_some(reply.header.RoundTripTime),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_batch_uses_only_replies_for_rounded_latency() {
        let values = [Some(41), Some(64), Some(40), Some(40), Some(40)];
        let success = sample(|i| Ok(values[i as usize]));
        assert_eq!(success.message(), "外网可达  5/5  丢包 0%  平均 45 ms");
        assert_eq!(success.reachability(), Reachability::Reachable);
        let partial = sample(|i| Ok([None, Some(2), None, Some(3), None][i as usize]));
        assert_eq!(partial.message(), "外网可达  2/5  丢包 60%  平均 3 ms");
        assert_eq!(partial.reachability(), Reachability::Reachable);
    }

    #[test]
    fn no_echo_or_local_error_cannot_establish_an_outage() {
        let lost = sample(|_| Ok(None));
        assert_eq!(lost.message(), "0/5 回复，丢包 100%，外网未确认");
        let mut calls = 0;
        let error = sample(|_| {
            calls += 1;
            Err(Report::Unavailable)
        });
        assert_eq!(calls, 1);
        for report in [
            lost,
            error,
            Report::Dns,
            Report::NoAddress,
            Report::AddressChanged,
            Report::TimedOut,
        ] {
            assert_eq!(report.reachability(), Reachability::Unknown);
            assert!(!report.message().contains("认证失败"));
        }
        assert!(matches!(
            Pending::start(None, || panic!()),
            Err(Report::NoAddress)
        ));
    }

    #[test]
    fn changing_source_or_timing_out_discards_the_reply_and_cancels_the_job() {
        let source = Ipv4Addr::new(192, 0, 2, 4);
        let now = Instant::now();
        let (send, result) = mpsc::channel();
        let (cancel, stop) = mpsc::channel();
        let pending = Pending {
            deadline: now + BUDGET,
            source,
            result,
            _cancel: cancel,
        };
        assert_eq!(pending.poll(Some(source), now), None);
        let reply = Report::Replies {
            received: 5,
            sum_ms: 200,
        };
        send.send(reply).unwrap();
        assert_eq!(pending.poll(None, now), Some(Report::AddressChanged));
        assert_eq!(
            pending.poll(Some(Ipv4Addr::new(192, 0, 2, 5)), now),
            Some(Report::AddressChanged)
        );
        assert_eq!(
            pending.poll(Some(source), pending.deadline),
            Some(Report::TimedOut)
        );
        drop(pending);
        assert!(send.send(reply).is_err());
        assert_eq!(stop.try_recv(), Err(TryRecvError::Disconnected));
        // A cancelled worker returns before DNS or any ICMP system call.
        assert_eq!(check(source, &stop, now + BUDGET), Report::Unavailable);
    }
}
