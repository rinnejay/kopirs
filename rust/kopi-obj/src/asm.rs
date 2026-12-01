//! Self-contained GNU-as-subset assembler for the x86-64 assembly emitted by
//! `kopicc -t x64`.
//!
//! The emitter only produces a small, fixed slice of GAS syntax, so this
//! assembler covers exactly that slice (plus its obvious neighbours) and turns
//! it into an ELF64 `ET_REL` object without invoking `as`.
//!
//! Pipeline: parse → layout with branch relaxation → encode → relocate.

use std::collections::{HashMap, HashSet};

use crate::elf::{self, Reloc, Symbol};

/// Text section slot.
const TEXT: usize = 0;
/// Data section slot.
const DATA: usize = 1;
/// BSS section slot.
const BSS: usize = 2;
/// Read-only data section slot.
const RODATA: usize = 3;

/// Register class.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    /// General purpose register.
    Gpr,
    /// SSE register.
    Xmm,
}

/// A parsed register.
#[derive(Clone, Copy, Debug)]
pub struct Reg {
    /// Hardware number (0-15).
    pub id: u8,
    /// Width in bytes (1, 2, 4, 8) or 16 for XMM.
    pub size: u8,
    /// Register class.
    pub class: Class,
}

/// A parsed memory operand (`disp(base,index,scale)`).
#[derive(Clone, Debug, Default)]
pub struct MemRef {
    /// Constant displacement.
    pub disp: i64,
    /// Base register.
    pub base: Option<Reg>,
    /// Index register.
    pub index: Option<Reg>,
    /// Scale (1, 2, 4 or 8).
    pub scale: u8,
    /// True for `sym(%rip)`.
    pub rip: bool,
    /// Symbolic displacement.
    pub sym: Option<String>,
}

/// One instruction operand.
#[derive(Clone, Debug)]
pub enum Operand {
    /// Register.
    Reg(Reg),
    /// Immediate (`$n`).
    Imm(i64),
    /// Memory reference.
    Mem(MemRef),
    /// Indirect register (`*%rax`).
    Indirect(Reg),
    /// Bare symbol (branch/call target).
    Sym(String),
}

/// A relocation produced while encoding, relative to the instruction start.
#[derive(Clone, Debug)]
struct Fixup {
    offset: usize,
    sym: String,
    rtype: u32,
    addend: i64,
}

/// Strips a GAS relocation suffix such as `@PLT` or `@GOTPCREL` and returns the
/// bare symbol name plus the relocation type it implies.
fn split_reloc_suffix(sym: &str) -> (String, u32) {
    if let Some(name) = sym.strip_suffix("@GOTPCREL") {
        (name.to_string(), elf::R_X86_64_REX_GOTPCRELX)
    } else if let Some(name) = sym.strip_suffix("@GOTPCRELX") {
        (name.to_string(), elf::R_X86_64_REX_GOTPCRELX)
    } else if let Some(name) = sym.strip_suffix("@PLT") {
        (name.to_string(), elf::R_X86_64_PLT32)
    } else {
        (sym.to_string(), elf::R_X86_64_PC32)
    }
}

/// A directive that contributes bytes.
#[derive(Clone, Debug)]
enum DataDir {
    Quad(i64),
    QuadSym(String),
    Bytes(Vec<u8>),
}

/// One parsed source item.
#[derive(Clone, Debug)]
enum Item {
    Label {
        name: String,
        section: usize,
    },
    Instr(Instr),
    Data {
        dir: DataDir,
        section: usize,
    },
    Align {
        align: u64,
        section: usize,
    },
}

/// A parsed instruction.
#[derive(Clone, Debug)]
struct Instr {
    mn: String,
    ops: Vec<Operand>,
    lock: bool,
    section: usize,
    /// Short form for branches (rel8).
    short: bool,
}

/// A `.comm` declaration.
#[derive(Clone, Debug)]
struct Common {
    name: String,
    size: u64,
    align: u64,
}

/// Parsed program plus globals.
struct Program {
    items: Vec<Item>,
    globals: Vec<String>,
    commons: Vec<Common>,
}

/// Result of assembling.
pub struct Assembled {
    /// Object file bytes.
    pub bytes: Vec<u8>,
    /// Number of instructions encoded.
    pub instructions: usize,
    /// Number of relocation entries.
    pub relocations: usize,
}

/// Assembles `text` into an ELF64 relocatable object.
///
/// # Errors
///
/// Returns a human readable message when a line cannot be parsed or an
/// instruction has an unsupported operand shape.
pub fn assemble(text: &[u8]) -> Result<Assembled, String> {
    assemble_with_options(text, false)
}

/// Assembles `text`, optionally applying the protection pass.
///
/// Protection hides every internal symbol (local binding + hashed name) and
/// appends `.note.kopi` with the SHA-256 of the final `.text` segment.
///
/// # Errors
///
/// Same as [`assemble`].
pub fn assemble_with_options(text: &[u8], protect: bool) -> Result<Assembled, String> {
    let obfuscated = if protect {
        crate::obf::encrypt_strings(text)
    } else {
        None
    };
    let prog = parse(obfuscated.as_deref().unwrap_or(text))?;
    let globals: HashSet<String> = prog.globals.iter().cloned().collect();
    let mut prog = prog;
    let mut items = std::mem::take(&mut prog.items);
    resolve_numeric_labels(&mut items);

    let instr_count = items
        .iter()
        .filter(|item| matches!(item, Item::Instr(_)))
        .count();

    let mut sizes: Vec<u64> = vec![0; items.len()];
    let mut offsets: Vec<u64> = vec![0; items.len()];
    let mut labels: HashMap<String, (usize, u64)> = HashMap::new();

    for _ in 0..64 {
        layout(&items, &mut sizes, &mut offsets, &mut labels);
        let mut changed = false;
        let mut to_shrink = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let Item::Instr(instr) = item else { continue };
            if !instr.short || !relaxable(&instr.mn) {
                continue;
            }
            let Some((target_section, target_off)) = branch_target(instr, &labels) else {
                continue;
            };
            if target_section != instr.section {
                to_shrink.push(i);
                continue;
            }
            let disp = target_off as i64 - (offsets[i] as i64 + 2);
            if !(-128..=127).contains(&disp) {
                to_shrink.push(i);
            }
        }
        for i in to_shrink {
            shrink(&mut items, i, &mut changed);
        }
        if !changed {
            break;
        }
    }

    if std::env::var_os("KOPI_OBJ_DEBUG").is_some() {
        for (i, item) in items.iter().enumerate() {
            let Item::Instr(instr) = item else { continue };
            if !relaxable(&instr.mn) || instr.short {
                continue;
            }
            let Some(Operand::Sym(name)) = instr.ops.first() else { continue };
            let Some((sec, off)) = labels.get(name).copied() else { continue };
            if sec != instr.section {
                continue;
            }
            let disp = off as i64 - (offsets[i] as i64 + 2);
            if (-128..=127).contains(&disp) {
                eprintln!(
                    "obj: long branch {name} at {:#x} disp {disp} (should be short)",
                    offsets[i]
                );
            }
        }
    }

    // Final encode.
    let mut text_bytes: Vec<u8> = Vec::new();
    let mut data_bytes: Vec<u8> = Vec::new();
    let mut rodata_bytes: Vec<u8> = Vec::new();
    let mut pending: Vec<(usize, Fixup)> = Vec::new();

    for (i, item) in items.iter().enumerate() {
        match item {
            Item::Instr(instr) => {
                let (mut bytes, fixups) =
                    encode_instr(instr, offsets[i], &labels, &globals, instr.section)?;
                // GAS resolves references to local labels in the same section
                // inline; only global/undefined/cross-section targets keep a
                // relocation.
                let mut kept = Vec::new();
                for f in fixups {
                    let inline = labels.get(&f.sym).copied().filter(|(sec, _)| {
                        *sec == instr.section && !globals.contains(&f.sym)
                    });
                    if let Some((_, target_off)) = inline {
                        let p = offsets[i] + f.offset as u64;
                        let value = target_off as i64 + f.addend - p as i64;
                        let at = f.offset;
                        if at + 4 <= bytes.len() {
                            bytes[at..at + 4].copy_from_slice(&(value as i32).to_le_bytes());
                        }
                    } else {
                        kept.push(f);
                    }
                }
                let target = match instr.section {
                    DATA => &mut data_bytes,
                    RODATA => &mut rodata_bytes,
                    _ => &mut text_bytes,
                };
                target.extend_from_slice(&bytes);
                for mut f in kept {
                    f.offset += offsets[i] as usize;
                    pending.push((instr.section, f));
                }
            }
            Item::Data { dir, section } => {
                let target = match *section {
                    DATA => &mut data_bytes,
                    RODATA => &mut rodata_bytes,
                    _ => &mut text_bytes,
                };
                match dir {
                    DataDir::Quad(v) => target.extend_from_slice(&v.to_le_bytes()),
                    DataDir::QuadSym(name) => {
                        let pos = target.len();
                        target.extend_from_slice(&[0u8; 8]);
                        pending.push((
                            *section,
                            Fixup {
                                offset: pos,
                                sym: name.clone(),
                                rtype: elf::R_X86_64_64,
                                addend: 0,
                            },
                        ));
                    }
                    DataDir::Bytes(bytes) => target.extend_from_slice(bytes),
                }
            }
            Item::Align { align, section } => {
                let target = match *section {
                    DATA => &mut data_bytes,
                    RODATA => &mut rodata_bytes,
                    _ => &mut text_bytes,
                };
                let pad = pad_to(target.len(), *align);
                target.extend(std::iter::repeat_n(0u8, pad));
            }
            Item::Label { .. } => {}
        }
    }

    // `.comm` symbols stay `SHN_COMMON`: the linker allocates them, so `.bss`
    // itself stays empty (exactly like GNU as).
    let bss_size = 0;
    let mut aligns = [1u64; 4];
    for item in &items {
        if let Item::Align { align, section } = item {
            aligns[*section] = aligns[*section].max(*align);
        }
    }

    let (mut symbols, mut first_global) = build_symbols(&prog, &labels, &pending);
    let (mut text_relocs, mut data_relocs) = resolve_relocs(&symbols, &pending);
    let note = if protect {
        apply_protection(
            &mut symbols,
            &mut first_global,
            &mut text_relocs,
            &mut data_relocs,
            &text_bytes,
        )
    } else {
        None
    };

    let object = elf::Object {
        text: text_bytes,
        data: data_bytes,
        rodata: rodata_bytes,
        bss_size,
        aligns,
        symbols,
        first_global,
        text_relocs,
        data_relocs,
        rodata_relocs: Vec::new(),
        note,
    };
    let bytes = elf::write_object(&object);
    Ok(Assembled {
        bytes,
        instructions: instr_count,
        relocations: pending.len(),
    })
}

