//! Source merging: `import` expansion and the multi-file command line —
//! port of `src/units.c`.
//!
//! Every involved file is lexed and the token streams are concatenated in
//! place of the `import` statement, so the parser sees one big unit. A file
//! seen twice (by canonical path) is included once, which also stops cycles.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;

use crate::diag::die;
use crate::lexer::lex_file;
use crate::token::{Tok, KW_IMPORT, KW_USE, KW_KIT, T_EOF, T_ID, TK_STR};

const MAX_DEPTH: u32 = 6;
const MAX_FILES: usize = 256;

/// Directory standing in for the executable's own, set by a front door that
/// lives elsewhere but must search the same `lib/` as the original binary.
static EXE_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Tells [`libdir`] where the original executable sits. Call it before the
/// first compile; `$KOPPATH` still wins, exactly like the C `libdir()`.
pub fn set_exe_dir(dir: impl Into<PathBuf>) {
    if let Ok(mut slot) = EXE_DIR.lock() {
        *slot = Some(dir.into());
    }
}

/// Lowercase form of `name`, used for the second candidate path.
fn name_lower(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_uppercase() {
                c.to_ascii_lowercase()
            } else {
                c
            }
        })
        .collect()
}

/// Directory of the `kopicc` binary: `$KOPPATH`, or `lib` next to the
/// executable (`<dir>/lib`, else `<dir>/../lib`), like `libdir()`.
fn libdir() -> String {
    if let Ok(env) = std::env::var("KOPPATH")
        && !env.is_empty() {
            return env;
        }
    let dir = if let Ok(slot) = EXE_DIR.lock()
        && let Some(dir) = slot.as_deref()
    {
        dir.to_path_buf()
    } else {
        let Ok(exe) = std::fs::read_link("/proc/self/exe") else {
            return String::new();
        };
        let Some(dir) = exe.parent() else {
            return String::new();
        };
        dir.to_path_buf()
    };
    let cand = dir.join("lib");
    if cand.exists() {
        return cand.to_string_lossy().into_owned();
    }
    dir.join("../lib").to_string_lossy().into_owned()
}

/// Recursive `<dir>/**/Nama.kop` search, shallowest match first, names sorted.
fn find_rec(dir: &Path, name: &str, low: &str, depth: u32) -> Option<PathBuf> {
    if depth > MAX_DEPTH {
        return None;
    }
    let reader = std::fs::read_dir(dir).ok()?;
    let mut names: Vec<String> = reader
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with('.') {
                None
            } else {
                Some(n)
            }
        })
        .collect();
    names.sort();

    for n in &names {
        let ext = n.rsplit('.').next().unwrap_or("");
        if !(ext == "kop" || ext == "kit") || n.len() < 5 {
            continue;
        }
        let base = &n[..n.len() - 4];
        if base == name || base == low {
            return Some(dir.join(n));
        }
    }
    for n in &names {
        let p = dir.join(n);
        if p.is_dir()
            && let Some(hit) = find_rec(&p, name, low, depth + 1) {
                return Some(hit);
            }
    }
    None
}

/// Resolves `import Nama` to a `.kop` path.
fn find_module(dir: &str, name: &str, line: u32) -> String {
    let low = name_lower(name);
    let ld = libdir();
    let c0 = format!("{dir}{name}.kop");
    let c1 = format!("{dir}{low}.kop");
    let (c2, c3) = if ld.is_empty() {
        (format!("./lib/{name}.kop"), format!("./lib/{low}.kop"))
    } else {
        (format!("{ld}/{name}.kop"), format!("{ld}/{low}.kop"))
    };
    let cand = [&c0, &c1, &c2, &c3];
    for c in cand {
        if std::fs::File::open(c).is_ok() {
            return c.clone();
        }
    }
    let root = if ld.is_empty() { "./lib".to_string() } else { ld };
    if let Some(hit) = find_rec(Path::new(&root), name, &low, 0) {
        return hit.to_string_lossy().into_owned();
    }
    die(format!(
        "baris {line}: tidak menemukan modul untuk import '{name}' \
         (dicoba: {c0}, {c1}, {c2}, {c3} — dan subfolder rekursif {root}/)"
    ));
}

/// `Net` and `Arrays` are handled by the parser, not by module files.
fn is_builtin_ns(name: &str) -> bool {
    name == "Net" || name == "Arrays"
}

/// Where a `use Name;` module lives.
enum UseTarget {
    /// A single `.kop` file.
    File(PathBuf),
    /// A directory of `.kop` files (a whole SDK namespace).
    Dir(PathBuf),
}

fn existing_file(path: &Path) -> bool {
    path.is_file()
}

