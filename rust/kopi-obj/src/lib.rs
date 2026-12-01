//! `kopi-obj` — self-contained x86-64 assembler + ELF64 object writer.
//!
//! This crate replaces the external `as` step for the `-t obj` target. It
//! consumes the same `.s` text that `kopicc -t x64` emits, so the verified
//! assembly back end stays untouched.

pub mod asm;
pub mod elf;
pub mod obf;
pub mod sha256;

pub use asm::{Assembled, assemble, assemble_with_options};
