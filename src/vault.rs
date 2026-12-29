use crate::accounts::{Result, Secret, Vault, valid_key};
use windows_sys::Win32::{
    Foundation::{ERROR_NOT_FOUND, GetLastError},
    Security::Credentials::*,
};
use zeroize::{Zeroize, Zeroizing};

pub struct WindowsVault;
fn target(key: &str) -> Result<Vec<u16>> {
    if !valid_key(key) {
        return Err("凭据标识无效");
    }
    Ok(format!("JLink/account/{key}")
        .encode_utf16()
        .chain([0])
        .collect())
}
impl Vault for WindowsVault {
    fn store(&mut self, key: &str, secret: &[u8]) -> Result<()> {
        if secret.is_empty() || secret.len() > 2560 {
            return Err("密码长度无效");
        }
        let mut name = target(key)?;
        let mut blob = Zeroizing::new(secret.to_vec());
        let c = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            ..Default::default()
        };
        // SAFETY: name and blob stay alive throughout synchronous CredWriteW.
        if unsafe { CredWriteW(&c, 0) } == 0 {
            return Err("无法写入 Windows 凭据管理器");
        }
        Ok(())
    }
    fn read(&self, key: &str) -> Result<Secret> {
        let name = target(key)?;
        let mut p = std::ptr::null_mut();
        // SAFETY: only application-scoped targets; on success Windows allocates
        // the credential and its blob together. Copy and wipe before CredFree.
        unsafe {
            if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) == 0 {
                return Err("无法读取已保存的密码，请重新设置");
            }
            let c = &*p;
            let result = if c.CredentialBlob.is_null()
                || c.CredentialBlobSize == 0
                || c.CredentialBlobSize > 2560
            {
                Err("凭据内容无效")
            } else {
                let blob =
                    std::slice::from_raw_parts_mut(c.CredentialBlob, c.CredentialBlobSize as usize);
                let value = Zeroizing::new(blob.to_vec());
                blob.zeroize();
                Ok(value)
            };
            CredFree(p.cast());
            result
        }
    }
    fn remove(&mut self, key: &str) -> Result<()> {
        let name = target(key)?;
        // SAFETY: target is a validated, null-terminated application key.
        unsafe {
            if CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) == 0
                && GetLastError() != ERROR_NOT_FOUND
            {
                return Err("无法移除旧凭据");
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "explicit opt-in, creates and removes one random synthetic JLink credential"]
    fn windows_roundtrip() {
        let key = crate::accounts::random_key().unwrap();
        let mut v = WindowsVault;
        v.store(&key, b"example-only").unwrap();
        let result = v.read(&key);
        v.remove(&key).unwrap();
        assert!(result.is_ok_and(|s| s.as_slice() == b"example-only"));
        assert!(v.read(&key).is_err());
    }
}
