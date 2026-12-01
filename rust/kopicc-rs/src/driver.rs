//! Command line driver, mirroring `kopicc_main` in `src/main.c`.
//!
//! Shared by the `kopicc-rs` binary and the `kopi` front door so both produce
//! the same messages, exit codes and output files.

use crate::{basename_ext, graph::Graph, units_load_many, GenVm};
use std::collections::HashSet;

/// Version banner printed by `--version`.
pub const VERSION: &str = "kopicc 1.53.0 (Kopi) — target a64 | x64 | vm | graph";

/// Help text, identical to the C driver.
pub const HELP: &str = "kopicc — compiler bahasa Kopi
  usage: kopicc <source.kop> [more.kop ...] [-o output] [-t a64|x64|vm|graph]
         kopicc --version | --help

  multi-file: seberapa banyak .kop pun digabung jadi satu unit;
  di dalam file juga boleh dipakai:
      import \"util.kop\";      (path relatif terhadap file asal)
      import Util;            (dicari Util.kop / util.kop)

  target:
    a64  assembly aarch64 (rangkai: cc out.s -o app)  — jalan di HP/ARM
    x64  assembly x86-64 (rangkai: gcc out.s -o app)  — jalan di PC
    vm   bytecode KOP1 (jalan: kopivm out.kbc)        — portabel
    graph  graph editor output (.graphml untuk yEd, .kgraph untuk kopi)
";

/// Parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// Source files in order.
    pub sources: Vec<String>,
    /// `-o` path, if given.
    pub output: Option<String>,
    /// `a64`, `x64`, `vm`, `obj` or `graph`.
    pub target: String,
    /// Apply the object protection pass (`-t obj --protect`).
    pub protect: bool,
    /// Force a `.kapp` GUI package even for a `.kop` source.
    pub gui: bool,
    /// Directory packed as assets into a `.kapp` (`--assets DIR`).
    pub assets: Option<String>,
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
    let mut gui = false;
    let mut assets = None;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "-o" && i + 1 < args.len() {
            i += 1;
            output = Some(args[i].clone());
        } else if arg == "-t" && i + 1 < args.len() {
            i += 1;
            target = args[i].clone();
        } else if matches!(arg, "a64" | "x64" | "vm" | "obj" | "graph") {
            target = arg.to_string();
        } else if arg == "--protect" {
            protect = true;
        } else if arg == "--gui" || arg == "--headless" {
            gui = arg == "--gui";
        } else if arg == "--assets" && i + 1 < args.len() {
            i += 1;
            assets = Some(args[i].clone());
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
    if !matches!(target.as_str(), "a64" | "x64" | "vm" | "obj" | "graph") {
        return Err(format!(
            "target tidak dikenal: {target} (pilihan: a64 | x64 | vm | graph)"
        ));
    }
    Ok(Action::Compile(Options {
        sources,
        output,
        target,
        protect,
        gui,
        assets,
    }))
}

