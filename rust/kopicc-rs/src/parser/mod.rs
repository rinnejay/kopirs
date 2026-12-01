//! Parser and resolver, ported from `src/parse.c` and its `.inc` parts.
//!
//! `Parser` owns the token stream, the scope stack and the program symbol
//! tables. It mirrors the C globals (`ts`, `ti`, `scope`, `nextslot`,
//! `framebase`, `cur_method`, `g_tvar`, ...) so control flow stays identical.

pub(crate) mod class;
pub(crate) mod expr;
pub(crate) mod resolve;
pub(crate) mod typeexpr;


use crate::ast::*;
use crate::diag;
use crate::diag::die;
use crate::token::*;
use crate::ty::*;
use std::cell::RefCell;
use std::rc::Rc;

/// One entry of the variable scope stack (C `SVar`).
pub(crate) struct SVar {
    /// Variable name.
    name: String,
    /// Frame slot.
    slot: i32,
    /// Declared type.
    ty: u8,
    /// Class name for object references.
    cls: Option<String>,
}

/// The parser state. Public so the driver can hand over the program.
pub struct Parser {
    ts: Vec<Tok>,
    ti: usize,
    /// Program symbol tables.
    pub prog: Prog,
    scope: Vec<SVar>,
    nextslot: i32,
    framebase: i32,
    reg_base: [i32; 32],
    reg_slot: [i32; 32],
    reg_sp: i32,
    cur_method: Option<MethodRef>,
    g_tvar: Option<String>,
    lam_counter: i32,
    loop_depth: i32,
    swtmp_n: i32,
    /// `true` saat mem-parsing file `.kit` (header/abstract): hanya `trait` dan
    /// `enum` yang diizinkan, tidak ada class/struct/impl konkret.
    header_mode: bool,
    /// Fungsi standalone yang sedang di-parse (bukan di dalam class).
    curfn: Option<String>,
    /// Counter untuk anonymous class dari lambda-to-trait.
    lam_class_counter: i32,
    /// Namespace saat ini sedang di-parse (untuk nama yang di-kualifikasi).
    curns: Option<String>,
}

/// Converts a token payload to a `String`.
#[must_use]
pub(crate) fn tok_text(t: &Tok) -> String {
    String::from_utf8_lossy(t.text_bytes()).into_owned()
}

impl Parser {
    /// Parser over a token stream terminated by `T_EOF`.
    #[must_use]
    pub fn new(ts: Vec<Tok>) -> Self {
        Self {
            ts,
            ti: 0,
            prog: Prog::new(),
            scope: Vec::new(),
            nextslot: 0,
            framebase: 0,
            reg_base: [0; 32],
            reg_slot: [0; 32],
            reg_sp: 0,
            cur_method: None,
            g_tvar: None,
            lam_counter: 0,
            loop_depth: 0,
            swtmp_n: 0,
            header_mode: false,
            curfn: None,
            lam_class_counter: 0,
            curns: None,
        }
    }

    /// Mengaktifkan mode header (`.kit`): hanya deklarasi `trait`/`enum` abstrak.
    pub(crate) fn set_header_mode(&mut self) {
        self.header_mode = true;
    }

    // ── token helpers ────────────────────────────────────────────────

    pub(crate) fn set_loc(&mut self) {
        let t = &self.ts[self.ti];
        diag::set(Some(t.file.clone()), t.line as i32, t.col as i32);
    }

    pub(crate) fn peek_info(&mut self) -> Tok {
        self.set_loc();
        self.ts[self.ti].clone()
    }

    /// Current token text, updating the diagnostic location like C `peek()`.
    pub(crate) fn peek_text(&mut self) -> String {
        self.set_loc();
        tok_text(&self.ts[self.ti])
    }

    /// Current token line, updating the diagnostic location like C `peek()`.
    pub(crate) fn peek_line(&mut self) -> u32 {
        self.set_loc();
        self.ts[self.ti].line
    }

    pub(crate) fn at(&self, t: u16) -> bool {
        self.ts[self.ti].ty == t
    }

    pub(crate) fn tokat(&self, d: usize, t: u16) -> bool {
        self.ts.get(self.ti + d).is_some_and(|x| x.ty == t)
    }

    pub(crate) fn advance(&mut self) {
        if self.ts[self.ti].ty != T_EOF {
            self.ti += 1;
        }
    }

    pub(crate) fn expect(&mut self, t: u16, what: &str) {
        if !self.at(t) {
            let line = self.peek_line();
            die(format!("baris {line}: expected {what}"));
        }
        self.advance();
    }

    pub(crate) fn newnode(&self, kind: u8, line: u32) -> Box<Node> {
        let mut n = Node::new(kind, line);
        n.file = diag::file();
        Box::new(n)
    }

    // ── scope ────────────────────────────────────────────────────────

    pub(crate) fn scope_push(&mut self, name: String, slot: i32, ty: u8, cls: Option<String>) {
        let base = usize::try_from(self.framebase.max(0)).unwrap_or(0);
        for v in &self.scope[base..] {
            if v.name == name {
                die(format!(
                    "baris ???: variabel '{name}' dideklarasikan dua kali"
                ));
            }
        }
        self.scope.push(SVar {
            name,
            slot,
            ty,
            cls,
        });
    }

    pub(crate) fn lookup_name(&self, name: &str) -> Option<usize> {
        self.scope.iter().rposition(|s| s.name == name)
    }

    pub(crate) fn resolve_name(&mut self, name: &str, line: u32) -> usize {
        let fb = usize::try_from(self.framebase.max(0)).unwrap_or(0);
        for i in (fb..self.scope.len()).rev() {
            if self.scope[i].name == name {
                return i;
            }
        }
        if self.framebase == 0 {
            die(format!("baris {line}: variabel '{name}' tidak ada di scope"));
        }
        for i in (0..fb).rev() {
            if self.scope[i].name != name {
                continue;
            }
            let hm = self
                .cur_method
                .clone()
                .unwrap_or_else(|| die("internal: capture tanpa metode"));
            let j = {
                let mut m = hm.borrow_mut();
                if m.ncapt >= 32 {
                    drop(m);
                    die(format!(
                        "baris {line}: terlalu banyak variabel yang ditangkap lambda (maks 32)"
                    ));
                }
                let j = m.ncapt;
                m.ncapt += 1;
                m.captslot[j] = i64::from(self.scope[i].slot);
                m.captty[j] = self.scope[i].ty;
                j
            };
            let copy = self.nextslot;
            self.nextslot += 1;
            let ty = self.scope[i].ty;
            let cls = self.scope[i].cls.clone();
            self.scope_push(name.to_string(), copy, ty, cls);
            hm.borrow_mut().capcopy[j] = copy;
            return self.scope.len() - 1;
        }
        die(format!("baris {line}: variabel '{name}' tidak ada di scope"))
    }

    // ── parser-state accessors (used by `resolve`) ───────────────────

    pub(crate) fn scope_len(&self) -> usize {
        self.scope.len()
    }

    pub(crate) fn scope_ty(&self, i: usize) -> u8 {
        self.scope[i].ty
    }

    pub(crate) fn scope_slot(&self, i: usize) -> i32 {
        self.scope[i].slot
    }

    pub(crate) fn scope_truncate(&mut self, n: usize) {
        self.scope.truncate(n);
    }

    pub(crate) fn scope_clear(&mut self) {
        self.scope.clear();
    }

