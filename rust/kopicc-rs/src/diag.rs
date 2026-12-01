//! Compiler diagnostics, mirroring `die()`, `msg_line_no`, `show_source_line`
//! and `hint_for` in `src/main.c`.
//!
//! The C compiler keeps `g_linefile` / `g_line` / `g_col` in globals and
//! terminates the process on the first error. The port keeps the same shape:
//! a thread-local location and a `die()` that prints and exits with code 1,
//! so every message and hint stays byte-identical.

use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Default)]
struct Loc {
    file: Option<Rc<str>>,
    line: i32,
    col: i32,
}

thread_local! {
    static LOC: RefCell<Loc> = RefCell::new(Loc::default());
}

/// Records the token or AST node currently under inspection.
pub fn set(file: Option<Rc<str>>, line: i32, col: i32) {
    LOC.with(|l| {
        let mut l = l.borrow_mut();
        l.file = file;
        l.line = line;
        l.col = col;
    });
}

/// Updates only the current file.
pub fn set_file(file: Option<Rc<str>>) {
    LOC.with(|l| l.borrow_mut().file = file);
}

/// Updates only the current line and column.
pub fn set_line_col(line: i32, col: i32) {
    LOC.with(|l| {
        let mut l = l.borrow_mut();
        l.line = line;
        l.col = col;
    });
}

/// Current file, if known.
#[must_use]
pub fn file() -> Option<Rc<str>> {
    LOC.with(|l| l.borrow().file.clone())
}

/// Current line (`0` = unknown).
#[must_use]
pub fn line() -> i32 {
    LOC.with(|l| l.borrow().line)
}

/// Prints the diagnostic and exits 1, exactly like the C `die()`.
pub fn die(msg: impl AsRef<str>) -> ! {
    let msg = msg.as_ref();
    let (file, g_line, g_col) = LOC.with(|l| {
        let l = l.borrow();
        (l.file.clone(), l.line, l.col)
    });
    let fname = file.as_deref().unwrap_or("");
    eprintln!("kopicc: error: {fname}: {msg}");
    let ln = msg_line_no(msg);
    show_source_line(&file, ln.max(if ln > 0 { ln } else { g_line }), g_line, g_col);
    if let Some(hint) = hint_for(msg) {
        eprintln!("  saran: {hint}");
    }
    std::process::exit(1);
}

/// Extracts `N` from a message containing `"baris N: ..."`.
#[must_use]
pub fn msg_line_no(m: &str) -> i32 {
    let Some(p) = m.find("baris ") else {
        return 0;
    };
    let rest = &m[p + 6..];
    let mut n: i32 = 0;
    let mut any = false;
    for b in rest.bytes() {
        if !b.is_ascii_digit() {
            break;
        }
        any = true;
        n = n * 10 + i32::from(b - b'0');
    }
    if any { n } else { 0 }
}

fn show_source_line(file: &Option<Rc<str>>, line: i32, g_line: i32, g_col: i32) {
    if line <= 0 {
        return;
    }
    let Some(path) = file.as_deref() else { return };
    if path.is_empty() || path.starts_with('<') {
        return;
    }
    let Ok(data) = std::fs::read(path) else { return };
    // C reads with `fgets(buf, 1200, f)`, so a line longer than 1199 bytes is
    // consumed as several chunks that each bump the counter. Reproduce that
    // chunking so long-line files report the same source snippet.
    let mut pos = 0usize;
    let mut n = 0i32;
    while pos < data.len() {
        let limit = (pos + 1199).min(data.len());
        let mut end = limit;
        if let Some(i) = data[pos..limit].iter().position(|&b| b == b'\n') {
            end = pos + i + 1;
        }
        if end == pos {
            break;
        }
        n += 1;
        if n == line {
            let mut chunk = &data[pos..end];
            let mut l = chunk.len();
            while l > 0 && (chunk[l - 1] == b'\n' || chunk[l - 1] == b'\r') {
                l -= 1;
            }
            chunk = &chunk[..l];
            let len = chunk.iter().position(|&b| b == 0).unwrap_or(chunk.len());
            chunk = &chunk[..len];
            let text = String::from_utf8_lossy(chunk);
            eprintln!("  {n:4} | {text}");
            if g_line == line
                && g_col > 0
                && usize::try_from(g_col).is_ok_and(|c| c <= len + 1)
            {
                let mut mark = String::from("       | ");
                for b in chunk.iter().take((g_col - 1) as usize) {
                    mark.push(if *b == b'\t' { '\t' } else { ' ' });
                }
                mark.push('^');
                eprintln!("{mark}");
            }
            break;
        }
        pos = end;
    }
}

