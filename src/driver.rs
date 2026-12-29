//! Only the selected interface, non-promiscuous EAPOL and an event wait.
//! Never load a packet library from the working directory or PATH.
use jlink::auth::Failure::{self, DriverUnavailable};
use std::{
    ffi::{CString, c_void},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::*, SystemInformation::GetSystemDirectoryW},
};

fn library() -> Option<PathBuf> {
    let mut path = [0u16; 512];
    // SAFETY: output length in WCHARs; reject truncation.
    let n = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
    if n == 0 || n >= path.len() {
        return None;
    }
    let system = PathBuf::from(std::ffi::OsString::from_wide(&path[..n]));
    let dll = system.join(r"Npcap\wpcap.dll");
    dll.is_file().then_some(dll)
}
pub fn installed() -> bool {
    library().is_some()
}

type Pcap = *mut c_void;
#[repr(C)]
#[derive(Default)]
struct Program {
    n: u32,
    code: *mut c_void,
}
#[repr(C)]
struct Header {
    sec: i32,
    usec: i32,
    caplen: u32,
    len: u32,
}
type Open = unsafe extern "C" fn(*const i8, i32, i32, i32, *mut i8) -> Pcap;
type Close = unsafe extern "C" fn(Pcap);
type Compile = unsafe extern "C" fn(Pcap, *mut Program, *const i8, i32, u32) -> i32;
type Filter = unsafe extern "C" fn(Pcap, *mut Program) -> i32;
type Free = unsafe extern "C" fn(*mut Program);
type Nonblock = unsafe extern "C" fn(Pcap, i32, *mut i8) -> i32;
type Event = unsafe extern "C" fn(Pcap) -> HANDLE;
type MinCopy = unsafe extern "C" fn(Pcap, i32) -> i32;
type Datalink = unsafe extern "C" fn(Pcap) -> i32;
type Read = unsafe extern "C" fn(Pcap, *mut *const Header, *mut *const u8) -> i32;
type Write = unsafe extern "C" fn(Pcap, *const u8, i32) -> i32;
struct Module(HMODULE);
impl Drop for Module {
    fn drop(&mut self) {
        // SAFETY: this reference outlives every Npcap handle and function call.
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
pub struct Device {
    _dll: Module,
    handle: Pcap,
    close: Close,
    read: Read,
    write: Write,
    pub event: HANDLE,
}
impl Device {
    pub fn open(id: &str, mac: [u8; 6]) -> Result<Self, Failure> {
        let path = library().ok_or(DriverUnavailable)?;
        let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let name = CString::new(format!(r"\Device\NPF_{id}")).map_err(|_| Failure::NoAdapter)?;
        let [a, b, c, d, e, f] = mac;
        let expr = CString::new(format!(
            "ether proto 0x888e and ether dst {a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{f:02x}"
        ))
        .map_err(|_| DriverUnavailable)?;
        let mut error = [0; 256];
        // SAFETY: the exact C ABI signatures above are for wpcap.dll x64.
        // Resolve all symbols before opening. Program storage belongs to pcap
        // until freecode. The wait handle is borrowed, never closed separately.
        unsafe {
            let h = LoadLibraryExW(
                path.as_ptr(),
                null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if h.is_null() {
                return Err(DriverUnavailable);
            }
            let dll = Module(h);
            macro_rules! symbol {
                ($name:literal,$ty:ty) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(
                        GetProcAddress(h, concat!($name, "\0").as_ptr())
                            .ok_or(DriverUnavailable)?,
                    )
                };
            }
            let open = symbol!("pcap_open_live", Open);
            let compile = symbol!("pcap_compile", Compile);
            let set = symbol!("pcap_setfilter", Filter);
            let free = symbol!("pcap_freecode", Free);
            let mode = symbol!("pcap_setnonblock", Nonblock);
            let event = symbol!("pcap_getevent", Event);
            let min = symbol!("pcap_setmintocopy", MinCopy);
            let datalink = symbol!("pcap_datalink", Datalink);
            let mut dev = Self {
                _dll: dll,
                handle: null_mut(),
                close: symbol!("pcap_close", Close),
                read: symbol!("pcap_next_ex", Read),
                write: symbol!("pcap_sendpacket", Write),
                event: null_mut(),
            };
            let p = open(name.as_ptr(), 1600, 0, 200, error.as_mut_ptr());
            if p.is_null() {
                return Err(DriverUnavailable);
            }
            dev.handle = p;
            if datalink(p) != 1 {
                return Err(Failure::Unsupported);
            }
            let mut program = Program::default();
            if compile(p, &mut program, expr.as_ptr(), 1, u32::MAX) != 0 {
                return Err(DriverUnavailable);
            }
            let result = set(p, &mut program);
            free(&mut program);
            dev.event = event(p);
            if result != 0
                || mode(p, 1, error.as_mut_ptr()) != 0
                || min(p, 1) != 0
                || dev.event.is_null()
                || dev.event == INVALID_HANDLE_VALUE
            {
                return Err(DriverUnavailable);
            }
            Ok(dev)
        }
    }
    pub fn send(&self, bytes: &[u8]) -> Result<(), Failure> {
        // SAFETY: the synchronous call borrows a bounded, complete frame.
        if unsafe { (self.write)(self.handle, bytes.as_ptr(), bytes.len() as i32) } != 0 {
            return Err(DriverUnavailable);
        }
        Ok(())
    }
    pub fn receive(&mut self) -> Result<Option<&[u8]>, Failure> {
        let mut header = null();
        let mut frame = null();
        // SAFETY: successful reads return data valid until the next operation.
        // The mutable borrow prevents calling pcap again while the slice is used.
        unsafe {
            match (self.read)(self.handle, &mut header, &mut frame) {
                0 => Ok(None),
                1 if !header.is_null() && !frame.is_null() && (*header).caplen <= 1600 => Ok(Some(
                    std::slice::from_raw_parts(frame, (*header).caplen as usize),
                )),
                _ => Err(DriverUnavailable),
            }
        }
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: sole owning handle. Runs before Module::drop.
        if !self.handle.is_null() {
            unsafe { (self.close)(self.handle) }
        }
    }
}
