//! ARM64 (aarch64) assembly backend — port of `src/gen_a64.c`,
//! `src/gen_a64_expr.inc` and `src/gen_a64_rt.inc`.
//!
//! The emitter is a straight transcription of the C code so the generated
//! assembly stays byte-identical with `bin/kopicc -t a64`.

// The transcription follows the C emitter line by line; these lints would
// force control-flow rewrites that could change the emitted assembly.
#![allow(
    clippy::blocks_in_conditions,
    clippy::field_reassign_with_default,
    clippy::identity_op,
    clippy::implicit_saturating_sub,
    clippy::needless_late_init,
    clippy::needless_lifetimes,
    clippy::needless_range_loop,
    clippy::single_match,
    clippy::unnecessary_unwrap
)]

use crate::ast::{ex, st, Method, MethodRef, Node, Prog};
use crate::diag::die;
use crate::ty::*;

/// `is64ty` in the C backend: the value occupies a full 64-bit slot.
fn is64ty(t: u8) -> bool {
    t == T_FN
        || ty_is_arr(t)
        || t == T_LONG
        || t == T_UINT64
        || t == T_UINT8
        || t == T_UINT16
        || t == T_UINT32
        || t == T_BYTE
        || t == T_SHORT
        || t == T_STR
        || t == T_FLOAT
        || t == T_DOUBLE
}

/// Child node that the C backend dereferences without a null check.
fn nd<'x>(n: &'x Option<Box<Node>>) -> &'x Node {
    match n.as_deref() {
        Some(v) => v,
        None => die("gen_a64: node kosong"),
    }
}

/// `e->str` as a string slice (empty when absent).
fn s(e: &Node) -> &str {
    e.str_.as_deref().unwrap_or("")
}

fn imax(a: i32, b: i32) -> i32 {
    if a > b { a } else { b }
}

fn try_depth1(s: &Node) -> i32 {
    match s.kind {
        st::TRY => 1 + imax(
            try_depth_max(s.b.as_deref()),
            try_depth_max(s.d.as_deref()),
        ),
        st::IF => imax(
            try_depth_max(s.b.as_deref()),
            try_depth_max(s.c.as_deref()),
        ),
        st::WHILE | st::DO => try_depth_max(s.b.as_deref()),
        st::FOR => imax(
            imax(
                try_depth_max(s.a.as_deref()),
                try_depth_max(s.d.as_deref()),
            ),
            try_depth_max(s.c.as_deref()),
        ),
        st::BLOCK | st::REGION => try_depth_max(s.d.as_deref()),
        _ => 0,
    }
}

fn try_depth_max(s: Option<&Node>) -> i32 {
    let mut mx = 0;
    let mut cur = s;
    while let Some(n) = cur {
        mx = imax(mx, try_depth1(n));
        cur = n.next.as_deref();
    }
    mx
}

/// `simple_expr`: operands that can be loaded straight into a register.
fn simple_expr(e: &Node) -> bool {
    if e.kind == ex::VAR || e.kind == ex::INT || e.kind == ex::BOOL {
        return true;
    }
    if e.kind == ex::LEN && e.a.as_deref().is_some_and(|a| a.kind == ex::VAR) {
        return true;
    }
    if e.kind == ex::IDX
        && e.a.as_deref().is_some_and(|a| a.kind == ex::VAR)
        && e.b
            .as_deref()
            .is_some_and(|b| b.kind == ex::VAR || b.kind == ex::INT)
        && (e.dty == T_INT || e.dty == T_LONG)
    {
        return true;
    }
    false
}

/// One aarch64 backend run over a resolved program.
struct GenA64<'a> {
    prog: &'a Prog,
    out: String,
    nlab: i32,
    netlbl: i32,
    arrlbl: i32,
    trap_cnt: i32,
    brk_lab: [i32; 64],
    cont_lab: [i32; 64],
    brk_sp: i32,
    rg_slot: [i32; 64],
    rg_sp: i32,
    loop_rg: [i32; 64],
    loop_try: [i32; 64],
    try_sp: i32,
    try_slot: [i32; 64],
    framew_cur: i64,
    cur_ret_label: i32,
    loc_reg: [i32; 8],
    loc_nreg: i32,
    safe_arr_slot: i32,
    safe_idx_slot: i32,
}

impl<'a> GenA64<'a> {
    fn new(prog: &'a Prog) -> Self {
        Self {
            prog,
            out: String::new(),
            nlab: 0,
            netlbl: 0,
            arrlbl: 0,
            trap_cnt: 0,
            brk_lab: [0; 64],
            cont_lab: [0; 64],
            brk_sp: 0,
            rg_slot: [0; 64],
            rg_sp: 0,
            loop_rg: [0; 64],
            loop_try: [0; 64],
            try_sp: 0,
            try_slot: [0; 64],
            framew_cur: 0,
            cur_ret_label: 0,
            loc_reg: [-1; 8],
            loc_nreg: 0,
            safe_arr_slot: -1,
            safe_idx_slot: -1,
        }
    }

    fn emit(&mut self, line: &str) {
        self.out.push_str(line);
        self.out.push('\n');
    }

    fn newlab(&mut self) -> i32 {
        let l = self.nlab;
        self.nlab += 1;
        l
    }

    fn push_x(&mut self) {
        self.emit("\tstr\tx0, [sp, #-16]!");
    }

    fn pop_x(&mut self, r: &str) {
        self.emit(&format!("\tldr\t{}, [sp], #16", r));
    }

    fn push_w0(&mut self) {
        self.emit("\tstr\tw0, [sp, #-16]!");
    }

    fn pop_w(&mut self, r: &str) {
        self.emit(&format!("\tldr\t{}, [sp], #16", r));
    }

    fn push_val(&mut self, is64: i32) {
        if is64 != 0 {
            self.emit("\tstr\tx0, [sp, #-16]!");
        } else {
            self.emit("\tstr\tw0, [sp, #-16]!");
        }
    }

    /// Load a 64-bit immediate into x0 (movz + movk).
    fn mov64_imm(&mut self, v: u64) {
        self.emit(&format!("\tmovz\tx0, #0x{:x}", v & 0xffff));
        if (v >> 16) & 0xffff != 0 {
            self.emit(&format!("\tmovk\tx0, #0x{:x}, lsl #16", (v >> 16) & 0xffff));
        }
        if (v >> 32) & 0xffff != 0 {
            self.emit(&format!("\tmovk\tx0, #0x{:x}, lsl #32", (v >> 32) & 0xffff));
        }
        if (v >> 48) & 0xffff != 0 {
            self.emit(&format!("\tmovk\tx0, #0x{:x}, lsl #48", (v >> 48) & 0xffff));
        }
    }

    /// `w0` (int/bool) → canonical `x0`.
    fn widen_ty(&mut self, t: u8) {
        if t == T_INT {
            self.emit("\tsxtw\tx0, w0");
        } else if t == T_BOOL {
            self.emit("\tmov\tw0, w0");
        }
    }

    /// Normalise `x0` to the width/sign of `t`.
    fn norm_ty(&mut self, t: u8) {
        match t {
            T_INT => self.emit("\tsxtw\tx0, w0"),
            T_UINT32 => self.emit("\tmov\tw0, w0"),
            T_UINT16 => self.emit("\tuxth\tw0, w0"),
            T_UINT8 => self.emit("\tuxtb\tw0, w0"),
            T_BYTE => self.emit("\tsxtb\tx0, w0"),
            T_SHORT => self.emit("\tsxth\tx0, w0"),
            T_BOOL => self.emit("\tand\tw0, w0, #1"),
            _ => {}
        }
    }

    /// Convert the canonical `x0` from `from` to `to`.
    fn conv_ty(&mut self, from: u8, to: u8) {
        if from == to {
            return;
        }
        if ty_is_float(to) {
            if ty_is_float(from) {
                if to == T_DOUBLE {
                    self.emit("\tfmov\ts0, w0");
                    self.emit("\tfcvt\td0, s0");
                    self.emit("\tfmov\tx0, d0");
                } else {
                    self.emit("\tfmov\td0, x0");
                    self.emit("\tfcvt\ts0, d0");
                    self.emit("\tfmov\tw0, s0");
                }
            } else {
                let uns = ty_is_uint(from);
                if to == T_DOUBLE {
                    self.emit(if uns {
                        "\tucvtf\td0, x0"
                    } else {
                        "\tscvtf\td0, x0"
                    });
                    self.emit("\tfmov\tx0, d0");
                } else {
                    self.emit(if uns {
                        "\tucvtf\ts0, x0"
                    } else {
                        "\tscvtf\ts0, x0"
                    });
                    self.emit("\tfmov\tw0, s0");
                }
            }
            return;
        }
        if ty_is_float(from) {
            let uns = ty_is_uint(to);
            if from == T_FLOAT {
                self.emit("\tfmov\ts0, w0");
            } else {
                self.emit("\tfmov\td0, x0");
            }
            let fl = if from == T_FLOAT { "s0" } else { "d0" };
            if ty_width(to) == 64 {
                if uns {
                    self.emit(&format!("\tfcvtzu\tx0, {}", fl));
                } else {
                    self.emit(&format!("\tfcvtzs\tx0, {}", fl));
                }
            } else if uns {
                self.emit(&format!("\tfcvtzu\tw0, {}", fl));
            } else {
                self.emit(&format!("\tfcvtzs\tw0, {}", fl));
            }
            self.norm_ty(to);
            return;
        }
        match to {
            T_INT => self.emit("\tsxtw\tx0, w0"),
            T_UINT32 => self.emit("\tmov\tw0, w0"),
            T_UINT16 => self.emit("\tuxth\tw0, w0"),
            T_UINT8 => self.emit("\tuxtb\tw0, w0"),
            T_SHORT => self.emit("\tsxth\tx0, w0"),
            T_BYTE => self.emit("\tsxtb\tx0, w0"),
            _ => {}
        }
    }

    /// Local slot address: x27 = x29 - off (for offsets past the ldr/str limit).
    fn loc_addr(&mut self, off: i64) {
        if off <= 4095 {
            self.emit(&format!("\tsub\tx27, x29, #{}", off));
        } else {
            self.emit(&format!("\tmov\tx27, #{}", off));
            if off > 65535 {
                self.emit(&format!(
                    "\tmovk\tx27, #{}, lsl #16",
                    (off >> 16) & 0xffff
                ));
            }
            self.emit("\tsub\tx27, x29, x27");
        }
    }

    fn slot_of(&self, off: i64) -> i32 {
        let sl = off / 8 - 1;
        if sl >= 0 && sl < i64::from(self.loc_nreg) && sl < 8 {
            sl as i32
        } else {
            -1
        }
    }

    fn loc_store(&mut self, off: i64, reg: &str) {
        let sl = self.slot_of(off);
        if sl >= 0 && self.loc_reg[sl as usize] >= 0 {
            let c = if reg.as_bytes()[0] == b'x' { 'x' } else { 'w' };
            self.emit(&format!(
                "\tmov\t{}{}, {}",
                c, self.loc_reg[sl as usize], reg
            ));
            return;
        }
        if off <= 255 {
            self.emit(&format!("\tstr\t{}, [x29, #-{}]", reg, off));
            return;
        }
        self.loc_addr(off);
        self.emit(&format!("\tstr\t{}, [x27]", reg));
    }

    fn loc_load(&mut self, off: i64, reg: &str) {
        let sl = self.slot_of(off);
        if sl >= 0 && self.loc_reg[sl as usize] >= 0 {
            let c = if reg.as_bytes()[0] == b'x' { 'x' } else { 'w' };
            self.emit(&format!(
                "\tmov\t{}, {}{}",
                reg, c, self.loc_reg[sl as usize]
            ));
            return;
        }
        if off <= 255 {
            self.emit(&format!("\tldr\t{}, [x29, #-{}]", reg, off));
            return;
        }
        self.loc_addr(off);
        self.emit(&format!("\tldr\t{}, [x27]", reg));
    }

    /// Load a 64-bit constant into `reg` (movz + movk).
    fn emit_imm64(&mut self, reg: &str, v: u64) {
        self.emit(&format!("\tmovz\t{}, #{}", reg, v & 0xffff));
        let mut sh = 16;
        while sh < 64 {
            let p = (v >> sh) & 0xffff;
            if p != 0 {
                self.emit(&format!("\tmovk\t{}, #{}, lsl #{}", reg, p, sh));
            }
            sh += 16;
        }
    }

    /// Long-range conditional-branch trampoline.
    fn emit_trap(&mut self, inv: &str, label: &str) {
        let n = self.trap_cnt;
        self.trap_cnt += 1;
        self.emit(&format!("\tb.{}\t.LTrap{}", inv, n));
        self.emit(&format!("\tb\t{}", label));
        self.emit(&format!(".LTrap{}:", n));
    }

    /// Thread-local arena state address into `reg`.
    fn tls_addr(&mut self, reg: &str) {
        self.emit(&format!("\tmrs\t{}, tpidr_el0", reg));
        self.emit(&format!("\tadd\t{}, {}, :tprel_hi12:kop_tls", reg, reg));
        self.emit(&format!(
            "\tadd\t{}, {}, :tprel_lo12_nc:kop_tls",
            reg, reg
        ));
    }

    /// Enter a `malloc` block: allocate `bytes`, keep the handle in the slot.
    fn emit_region_enter(&mut self, slot: i32, bytes: i64) {
        self.emit_imm64("x0", bytes as u64);
        self.emit("\tbl\tkop_arena_enter");
        self.loc_store((i64::from(slot) + 1) * 8, "x1");
    }

    /// Leave a `malloc` block: free the inner arena, restore the outer one.
    fn emit_region_leave(&mut self, slot: i32) {
        self.loc_load((i64::from(slot) + 1) * 8, "x1");
        self.emit("\tbl\tkop_arena_leave");
    }

    fn emit_loop_exit_resets(&mut self) {
        let base = if self.brk_sp > 0 {
            self.loop_rg[self.brk_sp as usize - 1]
        } else {
            0
        };
        let mut i = self.rg_sp - 1;
        while i >= base {
            let slot = self.rg_slot[i as usize];
            self.emit_region_leave(slot);
            i -= 1;
        }
    }

    /// Drop active handlers down to depth `base` (break/continue/return).
    fn emit_try_pop_to(&mut self, base: i32) {
        let mut i = self.try_sp - 1;
        while i >= base {
            self.tls_addr("x9");
            self.emit(&format!(
                "\tsub\tx10, x29, #{}",
                self.try_slot[i as usize]
            ));
            self.emit("\tldr\tx11, [x10, #0]");
            self.emit("\tstr\tx11, [x9, #56]");
            i -= 1;
        }
    }

    /// Pack a byte array (pointer in x10) into kop_iobuf + base; length in w11.
    fn pack_path_bytes(&mut self, ln: i32, tag: char, base: i64) {
        let l1 = format!(".LPK{}{}a", ln, tag);
        let l2 = format!(".LPK{}{}b", ln, tag);
        let l3 = format!(".LPK{}{}c", ln, tag);
        self.emit("\tadrp\tx17, kop_iobuf");
        self.emit("\tadd\tx17, x17, :lo12:kop_iobuf");
        if base != 0 {
            self.emit(&format!("\tadd\tx17, x17, #{}", base));
        }
        self.emit("\tldr\tw11, [x10]");
        self.emit(&format!("\tcmp\tw11, #{}", 4000 - base));
        self.emit(&format!("\tb.ls\t{}", l1));
        self.emit(&format!("\tmov\tw11, #{}", 4000 - base));
        self.emit(&format!("{}:", l1));
        self.emit("\tmov\tw13, #0");
        self.emit(&format!("{}:", l2));
        self.emit("\tcmp\tw13, w11");
        self.emit(&format!("\tb.hs\t{}", l3));
        self.emit("\tsxtw\tx15, w13");
        self.emit("\tlsl\tx15, x15, #3");
        self.emit("\tadd\tx15, x15, #8");
        self.emit("\tldr\tx16, [x10, x15]");
        self.emit("\tstrb\tw16, [x17, x13]");
        self.emit("\tadd\tw13, w13, #1");
        self.emit(&format!("\tb\t{}", l2));
        self.emit(&format!("{}:", l3));
        self.emit("\tstrb\twzr, [x17, x11]");
    }

    fn idx_in_bounds(&self, base: &Node, idx: &Node) -> bool {
        self.safe_idx_slot >= 0
            && idx.kind == ex::VAR
            && idx.ival == i64::from(self.safe_idx_slot)
            && base.kind == ex::VAR
            && base.ival == i64::from(self.safe_arr_slot)
    }

    fn stmt1_writes_slot(&self, s: Option<&Node>, slot: i32) -> bool {
        let Some(s) = s else { return false };
        match s.kind {
            st::VAR | st::ASSIGN => s.ival == i64::from(slot),
            st::IF => {
                self.stmt_writes_slot(s.b.as_deref(), slot)
                    || self.stmt_writes_slot(s.c.as_deref(), slot)
            }
            st::WHILE | st::DO => self.stmt_writes_slot(s.b.as_deref(), slot),
            st::FOR => {
                self.stmt1_writes_slot(s.a.as_deref(), slot)
                    || self.stmt1_writes_slot(s.c.as_deref(), slot)
                    || self.stmt_writes_slot(s.d.as_deref(), slot)
            }
            st::BLOCK | st::REGION => self.stmt_writes_slot(s.d.as_deref(), slot),
            _ => false,
        }
    }

    fn stmt_writes_slot(&self, s: Option<&Node>, slot: i32) -> bool {
        let mut cur = s;
        while let Some(n) = cur {
            if self.stmt1_writes_slot(Some(n), slot) {
                return true;
            }
            cur = n.next.as_deref();
        }
        false
    }

    /// `for (int i = 0; i < a.length; i++)` with a body that writes neither.
    fn for_canonical(&self, fs: &Node) -> Option<(i32, i32)> {
        let sa = fs.a.as_deref()?;
        if sa.kind != st::VAR {
            return None;
        }
        let sa_a = sa.a.as_deref()?;
        if sa_a.kind != ex::INT || sa_a.ival != 0 {
            return None;
        }
        let islot = sa.ival as i32;
        let c = fs.b.as_deref()?;
        if c.kind != ex::BIN || c.str_.is_none() || s(c) != "<" {
            return None;
        }
        let ca = c.a.as_deref()?;
        if ca.kind != ex::VAR || ca.ival != i64::from(islot) {
            return None;
        }
        let cb = c.b.as_deref()?;
        if cb.kind != ex::LEN {
            return None;
        }
        let cba = cb.a.as_deref()?;
        if cba.kind != ex::VAR {
            return None;
        }
        let aslot = cba.ival as i32;
        let step = fs.c.as_deref()?;
        if step.kind != st::ASSIGN || step.ival != i64::from(islot) {
            return None;
        }
        let r = step.a.as_deref()?;
        if r.kind != ex::BIN || r.str_.is_none() || s(r) != "+" {
            return None;
        }
        let ra = r.a.as_deref()?;
        if ra.kind != ex::VAR || ra.ival != i64::from(islot) {
            return None;
        }
        let rb = r.b.as_deref()?;
        if rb.kind != ex::INT || rb.ival != 1 {
            return None;
        }
        if self.stmt_writes_slot(fs.d.as_deref(), islot)
            || self.stmt_writes_slot(fs.d.as_deref(), aslot)
        {
            return None;
        }
        Some((islot, aslot))
    }

    // ── statements ──────────────────────────────────────────────────

    fn gen_stmts(&mut self, m: &Method, lst: Option<&Node>) {
        let mut cur = lst;
        while let Some(n) = cur {
            self.gen_stmt(m, n);
            cur = n.next.as_deref();
        }
    }

