//! Statement resolution and entry point — port of `parse_resolve.inc`.

use crate::ast::*;
use crate::diag::{self, die};
use crate::parser::Parser;
use crate::ty::*;

/// `String`, `fn` and arrays are arena references.
fn is_ref_ty(t: u8) -> bool {
    t == T_STR || t == T_FN || ty_is_arr(t)
}

impl Parser {
    #[allow(dead_code)]
    fn stmt_has_return(s: &Option<Box<Node>>) -> bool {
        let Some(s) = s else { return false };
        match s.kind {
            st::RETURN => true,
            st::IF => {
                Self::stmt_has_return(&s.b) && (s.c.is_none() || Self::stmt_has_return(&s.c))
            }
            st::DO | st::WHILE => Self::stmt_has_return(&s.b),
            st::FOR => Self::stmt_has_return(&s.d),
            st::BLOCK => Self::stmt_has_return(&s.d),
            st::TRY => {
                if !Self::stmt_has_return(&s.b) {
                    return false;
                }
                s.d.is_some()
            }
            _ => false,
        }
    }

    pub(crate) fn resolve_stmts(&mut self, lst: &mut Option<Box<Node>>) {
        let mut cur = lst.as_deref_mut();
        while let Some(node) = cur {
            self.resolve_stmt(node);
            cur = node.next.as_deref_mut();
        }
    }

