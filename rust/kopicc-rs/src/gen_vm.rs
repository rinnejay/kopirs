//! KOP1 bytecode backend — port of `gen_vm.c`, `gen_vm_expr.inc` and
//! `gen_vm_fuse.inc`.
//!
//! The emitter is a straight transcription of the C code, including the
//! peephole "superinstruction" patterns, so the output stays byte-identical
//! with `bin/kopicc -t vm`.

use crate::ast::{ex, st, MethodRef, Node, Prog};
use crate::diag::die;
use crate::ty::*;

/// Opcode bytes (`src/gen_vm.c`, `OP_HALT = 0`).
#[allow(dead_code)]
mod op {
    pub const HALT: u8 = 0;
    pub const ICONST: u8 = 1;
    pub const ILOAD: u8 = 2;
    pub const ISTORE: u8 = 3;
    pub const POP: u8 = 4;
    pub const ADD: u8 = 5;
    pub const SUB: u8 = 6;
    pub const MUL: u8 = 7;
    pub const DIV: u8 = 8;
    pub const MOD: u8 = 9;
    pub const NEG: u8 = 10;
    pub const NOT: u8 = 11;
    pub const LT: u8 = 12;
    pub const GT: u8 = 13;
    pub const LE: u8 = 14;
    pub const GE: u8 = 15;
    pub const EQ: u8 = 16;
    pub const NE: u8 = 17;
    pub const JMP: u8 = 18;
    pub const JMPF: u8 = 19;
    pub const JMPT: u8 = 20;
    pub const CALL: u8 = 21;
    pub const RET: u8 = 22;
    pub const PRINTILN: u8 = 23;
    pub const PRINTI: u8 = 24;
    pub const PRINTSLN: u8 = 25;
    pub const PRINTS: u8 = 26;
    pub const NEWCLO: u8 = 27;
    pub const CALLIND: u8 = 28;
    pub const ENVLOAD: u8 = 29;
    pub const IDXR: u8 = 30;
    pub const IDXW: u8 = 31;
    pub const ALEN: u8 = 32;
    pub const NEWARR: u8 = 33;
    pub const NET: u8 = 34;
    pub const BAND: u8 = 35;
    pub const BOR: u8 = 36;
    pub const BXOR: u8 = 37;
    pub const SHL: u8 = 38;
    pub const SHR: u8 = 39;
    pub const USHR: u8 = 40;
    pub const BNOT: u8 = 41;
    pub const ICONST64: u8 = 42;
    pub const ADD64: u8 = 43;
    pub const SUB64: u8 = 44;
    pub const MUL64: u8 = 45;
    pub const DIV64: u8 = 46;
    pub const MOD64: u8 = 47;
    pub const UDIV64: u8 = 48;
    pub const UMOD64: u8 = 49;
    pub const AND64: u8 = 50;
    pub const OR64: u8 = 51;
    pub const XOR64: u8 = 52;
    pub const SHL64: u8 = 53;
    pub const SHR64: u8 = 54;
    pub const USHR64: u8 = 55;
    pub const NEG64: u8 = 56;
    pub const BNOT64: u8 = 57;
    pub const LT64: u8 = 58;
    pub const GT64: u8 = 59;
    pub const LE64: u8 = 60;
    pub const GE64: u8 = 61;
    pub const LTU64: u8 = 62;
    pub const GTU64: u8 = 63;
    pub const LEU64: u8 = 64;
    pub const GEU64: u8 = 65;
    pub const EQ64: u8 = 66;
    pub const NE64: u8 = 67;
    pub const FADD: u8 = 68;
    pub const FSUB: u8 = 69;
    pub const FMUL: u8 = 70;
    pub const FDIV: u8 = 71;
    pub const FMOD: u8 = 72;
    pub const FNEG: u8 = 73;
    pub const FLT: u8 = 74;
    pub const FGT: u8 = 75;
    pub const FLE: u8 = 76;
    pub const FGE: u8 = 77;
    pub const FEQ: u8 = 78;
    pub const FNE: u8 = 79;
    pub const CONV: u8 = 80;
    pub const NORM: u8 = 81;
    pub const PRINTNUM: u8 = 82;
    pub const PRINTBUF: u8 = 83;
    pub const LINE: u8 = 84;
    pub const SRCFILE: u8 = 85;
    pub const IDXB: u8 = 86;
    pub const PRINTSTR: u8 = 87;
    pub const MARK: u8 = 88;
    pub const MRESET: u8 = 89;
    pub const RENTER: u8 = 90;
    pub const RLEAVE: u8 = 91;
    pub const CMP_JMPT: u8 = 92;
    pub const CMP_JMPF: u8 = 93;
    pub const IINC: u8 = 94;
    pub const BIN_L: u8 = 95;
    pub const OP_STORE: u8 = 96;
    pub const IDXR_L: u8 = 97;
    pub const IDXW_L: u8 = 98;
    pub const LOOP: u8 = 99;
    pub const LOOP_R: u8 = 100;
    pub const MULADD: u8 = 101;
    pub const ADDSHR: u8 = 102;
    pub const NEWARR_B: u8 = 103;
    pub const IDXR_B: u8 = 104;
    pub const IDXR_UB: u8 = 105;
    pub const IDXW_B: u8 = 106;
    pub const TRYENTER: u8 = 107;
    pub const TRYLEAVE: u8 = 108;
    pub const THROW: u8 = 109;
    /// `Console.printtable`: cetak array sebagai tabel `index: nilai`.
    pub const PRINTTBL: u8 = 111;
    /// `some(...)` — Option wrapper.
    pub const SOME: u8 = 112;
    /// `none` — Option empty.
    pub const NONE: u8 = 113;
    /// `expr.unwrap()` — unwrap Option.
    pub const UNWRAP: u8 = 114;
    /// `match` case jump-if-true.
    pub const MATCH_JMPT: u8 = 115;
    /// `match` case jump-if-false.
    pub const MATCH_JMPF: u8 = 116;
}

