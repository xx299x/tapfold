#[cfg(target_os = "macos")]
fn main() {
    use std::{env, path::PathBuf, process::Command};
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let arch = if env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "aarch64" {
        "arm64"
    } else {
        "x86_64"
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let obj = out.join("native.o");
    println!("cargo:rerun-if-changed=src/macos.m");
    assert!(
        Command::new("xcrun")
            .args([
                "clang",
                "-arch",
                arch,
                "-mmacosx-version-min=13.0",
                "-fobjc-arc",
                "-O2",
                "-c",
                "src/macos.m",
                "-o"
            ])
            .arg(&obj)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("xcrun")
            .args(["libtool", "-static", "-o"])
            .arg(out.join("libnative.a"))
            .arg(obj)
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=native");
    for name in ["Cocoa", "ApplicationServices", "GameController", "IOKit"] {
        println!("cargo:rustc-link-lib=framework={name}");
    }
}
#[cfg(not(target_os = "macos"))]
fn main() {}
