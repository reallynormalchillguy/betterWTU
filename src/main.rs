//! betterWTU: app de bandeja para Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    std::process::exit(betterwtu::ventana::correr());
    #[cfg(not(windows))]
    eprintln!("betterWTU es para Windows. En otros sistemas, usa el programa de consola: motor.");
}