    pub(crate) fn scope_push_public(&mut self, name: String, slot: i32, ty: u8, cls: Option<String>) {
        self.scope_push(name, slot, ty, cls);
    }

    pub(crate) fn nextslot_value(&self) -> i32 {
        self.nextslot
    }

    pub(crate) fn bump_nextslot(&mut self) {
        self.nextslot += 1;
    }

    pub(crate) fn reg_sp_value(&self) -> usize {
        usize::try_from(self.reg_sp).unwrap_or(0)
    }

    pub(crate) fn reg_base_at(&self, i: usize) -> usize {
        usize::try_from(self.reg_base[i]).unwrap_or(0)
    }

    pub(crate) fn reg_slot_at(&self, i: usize) -> i32 {
        self.reg_slot[i]
    }

    pub(crate) fn set_reg(&mut self, base: usize, slot: i32) {
        let sp = usize::try_from(self.reg_sp).unwrap_or(0);
        self.reg_base[sp] = base as i32;
        self.reg_slot[sp] = slot;
        self.reg_sp += 1;
    }

    pub(crate) fn reg_sp_dec(&mut self) {
        self.reg_sp -= 1;
    }

    pub(crate) fn reset_frame(&mut self) {
        self.scope.clear();
        self.framebase = 0;
        self.nextslot = 0;
    }

    pub(crate) fn cur_method_ret(&self) -> u8 {
        self.cur_method
            .as_ref()
            .map_or(T_INT, |m| m.borrow().ret)
    }

    pub(crate) fn lookup_ty(&self, name: &str) -> Option<u8> {
        self.lookup_name(name).map(|i| self.scope[i].ty)
    }

    pub(crate) fn framebase_value(&self) -> i32 {
        self.framebase
    }

    pub(crate) fn set_framebase(&mut self, v: i32) {
        self.framebase = v;
    }

    pub(crate) fn set_nextslot(&mut self, v: i32) {
        self.nextslot = v;
    }

    pub(crate) fn lam_counter_value(&self) -> i32 {
        self.lam_counter
    }

    pub(crate) fn bump_lam_counter(&mut self) {
        self.lam_counter += 1;
    }

    pub(crate) fn method_count(&self) -> i32 {
        self.prog.methods.len() as i32
    }

    pub(crate) fn append_method(&mut self, m: MethodRef) {
        self.prog.methods.push(m);
    }

    // ── types ────────────────────────────────────────────────────────

    pub(crate) fn is_type_tok(&self, t: u16) -> bool {
        matches!(
            t,
            KW_INT
                | KW_BOOL
                | KW_VOID
                | KW_FN
                | KW_STRING
                | KW_LONG
                | KW_DOUBLE
                | KW_FLOAT
                | KW_UINT8
                | KW_UINT16
                | KW_UINT32
                | KW_UINT64
                | KW_BYTE
                | KW_SHORT
                | KW_INT8
                | KW_INT16
        )
    }

    pub(crate) fn type_opt(&mut self) -> u8 {
        if self.at(T_ID)
            && let Some(tv) = self.g_tvar.clone()
                && self.peek_text() == tv {
                    self.advance();
                    return T_TVAR;
                }
        if self.at(T_ID) {
            // Alias modern (Rust/Kotlin): i32, i64, f32, f64, u8..u64, bool.
            let alias = self.peek_text();
            let mapped = match alias.as_str() {
                "i32" => Some(T_INT),
                "i64" | "isize" => Some(T_LONG),
                "f32" => Some(T_FLOAT),
                "f64" => Some(T_DOUBLE),
                "u8" => Some(T_UINT8),
                "u16" => Some(T_UINT16),
                "u32" => Some(T_UINT32),
                "u64" | "usize" => Some(T_UINT64),
                "str" => Some(T_STR),
                "bool" => Some(T_BOOL),
                "any" => Some(T_ARI),
                _ => None,
            };
            if let Some(ty) = mapped {
                self.advance();
                if self.at(u16::from(b'[')) {
                    self.advance();
                    self.expect(u16::from(b']'), "']' setelah '[' pada array");
                    return match ty {
                        T_LONG => T_LNGARR,
                        T_STR => T_STRARR,
                        T_BYTE => T_BYTEARR,
                        T_UINT8 => T_U8ARR,
                        T_DOUBLE => T_DBLARR,
                        T_FLOAT => T_FLTARR,
                        _ => T_ARI,
                    };
                }
                return ty;
            }
        }
        // `option<T>` — nullable wrapper type.
        if self.at(KW_OPTION) {
            self.advance();
            self.expect(u16::from(b'<'), "'<' setelah 'option'");
            let inner = self.type_opt();
            self.expect(u16::from(b'>'), "'>' setelah tipe dalam option<T>");
            return T_OPTION;
        }
        if self.at(KW_OBJECT) {
            self.advance();
            return T_ARI;
        }
        if self.at(KW_INT) {
            self.advance();
            if self.at(u16::from(b'[')) {
                self.advance();
                self.expect(u16::from(b']'), "']' setelah '[' pada int[]");
                return T_ARI;
            }
            return T_INT;
        }
        if self.at(KW_LONG) {
            self.advance();
            if self.at(u16::from(b'[')) {
                self.advance();
                self.expect(u16::from(b']'), "']' setelah '[' pada long[]");
                return T_LNGARR;
            }
            return T_LONG;
        }
        if self.at(KW_DOUBLE) {
            self.advance();
            if self.at(u16::from(b'[')) {
                self.advance();
                self.expect(u16::from(b']'), "']' setelah '[' pada double[]");
                return T_DBLARR;
            }
            return T_DOUBLE;
        }
        if self.at(KW_FLOAT) {
            self.advance();
            if self.at(u16::from(b'[')) {
                self.advance();
                self.expect(u16::from(b']'), "']' setelah '[' pada float[]");
                return T_FLTARR;
            }
            return T_FLOAT;
        }
        if self.at(KW_UINT8) {
            self.advance();
            if self.at(u16::from(b'[')) {
                self.advance();
                self.expect(u16::from(b']'), "']' setelah '[' pada uint8[]");
                return T_U8ARR;
            }
            return T_UINT8;
        }
        if self.at(KW_UINT16) {
            self.advance();
            return T_UINT16;
        }
        if self.at(KW_UINT32) {
            self.advance();
            return T_UINT32;
        }
        if self.at(KW_UINT64) {
            self.advance();
            return T_UINT64;
        }
        if self.at(KW_BYTE) || self.at(KW_INT8) {
            self.advance();
            if self.at(u16::from(b'[')) {
                self.advance();
                self.expect(u16::from(b']'), "']' setelah '[' pada byte[]");
                return T_BYTEARR;
            }
            return T_BYTE;
        }
        if self.at(KW_SHORT) || self.at(KW_INT16) {
            self.advance();
            return T_SHORT;
        }
        if self.at(KW_BOOL) {
            self.advance();
            return T_BOOL;
        }
        if self.at(KW_VOID) {
            self.advance();
            return T_VOID;
        }
        if self.at(KW_FN) {
            self.advance();
            return T_FN;
        }
        if self.at(KW_STRING) {
            self.advance();
            if self.at(u16::from(b'[')) {
                self.advance();
                self.expect(u16::from(b']'), "']' pada String[]");
                return T_STRARR;
            }
            return T_STR;
        }
        let line = self.peek_line();
        die(format!("baris {line}: tipe tidak dikenal"))
    }

    // ── statements ───────────────────────────────────────────────────

