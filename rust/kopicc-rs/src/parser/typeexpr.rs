//! Type resolution and constant folding, ported from `src/parse_type.inc`
//! and the folding half of `src/parse_scope.inc`.

use crate::ast::*;
use crate::diag::die;
use crate::parser::{tok_text, Parser};
use crate::ty::*;
use crate::token::TK_STR;
use std::cell::RefCell;
use std::rc::Rc;

impl Parser {
    pub(crate) fn wrap_conv(&mut self, aa: &mut Node, fname: &str) {
        let inner = Box::new(Node {
            kind: aa.kind,
            str_: aa.str_.take(),
            ival: aa.ival,
            fval: aa.fval,
            cp: aa.cp,
            dty: aa.dty,
            typed: aa.typed,
            line: aa.line,
            file: aa.file.clone(),
            cls: aa.cls.take(),
            meth: aa.meth.take(),
            lam: aa.lam.take(),
            a: aa.a.take(),
            b: aa.b.take(),
            c: aa.c.take(),
            d: aa.d.take(),
            next: None,
        });
        aa.kind = ex::CALL;
        aa.str_ = Some(fname.to_string());
        aa.a = Some(inner);
        aa.b = None;
        aa.c = None;
        aa.d = None;
        aa.ival = 1;
        aa.cp = 0;
        aa.cls = None;
        aa.meth = None;
        aa.lam = None;
        aa.typed = false;
        self.type_expr(aa);
    }

    pub(crate) fn wrap_arrconv(&mut self, aa: &mut Node, dst: u8) -> u8 {
        let src = self.type_expr(aa);
        if src == dst {
            return dst;
        }
        if dst == T_BYTEARR || dst == T_U8ARR {
            if ty_is_packedarr(src) {
                aa.dty = dst;
                return dst;
            }
            if src == T_STR {
                self.wrap_conv(aa, "Net.strbytes");
            }
            self.wrap_conv(aa, "Net.mkstr");
            aa.dty = dst;
            return dst;
        }
        if dst == T_ARI && ty_is_packedarr(src) {
            aa.dty = T_STR;
            self.wrap_conv(aa, "Net.strbytes");
            return T_ARI;
        }
        if dst == T_STR && ty_is_packedarr(src) {
            aa.dty = T_STR;
            self.wrap_conv(aa, "Net.strbytes");
            self.wrap_conv(aa, "Net.mkstr");
            return T_STR;
        }
        src
    }

    pub(crate) fn desugar_net2(&mut self, e: &mut Node, bi: i64, ret: u8) {
        let mut a = e.a.take().unwrap_or_else(|| Box::new(Node::default()));
        let b = e.b.take().unwrap_or_else(|| Box::new(Node::default()));
        a.next = None;
        let file = e.file.clone();
        let line = e.line;
        let next = e.next.take();
        let mut nn = Node::new(ex::NET, line);
        nn.file = file;
        nn.ival = bi;
        nn.dty = ret;
        let mut b2 = b;
        b2.next = None;
        a.next = Some(b2);
        nn.a = Some(a);
        *e = nn;
        e.next = next;
        e.dty = ret;
    }

    pub(crate) fn type_expr(&mut self, e: &mut Node) -> u8 {
        if e.typed {
            return e.dty;
        }
        let mut t = self.type_expr_raw(e);
        if e.kind == ex::UN {
            t = self.fold_un(e, t);
        } else if e.kind == ex::BIN {
            t = self.fold_bin(e, t);
        }
        e.dty = t;
        e.typed = true;
        t
    }

