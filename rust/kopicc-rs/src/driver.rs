//! Command line driver, mirroring `kopicc_main` in `src/main.c`.
//!
//! Shared by the `kopicc-rs` binary and the `kopi` front door so both produce
//! the same messages, exit codes and output files.

use crate::{basename_ext, units_load_many, GenVm};

/// Version banner printed by `--version`.
pub const VERSION: &str = "kopicc 1.53.0 (Kopi) — target a64 | x64 | vm";

/// Help text, identical to the C driver.
pub const HELP: &str = "kopicc — compiler bahasa Kopi
  usage: kopicc <source.kop> [more.kop ...] [-o output] [-t a64|x64|vm]
         kopicc --version | --help

  multi-file: seberapa banyak .kop pun digabung jadi satu unit;
  di dalam file juga boleh dipakai:
      import \"util.kop\";      (path relatif terhadap file asal)
      import Util;            (dicari Util.kop / util.kop)

  target:
    a64  assembly aarch64 (rangkai: cc out.s -o app)  — jalan di HP/ARM
    x64  assembly x86-64 (rangkai: gcc out.s -o app)  — jalan di PC
    vm   bytecode KOP1 (jalan: kopivm out.kbc)        — portabel
";

/// Parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// Source files in order.
    pub sources: Vec<String>,
    /// `-o` path, if given.
    pub output: Option<String>,
    /// `a64`, `x64`, `vm` or `obj`.
    pub target: String,
    /// Apply the object protection pass (`-t obj --protect`).
    pub protect: bool,
}

/// What the driver should do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Run the compiler with these options.
    Compile(Options),
    /// Print the version and exit 0.
    Version,
    /// Print the help text and exit 0.
    Help,
}

/// The default target for the host.
#[must_use]
pub fn default_target() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "a64"
    } else {
        "x64"
    }
}

/// Parses `argv` (without the program name).
///
/// # Errors
///
/// Returns the C error message for a missing source, too many sources, or an
/// unknown target.
pub fn parse_args(args: &[String]) -> Result<Action, String> {
    let mut sources = Vec::new();
    let mut output = None;
    let mut target = default_target().to_string();
    let mut protect = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "-o" && i + 1 < args.len() {
            i += 1;
            output = Some(args[i].clone());
        } else if arg == "-t" && i + 1 < args.len() {
            i += 1;
            target = args[i].clone();
        } else if matches!(arg, "a64" | "x64" | "vm" | "obj") {
            target = arg.to_string();
        } else if arg == "--protect" {
            protect = true;
        } else if arg == "--version" || arg == "-V" {
            return Ok(Action::Version);
        } else if arg == "-h" || arg == "--help" {
            return Ok(Action::Help);
        } else if sources.len() < 64 {
            sources.push(arg.to_string());
        } else {
            return Err("terlalu banyak file source (maks 64)".into());
        }
        i += 1;
    }
    if sources.is_empty() {
        return Err("tidak ada source. ketik 'kopicc --help'".into());
    }
    if !matches!(target.as_str(), "a64" | "x64" | "vm" | "obj") {
        return Err(format!(
            "target tidak dikenal: {target} (pilihan: a64 | x64 | vm)"
        ));
    }
    Ok(Action::Compile(Options {
        sources,
        output,
        target,
        protect,
    }))
}

/// Compiles `opts`. Returns `false` when the target has no Rust back end yet.
pub fn compile(opts: &Options) -> bool {
    let toks = units_load_many(&opts.sources);
    let mut parser = crate::parse_all(toks);
    match opts.target.as_str() {
        "vm" => {
            let outpath = opts
                .output
                .clone()
                .unwrap_or_else(|| basename_ext(&opts.sources[0], ".kbc"));
            let mut backend = GenVm::new(&mut parser.prog);
            backend.gen_vm(&outpath);
            true
        }
        "a64" => {
            let outpath = opts
                .output
                .clone()
                .unwrap_or_else(|| basename_ext(&opts.sources[0], ".s"));
            crate::gen_a64::gen_a64(&parser.prog, &outpath);
            true
        }
        "x64" => {
            let outpath = opts
                .output
                .clone()
                .unwrap_or_else(|| basename_ext(&opts.sources[0], ".s"));
            crate::gen_x64::gen_x64(&parser.prog, &outpath);
            true
        }
        "obj" => {
            let outpath = opts
                .output
                .clone()
                .unwrap_or_else(|| basename_ext(&opts.sources[0], ".o"));
            let text = crate::gen_x64::gen_x64_text(&parser.prog);
            match kopi_obj::assemble_with_options(text.as_bytes(), opts.protect) {
                Ok(result) => {
                    if std::fs::write(&outpath, &result.bytes).is_err() {
                        eprintln!("kopicc: error: : tidak bisa menulis {outpath}");
                        return false;
                    }
                    true
                }
                Err(message) => {
                    eprintln!("kopicc: error: : {message}");
                    false
                }
            }
        }
        _ => false,
    }
}

fn report(message: &str) -> i32 {
    eprintln!("kopicc: error: : {message}");
    if let Some(hint) = crate::diag::hint_for(message) {
        eprintln!("  saran: {hint}");
    }
    1
}

/// Runs the driver with `args` (without the program name).
///
/// Returns `None` when the requested target needs a back end that is not
/// ported yet, so a front door can hand the command line to the original.
pub fn try_run_main(args: &[String]) -> Option<i32> {
    match parse_args(args) {
        Ok(Action::Version) => {
            println!("{VERSION}");
            Some(0)
        }
        Ok(Action::Help) => {
            print!("{HELP}");
            Some(0)
        }
        Ok(Action::Compile(opts)) => compile(&opts).then_some(0),
        Err(message) => Some(report(&message)),
    }
}

/// Runs the driver like `kopicc_main`, reporting targets without a Rust back end.
pub fn run_main(args: &[String]) -> i32 {
    if let Some(code) = try_run_main(args) {
        return code;
    }
    let target = match parse_args(args) {
        Ok(Action::Compile(opts)) => opts.target,
        _ => String::new(),
    };
    report(&format!("codegen target {target} belum diporting ke Rust"))
}
