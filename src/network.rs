//! Only read Windows IP Helper state. No sockets or changes to the host.
use std::{
    ffi::{CStr, c_void},
    io,
    net::Ipv4Addr,
    ptr::{null, null_mut},
    sync::mpsc::{Receiver, SyncSender, sync_channel},
};
use windows_sys::Win32::{
    Foundation::*,
    NetworkManagement::{
        IpHelper::*,
        Ndis::{IfOperStatusNotPresent, IfOperStatusUp, NdisPhysicalMediumBluetooth},
    },
    Networking::WinSock::*,
};

#[derive(Clone, PartialEq, Eq)]
pub struct Adapter {
    pub id: String,
    pub name: String,
    pub up: bool,
    pub ipv4: Option<Ipv4Addr>,
}

pub fn usable(ip: Ipv4Addr) -> bool {
    !ip.is_unspecified()
        && !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_multicast()
        && !ip.is_broadcast()
        && ip.octets()[0] != 0
        && ip.octets()[0] < 240
}
pub fn adapters() -> io::Result<Vec<Adapter>> {
    inspect(None).map(|(list, _)| list)
}

// Win32 SDK netioapi.h, MIB_IF_ROW2::InterfaceAndOperStatusFlags. The
// Windows bindings expose this byte as a bitfield without named accessors.
const HARDWARE: u8 = 1 << 0;
const FILTER: u8 = 1 << 1;
const ENDPOINT: u8 = 1 << 7;

fn physical_lan(row: &MIB_IF_ROW2) -> bool {
    let flags = row.InterfaceAndOperStatusFlags._bitfield;
    matches!(row.Type, IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211)
        && flags & (HARDWARE | FILTER | ENDPOINT) == HARDWARE
        && row.PhysicalMediumType != NdisPhysicalMediumBluetooth
        && row.OperStatus != IfOperStatusNotPresent
}