    pub(crate) fn resolve_stmt(&mut self, s: &mut Node) {
        // C `resolve_stmt` only refreshes `g_linefile`; `g_line`/`g_col` keep
        // whatever the last parse peek left behind (see `parse_resolve.inc`).
        if let Some(f) = s.file.clone() {
            diag::set_file(Some(f));
        }
        match s.kind {
            st::VAR => {
                if self.scope_len() >= 1020 {
                    die("terlalu banyak variabel lokal");
                }
                let vcls = s.cls.clone();
                if let Some(vc) = &vcls
                    && self.prog.find_class(vc).is_none() {
                        die(format!(
                            "baris {}: tipe class '{}' tidak ada (definisikan class sebelum dipakai)",
                            s.line, vc
                        ));
                    }
                let name = s.str_.clone().unwrap_or_default();
                // `let name = expr;` infers from the initialiser before the
                // name enters the scope, so `let x = x + 1;` reads the outer x.
                let mut inferred = None;
                if s.dty == T_INFER {
                    let t = self.type_expr(s.a.as_deref_mut().unwrap());
                    s.dty = t;
                    inferred = Some(t);
                }
                let dty = s.dty;
                let declslot = self.nextslot_value();
                self.scope_push_public(name, declslot, dty, vcls);
                self.bump_nextslot();
                let mut et = match inferred {
                    Some(t) => t,
                    None => self.type_expr(s.a.as_deref_mut().unwrap()),
                };
                if dty == T_ARI && et == T_STR {
                    self.wrap_conv(s.a.as_deref_mut().unwrap(), "Net.strbytes");
                    et = T_ARI;
                } else if dty == T_STR && et == T_ARI {
                    self.wrap_conv(s.a.as_deref_mut().unwrap(), "Net.mkstr");
                    et = T_STR;
                } else if Self::need_arrconv(dty, et) {
                    et = self.wrap_arrconv(s.a.as_deref_mut().unwrap(), dty);
                }
                if !ty_can_implicit(dty, et) && !self.fits_literal(dty, s.a.as_deref_mut().unwrap())
                {
                    let nm = s.str_.clone().unwrap_or_default();
                    die(format!(
                        "baris {}: inisialisasi '{nm}' tidak cocok dengan tipe deklarasinya (butuh cast)",
                        s.line
                    ));
                }
                s.ival = i64::from(declslot);
            }
            st::ASSIGN => {
                let name = s.str_.clone().unwrap_or_default();
                let vi = self.resolve_name(&name, s.line);
                let vty = self.scope_ty(vi);
                let vslot = self.scope_slot(vi);
                let mut et = self.type_expr(s.a.as_deref_mut().unwrap());
                let compound = s.cp != 0;
                if vty == T_ARI && et == T_STR {
                    self.wrap_conv(s.a.as_deref_mut().unwrap(), "Net.strbytes");
                    et = T_ARI;
                } else if vty == T_STR && et == T_ARI {
                    self.wrap_conv(s.a.as_deref_mut().unwrap(), "Net.mkstr");
                    et = T_STR;
                } else if Self::need_arrconv(vty, et) {
                    et = self.wrap_arrconv(s.a.as_deref_mut().unwrap(), vty);
                }
                if self.reg_sp_value() > 0
                    && is_ref_ty(vty)
                    && is_ref_ty(et)
                    && vi < self.reg_base_at(self.reg_sp_value() - 1)
                {
                    die(format!(
                        "baris {}: nilai rujukan tidak boleh disimpan ke '{name}' yang hidup di luar malloc{{}} (arena blok dibebaskan di akhirnya)",
                        s.line
                    ));
                }
                if !ty_can_implicit(vty, et)
                    && !(compound && ty_is_int(vty) && ty_is_int(et))
                    && !self.fits_literal(vty, s.a.as_deref_mut().unwrap())
                {
                    die(format!(
                        "baris {}: assignment '{name}' tidak cocok tipe (butuh cast)",
                        s.line
                    ));
                }
                s.ival = i64::from(vslot);
                s.dty = vty;
            }
            st::BLOCK => {
                let mks = self.scope_len();
                self.resolve_stmts(&mut s.d);
                self.scope_truncate(mks);
            }
            st::IF => {
                let ct = self.type_expr(s.a.as_deref_mut().unwrap());
                if ct != T_BOOL {
                    die(format!("baris {}: kondisi harus boolean", s.line));
                }
                let mks = self.scope_len();
                self.resolve_stmts(&mut s.b);
                self.scope_truncate(mks);
                if s.c.is_some() {
                    self.resolve_stmts(&mut s.c);
                    self.scope_truncate(mks);
                }
            }
            st::WHILE => {
                let ct = self.type_expr(s.a.as_deref_mut().unwrap());
                if ct != T_BOOL {
                    die(format!("baris {}: kondisi harus boolean", s.line));
                }
                let mks = self.scope_len();
                self.loop_depth += 1;
                self.resolve_stmts(&mut s.b);
                self.loop_depth -= 1;
                self.scope_truncate(mks);
                if s.c.is_some() {
                    self.resolve_stmts(&mut s.c);
                    self.scope_truncate(mks);
                }
            }
            st::DO => {
                let mks = self.scope_len();
                self.loop_depth += 1;
                self.resolve_stmts(&mut s.b);
                self.loop_depth -= 1;
                self.scope_truncate(mks);
                let ct = self.type_expr(s.a.as_deref_mut().unwrap());
                if ct != T_BOOL {
                    die(format!(
                        "baris {}: kondisi do-while harus boolean",
                        s.line
                    ));
                }
            }
            st::FOR => {
                let mks = self.scope_len();
                if s.a.is_some() {
                    self.resolve_stmt(s.a.as_deref_mut().unwrap());
                }
                if s.b.is_some() {
                    let ct = self.type_expr(s.b.as_deref_mut().unwrap());
                    if ct != T_BOOL {
                        die(format!("baris {}: kondisi for harus boolean", s.line));
                    }
                }
                self.loop_depth += 1;
                self.resolve_stmts(&mut s.d);
                self.loop_depth -= 1;
                if s.c.is_some() {
                    self.resolve_stmts(&mut s.c);
                }
                self.scope_truncate(mks);
            }
            st::BRK | st::CONT => {
                if self.loop_depth == 0 {
                    die(format!(
                        "baris {}: '{}' di luar loop",
                        s.line,
                        if s.kind == st::BRK { "break" } else { "continue" }
                    ));
                }
            }
            st::RETURN => {
                if s.a.is_some() {
                    let mut et = self.type_expr(s.a.as_deref_mut().unwrap());
                    let Some(cm) = self.cur_method.clone() else {
                        die("internal: return tanpa metode");
                    };
                    let (mret, is_inst, mretcls) = {
                        let b = cm.borrow();
                        (b.ret, b.is_inst, b.retcls.clone())
                    };
                    let _ = is_inst;
                    if mret == T_ARI && et == T_STR {
                        self.wrap_conv(s.a.as_deref_mut().unwrap(), "Net.strbytes");
                        et = T_ARI;
                    } else if mret == T_STR && et == T_ARI {
                        self.wrap_conv(s.a.as_deref_mut().unwrap(), "Net.mkstr");
                        et = T_STR;
                    } else if Self::need_arrconv(mret, et) {
                        et = self.wrap_arrconv(s.a.as_deref_mut().unwrap(), mret);
                    }
                    if self.reg_sp_value() > 0 && is_ref_ty(et) {
                        die(format!(
                            "baris {}: return bertipe rujukan dari dalam malloc{{}} belum didukung — hitung di dalam blok lalu return setelah blok (arena blok dibebaskan)",
                            s.line
                        ));
                    }
                    if mretcls.as_deref() != Some("Object")
                        && !ty_can_implicit(mret, et)
                        && !self.fits_literal(mret, s.a.as_deref_mut().unwrap())
                    {
                        die(format!(
                            "baris {}: return tidak cocok dengan tipe metode (butuh cast)",
                            s.line
                        ));
                    }
                } else {
                    let mret = self.cur_method_ret();
                    if mret != T_VOID {
                        die(format!(
                            "baris {}: metode ini harus return nilai",
                            s.line
                        ));
                    }
                }
            }
            st::PRINT => {
                if s.str_.is_some() {
                    return;
                }
                let et = self.type_expr(s.a.as_deref_mut().unwrap());
                if !ty_is_num(et) && et != T_BOOL && et != T_ARI && et != T_STR {
                    die(format!(
                        "baris {}: println/print hanya menerima numerik, boolean, atau teks/string literal",
                        s.line
                    ));
                }
            }
            st::PRINTTBL => {
                let et = self.type_expr(s.a.as_deref_mut().unwrap());
                if !ty_is_arr(et) {
                    die(format!(
                        "baris {}: Console.printtable hanya menerima array",
                        s.line
                    ));
                }
            }
            st::MATCH => {
                // Tipe ekspresi match
                if let Some(a) = s.a.as_deref_mut() {
                    let _ = self.type_expr(a);
                }
                // Setiap cabang case: pola dan badan harus tipe yang cocok
                let mut arm = s.b.as_deref_mut();
                while let Some(node) = arm {
                    if let Some(pat) = node.a.as_deref_mut() {
                        let _ = self.type_expr(pat);
                    }
                    self.resolve_stmts(&mut node.b);
                    arm = node.next.as_deref_mut();
                }
            }
            st::EXPR => {
                if s.a.is_some() {
                    let _ = self.type_expr(s.a.as_deref_mut().unwrap());
                }
            }
            st::FLDASG => {
                let fname = s.str_.clone().unwrap_or_default();
                if let Some(a) = s.a.as_deref()
                    && a.kind == ex::VAR {
                        let base = a.str_.clone().unwrap_or_default();
                        if self.lookup_name(&base).is_none()
                            && let Some(cc) = self.prog.find_class(&base) {
                                let ccn = cc.borrow().name.clone();
                                if self.prog.find_constfield(&ccn, &fname).is_some() {
                                    die(format!(
                                        "baris {}: '{ccn}.{fname}' konstanta static — tidak bisa diubah",
                                        s.line
                                    ));
                                }
                            }
                    }
                let f = self.field_of(s.a.as_deref_mut().unwrap(), &fname, s.line);
                let vt = self.type_expr(s.a.as_deref_mut().unwrap());
                if vt != T_ARI && vt != T_STR {
                    let rhs = match s.a.as_deref() {
                        Some(a) if a.kind == ex::VAR => a.str_.clone().unwrap_or_default(),
                        _ => "?".to_string(),
                    };
                    die(format!(
                        "baris {}: ruas kiri '{}.{}' bukan objek",
                        s.line, rhs, fname
                    ));
                }
                let mut et = self.type_expr(s.c.as_deref_mut().unwrap());
                let ft = f.ty;
                if Self::need_arrconv(ft, et) {
                    et = self.wrap_arrconv(s.c.as_deref_mut().unwrap(), ft);
                }
                let ok;
                if f.cls.is_none() && ty_is_arr(ft) {
                    ok = et == ft;
                } else if ft == T_BOOL {
                    ok = et == T_BOOL;
                } else if ft == T_ARI {
                    let mut etcls = self.obj_class(s.c.as_deref_mut().unwrap());
                    if etcls.is_none()
                        && let Some(c) = s.c.as_deref()
                            && c.kind == ex::CALL
                                && let Some(m) = &c.meth {
                                    etcls = m.borrow().retcls.clone();
                                }
                    ok = et == T_ARI
                        && (etcls.is_none()
                            || f.cls.is_none()
                            || etcls.as_deref() == f.cls.as_deref());
                    if !ok
                        && et == T_ARI
                        && etcls.is_some()
                        && f.cls.is_some()
                        && etcls.as_deref() != f.cls.as_deref()
                    {
                        die(format!(
                            "baris {}: penugasan '{}' butuh {}, dapat {}",
                            s.line,
                            fname,
                            f.cls.clone().unwrap_or_default(),
                            etcls.unwrap_or_default()
                        ));
                    }
                } else if ft == T_STR {
                    ok = et == T_STR;
                } else {
                    ok = ty_can_implicit(ft, et)
                        || self.fits_literal(ft, s.c.as_deref_mut().unwrap());
                }
                if !ok {
                    die(format!(
                        "baris {}: penugasan '{}' tidak cocok tipe (butuh cast)",
                        s.line, fname
                    ));
                }
                if self.reg_sp_value() > 0
                    && is_ref_ty(et)
                    && s.a.as_deref().is_some_and(|a| a.kind == ex::VAR)
                    && s.a.as_deref().unwrap().ival
                        < i64::from(self.reg_slot_at(self.reg_sp_value() - 1))
                {
                    die(format!(
                        "baris {}: nilai rujukan tidak boleh disimpan ke field '{}' objek di luar malloc{{}} (arena blok dibebaskan di akhirnya)",
                        s.line, fname
                    ));
                }
                if ty_is_float(ft) && et != ft {
                    let line = s.line;
                    let file = s.file.clone();
                    let mut cv = Node::new(ex::CAST, line);
                    cv.file = file;
                    cv.dty = ft;
                    cv.a = s.c.take();
                    s.c = Some(Box::new(cv));
                }
                let line = s.line;
                let file = s.file.clone();
                let mut idx = Node::new(ex::INT, line);
                idx.file = file;
                idx.ival = i64::from(f.idx);
                idx.dty = T_INT;
                idx.typed = true;
                s.kind = st::IDXASG;
                s.b = Some(Box::new(idx));
                s.str_ = None;
                s.cls = None;
            }
            st::IDXASG => {
                let at = self.type_expr(s.a.as_deref_mut().unwrap());
                if !ty_is_arr(at) {
                    die(format!(
                        "baris {}: penugasan a[i] = v butuh array di ruas kiri",
                        s.line
                    ));
                }
                if self.type_expr(s.b.as_deref_mut().unwrap()) != T_INT {
                    die(format!("baris {}: indeks array harus int", s.line));
                }
                let et = self.type_expr(s.c.as_deref_mut().unwrap());
                if at == T_STRARR && et != T_STR {
                    die(format!(
                        "baris {}: elemen String[] harus String",
                        s.line
                    ));
                }
                if (at == T_DBLARR || at == T_FLTARR) && !ty_is_num(et) {
                    die(format!(
                        "baris {}: elemen {} harus numerik",
                        s.line,
                        if at == T_DBLARR { "double[]" } else { "float[]" }
                    ));
                }
                if at == T_BYTEARR || at == T_U8ARR {
                    if !ty_is_int(et) {
                        die(format!(
                            "baris {}: elemen {} harus integer",
                            s.line,
                            if at == T_BYTEARR { "byte[]" } else { "uint8[]" }
                        ));
                    }
                } else if at != T_STRARR
                    && at != T_DBLARR
                    && at != T_FLTARR
                    && !ty_is_int(et)
                {
                    die(format!(
                        "baris {}: elemen {} harus integer (perlu cast eksplisit)",
                        s.line,
                        if at == T_LNGARR { "long[]" } else { "int[]" }
                    ));
                }
                if self.reg_sp_value() > 0
                    && is_ref_ty(et)
                    && s.a.as_deref().is_some_and(|a| a.kind == ex::VAR)
                    && s.a.as_deref().unwrap().ival
                        < i64::from(self.reg_slot_at(self.reg_sp_value() - 1))
                {
                    let an = s.a.as_deref().and_then(|a| a.str_.clone()).unwrap_or_default();
                    die(format!(
                        "baris {}: nilai rujukan tidak boleh disimpan ke elemen array '{an}' yang hidup di luar malloc{{}} (arena blok dibebaskan di akhirnya)",
                        s.line
                    ));
                }
            }
            st::THREAD => {
                let bt = self.type_expr(s.a.as_deref_mut().unwrap());
                if bt != T_FN {
                    die(format!(
                        "baris {}: badan thread harus blok kode",
                        s.line
                    ));
                }
                let line = s.line;
                let file = s.file.clone();
                let mut call = Node::new(ex::NET, line);
                call.file = file.clone();
                call.ival = 47;
                call.a = s.a.take();
                call.dty = T_LONG;
                call.typed = true;

                let Some(bnode) = s.b.take() else {
                    s.kind = st::EXPR;
                    s.a = Some(Box::new(call));
                    s.dty = T_VOID;
                    return;
                };
                let mut tmp = Node::new(0, line);
                tmp.file = file;
                if bnode.kind == ex::VAR {
                    let name = bnode.str_.clone().unwrap_or_default();
                    let hv = self.lookup_ty(&name);
                    if !matches!(hv, Some(T_LONG) | Some(T_UINT64)) {
                        die(format!(
                            "baris {line}: target thread '{name}' harus variabel long"
                        ));
                    }
                    tmp.kind = st::ASSIGN;
                    tmp.str_ = Some(name);
                    tmp.a = Some(Box::new(call));
                } else if bnode.kind == ex::IDX {
                    let mut arr = bnode.a;
                    let ix = bnode.b;
                    let at = self.type_expr(arr.as_deref_mut().unwrap());
                    if at != T_LNGARR {
                        die(format!(
                            "baris {line}: target thread a[i] harus long[] (handle 64-bit)"
                        ));
                    }
                    tmp.kind = st::IDXASG;
                    tmp.a = arr;
                    tmp.b = ix;
                    tmp.c = Some(Box::new(call));
                } else {
                    die(format!(
                        "baris {line}: target thread harus variabel long atau long[i]"
                    ));
                }
                self.resolve_stmt(&mut tmp);
                let nx = s.next.take();
                *s = tmp;
                s.next = nx;
            }
            st::REGION => {
                if self.reg_sp_value() >= 32 {
                    die(format!(
                        "baris {}: terlalu banyak malloc{{}} bersarang (maks 32)",
                        s.line
                    ));
                }
                let mks = self.scope_len();
                let mksl = self.nextslot_value();
                if mksl >= 1020 {
                    die("terlalu banyak variabel lokal");
                }
                s.ival = i64::from(mksl);
                self.bump_nextslot();
                s.dty = T_INT;
                self.set_reg(mks, mksl);
                self.resolve_stmts(&mut s.d);
                self.reg_sp_dec();
                self.scope_truncate(mks);
            }
            st::THROW => {
                if s.a.is_none() {
                    die(format!("baris {}: throw butuh nilai", s.line));
                }
                let et = self.type_expr(s.a.as_deref_mut().unwrap());
                if et == T_VOID {
                    die(format!(
                        "baris {}: throw tidak menerima nilai void",
                        s.line
                    ));
                }
                s.dty = et;
            }
            st::TRY => {
                let mks = self.scope_len();
                self.resolve_stmts(&mut s.b);
                self.scope_truncate(mks);
                if self.nextslot_value() >= 1020 {
                    die("terlalu banyak variabel lokal");
                }
                let slot = self.nextslot_value();
                s.ival = i64::from(slot);
                self.bump_nextslot();
                if let Some(nm) = s.str_.clone() {
                    let dty = s.dty;
                    self.scope_push_public(nm, slot, dty, None);
                }
                self.resolve_stmts(&mut s.d);
                self.scope_truncate(mks);
            }
            _ => die(format!(
                "resolusi: statement kind={} tidak dikenal",
                s.kind
            )),
        }
    }

