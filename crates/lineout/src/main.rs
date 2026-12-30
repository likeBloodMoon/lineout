#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    std::process::exit(lineout::win::cli::main());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Lineout runs on Windows 10 and 11.");
    std::process::exit(1);
}
