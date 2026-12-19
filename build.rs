use std::path::PathBuf;
use std::process::Command;

fn find_rc_exe() -> PathBuf {
    if let Ok(status) = Command::new("rc.exe").arg("/?").output() {
        let _ = status;
        return PathBuf::from("rc.exe");
    }

    let kits_bin = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(&kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.join("x64").join("rc.exe").is_file())
            .collect();
        versions.sort();
        if let Some(latest) = versions.pop() {
            return latest.join("x64").join("rc.exe");
        }
    }

    PathBuf::from("rc.exe")
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!(
        "cargo:rustc-link-arg-bin=EAWRC_trigger_haptics=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR not set"));
    let res_path = out_dir.join("app.res");
    let rc_input = "assets/app.rc";

    let rc_exe = find_rc_exe();
    let status = Command::new(&rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(rc_input)
        .status()
        .unwrap_or_else(|e| panic!("Failed to execute {}: {e}", rc_exe.display()));

    assert!(
        status.success(),
        "{} failed with status: {status}",
        rc_exe.display()
    );
    println!(
        "cargo:rustc-link-arg-bin=EAWRC_trigger_haptics={}",
        res_path.display()
    );
}