/// Largest bytecode buffer accepted, matching `MAXBUF`.
const MAXBUF: usize = 1 << 22;

/// Emission buffer and label fixups (`Ctx` in C).
struct Ctx {
    buf: Vec<u8>,
    fixes: Vec<(usize, usize)>,
    labpos: Vec<Option<usize>>,
}

impl Ctx {
    fn new() -> Self {
        Self {
            buf: Vec::with_capacity(MAXBUF),
            fixes: Vec::new(),
            labpos: Vec::new(),
        }
    }
}

/// `str` field of `e`, empty when absent (C `e->str`).
fn s(e: &Node) -> &str {
    e.str_.as_deref().unwrap_or("")
}

/// First byte of `e->str`.
fn opc(e: &Node) -> u8 {
    s(e).as_bytes().first().copied().unwrap_or(0)
}

/// One KOP1 backend run over a resolved program.
pub struct GenVm<'a> {
    prog: &'a mut Prog,
    cx: Ctx,
    cur_meth: Option<MethodRef>,
    brk_lab: [usize; 64],
    cont_lab: [usize; 64],
    brk_sp: usize,
    last_line: i32,
    rg_slot: [i32; 64],
    rg_sp: usize,
    loop_rg: [usize; 64],
    try_sp: usize,
    loop_try: [usize; 64],
    last_file: Option<String>,
}

impl<'a> GenVm<'a> {
    /// Backend over a program produced by [`crate::parser::parse_all`].
    #[must_use]
    pub fn new(prog: &'a mut Prog) -> Self {
        Self {
            prog,
            cx: Ctx::new(),
            cur_meth: None,
            brk_lab: [0; 64],
            cont_lab: [0; 64],
            brk_sp: 0,
            last_line: 0,
            rg_slot: [0; 64],
            rg_sp: 0,
            loop_rg: [0; 64],
            try_sp: 0,
            loop_try: [0; 64],
            last_file: None,
        }
    }

    // ── byte emitters ───────────────────────────────────────────────

    fn emit8(&mut self, v: i32) {
        self.cx.buf.push(v as u8);
    }

    fn emit16(&mut self, v: i32) {
        self.cx.buf.extend_from_slice(&(v as u16).to_le_bytes());
    }

    fn emit32(&mut self, v: i64) {
        self.cx.buf.extend_from_slice(&(v as u32).to_le_bytes());
    }

    fn emit_conv(&mut self, from: u8, to: u8) {
        if from == to {
            return;
        }
        self.emit8(i32::from(op::CONV));
        self.emit8(i32::from(from));
        self.emit8(i32::from(to));
    }

    fn emit_norm(&mut self, t: u8) {
        self.emit8(i32::from(op::NORM));
        self.emit8(i32::from(t));
    }

    fn emit_region_leave(&mut self, _slot: i32) {
        self.emit8(i32::from(op::RLEAVE));
    }

    /// Reset every arena opened after the enclosing loop's entry.
    fn emit_loop_exit_resets(&mut self) {
        let base = if self.brk_sp > 0 {
            self.loop_rg[self.brk_sp - 1]
        } else {
            0
        };
        let mut i = self.rg_sp;
        while i > base {
            i -= 1;
            let slot = self.rg_slot[i];
            self.emit_region_leave(slot);
        }
    }

    fn newlab(&mut self) -> usize {
        let l = self.cx.labpos.len();
        self.cx.labpos.push(None);
        l
    }

    fn mark(&mut self, lab: usize) {
        self.cx.labpos[lab] = Some(self.cx.buf.len());
    }

    fn fix_at(&mut self, lab: usize) {
        let pos = self.cx.buf.len();
        self.cx.fixes.push((pos, lab));
        self.emit32(0);
    }

    fn jmp(&mut self, op: u8, lab: usize) {
        self.emit8(i32::from(op));
        self.fix_at(lab);
    }

    fn cp_intern(&mut self, text: &str) -> i32 {
        self.prog.cp_push(text)
    }

    // ── pattern helpers (gen_vm_fuse.inc) ───────────────────────────

    fn cmp_code(text: &str) -> Option<i32> {
        match text {
            "<" => Some(0),
            "<=" => Some(1),
            ">" => Some(2),
            ">=" => Some(3),
            "==" => Some(4),
            "!=" => Some(5),
            _ => None,
        }
    }

    fn cmp_swap(c: i32) -> i32 {
        const SW: [i32; 6] = [2, 3, 0, 1, 4, 5];
        SW[c as usize]
    }

    fn bin_code(text: &str) -> Option<i32> {
        match text {
            "+" => Some(0),
            "-" => Some(1),
            "*" => Some(2),
            "&" => Some(3),
            "|" => Some(4),
            "^" => Some(5),
            _ => None,
        }
    }

    /// Folds an int32 constant expression, wrapping like the C casts.
    fn const_int(e: &Node) -> Option<i64> {
        if e.dty != T_INT {
            return None;
        }
        match e.kind {
            ex::INT => Some(i64::from(e.ival as i32)),
            ex::UN => {
                let v = Self::const_int(e.a.as_deref()?)?;
                match s(e) {
                    "-" => Some(i64::from((-v) as i32)),
                    "~" => Some(i64::from((!v) as i32)),
                    _ => None,
                }
            }
            ex::BIN => {
                let x = Self::const_int(e.a.as_deref()?)?;
                let y = Self::const_int(e.b.as_deref()?)?;
                let v = match s(e) {
                    "+" => x + y,
                    "-" => x - y,
                    "*" => x * y,
                    "&" => x & y,
                    "|" => x | y,
                    "^" => x ^ y,
                    _ => return None,
                };
                Some(i64::from(v as i32))
            }
            _ => None,
        }
    }

