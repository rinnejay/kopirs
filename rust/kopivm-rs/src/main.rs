//! `kopivm-rs` — standalone VM binary, byte-compatible with `bin/kopivm`.

use std::os::unix::ffi::OsStrExt;
use std::process::ExitCode;

fn main() -> ExitCode {
    let argv: Vec<Vec<u8>> = std::env::args_os()
        .map(|a| a.as_bytes().to_vec())
        .collect();
    let code = kopivm::cli::run_main(argv);
    ExitCode::from(code as u8)
}