    pub(crate) fn type_expr_raw(&mut self, e: &mut Node) -> u8 {
        crate::diag::set_file(e.file.clone());
        match e.kind {
            ex::INT => e.dty,
            ex::BOOL => T_BOOL,
            ex::STRLIT => {
                if e.cp == 0
                    && let Some(s) = e.str_.clone() {
                        e.cp = i64::from(self.prog.cp_push(&s));
                    }
                T_STR
            }
            ex::NET => {
                if (e.ival == 5 || e.ival == 6) && e.str_.is_some() {
                    let s = e.str_.take().unwrap();
                    e.cp = i64::from(self.prog.cp_push(&s));
                }
                if e.ival == 5 || e.ival == 6 {
                    return e.dty;
                }
                let special = e.ival == 22
                    || e.ival == 23
                    || e.ival == 24
                    || (53..=66).contains(&e.ival);
                let mut cur = e.a.as_deref_mut();
                while let Some(aa) = cur {
                    self.type_expr(aa);
                    cur = aa.next.as_deref_mut();
                }
                if special {
                    return e.dty;
                }
                T_INT
            }
            ex::TSTR => {
                let line = e.line;
                let mut acc: Option<Box<Node>> = None;
                let mut part = e.a.take();
                while let Some(mut p) = part {
                    let next = p.next.take();
                    let mut pt = self.type_expr(&mut p);
                    if pt == T_ARI {
                        self.wrap_conv(&mut p, "Net.mkstr");
                        pt = T_STR;
                    } else if ty_is_packedarr(pt) {
                        p.dty = T_STR;
                        pt = T_STR;
                    }
                    let mut as_node = p;
                    if pt != T_STR {
                        let fname = match pt {
                            T_BOOL => "boolText",
                            T_INT | T_BYTE | T_SHORT => "fromInt",
                            T_UINT8 | T_UINT16 | T_UINT32 => "fromUInt",
                            T_LONG => "fromLong",
                            T_UINT64 => "fromULong",
                            T_FLOAT | T_DOUBLE => "fromDouble",
                            _ => die(format!(
                                "baris {line}: template tidak mendukung tipe ini"
                            )),
                        };
                        if self.prog.find_method("Str", fname).is_none() {
                            die(format!(
                                "baris {line}: template butuh 'import Str;' untuk format angka/boolean"
                            ));
                        }
                        as_node = self.mk_call1(&format!("Str.{fname}"), as_node, line);
                    }
                    acc = Some(match acc.take() {
                        None => as_node,
                        Some(prev) => {
                            if self.prog.find_method("Str", "cat").is_none() {
                                die(format!(
                                    "baris {line}: template butuh 'import Str;' untuk penggabungan"
                                ));
                            }
                            self.mk_call("Str.cat", vec![prev, as_node], line)
                        }
                    });
                    part = next;
                }
                let mut acc = acc.unwrap_or_else(|| self.mk_netbytes("", line));
                let rt = self.type_expr(&mut acc);
                let savenext = e.next.take();
                let saveline = e.line;
                let savefile = e.file.clone();
                *e = *acc;
                e.next = savenext;
                e.line = saveline;
                e.file = savefile;
                e.dty = rt;
                rt
            }
            ex::CAST => {
                let from = self
                    .type_expr(e.a.as_deref_mut().unwrap_or_else(|| die("internal: cast tanpa operand")));
                let to = e.dty;
                if !ty_is_num(from) || !ty_is_num(to) {
                    die(format!(
                        "baris {}: cast hanya antar tipe numerik",
                        e.line
                    ));
                }
                to
            }
            ex::VAR => {
                let name = e.str_.clone().unwrap_or_default();
                if self.lookup_name(&name).is_none()
                    && let Some(cm) = self.cur_method.clone() {
                        let cls = cm.borrow().cls.clone();
                        if !cls.is_empty()
                            && let Some(cf) = self.prog.find_constfield(&cls, &name) {
                                let (ccls, cname) = {
                                    let c = cf.borrow();
                                    (c.cls.clone(), c.name.clone())
                                };
                                e.kind = ex::CALL;
                                e.str_ = Some(format!("{ccls}.{cname}"));
                                e.a = None;
                                e.ival = 0;
                                return self.type_expr_raw(e);
                            }
                    }
                let vi = self.resolve_name(&name, e.line);
                let (slot, ty) = (self.scope[vi].slot, self.scope[vi].ty);
                e.ival = i64::from(slot);
                e.dty = ty;
                ty
            }
            ex::UN => {
                let t = self.type_expr(e.a.as_deref_mut().unwrap());
                let op = e.str_.clone().unwrap_or_default();
                let c = op.as_bytes().first().copied().unwrap_or(0);
                if c == b'!' {
                    if t != T_BOOL {
                        die(format!("baris {}: '!' butuh operand boolean", e.line));
                    }
                    return T_BOOL;
                }
                if c == b'~' {
                    if !ty_is_int(t) {
                        die(format!("baris {}: '~' butuh operand integer", e.line));
                    }
                    return t;
                }
                if !ty_is_num(t) {
                    die(format!("baris {}: '-' butuh operand numerik", e.line));
                }
                t
            }
            ex::TERN => {
                let ct = self.type_expr(e.a.as_deref_mut().unwrap());
                if ct != T_BOOL {
                    die(format!(
                        "baris {}: kondisi ternary harus boolean",
                        e.line
                    ));
                }
                let t1 = self.type_expr(e.b.as_deref_mut().unwrap());
                let t2 = self.type_expr(e.c.as_deref_mut().unwrap());
                
                let r = if t1 == t2 {
                    t1
                } else if ty_is_bufish(t1) && ty_is_bufish(t2) {
                    if t1 == T_ARI {
                        self.wrap_conv(e.b.as_deref_mut().unwrap(), "Net.mkstr");
                    } else if ty_is_packedarr(t1) {
                        e.b.as_deref_mut().unwrap().dty = T_STR;
                    }
                    if t2 == T_ARI {
                        self.wrap_conv(e.c.as_deref_mut().unwrap(), "Net.mkstr");
                    } else if ty_is_packedarr(t2) {
                        e.c.as_deref_mut().unwrap().dty = T_STR;
                    }
                    T_STR
                } else {
                    die(format!(
                        "baris {}: cabang ternary harus bertipe sama (pakai cast)",
                        e.line
                    ));
                };
                e.dty = r;
                r
            }
            ex::BIN => {
                let lt = self.type_expr(e.a.as_deref_mut().unwrap());
                let rt = self.type_expr(e.b.as_deref_mut().unwrap());
                let opstr = e.str_.clone().unwrap_or_default();
                let op = opstr.as_bytes().first().copied().unwrap_or(0);
                let two = opstr.len() > 1;
                if lt == T_STR || rt == T_STR || ty_is_packedarr(lt) || ty_is_packedarr(rt) {
                    let ls = ty_is_bufish(lt);
                    let rs = ty_is_bufish(rt);
                    if !ls || !rs {
                        die(format!(
                            "baris {}: operasi String hanya dengan String/teks",
                            e.line
                        ));
                    }
                    if lt == T_ARI {
                        self.wrap_conv(e.a.as_deref_mut().unwrap(), "Net.mkstr");
                    } else if ty_is_packedarr(lt) {
                        e.a.as_deref_mut().unwrap().dty = T_STR;
                    }
                    if rt == T_ARI {
                        self.wrap_conv(e.b.as_deref_mut().unwrap(), "Net.mkstr");
                    } else if ty_is_packedarr(rt) {
                        e.b.as_deref_mut().unwrap().dty = T_STR;
                    }
                    if op == b'+' && !two {
                        self.desugar_net2(e, 22, T_STR);
                        return T_STR;
                    }
                    if (op == b'=' || op == b'!') && two {
                        self.desugar_net2(e, if op == b'=' { 23 } else { 24 }, T_BOOL);
                        return T_BOOL;
                    }
                    die(format!(
                        "baris {}: operator '{opstr}' tidak didukung untuk String",
                        e.line
                    ));
                }
                if (op == b'&' || op == b'|') && two {
                    if lt != T_BOOL || rt != T_BOOL {
                        die(format!(
                            "baris {}: '&&' / '||' butuh operand boolean",
                            e.line
                        ));
                    }
                    return T_BOOL;
                }
                let is_shift = opstr == "<<" || opstr == ">>" || opstr == ">>>";
                if is_shift {
                    if !ty_is_int(lt) || !ty_is_int(rt) {
                        die(format!(
                            "baris {}: operator '{opstr}' butuh operand integer",
                            e.line
                        ));
                    }
                    return lt;
                }
                if (op == b'=' || op == b'!') && two {
                    if lt == T_BOOL && rt == T_BOOL {
                        return T_BOOL;
                    }
                    if ty_is_arr(lt) && lt == rt {
                        return T_BOOL;
                    }
                    if !ty_is_num(lt) || !ty_is_num(rt) {
                        die(format!(
                            "baris {}: '==' / '!=' butuh operand numerik/boolean",
                            e.line
                        ));
                    }
                    let p = ty_promote(lt, rt);
                    if !ty_can_implicit(p, lt) || !ty_can_implicit(p, rt) {
                        die(format!(
                            "baris {}: operand '==' / '!=' perlu cast eksplisit",
                            e.line
                        ));
                    }
                    return T_BOOL;
                }
                if op == b'<' || op == b'>' || opstr == "<=" || opstr == ">=" {
                    if !ty_is_num(lt) || !ty_is_num(rt) {
                        die(format!(
                            "baris {}: tanda pembanding butuh numerik",
                            e.line
                        ));
                    }
                    let p = ty_promote(lt, rt);
                    if !ty_can_implicit(p, lt) || !ty_can_implicit(p, rt) {
                        die(format!(
                            "baris {}: operand pembanding perlu cast eksplisit",
                            e.line
                        ));
                    }
                    return T_BOOL;
                }
                if op == b'&' || op == b'|' || op == b'^' {
                    if !ty_is_int(lt) || !ty_is_int(rt) {
                        die(format!(
                            "baris {}: operator '{opstr}' butuh operand integer",
                            e.line
                        ));
                    }
                    let p = ty_promote(lt, rt);
                    if !ty_can_implicit(p, lt) || !ty_can_implicit(p, rt) {
                        die(format!(
                            "baris {}: operand '{opstr}' perlu cast eksplisit",
                            e.line
                        ));
                    }
                    return p;
                }
                if op == b'+' || op == b'-' || op == b'*' || op == b'/' || op == b'%' {
                    if !ty_is_num(lt) || !ty_is_num(rt) {
                        die(format!(
                            "baris {}: operator '{opstr}' butuh operand numerik",
                            e.line
                        ));
                    }
                    let p = ty_promote(lt, rt);
                    if !ty_can_implicit(p, lt) || !ty_can_implicit(p, rt) {
                        die(format!(
                            "baris {}: operand '{opstr}' perlu cast eksplisit",
                            e.line
                        ));
                    }
                    return p;
                }
                die(format!(
                    "baris {}: operator '{opstr}' tidak didukung",
                    e.line
                ));
            }
            ex::CALL => self.resolve_call(e),
            ex::PCALL => {
                let tr = e.cls.clone().unwrap_or_default();
                let mname = e.str_.clone().unwrap_or_default();
                let mangled = format!("__tr_{tr}_{mname}");
                let cls = self
                    .cur_method
                    .as_ref()
                    .map(|m| m.borrow().cls.clone())
                    .unwrap_or_default();
                let pm = self.prog.find_method(&cls, &mangled);
                let Some(pm) = pm else {
                    die(format!(
                        "baris {}: trait '{}::{}' tidak tersedia di class '{}' — \
                         class harus memakai trait dan metode harus punya implementasi default",
                        e.line, tr, mname, cls
                    ));
                };
                let is_inst = {
                    let p = pm.borrow();
                    p.params.first().is_some_and(|x| x.name == "this")
                };
                if is_inst {
                    let cm = self.cur_method.clone();
                    let ok = cm.as_ref().is_some_and(|m| m.borrow().is_inst);
                    if !ok {
                        die(format!(
                            "baris {}: '{}::{}' hanya bisa dipakai di dalam metode instance",
                            e.line, tr, mname
                        ));
                    }
                    let mut recv = self.newnode(ex::VAR, e.line);
                    recv.str_ = Some("this".into());
                    recv.next = e.a.take();
                    e.a = Some(recv);
                    e.ival += 1;
                }
                let (pcls, pname) = {
                    let p = pm.borrow();
                    (p.cls.clone(), p.name.clone())
                };
                e.str_ = Some(format!("{pcls}.{pname}"));
                e.kind = ex::CALL;
                self.type_expr_raw(e)
            }
            ex::ARROW => {
                self.resolve_lambda(e);
                T_FN
            }
            ex::ENVLOAD => e.dty,
            ex::NEWARR => {
                let t = self.type_expr(e.a.as_deref_mut().unwrap());
                if t != T_INT {
                    die(format!(
                        "baris {}: ukuran 'new <tipe>[n]' harus int",
                        e.line
                    ));
                }
                if e.ival < 0 {
                    e.ival = 0;
                }
                e.dty
            }
            ex::NEWOBJ => {
                let name = e.str_.clone().unwrap_or_default();
                let Some(c) = self.prog.find_class(&name) else {
                    die(format!(
                        "baris {}: class '{}' tidak ada (definisikan class sebelum 'new')",
                        e.line, name
                    ));
                };
                let ctor = self.prog.find_method(&name, "__ctor");
                if let Some(ctor) = ctor {
                    let want = ctor.borrow().nparams() - 1;
                    if e.ival as i32 != want {
                        die(format!(
                            "baris {}: constructor {}(...) butuh {} argumen, dapat {}",
                            e.line, name, want, e.ival
                        ));
                    }
                    e.kind = ex::CALL;
                    e.str_ = Some(format!("{name}.__new"));
                    e.dty = 0;
                    return self.type_expr(e);
                }
                let nf = {
                    let c = c.borrow();
                    if c.nfields > 0 { c.nfields } else { 1 }
                };
                e.kind = ex::NEWARR;
                e.dty = T_ARI;
                e.cls = Some(name);
                let mut sz = self.newnode(ex::INT, e.line);
                sz.ival = i64::from(nf);
                sz.dty = T_INT;
                sz.typed = true;
                e.a = Some(sz);
                e.str_ = None;
                e.ival = i64::from(nf);
                T_ARI
            }
            ex::SOME => {
                // some(T) — tipe adalah Option<T>
                if let Some(a) = e.a.as_deref_mut() {
                    let t = self.type_expr(a);
                    e.dty = T_OPTION;
                    T_OPTION
                } else {
                    T_OPTION
                }
            }
            ex::NONE => {
                // none — tipe Option (inner type tidak diketahui)
                e.dty = T_OPTION;
                T_OPTION
            }
            ex::UNWRAP => {
                // unwrap(Option<T>) — hasilnya T
                if let Some(a) = e.a.as_deref_mut() {
                    self.type_expr(a);
                }
                e.dty = T_INT; // default, sebenarnya harus T dari Option<T>
                T_INT
            }
            ex::FLD => {
                let fname = e.str_.clone().unwrap_or_default();
                if e.a.as_ref().is_some_and(|a| a.kind == ex::VAR) {
                    let base = e.a.as_ref().and_then(|a| a.str_.clone()).unwrap_or_default();
                    if self.lookup_name(&base).is_none() {
                        if self.prog.find_enum(&base).is_some() {
                            let Some(ev) = self.prog.enum_lookup(&base, &fname) else {
                                die(format!(
                                    "baris {}: enum {} tidak punya konstanta '{}'",
                                    e.line, base, fname
                                ));
                            };
                            e.kind = ex::INT;
                            e.ival = ev;
                            e.str_ = None;
                            e.a = None;
                            e.dty = T_INT;
                            return T_INT;
                        }
                        if let Some(cc) = self.prog.find_class(&base) {
                            let cname = cc.borrow().name.clone();
                            if self.prog.find_constfield(&cname, &fname).is_some() {
                                e.kind = ex::CALL;
                                e.str_ = Some(format!("{cname}.{fname}"));
                                e.a = None;
                                e.ival = 0;
                                return self.type_expr_raw(e);
                            }
                        }
                    }
                }
                let a = e.a.as_deref_mut().unwrap();
                let f = self.field_of(a, &fname, e.line);
                self.type_expr(e.a.as_deref_mut().unwrap());
                let mut idx = self.newnode(ex::INT, e.line);
                idx.ival = i64::from(f.idx);
                idx.dty = T_INT;
                idx.typed = true;
                e.kind = ex::IDX;
                e.b = Some(idx);
                e.str_ = None;
                e.cls = f.cls.clone();
                f.ty
            }
            ex::IDX => {
                let bt = self.type_expr(e.a.as_deref_mut().unwrap());
                if !ty_is_arr(bt) && bt != T_STR {
                    die(format!(
                        "baris {}: indeks [..] hanya untuk array/String",
                        e.line
                    ));
                }
                if self.type_expr(e.b.as_deref_mut().unwrap()) != T_INT {
                    die(format!("baris {}: indeks array harus int", e.line));
                }
                if bt == T_STR { T_INT } else { ty_elem(bt) }
            }
            ex::LEN => {
                let bt = self.type_expr(e.a.as_deref_mut().unwrap());
                if !ty_is_arr(bt) && bt != T_STR {
                    die(format!(
                        "baris {}: .length hanya untuk array/String",
                        e.line
                    ));
                }
                T_INT
            }
            _ => die(format!(
                "type_expr: node tidak dikenal kind={}",
                e.kind
            )),
        }
    }