    /// Matches `var-int <cmp> constant`.
    fn cond_pat(e: &Node) -> Option<(i32, i32, i32)> {
        if e.kind != ex::BIN {
            return None;
        }
        let mut c = Self::cmp_code(s(e))?;
        if e.a.as_deref()?.dty != T_INT || e.b.as_deref()?.dty != T_INT {
            return None;
        }
        let a = e.a.as_deref()?;
        let b = e.b.as_deref()?;
        let (v, iv) = if a.kind == ex::VAR {
            (a, Self::const_int(b)?)
        } else if b.kind == ex::VAR {
            c = Self::cmp_swap(c);
            (b, Self::const_int(a)?)
        } else {
            return None;
        };
        Some((v.ival as i32, c, iv as i32))
    }

    /// Matches `var-int <cmp> var-int`.
    fn cond_pat2(e: &Node) -> Option<(i32, i32, i32)> {
        if e.kind != ex::BIN {
            return None;
        }
        let c = Self::cmp_code(s(e))?;
        let a = e.a.as_deref()?;
        let b = e.b.as_deref()?;
        if a.dty != T_INT || b.dty != T_INT {
            return None;
        }
        if a.kind != ex::VAR || b.kind != ex::VAR {
            return None;
        }
        Some((a.ival as i32, c, b.ival as i32))
    }

    fn emit_cond_jmp(&mut self, cond: &Node, lab: usize, jtrue: bool) {
        if let Some((slot, cmp, imm)) = Self::cond_pat(cond) {
            self.emit8(i32::from(if jtrue {
                op::CMP_JMPT
            } else {
                op::CMP_JMPF
            }));
            self.emit8(0);
            self.emit8(cmp);
            self.emit16(slot);
            self.emit32(i64::from(imm));
            self.fix_at(lab);
            return;
        }
        self.gen_expr(cond);
        self.jmp(if jtrue { op::JMPT } else { op::JMPF }, lab);
    }

    fn opstore_rhs_ok(t: u8) -> bool {
        ty_is_int(t) && ty_width(t) <= 32 && ty_promote(T_INT, t) == T_INT
    }

    /// Matches `i = i +/- k` and returns the signed delta.
    fn step_pat(stmt: Option<&Node>, slot: i32) -> Option<i32> {
        let stmt = stmt?;
        if stmt.kind != st::ASSIGN || stmt.ival as i32 != slot || stmt.dty != T_INT {
            return None;
        }
        let b = stmt.a.as_deref()?;
        if b.kind != ex::BIN || b.dty != T_INT {
            return None;
        }
        let text = s(b);
        if text != "+" && text != "-" {
            return None;
        }
        let lhs = b.a.as_deref()?;
        if lhs.kind != ex::VAR || lhs.ival as i32 != slot {
            return None;
        }
        let k = Self::const_int(b.b.as_deref()?)?;
        if !(0..=2_147_483_647).contains(&k) {
            return None;
        }
        Some(if text.starts_with('+') {
            k as i32
        } else {
            -(k as i32)
        })
    }

    // ── statements ──────────────────────────────────────────────────

    fn gen_stmts(&mut self, lst: &Node) {
        let mut cur = Some(lst);
        while let Some(n) = cur {
            self.gen_stmt(n);
            cur = n.next.as_deref();
        }
    }