    pub(crate) fn block(&mut self) -> Option<Box<Node>> {
        self.expect(u16::from(b'{'), "'{'");
        let mut head: Option<Box<Node>> = None;
        while !self.at(u16::from(b'}')) {
            let s = self.stmt_single();
            append_chain(&mut head, Some(s));
        }
        self.expect(u16::from(b'}'), "'}'");
        head
    }

    pub(crate) fn stmt_or_block(&mut self) -> Option<Box<Node>> {
        if self.at(u16::from(b'{')) {
            return self.block();
        }
        Some(self.stmt_single())
    }

    pub(crate) fn parse_switch(&mut self, line: u32) -> Box<Node> {
        self.advance();
        self.expect(u16::from(b'('), "'(' setelah switch");
        let sel = self.expr();
        self.expect(u16::from(b')'), "')' setelah selector switch");
        self.expect(u16::from(b'{'), "'{' membuka badan switch");

        let mut cases: Vec<(i64, u32, Box<Node>)> = Vec::new();
        let mut dflt: Option<Box<Node>> = None;
        while !self.at(u16::from(b'}')) {
            if self.at(KW_CASE) {
                let cl = self.peek_line();
                self.advance();
                let mut v: i64;
                if self.at(T_ID)
                    && self.tokat(1, u16::from(b'.'))
                    && self.tokat(2, T_ID)
                {
                    let en = self.peek_text();
                    let mem = tok_text(&self.ts[self.ti + 2]);
                    v = self.prog.enum_lookup(&en, &mem).unwrap_or_else(|| {
                        die(format!("baris {cl}: '{en}.{mem}' bukan konstanta enum"))
                    });
                    self.advance();
                    self.advance();
                    self.advance();
                } else {
                    let mut neg = false;
                    if self.at(u16::from(b'-')) {
                        self.advance();
                        neg = true;
                    }
                    if !self.at(T_NUM) {
                        die(format!(
                            "baris {cl}: case harus literal bilangan bulat atau konstanta enum"
                        ));
                    }
                    v = self.ts[self.ti].num;
                    self.advance();
                    if neg {
                        v = -v;
                    }
                }
                self.expect(u16::from(b':'), "':' setelah nilai case");
                for (cv, _, _) in &cases {
                    if *cv == v {
                        die(format!("baris {cl}: case {v} duplikat"));
                    }
                }
                if cases.len() >= 64 {
                    die(format!("baris {cl}: terlalu banyak case (maks 64)"));
                }
                let blk = self.newnode(st::BLOCK, cl);
                let mut blk = blk;
                let mut head: Option<Box<Node>> = None;
                while !self.at(KW_CASE) && !self.at(KW_DEFAULT) && !self.at(u16::from(b'}')) {
                    append_chain(&mut head, Some(self.stmt_single()));
                }
                blk.d = head;
                cases.push((v, cl, blk));
            } else if self.at(KW_DEFAULT) {
                let dl = self.peek_line();
                if dflt.is_some() {
                    die(format!("baris {dl}: default duplikat"));
                }
                self.advance();
                self.expect(u16::from(b':'), "':' setelah default");
                let mut blk = self.newnode(st::BLOCK, dl);
                let mut head: Option<Box<Node>> = None;
                while !self.at(KW_CASE) && !self.at(KW_DEFAULT) && !self.at(u16::from(b'}')) {
                    append_chain(&mut head, Some(self.stmt_single()));
                }
                blk.d = head;
                dflt = Some(blk);
            } else {
                let l = self.peek_line();
                die(format!(
                    "baris {l}: 'case'/'default' diharapkan di dalam switch"
                ));
            }
        }
        self.expect(u16::from(b'}'), "'}' penutup switch");
        if cases.is_empty() && dflt.is_none() {
            die(format!(
                "baris {line}: switch tanpa satu pun case/default"
            ));
        }

        let nm = format!("#sw{}", self.swtmp_n);
        self.swtmp_n += 1;
        let mut decl = self.newnode(st::VAR, line);
        decl.dty = T_INT;
        decl.str_ = Some(nm.clone());
        decl.a = Some(sel);

        let mut chain: Option<Box<Node>> = dflt;
        while let Some((val, cl, body)) = cases.pop() {
            let mut cmp = self.newnode(ex::BIN, cl);
            cmp.str_ = Some("==".into());
            let mut av = self.newnode(ex::VAR, cl);
            av.str_ = Some(nm.clone());
            cmp.a = Some(av);
            let mut lit = self.newnode(ex::INT, cl);
            lit.ival = val;
            lit.dty = T_INT;
            cmp.b = Some(lit);
            let mut iff = self.newnode(st::IF, cl);
            iff.a = Some(cmp);
            iff.b = Some(body);
            iff.c = chain;
            chain = Some(iff);
        }

        let mut wrap = self.newnode(st::BLOCK, line);
        decl.next = chain;
        wrap.d = Some(decl);
        wrap
    }

    pub(crate) fn parse_malloc_size(&mut self, line: u32) -> i64 {
        if !self.at(u16::from(b'<')) {
            return 0;
        }
        self.advance();
        if !self.at(T_NUM) {
            die(format!(
                "baris {line}: malloc<...> butuh angka ukuran (contoh: malloc<64mb>)"
            ));
        }
        let t = self.ts[self.ti].clone();
        if t.numty != T_INT
            && t.numty != T_LONG
            && t.numty != T_UINT32
            && t.numty != T_UINT64
        {
            die(format!("baris {line}: ukuran malloc harus bilangan bulat"));
        }
        if t.num < 0 {
            die(format!("baris {line}: ukuran malloc tidak boleh negatif"));
        }
        let n = t.num;
        self.advance();
        let mut mul: i64 = 1024 * 1024;
        if self.at(T_ID) {
            let u = self.peek_text();
            if ieq(&u, "b") {
                mul = 1;
            } else if ieq(&u, "kb") {
                mul = 1024;
            } else if ieq(&u, "mb") {
                mul = 1024 * 1024;
            } else if ieq(&u, "gb") {
                mul = 1024 * 1024 * 1024;
            } else {
                die(format!(
                    "baris {line}: satuan '{u}' tidak dikenal (pakai b, kb, mb, gb)"
                ));
            }
            self.advance();
        }
        self.expect(u16::from(b'>'), "'>' penutup ukuran malloc");
        if n == 0 {
            die(format!(
                "baris {line}: ukuran malloc harus lebih besar dari 0"
            ));
        }
        if n > (4096i64 * 1024 * 1024) / mul {
            die(format!("baris {line}: ukuran malloc maksimum 4096 MB"));
        }
        let bytes = n * mul;
        if bytes < 1024 {
            die(format!("baris {line}: ukuran malloc minimal 1 kb"));
        }
        bytes
    }

    pub(crate) fn parse_malloc(&mut self, line: u32) -> Box<Node> {
        let mut n = self.newnode(st::REGION, line);
        self.advance();
        n.cp = self.parse_malloc_size(line);
        if !self.at(u16::from(b'{')) {
            let l = self.peek_line();
            die(format!(
                "baris {l}: 'malloc' atau 'malloc<...>' harus diikuti '{{'"
            ));
        }
        n.d = self.block();
        n
    }

    pub(crate) fn parse_assignment(&mut self, line: u32, eat_semi: bool) -> Box<Node> {
        let mut n = self.newnode(st::ASSIGN, line);
        n.str_ = Some(self.peek_text());
        self.advance();
        self.expect(u16::from(b'='), "'=' pada assignment");
        n.a = Some(self.expr());
        if eat_semi {
            self.expect(u16::from(b';'), "';'");
        }
        n
    }