    fn param_ty(params: &[Param], i: usize) -> u8 {
        params.get(i).map_or(T_INT, |p| p.ty)
    }

    fn net_builtin(fname: &str) -> Option<(i64, i64)> {
        let t = match fname {
            "socket" => (0, 2),
            "connect" => (1, 3),
            "rdb" => (2, 1),
            "wrb" => (3, 2),
            "close" => (4, 1),
            "bytes" => (5, 1),
            "openr" => (6, 1),
            "recvb" => (7, 2),
            "sendb" => (8, 2),
            "bind" => (9, 3),
            "sendto" => (10, 4),
            "recvfrom" => (11, 3),
            "shutdown" => (12, 2),
            "openb" => (13, 3),
            "mkdirb" => (14, 1),
            "unlinkb" => (15, 1),
            "renameb" => (16, 2),
            "seek" => (17, 3),
            "time" => (18, 0),
            "mono" => (19, 0),
            "sleep" => (20, 1),
            "exit" => (21, 1),
            "cat" => (22, 2),
            "sequal" => (23, 2),
            "sne" => (24, 2),
            "listen" => (25, 2),
            "accept" => (26, 1),
            "setsockopt" => (27, 4),
            "memmark" | "memMark" => (28, 0),
            "memreset" | "memReset" => (29, 1),
            "argc" => (30, 0),
            "argv" => (31, 1),
            "getenv" => (32, 1),
            "recv1" => (33, 2),
            "setnonblock" | "setNonblock" => (34, 1),
            "key" => (35, 0),
            "ttyRaw" | "ttyraw" => (36, 1),
            "localport" => (37, 1),
            "settimeout" => (38, 2),
            "pollfd" => (39, 3),
            "mkstr" => (40, 1),
            "strbytes" => (41, 1),
            "threadspawn" => (47, 1),
            "threadjoin" => (48, 1),
            "threadalive" => (49, 1),
            "threadid" => (50, 1),
            "threadself" => (51, 0),
            "threadyield" => (52, 0),
            "channew" => (53, 1),
            "chansend" => (54, 2),
            "chanrecv" => (55, 1),
            "chanclose" => (56, 1),
            "chanlen" => (57, 1),
            "chanrecvfn" => (58, 1),
            "chansendfn" => (59, 2),
            "mutexnew" => (60, 0),
            "mutexlock" => (61, 1),
            "mutexunlock" => (62, 1),
            "chanclosed" => (63, 1),
            "mutextrylock" => (64, 1),
            "chanrecvok" => (65, 2),
            "chanrecvfnok" => (66, 2),
            "vkInit" => (80, 3),
            "vkCreatePipeline" => (81, 3),
            "vkDrawIndexed" => (82, 8),
            "vkCreateBuffer" => (83, 3),
            "vkUpdateBuffer" => (84, 3),
            "vkCreateTexture" => (85, 4),
            "vkSetViewport" => (86, 4),
            "vkPresent" => (87, 0),
            "vkCreateIndexBuffer" => (88, 2),
            "vkClear" => (89, 1),
            "audioCreateBuffer" => (90, 3),
            "audioPlay" => (91, 4),
            "audioStop" => (92, 1),
            "audioSetListener" => (93, 6),
            "audioSetSourcePos" => (94, 4),
            "audioInit" => (95, 1),
            "audioShutdown" => (96, 0),
            "injectTouch" => (100, 5),
            "injectKey" => (101, 2),
            "injectGamepad" => (102, 3),
            "assetOpen" => (110, 1),
            "assetRead" => (111, 3),
            "assetClose" => (112, 1),
            "assetSize" => (113, 1),
            "socketOpen" => (120, 2),
            "socketRead" => (121, 3),
            "socketWrite" => (122, 3),
            "socketClose" => (123, 1),
            "caps" => (124, 0),
            "glInit" => (125, 3),
            "glSetViewport" => (126, 4),
            "glCreateProgram" => (127, 2),
            "glCreateBuffer" => (128, 3),
            "glUpdateBuffer" => (129, 3),
            "glCreateIndexBuffer" => (130, 2),
            "glCreateTexture" => (131, 4),
            "glBindTexture" => (132, 1),
            "glSetProjection" => (133, 4),
            "glDrawIndexed" => (134, 5),
            "glClear" => (135, 1),
            "glPresent" => (136, 0),
            "glReadPixels" => (137, 5),
            "vkReadPixels" => (138, 5),
            "vkSetProjection" => (139, 4),
            "vkShutdown" => (140, 0),
            "glShutdown" => (141, 0),
            "glSamples" => (148, 0),
            "glUniform1f" => (144, 3),
            "glUniform3f" => (146, 5),
            "glUniform4f" => (147, 6),
            "glUpdateBufferN" => (145, 4),
            "glTexParams" => (171, 3),
            _ => return None,
        };
        Some(t)
    }

