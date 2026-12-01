//! Kopi lexer, ported from `src/lex.c`.
//!
//! Tokens carry their own text, so the source buffer can be dropped right
//! after lexing — the compiler keeps hundreds of imported files alive at once.

use std::fmt;
use std::path::Path;
use std::rc::Rc;

use crate::token::*;
use crate::ty::{T_DOUBLE, T_FLOAT, T_INT, T_LONG, T_UINT32, T_UINT64};

/// A lexing failure; the message matches the C `die()` text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError(pub String);

impl fmt::Display for LexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LexError {}

/// Keyword table, in the same order as `src/lex.c`.
const KEYWORDS: &[(&[u8], u16)] = &[
    (b"class", KW_CLASS),
    (b"public", KW_PUBLIC),
    (b"private", KW_PRIVATE),
    (b"static", KW_STATIC),
    (b"final", KW_FINAL),
    (b"int", KW_INT),
    (b"boolean", KW_BOOL),
    (b"void", KW_VOID),
    (b"String", KW_STRING),
    (b"long", KW_LONG),
    (b"double", KW_DOUBLE),
    (b"float", KW_FLOAT),
    (b"uint8", KW_UINT8),
    (b"uint16", KW_UINT16),
    (b"uint32", KW_UINT32),
    (b"uint64", KW_UINT64),
    (b"byte", KW_BYTE),
    (b"short", KW_SHORT),
    (b"int8", KW_INT8),
    (b"int16", KW_INT16),
    (b"if", KW_IF),
    (b"else", KW_ELSE),
    (b"while", KW_WHILE),
    (b"do", KW_DO),
    (b"for", KW_FOR),
    (b"return", KW_RETURN),
    (b"true", KW_TRUE),
    (b"false", KW_FALSE),
    (b"break", KW_BREAK),
    (b"continue", KW_CONTINUE),
    (b"import", KW_IMPORT),
    (b"fn", KW_FN),
    (b"json", KW_JSON),
    (b"switch", KW_SWITCH),
    (b"case", KW_CASE),
    (b"default", KW_DEFAULT),
    (b"malloc", KW_MALLOC),
    (b"thread", KW_THREAD),
    (b"wait", KW_WAIT),
    (b"enum", KW_ENUM),
    (b"trait", KW_TRAIT),
    (b"impl", KW_IMPL),
    (b"struct", KW_STRUCT),
    (b"throw", KW_THROW),
    (b"try", KW_TRY),
    (b"catch", KW_CATCH),
    (b"use", KW_USE),
    (b"namespace", KW_NAMESPACE),
    (b"let", KW_LET),
    (b"Object", KW_OBJECT),
    (b"pub", KW_PUBLIC),
    (b"kit", KW_KIT),
    (b"option", KW_OPTION),
    (b"some", KW_SOME),
    (b"none", KW_NONE),
    (b"match", KW_MATCH),
];

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

fn is_digit(b: u8) -> bool {
    b.is_ascii_digit()
}