fn relaxable(mn: &str) -> bool {
    mn == "jmp" || condition_code(mn).is_some()
}

fn shrink(items: &mut [Item], i: usize, changed: &mut bool) {
    if let Item::Instr(instr) = &mut items[i] {
        if instr.short {
            instr.short = false;
            *changed = true;
        }
    }
}

fn branch_target(instr: &Instr, labels: &HashMap<String, (usize, u64)>) -> Option<(usize, u64)> {
    let Some(Operand::Sym(name)) = instr.ops.first() else {
        return None;
    };
    labels.get(name).copied()
}

fn pad_to(value: usize, align: u64) -> usize {
    let align = usize::try_from(align).unwrap_or(1).max(1);
    if align <= 1 {
        0
    } else {
        (align - value % align) % align
    }
}

/// Assigns per-item offsets and records label positions.
fn layout(
    items: &[Item],
    sizes: &mut [u64],
    offsets: &mut [u64],
    labels: &mut HashMap<String, (usize, u64)>,
) {
    labels.clear();
    let mut cursors = [0u64; 4];
    for (i, item) in items.iter().enumerate() {
        let section = item_section(item);
        offsets[i] = cursors[section];
        let size = match item {
            Item::Label { name, section } => {
                labels.insert(name.clone(), (*section, cursors[*section]));
                0
            }
            Item::Instr(instr) => instr_size(instr),
            Item::Data { dir, .. } => match dir {
                DataDir::Quad(_) | DataDir::QuadSym(_) => 8,
                DataDir::Bytes(bytes) => bytes.len() as u64,
            },
            Item::Align { align, section } => {
                pad_to(cursors[*section] as usize, *align) as u64
            }
        };
        sizes[i] = size;
        cursors[section] += size;
    }
}

fn item_section(item: &Item) -> usize {
    match item {
        Item::Label { section, .. }
        | Item::Data { section, .. }
        | Item::Align { section, .. } => *section,
        Item::Instr(instr) => instr.section,
    }
}

fn instr_size(instr: &Instr) -> u64 {
    if relaxable(&instr.mn) && matches!(instr.ops.first(), Some(Operand::Sym(_))) {
        if instr.short {
            return 2;
        }
        return if instr.mn == "jmp" { 5 } else { 6 };
    }
    encode_instr(instr, 0, &HashMap::new(), &HashSet::new(), instr.section)
        .map_or(0, |(bytes, _)| bytes.len() as u64)
}

fn condition_code(mn: &str) -> Option<u8> {
    Some(match mn {
        "je" => 0x4,
        "jne" => 0x5,
        "jl" => 0xc,
        "jge" => 0xd,
        "jle" => 0xe,
        "jg" => 0xf,
        "jb" => 0x2,
        "jae" => 0x3,
        "jbe" => 0x6,
        "ja" => 0x7,
        "js" => 0x8,
        "jns" => 0x9,
        "jp" => 0xa,
        "jnp" => 0xb,
        _ => return None,
    })
}

fn setcc_opcode(mn: &str) -> Option<u8> {
    Some(match mn {
        "sete" => 0x4,
        "setne" => 0x5,
        "setl" => 0xc,
        "setge" => 0xd,
        "setle" => 0xe,
        "setg" => 0xf,
        "setb" => 0x2,
        "setae" => 0x3,
        "setbe" => 0x6,
        "seta" => 0x7,
        "sets" => 0x8,
        "setns" => 0x9,
        "setp" => 0xa,
        "setnp" => 0xb,
        _ => return None,
    })
}

// ── encoding ────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Default)]
struct Rex {
    w: bool,
    r: bool,
    x: bool,
    b: bool,
    force: bool,
}

fn assemble_bytes(prefixes: &[u8], rex: Rex, opcode: &[u8], tail: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(prefixes.len() + 4 + tail.len());
    out.extend_from_slice(prefixes);
    if rex.w || rex.r || rex.x || rex.b || rex.force {
        out.push(
            0x40 | (u8::from(rex.w) << 3)
                | (u8::from(rex.r) << 2)
                | (u8::from(rex.x) << 1)
                | u8::from(rex.b),
        );
    }
    out.extend_from_slice(opcode);
    out.extend_from_slice(tail);
    out
}

fn header_len(prefixes: &[u8], rex: Rex, opcode: &[u8]) -> usize {
    prefixes.len()
        + usize::from(rex.w || rex.r || rex.x || rex.b || rex.force)
        + opcode.len()
}

fn rm_encoding(
    reg: u8,
    rm: &Operand,
) -> Result<(Rex, Vec<u8>, Vec<(usize, String, i64, u32)>), String> {
    match rm {
        Operand::Reg(r) => Ok((
            Rex {
                r: reg >= 8,
                b: r.id >= 8,
                ..Rex::default()
            },
            vec![0xC0 | ((reg & 7) << 3) | (r.id & 7)],
            Vec::new(),
        )),
        Operand::Mem(m) => mem_encoding(reg, m),
        other => Err(format!("operand memori tidak didukung: {other:?}")),
    }
}

fn mem_encoding(
    reg: u8,
    m: &MemRef,
) -> Result<(Rex, Vec<u8>, Vec<(usize, String, i64, u32)>), String> {
    let mut out = Vec::new();
    let mut fixups = Vec::new();
    let mut rex = Rex {
        r: reg >= 8,
        ..Rex::default()
    };
    if m.rip || (m.base.is_none() && m.index.is_none()) {
        out.push(((reg & 7) << 3) | 0x05);
        let pos = out.len();
        out.extend_from_slice(&[0u8; 4]);
        if let Some(sym) = &m.sym {
            let (name, rtype) = split_reloc_suffix(sym);
            fixups.push((pos, name, -4 + m.disp, rtype));
        } else {
            out[pos..pos + 4].copy_from_slice(&(m.disp as i32).to_le_bytes());
        }
        return Ok((rex, out, fixups));
    }
    let base = m.base.ok_or_else(|| "memori tanpa base".to_string())?;
    rex.b = base.id >= 8;
    if let Some(index) = m.index {
        rex.x = index.id >= 8;
    }
    let b = base.id & 7;
    let needs_sib = m.index.is_some() || b == 4;
    let disp = m.disp;
    let modbits = if disp == 0 && b != 5 {
        0
    } else if (-128..=127).contains(&disp) {
        1
    } else {
        2
    };
    let rm_field = if needs_sib { 4 } else { b };
    out.push((modbits << 6) | ((reg & 7) << 3) | rm_field);
    if needs_sib {
        let scale = match m.scale {
            1 => 0,
            2 => 1,
            4 => 2,
            8 => 3,
            other => return Err(format!("skala SIB tidak valid: {other}")),
        };
        let index_field = m.index.map_or(4, |r| r.id & 7);
        out.push((scale << 6) | (index_field << 3) | b);
    }
    match modbits {
        1 => out.push(disp as u8),
        2 => out.extend_from_slice(&(disp as i32).to_le_bytes()),
        _ => {}
    }
    Ok((rex, out, fixups))
}

fn push_imm(out: &mut Vec<u8>, value: i64, size: u8) {
    match size {
        1 => out.push(value as u8),
        2 => out.extend_from_slice(&(value as i16).to_le_bytes()),
        4 => out.extend_from_slice(&(value as i32).to_le_bytes()),
        _ => out.extend_from_slice(&value.to_le_bytes()),
    }
}

fn imm_size(value: i64) -> u8 {
    if (-128..=127).contains(&value) {
        1
    } else if i32::try_from(value).is_ok() {
        4
    } else {
        8
    }
}

