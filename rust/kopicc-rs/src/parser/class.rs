//! Class, enum, trait and generic declarations — port of `parse_class.inc`.

use std::cell::RefCell;
use std::rc::Rc;

use crate::ast::*;
use crate::diag::{self, die};
use crate::parser::{tok_text, Parser};
use crate::token::*;
use crate::ty::*;

impl Parser {
    pub(crate) fn skip_mods(&mut self) {
        while self.at(KW_PUBLIC) || self.at(KW_PRIVATE) || self.at(KW_STATIC) || self.at(KW_FINAL) {
            self.advance();
        }
    }

    pub(crate) fn mods_static(&mut self) -> bool {
        let mut st = false;
        loop {
            if self.at(KW_PUBLIC) || self.at(KW_PRIVATE) || self.at(KW_FINAL) {
                self.advance();
                continue;
            }
            if self.at(KW_STATIC) {
                st = true;
                self.advance();
                continue;
            }
            break;
        }
        st
    }

    pub(crate) fn parse_trait(&mut self) {
        self.advance(); // 'trait'
        let line = self.peek_line();
        let id = self.peek_text();
        self.expect(T_ID, "nama trait");

        // Prepend namespace prefix for qualified names (e.g. `NS::MyTrait`)
        let qualified_id = if let Some(ref ns) = self.prog.curns {
            format!("{ns}::{id}")
        } else {
            id.clone()
        };

        if self.prog.find_class(&qualified_id).is_some() {
            die(format!(
                "baris {line}: trait '{qualified_id}' bentrok dengan nama class"
            ));
        }
        if self.prog.find_trait(&qualified_id).is_some() {
            die(format!(
                "baris {line}: trait '{qualified_id}' dideklarasikan dua kali"
            ));
        }
        let td: TraitRef = Rc::new(RefCell::new(TraitDef {
            name: qualified_id.clone(),
            ..TraitDef::default()
        }));
        self.prog.traits.insert(0, td.clone());
        let saved_cls = self.prog.curcls.clone();
        self.prog.curcls = Some(qualified_id.clone());

        self.expect(u16::from(b'{'), "'{' setelah nama trait");
        while !self.at(u16::from(b'}')) {
            let was_static = self.mods_static();
            let mut ret;
            let mut retcls: Option<String> = None;
            // New syntax: `fn name(params) : ReturnType { body }`
            if self.at(KW_FN) {
                self.advance(); // consume 'fn'
                let mn = self.peek_text();
                self.expect(T_ID, "nama metode trait");
                self.expect(u16::from(b'('), "'(' setelah nama metode trait");
                let mut params: Vec<Param> = Vec::new();
                if !was_static {
                    params.push(Param {
                        name: "this".into(),
                        ty: T_ARI,
                        cls: None,
                    });
                }
                if !self.at(u16::from(b')')) {
                    loop {
                        let cur = if self.at(T_ID) && self.tokat(1, T_ID) {
                            Some(self.peek_text())
                        } else {
                            None
                        };
                        let (pt, pcls) = match cur {
                            Some(c) if self.prog.find_class(&c).is_some() => {
                                self.advance();
                                (T_ARI, Some(c))
                            }
                            _ => (self.type_opt(), None),
                        };
                        if pt == T_VOID {
                            let l = self.peek_line();
                            die(format!("baris {l}: tipe parameter void"));
                        }
                        let pn = self.peek_text();
                        self.expect(T_ID, "nama parameter");
                        params.push(Param {
                            name: pn,
                            ty: pt,
                            cls: pcls,
                        });
                        if self.at(u16::from(b',')) {
                            self.advance();
                            continue;
                        }
                        break;
                    }
                }
                self.expect(u16::from(b')'), "')' setelah parameter trait");
                // Return type after params: `: Type`
                if self.at(u16::from(b':')) || self.at(T_ARROW) {
                    self.advance();
                    let (r, rc) = self.parse_fn_ret();
                    ret = r;
                    retcls = rc;
                } else {
                    ret = T_VOID;
                }
                let body = if self.at(u16::from(b'{')) {
                    self.block()
                } else {
                    self.expect(u16::from(b';'), "';' atau '{' setelah signature trait");
                    None
                };
                td.borrow_mut().methods.insert(
                    0,
                    TraitMethod {
                        name: mn,
                        ret,
                        params,
                        body,
                        retcls,
                    },
                );
                continue;
            }
            // Old syntax: `type name(params) { body }`
            ret = self.type_opt();
            if ret == T_FN {
                let l = self.peek_line();
                die(format!(
                    "baris {l}: metode trait dengan return lambda belum didukung"
                ));
            }
            let mn = self.peek_text();
            self.expect(T_ID, "nama metode trait");
            self.expect(u16::from(b'('), "'(' setelah nama metode trait");
            let mut params: Vec<Param> = Vec::new();
            if !was_static {
                params.push(Param {
                    name: "this".into(),
                    ty: T_ARI,
                    cls: None,
                });
            }
            if !self.at(u16::from(b')')) {
                loop {
                    let cur = if self.at(T_ID) && self.tokat(1, T_ID) {
                        Some(self.peek_text())
                    } else {
                        None
                    };
                    let (pt, pcls) = match cur {
                        Some(c) if self.prog.find_class(&c).is_some() => {
                            self.advance();
                            (T_ARI, Some(c))
                        }
                        _ => (self.type_opt(), None),
                    };
                    if pt == T_VOID {
                        let l = self.peek_line();
                        die(format!("baris {l}: tipe parameter void"));
                    }
                    let pn = self.peek_text();
                    self.expect(T_ID, "nama parameter");
                    params.push(Param {
                        name: pn,
                        ty: pt,
                        cls: pcls,
                    });
                    if self.at(u16::from(b',')) {
                        self.advance();
                        continue;
                    }
                    break;
                }
            }
            self.expect(u16::from(b')'), "')' setelah parameter trait");

            let body = if self.at(u16::from(b'{')) {
                self.block()
            } else {
                self.expect(u16::from(b';'), "';' atau '{' setelah signature trait");
                None
            };
            td.borrow_mut().methods.insert(
                0,
                TraitMethod {
                    name: mn,
                    ret,
                    params,
                    body,
                    retcls: None,
                },
            );
        }
        self.expect(u16::from(b'}'), "'}' tutup trait");
        if self.at(u16::from(b';')) {
            self.advance();
        }
        self.prog.curcls = saved_cls;
    }