    fn gen_stmt(&mut self, m: &Method, stmt: &Node) {
        match stmt.kind {
            st::VAR | st::ASSIGN => {
                if self.try_simple_assign(stmt) {
                    return;
                }
                let a = nd(&stmt.a);
                self.gen_expr(m, a);
                self.widen_ty(a.dty);
                self.conv_ty(a.dty, stmt.dty);
                let r = if is64ty(stmt.dty) { "x0" } else { "w0" };
                self.loc_store((stmt.ival + 1) * 8, r);
            }
            st::IDXASG => {
                let a = nd(&stmt.a);
                let b = nd(&stmt.b);
                let c = nd(&stmt.c);
                let vt = c.dty;
                let et = ty_elem(a.dty);
                let stt = if ty_is_float(et) && !ty_is_arr(vt) {
                    et
                } else {
                    vt
                };
                let v64 = ty_width(stt) == 64
                    || stt == T_ARI
                    || stt == T_STR
                    || stt == T_FN
                    || stt == T_LNGARR
                    || stt == T_STRARR
                    || stt == T_FLTARR
                    || stt == T_DBLARR;
                self.gen_expr(m, c);
                if ty_is_float(et) && !ty_is_arr(vt) && vt != et {
                    self.widen_ty(vt);
                    self.conv_ty(vt, et);
                }
                self.push_val(i32::from(v64));
                self.gen_expr(m, a);
                self.push_val(1);
                self.gen_expr(m, b);
                self.emit("\tldr\tx1, [sp], #16");
                if v64 {
                    self.emit("\tldr\tx2, [sp], #16");
                } else {
                    self.emit("\tldr\tw2, [sp], #16");
                }
                if !self.idx_in_bounds(a, b) {
                    self.emit("\tldr\tw3, [x1]");
                    self.emit("\tcmp\tw0, w3");
                    self.emit_trap("lo", ".Karr");
                }
                self.emit("\tsxtw\tx9, w0");
                if !v64 {
                    self.emit("\tsxtw\tx2, w2");
                }
                self.emit("\tadd\tx1, x1, #8");
                if a.dty == T_BYTEARR || a.dty == T_U8ARR {
                    self.emit("\tstrb\tw2, [x1, x9]");
                } else {
                    self.emit("\tstr\tx2, [x1, x9, lsl #3]");
                }
            }
            st::IF => {
                let lelse = self.newlab();
                let lend = self.newlab();
                let cond = nd(&stmt.a);
                if !self.gen_cond_jump(m, cond, lelse, false) {
                    self.gen_expr(m, cond);
                    self.emit(&format!("\tcbz\tw0, .L{}", lelse));
                }
                self.gen_stmts(m, stmt.b.as_deref());
                self.emit(&format!("\tb\t.L{}", lend));
                self.emit(&format!(".L{}:", lelse));
                self.gen_stmts(m, stmt.c.as_deref());
                self.emit(&format!(".L{}:", lend));
            }
            st::WHILE => {
                let ltop = self.newlab();
                let lend = self.newlab();
                let pdb = self.brk_lab[self.brk_sp as usize];
                let pdc = self.cont_lab[self.brk_sp as usize];
                self.loop_rg[self.brk_sp as usize] = self.rg_sp;
                self.loop_try[self.brk_sp as usize] = self.try_sp;
                self.brk_lab[self.brk_sp as usize] = lend;
                self.cont_lab[self.brk_sp as usize] = ltop;
                self.brk_sp += 1;
                self.emit(&format!(".L{}:", ltop));
                let cond = nd(&stmt.a);
                if !self.gen_cond_jump(m, cond, lend, false) {
                    self.gen_expr(m, cond);
                    self.emit(&format!("\tcbz\tw0, .L{}", lend));
                }
                self.gen_stmts(m, stmt.b.as_deref());
                self.emit(&format!("\tb\t.L{}", ltop));
                self.emit(&format!(".L{}:", lend));
                self.brk_sp -= 1;
                self.brk_lab[self.brk_sp as usize] = pdb;
                self.cont_lab[self.brk_sp as usize] = pdc;
            }
            st::DO => {
                let ltop = self.newlab();
                let lcont = self.newlab();
                let lend = self.newlab();
                let pdb = self.brk_lab[self.brk_sp as usize];
                let pdc = self.cont_lab[self.brk_sp as usize];
                self.loop_rg[self.brk_sp as usize] = self.rg_sp;
                self.loop_try[self.brk_sp as usize] = self.try_sp;
                self.brk_lab[self.brk_sp as usize] = lend;
                self.cont_lab[self.brk_sp as usize] = lcont;
                self.brk_sp += 1;
                self.emit(&format!(".L{}:", ltop));
                self.gen_stmts(m, stmt.b.as_deref());
                self.emit(&format!(".L{}:", lcont));
                let cond = nd(&stmt.a);
                if !self.gen_cond_jump(m, cond, ltop, true) {
                    self.gen_expr(m, cond);
                    self.emit(&format!("\tcbnz\tw0, .L{}", ltop));
                }
                self.emit(&format!(".L{}:", lend));
                self.brk_sp -= 1;
                self.brk_lab[self.brk_sp as usize] = pdb;
                self.cont_lab[self.brk_sp as usize] = pdc;
            }
            st::FOR => {
                if let Some(a) = stmt.a.as_deref() {
                    self.gen_stmt(m, a);
                }
                let ltop = self.newlab();
                let lend = self.newlab();
                let lcont = self.newlab();
                let pdb = self.brk_lab[self.brk_sp as usize];
                let pdc = self.cont_lab[self.brk_sp as usize];
                self.loop_rg[self.brk_sp as usize] = self.rg_sp;
                self.loop_try[self.brk_sp as usize] = self.try_sp;
                self.brk_lab[self.brk_sp as usize] = lend;
                self.cont_lab[self.brk_sp as usize] = lcont;
                self.brk_sp += 1;
                let pis = self.safe_idx_slot;
                let pas = self.safe_arr_slot;
                if stmt.d.is_some()
                    && let Some((islot, aslot)) = self.for_canonical(stmt)
                {
                    self.safe_idx_slot = islot;
                    self.safe_arr_slot = aslot;
                }
                self.emit(&format!(".L{}:", ltop));
                if let Some(b) = stmt.b.as_deref()
                    && !self.gen_cond_jump(m, b, lend, false)
                {
                    self.gen_expr(m, b);
                    self.emit(&format!("\tcbz\tw0, .L{}", lend));
                }
                self.gen_stmts(m, stmt.d.as_deref());
                self.safe_idx_slot = pis;
                self.safe_arr_slot = pas;
                self.emit(&format!(".L{}:", lcont));
                if let Some(c) = stmt.c.as_deref() {
                    self.gen_stmt(m, c);
                }
                self.emit(&format!("\tb\t.L{}", ltop));
                self.emit(&format!(".L{}:", lend));
                self.brk_sp -= 1;
                self.brk_lab[self.brk_sp as usize] = pdb;
                self.cont_lab[self.brk_sp as usize] = pdc;
            }
            st::BRK => {
                self.emit_loop_exit_resets();
                let base = if self.brk_sp > 0 {
                    self.loop_try[self.brk_sp as usize - 1]
                } else {
                    0
                };
                self.emit_try_pop_to(base);
                let lab = self.brk_lab[self.brk_sp as usize - 1];
                self.emit(&format!("\tb\t.L{}", lab));
            }
            st::CONT => {
                self.emit_loop_exit_resets();
                let base = if self.brk_sp > 0 {
                    self.loop_try[self.brk_sp as usize - 1]
                } else {
                    0
                };
                self.emit_try_pop_to(base);
                let lab = self.cont_lab[self.brk_sp as usize - 1];
                self.emit(&format!("\tb\t.L{}", lab));
            }
            st::RETURN => {
                if let Some(a) = stmt.a.as_deref() {
                    self.gen_expr(m, a);
                    self.widen_ty(a.dty);
                    self.conv_ty(a.dty, m.ret);
                } else {
                    self.emit("\tmov\tw0, wzr");
                }
                let mut i = self.rg_sp - 1;
                while i >= 0 {
                    let slot = self.rg_slot[i as usize];
                    self.emit_region_leave(slot);
                    i -= 1;
                }
                self.emit_try_pop_to(0);
                self.emit(&format!("\tb\t.Lret{}", self.cur_ret_label));
            }
            st::PRINT => self.gen_print(m, stmt),
            st::PRINTTBL => {
                let a = stmt.a.as_deref().unwrap();
                self.gen_expr(m, a); // x0 = pointer ke objek array ([0]=panjang)
                self.emit("\tsub sp, sp, #32");
                self.emit("\tstr x0, [sp, #16]"); // simpan pointer array
                self.emit("\tldr x1, [x0]");      // panjang
                self.emit("\tstr x1, [sp, #24]"); // simpan panjang
                self.emit("\tmov w1, wzr");       // i = 0
                self.emit("\tstr w1, [sp, #0]");
                let ltop = self.newlab();
                let lend = self.newlab();
                self.emit(&format!(".L{}:", ltop));
                self.emit("\tldr w1, [sp, #0]");  // i
                self.emit("\tldr w2, [sp, #24]"); // panjang
                self.emit("\tcmp w1, w2");
                self.emit(&format!("\tb.hs .L{}", lend));
                // cetak i
                self.emit("\tldr w1, [sp, #0]");
                self.emit("\tadrp x0, :got:.Lfmt_i");
                self.emit("\tldr x0, [x0, :got_lo12:.Lfmt_i]");
                self.emit("\tbl\tprintf");
                // cetak ": "
                self.emit("\tadrp x0, :got:.Lfmt_c");
                self.emit("\tldr x0, [x0, :got_lo12:.Lfmt_c]");
                self.emit("\tbl\tprintf");
                // cetak elemen nilai
                self.emit("\tldr x0, [sp, #16]");   // pointer array
                self.emit("\tldr w1, [sp, #0]");    // i
                self.emit("\tlsl x1, x1, #3");      // i*8
                self.emit("\tadd x1, x1, #8");      // lewat header panjang
                self.emit("\tldr x1, [x0, x1]");    // elemen ke-i
                self.emit("\tadrp x0, :got:.Lfmt_in");
                self.emit("\tldr x0, [x0, :got_lo12:.Lfmt_in]");
                self.emit("\tbl\tprintf");
                // i++
                self.emit("\tldr w1, [sp, #0]");
                self.emit("\tadd w1, w1, #1");
                self.emit("\tstr w1, [sp, #0]");
                self.emit(&format!("\tb .L{}", ltop));
                self.emit(&format!(".L{}:", lend));
                self.emit("\tadd sp, sp, #32");
            }
            st::EXPR => {
                if let Some(a) = stmt.a.as_deref() {
                    self.gen_expr(m, a);
                }
            }
            st::BLOCK => self.gen_stmts(m, stmt.d.as_deref()),
            st::THROW => {
                self.gen_expr(m, nd(&stmt.a));
                self.widen_ty(stmt.dty);
                self.emit("\tbl\tkop_throw");
            }
            st::TRY => {
                let lcatch = self.newlab();
                let lend = self.newlab();
                let rec = (self.framew_cur - 128 * i64::from(self.try_sp)) as i32;
                self.try_slot[self.try_sp as usize] = rec;
                self.try_sp += 1;
                self.tls_addr("x9");
                self.emit("\tldr\tx11, [x9, #56]");
                self.emit(&format!("\tsub\tx10, x29, #{}", rec));
                self.emit("\tstr\tx11, [x10, #0]");
                self.emit("\tmov\tx11, sp");
                self.emit("\tstr\tx11, [x10, #8]");
                self.emit("\tstp\tx29, x30, [x10, #16]");
                self.emit(&format!("\tadr\tx11, .Lh{}", lcatch));
                self.emit("\tstr\tx11, [x10, #32]");
                self.emit("\tstp\tx19, x20, [x10, #48]");
                self.emit("\tstp\tx21, x22, [x10, #64]");
                self.emit("\tstp\tx23, x24, [x10, #80]");
                self.emit("\tstp\tx25, x26, [x10, #96]");
                self.emit("\tstp\tx27, x28, [x10, #112]");
                self.emit("\tstr\tx10, [x9, #56]");
                self.gen_stmts(m, stmt.b.as_deref());
                self.try_sp -= 1;
                self.tls_addr("x9");
                self.emit(&format!("\tsub\tx10, x29, #{}", rec));
                self.emit("\tldr\tx11, [x10, #0]");
                self.emit("\tstr\tx11, [x9, #56]");
                self.emit(&format!("\tb\t.L{}", lend));
                self.emit(&format!(".Lh{}:", lcatch));
                self.loc_store((stmt.ival + 1) * 8, "x0");
                self.gen_stmts(m, stmt.d.as_deref());
                self.emit(&format!(".L{}:", lend));
            }
            st::REGION => {
                self.emit_region_enter(stmt.ival as i32, stmt.cp);
                self.rg_slot[self.rg_sp as usize] = stmt.ival as i32;
                self.rg_sp += 1;
                self.gen_stmts(m, stmt.d.as_deref());
                self.rg_sp -= 1;
                self.emit_region_leave(stmt.ival as i32);
            }
            _ => die(format!("gen_a64: statement kind={}", stmt.kind)),
        }
    }

    fn gen_print(&mut self, m: &Method, stmt: &Node) {
        if stmt.str_.is_some() {
            let fmt = if stmt.ival != 0 { ".Lfmt_sn" } else { ".Lfmt_s" };
            self.emit(&format!("\tadrp\tx0, :got:{}", fmt));
            self.emit(&format!("\tldr\tx0, [x0, :got_lo12:{}]", fmt));
            self.emit(&format!("\tadrp\tx1, :got:cpool{}", stmt.cp));
            self.emit(&format!("\tldr\tx1, [x1, :got_lo12:cpool{}]", stmt.cp));
            self.emit("\tbl\tprintf");
            return;
        }
        let a = nd(&stmt.a);
        let dt = a.dty;
        if dt == T_ARI || dt == T_STR || dt == T_BYTEARR || dt == T_U8ARR {
            let lloop = self.newlab();
            let lend = self.newlab();
            self.gen_expr(m, a);
            self.emit("\tsub\tsp, sp, #32");
            self.emit("\tstr\tx0, [sp]");
            if dt == T_STR || dt == T_BYTEARR || dt == T_U8ARR {
                self.emit("\tstr\txzr, [sp, #8]");
                self.emit(&format!(".L{}:", lloop));
                self.emit("\tldr\tx14, [sp]");
                self.emit("\tldr\tx15, [x14]");
                self.emit("\tldr\tx16, [sp, #8]");
                self.emit("\tcmp\tx16, x15");
                self.emit(&format!("\tb.hs\t.L{}", lend));
                self.emit("\tadd\tx14, x14, #8");
                self.emit("\tldrb\tw0, [x14, x16]");
                self.emit("\tadrp\tx1, :got:stdout");
                self.emit("\tldr\tx1, [x1, :got_lo12:stdout]");
                self.emit("\tldr\tx1, [x1]");
                self.emit("\tbl\tfputc");
                self.emit("\tldr\tx16, [sp, #8]");
                self.emit("\tadd\tx16, x16, #1");
                self.emit("\tstr\tx16, [sp, #8]");
                self.emit(&format!("\tb\t.L{}", lloop));
            } else {
                self.emit("\tstr\twzr, [sp, #8]");
                self.emit(&format!(".L{}:", lloop));
                self.emit("\tldr\tx14, [sp]");
                self.emit("\tldr\tw16, [sp, #8]");
                self.emit("\tldr\tw15, [x14]");
                self.emit("\tcmp\tw16, w15");
                self.emit(&format!("\tb.hs\t.L{}", lend));
                self.emit("\tsxtw\tx9, w16");
                self.emit("\tlsl\tx9, x9, #3");
                self.emit("\tadd\tx9, x9, #8");
                self.emit("\tldr\tw0, [x14, x9]");
                self.emit("\tadrp\tx1, :got:stdout");
                self.emit("\tldr\tx1, [x1, :got_lo12:stdout]");
                self.emit("\tldr\tx1, [x1]");
                self.emit("\tbl\tfputc");
                self.emit("\tldr\tw16, [sp, #8]");
                self.emit("\tadd\tw16, w16, #1");
                self.emit("\tstr\tw16, [sp, #8]");
                self.emit(&format!("\tb\t.L{}", lloop));
            }
            self.emit(&format!(".L{}:", lend));
            if stmt.ival != 0 {
                self.emit("\tmov\tw0, #10");
                self.emit("\tadrp\tx1, :got:stdout");
                self.emit("\tldr\tx1, [x1, :got_lo12:stdout]");
                self.emit("\tldr\tx1, [x1]");
                self.emit("\tbl\tfputc");
            }
            self.emit("\tadd\tsp, sp, #32");
            self.emit("\tmov\tw0, wzr");
            return;
        }
        self.gen_expr(m, a);
        let pt = a.dty;
        let fmt;
        if pt == T_INT || pt == T_BOOL || pt == T_BYTE || pt == T_SHORT {
            fmt = if stmt.ival != 0 { ".Lfmt_in" } else { ".Lfmt_i" };
            self.emit("\tsxtw\tx1, w0");
        } else if pt == T_LONG {
            fmt = if stmt.ival != 0 { ".Lfmt_ldn" } else { ".Lfmt_ld" };
            self.emit("\tmov\tx1, x0");
        } else if pt == T_UINT64 {
            fmt = if stmt.ival != 0 { ".Lfmt_lun" } else { ".Lfmt_lu" };
            self.emit("\tmov\tx1, x0");
        } else if pt == T_UINT8 || pt == T_UINT16 || pt == T_UINT32 {
            fmt = if stmt.ival != 0 { ".Lfmt_un" } else { ".Lfmt_u" };
            self.emit("\tmov\tw1, w0");
        } else if pt == T_FLOAT {
            fmt = if stmt.ival != 0 { ".Lfmt_gfn" } else { ".Lfmt_gf" };
            self.emit("\tfmov\ts0, w0");
            self.emit("\tfcvt\td0, s0");
        } else {
            fmt = if stmt.ival != 0 { ".Lfmt_gn" } else { ".Lfmt_g" };
            self.emit("\tfmov\td0, x0");
        }
        self.emit(&format!("\tadrp\tx0, :got:{}", fmt));
        self.emit(&format!("\tldr\tx0, [x0, :got_lo12:{}]", fmt));
        self.emit("\tbl\tprintf");
    }
}

impl<'a> GenA64<'a> {
    fn gen_imm_to(&mut self, reg: &str, v: u64) {
        if reg.as_bytes()[0] == b'w' {
            let u = v as u32;
            if u <= 65535 {
                self.emit(&format!("\tmov\t{}, #{}", reg, u));
                return;
            }
            self.emit(&format!("\tmovz\t{}, #0x{:x}", reg, u & 0xffff));
            if u >> 16 != 0 {
                self.emit(&format!(
                    "\tmovk\t{}, #0x{:x}, lsl #16",
                    reg,
                    (u >> 16) & 0xffff
                ));
            }
        } else {
            self.emit_imm64(reg, v);
        }
    }

    fn gen_simple_to(&mut self, e: &Node, reg: &str) {
        if e.kind == ex::VAR {
            self.loc_load((e.ival + 1) * 8, reg);
            return;
        }
        if e.kind == ex::LEN {
            let base = nd(&e.a);
            let bm = base.ival >= 0
                && base.ival < i64::from(self.loc_nreg)
                && self.loc_reg[base.ival as usize] >= 0;
            let breg;
            if bm {
                breg = format!("x{}", self.loc_reg[base.ival as usize]);
            } else {
                self.loc_load((base.ival + 1) * 8, "x28");
                breg = "x28".to_string();
            }
            if reg.as_bytes()[0] == b'w' {
                self.emit(&format!("\tldr\t{}, [{}]", reg, breg));
            } else {
                self.emit(&format!("\tldr\tw0, [{}]", breg));
                self.emit(&format!("\tsxtw\t{}, w0", reg));
            }
            return;
        }
        if e.kind == ex::IDX {
            let base = nd(&e.a);
            let idx = nd(&e.b);
            let et = e.dty;
            let bt = base.dty;
            let safe = self.idx_in_bounds(base, idx);
            let bm = base.ival >= 0
                && base.ival < i64::from(self.loc_nreg)
                && self.loc_reg[base.ival as usize] >= 0;
            let breg;
            if bm {
                breg = format!("x{}", self.loc_reg[base.ival as usize]);
            } else {
                self.loc_load((base.ival + 1) * 8, "x28");
                breg = "x28".to_string();
            }
            let im = idx.kind == ex::VAR
                && idx.ival >= 0
                && idx.ival < i64::from(self.loc_nreg)
                && self.loc_reg[idx.ival as usize] >= 0;
            let ireg;
            if im {
                ireg = format!("w{}", self.loc_reg[idx.ival as usize]);
            } else if idx.kind == ex::VAR {
                self.loc_load((idx.ival + 1) * 8, "w10");
                ireg = "w10".to_string();
            } else {
                self.gen_imm_to("w10", idx.ival as u64);
                ireg = "w10".to_string();
            }
            if !safe {
                self.emit(&format!("\tldr\tw11, [{}]", breg));
                self.emit(&format!("\tcmp\t{}, w11", ireg));
                self.emit_trap("lo", ".Karr");
            }
            if bt == T_STR || bt == T_BYTEARR || bt == T_U8ARR {
                self.emit(&format!("\tadd\tx28, {}, {}, sxtw", breg, ireg));
                if bt == T_BYTEARR && reg.as_bytes()[0] == b'x' {
                    self.emit(&format!("\tldrsb\t{}, [x28, #8]", reg));
                    return;
                }
                if bt != T_BYTEARR && reg.as_bytes()[0] == b'x' {
                    self.emit(&format!("\tldrb\t{}, [x28, #8]", reg));
                    return;
                }
                if bt == T_BYTEARR {
                    self.emit("\tldrsb\tw0, [x28, #8]");
                } else {
                    self.emit("\tldrb\tw0, [x28, #8]");
                }
                if reg.as_bytes()[0] == b'w' {
                    if reg != "w0" {
                        self.emit(&format!("\tmov\t{}, w0", reg));
                    }
                } else if bt == T_BYTEARR {
                    self.emit(&format!("\tsxtw\t{}, w0", reg));
                } else {
                    self.emit(&format!("\tmov\t{}, x0", reg));
                }
                return;
            }
            self.emit(&format!("\tadd\tx28, {}, {}, sxtw #3", breg, ireg));
            if et == T_LONG || et == T_DOUBLE {
                self.emit(&format!("\tldr\t{}, [x28, #8]", reg));
            } else if reg.as_bytes()[0] == b'x' && !ty_is_uint(et) && !ty_is_float(et) {
                self.emit(&format!("\tldrsw\t{}, [x28, #8]", reg));
            } else {
                self.emit("\tldr\tw0, [x28, #8]");
                if reg.as_bytes()[0] == b'w' {
                    if reg != "w0" {
                        self.emit(&format!("\tmov\t{}, w0", reg));
                    }
                } else {
                    self.emit(&format!("\tsxtw\t{}, w0", reg));
                }
            }
            return;
        }
        let t = e.dty;
        if t == T_FLOAT {
            self.gen_imm_to(reg, u64::from((e.fval as f32).to_bits()));
            return;
        }
        if t == T_DOUBLE {
            self.gen_imm_to(reg, e.fval.to_bits());
            return;
        }
        self.gen_imm_to(reg, e.ival as u64);
    }

    fn gen_simple_conv(&mut self, e: &Node, want: u8) {
        let t = e.dty;
        if t == want {
            self.gen_simple_to(e, if is64ty(want) { "x0" } else { "w0" });
            return;
        }
        if is64ty(want)
            && e.kind == ex::IDX
            && ty_width(t) == 32
            && !ty_is_uint(t)
            && !ty_is_float(t)
        {
            self.gen_simple_to(e, "x0");
            return;
        }
        self.gen_simple_to(e, "w0");
        self.widen_ty(t);
        self.conv_ty(t, want);
    }