    fn gen_stmt(&mut self, stmt: &Node) {
        if stmt.line > 0 && stmt.line as i32 != self.last_line {
            self.emit8(i32::from(op::LINE));
            self.emit16((stmt.line & 0xffff) as i32);
            self.last_line = stmt.line as i32;
        }
        if let Some(f) = &stmt.file
            && self.last_file.as_deref() != Some(f.as_ref()) {
                let cp = self.cp_intern(f);
                self.emit8(i32::from(op::SRCFILE));
                self.emit16(cp);
                self.last_file = Some(f.to_string());
            }

        match stmt.kind {
            st::VAR | st::ASSIGN => self.gen_var_or_assign(stmt),
            st::IF => {
                let lelse = self.newlab();
                let lend = self.newlab();
                if let Some(a) = stmt.a.as_deref() {
                    self.gen_expr(a);
                }
                self.jmp(op::JMPF, lelse);
                if let Some(b) = stmt.b.as_deref() {
                    self.gen_stmts(b);
                }
                self.jmp(op::JMP, lend);
                self.mark(lelse);
                if let Some(c) = stmt.c.as_deref() {
                    self.gen_stmts(c);
                }
                self.mark(lend);
            }
            st::WHILE => self.gen_while(stmt),
            st::DO => {
                let ltop = self.newlab();
                let lcont = self.newlab();
                let lend = self.newlab();
                let pdb = self.brk_lab[self.brk_sp];
                let pdc = self.cont_lab[self.brk_sp];
                self.loop_rg[self.brk_sp] = self.rg_sp;
                self.loop_try[self.brk_sp] = self.try_sp;
                self.brk_lab[self.brk_sp] = lend;
                self.cont_lab[self.brk_sp] = lcont;
                self.brk_sp += 1;
                self.mark(ltop);
                if let Some(b) = stmt.b.as_deref() {
                    self.gen_stmts(b);
                }
                self.mark(lcont);
                if let Some(a) = stmt.a.as_deref() {
                    self.emit_cond_jmp(a, ltop, true);
                }
                self.mark(lend);
                self.brk_sp -= 1;
                self.brk_lab[self.brk_sp] = pdb;
                self.cont_lab[self.brk_sp] = pdc;
            }
            st::FOR => self.gen_for(stmt),
            st::BRK => {
                self.emit_loop_exit_resets();
                let base = if self.brk_sp > 0 {
                    self.loop_try[self.brk_sp - 1]
                } else {
                    0
                };
                let mut i = self.try_sp;
                while i > base {
                    i -= 1;
                    self.emit8(i32::from(op::TRYLEAVE));
                }
                let lab = self.brk_lab[self.brk_sp - 1];
                self.jmp(op::JMP, lab);
            }
            st::CONT => {
                self.emit_loop_exit_resets();
                let base = if self.brk_sp > 0 {
                    self.loop_try[self.brk_sp - 1]
                } else {
                    0
                };
                let mut i = self.try_sp;
                while i > base {
                    i -= 1;
                    self.emit8(i32::from(op::TRYLEAVE));
                }
                let lab = self.cont_lab[self.brk_sp - 1];
                self.jmp(op::JMP, lab);
            }
            st::RETURN => {
                if let Some(a) = stmt.a.as_deref() {
                    self.gen_expr(a);
                    let ret = self
                        .cur_meth
                        .as_ref()
                        .map_or(T_VOID, |m| m.borrow().ret);
                    self.emit_conv(a.dty, ret);
                } else {
                    self.emit8(i32::from(op::ICONST));
                    self.emit32(0);
                }
                let mut i = self.rg_sp;
                while i > 0 {
                    i -= 1;
                    let slot = self.rg_slot[i];
                    self.emit_region_leave(slot);
                }
                let mut i = self.try_sp;
                while i > 0 {
                    i -= 1;
                    self.emit8(i32::from(op::TRYLEAVE));
                }
                self.emit8(i32::from(op::RET));
            }
            st::PRINT => {
                if stmt.str_.is_some() {
                    self.emit8(i32::from(if stmt.ival != 0 {
                        op::PRINTSLN
                    } else {
                        op::PRINTS
                    }));
                    self.emit16(stmt.cp as i32);
                } else if let Some(a) = stmt.a.as_deref() {
                    self.gen_expr(a);
                    let pt = a.dty;
                    let ln = i32::from(stmt.ival != 0);
                    if pt == T_INT || pt == T_BOOL {
                        self.emit8(i32::from(if stmt.ival != 0 {
                            op::PRINTILN
                        } else {
                            op::PRINTI
                        }));
                    } else if pt == T_STR {
                        self.emit8(i32::from(op::PRINTSTR));
                        self.emit8(ln);
                    } else if pt == T_ARI {
                        self.emit8(i32::from(op::PRINTBUF));
                        self.emit8(ln);
                    } else {
                        self.emit8(i32::from(op::PRINTNUM));
                        self.emit8(i32::from(pt));
                        self.emit8(ln);
                    }
                }
            }
            st::PRINTTBL => {
                if let Some(a) = stmt.a.as_deref() {
                    self.gen_expr(a);
                    // arrref di tumpukan; opcode PRINTTBL mencetak tabel `index: nilai`.
                    self.emit8(i32::from(op::PRINTTBL));
                }
            }
            st::MATCH => {
                // `match expr { case pat => stmt, ... }`
                // Match codegen belum diimplementasi penuh di VM.
                // Untuk saat ini: evaluasi ekspresi match dan buang hasil.
                if let Some(a) = stmt.a.as_deref() {
                    self.gen_expr(a);
                    self.emit8(i32::from(op::POP));
                }
            }
            st::EXPR => {
                if let Some(a) = stmt.a.as_deref() {
                    self.gen_expr(a);
                    self.emit8(i32::from(op::POP));
                }
            }
            st::BLOCK => {
                if let Some(d) = stmt.d.as_deref() {
                    self.gen_stmts(d);
                }
            }
            st::REGION => {
                self.emit8(i32::from(op::RENTER));
                self.emit32(stmt.cp);
                self.rg_slot[self.rg_sp] = stmt.ival as i32;
                self.rg_sp += 1;
                if let Some(d) = stmt.d.as_deref() {
                    self.gen_stmts(d);
                }
                self.rg_sp -= 1;
                self.emit_region_leave(stmt.ival as i32);
            }
            st::IDXASG => {
                if let Some(c) = stmt.c.as_deref() {
                    self.gen_expr(c);
                }
                let at = stmt.a.as_deref().map_or(T_INT, |a| a.dty);
                let et = ty_elem(at);
                if ty_is_float(et)
                    && let Some(c) = stmt.c.as_deref()
                        && c.dty != et {
                            self.emit_conv(c.dty, et);
                        }
                let fast = stmt
                    .a
                    .as_deref()
                    .zip(stmt.b.as_deref())
                    .is_some_and(|(a, b)| {
                        a.kind == ex::VAR
                            && b.kind == ex::VAR
                            && a.dty != T_BYTEARR
                            && a.dty != T_U8ARR
                    });
                if fast {
                    self.emit8(i32::from(op::IDXW_L));
                    self.emit16(stmt.a.as_deref().unwrap().ival as i32);
                    self.emit16(stmt.b.as_deref().unwrap().ival as i32);
                } else {
                    if let Some(a) = stmt.a.as_deref() {
                        self.gen_expr(a);
                    }
                    if let Some(b) = stmt.b.as_deref() {
                        self.gen_expr(b);
                    }
                    if at == T_BYTEARR || at == T_U8ARR {
                        self.emit8(i32::from(op::IDXW_B));
                    } else {
                        self.emit8(i32::from(op::IDXW));
                    }
                }
            }
            st::THROW => {
                if let Some(a) = stmt.a.as_deref() {
                    self.gen_expr(a);
                }
                self.emit8(i32::from(op::THROW));
            }
            st::TRY => {
                let lcatch = self.newlab();
                let lend = self.newlab();
                self.jmp(op::TRYENTER, lcatch);
                self.try_sp += 1;
                if let Some(b) = stmt.b.as_deref() {
                    self.gen_stmts(b);
                }
                self.try_sp -= 1;
                self.emit8(i32::from(op::TRYLEAVE));
                self.jmp(op::JMP, lend);
                self.mark(lcatch);
                self.emit8(i32::from(op::ISTORE));
                self.emit16(stmt.ival as i32);
                if let Some(d) = stmt.d.as_deref() {
                    self.gen_stmts(d);
                }
                self.mark(lend);
            }
            other => die(format!("gen_vm: statement kind={other}")),
        }
    }