fn force_rex_for(regs: &[Reg]) -> bool {
    regs.iter()
        .any(|r| r.class == Class::Gpr && r.size == 1 && (4..=7).contains(&r.id))
}

fn gpr(op: &Operand) -> Option<Reg> {
    match op {
        Operand::Reg(r) if r.class == Class::Gpr => Some(*r),
        _ => None,
    }
}

fn xmm(op: &Operand) -> Option<Reg> {
    match op {
        Operand::Reg(r) if r.class == Class::Xmm => Some(*r),
        _ => None,
    }
}

fn imm(op: &Operand) -> Option<i64> {
    match op {
        Operand::Imm(v) => Some(*v),
        _ => None,
    }
}

fn is_mem(op: &Operand) -> bool {
    matches!(op, Operand::Mem(_))
}

fn is_reg(op: &Operand) -> bool {
    matches!(op, Operand::Reg(_))
}

fn push_fixups(
    dst: &mut Vec<Fixup>,
    header: usize,
    fix: Vec<(usize, String, i64, u32)>,
    rtype: u32,
) {
    for (pos, sym, addend, explicit) in fix {
        dst.push(Fixup {
            offset: header + pos,
            sym,
            rtype: if explicit == elf::R_X86_64_PC32 {
                rtype
            } else {
                explicit
            },
            addend,
        });
    }
}

/// Builds an instruction and lifts its tail-relative fixups to instruction
/// offsets.
fn finish(
    prefixes: &[u8],
    rex: Rex,
    opcode: &[u8],
    tail: Vec<u8>,
    fix: Vec<(usize, String, i64, u32)>,
) -> (Vec<u8>, Vec<(usize, String, i64, u32)>) {
    let header = header_len(prefixes, rex, opcode);
    let total = header + tail.len();
    let bytes = assemble_bytes(prefixes, rex, opcode, &tail);
    // RIP-relative displacements are measured from the end of the whole
    // instruction, so any bytes after the disp32 field (e.g. an immediate)
    // extend the addend by their size.
    let lifted = fix
        .into_iter()
        .map(|(pos, sym, addend, rtype)| {
            let at = header + pos;
            (at, sym, addend + at as i64 + 4 - total as i64, rtype)
        })
        .collect();
    (bytes, lifted)
}

fn encode_instr(
    instr: &Instr,
    instr_off: u64,
    labels: &HashMap<String, (usize, u64)>,
    globals: &HashSet<String>,
    section: usize,
) -> Result<(Vec<u8>, Vec<Fixup>), String> {
    let mn = instr.mn.as_str();
    let ops = &instr.ops;

    if mn == "jmp" || condition_code(mn).is_some() {
        return encode_jump(instr, instr_off, labels, section);
    }
    if mn == "call" {
        return encode_call(instr, instr_off, labels, globals, section);
    }

    let mut fixups: Vec<Fixup> = Vec::new();
    let out = match mn {
        "ret" => vec![0xC3],
        "nop" => vec![0x90],
        "syscall" => vec![0x0F, 0x05],
        "cltq" => vec![0x48, 0x98],
        "cltd" => vec![0x99],
        "cqto" => vec![0x48, 0x99],
        "pushq" => encode_push(ops)?,
        "popq" => {
            let Some(Operand::Reg(r)) = ops.first() else {
                return Err("popq: butuh register".into());
            };
            let rex = Rex {
                b: r.id >= 8,
                ..Rex::default()
            };
            assemble_bytes(&[], rex, &[0x58 + (r.id & 7)], &[])
        }
        "movabsq" => {
            let (Some(Operand::Imm(v)), Some(Operand::Reg(dst))) = (ops.first(), ops.get(1)) else {
                return Err("movabsq: butuh $imm, %reg".into());
            };
            let rex = Rex {
                w: true,
                b: dst.id >= 8,
                ..Rex::default()
            };
            assemble_bytes(&[], rex, &[0xB8 + (dst.id & 7)], &v.to_le_bytes())
        }
        "movl" | "movq" | "movw" | "movb" => {
            let (bytes, lifted) = encode_mov(mn, ops)?;
            push_fixups(&mut fixups, 0, lifted, elf::R_X86_64_PC32);
            bytes
        }
        "movslq" | "movsbq" | "movswq" | "movzbl" | "movzbq" | "movzwl" => {
            encode_movx(mn, ops)?
        }
        "movd" => encode_movd(ops)?,
        "leaq" => {
            let (Some(src), Some(Operand::Reg(dst))) = (ops.first(), ops.get(1)) else {
                return Err("leaq: butuh mem, %reg".into());
            };
            let (mut rex, tail, fix) = rm_encoding(dst.id, src)?;
            rex.w = true;
            let (bytes, lifted) = finish(&[], rex, &[0x8D], tail, fix);
            push_fixups(&mut fixups, 0, lifted, elf::R_X86_64_PC32);
            bytes
        }
        "xchgl" | "xchgq" => {
            let (Some(a), Some(b)) = (ops.first(), ops.get(1)) else {
                return Err("xchg: butuh dua operand".into());
            };
            // GAS folds `xchg %{e,r}ax, %r` into the one-byte `0x90+reg` form.
            if let (Some(x), Some(y)) = (gpr(a), gpr(b)) {
                let (acc, other) = if x.id == 0 {
                    (x, y)
                } else if y.id == 0 {
                    (y, x)
                } else {
                    (x, y)
                };
                if acc.id == 0 && acc.size == other.size {
                    let rex = Rex {
                        w: mn == "xchgq",
                        b: other.id >= 8,
                        ..Rex::default()
                    };
                    return Ok((
                        assemble_bytes(&[], rex, &[0x90 + (other.id & 7)], &[]),
                        Vec::new(),
                    ));
                }
            }
            let (reg, rm) = if is_reg(a) { (a, b) } else { (b, a) };
            let Some(reg) = gpr(reg) else {
                return Err("xchg: butuh register".into());
            };
            let (mut rex, tail, fix) = rm_encoding(reg.id, rm)?;
            rex.w = mn == "xchgq";
            let (bytes, lifted) = finish(&[], rex, &[0x87], tail, fix);
            push_fixups(&mut fixups, 0, lifted, elf::R_X86_64_PC32);
            bytes
        }
        "addl" | "addq" | "subl" | "subq" | "andb" | "andl" | "andq" | "orl" | "orq"
        | "xorl" | "xorq" | "cmpl" | "cmpq" | "cmpb" | "orb" => {
            let (bytes, lifted) = encode_arith(mn, ops)?;
            push_fixups(&mut fixups, 0, lifted, elf::R_X86_64_PC32);
            bytes
        }
        "testl" | "testq" | "testw" | "testb" => encode_test(mn, ops)?,
        "imull" | "imulq" => encode_imul(mn, ops)?,
        "negl" | "negq" | "notl" | "notq" | "incl" | "incq" | "decl" | "decq" | "idivl"
        | "idivq" | "divl" | "divq" => encode_unary(mn, ops)?,
        "shll" | "shlq" | "shrl" | "shrq" | "sarl" | "sarq" => encode_shift(mn, ops)?,
        "btcq" => {
            let (Some(Operand::Imm(v)), Some(Operand::Reg(r))) = (ops.first(), ops.get(1)) else {
                return Err("btcq: butuh $imm, %reg".into());
            };
            let rex = Rex {
                w: true,
                b: r.id >= 8,
                ..Rex::default()
            };
            assemble_bytes(
                &[],
                rex,
                &[0x0F, 0xBA],
                &[0xF8 | (r.id & 7), *v as u8],
            )
        }
        "cmpxchgq" | "cmpxchgl" => {
            let (Some(src), Some(dst)) = (ops.first(), ops.get(1)) else {
                return Err("cmpxchg: butuh dua operand".into());
            };
            let Some(reg) = gpr(src) else {
                return Err("cmpxchg: butuh register sumber".into());
            };
            let (mut rex, tail, fix) = rm_encoding(reg.id, dst)?;
            rex.w = mn == "cmpxchgq";
            let prefixes: &[u8] = if instr.lock { &[0xF0] } else { &[] };
            let (bytes, lifted) = finish(prefixes, rex, &[0x0F, 0xB1], tail, fix);
            push_fixups(&mut fixups, 0, lifted, elf::R_X86_64_PC32);
            bytes
        }
        _ if setcc_opcode(mn).is_some() => {
            let cond = setcc_opcode(mn).unwrap();
            let Some(Operand::Reg(r)) = ops.first() else {
                return Err("setcc: butuh register".into());
            };
            let rex = Rex {
                b: r.id >= 8,
                force: force_rex_for(&[*r]),
                ..Rex::default()
            };
            assemble_bytes(&[], rex, &[0x0F, 0x90 | cond], &[0xC0 | (r.id & 7)])
        }
        _ if sse_opcode(mn).is_some() => encode_sse(mn, ops)?,
        other => return Err(format!("mnemonic tidak didukung: {other}")),
    };

    Ok((out, fixups))
}

