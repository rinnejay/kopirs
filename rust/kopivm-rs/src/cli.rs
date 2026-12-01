//! Command line entry point shared by `kopivm-rs` and the `kopi` front door.

use std::os::unix::ffi::OsStrExt;

use crate::{parse, Output, Vm};

/// Runs the VM with `argv` (`argv[0]` is the program name).
pub fn run_main(argv: Vec<Vec<u8>>) -> i32 {
    if argv.len() < 2 {
        eprintln!("usage: kopivm <file.kbc|file.kapp>");
        return 2;
    }
    let path = std::ffi::OsStr::from_bytes(&argv[1]);
    // `KOPI_PROFILE` times the load, as the C `main` does.
    let load_start = crate::os::monotonic_ns();
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(_) => {
            eprintln!("kopivm: error: tidak bisa membuka file bytecode");
            return 1;
        }
    };
    let program = match parse(&bytes) {
        Ok(program) => program,
        Err(e) => {
            eprintln!("kopivm: error: {e}");
            if let Some(hint) = hint(e.0) {
                eprintln!("  saran: {hint}");
            }
            return 1;
        }
    };
    if std::env::var_os("KOPI_PROFILE").is_some() {
        let ms = (crate::os::monotonic_ns() - load_start) / 1_000_000;
        eprintln!("PROF kbc-load {ms} ms");
    }
    let args = if argv.len() > 2 {
        argv[2..].to_vec()
    } else {
        Vec::new()
    };
    run_program(program, args)
}

/// Runs an already loaded program, reporting interpreter errors the C way.
pub fn run_program(program: crate::Program, args: Vec<Vec<u8>>) -> i32 {
    let mut vm = Vm::new(program, args);
    vm.set_output(Output::Stdout);
    match vm.run() {
        Ok(code) => code as i32,
        Err(e) => {
            eprint!("{}", vm.report(&e));
            1
        }
    }
}

/// Runs a loaded program with stdout collected in memory.
pub fn run_program_buffered(program: crate::Program, args: Vec<Vec<u8>>) -> (i32, Vec<u8>) {
    let mut vm = Vm::new(program, args);
    vm.set_output(Output::Buffer(Vec::new()));
    let code = match vm.run() {
        Ok(code) => code as i32,
        Err(e) => {
            eprint!("{}", vm.report(&e));
            1
        }
    };
    (code, vm.take_output())
}

/// Like [`run_program`], then prints the `--profile` line to stderr.
///
/// The C VM writes stdout through stdio, so a redirected stream is fully
/// buffered and the profile line reaches stderr first. Reproduce that by
/// collecting stdout when it is not a terminal.
pub fn run_program_profiled(program: crate::Program, args: Vec<Vec<u8>>) -> i32 {
    use std::io::{IsTerminal, Write};

    let start = crate::os::monotonic_ns();
    if std::io::stdout().is_terminal() {
        let code = run_program(program, args);
        let secs = (crate::os::monotonic_ns() - start) as f64 / 1e9;
        eprintln!(
            "PROF run {secs:.3} detik | peak RSS {} KB",
            crate::os::max_rss_kb()
        );
        return code;
    }
    let (code, out) = run_program_buffered(program, args);
    let secs = (crate::os::monotonic_ns() - start) as f64 / 1e9;
    eprintln!(
        "PROF run {secs:.3} detik | peak RSS {} KB",
        crate::os::max_rss_kb()
    );
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(&out);
    let _ = stdout.flush();
    code
}

fn hint(message: &str) -> Option<&'static str> {
    if message.contains("magic tidak cocok") {
        Some("file .kbc/.kapp rusak atau versi lain; kompilasi ulang dengan kopicc yang sama.")
    } else if message.contains("bukan file KOP1") {
        Some("jalankan `kopicc file.kop -t vm -o file.kbc` lalu `kopivm file.kbc`.")
    } else {
        None
    }
}
