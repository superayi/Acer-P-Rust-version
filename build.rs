use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=appicon.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let manifest = manifest_dir.join("app.manifest");
        println!("cargo:rustc-link-arg-bin=predator-control-rs=/MANIFESTUAC:NO");
        println!("cargo:rustc-link-arg-bin=predator-control-rs=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=predator-control-rs=/MANIFESTINPUT:{}",
            manifest.display()
        );

        let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let res_file = out_dir.join("app.res");
        let rc_file = manifest_dir.join("app.rc");
        let status = Command::new("rc.exe")
            .args(["/nologo", "/fo"])
            .arg(&res_file)
            .arg(&rc_file)
            .status();
        if let Ok(st) = status && st.success() {
            println!(
                "cargo:rustc-link-arg-bin=predator-control-rs={}",
                res_file.display()
            );
        }
    }
}
