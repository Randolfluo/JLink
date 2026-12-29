use crate::network::usable;
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, net::Ipv4Addr, os::windows::ffi::OsStrExt, path::Path};
use windows_sys::Win32::{
    Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
    Storage::FileSystem::*,
};
use zeroize::Zeroizing;

pub type Secret = Zeroizing<Vec<u8>>;
pub type Result<T> = std::result::Result<T, &'static str>;
pub trait Vault {
    fn store(&mut self, key: &str, secret: &[u8]) -> Result<()>;
    fn read(&self, key: &str) -> Result<Secret>;
    fn remove(&mut self, key: &str) -> Result<()>;
}
pub enum PasswordChange {
    Keep,
    Replace(Secret),
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Account {
    id: String,
    pub username: String,
    key: String,
}
impl Account {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn password(&self, vault: &impl Vault) -> Result<Secret> {
        vault.read(&self.key)
    }
}
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Network {
    pub adapter: Option<String>,
    pub manual_ip: Option<Ipv4Addr>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    version: u32,
    accounts: Vec<Account>,
    selected: Option<String>,
    pub network: Network,
    #[serde(default)]
    pub auto_connect: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            accounts: Vec::new(),
            selected: None,
            network: Network::default(),
            auto_connect: false,
        }
    }
}
pub(crate) fn random_key() -> Result<String> {
    let mut bytes = [0u8; 16];
    // SAFETY: valid output buffer, system RNG does not require a provider handle.
    if unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            16,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    } != 0
    {
        return Err("无法生成账号标识");
    }
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}
pub(crate) fn valid_key(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn valid_name(s: &str) -> bool {
    !s.trim().is_empty() && !s.chars().any(char::is_control) && s.len() <= 255
}
impl Settings {
    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }
    pub fn selected(&self) -> Option<&Account> {
        self.accounts
            .iter()
            .find(|a| Some(&a.id) == self.selected.as_ref())
    }
    pub fn select(&mut self, id: &str) -> Result<()> {
        if !self.accounts.iter().any(|a| a.id == id) {
            return Err("账号不存在");
        }
        self.selected = Some(id.to_owned());
        Ok(())
    }
    fn validate(&self) -> Result<()> {
        if self.version != 1 {
            return Err("配置版本不受支持，原文件已保留");
        }
        if self.selected.is_some() && self.selected().is_none() {
            return Err("所选账号不存在");
        }
        if self.network.manual_ip.is_some_and(|ip| !usable(ip)) {
            return Err("请输入有效的单播 IPv4 地址");
        }
        for (i, a) in self.accounts.iter().enumerate() {
            if !valid_key(&a.id)
                || !valid_key(&a.key)
                || !valid_name(&a.username)
                || self.accounts[..i]
                    .iter()
                    .any(|b| b.id == a.id || b.key == a.key || b.username == a.username)
            {
                return Err("账号数据无效或重复");
            }
        }
        Ok(())
    }
    pub fn load(path: &Path) -> Result<Self> {
        let data = match fs::read(path) {
            Ok(data) => data,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            _ => return Err("无法读取配置"),
        };
        let s: Self =
            serde_json::from_slice(&data).map_err(|_| "配置损坏或包含未知字段，原文件已保留")?;
        s.validate()?;
        Ok(s)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let dir = path.parent().ok_or("缺少配置目录")?;
        fs::create_dir_all(dir).map_err(|_| "无法创建配置目录")?;
        let tmp = dir.join(format!("{}.tmp", random_key()?));
        let data = serde_json::to_vec_pretty(self).map_err(|_| "无法生成配置")?;
        let mut file = fs::File::create_new(&tmp).map_err(|_| "无法创建临时配置")?;
        let write = file.write_all(&data).and_then(|_| file.sync_all());
        drop(file);
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let from = wide(&tmp);
        let to = wide(path);
        // SAFETY: live nul-terminated paths on the same volume; reject embedded NUL.
        if write.is_err()
            || to[..to.len() - 1].contains(&0)
            || unsafe {
                MoveFileExW(
                    from.as_ptr(),
                    to.as_ptr(),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            } == 0
        {
            let _ = fs::remove_file(tmp);
            return Err("无法替换配置，旧配置已保留");
        }
        Ok(())
    }
}

/// Changes are staged with a fresh credential first. A failed config write
/// never overwrites the credential referenced by the previous configuration.
pub struct Profiles<V: Vault> {
    settings: Settings,
    vault: V,
    path: std::path::PathBuf,
}
#[derive(PartialEq, Eq, Debug)]
pub enum Saved {
    Complete,
    OldCredentialPendingRemoval,
}
impl<V: Vault> Profiles<V> {
    pub fn open(path: &Path, vault: V) -> Result<Self> {
        Ok(Self {
            settings: Settings::load(path)?,
            vault,
            path: path.to_owned(),
        })
    }
    pub fn settings(&self) -> &Settings {
        &self.settings
    }
    pub fn current_password(&self) -> Result<Secret> {
        self.settings
            .selected()
            .ok_or("请选择账号")?
            .password(&self.vault)
    }
    fn commit(&mut self, next: Settings) -> Result<()> {
        next.save(&self.path)?;
        self.settings = next;
        Ok(())
    }
    pub fn update_network(&mut self, network: Network) -> Result<()> {
        let mut next = self.settings.clone();
        next.network = network;
        self.commit(next)
    }
    pub fn select(&mut self, id: &str) -> Result<()> {
        let mut next = self.settings.clone();
        next.select(id)?;
        self.commit(next)
    }
    pub fn auto_connect(&mut self, value: bool) -> Result<()> {
        let mut next = self.settings.clone();
        next.auto_connect = value;
        self.commit(next)
    }
    fn cleanup(&mut self, key: Option<String>) -> Saved {
        if key.is_some_and(|k| self.vault.remove(&k).is_err()) {
            Saved::OldCredentialPendingRemoval
        } else {
            Saved::Complete
        }
    }
    pub fn delete(&mut self, id: &str) -> Result<Saved> {
        let mut next = self.settings.clone();
        let pos = next
            .accounts
            .iter()
            .position(|a| a.id == id)
            .ok_or("账号不存在")?;
        let a = next.accounts.remove(pos);
        if next.selected.as_deref() == Some(id) {
            next.selected = None;
            next.auto_connect = false;
        }
        self.commit(next)?;
        Ok(self.cleanup(Some(a.key)))
    }
    pub fn edit(
        &mut self,
        id: Option<&str>,
        name: &str,
        password: PasswordChange,
    ) -> Result<Saved> {
        let mut next = self.settings.clone();
        let a = if let Some(id) = id {
            next.accounts
                .iter_mut()
                .find(|a| a.id == id)
                .ok_or("账号不存在")?
        } else {
            let id = random_key()?;
            if next.accounts.is_empty() {
                next.selected = Some(id.clone());
            }
            next.accounts.push(Account {
                id,
                username: String::new(),
                key: String::new(),
            });
            next.accounts.last_mut().ok_or("无法新增账号")?
        };
        a.username = name.trim().to_owned();
        let old = (!a.key.is_empty()).then(|| a.key.clone());
        match password {
            PasswordChange::Keep => {
                if old.is_none() {
                    return Err("新账号需要密码");
                }
                self.commit(next)?;
                Ok(Saved::Complete)
            }
            PasswordChange::Replace(secret) => {
                if secret.is_empty() || secret.len() > 2560 {
                    return Err("密码不能为空或超出凭据容量");
                }
                let key = random_key()?;
                a.key = key.clone();
                next.validate()?;
                self.vault.store(&key, &secret)?;
                if let Err(e) = self.commit(next) {
                    self.vault
                        .remove(&key)
                        .map_err(|_| "保存失败，请清理未使用的 JLink 凭据")?;
                    return Err(e);
                }
                Ok(self.cleanup(old))
            }
        }
    }
}