/// Resolves `use Name;` through the new SDK layout.
///
/// Search order: `lib/sdk/core`, `lib/sdk/gameengine`, then the legacy
/// `lib/` tree. A directory match loads every `.kop` below it, so
/// `use GameEngine;` can pull a whole SDK namespace.
fn find_use_module(name: &str, line: u32) -> UseTarget {
    let low = name_lower(name);
    let ld = libdir();
    let lib = if ld.is_empty() { "./lib".to_string() } else { ld };
    let roots = [
        PathBuf::from(&lib).join("sdk/core"),
        PathBuf::from(&lib).join("sdk/gameengine"),
        PathBuf::from(&lib),
    ];
    for root in &roots {
        // `.kit` = file header/abstract (trait & enum), dicoba sebelum `.kop`.
        for cand in [
            root.join(format!("{name}.kit")),
            root.join(format!("{low}.kit")),
            root.join(format!("{name}.kop")),
            root.join(format!("{low}.kop")),
        ] {
            if existing_file(&cand) {
                return UseTarget::File(cand);
            }
        }
        // Direktori hanya cocok bila nama sesuai secara case-sensitive,
        // sehingga `use Scene;` tidak kecocokan folder `scene/` dan memuat
        // seluruh isinya.
        if root.join(name).is_dir() {
            return UseTarget::Dir(root.join(name));
        }
    }
    for root in &roots {
        if let Some(hit) = find_rec(root, name, &low, 0) {
            return UseTarget::File(hit);
        }
    }
    die(format!(
        "baris {line}: modul '{name}' tidak ditemukan — taruh {name}.kop di          lib/sdk/core/ atau lib/sdk/gameengine/ (atau folder {name}/)"
    ));
}

/// Sorts directory entries so a directory module always loads in one order.
fn kop_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(reader) = std::fs::read_dir(dir) else {
        return files;
    };
    let mut entries: Vec<PathBuf> = reader.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            files.extend(kop_files(&path));
        } else if path.extension().is_some_and(|e| e == "kop" || e == "kit") {
            files.push(path);
        }
    }
    files
}

/// Directory part of `path`, including the trailing slash.
fn dir_of(path: &str) -> String {
    match path.rfind('/') {
        Some(i) => path[..=i].to_string(),
        None => String::new(),
    }
}

/// Splices one resolved path, deduplicated by canonical path.
fn splice_path(out: &mut Vec<Tok>, path: &Path, visited: &mut HashSet<PathBuf>) {
    if visited.len() >= MAX_FILES {
        die("terlalu banyak file yang diimpor (maks 256)");
    }
    match std::fs::canonicalize(path) {
        Ok(real) => {
            if visited.insert(real) {
                splice_file(out, &path.to_string_lossy(), visited);
            }
        }
        Err(_) => {
            // Let the lexer report the missing file, like C.
            splice_file(out, &path.to_string_lossy(), visited);
        }
    }
}

/// Splices every `.kop` below a directory module (`use GameEngine;`).
fn splice_dir(out: &mut Vec<Tok>, dir: &Path, visited: &mut HashSet<PathBuf>) {
    for file in kop_files(dir) {
        splice_path(out, &file, visited);
    }
}