fn physical_interfaces() -> io::Result<Vec<u64>> {
    let mut table = null_mut();
    // SAFETY: IP Helper returns NumEntries consecutive rows on success. Copy
    // only local IDs while the buffer is live, then release it exactly once.
    unsafe {
        let status = GetIfTable2Ex(MibIfTableNormalWithoutStatistics, &mut table);
        if status != NO_ERROR {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let rows = std::slice::from_raw_parts(
            std::ptr::addr_of!((*table).Table).cast::<MIB_IF_ROW2>(),
            (*table).NumEntries as usize,
        );
        let ids = rows
            .iter()
            .filter(|row| physical_lan(row))
            .map(|row| row.InterfaceLuid.Value)
            .collect();
        FreeMibTable(table.cast());
        Ok(ids)
    }
}

/// Transient interface parameters, never serialized or logged.
#[derive(Default, Clone, Copy)]
pub struct Link {
    pub mac: [u8; 6],
    pub mask: [u8; 4],
    pub gateway: [u8; 4],
    pub dns: [u8; 4],
}
pub fn inspect(selected: Option<&str>) -> io::Result<(Vec<Adapter>, Option<Link>)> {
    // SAFETY: only used for nodes from the still-live IP Helper buffer.
    unsafe fn v4(sa: &windows_sys::Win32::Networking::WinSock::SOCKET_ADDRESS) -> [u8; 4] {
        unsafe {
            if !sa.lpSockaddr.is_null()
                && sa.iSockaddrLength >= size_of::<SOCKADDR_IN>() as i32
                && (*sa.lpSockaddr).sa_family == AF_INET
            {
                return (*sa.lpSockaddr.cast::<SOCKADDR_IN>())
                    .sin_addr
                    .S_un
                    .S_addr
                    .to_ne_bytes();
            }
        }
        [0; 4]
    }
    let mut link = None;
    let mut size = 15360u32;
    for _ in 0..4 {
        if size > 16 * 1024 * 1024 {
            break;
        }
        // Allocate aligned, owned storage for the complete linked list.
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let mut p: *mut IP_ADAPTER_ADDRESSES_LH = buf.as_mut_ptr().cast();
        // SAFETY: IP Helper initializes all nodes and strings inside buf on success.
        // No pointer escapes this scope. Restrict the address family before casting.
        unsafe {
            // Keep IPv4-bound adapters even if disconnected. INCLUDE_ALL_INTERFACES
            // also returns unrelated driver interfaces that cannot use IPv4.
            let result = GetAdaptersAddresses(
                AF_INET.into(),
                GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_INCLUDE_GATEWAYS,
                null(),
                p,
                &mut size,
            );
            match result {
                ERROR_BUFFER_OVERFLOW => continue,
                ERROR_NO_DATA => return Ok((Vec::new(), None)),
                NO_ERROR => (),
                e => return Err(io::Error::from_raw_os_error(e as i32)),
            }
            // Apply the same allow-list to both the selector and the link
            // used by authentication, including profiles saved by older builds.
            let physical = physical_interfaces()?;
            let mut list = Vec::new();
            while let Some(a) = p.as_ref() {
                p = a.Next;
                if a.AdapterName.is_null() || !physical.contains(&a.Luid.Value) {
                    continue;
                }
                let id = CStr::from_ptr(a.AdapterName.cast())
                    .to_string_lossy()
                    .into_owned();
                let mut name = id.clone();
                if !a.FriendlyName.is_null() {
                    let mut len = 0;
                    while *a.FriendlyName.add(len) != 0 {
                        len += 1;
                    }
                    name =
                        String::from_utf16_lossy(std::slice::from_raw_parts(a.FriendlyName, len));
                }
                let mut cur = a.FirstUnicastAddress;
                let mut ipv4 = None;
                let mut mask = [0; 4];
                while let Some(u) = cur.as_ref() {
                    cur = u.Next;
                    let sa = u.Address.lpSockaddr;
                    if u.DadState != IpDadStatePreferred
                        || sa.is_null()
                        || u.Address.iSockaddrLength < size_of::<SOCKADDR_IN>() as i32
                        || (*sa).sa_family != AF_INET
                    {
                        continue;
                    }
                    let addr = (*sa.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr;
                    let ip = Ipv4Addr::from(addr.to_ne_bytes());
                    if usable(ip) {
                        ipv4 = Some(ip);
                        mask = u32::MAX
                            .checked_shl(32 - u.OnLinkPrefixLength.min(32) as u32)
                            .unwrap_or(0)
                            .to_be_bytes();
                        break;
                    }
                }
                if selected == Some(id.as_str()) && a.PhysicalAddressLength == 6 {
                    let mut mac = [0; 6];
                    mac.copy_from_slice(&a.PhysicalAddress[..6]);
                    link = Some(Link {
                        mac,
                        mask,
                        gateway: a
                            .FirstGatewayAddress
                            .as_ref()
                            .map_or([0; 4], |g| v4(&g.Address)),
                        dns: a
                            .FirstDnsServerAddress
                            .as_ref()
                            .map_or([0; 4], |d| v4(&d.Address)),
                    });
                }
                list.push(Adapter {
                    id,
                    name,
                    up: a.OperStatus == IfOperStatusUp,
                    ipv4,
                });
            }
            return Ok((list, link));
        }
    }
    Err(io::Error::other("网卡列表变化过快，请刷新"))
}

// A bounded signal coalesces bursts. The consumer re-reads the selected adapter.
struct Signal {
    tx: SyncSender<()>,
    wake: Box<dyn Fn() + Send + Sync>,
}
unsafe fn signal(ctx: *const c_void) {
    // SAFETY: context lives until both cancellation calls have returned.
    let signal = unsafe { &*ctx.cast::<Signal>() };
    if signal.tx.try_send(()).is_ok() {
        (signal.wake)();
    }
}
unsafe extern "system" fn changed_ip(
    ctx: *const c_void,
    _: *const MIB_UNICASTIPADDRESS_ROW,
    _: MIB_NOTIFICATION_TYPE,
) {
    unsafe { signal(ctx) }
}
unsafe extern "system" fn changed_link(
    ctx: *const c_void,
    _: *const MIB_IPINTERFACE_ROW,
    _: MIB_NOTIFICATION_TYPE,
) {
    unsafe { signal(ctx) }
}
pub struct Watch {
    handles: [HANDLE; 2],
    ctx: *mut Signal,
    pub events: Receiver<()>,
}
impl Watch {
    pub fn start() -> io::Result<Self> {
        Self::with_wake(|| {})
    }
    pub fn with_wake(wake: impl Fn() + Send + Sync + 'static) -> io::Result<Self> {
        let (tx, events) = sync_channel(1);
        let mut s = Self {
            handles: [null_mut(); 2],
            ctx: Box::into_raw(Box::new(Signal {
                tx,
                wake: Box::new(wake),
            })),
            events,
        };
        // SAFETY: stable boxed sender, callbacks only signal. Drop cancels partial registration too.
        unsafe {
            let code = NotifyUnicastIpAddressChange(
                AF_INET,
                Some(changed_ip),
                s.ctx.cast(),
                false,
                &mut s.handles[0],
            );
            if code != NO_ERROR {
                return Err(io::Error::from_raw_os_error(code as i32));
            }
            let code = NotifyIpInterfaceChange(
                AF_INET,
                Some(changed_link),
                s.ctx.cast(),
                false,
                &mut s.handles[1],
            );
            if code != NO_ERROR {
                return Err(io::Error::from_raw_os_error(code as i32));
            }
        }
        Ok(s)
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: never called from a callback. If Windows cannot cancel, keep
        // the tiny sender alive rather than letting a late callback dereference freed memory.
        unsafe {
            let mut ok = true;
            for h in self.handles {
                if !h.is_null() {
                    ok &= CancelMibChangeNotify2(h) == NO_ERROR;
                }
            }
            if ok {
                drop(Box::from_raw(self.ctx));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusDown;

    fn interface(kind: u32, flags: u8) -> MIB_IF_ROW2 {
        MIB_IF_ROW2 {
            Type: kind,
            InterfaceAndOperStatusFlags: MIB_IF_ROW2_0 { _bitfield: flags },
            OperStatus: IfOperStatusUp,
            ..Default::default()
        }
    }

    #[test]
    fn unplugged_ethernet_and_physical_wifi_remain_selectable() {
        let mut wired = interface(IF_TYPE_ETHERNET_CSMACD, HARDWARE | (1 << 4));
        wired.OperStatus = IfOperStatusDown;
        assert!(physical_lan(&wired));
        assert!(physical_lan(&interface(IF_TYPE_IEEE80211, HARDWARE)));
        wired.OperStatus = IfOperStatusNotPresent;
        assert!(!physical_lan(&wired));
    }

    #[test]
    fn virtual_and_auxiliary_interfaces_are_not_authentication_candidates() {
        for kind in [IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211] {
            for flags in [0, 1 << 2, HARDWARE | FILTER, HARDWARE | ENDPOINT] {
                assert!(!physical_lan(&interface(kind, flags)));
            }
        }
        for kind in [IF_TYPE_TUNNEL, IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_PPP] {
            assert!(!physical_lan(&interface(kind, HARDWARE)));
        }
        let mut pan = interface(IF_TYPE_ETHERNET_CSMACD, HARDWARE);
        pan.PhysicalMediumType = NdisPhysicalMediumBluetooth;
        assert!(!physical_lan(&pan));
    }
}