    pub(crate) fn compound_assign(&mut self, line: u32, eat_semi: bool) -> Box<Node> {
        let id = self.peek_text();
        self.advance();
        let op = self.ts[self.ti].ty;
        self.advance();
        let mut n = self.newnode(st::ASSIGN, line);
        n.str_ = Some(id.clone());
        let mut selfn = self.newnode(ex::VAR, line);
        selfn.str_ = Some(id);
        let mut bin = self.newnode(ex::BIN, line);
        bin.a = Some(selfn);
        if op == T_PP || op == T_MM {
            bin.str_ = Some(if op == T_PP { "+" } else { "-" }.into());
            let mut one = self.newnode(ex::INT, line);
            one.ival = 1;
            bin.b = Some(one);
        } else if op == T_ANDEQ {
            bin.str_ = Some("&".into());
            bin.b = Some(self.expr());
        } else if op == T_OREQ {
            bin.str_ = Some("|".into());
            bin.b = Some(self.expr());
        } else if op == T_XOREQ {
            bin.str_ = Some("^".into());
            bin.b = Some(self.expr());
        } else if op == T_SHLEQ {
            bin.str_ = Some("<<".into());
            bin.b = Some(self.expr());
        } else if op == T_SHREQ {
            bin.str_ = Some(">>".into());
            bin.b = Some(self.expr());
        } else if op == T_USHREQ {
            bin.str_ = Some(">>>".into());
            bin.b = Some(self.expr());
        } else {
            let c = if op == T_ADDEQ {
                "+"
            } else if op == T_SUBEQ {
                "-"
            } else if op == T_MULEQ {
                "*"
            } else if op == T_DIVEQ {
                "/"
            } else {
                "%"
            };
            bin.str_ = Some(c.into());
            bin.b = Some(self.expr());
        }
        n.a = Some(bin);
        n.cp = 1;
        if eat_semi {
            self.expect(u16::from(b';'), "';'");
        }
        n
    }

    pub(crate) fn is_incuptok(t: u16) -> bool {
        matches!(
            t,
            T_PP | T_MM
                | T_ADDEQ
                | T_SUBEQ
                | T_MULEQ
                | T_DIVEQ
                | T_MODEQ
                | T_ANDEQ
                | T_OREQ
                | T_XOREQ
                | T_SHLEQ
                | T_SHREQ
                | T_USHREQ
        )
    }

    pub(crate) fn call_node(&mut self, line: u32) -> Box<Node> {
        let first = self.peek_text();
        self.advance();
        let mut cls = self.prog.curcls.clone().unwrap_or_default();
        let mut name = first.clone();
        let mut is_pcall = false;
        if self.at(u16::from(b'.')) {
            self.advance();
            name = self.peek_text();
            self.expect(T_ID, "nama metode setelah '.'");
            cls = first;
        } else if self.at(T_DCOLON) {
            // Build qualified name: `A::B::C::...`
            let mut qualified = first.clone();
            while self.at(T_DCOLON) {
                self.advance();
                let part = self.peek_text();
                self.expect(T_ID, "nama setelah '::'");
                qualified = format!("{qualified}::{part}");
            }
            // Check if `A::B::C` is a known class -> constructor call `A::B::C()`
            if self.prog.find_class(&qualified).is_some() && self.at(u16::from(b'(')) {
                // Constructor call: `A::B::C()` -> NEWOBJ
                self.expect(u16::from(b'('), "'(' setelah nama class");
                let mut args: Vec<Box<Node>> = Vec::new();
                if !self.at(u16::from(b')')) {
                    loop {
                        args.push(self.expr());
                        if self.at(u16::from(b',')) {
                            self.advance();
                            continue;
                        }
                        break;
                    }
                }
                self.expect(u16::from(b')'), "')' setelah argumen constructor");
                let narg = args.len() as i64;
                let list = crate::parser::list_from(args);
                let mut n = self.newnode(ex::NEWOBJ, line);
                n.str_ = Some(qualified);
                n.a = list;
                n.ival = narg;
                return n;
            } else {
                // Static method call: `A::B::method()` - last part is method name
                let parts: Vec<&str> = qualified.split("::").collect();
                name = parts.last().unwrap().to_string();
                cls = parts[..parts.len()-1].join("::");
                is_pcall = true;
            }
        }
        let mut n = self.newnode(if is_pcall { ex::PCALL } else { ex::CALL }, line);
        if is_pcall {
            n.cls = Some(cls);
            n.str_ = Some(name);
        } else {
            n.str_ = Some(format!("{cls}.{name}"));
        }
        self.expect(u16::from(b'('), "'(' setelah nama metode");
        let mut args: Vec<Box<Node>> = Vec::new();
        if !self.at(u16::from(b')')) {
            loop {
                if args.len() >= 255 {
                    let l = self.peek_line();
                    die(format!("baris {l}: terlalu banyak argumen (maks 8)"));
                }
                args.push(self.expr());
                if self.at(u16::from(b',')) {
                    self.advance();
                    continue;
                }
                break;
            }
        }
        self.expect(u16::from(b')'), "')' setelah argumen");
        let argc = args.len() as i64;
        let mut list = list_from(args);
        n.a = list.take();
        n.ival = argc;
        n
    }