/// Appends `path`, expanding `use`/`import`/`kit` into the loaded tokens.
///
/// - `use Name` → hanya lib (`lib/sdk/core`, `lib/sdk/gameengine`, `lib`).
/// - `kit Name` → file lokal di direktori yang sama (`Name.kit` atau `Name.kop`, tanpa ekstensi).
/// - `import "file.kop"` → path relatif ke file asal (tidak berubah).
fn splice_file(out: &mut Vec<Tok>, path: &str, visited: &mut HashSet<PathBuf>) {
    let toks = lex_file(path).unwrap_or_else(|e| die(e.0));
    let dir = dir_of(path);
    let n = toks.len();
    let mut i = 0usize;
    while i < n {
        if toks[i].ty == T_EOF {
            break;
        }
        let stmt_ty = toks[i].ty;
        if stmt_ty != KW_IMPORT && stmt_ty != KW_USE && stmt_ty != KW_KIT {
            out.push(toks[i].clone());
            i += 1;
            continue;
        }
        let is_use = stmt_ty == KW_USE;
        let is_kit = stmt_ty == KW_KIT;
        i += 1;

        if is_kit {
            // `kit Math;` — sertakan file lokal Math.kit atau Math.kop dari direktori yang sama.
            if i < n && toks[i].ty == T_ID {
                let name = String::from_utf8_lossy(toks[i].text_bytes()).into_owned();
                let line = toks[i].line;
                i += 1;
                let low = name_lower(&name);
                let mut found = false;
                for ext in ["kit", "kop"] {
                    let cand = format!("{dir}{name}.{ext}");
                    if existing_file(&PathBuf::from(&cand)) {
                        splice_path(out, &PathBuf::from(&cand), visited);
                        found = true;
                        break;
                    }
                    let cand = format!("{dir}{low}.{ext}");
                    if existing_file(&PathBuf::from(&cand)) {
                        splice_path(out, &PathBuf::from(&cand), visited);
                        found = true;
                        break;
                    }
                }
                if !found {
                    die(format!(
                        "baris {line}: file kit '{name}.kit' atau '{name}.kop' tidak ada di direktori yang sama"
                    ));
                }
            } else {
                let line = if i < n { toks[i].line } else { toks[n - 1].line };
                die(format!(
                    "baris {line}: setelah 'kit' harus ada nama modul (tanpa ekstensi)"
                ));
            }
            if i >= n || toks[i].ty != u16::from(b';') {
                let line = if i < n { toks[i].line } else { toks[n - 1].line };
                die(format!("baris {line}: ';' setelah pernyataan kit"));
            }
            i += 1;
            continue;
        }

        if is_use {
            // `use Math, Crypto;` — satu atau lebih nama modul per pernyataan, hanya lib.
            loop {
                if i < n && toks[i].ty == TK_STR {
                    // `use "file.kop"` — resolves relatif ke root lib, bukan direktori asal.
                    let text = String::from_utf8_lossy(toks[i].text_bytes()).into_owned();
                    i += 1;
                    let ld = libdir();
                    let lib_root = if ld.is_empty() { "./lib".to_string() } else { ld };
                    let modpath = format!("{lib_root}/{text}");
                    splice_path(out, &PathBuf::from(&modpath), visited);
                } else if i < n && (toks[i].ty == T_ID || toks[i].ty >= 256 && toks[i].ty < 302)
                {
                    let name = String::from_utf8_lossy(toks[i].text_bytes()).into_owned();
                    let line = toks[i].line;
                    i += 1;
                    if !is_builtin_ns(&name) {
                        match find_use_module(&name, line) {
                            UseTarget::File(p) => splice_path(out, &p, visited),
                            UseTarget::Dir(d) => splice_dir(out, &d, visited),
                        }
                    }
                } else {
                    let line = if i < n { toks[i].line } else { toks[n - 1].line };
                    die(format!(
                        "baris {line}: setelah 'use' harus ada nama modul atau \"file.kop\""
                    ));
                }
                if i < n && toks[i].ty == u16::from(b',') {
                    i += 1;
                    continue;
                }
                break;
            }
            if i >= n || toks[i].ty != u16::from(b';') {
                let line = if i < n { toks[i].line } else { toks[n - 1].line };
                die(format!("baris {line}: ';' setelah pernyataan use"));
            }
            i += 1;
            continue;
        }

        // import (tidak diubah — kompatibel dengan perilaku lama)
        let mut modpath: Option<String> = None;
        if i < n && toks[i].ty == TK_STR {
            let text = String::from_utf8_lossy(toks[i].text_bytes()).into_owned();
            modpath = Some(format!("{dir}{text}"));
            i += 1;
        } else if i < n && toks[i].ty == T_ID {
            let name = String::from_utf8_lossy(toks[i].text_bytes()).into_owned();
            let mut dotted = false;
            while i + 2 < n
                && toks[i + 1].ty == u16::from(b'.')
                && toks[i + 2].ty == T_ID
            {
                dotted = true;
                i += 2;
            }
            if dotted {
                die(format!(
                    "baris {}: import library eksternal belum didukung — gunakan use \"file.kop\"",
                    toks[i].line
                ));
            }
            if !is_builtin_ns(&name) {
                modpath = Some(find_module(&dir, &name, toks[i].line));
            }
            i += 1;
        } else {
            let line = if i < n { toks[i].line } else { toks[n - 1].line };
            die(format!(
                "baris {line}: setelah 'import' harus ada \"namafile.kop\" atau NamaClass"
            ));
        }
        if i >= n || toks[i].ty != u16::from(b';') {
            die(format!(
                "baris {}: ';' setelah pernyataan import",
                toks[i].line
            ));
        }
        i += 1;

        if let Some(modpath) = modpath {
            splice_path(out, Path::new(&modpath), visited);
        }
    }
}

/// Loads and splices every command-line source; returns a T_EOF-terminated
/// token stream.
///
/// # Errors
///
/// Calls [`die`] (process exit 1) when an import cannot be resolved.
#[must_use]
pub fn units_load_many(paths: &[String]) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::with_capacity(4096);
    let mut visited: HashSet<PathBuf> = HashSet::new();
    for path in paths {
        // `realpath` fails for a path that does not exist, and C then skips
        // the file without an error (`visited_add` returns 1).
        if let Ok(real) = std::fs::canonicalize(path) {
            if visited.len() >= MAX_FILES {
                die("terlalu banyak file yang diimpor (maks 256)");
            }
            if visited.insert(real) {
                splice_file(&mut out, path, &mut visited);
            }
        }
    }
    out.push(Tok {
        ty: T_EOF,
        text: None,
        num: 0,
        fnum: 0.0,
        numty: 0,
        line: 0,
        col: 0,
        file: Rc::from(""),
    });
    out
}
