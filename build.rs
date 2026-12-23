use std::{env, path::{Path, PathBuf}, process::Command};

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(path) = Command::new("where").arg("rc.exe").output() {
        if path.status.success() {
            if let Some(first) = String::from_utf8_lossy(&path.stdout).lines().next() {
                let candidate = PathBuf::from(first.trim());
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(kits)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("x64").join("rc.exe").is_file())
        .collect();
    versions.sort();
    versions.pop().map(|v| v.join("x64").join("rc.exe"))
}

fn main() {
    let assets = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("src/assets");
    for file in ["luna-land.rc", "luna-land.ico", "luna-land.manifest"] {
        println!("cargo:rerun-if-changed={}", assets.join(file).display());
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Some(rc) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; skipping Windows icon/manifest embedding");
        return;
    };
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let res = out_dir.join("luna-land.res");
    let status = Command::new(rc)
        .current_dir(&assets)
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg("luna-land.rc")
        .status()
        .expect("run rc.exe");
    assert!(status.success(), "rc.exe failed to compile luna-land.rc");
    println!("cargo:rustc-link-arg-bin=luna-land={}", res.display());
}