    fn gen_var_or_assign(&mut self, stmt: &Node) {
        if stmt.kind == st::ASSIGN
            && let Some(b) = stmt.a.as_deref()
                && stmt.dty == T_INT && b.dty == T_INT && b.kind == ex::BIN {
                    // x = x*C+K
                    if s(b) == "+" {
                        if let Some(mul) = b.a.as_deref()
                            && mul.kind == ex::BIN
                                && s(mul) == "*"
                                && mul.dty == T_INT
                                && mul.a.as_deref().is_some_and(|x| {
                                    x.kind == ex::VAR
                                        && x.dty == T_INT
                                        && x.ival as i32 == stmt.ival as i32
                                })
                            {
                                let c = mul.b.as_deref().and_then(Self::const_int);
                                let k = b.b.as_deref().and_then(Self::const_int);
                                if let (Some(c), Some(k)) = (c, k) {
                                    self.emit8(i32::from(op::MULADD));
                                    self.emit16(stmt.ival as i32);
                                    self.emit32(c);
                                    self.emit32(k);
                                    return;
                                }
                            }
                        // x = x + (y >>> K)
                        if let Some(lhs) = b.a.as_deref()
                            && lhs.kind == ex::VAR
                                && lhs.dty == T_INT
                                && lhs.ival as i32 == stmt.ival as i32
                                && let Some(sh) = b.b.as_deref()
                                    && sh.kind == ex::BIN && s(sh) == ">>>"
                                        && let Some(y) = sh.a.as_deref() {
                                            let k = sh.b.as_deref().and_then(Self::const_int);
                                            if y.kind == ex::VAR
                                                && y.dty == T_INT
                                                && k.is_some_and(|k| (0..=31).contains(&k))
                                            {
                                                self.emit8(i32::from(op::ADDSHR));
                                                self.emit16(stmt.ival as i32);
                                                self.emit16(y.ival as i32);
                                                self.emit8(k.unwrap() as i32);
                                                return;
                                            }
                                        }
                    }
                    // x = x <op> y
                    if !s(b).is_empty() && b.dty == T_INT
                        && let Some(lhs) = b.a.as_deref()
                            && lhs.kind == ex::VAR
                                && lhs.ival as i32 == stmt.ival as i32
                                && b.b
                                    .as_deref()
                                    .is_some_and(|r| Self::opstore_rhs_ok(r.dty))
                                && let Some(code) = Self::bin_code(s(b))
                                    && let Some(rhs) = b.b.as_deref() {
                                        self.gen_expr(rhs);
                                        self.emit8(i32::from(op::OP_STORE));
                                        self.emit8(0);
                                        self.emit8(code);
                                        self.emit16(stmt.ival as i32);
                                        return;
                                    }
                }
        if let Some(a) = stmt.a.as_deref() {
            self.gen_expr(a);
            self.emit_conv(a.dty, stmt.dty);
        }
        self.emit8(i32::from(op::ISTORE));
        self.emit16(stmt.ival as i32);
    }

    fn gen_while(&mut self, stmt: &Node) {
        let ltop = self.newlab();
        let lcont = self.newlab();
        let lend = self.newlab();
        let pdb = self.brk_lab[self.brk_sp];
        let pdc = self.cont_lab[self.brk_sp];
        let fast = stmt.a.as_deref().and_then(Self::cond_pat).is_some();
        self.loop_rg[self.brk_sp] = self.rg_sp;
        self.loop_try[self.brk_sp] = self.try_sp;
        self.brk_lab[self.brk_sp] = lend;
        self.cont_lab[self.brk_sp] = lcont;
        self.brk_sp += 1;
        if fast {
            let cond = stmt.a.as_deref().unwrap();
            self.emit_cond_jmp(cond, lend, false);
            self.mark(ltop);
            if let Some(b) = stmt.b.as_deref() {
                self.gen_stmts(b);
            }
            self.mark(lcont);
            self.emit_cond_jmp(cond, ltop, true);
        } else {
            self.mark(ltop);
            self.mark(lcont);
            if let Some(a) = stmt.a.as_deref() {
                self.gen_expr(a);
            }
            self.jmp(op::JMPF, lend);
            if let Some(b) = stmt.b.as_deref() {
                self.gen_stmts(b);
            }
            self.jmp(op::JMP, ltop);
        }
        self.mark(lend);
        self.brk_sp -= 1;
        self.brk_lab[self.brk_sp] = pdb;
        self.cont_lab[self.brk_sp] = pdc;
    }

    fn gen_for(&mut self, stmt: &Node) {
        if let Some(a) = stmt.a.as_deref() {
            self.gen_stmt(a);
        }
        let ltop = self.newlab();
        let lend = self.newlab();
        let lcont = self.newlab();
        let pdb = self.brk_lab[self.brk_sp];
        let pdc = self.cont_lab[self.brk_sp];

        let mut varb = false;
        let mut bound = 0;
        let mut slot = 0;
        let mut cmp = 0;
        let mut imm = 0;
        let mut fast = false;
        if let Some((sl, c, im)) = stmt.b.as_deref().and_then(Self::cond_pat) {
            fast = true;
            slot = sl;
            cmp = c;
            imm = im;
        } else if let Some((sl, c, bd)) = stmt.b.as_deref().and_then(Self::cond_pat2) {
            fast = true;
            varb = true;
            slot = sl;
            cmp = c;
            bound = bd;
        }
        let delta = if fast {
            Self::step_pat(stmt.c.as_deref(), slot)
        } else {
            None
        };
        let inc = delta.is_some();

        self.loop_rg[self.brk_sp] = self.rg_sp;
        self.loop_try[self.brk_sp] = self.try_sp;
        self.brk_lab[self.brk_sp] = lend;
        self.cont_lab[self.brk_sp] = lcont;
        self.brk_sp += 1;
        if fast {
            let cond = stmt.b.as_deref().unwrap();
            self.emit_cond_jmp(cond, lend, false);
            self.mark(ltop);
            if let Some(d) = stmt.d.as_deref() {
                self.gen_stmts(d);
            }
            self.mark(lcont);
            if inc {
                if varb {
                    self.emit8(i32::from(op::LOOP_R));
                    self.emit8(0);
                    self.emit8(cmp);
                    self.emit16(slot);
                    self.emit32(i64::from(delta.unwrap()));
                    self.emit16(bound);
                    self.fix_at(ltop);
                } else {
                    self.emit8(i32::from(op::LOOP));
                    self.emit8(0);
                    self.emit8(cmp);
                    self.emit16(slot);
                    self.emit32(i64::from(delta.unwrap()));
                    self.emit32(i64::from(imm));
                    self.fix_at(ltop);
                }
            } else {
                if let Some(c) = stmt.c.as_deref() {
                    self.gen_stmt(c);
                }
                self.emit_cond_jmp(cond, ltop, true);
            }
        } else {
            self.mark(ltop);
            if let Some(b) = stmt.b.as_deref() {
                self.gen_expr(b);
                self.jmp(op::JMPF, lend);
            }
            if let Some(d) = stmt.d.as_deref() {
                self.gen_stmts(d);
            }
            self.mark(lcont);
            if let Some(c) = stmt.c.as_deref() {
                self.gen_stmt(c);
            }
            self.jmp(op::JMP, ltop);
        }
        self.mark(lend);
        self.brk_sp -= 1;
        self.brk_lab[self.brk_sp] = pdb;
        self.cont_lab[self.brk_sp] = pdc;
    }