    pub(crate) fn parse_enum(&mut self) {
        self.advance(); // 'enum'
        let line = self.peek_line();
        let id = self.peek_text();
        self.expect(T_ID, "nama enum");

        // Prepend namespace prefix for qualified names (e.g. `NS::MyEnum`)
        let qualified_id = if let Some(ref ns) = self.prog.curns {
            format!("{ns}::{id}")
        } else {
            id.clone()
        };

        if self.prog.find_class(&qualified_id).is_some() {
            die(format!(
                "baris {line}: enum '{qualified_id}' bentrok dengan nama class"
            ));
        }
        if self.prog.find_enum(&qualified_id).is_some() {
            die(format!(
                "baris {line}: enum '{qualified_id}' dideklarasikan dua kali"
            ));
        }
        let ed: EnumRef = Rc::new(RefCell::new(EnumDef {
            name: qualified_id,
            ..EnumDef::default()
        }));
        self.prog.enums.insert(0, ed.clone());

        self.expect(u16::from(b'{'), "'{' setelah nama enum");
        let mut next: i64 = 0;
        while !self.at(u16::from(b'}')) {
            let cline = self.peek_line();
            let cn = self.peek_text();
            self.expect(T_ID, "nama konstanta enum");
            let mut v = next;
            if self.at(u16::from(b'=')) {
                self.advance();
                let mut neg = false;
                if self.at(u16::from(b'-')) {
                    self.advance();
                    neg = true;
                }
                if !self.at(T_NUM) {
                    die(format!(
                        "baris {cline}: nilai enum '{cn}' harus literal bilangan bulat"
                    ));
                }
                v = self.ts[self.ti].num;
                self.advance();
                if neg {
                    v = -v;
                }
            }
            if ed.borrow().consts.iter().any(|k| k.name == cn) {
                let en = ed.borrow().name.clone();
                die(format!(
                    "baris {cline}: konstanta enum '{cn}' duplikat di {en}"
                ));
            }
            ed.borrow_mut().consts.insert(
                0,
                EnumConst {
                    name: cn,
                    val: v,
                },
            );
            next = v + 1;
            if self.at(u16::from(b',')) {
                self.advance();
                continue;
            }
            break;
        }
        self.expect(u16::from(b'}'), "'}' tutup enum");
        if self.at(u16::from(b';')) {
            self.advance();
        }
    }

    fn class_field(c: &ClassRef, name: &str) -> Option<Field> {
        c.borrow().fields.iter().find(|f| f.name == name).cloned()
    }

    /// Registrasi field baru (prepend, seperti daftar C).
    fn add_field(c: &ClassRef, name: String, ty: u8, cls: Option<String>) {
        let mut b = c.borrow_mut();
        let idx = b.nfields;
        b.nfields += 1;
        b.fields.insert(0, Field { name, idx, ty, cls });
    }

    fn gen_suffix(t: u8, tcls: &Option<String>) -> String {
        match t {
            T_INT => "int",
            T_LONG => "long",
            T_BOOL => "bool",
            T_DOUBLE => "double",
            T_FLOAT => "float",
            T_BYTE => "byte",
            T_SHORT => "short",
            T_UINT8 => "u8",
            T_UINT16 => "u16",
            T_UINT32 => "u32",
            T_UINT64 => "u64",
            T_STR => "str",
            T_ARI => tcls.as_deref().unwrap_or("obj"),
            _ => "x",
        }
        .to_string()
    }

    fn gen_subst_node(n: &mut Node, tmpl: &str, mangled: &str, aty: u8) {
        if n.dty == T_TVAR {
            n.dty = aty;
        }
        if n.cls.as_deref() == Some(tmpl) {
            n.cls = Some(mangled.to_string());
        }
        if (n.kind == ex::CALL || n.kind == ex::NEWOBJ || n.kind == ex::PCALL)
            && let Some(s) = n.str_.clone() {
                if let Some(rest) = s.strip_prefix(tmpl) {
                    if rest.starts_with('.') {
                        n.str_ = Some(format!("{mangled}{rest}"));
                    }
                } else if s == tmpl {
                    n.str_ = Some(mangled.to_string());
                }
            }
        for child in [&mut n.a, &mut n.b, &mut n.c, &mut n.d] {
            if let Some(x) = child.as_deref_mut() {
                Self::gen_subst_node(x, tmpl, mangled, aty);
            }
        }
    }

