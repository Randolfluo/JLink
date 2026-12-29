//! A single per-user Run entry. Moving or opening another copy never writes it.
use jlink::accounts::Result;
use std::{path::Path, ptr::null_mut};
use windows_sys::{
    Win32::{Foundation::*, System::Registry::*},
    core::{PCWSTR, w},
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: PCWSTR = w!("JLink.Client");
const ERROR: &str = "无法修改当前用户的开机启动项";

#[derive(Clone, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Off,
    Current,
    // Keep the observed command for a second check after user confirmation.
    // Never display it in logs or pass it to a shell.
    Other(String),
    Blocked,
}

fn classify(value: &str, exe: &str) -> Status {
    let Some(path) = value
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix("\" --tray"))
    else {
        return Status::Blocked;
    };
    if path.contains(['"', '\0']) || !Path::new(path).is_absolute() {
        return Status::Blocked;
    }
    if path.eq_ignore_ascii_case(exe) {
        Status::Current
    } else if Path::new(path)
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("jlink.exe"))
    {
        Status::Other(value.to_owned())
    } else {
        Status::Blocked
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

struct Entry {
    subkey: Vec<u16>,
    exe: String,
}
impl Entry {
    fn current() -> Result<Self> {
        let exe = std::env::current_exe()
            .map_err(|_| ERROR)?
            .into_os_string()
            .into_string()
            .map_err(|_| ERROR)?;
        Ok(Self {
            subkey: wide(RUN),
            exe,
        })
    }
    fn status(&self) -> Status {
        let mut buf = [0u16; 1024];
        let mut n = size_of_val(&buf) as u32;
        // SAFETY: bounded REG_SZ only. Never expand or execute foreign commands.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                self.subkey.as_ptr(),
                NAME,
                RRF_RT_REG_SZ | RRF_NOEXPAND,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut n,
            )
        };
        match status {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Status::Off,
            ERROR_SUCCESS if n.is_multiple_of(2) => buf
                .get(..n as usize / 2)
                .and_then(|s| s.strip_suffix(&[0]))
                .and_then(|s| String::from_utf16(s).ok())
                .map_or(Status::Blocked, |s| classify(&s, &self.exe)),
            _ => Status::Blocked,
        }
    }
    fn change(&self, observed: &Status) -> Result<()> {
        if *observed == Status::Blocked || self.status() != *observed {
            return Err("启动项已变化或被占用，未修改");
        }
        let cmd = wide(&format!("\"{}\" --tray", self.exe));
        if *observed != Status::Current && cmd.len() > 260 {
            return Err("程序路径过长，请移至较短路径后再开启");
        }
        // SAFETY: all arguments are live, terminated UTF-16 strings. Only the
        // current user's one value is changed. The new path is always our own.
        let result = unsafe {
            if *observed == Status::Current {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, self.subkey.as_ptr(), NAME)
            } else {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    self.subkey.as_ptr(),
                    NAME,
                    REG_SZ,
                    cmd.as_ptr().cast(),
                    (cmd.len() * 2) as u32,
                )
            }
        };
        if result == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(ERROR)
        }
    }
}

pub fn status() -> Status {
    Entry::current().map_or(Status::Blocked, |e| e.status())
}
pub fn change(observed: &Status) -> Result<()> {
    Entry::current()?.change(observed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTALLED: &str = r"C:\应用 目录\jlink.exe";
    const STANDALONE: &str = r"D:\单文件\JLink.exe";

    #[test]
    fn recognize_only_quoted_jlink_tray_commands() {
        let installed = format!("\"{INSTALLED}\" --tray");
        assert!(classify(&installed, r"c:\应用 目录\JLINK.exe") == Status::Current);
        assert!(classify(&installed, STANDALONE) == Status::Other(installed));
        for other in [
            r#""C:\Another.exe" --tray"#,
            r#""JLink.exe" --tray"#,
            r#""C:\JLink.exe" --tray --other"#,
            r#"C:\JLink.exe --tray"#,
            r#""C:\Other.exe" "C:\JLink.exe" --tray"#,
            "\"C:\\JLink.exe\0\" --tray",
        ] {
            assert!(classify(other, STANDALONE) == Status::Blocked);
        }
    }

    #[test]
    #[ignore = "creates and removes a temporary HKCU test key, never Run"]
    fn isolated_path_switch() {
        // A fresh, volatile test subkey, unrelated to any real startup location.
        struct TestKey(Vec<u16>);
        impl Drop for TestKey {
            fn drop(&mut self) {
                unsafe {
                    RegDeleteKeyW(HKEY_CURRENT_USER, self.0.as_ptr());
                }
            }
        }
        let name = wide(&format!(
            r"Software\JLink-OfflineTest-{}",
            std::process::id()
        ));
        let mut h = null_mut();
        let mut created = 0;
        // SAFETY: private test key with checked ownership and bounded lifetime.
        unsafe {
            assert_eq!(
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    name.as_ptr(),
                    0,
                    std::ptr::null(),
                    REG_OPTION_VOLATILE,
                    KEY_SET_VALUE,
                    std::ptr::null(),
                    &mut h,
                    &mut created
                ),
                ERROR_SUCCESS
            );
            RegCloseKey(h);
        }
        assert_eq!(created, REG_CREATED_NEW_KEY);
        let key = TestKey(name);
        let at = |s: &str| Entry {
            subkey: key.0.clone(),
            exe: s.to_owned(),
        };
        let installed = at(INSTALLED);
        let single = at(STANDALONE);
        assert!(single.status() == Status::Off);
        single.change(&Status::Off).unwrap();
        let old = installed.status();
        assert!(matches!(old, Status::Other(_)));
        assert!(installed.change(&Status::Off).is_err());
        assert!(single.status() == Status::Current);
        installed.change(&old).unwrap();
        assert!(installed.status() == Status::Current);
        assert!(single.change(&Status::Current).is_err());
        single.change(&single.status()).unwrap();
        assert!(single.status() == Status::Current);
        single.change(&Status::Current).unwrap();
        assert!(installed.status() == Status::Off);
        assert!(
            at(&format!(r"C:\{}\jlink.exe", "a".repeat(260)))
                .change(&Status::Off)
                .is_err()
        );
        let other = at(r"C:\Example.exe");
        other.change(&Status::Off).unwrap();
        assert!(single.status() == Status::Blocked);
        assert!(single.change(&Status::Blocked).is_err());
        assert!(other.status() == Status::Current);
        other.change(&Status::Current).unwrap();
    }
}