    pub(crate) fn stmt_single(&mut self) -> Box<Node> {
        let t = self.peek_info();
        let line = t.line;

        match t.ty {
            KW_INT | KW_BOOL | KW_FN | KW_LONG | KW_DOUBLE | KW_FLOAT | KW_UINT8 | KW_UINT16
            | KW_UINT32 | KW_UINT64 | KW_BYTE | KW_SHORT | KW_INT8 | KW_INT16 | KW_STRING => {
                let ty = self.type_opt();
                let mut head: Option<Box<Node>> = None;
                loop {
                    let mut n = self.newnode(st::VAR, line);
                    n.dty = ty;
                    n.str_ = Some(self.peek_text());
                    self.expect(T_ID, "nama variabel");
                    self.expect(
                        u16::from(b'='),
                        "'=' — variabel lokal wajib diinisialisasi",
                    );
                    n.a = Some(self.expr());
                    append_chain(&mut head, Some(n));
                    if self.at(u16::from(b',')) {
                        self.advance();
                        continue;
                    }
                    break;
                }
                self.expect(u16::from(b';'), "';'");
                // Linked chain already assembled; return its head.
                head.unwrap_or_else(|| self.newnode(st::EXPR, line))
            }
            KW_LET => {
                self.advance();
                // `let mut x = ...` is accepted; mutability is not tracked.
                if self.at(T_ID) && matches!(self.peek_text().as_str(), "mut" | "var") {
                    self.advance();
                }
                let mut head: Option<Box<Node>> = None;
                loop {
                    let mut n = self.newnode(st::VAR, line);
                    n.dty = T_INFER;
                    n.str_ = Some(self.peek_text());
                    self.expect(T_ID, "nama variabel setelah let");
                    if self.at(u16::from(b':')) {
                        self.advance();
                        n.dty = self.type_opt();
                    }
                    self.expect(u16::from(b'='), "'=' — `let` wajib punya nilai awal");
                    n.a = Some(self.expr());
                    append_chain(&mut head, Some(n));
                    if self.at(u16::from(b',')) {
                        self.advance();
                        continue;
                    }
                    break;
                }
                self.expect(u16::from(b';'), "';' setelah let");
                head.unwrap_or_else(|| self.newnode(st::EXPR, line))
            }
            KW_IF => {
                let mut n = self.newnode(st::IF, line);
                self.advance();
                self.expect(u16::from(b'('), "'(' setelah if");
                n.a = Some(self.expr());
                self.expect(u16::from(b')'), "')' setelah kondisi if");
                n.b = if self.at(u16::from(b'{')) {
                    self.block()
                } else {
                    Some(self.stmt_single())
                };
                if self.at(KW_ELSE) {
                    self.advance();
                    n.c = if self.at(u16::from(b'{')) {
                        self.block()
                    } else {
                        Some(self.stmt_single())
                    };
                }
                n
            }
            KW_MATCH => {
                self.advance();
                self.expect(u16::from(b'('), "'(' setelah match");
                let mut n = self.newnode(st::MATCH, line);
                n.a = Some(self.expr());
                self.expect(u16::from(b')'), "')' setelah ekspresi match");
                self.expect(u16::from(b'{'), "'{' setelah match");
                // Kumpulkan cabang-case ke Vec, lalu bangun linked list manual.
                // Setiap node arm: .a = pola, .b = badan, .next = arm berikutnya.
                let mut arms: Vec<Box<Node>> = Vec::new();
                while !self.at(u16::from(b'}')) {
                    // case pattern => stmt
                    self.expect(KW_CASE, "harus ada 'case'");
                    let pat = self.expr();
                    self.expect(T_ARROW, "harus ada '=>' setelah pola case");
                    let body = if self.at(u16::from(b'{')) {
                        self.block()
                    } else {
                        Some(self.stmt_single())
                    };
                    let mut arm = self.newnode(st::EXPR, line);
                    arm.a = Some(pat);
                    arm.b = body;
                    arm.next = None;
                    arms.push(arm);
                    if self.at(u16::from(b',')) {
                        self.advance();
                    }
                }
                self.expect(u16::from(b'}'), "'}' tutup match");
                // Bangun linked list dari belakang ke depan.
                let mut head: Option<Box<Node>> = None;
                for mut arm in arms.into_iter().rev() {
                    arm.next = head.take();
                    head = Some(arm);
                }
                n.b = head;
                n
            }
            KW_WHILE => {
                let mut n = self.newnode(st::WHILE, line);
                self.advance();
                self.expect(u16::from(b'('), "'(' setelah while");
                n.a = Some(self.expr());
                self.expect(u16::from(b')'), "')' setelah kondisi while");
                n.b = if self.at(u16::from(b'{')) {
                    self.block()
                } else {
                    Some(self.stmt_single())
                };
                n
            }
            KW_DO => {
                let mut n = self.newnode(st::DO, line);
                self.advance();
                n.b = if self.at(u16::from(b'{')) {
                    self.block()
                } else {
                    Some(self.stmt_single())
                };
                self.expect(KW_WHILE, "'while' setelah badan do");
                self.expect(u16::from(b'('), "'(' setelah while");
                n.a = Some(self.expr());
                self.expect(u16::from(b')'), "')' setelah kondisi do-while");
                self.expect(u16::from(b';'), "';' setelah do-while");
                n
            }
            KW_FOR => {
                let mut n = self.newnode(st::FOR, line);
                self.advance();
                self.expect(u16::from(b'('), "'(' setelah for");
                if self.is_type_tok(self.ts[self.ti].ty) {
                    let mut v = self.newnode(st::VAR, line);
                    v.dty = self.type_opt();
                    v.str_ = Some(self.peek_text());
                    self.expect(T_ID, "nama variabel");
                    self.expect(u16::from(b'='), "'='");
                    v.a = Some(self.expr());
                    n.a = Some(v);
                } else if self.at(u16::from(b';')) {
                    n.a = None;
                } else {
                    n.a = Some(self.parse_assignment(line, false));
                }
                self.expect(u16::from(b';'), "';' setelah init for");
                n.b = if self.at(u16::from(b';')) {
                    None
                } else {
                    Some(self.expr())
                };
                self.expect(u16::from(b';'), "';' setelah kondisi for");
                if !self.at(u16::from(b')')) {
                    let l = self.peek_line();
                    if self.at(T_ID) && self.tokat(1, u16::from(b'=')) {
                        n.c = Some(self.parse_assignment(l, false));
                    } else if self.at(T_ID) && Self::is_incuptok(self.ts[self.ti + 1].ty) {
                        n.c = Some(self.compound_assign(l, false));
                    } else if self.at(T_ID) {
                        let mut ex = self.newnode(st::EXPR, l);
                        ex.a = Some(self.call_node(l));
                        n.c = Some(ex);
                    } else {
                        die(format!("baris {l}: langkah for tidak dikenal"));
                    }
                }
                self.expect(u16::from(b')'), "')' setelah for");
                n.d = if self.at(u16::from(b'{')) {
                    self.block()
                } else {
                    Some(self.stmt_single())
                };
                n
            }
            KW_RETURN => {
                let mut n = self.newnode(st::RETURN, line);
                self.advance();
                if !self.at(u16::from(b';')) {
                    n.a = Some(self.expr());
                }
                self.expect(u16::from(b';'), "';' setelah return");
                n
            }
            KW_BREAK => {
                self.advance();
                self.expect(u16::from(b';'), "';'");
                self.newnode(st::BRK, line)
            }
            KW_CONTINUE => {
                self.advance();
                self.expect(u16::from(b';'), "';'");
                self.newnode(st::CONT, line)
            }
            KW_SWITCH => self.parse_switch(line),
            KW_MALLOC => self.parse_malloc(line),
            KW_THROW => {
                let mut n = self.newnode(st::THROW, line);
                self.advance();
                n.a = Some(self.expr());
                self.expect(u16::from(b';'), "';' setelah throw");
                n
            }
            KW_TRY => {
                let mut n = self.newnode(st::TRY, line);
                self.advance();
                if !self.at(u16::from(b'{')) {
                    die(format!("baris {line}: setelah 'try' butuh '{{'"));
                }
                n.b = self.block();
                self.expect(KW_CATCH, "'catch' setelah blok try");
                self.expect(u16::from(b'('), "'(' setelah catch");
                n.dty = self.type_opt();
                if self.at(T_ID) {
                    n.str_ = Some(self.peek_text());
                    self.advance();
                }
                self.expect(u16::from(b')'), "')' setelah parameter catch");
                if !self.at(u16::from(b'{')) {
                    die(format!("baris {line}: setelah catch(...) butuh '{{'"));
                }
                n.d = self.block();
                n
            }
            KW_THREAD => {
                self.advance();
                let mut tgt: Option<Box<Node>> = None;
                if !self.at(u16::from(b'{')) {
                    let vt = self.ts[self.ti].clone();
                    self.expect(T_ID, "nama variabel handle thread (long)");
                    let mut v = self.newnode(ex::VAR, vt.line);
                    v.str_ = Some(tok_text(&vt));
                    if self.at(u16::from(b'[')) {
                        self.advance();
                        let ix = self.expr();
                        self.expect(u16::from(b']'), "']' setelah indeks target thread");
                        let mut idxn = self.newnode(ex::IDX, vt.line);
                        idxn.a = Some(v);
                        idxn.b = Some(ix);
                        tgt = Some(idxn);
                    } else {
                        tgt = Some(v);
                    }
                }
                if !self.at(u16::from(b'{')) {
                    let l = self.peek_line();
                    die(format!(
                        "baris {l}: setelah target thread butuh '{{' badan thread"
                    ));
                }
                let mut ar = self.newnode(ex::ARROW, line);
                ar.c = None;
                ar.d = self.block();
                let mut n = self.newnode(st::THREAD, line);
                n.a = Some(ar);
                n.b = tgt;
                n
            }
            x if x == u16::from(b'{') => {
                let mut n = self.newnode(st::BLOCK, line);
                n.d = self.block();
                n
            }
            x if x == u16::from(b';') => {
                self.advance();
                let mut n = self.newnode(st::EXPR, line);
                n.a = None;
                n
            }
            _ => self.stmt_tail(t, line),
        }
    }

