#![cfg_attr(target_os = "psp", no_std, no_main)]

#[cfg(target_os = "psp")]
mod psp_main;

#[cfg(not(target_os = "psp"))]
fn main() {
    eprintln!("Это программа для PSP: собери её командой `cargo +nightly psp --release`.");
}