    /// `x = x + e` / `x = x - e` on the local register.
    fn try_simple_assign(&mut self, stmt: &Node) -> bool {
        let Some(rhs) = stmt.a.as_deref() else {
            return false;
        };
        if rhs.kind != ex::BIN {
            return false;
        }
        let Some(text) = rhs.str_.as_deref() else {
            return false;
        };
        if text.len() != 1 {
            return false;
        }
        let op = text.as_bytes()[0];
        if op != b'+' && op != b'-' {
            return false;
        }
        let Some(ra) = rhs.a.as_deref() else {
            return false;
        };
        if ra.kind != ex::VAR || ra.ival != stmt.ival {
            return false;
        }
        let t = stmt.dty;
        if rhs.dty != t {
            return false;
        }
        if t != T_INT && t != T_LONG && t != T_UINT32 && t != T_UINT64 {
            return false;
        }
        let Some(rb) = rhs.b.as_deref() else {
            return false;
        };
        if !simple_expr(rb) {
            return false;
        }

        let off = (stmt.ival + 1) * 8;
        let isx = t == T_LONG || t == T_UINT64;
        let slot = stmt.ival as i32;
        let mapped = slot >= 0 && slot < self.loc_nreg && self.loc_reg[slot as usize] >= 0;
        let acc = if mapped {
            format!(
                "{}{}",
                if isx { 'x' } else { 'w' },
                self.loc_reg[slot as usize]
            )
        } else if isx {
            "x9".to_string()
        } else {
            "w9".to_string()
        };

        if !mapped {
            self.loc_load(off, &acc);
        }

        if rb.kind == ex::INT {
            let v = rb.ival;
            if (0..=4095).contains(&v) {
                if v != 0 {
                    self.emit(&format!(
                        "\t{}\t{}, {}, #{}",
                        if op == b'+' { "add" } else { "sub" },
                        acc,
                        acc,
                        v
                    ));
                }
            } else {
                let d = if op == b'+' { v } else { -v };
                self.gen_imm_to(if isx { "x0" } else { "w0" }, d as u64);
                self.emit(&format!(
                    "\tadd\t{}, {}, {}",
                    acc,
                    acc,
                    if isx { "x0" } else { "w0" }
                ));
            }
        } else {
            self.gen_simple_conv(rb, t);
            self.emit(&format!(
                "\t{}\t{}, {}, {}",
                if op == b'+' { "add" } else { "sub" },
                acc,
                acc,
                if isx { "x0" } else { "w0" }
            ));
        }
        if !mapped {
            self.loc_store(off, &acc);
        }
        true
    }

    fn gen_cond_jump(&mut self, m: &Method, e: &Node, label: i32, on_true: bool) -> bool {
        if e.kind != ex::BIN || e.str_.is_none() {
            return false;
        }
        let a = nd(&e.a);
        let b = nd(&e.b);
        let bl = a.dty;
        let br = b.dty;
        if !((bl == T_INT || bl == T_BOOL) && (br == T_INT || br == T_BOOL)) {
            return false;
        }
        let text = s(e);
        let cc = if text == "==" {
            if on_true { "eq" } else { "ne" }
        } else if text == "!=" {
            if on_true { "ne" } else { "eq" }
        } else if text == "<" {
            if on_true { "lt" } else { "ge" }
        } else if text == ">" {
            if on_true { "gt" } else { "le" }
        } else if text == "<=" {
            if on_true { "le" } else { "gt" }
        } else if text == ">=" {
            if on_true { "ge" } else { "lt" }
        } else {
            return false;
        };

        if simple_expr(a) && simple_expr(b) {
            let mut lr = -1;
            if a.kind == ex::VAR
                && a.ival >= 0
                && a.ival < i64::from(self.loc_nreg)
                && self.loc_reg[a.ival as usize] >= 0
                && ty_width(a.dty) <= 32
            {
                lr = self.loc_reg[a.ival as usize];
            }
            if lr >= 0 {
                self.gen_simple_to(b, "w0");
                self.emit(&format!("\tcmp\tw{}, w0", lr));
            } else {
                self.gen_simple_to(a, "w9");
                self.gen_simple_to(b, "w0");
                self.emit("\tcmp\tw9, w0");
            }
        } else {
            self.gen_expr(m, a);
            self.push_w0();
            self.gen_expr(m, b);
            self.pop_w("w9");
            self.emit("\tcmp\tw9, w0");
        }
        self.emit(&format!("\tb.{}\t.L{}", cc, label));
        true
    }

    fn gen_bin_typed(&mut self, m: &Method, e: &Node) -> i32 {
        let a = nd(&e.a);
        let b = nd(&e.b);
        let lt = a.dty;
        let rt = b.dty;
        let text = s(e);
        let op = text.as_bytes().first().copied().unwrap_or(0);
        let two = text.len() > 1;
        let is_shift = text == "<<" || text == ">>" || text == ">>>";
        let mut is_cmp = (op == b'=' || op == b'!') && two;
        if !is_cmp {
            is_cmp = op == b'<' || op == b'>' || text == "<=" || text == ">=";
        }
        let p = if is_shift { lt } else { ty_promote(lt, rt) };

        if ty_is_arr(lt) && lt == rt && is_cmp {
            self.gen_expr(m, a);
            self.push_x();
            self.gen_expr(m, b);
            self.pop_x("x9");
            self.emit("\tcmp\tx9, x0");
            self.emit(if op == b'=' {
                "\tcset\tw0, eq"
            } else {
                "\tcset\tw0, ne"
            });
            return 0;
        }

        if !is_shift && simple_expr(a) && simple_expr(b) {
            if lt == p {
                self.gen_simple_to(a, if is64ty(p) { "x9" } else { "w9" });
            } else {
                self.gen_simple_to(a, "w0");
                self.widen_ty(lt);
                self.conv_ty(lt, p);
                self.emit("\tmov\tx9, x0");
            }
            self.gen_simple_conv(b, p);
        } else {
            self.gen_expr(m, a);
            self.widen_ty(lt);
            self.conv_ty(lt, p);
            self.push_x();
            self.gen_expr(m, b);
            self.widen_ty(rt);
            if !is_shift {
                self.conv_ty(rt, p);
            }
            self.pop_x("x9");
        }

        if ty_is_float(p) {
            let pre = if p == T_FLOAT { "s" } else { "d" };
            if p == T_FLOAT {
                self.emit("\tfmov\ts0, w9");
                self.emit("\tfmov\ts1, w0");
            } else {
                self.emit("\tfmov\td0, x9");
                self.emit("\tfmov\td1, x0");
            }
            if is_cmp {
                self.emit(&format!("\tfcmp\t{}0, {}1", pre, pre));
                if op == b'=' {
                    self.emit("\tcset\tw0, eq");
                } else if op == b'!' {
                    self.emit("\tcset\tw0, ne");
                } else if text == "<=" {
                    self.emit("\tcset\tw0, le");
                } else if text == ">=" {
                    self.emit("\tcset\tw0, ge");
                } else if op == b'<' {
                    self.emit("\tcset\tw0, lt");
                } else {
                    self.emit("\tcset\tw0, gt");
                }
                return 0;
            }
            if op == b'+' {
                self.emit(&format!("\tfadd\t{}0, {}0, {}1", pre, pre, pre));
            } else if op == b'-' {
                self.emit(&format!("\tfsub\t{}0, {}0, {}1", pre, pre, pre));
            } else if op == b'*' {
                self.emit(&format!("\tfmul\t{}0, {}0, {}1", pre, pre, pre));
            } else if op == b'/' {
                self.emit(&format!("\tfdiv\t{}0, {}0, {}1", pre, pre, pre));
            } else if op == b'%' {
                self.emit(&format!("\tfdiv\t{}2, {}0, {}1", pre, pre, pre));
                self.emit(&format!("\tfrintz\t{}2, {}2", pre, pre));
                self.emit(&format!("\tfmul\t{}2, {}2, {}1", pre, pre, pre));
                self.emit(&format!("\tfsub\t{}0, {}0, {}2", pre, pre, pre));
            } else {
                die(format!("gen_a64: operator float '{}'", text));
            }
            if p == T_FLOAT {
                self.emit("\tfmov\tw0, s0");
            } else {
                self.emit("\tfmov\tx0, d0");
            }
            return i32::from(is64ty(p));
        }

        if is_shift {
            let mut mask = ty_width(p) - 1;
            if mask <= 0 {
                mask = 31;
            }
            self.emit(&format!("\tmov\tw10, #{}", mask));
            self.emit("\tand\tw10, w0, w10");
            if text == "<<" {
                self.emit("\tlslv\tx0, x9, x10");
            } else if text == ">>" {
                self.emit("\tasrv\tx0, x9, x10");
            } else {
                self.emit("\tlsrv\tx0, x9, x10");
            }
            self.norm_ty(p);
            return i32::from(is64ty(p));
        }
        if is_cmp {
            let uns = ty_is_uint(p);
            self.emit("\tcmp\tx9, x0");
            if op == b'=' {
                self.emit("\tcset\tw0, eq");
            } else if op == b'!' {
                self.emit("\tcset\tw0, ne");
            } else if text == "<=" {
                self.emit(if uns { "\tcset\tw0, ls" } else { "\tcset\tw0, le" });
            } else if text == ">=" {
                self.emit(if uns { "\tcset\tw0, hs" } else { "\tcset\tw0, ge" });
            } else if op == b'<' {
                self.emit(if uns { "\tcset\tw0, lo" } else { "\tcset\tw0, lt" });
            } else {
                self.emit(if uns { "\tcset\tw0, hi" } else { "\tcset\tw0, gt" });
            }
            return 0;
        }
        let uns = ty_is_uint(p);
        match op {
            b'+' => self.emit("\tadd\tx0, x9, x0"),
            b'-' => self.emit("\tsub\tx0, x9, x0"),
            b'*' => self.emit("\tmul\tx0, x9, x0"),
            b'/' => self.emit(if uns {
                "\tudiv\tx0, x9, x0"
            } else {
                "\tsdiv\tx0, x9, x0"
            }),
            b'%' => {
                self.emit(if uns {
                    "\tudiv\tx10, x9, x0"
                } else {
                    "\tsdiv\tx10, x9, x0"
                });
                self.emit("\tmsub\tx0, x10, x0, x9");
            }
            b'&' => self.emit("\tand\tx0, x9, x0"),
            b'|' => self.emit("\torr\tx0, x9, x0"),
            b'^' => self.emit("\teor\tx0, x9, x0"),
            _ => die(format!("gen_a64: operator '{}'", text)),
        }
        self.norm_ty(p);
        i32::from(is64ty(p))
    }
}

impl<'a> GenA64<'a> {
    /// Result: 0 = int/bool in w0 (32-bit); 1 = closure pointer in x0.
    fn gen_expr(&mut self, m: &Method, e: &Node) -> i32 {
        match e.kind {
            ex::INT => {
                let t = e.dty;
                if t == T_INT {
                    let v = e.ival;
                    if (0..=65535).contains(&v) {
                        self.emit(&format!("\tmov\tw0, #{}", v));
                    } else {
                        let u = v as u32;
                        self.emit(&format!("\tmovz\tw0, #0x{:x}", u & 0xffff));
                        if (u >> 16) & 0xffff != 0 {
                            self.emit(&format!(
                                "\tmovk\tw0, #0x{:x}, lsl #16",
                                (u >> 16) & 0xffff
                            ));
                        }
                    }
                    return 0;
                }
                if t == T_FLOAT {
                    let u = (e.fval as f32).to_bits();
                    self.emit(&format!("\tmovz\tw0, #0x{:x}", u & 0xffff));
                    if u >> 16 != 0 {
                        self.emit(&format!("\tmovk\tw0, #0x{:x}, lsl #16", u >> 16));
                    }
                    return 1;
                }
                if t == T_DOUBLE {
                    self.mov64_imm(e.fval.to_bits());
                    return 1;
                }
                if t == T_UINT32 || t == T_UINT8 || t == T_UINT16 || t == T_BYTE || t == T_SHORT {
                    let u = e.ival as u32;
                    self.emit(&format!("\tmovz\tw0, #0x{:x}", u & 0xffff));
                    if u >> 16 != 0 {
                        self.emit(&format!("\tmovk\tw0, #0x{:x}, lsl #16", u >> 16));
                    }
                    return 1;
                }
                self.mov64_imm(e.ival as u64);
                1
            }
            ex::BOOL => {
                if e.ival != 0 {
                    self.emit("\tmov\tw0, #1");
                } else {
                    self.emit("\tmov\tw0, wzr");
                }
                0
            }
            ex::STRLIT => {
                let mut f = Node::new(ex::NET, 0);
                f.ival = 5;
                f.cp = e.cp;
                f.dty = T_ARI;
                self.gen_expr(m, &f)
            }
            ex::VAR => {
                if is64ty(e.dty) {
                    self.loc_load((e.ival + 1) * 8, "x0");
                    return 1;
                }
                self.loc_load((e.ival + 1) * 8, "w0");
                0
            }
            ex::UN => {
                let t = e.dty;
                let wide = is64ty(t);
                let a = nd(&e.a);
                self.gen_expr(m, a);
                let text = s(e);
                let op = text.as_bytes().first().copied().unwrap_or(0);
                if op == b'!' {
                    self.emit("\teor\tw0, w0, #1");
                    return 0;
                }
                if ty_is_float(t) {
                    if t == T_FLOAT {
                        self.emit("\tfmov\ts0, w0");
                        self.emit("\tfneg\ts0, s0");
                        self.emit("\tfmov\tw0, s0");
                    } else {
                        self.emit("\tfmov\td0, x0");
                        self.emit("\tfneg\td0, d0");
                        self.emit("\tfmov\tx0, d0");
                    }
                    return 1;
                }
                if !wide {
                    if op == b'-' {
                        self.emit("\tneg\tw0, w0");
                    } else {
                        self.emit("\tmvn\tw0, w0");
                    }
                    return 0;
                }
                self.widen_ty(t);
                if op == b'-' {
                    self.emit("\tneg\tx0, x0");
                } else {
                    self.emit("\tmvn\tx0, x0");
                }
                self.norm_ty(t);
                1
            }
            ex::CALL => self.gen_call(m, e),
            ex::ARROW => {
                let Some(hm) = e.lam.clone() else {
                    die("gen_a64: lambda tanpa metode");
                };
                let b = hm.borrow();
                let ncap = b.ncapt as i64;
                self.emit(&format!("\tmov\tx0, #{}", 8 * (3 + ncap)));
                self.emit("\tbl\tkopalloc");
                self.emit(&format!("\tadrp\tx1, {}__{}", b.cls, b.name));
                self.emit(&format!("\tadd\tx1, x1, :lo12:{}__{}", b.cls, b.name));
                self.emit("\tstr\tx1, [x0]");
                self.emit(&format!("\tmov\tw2, #{}", ncap));
                self.emit("\tstr\tw2, [x0, #8]");
                self.emit(&format!("\tmov\tw2, #{}", b.nparams() - 1));
                self.emit("\tstr\tw2, [x0, #16]");
                for j in 0..ncap as usize {
                    self.loc_load(
                        (b.captslot[j] + 1) * 8,
                        if is64ty(b.captty[j]) { "x2" } else { "w2" },
                    );
                    self.emit(&format!("\tstr\tx2, [x0, #{}]", 24 + 8 * j as i64));
                }
                1
            }
            ex::FCALL => {
                let mut n = 0;
                let mut a = e.a.as_deref();
                while let Some(arg) = a {
                    if n >= 6 {
                        die(format!(
                            "baris {}: maksimal 5 argumen pemanggilan lambda",
                            e.line
                        ));
                    }
                    self.gen_expr(m, arg);
                    self.push_val(0);
                    n += 1;
                    a = arg.next.as_deref();
                }
                self.gen_expr(m, nd(&e.b));
                self.emit("\tmov\tx9, x0");
                for k in 0..n {
                    self.emit(&format!(
                        "\tldr\tw{}, [sp, #{}]",
                        k + 1,
                        (n - 1 - k) * 16
                    ));
                }
                if n > 0 {
                    self.emit(&format!("\tadd\tsp, sp, #{}", n * 16));
                }
                self.emit("\tldr\tw10, [x9, #16]");
                self.emit(&format!("\tcmp\tw10, #{}", n));
                self.emit_trap("eq", ".Klam");
                self.emit("\tmov\tx0, x9");
                self.emit("\tldr\tx10, [x9]");
                self.emit("\tblr\tx10");
                0
            }
            ex::NEWARR => {
                let a = nd(&e.a);
                self.gen_expr(m, a);
                self.emit("\tcmp\tw0, #0");
                self.emit_trap("hs", ".Karr");
                self.emit("\tsxtw\tx9, w0");
                if e.dty == T_BYTEARR || e.dty == T_U8ARR {
                    self.emit("\tadd\tx0, x9, #7");
                    self.emit("\tlsr\tx0, x0, #3");
                    self.emit("\tlsl\tx0, x0, #3");
                    self.emit("\tadd\tx0, x0, #8");
                    self.emit("\tbl\tkopalloc");
                    self.emit("\tstr\tx9, [x0]");
                    let l = self.arrlbl;
                    self.arrlbl += 1;
                    self.emit("\tadd\tx10, x0, #8");
                    self.emit("\tmov\tx11, #0");
                    self.emit(&format!(".LNZB{}:", l));
                    self.emit("\tcmp\tx11, x9");
                    self.emit(&format!("\tb.hs\t.LNZB{}e", l));
                    self.emit("\tstrb\twzr, [x10, x11]");
                    self.emit("\tadd\tx11, x11, #1");
                    self.emit(&format!("\tb\t.LNZB{}", l));
                    self.emit(&format!(".LNZB{}e:", l));
                    return 1;
                }
                self.emit("\tlsl\tx0, x9, #3");
                self.emit("\tadd\tx0, x0, #8");
                self.emit("\tbl\tkopalloc");
                self.emit("\tstr\tx9, [x0]");
                let l = self.arrlbl;
                self.arrlbl += 1;
                self.emit("\tmov\tx10, #0");
                self.emit(&format!(".LNZ{}:", l));
                self.emit("\tcmp\tx10, x9");
                self.emit(&format!("\tb.hs\t.LNZ{}e", l));
                self.emit("\tadd\tx11, x0, #8");
                self.emit("\tstr\txzr, [x11, x10, lsl #3]");
                self.emit("\tadd\tx10, x10, #1");
                self.emit(&format!("\tb\t.LNZ{}", l));
                self.emit(&format!(".LNZ{}e:", l));
                1
            }
            ex::IDX => {
                let a = nd(&e.a);
                let b = nd(&e.b);
                self.gen_expr(m, a);
                self.push_val(1);
                self.gen_expr(m, b);
                self.emit("\tldr\tx1, [sp], #16");
                self.emit("\tldr\tw2, [x1]");
                self.emit("\tcmp\tw0, w2");
                self.emit_trap("lo", ".Karr");
                self.emit("\tsxtw\tx9, w0");
                self.emit("\tadd\tx1, x1, #8");
                if a.dty == T_BYTEARR {
                    self.emit("\tldrsb\tw0, [x1, x9]");
                    return 0;
                }
                if a.dty == T_U8ARR {
                    self.emit("\tldrb\tw0, [x1, x9]");
                    return 0;
                }
                if a.dty == T_STR {
                    self.emit("\tldrb\tw0, [x1, x9]");
                    return 0;
                }
                self.emit("\tldr\tx0, [x1, x9, lsl #3]");
                let et = e.dty;
                if ty_width(et) != 64
                    && et != T_ARI
                    && et != T_STR
                    && et != T_FN
                    && et != T_LNGARR
                    && et != T_STRARR
                    && et != T_FLTARR
                    && et != T_DBLARR
                {
                    self.emit("\tmov\tw0, w0");
                }
                0
            }
            ex::LEN => {
                self.gen_expr(m, nd(&e.a));
                self.emit("\tldr\tw0, [x0]");
                0
            }
            ex::NET => self.gen_net(m, e),
            ex::ENVLOAD => {
                self.loc_load(8, "x0");
                if is64ty(e.dty) {
                    self.emit(&format!("\tldr\tx0, [x0, #{}]", 24 + 8 * e.ival));
                    return 1;
                }
                self.emit(&format!("\tldr\tw0, [x0, #{}]", 24 + 8 * e.ival));
                0
            }
            ex::CAST => {
                let a = nd(&e.a);
                let from = a.dty;
                let to = e.dty;
                self.gen_expr(m, a);
                self.widen_ty(from);
                self.conv_ty(from, to);
                i32::from(is64ty(to))
            }
            ex::TERN => {
                let lelse = self.newlab();
                let lend = self.newlab();
                let a = nd(&e.a);
                if !self.gen_cond_jump(m, a, lelse, false) {
                    self.gen_expr(m, a);
                    self.emit(&format!("\tcbz\tw0, .L{}", lelse));
                }
                let w1 = self.gen_expr(m, nd(&e.b));
                self.emit(&format!("\tb\t.L{}", lend));
                self.emit(&format!(".L{}:", lelse));
                let w2 = self.gen_expr(m, nd(&e.c));
                self.emit(&format!(".L{}:", lend));
                if w1 != 0 && w2 != 0 {
                    1
                } else {
                    i32::from(is64ty(e.dty))
                }
            }
            ex::BIN => self.gen_bin(m, e),
            _ => die(format!("gen_a64: ekspresi kind={}", e.kind)),
        }
    }

    fn gen_call(&mut self, m: &Method, e: &Node) -> i32 {
        let params: Vec<u8> = match &e.meth {
            Some(mm) => mm.borrow().params.iter().map(|p| p.ty).collect(),
            None => Vec::new(),
        };
        let mut n = 0usize;
        let mut w64 = [0i32; 64];
        let mut ai = 0usize;
        let mut a = e.a.as_deref();
        while let Some(arg) = a {
            if n >= 8 {
                die(format!(
                    "baris {}: maksimal 8 argumen untuk target native",
                    e.line
                ));
            }
            let at = arg.dty;
            let pt = params.get(ai).copied().unwrap_or(T_INT);
            self.gen_expr(m, arg);
            if pt == T_FN {
                w64[n] = 1;
            } else {
                self.widen_ty(at);
                self.conv_ty(at, pt);
                w64[n] = i32::from(is64ty(pt));
            }
            self.push_val(w64[n]);
            n += 1;
            ai += 1;
            a = arg.next.as_deref();
        }
        for k in 0..n {
            let off = (n - 1 - k) * 16;
            if w64[k] != 0 {
                self.emit(&format!("\tldr\tx{}, [sp, #{}]", k, off));
            } else {
                self.emit(&format!("\tldr\tw{}, [sp, #{}]", k, off));
            }
        }
        if n > 0 {
            self.emit(&format!("\tadd\tsp, sp, #{}", n * 16));
        }
        let text = s(e);
        let (cls, name) = match text.split_once('.') {
            Some((c, nm)) => (c, nm),
            None => (text, text),
        };
        self.emit(&format!("\tbl\t{}__{}", cls, name));
        i32::from(is64ty(e.dty))
    }