/// Suggestion text for a message, like C `hint_for`.
#[must_use]
pub fn hint_for(m: &str) -> Option<&'static str> {
    const TAB: &[(&str, &str)] = &[
        (
            "hidup di luar malloc{}",
            "Pindahkan pemakaian ke dalam blok, atau salin nilainya (referensi tidak boleh keluar arena).",
        ),
        (
            "return bertipe rujukan dari dalam malloc{}",
            "Hitung/salin hasil di dalam blok, lalu lakukan `return` setelah blok malloc{} selesai.",
        ),
        (
            "template butuh 'import Str;'",
            "Tambahkan `import Str;` di awal berkas (sebelum `class`).",
        ),
        (
            "metode String",
            "Tambahkan `import Str;` di awal berkas agar metode String tersedia.",
        ),
        (
            "';' setelah pernyataan import",
            "Akhiri pernyataan import dengan `;`, mis. `import Str;`.",
        ),
        ("expected ';'", "Tambahkan `;` di akhir pernyataan."),
        ("expected ')'", "Periksa pasangan tanda kurung `(` dan `)`."),
        (
            "expected '('",
            "Tambahkan `(` setelah nama metode/`if`/`while`/`for`.",
        ),
        (
            "expected '}'",
            "Tutup blok dengan `}`; periksa pasangan `{` dan `}`.",
        ),
        ("expected '{'", "Tambahkan `{` untuk membuka blok."),
        (
            "butuh cast",
            "Tambahkan cast eksplisit, mis. `(int)x`, `(long)x`, atau `(double)x`.",
        ),
        (
            "perlu cast eksplisit",
            "Tambahkan cast eksplisit agar tipe kedua operand sama.",
        ),
        (
            "tidak cocok tipe",
            "Samakan tipenya atau tambahkan cast eksplisit, mis. `(int)x`.",
        ),
        (
            "tidak cocok dengan tipe",
            "Samakan tipe nilai dengan deklarasi variabel (atau tambah cast).",
        ),
        (
            "kondisi",
            "Kondisi harus boolean; gunakan perbandingan seperti `i < n` atau `x != 0`.",
        ),
        (
            "boolean",
            "Gunakan ekspresi boolean (perbandingan/`true`/`false`), bukan angka.",
        ),
        (
            "variabel",
            "Deklarasikan variabel sebelum dipakai dan periksa ejaan namanya.",
        ),
        (
            "metode '%s' tidak ada",
            "Periksa ejaan nama metode, atau impor berkas yang mendefinisikannya.",
        ),
        (
            "class '%s' tidak ada",
            "Definisikan class sebelum `new`, atau impor berkasnya.",
        ),
        (
            "tidak menemukan modul untuk import",
            "Periksa nama/path modul. Lib standar: `import Str;`, `import Net;`.",
        ),
        (
            "indeks array",
            "Indeks array yang valid adalah 0 sampai `panjang - 1`.",
        ),
        (
            ".length hanya",
            "`.length` hanya berlaku untuk array dan String.",
        ),
        (
            "duplikat",
            "Hapus atau ganti nama deklarasi yang duplikat.",
        ),
        (
            "case",
            "`case` hanya menerima literal bilangan bulat; pastikan juga tidak ada nilai ganda.",
        ),
        (
            "switch tanpa",
            "Tambahkan minimal satu `case` atau `default` di dalam switch.",
        ),
        (
            "static field belum didukung",
            "Gunakan metode konstanta, mis. `static int W() { return 800; }`, lalu panggil `W()`.",
        ),
        (
            "malloc<...> butuh angka",
            "Contoh: `malloc<64mb>`. Biarkan `malloc { }` untuk ukuran otomatis.",
        ),
        (
            "ukuran malloc",
            "Gunakan angka positif dengan satuan b/kb/mb/gb, mis. `malloc<64mb>`.",
        ),
        (
            "satuan",
            "Satuan yang didukung: b, kb, mb, gb (tanpa satuan = MB).",
        ),
        (
            "maksimum 4096 MB",
            "Pakai ukuran ≤ 4096 MB, atau `malloc { }` agar otomatis.",
        ),
        (
            "belum didukung",
            "Fitur ini belum tersedia; lihat docs/06-batas-roadmap.md untuk alternatif.",
        ),
        ("Net.", "Periksa signature builtin Net.* di docs/05-lib.md."),
        (
            "JSON",
            "Gunakan bentuk JSON yang didukung: null/true/false/angka/string/objek/array.",
        ),
        (
            "pembagian dengan nol",
            "Pastikan pembagi tidak nol sebelum operasi pembagian/modulo.",
        ),
        (
            "arena malloc habis",
            "Naikkan batas dengan `malloc<...>`, atau gunakan `malloc { }` otomatis.",
        ),
        (
            "tidak dikenal",
            "Periksa ejaan nama dan tipe operand.",
        ),
    ];
    TAB.iter()
        .find(|(pat, _)| m.contains(pat))
        .map(|(_, hint)| *hint)
}