fn encode_push(ops: &[Operand]) -> Result<Vec<u8>, String> {
    match ops.first() {
        Some(Operand::Reg(r)) => {
            let rex = Rex {
                b: r.id >= 8,
                ..Rex::default()
            };
            Ok(assemble_bytes(&[], rex, &[0x50 + (r.id & 7)], &[]))
        }
        Some(Operand::Imm(v)) => {
            if imm_size(*v) == 1 {
                Ok(vec![0x6A, *v as u8])
            } else {
                let mut out = vec![0x68];
                out.extend_from_slice(&(*v as i32).to_le_bytes());
                Ok(out)
            }
        }
        other => Err(format!("pushq: operand {other:?}")),
    }
}

fn encode_jump(
    instr: &Instr,
    instr_off: u64,
    labels: &HashMap<String, (usize, u64)>,
    section: usize,
) -> Result<(Vec<u8>, Vec<Fixup>), String> {
    let mn = instr.mn.as_str();
    if let Some(Operand::Indirect(r)) = instr.ops.first() {
        let rex = Rex {
            b: r.id >= 8,
            ..Rex::default()
        };
        return Ok((
            assemble_bytes(&[], rex, &[0xFF], &[0xE0 | (r.id & 7)]),
            Vec::new(),
        ));
    }
    let Some(Operand::Sym(name)) = instr.ops.first() else {
        return Err(format!("{mn}: target tidak dikenal"));
    };
    let target = labels.get(name).copied();
    if let Some((sec, off)) = target {
        if sec == section {
            if instr.short {
                let disp = off as i64 - (instr_off as i64 + 2);
                if (-128..=127).contains(&disp) {
                    let opcode = if mn == "jmp" {
                        0xEB
                    } else {
                        0x70 | condition_code(mn).unwrap()
                    };
                    return Ok((vec![opcode, disp as u8], Vec::new()));
                }
            }
            if mn == "jmp" {
                let disp = off as i64 - (instr_off as i64 + 5);
                let mut out = vec![0xE9];
                out.extend_from_slice(&(disp as i32).to_le_bytes());
                return Ok((out, Vec::new()));
            }
            let disp = off as i64 - (instr_off as i64 + 6);
            let mut out = vec![0x0F, 0x80 | condition_code(mn).unwrap()];
            out.extend_from_slice(&(disp as i32).to_le_bytes());
            return Ok((out, Vec::new()));
        }
    }
    // Unresolved or cross-section target: PC32 relocation.
    if mn == "jmp" {
        let mut out = vec![0xE9];
        out.extend_from_slice(&[0u8; 4]);
        Ok((
            out,
            vec![Fixup {
                offset: 1,
                sym: name.clone(),
                rtype: elf::R_X86_64_PC32,
                addend: -4,
            }],
        ))
    } else {
        let mut out = vec![0x0F, 0x80 | condition_code(mn).unwrap()];
        out.extend_from_slice(&[0u8; 4]);
        Ok((
            out,
            vec![Fixup {
                offset: 2,
                sym: name.clone(),
                rtype: elf::R_X86_64_PC32,
                addend: -4,
            }],
        ))
    }
}

fn encode_call(
    instr: &Instr,
    instr_off: u64,
    labels: &HashMap<String, (usize, u64)>,
    globals: &HashSet<String>,
    section: usize,
) -> Result<(Vec<u8>, Vec<Fixup>), String> {
    match instr.ops.first() {
        Some(Operand::Indirect(r)) => {
            let rex = Rex {
                b: r.id >= 8,
                ..Rex::default()
            };
            Ok((
                assemble_bytes(&[], rex, &[0xFF], &[0xD0 | (r.id & 7)]),
                Vec::new(),
            ))
        }
        Some(Operand::Sym(name)) => {
            // `call foo@PLT` names the symbol `foo`; the suffix only selects
            // the relocation flavour.
            let (bare, _) = split_reloc_suffix(name);
            // Local labels are resolved inline, exactly like GAS; global and
            // undefined targets go through a PLT32 relocation.
            if !globals.contains(&bare) {
                if let Some((sec, off)) = labels.get(&bare) {
                    if *sec == section {
                        let mut out = vec![0xE8];
                        let disp = *off as i64 - (instr_off as i64 + 5);
                        out.extend_from_slice(&(disp as i32).to_le_bytes());
                        return Ok((out, Vec::new()));
                    }
                }
            }
            let mut out = vec![0xE8];
            out.extend_from_slice(&[0u8; 4]);
            Ok((
                out,
                vec![Fixup {
                    offset: 1,
                    sym: bare,
                    rtype: elf::R_X86_64_PLT32,
                    addend: -4,
                }],
            ))
        }
        other => Err(format!("call: operand {other:?}")),
    }
}

type FixList = Vec<(usize, String, i64, u32)>;

fn encode_mov(mn: &str, ops: &[Operand]) -> Result<(Vec<u8>, FixList), String> {
    let size = match mn {
        "movb" => 1,
        "movw" => 2,
        "movl" => 4,
        _ => 8,
    };
    let (Some(a), Some(b)) = (ops.first(), ops.get(1)) else {
        return Err(format!("{mn}: butuh dua operand"));
    };
    let w = size == 8;
    let prefix: &[u8] = if size == 2 { &[0x66] } else { &[] };
    if let Some(v) = imm(a) {
        if let Some(dst) = gpr(b) {
            if size == 8 {
                if imm_size(v) == 8 {
                    let rex = Rex {
                        w: true,
                        b: dst.id >= 8,
                        ..Rex::default()
                    };
                    return Ok((
                        assemble_bytes(&[], rex, &[0xB8 + (dst.id & 7)], &v.to_le_bytes()),
                        Vec::new(),
                    ));
                }
                let rex = Rex {
                    w: true,
                    b: dst.id >= 8,
                    ..Rex::default()
                };
                let mut tail = vec![0xC0 | (dst.id & 7)];
                tail.extend_from_slice(&(v as i32).to_le_bytes());
                return Ok((assemble_bytes(&[], rex, &[0xC7], &tail), Vec::new()));
            }
            let rex = Rex {
                b: dst.id >= 8,
                force: force_rex_for(&[dst]),
                ..Rex::default()
            };
            let opcode = if size == 1 {
                0xB0 + (dst.id & 7)
            } else {
                0xB8 + (dst.id & 7)
            };
            let mut tail = Vec::new();
            push_imm(&mut tail, v, size);
            return Ok((assemble_bytes(prefix, rex, &[opcode], &tail), Vec::new()));
        }
        if is_mem(b) {
            let (mut rex, mut tail, fix) = rm_encoding(0, b)?;
            rex.w = w;
            // Memory destinations only accept an imm32 (sign-extended for
            // 64-bit stores), exactly like GAS.
            let imm_bytes = if size >= 4 { 4 } else { size };
            let mut immbytes = Vec::new();
            push_imm(&mut immbytes, v, imm_bytes);
            tail.extend_from_slice(&immbytes);
            return Ok(finish(prefix, rex, &[0xC6 | u8::from(size != 1)], tail, fix));
        }
        return Err(format!("{mn}: tujuan immediate tidak valid"));
    }
    // GPR <-> XMM 64-bit transfers (`movq %rax, %xmm0` / `movq %xmm0, %rax`).
    if size == 8 {
        if let (Some(src), Some(dst)) = (gpr(a), xmm(b)) {
            let (mut rex, tail, fix) = rm_encoding(dst.id, &Operand::Reg(src))?;
            rex.w = true;
            return Ok(finish(&[0x66], rex, &[0x0F, 0x6E], tail, fix));
        }
        if let (Some(src), Some(dst)) = (xmm(a), gpr(b)) {
            let (mut rex, tail, fix) = rm_encoding(src.id, &Operand::Reg(dst))?;
            rex.w = true;
            return Ok(finish(&[0x66], rex, &[0x0F, 0x7E], tail, fix));
        }
    }
    // Register/memory moves.
    let op_store = if size == 1 { 0x88 } else { 0x89 };
    let op_load = if size == 1 { 0x8A } else { 0x8B };
    if let Some(src) = gpr(a) {
        if is_mem(b) || is_reg(b) {
            let force = force_rex_for(&[src]);
            let (mut rex, tail, fix) = rm_encoding(src.id, b)?;
            rex.w = w;
            rex.force |= force;
            return Ok(finish(prefix, rex, &[op_store], tail, fix));
        }
    }
    if let Some(dst) = gpr(b) {
        if is_mem(a) {
            let (mut rex, tail, fix) = rm_encoding(dst.id, a)?;
            rex.w = w;
            rex.force |= force_rex_for(&[dst]);
            return Ok(finish(prefix, rex, &[op_load], tail, fix));
        }
    }
    Err(format!("{mn}: kombinasi operand tidak didukung"))
}

fn encode_movx(mn: &str, ops: &[Operand]) -> Result<Vec<u8>, String> {
    let (Some(src), Some(Operand::Reg(dst))) = (ops.first(), ops.get(1)) else {
        return Err(format!("{mn}: butuh src, %reg"));
    };
    let (opcode, w) = match mn {
        "movslq" => (0x63, true),
        "movsbq" => (0xBE, true),
        "movswq" => (0xBF, true),
        "movzbl" => (0xB6, false),
        "movzbq" => (0xB6, true),
        "movzwl" => (0xB7, false),
        _ => return Err(format!("{mn}: tidak didukung")),
    };
    let (mut rex, tail, _) = rm_encoding(dst.id, src)?;
    rex.w = w;
    rex.force |= force_rex_for(&[*dst]);
    Ok(if opcode == 0x63 {
        assemble_bytes(&[], rex, &[0x63], &tail)
    } else {
        assemble_bytes(&[], rex, &[0x0F, opcode], &tail)
    })
}

