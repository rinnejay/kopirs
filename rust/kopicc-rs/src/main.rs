//! `kopicc-rs` — command line driver, mirroring `kopicc_main` in `src/main.c`.
//!
//! The virtual-machine back end is ported; `gen_a64`/`gen_x64` are later waves.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let code = kopicc::driver::run_main(&args);
    ExitCode::from(code as u8)
}
