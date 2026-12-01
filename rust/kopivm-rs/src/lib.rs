//! Rust port of the Kopi bytecode VM (`kopivm`).
//!
//! Reference implementation: `vm/kopivm.c`, `vm/vm_core.inc` and
//! `vm/vm_ops_base.inc`, `vm_ops_num.inc`, `vm_ops_fast.inc`,
//! `vm_ops_net_common.inc`.

#![deny(missing_docs)]

pub mod audio;
pub mod cli;
pub mod dl;
pub mod gfx;
pub mod gl;
pub mod graph_viewer;
pub mod host;
pub mod kbc;
pub mod os;
pub mod scan;
pub mod vm;
pub mod vk;

pub use kbc::{parse, Method, ParseError, Program};
pub use scan::unported_builtin;
pub use vm::{Output, Vm, VmError};