    fn stmt_tail(&mut self, t: Tok, line: u32) -> Box<Node> {
        // System.out.println / print
        if t.ty == T_ID && tok_text(&t) == "System" {
            self.advance();
            self.expect(u16::from(b'.'), "'.' setelah System");
            self.expect(T_ID, "'out'");
            self.expect(u16::from(b'.'), "'.' setelah out");
            let mut isln = false;
            if self.at(T_ID) && self.peek_text() == "println" {
                isln = true;
                self.advance();
            } else if self.at(T_ID) && self.peek_text() == "print" {
                self.advance();
            } else {
                let l = self.peek_line();
                die(format!(
                    "baris {l}: System.out.println / print"
                ));
            }
            self.expect(u16::from(b'('), "'('");
            let mut n = self.newnode(st::PRINT, line);
            n.ival = i64::from(isln);
            if self.at(TK_STR) && self.tokat(1, u16::from(b')')) {
                n.str_ = Some(self.peek_text());
                self.advance();
            } else {
                n.a = Some(self.expr());
            }
            self.expect(u16::from(b')'), "')' setelah pernyataan print");
            self.expect(u16::from(b';'), "';'");
            return n;
        }

        // Console.println / print / printf / printtable
        if t.ty == T_ID && tok_text(&t) == "Console" {
            self.advance();
            self.expect(u16::from(b'.'), "'.' setelah Console");
            let m = self.peek_text();
            self.expect(T_ID, "nama method Console");
            if m == "printtable" {
                self.expect(u16::from(b'('), "'(' setelah Console.printtable");
                let a = Some(self.expr());
                self.expect(u16::from(b')'), "')' setelah argumen printtable");
                self.expect(u16::from(b';'), "';'");
                let mut n = self.newnode(st::PRINTTBL, line);
                n.a = a;
                return n;
            }
            let mut isln = false;
            if m == "println" {
                isln = true;
            } else if m == "print" || m == "printf" {
                isln = false;
            } else {
                let l = self.peek_line();
                die(format!(
                    "baris {l}: method Console.{m} tidak dikenal (pakai println/print/printf/printtable)"
                ));
            }
            self.expect(u16::from(b'('), "'('");
            let mut n = self.newnode(st::PRINT, line);
            n.ival = i64::from(isln);
            if self.at(TK_STR) && self.tokat(1, u16::from(b')')) {
                n.str_ = Some(self.peek_text());
                self.advance();
            } else {
                n.a = Some(self.expr());
            }
            // `Console.printf("fmt", a, b)` — argumen tambahan diabaikan.
            if m == "printf" {
                while self.at(u16::from(b',')) {
                    self.advance();
                    let _ = self.expr();
                }
            }
            self.expect(u16::from(b')'), "')' setelah pernyataan print");
            self.expect(u16::from(b';'), "';'");
            return n;
        }

        // `wait h;`
        if t.ty == KW_WAIT {
            let mut n = self.newnode(st::EXPR, line);
            n.a = Some(self.expr());
            self.expect(u16::from(b';'), "';' setelah wait");
            return n;
        }

        // generic object declaration: Box<int> b = new Box<int>();
        if t.ty == T_ID && self.tokat(1, u16::from(b'<')) && !self.lambda_ahead() {
            let base = tok_text(&t);
            let gc = self.prog.find_class(&base);
            let is_gen = gc.as_ref().is_some_and(|c| c.borrow().tparam.is_some());
            if is_gen {
                let mut n = self.newnode(st::VAR, line);
                self.advance();
                n.dty = T_ARI;
                n.cls = Some(self.parse_generic_ref(&base, line));
                n.str_ = Some(self.peek_text());
                self.expect(T_ID, "nama variabel");
                self.expect(
                    u16::from(b'='),
                    "'=' — variabel lokal wajib diinisialisasi",
                );
                n.a = Some(self.expr());
                self.expect(u16::from(b';'), "';'");
                return n;
            }
        }

        if t.ty == T_ID && self.tokat(1, T_ID) {
            let name = tok_text(&t);
            if let Some(gc0) = self.prog.find_class(&name) {
                let g = gc0.borrow();
                if g.tparam.is_some() {
                    let gn = g.name.clone();
                    drop(g);
                    die(format!(
                        "baris {line}: class generik '{gn}' butuh argumen tipe (mis. {gn}<int>)"
                    ));
                }
            }
        }

        // class array: MtlMaterial[] mats = new MtlMaterial[n];
        if t.ty == T_ID
            && self.tokat(1, u16::from(b'['))
            && self.tokat(2, u16::from(b']'))
            && self.tokat(3, T_ID)
            && self.tokat(4, u16::from(b'='))
            && self.prog.find_class(&tok_text(&t)).is_some()
        {
            let mut n = self.newnode(st::VAR, line);
            n.dty = T_ARI;
            n.cls = Some(tok_text(&t));
            self.advance();
            self.expect(u16::from(b'['), "'[' pada tipe array class");
            self.expect(u16::from(b']'), "']' pada tipe array class");
            n.str_ = Some(self.peek_text());
            self.expect(T_ID, "nama variabel array");
            self.expect(u16::from(b'='), "'=' setelah nama variabel array");
            n.a = Some(self.expr());
            self.expect(u16::from(b';'), "';' setelah deklarasi array");
            return n;
        }

        // object declaration: P p = new P(); / P p = method();
        if t.ty == T_ID
            && self.tokat(1, T_ID)
            && self.tokat(2, u16::from(b'='))
            && !self.lambda_ahead()
        {
            let mut n = self.newnode(st::VAR, line);
            n.dty = T_ARI;
            n.cls = Some(tok_text(&t));
            self.advance();
            n.str_ = Some(self.peek_text());
            self.expect(T_ID, "nama variabel");
            self.expect(
                u16::from(b'='),
                "'=' — variabel lokal wajib diinisialisasi",
            );
            n.a = Some(self.expr());
            self.expect(u16::from(b';'), "';'");
            return n;
        }

        if t.ty == T_ID {
            self.stmt_ident(t, line)
        } else if t.ty == T_PP || t.ty == T_MM {
            die(format!(
                "baris {line}: bentuk '++x' belum didukung — pakai x = x + 1 atau x++"
            ));
        } else {
            die(format!("baris {line}: statement tidak dikenal"));
        }
    }