    fn gen_bin(&mut self, m: &Method, e: &Node) -> i32 {
        let a = nd(&e.a);
        let b = nd(&e.b);
        let bl = a.dty;
        let br = b.dty;
        let bres = e.dty;
        if !((bl == T_INT || bl == T_BOOL)
            && (br == T_INT || br == T_BOOL)
            && (bres == T_INT || bres == T_BOOL))
        {
            return self.gen_bin_typed(m, e);
        }
        let text = s(e);
        let op = text.as_bytes().first().copied().unwrap_or(0);
        if (op == b'&' || op == b'|') && text.len() > 1 {
            let lelse = self.newlab();
            let lend = self.newlab();
            self.gen_expr(m, a);
            if op == b'&' {
                self.emit(&format!("\tcbz\tw0, .L{}", lelse));
                self.gen_expr(m, b);
                self.emit(&format!("\tcbz\tw0, .L{}", lelse));
                self.emit("\tmov\tw0, #1");
                self.emit(&format!("\tb\t.L{}", lend));
            } else {
                self.emit(&format!("\tcbnz\tw0, .L{}", lelse));
                self.gen_expr(m, b);
                self.emit(&format!("\tcbnz\tw0, .L{}", lelse));
                self.emit("\tmov\tw0, wzr");
                self.emit(&format!("\tb\t.L{}", lend));
            }
            self.emit(&format!(".L{}:", lelse));
            if op == b'&' {
                self.emit("\tmov\tw0, wzr");
            } else {
                self.emit("\tmov\tw0, #1");
            }
            self.emit(&format!(".L{}:", lend));
            return 0;
        }
        if simple_expr(a) && simple_expr(b) {
            self.gen_simple_to(a, "w9");
            self.gen_simple_to(b, "w0");
        } else {
            self.gen_expr(m, a);
            self.push_w0();
            self.gen_expr(m, b);
            self.pop_w("w9");
        }
        if text == "<=" {
            self.emit("\tcmp\tw9, w0");
            self.emit("\tcset\tw0, le");
            return 0;
        }
        if text == ">=" {
            self.emit("\tcmp\tw9, w0");
            self.emit("\tcset\tw0, ge");
            return 0;
        }
        if text == "<<" {
            self.emit("\tlslv\tw0, w9, w0");
            return 0;
        }
        if text == ">>" {
            self.emit("\tasrv\tw0, w9, w0");
            return 0;
        }
        if text == ">>>" {
            self.emit("\tlsrv\tw0, w9, w0");
            return 0;
        }
        match op {
            b'+' => self.emit("\tadd\tw0, w9, w0"),
            b'-' => self.emit("\tsub\tw0, w9, w0"),
            b'*' => self.emit("\tmul\tw0, w9, w0"),
            b'/' => self.emit("\tsdiv\tw0, w9, w0"),
            b'%' => {
                self.emit("\tsdiv\tw10, w9, w0");
                self.emit("\tmsub\tw0, w10, w0, w9");
            }
            b'<' => {
                self.emit("\tcmp\tw9, w0");
                self.emit("\tcset\tw0, lt");
            }
            b'>' => {
                self.emit("\tcmp\tw9, w0");
                self.emit("\tcset\tw0, gt");
            }
            b'=' => {
                self.emit("\tcmp\tw9, w0");
                self.emit("\tcset\tw0, eq");
            }
            b'!' => {
                self.emit("\tcmp\tw9, w0");
                self.emit("\tcset\tw0, ne");
            }
            b'&' => self.emit("\tand\tw0, w9, w0"),
            b'|' => self.emit("\torr\tw0, w9, w0"),
            b'^' => self.emit("\teor\tw0, w9, w0"),
            _ => die(format!("gen_a64: operator '{}'", text)),
        }
        0
    }
}