    fn collect_cp_stmt(&mut self, s: &mut Option<Box<Node>>) {
        let mut cur = s.as_deref_mut();
        while let Some(n) = cur {
            if let Some(f) = n.file.clone() {
                diag::set_file(Some(f));
            }
            if n.kind == st::PRINT && n.str_.is_some() {
                let st = n.str_.clone().unwrap_or_default();
                n.cp = i64::from(self.prog.cp_push(&st));
            } else if n.kind == st::IF || n.kind == st::WHILE {
                self.collect_cp_stmt(&mut n.b);
                self.collect_cp_stmt(&mut n.c);
            } else if n.kind == st::DO {
                self.collect_cp_stmt(&mut n.b);
            } else if n.kind == st::REGION || n.kind == st::BLOCK {
                self.collect_cp_stmt(&mut n.d);
            } else if n.kind == st::FOR {
                self.collect_cp_stmt(&mut n.a);
                self.collect_cp_stmt(&mut n.d);
                self.collect_cp_stmt(&mut n.c);
            }
            cur = n.next.as_deref_mut();
        }
    }

    pub(crate) fn resolve(&mut self) {
        let ms: Vec<MethodRef> = self.prog.methods.clone();
        for (i, m) in ms.iter().enumerate() {
            m.borrow_mut().index = i as i32;
        }
        self.prog.mainidx = -1;
        for m in &ms {
            let b = m.borrow();
            if b.name == "main"
                && (b.params.is_empty() || b.params.len() == 1)
                && self.prog.mainidx < 0
            {
                self.prog.mainidx = b.index;
            }
        }
        if self.prog.mainidx < 0 {
            die("tidak ada metode main() — butuh 'static void main()' di class mana pun");
        }

        for (i, m) in ms.iter().enumerate() {
            if m.borrow().hidden {
                continue;
            }
            for m2 in ms.iter().skip(i + 1) {
                let (c1, n1) = {
                    let b = m.borrow();
                    (b.cls.clone(), b.name.clone())
                };
                let (c2, n2) = {
                    let b = m2.borrow();
                    (b.cls.clone(), b.name.clone())
                };
                if c1 == c2 && n1 == n2 {
                    die(format!(
                        "metode '{c2}.{n2}' dideklarasikan dua kali — cek duplikat saat import"
                    ));
                }
            }
        }

        self.prog.cpool.clear();

        let ms: Vec<MethodRef> = self.prog.methods.clone();
        for m in ms {
            if m.borrow().hidden {
                continue;
            }
            self.cur_method = Some(m.clone());
            self.scope_clear();
            self.reset_frame();
            let params = m.borrow().params.clone();
            let (mcls, mname) = {
                let b = m.borrow();
                (b.cls.clone(), b.name.clone())
            };
            for p in &params {
                if let Some(pc) = &p.cls {
                    // Accept both class and trait types
                    if self.prog.find_class(pc).is_none() && self.prog.find_trait(pc).is_none() {
                        die(format!(
                            "baris ???: tipe class '{pc}' tidak ada (param metode {mcls}.{mname})"
                        ));
                    }
                    if self
                        .prog
                        .find_class(pc)
                        .is_some_and(|c| c.borrow().tparam.is_some())
                    {
                        die(format!(
                            "baris ???: parameter metode {mcls}.{mname} memakai class generik '{pc}' tanpa argumen tipe (mis. {pc}<int>)"
                        ));
                    }
                }
                let slot = self.nextslot_value();
                self.scope_push_public(p.name.clone(), slot, p.ty, p.cls.clone());
                self.bump_nextslot();
            }
            let nl = self.nextslot_value();
            m.borrow_mut().nlocals = nl;
            let mut body = m.borrow_mut().body.take();
            self.resolve_stmts(&mut body);
            self.collect_cp_stmt(&mut body);
            m.borrow_mut().body = body;
            let nl = self.nextslot_value();
            {
                let mut b = m.borrow_mut();
                b.nlocals = nl;
                if b.nlocals > 256 {
                    let (mc, mn) = (b.cls.clone(), b.name.clone());
                    drop(b);
                    die(format!("metode {mc}.{mn} punya terlalu banyak local"));
                }
            }
        }
        self.cur_method = None;
    }
}