    fn gen_subst_list(n: &mut Option<Box<Node>>, tmpl: &str, mangled: &str, aty: u8) {
        let mut cur = n.as_deref_mut();
        while let Some(node) = cur {
            Self::gen_subst_node(node, tmpl, mangled, aty);
            cur = node.next.as_deref_mut();
        }
    }

    /// Monomorphises `base<aty>` into a concrete class, as `instantiate_generic`.
    fn instantiate_generic(
        &mut self,
        base: &str,
        aty: u8,
        acls: &Option<String>,
        line: u32,
    ) -> String {
        let Some(g) = self.prog.find_class(base) else {
            die(format!("baris {line}: '{base}' bukan class generik"));
        };
        if g.borrow().tparam.is_none() {
            die(format!("baris {line}: '{base}' bukan class generik"));
        }
        let suf = Self::gen_suffix(aty, acls);
        let name = format!("{base}${suf}");
        if let Some(ex) = self.prog.find_class(&name) {
            return ex.borrow().name.clone();
        }

        let nc: ClassRef = Rc::new(RefCell::new(Class {
            name: name.clone(),
            nfields: g.borrow().nfields,
            ..Class::default()
        }));
        self.prog.classes.insert(0, nc.clone());

        let gfields = g.borrow().fields.clone();
        {
            let mut nb = nc.borrow_mut();
            for f in &gfields {
                let (ty, cls) = if f.ty == T_TVAR {
                    (aty, acls.clone())
                } else if f.cls.as_deref() == Some(base) {
                    (f.ty, Some(name.clone()))
                } else {
                    (f.ty, f.cls.clone())
                };
                nb.fields.push(Field {
                    name: f.name.clone(),
                    idx: f.idx,
                    ty,
                    cls,
                });
            }
        }

        let gmethods = g.borrow().gmethods.clone();
        for m in gmethods {
            let mb = m.borrow();
            let (mut ret, mut retcls) = (mb.ret, mb.retcls.clone());
            if ret == T_TVAR {
                ret = aty;
                retcls = acls.clone();
            } else if retcls.as_deref() == Some(base) {
                retcls = Some(name.clone());
            }
            let mut params = Vec::with_capacity(mb.params.len());
            for p in &mb.params {
                let (pt, pcls) = if p.ty == T_TVAR {
                    (aty, acls.clone())
                } else if p.cls.as_deref() == Some(base) {
                    (p.ty, Some(name.clone()))
                } else {
                    (p.ty, p.cls.clone())
                };
                params.push(Param {
                    name: p.name.clone(),
                    ty: pt,
                    cls: pcls,
                });
            }
            let mut q = Method {
                cls: name.clone(),
                name: mb.name.clone(),
                ret,
                retcls,
                params,
                body: clone_node(&mb.body),
                is_inst: mb.is_inst,
                index: mb.index,
                nlocals: mb.nlocals,
                ..Method::default()
            };
            Self::gen_subst_list(&mut q.body, base, &name, aty);
            drop(mb);
            self.prog.methods.insert(0, Rc::new(RefCell::new(q)));
        }
        name
    }

    pub(crate) fn parse_generic_ref(&mut self, base: &str, line: u32) -> String {
        self.expect(u16::from(b'<'), "'<' pada argumen tipe generik");
        let cur = if self.at(T_ID) {
            Some(self.peek_text())
        } else {
            None
        };
        let aty;
        let mut acls: Option<String> = None;
        let mut selfref = false;
        let mut nested = false;
        if let Some(cn) = cur
            .clone()
            .filter(|c| self.prog.find_class(c).is_some())
        {
            let ac = self.prog.find_class(&cn).unwrap();
            nested = ac.borrow().tparam.is_some();
            acls = Some(cn);
            self.advance();
            aty = T_ARI;
        } else if cur
            .as_deref()
            .is_some_and(|cn| self.g_tvar.as_deref().is_some_and(|tv| cn == tv))
        {
            if self.prog.curcls.as_deref() != Some(base) {
                die(format!(
                    "baris {line}: argumen tipe generik dari class generik lain belum didukung"
                ));
            }
            self.advance();
            aty = T_TVAR;
            selfref = true;
        } else {
            aty = self.type_opt();
        }
        if nested {
            die(format!(
                "baris {line}: argumen tipe generik bersarang belum didukung"
            ));
        }
        if ty_is_arr(aty) {
            die(format!(
                "baris {line}: array sebagai argumen tipe generik belum didukung"
            ));
        }
        self.expect(u16::from(b'>'), "'>' penutup argumen tipe");
        if selfref {
            return base.to_string();
        }
        self.instantiate_generic(base, aty, &acls, line)
    }

    fn generic_decl_is_method(&self) -> bool {
        let mut k = self.ti + 1;
        loop {
            let ty = match self.ts.get(k) {
                Some(t) => t.ty,
                None => return false,
            };
            if ty == 0 || ty == u16::from(b'>') {
                break;
            }
            k += 1;
        }
        self.ts.get(k).is_some_and(|t| t.ty == u16::from(b'>'))
            && self.ts.get(k + 1).is_some_and(|t| t.ty == T_ID)
            && self.ts.get(k + 2).is_some_and(|t| t.ty == u16::from(b'('))
    }