    fn stmt_ident(&mut self, t: Tok, line: u32) -> Box<Node> {
        let t2 = self.ts[self.ti + 1].ty;
        if t2 == u16::from(b'=') {
            return self.parse_assignment(line, true);
        }
        if t2 == u16::from(b'.') && self.tokat(2, T_ID) {
            let cname = tok_text(&t);
            let fname = tok_text(&self.ts[self.ti + 2]);
            // `x.unwrap()` — unwrap Option.
            if fname == "unwrap" && self.tokat(3, u16::from(b'(')) {
                self.advance(); // '.'
                self.advance(); // 'unwrap'
                self.expect(u16::from(b'('), "'(' setelah unwrap");
                self.expect(u16::from(b')'), "')' setelah unwrap");
                let mut n = self.newnode(ex::UNWRAP, line);
                let mut obj = self.newnode(ex::VAR, line);
                obj.str_ = Some(cname.clone());
                obj.dty = T_OPTION;
                n.a = Some(obj);
                n.dty = T_INT;
                return n;
            }
            if self.prog.find_class(&cname).is_some()
                && self.prog.find_constfield(&cname, &fname).is_some()
                && Self::is_incuptok(self.ts[self.ti + 3].ty)
            {
                die(format!(
                    "baris {line}: '{cname}.{fname}' konstanta static — tidak bisa diubah"
                ));
            }
            if self.tokat(3, u16::from(b'[')) {
                let mut s = self.newnode(st::IDXASG, line);
                let mut obj = self.newnode(ex::VAR, line);
                obj.str_ = Some(tok_text(&t));
                self.advance();
                self.advance();
                let f1 = self.peek_text();
                self.expect(T_ID, "nama field");
                let mut base = self.newnode(ex::FLD, line);
                base.a = Some(obj);
                base.str_ = Some(f1);
                s.a = Some(base);
                self.expect(u16::from(b'['), "'[' pada p.field[i]");
                s.b = Some(self.expr());
                self.expect(u16::from(b']'), "']' pada p.field[i]");
                self.expect(u16::from(b'='), "'=' pada p.field[i] = v");
                s.c = Some(self.expr());
                self.expect(u16::from(b';'), "';' setelah p.field[i] = v");
                return s;
            }
            let mut isasg = false;
            let mut nfdot = 2;
            if self.tokat(3, u16::from(b'=')) {
                isasg = true;
            } else if self.tokat(3, u16::from(b'.'))
                && self.tokat(4, T_ID)
                && self.tokat(5, u16::from(b'='))
            {
                isasg = true;
                nfdot = 3;
            } else if self.tokat(3, u16::from(b'.'))
                && self.tokat(4, T_ID)
                && self.tokat(5, u16::from(b'('))
            {
                let f = tok_text(&self.ts[self.ti + 2]);
                let m = tok_text(&self.ts[self.ti + 4]);
                die(format!(
                    "baris {line}: pemanggilan method pada field belum didukung — \
                     simpan field ke variabel dulu: Tipe t = p.{f}; lalu t.{m}(...)"
                ));
            }
            if isasg {
                let mut s = self.newnode(st::FLDASG, line);
                let mut obj = self.newnode(ex::VAR, line);
                obj.str_ = Some(tok_text(&t));
                self.advance();
                self.advance();
                let f1 = self.peek_text();
                self.expect(T_ID, "nama field");
                if nfdot == 2 {
                    s.a = Some(obj);
                    s.str_ = Some(f1);
                } else {
                    self.expect(u16::from(b'.'), "'.' pada p.field1.field2");
                    let f2 = self.peek_text();
                    self.expect(T_ID, "nama field kedua");
                    let mut base = self.newnode(ex::FLD, line);
                    base.a = Some(obj);
                    base.str_ = Some(f1);
                    s.a = Some(base);
                    s.str_ = Some(f2);
                }
                self.expect(u16::from(b'='), "'=' pada obj.field = v");
                s.c = Some(self.expr());
                self.expect(u16::from(b';'), "';' setelah obj.field = v");
                return s;
            }
        }
        if t2 == u16::from(b'[') {
            let mut s = self.newnode(st::IDXASG, line);
            let mut arr = self.newnode(ex::VAR, line);
            arr.str_ = Some(tok_text(&t));
            self.advance();
            self.expect(u16::from(b'['), "'[' pada a[i]");
            s.a = Some(arr);
            s.b = Some(self.expr());
            self.expect(u16::from(b']'), "']' pada a[i]");
            self.expect(u16::from(b'='), "'=' pada a[i] = v");
            s.c = Some(self.expr());
            self.expect(u16::from(b';'), "';' setelah a[i] = v");
            return s;
        }
        if Self::is_incuptok(t2) {
            return self.compound_assign(line, true);
        }
        let mut ex = self.newnode(st::EXPR, line);
        ex.a = Some(self.call_node(line));
        // Handle postfix: .method() calls after qualified constructor calls
        // e.g. MyLib::Database().connect()
        while self.at(u16::from(b'.')) {
            self.advance(); // consume '.'
            let mname = self.peek_text();
            self.expect(T_ID, "nama metode setelah '.'");
            self.expect(u16::from(b'('), "'(' setelah nama metode");
            let mut args: Vec<Box<Node>> = Vec::new();
            if !self.at(u16::from(b')')) {
                loop {
                    args.push(self.expr());
                    if self.at(u16::from(b',')) {
                        self.advance();
                        continue;
                    }
                    break;
                }
            }
            self.expect(u16::from(b')'), "')'");
            let narg = args.len() as i64;
            // Get the receiver (previous expression result)
            let receiver = ex.a.take().unwrap();
            // Build method call CALL node with receiver as first arg
            let mut call = self.newnode(ex::CALL, line);
            // Get receiver's qualified name for str_ (e.g. "MyLib::Database.connect")
            let receiver_name = match receiver.kind {
                ex::NEWOBJ => receiver.str_.clone().unwrap_or_default(),
                ex::VAR => receiver.str_.clone().unwrap_or_default(),
                ex::FLD => receiver.str_.clone().unwrap_or_default(),
                _ => String::new(),
            };
            call.str_ = Some(if receiver_name.is_empty() {
                mname.clone()
            } else {
                format!("{receiver_name}.{mname}")
            });
            call.cls = Some(if receiver_name.is_empty() {
                String::new()
            } else {
                receiver_name
            });
            let mut all_args: Vec<Box<Node>> = Vec::new();
            all_args.push(receiver);
            all_args.extend(args);
            call.a = crate::parser::list_from(all_args);
            call.ival = (narg + 1) as i64;
            ex.a = Some(call);
        }
        self.expect(u16::from(b';'), "';' setelah pemanggilan metode");
        ex
    }

    // ── entry ────────────────────────────────────────────────────────

    /// Parses the whole token stream and resolves symbols.
    pub fn parse_all(&mut self) {
        while !self.at(T_EOF) {
            // `.kit` = berkas header/abstract. Konvensi: isinya trait/enum,
            // namun kompiler tidak membatasi (import kelas util seperti F
            // masih diperlukan oleh trait yang menggunakannya).
            if self.at(KW_ENUM) {
                self.parse_enum();
            } else if self.at(KW_TRAIT) {
                self.parse_trait();
            } else if self.at(KW_STRUCT) {
                self.parse_class(true, false);
            } else if self.at(KW_NAMESPACE) {
                self.parse_namespace();
            } else if self.at(KW_FN) {
                self.parse_fn_def();
            } else {
                self.parse_class(false, false);
            }
        }
        self.resolve();
    }