    fn resolve_call(&mut self, e: &mut Node) -> u8 {
        let full = e.str_.clone().unwrap_or_default();
        let Some(dotpos) = full.find('.') else {
            die(format!("internal: call tanpa '.' ({full})"));
        };
        let buf = full[..dotpos].to_string();
        let fname = full[dotpos + 1..].to_string();
        let line = e.line;

        // Console.println / print / printf / printtable as expression.
        // '(' ... ')' already consumed by call_node(); arguments are in e.a.
        if buf == "Console" {
            let mut isln = false;
            match fname.as_str() {
                "println" => isln = true,
                "print" | "printf" => isln = false,
                "printtable" => {
                    let a = e.a.take();
                    let mut n = self.newnode(st::PRINTTBL, line);
                    n.a = a;
                    *e = *n;
                    return self.type_expr(e);
                }
                _ => die(format!(
                    "baris {line}: method Console.{fname} tidak dikenal (pakai println/print/printf/printtable)"
                )),
            }
            let mut n = self.newnode(st::PRINT, line);
            n.ival = i64::from(isln);
            // Move existing argument(s) from the CALL node.
            if let Some(arg_list) = e.a.take() {
                // Console.println takes a single argument.
                n.a = Some(arg_list);
            }
            if fname == "printf" {
                // Additional format args were already consumed; nothing to do.
            }
            *e = *n;
            return T_VOID;
        }

        if buf == "Net" {
            let Some((mut bi, want)) = Self::net_builtin(&fname) else {
                die(format!("baris {line}: fungsi Net.{fname} tidak ada"));
            };
            let narg = e.ival;
            if bi == 5 {
                let ok = narg == 1
                    && e.a.as_ref().is_some_and(|a| a.kind == ex::STRLIT);
                if !ok {
                    die(format!(
                        "baris {line}: Net.bytes membutuhkan tepat satu string literal"
                    ));
                }
                let s = e
                    .a
                    .as_ref()
                    .and_then(|a| a.str_.clone())
                    .unwrap_or_default();
                e.kind = ex::NET;
                e.ival = bi;
                e.cp = i64::from(self.prog.cp_push(&s));
                e.dty = T_STR;
                return T_STR;
            }
            if bi == 6 {
                let ok = narg == 1
                    && e.a.as_ref().is_some_and(|a| a.kind == ex::STRLIT);
                if !ok {
                    die(format!(
                        "baris {line}: Net.openr membutuhkan tepat satu string literal"
                    ));
                }
                let s = e
                    .a
                    .as_ref()
                    .and_then(|a| a.str_.clone())
                    .unwrap_or_default();
                e.kind = ex::NET;
                e.ival = bi;
                e.cp = i64::from(self.prog.cp_push(&s));
                e.dty = T_INT;
                return T_INT;
            }
            if narg != want {
                die(format!(
                    "baris {line}: Net.{fname} membutuhkan {want} argumen, dapat {narg}"
                ));
            }
            let mut pkbuf = false;
            let mut cur = e.a.as_deref_mut();
            let mut i: i64 = 0;
            while let Some(aa) = cur {
                let mut t = self.type_expr(aa);
                if bi == 22 || bi == 23 || bi == 24 {
                    if t == T_ARI {
                        self.wrap_conv(aa, "Net.mkstr");
                        t = T_STR;
                    } else if ty_is_packedarr(t) {
                        aa.dty = T_STR;
                        t = T_STR;
                    }
                } else if ty_is_packedarr(t)
                    && (bi == 13
                        || bi == 14
                        || bi == 15
                        || bi == 16
                        || bi == 32
                        || bi == 40
                        || bi == 39
                        || bi == 145)
                {
                    t = self.wrap_arrconv(aa, T_ARI);
                } else if t == T_STR {
                    let robuf = if bi == 3 || bi == 8 {
                        i == 1
                    } else if bi == 10 {
                        i == 3
                    } else if bi == 13 || bi == 14 || bi == 15 || bi == 32 {
                        i == 0
                    } else if bi == 16 {
                        i <= 1
                    } else {
                        false
                    };
                    if robuf {
                        self.wrap_conv(aa, "Net.strbytes");
                        t = T_ARI;
                    } else if bi == 2 || bi == 7 || bi == 11 || bi == 33 || bi == 39 {
                        die(format!(
                            "baris {line}: buffer yang diisi builtin harus int[] — pakai Net.strbytes dulu"
                        ));
                    }
                }
                if bi == 7 || bi == 8 {
                    if i == 0 && t != T_INT {
                        die(format!(
                            "baris {line}: Net.{fname} argumen {i} harus int"
                        ));
                    }
                    if i == 1 && !ty_is_bufish(t) {
                        die(format!(
                            "baris {line}: Net.{fname} argumen {i} harus int[]/String/byte[]/uint8[] buffer"
                        ));
                    }
                    if i == 1 && ty_is_packedarr(t) {
                        pkbuf = true;
                    }
                } else if bi == 9 {
                    if t != T_INT {
                        die(format!(
                            "baris {line}: Net.bind membutuhkan (fd int, ip int, port int)"
                        ));
                    }
                } else if bi == 10 {
                    if i < 3 && t != T_INT {
                        die(format!(
                            "baris {line}: Net.sendto argumen {i} harus int"
                        ));
                    }
                    if i == 3 && !ty_is_bufish(t) {
                        die(format!(
                            "baris {line}: Net.sendto argumen buffer harus int[]/String/byte[]/uint8[]"
                        ));
                    }
                    if i == 3 && ty_is_packedarr(t) {
                        pkbuf = true;
                    }
                } else if bi == 11 {
                    if i == 0 && t != T_INT {
                        die(format!(
                            "baris {line}: Net.recvfrom argumen fd harus int"
                        ));
                    }
                    if i == 1 && !ty_is_bufish(t) {
                        die(format!(
                            "baris {line}: Net.recvfrom argumen buffer harus int[]/String/byte[]/uint8[]"
                        ));
                    }
                    if i == 1 && ty_is_packedarr(t) {
                        pkbuf = true;
                    }
                    if i == 2 && t != T_ARI {
                        die(format!(
                            "baris {line}: Net.recvfrom argumen from harus int[2]"
                        ));
                    }
                } else if bi == 12 {
                    if t != T_INT {
                        die(format!(
                            "baris {line}: Net.shutdown membutuhkan (fd int, how int)"
                        ));
                    }
                } else if bi == 13 {
                    if i == 0 && t != T_ARI && t != T_STR {
                        die(format!(
                            "baris {line}: Net.openb argumen path harus int[]/String"
                        ));
                    }
                    if i > 0 && t != T_INT {
                        die(format!(
                            "baris {line}: Net.openb argumen flags/mode harus int"
                        ));
                    }
                } else if bi == 14 || bi == 15 {
                    if t != T_ARI && t != T_STR {
                        die(format!(
                            "baris {line}: Net.{fname} argumen path harus int[]/String"
                        ));
                    }
                } else if bi == 16 {
                    if t != T_ARI && t != T_STR {
                        die(format!(
                            "baris {line}: Net.renameb kedua argumen harus int[]/String path"
                        ));
                    }
                } else if bi == 17 || bi == 20 || bi == 21 {
                    if t != T_INT {
                        die(format!(
                            "baris {line}: argumen Net.{fname} harus int"
                        ));
                    }
                } else if bi == 22 || bi == 23 || bi == 24 {
                    if t != T_STR && t != T_ARI {
                        die(format!(
                            "baris {line}: Net.{fname} membutuhkan String/teks"
                        ));
                    }
                } else if bi == 32 {
                    if t != T_STR && t != T_ARI {
                        die(format!(
                            "baris {line}: Net.getenv membutuhkan String/teks nama"
                        ));
                    }
                } else if bi == 33 {
                    if i == 0 && t != T_INT {
                        die(format!(
                            "baris {line}: Net.recv1 argumen fd harus int"
                        ));
                    }
                    if i == 1 && !ty_is_bufish(t) {
                        die(format!(
                            "baris {line}: Net.recv1 argumen buffer harus int[]/String/byte[]/uint8[]"
                        ));
                    }
                    if i == 1 && ty_is_packedarr(t) {
                        pkbuf = true;
                    }
                } else if bi == 39 {
                    if (i == 0 || i == 1) && t != T_ARI && t != T_STR {
                        die(format!(
                            "baris {line}: Net.pollfd argumen {} harus int[]",
                            i + 1
                        ));
                    }
                    if i == 2 && t != T_INT {
                        die(format!(
                            "baris {line}: Net.pollfd timeout harus int"
                        ));
                    }
                } else if bi == 40 {
                    if t != T_ARI {
                        die(format!("baris {line}: Net.mkstr butuh int[] byte"));
                    }
                } else if bi == 41 {
                    if t != T_STR && !ty_is_packedarr(t) {
                        die(format!(
                            "baris {line}: Net.strbytes butuh String/buffer packed"
                        ));
                    }
                } else if bi == 34
                    || bi == 36
                    || bi == 37
                    || bi == 38
                    || bi == 25
                    || bi == 26
                    || bi == 27
                    || bi == 29
                    || bi == 31
                {
                    if t != T_INT {
                        die(format!(
                            "baris {line}: argumen Net.{fname} harus int"
                        ));
                    }
                } else if bi == 47 {
                    if t != T_FN {
                        die(format!(
                            "baris {line}: Net.threadspawn butuh lambda/fn"
                        ));
                    }
                } else if (48..=50).contains(&bi) {
                    if t != T_LONG && t != T_UINT64 {
                        die(format!(
                            "baris {line}: argumen Net.{fname} harus handle long"
                        ));
                    }
                } else if bi == 53 {
                    if t != T_INT {
                        die(format!(
                            "baris {line}: Net.channew kapasitas harus int"
                        ));
                    }
                } else if bi == 54 || bi == 59 {
                    if i == 0 && t != T_LONG && t != T_UINT64 {
                        die(format!(
                            "baris {line}: Net.{fname} handle channel harus long"
                        ));
                    }
                    if i == 1 {
                        if bi == 59 && t != T_FN {
                            die(format!(
                                "baris {line}: Net.chansendfn nilai harus lambda/fn"
                            ));
                        }
                        if bi == 54 && t != T_LONG && t != T_UINT64 {
                            die(format!(
                                "baris {line}: Net.chansend nilai harus long (pakai suffix L)"
                            ));
                        }
                    }
                } else if bi == 65 || bi == 66 {
                    if i == 0 && t != T_LONG && t != T_UINT64 {
                        die(format!(
                            "baris {line}: Net.{fname} handle channel harus long"
                        ));
                    }
                    if i == 1 && t != T_ARI {
                        die(format!(
                            "baris {line}: Net.{fname} penanda harus int[] (new int[1])"
                        ));
                    }
                } else if (55..=64).contains(&bi) && bi != 59 && bi != 60 {
                    if t != T_LONG && t != T_UINT64 {
                        die(format!(
                            "baris {line}: argumen Net.{fname} harus handle long"
                        ));
                    }
                } else if bi >= 80 {
                    let isflt = t == T_FLTARR || t == T_DBLARR;
                    let ok = if bi == 80 || bi == 125 {
                        if i == 0 {
                            t == T_INT || t == T_LONG || t == T_UINT64
                        } else {
                            t == T_INT
                        }
                    } else if bi == 81 || bi == 127 {
                        if i <= 1 {
                            t == T_STR || ty_is_packedarr(t)
                        } else {
                            t == T_INT
                        }
                    } else if bi == 82 || bi == 86 || bi == 126 || bi == 134 {
                        t == T_INT
                    } else if bi == 83 || bi == 84 || bi == 128 || bi == 129 {
                        if i <= 1 { t == T_INT } else { isflt }
                    } else if bi == 85 || bi == 131 {
                        if i <= 2 { t == T_INT } else { t == T_ARI }
                    } else if bi == 87
                        || bi == 96
                        || bi == 124
                        || bi == 136
                        || bi == 140
                        || bi == 141
                    {
                        true
                    } else if bi == 88 || bi == 130 {
                        if i == 0 { t == T_INT } else { t == T_ARI }
                    } else if bi == 89
                        || bi == 92
                        || bi == 95
                        || bi == 112
                        || bi == 123
                        || bi == 132
                        || bi == 135
                    {
                        t == T_INT
                    } else if bi == 90 {
                        if i <= 1 { t == T_INT } else { t == T_ARI }
                    } else if bi == 91 {
                        if i == 0 {
                            t == T_INT
                        } else if i <= 2 {
                            ty_is_num(t)
                        } else {
                            t == T_BOOL || t == T_INT
                        }
                    } else if bi == 93 {
                        ty_is_num(t)
                    } else if bi == 94 {
                        if i == 0 { t == T_INT } else { ty_is_num(t) }
                    } else if bi == 100 {
                        if i <= 1 {
                            t == T_INT
                        } else if i <= 3 {
                            ty_is_num(t)
                        } else {
                            t == T_LONG || t == T_UINT64
                        }
                    } else if bi == 101 || bi == 102 {
                        if i <= 1 { t == T_INT } else { ty_is_num(t) }
                    } else if bi == 110 || bi == 113 {
                        t == T_STR || ty_is_packedarr(t)
                    } else if bi == 111 || bi == 121 || bi == 122 {
                        if i == 0 {
                            t == T_INT
                        } else if i == 1 {
                            t == T_ARI
                        } else {
                            t == T_INT
                        }
                    } else if bi == 120 {
                        if i == 0 {
                            t == T_STR || ty_is_packedarr(t)
                        } else {
                            t == T_INT
                        }
                    } else if bi == 133 || bi == 139 {
                        ty_is_num(t)
                    } else if bi == 137 || bi == 138 {
                        if i <= 3 { t == T_INT } else { t == T_ARI }
                    } else if bi == 144 || bi == 146 || bi == 147 {
                        if i == 0 { t == T_INT } else if i == 1 { t == T_STR } else { ty_is_num(t) }
                    } else if bi == 145 {
                        if i == 2 { t == T_ARI || t == T_FLTARR } else { t == T_INT }
                    } else {
                        t == T_INT
                    };
                    if !ok {
                        die(format!(
                            "baris {line}: argumen {} Net.{fname} tipe tidak sesuai",
                            i + 1
                        ));
                    }
                } else if t != T_INT {
                    die(format!(
                        "baris {line}: argumen {i} Net.{fname} harus int"
                    ));
                }
                i += 1;
                cur = aa.next.as_deref_mut();
            }
            if pkbuf {
                bi = match bi {
                    7 => 42,
                    8 => 43,
                    10 => 45,
                    11 => 46,
                    33 => 44,
                    other => other,
                };
            }
            e.kind = ex::NET;
            e.ival = bi;
            let dty = if bi == 19 || bi == 47 || bi == 53 || bi == 55 || bi == 60 || bi == 65 {
                T_LONG
            } else if bi == 58 || bi == 66 {
                T_FN
            } else if bi == 22 || bi == 31 || bi == 32 || bi == 40 {
                T_STR
            } else if bi == 23 || bi == 24 {
                T_BOOL
            } else if bi == 41 {
                T_ARI
            } else if bi == 113 {
                T_LONG
            } else {
                T_INT
            };
            e.dty = dty;
            return dty;
        }

        let mut m: Option<MethodRef> = None;
        if buf == "Arrays" && e.a.is_some() {
            let rcls = self.obj_class(e.a.as_deref_mut().unwrap());
            if let Some(rc) = rcls
                && let Some(im) = self.prog.find_method(&rc, &fname)
                    && im.borrow().is_inst {
                        e.str_ = Some(format!("{rc}.{fname}"));
                        m = Some(im);
                    }
        }
        if m.is_none() && buf != "Net" && buf != "Arrays" {
            if buf == "this" {
                let cm = self.cur_method.clone();
                if let Some(cm) = cm
                    && cm.borrow().is_inst {
                        let cls = cm.borrow().cls.clone();
                        if let Some(im) = self.prog.find_method(&cls, &fname)
                            && im.borrow().is_inst {
                                let mut recv = self.newnode(ex::VAR, e.line);
                                recv.str_ = Some("this".into());
                                recv.next = e.a.take();
                                e.a = Some(recv);
                                e.ival += 1;
                                e.str_ = Some(format!("{cls}.{fname}"));
                                m = Some(im);
                            }
                    }
            } else if let Some(vi) = self.lookup_name(&buf)
                && let Some(rc) = self.scope[vi].cls.clone()
            {
                // Try class method first
                if let Some(im) = self.prog.find_method(&rc, &fname)
                    && im.borrow().is_inst
                {
                    let mut recv = self.newnode(ex::VAR, e.line);
                    recv.str_ = Some(buf.clone());
                    recv.next = e.a.take();
                    e.a = Some(recv);
                    e.ival += 1;
                    e.str_ = Some(format!("{rc}.{fname}"));
                    m = Some(im);
                }
                // Try trait method: variable of trait type calling trait method
                else if let Some(tr) = self.prog.find_trait(&rc) {
                    let tr_borrow = tr.borrow();
                    if let Some(tm) = tr_borrow
                        .methods
                        .iter()
                        .find(|m| m.name == fname)
                    {
                        let mut recv = self.newnode(ex::VAR, e.line);
                        recv.str_ = Some(buf.clone());
                        recv.next = e.a.take();
                        e.a = Some(recv);
                        e.ival += 1;
                        e.str_ = Some(format!("{rc}.{fname}"));
                        // Create a method ref from the trait method
                        let tm_ref = Rc::new(RefCell::new(Method {
                            cls: rc.clone(),
                            name: tm.name.clone(),
                            ret: tm.ret,
                            retcls: tm.retcls.clone(),
                            params: tm.params.clone(),
                            body: tm.body.clone(),
                            is_inst: true,
                            ..Method::default()
                        }));
                        self.prog.methods.insert(0, tm_ref.clone());
                        m = Some(tm_ref);
                    }
                }
            }
        }
        if m.is_none() {
            m = self.prog.find_method(&buf, &fname);
        }
        if buf == "Arrays" && Self::is_str_method(&fname) {
            let rt = self.type_expr(e.a.as_deref_mut().unwrap());
            if rt == T_STR || rt == T_ARI {
                let cls = if rt == T_STR { "Str" } else { "Bytes" };
                let tgt = str_method_target(&fname);
                let sm = self.prog.find_method(cls, tgt);
                let prefer = m.is_none()
                    || (rt == T_STR
                        && m.as_ref().is_some_and(|mm| mm.borrow().cls == "Arrays"));
                if let Some(sm) = sm
                    && prefer {
                        if fname == "indexOf" && e.ival == 2 {
                            let mut z = self.newnode(ex::INT, e.line);
                            z.ival = 0;
                            z.dty = T_INT;
                            let mut tail = e.a.as_deref_mut().unwrap();
                            while tail.next.is_some() {
                                tail = tail.next.as_deref_mut().unwrap();
                            }
                            tail.next = Some(z);
                        }
                        e.str_ = Some(format!("{cls}.{tgt}"));
                        let mut argc2 = 0i64;
                        let mut aa = e.a.as_deref();
                        while let Some(n) = aa {
                            argc2 += 1;
                            aa = n.next.as_deref();
                        }
                        e.ival = argc2;
                        m = Some(sm);
                    }
            }
        }
        if m.is_none() {
            let sr = self.lookup_name(&buf).map(|i| self.scope[i].ty);
            let is_str_sugar = sr.is_some_and(|t| (t == T_STR || t == T_ARI) && Self::is_str_method(&fname));
            if is_str_sugar {
                let srt = sr.unwrap();
                let cls = if srt == T_STR { "Str" } else { "Bytes" };
                let tgt = str_method_target(&fname);
                let sm = self.prog.find_method(cls, tgt);
                let Some(sm) = sm else {
                    die(format!(
                        "baris {line}: metode {} '{fname}' butuh 'import {cls};'",
                        if srt == T_STR { "String" } else { "byte" }
                    ));
                };
                let mut recv = self.newnode(ex::VAR, e.line);
                recv.str_ = Some(buf.clone());
                recv.next = e.a.take();
                if fname == "indexOf" && e.ival == 1 {
                    let mut z = self.newnode(ex::INT, e.line);
                    z.ival = 0;
                    z.dty = T_INT;
                    let mut tail: &mut Node = &mut recv;
                    while tail.next.is_some() {
                        tail = tail.next.as_deref_mut().unwrap();
                    }
                    tail.next = Some(z);
                }
                e.str_ = Some(format!("{cls}.{tgt}"));
                let mut argc2 = 0i64;
                let mut aa = recv.next.as_deref();
                while let Some(n) = aa {
                    argc2 += 1;
                    aa = n.next.as_deref();
                }
                argc2 += 1;
                e.ival = argc2;
                e.a = Some(recv);
                m = Some(sm);
            }
        }
        if m.is_none() && Self::is_array_method(&fname) {
            let rv = self.lookup_name(&buf).map(|i| self.scope[i].ty);
            let am = self.prog.find_method("Arrays", &fname);
            if rv == Some(T_ARI) && am.is_some() {
                let mut recv = self.newnode(ex::VAR, e.line);
                recv.str_ = Some(buf.clone());
                recv.next = e.a.take();
                let mut nn = self.newnode(ex::CALL, e.line);
                nn.str_ = Some(format!("Arrays.{fname}"));
                nn.a = Some(recv);
                nn.ival = e.ival + 1;
                let gt = self.type_expr(&mut nn);
                e.str_ = nn.str_.take();
                e.a = nn.a.take();
                e.ival = nn.ival;
                e.meth = nn.meth.take();
                e.kind = ex::CALL;
                return gt;
            }
        }
        if m.is_none() {
            let mut vn = self.newnode(ex::VAR, e.line);
            vn.str_ = Some(fname.clone());
            let vt = self.type_expr(&mut vn);
            if vt != T_FN {
                die(format!("baris {line}: metode '{full}' tidak ada"));
            }
            e.kind = ex::FCALL;
            e.str_ = None;
            e.b = Some(vn);
            let mut i = 0;
            let mut cur = e.a.as_deref_mut();
            while let Some(aa) = cur {
                if self.type_expr(aa) != T_INT {
                    die(format!(
                        "baris {line}: argumen {i} lambda harus int"
                    ));
                }
                i += 1;
                cur = aa.next.as_deref_mut();
            }
            if i > 5 {
                die(format!(
                    "baris {line}: maksimal 5 argumen pemanggilan lambda"
                ));
            }
            return T_INT;
        }
        let m = m.unwrap();
        e.meth = Some(m.clone());
        let params = m.borrow().params.clone();
        let mut i = 0usize;
        let mut cur = e.a.as_mut();
        while let Some(aa) = cur {
            let mut at = self.type_expr(aa);
            let pt = Self::param_ty(&params, i);
            if pt == T_ARI && at == T_STR {
                self.wrap_conv(aa, "Net.strbytes");
                at = T_ARI;
            } else if Self::need_arrconv(pt, at) {
                at = self.wrap_arrconv(aa, pt);
            }
            // Lambda → trait conversion: `scope(Hello, (int x, int y) => ...)`
            if pt == T_ARI {
                if let Some(trait_name) = params.get(i).and_then(|p| p.cls.clone()) {
                    if self.prog.find_trait(&trait_name).is_some()
                        && aa.kind == ex::ARROW
                    {
                        self.convert_lambda_to_trait(aa, &trait_name, line);
                        at = T_ARI;
                    }
                }
            }
            if pt == T_FN {
                if at != T_FN {
                    die(format!(
                        "baris {line}: argumen {full} butuh lambda (fn)"
                    ));
                }
            } else if !ty_can_implicit(pt, at) && !self.fits_literal(pt, aa) {
                die(format!(
                    "baris {line}: argumen {i} {full} tipe tidak cocok — butuh cast eksplisit"
                ));
            }
            i += 1;
            cur = aa.next.as_mut();
        }
        let mut want = m.borrow().nparams();
        // Constructor (__ctor) params include `this`, but `e.ival` (narg) does not.
        if m.borrow().name == "__ctor" {
            want = want.saturating_sub(1);
        }
        let got = e.ival as i32;
        if want != got {
            die(format!(
                "baris {line}: metode {full} butuh {want} argumen, dapat {got}"
            ));
        }
        e.ival = i64::from(m.borrow().index);
        let ret = m.borrow().ret;
        e.dty = ret;
        ret
    }

