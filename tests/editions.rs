//! Only installer/smoke.ps1 opts in, after validating both copies against a fresh Release.
use jlink::{
    accounts::{Network, PasswordChange, Profiles},
    vault::WindowsVault,
};
use std::{fs, path::Path, process::Command};
use zeroize::Zeroizing;

#[test]
#[ignore = "installer smoke test with synthetic data in a new profile and one temporary credential"]
fn shared_windows_profile() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = std::env::var_os("JLINK_SMOKE_ROOT").expect("run installer/smoke.ps1");
    let dir = Path::new(&root);
    let sandbox = repo.join(".agent-work/tmp/client").canonicalize().unwrap();
    assert!(dir.canonicalize().unwrap().parent() == Some(&sandbox));
    assert!(
        dir.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("install-")
    );
    let user = dir.join("test-user");
    fs::create_dir(&user).unwrap();
    let file = user.join("JLink/settings.json");
    let mut seed = Profiles::open(&file, WindowsVault).unwrap();
    seed.update_network(Network {
        adapter: Some("offline-fixture".into()),
        manual_ip: Some([192, 0, 2, 91].into()),
    })
    .unwrap();
    let fake = b"offline-test-only";
    seed.edit(
        None,
        "JNU-FIXTURE",
        PasswordChange::Replace(Zeroizing::new(fake.to_vec())),
    )
    .unwrap();
    let id = seed.settings().selected().unwrap().id().to_owned();

    // Defer assertions until after removing the credential referenced by the
    // original in-memory profile. Never enumerate or import any user accounts.
    let child = Command::new("pwsh")
        .args(["-NoProfile", "-File", "tests/switch.ps1", "-Root"])
        .arg(dir)
        .current_dir(repo)
        .status();
    let loaded = Profiles::open(&file, WindowsVault);
    let expected = seed.current_password().is_ok_and(|s| s.as_slice() == fake);
    let bytes = fs::read(&file);
    let account = seed.settings().selected().unwrap().clone();
    seed.delete(&id).unwrap();
    assert!(account.password(&WindowsVault).is_err());
    assert!(child.unwrap().success());
    assert!(expected);
    let loaded = loaded.unwrap();
    let s = loaded.settings();
    let a = s.selected().unwrap();
    assert_eq!(a.id(), id);
    assert_eq!(a.username, "JNU-SHARED");
    assert_eq!(s.network.adapter.as_deref(), Some("offline-fixture"));
    assert!(s.network.manual_ip.is_none() && !s.auto_connect);
    assert!(!bytes.unwrap().windows(fake.len()).any(|v| v == fake));
}