/// Compiles `opts`. Returns `false` when the target has no Rust back end yet.
pub fn compile(opts: &Options) -> bool {
    let toks = units_load_many(&opts.sources);
    let is_kit = opts
        .sources
        .first()
        .is_some_and(|p| p.to_ascii_lowercase().ends_with(".kit"));
    let mut parser = if is_kit {
        crate::parse_all_header(toks)
    } else {
        crate::parse_all(toks)
    };
    match opts.target.as_str() {
        "vm" => {
            let ext = ".kbc";
            let outpath = opts
                .output
                .clone()
                .unwrap_or_else(|| basename_ext(&opts.sources[0], ext));
            let mut backend = GenVm::new(&mut parser.prog);
            backend.gen_vm(&outpath);
            if outpath.to_ascii_lowercase().ends_with(".kapp") {
                pack_kapp(&outpath, &opts.sources[0], opts.assets.as_deref());
            }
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
        "graph" => {
            let outpath = opts
                .output
                .clone()
                .unwrap_or_else(|| basename_ext(&opts.sources[0], ".graphml"));
            // Build graph from program AST (classes, methods, imports).
            let mut graph = Graph::new(&format!("{}", stem(&opts.sources[0])));
            let mut seen_classes: std::collections::HashSet<String> = std::collections::HashSet::new();
            for m in &parser.prog.methods {
                let m = m.borrow();
                let cls = if m.cls.is_empty() { "global".to_string() } else { m.cls.clone() };
                
                // Add class node if not seen
                if !seen_classes.contains(&cls) {
                    graph.add_node(&cls, &cls, 0.0, 0.0);
                    seen_classes.insert(cls.clone());
                }
                
                let node_name = format!("{}::{}", cls, m.name);
                graph.add_node(&node_name, &m.name, 0.0, 0.0);
                if !m.cls.is_empty() {
                    graph.add_edge(
                        &format!("{}::{}::contains", cls, m.name),
                        &cls,
                        &node_name,
                        "contains",
                    );
                }
            }
            if outpath.to_ascii_lowercase().ends_with(".kgraph") {
                let bytes = graph.to_kgraph();
                if std::fs::write(&outpath, &bytes).is_err() {
                    eprintln!("kopicc: error: : tidak bisa menulis {outpath}");
                    return false;
                }
            } else {
                let xml = graph.to_graphml();
                if std::fs::write(&outpath, xml).is_err() {
                    eprintln!("kopicc: error: : tidak bisa menulis {outpath}");
                    return false;
                }
            }
            true
        }
        _ => false,
    }
}

/// Base name without directory or extension.
fn stem(path: &str) -> String {
    let base = path.rsplit('/').next().unwrap_or(path);
    match base.rfind('.') {
        Some(i) if i > 0 => base[..i].to_string(),
        _ => base.to_string(),
    }
}

/// Minimal JSON string escape for manifest fields.
fn json_str(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Recursively collects `(relative name, bytes)` from an asset directory.
fn collect_assets(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<(String, Vec<u8>)>) {
    let Ok(reader) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<std::path::PathBuf> = reader.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_assets(root, &path, out);
        } else if path.is_file() {
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            let name = rel.to_string_lossy().replace('\\', "/");
            if let Ok(bytes) = std::fs::read(&path) {
                out.push((name, bytes));
            }
        }
    }
}

/// Packs a KOP1 image into the `.kapp` GUI container:
/// `KAPP` u16 version u16 flags u32 manifest_len u32 entry_len
/// u32 asset_count u32 blob_len, then manifest JSON, asset records, KOP1.
fn pack_kapp(path: &str, source: &str, assets_arg: Option<&str>) {
    let Ok(payload) = std::fs::read(path) else {
        return;
    };
    let base = stem(source);
    let src_dir = std::path::Path::new(source)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let candidates = [
        assets_arg.map(std::path::PathBuf::from),
        Some(src_dir.join(format!("{base}.assets"))),
        Some(src_dir.join("assets")),
    ];
    let mut assets = Vec::new();
    if let Some(dir) = candidates.into_iter().flatten().find(|p| p.is_dir()) {
        collect_assets(&dir, &dir, &mut assets);
    }
    let asset_names: Vec<String> = assets
        .iter()
        .map(|(name, _)| json_str(name))
        .collect();
    let manifest = std::path::Path::new(source)
        .with_extension("manifest.json");
    let manifest = if manifest.is_file() {
        std::fs::read(&manifest).unwrap_or_default()
    } else {
        format!(
            "{{\"name\":{},\"version\":\"2.0.0\",\"entry\":\"main\",\"gui\":true,\"assets\":[{}]}}",
            json_str(&base),
            asset_names.join(",")
        )
        .into_bytes()
    };
    let mut blob = Vec::new();
    for (name, data) in &assets {
        let nb = name.as_bytes();
        blob.extend_from_slice(&(nb.len().min(0xffff) as u16).to_le_bytes());
        blob.extend_from_slice(&nb[..nb.len().min(0xffff)]);
        blob.extend_from_slice(&(data.len() as u32).to_le_bytes());
        blob.extend_from_slice(data);
    }
    let mut out = Vec::with_capacity(24 + manifest.len() + blob.len() + payload.len());
    out.extend_from_slice(b"KAPP");
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // flags: GUI
    out.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&(assets.len() as u32).to_le_bytes());
    out.extend_from_slice(&(blob.len() as u32).to_le_bytes());
    out.extend_from_slice(&manifest);
    out.extend_from_slice(&blob);
    out.extend_from_slice(&payload);
    if std::fs::write(path, out).is_err() {
        eprintln!("kopicc: error: tidak bisa menulis {path}");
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