    /// Converts a lambda argument into an anonymous class implementing `trait_name`.
    /// Replaces `aa` (the `ex::ARROW` node) with `new Lam_N()`.
    fn convert_lambda_to_trait(
        &mut self,
        aa: &mut Box<Node>,
        trait_name: &str,
        line: u32,
    ) {
        let lambda_node = aa.as_mut();

        // Extract lambda body (block `d` or single expression `a`)
        let lam_body = lambda_node.d.take().or_else(|| lambda_node.a.take());

        // Anonymous class name
        let cls_name = format!("Lam_{}", self.lam_class_counter);
        self.lam_class_counter += 1;

        // Register the anonymous class
        let class_ref = Rc::new(RefCell::new(Class {
            name: cls_name.clone(),
            ..Class::default()
        }));
        self.prog.classes.insert(0, class_ref.clone());

        // Find the trait and its first method (the one the lambda implements)
        let trait_ref = self
            .prog
            .find_trait(trait_name)
            .unwrap_or_else(|| die(format!("convert_lambda_to_trait: trait '{trait_name}' tidak ditemukan")));
        let trait_methods = &trait_ref.borrow().methods;
        let tm = trait_methods.first().unwrap_or_else(|| {
            die(format!("convert_lambda_to_trait: trait '{trait_name}' tidak memiliki metode"))
        });

        // Create trait method implementation with lambda body
        let m = Method {
            cls: cls_name.clone(),
            name: tm.name.clone(),
            ret: tm.ret,
            retcls: tm.retcls.clone(),
            params: tm.params.clone(),
            body: lam_body,
            is_inst: true,
            ..Method::default()
        };
        let m = Rc::new(RefCell::new(m));
        self.prog.methods.insert(0, m.clone());

        // Add a default constructor `__ctor` so `new Lam_N()` can find it.
        let ctor = Method {
            cls: cls_name.clone(),
            name: "__ctor".into(),
            ret: T_VOID,
            params: vec![],
            body: None,
            is_inst: true,
            ..Method::default()
        };
        let ctor = Rc::new(RefCell::new(ctor));
        self.prog.methods.insert(0, ctor);

        // Replace lambda with `new Lam_N()`
        let mut new_node = self.newnode(ex::CALL, line);
        new_node.str_ = Some(format!("{cls_name}.__ctor"));
        new_node.a = crate::parser::list_from(Vec::new());
        new_node.ival = 0;
        *aa = new_node;
    }

