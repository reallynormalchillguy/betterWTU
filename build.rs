//! Mete en el .exe el icono, la versión y el manifiesto.
use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo::rerun-if-changed=recursos");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let sale = PathBuf::from(env::var("OUT_DIR").unwrap()).join("recursos.o");
    let v = env::var("CARGO_PKG_VERSION").unwrap();
    let windres = env::var("WINDRES").unwrap_or("x86_64-w64-mingw32-windres".into());
    let bien = Command::new(&windres)
        .args(["-I", "recursos", "recursos/app.rc", "-O", "coff", "-o"]).arg(&sale)
        .arg(format!("-DVER_NUM={},0", v.replace('.', ",")))
        .arg(format!("-DVER_TXT=\\\"{v}\\\""))
        .status();
    assert!(bien.is_ok_and(|s| s.success()), "hace falta {windres} (mingw-w64)");
    println!("cargo::rustc-link-arg-bins={}", sale.display());
}
