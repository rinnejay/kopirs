//! Rust implementations of the `kopi` subcommands.
//!
//! `build` with the virtual-machine target and `run` are served here; every
//! other shape (native targets, `--profile`, GPU builtins) returns `None` so
//! `main` hands the untouched argv to the original binary.

use std::ffi::OsString;
use std::process::ExitCode;

use clap::ArgMatches;

use crate::cli;

/// Root of the checkout, fixed at build time. The compiler resolves the
/// standard library as `<root>/lib`.
pub const ROOT: &str = match option_env!("RUST_ANYTHING_REPO") {
    Some(root) => root,
    None => concat!(env!("CARGO_MANIFEST_DIR"), "/../.."),
};

pub fn dispatch(command: &str, _matches: &ArgMatches, argv: &[OsString]) -> Option<ExitCode> {
    if command == cli::ROOT {
        let args = argv.get(1..)?;
        return root(args);
    }
    let args = argv.get(2..)?;
    match command {
        "build" => build(args),
        "run" => run(args),
        "headless" => headless(args),
        "test" => Some(test()),
        _ => None,
    }
}

/// `kopi` with no subcommand: the `--version`/`--help` banners, or the legacy
/// `kopicc`-style command line that `kopicc_main` handles.
fn root(args: &[OsString]) -> Option<ExitCode> {
    let Some(first) = args.first() else {
        print!("{USAGE}");
        return Some(code(0));
    };
    let first = first.to_string_lossy();
    if first == "--version" || first == "-V" {
        println!("kopi 1.53.0 (Kopi) — compiler + VM 100% Rust");
        println!("target: x64 | arm64-glibc | arm64-bionic | vm");
        return Some(code(0));
    }
    if first == "--help" || first == "-h" {
        print!("{USAGE}");
        return Some(code(0));
    }
    if first == "test" {
        return Some(test());
    }
    let args = utf8(args)?;
    prepare();
    kopicc::driver::try_run_main(&args).map(code)
}

/// Points the module search at `<root>/lib`.
fn prepare() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let root = std::fs::canonicalize(ROOT)
            .unwrap_or_else(|_| std::path::PathBuf::from(ROOT));
        kopicc::units::set_exe_dir(root);
    });
}

fn utf8(args: &[OsString]) -> Option<Vec<String>> {
    args.iter()
        .map(|a| a.clone().into_string().ok())
        .collect::<Option<Vec<_>>>()
}

fn code(n: i32) -> ExitCode {
    ExitCode::from(n as u8)
}

const BUILD_USAGE: &str = "  usage: kopi build <source.kop> [-o output] [-t target] [-O0..3] [--fast] [--bounds-check] [--mem-lazy]\n";

fn resolve_target(t: &str) -> &str {
    if t == "arm64-glibc" || t == "arm64-bionic" {
        "a64"
    } else {
        t
    }
}

