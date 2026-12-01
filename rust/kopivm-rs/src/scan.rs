//! Static scan of a loaded program for bytecode the Rust VM cannot execute.
//!
//! The Rust interpreter implements every opcode the C compiler emits and the
//! native builtins `Net.*` 0-66. Everything from 67 up is the GPU/audio/input
//! surface (`vm/vm_ops_gfx.inc`), which is not ported yet. `kopi run` uses this
//! scan to hand such programs back to the C VM instead of failing halfway.

use crate::kbc::Program;

/// Operand byte count for each opcode, or `None` when the operand size depends
/// on the instruction's own bytes (`NEWCLO`, `NET`).
fn fixed_width(op: u8) -> Option<usize> {
    Some(match op {
        0 => 0,   // HALT
        1 => 4,   // ICONST
        2 => 2,   // ILOAD
        3 => 2,   // ISTORE
        4 => 0,   // POP
        5..=17 => 0,
        18..=21 => 4, // JMP, JMPF, JMPT, CALL
        22 => 0,      // RET
        23 | 24 => 0, // PRINTILN, PRINTI
        25 | 26 => 2, // PRINTSLN, PRINTS
        27 => return None, // NEWCLO
        28 | 29 => 2,      // CALLIND, ENVLOAD
        30..=33 => 0,      // IDXR, IDXW, ALEN, NEWARR
        34 => return None, // NET
        35..=41 => 0,
        42 => 8, // ICONST64
        43..=79 => 0,
        80 => 2, // CONV
        81 => 1, // NORM
        82 => 2, // PRINTNUM
        83 => 1, // PRINTBUF
        84 => 2, // LINE
        85 => 2, // SRCFILE
        86 => 0, // IDXB
        87 => 1, // PRINTSTR
        88 | 89 => 0, // MARK, MRESET
        90 => 4,      // RENTER
        91 => 0,      // RLEAVE
        92 | 93 => 12, // CMP_JMPT, CMP_JMPF
        94 => 7,       // IINC
        95 => 6,       // BIN_L
        96 => 4,       // OP_STORE
        97 | 98 => 4,  // IDXR_L, IDXW_L
        99 => 16,      // LOOP
        100 => 14,     // LOOP_R
        101 => 10,     // MULADD
        102 => 5,      // ADDSHR
        103..=106 => 0, // NEWARR_B, IDXR_B, IDXR_UB, IDXW_B
        107 => 4,       // TRYENTER
        108 | 109 => 0, // TRYLEAVE, THROW
        110 => 4,       // BOUNDS_CHECK
        _ => return None,
    })
}

fn read16(code: &[u8], at: usize) -> Option<u16> {
    let lo = *code.get(at)?;
    let hi = *code.get(at + 1)?;
    Some(u16::from(lo) | (u16::from(hi) << 8))
}

/// `Net.*` builtins the Rust VM implements: the core 0-66 range plus the
/// OS-level extension calls ported so far.
fn ported(bi: u16) -> bool {
    bi <= 66
        || matches!(
            bi,
            80..=89
                | 90..=96
                | 100
                | 101
                | 102
                | 110
                | 111
                | 112
                | 113
                | 120
                | 121
                | 122
                | 123
                | 124
                | 125..=142
                | 143
                | 144..=170
                | 171
                | 152
        )
}

/// Walks one method's code and returns the first thing the Rust VM cannot run.
///
/// `Some(bi)` means a `Net.*` builtin without a Rust implementation; `Some(u16::MAX)`
/// means the instruction stream does not decode (unknown opcode or truncated
/// operand), which also has to go to the C VM.
fn scan_method(code: &[u8]) -> Option<u16> {
    let mut pc = 0usize;
    while pc < code.len() {
        let op = code[pc];
        pc += 1;
        if op == 34 {
            // NET: builtin id, plus a constant-pool index for bytes/openr.
            let bi = read16(code, pc)?;
            pc += 2;
            if bi == 5 || bi == 6 {
                read16(code, pc)?;
                pc += 2;
            }
            if !ported(bi) {
                return Some(bi);
            }
            continue;
        }
        if op == 27 {
            // NEWCLO: callee, capture count, then one slot per capture.
            let ncap = read16(code, pc + 2)?;
            pc += 4 + 2 * usize::from(ncap);
            continue;
        }
        let width = fixed_width(op)?;
        if pc + width > code.len() {
            return Some(u16::MAX);
        }
        pc += width;
    }
    None
}

/// Returns the first unported `Net.*` builtin used by `prog`, if any.
#[must_use]
pub fn unported_builtin(prog: &Program) -> Option<u16> {
    prog.methods.iter().find_map(|m| scan_method(&m.code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    fn corpus(dir: &str) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        let Ok(entries) = std::fs::read_dir(dir) else {
            return out;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "kbc") {
                if let Ok(bytes) = std::fs::read(&path) {
                    out.push((path.display().to_string(), bytes));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn every_corpus_method_decodes_exactly() {
        let files = corpus("../oracle/corpus");
        if files.is_empty() {
            return;
        }
        let mut checked = 0;
        for (name, bytes) in &files {
            let prog = parse(bytes).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            for m in &prog.methods {
                let r = scan_method(&m.code);
                assert!(
                    r != Some(u16::MAX),
                    "{name}: method {} does not decode",
                    String::from_utf8_lossy(&m.name)
                );
                checked += 1;
            }
        }
        assert!(checked > 1000, "only {checked} methods scanned");
    }

    #[test]
    fn gfx_programs_are_flagged() {
        let files = corpus("../oracle/corpus");
        if files.is_empty() {
            return;
        }
        let flagged: Vec<String> = files
            .iter()
            .filter_map(|(name, bytes)| {
                let prog = parse(bytes).ok()?;
                unported_builtin(&prog).map(|_| name.clone())
            })
            .collect();
        // Seven corpus programs mention the GPU/audio surface; four of them
        // actually reach it at run time (androidvmtest, audiotest, bench,
        // renderbackendtest), the rest keep it on untaken paths.
        assert_eq!(flagged.len(), 7, "{flagged:?}");
        for name in [
            "androidvmtest.kbc",
            "audiotest.kbc",
            "bench.kbc",
            "renderbackendtest.kbc",
        ] {
            assert!(
                flagged.iter().any(|f| f.ends_with(name)),
                "{name} not flagged"
            );
        }
    }
}