    // ── expressions (gen_vm_expr.inc) ───────────────────────────────

    fn gen_bin_typed(&mut self, e: &Node) {
        let a = e.a.as_deref().unwrap();
        let b = e.b.as_deref().unwrap();
        let lt = a.dty;
        let rt = b.dty;
        let op = opc(e);
        let text = s(e);
        let is_shift = text == "<<" || text == ">>" || text == ">>>";
        let mut is_cmp = (op == b'=' || op == b'!') && text.len() > 1;
        if !is_cmp {
            is_cmp = op == b'<' || op == b'>' || text == "<=" || text == ">=";
        }
        let p = if is_shift { lt } else { ty_promote(lt, rt) };

        if ty_is_arr(lt) && lt == rt && is_cmp {
            self.gen_expr(a);
            self.gen_expr(b);
            self.emit8(i32::from(if op == b'=' {
                op::EQ64
            } else {
                op::NE64
            }));
            return;
        }

        self.gen_expr(a);
        self.emit_conv(lt, p);
        self.gen_expr(b);
        if !is_shift {
            self.emit_conv(rt, p);
        }

        if ty_is_float(p) {
            let sub = i32::from(p != T_FLOAT);
            if is_cmp {
                let o = if op == b'=' {
                    op::FEQ
                } else if op == b'!' {
                    op::FNE
                } else if text == "<=" {
                    op::FLE
                } else if text == ">=" {
                    op::FGE
                } else if op == b'<' {
                    op::FLT
                } else {
                    op::FGT
                };
                self.emit8(i32::from(o));
                self.emit8(sub);
            } else {
                let o = match op {
                    b'+' => op::FADD,
                    b'-' => op::FSUB,
                    b'*' => op::FMUL,
                    b'/' => op::FDIV,
                    b'%' => op::FMOD,
                    _ => die(format!("gen_vm: operator float '{text}'")),
                };
                self.emit8(i32::from(o));
                self.emit8(sub);
            }
            return;
        }

        let uns = ty_is_uint(p);
        if is_shift {
            let mut mask = ty_width(p) - 1;
            if mask <= 0 {
                mask = 31;
            }
            let o = if text == "<<" {
                op::SHL64
            } else if text == ">>" {
                op::SHR64
            } else {
                op::USHR64
            };
            self.emit8(i32::from(o));
            self.emit8(mask);
            self.emit_norm(p);
            return;
        }
        if is_cmp {
            let o = if op == b'=' {
                op::EQ64
            } else if op == b'!' {
                op::NE64
            } else if text == "<=" {
                if uns {
                    op::LEU64
                } else {
                    op::LE64
                }
            } else if text == ">=" {
                if uns {
                    op::GEU64
                } else {
                    op::GE64
                }
            } else if op == b'<' {
                if uns {
                    op::LTU64
                } else {
                    op::LT64
                }
            } else if uns {
                op::GTU64
            } else {
                op::GT64
            };
            self.emit8(i32::from(o));
            return;
        }
        let o = match op {
            b'+' => op::ADD64,
            b'-' => op::SUB64,
            b'*' => op::MUL64,
            b'/' => {
                if uns {
                    op::UDIV64
                } else {
                    op::DIV64
                }
            }
            b'%' => {
                if uns {
                    op::UMOD64
                } else {
                    op::MOD64
                }
            }
            b'&' => op::AND64,
            b'|' => op::OR64,
            b'^' => op::XOR64,
            _ => die(format!("gen_vm: operator '{text}'")),
        };
        self.emit8(i32::from(o));
        self.emit_norm(p);
    }