    fn field_ty_ok(t: u8) -> bool {
        t == T_TVAR
            || t == T_INT
            || t == T_BOOL
            || t == T_BYTE
            || t == T_SHORT
            || t == T_UINT8
            || t == T_UINT16
            || t == T_LONG
            || t == T_STR
            || t == T_FLOAT
            || t == T_DOUBLE
            || ty_is_arr(t)
    }

    fn clone_params(ps: &[Param], thiscls: &str) -> Vec<Param> {
        let mut out: Vec<Param> = ps
            .iter()
            .map(|p| Param {
                name: p.name.clone(),
                ty: p.ty,
                cls: p.cls.clone(),
            })
            .collect();
        if let Some(h) = out.first_mut()
            && h.ty == T_ARI && h.cls.is_none() && h.name == "this" {
                h.cls = Some(thiscls.to_string());
            }
        out
    }

    fn apply_traits(&mut self, c: &ClassRef, td: &TraitRef) {
        let cname = c.borrow().name.clone();
        let tname = td.borrow().name.clone();
        let methods: Vec<TraitMethod> = td
            .borrow()
            .methods
            .iter()
            .map(|tm| TraitMethod {
                name: tm.name.clone(),
                ret: tm.ret,
                params: tm.params.clone(),
                body: clone_node(&tm.body),
                retcls: tm.retcls.clone(),
            })
            .collect();
        for tm in methods {
            let overridden = self.prog.find_method(&cname, &tm.name).is_some();
            if tm.body.is_some() {
                let mname = format!("__tr_{tname}_{}", tm.name);
                if self.prog.find_method(&cname, &mname).is_none() {
                    let params = Self::clone_params(&tm.params, &cname);
                    let is_inst = params.first().is_some_and(|p| p.name == "this");
                    let pm = Method {
                        cls: cname.clone(),
                        name: mname,
                        ret: tm.ret,
                        params,
                        body: clone_node(&tm.body),
                        retcls: tm.retcls.clone(),
                        is_inst,
                        ..Method::default()
                    };
                    self.prog.methods.insert(0, Rc::new(RefCell::new(pm)));
                }
            }
            if overridden {
                continue;
            }
            let params = Self::clone_params(&tm.params, &cname);
            let is_inst = params.first().is_some_and(|p| p.name == "this");
            let m = Method {
                cls: cname.clone(),
                name: tm.name.clone(),
                ret: tm.ret,
                params,
                body: clone_node(&tm.body),
                retcls: tm.retcls.clone(),
                is_inst,
                ..Method::default()
            };
            self.prog.methods.insert(0, Rc::new(RefCell::new(m)));
        }
    }

    /// Parses the return annotation of `fn`: `: Type` or `-> Type`.
    pub(crate) fn parse_fn_ret(&mut self) -> (u8, Option<String>) {
        if self.at(KW_OBJECT) {
            self.advance();
            return (T_ARI, Some("Object".into()));
        }
        if self.at(KW_STRING) {
            return (self.type_opt(), None);
        }
        if self.at(T_ID) {
            let name = self.peek_text();
            if self.tokat(1, u16::from(b'<'))
                && self
                    .prog
                    .find_class(&name)
                    .is_some_and(|g| g.borrow().tparam.is_some())
            {
                self.advance();
                let l = self.peek_line();
                let cls = self.parse_generic_ref(&name, l);
                return (T_ARI, Some(cls));
            }
            if self.prog.find_class(&name).is_some() {
                self.advance();
                return (T_ARI, Some(name));
            }
        }
        (self.type_opt(), None)
    }

    /// Parses `(` params `)` after a method/constructor name was consumed.
    /// `this_cls` adds the implicit receiver parameter.
    pub(crate) fn parse_params(&mut self, this_cls: Option<String>) -> Vec<Param> {
        let mut params: Vec<Param> = Vec::new();
        if let Some(cn) = this_cls {
            params.push(Param {
                name: "this".into(),
                ty: T_ARI,
                cls: Some(cn),
            });
        }
        if !self.at(u16::from(b')')) {
            loop {
                // Rust/Kotlin parameter style: `name: Type`.
                if self.at(T_ID) && self.tokat(1, u16::from(b':')) {
                    let pn = self.peek_text();
                    self.advance();
                    self.advance();
                    let (pt, pcls) = if self.at(T_ID) {
                        let cname = self.peek_text();
                        if self.prog.find_class(&cname).is_some()
                            && !self.tokat(1, u16::from(b'<'))
                        {
                            self.advance();
                            (T_ARI, Some(cname))
                        } else if self.prog.find_trait(&cname).is_some() {
                            self.advance();
                            (T_ARI, Some(cname))
                        } else {
                            (self.type_opt(), None)
                        }
                    } else {
                        (self.type_opt(), None)
                    };
                    if pt == T_VOID {
                        let l = self.peek_line();
                        die(format!("baris {l}: tipe parameter void"));
                    }
                    params.push(Param {
                        name: pn,
                        ty: pt,
                        cls: pcls,
                    });
                    if self.at(u16::from(b',')) {
                        self.advance();
                        continue;
                    }
                    break;
                }
                let cur = if self.at(T_ID) {
                    Some(self.peek_text())
                } else {
                    None
                };
                let gen_hit = cur.as_ref().is_some_and(|c| {
                    self.tokat(1, u16::from(b'<'))
                        && self
                            .prog
                            .find_class(c)
                            .is_some_and(|g| g.borrow().tparam.is_some())
                });
                let class_hit = cur
                    .as_ref()
                    .is_some_and(|c| self.tokat(1, T_ID) && self.prog.find_class(c).is_some());
                let trait_hit = cur
                    .as_ref()
                    .is_some_and(|c| self.tokat(1, T_ID) && self.prog.find_trait(c).is_some());
                let (pt, pcls) = if gen_hit {
                    let base = cur.clone().unwrap();
                    self.advance();
                    let l = self.peek_line();
                    (T_ARI, Some(self.parse_generic_ref(&base, l)))
                } else if class_hit {
                    let c = cur.unwrap();
                    self.advance();
                    (T_ARI, Some(c))
                } else if trait_hit {
                    let t = cur.unwrap();
                    self.advance();
                    (T_ARI, Some(t))
                } else {
                    (self.type_opt(), None)
                };
                if pt == T_VOID {
                    let l = self.peek_line();
                    die(format!("baris {l}: tipe parameter void"));
                }
                let pn = self.peek_text();
                self.expect(T_ID, "nama parameter");
                params.push(Param {
                    name: pn,
                    ty: pt,
                    cls: pcls,
                });
                if self.at(u16::from(b',')) {
                    self.advance();
                    continue;
                }
                break;
            }
        }
        params
    }