impl<'a> GenA64<'a> {
    fn gen_net(&mut self, m: &Method, e: &Node) -> i32 {
        let ln = self.netlbl;
        self.netlbl += 1;
        if e.ival >= 67 {
            self.emit("\tmov\tw0, wzr");
            return 0;
        }
        if e.ival == 5 {
            let c = e.cp;
            self.emit(&format!("\tadrp\tx9, :got:cpool{}", c));
            self.emit(&format!("\tldr\tx9, [x9, :got_lo12:cpool{}]", c));
            self.emit("\tmov\tx0, x9");
            self.emit("\tbl\tkop_str_from_cstr");
            return 1;
        }
        if e.ival == 6 {
            let c = e.cp;
            self.emit(&format!("\tadrp\tx9, :got:cpool{}", c));
            self.emit(&format!("\tldr\tx9, [x9, :got_lo12:cpool{}]", c));
            self.emit("\tmov\tx10, #0");
            self.emit(&format!(".LNO{}a:", ln));
            self.emit("\tldrb\tw1, [x9, x10]");
            self.emit("\tadd\tx10, x10, #1");
            self.emit(&format!("\tcbnz\tw1, .LNO{}a", ln));
            self.emit("\tmovn\tw0, #99");
            self.emit("\tmov\tx1, x9");
            self.emit("\tmov\tx2, #0");
            self.emit("\tmov\tx8, #56");
            self.emit("\tsvc\t#0");
            return 0;
        }
        if e.ival == 47 || (48..=50).contains(&e.ival) {
            self.gen_expr(m, nd(&e.a));
            self.push_val(1);
            self.emit("\tldr\tx0, [sp], #16");
            if e.ival == 47 {
                self.emit("\tbl\tkop_thread_spawn");
                return 1;
            }
            if e.ival == 48 {
                self.emit("\tbl\tkop_thread_join");
                return 0;
            }
            if e.ival == 49 {
                self.emit("\tbl\tkop_thread_alive");
                return 0;
            }
            self.emit("\tbl\tkop_thread_id");
            return 0;
        }
        if e.ival == 51 {
            self.emit("\tbl\tkop_thread_self");
            return 0;
        }
        if e.ival == 52 {
            self.emit("\tmov\tx8, #124");
            self.emit("\tsvc\t#0");
            self.emit("\tmov\tw0, wzr");
            return 0;
        }
        if (53..=66).contains(&e.ival) {
            if e.ival == 53 {
                self.gen_expr(m, nd(&e.a));
                self.push_val(0);
                self.emit("\tldr\tw0, [sp], #16");
                self.emit("\tbl\tkop_chan_new");
                return 1;
            }
            if e.ival == 60 {
                self.emit("\tbl\tkop_mutex_new");
                return 1;
            }
            if e.ival == 55 || e.ival == 58 {
                self.gen_expr(m, nd(&e.a));
                self.push_val(1);
                self.emit("\tldr\tx0, [sp], #16");
                self.emit("\tbl\tkop_chan_recv");
                return 1;
            }
            if e.ival == 54 || e.ival == 59 {
                let a = nd(&e.a);
                self.gen_expr(m, a);
                self.push_val(1);
                self.gen_expr(m, nd(&a.next));
                self.push_val(1);
                self.emit("\tldr\tx0, [sp, #16]");
                self.emit("\tldr\tx1, [sp, #0]");
                self.emit("\tadd\tsp, sp, #32");
                self.emit("\tbl\tkop_chan_send");
                return 0;
            }
            if e.ival == 65 || e.ival == 66 {
                let a = nd(&e.a);
                self.gen_expr(m, a);
                self.push_val(1);
                self.gen_expr(m, nd(&a.next));
                self.push_val(1);
                self.emit("\tldr\tx0, [sp, #16]");
                self.emit("\tldr\tx1, [sp, #0]");
                self.emit("\tadd\tsp, sp, #32");
                self.emit("\tbl\tkop_chan_recv_ok");
                return 1;
            }
            self.gen_expr(m, nd(&e.a));
            self.push_val(1);
            self.emit("\tldr\tx0, [sp], #16");
            if e.ival == 56 {
                self.emit("\tbl\tkop_chan_close");
            } else if e.ival == 57 {
                self.emit("\tbl\tkop_chan_len");
            } else if e.ival == 63 {
                self.emit("\tbl\tkop_chan_closed");
            } else if e.ival == 61 {
                self.emit("\tbl\tkop_mutex_lock");
            } else if e.ival == 62 {
                self.emit("\tbl\tkop_mutex_unlock");
            } else {
                self.emit("\tbl\tkop_mutex_trylock");
            }
            return 0;
        }
        if e.ival == 7 || e.ival == 8 || e.ival == 42 || e.ival == 43 {
            let mut first = true;
            let mut aa = e.a.as_deref();
            while let Some(arg) = aa {
                self.gen_expr(m, arg);
                self.push_val(if first { 0 } else { 1 });
                first = false;
                aa = arg.next.as_deref();
            }
        }
        if e.ival == 42 {
            self.emit("\tldr\tx10, [sp]");
            self.emit("\tldr\tw11, [x10]");
            self.emit("\tcmp\tw11, #0");
            self.emit(&format!("\tb.le\t.LPV{}z", ln));
            self.emit("\tmov\tw9, #0");
            self.emit(&format!(".LPV{}l:", ln));
            self.emit("\tcmp\tw9, w11");
            self.emit(&format!("\tb.hs\t.LPV{}f", ln));
            self.emit("\tsub\tw12, w11, w9");
            self.emit("\tmov\tw13, #0x100000");
            self.emit("\tcmp\tw12, w13");
            self.emit(&format!("\tb.ls\t.LPV{}c", ln));
            self.emit("\tmov\tw12, w13");
            self.emit(&format!(".LPV{}c:", ln));
            self.emit("\tadd\tx1, x10, #8");
            self.emit("\tadd\tx1, x1, x9");
            self.emit("\tmov\tw2, w12");
            self.emit("\tldr\tw0, [sp, #16]");
            self.emit("\tmov\tx8, #63");
            self.emit("\tsvc\t#0");
            self.emit("\tcmp\tx0, #0");
            self.emit(&format!("\tb.lt\t.LPV{}ry", ln));
            self.emit(&format!("\tb.eq\t.LPV{}f", ln));
            self.emit("\tadd\tw9, w9, w0");
            self.emit(&format!("\tb\t.LPV{}l", ln));
            self.emit(&format!(".LPV{}ry:", ln));
            self.emit(&format!("\tadd\tsp, sp, #{}", 2 * 16));
            self.emit("\tmovn\tw0, #0");
            self.emit(&format!("\tb\t.LPV{}h", ln));
            self.emit(&format!(".LPV{}f:", ln));
            self.emit(&format!("\tadd\tsp, sp, #{}", 2 * 16));
            self.emit("\tmov\tw0, w9");
            self.emit(&format!("\tb\t.LPV{}h", ln));
            self.emit(&format!(".LPV{}z:", ln));
            self.emit(&format!("\tadd\tsp, sp, #{}", 2 * 16));
            self.emit("\tmov\tw0, wzr");
            self.emit(&format!(".LPV{}h:", ln));
            return 0;
        }
        if e.ival == 43 {
            self.emit("\tldr\tx10, [sp]");
            self.emit("\tldr\tw11, [x10]");
            self.emit("\tcmp\tw11, #0");
            self.emit(&format!("\tb.le\t.LPS{}f", ln));
            self.emit("\tmov\tw9, #0");
            self.emit(&format!(".LPS{}l:", ln));
            self.emit("\tcmp\tw9, w11");
            self.emit(&format!("\tb.hs\t.LPS{}f", ln));
            self.emit("\tsub\tw12, w11, w9");
            self.emit("\tmov\tw13, #0x100000");
            self.emit("\tcmp\tw12, w13");
            self.emit(&format!("\tb.ls\t.LPS{}c", ln));
            self.emit("\tmov\tw12, w13");
            self.emit(&format!(".LPS{}c:", ln));
            self.emit("\tadd\tx1, x10, #8");
            self.emit("\tadd\tx1, x1, x9");
            self.emit("\tmov\tw2, w12");
            self.emit("\tldr\tw0, [sp, #16]");
            self.emit("\tmov\tx3, #16384");
            self.emit("\tmov\tx4, #0");
            self.emit("\tmov\tx5, #0");
            self.emit("\tmov\tx8, #206");
            self.emit("\tsvc\t#0");
            self.emit("\tcmn\tw0, #88");
            self.emit(&format!("\tb.ne\t.LPS{}so", ln));
            self.emit("\tldr\tw0, [sp, #16]");
            self.emit("\tmov\tx8, #64");
            self.emit("\tsvc\t#0");
            self.emit(&format!(".LPS{}so:", ln));
            self.emit("\tcmp\tw0, #0");
            self.emit(&format!("\tb.lt\t.LPS{}e", ln));
            self.emit("\tadd\tw9, w9, w0");
            self.emit(&format!("\tb\t.LPS{}l", ln));
            self.emit(&format!(".LPS{}e:", ln));
            self.emit(&format!("\tadd\tsp, sp, #{}", 2 * 16));
            self.emit("\tmovn\tw0, #0");
            self.emit(&format!("\tb\t.LPS{}h", ln));
            self.emit(&format!(".LPS{}f:", ln));
            self.emit(&format!("\tadd\tsp, sp, #{}", 2 * 16));
            self.emit("\tmov\tw0, wzr");
            self.emit(&format!(".LPS{}h:", ln));
            return 0;
        }
        if e.ival == 7 {
            self.emit("\tldr\tx10, [sp]");
            self.emit("\tldr\tw11, [x10]");
            self.emit("\tcmp\tw11, #0");
            self.emit(&format!("\tb.le\t.LRV{}z", ln));
            self.emit("\tmov\tw9, #0");
            self.emit("\tadrp\tx17, kop_iobuf");
            self.emit("\tadd\tx17, x17, :lo12:kop_iobuf");
            self.emit(&format!(".LRV{}l:", ln));
            self.emit("\tcmp\tw9, w11");
            self.emit(&format!("\tb.hs\t.LRV{}f", ln));
            self.emit("\tsub\tw12, w11, w9");
            self.emit("\tcmp\tw12, #240");
            self.emit(&format!("\tb.ls\t.LRV{}c", ln));
            self.emit("\tmov\tw12, #240");
            self.emit(&format!(".LRV{}c:", ln));
            self.emit("\tmov\tw13, #0");
            self.emit(&format!(".LRV{}cs:", ln));
            self.emit("\tcmp\tw13, w12");
            self.emit(&format!("\tb.hs\t.LRV{}cf", ln));
            self.emit("\tadd\tw15, w13, w9");
            self.emit("\tlsl\tx15, x15, #3");
            self.emit("\tadd\tx15, x15, #8");
            self.emit("\tldr\tx16, [x10, x15]");
            self.emit("\tstrb\tw16, [x17, x13]");
            self.emit("\tadd\tw13, w13, #1");
            self.emit(&format!("\tb\t.LRV{}cs", ln));
            self.emit(&format!(".LRV{}cf:", ln));
            self.emit("\tmov\tw2, w12");
            self.emit("\tmov\tx1, x17");
            self.emit("\tldr\tw0, [sp, #16]");
            self.emit("\tmov\tx8, #63");
            self.emit("\tsvc\t#0");
            self.emit("\tcmp\tx0, #0");
            self.emit(&format!("\tb.lt\t.LRV{}ry", ln));
            self.emit(&format!("\tb.eq\t.LRV{}e", ln));
            self.emit("\tmov\tx13, #0");
            self.emit(&format!(".LRV{}rs:", ln));
            self.emit("\tcmp\tx13, x0");
            self.emit(&format!("\tb.hs\t.LRV{}rf", ln));
            self.emit("\tldrb\tw16, [x17, x13]");
            self.emit("\tadd\tw15, w13, w9");
            self.emit("\tlsl\tx15, x15, #3");
            self.emit("\tadd\tx15, x15, #8");
            self.emit("\tstr\tx16, [x10, x15]");
            self.emit("\tadd\tx13, x13, #1");
            self.emit(&format!("\tb\t.LRV{}rs", ln));
            self.emit(&format!(".LRV{}rf:", ln));
            self.emit("\tadd\tw9, w9, w0");
            self.emit(&format!("\tb\t.LRV{}l", ln));
            self.emit(&format!(".LRV{}ry:", ln));
            self.emit(&format!("\tadd\tsp, sp, #{}", 2 * 16));
            self.emit("\tmovn\tw0, #0");
            self.emit(&format!("\tb\t.LRV{}h", ln));
            self.emit(&format!(".LRV{}e:", ln));
            self.emit(&format!(".LRV{}f:", ln));
            self.emit(&format!("\tadd\tsp, sp, #{}", 2 * 16));
            self.emit("\tmov\tw0, w9");
            self.emit(&format!("\tb\t.LRV{}h", ln));
            self.emit(&format!(".LRV{}z:", ln));
            self.emit(&format!("\tadd\tsp, sp, #{}", 2 * 16));
            self.emit("\tmov\tw0, wzr");
            self.emit(&format!(".LRV{}h:", ln));
            return 0;
        }
        if e.ival == 8 {
            self.emit("\tldr\tx10, [sp]");
            self.emit("\tldr\tw11, [x10]");
            self.emit("\tcmp\tw11, #0");
            self.emit(&format!("\tb.le\t.LRS{}f", ln));
            self.emit("\tmov\tw9, #0");
            self.emit(&format!(".LRS{}l:", ln));
            self.emit("\tcmp\tw9, w11");
            self.emit(&format!("\tb.hs\t.LRS{}f", ln));
            self.emit("\tsub\tw12, w11, w9");
            self.emit("\tcmp\tw12, #240");
            self.emit(&format!("\tb.ls\t.LRS{}c", ln));
            self.emit("\tmov\tw12, #240");
            self.emit(&format!(".LRS{}c:", ln));
            self.emit("\tadrp\tx17, kop_iobuf");
            self.emit("\tadd\tx17, x17, :lo12:kop_iobuf");
            self.emit("\tmov\tw13, #0");
            self.emit(&format!(".LRS{}cs:", ln));
            self.emit("\tcmp\tw13, w12");
            self.emit(&format!("\tb.hs\t.LRS{}cf", ln));
            self.emit("\tadd\tw15, w13, w9");
            self.emit("\tlsl\tx15, x15, #3");
            self.emit("\tadd\tx15, x15, #8");
            self.emit("\tldr\tx16, [x10, x15]");
            self.emit("\tstrb\tw16, [x17, x13]");
            self.emit("\tadd\tw13, w13, #1");
            self.emit(&format!("\tb\t.LRS{}cs", ln));
            self.emit(&format!(".LRS{}cf:", ln));
            self.emit("\tmov\tw2, w12");
            self.emit("\tmov\tx1, x17");
            self.emit("\tldr\tw0, [sp, #16]");
            self.emit("\tmov\tx3, #16384");
            self.emit("\tmov\tx4, #0");
            self.emit("\tmov\tx5, #0");
            self.emit("\tmov\tx8, #206");
            self.emit("\tsvc\t#0");
            self.emit("\tcmn\tw0, #88");
            self.emit(&format!("\tb.ne\t.LRS{}so", ln));
            self.emit("\tldr\tw0, [sp, #16]");
            self.emit("\tmov\tx8, #64");
            self.emit("\tsvc\t#0");
            self.emit(&format!(".LRS{}so:", ln));
            self.emit("\tcmp\tw0, #0");
            self.emit(&format!("\tb.lt\t.LRS{}e", ln));
            self.emit("\tadd\tw9, w9, w0");
            self.emit(&format!("\tb\t.LRS{}l", ln));
            self.emit(&format!(".LRS{}e:", ln));
            self.emit(&format!("\tadd\tsp, sp, #{}", 2 * 16));
            self.emit("\tmovn\tw0, #0");
            self.emit(&format!("\tb\t.LRS{}h", ln));
            self.emit(&format!(".LRS{}f:", ln));
            self.emit(&format!("\tadd\tsp, sp, #{}", 2 * 16));
            self.emit("\tmov\tw0, wzr");
            self.emit(&format!(".LRS{}h:", ln));
            return 0;
        }
        if (9..=12).contains(&e.ival) || e.ival == 45 || e.ival == 46 {
            let mut idx = 0;
            let mut aa = e.a.as_deref();
            while let Some(arg) = aa {
                let is_arr = ((e.ival == 10 || e.ival == 45) && idx == 3)
                    || ((e.ival == 11 || e.ival == 46) && (idx == 1 || idx == 2));
                self.gen_expr(m, arg);
                self.push_val(i32::from(is_arr));
                idx += 1;
                aa = arg.next.as_deref();
            }
            if e.ival == 9 {
                self.emit("\tstp\txzr, xzr, [sp, #-16]!");
                self.emit("\tldr\tw6, [sp, #32]");
                self.emit("\tldr\tw7, [sp, #16]");
                self.emit("\tlsr\tw4, w7, #8");
                self.emit("\tstrb\tw4, [sp, #2]");
                self.emit("\tand\tw4, w7, #0xff");
                self.emit("\tstrb\tw4, [sp, #3]");
                self.emit("\tlsr\tw4, w6, #24");
                self.emit("\tstrb\tw4, [sp, #4]");
                self.emit("\tlsr\tw4, w6, #16");
                self.emit("\tand\tw4, w4, #0xff");
                self.emit("\tstrb\tw4, [sp, #5]");
                self.emit("\tlsr\tw4, w6, #8");
                self.emit("\tand\tw4, w4, #0xff");
                self.emit("\tstrb\tw4, [sp, #6]");
                self.emit("\tand\tw4, w6, #0xff");
                self.emit("\tstrb\tw4, [sp, #7]");
                self.emit("\tmovz\tw4, #2");
                self.emit("\tstrb\tw4, [sp, #0]");
                self.emit("\tldr\tx0, [sp, #48]");
                self.emit("\tmov\tx1, sp");
                self.emit("\tmov\tw2, #16");
                self.emit("\tmov\tx8, #200");
                self.emit("\tsvc\t#0");
                self.emit("\tadd\tsp, sp, #64");
                return 0;
            }
            if e.ival == 12 {
                self.emit("\tldr\tw0, [sp, #16]");
                self.emit("\tldr\tw1, [sp, #0]");
                self.emit("\tmov\tx8, #210");
                self.emit("\tsvc\t#0");
                self.emit("\tadd\tsp, sp, #32");
                return 0;
            }
            if e.ival == 45 {
                self.emit("\tstp\txzr, xzr, [sp, #-16]!");
                self.emit("\tldr\tx10, [sp, #16]");
                self.emit("\tldr\tw6, [sp, #48]");
                self.emit("\tldr\tw7, [sp, #32]");
                self.emit("\tlsr\tw4, w7, #8");
                self.emit("\tstrb\tw4, [sp, #2]");
                self.emit("\tand\tw4, w7, #0xff");
                self.emit("\tstrb\tw4, [sp, #3]");
                self.emit("\tlsr\tw4, w6, #24");
                self.emit("\tstrb\tw4, [sp, #4]");
                self.emit("\tlsr\tw4, w6, #16");
                self.emit("\tand\tw4, w4, #0xff");
                self.emit("\tstrb\tw4, [sp, #5]");
                self.emit("\tlsr\tw4, w6, #8");
                self.emit("\tand\tw4, w4, #0xff");
                self.emit("\tstrb\tw4, [sp, #6]");
                self.emit("\tand\tw4, w6, #0xff");
                self.emit("\tstrb\tw4, [sp, #7]");
                self.emit("\tmovz\tw4, #2");
                self.emit("\tstrb\tw4, [sp, #0]");
                self.emit("\tldr\tw11, [x10]");
                self.emit("\tmov\tw2, #1200");
                self.emit("\tcmp\tw11, w2");
                self.emit(&format!("\tb.ls\t.LSTP{}c", ln));
                self.emit("\tmov\tw11, #1200");
                self.emit(&format!(".LSTP{}c:", ln));
                self.emit("\tadd\tx1, x10, #8");
                self.emit("\tmov\tw2, w11");
                self.emit("\tldr\tx0, [sp, #64]");
                self.emit("\tmov\tx3, #0");
                self.emit("\tmov\tx4, sp");
                self.emit("\tmov\tx5, #16");
                self.emit("\tmov\tx8, #206");
                self.emit("\tsvc\t#0");
                self.emit("\tadd\tsp, sp, #80");
                return 0;
            }
            if e.ival == 46 {
                self.emit("\tstp\txzr, xzr, [sp, #-16]!");
                self.emit("\tstp\txzr, xzr, [sp, #-16]!");
                self.emit("\tmov\tw9, #16");
                self.emit("\tstr\tw9, [sp]");
                self.emit("\tldr\tx10, [sp, #48]");
                self.emit("\tldr\tw11, [x10]");
                self.emit("\tmov\tw2, #1200");
                self.emit("\tcmp\tw11, w2");
                self.emit(&format!("\tb.ls\t.LRFP{}c", ln));
                self.emit("\tmov\tw11, #1200");
                self.emit(&format!(".LRFP{}c:", ln));
                self.emit("\tadd\tx1, x10, #8");
                self.emit("\tmov\tw2, w11");
                self.emit("\tldr\tx0, [sp, #64]");
                self.emit("\tmov\tx3, #0");
                self.emit("\tadd\tx4, sp, #16");
                self.emit("\tmov\tx5, sp");
                self.emit("\tmov\tx8, #207");
                self.emit("\tsvc\t#0");
                self.emit("\tcmp\tx0, #0");
                self.emit(&format!("\tb.lt\t.LRFP{}h", ln));
                self.emit("\tmov\tw11, w0");
                self.emit("\tldr\tx12, [sp, #32]");
                self.emit("\tldrb\tw6, [sp, #20]");
                self.emit("\tlsl\tw6, w6, #24");
                self.emit("\tldrb\tw4, [sp, #21]");
                self.emit("\tlsl\tw4, w4, #16");
                self.emit("\torr\tw6, w6, w4");
                self.emit("\tldrb\tw4, [sp, #22]");
                self.emit("\tlsl\tw4, w4, #8");
                self.emit("\torr\tw6, w6, w4");
                self.emit("\tldrb\tw4, [sp, #23]");
                self.emit("\torr\tw6, w6, w4");
                self.emit("\tldrb\tw3, [sp, #18]");
                self.emit("\tlsl\tw3, w3, #8");
                self.emit("\tldrb\tw4, [sp, #19]");
                self.emit("\torr\tw3, w3, w4");
                self.emit("\tstr\tw6, [x12, #8]");
                self.emit("\tstr\tw3, [x12, #16]");
                self.emit("\tmov\tw0, w11");
                self.emit(&format!(".LRFP{}h:", ln));
                self.emit("\tadd\tsp, sp, #80");
                return 0;
            }
            if e.ival == 10 {
                self.emit("\tstp\txzr, xzr, [sp, #-16]!");
                self.emit("\tldr\tx10, [sp, #16]");
                self.emit("\tldr\tw6, [sp, #48]");
                self.emit("\tldr\tw7, [sp, #32]");
                self.emit("\tlsr\tw4, w7, #8");
                self.emit("\tstrb\tw4, [sp, #2]");
                self.emit("\tand\tw4, w7, #0xff");
                self.emit("\tstrb\tw4, [sp, #3]");
                self.emit("\tlsr\tw4, w6, #24");
                self.emit("\tstrb\tw4, [sp, #4]");
                self.emit("\tlsr\tw4, w6, #16");
                self.emit("\tand\tw4, w4, #0xff");
                self.emit("\tstrb\tw4, [sp, #5]");
                self.emit("\tlsr\tw4, w6, #8");
                self.emit("\tand\tw4, w4, #0xff");
                self.emit("\tstrb\tw4, [sp, #6]");
                self.emit("\tand\tw4, w6, #0xff");
                self.emit("\tstrb\tw4, [sp, #7]");
                self.emit("\tmovz\tw4, #2");
                self.emit("\tstrb\tw4, [sp, #0]");
                self.emit("\tldr\tw11, [x10]");
                self.emit("\tmov\tw3, #1200");
                self.emit("\tcmp\tw11, w3");
                self.emit(&format!("\tb.ls\t.LST{}c", ln));
                self.emit("\tmov\tw11, #1200");
                self.emit(&format!(".LST{}c:", ln));
                self.emit("\tadrp\tx17, kop_iobuf");
                self.emit("\tadd\tx17, x17, :lo12:kop_iobuf");
                self.emit("\tmov\tw13, #0");
                self.emit(&format!(".LST{}k:", ln));
                self.emit("\tcmp\tw13, w11");
                self.emit(&format!("\tb.hs\t.LST{}f", ln));
                self.emit("\tsxtw\tx15, w13");
                self.emit("\tlsl\tx15, x15, #3");
                self.emit("\tadd\tx15, x15, #8");
                self.emit("\tldr\tx16, [x10, x15]");
                self.emit("\tstrb\tw16, [x17, x13]");
                self.emit("\tadd\tw13, w13, #1");
                self.emit(&format!("\tb\t.LST{}k", ln));
                self.emit(&format!(".LST{}f:", ln));
                self.emit("\tldr\tx0, [sp, #64]");
                self.emit("\tmov\tx1, x17");
                self.emit("\tmov\tw2, w11");
                self.emit("\tmov\tx3, #0");
                self.emit("\tmov\tx4, sp");
                self.emit("\tmov\tx5, #16");
                self.emit("\tmov\tx8, #206");
                self.emit("\tsvc\t#0");
                self.emit("\tadd\tsp, sp, #80");
                return 0;
            }
            if e.ival == 11 {
                self.emit("\tstp\txzr, xzr, [sp, #-16]!");
                self.emit("\tstp\txzr, xzr, [sp, #-16]!");
                self.emit("\tmov\tw9, #16");
                self.emit("\tstr\tw9, [sp]");
                self.emit("\tadrp\tx17, kop_iobuf");
                self.emit("\tadd\tx17, x17, :lo12:kop_iobuf");
                self.emit("\tldr\tx0, [sp, #64]");
                self.emit("\tmov\tx1, x17");
                self.emit("\tmov\tw2, #1200");
                self.emit("\tmov\tx3, #0");
                self.emit("\tadd\tx4, sp, #16");
                self.emit("\tmov\tx5, sp");
                self.emit("\tmov\tx8, #207");
                self.emit("\tsvc\t#0");
                self.emit("\tcmp\tx0, #0");
                self.emit(&format!("\tb.lt\t.LRF{}e", ln));
                self.emit("\tmov\tw11, w0");
                self.emit("\tldr\tx10, [sp, #48]");
                self.emit("\tmov\tw13, #0");
                self.emit(&format!(".LRF{}k:", ln));
                self.emit("\tcmp\tw13, w11");
                self.emit(&format!("\tb.hs\t.LRF{}f", ln));
                self.emit("\tldrb\tw16, [x17, x13]");
                self.emit("\tsxtw\tx15, w13");
                self.emit("\tlsl\tx15, x15, #3");
                self.emit("\tadd\tx15, x15, #8");
                self.emit("\tstr\tx16, [x10, x15]");
                self.emit("\tadd\tw13, w13, #1");
                self.emit(&format!("\tb\t.LRF{}k", ln));
                self.emit(&format!(".LRF{}f:", ln));
                self.emit("\tldr\tx12, [sp, #32]");
                self.emit("\tldrb\tw6, [sp, #20]");
                self.emit("\tlsl\tw6, w6, #24");
                self.emit("\tldrb\tw4, [sp, #21]");
                self.emit("\tlsl\tw4, w4, #16");
                self.emit("\torr\tw6, w6, w4");
                self.emit("\tldrb\tw4, [sp, #22]");
                self.emit("\tlsl\tw4, w4, #8");
                self.emit("\torr\tw6, w6, w4");
                self.emit("\tldrb\tw4, [sp, #23]");
                self.emit("\torr\tw6, w6, w4");
                self.emit("\tldrb\tw3, [sp, #18]");
                self.emit("\tlsl\tw3, w3, #8");
                self.emit("\tldrb\tw4, [sp, #19]");
                self.emit("\torr\tw3, w3, w4");
                self.emit("\tstr\tw6, [x12, #8]");
                self.emit("\tstr\tw3, [x12, #16]");
                self.emit("\tmov\tw0, w11");
                self.emit(&format!("\tb\t.LRF{}h", ln));
                self.emit(&format!(".LRF{}e:", ln));
                self.emit(&format!(".LRF{}h:", ln));
                self.emit("\tadd\tsp, sp, #80");
                return 0;
            }
        }
        if (13..=21).contains(&e.ival) {
            let mut idx = 0;
            let mut aa = e.a.as_deref();
            while let Some(arg) = aa {
                let is_arr = (e.ival == 13 && idx == 0)
                    || e.ival == 14
                    || e.ival == 15
                    || (e.ival == 16 && idx < 2);
                self.gen_expr(m, arg);
                self.push_val(i32::from(is_arr));
                idx += 1;
                aa = arg.next.as_deref();
            }
            if e.ival == 13 {
                self.emit("\tldr\tx10, [sp, #32]");
                self.pack_path_bytes(ln, 'a', 0);
                self.emit("\tmovn\tw0, #99");
                self.emit("\tmov\tx1, x17");
                self.emit("\tldr\tw2, [sp, #16]");
                self.emit("\tldr\tw3, [sp, #0]");
                self.emit("\tmov\tx8, #56");
                self.emit("\tsvc\t#0");
                self.emit("\tadd\tsp, sp, #48");
                return 0;
            }
            if e.ival == 14 {
                self.emit("\tldr\tx10, [sp, #0]");
                self.pack_path_bytes(ln, 'a', 0);
                self.emit("\tmovn\tw0, #99");
                self.emit("\tmov\tx1, x17");
                self.emit("\tmov\tw2, #493");
                self.emit("\tmov\tx8, #34");
                self.emit("\tsvc\t#0");
                self.emit("\tadd\tsp, sp, #16");
                return 0;
            }
            if e.ival == 15 {
                self.emit("\tldr\tx10, [sp, #0]");
                self.pack_path_bytes(ln, 'a', 0);
                self.emit("\tmovn\tw0, #99");
                self.emit("\tmov\tx1, x17");
                self.emit("\tmov\tx2, #0");
                self.emit("\tmov\tx8, #35");
                self.emit("\tsvc\t#0");
                self.emit("\tadd\tsp, sp, #16");
                return 0;
            }
            if e.ival == 16 {
                self.emit("\tldr\tx10, [sp, #16]");
                self.pack_path_bytes(ln, 'a', 0);
                self.emit("\tldr\tx10, [sp, #0]");
                self.pack_path_bytes(ln, 'b', 2048);
                self.emit("\tmovn\tw0, #99");
                self.emit("\tsub\tx1, x17, #2048");
                self.emit("\tmovn\tw2, #99");
                self.emit("\tmov\tx3, x17");
                self.emit("\tmov\tx8, #38");
                self.emit("\tsvc\t#0");
                self.emit("\tadd\tsp, sp, #32");
                return 0;
            }
            if e.ival == 17 {
                self.emit("\tldr\tw0, [sp, #32]");
                self.emit("\tldr\tw1, [sp, #16]");
                self.emit("\tsxtw\tx1, w1");
                self.emit("\tldr\tw2, [sp, #0]");
                self.emit("\tmov\tx8, #62");
                self.emit("\tsvc\t#0");
                self.emit("\tadd\tsp, sp, #48");
                return 0;
            }
            if e.ival == 18 {
                self.emit("\tstp\txzr, xzr, [sp, #-16]!");
                self.emit("\tmov\tw0, #0");
                self.emit("\tmov\tx1, sp");
                self.emit("\tmov\tx8, #113");
                self.emit("\tsvc\t#0");
                self.emit("\tldr\tx0, [sp]");
                self.emit("\tadd\tsp, sp, #16");
                return 0;
            }
            if e.ival == 19 {
                self.emit("\tstp\txzr, xzr, [sp, #-16]!");
                self.emit("\tmov\tw0, #1");
                self.emit("\tmov\tx1, sp");
                self.emit("\tmov\tx8, #113");
                self.emit("\tsvc\t#0");
                self.emit("\tldr\tx1, [sp]");
                self.emit("\tldr\tx2, [sp, #8]");
                self.emit("\tmov\tx3, #1000");
                self.emit("\tmul\tx0, x1, x3");
                self.emit("\tmovz\tx3, #0x4240");
                self.emit("\tmovk\tx3, #0xf, lsl #16");
                self.emit("\tudiv\tx2, x2, x3");
                self.emit("\tadd\tx0, x0, x2");
                self.emit("\tadd\tsp, sp, #16");
                return 1;
            }
            if e.ival == 20 {
                self.emit("\tldr\tw0, [sp, #0]");
                self.emit("\tmov\tw1, #1000");
                self.emit("\tudiv\tw2, w0, w1");
                self.emit("\tmsub\tw3, w2, w1, w0");
                self.emit("\tmovz\tw4, #0x4240");
                self.emit("\tmovk\tw4, #0xf, lsl #16");
                self.emit("\tmul\tw3, w3, w4");
                self.emit("\tstp\txzr, xzr, [sp, #-16]!");
                self.emit("\tsxtw\tx2, w2");
                self.emit("\tstr\tx2, [sp]");
                self.emit("\tsxtw\tx3, w3");
                self.emit("\tstr\tx3, [sp, #8]");
                self.emit("\tmov\tx0, sp");
                self.emit("\tmov\tx1, #0");
                self.emit("\tmov\tx8, #115");
                self.emit("\tsvc\t#0");
                self.emit("\tadd\tsp, sp, #16");
                self.emit("\tadd\tsp, sp, #16");
                self.emit("\tmov\tw0, wzr");
                return 0;
            }
            if e.ival == 21 {
                self.emit("\tldr\tw0, [sp, #0]");
                self.emit("\tmov\tx8, #93");
                self.emit("\tsvc\t#0");
                return 0;
            }
        }
        if (22..=24).contains(&e.ival) {
            let mut aa = e.a.as_deref();
            while let Some(arg) = aa {
                self.gen_expr(m, arg);
                self.push_val(1);
                aa = arg.next.as_deref();
            }
            if e.ival == 22 {
                self.emit("\tldr\tx0, [sp, #16]");
                self.emit("\tldr\tx1, [sp]");
                self.emit("\tbl\tkop_cat_packed");
                self.emit("\tadd\tsp, sp, #32");
                return 1;
            }
            self.emit("\tldr\tx0, [sp, #16]");
            self.emit("\tldr\tx1, [sp]");
            self.emit("\tbl\tkop_sequal_packed");
            self.emit("\tadd\tsp, sp, #32");
            if e.ival == 24 {
                self.emit("\teor\tw0, w0, #1");
            }
            return 0;
        }
        if (25..=32).contains(&e.ival) {
            let mut idx = 0;
            let mut aa = e.a.as_deref();
            while let Some(arg) = aa {
                self.gen_expr(m, arg);
                self.push_val(i32::from(e.ival == 32 && idx == 0));
                idx += 1;
                aa = arg.next.as_deref();
            }
            if e.ival == 25 {
                self.emit("\tldr\tw0, [sp, #16]");
                self.emit("\tldr\tw1, [sp, #0]");
                self.emit("\tmov\tx8, #201");
                self.emit("\tsvc\t#0");
                self.emit("\tadd\tsp, sp, #32");
                return 0;
            }
            if e.ival == 26 {
                self.emit("\tldr\tw0, [sp, #0]");
                self.emit("\tmov\tx1, #0");
                self.emit("\tmov\tx2, #0");
                self.emit("\tmov\tx3, #0");
                self.emit("\tmov\tx8, #242");
                self.emit("\tsvc\t#0");
                self.emit("\tadd\tsp, sp, #16");
                return 0;
            }
            if e.ival == 27 {
                self.emit("\tldr\tw0, [sp, #48]");
                self.emit("\tldr\tw1, [sp, #32]");
                self.emit("\tldr\tw2, [sp, #16]");
                self.emit("\tldr\tw3, [sp, #0]");
                self.emit("\tstp\txzr, xzr, [sp, #-16]!");
                self.emit("\tstr\tw3, [sp]");
                self.emit("\tmov\tx3, sp");
                self.emit("\tmov\tx8, #208");
                self.emit("\tsvc\t#0");
                self.emit("\tadd\tsp, sp, #16");
                self.emit("\tadd\tsp, sp, #64");
                return 0;
            }
            if e.ival == 28 {
                self.emit("\tbl\tkop_arena_mark");
                return 0;
            }
            if e.ival == 29 {
                self.emit("\tldr\tw0, [sp, #0]");
                self.emit("\tbl\tkop_arena_reset");
                self.emit("\tadd\tsp, sp, #16");
                return 0;
            }
            if e.ival == 30 {
                self.emit("\tadrp\tx9, kop_argc");
                self.emit("\tadd\tx9, x9, :lo12:kop_argc");
                self.emit("\tldr\tw0, [x9]");
                return 0;
            }
            if e.ival == 31 {
                self.emit("\tldr\tw0, [sp, #0]");
                self.emit("\tadrp\tx9, kop_argc");
                self.emit("\tadd\tx9, x9, :lo12:kop_argc");
                self.emit("\tldr\tw9, [x9]");
                self.emit("\tcmp\tw0, #0");
                self.emit(&format!("\tb.lt\t.LAV{}E", ln));
                self.emit("\tcmp\tw0, w9");
                self.emit(&format!("\tb.hs\t.LAV{}E", ln));
                self.emit("\tadrp\tx10, kop_argv");
                self.emit("\tadd\tx10, x10, :lo12:kop_argv");
                self.emit("\tldr\tx10, [x10]");
                self.emit("\tsxtw\tx11, w0");
                self.emit("\tldr\tx0, [x10, x11, lsl #3]");
                self.emit("\tbl\tkop_str_from_cstr");
                self.emit(&format!("\tb\t.LAV{}D", ln));
                self.emit(&format!(".LAV{}E:", ln));
                self.emit("\tadrp\tx0, .Lempty_str");
                self.emit("\tadd\tx0, x0, :lo12:.Lempty_str");
                self.emit("\tbl\tkop_str_from_cstr");
                self.emit(&format!(".LAV{}D:", ln));
                self.emit("\tadd\tsp, sp, #16");
                return 1;
            }
            if e.ival == 32 {
                self.emit("\tldr\tx10, [sp, #0]");
                self.pack_path_bytes(ln, 'g', 0);
                self.emit("\tadrp\tx0, kop_iobuf");
                self.emit("\tadd\tx0, x0, :lo12:kop_iobuf");
                self.emit("\tbl\tgetenv");
                self.emit(&format!("\tcbz\tx0, .LGE{}E", ln));
                self.emit("\tbl\tkop_str_from_cstr");
                self.emit(&format!("\tb\t.LGE{}D", ln));
                self.emit(&format!(".LGE{}E:", ln));
                self.emit("\tadrp\tx0, .Lempty_str");
                self.emit("\tadd\tx0, x0, :lo12:.Lempty_str");
                self.emit("\tbl\tkop_str_from_cstr");
                self.emit(&format!(".LGE{}D:", ln));
                self.emit("\tadd\tsp, sp, #16");
                return 1;
            }
        }
        if e.ival == 44 {
            let a = nd(&e.a);
            self.gen_expr(m, a);
            self.push_val(0);
            self.gen_expr(m, nd(&a.next));
            self.push_val(1);
            self.emit("\tldr\tx10, [sp]");
            self.emit("\tldr\tw11, [x10]");
            self.emit("\tmov\tw2, #4000");
            self.emit("\tcmp\tw11, w2");
            self.emit(&format!("\tb.ls\t.LR1P{}c", ln));
            self.emit("\tmov\tw11, #4000");
            self.emit(&format!(".LR1P{}c:", ln));
            self.emit("\tadd\tx1, x10, #8");
            self.emit("\tmov\tw2, w11");
            self.emit("\tldr\tw0, [sp, #16]");
            self.emit("\tmov\tx8, #63");
            self.emit("\tsvc\t#0");
            self.emit("\tadd\tsp, sp, #32");
            return 0;
        }
        if e.ival == 33 {
            let a = nd(&e.a);
            self.gen_expr(m, a);
            self.push_val(0);
            self.gen_expr(m, nd(&a.next));
            self.push_val(1);
            self.emit("\tldr\tx10, [sp]");
            self.emit("\tldr\tw0, [sp, #16]");
            self.emit("\tldr\tw11, [x10]");
            self.emit("\tcmp\tw11, #4000");
            self.emit(&format!("\tb.ls\t.LR1{}c", ln));
            self.emit("\tmov\tw11, #4000");
            self.emit(&format!(".LR1{}c:", ln));
            self.emit("\tadrp\tx17, kop_iobuf");
            self.emit("\tadd\tx17, x17, :lo12:kop_iobuf");
            self.emit("\tmov\tx1, x17");
            self.emit("\tmov\tw2, w11");
            self.emit("\tmov\tx8, #63");
            self.emit("\tsvc\t#0");
            self.emit("\tcmp\tx0, #0");
            self.emit(&format!("\tb.le\t.LR1{}d", ln));
            self.emit("\tmov\tw12, w0");
            self.emit("\tmov\tw13, #0");
            self.emit(&format!(".LR1{}k:", ln));
            self.emit("\tcmp\tw13, w12");
            self.emit(&format!("\tb.hs\t.LR1{}f", ln));
            self.emit("\tldrb\tw16, [x17, x13]");
            self.emit("\tsxtw\tx15, w13");
            self.emit("\tlsl\tx15, x15, #3");
            self.emit("\tadd\tx15, x15, #8");
            self.emit("\tstr\tx16, [x10, x15]");
            self.emit("\tadd\tw13, w13, #1");
            self.emit(&format!("\tb\t.LR1{}k", ln));
            self.emit(&format!(".LR1{}f:", ln));
            self.emit("\tmov\tw0, w12");
            self.emit(&format!(".LR1{}d:", ln));
            self.emit("\tadd\tsp, sp, #32");
            return 0;
        }
        if e.ival == 39 {
            let a = nd(&e.a);
            self.gen_expr(m, a);
            self.push_val(1);
            let a2 = nd(&a.next);
            self.gen_expr(m, a2);
            self.push_val(1);
            self.gen_expr(m, nd(&a2.next));
            self.push_val(0);
            self.emit("\tsub\tsp, sp, #512");
            self.emit("\tldr\tx10, [sp, #544]");
            self.emit("\tldr\tw9, [x10]");
            self.emit("\tcmp\tw9, #64");
            self.emit(&format!("\tb.le\t.LPF{}c", ln));
            self.emit("\tmov\tw9, #64");
            self.emit(&format!(".LPF{}c:", ln));
            self.emit("\tmov\tx13, #0");
            self.emit(&format!(".LPF{}l:", ln));
            self.emit("\tcmp\tx13, x9");
            self.emit(&format!("\tb.hs\t.LPF{}d", ln));
            self.emit("\tsxtw\tx4, w13");
            self.emit("\tlsl\tx4, x4, #3");
            self.emit("\tadd\tx6, x10, x4");
            self.emit("\tldr\tw14, [x6, #8]");
            self.emit("\tadd\tx6, sp, x4");
            self.emit("\tstr\tw14, [x6]");
            self.emit("\tmov\tw14, #1");
            self.emit("\tstrh\tw14, [x6, #4]");
            self.emit("\tmov\tw14, #0");
            self.emit("\tstrh\tw14, [x6, #6]");
            self.emit("\tadd\tx13, x13, #1");
            self.emit(&format!("\tb\t.LPF{}l", ln));
            self.emit(&format!(".LPF{}d:", ln));
            self.emit("\tstr\tw9, [sp, #504]");
            self.emit("\tmov\tx0, sp");
            self.emit("\tmov\tw1, w9");
            self.emit("\tldr\tw2, [sp, #512]");
            self.emit("\tbl\tpoll");
            self.emit("\tldr\tw9, [sp, #504]");
            self.emit("\tldr\tx15, [sp, #528]");
            self.emit("\tmov\tx13, #0");
            self.emit("\tmov\tw0, #0");
            self.emit(&format!(".LPF{}k:", ln));
            self.emit("\tcmp\tx13, x9");
            self.emit(&format!("\tb.hs\t.LPF{}f", ln));
            self.emit("\tsxtw\tx4, w13");
            self.emit("\tlsl\tx4, x4, #3");
            self.emit("\tadd\tx6, sp, x4");
            self.emit("\tldrh\tw16, [x6, #6]");
            self.emit("\tmov\tw3, #0");
            self.emit(&format!("\tcbz\tw16, .LPF{}w", ln));
            self.emit("\ttst\tw16, #1");
            self.emit(&format!("\tb.eq\t.LPF{}ni", ln));
            self.emit("\tmov\tw3, #1");
            self.emit(&format!(".LPF{}ni:", ln));
            self.emit("\ttst\tw16, #56");
            self.emit(&format!("\tb.eq\t.LPF{}ne", ln));
            self.emit("\torr\tw3, w3, #2");
            self.emit(&format!(".LPF{}ne:", ln));
            self.emit(&format!(".LPF{}w:", ln));
            self.emit("\tadd\tx6, x15, x4");
            self.emit("\tsxtw\tx5, w3");
            self.emit("\tstr\tx5, [x6, #8]");
            self.emit(&format!("\tcbz\tw3, .LPF{}n", ln));
            self.emit("\tadd\tw0, w0, #1");
            self.emit(&format!(".LPF{}n:", ln));
            self.emit("\tadd\tx13, x13, #1");
            self.emit(&format!("\tb\t.LPF{}k", ln));
            self.emit(&format!(".LPF{}f:", ln));
            self.emit("\tadd\tsp, sp, #512");
            self.emit("\tadd\tsp, sp, #48");
            return 0;
        }
        if e.ival == 38 {
            let a = nd(&e.a);
            self.gen_expr(m, a);
            self.push_val(0);
            self.gen_expr(m, nd(&a.next));
            self.push_val(0);
            self.emit("\tldr\tw1, [sp, #0]");
            self.emit("\tmov\tw3, #1000");
            self.emit("\tudiv\tw2, w1, w3");
            self.emit("\tmsub\tw4, w2, w3, w1");
            self.emit("\tmov\tw5, #1000");
            self.emit("\tmul\tw4, w4, w5");
            self.emit("\tstp\txzr, xzr, [sp, #-16]!");
            self.emit("\tsxtw\tx2, w2");
            self.emit("\tstr\tx2, [sp]");
            self.emit("\tsxtw\tx4, w4");
            self.emit("\tstr\tx4, [sp, #8]");
            self.emit("\tldr\tw0, [sp, #32]");
            self.emit("\tmov\tx1, #1");
            self.emit("\tmov\tx2, #20");
            self.emit("\tmov\tx3, sp");
            self.emit("\tmov\tx4, #16");
            self.emit("\tmov\tx8, #208");
            self.emit("\tsvc\t#0");
            self.emit("\tldr\tw0, [sp, #32]");
            self.emit("\tmov\tx1, #1");
            self.emit("\tmov\tx2, #21");
            self.emit("\tmov\tx3, sp");
            self.emit("\tmov\tx4, #16");
            self.emit("\tmov\tx8, #208");
            self.emit("\tsvc\t#0");
            self.emit("\tadd\tsp, sp, #16");
            self.emit("\tadd\tsp, sp, #32");
            return 0;
        }
        if e.ival == 37 {
            self.gen_expr(m, nd(&e.a));
            self.push_val(0);
            self.emit("\tsub\tsp, sp, #32");
            self.emit("\tmov\tw9, #16");
            self.emit("\tstr\tw9, [sp]");
            self.emit("\tadd\tx1, sp, #16");
            self.emit("\tldr\tw0, [sp, #32]");
            self.emit("\tmov\tx2, sp");
            self.emit("\tmov\tx8, #204");
            self.emit("\tsvc\t#0");
            self.emit("\tcmp\tx0, #0");
            self.emit(&format!("\tb.lt\t.LPORT{}e", ln));
            self.emit("\tldrb\tw3, [sp, #18]");
            self.emit("\tldrb\tw4, [sp, #19]");
            self.emit("\tlsl\tw3, w3, #8");
            self.emit("\torr\tw0, w3, w4");
            self.emit(&format!("\tb\t.LPORT{}d", ln));
            self.emit(&format!(".LPORT{}e:", ln));
            self.emit("\tmov\tw0, #-1");
            self.emit(&format!(".LPORT{}d:", ln));
            self.emit("\tadd\tsp, sp, #48");
            return 0;
        }
        if e.ival == 34 {
            self.gen_expr(m, nd(&e.a));
            self.push_val(0);
            self.emit("\tldr\tw0, [sp, #0]");
            self.emit("\tmov\tx1, #4");
            self.emit("\tmov\tx2, #2048");
            self.emit("\tmov\tx8, #25");
            self.emit("\tsvc\t#0");
            self.emit("\tadd\tsp, sp, #16");
            return 0;
        }
        if e.ival == 35 {
            self.emit("\tmov\tx0, #0");
            self.emit("\tmov\tx1, #4");
            self.emit("\tmov\tx2, #2048");
            self.emit("\tmov\tx8, #25");
            self.emit("\tsvc\t#0");
            self.emit("\tadrp\tx17, kop_iobuf");
            self.emit("\tadd\tx17, x17, :lo12:kop_iobuf");
            self.emit("\tmov\tx0, #0");
            self.emit("\tmov\tx1, x17");
            self.emit("\tmov\tx2, #1");
            self.emit("\tmov\tx8, #63");
            self.emit("\tsvc\t#0");
            self.emit("\tcmp\tx0, #1");
            self.emit(&format!("\tb.ne\t.LKEY{}e", ln));
            self.emit("\tldrb\tw0, [x17]");
            self.emit(&format!("\tb\t.LKEY{}d", ln));
            self.emit(&format!(".LKEY{}e:", ln));
            self.emit("\tmov\tw0, #-1");
            self.emit(&format!(".LKEY{}d:", ln));
            return 0;
        }
        if e.ival == 36 {
            self.gen_expr(m, nd(&e.a));
            self.push_val(0);
            self.emit("\tldr\tw0, [sp, #0]");
            self.emit(&format!("\tcbz\tw0, .LTTY{}s", ln));
            self.emit("\tadrp\tx0, .Lstty_raw");
            self.emit("\tadd\tx0, x0, :lo12:.Lstty_raw");
            self.emit(&format!("\tb\t.LTTY{}c", ln));
            self.emit(&format!(".LTTY{}s:", ln));
            self.emit("\tadrp\tx0, .Lstty_sane");
            self.emit("\tadd\tx0, x0, :lo12:.Lstty_sane");
            self.emit(&format!(".LTTY{}c:", ln));
            self.emit("\tbl\tsystem");
            self.emit("\tmov\tw0, #0");
            self.emit("\tadd\tsp, sp, #16");
            return 0;
        }
        if e.ival == 40 || e.ival == 41 {
            self.gen_expr(m, nd(&e.a));
            self.push_val(1);
            self.emit("\tldr\tx0, [sp]");
            self.emit(&format!(
                "\tbl\t{}",
                if e.ival == 40 {
                    "kop_mkstr"
                } else {
                    "kop_strbytes"
                }
            ));
            self.emit("\tadd\tsp, sp, #16");
            return 0;
        }
        let mut n = 0;
        let mut aa = e.a.as_deref();
        while let Some(arg) = aa {
            self.gen_expr(m, arg);
            self.push_val(0);
            n += 1;
            aa = arg.next.as_deref();
        }
        if n <= 0 {
            return 0;
        }
        if e.ival == 0 {
            self.emit(&format!("\tldr\tw0, [sp, #{}]", (n - 1) * 16));
            self.emit("\tldr\tw1, [sp, #0]");
            self.emit(&format!("\tadd\tsp, sp, #{}", n * 16));
            self.emit("\tmov\tw2, #0");
            self.emit("\tmov\tx8, #198");
            self.emit("\tsvc\t#0");
        } else if e.ival == 1 {
            self.emit("\tstp\txzr, xzr, [sp, #-16]!");
            self.emit("\tldrb\tw4, [sp, #36]");
            self.emit("\tldr\tw6, [sp, #32]");
            self.emit("\tldr\tw7, [sp, #16]");
            self.emit("\tlsr\tw4, w7, #8");
            self.emit("\tstrb\tw4, [sp, #2]");
            self.emit("\tand\tw4, w7, #0xff");
            self.emit("\tstrb\tw4, [sp, #3]");
            self.emit("\tlsr\tw4, w6, #24");
            self.emit("\tstrb\tw4, [sp, #4]");
            self.emit("\tlsr\tw4, w6, #16");
            self.emit("\tand\tw4, w4, #0xff");
            self.emit("\tstrb\tw4, [sp, #5]");
            self.emit("\tlsr\tw4, w6, #8");
            self.emit("\tand\tw4, w4, #0xff");
            self.emit("\tstrb\tw4, [sp, #6]");
            self.emit("\tand\tw4, w6, #0xff");
            self.emit("\tstrb\tw4, [sp, #7]");
            self.emit("\tmovz\tw4, #2");
            self.emit("\tstrb\tw4, [sp, #0]");
            self.emit("\tldr\tx0, [sp, #48]");
            self.emit("\tmov\tx1, sp");
            self.emit("\tmov\tw2, #16");
            self.emit("\tmov\tx8, #203");
            self.emit("\tsvc\t#0");
            self.emit("\tadd\tsp, sp, #64");
        } else if e.ival == 2 {
            self.emit("\tstp\txzr, xzr, [sp, #-16]!");
            self.emit("\tldr\tx0, [sp, #16]");
            self.emit("\tmov\tx1, sp");
            self.emit("\tmov\tw2, #1");
            self.emit("\tmov\tx8, #63");
            self.emit("\tsvc\t#0");
            self.emit("\tcmp\tx0, #1");
            self.emit("\tb.ne\t1f");
            self.emit("\tldrb\tw0, [sp]");
            self.emit("\tb\t2f");
            self.emit("1:");
            self.emit("\tmov\tw0, #-1");
            self.emit("2:");
            self.emit("\tadd\tsp, sp, #32");
        } else if e.ival == 3 {
            self.emit("\tstp\txzr, xzr, [sp, #-16]!");
            self.emit("\tldr\tw2, [sp, #16]");
            self.emit("\tstrb\tw2, [sp]");
            self.emit("\tldr\tx0, [sp, #32]");
            self.emit("\tmov\tx1, sp");
            self.emit("\tmov\tw2, #1");
            self.emit("\tmov\tx8, #64");
            self.emit("\tsvc\t#0");
            self.emit("\tadd\tsp, sp, #48");
            self.emit("\tcmp\tx0, #1");
            self.emit("\tb.ne\t4f");
            self.emit("\tmov\tx0, xzr");
            self.emit("4:");
        } else if e.ival == 4 {
            self.emit("\tldr\tx0, [sp, #0]");
            self.emit(&format!("\tadd\tsp, sp, #{}", n * 16));
            self.emit("\tmov\tx8, #57");
            self.emit("\tsvc\t#0");
        }
        0
    }
}