    fn gen_expr(&mut self, e: &Node) {
        match e.kind {
            ex::INT => {
                let t = e.dty;
                if t == T_INT {
                    self.emit8(i32::from(op::ICONST));
                    self.emit32(e.ival);
                } else {
                    let bits: u64 = if t == T_FLOAT {
                        (e.fval as f32).to_bits() as u64
                    } else if t == T_DOUBLE {
                        e.fval.to_bits()
                    } else {
                        e.ival as u64
                    };
                    self.emit8(i32::from(op::ICONST64));
                    for k in 0..8 {
                        self.emit8(((bits >> (8 * k)) & 0xff) as i32);
                    }
                }
            }
            ex::BOOL => {
                self.emit8(i32::from(op::ICONST));
                self.emit32(e.ival);
            }
            ex::STRLIT => {
                self.emit8(i32::from(op::NET));
                self.emit16(5);
                self.emit16(e.cp as i32);
            }
            ex::CAST => {
                if let Some(a) = e.a.as_deref() {
                    self.gen_expr(a);
                    self.emit_conv(a.dty, e.dty);
                }
            }
            ex::VAR => {
                self.emit8(i32::from(op::ILOAD));
                self.emit16(e.ival as i32);
            }
            ex::UN => {
                let t = e.dty;
                if let Some(a) = e.a.as_deref() {
                    self.gen_expr(a);
                }
                if opc(e) == b'!' {
                    self.emit8(i32::from(op::NOT));
                } else if ty_is_float(t) {
                    self.emit8(i32::from(op::FNEG));
                    self.emit8(i32::from(t != T_FLOAT));
                } else if t == T_INT {
                    self.emit8(i32::from(if opc(e) == b'-' {
                        op::NEG
                    } else {
                        op::BNOT
                    }));
                } else {
                    self.emit8(i32::from(if opc(e) == b'-' {
                        op::NEG64
                    } else {
                        op::BNOT64
                    }));
                    self.emit_norm(t);
                }
            }
            ex::CALL => {
                let params: Vec<u8> = e
                    .meth
                    .as_ref()
                    .map(|m| m.borrow().params.iter().map(|p| p.ty).collect())
                    .unwrap_or_default();
                let mut i = 0usize;
                let mut cur = e.a.as_deref();
                while let Some(an) = cur {
                    self.gen_expr(an);
                    if let Some(&pt) = params.get(i) {
                        self.emit_conv(an.dty, pt);
                    }
                    i += 1;
                    cur = an.next.as_deref();
                }
                self.emit8(i32::from(op::CALL));
                self.emit16(e.ival as i32);
                self.emit16(i as i32);
            }
            ex::ARROW => {
                let (index, ncapt, caps) = {
                    let hm = e.lam.as_ref().expect("lambda tanpa metode");
                    let b = hm.borrow();
                    (b.index, b.ncapt, b.captslot)
                };
                self.emit8(i32::from(op::NEWCLO));
                self.emit16(index);
                self.emit16(ncapt as i32);
                for &c in caps.iter().take(ncapt) {
                    self.emit16(c as i32);
                }
            }
            ex::FCALL => {
                let mut i = 0;
                let mut cur = e.a.as_deref();
                while let Some(an) = cur {
                    self.gen_expr(an);
                    i += 1;
                    cur = an.next.as_deref();
                }
                if let Some(b) = e.b.as_deref() {
                    self.gen_expr(b);
                }
                self.emit8(i32::from(op::CALLIND));
                self.emit16(i);
            }
            ex::NET => {
                if e.ival != 5 && e.ival != 6 {
                    let mut cur = e.a.as_deref();
                    while let Some(aa) = cur {
                        self.gen_expr(aa);
                        cur = aa.next.as_deref();
                    }
                }
                self.emit8(i32::from(op::NET));
                self.emit16(e.ival as i32);
                if e.ival == 5 || e.ival == 6 {
                    self.emit16(e.cp as i32);
                }
            }
            ex::ENVLOAD => {
                self.emit8(i32::from(op::ENVLOAD));
                self.emit16(e.ival as i32);
            }
            ex::NEWARR => {
                if let Some(a) = e.a.as_deref() {
                    self.gen_expr(a);
                }
                if e.dty == T_BYTEARR || e.dty == T_U8ARR {
                    self.emit8(i32::from(op::NEWARR_B));
                } else {
                    self.emit8(i32::from(op::NEWARR));
                }
            }
            ex::SOME => {
                if let Some(a) = e.a.as_deref() {
                    self.gen_expr(a);
                }
                self.emit8(i32::from(op::SOME));
            }
            ex::NONE => {
                self.emit8(i32::from(op::NONE));
            }
            ex::UNWRAP => {
                if let Some(a) = e.a.as_deref() {
                    self.gen_expr(a);
                }
                self.emit8(i32::from(op::UNWRAP));
            }
            ex::IDX => {
                let a = e.a.as_deref().unwrap();
                let b = e.b.as_deref().unwrap();
                if a.kind == ex::VAR
                    && b.kind == ex::VAR
                    && a.dty != T_STR
                    && a.dty != T_BYTEARR
                    && a.dty != T_U8ARR
                {
                    self.emit8(i32::from(op::IDXR_L));
                    self.emit16(a.ival as i32);
                    self.emit16(b.ival as i32);
                } else {
                    self.gen_expr(a);
                    self.gen_expr(b);
                    let o = if a.dty == T_STR {
                        op::IDXB
                    } else if a.dty == T_BYTEARR {
                        op::IDXR_B
                    } else if a.dty == T_U8ARR {
                        op::IDXR_UB
                    } else {
                        op::IDXR
                    };
                    self.emit8(i32::from(o));
                }
            }
            ex::LEN => {
                if let Some(a) = e.a.as_deref() {
                    self.gen_expr(a);
                }
                self.emit8(i32::from(op::ALEN));
            }
            ex::TERN => {
                let lelse = self.newlab();
                let lend = self.newlab();
                if let Some(a) = e.a.as_deref() {
                    self.gen_expr(a);
                }
                self.jmp(op::JMPF, lelse);
                if let Some(b) = e.b.as_deref() {
                    self.gen_expr(b);
                }
                self.jmp(op::JMP, lend);
                self.mark(lelse);
                if let Some(c) = e.c.as_deref() {
                    self.gen_expr(c);
                }
                self.mark(lend);
            }
            ex::BIN => self.gen_bin(e),
            other => die(format!("gen_vm: ekspresi kind={other}")),
        }
    }