    /// Parses a standalone function definition at the top level:
    /// `fn name(params) : ret { body }` or `fn name(params) { body }`.
    fn parse_fn_def(&mut self) {
        self.advance(); // consume 'fn'
        let line = self.peek_line();
        let name = self.peek_text();
        self.expect(T_ID, "nama fungsi");

        // Prepend namespace prefix for qualified names (e.g. `NS::myFunc`)
        let qualified_name = if let Some(ref ns) = self.prog.curns {
            format!("{ns}::{name}")
        } else {
            name.clone()
        };

        // Check for trait-typed return: `fn name() : TraitName { }`
        let (ret, retcls) = if self.at(u16::from(b':')) || self.at(T_ARROW) {
            self.advance();
            self.parse_fn_ret()
        } else {
            (T_VOID, None)
        };

        self.expect(u16::from(b'('), "'(' setelah nama fungsi");
        let mut params = self.parse_params(None);
        self.expect(u16::from(b')'), "')' setelah parameter");

        let body = self.stmt_or_block();

        let m = Method {
            cls: String::new(), // standalone function has no class
            name: qualified_name.clone(),
            ret,
            retcls,
            params,
            body,
            is_inst: false,
            ..Method::default()
        };
        let m = Rc::new(RefCell::new(m));
        self.prog.fns.insert(0, m.clone());
        // Also add to methods so codegen can find it (mainidx, etc.)
        self.prog.methods.insert(0, m.clone());

        // Set main index if this is main
        if qualified_name == "main" {
            self.prog.mainidx = self.prog.fns.len() as i32 - 1;
        }
    }

    /// Parses a C++-style namespace declaration:
    /// `namespace Name { ... }`
    /// Inside can be: class, trait, enum, struct, namespace, fn declarations.
    fn parse_namespace(&mut self) {
        self.advance(); // consume 'namespace'
        let line = self.peek_line();
        let name = self.peek_text();
        self.expect(T_ID, "nama namespace");

        // Check if namespace already exists
        let ns_ref = if let Some(existing) = self.prog.find_namespace(&name) {
            existing
        } else {
            let ns = NamespaceDef {
                name: name.clone(),
                ..NamespaceDef::default()
            };
            let ns_ref = Rc::new(RefCell::new(ns));
            self.prog.namespaces.insert(0, ns_ref.clone());
            ns_ref
        };

        let saved_ns = self.prog.curns.clone();
        self.prog.curns = Some(name.clone());

        self.expect(u16::from(b'{'), "'{' setelah nama namespace");

        while !self.at(u16::from(b'}')) {
            if self.at(KW_ENUM) {
                self.parse_enum_in_ns(&ns_ref);
            } else if self.at(KW_TRAIT) {
                self.parse_trait_in_ns(&ns_ref);
            } else if self.at(KW_STRUCT) {
                self.parse_class_in_ns(true, &ns_ref);
            } else if self.at(KW_NAMESPACE) {
                self.parse_namespace_in_ns(&ns_ref);
            } else if self.at(KW_FN) {
                self.parse_fn_def_in_ns(&ns_ref);
            } else {
                // Also allow class declarations in namespace
                self.parse_class_in_ns(false, &ns_ref);
            }
        }
        self.expect(u16::from(b'}'), "'}' tutup namespace");

        self.prog.curns = saved_ns;
    }

    /// Parses a class declaration inside a namespace.
    fn parse_class_in_ns(&mut self, is_struct: bool, ns_ref: &NamespaceRef) {
        let ns_name = ns_ref.borrow().name.clone();
        let saved_ns = self.prog.curns.clone();
        self.prog.curns = Some(ns_name.clone());

        self.parse_class(is_struct, false);

        // Register the newly created class in the namespace's vectors
        if let Some(last_class) = self.prog.classes.first().cloned() {
            let cls_name = last_class.borrow().name.clone();
            // Only register if it belongs to this namespace (name starts with ns_name::)
            if cls_name.starts_with(&format!("{ns_name}::")) {
                ns_ref.borrow_mut().classes.push(last_class.clone());
            }
        }

        self.prog.curns = saved_ns;
    }

    /// Parses a trait declaration inside a namespace.
    fn parse_trait_in_ns(&mut self, ns_ref: &NamespaceRef) {
        let ns_name = ns_ref.borrow().name.clone();
        let saved_ns = self.prog.curns.clone();
        self.prog.curns = Some(ns_name.clone());

        self.parse_trait();

        // Register the newly created trait in the namespace's vectors
        if let Some(last_trait) = self.prog.traits.first().cloned() {
            let trait_name = last_trait.borrow().name.clone();
            if trait_name.starts_with(&format!("{ns_name}::")) {
                ns_ref.borrow_mut().traits.push(last_trait.clone());
            }
        }

        self.prog.curns = saved_ns;
    }

    /// Parses an enum declaration inside a namespace.
    fn parse_enum_in_ns(&mut self, ns_ref: &NamespaceRef) {
        let ns_name = ns_ref.borrow().name.clone();
        let saved_ns = self.prog.curns.clone();
        self.prog.curns = Some(ns_name.clone());

        self.parse_enum();

        // Register the newly created enum in the namespace's vectors
        if let Some(last_enum) = self.prog.enums.first().cloned() {
            let enum_name = last_enum.borrow().name.clone();
            if enum_name.starts_with(&format!("{ns_name}::")) {
                ns_ref.borrow_mut().enums.push(last_enum.clone());
            }
        }

        self.prog.curns = saved_ns;
    }

    /// Parses a function definition inside a namespace.
    fn parse_fn_def_in_ns(&mut self, ns_ref: &NamespaceRef) {
        let ns_name = ns_ref.borrow().name.clone();
        let saved_ns = self.prog.curns.clone();
        self.prog.curns = Some(ns_name.clone());

        self.parse_fn_def();

        // Register the newly created function in the namespace's vectors
        if let Some(last_fn) = self.prog.fns.first().cloned() {
            let fn_name = last_fn.borrow().name.clone();
            if fn_name.starts_with(&format!("{ns_name}::")) {
                ns_ref.borrow_mut().fns.push(last_fn.clone());
            }
        }

        self.prog.curns = saved_ns;
    }

    /// Parses a nested namespace declaration.
    fn parse_namespace_in_ns(&mut self, parent_ns_ref: &NamespaceRef) {
        let parent_name = parent_ns_ref.borrow().name.clone();
        let saved_ns = self.prog.curns.clone();
        self.prog.curns = Some(parent_name.clone());

        self.parse_namespace();

        // Register the newly created nested namespace
        if let Some(last_ns) = self.prog.namespaces.first().cloned() {
            let ns_name = last_ns.borrow().name.clone();
            if ns_name.starts_with(&format!("{parent_name}::")) {
                parent_ns_ref.borrow_mut().namespaces.push(last_ns.clone());
            }
        }

        self.prog.curns = saved_ns;
    }
}

fn ieq(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .all(|(x, y)| x.eq_ignore_ascii_case(&y))
}

/// Links a vector of nodes into a chain.
#[allow(clippy::vec_box)]
pub(crate) fn list_from(items: Vec<Box<Node>>) -> Option<Box<Node>> {
    let mut head: Option<Box<Node>> = None;
    for mut item in items {
        item.next = None;
        append_chain(&mut head, Some(item));
    }
    head
}

// Helper so `parse_switch` can move a case body out of the vector without
// cloning the whole subtree.

/// Builds a parser and runs it.
#[must_use]
pub fn parse_all(ts: Vec<Tok>) -> Parser {
    let mut p = Parser::new(ts);
    p.parse_all();
    p
}

/// Builds a parser in *header mode* (`.kit`): hanya `trait`/`enum` yang diizinkan,
/// lalu menjalankannya.
#[must_use]
pub fn parse_all_header(ts: Vec<Tok>) -> Parser {
    let mut p = Parser::new(ts);
    p.set_header_mode();
    p.parse_all();
    p
}