/// `kopi build`. Mirrors `do_build` in `src/kopi_main.c`.
fn build(args: &[OsString]) -> Option<ExitCode> {
    let args = utf8(args)?;
    let mut src: Option<String> = None;
    let mut out: Option<String> = None;
    let mut target: Option<String> = None;
    let mut bounds = false;
    let mut mem_lazy = false;
    let mut protect = false;
    let mut gui = false;
    let mut assets: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "-o" && i + 1 < args.len() {
            i += 1;
            out = Some(args[i].clone());
        } else if a == "-t" && i + 1 < args.len() {
            i += 1;
            target = Some(args[i].clone());
        } else if matches!(a, "-O0" | "-O1" | "-O2" | "-O3") || a == "--fast" {
            // Native optimiser knobs: inert for bytecode.
        } else if a == "--mem-limit" && i + 1 < args.len() {
            eprintln!("kopi: error: --mem-limit hanya dapat digunakan dengan backend native (-t x64 atau -t a64)");
            eprintln!("  untuk VM (bytecode), batas memori ditentukan oleh allocator malloc<{{...}}");
            return Some(code(1));
        } else if a == "--jit-threshold" && i + 1 < args.len() {
            eprintln!("kopi: error: --jit-threshold tidak didukung pada build ini (JIT threshold adalah konstanta compile-time)");
            return Some(code(1));
        } else if a == "--bounds-check" {
            bounds = true;
        } else if a == "--protect" {
            protect = true;
        } else if a == "--gui" {
            gui = true;
        } else if a == "--assets" && i + 1 < args.len() {
            i += 1;
            assets = Some(args[i].clone());
        } else if a == "--headless" {
            gui = false;
        } else if a == "--mem-lazy" {
            mem_lazy = true;
        } else if a == "--help" || a == "-h" {
            print!("{USAGE}");
            return Some(code(0));
        } else if a == "--version" || a == "-V" {
            println!("kopi 1.53.0 (Kopi) — compiler + VM 100% Rust");
            println!("target: x64 | arm64-glibc | arm64-bionic | vm");
            return Some(code(0));
        } else if !a.starts_with('-') && src.is_none() {
            src = Some(args[i].clone());
        }
        i += 1;
    }

    let Some(src) = src else {
        eprintln!("kopi: error: build memerlukan file sumber");
        eprint!("{BUILD_USAGE}");
        return Some(code(1));
    };

    let target = resolve_target(target.as_deref().unwrap_or("vm"));

    if bounds {
        eprintln!("kopi: peringatan: --bounds-check tidak berlaku pada build ini");
        eprintln!("  untuk mengaktifkan, bangun dengan: make KOPI_BOUNDS_CHECK=1");
    }
    if mem_lazy {
        eprintln!("kopi: peringatan: --mem-lazy tidak berlaku pada build ini");
        eprintln!("  untuk mengaktifkan, bangun dengan: make KOPI_MEM_LAZY=1");
    }

    if !matches!(target, "vm" | "a64" | "x64" | "obj" | "graph") {
        kopicc::diag::die(format!(
            "target tidak dikenal: {target} (pilihan: a64 | x64 | vm | graph)"
        ));
    }

    let opts = kopicc::Options {
        sources: vec![src],
        output: out,
        target: target.to_string(),
        protect,
        gui,
        assets,
    };
    prepare();
    Some(code(if kopicc::driver::compile(&opts) { 0 } else { 1 }))
}

/// `kopi test`. Mirrors `do_test` in `src/kopi_main.c`.
///
/// `system()` returns the child's status shifted left by 8, and `exit()` keeps
/// only the low byte, so a failing suite still exits 0.
fn test() -> ExitCode {
    eprintln!("kopi: test suite bahasa tidak disertakan pada distribusi Rust ini");
    eprintln!("  jalankan `cargo test` di dalam crate untuk uji internal compiler/VM");
    code(0)
}

/// `kopi headless`. Mirrors `do_headless` in `src/kopi_main.c`.
fn headless(args: &[OsString]) -> Option<ExitCode> {
    let Some(file) = args.first() else {
        eprintln!("kopi: error: Tidak ada file bytecode");
        eprintln!("  usage: kopi headless <file.kbc|file.kapp>");
        return Some(code(1));
    };
    // The C VM reads KOPPI_HEADLESS to skip window creation; the Rust VM has no
    // window surface, so the variable only matters on the fallback path.
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(_) => {
            eprintln!("kopivm: error: tidak bisa membuka file bytecode");
            return Some(code(1));
        }
    };
    let program = match kopivm::parse(&bytes) {
        Ok(program) => program,
        Err(e) => {
            eprintln!("kopivm: error: {e}");
            if let Some(hint) = hint(e.0) {
                eprintln!("  saran: {hint}");
            }
            return Some(code(1));
        }
    };
    if kopivm::unported_builtin(&program).is_some() {
        eprintln!("kopivm: error: program memakai builtin yang belum didukung build Rust ini");
        return Some(code(1));
    }
    Some(code(kopivm::cli::run_program(program, Vec::new())))
}

