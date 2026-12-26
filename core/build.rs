//! Compiles the small Vulkan layer behind the in-game overlay, for 64-bit and 32-bit games.
use std::path::PathBuf;
use std::process::Command;

const SOURCE: &str = "src/overlay/layer.c";

fn main() {
    println!("cargo::rerun-if-changed={SOURCE}");
    println!("cargo::rerun-if-env-changed=CC");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let compiler = std::env::var_os("CC").unwrap_or_else(|| "cc".into());
    for (width, file) in [("-m64", "layer64.so"), ("-m32", "layer32.so")] {
        let library = out.join(file);
        let built = Command::new(&compiler)
            .args([width, "-shared", "-fPIC", "-O2", "-s", "-Wall", "-fvisibility=hidden", "-o"])
            .arg(&library)
            .args([SOURCE, "-ldl"])
            .output()
            .is_ok_and(|result| result.status.success());
        if !built {
            // An empty file means "not available", which the overlay reports.
            std::fs::write(&library, []).expect("OUT_DIR is writable");
            println!("cargo::warning=no {width} C compiler, so the overlay will skip those games");
        }
    }
}