impl GenA64<'_> {
    fn gen_a64_runtime(&mut self) {
        self.emit(".Klam:");
        self.emit("\tadrp\tx0, :got:.Lmsg_lam");
        self.emit("\tldr\tx0, [x0, :got_lo12:.Lmsg_lam]");
        self.emit("\tbl\tprintf");
        self.emit("\tmov\tw0, #1");
        self.emit("\tadrp\tx9, :got:exit");
        self.emit("\tldr\tx9, [x9, :got_lo12:exit]");
        self.emit("\tblr\tx9");

        self.emit(".Karr:");
        self.emit("\tadrp\tx0, :got:.Lmsg_arr");
        self.emit("\tldr\tx0, [x0, :got_lo12:.Lmsg_arr]");
        self.emit("\tbl\tprintf");
        self.emit("\tmov\tw0, #1");
        self.emit("\tadrp\tx9, :got:exit");
        self.emit("\tldr\tx9, [x9, :got_lo12:exit]");
        self.emit("\tblr\tx9");

        self.emit(".Kbnd:");
        self.emit("\tadrp\tx0, :got:.Lmsg_bnd");
        self.emit("\tldr\tx0, [x0, :got_lo12:.Lmsg_bnd]");
        self.emit("\tbl\tprintf");
        self.emit("\tmov\tw0, #1");
        self.emit("\tadrp\tx9, :got:exit");
        self.emit("\tldr\tx9, [x9, :got_lo12:exit]");
        self.emit("\tblr\tx9");

        self.emit(".Koom:");
        self.tls_addr("x9");
        self.emit("\tldr\tx9, [x9, #32]");
        self.emit("\tcbnz\tx9, .KoomAuto");
        self.tls_addr("x9");
        self.emit("\tldr\tx1, [x9, #8]");
        self.emit("\tmovz\tx10, #0x10, lsl #16");
        self.emit("\tcmp\tx1, x10");
        self.emit("\tb.hs\t.KoomMB");
        self.emit("\tlsr\tx1, x1, #10");
        self.emit("\tadrp\tx0, :got:.Lmsg_oom_kb");
        self.emit("\tldr\tx0, [x0, :got_lo12:.Lmsg_oom_kb]");
        self.emit("\tb\t.KoomPrint");
        self.emit(".KoomMB:");
        self.emit("\tlsr\tx1, x1, #20");
        self.emit("\tadrp\tx0, :got:.Lmsg_oom");
        self.emit("\tldr\tx0, [x0, :got_lo12:.Lmsg_oom]");
        self.emit("\tb\t.KoomPrint");
        self.emit(".KoomAuto:");
        self.emit("\tadrp\tx0, :got:.Lmsg_oom_auto");
        self.emit("\tldr\tx0, [x0, :got_lo12:.Lmsg_oom_auto]");
        self.emit(".KoomPrint:");
        self.emit("\tbl\tprintf");
        self.emit("\tmov\tw0, #1");
        self.emit("\tadrp\tx9, :got:exit");
        self.emit("\tldr\tx9, [x9, :got_lo12:exit]");
        self.emit("\tblr\tx9");

        self.emit(".text");
        self.emit("\t.globl kopalloc");
        self.emit("kopalloc:");
        self.tls_addr("x1");
        self.emit("\tldr\tx2, [x1, #16]");
        self.emit("\tadd\tx2, x2, x0");
        self.emit("\tldr\tx3, [x1, #8]");
        self.emit("\tcmp\tx2, x3");
        self.emit("\tb.ge\t.Koom");
        self.emit("\tstr\tx2, [x1, #16]");
        self.emit("\tsub\tx2, x2, x0");
        self.emit("\tldr\tx3, [x1, #0]");
        self.emit("\tadd\tx0, x3, x2");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_throw");
        self.emit("kop_throw:");
        self.tls_addr("x9");
        self.emit("\tldr\tx10, [x9, #56]");
        self.emit("\tcbz\tx10, .Kuncaught");
        self.emit("\tstr\tx0, [x10, #40]");
        self.emit("\tldr\tx11, [x10, #0]");
        self.emit("\tstr\tx11, [x9, #56]");
        self.emit("\tldr\tx12, [x10, #32]");
        self.emit("\tldr\tx11, [x10, #8]");
        self.emit("\tldr\tx29, [x10, #16]");
        self.emit("\tldr\tx30, [x10, #24]");
        self.emit("\tldp\tx19, x20, [x10, #48]");
        self.emit("\tldp\tx21, x22, [x10, #64]");
        self.emit("\tldp\tx23, x24, [x10, #80]");
        self.emit("\tldp\tx25, x26, [x10, #96]");
        self.emit("\tldp\tx27, x28, [x10, #112]");
        self.emit("\tmov\tsp, x11");
        self.emit("\tldr\tx0, [x10, #40]");
        self.emit("\tbr\tx12");
        self.emit(".Kuncaught:");
        self.emit("\tadrp\tx0, :got:.Lmsg_exc");
        self.emit("\tldr\tx0, [x0, :got_lo12:.Lmsg_exc]");
        self.emit("\tadrp\tx1, :got:stderr");
        self.emit("\tldr\tx1, [x1, :got_lo12:stderr]");
        self.emit("\tldr\tx1, [x1]");
        self.emit("\tbl\tfputs");
        self.emit("\tmov\tw0, #1");
        self.emit("\tadrp\tx9, :got:exit");
        self.emit("\tldr\tx9, [x9, :got_lo12:exit]");
        self.emit("\tblr\tx9");

        self.emit(".text");
        self.emit("\t.globl kop_arena_enter");
        self.emit("kop_arena_enter:");
        self.emit("\tstp\tx29, x30, [sp, #-32]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #16]");
        self.emit("\tmov\tx19, x0");
        self.emit("\tmov\tx0, #40");
        self.emit("\tbl\tmalloc");
        self.emit("\tcbz\tx0, .Koom");
        self.emit("\tmov\tx20, x0");
        self.tls_addr("x9");
        self.emit("\tldr\tx10, [x9, #0]");
        self.emit("\tstr\tx10, [x20, #0]");
        self.emit("\tldr\tx10, [x9, #8]");
        self.emit("\tstr\tx10, [x20, #8]");
        self.emit("\tldr\tx10, [x9, #16]");
        self.emit("\tstr\tx10, [x20, #16]");
        self.emit("\tldr\tx10, [x9, #24]");
        self.emit("\tstr\tx10, [x20, #24]");
        self.emit("\tldr\tx10, [x9, #32]");
        self.emit("\tstr\tx10, [x20, #32]");
        self.emit("\tcmp\tx19, #0");
        self.emit("\tb.ne\t.KenterExplicit");
        self.emit("\tmov\tx0, #0");
        self.emit("\tmov\tx1, #1");
        self.emit("\tlsl\tx1, x1, #32");
        self.emit("\tmov\tx2, #3");
        self.emit("\tmovz\tx3, #0x4022");
        self.emit("\tmovn\tx4, #0");
        self.emit("\tmov\tx5, #0");
        self.emit("\tbl\tmmap");
        self.emit("\tmov\tx9, #-1");
        self.emit("\tcmp\tx0, x9");
        self.emit("\tb.eq\t.KenterAutoFail");
        self.tls_addr("x9");
        self.emit("\tstr\tx0, [x9, #0]");
        self.emit("\tmov\tx1, #1");
        self.emit("\tlsl\tx1, x1, #32");
        self.emit("\tstr\tx1, [x9, #8]");
        self.emit("\tstr\txzr, [x9, #16]");
        self.emit("\tmov\tx1, #1");
        self.emit("\tstr\tx1, [x9, #24]");
        self.emit("\tstr\tx1, [x9, #32]");
        self.emit("\tb\t.KenterDone");
        self.emit(".KenterExplicit:");
        self.emit("\tmov\tx0, x19");
        self.emit("\tbl\tmalloc");
        self.emit("\tcbz\tx0, .KenterOom");
        self.tls_addr("x9");
        self.emit("\tstr\tx0, [x9, #0]");
        self.emit("\tstr\tx19, [x9, #8]");
        self.emit("\tstr\txzr, [x9, #16]");
        self.emit("\tstr\txzr, [x9, #24]");
        self.emit("\tstr\txzr, [x9, #32]");
        self.emit(".KenterDone:");
        self.emit("\tmov\tx1, x20");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #32");
        self.emit("\tret");
        self.emit(".KenterOom:");
        self.emit("\tmov\tx0, x20");
        self.emit("\tbl\tfree");
        self.emit("\tb\t.Koom");
        self.emit(".KenterAutoFail:");
        self.emit("\tmov\tx0, x20");
        self.emit("\tbl\tfree");
        self.emit("\tadrp\tx0, :got:.Lmsg_oom_auto_fail");
        self.emit("\tldr\tx0, [x0, :got_lo12:.Lmsg_oom_auto_fail]");
        self.emit("\tbl\tprintf");
        self.emit("\tmov\tw0, #1");
        self.emit("\tadrp\tx9, :got:exit");
        self.emit("\tldr\tx9, [x9, :got_lo12:exit]");
        self.emit("\tblr\tx9");

        self.emit(".text");
        self.emit("\t.globl kop_arena_leave");
        self.emit("kop_arena_leave:");
        self.emit("\tstp\tx29, x30, [sp, #-48]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #16]");
        self.emit("\tstp\tx21, x22, [sp, #32]");
        self.emit("\tmov\tx19, x0");
        self.emit("\tmov\tx20, x1");
        self.tls_addr("x21");
        self.emit("\tldr\tx9, [x21, #24]");
        self.emit("\tcbz\tx9, .KleaveFree");
        self.emit("\tldr\tx0, [x21, #0]");
        self.emit("\tldr\tx1, [x21, #8]");
        self.emit("\tbl\tmunmap");
        self.emit("\tb\t.KleaveRestore");
        self.emit(".KleaveFree:");
        self.emit("\tldr\tx0, [x21, #0]");
        self.emit("\tbl\tfree");
        self.emit(".KleaveRestore:");
        self.tls_addr("x9");
        self.emit("\tldr\tx10, [x20, #0]");
        self.emit("\tstr\tx10, [x9, #0]");
        self.emit("\tldr\tx10, [x20, #8]");
        self.emit("\tstr\tx10, [x9, #8]");
        self.emit("\tldr\tx10, [x20, #16]");
        self.emit("\tstr\tx10, [x9, #16]");
        self.emit("\tldr\tx10, [x20, #24]");
        self.emit("\tstr\tx10, [x9, #24]");
        self.emit("\tldr\tx10, [x20, #32]");
        self.emit("\tstr\tx10, [x9, #32]");
        self.emit("\tmov\tx0, x20");
        self.emit("\tbl\tfree");
        self.emit("\tmov\tx0, x19");
        self.emit("\tldp\tx21, x22, [sp, #32]");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #48");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_arena_init_main");
        self.emit("kop_arena_init_main:");
        self.emit("\tstp\tx29, x30, [sp, #-32]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #16]");
        self.emit_imm64("x0", 32 * 1024 * 1024);
        self.emit("\tbl\tmalloc");
        self.emit("\tcbz\tx0, .Koom");
        self.emit("\tmov\tx19, x0");
        self.tls_addr("x9");
        self.emit("\tstr\tx19, [x9, #0]");
        self.emit_imm64("x10", 32 * 1024 * 1024);
        self.emit("\tstr\tx10, [x9, #8]");
        self.emit("\tstr\txzr, [x9, #16]");
        self.emit("\tstr\txzr, [x9, #24]");
        self.emit("\tstr\txzr, [x9, #32]");
        self.emit("\tmov\tw10, #1");
        self.emit("\tstr\tx10, [x9, #40]");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #32");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_arena_thread_init");
        self.emit("kop_arena_thread_init:");
        self.emit("\tstp\tx29, x30, [sp, #-32]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #16]");
        self.emit_imm64("x0", 32 * 1024 * 1024);
        self.emit("\tbl\tmalloc");
        self.emit("\tcbz\tx0, .Koom");
        self.emit("\tmov\tx19, x0");
        self.tls_addr("x9");
        self.emit("\tstr\tx19, [x9, #0]");
        self.emit_imm64("x10", 32 * 1024 * 1024);
        self.emit("\tstr\tx10, [x9, #8]");
        self.emit("\tstr\txzr, [x9, #16]");
        self.emit("\tstr\txzr, [x9, #24]");
        self.emit("\tstr\txzr, [x9, #32]");
        self.emit("\tadrp\tx10, kop_thread_next");
        self.emit("\tadd\tx10, x10, :lo12:kop_thread_next");
        self.emit(".Ltidinit:");
        self.emit("\tldaxr\tw11, [x10]");
        self.emit("\tadd\tw12, w11, #1");
        self.emit("\tstlxr\tw13, w12, [x10]");
        self.emit("\tcbnz\tw13, .Ltidinit");
        self.emit("\tstr\tw11, [x9, #40]");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #32");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_arena_mark");
        self.emit("kop_arena_mark:");
        self.tls_addr("x9");
        self.emit("\tldr\tw0, [x9, #16]");
        self.emit("\tret");
        self.emit("\t.globl kop_arena_reset");
        self.emit("kop_arena_reset:");
        self.tls_addr("x9");
        self.emit("\tcmp\tw0, #0");
        self.emit("\tb.ge\t.LARS0");
        self.emit("\tmov\tw0, wzr");
        self.emit(".LARS0:");
        self.emit("\tldr\tw10, [x9, #16]");
        self.emit("\tcmp\tw0, w10");
        self.emit("\tb.le\t.LARS1");
        self.emit("\tmov\tw0, w10");
        self.emit(".LARS1:");
        self.emit("\tstr\tw0, [x9, #16]");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_thread_spawn");
        self.emit("kop_thread_spawn:");
        self.emit("\tstp\tx29, x30, [sp, #-48]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #16]");
        self.emit("\tstp\tx21, x22, [sp, #32]");
        self.emit("\tmov\tx19, x0");
        self.emit("\tmov\tx0, #32");
        self.emit("\tbl\tmalloc");
        self.emit("\tcbz\tx0, .KTSfail");
        self.emit("\tmov\tx20, x0");
        self.emit("\tstp\txzr, xzr, [x20]");
        self.emit("\tstp\txzr, xzr, [x20, #16]");
        self.emit("\tmov\tx0, #16");
        self.emit("\tbl\tmalloc");
        self.emit("\tcbz\tx0, .KTSfail");
        self.emit("\tmov\tx21, x0");
        self.emit("\tstr\tx19, [x21, #0]");
        self.emit("\tstr\tx20, [x21, #8]");
        self.emit("\tadrp\tx10, kop_thread_next");
        self.emit("\tadd\tx10, x10, :lo12:kop_thread_next");
        self.emit(".Ltidspawn:");
        self.emit("\tldaxr\tw11, [x10]");
        self.emit("\tadd\tw12, w11, #1");
        self.emit("\tstlxr\tw13, w12, [x10]");
        self.emit("\tcbnz\tw13, .Ltidspawn");
        self.emit("\tstr\tw11, [x20, #24]");
        self.emit("\tmov\tx0, x20");
        self.emit("\tmov\tx1, #0");
        self.emit("\tadrp\tx2, kop_thread_trampoline");
        self.emit("\tadd\tx2, x2, :lo12:kop_thread_trampoline");
        self.emit("\tmov\tx3, x21");
        self.emit("\tbl\tpthread_create");
        self.emit("\tcbnz\tw0, .KTSfail");
        self.emit("\tmov\tx0, x20");
        self.emit("\tldp\tx21, x22, [sp, #32]");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #48");
        self.emit("\tret");
        self.emit(".KTSfail:");
        self.emit("\tmov\tx0, #0");
        self.emit("\tldp\tx21, x22, [sp, #32]");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #48");
        self.emit("\tret");

        self.emit(".text");
        self.emit("kop_thread_trampoline:");
        self.emit("\tstp\tx29, x30, [sp, #-32]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #16]");
        self.emit("\tmov\tx19, x0");
        self.emit("\tldr\tx20, [x19, #8]");
        self.emit("\tbl\tkop_arena_thread_init");
        self.emit("\tldr\tx9, [x19, #0]");
        self.emit("\tldr\tw10, [x9, #16]");
        self.emit("\tcbnz\tw10, .Klam");
        self.emit("\tldr\tx11, [x9]");
        self.emit("\tmov\tx0, x9");
        self.emit("\tblr\tx11");
        self.emit("\tstr\tw0, [x20, #16]");
        self.emit("\tmov\tw9, #1");
        self.emit("\tadd\tx10, x20, #8");
        self.emit("\tstlr\tw9, [x10]");
        self.emit("\tmov\tx0, #0");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #32");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_thread_join");
        self.emit("kop_thread_join:");
        self.emit("\tcbz\tx0, .KTJz");
        self.emit("\tstp\tx29, x30, [sp, #-16]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #-16]!");
        self.emit("\tmov\tx19, x0");
        self.emit("\tldr\tx0, [x19, #0]");
        self.emit("\tmov\tx1, #0");
        self.emit("\tbl\tpthread_join");
        self.emit("\tldr\tw0, [x19, #16]");
        self.emit("\tldp\tx19, x20, [sp], #16");
        self.emit("\tldp\tx29, x30, [sp], #16");
        self.emit("\tret");
        self.emit(".KTJz:");
        self.emit("\tmov\tw0, wzr");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_thread_alive");
        self.emit("kop_thread_alive:");
        self.emit("\tcbz\tx0, .KTAz");
        self.emit("\tadd\tx9, x0, #8");
        self.emit("\tldar\tw0, [x9]");
        self.emit("\teor\tw0, w0, #1");
        self.emit("\tret");
        self.emit(".KTAz:");
        self.emit("\tmov\tw0, wzr");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_thread_id");
        self.emit("kop_thread_id:");
        self.emit("\tcbz\tx0, .KTIz");
        self.emit("\tldr\tw0, [x0, #24]");
        self.emit("\tret");
        self.emit(".KTIz:");
        self.emit("\tmov\tw0, wzr");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_thread_self");
        self.emit("kop_thread_self:");
        self.tls_addr("x9");
        self.emit("\tldr\tw0, [x9, #40]");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_chan_new");
        self.emit("kop_chan_new:");
        self.emit("\tstp\tx29, x30, [sp, #-48]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #16]");
        self.emit("\tstp\tx21, x22, [sp, #32]");
        self.emit("\tmov\tx19, x0");
        self.emit("\tcmp\tx19, #1");
        self.emit("\tb.ge\t.LCNcap");
        self.emit("\tmov\tx19, #1");
        self.emit(".LCNcap:");
        self.emit("\tmov\tx0, #256");
        self.emit("\tbl\tmalloc");
        self.emit("\tcbz\tx0, .LCNfail");
        self.emit("\tmov\tx20, x0");
        self.emit("\tmov\tx0, x20");
        self.emit("\tmov\tx1, #0");
        self.emit("\tbl\tpthread_mutex_init");
        self.emit("\tadd\tx0, x20, #64");
        self.emit("\tmov\tx1, #0");
        self.emit("\tbl\tpthread_cond_init");
        self.emit("\tadd\tx0, x20, #128");
        self.emit("\tmov\tx1, #0");
        self.emit("\tbl\tpthread_cond_init");
        self.emit("\tmov\tx0, x19");
        self.emit("\tlsl\tx0, x0, #3");
        self.emit("\tbl\tmalloc");
        self.emit("\tcbz\tx0, .LCNfail");
        self.emit("\tstr\tx0, [x20, #192]");
        self.emit("\tstr\tx19, [x20, #200]");
        self.emit("\tstr\txzr, [x20, #208]");
        self.emit("\tstr\txzr, [x20, #216]");
        self.emit("\tstr\txzr, [x20, #224]");
        self.emit("\tstr\txzr, [x20, #232]");
        self.emit("\tmov\tx0, x20");
        self.emit("\tb\t.LCNdone");
        self.emit(".LCNfail:");
        self.emit("\tmov\tx0, #0");
        self.emit(".LCNdone:");
        self.emit("\tldp\tx21, x22, [sp, #32]");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #48");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_chan_send");
        self.emit("kop_chan_send:");
        self.emit("\tstp\tx29, x30, [sp, #-48]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #16]");
        self.emit("\tstp\tx21, x22, [sp, #32]");
        self.emit("\tmov\tx19, x0");
        self.emit("\tmov\tx20, x1");
        self.emit("\tmov\tx0, x19");
        self.emit("\tbl\tpthread_mutex_lock");
        self.emit(".LCSloop:");
        self.emit("\tldr\tx9, [x19, #232]");
        self.emit("\tcbnz\tx9, .LCSclosed");
        self.emit("\tldr\tx9, [x19, #224]");
        self.emit("\tldr\tx10, [x19, #200]");
        self.emit("\tcmp\tx9, x10");
        self.emit("\tb.lo\t.LCSstore");
        self.emit("\tadd\tx0, x19, #128");
        self.emit("\tmov\tx1, x19");
        self.emit("\tbl\tpthread_cond_wait");
        self.emit("\tb\t.LCSloop");
        self.emit(".LCSstore:");
        self.emit("\tldr\tx9, [x19, #216]");
        self.emit("\tldr\tx10, [x19, #192]");
        self.emit("\tstr\tx20, [x10, x9, lsl #3]");
        self.emit("\tadd\tx9, x9, #1");
        self.emit("\tldr\tx10, [x19, #200]");
        self.emit("\tcmp\tx9, x10");
        self.emit("\tb.lo\t.LCSnowrap");
        self.emit("\tmov\tx9, #0");
        self.emit(".LCSnowrap:");
        self.emit("\tstr\tx9, [x19, #216]");
        self.emit("\tldr\tx9, [x19, #224]");
        self.emit("\tadd\tx9, x9, #1");
        self.emit("\tstr\tx9, [x19, #224]");
        self.emit("\tadd\tx0, x19, #64");
        self.emit("\tbl\tpthread_cond_signal");
        self.emit("\tmov\tx0, x19");
        self.emit("\tbl\tpthread_mutex_unlock");
        self.emit("\tmov\tw0, #0");
        self.emit("\tb\t.LCSdone");
        self.emit(".LCSclosed:");
        self.emit("\tmov\tx0, x19");
        self.emit("\tbl\tpthread_mutex_unlock");
        self.emit("\tmov\tw0, #-1");
        self.emit(".LCSdone:");
        self.emit("\tldp\tx21, x22, [sp, #32]");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #48");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_chan_recv");
        self.emit("kop_chan_recv:");
        self.emit("\tstp\tx29, x30, [sp, #-32]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #16]");
        self.emit("\tmov\tx19, x0");
        self.emit("\tmov\tx0, x19");
        self.emit("\tbl\tpthread_mutex_lock");
        self.emit(".LCRloop:");
        self.emit("\tldr\tx9, [x19, #224]");
        self.emit("\tcbnz\tx9, .LCRpop");
        self.emit("\tldr\tx9, [x19, #232]");
        self.emit("\tcbnz\tx9, .LCRzero");
        self.emit("\tadd\tx0, x19, #64");
        self.emit("\tmov\tx1, x19");
        self.emit("\tbl\tpthread_cond_wait");
        self.emit("\tb\t.LCRloop");
        self.emit(".LCRpop:");
        self.emit("\tldr\tx9, [x19, #208]");
        self.emit("\tldr\tx10, [x19, #192]");
        self.emit("\tldr\tx20, [x10, x9, lsl #3]");
        self.emit("\tadd\tx9, x9, #1");
        self.emit("\tldr\tx10, [x19, #200]");
        self.emit("\tcmp\tx9, x10");
        self.emit("\tb.lo\t.LCRnowrap");
        self.emit("\tmov\tx9, #0");
        self.emit(".LCRnowrap:");
        self.emit("\tstr\tx9, [x19, #208]");
        self.emit("\tldr\tx9, [x19, #224]");
        self.emit("\tsub\tx9, x9, #1");
        self.emit("\tstr\tx9, [x19, #224]");
        self.emit("\tadd\tx0, x19, #128");
        self.emit("\tbl\tpthread_cond_signal");
        self.emit("\tmov\tx0, x19");
        self.emit("\tbl\tpthread_mutex_unlock");
        self.emit("\tmov\tx0, x20");
        self.emit("\tb\t.LCRdone");
        self.emit(".LCRzero:");
        self.emit("\tmov\tx0, x19");
        self.emit("\tbl\tpthread_mutex_unlock");
        self.emit("\tmov\tx0, #0");
        self.emit(".LCRdone:");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #32");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_chan_recv_ok");
        self.emit("kop_chan_recv_ok:");
        self.emit("\tstp\tx29, x30, [sp, #-64]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #16]");
        self.emit("\tstp\tx21, x22, [sp, #32]");
        self.emit("\tmov\tx19, x0");
        self.emit("\tmov\tx20, x1");
        self.emit("\tmov\tx21, #0");
        self.emit("\tmov\tx22, #0");
        self.emit("\tmov\tx0, x19");
        self.emit("\tbl\tpthread_mutex_lock");
        self.emit(".LCROloop:");
        self.emit("\tldr\tx9, [x19, #224]");
        self.emit("\tcbnz\tx9, .LCROpop");
        self.emit("\tldr\tx9, [x19, #232]");
        self.emit("\tcbnz\tx9, .LCROzero");
        self.emit("\tadd\tx0, x19, #64");
        self.emit("\tmov\tx1, x19");
        self.emit("\tbl\tpthread_cond_wait");
        self.emit("\tb\t.LCROloop");
        self.emit(".LCROpop:");
        self.emit("\tldr\tx9, [x19, #208]");
        self.emit("\tldr\tx10, [x19, #192]");
        self.emit("\tldr\tx21, [x10, x9, lsl #3]");
        self.emit("\tmov\tx22, #1");
        self.emit("\tadd\tx9, x9, #1");
        self.emit("\tldr\tx10, [x19, #200]");
        self.emit("\tcmp\tx9, x10");
        self.emit("\tb.lo\t.LCROnowrap");
        self.emit("\tmov\tx9, #0");
        self.emit(".LCROnowrap:");
        self.emit("\tstr\tx9, [x19, #208]");
        self.emit("\tldr\tx9, [x19, #224]");
        self.emit("\tsub\tx9, x9, #1");
        self.emit("\tstr\tx9, [x19, #224]");
        self.emit("\tadd\tx0, x19, #128");
        self.emit("\tbl\tpthread_cond_signal");
        self.emit("\tb\t.LCROunlock");
        self.emit(".LCROzero:");
        self.emit("\tmov\tx21, #0");
        self.emit("\tmov\tx22, #0");
        self.emit(".LCROunlock:");
        self.emit("\tmov\tx0, x19");
        self.emit("\tbl\tpthread_mutex_unlock");
        self.emit("\tcbz\tx20, .LCROdone");
        self.emit("\tstr\tx22, [x20, #8]");
        self.emit(".LCROdone:");
        self.emit("\tmov\tx0, x21");
        self.emit("\tldp\tx21, x22, [sp, #32]");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #64");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_chan_close");
        self.emit("kop_chan_close:");
        self.emit("\tstp\tx29, x30, [sp, #-32]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #16]");
        self.emit("\tmov\tx19, x0");
        self.emit("\tmov\tx0, x19");
        self.emit("\tbl\tpthread_mutex_lock");
        self.emit("\tmov\tx9, #1");
        self.emit("\tstr\tx9, [x19, #232]");
        self.emit("\tadd\tx0, x19, #64");
        self.emit("\tbl\tpthread_cond_broadcast");
        self.emit("\tadd\tx0, x19, #128");
        self.emit("\tbl\tpthread_cond_broadcast");
        self.emit("\tmov\tx0, x19");
        self.emit("\tbl\tpthread_mutex_unlock");
        self.emit("\tmov\tw0, #0");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #32");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_chan_len");
        self.emit("kop_chan_len:");
        self.emit("\tstp\tx29, x30, [sp, #-32]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #16]");
        self.emit("\tmov\tx19, x0");
        self.emit("\tmov\tx0, x19");
        self.emit("\tbl\tpthread_mutex_lock");
        self.emit("\tldr\tx20, [x19, #224]");
        self.emit("\tmov\tx0, x19");
        self.emit("\tbl\tpthread_mutex_unlock");
        self.emit("\tmov\tw0, w20");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #32");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_chan_closed");
        self.emit("kop_chan_closed:");
        self.emit("\tldr\tw0, [x0, #232]");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_mutex_new");
        self.emit("kop_mutex_new:");
        self.emit("\tstp\tx29, x30, [sp, #-32]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tstp\tx19, x20, [sp, #16]");
        self.emit("\tmov\tx0, #64");
        self.emit("\tbl\tmalloc");
        self.emit("\tcbz\tx0, .LMNfail");
        self.emit("\tmov\tx19, x0");
        self.emit("\tmov\tx0, x19");
        self.emit("\tmov\tx1, #0");
        self.emit("\tbl\tpthread_mutex_init");
        self.emit("\tmov\tx0, x19");
        self.emit("\tb\t.LMNdone");
        self.emit(".LMNfail:");
        self.emit("\tmov\tx0, #0");
        self.emit(".LMNdone:");
        self.emit("\tldp\tx19, x20, [sp, #16]");
        self.emit("\tldp\tx29, x30, [sp], #32");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_mutex_lock");
        self.emit("kop_mutex_lock:");
        self.emit("\tstp\tx29, x30, [sp, #-16]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tbl\tpthread_mutex_lock");
        self.emit("\tmov\tw0, #0");
        self.emit("\tldp\tx29, x30, [sp], #16");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_mutex_unlock");
        self.emit("kop_mutex_unlock:");
        self.emit("\tstp\tx29, x30, [sp, #-16]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tbl\tpthread_mutex_unlock");
        self.emit("\tmov\tw0, #0");
        self.emit("\tldp\tx29, x30, [sp], #16");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_mutex_trylock");
        self.emit("kop_mutex_trylock:");
        self.emit("\tstp\tx29, x30, [sp, #-16]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tbl\tpthread_mutex_trylock");
        self.emit("\tcmp\tw0, #0");
        self.emit("\tcset\tw0, eq");
        self.emit("\tldp\tx29, x30, [sp], #16");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_str_from_cstr");
        self.emit("kop_str_from_cstr:");
        self.emit("\tstp\tx29, x30, [sp, #-16]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tmov\tx9, x0");
        self.emit("\tmov\tw2, #0");
        self.emit(".LSCa:");
        self.emit("\tldrb\tw1, [x9, x2]");
        self.emit("\tcbz\tw1, .LSCb");
        self.emit("\tadd\tw2, w2, #1");
        self.emit("\tb\t.LSCa");
        self.emit(".LSCb:");
        self.emit("\tstp\tx9, x2, [sp, #-16]!");
        self.emit("\tsxtw\tx10, w2");
        self.emit("\tadd\tx11, x10, #7");
        self.emit("\tlsr\tx11, x11, #3");
        self.emit("\tlsl\tx0, x11, #3");
        self.emit("\tadd\tx0, x0, #8");
        self.emit("\tbl\tkopalloc");
        self.emit("\tldp\tx9, x2, [sp], #16");
        self.emit("\tsxtw\tx10, w2");
        self.emit("\tadd\tx11, x10, #7");
        self.emit("\tlsr\tx11, x11, #3");
        self.emit("\tmov\tx12, #0");
        self.emit("\tadd\tx13, x0, #8");
        self.emit(".LSCz:");
        self.emit("\tcmp\tx12, x11");
        self.emit("\tb.hs\t.LSCw");
        self.emit("\tstr\txzr, [x13, x12, lsl #3]");
        self.emit("\tadd\tx12, x12, #1");
        self.emit("\tb\t.LSCz");
        self.emit(".LSCw:");
        self.emit("\tstr\tx10, [x0]");
        self.emit("\tmov\tx12, #0");
        self.emit(".LSCc:");
        self.emit("\tcmp\tx12, x10");
        self.emit("\tb.hs\t.LSCd");
        self.emit("\tldrb\tw1, [x9, x12]");
        self.emit("\tand\tx13, x12, #7");
        self.emit("\tlsl\tx13, x13, #3");
        self.emit("\tlsr\tx14, x12, #3");
        self.emit("\tlsl\tx14, x14, #3");
        self.emit("\tadd\tx14, x14, #8");
        self.emit("\tldr\tx15, [x0, x14]");
        self.emit("\tlsl\tx16, x1, x13");
        self.emit("\torr\tx15, x15, x16");
        self.emit("\tstr\tx15, [x0, x14]");
        self.emit("\tadd\tx12, x12, #1");
        self.emit("\tb\t.LSCc");
        self.emit(".LSCd:");
        self.emit("\tldp\tx29, x30, [sp], #16");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_mkstr");
        self.emit("kop_mkstr:");
        self.emit("\tstp\tx29, x30, [sp, #-16]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tmov\tx9, x0");
        self.emit("\tldr\tx10, [x9]");
        self.emit("\tadd\tx11, x10, #7");
        self.emit("\tlsr\tx11, x11, #3");
        self.emit("\tlsl\tx0, x11, #3");
        self.emit("\tadd\tx0, x0, #8");
        self.emit("\tbl\tkopalloc");
        self.emit("\tmov\tx12, #0");
        self.emit("\tadd\tx14, x0, #8");
        self.emit(".LMKz:");
        self.emit("\tcmp\tx12, x11");
        self.emit("\tb.hs\t.LMKw");
        self.emit("\tstr\txzr, [x14, x12, lsl #3]");
        self.emit("\tadd\tx12, x12, #1");
        self.emit("\tb\t.LMKz");
        self.emit(".LMKw:");
        self.emit("\tstr\tx10, [x0]");
        self.emit("\tmov\tx13, #0");
        self.emit(".LMKl:");
        self.emit("\tcmp\tx13, x10");
        self.emit("\tb.hs\t.LMKd");
        self.emit("\tadd\tx14, x9, #8");
        self.emit("\tldr\tx14, [x14, x13, lsl #3]");
        self.emit("\tcmp\tx14, #255");
        self.emit_trap("ls", ".Kbnd");
        self.emit("\tand\tx15, x13, #7");
        self.emit("\tlsl\tx15, x15, #3");
        self.emit("\tlsl\tx14, x14, x15");
        self.emit("\tlsr\tx16, x13, #3");
        self.emit("\tlsl\tx16, x16, #3");
        self.emit("\tadd\tx16, x16, #8");
        self.emit("\tldr\tx17, [x0, x16]");
        self.emit("\torr\tx17, x17, x14");
        self.emit("\tstr\tx17, [x0, x16]");
        self.emit("\tadd\tx13, x13, #1");
        self.emit("\tb\t.LMKl");
        self.emit(".LMKd:");
        self.emit("\tldp\tx29, x30, [sp], #16");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_strbytes");
        self.emit("kop_strbytes:");
        self.emit("\tstp\tx29, x30, [sp, #-16]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tmov\tx9, x0");
        self.emit("\tldr\tx10, [x9]");
        self.emit("\tlsl\tx0, x10, #3");
        self.emit("\tadd\tx0, x0, #8");
        self.emit("\tbl\tkopalloc");
        self.emit("\tstr\tx10, [x0]");
        self.emit("\tmov\tx11, #0");
        self.emit(".LSB1:");
        self.emit("\tcmp\tx11, x10");
        self.emit("\tb.hs\t.LSB2");
        self.emit("\tlsr\tx13, x11, #3");
        self.emit("\tlsl\tx13, x13, #3");
        self.emit("\tadd\tx13, x13, #8");
        self.emit("\tldr\tx14, [x9, x13]");
        self.emit("\tand\tx15, x11, #7");
        self.emit("\tlsl\tx15, x15, #3");
        self.emit("\tlsr\tx14, x14, x15");
        self.emit("\tand\tx14, x14, #0xff");
        self.emit("\tlsl\tx16, x11, #3");
        self.emit("\tadd\tx16, x16, #8");
        self.emit("\tstr\tx14, [x0, x16]");
        self.emit("\tadd\tx11, x11, #1");
        self.emit("\tb\t.LSB1");
        self.emit(".LSB2:");
        self.emit("\tldp\tx29, x30, [sp], #16");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_cat_packed");
        self.emit("kop_cat_packed:");
        self.emit("\tstp\tx29, x30, [sp, #-16]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tmov\tx9, x0");
        self.emit("\tmov\tx10, x1");
        self.emit("\tldr\tx11, [x9]");
        self.emit("\tldr\tx12, [x10]");
        self.emit("\tadd\tx13, x11, x12");
        self.emit("\tadd\tx14, x13, #7");
        self.emit("\tlsr\tx14, x14, #3");
        self.emit("\tstp\tx9, x10, [sp, #-16]!");
        self.emit("\tstp\tx11, x12, [sp, #-16]!");
        self.emit("\tlsl\tx0, x14, #3");
        self.emit("\tadd\tx0, x0, #8");
        self.emit("\tbl\tkopalloc");
        self.emit("\tldp\tx11, x12, [sp], #16");
        self.emit("\tldp\tx9, x10, [sp], #16");
        self.emit("\tmov\tx15, #0");
        self.emit("\tadd\tx1, x0, #8");
        self.emit(".LCz:");
        self.emit("\tcmp\tx15, x14");
        self.emit("\tb.hs\t.LCw");
        self.emit("\tstr\txzr, [x1, x15, lsl #3]");
        self.emit("\tadd\tx15, x15, #1");
        self.emit("\tb\t.LCz");
        self.emit(".LCw:");
        self.emit("\tstr\tx13, [x0]");
        self.emit("\tmov\tx15, #0");
        self.emit(".LCa:");
        self.emit("\tcmp\tx15, x11");
        self.emit("\tb.hs\t.LCb");
        self.emit("\tlsr\tx16, x15, #3");
        self.emit("\tlsl\tx16, x16, #3");
        self.emit("\tadd\tx16, x16, #8");
        self.emit("\tldr\tx17, [x9, x16]");
        self.emit("\tand\tx1, x15, #7");
        self.emit("\tlsl\tx1, x1, #3");
        self.emit("\tlsr\tx17, x17, x1");
        self.emit("\tand\tx17, x17, #0xff");
        self.emit("\tlsr\tx2, x15, #3");
        self.emit("\tlsl\tx2, x2, #3");
        self.emit("\tadd\tx2, x2, #8");
        self.emit("\tldr\tx3, [x0, x2]");
        self.emit("\tand\tx1, x15, #7");
        self.emit("\tlsl\tx1, x1, #3");
        self.emit("\tlsl\tx17, x17, x1");
        self.emit("\torr\tx3, x3, x17");
        self.emit("\tstr\tx3, [x0, x2]");
        self.emit("\tadd\tx15, x15, #1");
        self.emit("\tb\t.LCa");
        self.emit(".LCb:");
        self.emit("\tmov\tx15, #0");
        self.emit(".LCc:");
        self.emit("\tcmp\tx15, x12");
        self.emit("\tb.hs\t.LCd");
        self.emit("\tlsr\tx16, x15, #3");
        self.emit("\tlsl\tx16, x16, #3");
        self.emit("\tadd\tx16, x16, #8");
        self.emit("\tldr\tx17, [x10, x16]");
        self.emit("\tand\tx1, x15, #7");
        self.emit("\tlsl\tx1, x1, #3");
        self.emit("\tlsr\tx17, x17, x1");
        self.emit("\tand\tx17, x17, #0xff");
        self.emit("\tadd\tx5, x15, x11");
        self.emit("\tlsr\tx2, x5, #3");
        self.emit("\tlsl\tx2, x2, #3");
        self.emit("\tadd\tx2, x2, #8");
        self.emit("\tldr\tx3, [x0, x2]");
        self.emit("\tand\tx1, x5, #7");
        self.emit("\tlsl\tx1, x1, #3");
        self.emit("\tlsl\tx17, x17, x1");
        self.emit("\torr\tx3, x3, x17");
        self.emit("\tstr\tx3, [x0, x2]");
        self.emit("\tadd\tx15, x15, #1");
        self.emit("\tb\t.LCc");
        self.emit(".LCd:");
        self.emit("\tldp\tx29, x30, [sp], #16");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_sequal_packed");
        self.emit("kop_sequal_packed:");
        self.emit("\tstp\tx29, x30, [sp, #-16]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tldr\tx9, [x0]");
        self.emit("\tldr\tx10, [x1]");
        self.emit("\tcmp\tx9, x10");
        self.emit("\tb.ne\t.LSQn");
        self.emit("\tmov\tx11, #0");
        self.emit(".LSQ1:");
        self.emit("\tcmp\tx11, x9");
        self.emit("\tb.hs\t.LSQy");
        self.emit("\tlsr\tx12, x11, #3");
        self.emit("\tlsl\tx12, x12, #3");
        self.emit("\tadd\tx12, x12, #8");
        self.emit("\tldr\tx13, [x0, x12]");
        self.emit("\tand\tx14, x11, #7");
        self.emit("\tlsl\tx14, x14, #3");
        self.emit("\tlsr\tx13, x13, x14");
        self.emit("\tand\tx13, x13, #0xff");
        self.emit("\tldr\tx15, [x1, x12]");
        self.emit("\tlsr\tx15, x15, x14");
        self.emit("\tand\tx15, x15, #0xff");
        self.emit("\tcmp\tx13, x15");
        self.emit("\tb.ne\t.LSQn");
        self.emit("\tadd\tx11, x11, #1");
        self.emit("\tb\t.LSQ1");
        self.emit(".LSQy:");
        self.emit("\tmov\tw0, #1");
        self.emit("\tb\t.LSQd");
        self.emit(".LSQn:");
        self.emit("\tmov\tw0, #0");
        self.emit(".LSQd:");
        self.emit("\tldp\tx29, x30, [sp], #16");
        self.emit("\tret");

        self.emit("\t.section .tbss,\"awT\",@nobits");
        self.emit("\t.balign 64");
        self.emit("kop_tls: .zero 64");
        self.emit("\t.section .data");
        self.emit("\t.align 3");
        self.emit("kop_thread_next: .quad 2");
        self.emit("kop_argc: .quad 0");
        self.emit("kop_argv: .quad 0");
        self.emit(".comm kop_iobuf, 4096, 32");

        self.emit("\t.section .rodata");
        self.emit(".Lfmt_i: .asciz \"%d\"");
        self.emit(".Lfmt_in: .asciz \"%d\\n\"");
        self.emit(".Lfmt_c: .asciz \": \"");
        self.emit(".Lfmt_s: .asciz \"%s\"");
        self.emit(".Lmsg_lam: .asciz \"kopi: jumlah argumen lambda tidak cocok\\n\"");
        self.emit(
            ".Lmsg_exc: .asciz \"kopi: exception tidak tertangkap (throw tanpa try/catch)\\n\"",
        );
        self.emit(
            ".Lmsg_arr: .asciz \"kopi: array tidak valid (indeks/ukuran salah) — periksa indeks 0..panjang-1\\n\"",
        );
        self.emit(".Lmsg_bnd: .asciz \"kopi: byte mkstr di luar 0..255\\n\"");
        self.emit(
            ".Lmsg_oom: .asciz \"kopi: arena malloc habis — batas %ld MB terlampaui (naikkan malloc<...> atau pakai malloc{} otomatis)\\n\"",
        );
        self.emit(
            ".Lmsg_oom_kb: .asciz \"kopi: arena malloc habis — batas %ld KB terlampaui (naikkan malloc<...> atau pakai malloc{} otomatis)\\n\"",
        );
        self.emit(
            ".Lmsg_oom_auto: .asciz \"kopi: arena malloc habis — batas otomatis 4096 MB terlampaui (pakai malloc<N> untuk batas lain)\\n\"",
        );
        self.emit(
            ".Lmsg_oom_auto_fail: .asciz \"kopi: gagal menyediakan arena malloc otomatis 4096 MB (coba malloc<N> lebih kecil)\\n\"",
        );
        self.emit(".Lempty_str: .asciz \"\"");
        self.emit(".Lstty_raw: .asciz \"stty raw -echo 2>/dev/null\"");
        self.emit(".Lstty_sane: .asciz \"stty sane 2>/dev/null\"");
        self.emit(".Lfmt_sn: .asciz \"%s\\n\"");
        self.emit(".Lfmt_ld: .asciz \"%ld\"");
        self.emit(".Lfmt_ldn: .asciz \"%ld\\n\"");
        self.emit(".Lfmt_lu: .asciz \"%lu\"");
        self.emit(".Lfmt_lun: .asciz \"%lu\\n\"");
        self.emit(".Lfmt_u: .asciz \"%u\"");
        self.emit(".Lfmt_un: .asciz \"%u\\n\"");
        self.emit(".Lfmt_g: .asciz \"%.15g\"");
        self.emit(".Lfmt_gn: .asciz \"%.15g\\n\"");
        self.emit(".Lfmt_gf: .asciz \"%.9g\"");
        self.emit(".Lfmt_gfn: .asciz \"%.9g\\n\"");

        let pool: Vec<String> = self.prog.cpool.clone();
        for (i, text) in pool.iter().enumerate() {
            let esc = asm_escape(text);
            self.emit(&format!("cpool{}:", i));
            self.emit(&format!("\t.asciz \"{}\"", esc));
        }
    }

    fn run(&mut self) {
        self.nlab = 0;
        self.emit(".arch armv8-a");
        self.emit(".text");

        let methods: Vec<MethodRef> = self.prog.methods.clone();
        for m in &methods {
            let mb = m.borrow();
            self.emit(&format!("{}__{}:", mb.cls, mb.name));
            let nslots = i64::from(mb.nlocals);
            let tdepth = try_depth_max(mb.body.as_deref());
            let framew = ((nslots * 8 + 15) / 16) * 16 + 128 * i64::from(tdepth);
            if nslots > 510 {
                die(format!(
                    "metode {}.{}: terlalu banyak local untuk backend a64",
                    mb.cls, mb.name
                ));
            }
            self.framew_cur = framew;
            self.emit("\tstp\tx29, x30, [sp, #-16]!");
            self.emit("\tmov\tx29, sp");
            if framew > 0 {
                if framew <= 4095 {
                    self.emit(&format!("\tsub\tsp, sp, #{}", framew));
                } else {
                    self.emit_imm64("x9", framew as u64);
                    self.emit("\tsub\tsp, sp, x9");
                }
            }
            self.loc_nreg = if tdepth != 0 {
                0
            } else {
                (nslots.min(8)) as i32
            };
            for i in 0..8 {
                self.loc_reg[i] = if i < self.loc_nreg as usize {
                    19 + i as i32
                } else {
                    -1
                };
            }
            let mut i = 0usize;
            while i < self.loc_nreg as usize {
                if i + 1 < self.loc_nreg as usize {
                    self.emit(&format!(
                        "\tstp\tx{}, x{}, [sp, #-16]!",
                        19 + i,
                        19 + i + 1
                    ));
                } else {
                    self.emit(&format!("\tstr\tx{}, [sp, #-16]!", 19 + i));
                }
                i += 2;
            }
            for (i, p) in mb.params.iter().enumerate() {
                if (i as i32) < self.loc_nreg {
                    if is64ty(p.ty) {
                        self.emit(&format!("\tmov\tx{}, x{}", 19 + i, i));
                    } else {
                        self.emit(&format!("\tmov\tw{}, w{}", 19 + i, i));
                    }
                } else if is64ty(p.ty) {
                    self.emit(&format!("\tstr\tx{}, [x29, #-{}]", i, (i + 1) * 8));
                } else {
                    self.emit(&format!("\tstr\tw{}, [x29, #-{}]", i, (i + 1) * 8));
                }
            }
            self.brk_sp = 0;
            self.rg_sp = 0;
            self.try_sp = 0;
            self.cur_ret_label = self.newlab();
            self.gen_stmts(&mb, mb.body.as_deref());
            self.emit("\tmov\tw0, wzr");
            self.emit(&format!(".Lret{}:", self.cur_ret_label));
            {
                let mut i = self.loc_nreg - 1;
                if i >= 0 && (i % 2) == 0 {
                    self.emit(&format!("\tldr\tx{}, [sp], #16", 19 + i));
                    i -= 1;
                }
                while i >= 1 {
                    self.emit(&format!("\tldp\tx{}, x{}, [sp], #16", 19 + i - 1, 19 + i));
                    i -= 2;
                }
            }
            self.emit("\tmov\tsp, x29");
            self.emit("\tldp\tx29, x30, [sp], #16");
            self.emit("\tret");
        }

        let mut entry = self.prog.methods.first().cloned();
        for m in &self.prog.methods {
            if m.borrow().index == self.prog.mainidx {
                entry = Some(m.clone());
            }
        }
        let entry = match entry {
            Some(e) => e,
            None => die("gen_a64: tidak ada metode"),
        };
        let (ecls, ename) = {
            let b = entry.borrow();
            (b.cls.clone(), b.name.clone())
        };
        self.emit("\t.globl main");
        self.emit("main:");
        self.emit("\tstp\tx29, x30, [sp, #-16]!");
        self.emit("\tmov\tx29, sp");
        self.emit("\tsub\tw10, w0, #1");
        self.emit("\tcmp\tw10, #0");
        self.emit("\tb.ge\t.LARGok");
        self.emit("\tmov\tw10, wzr");
        self.emit(".LARGok:");
        self.emit("\tadrp\tx9, kop_argc");
        self.emit("\tadd\tx9, x9, :lo12:kop_argc");
        self.emit("\tstr\tw10, [x9]");
        self.emit("\tadrp\tx9, kop_argv");
        self.emit("\tadd\tx9, x9, :lo12:kop_argv");
        self.emit("\tadd\tx11, x1, #8");
        self.emit("\tstr\tx11, [x9]");
        self.emit("\tbl\tkop_arena_init_main");
        self.emit("\tmov\tw0, wzr");
        self.emit(&format!("\tbl\t{}__{}", ecls, ename));
        self.emit("\tmov\tw0, wzr");
        self.emit("\tmov\tsp, x29");
        self.emit("\tldp\tx29, x30, [sp], #16");
        self.emit("\tret");

        self.gen_a64_runtime();
    }
}

/// Escape a string for a GAS `.asciz` directive.
fn asm_escape(text: &str) -> String {
    let cap = text.len() * 2 + 8;
    let mut out: Vec<u8> = Vec::with_capacity(cap);
    for &c in text.as_bytes() {
        if out.len() + 2 >= cap {
            break;
        }
        match c {
            b'"' | b'\\' => {
                out.push(b'\\');
                out.push(c);
            }
            b'\n' => {
                out.push(b'\\');
                out.push(b'n');
            }
            b'\r' => {
                out.push(b'\\');
                out.push(b'r');
            }
            0 => {
                out.push(b'\\');
                out.push(b'0');
            }
            b'\t' => {
                out.push(b'\\');
                out.push(b't');
            }
            _ => out.push(c),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Emits aarch64 assembly for `prog` into `outpath`.
pub fn gen_a64(prog: &Prog, outpath: &str) {
    let mut g = GenA64::new(prog);
    g.run();
    if let Err(err) = std::fs::write(outpath, g.out.as_bytes()) {
        let _ = err;
        die(format!("tidak bisa menulis {outpath}"));
    }
}