fn encode_movd(ops: &[Operand]) -> Result<Vec<u8>, String> {
    let (Some(a), Some(b)) = (ops.first(), ops.get(1)) else {
        return Err("movd: butuh dua operand".into());
    };
    let (opcode, reg, rm) = match (gpr(a), xmm(b), xmm(a), gpr(b)) {
        (Some(_), Some(dst), _, _) => (0x6E, dst.id, a),
        (_, _, Some(src), Some(_)) => (0x7E, src.id, b),
        _ => return Err("movd: kombinasi operand tidak didukung".into()),
    };
    let (mut rex, tail, _) = rm_encoding(reg, rm)?;
    rex.force |= force_rex_for(&[gpr(a).unwrap_or(Reg {
        id: 0,
        size: 8,
        class: Class::Gpr,
    })]);
    Ok(assemble_bytes(&[0x66], rex, &[0x0F, opcode], &tail))
}

fn arith_parts(mn: &str) -> Option<(u8, u8, u8)> {
    // (digit, r/m,r opcode, accumulator opcode)
    Some(match mn {
        "addb" | "addl" | "addq" => (0, 0x01, 0x05),
        "orb" | "orl" | "orq" => (1, 0x09, 0x0D),
        "andb" | "andl" | "andq" => (4, 0x21, 0x25),
        "subb" | "subl" | "subq" => (5, 0x29, 0x2D),
        "xorb" | "xorl" | "xorq" => (6, 0x31, 0x35),
        "cmpb" | "cmpl" | "cmpq" => (7, 0x39, 0x3D),
        _ => return None,
    })
}

fn encode_arith(mn: &str, ops: &[Operand]) -> Result<(Vec<u8>, FixList), String> {
    let (digit, op_rm_r, op_acc) = arith_parts(mn).ok_or_else(|| format!("{mn}: tidak didukung"))?;
    let size = match mn.as_bytes().last().copied() {
        Some(b'b') => 1,
        Some(b'w') => 2,
        Some(b'l') => 4,
        _ => 8,
    };
    let w = size == 8;
    let prefix: &[u8] = if size == 2 { &[0x66] } else { &[] };
    let (Some(a), Some(b)) = (ops.first(), ops.get(1)) else {
        return Err(format!("{mn}: butuh dua operand"));
    };
    if let Some(v) = imm(a) {
        if let Some(dst) = gpr(b) {
            let force = force_rex_for(&[dst]);
            if size != 1 && imm_size(v) == 1 {
                let rex = Rex {
                    w,
                    b: dst.id >= 8,
                    force,
                    ..Rex::default()
                };
                return Ok((
                    assemble_bytes(
                        prefix,
                        rex,
                        &[0x83],
                        &[0xC0 | (digit << 3) | (dst.id & 7), v as u8],
                    ),
                    Vec::new(),
                ));
            }
            if dst.id == 0 {
                let rex = Rex { w, ..Rex::default() };
                let mut tail = Vec::new();
                push_imm(&mut tail, v, size.min(4));
                let opcode = if size == 1 { op_acc - 1 } else { op_acc };
                return Ok((assemble_bytes(prefix, rex, &[opcode], &tail), Vec::new()));
            }
            let rex = Rex {
                w,
                b: dst.id >= 8,
                force,
                ..Rex::default()
            };
            let mut tail = vec![0xC0 | (digit << 3) | (dst.id & 7)];
            push_imm(&mut tail, v, size.min(4));
            let opcode = if size == 1 { 0x80 } else { 0x81 };
            return Ok((assemble_bytes(prefix, rex, &[opcode], &tail), Vec::new()));
        }
        if is_mem(b) {
            let (mut rex, mut tail, fix) = rm_encoding(digit, b)?;
            rex.w = w;
            let mut immbytes = Vec::new();
            if size != 1 && imm_size(v) == 1 {
                immbytes.push(v as u8);
            } else {
                push_imm(&mut immbytes, v, size.min(4));
            }
            tail.extend_from_slice(&immbytes);
            let opcode = if size == 1 {
                0x80
            } else if imm_size(v) == 1 {
                0x83
            } else {
                0x81
            };
            return Ok(finish(prefix, rex, &[opcode], tail, fix));
        }
        return Err(format!("{mn}: tujuan immediate tidak valid"));
    }
    // Byte forms use the even opcode of the pair (`20` vs `21` for `and`).
    let (op_fwd, op_rev) = if size == 1 {
        (op_rm_r - 1, op_rm_r + 1)
    } else {
        (op_rm_r, op_rm_r + 2)
    };
    if let Some(src) = gpr(a) {
        let force = force_rex_for(&[src]);
        let (mut rex, tail, fix) = rm_encoding(src.id, b)?;
        rex.w = w;
        rex.force |= force;
        return Ok(finish(prefix, rex, &[op_fwd], tail, fix));
    }
    if let Some(dst) = gpr(b) {
        if is_mem(a) {
            let (mut rex, tail, fix) = rm_encoding(dst.id, a)?;
            rex.w = w;
            rex.force |= force_rex_for(&[dst]);
            return Ok(finish(prefix, rex, &[op_rev], tail, fix));
        }
    }
    Err(format!("{mn}: kombinasi operand tidak didukung"))
}

fn encode_test(mn: &str, ops: &[Operand]) -> Result<Vec<u8>, String> {
    let size = match mn {
        "testb" => 1,
        "testw" => 2,
        "testl" => 4,
        _ => 8,
    };
    let w = size == 8;
    let prefix: &[u8] = if size == 2 { &[0x66] } else { &[] };
    let (Some(a), Some(b)) = (ops.first(), ops.get(1)) else {
        return Err(format!("{mn}: butuh dua operand"));
    };
    if let Some(v) = imm(a) {
        if let Some(dst) = gpr(b) {
            if dst.id == 0 {
                let rex = Rex { w, ..Rex::default() };
                let mut tail = Vec::new();
                push_imm(&mut tail, v, size.min(4));
                return Ok(assemble_bytes(
                    prefix,
                    rex,
                    &[0xA8 | u8::from(size != 1)],
                    &tail,
                ));
            }
            let rex = Rex {
                w,
                b: dst.id >= 8,
                force: force_rex_for(&[dst]),
                ..Rex::default()
            };
            let mut tail = vec![0xC0 | (dst.id & 7)];
            push_imm(&mut tail, v, size.min(4));
            return Ok(assemble_bytes(
                prefix,
                rex,
                &[0xF6 | u8::from(size != 1)],
                &tail,
            ));
        }
        if is_mem(b) {
            let (mut rex, mut tail, _) = rm_encoding(0, b)?;
            rex.w = w;
            let mut immbytes = Vec::new();
            push_imm(&mut immbytes, v, size.min(4));
            tail.extend_from_slice(&immbytes);
            return Ok(assemble_bytes(
                prefix,
                rex,
                &[0xF6 | u8::from(size != 1)],
                &tail,
            ));
        }
        return Err(format!("{mn}: tujuan immediate tidak valid"));
    }
    let (Some(src), Some(dst)) = (gpr(a), gpr(b)) else {
        return Err(format!("{mn}: butuh dua register"));
    };
    let rex = Rex {
        w,
        r: src.id >= 8,
        b: dst.id >= 8,
        force: force_rex_for(&[src, dst]),
        ..Rex::default()
    };
    Ok(assemble_bytes(
        prefix,
        rex,
        &[0x85],
        &[0xC0 | ((src.id & 7) << 3) | (dst.id & 7)],
    ))
}

fn encode_imul(mn: &str, ops: &[Operand]) -> Result<Vec<u8>, String> {
    let w = mn == "imulq";
    match ops {
        [Operand::Reg(r)] => {
            let rex = Rex {
                w,
                b: r.id >= 8,
                ..Rex::default()
            };
            Ok(assemble_bytes(&[], rex, &[0xF7], &[0xE8 | (r.id & 7)]))
        }
        [Operand::Reg(src), Operand::Reg(dst)] => {
            let rex = Rex {
                w,
                r: dst.id >= 8,
                b: src.id >= 8,
                ..Rex::default()
            };
            Ok(assemble_bytes(
                &[],
                rex,
                &[0x0F, 0xAF],
                &[0xC0 | ((dst.id & 7) << 3) | (src.id & 7)],
            ))
        }
        [Operand::Imm(v), Operand::Reg(src), Operand::Reg(dst)] => {
            let (opcode, ishort) = if imm_size(*v) == 1 {
                (0x6B, true)
            } else {
                (0x69, false)
            };
            let rex = Rex {
                w,
                r: dst.id >= 8,
                b: src.id >= 8,
                ..Rex::default()
            };
            let mut tail = vec![0xC0 | ((dst.id & 7) << 3) | (src.id & 7)];
            if ishort {
                tail.push(*v as u8);
            } else {
                tail.extend_from_slice(&(*v as i32).to_le_bytes());
            }
            Ok(assemble_bytes(&[], rex, &[opcode], &tail))
        }
        other => Err(format!("{mn}: operand {other:?}")),
    }
}