    pub(crate) fn need_arrconv(dst: u8, src: u8) -> bool {
        if dst == src {
            return false;
        }
        if !ty_is_bufish(dst) || !ty_is_bufish(src) {
            return false;
        }
        ty_is_packedarr(dst) || ty_is_packedarr(src)
    }

    pub(crate) fn is_str_method(n: &str) -> bool {
        matches!(
            n,
            "charAt"
                | "substring"
                | "sub"
                | "slice"
                | "len"
                | "indexOf"
                | "lastIndexOf"
                | "contains"
                | "startsWith"
                | "endsWith"
                | "trim"
                | "trimLeft"
                | "trimRight"
                | "strip"
                | "upper"
                | "lower"
                | "capitalize"
                | "uncapitalize"
                | "swapCase"
                | "repeat"
                | "equals"
                | "equalsIgnoreCase"
                | "isEmpty"
                | "isBlank"
                | "toInt"
                | "toLong"
                | "toDouble"
                | "toFloat"
                | "toShort"
                | "toByte"
                | "toBool"
                | "utf8Count"
                | "utf8Valid"
                | "utf8Slice"
                | "utf8Reverse"
                | "replaceSeq"
                | "replace"
                | "countByte"
                | "count"
                | "padLeft"
                | "padRight"
                | "center"
                | "left"
                | "right"
                | "truncate"
                | "ellipsis"
                | "before"
                | "after"
                | "beforeLast"
                | "afterLast"
                | "between"
                | "removePrefix"
                | "removeSuffix"
                | "split"
                | "splitStr"
                | "lines"
                | "words"
                | "isDigits"
                | "isNumber"
                | "isHex"
        )
    }