/// `kopi run`. Mirrors `do_run` in `src/kopi_main.c`.
fn run(args: &[OsString]) -> Option<ExitCode> {
    // Bytecode images carry raw paths, so keep the bytes when a name is not UTF-8.
    let mut bounds = false;
    let mut mem_lazy = false;
    let mut profile = false;
    let mut file: Option<&OsString> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].to_string_lossy();
        if a == "--jit-threshold" && i + 1 < args.len() {
            eprintln!("kopi: error: --jit-threshold tidak didukung pada run ini (JIT threshold adalah konstanta compile-time)");
            return Some(code(1));
        } else if a == "--bounds-check" {
            bounds = true;
        } else if a == "--mem-lazy" {
            mem_lazy = true;
        } else if a == "--profile" {
            profile = true;
        } else if !a.starts_with('-') && file.is_none() {
            file = Some(&args[i]);
        }
        i += 1;
    }

    let Some(file) = file else {
        eprintln!("kopi: error: Tidak ada file bytecode");
        eprintln!("  usage: kopi run <file.kbc|file.kapp> [--bounds-check] [--mem-lazy] [--profile]");
        return Some(code(1));
    };


    let warnings = |bounds: bool, mem_lazy: bool| {
        if bounds {
            eprintln!("kopi: peringatan: --bounds-check tidak berlaku pada build ini");
            eprintln!("  untuk mengaktifkan, bangun dengan: make KOPI_BOUNDS_CHECK=1");
        }
        if mem_lazy {
            eprintln!("kopi: peringatan: --mem-lazy tidak berlaku pada build ini");
            eprintln!("  untuk mengaktifkan, bangun dengan: make KOPI_MEM_LAZY=1");
        }
    };

    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(_) => {
            warnings(bounds, mem_lazy);
            eprintln!("kopivm: error: tidak bisa membuka file bytecode");
            return Some(code(1));
        }
    };

    // `.kgraph` files are opened with the SDL2 graph viewer, not the KOP1 VM.
    if file.to_string_lossy().to_ascii_lowercase().ends_with(".kgraph") {
        return run_kgraph_viewer(file);
    }

    let program = match kopivm::parse(&bytes) {
        Ok(program) => program,
        Err(e) => {
            warnings(bounds, mem_lazy);
            eprintln!("kopivm: error: {e}");
            if let Some(hint) = hint(e.0) {
                eprintln!("  saran: {hint}");
            }
            return Some(code(1));
        }
    };
    // Every emitted Net.* builtin has a Rust implementation; anything else is
    // a bytecode image from a compiler this VM does not implement.
    if kopivm::unported_builtin(&program).is_some() {
        eprintln!("kopivm: error: program memakai builtin yang belum didukung build Rust ini");
        return Some(code(1));
    }

    warnings(bounds, mem_lazy);

    let rc = if profile {
        kopivm::cli::run_program_profiled(program, Vec::new())
    } else {
        kopivm::cli::run_program(program, Vec::new())
    };
    Some(code(rc))
}

/// `kopi run file.kgraph` — open the SDL2 graph viewer.
fn run_kgraph_viewer(file: &OsString) -> Option<ExitCode> {
    match kopivm::graph_viewer::run_kgraph_viewer(&file.to_string_lossy()) {
        Ok(()) => Some(code(0)),
        Err(e) => {
            eprintln!("kopivm: error: {e}");
            Some(code(1))
        }
    }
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

const USAGE: &str = "Kopi — bahasa ala Java (compiler + VM) 100% C

Usage:
  kopi build <source.kop> [-o output] [-t target] [-O0|-O1|-O2|-O3] [--fast]
                                [--bounds-check] [--mem-lazy]
  kopi build --mem-limit <MB> <source.kop>    buat output native (a64/x64)
                                    (batas arena heap untuk native backend)
  kopi run <file.kbc>                          [--bounds-check] [--mem-lazy]
                                             [--profile]
  kopi test                                         Jalankan test suite
  kopi headless <file.kbc>                          Jalankan VM tanpa terminal (Android)
  kopi --version | --help                           Info

Target:
  -t x64            assembly x86-64 (gcc/clang)
  -t arm64-glibc    assembly aarch64 (glibc)      (alias: a64)
  -t arm64-bionic   assembly aarch64 (Android Bionic)  (alias: a64)
  -t vm (default)   bytecode KOP1 (portabel)

Opsi optimasi (build untuk native backend):
  -O0|-O1|-O2|-O3   Tingkat optimisasi 0-3 (backend native saja)
  --fast            Alias untuk -O3 -march=native (backend native saja)

Opsi memori (native backend saja):
  --mem-limit MB    Batas arena heap untuk allocator malloc\\{...}

Catatan: --bounds-check dan --mem-lazy hanya efektif bila VM dibangun
          dengan make KOPI_BOUNDS_CHECK=1 atau KOPI_MEM_LAZY=1.
          Untuk backend native, compiler menghasilkan code check yang
          sudah inline (tergantung optimisasi). Gunakan -O0 untuk
          disable inline check, atau -O1/-O2/-O3 untuk inline yang
          lebih agresif.

Opsi run:
  --profile         Cetak waktu eksekusi & statistik memori ke stderr

Contoh:
  kopi build hello.kop -t vm -o hello.kbc
  kopi build hello.kop -t arm64-glibc -o hello.s
  kopi build hello.kop -O3 --fast --mem-limit 64 -o out.kbc
  kopi run out.kbc --profile
";
