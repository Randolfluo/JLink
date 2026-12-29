use std::{env, fs, path::PathBuf, process::Command};

// Original J mark. Supersampled coverage gives a crisp tray icon at small sizes.
fn icon(rgb: [u8; 3]) -> Vec<u8> {
    let mut out = vec![0, 0, 1, 0, 3, 0];
    let mut images = Vec::new();
    for n in [16usize, 32, 48] {
        let mut bmp = Vec::new();
        for word in [40, n as u32, 2 * n as u32, 0x200001, 0, 0, 0, 0, 0, 0] {
            bmp.extend(word.to_le_bytes());
        }
        for y in (0..n).rev() {
            for x in 0..n {
                let mut inside = 0u32;
                let mut white = 0;
                for i in 0..16 {
                    let f = |v: usize, s: usize| ((v * 4 + s) as f32 + 0.5) * 8. / n as f32;
                    let (a, b) = (f(x, i % 4), f(y, i / 4));
                    if (a - 16.).abs().max(8.).mul_add(1., -8.).powi(2)
                        + ((b - 16.).abs() - 8.).max(0.).powi(2)
                        > 56.
                    {
                        continue;
                    }
                    inside += 1;
                    let r = (a - 13.5).hypot(b - 18.);
                    if ((9.0..25.).contains(&a) && (6.5..10.5).contains(&b))
                        || ((17.0..21.).contains(&a) && (10.0..18.).contains(&b))
                        || (b >= 18. && (3.5..7.5).contains(&r))
                    {
                        white += 1
                    }
                }
                for c in rgb.into_iter().rev() {
                    bmp.push(((c as u32 * (inside - white) + 255 * white) / inside.max(1)) as u8);
                }
                bmp.push((inside * 255 / 16) as u8);
            }
        }
        bmp.resize(bmp.len() + n.div_ceil(32) * 4 * n, 0);
        out.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((bmp.len() as u32).to_le_bytes());
        out.extend((54 + images.len() as u32).to_le_bytes());
        images.extend(bmp);
    }
    out.extend(images);
    out
}

fn main() {
    println!("cargo:rerun-if-changed=assets/windows.rc");
    println!("cargo:rerun-if-env-changed=RC");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for (i, rgb) in [
        [18, 90, 198],
        [91, 106, 130],
        [9, 125, 89],
        [187, 40, 56],
        [204, 120, 10],
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(dir.join(format!("icon{i}.ico")), icon(rgb)).unwrap();
    }
    let script = fs::canonicalize("assets/windows.rc").unwrap();
    let rc = env::var_os("RC")
        .map(PathBuf::from)
        .or_else(|| {
            let sdk = PathBuf::from(env::var_os("ProgramFiles(x86)")?).join(r"Windows Kits\10\bin");
            fs::read_dir(sdk)
                .ok()?
                .flatten()
                .map(|e| e.path().join(r"x64\rc.exe"))
                .filter(|p| p.is_file())
                .max()
        })
        .unwrap_or_else(|| "rc.exe".into());
    let status = Command::new(rc)
        .current_dir(&dir)
        .args(["/nologo", "/fo", "windows.res"])
        .arg(script)
        .status()
        .expect("Windows SDK rc.exe");
    assert!(status.success());
    println!(
        "cargo:rustc-link-arg-bin=jlink={}",
        dir.join("windows.res").display()
    );
    println!("cargo:rustc-link-arg-bin=jlink=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bin=jlink=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );
}