    pub(crate) fn is_array_method(n: &str) -> bool {
        matches!(
            n,
            "forEach"
                | "forEachIndexed"
                | "map"
                | "filter"
                | "reduce"
                | "any"
                | "all"
                | "countWhere"
                | "findIndex"
                | "sumBy"
                | "copy"
                | "reverse"
        )
    }

    pub(crate) fn obj_class(&mut self, n: &mut Node) -> Option<String> {
        if n.kind == ex::VAR {
            let name = n.str_.clone().unwrap_or_default();
            return self.lookup_name(&name).and_then(|i| self.scope[i].cls.clone());
        }
        if n.kind == ex::FLD {
            self.type_expr(n);
            return n.cls.clone();
        }
        if n.kind == ex::NEWARR {
            return n.cls.clone();
        }
        None
    }

    pub(crate) fn field_of(&mut self, obj: &mut Node, fname: &str, line: u32) -> Field {
        let Some(bc) = self.obj_class(obj) else {
            die(format!(
                "baris {line}: akses field '{fname}' butuh variabel objek sederhana \
                 (simpan dulu: P p = ...; lalu p.{fname})"
            ));
        };
        let Some(c) = self.prog.find_class(&bc) else {
            die(format!("baris {line}: class {bc} tidak punya field '{fname}'"));
        };
        if c.borrow().tparam.is_some() {
            let cn = c.borrow().name.clone();
            die(format!(
                "baris {line}: class generik '{cn}' butuh argumen tipe (mis. {cn}<int>)"
            ));
        }
        let f = c
            .borrow()
            .fields
            .iter()
            .find(|f| f.name == fname)
            .cloned();
        let Some(f) = f else {
            die(format!("baris {line}: class {bc} tidak punya field '{fname}'"));
        };
        f
    }

    // ── constant folding ────────────────────────────────────────────

    fn fold_wrap(v: u64, t: u8) -> i64 {
        let w = ty_width(t);
        if w >= 64 {
            return v as i64;
        }
        let m = (1u64 << w) - 1;
        let mut v = v & m;
        if !ty_is_uint(t) && ((v >> (w - 1)) & 1) == 1 {
            v |= !m;
        }
        v as i64
    }

    fn fold_lit(n: Option<&Node>, out: &mut i64) -> bool {
        let Some(n) = n else { return false };
        if (n.kind == ex::INT || n.kind == ex::BOOL) && !ty_is_float(n.dty) {
            *out = n.ival;
            return true;
        }
        if n.kind == ex::UN
            && n.str_.as_deref() == Some("-")
            && n.a
                .as_deref()
                .is_some_and(|a| (a.kind == ex::INT || a.kind == ex::BOOL) && !ty_is_float(a.dty))
        {
            *out = -n.a.as_ref().unwrap().ival;
            return true;
        }
        false
    }