fn encode_unary(mn: &str, ops: &[Operand]) -> Result<Vec<u8>, String> {
    let (digit, opcode) = match mn {
        "negl" | "negq" => (3u8, 0xF7u8),
        "notl" | "notq" => (2, 0xF7),
        "idivl" | "idivq" => (7, 0xF7),
        "divl" | "divq" => (6, 0xF7),
        "incl" | "incq" => (0, 0xFF),
        "decl" | "decq" => (1, 0xFF),
        _ => return Err(format!("{mn}: tidak didukung")),
    };
    let size = if mn.ends_with('q') { 8 } else { 4 };
    let Some(op) = ops.first() else {
        return Err(format!("{mn}: butuh operand"));
    };
    let (mut rex, tail, _) = rm_encoding(digit, op)?;
    rex.w = size == 8;
    Ok(assemble_bytes(&[], rex, &[opcode], &tail))
}

fn encode_shift(mn: &str, ops: &[Operand]) -> Result<Vec<u8>, String> {
    let digit = match mn {
        "shll" | "shlq" => 4u8,
        "shrl" | "shrq" => 5,
        "sarl" | "sarq" => 7,
        _ => return Err(format!("{mn}: tidak didukung")),
    };
    let w = mn.ends_with('q');
    let Some(dst) = ops.get(1) else {
        return Err(format!("{mn}: butuh dua operand"));
    };
    let (mut rex, tail, _) = rm_encoding(digit, dst)?;
    rex.w = w;
    match ops.first() {
        Some(Operand::Imm(v)) => {
            if *v == 1 {
                Ok(assemble_bytes(&[], rex, &[0xD1], &tail))
            } else {
                let mut tail = tail;
                tail.push(*v as u8);
                Ok(assemble_bytes(&[], rex, &[0xC1], &tail))
            }
        }
        Some(Operand::Reg(r)) if r.id == 1 && r.size == 1 => {
            Ok(assemble_bytes(&[], rex, &[0xD3], &tail))
        }
        other => Err(format!("{mn}: operand shift {other:?}")),
    }
}

fn sse_opcode(mn: &str) -> Option<(&'static [u8], bool)> {
    // (opcode bytes, needs REX.W)
    Some(match mn {
        "addss" => (&[0xF3, 0x0F, 0x58], false),
        "subss" => (&[0xF3, 0x0F, 0x5C], false),
        "mulss" => (&[0xF3, 0x0F, 0x59], false),
        "divss" => (&[0xF3, 0x0F, 0x5E], false),
        "addsd" => (&[0xF2, 0x0F, 0x58], false),
        "subsd" => (&[0xF2, 0x0F, 0x5C], false),
        "mulsd" => (&[0xF2, 0x0F, 0x59], false),
        "divsd" => (&[0xF2, 0x0F, 0x5E], false),
        "ucomiss" => (&[0x0F, 0x2E], false),
        "ucomisd" => (&[0x66, 0x0F, 0x2E], false),
        "cvtss2sd" => (&[0xF3, 0x0F, 0x5A], false),
        "cvtsd2ss" => (&[0xF2, 0x0F, 0x5A], false),
        "cvtsi2ssl" => (&[0xF3, 0x0F, 0x2A], false),
        "cvtsi2sdl" => (&[0xF2, 0x0F, 0x2A], false),
        "cvtsi2sdq" => (&[0xF2, 0x0F, 0x2A], true),
        "cvttss2sil" => (&[0xF3, 0x0F, 0x2C], false),
        "cvttsd2sil" => (&[0xF2, 0x0F, 0x2C], false),
        "cvttsd2siq" => (&[0xF2, 0x0F, 0x2C], true),
        _ => return None,
    })
}

fn encode_sse(mn: &str, ops: &[Operand]) -> Result<Vec<u8>, String> {
    let (opcode, w) = sse_opcode(mn).ok_or_else(|| format!("{mn}: tidak didukung"))?;
    let (Some(a), Some(b)) = (ops.first(), ops.get(1)) else {
        return Err(format!("{mn}: butuh dua operand"));
    };
    let reg = if let Some(r) = xmm(b) {
        r.id
    } else if let Some(r) = gpr(b) {
        r.id
    } else {
        return Err(format!("{mn}: tujuan harus register"));
    };
    let (mut rex, tail, _) = rm_encoding(reg, a)?;
    rex.w = w;
    let (prefix, opcode) = if opcode.len() == 3 {
        (&opcode[..1], &opcode[1..])
    } else {
        (&opcode[..0], opcode)
    };
    Ok(assemble_bytes(prefix, rex, opcode, &tail))
}

// ── parsing ─────────────────────────────────────────────────────────────────

fn parse(text: &[u8]) -> Result<Program, String> {
    let mut items = Vec::new();
    let mut globals = Vec::new();
    let mut commons = Vec::new();
    let mut section = TEXT;

    for (lineno, raw) in split_lines(text).into_iter().enumerate() {
        let line = trim(strip_comment(raw));
        if line.is_empty() {
            continue;
        }
        let mut rest = line;
        if let Some(pos) = label_end(line) {
            let name = std::str::from_utf8(&line[..pos])
                .map_err(|_| format!("baris {}: label bukan UTF-8", lineno + 1))?;
            items.push(Item::Label {
                name: name.to_string(),
                section,
            });
            rest = trim(&line[pos + 1..]);
            if rest.is_empty() {
                continue;
            }
        }
        if rest[0] == b'.' {
            let (dir, args) = split_first(rest);
            let dir = std::str::from_utf8(dir).map_err(|_| "direktif bukan UTF-8".to_string())?;
            match dir {
                ".text" => section = TEXT,
                ".data" => section = DATA,
                ".bss" => section = BSS,
                ".section" | ".pushsection" => {
                    section = match first_token(args) {
                        b".data" => DATA,
                        b".bss" => BSS,
                        b".rodata" => RODATA,
                        _ => TEXT,
                    };
                }
                ".globl" | ".global" => {
                    globals.push(
                        std::str::from_utf8(first_token(args))
                            .map_err(|_| "nama global bukan UTF-8".to_string())?
                            .to_string(),
                    );
                }
                ".align" | ".balign" => {
                    let value = parse_int(first_token(args))?;
                    items.push(Item::Align {
                        align: value.max(1) as u64,
                        section,
                    });
                }
                ".p2align" => {
                    let value = parse_int(first_token(args))?;
                    items.push(Item::Align {
                        align: 1u64 << value.max(0),
                        section,
                    });
                }
                ".comm" => {
                    let mut parts = split_commas(args);
                    let name = parts.next().ok_or_else(|| "comm: nama hilang".to_string())?;
                    let size = parts
                        .next()
                        .ok_or_else(|| "comm: ukuran hilang".to_string())?;
                    let align = parts.next().unwrap_or(b"1");
                    commons.push(Common {
                        name: std::str::from_utf8(trim(name))
                            .map_err(|_| "comm: nama bukan UTF-8".to_string())?
                            .to_string(),
                        size: parse_int(size)?.max(0) as u64,
                        align: parse_int(align)?.max(1) as u64,
                    });
                }
                ".quad" | ".8byte" => {
                    let arg = trim(args);
                    if arg.is_empty() {
                        continue;
                    }
                    if let Ok(v) = parse_int(arg) {
                        items.push(Item::Data {
                            dir: DataDir::Quad(v),
                            section,
                        });
                    } else {
                        let name = std::str::from_utf8(arg)
                            .map_err(|_| "quad: simbol bukan UTF-8".to_string())?
                            .to_string();
                        items.push(Item::Data {
                            dir: DataDir::QuadSym(name),
                            section,
                        });
                    }
                }
                ".asciz" | ".string" | ".ascii" => {
                    let mut bytes = parse_string_literal(args)?;
                    if dir != ".ascii" {
                        bytes.push(0);
                    }
                    items.push(Item::Data {
                        dir: DataDir::Bytes(bytes),
                        section,
                    });
                }
                ".byte" => {
                    for part in split_commas(args) {
                        let v = parse_int(part)?;
                        items.push(Item::Data {
                            dir: DataDir::Bytes(vec![v as u8]),
                            section,
                        });
                    }
                }
                ".long" | ".4byte" | ".word" | ".2byte" => {
                    let size = if dir.contains('4') { 4 } else { 2 };
                    let v = parse_int(trim(args))?;
                    let bytes = if size == 4 {
                        (v as i32).to_le_bytes().to_vec()
                    } else {
                        (v as i16).to_le_bytes().to_vec()
                    };
                    items.push(Item::Data {
                        dir: DataDir::Bytes(bytes),
                        section,
                    });
                }
                ".type" | ".size" | ".file" | ".ident" | ".local" | ".hidden"
                | ".protected" | ".weak" | ".set" | ".equ" | ".zero" | ".skip"
                | ".previous" | ".subsection" | ".code64" => {}
                other => {
                    return Err(format!(
                        "baris {}: direktif tidak didukung: {other}",
                        lineno + 1
                    ));
                }
            }
            continue;
        }
        let (mn, args) = split_first(rest);
        let mut mn = std::str::from_utf8(mn).map_err(|_| "mnemonic bukan UTF-8".to_string())?;
        let mut args = args;
        let mut lock = false;
        if mn == "lock" {
            lock = true;
            let (mn2, args2) = split_first(args);
            mn = std::str::from_utf8(mn2).map_err(|_| "mnemonic bukan UTF-8".to_string())?;
            args = args2;
        }
        let ops = parse_operands(args)?;
        items.push(Item::Instr(Instr {
            mn: mn.to_string(),
            ops,
            lock,
            section,
            short: true,
        }));
    }

    Ok(Program {
        items,
        globals,
        commons,
    })
}

