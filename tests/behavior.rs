use jlink::{accounts::*, auth::*, network::*};
use std::{collections::HashMap, fs, path::PathBuf};
use zeroize::Zeroizing;

#[derive(Default)]
struct Fake(HashMap<String, Secret>);
impl Vault for Fake {
    fn store(&mut self, k: &str, s: &[u8]) -> Result<()> {
        self.0.insert(k.into(), Zeroizing::new(s.to_vec()));
        Ok(())
    }
    fn read(&self, k: &str) -> Result<Secret> {
        self.0.get(k).cloned().ok_or("missing")
    }
    fn remove(&mut self, k: &str) -> Result<()> {
        self.0.remove(k).ok_or("missing")?;
        Ok(())
    }
}
struct Sandbox(PathBuf);
impl Sandbox {
    fn new() -> Self {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".agent-work/tmp/client");
        fs::create_dir_all(&dir).unwrap();
        Self(dir.join(format!(
            "{}-{}.json",
            std::process::id(),
            std::thread::current().name().unwrap()
        )))
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn replace(s: &str) -> PasswordChange {
    PasswordChange::Replace(Zeroizing::new(s.as_bytes().to_vec()))
}
fn net() -> Network {
    Network {
        adapter: Some("nic".into()),
        manual_ip: None,
    }
}
fn nic() -> Adapter {
    Adapter {
        id: "nic".into(),
        name: "test".into(),
        up: true,
        ipv4: Some("192.0.2.8".parse().unwrap()),
    }
}
#[test]
fn edit_ip_and_rename_keep_password() {
    let file = Sandbox::new();
    let mut p = Profiles::open(&file.0, Fake::default()).unwrap();
    p.edit(None, "student", replace("synthetic-secret"))
        .unwrap();
    let id = p.settings().selected().unwrap().id().to_owned();
    let mut n = net();
    n.manual_ip = Some("192.0.2.9".parse().unwrap());
    p.update_network(n.clone()).unwrap();
    p.edit(Some(&id), "newname", PasswordChange::Keep).unwrap();
    assert!(p.current_password().unwrap().as_slice() == b"synthetic-secret");
    let data = fs::read_to_string(&file.0).unwrap();
    assert!(!data.contains("synthetic-secret") && !data.contains("password"));
    let saved = Settings::load(&file.0).unwrap();
    assert!(saved.network == n && saved.selected().unwrap().id() == id);
    p.edit(Some(&id), "newname", replace("replacement"))
        .unwrap();
    assert!(p.current_password().unwrap().as_slice() == b"replacement");
}
#[test]
fn independent_accounts_and_deletion() {
    let file = Sandbox::new();
    let mut p = Profiles::open(&file.0, Fake::default()).unwrap();
    assert!(p.edit(None, "student", PasswordChange::Keep).is_err());
    p.edit(None, "student", replace("one")).unwrap();
    assert!(p.edit(None, "student", replace("duplicate")).is_err());
    p.edit(None, "student2", replace("two")).unwrap();
    let id = p.settings().accounts()[1].id().to_owned();
    p.select(&id).unwrap();
    p.auto_connect(true).unwrap();
    assert!(p.current_password().unwrap().as_slice() == b"two");
    assert_eq!(p.delete(&id), Ok(Saved::Complete));
    assert!(p.current_password().is_err() && !p.settings().auto_connect);
    assert!(p.select(&id).is_err());
}
#[test]
fn failed_replace_preserves_original() {
    let f = Sandbox::new();
    let mut p = Profiles::open(&f.0, Fake::default()).unwrap();
    p.edit(None, "sample", replace("original")).unwrap();
    let id = p.settings().selected().unwrap().id().to_string();
    // Deny delete sharing to simulate another process holding the config.
    use std::os::windows::fs::OpenOptionsExt;
    let _guard = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&f.0)
        .unwrap();
    assert!(p.edit(Some(&id), "rename", replace("other")).is_err());
    assert!(p.current_password().unwrap().as_slice() == b"original");
    assert!(Settings::load(&f.0).unwrap() == *p.settings());
}
#[test]
fn config_upgrade_and_unknown_schema() {
    let f = Sandbox::new();
    fs::write(
        &f.0,
        r#"{"version":1,"accounts":[],"selected":null,"network":{}}"#,
    )
    .unwrap();
    assert!(Settings::load(&f.0).unwrap() == Settings::default());
    for sample in [
        "bad",
        r#"{"version":2,"accounts":[],"selected":null,"network":{}}"#,
        r#"{"version":1,"accounts":[],"selected":null,"network":{},"password":"bad"}"#,
    ] {
        fs::write(&f.0, sample).unwrap();
        assert!(Settings::load(&f.0).is_err());
        assert_eq!(fs::read_to_string(&f.0).unwrap(), sample);
    }
}
#[test]
fn manual_is_not_actual() {
    let a = nic();
    let mut n = net();
    let list = std::slice::from_ref(&a);
    assert_eq!(n.endpoint(list).unwrap().ip, a.ipv4.unwrap());
    n.manual_ip = Some("192.0.2.99".parse().unwrap());
    assert_ne!(n.endpoint(list).unwrap().ip, a.ipv4.unwrap());
    for v in [
        "0.0.0.0",
        "255.255.255.255",
        "127.0.0.1",
        "224.0.0.1",
        "169.254.4.4",
    ] {
        n.manual_ip = Some(v.parse().unwrap());
        assert!(n.endpoint(list).is_err());
    }
}
#[test]
fn unrelated_change_is_ignored_then_selected_ip_changes() {
    let mut a = nic();
    let mut other = nic();
    other.id = "second".into();
    other.up = false;
    let mut s = Session::default();
    let id = s.begin(net().endpoint(&[a.clone()])).unwrap();
    s.result(id, Ok(()));
    assert_eq!(s.refresh(net().endpoint(&[other, a.clone()])), None);
    assert_eq!(s.state(), State::Authenticated);
    a.ipv4 = Some("192.0.2.11".parse().unwrap());
    assert_eq!(s.refresh(net().endpoint(&[a])), Some(id));
    assert_eq!(s.state(), State::Failed(Failure::AddressChanged));
}
#[test]
fn explicit_disconnect_and_stale_results() {
    let mut s = Session::default();
    let target = || net().endpoint(&[nic()]);
    let first = s.begin(target()).unwrap();
    assert!(s.begin(target()).is_none());
    assert_eq!(s.disconnect(), Some(first));
    s.result(first, Ok(()));
    s.refresh(target());
    assert_eq!(s.state(), State::Disconnected);
    let second = s.begin(target()).unwrap();
    s.result(first, Ok(()));
    assert_eq!(s.state(), State::Connecting);
    s.result(second, Ok(()));
    s.observed(first, Reachability::Reachable);
    assert_eq!(s.reachability(), Reachability::Unknown);
    s.observed(second, Reachability::Reachable);
    assert_eq!(s.reachability(), Reachability::Reachable);
    s.observed(second, Reachability::Unreachable);
    assert_eq!(s.state(), State::Authenticated);
    s.connection_lost(second, Failure::LinkDown);
    s.observed(second, Reachability::Reachable);
    assert_eq!(s.reachability(), Reachability::Unknown);
    assert_eq!(s.state(), State::Failed(Failure::LinkDown));
}
#[test]
fn handles_missing_link_and_timeout_without_loop() {
    let mut s = Session::default();
    let mut a = nic();
    a.up = false;
    assert!(s.begin(net().endpoint(&[])).is_none());
    assert_eq!(s.state(), State::Failed(Failure::NoAdapter));
    s.begin(net().endpoint(&[a.clone()]));
    assert_eq!(s.state(), State::Failed(Failure::LinkDown));
    a.up = true;
    a.ipv4 = None;
    s.begin(net().endpoint(&[a]));
    assert_eq!(s.state(), State::Failed(Failure::NoAddress));
    let id = s.begin(net().endpoint(&[nic()])).unwrap();
    s.result(id, Err(Failure::Timeout));
    s.result(id, Ok(()));
    assert_eq!(s.state(), State::Failed(Failure::Timeout));
}
