//! x86-64 assembly backend — port of `src/gen_x64.c`, `src/gen_x64_expr.inc`
//! and `src/gen_x64_rt.inc`.
//!
//! The emitter is a straight transcription of the C code so the generated
//! assembly stays byte-identical with `bin/kopicc -t x64`.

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

use crate::ast::{ex, st, Method, Node, Prog};
use crate::diag::die;
use crate::ty::*;

/// 32-bit argument registers (`reg32` in C).
const REG32: [&str; 6] = ["edi", "esi", "edx", "ecx", "r8d", "r9d"];
/// 64-bit argument registers (`reg64` in C).
const REG64: [&str; 6] = ["rdi", "rsi", "rdx", "rcx", "r8", "r9"];

/// 32-bit int/bool vs 64-bit (pointer / numeric / float bits).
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

fn ximax(a: i32, b: i32) -> i32 {
    if a > b { a } else { b }
}

fn try_depth1(s: Option<&Node>) -> i32 {
    let Some(s) = s else { return 0 };
    match s.kind {
        st::TRY => {
            1 + ximax(
                try_depth_max(s.b.as_deref()),
                try_depth_max(s.d.as_deref()),
            )
        }
        st::IF => ximax(
            try_depth_max(s.b.as_deref()),
            try_depth_max(s.c.as_deref()),
        ),
        st::WHILE | st::DO => try_depth_max(s.b.as_deref()),
        st::FOR => ximax(
            ximax(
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
        mx = ximax(mx, try_depth1(Some(n)));
        cur = n.next.as_deref();
    }
    mx
}

/// C `asm_escape`: backslash-escapes `s` into `dst`, at most `cap` bytes.
fn asm_escape(s: &str, cap: usize) -> Vec<u8> {
    let mut dst = Vec::new();
    let mut j = 0usize;
    for &c in s.as_bytes() {
        if c == 0 || j + 2 >= cap {
            break;
        }
        match c {
            b'"' | b'\\' => {
                dst.push(b'\\');
                dst.push(c);
                j += 2;
            }
            b'\n' => {
                dst.extend_from_slice(b"\\n");
                j += 2;
            }
            b'\r' => {
                dst.extend_from_slice(b"\\r");
                j += 2;
            }
            b'\t' => {
                dst.extend_from_slice(b"\\t");
                j += 2;
            }
            _ => {
                dst.push(c);
                j += 1;
            }
        }
    }
    dst
}

/// Backend state: the C file's statics plus the emission buffer.
struct GenX64<'a> {
    prog: &'a Prog,
    out: String,
    nlab: i32,
    /// Label `EX_NET` unik per kemunculan.
    netlbl: i32,
    /// Label zero-init array unik.
    arrlbl: i32,
    /// Parity stack: 1 saat rsp%16==8, 0 saat rsp%16==0.
    par: i32,
    brk_lab: [i32; 64],
    cont_lab: [i32; 64],
    brk_sp: i32,
    /// Slot penanda arena aktif + rg_sp saat loop masuk.
    rg_slot: [i32; 64],
    rg_sp: i32,
    loop_rg: [i32; 64],
    try_sp: i32,
    try_slot: [i32; 64],
    loop_try: [i32; 64],
    framew_cur: i64,
    cur_ret_label: i32,
}

impl<'a> GenX64<'a> {
    fn new(prog: &'a Prog) -> Self {
        Self {
            prog,
            out: String::new(),
            nlab: 0,
            netlbl: 0,
            arrlbl: 0,
            par: 0,
            brk_lab: [0; 64],
            cont_lab: [0; 64],
            brk_sp: 0,
            rg_slot: [0; 64],
            rg_sp: 0,
            loop_rg: [0; 64],
            try_sp: 0,
            try_slot: [0; 64],
            loop_try: [0; 64],
            framew_cur: 0,
            cur_ret_label: 0,
        }
    }

    fn emit(&mut self, line: &str) {
        self.out.push_str(line);
        self.out.push('\n');
    }

    fn spush(&mut self) {
        self.emit("\tpushq %rax");
        self.par ^= 1;
    }

    fn spop(&mut self, r: &str) {
        self.emit(&format!("\tpopq %{r}"));
        self.par ^= 1;
    }

    /// rax kanonik: int sign-extended; bool zero; uint* zero; float bits low32.
    fn widen_ty(&mut self, t: u8) {
        if t == T_INT {
            self.emit("\tmovslq %eax, %rax");
        } else if t == T_BOOL {
            self.emit("\tmovl %eax, %eax");
        }
    }

    fn norm_ty(&mut self, t: u8) {
        match t {
            T_INT => self.emit("\tmovslq %eax, %rax"),
            T_UINT32 => self.emit("\tmovl %eax, %eax"),
            T_UINT16 => self.emit("\tmovzwl %ax, %eax"),
            T_UINT8 => self.emit("\tmovzbl %al, %eax"),
            T_BYTE => self.emit("\tmovsbq %al, %rax"),
            T_SHORT => self.emit("\tmovswq %ax, %rax"),
            T_BOOL => self.emit("\tandl $1, %eax"),
            _ => {}
        }
    }

    /// Konversi kanonik rax dari `from` ke `to`.
    fn conv_ty(&mut self, from: u8, to: u8) {
        if from == to {
            return;
        }
        if ty_is_float(to) {
            if ty_is_float(from) {
                if from == T_FLOAT && to == T_DOUBLE {
                    self.emit("\tmovd %eax, %xmm0");
                    self.emit("\tcvtss2sd %xmm0, %xmm0");
                    self.emit("\tmovq %xmm0, %rax");
                } else if from == T_DOUBLE && to == T_FLOAT {
                    self.emit("\tmovq %rax, %xmm0");
                    self.emit("\tcvtsd2ss %xmm0, %xmm0");
                    self.emit("\tmovd %xmm0, %eax");
                }
                return;
            }
            let uns = ty_is_uint(from);
            if !uns {
                if ty_width(from) == 64 {
                    self.emit(&format!(
                        "\t{} %rax, %xmm0",
                        if to == T_FLOAT { "cvtsi2ssq" } else { "cvtsi2sdq" }
                    ));
                } else {
                    self.emit(&format!(
                        "\t{} %eax, %xmm0",
                        if to == T_FLOAT { "cvtsi2ssl" } else { "cvtsi2sdl" }
                    ));
                }
                if to == T_FLOAT {
                    self.emit("\tmovd %xmm0, %eax");
                } else {
                    self.emit("\tmovq %xmm0, %rax");
                }
                return;
            }
            // unsigned: uint8/16/32 selalu < 2^31 → jalur signed aman;
            // uint64 >= 2^63 ditangani dengan trik (v>>1)|(v&1) lalu ×2
            if from == T_UINT64 {
                let l1 = self.nlab;
                self.nlab += 1;
                let l2 = self.nlab;
                self.nlab += 1;
                self.emit("\ttestq %rax, %rax");
                self.emit(&format!("\tjs .L{}", l1));
                self.emit(&format!(
                    "\t{} %rax, %xmm0",
                    if to == T_FLOAT { "cvtsi2ssq" } else { "cvtsi2sdq" }
                ));
                self.emit(&format!("\tjmp .L{}", l2));
                self.emit(&format!(".L{}:", l1));
                self.emit("\tmovq %rax, %rcx");
                self.emit("\tshrq $1, %rcx");
                self.emit("\tandl $1, %eax");
                self.emit("\torq %rax, %rcx");
                self.emit(&format!(
                    "\t{} %rcx, %xmm0",
                    if to == T_FLOAT { "cvtsi2ssq" } else { "cvtsi2sdq" }
                ));
                if to == T_FLOAT {
                    self.emit("\taddss %xmm0, %xmm0");
                } else {
                    self.emit("\taddsd %xmm0, %xmm0");
                }
                self.emit(&format!(".L{}:", l2));
            } else {
                // uint8/16/32 kanonik zero-extended → konversi 64-bit signed aman
                self.emit(&format!(
                    "\t{} %rax, %xmm0",
                    if to == T_FLOAT { "cvtsi2ssq" } else { "cvtsi2sdq" }
                ));
            }
            if to == T_FLOAT {
                self.emit("\tmovd %xmm0, %eax");
            } else {
                self.emit("\tmovq %xmm0, %rax");
            }
            return;
        }
        if ty_is_float(from) {
            if from == T_FLOAT {
                self.emit("\tmovd %eax, %xmm0");
            } else {
                self.emit("\tmovq %rax, %xmm0");
            }
            if ty_width(to) == 64 {
                self.emit(&format!(
                    "\t{} %xmm0, %rax",
                    if from == T_FLOAT { "cvttss2siq" } else { "cvttsd2siq" }
                ));
            } else {
                self.emit(&format!(
                    "\t{} %xmm0, %eax",
                    if from == T_FLOAT { "cvttss2sil" } else { "cvttsd2sil" }
                ));
            }
            self.norm_ty(to);
            return;
        }
        match to {
            T_INT => self.emit("\tmovslq %eax, %rax"),
            T_UINT32 => self.emit("\tmovl %eax, %eax"),
            T_UINT16 => self.emit("\tmovzwl %ax, %eax"),
            T_UINT8 => self.emit("\tmovzbl %al, %eax"),
            T_BYTE => self.emit("\tmovsbq %al, %rax"),
            T_SHORT => self.emit("\tmovswq %ax, %rax"),
            T_LONG | T_UINT64 => {}
            _ => {}
        }
    }

    /// Pak byte array (pointer di r10) ke kop_iobuf + base; panjang di r11.
    fn pack_path_bytes_x64(&mut self, ln: i32, tag: char, base: i64) {
        self.emit("\tleaq kop_iobuf(%rip), %rbx");
        if base != 0 {
            self.emit(&format!("\taddq ${}, %rbx", base));
        }
        self.emit("\tmovl (%r10), %r11d");
        self.emit(&format!("\tcmpl ${}, %r11d", 4000 - base));
        self.emit(&format!("\tjle .LPKX{}{}a", ln, tag));
        self.emit(&format!("\tmovl ${}, %r11d", 4000 - base));
        self.emit(&format!(".LPKX{}{}a:", ln, tag));
        self.emit("\txorl %ecx, %ecx");
        self.emit(&format!(".LPKX{}{}b:", ln, tag));
        self.emit("\tcmpl %r11d, %ecx");
        self.emit(&format!("\tjge .LPKX{}{}c", ln, tag));
        self.emit("\tmovl %ecx, %eax");
        self.emit("\tshlq $3, %rax");
        self.emit("\tmovq 8(%r10,%rax), %rdx");
        self.emit("\tmovb %dl, (%rbx,%rcx)");
        self.emit("\tincl %ecx");
        self.emit(&format!("\tjmp .LPKX{}{}b", ln, tag));
        self.emit(&format!(".LPKX{}{}c:", ln, tag));
    }

    /// v1.21: masuk arena blok — alokasi arena baru, simpan handle.
    fn emit_region_enter(&mut self, slot: i32, bytes: i64) {
        self.emit(&format!("\tmovabsq\t${}, %rdi", bytes));
        self.emit("\tcall\tkop_arena_enter");
        self.emit(&format!(
            "\tmovq\t%rax, -{}(%rbp)",
            (i64::from(slot) + 1) * 8
        ));
    }

    /// Keluar arena blok — bebas arena dalam, pulihkan arena luar (rax aman).
    fn emit_region_leave(&mut self, slot: i32) {
        self.emit(&format!(
            "\tmovq\t-{}(%rbp), %rdi",
            (i64::from(slot) + 1) * 8
        ));
        self.emit("\tcall\tkop_arena_leave");
    }

    fn emit_loop_exit_resets(&mut self) {
        let base = if self.brk_sp > 0 {
            self.loop_rg[(self.brk_sp - 1) as usize]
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

    fn emit_try_pop_to(&mut self, base: i32) {
        let mut i = self.try_sp - 1;
        while i >= base {
            self.emit("\tleaq kop_exc_top(%rip), %r9");
            self.emit(&format!(
                "\tmovq -{}(%rbp), %r10",
                self.try_slot[i as usize]
            ));
            self.emit("\tmovq %r10, (%r9)");
            i -= 1;
        }
    }

    fn gen_stmt(&mut self, m: &Method, s: &Node) {
        match s.kind {
            st::VAR | st::ASSIGN => {
                let a = s.a.as_ref().unwrap();
                self.gen_expr(m, a);
                self.widen_ty(a.dty);
                self.conv_ty(a.dty, s.dty);
                let off = (s.ival + 1) * 8;
                if is64ty(s.dty) {
                    self.emit(&format!("\tmovq %rax, -{}(%rbp)", off));
                } else {
                    self.emit(&format!("\tmovl %eax, -{}(%rbp)", off));
                }
            }
            st::IDXASG => {
                // nilai slot: 32-bit (int dsb.) atau 64-bit (long/String/objek)
                let vt = s.c.as_ref().unwrap().dty;
                let et = ty_elem(s.a.as_ref().unwrap().dty);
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
                self.gen_expr(m, s.c.as_ref().unwrap());
                if ty_is_float(et) && !ty_is_arr(vt) && vt != et {
                    self.widen_ty(vt);
                    self.conv_ty(vt, et);
                }
                self.spush();
                self.gen_expr(m, s.a.as_ref().unwrap());
                self.spush();
                self.gen_expr(m, s.b.as_ref().unwrap());
                self.emit("\tpopq %r10");
                self.emit("\tpopq %rcx");
                self.emit("\ttestl %eax, %eax");
                self.emit("\tjl .Karr");
                self.emit("\tcmpl (%r10), %eax");
                self.emit("\tjae .Karr");
                self.emit("\tmovl %eax, %eax");
                let adt = s.a.as_ref().unwrap().dty;
                if adt == T_BYTEARR || adt == T_U8ARR {
                    self.emit("\tmovb %cl, 8(%r10,%rax)");
                    return;
                }
                if !v64 {
                    self.emit("\tmovslq %ecx, %rcx");
                }
                self.emit("\tmovq %rcx, 8(%r10,%rax,8)");
            }
            st::IF => {
                let lelse = self.nlab;
                self.nlab += 1;
                let lend = self.nlab;
                self.nlab += 1;
                self.gen_expr(m, s.a.as_ref().unwrap());
                self.emit("\ttestl %eax, %eax");
                self.emit(&format!("\tje .L{}", lelse));
                self.gen_stmts(m, s.b.as_deref());
                self.emit(&format!("\tjmp .L{}", lend));
                self.emit(&format!(".L{}:", lelse));
                if s.c.is_some() {
                    self.gen_stmts(m, s.c.as_deref());
                }
                self.emit(&format!(".L{}:", lend));
            }
            st::WHILE => {
                let ltop = self.nlab;
                self.nlab += 1;
                let lend = self.nlab;
                self.nlab += 1;
                let sp = self.brk_sp as usize;
                let pdb = self.brk_lab[sp];
                let pdc = self.cont_lab[sp];
                self.loop_rg[sp] = self.rg_sp;
                self.loop_try[sp] = self.try_sp;
                self.brk_lab[sp] = lend;
                self.cont_lab[sp] = ltop;
                self.brk_sp += 1;
                self.emit(&format!(".L{}:", ltop));
                self.gen_expr(m, s.a.as_ref().unwrap());
                self.emit("\ttestl %eax, %eax");
                self.emit(&format!("\tje .L{}", lend));
                self.gen_stmts(m, s.b.as_deref());
                self.emit(&format!("\tjmp .L{}", ltop));
                self.emit(&format!(".L{}:", lend));
                self.brk_sp -= 1;
                let sp = self.brk_sp as usize;
                self.brk_lab[sp] = pdb;
                self.cont_lab[sp] = pdc;
            }
            st::DO => {
                let ltop = self.nlab;
                self.nlab += 1;
                let lcont = self.nlab;
                self.nlab += 1;
                let lend = self.nlab;
                self.nlab += 1;
                let sp = self.brk_sp as usize;
                let pdb = self.brk_lab[sp];
                let pdc = self.cont_lab[sp];
                self.loop_rg[sp] = self.rg_sp;
                self.loop_try[sp] = self.try_sp;
                self.brk_lab[sp] = lend;
                self.cont_lab[sp] = lcont;
                self.brk_sp += 1;
                self.emit(&format!(".L{}:", ltop));
                self.gen_stmts(m, s.b.as_deref());
                self.emit(&format!(".L{}:", lcont));
                self.gen_expr(m, s.a.as_ref().unwrap());
                self.emit("\ttestl %eax, %eax");
                self.emit(&format!("\tjne .L{}", ltop));
                self.emit(&format!(".L{}:", lend));
                self.brk_sp -= 1;
                let sp = self.brk_sp as usize;
                self.brk_lab[sp] = pdb;
                self.cont_lab[sp] = pdc;
            }
            st::FOR => {
                if s.a.is_some() {
                    let a = s.a.as_ref().unwrap();
                    self.gen_stmt(m, a);
                }
                let ltop = self.nlab;
                self.nlab += 1;
                let lend = self.nlab;
                self.nlab += 1;
                let lcont = self.nlab;
                self.nlab += 1;
                let sp = self.brk_sp as usize;
                let pdb = self.brk_lab[sp];
                let pdc = self.cont_lab[sp];
                self.loop_rg[sp] = self.rg_sp;
                self.loop_try[sp] = self.try_sp;
                self.brk_lab[sp] = lend;
                self.cont_lab[sp] = lcont;
                self.brk_sp += 1;
                self.emit(&format!(".L{}:", ltop));
                if s.b.is_some() {
                    self.gen_expr(m, s.b.as_ref().unwrap());
                    self.emit("\ttestl %eax, %eax");
                    self.emit(&format!("\tje .L{}", lend));
                }
                self.gen_stmts(m, s.d.as_deref());
                self.emit(&format!(".L{}:", lcont));
                if s.c.is_some() {
                    let c = s.c.as_ref().unwrap();
                    self.gen_stmt(m, c);
                }
                self.emit(&format!("\tjmp .L{}", ltop));
                self.emit(&format!(".L{}:", lend));
                self.brk_sp -= 1;
                let sp = self.brk_sp as usize;
                self.brk_lab[sp] = pdb;
                self.cont_lab[sp] = pdc;
            }
            st::BRK => {
                self.emit_loop_exit_resets();
                let base = if self.brk_sp != 0 {
                    self.loop_try[(self.brk_sp - 1) as usize]
                } else {
                    0
                };
                self.emit_try_pop_to(base);
                self.emit(&format!(
                    "\tjmp .L{}",
                    self.brk_lab[(self.brk_sp - 1) as usize]
                ));
            }
            st::CONT => {
                self.emit_loop_exit_resets();
                let base = if self.brk_sp != 0 {
                    self.loop_try[(self.brk_sp - 1) as usize]
                } else {
                    0
                };
                self.emit_try_pop_to(base);
                self.emit(&format!(
                    "\tjmp .L{}",
                    self.cont_lab[(self.brk_sp - 1) as usize]
                ));
            }
            st::RETURN => {
                if s.a.is_some() {
                    let a = s.a.as_ref().unwrap();
                    self.gen_expr(m, a);
                    self.widen_ty(a.dty);
                    self.conv_ty(a.dty, m.ret);
                } else {
                    self.emit("\tmovl $0, %eax");
                }
                let mut i = self.rg_sp - 1;
                while i >= 0 {
                    let slot = self.rg_slot[i as usize];
                    self.emit_region_leave(slot);
                    i -= 1;
                }
                self.emit_try_pop_to(0);
                self.emit(&format!("\tjmp .Lret{}", self.cur_ret_label));
            }
            st::PRINT => {
                if s.str_.is_some() {
                    self.emit(&format!("\tleaq cpool{}(%rip), %rsi", s.cp as i32));
                    self.emit(&format!(
                        "\tleaq .Lfmt_{}(%rip), %rdi",
                        if s.ival != 0 { "sn" } else { "s" }
                    ));
                } else if {
                    let dt = s.a.as_ref().unwrap().dty;
                    dt == T_ARI || dt == T_STR || dt == T_BYTEARR || dt == T_U8ARR
                } {
                    let lloop = self.nlab;
                    self.nlab += 1;
                    let lend = self.nlab;
                    self.nlab += 1;
                    let a = s.a.as_ref().unwrap();
                    self.gen_expr(m, a);
                    self.emit("\tsubq $32, %rsp");
                    self.emit("\tmovq %rax, 16(%rsp)");
                    let dt = a.dty;
                    if dt == T_STR || dt == T_BYTEARR || dt == T_U8ARR {
                        // packed byte buffer
                        self.emit("\tmovq $0, 8(%rsp)");
                        self.emit(&format!(".L{}:", lloop));
                        self.emit("\tmovq 16(%rsp), %r10");
                        self.emit("\tmovq (%r10), %rax");
                        self.emit("\tcmpq %rax, 8(%rsp)");
                        self.emit(&format!("\tjge .L{}", lend));
                        self.emit("\tmovq 16(%rsp), %r10");
                        self.emit("\tmovq 8(%rsp), %r11");
                        self.emit("\tmovzbl 8(%r10,%r11,1), %edi");
                        self.emit("\tmovq stdout@GOTPCREL(%rip), %rsi");
                        self.emit("\tmovq (%rsi), %rsi");
                        self.emit("\tcall fputc@PLT");
                        self.emit("\tincq 8(%rsp)");
                        self.emit(&format!("\tjmp .L{}", lloop));
                    } else {
                        // buffer byte-per-slot (debug)
                        self.emit("\tmovq $0, 8(%rsp)");
                        self.emit(&format!(".L{}:", lloop));
                        self.emit("\tmovq 16(%rsp), %r10");
                        self.emit("\tmovq 8(%rsp), %r11");
                        self.emit("\tmovq (%r10), %rax");
                        self.emit("\tcmpq %rax, %r11");
                        self.emit(&format!("\tjge .L{}", lend));
                        self.emit("\tmovq %r11, %rax");
                        self.emit("\tshlq $3, %rax");
                        self.emit("\tmovq 8(%r10,%rax), %rdi");
                        self.emit("\tmovq stdout@GOTPCREL(%rip), %rsi");
                        self.emit("\tmovq (%rsi), %rsi");
                        self.emit("\tcall fputc@PLT");
                        self.emit("\tincq 8(%rsp)");
                        self.emit(&format!("\tjmp .L{}", lloop));
                    }
                    self.emit(&format!(".L{}:", lend));
                    if s.ival != 0 {
                        self.emit("\tmovl $10, %edi");
                        self.emit("\tmovq stdout@GOTPCREL(%rip), %rsi");
                        self.emit("\tmovq (%rsi), %rsi");
                        self.emit("\tcall fputc@PLT");
                    }
                    self.emit("\taddq $16, %rsp");
                    self.emit("\txorl %eax, %eax");
                } else {
                    let a = s.a.as_ref().unwrap();
                    self.gen_expr(m, a);
                    let pt = a.dty;
                    if pt == T_INT || pt == T_BOOL || pt == T_BYTE || pt == T_SHORT {
                        self.emit("\tmovl %eax, %esi");
                        self.emit(&format!(
                            "\tleaq .Lfmt_{}(%rip), %rdi",
                            if s.ival != 0 { "in" } else { "i" }
                        ));
                        self.emit("\txorl %eax, %eax");
                    } else if pt == T_LONG || pt == T_UINT64 {
                        self.emit("\tmovq %rax, %rsi");
                        self.emit(&format!(
                            "\tleaq .Lfmt_{}(%rip), %rdi",
                            if s.ival != 0 {
                                if pt == T_LONG { "ldn" } else { "lun" }
                            } else if pt == T_LONG {
                                "ld"
                            } else {
                                "lu"
                            }
                        ));
                        self.emit("\txorl %eax, %eax");
                    } else if pt == T_UINT8 || pt == T_UINT16 || pt == T_UINT32 {
                        self.emit("\tmovl %eax, %esi");
                        self.emit(&format!(
                            "\tleaq .Lfmt_{}(%rip), %rdi",
                            if s.ival != 0 { "un" } else { "u" }
                        ));
                        self.emit("\txorl %eax, %eax");
                    } else {
                        if pt == T_FLOAT {
                            self.emit("\tmovd %eax, %xmm0");
                            self.emit("\tcvtss2sd %xmm0, %xmm0");
                        } else {
                            self.emit("\tmovq %rax, %xmm0");
                        }
                        self.emit(&format!(
                            "\tleaq .Lfmt_{}(%rip), %rdi",
                            if s.ival != 0 {
                                if pt == T_FLOAT { "gfn" } else { "gn" }
                            } else if pt == T_FLOAT {
                                "gf"
                            } else {
                                "g"
                            }
                        ));
                        self.emit("\tmovl $1, %eax");
                    }
                }
                self.emit("\tcall printf@PLT");
            }
            st::PRINTTBL => {
                let a = s.a.as_deref().unwrap();
                self.gen_expr(m, a); // rax = pointer ke objek array ([0]=panjang, [8..]=elemen)
                self.emit("\tsubq $32, %rsp");
                self.emit("\tmovq %rax, 16(%rsp)"); // simpan pointer array
                self.emit("\tmovq (%rax), %rax");   // rax = panjang
                self.emit("\tmovq %rax, 24(%rsp)"); // simpan panjang
                self.emit("\tmovq $0, 8(%rsp)");    // i = 0
                let ltop = self.nlab;
                self.nlab += 1;
                let lend = self.nlab;
                self.nlab += 1;
                self.emit(&format!(".L{}:", ltop));
                self.emit("\tmovq 8(%rsp), %rax");       // i
                self.emit("\tcmpq 24(%rsp), %rax");      // i vs panjang
                self.emit(&format!("\tjge .L{}", lend));
                // cetak i
                self.emit("\tmovq 8(%rsp), %rax");
                self.emit("\tmovl %eax, %esi");
                self.emit("\tleaq .Lfmt_i(%rip), %rdi");
                self.emit("\txorl %eax, %eax");
                self.emit("\tcall printf@PLT");
                // cetak ": "
                self.emit("\tleaq .Lfmt_c(%rip), %rdi");
                self.emit("\txorl %eax, %eax");
                self.emit("\tcall printf@PLT");
                // cetak elemen nilai
                self.emit("\tmovq 16(%rsp), %r10");      // pointer array (printf menimpa register)
                self.emit("\tmovq 8(%rsp), %rax");       // i
                self.emit("\tshlq $3, %rax");            // i*8
                self.emit("\taddq $8, %rax");            // lewat header panjang
                self.emit("\tmovq 8(%r10,%rax), %rsi");  // elemen ke-i
                self.emit("\tleaq .Lfmt_in(%rip), %rdi");// "%d\n"
                self.emit("\txorl %eax, %eax");
                self.emit("\tcall printf@PLT");
                self.emit("\taddq $1, 8(%rsp)");         // i++
                self.emit(&format!("\tjmp .L{}", ltop));
                self.emit(&format!(".L{}:", lend));
                self.emit("\taddq $16, %rsp");
            }
            st::EXPR => {
                if s.a.is_some() {
                    self.gen_expr(m, s.a.as_ref().unwrap());
                }
            }
            st::BLOCK => {
                self.gen_stmts(m, s.d.as_deref());
            }
            st::THROW => {
                self.gen_expr(m, s.a.as_ref().unwrap());
                self.widen_ty(s.dty);
                self.emit("\tcall kop_throw");
            }
            st::TRY => {
                let lcatch = self.nlab;
                self.nlab += 1;
                let lend = self.nlab;
                self.nlab += 1;
                let rec = (self.framew_cur - 48 * i64::from(self.try_sp)) as i32;
                self.try_slot[self.try_sp as usize] = rec;
                self.try_sp += 1;
                self.emit("\tleaq kop_exc_top(%rip), %r9");
                self.emit("\tmovq (%r9), %r10");
                self.emit(&format!("\tleaq -{}(%rbp), %r11", rec));
                self.emit("\tmovq %r10, (%r11)");
                self.emit("\tmovq %rsp, 8(%r11)");
                self.emit(&format!("\tleaq .Lh{}(%rip), %r10", lcatch));
                self.emit("\tmovq %r10, 16(%r11)");
                self.emit("\tmovq %rbp, 24(%r11)");
                self.emit("\tmovq %r11, (%r9)");
                self.gen_stmts(m, s.b.as_deref());
                self.try_sp -= 1;
                self.emit("\tleaq kop_exc_top(%rip), %r9");
                self.emit(&format!("\tmovq -{}(%rbp), %r10", rec));
                self.emit("\tmovq %r10, (%r9)");
                self.emit(&format!("\tjmp .L{}", lend));
                self.emit(&format!(".Lh{}:", lcatch));
                self.emit(&format!("\tmovq %rax, -{}(%rbp)", (s.ival + 1) * 8));
                self.gen_stmts(m, s.d.as_deref());
                self.emit(&format!(".L{}:", lend));
            }
            st::REGION => {
                self.emit_region_enter(s.ival as i32, s.cp);
                self.rg_slot[self.rg_sp as usize] = s.ival as i32;
                self.rg_sp += 1;
                self.gen_stmts(m, s.d.as_deref());
                self.rg_sp -= 1;
                self.emit_region_leave(s.ival as i32);
            }
            _ => die(format!("gen_x64: statement kind={}", s.kind)),
        }
    }

    fn gen_stmts(&mut self, m: &Method, lst: Option<&Node>) {
        let mut n = lst;
        while let Some(s) = n {
            self.gen_stmt(m, s);
            n = s.next.as_deref();
        }
    }

    /// Panggil metode. Invariant: par masuk P, keluar P. Saat call, sp selaras 16.
    fn x64_call(&mut self, m: &Method, e: &Node) {
        let mut n = 0usize;
        let mut w64 = [0i32; 64];
        let params: Vec<u8> = match e.meth.as_ref() {
            Some(mm) => mm.borrow().params.iter().map(|p| p.ty).collect(),
            None => Vec::new(),
        };
        let mut a = e.a.as_deref();
        let mut i = 0usize;
        while let Some(arg) = a {
            if n >= 8 {
                die(format!(
                    "baris {}: maksimal 8 argumen untuk target x86-64",
                    e.line
                ));
            }
            let at = arg.dty;
            let pt = params.get(i).copied().unwrap_or(T_INT);
            self.gen_expr(m, arg);
            if pt == T_FN {
                w64[n] = 1;
            } else {
                self.widen_ty(at);
                self.conv_ty(at, pt);
                w64[n] = i32::from(is64ty(pt));
            }
            self.spush();
            n += 1;
            a = arg.next.as_deref();
            i += 1;
        }
        let extra = if n > 6 { n - 6 } else { 0 };
        for k in 0..n.min(6) {
            let r = if w64[k] != 0 { REG64[k] } else { REG32[k] };
            self.emit(&format!(
                "\t{} {}(%rsp), %{}",
                if w64[k] != 0 { "movq" } else { "movl" },
                (n - 1 - k) * 8,
                r
            ));
        }
        // argumen ke-7/8 lewat stack: simpan dulu ke r10/r11
        if extra > 0 {
            self.emit(&format!("\tmovq {}(%rsp), %r10", (n - 1 - 6) * 8));
        }
        if extra > 1 {
            self.emit(&format!("\tmovq {}(%rsp), %r11", (n - 1 - 7) * 8));
        }
        if n > 0 {
            self.emit(&format!("\taddq ${}, %rsp", n * 8));
            self.par ^= (n & 1) as i32;
        }
        if extra > 1 {
            self.emit("\tpushq %r11");
            self.par ^= 1;
        }
        if extra > 0 {
            self.emit("\tpushq %r10");
            self.par ^= 1;
        }
        let need = self.par;
        if need != 0 {
            self.emit("\tsubq $8, %rsp");
        }
        let s = e.str_.as_deref().unwrap_or("");
        let dot = s.find('.').unwrap_or(s.len());
        let cls = &s[..dot];
        self.emit(&format!("\tcall {}__{}", cls, &s[dot + 1..]));
        if need != 0 {
            self.emit("\taddq $8, %rsp");
        }
        if extra > 0 {
            self.emit(&format!("\taddq ${}, %rsp", extra * 8));
            self.par ^= (extra & 1) as i32;
        }
    }

    fn run(&mut self, outpath: &str) {
        let text = self.render();
        if std::fs::write(outpath, text.as_bytes()).is_err() {
            die(format!("tidak bisa menulis {outpath}"));
        }
    }

    /// Renders the assembly into memory instead of writing it to disk.
    fn render(&mut self) -> String {
        self.nlab = 0;
        self.par = 0;
        self.gen_x64_runtime();

        let prog = self.prog;
        for mref in &prog.methods {
            let m = mref.borrow();
            self.emit(&format!("{}__{}:", m.cls, m.name));
            let tdepth = try_depth_max(m.body.as_deref());
            let framew = i64::from(((m.nlocals * 8 + 15) / 16) * 16) + 48 * i64::from(tdepth);
            self.framew_cur = framew;
            self.emit("\tpushq %rbp");
            self.emit("\tmovq %rsp, %rbp");
            if framew > 0 {
                self.emit(&format!("\tsubq ${}, %rsp", framew));
            }
            for (i, p) in m.params.iter().enumerate() {
                if i >= 6 {
                    self.emit(&format!("\tmovq {}(%rbp), %rax", 16 + 8 * (i - 6)));
                    self.emit(&format!("\tmovq %rax, -{}(%rbp)", (i + 1) * 8));
                    continue;
                }
                if is64ty(p.ty) {
                    // param lambda/array disalin 64-bit
                    self.emit(&format!("\tmovq %{}, -{}(%rbp)", REG64[i], (i + 1) * 8));
                } else {
                    self.emit(&format!("\tmovl %{}, -{}(%rbp)", REG32[i], (i + 1) * 8));
                }
            }
            self.brk_sp = 0;
            self.rg_sp = 0;
            self.try_sp = 0;
            self.cur_ret_label = self.nlab;
            self.nlab += 1;
            self.gen_stmts(&m, m.body.as_deref());
            self.emit("\tmovl $0, %eax");
            self.emit(&format!(".Lret{}:", self.cur_ret_label));
            self.emit("\tmovq %rbp, %rsp");
            self.emit("\tpopq %rbp");
            self.emit("\tret");
        }

        for mref in &prog.methods {
            let m = mref.borrow();
            if m.index == prog.mainidx {
                self.emit("\t.globl main");
                self.emit("main:");
                // frame main sendiri: call kopalloc-era malloc mengubah rsp/return,
                // dan sp harus selaras 16 LEWAT call (ABI SysV)
                self.emit("\tpushq %rbp");
                self.emit("\tmovq %rsp, %rbp");
                self.emit("\tandq $-16, %rsp");
                self.emit("\tmovl $33554432, %edi"); // arena global default 32 MB
                self.emit("\tcall malloc@PLT");
                self.emit("\tmovq %rax, kop_arena_base(%rip)");
                self.emit("\tmovq $33554432, kop_arena_cap(%rip)");
                self.emit("\tmovl $0, %eax"); // arg main diabaikan
                self.emit(&format!("\tcall {}__{}", m.cls, m.name));
                self.emit("\tmovl $0, %eax"); // exit status 0
                self.emit("\tmovq %rbp, %rsp");
                self.emit("\tpopq %rbp");
                self.emit("\tret");
                break;
            }
        }

        // stub mati: jumlah argumen lambda tidak cocok (dilompati dari jne .Klam).
        // push+andq menjamin rsp selaras 16 apa pun parity saat masuk.
        self.emit(".Karr:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tandq $-16, %rsp");
        self.emit("\tleaq .Lmsg_arr(%rip), %rdi");
        self.emit("\tcall printf@PLT");
        self.emit("\tmovl $1, %edi");
        self.emit("\tcall exit@PLT");

        self.emit(".Kbnd:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tandq $-16, %rsp");
        self.emit("\tleaq .Lmsg_bnd(%rip), %rdi");
        self.emit("\tcall printf@PLT");
        self.emit("\tmovl $1, %edi");
        self.emit("\tcall exit@PLT");

        self.emit(".Koom:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tandq $-16, %rsp");
        self.emit("\tcmpq $0, kop_arena_auto(%rip)");
        self.emit("\tjne .KoomAuto");
        self.emit("\tmovq kop_arena_cap(%rip), %rsi");
        self.emit("\tcmpq $1048576, %rsi");
        self.emit("\tjae .KoomMB");
        self.emit("\tshrq $10, %rsi"); // < 1 MB → KB
        self.emit("\tleaq .Lmsg_oom_kb(%rip), %rdi");
        self.emit("\tjmp .KoomPrint");
        self.emit(".KoomMB:");
        self.emit("\tshrq $20, %rsi"); // ≥ 1 MB → MB
        self.emit("\tleaq .Lmsg_oom(%rip), %rdi");
        self.emit("\tjmp .KoomPrint");
        self.emit(".KoomAuto:");
        self.emit("\tleaq .Lmsg_oom_auto(%rip), %rdi");
        self.emit(".KoomPrint:");
        self.emit("\txorl %eax, %eax");
        self.emit("\tcall printf@PLT");
        self.emit("\tmovl $1, %edi");
        self.emit("\tcall exit@PLT");

        // v1.22: kop_arena_enter(rdi=byte) -> rax=handle (40 byte).
        // 0 = OTOMATIS: mmap 4 GB MAP_NORESERVE (RAM sesuai kebutuhan).
        // Handle: [0]=base, [8]=cap, [16]=used, [24]=mmapped, [32]=auto.
        self.emit(".text");
        self.emit("\t.globl kop_arena_enter");
        self.emit("kop_arena_enter:");
        self.emit("\tpushq\t%rbx");
        self.emit("\tpushq\t%r12");
        self.emit("\tpushq\t%r13");
        self.emit("\tmovq\t%rdi, %rbx"); // ukuran byte (0 = auto)
        self.emit("\tmovl\t$40, %edi");
        self.emit("\tcall\tmalloc@PLT");
        self.emit("\ttestq\t%rax, %rax");
        self.emit("\tje\t.Koom");
        self.emit("\tmovq\t%rax, %r12");
        // simpan konteks arena luar + flag
        self.emit("\tmovq\tkop_arena_base(%rip), %r10");
        self.emit("\tmovq\t%r10, 0(%r12)");
        self.emit("\tmovq\tkop_arena_cap(%rip), %r10");
        self.emit("\tmovq\t%r10, 8(%r12)");
        self.emit("\tmovq\tkop_arena_used(%rip), %r10");
        self.emit("\tmovq\t%r10, 16(%r12)");
        self.emit("\tmovq\tkop_arena_mmapped(%rip), %r10");
        self.emit("\tmovq\t%r10, 24(%r12)");
        self.emit("\tmovq\tkop_arena_auto(%rip), %r10");
        self.emit("\tmovq\t%r10, 32(%r12)");
        self.emit("\ttestq\t%rbx, %rbx");
        self.emit("\tjne\t.KenterExplicitX");
        self.emit("\txorl\t%edi, %edi"); // addr = NULL
        self.emit("\tmovabsq\t$4294967296, %rsi"); // 4096 MB
        self.emit("\tmovl\t$3, %edx"); // PROT_READ|PROT_WRITE
        self.emit("\tmovl\t$0x4022, %r10d"); // PRIVATE|ANON|NORESERVE
        self.emit("\tmovq\t$-1, %r8"); // fd = -1
        self.emit("\txorl\t%r9d, %r9d"); // offset = 0
        self.emit("\tcall\tmmap@PLT");
        self.emit("\tcmpq\t$-1, %rax");
        self.emit("\tje\t.KenterAutoFailX");
        self.emit("\tmovq\t%rax, kop_arena_base(%rip)");
        self.emit("\tmovabsq\t$4294967296, %r10");
        self.emit("\tmovq\t%r10, kop_arena_cap(%rip)");
        self.emit("\tmovq\t$0, kop_arena_used(%rip)");
        self.emit("\tmovq\t$1, kop_arena_mmapped(%rip)");
        self.emit("\tmovq\t$1, kop_arena_auto(%rip)");
        self.emit("\tjmp\t.KenterDoneX");
        self.emit(".KenterExplicitX:");
        self.emit("\tmovq\t%rbx, %rdi");
        self.emit("\tcall\tmalloc@PLT");
        self.emit("\ttestq\t%rax, %rax");
        self.emit("\tje\t.KenterOomX");
        self.emit("\tmovq\t%rax, kop_arena_base(%rip)");
        self.emit("\tmovq\t%rbx, kop_arena_cap(%rip)");
        self.emit("\tmovq\t$0, kop_arena_used(%rip)");
        self.emit("\tmovq\t$0, kop_arena_mmapped(%rip)");
        self.emit("\tmovq\t$0, kop_arena_auto(%rip)");
        self.emit(".KenterDoneX:");
        self.emit("\tmovq\t%r12, %rax");
        self.emit("\tpopq\t%r13");
        self.emit("\tpopq\t%r12");
        self.emit("\tpopq\t%rbx");
        self.emit("\tret");
        self.emit(".KenterOomX:");
        self.emit("\tmovq\t%r12, %rdi");
        self.emit("\tcall\tfree@PLT");
        self.emit("\tjmp\t.Koom");
        self.emit(".KenterAutoFailX:");
        self.emit("\tmovq\t%r12, %rdi");
        self.emit("\tcall\tfree@PLT");
        self.emit("\tleaq\t.Lmsg_oom_auto_fail(%rip), %rdi");
        self.emit("\txorl\t%eax, %eax");
        self.emit("\tcall\tprintf@PLT");
        self.emit("\tmovl\t$1, %edi");
        self.emit("\tcall\texit@PLT");

        // v1.22: kop_arena_leave(rdi=handle) — munmap bila arena mmap, lalu
        // pulihkan arena luar + flag; rax (nilai balik) dipertahankan.
        self.emit(".text");
        self.emit("\t.globl kop_arena_leave");
        self.emit("kop_arena_leave:");
        self.emit("\tpushq\t%rbx");
        self.emit("\tpushq\t%r12");
        self.emit("\tpushq\t%r13");
        self.emit("\tmovq\t%rax, %rbx");
        self.emit("\tmovq\t%rdi, %r12");
        self.emit("\tcmpq\t$0, kop_arena_mmapped(%rip)");
        self.emit("\tje\t.KleaveFreeX");
        self.emit("\tmovq\tkop_arena_base(%rip), %rdi");
        self.emit("\tmovq\tkop_arena_cap(%rip), %rsi");
        self.emit("\tcall\tmunmap@PLT");
        self.emit("\tjmp\t.KleaveRestoreX");
        self.emit(".KleaveFreeX:");
        self.emit("\tmovq\tkop_arena_base(%rip), %rdi");
        self.emit("\tcall\tfree@PLT");
        self.emit(".KleaveRestoreX:");
        self.emit("\tmovq\t0(%r12), %r10");
        self.emit("\tmovq\t%r10, kop_arena_base(%rip)");
        self.emit("\tmovq\t8(%r12), %r10");
        self.emit("\tmovq\t%r10, kop_arena_cap(%rip)");
        self.emit("\tmovq\t16(%r12), %r10");
        self.emit("\tmovq\t%r10, kop_arena_used(%rip)");
        self.emit("\tmovq\t24(%r12), %r10");
        self.emit("\tmovq\t%r10, kop_arena_mmapped(%rip)");
        self.emit("\tmovq\t32(%r12), %r10");
        self.emit("\tmovq\t%r10, kop_arena_auto(%rip)");
        self.emit("\tmovq\t%r12, %rdi");
        self.emit("\tcall\tfree@PLT");
        self.emit("\tmovq\t%rbx, %rax");
        self.emit("\tpopq\t%r13");
        self.emit("\tpopq\t%r12");
        self.emit("\tpopq\t%rbx");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kopalloc");
        self.emit("kopalloc:");
        // v1.45: bump atomik — aman dipakai beberapa thread (arena global x64
        // dipakai bersama; x64 hanya diverifikasi sintaks di suite aarch64).
        self.emit("\tmovq %rdi, %rdx");
        self.emit("\tmovq kop_arena_used(%rip), %rax");
        self.emit(".KALXretry:");
        self.emit("\tmovq %rax, %rcx");
        self.emit("\taddq %rdx, %rcx");
        self.emit("\tcmpq kop_arena_cap(%rip), %rcx");
        self.emit("\tjge .Koom");
        self.emit("\tlock cmpxchgq %rcx, kop_arena_used(%rip)");
        self.emit("\tjne .KALXretry");
        self.emit("\taddq kop_arena_base(%rip), %rax");
        self.emit("\tret");

        // ── v1.45: thread OS (pthread) ────────────────────────────────
        self.emit(".text");
        self.emit("\t.globl kop_thread_spawn");
        self.emit("kop_thread_spawn:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %rbx");
        self.emit("\tpushq %r12");
        self.emit("\tpushq %r13");
        self.emit("\tsubq $8, %rsp");
        self.emit("\tmovq %rdi, %rbx"); // env closure
        self.emit("\tmovq $32, %rdi");
        self.emit("\tcall malloc@PLT");
        self.emit("\ttestq %rax, %rax");
        self.emit("\tje .KTSXfail");
        self.emit("\tmovq %rax, %r12"); // tcb
        self.emit("\tmovq $0, 0(%r12)");
        self.emit("\tmovq $0, 8(%r12)");
        self.emit("\tmovq $0, 16(%r12)");
        self.emit("\tmovq $0, 24(%r12)");
        self.emit("\tmovq $16, %rdi");
        self.emit("\tcall malloc@PLT");
        self.emit("\ttestq %rax, %rax");
        self.emit("\tje .KTSXfail");
        self.emit("\tmovq %rax, %r13"); // ctx {env,tcb}
        self.emit("\tmovq %rbx, 0(%r13)");
        self.emit("\tmovq %r12, 8(%r13)");
        self.emit("\tmovq kop_thread_next(%rip), %rax");
        self.emit("\tleaq 1(%rax), %rcx");
        self.emit("\tmovq %rcx, kop_thread_next(%rip)");
        self.emit("\tmovl %eax, 24(%r12)"); // id
        self.emit("\tmovq %r12, %rdi");
        self.emit("\txorl %esi, %esi");
        self.emit("\tleaq kop_thread_trampoline(%rip), %rdx");
        self.emit("\tmovq %r13, %rcx");
        self.emit("\tcall pthread_create@PLT");
        self.emit("\ttestl %eax, %eax");
        self.emit("\tjne .KTSXfail");
        self.emit("\tmovq %r12, %rax");
        self.emit("\taddq $8, %rsp");
        self.emit("\tpopq %r13");
        self.emit("\tpopq %r12");
        self.emit("\tpopq %rbx");
        self.emit("\tpopq %rbp");
        self.emit("\tret");
        self.emit(".KTSXfail:");
        self.emit("\txorl %eax, %eax");
        self.emit("\taddq $8, %rsp");
        self.emit("\tpopq %r13");
        self.emit("\tpopq %r12");
        self.emit("\tpopq %rbx");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        // rdi = ctx {env,tcb}; jalankan closure tanpa parameter
        self.emit(".text");
        self.emit("kop_thread_trampoline:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %rbx");
        self.emit("\tpushq %r12");
        self.emit("\tmovq %rdi, %rbx");
        self.emit("\tmovq 8(%rbx), %r12"); // tcb
        self.emit("\tmovq 0(%rbx), %r10"); // env closure
        self.emit("\tmovl 16(%r10), %eax"); // nuser
        self.emit("\ttestl %eax, %eax");
        self.emit("\tjne .Klam");
        self.emit("\tmovq (%r10), %r11"); // kode lambda
        self.emit("\tmovq %r10, %rdi");
        self.emit("\tcall *%r11");
        self.emit("\tmovl %eax, 16(%r12)"); // nilai balik
        self.emit("\tmovl $1, 8(%r12)"); // done
        self.emit("\txorl %eax, %eax");
        self.emit("\tpopq %r12");
        self.emit("\tpopq %rbx");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_thread_join");
        self.emit("kop_thread_join:");
        self.emit("\ttestq %rdi, %rdi");
        self.emit("\tje .KTJXz");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %rbx");
        self.emit("\tsubq $8, %rsp");
        self.emit("\tmovq %rdi, %rbx");
        self.emit("\tmovq 0(%rbx), %rdi");
        self.emit("\txorl %esi, %esi");
        self.emit("\tcall pthread_join@PLT");
        self.emit("\tmovl 16(%rbx), %eax");
        self.emit("\taddq $8, %rsp");
        self.emit("\tpopq %rbx");
        self.emit("\tpopq %rbp");
        self.emit("\tret");
        self.emit(".KTJXz:");
        self.emit("\txorl %eax, %eax");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_thread_alive");
        self.emit("kop_thread_alive:");
        self.emit("\ttestq %rdi, %rdi");
        self.emit("\tje .KTAXz");
        self.emit("\tmovl 8(%rdi), %eax");
        self.emit("\txorl $1, %eax");
        self.emit("\tret");
        self.emit(".KTAXz:");
        self.emit("\txorl %eax, %eax");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_thread_id");
        self.emit("kop_thread_id:");
        self.emit("\ttestq %rdi, %rdi");
        self.emit("\tje .KTIXz");
        self.emit("\tmovl 24(%rdi), %eax");
        self.emit("\tret");
        self.emit(".KTIXz:");
        self.emit("\txorl %eax, %eax");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_thread_self");
        self.emit("kop_thread_self:");
        self.emit("\tsubq $8, %rsp");
        self.emit("\tcall pthread_self@PLT");
        self.emit("\tandl $0x7fffffff, %eax");
        self.emit("\taddq $8, %rsp");
        self.emit("\tret");

        // ── v1.46: channel CSP + mutex (pthread) ─────────────────────
        // Layout sama dengan a64: Chan 256 byte, mutex di +0, cond di
        // +64/+128, buf +192, cap +200, head +208, tail +216,
        // count +224, closed +232. Mutex 64 byte.
        self.emit(".text");
        self.emit("\t.globl kop_chan_new");
        self.emit("kop_chan_new:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %rbx");
        self.emit("\tpushq %r12");
        self.emit("\tpushq %r13");
        self.emit("\tsubq $8, %rsp");
        self.emit("\tmovq %rdi, %rbx");
        self.emit("\tcmpq $1, %rbx");
        self.emit("\tjge .LCNXcap");
        self.emit("\tmovq $1, %rbx");
        self.emit(".LCNXcap:");
        self.emit("\tmovq $256, %rdi");
        self.emit("\tcall malloc@PLT");
        self.emit("\ttestq %rax, %rax");
        self.emit("\tje .LCNXfail");
        self.emit("\tmovq %rax, %r12");
        self.emit("\tmovq %r12, %rdi");
        self.emit("\txorl %esi, %esi");
        self.emit("\tcall pthread_mutex_init@PLT");
        self.emit("\tleaq 64(%r12), %rdi");
        self.emit("\txorl %esi, %esi");
        self.emit("\tcall pthread_cond_init@PLT");
        self.emit("\tleaq 128(%r12), %rdi");
        self.emit("\txorl %esi, %esi");
        self.emit("\tcall pthread_cond_init@PLT");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\tshlq $3, %rdi");
        self.emit("\tcall malloc@PLT");
        self.emit("\ttestq %rax, %rax");
        self.emit("\tje .LCNXfail");
        self.emit("\tmovq %rax, 192(%r12)");
        self.emit("\tmovq %rbx, 200(%r12)");
        self.emit("\tmovq $0, 208(%r12)");
        self.emit("\tmovq $0, 216(%r12)");
        self.emit("\tmovq $0, 224(%r12)");
        self.emit("\tmovq $0, 232(%r12)");
        self.emit("\tmovq %r12, %rax");
        self.emit("\tjmp .LCNXdone");
        self.emit(".LCNXfail:");
        self.emit("\txorl %eax, %eax");
        self.emit(".LCNXdone:");
        self.emit("\taddq $8, %rsp");
        self.emit("\tpopq %r13");
        self.emit("\tpopq %r12");
        self.emit("\tpopq %rbx");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_chan_send");
        self.emit("kop_chan_send:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %rbx");
        self.emit("\tpushq %r12");
        self.emit("\tpushq %r13");
        self.emit("\tsubq $8, %rsp");
        self.emit("\tmovq %rdi, %rbx");
        self.emit("\tmovq %rsi, %r12");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\tcall pthread_mutex_lock@PLT");
        self.emit(".LCSXloop:");
        self.emit("\tmovq 232(%rbx), %rax");
        self.emit("\ttestq %rax, %rax");
        self.emit("\tjne .LCSXclosed");
        self.emit("\tmovq 224(%rbx), %rax");
        self.emit("\tmovq 200(%rbx), %rcx");
        self.emit("\tcmpq %rcx, %rax");
        self.emit("\tjb .LCSXstore");
        self.emit("\tleaq 128(%rbx), %rdi");
        self.emit("\tmovq %rbx, %rsi");
        self.emit("\tcall pthread_cond_wait@PLT");
        self.emit("\tjmp .LCSXloop");
        self.emit(".LCSXstore:");
        self.emit("\tmovq 216(%rbx), %rax");
        self.emit("\tmovq 192(%rbx), %rcx");
        self.emit("\tmovq %r12, (%rcx,%rax,8)");
        self.emit("\tincq %rax");
        self.emit("\tmovq 200(%rbx), %rcx");
        self.emit("\tcmpq %rcx, %rax");
        self.emit("\tjb .LCSXnowrap");
        self.emit("\txorl %eax, %eax");
        self.emit(".LCSXnowrap:");
        self.emit("\tmovq %rax, 216(%rbx)");
        self.emit("\tmovq 224(%rbx), %rax");
        self.emit("\tincq %rax");
        self.emit("\tmovq %rax, 224(%rbx)");
        self.emit("\tleaq 64(%rbx), %rdi");
        self.emit("\tcall pthread_cond_signal@PLT");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\tcall pthread_mutex_unlock@PLT");
        self.emit("\txorl %eax, %eax");
        self.emit("\tjmp .LCSXdone");
        self.emit(".LCSXclosed:");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\tcall pthread_mutex_unlock@PLT");
        self.emit("\tmovl $-1, %eax");
        self.emit(".LCSXdone:");
        self.emit("\taddq $8, %rsp");
        self.emit("\tpopq %r13");
        self.emit("\tpopq %r12");
        self.emit("\tpopq %rbx");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_chan_recv");
        self.emit("kop_chan_recv:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %rbx");
        self.emit("\tpushq %r12");
        self.emit("\tpushq %r13");
        self.emit("\tsubq $8, %rsp");
        self.emit("\tmovq %rdi, %rbx");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\tcall pthread_mutex_lock@PLT");
        self.emit(".LCRXloop:");
        self.emit("\tmovq 224(%rbx), %rax");
        self.emit("\ttestq %rax, %rax");
        self.emit("\tjne .LCRXpop");
        self.emit("\tmovq 232(%rbx), %rax");
        self.emit("\ttestq %rax, %rax");
        self.emit("\tjne .LCRXzero");
        self.emit("\tleaq 64(%rbx), %rdi");
        self.emit("\tmovq %rbx, %rsi");
        self.emit("\tcall pthread_cond_wait@PLT");
        self.emit("\tjmp .LCRXloop");
        self.emit(".LCRXpop:");
        self.emit("\tmovq 208(%rbx), %rax");
        self.emit("\tmovq 192(%rbx), %rcx");
        self.emit("\tmovq (%rcx,%rax,8), %r12");
        self.emit("\tincq %rax");
        self.emit("\tmovq 200(%rbx), %rcx");
        self.emit("\tcmpq %rcx, %rax");
        self.emit("\tjb .LCRXnowrap");
        self.emit("\txorl %eax, %eax");
        self.emit(".LCRXnowrap:");
        self.emit("\tmovq %rax, 208(%rbx)");
        self.emit("\tmovq 224(%rbx), %rax");
        self.emit("\tdecq %rax");
        self.emit("\tmovq %rax, 224(%rbx)");
        self.emit("\tleaq 128(%rbx), %rdi");
        self.emit("\tcall pthread_cond_signal@PLT");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\tcall pthread_mutex_unlock@PLT");
        self.emit("\tmovq %r12, %rax");
        self.emit("\tjmp .LCRXdone");
        self.emit(".LCRXzero:");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\tcall pthread_mutex_unlock@PLT");
        self.emit("\txorl %eax, %eax");
        self.emit(".LCRXdone:");
        self.emit("\taddq $8, %rsp");
        self.emit("\tpopq %r13");
        self.emit("\tpopq %r12");
        self.emit("\tpopq %rbx");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_chan_recv_ok");
        self.emit("kop_chan_recv_ok:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %rbx");
        self.emit("\tpushq %r12");
        self.emit("\tpushq %r13");
        self.emit("\tpushq %r14");
        self.emit("\tmovq %rdi, %rbx");
        self.emit("\tmovq %rsi, %r13");
        self.emit("\txorl %r12d, %r12d");
        self.emit("\txorl %r14d, %r14d");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\tcall pthread_mutex_lock@PLT");
        self.emit(".LCROXloop:");
        self.emit("\tmovq 224(%rbx), %rax");
        self.emit("\ttestq %rax, %rax");
        self.emit("\tjne .LCROXpop");
        self.emit("\tmovq 232(%rbx), %rax");
        self.emit("\ttestq %rax, %rax");
        self.emit("\tjne .LCROXzero");
        self.emit("\tleaq 64(%rbx), %rdi");
        self.emit("\tmovq %rbx, %rsi");
        self.emit("\tcall pthread_cond_wait@PLT");
        self.emit("\tjmp .LCROXloop");
        self.emit(".LCROXpop:");
        self.emit("\tmovq 208(%rbx), %rax");
        self.emit("\tmovq 192(%rbx), %rcx");
        self.emit("\tmovq (%rcx,%rax,8), %r12");
        self.emit("\tmovq $1, %r14");
        self.emit("\tincq %rax");
        self.emit("\tmovq 200(%rbx), %rcx");
        self.emit("\tcmpq %rcx, %rax");
        self.emit("\tjb .LCROXnowrap");
        self.emit("\txorl %eax, %eax");
        self.emit(".LCROXnowrap:");
        self.emit("\tmovq %rax, 208(%rbx)");
        self.emit("\tmovq 224(%rbx), %rax");
        self.emit("\tdecq %rax");
        self.emit("\tmovq %rax, 224(%rbx)");
        self.emit("\tleaq 128(%rbx), %rdi");
        self.emit("\tcall pthread_cond_signal@PLT");
        self.emit("\tjmp .LCROXunlock");
        self.emit(".LCROXzero:");
        self.emit("\txorl %r12d, %r12d");
        self.emit("\txorl %r14d, %r14d");
        self.emit(".LCROXunlock:");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\tcall pthread_mutex_unlock@PLT");
        self.emit("\ttestq %r13, %r13");
        self.emit("\tje .LCROXdone");
        self.emit("\tmovq %r14, 8(%r13)");
        self.emit(".LCROXdone:");
        self.emit("\tmovq %r12, %rax");
        self.emit("\tpopq %r14");
        self.emit("\tpopq %r13");
        self.emit("\tpopq %r12");
        self.emit("\tpopq %rbx");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_chan_close");
        self.emit("kop_chan_close:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %rbx");
        self.emit("\tsubq $8, %rsp");
        self.emit("\tmovq %rdi, %rbx");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\tcall pthread_mutex_lock@PLT");
        self.emit("\tmovq $1, 232(%rbx)");
        self.emit("\tleaq 64(%rbx), %rdi");
        self.emit("\tcall pthread_cond_broadcast@PLT");
        self.emit("\tleaq 128(%rbx), %rdi");
        self.emit("\tcall pthread_cond_broadcast@PLT");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\tcall pthread_mutex_unlock@PLT");
        self.emit("\txorl %eax, %eax");
        self.emit("\taddq $8, %rsp");
        self.emit("\tpopq %rbx");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_chan_len");
        self.emit("kop_chan_len:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %rbx");
        self.emit("\tpushq %r12");
        self.emit("\tpushq %r13");
        self.emit("\tsubq $8, %rsp");
        self.emit("\tmovq %rdi, %rbx");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\tcall pthread_mutex_lock@PLT");
        self.emit("\tmovq 224(%rbx), %r12");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\tcall pthread_mutex_unlock@PLT");
        self.emit("\tmovq %r12, %rax");
        self.emit("\taddq $8, %rsp");
        self.emit("\tpopq %r13");
        self.emit("\tpopq %r12");
        self.emit("\tpopq %rbx");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_chan_closed");
        self.emit("kop_chan_closed:");
        self.emit("\tmovl 232(%rdi), %eax");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_mutex_new");
        self.emit("kop_mutex_new:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %rbx");
        self.emit("\tsubq $8, %rsp");
        self.emit("\tmovq $64, %rdi");
        self.emit("\tcall malloc@PLT");
        self.emit("\ttestq %rax, %rax");
        self.emit("\tje .LMNXfail");
        self.emit("\tmovq %rax, %rbx");
        self.emit("\tmovq %rbx, %rdi");
        self.emit("\txorl %esi, %esi");
        self.emit("\tcall pthread_mutex_init@PLT");
        self.emit("\tmovq %rbx, %rax");
        self.emit("\tjmp .LMNXdone");
        self.emit(".LMNXfail:");
        self.emit("\txorl %eax, %eax");
        self.emit(".LMNXdone:");
        self.emit("\taddq $8, %rsp");
        self.emit("\tpopq %rbx");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_mutex_lock");
        self.emit("kop_mutex_lock:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tcall pthread_mutex_lock@PLT");
        self.emit("\txorl %eax, %eax");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_mutex_unlock");
        self.emit("kop_mutex_unlock:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tcall pthread_mutex_unlock@PLT");
        self.emit("\txorl %eax, %eax");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        self.emit(".text");
        self.emit("\t.globl kop_mutex_trylock");
        self.emit("kop_mutex_trylock:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tcall pthread_mutex_trylock@PLT");
        self.emit("\ttestl %eax, %eax");
        self.emit("\tsete %al");
        self.emit("\tmovzbl %al, %eax");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        self.emit("\t.section .data");
        self.emit("\t.align 8");
        self.emit("kop_thread_next: .quad 2");
        self.emit("kop_arena_base: .quad 0");
        self.emit("kop_arena_cap: .quad 0");
        self.emit("kop_arena_used: .quad 0");
        self.emit("kop_arena_mmapped: .quad 0");
        self.emit("kop_arena_auto: .quad 0");
        self.emit("kop_argc: .quad 0");
        self.emit("kop_argv: .quad 0");
        self.emit("kop_exc_top: .quad 0"); // v1.49: handler try/catch teratas
        self.emit("\t.comm kop_iobuf, 256, 32"); // penyangga syscall rekursi builtin
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tandq $-16, %rsp");
        self.emit("\tleaq .Lmsg_lam(%rip), %rdi");
        self.emit("\tcall printf@PLT");
        self.emit("\tmovl $1, %edi");
        self.emit("\tcall exit@PLT");

        self.emit("\t.section .rodata");
        self.emit(&format!(
            ".Lmsg_exc: .asciz \"{}\"",
            "kopi: exception tidak tertangkap (throw tanpa try/catch)"
        ));
        self.emit(&format!(".Lfmt_i: .asciz \"{}\"", "%d"));
        self.emit(&format!(".Lfmt_in: .asciz \"{}\"", "%d\\n"));
        self.emit(&format!(".Lfmt_c: .asciz \"{}\"", ": "));
        self.emit(&format!(".Lfmt_s: .asciz \"{}\"", "%s"));
        self.emit(&format!(".Lfmt_sn: .asciz \"{}\"", "%s\\n"));
        self.emit(&format!(".Lfmt_ld: .asciz \"{}\"", "%ld"));
        self.emit(&format!(".Lfmt_ldn: .asciz \"{}\"", "%ld\\n"));
        self.emit(&format!(".Lfmt_lu: .asciz \"{}\"", "%lu"));
        self.emit(&format!(".Lfmt_lun: .asciz \"{}\"", "%lu\\n"));
        self.emit(&format!(".Lfmt_u: .asciz \"{}\"", "%u"));
        self.emit(&format!(".Lfmt_un: .asciz \"{}\"", "%u\\n"));
        self.emit(&format!(".Lfmt_g: .asciz \"{}\"", "%.15g"));
        self.emit(&format!(".Lfmt_gn: .asciz \"{}\"", "%.15g\\n"));
        self.emit(&format!(".Lfmt_gf: .asciz \"{}\"", "%.9g"));
        self.emit(&format!(".Lfmt_gfn: .asciz \"{}\"", "%.9g\\n"));
        self.emit(&format!(".Lempty_str: .asciz \"{}\"", ""));
        self.emit(&format!(
            ".Lstty_raw: .asciz \"{}\"",
            "stty raw -echo 2>/dev/null"
        ));
        self.emit(&format!(
            ".Lstty_sane: .asciz \"{}\"",
            "stty sane 2>/dev/null"
        ));
        self.emit(&format!(
            ".Lmsg_lam: .asciz \"{}\"",
            "kopi: jumlah argumen lambda tidak cocok\\n"
        ));
        self.emit(&format!(
            ".Lmsg_arr: .asciz \"{}\"",
            "kopi: array tidak valid (indeks/ukuran salah) — periksa indeks 0..panjang-1\\n"
        ));
        self.emit(&format!(
            ".Lmsg_bnd: .asciz \"{}\"",
            "kopi: byte mkstr di luar 0..255\\n"
        ));
        self.emit(&format!(
            ".Lmsg_oom: .asciz \"{}\"",
            "kopi: arena malloc habis — batas %ld MB terlampaui (naikkan malloc<...> atau pakai malloc{} otomatis)\\n"
        ));
        self.emit(&format!(
            ".Lmsg_oom_kb: .asciz \"{}\"",
            "kopi: arena malloc habis — batas %ld KB terlampaui (naikkan malloc<...> atau pakai malloc{} otomatis)\\n"
        ));
        self.emit(&format!(
            ".Lmsg_oom_auto: .asciz \"{}\"",
            "kopi: arena malloc habis — batas otomatis 4096 MB terlampaui (pakai malloc<N> untuk batas lain)\\n"
        ));
        self.emit(&format!(
            ".Lmsg_oom_auto_fail: .asciz \"{}\"",
            "kopi: gagal menyediakan arena malloc otomatis 4096 MB (coba malloc<N> lebih kecil)\\n"
        ));
        for (i, text) in prog.cpool.iter().enumerate() {
            let cap = text.len() * 2 + 8;
            let esc = asm_escape(text, cap);
            let esc = String::from_utf8_lossy(&esc);
            self.emit(&format!("cpool{}: .asciz \"{}\"", i, esc));
        }

        std::mem::take(&mut self.out)
    }
}

impl GenX64<'_> {
    /// `&&` dan `||` dengan short-circuit.
    fn gen_bool_chain(&mut self, m: &Method, e: &Node) {
        let ls = self.nlab;
        self.nlab += 1;
        let lend = self.nlab;
        self.nlab += 1;
        let es = e.str_.as_deref().unwrap_or("");
        let first = es.as_bytes().first().copied().unwrap_or(0);
        self.gen_expr(m, e.a.as_ref().unwrap());
        self.emit("\ttestl %eax, %eax");
        if first == b'&' {
            self.emit(&format!("\tje .L{}", ls));
            self.gen_expr(m, e.b.as_ref().unwrap());
            self.emit("\ttestl %eax, %eax");
            self.emit(&format!("\tje .L{}", ls));
            self.emit("\tmovl $1, %eax");
        } else {
            self.emit(&format!("\tjne .L{}", ls));
            self.gen_expr(m, e.b.as_ref().unwrap());
            self.emit("\ttestl %eax, %eax");
            self.emit(&format!("\tjne .L{}", ls));
            self.emit("\tmovl $0, %eax");
        }
        self.emit(&format!("\tjmp .L{}", lend));
        self.emit(&format!(".L{}:", ls));
        self.emit(&format!("\tmovl ${}, %eax", if first == b'&' { 0 } else { 1 }));
        self.emit(&format!(".L{}:", lend));
    }

    fn gen_bin_typed(&mut self, m: &Method, e: &Node) -> i32 {
        let an = e.a.as_ref().unwrap();
        let bn = e.b.as_ref().unwrap();
        let lt = an.dty;
        let rt = bn.dty;
        let es = e.str_.as_deref().unwrap_or("");
        let bytes = es.as_bytes();
        let op = bytes.first().copied().unwrap_or(0) as char;
        let two = bytes.len() > 1;
        let is_shift = es == "<<" || es == ">>" || es == ">>>";
        let mut is_cmp = (op == '=' || op == '!') && two;
        if !is_cmp {
            is_cmp = op == '<' || op == '>' || es == "<=" || es == ">=";
        }
        let p = if is_shift { lt } else { ty_promote(lt, rt) };

        // identitas objek (v1.12): ==/!= pada dua array → bandingkan pointer 64-bit
        if ty_is_arr(lt) && lt == rt && is_cmp {
            self.gen_expr(m, an);
            self.spush();
            self.gen_expr(m, bn);
            self.spop("rcx");
            self.emit("\tcmpq %rcx, %rax");
            if op == '=' {
                self.emit("\tsete %al");
            } else {
                self.emit("\tsetne %al");
            }
            self.emit("\tmovzbl %al, %eax");
            return 0;
        }

        self.gen_expr(m, an);
        self.widen_ty(lt);
        self.conv_ty(lt, p);
        self.spush();
        self.gen_expr(m, bn);
        self.widen_ty(rt);
        if !is_shift {
            self.conv_ty(rt, p);
        }
        self.spop("rcx");

        if ty_is_float(p) {
            if p == T_FLOAT {
                self.emit("\tmovd %ecx, %xmm0");
                self.emit("\tmovd %eax, %xmm1");
            } else {
                self.emit("\tmovq %rcx, %xmm0");
                self.emit("\tmovq %rax, %xmm1");
            }
            let pre = if p == T_FLOAT { "ss" } else { "sd" };
            if is_cmp {
                self.emit(&format!("\tucomi{} %xmm1, %xmm0", pre));
                if op == '=' {
                    self.emit("\tsete %al");
                    self.emit("\tsetnp %dl");
                    self.emit("\tandb %dl, %al");
                } else if op == '!' {
                    self.emit("\tsetne %al");
                    self.emit("\tsetp %dl");
                    self.emit("\torb %dl, %al");
                } else if es == "<=" {
                    self.emit("\tsetbe %al");
                    self.emit("\tsetnp %dl");
                    self.emit("\tandb %dl, %al");
                } else if es == ">=" {
                    self.emit("\tsetae %al");
                } else if op == '<' {
                    self.emit("\tsetb %al");
                    self.emit("\tsetnp %dl");
                    self.emit("\tandb %dl, %al");
                } else {
                    self.emit("\tseta %al");
                }
                self.emit("\tmovzbl %al, %eax");
                return 0;
            }
            if op == '+' {
                self.emit(&format!("\tadd{} %xmm1, %xmm0", pre));
            } else if op == '-' {
                self.emit(&format!("\tsub{} %xmm1, %xmm0", pre));
            } else if op == '*' {
                self.emit(&format!("\tmul{} %xmm1, %xmm0", pre));
            } else if op == '/' {
                self.emit(&format!("\tdiv{} %xmm1, %xmm0", pre));
            } else if op == '%' {
                self.emit(&format!("\tdiv{} %xmm1, %xmm0", pre));
                if p == T_FLOAT {
                    self.emit("\tcvttss2sil %xmm0, %eax");
                } else {
                    self.emit("\tcvttsd2siq %xmm0, %rax");
                }
                if p == T_FLOAT {
                    self.emit("\tcvtsi2ssl %eax, %xmm2");
                } else {
                    self.emit("\tcvtsi2sdq %rax, %xmm2");
                }
                self.emit(&format!("\tmul{} %xmm1, %xmm2", pre));
                self.emit(&format!("\tsub{} %xmm2, %xmm0", pre));
            } else {
                die(format!("gen_x64: operator float '{}'", es));
            }
            if p == T_FLOAT {
                self.emit("\tmovd %xmm0, %eax");
            } else {
                self.emit("\tmovq %xmm0, %rax");
            }
            return i32::from(is64ty(p));
        }

        if is_shift {
            let mut mask = ty_width(p) - 1;
            if mask <= 0 {
                mask = 31;
            }
            self.emit("\tmovq %rax, %rdx"); // right
            self.emit("\tmovq %rcx, %rax"); // left
            self.emit("\tmovl %edx, %ecx"); // count
            self.emit(&format!("\tandl ${}, %ecx", mask));
            if es == "<<" {
                self.emit("\tshlq %cl, %rax");
            } else if es == ">>" {
                self.emit("\tsarq %cl, %rax");
            } else {
                self.emit("\tshrq %cl, %rax");
            }
            self.norm_ty(p);
            return i32::from(is64ty(p));
        }
        if is_cmp {
            let uns = ty_is_uint(p);
            self.emit("\tcmpq %rax, %rcx");
            if op == '=' {
                self.emit("\tsete %al");
            } else if op == '!' {
                self.emit("\tsetne %al");
            } else if es == "<=" {
                self.emit(if uns { "\tsetbe %al" } else { "\tsetle %al" });
            } else if es == ">=" {
                self.emit(if uns { "\tsetae %al" } else { "\tsetge %al" });
            } else if op == '<' {
                self.emit(if uns { "\tsetb %al" } else { "\tsetl %al" });
            } else {
                self.emit(if uns { "\tseta %al" } else { "\tsetg %al" });
            }
            self.emit("\tmovzbl %al, %eax");
            return 0;
        }
        let uns = ty_is_uint(p);
        match op {
            '+' => self.emit("\tleaq (%rcx,%rax), %rax"),
            '-' => {
                self.emit("\tmovq %rcx, %rdx");
                self.emit("\tsubq %rax, %rdx");
                self.emit("\tmovq %rdx, %rax");
            }
            '*' => self.emit("\timulq %rcx, %rax"),
            '/' => {
                self.emit("\tmovq %rax, %r10");
                self.emit("\tmovq %rcx, %rax");
                if uns {
                    self.emit("\txorl %edx, %edx");
                    self.emit("\tdivq %r10");
                } else {
                    self.emit("\tcqto");
                    self.emit("\tidivq %r10");
                }
            }
            '%' => {
                self.emit("\tmovq %rax, %r10");
                self.emit("\tmovq %rcx, %rax");
                if uns {
                    self.emit("\txorl %edx, %edx");
                    self.emit("\tdivq %r10");
                } else {
                    self.emit("\tcqto");
                    self.emit("\tidivq %r10");
                }
                self.emit("\tmovq %rdx, %rax");
            }
            '&' => {
                self.emit("\tmovq %rcx, %rax");
                self.emit("\tandq %rcx, %rax");
            }
            '|' => {
                self.emit("\tmovq %rcx, %rax");
                self.emit("\torq %rcx, %rax");
            }
            '^' => {
                self.emit("\tmovq %rcx, %rax");
                self.emit("\txorq %rcx, %rax");
            }
            _ => die(format!("gen_x64: operator '{}'", es)),
        }
        self.norm_ty(p);
        i32::from(is64ty(p))
    }

    /// Hasil ekspresi: 0 = int/bool di `%eax`; 1 = pointer closure di `%rax`.
    fn gen_expr(&mut self, m: &Method, e: &Node) -> i32 {
        match e.kind {
            ex::INT => {
                let t = e.dty;
                if t == T_INT {
                    self.emit(&format!("\tmovl ${}, %eax", e.ival));
                } else if t == T_FLOAT {
                    let bits = (e.fval as f32).to_bits();
                    self.emit(&format!("\tmovl ${}, %eax", u64::from(bits)));
                } else if t == T_DOUBLE {
                    let bits = e.fval.to_bits();
                    self.emit(&format!("\tmovabsq ${}, %rax", bits));
                } else if t == T_UINT32
                    || t == T_UINT8
                    || t == T_UINT16
                    || t == T_BYTE
                    || t == T_SHORT
                {
                    self.emit(&format!("\tmovl ${}, %eax", e.ival as u64));
                } else {
                    self.emit(&format!("\tmovabsq ${}, %rax", e.ival));
                }
            }
            ex::BOOL => {
                self.emit(&format!("\tmovl ${}, %eax", e.ival as i32));
            }
            ex::STRLIT => {
                let mut f = Node::default();
                f.kind = ex::NET;
                f.ival = 5;
                f.cp = e.cp;
                f.dty = T_ARI;
                return self.gen_expr(m, &f);
            }
            ex::VAR => {
                if is64ty(e.dty) {
                    self.emit(&format!("\tmovq -{}(%rbp), %rax", (e.ival + 1) * 8));
                    return 1;
                }
                self.emit(&format!("\tmovl -{}(%rbp), %eax", (e.ival + 1) * 8));
            }
            ex::CAST => {
                let a = e.a.as_ref().unwrap();
                let from = a.dty;
                let to = e.dty;
                self.gen_expr(m, a);
                self.widen_ty(from);
                self.conv_ty(from, to);
                return i32::from(is64ty(to));
            }
            ex::UN => {
                let t = e.dty;
                self.gen_expr(m, e.a.as_ref().unwrap());
                let es = e.str_.as_deref().unwrap_or("");
                let first = es.as_bytes().first().copied().unwrap_or(0);
                if first == b'!' {
                    self.emit("\txorl $1, %eax");
                } else if ty_is_float(t) {
                    if t == T_FLOAT {
                        self.emit("\tbtcq $31, %rax");
                    } else {
                        self.emit("\tbtcq $63, %rax");
                    }
                    return 1;
                } else if !is64ty(t) {
                    if first == b'-' {
                        self.emit("\tnegl %eax");
                    } else {
                        self.emit("\tnotl %eax");
                    }
                } else {
                    if first == b'-' {
                        self.emit("\tnegq %rax");
                    } else {
                        self.emit("\tnotq %rax");
                    }
                    self.norm_ty(t);
                    return 1;
                }
            }
            ex::CALL => {
                self.x64_call(m, e);
                return i32::from(is64ty(e.dty)); // int[] / fn → %rax; int → %eax
            }
            ex::ARROW => {
                // closure = blok 64-bit: [0]=kode [1]=ncapt [2]=nuser [3+j]=capture
                let hm = e.lam.as_ref().unwrap().clone();
                let h = hm.borrow();
                self.emit(&format!("\tmovq ${}, %rdi", 8 * (3 + h.ncapt as i64)));
                self.emit("\tcall kopalloc"); // arena bump: rdi = byte
                self.emit("\tmovq %rax, %r10");
                self.emit(&format!("\tleaq {}__{}(%rip), %rax", h.cls, h.name));
                self.emit("\tmovq %rax, (%r10)");
                self.emit(&format!("\tmovl ${}, 8(%r10)", h.ncapt));
                self.emit(&format!("\tmovl ${}, 16(%r10)", h.nparams() - 1));
                for j in 0..h.ncapt {
                    self.emit(&format!(
                        "\tmovl -{}(%rbp), %eax",
                        (h.captslot[j] + 1) * 8
                    ));
                    self.emit(&format!("\tmovl %eax, {}(%r10)", 24 + 8 * j as i64));
                }
                self.emit("\tmovq %r10, %rax");
                return 1;
            }
            ex::FCALL => {
                let mut n = 0usize;
                let mut a = e.a.as_deref();
                while let Some(arg) = a {
                    if n >= 5 {
                        die(format!(
                            "baris {}: maksimal 5 argumen pemanggilan lambda",
                            e.line
                        ));
                    }
                    self.gen_expr(m, arg);
                    self.spush();
                    n += 1;
                    a = arg.next.as_deref();
                }
                self.gen_expr(m, e.b.as_ref().unwrap()); // %rax = closure
                self.emit("\tmovq %rax, %rbx");
                self.emit("\tmovl 16(%rbx), %eax"); // nuser
                self.emit(&format!("\tcmpl ${}, %eax", n));
                self.emit("\tjne .Klam");
                self.emit("\tmovq (%rbx), %r11"); // kode
                self.emit("\tmovq %rbx, %rdi"); // arg0 = env
                const REG5: [&str; 5] = ["esi", "edx", "ecx", "r8d", "r9d"];
                for k in 0..n {
                    self.emit(&format!("\tmovl {}(%rsp), %{}", (n - 1 - k) * 8, REG5[k]));
                }
                if n > 0 {
                    self.emit(&format!("\taddq ${}, %rsp", n * 8));
                    self.par ^= (n & 1) as i32;
                }
                let need = self.par;
                if need != 0 {
                    self.emit("\tsubq $8, %rsp");
                }
                self.emit("\tcall *%r11");
                if need != 0 {
                    self.emit("\taddq $8, %rsp");
                }
            }
            ex::NEWARR => {
                self.gen_expr(m, e.a.as_ref().unwrap()); // eax = n
                self.emit("\ttestl %eax, %eax");
                self.emit("\tjl .Karr"); // ukuran salah
                self.emit("\tmovl %eax, %r10d"); // simpan n
                if e.dty == T_BYTEARR || e.dty == T_U8ARR {
                    // v1.43: buffer byte packed — header 8 byte + n byte
                    self.emit("\tsubq $16, %rsp");
                    self.emit("\tmovq %r10, (%rsp)");
                    self.emit("\taddq $7, %r10");
                    self.emit("\tshrq $3, %r10");
                    self.emit("\tshlq $3, %r10");
                    self.emit("\taddq $8, %r10");
                    self.emit("\tmovq %r10, %rdi");
                    self.emit("\tcall kopalloc");
                    self.emit("\tmovq (%rsp), %r10"); // n
                    self.emit("\taddq $16, %rsp");
                    self.emit("\tmovq %r10, (%rax)"); // len
                    let l = self.arrlbl;
                    self.arrlbl += 1;
                    self.emit("\txorl %edx, %edx");
                    self.emit(&format!(".LNZBX{}:", l));
                    self.emit("\tcmpq %r10, %rdx");
                    self.emit(&format!("\tjge .LNZBX{}e", l));
                    self.emit("\tmovb $0, 8(%rax,%rdx)");
                    self.emit("\tincq %rdx");
                    self.emit(&format!("\tjmp .LNZBX{}", l));
                    self.emit(&format!(".LNZBX{}e:", l));
                    return 1;
                }
                self.emit("\tshlq $3, %r10"); // 8*n
                self.emit("\taddq $8, %r10"); // + header len
                self.emit("\tmovq %r10, %rdi");
                self.emit("\tcall kopalloc");
                self.emit("\tmovq %r10, (%rax)"); // len
                let l = self.arrlbl;
                self.arrlbl += 1;
                self.emit("\tmovq %r10, %rcx");
                self.emit("\tshrq $3, %rcx"); // n
                self.emit("\txorl %edx, %edx");
                self.emit(&format!(".LNZX{}:", l));
                self.emit("\tcmpq %rcx, %rdx");
                self.emit(&format!("\tjge .LNZX{}e", l));
                self.emit("\tmovq $0, 8(%rax,%rdx,8)");
                self.emit("\tincq %rdx");
                self.emit(&format!("\tjmp .LNZX{}", l));
                self.emit(&format!(".LNZX{}e:", l));
                return 1;
            }
            ex::IDX => {
                self.gen_expr(m, e.a.as_ref().unwrap()); // rax = array/String
                self.spush();
                self.gen_expr(m, e.b.as_ref().unwrap()); // eax = idx
                self.emit("\tpopq %r10"); // array
                self.emit("\tcmpl (%r10), %eax"); // len
                self.emit("\tjae .Karr"); // unsigned: negatif tertangkap
                self.emit("\tmovl %eax, %eax");
                self.emit("\tcltq");
                let adt = e.a.as_ref().unwrap().dty;
                if adt == T_BYTEARR {
                    // v1.43: buffer byte packed (signed)
                    self.emit("\tmovsbq 8(%r10,%rax), %rax");
                    return 0;
                }
                if adt == T_U8ARR {
                    // v1.43: buffer uint8 packed
                    self.emit("\tmovzbl 8(%r10,%rax), %eax");
                    return 0;
                }
                if adt == T_STR {
                    // v1.18: byte ke-i String packed
                    self.emit("\tmovzbl 8(%r10,%rax), %eax");
                    return 0;
                }
                self.emit("\tmovq 8(%r10,%rax,8), %rax"); // elemen 8-byte (+8 header len)
                return 0;
            }
            ex::LEN => {
                self.gen_expr(m, e.a.as_ref().unwrap());
                self.emit("\tmovl (%rax), %eax");
                return 0;
            }
            ex::NET => {
                return self.gen_net(m, e);
            }
            ex::ENVLOAD => {
                self.emit("\tmovq -8(%rbp), %rax"); // slot 0 = param $env
                if is64ty(e.dty) {
                    self.emit(&format!("\tmovq {}(%rax), %rax", 24 + 8 * e.ival));
                    return 1;
                }
                self.emit(&format!("\tmovl {}(%rax), %eax", 24 + 8 * e.ival));
            }
            ex::TERN => {
                let lelse = self.nlab;
                self.nlab += 1;
                let lend = self.nlab;
                self.nlab += 1;
                self.gen_expr(m, e.a.as_ref().unwrap());
                self.emit("\ttestl %eax, %eax");
                self.emit(&format!("\tje .L{}", lelse));
                let w1 = self.gen_expr(m, e.b.as_ref().unwrap());
                self.emit(&format!("\tjmp .L{}", lend));
                self.emit(&format!(".L{}:", lelse));
                let w2 = self.gen_expr(m, e.c.as_ref().unwrap());
                self.emit(&format!(".L{}:", lend));
                return if w1 != 0 && w2 != 0 {
                    1
                } else {
                    i32::from(is64ty(e.dty))
                };
            }
            ex::BIN => {
                let bl = e.a.as_ref().unwrap().dty;
                let br = e.b.as_ref().unwrap().dty;
                let bres = e.dty;
                if !((bl == T_INT || bl == T_BOOL)
                    && (br == T_INT || br == T_BOOL)
                    && (bres == T_INT || bres == T_BOOL))
                {
                    return self.gen_bin_typed(m, e);
                }
                let es = e.str_.as_deref().unwrap_or("");
                let bytes = es.as_bytes();
                let op = bytes.first().copied().unwrap_or(0) as char;
                let two = bytes.len() > 1;
                if (op == '&' || op == '|') && two {
                    self.gen_bool_chain(m, e);
                    return 0;
                }
                self.gen_expr(m, e.a.as_ref().unwrap());
                self.spush();
                self.gen_expr(m, e.b.as_ref().unwrap());
                self.spop("rcx"); // konvensi: ecx=left, eax=right
                // operator 2-karakter dulu supaya tidak tabrak case '<' / '>'
                if es == "<<" || es == ">>" || es == ">>>" || op == '-' || op == '/' || op == '%'
                {
                    self.emit("\txchgl %eax, %ecx"); // xchg: eax=left, ecx(count)
                }
                if es == "<<" {
                    self.emit("\tshll %cl, %eax");
                } else if es == ">>" {
                    self.emit("\tsarl %cl, %eax");
                } else if es == ">>>" {
                    self.emit("\tshrl %cl, %eax");
                } else {
                    match op {
                        '+' => self.emit("\taddl %ecx, %eax"),
                        '-' => self.emit("\tsubl %ecx, %eax"), // eax = left - right
                        '*' => self.emit("\timull %ecx, %eax"),
                        '/' => {
                            self.emit("\tcltd");
                            self.emit("\tidivl %ecx");
                        }
                        '%' => {
                            self.emit("\tcltd");
                            self.emit("\tidivl %ecx");
                            self.emit("\tmovl %edx, %eax");
                        }
                        _ => {
                            let set = if es == "<=" {
                                "setle"
                            } else if es == ">=" {
                                "setge"
                            } else if op == '<' {
                                "setl"
                            } else if op == '>' {
                                "setg"
                            } else if op == '=' {
                                "sete"
                            } else if op == '!' {
                                "setne"
                            } else if op == '&' {
                                self.emit("\tandl %ecx, %eax"); // bitwise (len 1)
                                return 0;
                            } else if op == '|' {
                                self.emit("\torl %ecx, %eax");
                                return 0;
                            } else if op == '^' {
                                self.emit("\txorl %ecx, %eax");
                                return 0;
                            } else {
                                die(format!("gen_x64: operator '{}'", es));
                            };
                            self.emit("\tcmpl %eax, %ecx"); // bandingkan eksplisit left vs right
                            self.emit(&format!("\t{} %al", set));
                            self.emit("\tmovzbl %al, %eax");
                        }
                    }
                }
                return 0;
            }
            _ => die(format!("gen_x64: ekspresi kind={}", e.kind)),
        }
        0
    }

    /// Syscall Linux langsung (tanpa libc) — `EX_NET`.
    fn gen_net(&mut self, m: &Method, e: &Node) -> i32 {
        let ln = self.netlbl; // label unik per kemunculan
        self.netlbl += 1;
        // v1.53: builtin extension VM tidak tersedia di target native.
        if e.ival >= 67 {
            self.emit("\txorl\t%eax, %eax");
            return 0;
        }
        // 0=socket 1=connect 2=rdb 3=wrb 4=close 5=bytes
        if e.ival == 5 {
            // Net.bytes("literal") → String packed (v1.18)
            let c = e.cp as i32;
            self.emit(&format!("\tleaq cpool{}(%rip), %rdi", c));
            self.emit("\tcall kop_str_from_cstr");
            return 1;
        }
        if e.ival == 6 {
            // Net.openr("literal") → fd
            let c = e.cp as i32;
            self.emit(&format!("\tleaq cpool{}(%rip), %rsi", c));
            self.emit("\tmovq %rsi, %rdx"); // strlen
            self.emit("\txorl %eax, %eax");
            self.emit(&format!(".LNO{}a:", ln));
            self.emit("\tcmpb $0, (%rdx)");
            self.emit(&format!("\tje .LNO{}b", ln));
            self.emit("\taddq $1, %rdx");
            self.emit(&format!("\tjmp .LNO{}a", ln));
            self.emit(&format!(".LNO{}b:", ln));
            // openat(AT_FDCWD=-100, path, O_RDONLY)
            self.emit("\tmovl $-100, %edi");
            self.emit("\txorl %edx, %edx"); // flags = O_RDONLY
            self.emit("\tmovl $257, %eax"); // __NR_openat
            self.emit("\tsyscall");
            return 0; // fd | -errno
        }
        if e.ival == 7 || e.ival == 8 || e.ival == 42 || e.ival == 43 {
            let mut a = e.a.as_deref();
            while let Some(arg) = a {
                self.gen_expr(m, arg);
                self.spush();
                a = arg.next.as_deref();
            }
        }
        if e.ival == 42 {
            // recvb packed
            self.emit("\tmovq (%rsp), %r10");
            self.emit("\tmovl (%r10), %r8d");
            self.emit("\ttestl %r8d, %r8d");
            self.emit(&format!("\tjle .LPVX{}z", ln));
            self.emit("\txorl %r9d, %r9d");
            self.emit(&format!(".LPVX{}l:", ln));
            self.emit("\tcmpl %r8d, %r9d");
            self.emit(&format!("\tjge .LPVX{}f", ln));
            self.emit("\tmovl %r8d, %eax");
            self.emit("\tsubl %r9d, %eax");
            self.emit("\tcmpl $1048576, %eax"); // maks 1 MiB per syscall
            self.emit(&format!("\tjle .LPVX{}c", ln));
            self.emit("\tmovl $1048576, %eax");
            self.emit(&format!(".LPVX{}c:", ln));
            self.emit("\tmovl %eax, %edx");
            self.emit("\tleaq 8(%r10,%r9), %rsi");
            self.emit("\tmovl 8(%rsp), %edi");
            self.emit("\txorl %eax, %eax");
            self.emit("\tsyscall");
            self.emit("\ttestq %rax, %rax");
            self.emit(&format!("\tjs .LPVX{}ry", ln));
            self.emit(&format!("\tje .LPVX{}f", ln));
            self.emit("\taddl %eax, %r9d");
            self.emit(&format!("\tjmp .LPVX{}l", ln));
            self.emit(&format!(".LPVX{}ry:", ln));
            self.emit("\tmovl $-1, %eax");
            self.emit(&format!("\tjmp .LPVX{}h", ln));
            self.emit(&format!(".LPVX{}f:", ln));
            self.emit("\tmovl %r9d, %eax");
            self.emit(&format!("\tjmp .LPVX{}h", ln));
            self.emit(&format!(".LPVX{}z:", ln));
            self.emit("\txorl %eax, %eax");
            self.emit(&format!(".LPVX{}h:", ln));
            self.emit("\taddq $16, %rsp");
            return 0;
        }
        if e.ival == 43 {
            // sendb packed
            self.emit("\tmovq (%rsp), %r10");
            self.emit("\tmovl (%r10), %r8d");
            self.emit("\ttestl %r8d, %r8d");
            self.emit(&format!("\tjle .LPSX{}f", ln));
            self.emit("\txorl %r9d, %r9d");
            self.emit("\tpushq %r10");
            self.emit("\tpushq %r8");
            self.emit("\tpushq %r9");
            self.emit(&format!(".LPSX{}l:", ln));
            self.emit("\tmovl (%rsp), %r9d");
            self.emit("\tmovl 8(%rsp), %r8d");
            self.emit("\tmovq 16(%rsp), %r10");
            self.emit("\tcmpl %r8d, %r9d");
            self.emit(&format!("\tjge .LPSX{}f2", ln));
            self.emit("\tmovl %r8d, %eax");
            self.emit("\tsubl %r9d, %eax");
            self.emit("\tcmpl $1048576, %eax"); // maks 1 MiB per syscall
            self.emit(&format!("\tjle .LPSX{}c", ln));
            self.emit("\tmovl $1048576, %eax");
            self.emit(&format!(".LPSX{}c:", ln));
            self.emit("\tmovl %eax, %edx");
            self.emit("\tleaq 8(%r10,%r9), %rsi");
            self.emit("\tmovl 24(%rsp), %edi");
            self.emit("\tmovl $16384, %r10d");
            self.emit("\txorl %r8d, %r8d");
            self.emit("\txorl %r9d, %r9d");
            self.emit("\tmovl $44, %eax");
            self.emit("\tsyscall");
            self.emit("\tcmpl $-88, %eax");
            self.emit(&format!("\tjne .LPSX{}so", ln));
            self.emit("\tmovl 24(%rsp), %edi");
            self.emit("\tmovq 16(%rsp), %r10");
            self.emit("\tmovl (%rsp), %r9d");
            self.emit("\tleaq 8(%r10,%r9), %rsi");
            self.emit("\tmovl %edx, %edx");
            self.emit("\tmovl $1, %eax");
            self.emit("\tsyscall");
            self.emit(&format!(".LPSX{}so:", ln));
            self.emit("\ttestq %rax, %rax");
            self.emit(&format!("\tjs .LPSX{}e", ln));
            self.emit("\taddl %eax, (%rsp)");
            self.emit(&format!("\tjmp .LPSX{}l", ln));
            self.emit(&format!(".LPSX{}e:", ln));
            self.emit("\tpopq %r9");
            self.emit("\tpopq %r8");
            self.emit("\tpopq %r10");
            self.emit("\tmovl $-1, %eax");
            self.emit(&format!("\tjmp .LPSX{}h", ln));
            self.emit(&format!(".LPSX{}f2:", ln));
            self.emit("\tpopq %r9");
            self.emit("\tpopq %r8");
            self.emit("\tpopq %r10");
            self.emit(&format!(".LPSX{}f:", ln));
            self.emit("\txorl %eax, %eax");
            self.emit(&format!(".LPSX{}h:", ln));
            self.emit("\taddq $16, %rsp");
            return 0;
        }
        if e.ival == 7 {
            // recvb(fd, buf) → n | -1
            // stack: [0]=buf (64-bit), [8]=fd; tmp via .comm kop_iobuf
            self.emit("\tmovq (%rsp), %r10"); // buf
            self.emit("\tmovl (%r10), %r8d"); // len
            self.emit("\ttestl %r8d, %r8d");
            self.emit(&format!("\tjle .LRX{}z", ln));
            self.emit("\txorl %r9d, %r9d"); // got
            self.emit("\tleaq kop_iobuf(%rip), %r11"); // tmp base
            self.emit(&format!(".LRX{}l:", ln));
            self.emit("\tcmpl %r8d, %r9d");
            self.emit(&format!("\tjge .LRX{}f", ln));
            self.emit("\tmovl %r8d, %eax");
            self.emit("\tsubl %r9d, %eax"); // sisa
            self.emit("\tcmpl $240, %eax");
            self.emit(&format!("\tjle .LRX{}c", ln));
            self.emit("\tmovl $240, %eax");
            self.emit(&format!(".LRX{}c:", ln)); // want = eax
            self.emit("\tmovl %eax, %edx"); // want untuk syscall
            // salin ke tmp: tmp[k] = buf[1 + got + k]
            self.emit("\txorl %ecx, %ecx");
            self.emit(&format!(".LRX{}cs:", ln));
            self.emit("\tcmpl %eax, %ecx");
            self.emit(&format!("\tjge .LRX{}cf", ln));
            self.emit("\tmovl %r9d, %eax");
            self.emit("\taddl %ecx, %eax");
            self.emit("\tshlq $3, %rax");
            self.emit("\tmovq 8(%r10,%rax), %rax");
            self.emit("\tmovb %al, (%r11,%rcx)");
            self.emit("\tincl %ecx");
            self.emit(&format!("\tjmp .LRX{}cs", ln));
            self.emit(&format!(".LRX{}cf:", ln));
            self.emit("\tmovl 8(%rsp), %edi"); // fd
            self.emit("\tmovq %r11, %rsi"); // tmp
            self.emit("\txorl %eax, %eax"); // __NR_read = 0
            self.emit("\tsyscall");
            self.emit("\ttestq %rax, %rax");
            self.emit(&format!("\tjs .LRX{}ry", ln)); // galat keras
            self.emit(&format!("\tje .LRX{}e", ln)); // EOF
            // salin kembali: buf[1 + got + k] = tmp[k], k < rax
            self.emit("\txorl %ecx, %ecx");
            self.emit(&format!(".LRX{}rs:", ln));
            self.emit("\tcmpq %rax, %rcx");
            self.emit(&format!("\tjge .LRX{}rf", ln));
            self.emit("\tmovzbq (%r11,%rcx), %rdx");
            self.emit("\tmovl %r9d, %eax");
            self.emit("\taddl %ecx, %eax");
            self.emit("\tshlq $3, %rax");
            self.emit("\tmovq %rdx, 8(%r10,%rax)");
            self.emit("\tincl %ecx");
            self.emit(&format!("\tjmp .LRX{}rs", ln));
            self.emit(&format!(".LRX{}rf:", ln));
            self.emit("\taddl %eax, %r9d"); // got += nread
            self.emit(&format!("\tjmp .LRX{}l", ln));
            self.emit(&format!(".LRX{}ry:", ln)); // galat → -1
            self.emit("\taddq $16, %rsp");
            self.emit("\tmovl $-1, %eax");
            self.emit(&format!("\tjmp .LRX{}h", ln));
            self.emit(&format!(".LRX{}e:", ln)); // EOF → got
            self.emit(&format!("\tjmp .LRX{}f", ln));
            self.emit(&format!(".LRX{}f:", ln)); // penuh → got
            self.emit("\tmovl %r9d, %eax");
            self.emit("\taddq $16, %rsp");
            self.emit(&format!("\tjmp .LRX{}h", ln));
            self.emit(&format!(".LRX{}z:", ln)); // len<=0 → 0
            self.emit("\txorl %eax, %eax");
            self.emit("\taddq $16, %rsp");
            self.emit(&format!(".LRX{}h:", ln));
            return 0;
        }
        if e.ival == 8 {
            // sendb(fd, buf) → 0 | -1
            self.emit("\tmovq (%rsp), %r10"); // buf
            self.emit("\tmovl (%r10), %r8d"); // len
            self.emit("\ttestl %r8d, %r8d");
            self.emit(&format!("\tjle .LSX{}f", ln));
            self.emit("\txorl %r9d, %r9d"); // terkirim
            self.emit("\tleaq kop_iobuf(%rip), %r11"); // tmp base
            self.emit(&format!(".LSX{}l:", ln));
            self.emit("\tcmpl %r8d, %r9d");
            self.emit(&format!("\tjge .LSX{}f", ln));
            self.emit("\tmovl %r8d, %eax");
            self.emit("\tsubl %r9d, %eax");
            self.emit("\tcmpl $240, %eax");
            self.emit(&format!("\tjle .LSX{}c", ln));
            self.emit("\tmovl $240, %eax");
            self.emit(&format!(".LSX{}c:", ln)); // want = eax
            // salin ke tmp: tmp[k] = buf[1 + terkirim + k]
            self.emit("\tmovl %eax, %edx"); // want untuk syscall
            self.emit("\txorl %ecx, %ecx");
            self.emit(&format!(".LSX{}cs:", ln));
            self.emit("\tcmpl %edx, %ecx");
            self.emit(&format!("\tjge .LSX{}cf", ln));
            self.emit("\tmovl %r9d, %eax");
            self.emit("\taddl %ecx, %eax");
            self.emit("\tshlq $3, %rax");
            self.emit("\tmovq 8(%r10,%rax), %rax");
            self.emit("\tmovb %al, (%r11,%rcx)");
            self.emit("\tincl %ecx");
            self.emit(&format!("\tjmp .LSX{}cs", ln));
            self.emit(&format!(".LSX{}cf:", ln));
            self.emit("\tmovl 8(%rsp), %edi"); // fd
            self.emit("\tmovq %r11, %rsi");
            self.emit("\tmovl %edx, %edx"); // want
            // push r8/r9: sendto memakai r8,r9 utk addr/addrlen
            self.emit("\tpushq %r8");
            self.emit("\tpushq %r9");
            self.emit("\tmovl 24(%rsp), %edi"); // fd (setelah 2 push)
            self.emit("\tmovq %r11, %rsi");
            self.emit("\tmovl %edx, %edx");
            self.emit("\tmovl $16384, %r10d"); // MSG_NOSIGNAL
            self.emit("\txorl %r8d, %r8d"); // addr = NULL
            self.emit("\txorl %r9d, %r9d"); // addrlen = 0
            self.emit("\tmovl $44, %eax"); // __NR_sendto
            self.emit("\tsyscall");
            self.emit("\tcmpl $-88, %eax"); // ENOTSOCK → write
            self.emit(&format!("\tjne .LSX{}so", ln));
            self.emit("\tmovl 24(%rsp), %edi");
            self.emit("\tmovq %r11, %rsi");
            self.emit("\tmovl %edx, %edx");
            self.emit("\tmovl $1, %eax"); // __NR_write
            self.emit("\tsyscall");
            self.emit(&format!(".LSX{}so:", ln));
            self.emit("\tleaq kop_iobuf(%rip), %r11"); // syscall merusak r11
            self.emit("\tpopq %r9");
            self.emit("\tpopq %r8");
            self.emit("\ttestq %rax, %rax");
            self.emit(&format!("\tjs .LSX{}e", ln));
            self.emit("\taddl %eax, %r9d"); // penuh/parsial
            self.emit(&format!("\tjmp .LSX{}l", ln));
            self.emit(&format!(".LSX{}e:", ln)); // galat → -1
            self.emit("\taddq $16, %rsp");
            self.emit("\tmovl $-1, %eax");
            self.emit(&format!("\tjmp .LSX{}h", ln));
            self.emit(&format!(".LSX{}f:", ln)); // selesai → 0
            self.emit("\txorl %eax, %eax");
            self.emit("\taddq $16, %rsp");
            self.emit(&format!(".LSX{}h:", ln));
            return 0;
        }
        if (9..=12).contains(&e.ival) || e.ival == 45 || e.ival == 46 {
            let mut a = e.a.as_deref();
            while let Some(arg) = a {
                self.gen_expr(m, arg);
                self.spush();
                a = arg.next.as_deref();
            }
            self.emit("\tsubq $32, %rsp"); // sa + addrlen
            self.emit("\tmovq $0, (%rsp)");
            self.emit("\tmovq $0, 8(%rsp)");
            self.emit("\tmovq $0, 16(%rsp)");
            self.emit("\tmovq $0, 24(%rsp)");
            if e.ival == 9 {
                // bind(fd, ip, port)
                self.emit("\tmovl 40(%rsp), %r8d"); // ip
                self.emit("\tmovl 32(%rsp), %r9d"); // port
                self.emit("\tmovl %r9d, %eax");
                self.emit("\tshrl $8, %eax");
                self.emit("\tmovb %al, 2(%rsp)");
                self.emit("\tmovl %r9d, %eax");
                self.emit("\tmovb %al, 3(%rsp)");
                self.emit("\tmovl $4, %ecx");
                self.emit(&format!(".LSB{}a:", ln));
                self.emit("\tmovl %r8d, %eax");
                self.emit("\tshrl $24, %eax");
                self.emit("\tmovb %al, (%rsp,%rcx)");
                self.emit("\tshll $8, %r8d");
                self.emit("\tincl %ecx");
                self.emit("\tcmpl $8, %ecx");
                self.emit(&format!("\tjne .LSB{}a", ln));
                self.emit("\tmovw $2, (%rsp)");
                self.emit("\tmovl 48(%rsp), %edi"); // fd
                self.emit("\tmovq %rsp, %rsi");
                self.emit("\tmovl $16, %edx");
                self.emit("\tmovl $49, %eax"); // __NR_bind
                self.emit("\tsyscall");
                self.emit("\taddq $32, %rsp");
                self.emit("\taddq $24, %rsp");
                return 0;
            }
            if e.ival == 12 {
                // shutdown(fd, how)
                self.emit("\tmovl 40(%rsp), %edi");
                self.emit("\tmovl 32(%rsp), %esi");
                self.emit("\tmovl $48, %eax"); // __NR_shutdown
                self.emit("\tsyscall");
                self.emit("\taddq $32, %rsp");
                self.emit("\taddq $16, %rsp");
                return 0;
            }
            if e.ival == 45 {
                // sendto packed
                self.emit("\tmovq 32(%rsp), %r10");
                self.emit("\tmovl 48(%rsp), %r8d");
                self.emit("\tmovl 40(%rsp), %r9d");
                self.emit("\tmovl %r9d, %eax");
                self.emit("\tshrl $8, %eax");
                self.emit("\tmovb %al, 2(%rsp)");
                self.emit("\tmovl %r9d, %eax");
                self.emit("\tmovb %al, 3(%rsp)");
                self.emit("\tmovl $4, %ecx");
                self.emit(&format!(".LSDP{}a:", ln));
                self.emit("\tmovl %r8d, %eax");
                self.emit("\tshrl $24, %eax");
                self.emit("\tmovb %al, (%rsp,%rcx)");
                self.emit("\tshll $8, %r8d");
                self.emit("\tincl %ecx");
                self.emit("\tcmpl $8, %ecx");
                self.emit(&format!("\tjne .LSDP{}a", ln));
                self.emit("\tmovw $2, (%rsp)");
                self.emit("\tmovl (%r10), %r11d");
                self.emit("\tcmpl $1200, %r11d");
                self.emit(&format!("\tjle .LSDP{}c", ln));
                self.emit("\tmovl $1200, %r11d");
                self.emit(&format!(".LSDP{}c:", ln));
                self.emit("\tmovl 56(%rsp), %edi");
                self.emit("\tleaq 8(%r10), %rsi");
                self.emit("\tmovl %r11d, %edx");
                self.emit("\txorl %r10d, %r10d");
                self.emit("\tmovq %rsp, %r8");
                self.emit("\tmovl $16, %r9d");
                self.emit("\tmovl $44, %eax");
                self.emit("\tsyscall");
                self.emit("\taddq $32, %rsp");
                self.emit("\taddq $32, %rsp");
                return 0;
            }
            if e.ival == 46 {
                // recvfrom packed
                self.emit("\tmovl $16, 16(%rsp)");
                self.emit("\tmovq 40(%rsp), %r10");
                self.emit("\tmovl (%r10), %r11d");
                self.emit("\tcmpl $1200, %r11d");
                self.emit(&format!("\tjle .LSFP{}c", ln));
                self.emit("\tmovl $1200, %r11d");
                self.emit(&format!(".LSFP{}c:", ln));
                self.emit("\tmovl 48(%rsp), %edi");
                self.emit("\tleaq 8(%r10), %rsi");
                self.emit("\tmovl %r11d, %edx");
                self.emit("\txorl %r10d, %r10d");
                self.emit("\tmovq %rsp, %r8");
                self.emit("\tleaq 16(%rsp), %r9");
                self.emit("\tmovl $45, %eax");
                self.emit("\tsyscall");
                self.emit("\ttestq %rax, %rax");
                self.emit(&format!("\tjs .LSFP{}e", ln));
                self.emit("\tmovq 32(%rsp), %r11");
                self.emit("\tmovzbl 4(%rsp), %edx");
                self.emit("\tshll $24, %edx");
                self.emit("\tmovzbl 5(%rsp), %esi");
                self.emit("\tshll $16, %esi");
                self.emit("\torl %esi, %edx");
                self.emit("\tmovzbl 6(%rsp), %esi");
                self.emit("\tshll $8, %esi");
                self.emit("\torl %esi, %edx");
                self.emit("\tmovzbl 7(%rsp), %esi");
                self.emit("\torl %esi, %edx");
                self.emit("\tmovzbl 2(%rsp), %esi");
                self.emit("\tshll $8, %esi");
                self.emit("\tmovzbl 3(%rsp), %edi");
                self.emit("\torl %edi, %esi");
                self.emit("\tmovq %rdx, 8(%r11)");
                self.emit("\tmovq %rsi, 16(%r11)");
                self.emit(&format!(".LSFP{}e:", ln));
                self.emit("\taddq $32, %rsp");
                self.emit("\taddq $24, %rsp");
                return 0;
            }
            if e.ival == 10 {
                // sendto(fd,ip,port,buf)
                self.emit("\tmovq 32(%rsp), %r10"); // buf
                self.emit("\tmovl 48(%rsp), %r8d"); // ip
                self.emit("\tmovl 40(%rsp), %r9d"); // port
                self.emit("\tmovl %r9d, %eax");
                self.emit("\tshrl $8, %eax");
                self.emit("\tmovb %al, 2(%rsp)");
                self.emit("\tmovl %r9d, %eax");
                self.emit("\tmovb %al, 3(%rsp)");
                self.emit("\tmovl $4, %ecx");
                self.emit(&format!(".LSD{}a:", ln));
                self.emit("\tmovl %r8d, %eax");
                self.emit("\tshrl $24, %eax");
                self.emit("\tmovb %al, (%rsp,%rcx)");
                self.emit("\tshll $8, %r8d");
                self.emit("\tincl %ecx");
                self.emit("\tcmpl $8, %ecx");
                self.emit(&format!("\tjne .LSD{}a", ln));
                self.emit("\tmovw $2, (%rsp)");
                // pak ke kop_iobuf, cap 240
                self.emit("\tmovl (%r10), %r11d"); // len
                self.emit("\tcmpl $1200, %r11d");
                self.emit(&format!("\tjle .LSD{}c", ln));
                self.emit("\tmovl $1200, %r11d");
                self.emit(&format!(".LSD{}c:", ln));
                self.emit("\tleaq kop_iobuf(%rip), %rbx");
                self.emit("\txorl %ecx, %ecx");
                self.emit(&format!(".LSD{}k:", ln));
                self.emit("\tcmpl %r11d, %ecx");
                self.emit(&format!("\tjge .LSD{}f", ln));
                self.emit("\tmovl %ecx, %eax");
                self.emit("\tshlq $3, %rax");
                self.emit("\tmovq 8(%r10,%rax), %rax");
                self.emit("\tmovb %al, (%rbx,%rcx)");
                self.emit("\tincl %ecx");
                self.emit(&format!("\tjmp .LSD{}k", ln));
                self.emit(&format!(".LSD{}f:", ln));
                self.emit("\tmovl 56(%rsp), %edi"); // fd
                self.emit("\tmovq %rbx, %rsi");
                self.emit("\tmovl %r11d, %edx");
                self.emit("\txorl %r10d, %r10d");
                self.emit("\tmovq %rsp, %r8");
                self.emit("\tmovl $16, %r9d");
                self.emit("\tmovl $44, %eax"); // __NR_sendto
                self.emit("\tsyscall");
                self.emit("\taddq $32, %rsp");
                self.emit("\taddq $32, %rsp");
                return 0;
            }
            if e.ival == 11 {
                // recvfrom(fd,buf,from)
                self.emit("\tmovl $16, 16(%rsp)"); // addrlen
                self.emit("\tleaq kop_iobuf(%rip), %rbx");
                self.emit("\tmovl 48(%rsp), %edi"); // fd
                self.emit("\tmovq %rbx, %rsi");
                self.emit("\tmovl $1200, %edx");
                self.emit("\txorl %r10d, %r10d");
                self.emit("\tmovq %rsp, %r8");
                self.emit("\tleaq 16(%rsp), %r9");
                self.emit("\tmovl $45, %eax"); // __NR_recvfrom
                self.emit("\tsyscall");
                self.emit("\ttestq %rax, %rax");
                self.emit(&format!("\tjs .LSF{}e", ln));
                self.emit("\tmovq 40(%rsp), %r10"); // buf
                self.emit("\txorl %ecx, %ecx");
                self.emit(&format!(".LSF{}k:", ln));
                self.emit("\tcmpq %rax, %rcx");
                self.emit(&format!("\tjge .LSF{}f", ln));
                self.emit("\tmovzbl (%rbx,%rcx), %edx");
                self.emit("\tmovl %ecx, %r11d");
                self.emit("\tshlq $3, %r11");
                self.emit("\tmovq %rdx, 8(%r10,%r11)");
                self.emit("\tincl %ecx");
                self.emit(&format!("\tjmp .LSF{}k", ln));
                self.emit(&format!(".LSF{}f:", ln));
                self.emit("\tmovq 32(%rsp), %r11"); // from[]
                self.emit("\tmovzbl 4(%rsp), %edx");
                self.emit("\tshll $24, %edx");
                self.emit("\tmovzbl 5(%rsp), %esi");
                self.emit("\tshll $16, %esi");
                self.emit("\torl %esi, %edx");
                self.emit("\tmovzbl 6(%rsp), %esi");
                self.emit("\tshll $8, %esi");
                self.emit("\torl %esi, %edx");
                self.emit("\tmovzbl 7(%rsp), %esi");
                self.emit("\torl %esi, %edx");
                self.emit("\tmovzbl 2(%rsp), %esi");
                self.emit("\tshll $8, %esi");
                self.emit("\tmovzbl 3(%rsp), %edi");
                self.emit("\torl %edi, %esi");
                self.emit("\tmovq %rdx, 8(%r11)");
                self.emit("\tmovq %rsi, 16(%r11)");
                self.emit(&format!(".LSF{}e:", ln));
                self.emit("\taddq $32, %rsp");
                self.emit("\taddq $24, %rsp");
                return 0;
            }
        }
        if (13..=21).contains(&e.ival) {
            let mut a = e.a.as_deref();
            while let Some(arg) = a {
                self.gen_expr(m, arg);
                self.spush();
                a = arg.next.as_deref();
            }
            if e.ival == 13 {
                // openb(path,flags,mode)
                self.emit("\tmovq 16(%rsp), %r10");
                self.pack_path_bytes_x64(ln, 'a', 0);
                self.emit("\tmovl $-100, %edi");
                self.emit("\tmovq %rbx, %rsi");
                self.emit("\tmovl 8(%rsp), %edx");
                self.emit("\tmovl (%rsp), %r10d");
                self.emit("\tmovl $257, %eax");
                self.emit("\tsyscall");
                self.emit("\taddq $24, %rsp");
                self.par ^= 1;
                return 0;
            }
            if e.ival == 14 {
                // mkdirb(path)
                self.emit("\tmovq (%rsp), %r10");
                self.pack_path_bytes_x64(ln, 'a', 0);
                self.emit("\tmovl $-100, %edi");
                self.emit("\tmovq %rbx, %rsi");
                self.emit("\tmovl $493, %edx");
                self.emit("\tmovl $258, %eax");
                self.emit("\tsyscall");
                self.emit("\taddq $8, %rsp");
                self.par ^= 1;
                return 0;
            }
            if e.ival == 15 {
                // unlinkb(path)
                self.emit("\tmovq (%rsp), %r10");
                self.pack_path_bytes_x64(ln, 'a', 0);
                self.emit("\tmovl $-100, %edi");
                self.emit("\tmovq %rbx, %rsi");
                self.emit("\txorl %edx, %edx");
                self.emit("\tmovl $263, %eax");
                self.emit("\tsyscall");
                self.emit("\taddq $8, %rsp");
                self.par ^= 1;
                return 0;
            }
            if e.ival == 16 {
                // renameb(old,new)
                self.emit("\tmovq 8(%rsp), %r10");
                self.pack_path_bytes_x64(ln, 'a', 0);
                self.emit("\tmovq (%rsp), %r10");
                self.pack_path_bytes_x64(ln, 'b', 2048);
                self.emit("\tmovl $-100, %edi");
                self.emit("\tleaq -2048(%rbx), %rsi");
                self.emit("\tmovl $-100, %edx");
                self.emit("\tmovq %rbx, %r10");
                self.emit("\tmovl $264, %eax");
                self.emit("\tsyscall");
                self.emit("\taddq $16, %rsp");
                return 0;
            }
            if e.ival == 17 {
                // seek(fd,off,whence)
                self.emit("\tmovl 16(%rsp), %edi");
                self.emit("\tmovslq 8(%rsp), %rsi");
                self.emit("\tmovl (%rsp), %edx");
                self.emit("\tmovl $8, %eax");
                self.emit("\tsyscall");
                self.emit("\taddq $24, %rsp");
                self.par ^= 1;
                return 0;
            }
            if e.ival == 18 {
                // time()
                self.emit("\tsubq $16, %rsp");
                self.emit("\txorl %edi, %edi");
                self.emit("\tmovq %rsp, %rsi");
                self.emit("\tmovl $228, %eax");
                self.emit("\tsyscall");
                self.emit("\tmovq (%rsp), %rax");
                self.emit("\taddq $16, %rsp");
                return 0;
            }
            if e.ival == 19 {
                // mono() ms
                self.emit("\tsubq $16, %rsp");
                self.emit("\tmovl $1, %edi");
                self.emit("\tmovq %rsp, %rsi");
                self.emit("\tmovl $228, %eax");
                self.emit("\tsyscall");
                self.emit("\tmovq (%rsp), %r8");
                self.emit("\timulq $1000, %r8, %r8");
                self.emit("\tmovq 8(%rsp), %rax");
                self.emit("\txorl %edx, %edx");
                self.emit("\tmovq $1000000, %rcx");
                self.emit("\tdivq %rcx");
                self.emit("\taddq %r8, %rax");
                self.emit("\taddq $16, %rsp");
                return 1;
            }
            if e.ival == 20 {
                // sleep(ms)
                self.emit("\tmovq (%rsp), %rax");
                self.emit("\tmovq $1000, %rcx");
                self.emit("\txorl %edx, %edx");
                self.emit("\tdivq %rcx");
                self.emit("\tsubq $16, %rsp");
                self.emit("\tmovq %rax, (%rsp)");
                self.emit("\timulq $1000000, %rdx, %rdx");
                self.emit("\tmovq %rdx, 8(%rsp)");
                self.emit("\tmovq %rsp, %rdi");
                self.emit("\txorl %esi, %esi");
                self.emit("\tmovl $35, %eax");
                self.emit("\tsyscall");
                self.emit("\taddq $16, %rsp");
                self.emit("\taddq $8, %rsp");
                self.par ^= 1;
                self.emit("\txorl %eax, %eax");
                return 0;
            }
            if e.ival == 21 {
                // exit(code)
                self.emit("\tmovl (%rsp), %edi");
                self.emit("\tmovl $60, %eax");
                self.emit("\tsyscall");
                return 0;
            }
        }
        if (22..=24).contains(&e.ival) {
            let mut a = e.a.as_deref();
            while let Some(arg) = a {
                self.gen_expr(m, arg);
                self.spush();
                a = arg.next.as_deref();
            }
            if e.ival == 22 {
                // cat(a,b) → kop_cat_packed (v1.18)
                self.emit("\tmovq 16(%rsp), %rdi"); // a
                self.emit("\tmovq (%rsp), %rsi"); // b
                self.emit("\tcall kop_cat_packed");
                self.emit("\taddq $16, %rsp");
                return 1;
            }
            // sequal / sne → kop_sequal_packed (v1.18)
            self.emit("\tmovq 16(%rsp), %rdi");
            self.emit("\tmovq (%rsp), %rsi");
            self.emit("\tcall kop_sequal_packed");
            self.emit("\taddq $16, %rsp");
            if e.ival == 24 {
                self.emit("\txorl $1, %eax");
            }
            return 0;
        }
        if (25..=32).contains(&e.ival) {
            let mut a = e.a.as_deref();
            while let Some(arg) = a {
                self.gen_expr(m, arg);
                self.spush();
                a = arg.next.as_deref();
            }
            if e.ival == 25 {
                // listen(fd, backlog)
                self.emit("\tmovl 8(%rsp), %edi");
                self.emit("\tmovl (%rsp), %esi");
                self.emit("\tmovl $50, %eax");
                self.emit("\tsyscall");
                self.emit("\taddq $16, %rsp");
                return 0;
            }
            if e.ival == 26 {
                // accept(fd)
                self.emit("\tmovl (%rsp), %edi");
                self.emit("\txorl %esi, %esi");
                self.emit("\txorl %edx, %edx");
                self.emit("\txorl %r10d, %r10d");
                self.emit("\tmovl $288, %eax"); // accept4
                self.emit("\tsyscall");
                self.emit("\taddq $8, %rsp");
                self.par ^= 1;
                return 0;
            }
            if e.ival == 27 {
                // setsockopt
                self.emit("\tmovl 24(%rsp), %edi");
                self.emit("\tmovl 16(%rsp), %esi");
                self.emit("\tmovl 8(%rsp), %edx");
                self.emit("\tmovl (%rsp), %r10d");
                self.emit("\tsubq $16, %rsp");
                self.emit("\tmovl %r10d, (%rsp)");
                self.emit("\tmovq %rsp, %r10");
                self.emit("\tmovl $54, %eax");
                self.emit("\tsyscall");
                self.emit("\taddq $16, %rsp");
                self.emit("\taddq $32, %rsp");
                return 0;
            }
            if e.ival == 28 {
                // memmark
                self.emit("\tmovl kop_arena_used(%rip), %eax");
                return 0;
            }
            if e.ival == 29 {
                // memreset
                self.emit("\tmovl (%rsp), %eax");
                self.emit("\tleaq kop_arena_used(%rip), %rcx");
                self.emit("\tcmpl $0, %eax");
                self.emit(&format!("\tjge .LMRX{}P", ln));
                self.emit("\txorl %eax, %eax");
                self.emit(&format!(".LMRX{}P:", ln));
                self.emit("\tmovq (%rcx), %rdx");
                self.emit("\tcmpq %rdx, %rax");
                self.emit(&format!("\tjle .LMRX{}S", ln));
                self.emit("\tmovq %rdx, %rax");
                self.emit(&format!(".LMRX{}S:", ln));
                self.emit("\tmovq %rax, (%rcx)");
                self.emit("\taddq $8, %rsp");
                self.par ^= 1;
                return 0;
            }
            if e.ival == 30 {
                // argc
                self.emit("\tmovl kop_argc(%rip), %eax");
                return 0;
            }
            let need = self.par;
            if need != 0 {
                self.emit("\tsubq $8, %rsp");
                self.par ^= 1;
            }
            let arg_off = if need != 0 { 8 } else { 0 };
            if e.ival == 31 {
                // argv(i)
                self.emit(&format!("\tmovl {}(%rsp), %eax", arg_off));
                self.emit("\tleaq kop_argc(%rip), %rcx");
                self.emit("\tcmpl (%rcx), %eax");
                self.emit(&format!("\tjae .LAVX{}E", ln));
                self.emit("\tleaq kop_argv(%rip), %rcx");
                self.emit("\tmovq (%rcx), %rcx");
                self.emit("\tmovslq %eax, %rax");
                self.emit("\tmovq (%rcx,%rax,8), %rdi");
                self.emit("\tcall kop_str_from_cstr");
                self.emit(&format!("\tjmp .LAVX{}D", ln));
                self.emit(&format!(".LAVX{}E:", ln));
                self.emit("\tleaq .Lempty_str(%rip), %rdi");
                self.emit("\tcall kop_str_from_cstr");
                self.emit(&format!(".LAVX{}D:", ln));
                if need != 0 {
                    self.emit("\taddq $8, %rsp");
                }
                self.emit("\taddq $8, %rsp");
                self.par ^= if need != 0 { 0 } else { 1 };
                return 1;
            }
            if e.ival == 32 {
                // getenv
                self.emit(&format!("\tmovq {}(%rsp), %r10", arg_off));
                self.pack_path_bytes_x64(ln, 'g', 0);
                self.emit("\tleaq kop_iobuf(%rip), %rdi");
                self.emit("\tcall getenv@PLT");
                self.emit("\ttestq %rax, %rax");
                self.emit(&format!("\tje .LGEX{}E", ln));
                self.emit("\tmovq %rax, %rdi");
                self.emit("\tcall kop_str_from_cstr");
                self.emit(&format!("\tjmp .LGEX{}D", ln));
                self.emit(&format!(".LGEX{}E:", ln));
                self.emit("\tleaq .Lempty_str(%rip), %rdi");
                self.emit("\tcall kop_str_from_cstr");
                self.emit(&format!(".LGEX{}D:", ln));
                if need != 0 {
                    self.emit("\taddq $8, %rsp");
                }
                self.emit("\taddq $8, %rsp");
                self.par ^= if need != 0 { 0 } else { 1 };
                return 1;
            }
        }
        if e.ival == 44 {
            // recv1 packed
            self.gen_expr(m, e.a.as_ref().unwrap());
            self.spush();
            self.gen_expr(m, e.a.as_ref().unwrap().next.as_deref().unwrap());
            self.spush();
            self.emit("\tmovq (%rsp), %r10");
            self.emit("\tmovl (%r10), %r11d");
            self.emit("\tcmpl $4000, %r11d");
            self.emit(&format!("\tjle .LR1P{}c", ln));
            self.emit("\tmovl $4000, %r11d");
            self.emit(&format!(".LR1P{}c:", ln));
            self.emit("\tmovl 8(%rsp), %edi");
            self.emit("\tleaq 8(%r10), %rsi");
            self.emit("\tmovl %r11d, %edx");
            self.emit("\txorl %eax, %eax");
            self.emit("\tsyscall");
            self.emit("\taddq $16, %rsp");
            return 0;
        }
        if e.ival == 33 {
            // recv1(fd, buf)
            self.gen_expr(m, e.a.as_ref().unwrap());
            self.spush();
            self.gen_expr(m, e.a.as_ref().unwrap().next.as_deref().unwrap());
            self.spush();
            self.emit("\tmovq (%rsp), %r10"); // buf
            self.emit("\tmovl 8(%rsp), %edi"); // fd
            self.emit("\tmovl (%r10), %r11d"); // len
            self.emit("\tcmpl $4000, %r11d");
            self.emit(&format!("\tjle .LR1X{}c", ln));
            self.emit("\tmovl $4000, %r11d");
            self.emit(&format!(".LR1X{}c:", ln));
            self.emit("\tleaq kop_iobuf(%rip), %rsi");
            self.emit("\tmovl %r11d, %edx");
            self.emit("\txorl %eax, %eax");
            self.emit("\tsyscall");
            self.emit("\ttestq %rax, %rax");
            self.emit(&format!("\tjle .LR1X{}d", ln));
            self.emit("\tmovl %eax, %r12d");
            self.emit("\txorl %ecx, %ecx");
            self.emit(&format!(".LR1X{}k:", ln));
            self.emit("\tcmpl %r12d, %ecx");
            self.emit(&format!("\tjge .LR1X{}f", ln));
            self.emit("\tmovzbl (%rsi,%rcx), %edx");
            self.emit("\tmovslq %ecx, %rax");
            self.emit("\tshlq $3, %rax");
            self.emit("\tmovq %rdx, 8(%r10,%rax)");
            self.emit("\tincl %ecx");
            self.emit(&format!("\tjmp .LR1X{}k", ln));
            self.emit(&format!(".LR1X{}f:", ln));
            self.emit("\tmovl %r12d, %eax");
            self.emit(&format!(".LR1X{}d:", ln));
            self.emit("\taddq $16, %rsp");
            return 0;
        }
        if e.ival == 39 {
            // pollfd(fds, revents, ms)
            self.gen_expr(m, e.a.as_ref().unwrap());
            self.spush();
            self.gen_expr(m, e.a.as_ref().unwrap().next.as_deref().unwrap());
            self.spush();
            self.gen_expr(m, e.a.as_ref().unwrap().next.as_deref().unwrap().next.as_deref().unwrap());
            self.spush();
            let pad = self.par;
            if pad != 0 {
                self.emit("\tsubq $8, %rsp");
            }
            self.emit("\tsubq $512, %rsp");
            let aoff = 512 + pad;
            self.emit(&format!("\tmovq {}(%rsp), %r10", aoff + 16)); // fds
            self.emit("\tmovl (%r10), %r9d");
            self.emit("\tcmpl $64, %r9d");
            self.emit(&format!("\tjle .LPFX{}c", ln));
            self.emit("\tmovl $64, %r9d");
            self.emit(&format!(".LPFX{}c:", ln));
            self.emit(&format!("\tmovl %r9d, {}(%rsp)", aoff - 8)); // simpan n
            self.emit("\txorl %ecx, %ecx");
            self.emit(&format!(".LPFX{}l:", ln));
            self.emit("\tcmpl %r9d, %ecx");
            self.emit(&format!("\tjge .LPFX{}d", ln));
            self.emit("\tmovslq %ecx, %rax");
            self.emit("\tmovl 8(%r10,%rax,8), %edx");
            self.emit("\tmovq %rax, %r11");
            self.emit("\tshlq $3, %r11");
            self.emit("\tmovl %edx, (%rsp,%r11)");
            self.emit("\tmovw $1, 4(%rsp,%r11)");
            self.emit("\tmovw $0, 6(%rsp,%r11)");
            self.emit("\tincl %ecx");
            self.emit(&format!("\tjmp .LPFX{}l", ln));
            self.emit(&format!(".LPFX{}d:", ln));
            self.emit("\tmovq %rsp, %rdi");
            self.emit(&format!("\tmovl {}(%rsp), %esi", aoff - 8));
            self.emit(&format!("\tmovl {}(%rsp), %edx", aoff));
            self.emit("\tcall poll@PLT");
            self.emit(&format!("\tmovl {}(%rsp), %r9d", aoff - 8));
            self.emit(&format!("\tmovq {}(%rsp), %r10", aoff + 8)); // revents
            self.emit("\txorl %ecx, %ecx");
            self.emit("\txorl %eax, %eax");
            self.emit(&format!(".LPFX{}k:", ln));
            self.emit("\tcmpl %r9d, %ecx");
            self.emit(&format!("\tjge .LPFX{}f", ln));
            self.emit("\tmovslq %ecx, %r11");
            self.emit("\tshlq $3, %r11");
            self.emit("\tmovzwl 6(%rsp,%r11), %esi");
            self.emit("\txorl %edi, %edi");
            self.emit("\ttestw %si, %si");
            self.emit(&format!("\tje .LPFX{}n2", ln));
            self.emit("\ttestw $1, %si");
            self.emit(&format!("\tje .LPFX{}n1", ln));
            self.emit("\tmovl $1, %edi");
            self.emit(&format!(".LPFX{}n1:", ln));
            self.emit("\ttestw $56, %si");
            self.emit(&format!("\tje .LPFX{}n2", ln));
            self.emit("\torl $2, %edi");
            self.emit(&format!(".LPFX{}n2:", ln));
            self.emit("\tmovq %rdi, 8(%r10,%r11)");
            self.emit("\ttestl %edi, %edi");
            self.emit(&format!("\tje .LPFX{}n", ln));
            self.emit("\tincl %eax");
            self.emit(&format!(".LPFX{}n:", ln));
            self.emit("\tincl %ecx");
            self.emit(&format!("\tjmp .LPFX{}k", ln));
            self.emit(&format!(".LPFX{}f:", ln));
            self.emit("\taddq $512, %rsp");
            if pad != 0 {
                self.emit("\taddq $8, %rsp");
            }
            self.emit("\taddq $24, %rsp");
            self.par ^= 1;
            return 0;
        }
        if e.ival == 38 {
            // settimeout(fd, ms)
            self.gen_expr(m, e.a.as_ref().unwrap());
            self.spush();
            self.gen_expr(m, e.a.as_ref().unwrap().next.as_deref().unwrap());
            self.spush();
            self.emit("\tmovq (%rsp), %rax"); // ms
            self.emit("\txorl %edx, %edx");
            self.emit("\tmovq $1000, %rcx");
            self.emit("\tdivq %rcx"); // rax=detik, rdx=sisa ms
            self.emit("\timulq $1000, %rdx, %rdx");
            self.emit("\tsubq $16, %rsp");
            self.emit("\tmovq %rax, (%rsp)");
            self.emit("\tmovq %rdx, 8(%rsp)");
            self.emit("\tmovl 32(%rsp), %edi"); // fd
            self.emit("\tmovl $1, %esi");
            self.emit("\tmovl $20, %edx"); // SO_RCVTIMEO
            self.emit("\tmovq %rsp, %r10");
            self.emit("\tmovl $16, %r8d");
            self.emit("\tmovl $54, %eax");
            self.emit("\tsyscall");
            self.emit("\tmovl 32(%rsp), %edi");
            self.emit("\tmovl $1, %esi");
            self.emit("\tmovl $21, %edx"); // SO_SNDTIMEO
            self.emit("\tmovq %rsp, %r10");
            self.emit("\tmovl $16, %r8d");
            self.emit("\tmovl $54, %eax");
            self.emit("\tsyscall");
            self.emit("\taddq $16, %rsp");
            self.emit("\taddq $16, %rsp");
            self.par ^= 0;
            return 0;
        }
        if e.ival == 37 {
            // localport(fd)
            self.gen_expr(m, e.a.as_ref().unwrap());
            self.spush();
            self.emit("\tsubq $32, %rsp");
            self.emit("\tmovl $16, (%rsp)");
            self.emit("\tleaq 16(%rsp), %rsi");
            self.emit("\tmovl 32(%rsp), %edi");
            self.emit("\tmovq %rsp, %rdx");
            self.emit("\tmovl $51, %eax"); // getsockname
            self.emit("\tsyscall");
            self.emit("\ttestq %rax, %rax");
            self.emit(&format!("\tjs .LPORTX{}e", ln));
            self.emit("\tmovzbl 18(%rsp), %eax");
            self.emit("\tshll $8, %eax");
            self.emit("\tmovzbl 19(%rsp), %ecx");
            self.emit("\torl %ecx, %eax");
            self.emit(&format!("\tjmp .LPORTX{}d", ln));
            self.emit(&format!(".LPORTX{}e:", ln));
            self.emit("\tmovl $-1, %eax");
            self.emit(&format!(".LPORTX{}d:", ln));
            self.emit("\taddq $48, %rsp");
            self.par ^= 1;
            return 0;
        }
        if e.ival == 34 {
            // setnonblock(fd)
            self.gen_expr(m, e.a.as_ref().unwrap());
            self.spush();
            self.emit("\tmovl (%rsp), %edi");
            self.emit("\tmovl $4, %esi"); // F_SETFL
            self.emit("\tmovl $2048, %edx"); // O_NONBLOCK
            self.emit("\tmovl $72, %eax"); // fcntl
            self.emit("\tsyscall");
            self.emit("\taddq $8, %rsp");
            self.par ^= 1;
            return 0;
        }
        if e.ival == 35 {
            // key()
            self.emit("\txorl %edi, %edi");
            self.emit("\tmovl $4, %esi");
            self.emit("\tmovl $2048, %edx");
            self.emit("\tmovl $72, %eax");
            self.emit("\tsyscall");
            self.emit("\tleaq kop_iobuf(%rip), %rsi");
            self.emit("\txorl %edi, %edi");
            self.emit("\tmovl $1, %edx");
            self.emit("\txorl %eax, %eax"); // read
            self.emit("\tsyscall");
            self.emit("\tcmpq $1, %rax");
            self.emit(&format!("\tjne .LKEYX{}e", ln));
            self.emit("\tleaq kop_iobuf(%rip), %rcx");
            self.emit("\tmovzbl (%rcx), %eax");
            self.emit(&format!("\tjmp .LKEYX{}d", ln));
            self.emit(&format!(".LKEYX{}e:", ln));
            self.emit("\tmovl $-1, %eax");
            self.emit(&format!(".LKEYX{}d:", ln));
            return 0;
        }
        if e.ival == 36 {
            // ttyRaw(on)
            self.gen_expr(m, e.a.as_ref().unwrap());
            self.spush();
            self.emit("\tmovl (%rsp), %edi");
            self.emit("\taddq $8, %rsp");
            self.par ^= 1;
            self.emit("\ttestl %edi, %edi");
            self.emit(&format!("\tje .LTTYX{}s", ln));
            self.emit("\tleaq .Lstty_raw(%rip), %rdi");
            self.emit(&format!("\tjmp .LTTYX{}c", ln));
            self.emit(&format!(".LTTYX{}s:", ln));
            self.emit("\tleaq .Lstty_sane(%rip), %rdi");
            self.emit(&format!(".LTTYX{}c:", ln));
            let pad = self.par;
            if pad != 0 {
                self.emit("\tsubq $8, %rsp");
            }
            self.emit("\tcall system@PLT");
            if pad != 0 {
                self.emit("\taddq $8, %rsp");
            }
            self.emit("\tmovl $0, %eax");
            return 0;
        }
        if e.ival == 40 || e.ival == 41 {
            // v1.18: konversi representasi via helper
            self.gen_expr(m, e.a.as_ref().unwrap());
            self.spush();
            self.emit("\tmovq (%rsp), %rdi");
            self.emit(&format!(
                "\tcall {}",
                if e.ival == 40 { "kop_mkstr" } else { "kop_strbytes" }
            ));
            self.emit("\taddq $16, %rsp");
            return 0;
        }
        if e.ival == 47 || (48..=50).contains(&e.ival) {
            // v1.45: threadspawn(fn) → handle; join/alive/id(handle)
            self.gen_expr(m, e.a.as_ref().unwrap());
            self.spush();
            self.emit("\tmovq (%rsp), %rdi");
            self.emit("\taddq $8, %rsp");
            self.par ^= 1;
            let need = self.par;
            if need != 0 {
                self.emit("\tsubq $8, %rsp");
            }
            if e.ival == 47 {
                self.emit("\tcall kop_thread_spawn");
            } else if e.ival == 48 {
                self.emit("\tcall kop_thread_join");
            } else if e.ival == 49 {
                self.emit("\tcall kop_thread_alive");
            } else {
                self.emit("\tcall kop_thread_id");
            }
            if need != 0 {
                self.emit("\taddq $8, %rsp");
            }
            return if e.ival == 47 { 1 } else { 0 };
        }
        if e.ival == 51 {
            // threadself()
            let need = self.par;
            if need != 0 {
                self.emit("\tsubq $8, %rsp");
            }
            self.emit("\tcall kop_thread_self");
            if need != 0 {
                self.emit("\taddq $8, %rsp");
            }
            return 0;
        }
        if e.ival == 52 {
            // threadyield()
            self.emit("\tmovl $24, %eax"); // __NR_sched_yield
            self.emit("\tsyscall");
            self.emit("\txorl %eax, %eax");
            return 0;
        }
        if (53..=66).contains(&e.ival) {
            // v1.46: channel + mutex (pthread)
            if e.ival == 53 {
                // channew(cap)
                self.gen_expr(m, e.a.as_ref().unwrap());
                self.spush();
                self.emit("\tmovq (%rsp), %rdi");
                self.emit("\taddq $8, %rsp");
                self.par ^= 1;
                let need = self.par;
                if need != 0 {
                    self.emit("\tsubq $8, %rsp");
                }
                self.emit("\tcall kop_chan_new");
                if need != 0 {
                    self.emit("\taddq $8, %rsp");
                }
                return 1;
            }
            if e.ival == 60 {
                // mutexnew()
                let need = self.par;
                if need != 0 {
                    self.emit("\tsubq $8, %rsp");
                }
                self.emit("\tcall kop_mutex_new");
                if need != 0 {
                    self.emit("\taddq $8, %rsp");
                }
                return 1;
            }
            if e.ival == 55 || e.ival == 58 {
                // chanrecv / chanrecvfn
                self.gen_expr(m, e.a.as_ref().unwrap());
                self.spush();
                self.emit("\tmovq (%rsp), %rdi");
                self.emit("\taddq $8, %rsp");
                self.par ^= 1;
                let need = self.par;
                if need != 0 {
                    self.emit("\tsubq $8, %rsp");
                }
                self.emit("\tcall kop_chan_recv");
                if need != 0 {
                    self.emit("\taddq $8, %rsp");
                }
                return 1;
            }
            if e.ival == 54 || e.ival == 59 {
                // chansend / chansendfn
                self.gen_expr(m, e.a.as_ref().unwrap());
                self.spush();
                self.gen_expr(m, e.a.as_ref().unwrap().next.as_deref().unwrap());
                self.spush();
                self.emit("\tmovq 8(%rsp), %rdi"); // handle
                self.emit("\tmovq (%rsp), %rsi"); // payload
                self.emit("\taddq $16, %rsp");
                self.par ^= 0;
                let need = self.par;
                if need != 0 {
                    self.emit("\tsubq $8, %rsp");
                }
                self.emit("\tcall kop_chan_send");
                if need != 0 {
                    self.emit("\taddq $8, %rsp");
                }
                return 0;
            }
            if e.ival == 65 || e.ival == 66 {
                // chanrecvok / chanrecvfnok
                self.gen_expr(m, e.a.as_ref().unwrap());
                self.spush();
                self.gen_expr(m, e.a.as_ref().unwrap().next.as_deref().unwrap());
                self.spush();
                self.emit("\tmovq 8(%rsp), %rdi"); // handle
                self.emit("\tmovq (%rsp), %rsi"); // int[] ok
                self.emit("\taddq $16, %rsp");
                self.par ^= 0;
                let need = self.par;
                if need != 0 {
                    self.emit("\tsubq $8, %rsp");
                }
                self.emit("\tcall kop_chan_recv_ok");
                if need != 0 {
                    self.emit("\taddq $8, %rsp");
                }
                return 1;
            }
            // satu argumen handle: close/len/closed/lock/unlock/trylock
            self.gen_expr(m, e.a.as_ref().unwrap());
            self.spush();
            self.emit("\tmovq (%rsp), %rdi");
            self.emit("\taddq $8, %rsp");
            self.par ^= 1;
            let need = self.par;
            if need != 0 {
                self.emit("\tsubq $8, %rsp");
            }
            if e.ival == 56 {
                self.emit("\tcall kop_chan_close");
            } else if e.ival == 57 {
                self.emit("\tcall kop_chan_len");
            } else if e.ival == 63 {
                self.emit("\tcall kop_chan_closed");
            } else if e.ival == 61 {
                self.emit("\tcall kop_mutex_lock");
            } else if e.ival == 62 {
                self.emit("\tcall kop_mutex_unlock");
            } else {
                self.emit("\tcall kop_mutex_trylock");
            }
            if need != 0 {
                self.emit("\taddq $8, %rsp");
            }
            return 0;
        }
        let mut n = 0i32;
        let mut a = e.a.as_deref();
        while let Some(arg) = a {
            self.gen_expr(m, arg);
            self.spush();
            n += 1;
            a = arg.next.as_deref();
        }
        if e.ival == 0 {
            // socket(domain, type)
            self.emit(&format!("\tmovl {}(%rsp), %edi", (n - 1 - 0) * 8));
            self.emit(&format!("\tmovl {}(%rsp), %esi", (n - 1 - 1) * 8));
            self.emit(&format!("\taddq ${}, %rsp", n * 8));
            self.emit("\txorl %edx, %edx"); // proto
            self.emit("\tmovl $41, %eax"); // __NR_socket
            self.emit("\tsyscall");
        } else if e.ival == 1 {
            // connect(fd, ipBE, port)
            // sockaddr_in 16 byte di stack, lalu syscall
            self.emit(&format!("\tmovl {}(%rsp), %edi", (n - 1 - 0) * 8)); // fd
            self.emit(&format!("\tmovl {}(%rsp), %esi", (n - 1 - 1) * 8)); // ipBE
            self.emit(&format!("\tmovl {}(%rsp), %edx", (n - 1 - 2) * 8)); // port
            self.emit(&format!("\taddq ${}, %rsp", n * 8));
            self.emit("\tpushq $0");
            self.emit("\tpushq $0"); // 16 byte nol
            self.emit("\tandq $-16, %rsp");
            self.emit("\tmovb $2, (%rsp)"); // AF_INET
            self.emit("\tmovl %edx, %eax");
            self.emit("\tshrl $8, %eax");
            self.emit("\tmovb %al, 2(%rsp)"); // port hi
            self.emit("\tmovb %dl, 3(%rsp)"); // port lo
            self.emit("\tmovl %esi, %eax");
            self.emit("\tshrl $24, %eax");
            self.emit("\tmovb %al, 4(%rsp)");
            self.emit("\tmovl %esi, %eax");
            self.emit("\tshrl $16, %eax");
            self.emit("\tmovb %al, 5(%rsp)");
            self.emit("\tmovl %esi, %eax");
            self.emit("\tshrl $8, %eax");
            self.emit("\tmovb %al, 6(%rsp)");
            self.emit("\tmovb %sil, 7(%rsp)");
            self.emit("\tmovq %rsp, %rsi");
            self.emit("\tmovl $16, %edx");
            self.emit("\tmovl $42, %eax"); // __NR_connect
            self.emit("\tsyscall");
            self.emit("\taddq $16, %rsp");
        } else if e.ival == 2 {
            // rdb(fd)
            self.emit(&format!("\tmovl {}(%rsp), %edi", (n - 1) * 8));
            self.emit(&format!("\taddq ${}, %rsp", n * 8));
            self.emit("\tpushq $0"); // buffer 1B
            self.emit("\tpushq $0");
            self.emit("\tmovq %rsp, %rsi");
            self.emit("\tmovl $1, %edx");
            self.emit("\txorl %eax, %eax"); // __NR_read
            self.emit("\tsyscall");
            self.emit("\tcmpq $1, %rax");
            self.emit("\tjne 1f");
            self.emit("\tmovzbq (%rsp), %rax"); // byte 0..255
            self.emit("\tjmp 2f");
            self.emit("1:");
            self.emit("\tmovl $-1, %eax"); // EOF / error
            self.emit("2:");
            self.emit("\taddq $16, %rsp");
        } else if e.ival == 3 {
            // wrb(fd, b)
            self.emit(&format!("\tmovl {}(%rsp), %edi", (n - 1 - 0) * 8)); // fd
            self.emit(&format!("\tmovl {}(%rsp), %esi", (n - 1 - 1) * 8)); // byte
            self.emit(&format!("\taddq ${}, %rsp", n * 8));
            self.emit("\tpushq $0");
            self.emit("\tpushq $0");
            self.emit("\tmovb %sil, (%rsp)");
            self.emit("\tmovq %rsp, %rsi");
            self.emit("\tmovl $1, %edx");
            self.emit("\tmovl $1, %eax"); // __NR_write
            self.emit("\tsyscall");
            self.emit("\taddq $16, %rsp");
            self.emit("\tdecl %eax");
            self.emit("\tjne 1f");
            self.emit("\txorl %eax, %eax");
            self.emit("\tjmp 2f");
            self.emit("1:");
            self.emit("2:");
        } else if e.ival == 4 {
            // close(fd)
            self.emit(&format!("\tmovl {}(%rsp), %edi", (n - 1) * 8));
            self.emit(&format!("\taddq ${}, %rsp", n * 8));
            self.emit("\tmovl $3, %eax"); // __NR_close
            self.emit("\tsyscall");
        }
        0
    }
}

impl GenX64<'_> {
    /// Runtime assembly x64 + data (`gen_x64_rt.inc`).
    fn gen_x64_runtime(&mut self) {
        self.emit(".text");
        // v1.49: kop_throw(rax = nilai) — pulihkan rsp/rbp lalu lompat ke
        // blok catch terdekat. Catatan handler: [0]=prev [8]=rsp
        // [16]=landing pad [24]=rbp [32]=nilai (48 byte per kedalaman).
        self.emit("\t.globl kop_throw");
        self.emit("kop_throw:");
        self.emit("\tleaq kop_exc_top(%rip), %r9");
        self.emit("\tmovq (%r9), %r10");
        self.emit("\ttestq %r10, %r10");
        self.emit("\tje .KuncaughtX");
        self.emit("\tmovq %rax, 32(%r10)");
        self.emit("\tmovq (%r10), %r11");
        self.emit("\tmovq %r11, (%r9)");
        self.emit("\tmovq 8(%r10), %r11");
        self.emit("\tmovq 16(%r10), %r12");
        self.emit("\tmovq 24(%r10), %rbp");
        self.emit("\tmovq %r11, %rsp");
        self.emit("\tmovq 32(%r10), %rax");
        self.emit("\tjmp *%r12");
        self.emit(".KuncaughtX:");
        self.emit("\tleaq .Lmsg_exc(%rip), %rdi");
        self.emit("\tcall puts@PLT");
        self.emit("\tmovl $1, %edi");
        self.emit("\tcall exit@PLT");
        // stub mati: jumlah argumen lambda tidak cocok (dilompati dari jne .Klam).
        // Tanpa label ini linker gagal: `.Klam` hanya didefinisikan di runtime a64.
        self.emit(".Klam:");
        self.emit("\tleaq .Lmsg_lam(%rip), %rdi");
        self.emit("\tcall puts@PLT");
        self.emit("\tmovl $1, %edi");
        self.emit("\tcall exit@PLT");
        self.emit("\t.globl kop_str_from_cstr");
        self.emit("kop_str_from_cstr:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tmovq %rdi, %r10");
        self.emit("\txorl %ecx, %ecx");
        self.emit(".LSCXa:");
        self.emit("\tcmpb $0, (%r10,%rcx)");
        self.emit("\tje .LSCXb");
        self.emit("\tincq %rcx");
        self.emit("\tjmp .LSCXa");
        self.emit(".LSCXb:");
        // v1.18: String packed — 8 byte per slot little-endian
        self.emit("\tpushq %r10");
        self.emit("\tpushq %rcx");
        self.emit("\tleaq 7(%rcx), %rdi");
        self.emit("\tshrq $3, %rdi");
        self.emit("\tshlq $3, %rdi");
        self.emit("\taddq $8, %rdi");
        self.emit("\tcall kopalloc");
        self.emit("\tpopq %rcx");
        self.emit("\tpopq %r10");
        self.emit("\tmovq %rcx, %r9"); // n
        self.emit("\tmovq %rax, %r11"); // dst
        self.emit("\tleaq 7(%r9), %rdx");
        self.emit("\tshrq $3, %rdx"); // slots
        self.emit("\txorl %r8d, %r8d");
        self.emit(".LSCXz:");
        self.emit("\tcmpq %rdx, %r8");
        self.emit("\tjge .LSCXw");
        self.emit("\tmovq $0, 8(%r11,%r8,8)"); // zero slot data (v1.18 fix)
        self.emit("\tincq %r8");
        self.emit("\tjmp .LSCXz");
        self.emit(".LSCXw:");
        self.emit("\tmovq %r9, (%r11)"); // len
        self.emit("\txorl %r8d, %r8d"); // i
        self.emit(".LSCXc:");
        self.emit("\tcmpq %r9, %r8");
        self.emit("\tjge .LSCXd");
        self.emit("\tmovzbl (%r10,%r8), %esi");
        self.emit("\tmovq %r8, %rcx");
        self.emit("\tandq $7, %rcx");
        self.emit("\tshlq $3, %rcx"); // shift
        self.emit("\tshlq %cl, %rsi");
        self.emit("\tmovq %r8, %rdx");
        self.emit("\tshrq $3, %rdx");
        self.emit("\tshlq $3, %rdx");
        self.emit("\taddq $8, %rdx"); // slot offset
        self.emit("\torq %rsi, (%r11,%rdx)");
        self.emit("\tincq %r8");
        self.emit("\tjmp .LSCXc");
        self.emit(".LSCXd:");
        self.emit("\tmovq %r11, %rax");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        // ── v1.18: runtime String packed ─────────────────────────────

        // rdi = int[] byte-per-slot → rax = String packed
        self.emit(".text");
        self.emit("\t.globl kop_mkstr");
        self.emit("kop_mkstr:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %rdi");
        self.emit("\tmovslq (%rdi), %r9"); // n
        self.emit("\tpushq %r9");
        self.emit("\tleaq 7(%r9), %rdi");
        self.emit("\tshrq $3, %rdi");
        self.emit("\tshlq $3, %rdi");
        self.emit("\taddq $8, %rdi");
        self.emit("\tcall kopalloc");
        self.emit("\tpopq %r9");
        self.emit("\tpopq %r10");
        self.emit("\tmovq %rax, %r11"); // dst
        self.emit("\tleaq 7(%r9), %rdx");
        self.emit("\tshrq $3, %rdx"); // slots
        self.emit("\txorl %r8d, %r8d");
        self.emit(".LMKXz:");
        self.emit("\tcmpq %rdx, %r8");
        self.emit("\tjge .LMKXw");
        self.emit("\tmovq $0, 8(%r11,%r8,8)"); // zero slot data (v1.18 fix)
        self.emit("\tincq %r8");
        self.emit("\tjmp .LMKXz");
        self.emit(".LMKXw:");
        self.emit("\tmovq %r9, (%r11)"); // len
        self.emit("\txorl %r8d, %r8d"); // i
        self.emit(".LMKXl:");
        self.emit("\tcmpq %r9, %r8");
        self.emit("\tjge .LMKXd");
        self.emit("\tmovq 8(%r10,%r8,8), %rsi"); // byte
        self.emit("\tcmpq $255, %rsi");
        self.emit("\tja .Kbnd");
        self.emit("\tmovq %r8, %rcx");
        self.emit("\tandq $7, %rcx");
        self.emit("\tshlq $3, %rcx"); // shift
        self.emit("\tshlq %cl, %rsi");
        self.emit("\tmovq %r8, %rdx");
        self.emit("\tshrq $3, %rdx");
        self.emit("\tshlq $3, %rdx");
        self.emit("\taddq $8, %rdx"); // slot offset
        self.emit("\torq %rsi, (%r11,%rdx)");
        self.emit("\tincq %r8");
        self.emit("\tjmp .LMKXl");
        self.emit(".LMKXd:");
        self.emit("\tmovq %r11, %rax");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        // rdi = String packed → rax = int[] byte-per-slot
        self.emit(".text");
        self.emit("\t.globl kop_strbytes");
        self.emit("kop_strbytes:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %rdi");
        self.emit("\tmovslq (%rdi), %r9"); // n
        self.emit("\tpushq %r9");
        self.emit("\tmovq %r9, %rdi");
        self.emit("\tshlq $3, %rdi");
        self.emit("\taddq $8, %rdi");
        self.emit("\tcall kopalloc");
        self.emit("\tpopq %r9");
        self.emit("\tpopq %r10");
        self.emit("\tmovq %r9, (%rax)"); // len
        self.emit("\tmovq %rax, %r11"); // dst
        self.emit("\txorl %r8d, %r8d"); // i
        self.emit(".LSBXl:");
        self.emit("\tcmpq %r9, %r8");
        self.emit("\tjge .LSBXd");
        self.emit("\tmovq %r8, %rdx");
        self.emit("\tshrq $3, %rdx");
        self.emit("\tshlq $3, %rdx");
        self.emit("\taddq $8, %rdx"); // src slot offset
        self.emit("\tmovq (%r10,%rdx), %rsi");
        self.emit("\tmovq %r8, %rcx");
        self.emit("\tandq $7, %rcx");
        self.emit("\tshlq $3, %rcx"); // shift
        self.emit("\tshrq %cl, %rsi");
        self.emit("\tandq $255, %rsi");
        self.emit("\tmovq %r8, %rdx");
        self.emit("\tshlq $3, %rdx");
        self.emit("\taddq $8, %rdx"); // dst offset
        self.emit("\tmovq %rsi, (%r11,%rdx)");
        self.emit("\tincq %r8");
        self.emit("\tjmp .LSBXl");
        self.emit(".LSBXd:");
        self.emit("\tmovq %r11, %rax");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        // rdi, rsi = String packed → rax = concat packed
        self.emit(".text");
        self.emit("\t.globl kop_cat_packed");
        self.emit("kop_cat_packed:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %r12");
        self.emit("\tpushq %r13");
        self.emit("\tpushq %r14");
        self.emit("\tpushq %r15");
        self.emit("\tmovq %rdi, %r10"); // a
        self.emit("\tmovq %rsi, %r11"); // b
        self.emit("\tmovslq (%r10), %r12"); // la
        self.emit("\tmovslq (%r11), %r13"); // lb
        self.emit("\tmovq %r12, %r14");
        self.emit("\taddq %r13, %r14"); // total
        self.emit("\tmovq %r14, %r15");
        self.emit("\taddq $7, %r15");
        self.emit("\tshrq $3, %r15"); // slots
        self.emit("\tpushq %r10");
        self.emit("\tpushq %r11");
        self.emit("\tpushq %r14");
        self.emit("\tpushq %r15");
        self.emit("\tmovq %r15, %rdi");
        self.emit("\tshlq $3, %rdi");
        self.emit("\taddq $8, %rdi");
        self.emit("\tcall kopalloc");
        self.emit("\tpopq %r15");
        self.emit("\tpopq %r14");
        self.emit("\tpopq %r11");
        self.emit("\tpopq %r10");
        self.emit("\tmovq %rax, %r9"); // dst
        self.emit("\tmovq %r15, %rcx"); // slots
        self.emit("\txorl %r8d, %r8d");
        self.emit(".LCXz:");
        self.emit("\tcmpq %rcx, %r8");
        self.emit("\tjge .LCXw");
        self.emit("\tmovq $0, 8(%r9,%r8,8)"); // zero slot data (v1.18 fix)
        self.emit("\tincq %r8");
        self.emit("\tjmp .LCXz");
        self.emit(".LCXw:");
        self.emit("\tmovq %r14, (%r9)"); // len = total
        self.emit("\txorl %r8d, %r8d"); // i (dari a)
        self.emit(".LCXa:");
        self.emit("\tcmpq %r12, %r8");
        self.emit("\tjge .LCXb");
        self.emit("\tmovq %r8, %rdx");
        self.emit("\tshrq $3, %rdx");
        self.emit("\tshlq $3, %rdx");
        self.emit("\taddq $8, %rdx");
        self.emit("\tmovq (%r10,%rdx), %rsi"); // src slot
        self.emit("\tmovq %r8, %rcx");
        self.emit("\tandq $7, %rcx");
        self.emit("\tshlq $3, %rcx"); // src shift
        self.emit("\tshrq %cl, %rsi");
        self.emit("\tandq $255, %rsi");
        self.emit("\tmovq %r8, %rdx");
        self.emit("\tshrq $3, %rdx");
        self.emit("\tshlq $3, %rdx");
        self.emit("\taddq $8, %rdx"); // dst slot offset
        self.emit("\tshlq %cl, %rsi");
        self.emit("\torq %rsi, (%r9,%rdx)");
        self.emit("\tincq %r8");
        self.emit("\tjmp .LCXa");
        self.emit(".LCXb:");
        self.emit("\txorl %r8d, %r8d"); // j (dari b)
        self.emit(".LCXc:");
        self.emit("\tcmpq %r13, %r8");
        self.emit("\tjge .LCXd");
        self.emit("\tmovq %r8, %rdx");
        self.emit("\tshrq $3, %rdx");
        self.emit("\tshlq $3, %rdx");
        self.emit("\taddq $8, %rdx");
        self.emit("\tmovq (%r11,%rdx), %rsi"); // src slot
        self.emit("\tmovq %r8, %rcx");
        self.emit("\tandq $7, %rcx");
        self.emit("\tshlq $3, %rcx"); // src shift
        self.emit("\tshrq %cl, %rsi");
        self.emit("\tandq $255, %rsi");
        self.emit("\tmovq %r8, %rdx");
        self.emit("\taddq %r12, %rdx"); // pos = la + j
        self.emit("\tmovq %rdx, %r15");
        self.emit("\tshrq $3, %rdx");
        self.emit("\tshlq $3, %rdx");
        self.emit("\taddq $8, %rdx"); // dst slot offset
        self.emit("\tmovq %r15, %rcx");
        self.emit("\tandq $7, %rcx");
        self.emit("\tshlq $3, %rcx"); // dst shift
        self.emit("\tshlq %cl, %rsi");
        self.emit("\torq %rsi, (%r9,%rdx)");
        self.emit("\tincq %r8");
        self.emit("\tjmp .LCXc");
        self.emit(".LCXd:");
        self.emit("\tmovq %r9, %rax");
        self.emit("\tpopq %r15");
        self.emit("\tpopq %r14");
        self.emit("\tpopq %r13");
        self.emit("\tpopq %r12");
        self.emit("\tpopq %rbp");
        self.emit("\tret");

        // rdi, rsi = String packed → eax = isi sama (1/0)
        self.emit(".text");
        self.emit("\t.globl kop_sequal_packed");
        self.emit("kop_sequal_packed:");
        self.emit("\tpushq %rbp");
        self.emit("\tmovq %rsp, %rbp");
        self.emit("\tpushq %r12");
        self.emit("\tpushq %r13");
        self.emit("\tmovq %rdi, %r10"); // a
        self.emit("\tmovq %rsi, %r11"); // b
        self.emit("\tmovslq (%r10), %r12"); // la
        self.emit("\tmovslq (%r11), %r13"); // lb
        self.emit("\tcmpq %r13, %r12");
        self.emit("\tjne .LSQXn");
        self.emit("\txorl %r8d, %r8d"); // i
        self.emit(".LSQXl:");
        self.emit("\tcmpq %r12, %r8");
        self.emit("\tjge .LSQXy");
        self.emit("\tmovq %r8, %rdx");
        self.emit("\tshrq $3, %rdx");
        self.emit("\tshlq $3, %rdx");
        self.emit("\taddq $8, %rdx");
        self.emit("\tmovq (%r10,%rdx), %rax"); // slot a
        self.emit("\tmovq %r8, %rcx");
        self.emit("\tandq $7, %rcx");
        self.emit("\tshlq $3, %rcx"); // shift
        self.emit("\tshrq %cl, %rax");
        self.emit("\tandq $255, %rax");
        self.emit("\tmovq (%r11,%rdx), %rsi"); // slot b
        self.emit("\tshrq %cl, %rsi");
        self.emit("\tandq $255, %rsi");
        self.emit("\tcmpq %rsi, %rax");
        self.emit("\tjne .LSQXn");
        self.emit("\tincq %r8");
        self.emit("\tjmp .LSQXl");
        self.emit(".LSQXy:");
        self.emit("\tmovl $1, %eax");
        self.emit("\tjmp .LSQXd");
        self.emit(".LSQXn:");
        self.emit("\txorl %eax, %eax");
        self.emit(".LSQXd:");
        self.emit("\tpopq %r13");
        self.emit("\tpopq %r12");
        self.emit("\tpopq %rbp");
        self.emit("\tret");
    }
}

/// Emits x86-64 assembly for `prog` into `outpath`.
pub fn gen_x64(prog: &Prog, outpath: &str) {
    let mut g = GenX64::new(prog);
    g.run(outpath);
}

/// Returns the x86-64 assembly for `prog` without touching the filesystem.
#[must_use]
pub fn gen_x64_text(prog: &Prog) -> String {
    let mut g = GenX64::new(prog);
    g.render()
}