fn split_lines(text: &[u8]) -> Vec<&[u8]> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (i, &b) in text.iter().enumerate() {
        if b == b'\n' {
            let mut end = i;
            if end > start && text[end - 1] == b'\r' {
                end -= 1;
            }
            lines.push(&text[start..end]);
            start = i + 1;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

fn strip_comment(line: &[u8]) -> &[u8] {
    let mut in_str = false;
    let mut escaped = false;
    for (i, &b) in line.iter().enumerate() {
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else if b == b'"' {
            in_str = true;
        } else if b == b'#' {
            return &line[..i];
        }
    }
    line
}

fn trim(mut s: &[u8]) -> &[u8] {
    while let [first, rest @ ..] = s {
        if first.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    while let [rest @ .., last] = s {
        if last.is_ascii_whitespace() {
            s = rest;
        } else {
            break;
        }
    }
    s
}

fn label_end(line: &[u8]) -> Option<usize> {
    for (i, &b) in line.iter().enumerate() {
        if b == b':' {
            return Some(i);
        }
        if b.is_ascii_whitespace() {
            return None;
        }
    }
    None
}

fn split_first(s: &[u8]) -> (&[u8], &[u8]) {
    let mut i = 0;
    while i < s.len() && !s[i].is_ascii_whitespace() {
        i += 1;
    }
    (&s[..i], trim(&s[i..]))
}

fn first_token(s: &[u8]) -> &[u8] {
    split_first(trim(s)).0
}

fn split_commas(s: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, &b) in s.iter().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth -= 1,
            b',' if depth == 0 => {
                parts.push(trim(&s[start..i]));
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < s.len() {
        parts.push(trim(&s[start..]));
    }
    parts.into_iter()
}

fn parse_int(s: &[u8]) -> Result<i64, String> {
    let s = trim(s);
    let text = std::str::from_utf8(s).map_err(|_| "angka bukan UTF-8".to_string())?;
    let (neg, text) = if let Some(rest) = text.strip_prefix('-') {
        (true, rest)
    } else {
        (false, text)
    };
    // GAS accepts the full 64-bit range written either way (e.g. 2^63),
    // so parse wide and let the encoding truncate.
    let value = if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        i128::from_str_radix(hex, 16).map_err(|_| format!("angka tidak valid: {text}"))?
    } else if let Some(bin) = text.strip_prefix("0b") {
        i128::from_str_radix(bin, 2).map_err(|_| format!("angka tidak valid: {text}"))?
    } else {
        text.parse::<i128>()
            .map_err(|_| format!("angka tidak valid: {text}"))?
    };
    Ok((if neg { -value } else { value }) as i64)
}

fn parse_string_literal(s: &[u8]) -> Result<Vec<u8>, String> {
    let s = trim(s);
    let start = s
        .iter()
        .position(|&b| b == b'"')
        .ok_or_else(|| "string literal tanpa kutip".to_string())?;
    let mut out = Vec::new();
    let mut i = start + 1;
    while i < s.len() {
        match s[i] {
            b'"' => break,
            b'\\' => {
                i += 1;
                if i >= s.len() {
                    break;
                }
                match s[i] {
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'0' => out.push(0),
                    b'\\' => out.push(b'\\'),
                    b'"' => out.push(b'"'),
                    b'\'' => out.push(b'\''),
                    b'x' => {
                        let mut value = 0u8;
                        let mut digits = 0;
                        while digits < 2 && i + 1 < s.len() && s[i + 1].is_ascii_hexdigit() {
                            i += 1;
                            value = value * 16 + hex_value(s[i]);
                            digits += 1;
                        }
                        out.push(value);
                    }
                    b'0'..=b'7' => {
                        let mut value = u32::from(s[i] - b'0');
                        let mut digits = 1;
                        while digits < 3 && i + 1 < s.len() && (b'0'..=b'7').contains(&s[i + 1]) {
                            i += 1;
                            value = value * 8 + u32::from(s[i] - b'0');
                            digits += 1;
                        }
                        out.push(value as u8);
                    }
                    other => out.push(other),
                }
                i += 1;
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    Ok(out)
}

fn hex_value(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        _ => b - b'A' + 10,
    }
}

fn parse_operands(s: &[u8]) -> Result<Vec<Operand>, String> {
    let mut ops = Vec::new();
    for part in split_commas(s) {
        if part.is_empty() {
            continue;
        }
        ops.push(parse_operand(part)?);
    }
    Ok(ops)
}

fn parse_operand(s: &[u8]) -> Result<Operand, String> {
    let s = trim(s);
    if let Some(rest) = s.strip_prefix(b"*") {
        let name = std::str::from_utf8(trim(rest)).map_err(|_| "register bukan UTF-8".to_string())?;
        let reg = reg_by_name(name.trim_start_matches('%'))
            .ok_or_else(|| format!("register tidak dikenal: {name}"))?;
        return Ok(Operand::Indirect(reg));
    }
    if let Some(rest) = s.strip_prefix(b"$") {
        return Ok(Operand::Imm(parse_int(rest)?));
    }
    if let Some(rest) = s.strip_prefix(b"%") {
        let name = std::str::from_utf8(rest).map_err(|_| "register bukan UTF-8".to_string())?;
        let reg = reg_by_name(name).ok_or_else(|| format!("register tidak dikenal: %{name}"))?;
        return Ok(Operand::Reg(reg));
    }
    if s.contains(&b'(') {
        return Ok(Operand::Mem(parse_mem(s)?));
    }
    let name = std::str::from_utf8(s).map_err(|_| "simbol bukan UTF-8".to_string())?;
    Ok(Operand::Sym(name.to_string()))
}

fn parse_mem(s: &[u8]) -> Result<MemRef, String> {
    let open = s
        .iter()
        .position(|&b| b == b'(')
        .ok_or_else(|| "memori tanpa '('".to_string())?;
    let close = s
        .iter()
        .rposition(|&b| b == b')')
        .ok_or_else(|| "memori tanpa ')'".to_string())?;
    let head = trim(&s[..open]);
    let inside = &s[open + 1..close];
    let mut mem = MemRef {
        scale: 1,
        ..MemRef::default()
    };
    if !head.is_empty() {
        if let Ok(v) = parse_int(head) {
            mem.disp = v;
        } else {
            mem.sym = Some(
                std::str::from_utf8(head)
                    .map_err(|_| "displacement bukan UTF-8".to_string())?
                    .to_string(),
            );
        }
    }
    let parts: Vec<&[u8]> = split_commas(inside).collect();
    if parts.is_empty() || (parts.len() == 1 && parts[0].is_empty()) {
        return Err("memori kosong".into());
    }
    let first = parts[0];
    if first == b"%rip" {
        mem.rip = true;
    } else if !first.is_empty() {
        let name = std::str::from_utf8(first).map_err(|_| "register bukan UTF-8".to_string())?;
        mem.base = Some(
            reg_by_name(name.trim_start_matches('%'))
                .ok_or_else(|| format!("register base tidak dikenal: {name}"))?,
        );
    }
    if let Some(second) = parts.get(1) {
        if !second.is_empty() {
            let name = std::str::from_utf8(second).map_err(|_| "register bukan UTF-8".to_string())?;
            mem.index = Some(
                reg_by_name(name.trim_start_matches('%'))
                    .ok_or_else(|| format!("register index tidak dikenal: {name}"))?,
            );
        }
    }
    if let Some(third) = parts.get(2) {
        if !third.is_empty() {
            mem.scale = parse_int(third)?.clamp(1, 8) as u8;
        }
    }
    Ok(mem)
}

fn reg_by_name(name: &str) -> Option<Reg> {
    const GPR64: [&str; 16] = [
        "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12",
        "r13", "r14", "r15",
    ];
    const GPR32: [&str; 16] = [
        "eax", "ecx", "edx", "ebx", "esp", "ebp", "esi", "edi", "r8d", "r9d", "r10d", "r11d",
        "r12d", "r13d", "r14d", "r15d",
    ];
    const GPR16: [&str; 16] = [
        "ax", "cx", "dx", "bx", "sp", "bp", "si", "di", "r8w", "r9w", "r10w", "r11w", "r12w",
        "r13w", "r14w", "r15w",
    ];
    const GPR8: [&str; 16] = [
        "al", "cl", "dl", "bl", "spl", "bpl", "sil", "dil", "r8b", "r9b", "r10b", "r11b", "r12b",
        "r13b", "r14b", "r15b",
    ];
    if let Some(id) = GPR64.iter().position(|&r| r == name) {
        return Some(Reg { id: id as u8, size: 8, class: Class::Gpr });
    }
    if let Some(id) = GPR32.iter().position(|&r| r == name) {
        return Some(Reg { id: id as u8, size: 4, class: Class::Gpr });
    }
    if let Some(id) = GPR16.iter().position(|&r| r == name) {
        return Some(Reg { id: id as u8, size: 2, class: Class::Gpr });
    }
    if let Some(id) = GPR8.iter().position(|&r| r == name) {
        return Some(Reg { id: id as u8, size: 1, class: Class::Gpr });
    }
    if let Some(rest) = name.strip_prefix("xmm") {
        if let Ok(id) = rest.parse::<u8>() {
            if id < 16 {
                return Some(Reg { id, size: 16, class: Class::Xmm });
            }
        }
    }
    None
}

/// Replaces `1f`/`2b` style references with unique label names.
fn resolve_numeric_labels(items: &mut [Item]) {
    let mut definitions: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        if let Item::Label { name, .. } = item {
            if let Ok(n) = name.parse::<u32>() {
                definitions.entry(n).or_default().push(i);
            }
        }
    }
    let mut renames: HashMap<usize, String> = HashMap::new();
    for (n, defs) in &definitions {
        for &i in defs {
            if let Item::Label { name, .. } = &mut items[i] {
                *name = format!("__num_{n}_{i}");
            }
            renames.insert(i, format!("__num_{n}_{i}"));
        }
    }
    for i in 0..items.len() {
        let mut target = None;
        if let Item::Instr(instr) = &items[i] {
            if let Some(Operand::Sym(name)) = instr.ops.first() {
                if let Some((num, dir)) = numeric_ref(name) {
                    if let Some(defs) = definitions.get(&num) {
                        let chosen = if dir == b'f' {
                            defs.iter().copied().find(|&d| d > i)
                        } else {
                            defs.iter().copied().rev().find(|&d| d < i)
                        };
                        if let Some(d) = chosen {
                            target = renames.get(&d).cloned();
                        }
                    }
                }
            }
        }
        if let Some(name) = target {
            if let Item::Instr(instr) = &mut items[i] {
                instr.ops[0] = Operand::Sym(name);
            }
        }
    }
}

fn numeric_ref(name: &str) -> Option<(u32, u8)> {
    let bytes = name.as_bytes();
    if bytes.len() < 2 {
        return None;
    }
    let dir = *bytes.last().unwrap();
    if dir != b'f' && dir != b'b' {
        return None;
    }
    let num = std::str::from_utf8(&bytes[..bytes.len() - 1])
        .ok()?
        .parse()
        .ok()?;
    Some((num, dir))
}

// ── symbols and relocations ─────────────────────────────────────────────────

fn build_symbols(
    prog: &Program,
    labels: &HashMap<String, (usize, u64)>,
    pending: &[(usize, Fixup)],
) -> (Vec<Symbol>, u32) {
    // The writer already emits the mandatory index-0 null symbol, so the
    // first entry here is `.text`'s section symbol at index 1.
    let mut symbols: Vec<Symbol> = Vec::new();
    for (i, name) in ["", ".text", ".data", ".bss", ".rodata"].iter().enumerate() {
        if i == 0 {
            continue;
        }
        symbols.push(Symbol::new(
            name,
            elf::STB_LOCAL,
            elf::STT_SECTION,
            i as u16,
            0,
            0,
        ));
    }

    let globals: HashSet<&str> = prog.globals.iter().map(String::as_str).collect();

    let mut names: Vec<&String> = labels.keys().collect();
    names.sort();
    for name in &names {
        if globals.contains(name.as_str()) {
            continue;
        }
        let (section, offset) = labels[*name];
        symbols.push(Symbol::new(
            name,
            elf::STB_LOCAL,
            elf::STT_NOTYPE,
            (section + 1) as u16,
            offset,
            0,
        ));
    }
    let first_global = symbols.len() as u32 + 1;

    for name in &prog.globals {
        if let Some((section, offset)) = labels.get(name) {
            symbols.push(Symbol::new(
                name,
                elf::STB_GLOBAL,
                elf::STT_NOTYPE,
                (section + 1) as u16,
                *offset,
                0,
            ));
        }
    }

    let mut undefined: Vec<&str> = Vec::new();
    for (_, fix) in pending {
        if !labels.contains_key(&fix.sym)
            && !prog.commons.iter().any(|c| c.name == fix.sym)
            && !undefined.contains(&fix.sym.as_str())
        {
            undefined.push(&fix.sym);
        }
    }
    undefined.sort_unstable();
    for name in undefined {
        symbols.push(Symbol::new(
            name,
            elf::STB_GLOBAL,
            elf::STT_NOTYPE,
            elf::SHN_UNDEF,
            0,
            0,
        ));
    }

    for common in &prog.commons {
        symbols.push(Symbol::new(
            &common.name,
            elf::STB_GLOBAL,
            elf::STT_OBJECT,
            elf::SHN_COMMON,
            common.align,
            common.size,
        ));
    }

    (symbols, first_global)
}

fn resolve_relocs(symbols: &[Symbol], pending: &[(usize, Fixup)]) -> (Vec<Reloc>, Vec<Reloc>) {    let index_of = |name: &str| -> Option<u32> {
        symbols
            .iter()
            .position(|s| s.name == name)
            .map(|i| i as u32 + 1)
    };
    // `.text` is file symbol 1, `.data` 2, and so on (0 is the null symbol).
    let section_symbol = |section: usize| -> u32 { (section + 1) as u32 };
    let mut text_relocs = Vec::new();
    let mut data_relocs = Vec::new();
    for (section, fix) in pending {
        let (sym, addend) = if fix.rtype == elf::R_X86_64_PLT32 {
            (index_of(&fix.sym).unwrap_or(0), fix.addend)
        } else if let Some(idx) = index_of(&fix.sym) {
            let s = &symbols[idx as usize - 1];
            // Undefined and common symbols keep the symbol reference: the
            // linker still has to place them.
            if s.shndx == elf::SHN_UNDEF || s.shndx == elf::SHN_COMMON {
                (idx, fix.addend)
            } else {
                (
                    section_symbol(usize::from(s.shndx - 1)),
                    s.value as i64 + fix.addend,
                )
            }
        } else {
            (section_symbol(*section), fix.addend)
        };
        let reloc = Reloc {
            offset: fix.offset as u64,
            sym,
            rtype: fix.rtype,
            addend,
        };
        match *section {
            DATA => data_relocs.push(reloc),
            _ => text_relocs.push(reloc),
        }
    }
    (text_relocs, data_relocs)
}

/// Hides internal symbols and returns the `.note.kopi` payload.
///
/// Internal = global, defined in this object, not a section symbol and not
/// `main`. Those become `STB_LOCAL` with hashed names; relocations are remapped
/// after the symbol table is reordered (locals first, as ELF requires).
fn apply_protection(
    symbols: &mut Vec<Symbol>,
    first_global: &mut u32,
    text_relocs: &mut [Reloc],
    data_relocs: &mut [Reloc],
    text: &[u8],
) -> Option<Vec<u8>> {
    let mut counter = 0u32;
    for sym in symbols.iter_mut() {
        let kind = sym.info & 0x0f;
        let defined = sym.shndx != elf::SHN_UNDEF;
        // Every defined internal name is hashed, global or local; only `main`
        // stays visible so the C linker can find the entry point.
        if defined
            && sym.shndx != elf::SHN_COMMON
            && kind != elf::STT_SECTION
            && sym.name != "main"
        {
            sym.name = format!("_h{counter:04x}");
            counter += 1;
            sym.info = (elf::STB_LOCAL << 4) | kind;
        }
    }

    let count = symbols.len();
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by_key(|&i| symbols[i].info >> 4);
    let mut remap = vec![0u32; count];
    for (new, &old) in order.iter().enumerate() {
        remap[old] = new as u32 + 1;
    }
    let first = order
        .iter()
        .position(|&i| (symbols[i].info >> 4) != elf::STB_LOCAL)
        .unwrap_or(count) as u32
        + 1;
    let reordered: Vec<Symbol> = order.iter().map(|&i| symbols[i].clone()).collect();
    *symbols = reordered;
    *first_global = first;
    for reloc in text_relocs.iter_mut() {
        reloc.sym = remap[reloc.sym as usize - 1];
    }
    for reloc in data_relocs.iter_mut() {
        reloc.sym = remap[reloc.sym as usize - 1];
    }

    let digest = crate::sha256::digest(text);
    let name = b"KOPI\0";
    let mut note = Vec::with_capacity(12 + 8 + digest.len());
    note.extend_from_slice(&(name.len() as u32).to_le_bytes());
    note.extend_from_slice(&(digest.len() as u32).to_le_bytes());
    note.extend_from_slice(&1u32.to_le_bytes());
    note.extend_from_slice(name);
    while note.len() % 4 != 0 {
        note.push(0);
    }
    note.extend_from_slice(&digest);
    while note.len() % 4 != 0 {
        note.push(0);
    }
    Some(note)
}