    fn gen_bin(&mut self, e: &Node) {
        let a = e.a.as_deref().unwrap();
        let b = e.b.as_deref().unwrap();
        let bl = a.dty;
        let br = b.dty;
        let bres = e.dty;
        let intish = |t: u8| t == T_INT || t == T_BOOL;
        if !(intish(bl) && intish(br) && intish(bres)) {
            self.gen_bin_typed(e);
            return;
        }
        let op = opc(e);
        let text = s(e);
        if (op == b'&' || op == b'|') && text.len() > 1 {
            let lres = self.newlab();
            let lend = self.newlab();
            let vfall = i32::from(op == b'&');
            let vres = i32::from(op != b'&');
            self.gen_expr(a);
            self.jmp(
                if op == b'&' { op::JMPF } else { op::JMPT },
                lres,
            );
            self.gen_expr(b);
            self.jmp(
                if op == b'&' { op::JMPF } else { op::JMPT },
                lres,
            );
            self.emit8(i32::from(op::ICONST));
            self.emit32(i64::from(vfall));
            self.jmp(op::JMP, lend);
            self.mark(lres);
            self.emit8(i32::from(op::ICONST));
            self.emit32(i64::from(vres));
            self.mark(lend);
            return;
        }
        if a.kind == ex::VAR && b.kind == ex::VAR && bres == T_INT
            && let Some(code) = Self::bin_code(text) {
                self.emit8(i32::from(op::BIN_L));
                self.emit8(0);
                self.emit8(code);
                self.emit16(a.ival as i32);
                self.emit16(b.ival as i32);
                return;
            }
        self.gen_expr(a);
        self.gen_expr(b);
        let o = if text == "<=" {
            op::LE
        } else if text == ">=" {
            op::GE
        } else if text == "<<" {
            op::SHL
        } else if text == ">>" {
            op::SHR
        } else if text == ">>>" {
            op::USHR
        } else {
            match op {
                b'+' => op::ADD,
                b'-' => op::SUB,
                b'*' => op::MUL,
                b'/' => op::DIV,
                b'%' => op::MOD,
                b'<' => op::LT,
                b'>' => op::GT,
                b'=' => op::EQ,
                b'!' => op::NE,
                b'&' => op::BAND,
                b'|' => op::BOR,
                b'^' => op::BXOR,
                _ => die(format!("gen_vm: operator '{text}'")),
            }
        };
        self.emit8(i32::from(o));
    }

    // ── method and file writer ──────────────────────────────────────

    fn write_method(&mut self, out: &mut Vec<u8>, m: &MethodRef) {
        self.cx.buf.clear();
        self.cx.fixes.clear();
        self.cx.labpos.clear();
        self.last_line = 0;
        self.last_file = None;
        self.try_sp = 0;
        self.brk_sp = 0;
        self.rg_sp = 0;
        self.cur_meth = Some(m.clone());

        {
            let mb = m.borrow();
            if let Some(body) = mb.body.as_deref() {
                self.gen_stmts(body);
            }
        }
        self.emit8(i32::from(op::ICONST));
        self.emit32(0);
        self.emit8(i32::from(op::RET));

        for (pos, lab) in self.cx.fixes.clone() {
            let Some(target) = self.cx.labpos.get(lab).copied().flatten() else {
                die(format!("label {lab} tidak didefinisikan"));
            };
            let bytes = (target as u32).to_le_bytes();
            if let Some(slot) = self.cx.buf.get_mut(pos..pos + 4) {
                slot.copy_from_slice(&bytes);
            }
        }

        let (name, nparams, nlocals) = {
            let mb = m.borrow();
            (mb.name.clone(), mb.params.len() as i32, mb.nlocals)
        };
        let nl = name.len();
        if nl > 255 {
            die("nama metode terlalu panjang");
        }
        out.push(nl as u8);
        out.extend_from_slice(name.as_bytes());
        let clen = self.cx.buf.len() as i32;
        let mut hdr = [0u8; 8];
        hdr[0] = (nparams & 0xff) as u8;
        hdr[1] = ((nparams >> 8) & 0xff) as u8;
        hdr[2] = (nlocals & 0xff) as u8;
        hdr[3] = ((nlocals >> 8) & 0xff) as u8;
        hdr[4] = (clen & 0xff) as u8;
        hdr[5] = ((clen >> 8) & 0xff) as u8;
        hdr[6] = ((clen >> 16) & 0xff) as u8;
        hdr[7] = ((clen >> 24) & 0xff) as u8;
        out.extend_from_slice(&hdr);
        out.extend_from_slice(&self.cx.buf);
    }

    /// Emits `outpath` exactly like the C `gen_vm`.
    ///
    /// # Errors
    ///
    /// Calls [`die`] (process exit 1) on a label/size error or write failure.
    pub fn gen_vm(&mut self, outpath: &str) {
        // Pre-pass: intern each method's source file before the header.
        let files: Vec<String> = self
            .prog
            .methods
            .iter()
            .filter_map(|m| {
                let b = m.borrow();
                b.body
                    .as_deref()
                    .and_then(|bd| bd.file.as_ref())
                    .map(|f| f.to_string())
            })
            .collect();
        for f in files {
            self.prog.cp_push(&f);
        }

        let nmethods = self.prog.methods.len() as i32;
        let ncp = self.prog.cpool.len() as i32;
        if ncp > 0xffff {
            die("terlalu banyak konstanta string");
        }
        if nmethods > 0xffff {
            die("terlalu banyak metode");
        }

        let mut out: Vec<u8> = Vec::with_capacity(1 << 16);
        out.extend_from_slice(b"KOP1");
        out.push((nmethods & 0xff) as u8);
        out.push(((nmethods >> 8) & 0xff) as u8);
        out.push((ncp & 0xff) as u8);
        out.push(((ncp >> 8) & 0xff) as u8);

        let methods = self.prog.methods.clone();
        for m in &methods {
            self.write_method(&mut out, m);
        }

        for text in &self.prog.cpool {
            let bytes = text.as_bytes();
            let sl = bytes.len();
            out.extend_from_slice(&(sl as u32).to_le_bytes());
            out.extend_from_slice(bytes);
        }

        if let Err(err) = std::fs::write(outpath, &out) {
            let _ = err;
            die(format!("tidak bisa menulis {outpath}"));
        }
    }
}
