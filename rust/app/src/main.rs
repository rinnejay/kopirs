mod cli;
mod units;

use std::ffi::OsString;
use std::process::ExitCode;

fn main() -> ExitCode {
    let argv: Vec<OsString> = std::env::args_os().collect();
    if let Ok(matches) = cli::command().try_get_matches_from(&argv) {
        let (command, sub) = matches.subcommand().unwrap_or((cli::ROOT, &matches));
        if let Some(code) = units::dispatch(command, sub, &argv) {
            return code;
        }
    }
    eprintln!("kopi: error: perintah atau argumen tidak didukung oleh build Rust ini");
    eprintln!("  jalankan `kopi --help` untuk daftar perintah.");
    ExitCode::from(1)
}