fn is_hex(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

fn is_alpha(b: u8) -> bool {
    b.is_ascii_alphabetic()
}

fn is_alnum(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}

/// Reads a `.kop` file and lexes it.
///
/// # Errors
///
/// Returns [`LexError`] when the file cannot be read or the source is invalid.
pub fn lex_file(path: &str) -> Result<Vec<Tok>, LexError> {
    let bytes = std::fs::read(Path::new(path))
        .map_err(|_| LexError(format!("tidak bisa membuka file: {path}")))?;
    lex_text(&bytes, path, 1)
}

/// Lexes `src`; `fname` is copied into every token and `startline` shifts the
/// reported lines (used when a unit is pasted after other files).
///
/// # Errors
///
/// Returns [`LexError`] with the C message for an unterminated string,
/// comment or template, a malformed escape, or an unknown character.
pub fn lex_text(src: &[u8], fname: &str, startline: u32) -> Result<Vec<Tok>, LexError> {
    Lexer::new(src, fname, startline).run()
}

struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    line: u32,
    lstart: usize,
    file: Rc<str>,
    toks: Vec<Tok>,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a [u8], fname: &str, startline: u32) -> Self {
        Self {
            src,
            pos: 0,
            line: startline,
            lstart: 0,
            file: Rc::from(fname),
            toks: Vec::with_capacity(256),
        }
    }

    fn peek(&self, off: usize) -> u8 {
        self.src.get(self.pos + off).copied().unwrap_or(0)
    }

    fn push(&mut self, ty: u16, text: Option<Vec<u8>>, num: i64, col: u32) {
        self.toks.push(Tok {
            ty,
            text,
            num,
            fnum: 0.0,
            numty: 0,
            line: self.line,
            col,
            file: Rc::clone(&self.file),
        });
    }

    fn run(mut self) -> Result<Vec<Tok>, LexError> {
        let end = self.src.len();
        while self.pos < end {
            let tcol = (self.pos - self.lstart + 1) as u32;
            let b = self.src[self.pos];
            if b == b'\n' {
                self.line += 1;
                self.pos += 1;
                self.lstart = self.pos;
                continue;
            }
            if is_space(b) {
                self.pos += 1;
                continue;
            }
            if self.pos + 1 < end && b == b'/' && self.peek(1) == b'/' {
                while self.pos < end && self.src[self.pos] != b'\n' {
                    self.pos += 1;
                }
                continue;
            }
            if self.pos + 1 < end && b == b'/' && self.peek(1) == b'*' {
                let started = self.line;
                self.pos += 2;
                loop {
                    if self.pos >= end {
                        break;
                    }
                    if self.src[self.pos] == b'*' && self.peek(1) == b'/' {
                        break;
                    }
                    if self.src[self.pos] == b'\n' {
                        self.line += 1;
                        self.pos += 1;
                        self.lstart = self.pos;
                        continue;
                    }
                    self.pos += 1;
                }
                if self.pos >= end || !(self.src[self.pos] == b'*' && self.peek(1) == b'/') {
                    return Err(LexError(format!(
                        "baris {started}: komentar /* tidak ditutup"
                    )));
                }
                self.pos += 2;
                continue;
            }
            if is_digit(b) {
                self.number(tcol)?;
                continue;
            }
            if is_alpha(b) || b == b'_' {
                self.ident(tcol);
                continue;
            }
            if b == b'`' {
                self.template(tcol)?;
                continue;
            }
            if b == b'"' || b == b'\'' {
                self.string(tcol)?;
                continue;
            }
            if self.operator(tcol) {
                continue;
            }
            return Err(LexError(format!(
                "baris {}: karakter tidak dikenal '{}'",
                self.line, b as char
            )));
        }
        let tcol = (self.pos - self.lstart + 1) as u32;
        self.push(T_EOF, None, 0, tcol);
        Ok(self.toks)
    }

    fn number(&mut self, tcol: u32) -> Result<(), LexError> {
        let end = self.src.len();
        let start = self.pos;
        let mut base = 10u32;
        let mut isflt = false;
        let mut suf = 0u8;
        if self.pos + 1 < end && self.src[self.pos] == b'0' {
            let next = self.peek(1);
            if next == b'x' || next == b'X' {
                base = 16;
                self.pos += 2;
                while self.pos < end && is_hex(self.src[self.pos]) {
                    self.pos += 1;
                }
                if self.pos == start + 2 {
                    return Err(LexError(format!(
                        "baris {}: literal heksadesimal tidak memiliki digit",
                        self.line
                    )));
                }
            } else if next == b'b' || next == b'B' {
                base = 2;
                self.pos += 2;
                while self.pos < end && (self.src[self.pos] == b'0' || self.src[self.pos] == b'1') {
                    self.pos += 1;
                }
                if self.pos == start + 2 {
                    return Err(LexError(format!(
                        "baris {}: literal biner tidak memiliki digit",
                        self.line
                    )));
                }
            }
        }
        if base == 10 {
            while self.pos < end && is_digit(self.src[self.pos]) {
                self.pos += 1;
            }
            if self.pos < end && self.src[self.pos] == b'.' {
                isflt = true;
                self.pos += 1;
                while self.pos < end && is_digit(self.src[self.pos]) {
                    self.pos += 1;
                }
            }
            if self.pos < end && (self.src[self.pos] == b'e' || self.src[self.pos] == b'E') {
                isflt = true;
                self.pos += 1;
                if self.pos < end && (self.src[self.pos] == b'+' || self.src[self.pos] == b'-') {
                    self.pos += 1;
                }
                while self.pos < end && is_digit(self.src[self.pos]) {
                    self.pos += 1;
                }
            }
        }
        let digend = self.pos;
        if self.pos < end {
            let c = self.src[self.pos];
            match c {
                b'l' | b'L' => {
                    suf = b'L';
                    self.pos += 1;
                }
                b'f' | b'F' => {
                    suf = b'F';
                    self.pos += 1;
                }
                b'd' | b'D' => {
                    suf = b'D';
                    self.pos += 1;
                }
                b'u' | b'U' => {
                    suf = b'U';
                    self.pos += 1;
                    if self.pos < end && (self.src[self.pos] == b'l' || self.src[self.pos] == b'L') {
                        suf = b'V';
                        self.pos += 1;
                        if self.pos < end
                            && (self.src[self.pos] == b'l' || self.src[self.pos] == b'L')
                        {
                            self.pos += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        let digits = &self.src[start..digend];
        if digits.len() >= 512 {
            return Err(LexError(format!(
                "baris {}: angka terlalu panjang",
                self.line
            )));
        }
        if isflt || suf == b'F' || suf == b'D' {
            let value = parse_double(digits);
            self.push(T_NUM, Some(digits.to_vec()), 0, tcol);
            let tok = self.toks.last_mut().unwrap();
            tok.fnum = value;
            tok.numty = if suf == b'F' { T_FLOAT } else { T_DOUBLE };
            return Ok(());
        }
        let uv = parse_uint(digits, base);
        let ty = match suf {
            b'L' => {
                if uv > i64::MAX as u128 {
                    return Err(LexError(format!(
                        "baris {}: literal long terlalu besar",
                        self.line
                    )));
                }
                T_LONG
            }
            b'U' => {
                if uv > u32::MAX as u128 {
                    return Err(LexError(format!(
                        "baris {}: literal uint32 terlalu besar",
                        self.line
                    )));
                }
                T_UINT32
            }
            b'V' => T_UINT64,
            _ => {
                if uv <= i32::MAX as u128 {
                    T_INT
                } else if uv <= i64::MAX as u128 {
                    T_LONG
                } else {
                    return Err(LexError(format!(
                        "baris {}: literal melebihi long (pakai suffix ul untuk uint64)",
                        self.line
                    )));
                }
            }
        };
        let bits = if uv > u64::MAX as u128 {
            u64::MAX
        } else {
            uv as u64
        };
        self.push(T_NUM, Some(digits.to_vec()), bits as i64, tcol);
        self.toks.last_mut().unwrap().numty = ty;
        Ok(())
    }

    fn ident(&mut self, tcol: u32) {
        let end = self.src.len();
        let start = self.pos;
        while self.pos < end && (is_alnum(self.src[self.pos]) || self.src[self.pos] == b'_') {
            self.pos += 1;
        }
        let word = &self.src[start..self.pos];
        let ty = KEYWORDS
            .iter()
            .find(|(kw, _)| *kw == word)
            .map_or(T_ID, |(_, ty)| *ty);
        let text = if ty == T_ID {
            Some(word.to_vec())
        } else {
            None
        };
        self.push(ty, text, 0, tcol);
    }

    fn template(&mut self, tcol: u32) -> Result<(), LexError> {
        let end = self.src.len();
        let start = self.pos + 1;
        let mut p = self.pos;
        scan_template(self.src, &mut p, &mut self.line);
        if p > end {
            return Err(LexError("template ` tidak ditutup".into()));
        }
        let body = &self.src[start..p - 1];
        self.pos = p;
        self.push(TK_TSTR, Some(body.to_vec()), 0, tcol);
        Ok(())
    }

    fn string(&mut self, tcol: u32) -> Result<(), LexError> {
        let end = self.src.len();
        let q = self.src[self.pos];
        self.pos += 1;
        let start = self.pos;
        while self.pos < end && self.src[self.pos] != q {
            if self.src[self.pos] == b'\n' {
                return Err(LexError(format!(
                    "baris {}: string tidak ditutup",
                    self.line
                )));
            }
            if self.src[self.pos] == b'\\' {
                self.pos += 1;
            }
            self.pos += 1;
        }
        if self.pos >= end || self.src[self.pos] != q {
            return Err(LexError(format!(
                "baris {}: string tidak ditutup",
                self.line
            )));
        }
        let text = unescape(&self.src[start..self.pos], q)?;
        self.pos += 1;
        self.push(TK_STR, Some(text), 0, tcol);
        Ok(())
    }

    fn operator(&mut self, tcol: u32) -> bool {
        let p0 = self.peek(0);
        let p1 = self.peek(1);
        let p2 = self.peek(2);
        let p3 = self.peek(3);
        let (ty, len) = match (p0, p1, p2, p3) {
            (b'&', b'&', _, _) => (T_AND, 2),
            (b'|', b'|', _, _) => (T_OR, 2),
            (b'=', b'=', _, _) => (T_EQ, 2),
            (b'!', b'=', _, _) => (T_NE, 2),
            (b'<', b'=', _, _) => (T_LE, 2),
            (b'>', b'=', _, _) => (T_GE, 2),
            (b'+', b'+', _, _) => (T_PP, 2),
            (b'-', b'-', _, _) => (T_MM, 2),
            (b'+', b'=', _, _) => (T_ADDEQ, 2),
            (b'-', b'=', _, _) => (T_SUBEQ, 2),
            (b'*', b'=', _, _) => (T_MULEQ, 2),
            (b'/', b'=', _, _) => (T_DIVEQ, 2),
            (b'%', b'=', _, _) => (T_MODEQ, 2),
            (b'=', b'>', _, _) => (T_ARROW, 2),
            (b'&', b'=', _, _) => (T_ANDEQ, 2),
            (b'|', b'=', _, _) => (T_OREQ, 2),
            (b'^', b'=', _, _) => (T_XOREQ, 2),
            (b'<', b'<', b'=', _) => (T_SHLEQ, 3),
            (b'<', b'<', _, _) => (T_SHL, 2),
            (b'>', b'>', b'>', b'=') => (T_USHREQ, 4),
            (b'>', b'>', b'>', _) => (T_USHR, 3),
            (b'>', b'>', b'=', _) => (T_SHREQ, 3),
            (b'>', b'>', _, _) => (T_SHR, 2),
            (b':', b':', _, _) => (T_DCOLON, 2),
            _ => {
                if p0 != 0 && b"+-*/%(){};:,.=!<>[]&|^~?".contains(&p0) {
                    (u16::from(p0), 1)
                } else {
                    return false;
                }
            }
        };
        self.pos += len;
        self.push(ty, None, 0, tcol);
        true
    }
}

/// Mirrors `scan_tpl`: `*pp` enters at the opening backtick and leaves just
/// past the matching closing backtick. Newlines bump `line` only.
fn scan_template(src: &[u8], pp: &mut usize, line: &mut u32) {
    let end = src.len();
    let mut p = *pp;
    p += 1;
    let mut depth = 0i32;
    while p < end {
        if src[p] == b'\\' && p + 1 < end {
            if src[p + 1] == b'\n' {
                *line += 1;
            }
            p += 2;
            continue;
        }
        if src[p] == b'`' {
            if depth == 0 {
                p += 1;
                *pp = p;
                return;
            }
            scan_template(src, &mut p, line);
            continue;
        }
        if depth > 0 && (src[p] == b'"' || src[p] == b'\'') {
            let q = src[p];
            p += 1;
            while p < end && src[p] != q {
                if src[p] == b'\\' && p + 1 < end {
                    p += 1;
                }
                p += 1;
            }
            if p < end {
                p += 1;
            }
            continue;
        }
        if src[p] == b'{' {
            depth += 1;
        } else if src[p] == b'}'
            && depth > 0 {
                depth -= 1;
            }
        if src[p] == b'\n' {
            *line += 1;
        }
        p += 1;
    }
}

/// Decodes escapes inside a quoted literal; `endq` stops the scan.
fn unescape(src: &[u8], endq: u8) -> Result<Vec<u8>, LexError> {
    let mut out = Vec::with_capacity(src.len() + 1);
    let n = src.len();
    let mut i = 0;
    while i < n && src[i] != endq {
        if src[i] == b'\\' && i + 1 < n {
            let c = src[i + 1];
            i += 2;
            match c {
                b'n' => out.push(b'\n'),
                b't' => out.push(b'\t'),
                b'r' => out.push(b'\r'),
                b'0' => return Err(LexError("literal string: escape \\0 tidak didukung".into())),
                b'x' => {
                    if i + 2 <= n && is_hex(src[i]) && is_hex(src[i + 1]) {
                        out.push(hex_pair(src[i], src[i + 1]));
                        i += 2;
                    } else {
                        return Err(LexError("literal string: escape \\x tidak valid".into()));
                    }
                }
                b'u' => {
                    if i + 4 <= n
                        && is_hex(src[i])
                        && is_hex(src[i + 1])
                        && is_hex(src[i + 2])
                        && is_hex(src[i + 3])
                    {
                        let code = u32::from(hex_pair(src[i], src[i + 1])) << 8
                            | u32::from(hex_pair(src[i + 2], src[i + 3]));
                        push_utf8(&mut out, code);
                        i += 4;
                    } else {
                        return Err(LexError("literal string: escape \\u tidak valid".into()));
                    }
                }
                other => out.push(other),
            }
        } else {
            out.push(src[i]);
            i += 1;
        }
    }
    Ok(out)
}

fn hex_pair(a: u8, b: u8) -> u8 {
    (hex_val(a) << 4) | hex_val(b)
}

fn hex_val(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        _ => b - b'A' + 10,
    }
}

fn push_utf8(out: &mut Vec<u8>, code: u32) {
    if code <= 0x7F {
        out.push(code as u8);
    } else if code <= 0x7FF {
        out.push(0xC0 | (code >> 6) as u8);
        out.push(0x80 | (code & 0x3F) as u8);
    } else if code <= 0xFFFF {
        out.push(0xE0 | (code >> 12) as u8);
        out.push(0x80 | ((code >> 6) & 0x3F) as u8);
        out.push(0x80 | (code & 0x3F) as u8);
    } else {
        out.push(0xF0 | (code >> 18) as u8);
        out.push(0x80 | ((code >> 12) & 0x3F) as u8);
        out.push(0x80 | ((code >> 6) & 0x3F) as u8);
        out.push(0x80 | (code & 0x3F) as u8);
    }
}

/// Decimal or `0x`/`0b` digits to an integer, saturating like `strtoull`.
fn parse_uint(digits: &[u8], base: u32) -> u128 {
    match base {
        2 => {
            let mut v = 0u128;
            for &b in &digits[2..] {
                v = v.saturating_mul(2).saturating_add(u128::from(b - b'0'));
            }
            v
        }
        16 => {
            let mut v = 0u128;
            for &b in &digits[2..] {
                v = v
                    .saturating_mul(16)
                    .saturating_add(u128::from(hex_val(b)));
            }
            v
        }
        _ => {
            let mut v = 0u128;
            for &b in digits {
                v = v
                    .saturating_mul(10)
                    .saturating_add(u128::from(b - b'0'));
            }
            v
        }
    }
}

/// `strtod` over the digits the lexer accepted.
///
/// Rust's float parser is correctly rounded like glibc, so the bits match;
/// the one C behaviour to keep is that a trailing `e`/`e+` with no exponent
/// digits ends the conversion instead of failing it (`strtod("1e") == 1.0`).
fn parse_double(digits: &[u8]) -> f64 {
    let text = String::from_utf8_lossy(digits);
    if let Ok(value) = text.parse::<f64>() {
        return value;
    }
    let bytes = digits;
    if let Some(pos) = bytes.iter().position(|&b| b == b'e' || b == b'E') {
        let mut cut = pos;
        if cut + 1 < bytes.len() && (bytes[cut + 1] == b'+' || bytes[cut + 1] == b'-') {
            cut += 1;
        }
        if cut + 1 >= bytes.len() || !is_digit(bytes[cut + 1]) {
            let head = String::from_utf8_lossy(&bytes[..pos]);
            return head.parse::<f64>().unwrap_or(0.0);
        }
    }
    0.0
}