    fn fold_to_int(e: &mut Node, t: u8, v: i64) {
        e.kind = ex::INT;
        e.str_ = None;
        e.dty = t;
        e.ival = v;
        e.fval = v as f64;
        e.typed = true;
    }

    fn fold_to_bool(e: &mut Node, v: bool) {
        e.kind = ex::BOOL;
        e.str_ = None;
        e.dty = T_BOOL;
        e.ival = i64::from(v);
        e.typed = true;
    }

    fn fold_un(&mut self, e: &mut Node, t: u8) -> u8 {
        let Some(a) = e.a.as_deref() else { return t };
        let op = e.str_.clone().unwrap_or_default();
        let c = op.as_bytes().first().copied().unwrap_or(0);
        if (a.kind == ex::INT || a.kind == ex::BOOL) && ty_is_float(a.dty) {
            if c == b'-' {
                let fval = a.fval;
                e.kind = ex::INT;
                e.str_ = None;
                e.dty = t;
                e.ival = 0;
                e.fval = if t == T_FLOAT {
                    f64::from(-(fval as f32))
                } else {
                    -fval
                };
                e.typed = true;
            }
            return t;
        }
        let mut v = 0i64;
        if !Self::fold_lit(Some(a), &mut v) {
            return t;
        }
        if c == b'!' {
            Self::fold_to_bool(e, v == 0);
            return T_BOOL;
        }
        if c == b'~' {
            Self::fold_to_int(e, t, Self::fold_wrap(!(v as u64), t));
            return t;
        }
        Self::fold_to_int(e, t, Self::fold_wrap((v.wrapping_neg()) as u64, t));
        t
    }

    fn fold_bin(&mut self, e: &mut Node, t: u8) -> u8 {
        if e.kind != ex::BIN || e.a.is_none() || e.b.is_none() || e.str_.is_none() {
            return t;
        }
        let opstr = e.str_.clone().unwrap();
        let op = opstr.as_bytes().first().copied().unwrap_or(0);
        let two = opstr.len() > 1;
        let (akind, adty, afval) = {
            let a = e.a.as_deref().unwrap();
            (a.kind, a.dty, a.fval)
        };
        let (bkind, bdty, bfval) = {
            let b = e.b.as_deref().unwrap();
            (b.kind, b.dty, b.fval)
        };

        if akind == ex::INT
            && ty_is_float(adty)
            && bkind == ex::INT
            && ty_is_float(bdty)
            && matches!(op, b'+' | b'-' | b'*' | b'/')
            && !two
        {
            let p = ty_promote(adty, bdty);
            let r = if p == T_FLOAT {
                let x = afval as f32;
                let y = bfval as f32;
                let z = match op {
                    b'+' => x + y,
                    b'-' => x - y,
                    b'*' => x * y,
                    _ => x / y,
                };
                f64::from(z)
            } else {
                match op {
                    b'+' => afval + bfval,
                    b'-' => afval - bfval,
                    b'*' => afval * bfval,
                    _ => afval / bfval,
                }
            };
            e.kind = ex::INT;
            e.str_ = None;
            e.dty = p;
            e.ival = 0;
            e.fval = r;
            e.typed = true;
            return p;
        }

        let mut av = 0i64;
        let mut bv = 0i64;
        if !Self::fold_lit(e.a.as_deref(), &mut av) || !Self::fold_lit(e.b.as_deref(), &mut bv) {
            return t;
        }
        let lt = adty;
        let rt = bdty;
        if !ty_is_int(lt) || !ty_is_int(rt) {
            return t;
        }

        let is_shift = opstr == "<<" || opstr == ">>" || opstr == ">>>";
        let mut is_cmp = (op == b'=' || op == b'!') && two;
        if !is_cmp && !is_shift {
            is_cmp = op == b'<' || op == b'>' || opstr == "<=" || opstr == ">=";
        }
        let is_logic = (op == b'&' || op == b'|') && two;
        let p = if is_shift { lt } else { ty_promote(lt, rt) };
        if ty_is_float(p) || !ty_is_int(p) {
            return t;
        }
        let w = ty_width(p);
        if w <= 0 || w > 64 {
            return t;
        }
        let mask: u64 = if w >= 64 { u64::MAX } else { (1u64 << w) - 1 };
        let ua = (av as u64) & mask;
        let ub = (bv as u64) & mask;
        let sh = (64 - w) as u32;
        let sa = ((ua << sh) as i64) >> sh;
        let sb = ((ub << sh) as i64) >> sh;

        if is_logic {
            Self::fold_to_bool(e, if op == b'&' { sa != 0 && sb != 0 } else { sa != 0 || sb != 0 });
            return T_BOOL;
        }
        if is_cmp {
            let r = if op == b'=' {
                ua == ub
            } else if op == b'!' {
                ua != ub
            } else if ty_is_uint(p) {
                if opstr == "<=" {
                    ua <= ub
                } else if opstr == ">=" {
                    ua >= ub
                } else if op == b'<' {
                    ua < ub
                } else {
                    ua > ub
                }
            } else if opstr == "<=" {
                sa <= sb
            } else if opstr == ">=" {
                sa >= sb
            } else if op == b'<' {
                sa < sb
            } else {
                sa > sb
            };
            Self::fold_to_bool(e, r);
            return T_BOOL;
        }

        let ur: u64 = if is_shift {
            if w != 32 && w != 64 {
                return t;
            }
            let cnt = (ub & (w as u64 - 1)) as u32;
            if op == b'<' {
                ua << cnt
            } else if opstr == ">>>" {
                ua >> cnt
            } else if cnt == 0 {
                ua
            } else if sa < 0 {
                (ua >> cnt) | (((1u64 << cnt) - 1) << (w as u32 - cnt))
            } else {
                ua >> cnt
            }
        } else if op == b'+' || op == b'-' || op == b'*' {
            match op {
                b'+' => ua.wrapping_add(ub),
                b'-' => ua.wrapping_sub(ub),
                _ => ua.wrapping_mul(ub),
            }
        } else if op == b'&' || op == b'|' || op == b'^' {
            match op {
                b'&' => ua & ub,
                b'|' => ua | ub,
                _ => ua ^ ub,
            }
        } else if op == b'/' || op == b'%' {
            if ub == 0 {
                return t;
            }
            if ty_is_uint(p) {
                if op == b'/' { ua / ub } else { ua % ub }
            } else if sb == -1
                && sa == if w == 64 { i64::MIN } else { -2147483648 }
            {
                if op == b'/' { sa as u64 } else { 0 }
            } else if op == b'/' {
                (sa / sb) as u64
            } else {
                (sa % sb) as u64
            }
        } else {
            return t;
        };
        Self::fold_to_int(e, p, Self::fold_wrap(ur, p));
        p
    }

    pub(crate) fn fits_literal(&mut self, dst: u8, e: &mut Node) -> bool {
        if !ty_is_int(dst) {
            return false;
        }
        let v = if e.kind == ex::INT {
            e.ival
        } else if e.kind == ex::UN
            && e.str_.as_deref() == Some("-")
            && e.a.as_deref().is_some_and(|a| a.kind == ex::INT)
        {
            -e.a.as_ref().unwrap().ival
        } else {
            return false;
        };
        match dst {
            T_INT => (-2147483648..=2147483647).contains(&v),
            T_LONG => true,
            T_UINT8 => (0..=255).contains(&v),
            T_UINT16 => (0..=65535).contains(&v),
            T_UINT32 => (0..=4294967295).contains(&v),
            T_UINT64 => true,
            T_BYTE => (-128..=127).contains(&v),
            T_SHORT => (-32768..=32767).contains(&v),
            _ => false,
        }
    }
}

fn str_method_target(n: &str) -> &str {
    match n {
        "charAt" => "at",
        "substring" => "sub",
        "equals" => "eq",
        _ => n,
    }
}

/// Unused parameter helper kept close to the C signature.
#[allow(dead_code)]
fn _t(t: &Tok) -> String {
    tok_text(t)
}

use crate::token::Tok;
