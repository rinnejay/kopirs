//! Rust port of the Kopi compiler (`kopicc`).
//!
//! Reference implementation: `src/lex.c`, `src/parse*.inc`, `src/gen_vm.c`,
//! `src/gen_a64.c`, `src/gen_x64.c`. Output must stay byte-identical with the
//! C compiler so the recorded `.kbc` corpus keeps replaying.

#![deny(missing_docs)]

pub mod ast;
pub mod cfmt;
pub mod diag;
pub mod driver;
pub mod gen_a64;
pub mod gen_vm;
pub mod gen_x64;
pub mod graph;
pub mod lexer;
pub mod parser;
pub mod token;
pub mod ty;
pub mod units;

pub use driver::Options;
pub use gen_vm::GenVm;
pub use lexer::{lex_file, lex_text, LexError};
pub use parser::parse_all;
pub use parser::parse_all_header;
pub use token::{Tok, T_EOF, T_ID, T_NUM, TK_STR, TK_TSTR};
pub use units::units_load_many;

/// Replaces the extension of the first source with `ext`, like `basename_ext`.
#[must_use]
pub fn basename_ext(path: &str, ext: &str) -> String {
    let base = path.rsplit('/').next().unwrap_or(path);
    let stem = match base.rfind('.') {
        Some(i) if i > 0 => &base[..i],
        _ => base,
    };
    format!("{stem}{ext}")
}