impl Parser {
    /// Resolves a lambda into a hidden `Lam_<Cls>_<n>` method (`resolve_lambda`).
    pub(crate) fn resolve_lambda(&mut self, ar: &mut Node) {
        let Some(om) = self.cur_method.clone() else {
            die("internal: lambda tanpa metode");
        };
        let ocls = om.borrow().cls.clone();
        let o_ns = self.scope_len();
        let o_nb = self.framebase_value();
        let o_sl = self.nextslot_value();

        let counter = self.lam_counter_value();
        self.bump_lam_counter();
        let name = format!("Lam_{ocls}_{counter}");

        let mut params: Vec<Param> = Vec::new();
        params.push(Param {
            name: "$env".into(),
            ty: T_FN,
            cls: None,
        });
        let mut pnames: Vec<String> = Vec::new();
        let mut cur = ar.c.as_deref();
        while let Some(p) = cur {
            pnames.push(p.str_.clone().unwrap_or_default());
            cur = p.next.as_deref();
        }
        for n in &pnames {
            params.push(Param {
                name: n.clone(),
                ty: T_INT,
                cls: None,
            });
        }

        let hm: MethodRef = std::rc::Rc::new(std::cell::RefCell::new(Method {
            cls: ocls,
            name,
            hidden: true,
            params,
            ..Method::default()
        }));

        self.cur_method = Some(hm.clone());
        self.set_framebase(self.scope_len() as i32);
        self.set_nextslot(0);
        let mut slot = self.nextslot_value();
        self.scope_push_public("$env".into(), slot, T_FN, None);
        slot += 1;
        for n in &pnames {
            self.scope_push_public(n.clone(), slot, T_INT, None);
            slot += 1;
        }
        self.set_nextslot(slot);
        hm.borrow_mut().nlocals = self.nextslot_value();

        let mut body: Option<Box<Node>>;
        if ar.a.is_some() {
            let t = self.type_expr(ar.a.as_deref_mut().unwrap());
            if t == T_FN {
                die(format!(
                    "baris {}: lambda mengembalikan lambda belum didukung",
                    ar.line
                ));
            }
            hm.borrow_mut().ret = t;
            let mut ret = Node::new(st::RETURN, ar.line);
            ret.file = ar.file.clone();
            ret.a = ar.a.take();
            body = Some(Box::new(ret));
        } else {
            hm.borrow_mut().ret = T_INT;
            body = ar.d.take();
            self.resolve_stmts(&mut body);
        }

        let (ncapt, capcopy, captty) = {
            let b = hm.borrow();
            (b.ncapt, b.capcopy, b.captty)
        };
        let mut pre: Option<Box<Node>> = None;
        for j in 0..ncapt {
            let mut asn = Node::new(st::ASSIGN, ar.line);
            asn.file = ar.file.clone();
            asn.ival = i64::from(capcopy[j]);
            asn.dty = captty[j];
            let mut el = Node::new(ex::ENVLOAD, ar.line);
            el.file = ar.file.clone();
            el.ival = j as i64;
            el.dty = captty[j];
            asn.a = Some(Box::new(el));
            append_chain(&mut pre, Some(Box::new(asn)));
        }
        if let Some(p) = pre {
            let mut head = Some(p);
            append_chain(&mut head, body);
            body = head;
        }
        hm.borrow_mut().body = body;
        let nl = self.nextslot_value();
        hm.borrow_mut().nlocals = nl;
        if nl > 256 {
            die(format!(
                "baris {}: lambda terlalu banyak variabel",
                ar.line
            ));
        }
        let mut hbody = hm.borrow_mut().body.take();
        self.collect_cp_stmt(&mut hbody);
        hm.borrow_mut().body = hbody;

        self.cur_method = Some(om);
        self.scope_truncate(o_ns);
        self.set_framebase(o_nb);
        self.set_nextslot(o_sl);

        let idx = self.method_count();
        hm.borrow_mut().index = idx;
        self.append_method(hm.clone());
        ar.ival = i64::from(idx);
        ar.lam = Some(hm);
    }
}