    pub(crate) fn parse_class(&mut self, is_struct: bool, is_namespace: bool) {
        let kw = if is_namespace {
            "namespace"
        } else if is_struct {
            "struct"
        } else {
            "class"
        };
        if is_namespace || is_struct {
            self.advance();
        } else {
            self.skip_mods();
        }
        let mut is_impl = false;
        if is_namespace || is_struct {
            // `namespace`/`struct` already consumed their keyword.
        } else if self.at(KW_IMPL) {
            self.advance();
            is_impl = true;
        } else {
            self.expect(KW_CLASS, "'class'");
        }
        let idline = self.peek_line();
        let id = self.peek_text();
        self.expect(
            T_ID,
            if is_impl {
                "nama class setelah impl"
            } else {
                "nama class"
            },
        );

        // Prepend namespace prefix for qualified names (e.g. `NS::MyClass`)
        let qualified_id = if let Some(ref ns) = self.prog.curns {
            format!("{ns}::{id}")
        } else {
            id.clone()
        };

        let c: ClassRef = if is_impl {
            let Some(c) = self.prog.find_class(&qualified_id) else {
                die(format!(
                    "baris {idline}: impl '{qualified_id}': class belum dideklarasikan — taruh impl setelah class-nya (gaya definisi luar C++)"
                ));
            };
            c
        } else {
            if self.prog.find_class(&qualified_id).is_some() {
                die(format!(
                    "baris {idline}: {kw} '{qualified_id}' dideklarasikan dua kali"
                ));
            }
            if self.prog.find_enum(&qualified_id).is_some() {
                die(format!(
                    "baris {idline}: {kw} '{qualified_id}' bentrok dengan nama enum"
                ));
            }
            let nc: ClassRef = Rc::new(RefCell::new(Class {
                name: qualified_id.clone(),
                ..Class::default()
            }));
            self.prog.classes.insert(0, nc.clone());
            nc
        };

        if !is_struct && !is_namespace && self.at(u16::from(b'<')) {
            self.advance();
            let tp = self.peek_text();
            self.expect(T_ID, "nama parameter tipe generik");
            c.borrow_mut().tparam = Some(tp);
            self.expect(u16::from(b'>'), "'>' penutup parameter tipe");
        }
        let cname = c.borrow().name.clone();
        self.prog.curcls = Some(cname.clone());

        let mut trait_list: Vec<TraitRef> = Vec::new();
        if is_namespace && self.at(u16::from(b':')) {
            let l = self.peek_line();
            die(format!(
                "baris {l}: namespace tidak memakai trait — pakai class"
            ));
        }
        if self.at(u16::from(b':')) {
            if is_struct {
                let l = self.peek_line();
                die(format!(
                    "baris {l}: struct tidak mendukung trait — pakai class"
                ));
            }
            if c.borrow().tparam.is_some() {
                let l = self.peek_line();
                die(format!(
                    "baris {l}: class generik belum mendukung trait"
                ));
            }
            self.advance();
            loop {
                let tl = self.peek_line();
                let tn = self.peek_text();
                self.expect(T_ID, "nama trait");
                let Some(td) = self.prog.find_trait(&tn) else {
                    die(format!(
                        "baris {tl}: trait '{tn}' tidak ada (definisikan trait sebelum dipakai)"
                    ));
                };
                if trait_list.len() >= 16 {
                    die(format!("baris {tl}: terlalu banyak trait (maks 16)"));
                }
                trait_list.push(td);
                if self.at(u16::from(b',')) {
                    self.advance();
                    continue;
                }
                break;
            }
        }

        self.g_tvar = c.borrow().tparam.clone();
        self.expect(
            u16::from(b'{'),
            if is_struct {
                "'{' setelah nama struct"
            } else {
                "'{' setelah nama class"
            },
        );

        while !self.at(u16::from(b'}')) {
            let mut was_static = false;
            if is_struct {
                if self.at(KW_PUBLIC) || self.at(KW_PRIVATE) || self.at(KW_FINAL) {
                    let l = self.peek_line();
                    die(format!(
                        "baris {l}: struct tidak memakai modifier akses — semua field publik"
                    ));
                }
                if self.at(KW_STATIC) {
                    let l = self.peek_line();
                    die(format!(
                        "baris {l}: struct tidak mendukung field/metode static"
                    ));
                }
            } else if is_namespace {
                // Members of a namespace are always static, like a Kotlin
                // `object`; `pub`/`private` still parse and are ignored here.
                self.skip_mods();
                was_static = true;
            } else {
                was_static = self.mods_static();
            }
            let rt_line = self.peek_line();
            let rt_text = self.peek_text();

            // constructor
            if self.at(T_ID) && rt_text == cname && self.tokat(1, u16::from(b'(')) {
                if is_namespace {
                    die(format!(
                        "baris {rt_line}: namespace tidak punya constructor — tulis `pub fn {cname}(...)` sebagai fungsi biasa"
                    ));
                }
                if is_struct {
                    die(format!(
                        "baris {rt_line}: struct tidak punya constructor — pakai `new {cname}()` lalu set field-nya"
                    ));
                }
                if is_impl {
                    die(format!(
                        "baris {rt_line}: impl tidak boleh berisi constructor — definisikan constructor di dalam class"
                    ));
                }
                self.advance();
                if was_static {
                    die(format!(
                        "baris {rt_line}: constructor tidak boleh static"
                    ));
                }
                if self.prog.find_method(&cname, "__ctor").is_some() {
                    die(format!(
                        "baris {rt_line}: class {cname} sudah punya constructor (overload belum didukung)"
                    ));
                }
                self.expect(u16::from(b'('), "'(' setelah nama constructor");
                let params = self.parse_params(Some(cname.clone()));
                self.expect(u16::from(b')'), "')' setelah parameter constructor");
                let body = self.stmt_or_block();
                let m = Method {
                    cls: cname.clone(),
                    name: "__ctor".into(),
                    ret: T_VOID,
                    params,
                    body,
                    is_inst: true,
                    ..Method::default()
                };
                self.prog.methods.insert(0, Rc::new(RefCell::new(m)));
                continue;
            }

            // generic-typed field: Box<int> isi;
            if self.at(T_ID)
                && self.tokat(1, u16::from(b'<'))
                && self
                    .prog
                    .find_class(&rt_text)
                    .is_some_and(|g| g.borrow().tparam.is_some())
                && !self.generic_decl_is_method()
            {
                self.advance();
                let fcls = Some(self.parse_generic_ref(&rt_text, rt_line));
                let fn_line = self.peek_line();
                let fn_text = self.peek_text();
                self.expect(T_ID, "nama field");
                self.advance();
                if is_impl {
                    die(format!(
                        "baris {fn_line}: impl hanya berisi metode; field '{fn_text}' harus dideklarasikan di dalam class"
                    ));
                }
                if was_static {
                    die(format!(
                        "baris {fn_line}: static field bertipe class belum didukung"
                    ));
                }
                if Self::class_field(&c, &fn_text).is_some()
                    || self.prog.find_constfield(&cname, &fn_text).is_some()
                {
                    die(format!(
                        "baris {fn_line}: field '{fn_text}' dideklarasikan dua kali"
                    ));
                }
                Self::add_field(&c, fn_text, T_ARI, fcls);
                continue;
            }

            // class-typed field: Titik pojok;
            if self.at(T_ID)
                && self.tokat(1, T_ID)
                && self.tokat(2, u16::from(b';'))
                && self.prog.find_class(&rt_text).is_some()
            {
                let fcls = rt_text.clone();
                if self
                    .prog
                    .find_class(&fcls)
                    .is_some_and(|g| g.borrow().tparam.is_some())
                {
                    let fname = tok_text(&self.ts[self.ti + 1]);
                    die(format!(
                        "baris {rt_line}: field '{fname}' memakai class generik '{fcls}' tanpa argumen tipe (mis. {fcls}<int>)"
                    ));
                }
                self.advance();
                let fn_line = self.peek_line();
                let fn_text = self.peek_text();
                self.expect(T_ID, "nama field");
                self.advance();
                if is_impl {
                    die(format!(
                        "baris {fn_line}: impl hanya berisi metode; field '{fn_text}' harus dideklarasikan di dalam class"
                    ));
                }
                if was_static {
                    die(format!(
                        "baris {fn_line}: static field bertipe class belum didukung — pakai static method yang mengembalikan objek"
                    ));
                }
                if Self::class_field(&c, &fn_text).is_some()
                    || self.prog.find_constfield(&cname, &fn_text).is_some()
                {
                    die(format!(
                        "baris {fn_line}: field '{fn_text}' dideklarasikan dua kali"
                    ));
                }
                Self::add_field(&c, fn_text, T_ARI, Some(fcls));
                continue;
            }

            if was_static
                && self.at(T_ID)
                && self.tokat(1, T_ID)
                && (self.tokat(2, u16::from(b'=')) || self.tokat(2, u16::from(b';')))
            {
                die(format!(
                    "baris {rt_line}: static field bertipe class belum didukung — pakai static method yang mengembalikan objek"
                ));
            }

            // ── modern method syntax: `pub fn name(a: int) : int { }` ──
            if self.at(KW_FN) {
                self.advance();
                let mn_line = self.peek_line();
                let mn = self.peek_text();
                self.expect(T_ID, "nama fungsi setelah fn");
                if is_struct {
                    die(format!(
                        "baris {mn_line}: struct tidak punya metode — pakai class"
                    ));
                }
                if mn == "new" {
                    if is_impl || is_namespace {
                        die(format!(
                            "baris {mn_line}: constructor hanya boleh di dalam class"
                        ));
                    }
                    if was_static {
                        die(format!(
                            "baris {mn_line}: constructor tidak boleh static"
                        ));
                    }
                    if self.prog.find_method(&cname, "__ctor").is_some() {
                        die(format!(
                            "baris {mn_line}: class {cname} sudah punya constructor (overload belum didukung)"
                        ));
                    }
                    self.expect(u16::from(b'('), "'(' setelah new");
                    let params = self.parse_params(Some(cname.clone()));
                    self.expect(u16::from(b')'), "')' setelah parameter constructor");
                    let body = self.stmt_or_block();
                    let m = Method {
                        cls: cname.clone(),
                        name: "__ctor".into(),
                        ret: T_VOID,
                        params,
                        body,
                        is_inst: true,
                        ..Method::default()
                    };
                    self.prog.methods.insert(0, Rc::new(RefCell::new(m)));
                    continue;
                }
                // Kotlin-style entry point: `fn main()` in a class is static.
                let is_static = was_static || is_namespace || mn == "main";
                self.expect(u16::from(b'('), "'(' setelah nama fungsi");
                let mut params = self.parse_params(if is_static {
                    None
                } else {
                    Some(cname.clone())
                });
                if params.first().is_some_and(|p| p.name == "this") {
                    params[0].ty = T_ARI;
                }
                self.expect(u16::from(b')'), "')' setelah parameter");
                let (ret, retcls) = if self.at(u16::from(b':'))
                    || self.at(T_ARROW)
                {
                    self.advance();
                    self.parse_fn_ret()
                } else {
                    (T_VOID, None)
                };
                let body = self.stmt_or_block();
                let m = Method {
                    cls: cname.clone(),
                    name: mn,
                    ret,
                    retcls,
                    params,
                    body,
                    is_inst: !is_static,
                    ..Method::default()
                };
                self.prog.methods.insert(0, Rc::new(RefCell::new(m)));
                continue;
            }

            let ret;
            let mut retcls: Option<String> = None;
            if self.at(T_ID)
                && self.tokat(1, u16::from(b'<'))
                && self
                    .prog
                    .find_class(&rt_text)
                    .is_some_and(|g| g.borrow().tparam.is_some())
            {
                self.advance();
                let l = self.peek_line();
                retcls = Some(self.parse_generic_ref(&rt_text, l));
                ret = T_ARI;
            } else if self.at(T_ID)
                && self.tokat(1, T_ID)
                && self.tokat(2, u16::from(b'('))
                && self.prog.find_class(&rt_text).is_some()
            {
                retcls = Some(rt_text.clone());
                if self
                    .prog
                    .find_class(&rt_text)
                    .is_some_and(|g| g.borrow().tparam.is_some())
                {
                    die(format!(
                        "baris {rt_line}: tipe kembalian memakai class generik '{rt_text}' tanpa argumen tipe (mis. {rt_text}<int>)"
                    ));
                }
                self.advance();
                ret = T_ARI;
            } else {
                ret = self.type_opt();
            }

            let mn_line = self.peek_line();
            let mn = self.peek_text();
            self.expect(T_ID, "nama metode");

            if self.at(u16::from(b';')) || self.at(u16::from(b'=')) {
                if is_impl && !was_static {
                    die(format!(
                        "baris {mn_line}: impl hanya berisi metode; field '{mn}' harus dideklarasikan di dalam class"
                    ));
                }
                if was_static {
                    if self.at(u16::from(b';')) {
                        die(format!(
                            "baris {mn_line}: static field '{mn}' butuh nilai awal — tulis `static <tipe> {mn} = ...;`"
                        ));
                    }
                    if !Self::field_ty_ok(ret) || ty_is_arr(ret) {
                        die(format!(
                            "baris {mn_line}: static field '{mn}' hanya mendukung int/boolean/byte/short/uint8/uint16/long/String"
                        ));
                    }
                    if Self::class_field(&c, &mn).is_some()
                        || self.prog.find_method(&cname, &mn).is_some()
                    {
                        die(format!(
                            "baris {mn_line}: '{mn}' dideklarasikan dua kali"
                        ));
                    }
                    self.advance();
                    let val = self.expr();
                    self.expect(u16::from(b';'), "';' setelah nilai static field");
                    let mut rv = Node::new(st::RETURN, mn_line);
                    rv.file = diag::file();
                    rv.a = Some(val);
                    let sm = Method {
                        cls: cname.clone(),
                        name: mn,
                        ret,
                        body: Some(Box::new(rv)),
                        is_inst: false,
                        is_constfield: true,
                        ..Method::default()
                    };
                    self.prog.methods.insert(0, Rc::new(RefCell::new(sm)));
                    continue;
                }
                if !Self::field_ty_ok(ret) && retcls.is_none() && !ty_is_float(ret) {
                    die(format!(
                        "baris {mn_line}: field '{mn}' bertipe ini belum didukung — didukung: int/boolean/byte/short/uint8/uint16/long/String, array, dan tipe class{}",
                        if is_struct { ", double/float" } else { " (double/float menyusul)" }
                    ));
                }
                if self.at(u16::from(b'=')) {
                    self.advance();
                    die(format!(
                        "baris {mn_line}: field '{mn}' tidak boleh diinisialisasi — semua field di-zero saat 'new {cname}()', set nilainya lewat method atau penugasan"
                    ));
                }
                self.advance();
                if Self::class_field(&c, &mn).is_some()
                    || self.prog.find_constfield(&cname, &mn).is_some()
                {
                    die(format!(
                        "baris {mn_line}: field '{mn}' dideklarasikan dua kali"
                    ));
                }
                let fty = if retcls.is_some() { T_INT } else { ret };
                Self::add_field(&c, mn, fty, retcls);
                continue;
            }

            if is_struct {
                die(format!(
                    "baris {mn_line}: struct '{cname}' hanya berisi field — '{mn}' terlihat seperti metode; pakai class bila butuh metode"
                ));
            }
            let is_static = was_static;
            self.expect(u16::from(b'('), "'(' setelah nama metode");
            let mut params = self.parse_params(if is_static {
                None
            } else {
                Some(cname.clone())
            });
            if params.first().is_some_and(|p| p.name == "this") {
                params[0].ty = T_ARI;
            }
            self.expect(u16::from(b')'), "')' setelah parameter");
            if mn == "main" && !is_static {
                die(format!(
                    "baris {mn_line}: main harus static — metode instance tidak bisa jadi titik masuk"
                ));
            }
            let body = self.stmt_or_block();
            let m = Method {
                cls: cname.clone(),
                name: mn,
                ret,
                retcls,
                params,
                body,
                is_inst: !is_static,
                ..Method::default()
            };
            self.prog.methods.insert(0, Rc::new(RefCell::new(m)));
        }

        // synthetic constructor factory
        let ctor = if is_impl {
            None
        } else {
            self.prog.find_method(&cname, "__ctor")
        };
        if let Some(ctor) = ctor {
            if self.prog.find_method(&cname, "__new").is_some() {
                die(format!(
                    "class {cname}: nama '__new' dipakai compiler — ganti nama method"
                ));
            }
            let (cln, cfile) = {
                let b = ctor.borrow();
                let line = b.body.as_ref().map_or(0, |x| x.line);
                let file = b.body.as_ref().and_then(|x| x.file.clone());
                (line, file)
            };
            if let Some(f) = cfile {
                diag::set_file(Some(f));
            }
            let ctor_params = ctor.borrow().params.clone();
            let params: Vec<Param> = ctor_params
                .iter()
                .filter(|p| p.name != "this")
                .map(|p| Param {
                    name: p.name.clone(),
                    ty: p.ty,
                    cls: p.cls.clone(),
                })
                .collect();
            let nfields = c.borrow().nfields;

            let mut decl = Node::new(st::VAR, cln);
            decl.file = diag::file();
            decl.dty = T_ARI;
            decl.cls = Some(cname.clone());
            decl.str_ = Some("t".into());

            let mut newarr = Node::new(ex::NEWARR, cln);
            newarr.file = diag::file();
            newarr.dty = T_ARI;
            let mut sz = Node::new(ex::INT, cln);
            sz.file = diag::file();
            sz.ival = i64::from(if nfields > 0 { nfields } else { 1 });
            sz.dty = T_INT;
            sz.typed = true;
            newarr.a = Some(Box::new(sz));
            decl.a = Some(Box::new(newarr));

            let mut call = Node::new(ex::CALL, cln);
            call.file = diag::file();
            call.str_ = Some(format!("{cname}.__ctor"));
            let mut tv = Node::new(ex::VAR, cln);
            tv.file = diag::file();
            tv.str_ = Some("t".into());
            let mut head: Option<Box<Node>> = Some(Box::new(tv));
            for p in &params {
                let mut pv = Node::new(ex::VAR, cln);
                pv.file = diag::file();
                pv.str_ = Some(p.name.clone());
                append_chain(&mut head, Some(Box::new(pv)));
            }
            call.a = head;
            call.ival = params.len() as i64 + 1;

            let mut stc = Node::new(st::EXPR, cln);
            stc.file = diag::file();
            stc.a = Some(Box::new(call));

            let mut retn = Node::new(st::RETURN, cln);
            retn.file = diag::file();
            let mut tv2 = Node::new(ex::VAR, cln);
            tv2.file = diag::file();
            tv2.str_ = Some("t".into());
            retn.a = Some(Box::new(tv2));

            decl.next = Some(Box::new(stc));
            decl.next.as_mut().unwrap().next = Some(Box::new(retn));

            let nm = Method {
                cls: cname.clone(),
                name: "__new".into(),
                ret: T_ARI,
                retcls: Some(cname.clone()),
                params,
                body: Some(Box::new(decl)),
                is_inst: false,
                ..Method::default()
            };
            self.prog.methods.insert(0, Rc::new(RefCell::new(nm)));
        }

        for td in &trait_list {
            self.apply_traits(&c, td);
        }

        // move template methods out of `prog.methods`
        if c.borrow().tparam.is_some() {
            let mut i = 0;
            while i < self.prog.methods.len() {
                let same = self.prog.methods[i].borrow().cls == cname;
                if same {
                    let m = self.prog.methods.remove(i);
                    c.borrow_mut().gmethods.insert(0, m);
                } else {
                    i += 1;
                }
            }
        }

        self.g_tvar = None;
        self.expect(
            u16::from(b'}'),
            if is_struct {
                "'}' tutup struct"
            } else {
                "'}' tutup class"
            },
        );
        self.prog.curcls = None;
    }
}
