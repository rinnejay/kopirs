//! Expression parsing, ported from `src/parse_expr.inc`.

use crate::ast::*;
use crate::diag;
use crate::diag::die;
use crate::lexer::lex_text;
use crate::parser::{tok_text, Parser};
use crate::token::*;
use crate::ty::*;

impl Parser {
    pub(crate) fn lambda_ahead(&self) -> bool {
        if self.at(T_ID) {
            return self.tokat(1, T_ARROW);
        }
        if !self.at(u16::from(b'(')) {
            return false;
        }
        let mut j = 1;
        // Empty param list: `() =>`
        if self.tokat(j, u16::from(b')')) {
            return self.tokat(j + 1, T_ARROW);
        }
        loop {
            // Optional type: `int x` or just `x`
            if self.is_type_tok(self.tok_at_rel(j).ty) {
                j += 1;
            }
            // Parameter name
            if !self.tokat(j, T_ID) {
                return false;
            }
            j += 1;
            // `)` or `,`
            if self.tokat(j, u16::from(b')')) {
                return self.tokat(j + 1, T_ARROW);
            }
            if !self.tokat(j, u16::from(b',')) {
                return false;
            }
            j += 1;
        }
    }

    /// Returns the token at relative offset `j` from current position.
    fn tok_at_rel(&self, j: usize) -> &Tok {
        &self.ts[self.ti + j]
    }

    pub(crate) fn parse_lambda(&mut self, line: u32) -> Box<Node> {
        let mut n = self.newnode(ex::ARROW, line);
        let mut params: Option<Box<Node>> = None;
        if self.at(u16::from(b'(')) {
            self.advance();
            while !self.at(u16::from(b')')) {
                // Support both `x` and `int x` parameter styles.
                let pty = self.type_opt();
                let p = self.peek_info();
                self.expect(T_ID, "parameter lambda");
                let mut pn = self.newnode(ex::VAR, p.line);
                pn.str_ = Some(tok_text(&p));
                pn.dty = pty;
                append_chain(&mut params, Some(pn));
                if self.at(u16::from(b',')) {
                    self.advance();
                } else {
                    break;
                }
            }
            self.expect(u16::from(b')'), "')' parameter lambda");
        } else {
            let p = self.peek_info();
            self.expect(T_ID, "parameter lambda");
            let mut pn = self.newnode(ex::VAR, p.line);
            pn.str_ = Some(tok_text(&p));
            append_chain(&mut params, Some(pn));
        }
        n.c = params;
        self.expect(T_ARROW, "'=>' setelah parameter lambda");
        if self.at(u16::from(b'{')) {
            n.d = self.block();
        } else {
            n.a = Some(self.expr());
        }
        n
    }

    pub(crate) fn mk_netbytes(&self, text: &str, line: u32) -> Box<Node> {
        let mut n = self.newnode(ex::NET, line);
        n.ival = 5;
        n.str_ = Some(text.to_string());
        n.dty = T_STR;
        n
    }

    #[allow(clippy::vec_box)]
    pub(crate) fn mk_call(&self, name: &str, args: Vec<Box<Node>>, line: u32) -> Box<Node> {
        let argc = args.len() as i64;
        let mut c = self.newnode(ex::CALL, line);
        c.str_ = Some(name.to_string());
        c.ival = argc;
        c.a = crate::parser::list_from(args);
        c
    }

    pub(crate) fn mk_call1(&self, name: &str, a: Box<Node>, line: u32) -> Box<Node> {
        self.mk_call(name, vec![a], line)
    }

    fn json_string_node(&mut self) -> Box<Node> {
        let t = self.peek_info();
        self.expect(TK_STR, "string JSON");
        let nb = self.mk_netbytes(&tok_text(&t), t.line);
        self.mk_call1("Json.str", nb, t.line)
    }

    fn json_number_node(&mut self) -> Box<Node> {
        let line = self.peek_info().line;
        let mut neg = false;
        if self.at(u16::from(b'-')) {
            neg = true;
            self.advance();
        }
        if !self.at(T_NUM) {
            die(format!("baris {line}: angka JSON tidak valid"));
        }
        let t = self.peek_info();
        let mut buf = tok_text(&t);
        if buf.is_empty() {
            buf = "0".into();
        }
        if neg {
            buf = format!("-{buf}");
        }
        self.advance();
        let nb = self.mk_netbytes(&buf, line);
        self.mk_call1("Json.num", nb, line)
    }

    pub(crate) fn json_value(&mut self) -> Box<Node> {
        let line = self.peek_info().line;
        if self.at(u16::from(b'{')) {
            self.advance();
            let mut args: Vec<Box<Node>> = Vec::new();
            if !self.at(u16::from(b'}')) {
                loop {
                    if args.len() / 2 >= 8 {
                        die(format!(
                            "baris {line}: literal JSON objek maksimal 8 pasangan"
                        ));
                    }
                    let k = self.peek_info();
                    self.expect(TK_STR, "kunci string JSON");
                    args.push(self.mk_netbytes(&tok_text(&k), k.line));
                    self.expect(u16::from(b':'), "':' setelah kunci JSON");
                    args.push(self.json_value());
                    if self.at(u16::from(b',')) {
                        self.advance();
                        continue;
                    }
                    break;
                }
            }
            self.expect(u16::from(b'}'), "'}' penutup objek JSON");
            let pairs = args.len() / 2;
            if pairs <= 4 {
                return self.mk_call(&format!("Json.obj{pairs}"), args, line);
            }
            let mut rest = args.split_off(8);
            let mut cur = self.mk_call("Json.obj4", args, line);
            let mut it = rest.drain(..);
            while let (Some(k), Some(v)) = (it.next(), it.next()) {
                cur = self.mk_call("Json.put", vec![cur, k, v], line);
            }
            return cur;
        }
        if self.at(u16::from(b'[')) {
            self.advance();
            let mut args: Vec<Box<Node>> = Vec::new();
            if !self.at(u16::from(b']')) {
                loop {
                    if args.len() >= 8 {
                        die(format!(
                            "baris {line}: literal JSON array maksimal 8 elemen"
                        ));
                    }
                    args.push(self.json_value());
                    if self.at(u16::from(b',')) {
                        self.advance();
                        continue;
                    }
                    break;
                }
            }
            self.expect(u16::from(b']'), "']' penutup array JSON");
            let n = args.len();
            return self.mk_call(&format!("Json.arr{n}"), args, line);
        }
        if self.at(TK_STR) {
            return self.json_string_node();
        }
        if self.at(T_NUM) || self.at(u16::from(b'-')) {
            return self.json_number_node();
        }
        if self.at(KW_TRUE) {
            self.advance();
            let mut a = self.newnode(ex::INT, line);
            a.ival = 1;
            a.dty = T_INT;
            return self.mk_call1("Json.boolV", a, line);
        }
        if self.at(KW_FALSE) {
            self.advance();
            let mut a = self.newnode(ex::INT, line);
            a.ival = 0;
            a.dty = T_INT;
            return self.mk_call1("Json.boolV", a, line);
        }
        if self.at(T_ID) && self.peek_text() == "null" {
            self.advance();
            return self.mk_call("Json.nullV", Vec::new(), line);
        }
        die(format!(
            "baris {line}: nilai JSON tidak dikenal (pakai null/true/false/angka/string/{{}}/[])"
        ));
    }

    fn tstr_close(s: &[u8], start: usize) -> i32 {
        let mut depth = 1;
        let mut i = start;
        while i < s.len() {
            let c = s[i];
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == b'\'' || c == b'"' || c == b'`' {
                let q = c;
                i += 1;
                while i < s.len() && s[i] != q {
                    if s[i] == b'\\' && i + 1 < s.len() {
                        i += 1;
                    }
                    i += 1;
                }
                if i < s.len() {
                    i += 1;
                }
                continue;
            }
            if c == b'{' {
                depth += 1;
            } else if c == b'}' {
                depth -= 1;
                if depth == 0 {
                    return i as i32;
                }
            }
            i += 1;
        }
        -1
    }

    pub(crate) fn parse_tstr(&mut self, raw: &str, line: u32) -> Box<Node> {
        let this_file = diag::file().unwrap_or_else(|| std::rc::Rc::from("<template>"));
        let raw = raw.as_bytes();
        let n = raw.len();
        let mut lit: Vec<u8> = Vec::with_capacity(n + 1);
        let mut head: Option<Box<Node>> = None;
        let mut i = 0;
        while i < n {
            let c = raw[i];
            if c == b'\\' && i + 1 < n {
                let e = raw[i + 1];
                lit.push(match e {
                    b'n' => 10,
                    b't' => 9,
                    b'r' => 13,
                    b'0' => die(format!(
                        "baris {line}: template: escape \\0 tidak didukung"
                    )),
                    other => other,
                });
                i += 2;
                continue;
            }
            if c == b'{' && i + 1 < n && raw[i + 1] == b'{' {
                lit.push(b'{');
                i += 2;
                continue;
            }
            if c == b'}' && i + 1 < n && raw[i + 1] == b'}' {
                lit.push(b'}');
                i += 2;
                continue;
            }
            if c == b'{' {
                if !lit.is_empty() {
                    let s = String::from_utf8_lossy(&lit).into_owned();
                    lit.clear();
                    let nb = self.mk_netbytes(&s, line);
                    append_chain(&mut head, Some(nb));
                }
                let close = Self::tstr_close(raw, i + 1);
                if close < 0 {
                    die(format!(
                        "baris {line}: template: '}}' penutup ekspresi tidak ditemukan"
                    ));
                }
                let close = close as usize;
                let sub = &raw[i + 1..close];
                let saved_ts = std::mem::take(&mut self.ts);
                let saved_ti = self.ti;
                self.ts = match lex_text(sub, &this_file, line) {
                    Ok(t) => t,
                    Err(e) => {
                        self.ts = saved_ts;
                        self.ti = saved_ti;
                        die(e.0);
                    }
                };
                self.ti = 0;
                let ex = self.expr();
                if !self.at(T_EOF) {
                    self.ts = saved_ts;
                    self.ti = saved_ti;
                    die(format!(
                        "baris {line}: template: ekspresi '{{...}}' tidak valid"
                    ));
                }
                self.ts = saved_ts;
                self.ti = saved_ti;
                diag::set_file(Some(this_file.clone()));
                append_chain(&mut head, Some(ex));
                i = close + 1;
                continue;
            }
            lit.push(c);
            i += 1;
        }
        if !lit.is_empty() {
            let s = String::from_utf8_lossy(&lit).into_owned();
            let nb = self.mk_netbytes(&s, line);
            append_chain(&mut head, Some(nb));
        }
        if head.is_none() {
            return self.mk_netbytes("", line);
        }
        if head.as_ref().is_some_and(|h| h.next.is_none() && h.kind == ex::NET) {
            return head.unwrap();
        }
        let mut node = self.newnode(ex::TSTR, line);
        node.a = head;
        node
    }

    pub(crate) fn primary(&mut self) -> Box<Node> {
        let t = self.peek_info();
        let line = t.line;
        if t.ty == T_NUM {
            let mut n = self.newnode(ex::INT, line);
            n.ival = t.num;
            n.fval = t.fnum;
            n.dty = t.numty;
            self.advance();
            return n;
        }
        if t.ty == TK_TSTR {
            let raw = tok_text(&t);
            self.advance();
            return self.parse_tstr(&raw, line);
        }
        if t.ty == KW_JSON {
            self.advance();
            if !self.at(u16::from(b'{')) && !self.at(u16::from(b'[')) {
                die(format!(
                    "baris {line}: setelah 'json' butuh objek '{{...}}' atau array '[...]'"
                ));
            }
            return self.json_value();
        }
        if t.ty == KW_WAIT {
            self.advance();
            let h = self.postfix();
            let mut n = self.newnode(ex::NET, line);
            n.ival = 48;
            n.a = Some(h);
            return n;
        }
        if self.lambda_ahead() {
            return self.parse_lambda(line);
        }
        if self.at(u16::from(b'(')) && self.is_type_tok(self.ts[self.ti + 1].ty) {
            self.advance();
            let ct = self.type_opt();
            self.expect(u16::from(b')'), "')' setelah tipe pada cast");
            if !ty_is_num(ct) {
                die(format!("baris {line}: cast hanya untuk tipe numerik"));
            }
            let mut n = self.newnode(ex::CAST, line);
            n.dty = ct;
            n.a = Some(self.postfix());
            return n;
        }
        if t.ty == KW_TRUE {
            let mut n = self.newnode(ex::BOOL, line);
            n.ival = 1;
            self.advance();
            return n;
        }
        if t.ty == KW_FALSE {
            let mut n = self.newnode(ex::BOOL, line);
            n.ival = 0;
            self.advance();
            return n;
        }
        if self.lambda_ahead() {
            return self.parse_lambda(line);
        }
        // `some(expr)` — Option wrapper.
        if t.ty == KW_SOME {
            self.advance();
            self.expect(u16::from(b'('), "'(' setelah 'some'");
            let mut n = self.newnode(ex::SOME, line);
            n.a = Some(self.expr());
            self.expect(u16::from(b')'), "')' setelah argumen 'some'");
            return n;
        }
        // `none` — Option empty.
        if t.ty == KW_NONE {
            self.advance();
            let mut n = self.newnode(ex::NONE, line);
            return n;
        }
                if t.ty == u16::from(b'(') {
            self.advance();
            let n = self.expr();
            self.expect(u16::from(b')'), "')'");
            return n;
        }
        if t.ty == u16::from(b'-') || t.ty == u16::from(b'!') || t.ty == u16::from(b'~') {
            let op = match t.ty {
                x if x == u16::from(b'-') => "-",
                x if x == u16::from(b'!') => "!",
                _ => "~",
            };
            let mut n = self.newnode(ex::UN, line);
            n.str_ = Some(op.into());
            self.advance();
            n.a = Some(self.primary());
            return n;
        }
        if t.ty == T_ID && tok_text(&t) == "null" {
            let mut n = self.newnode(ex::INT, line);
            n.ival = 0;
            n.dty = T_ARI;
            self.advance();
            return n;
        }
        if t.ty == TK_STR {
            let mut n = self.newnode(ex::STRLIT, line);
            n.str_ = Some(tok_text(&t));
            self.advance();
            return n;
        }
        if t.ty == T_ID && tok_text(&t) == "new" {
            let p2 = self.ts[self.ti + 1].ty;
            if matches!(
                p2,
                KW_INT
                    | KW_LONG
                    | KW_STRING
                    | KW_BYTE
                    | KW_INT8
                    | KW_UINT8
                    | KW_DOUBLE
                    | KW_FLOAT
            ) {
                let aty = match p2 {
                    KW_INT => T_ARI,
                    KW_LONG => T_LNGARR,
                    KW_STRING => T_STRARR,
                    KW_UINT8 => T_U8ARR,
                    KW_DOUBLE => T_DBLARR,
                    KW_FLOAT => T_FLTARR,
                    _ => T_BYTEARR,
                };
                self.advance();
                self.advance();
                self.expect(u16::from(b'['), "'[' setelah 'new <tipe>'");
                let mut n = self.newnode(ex::NEWARR, line);
                n.dty = aty;
                n.a = Some(self.expr());
                self.expect(u16::from(b']'), "']' pada new <tipe>[n]");
                return n;
            }
            // Class array: new MtlMaterial[n] (reference slots, zeroed).
            if p2 == T_ID
                && self.ts[self.ti + 2].ty == u16::from(b'[')
                && self.prog.find_class(&tok_text(&self.ts[self.ti + 1])).is_some()
            {
                self.advance();
                self.advance();
                self.expect(u16::from(b'['), "'[' setelah new Class");
                let mut n = self.newnode(ex::NEWARR, line);
                n.dty = T_ARI;
                n.a = Some(self.expr());
                self.expect(u16::from(b']'), "']' pada new Class[n]");
                return n;
            }
            if p2 == T_ID && self.ts[self.ti + 2].ty == u16::from(b'<') {
                self.advance();
                let cn = self.peek_text();
                self.advance();
                let mangled = self.parse_generic_ref(&cn, line);
                self.expect(u16::from(b'('), "'(' setelah nama class generik");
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
                let narg = args.len() as i64;
                let list = crate::parser::list_from(args);
                self.expect(u16::from(b')'), "')' setelah argumen constructor");
                let mut n = self.newnode(ex::NEWOBJ, line);
                n.str_ = Some(mangled);
                n.a = list;
                n.ival = narg;
                return n;
            }
            if p2 == T_ID && self.ts[self.ti + 2].ty == u16::from(b'(') {
                self.advance();
                let cn = self.peek_text();
                if let Some(gc0) = self.prog.find_class(&cn) {
                    let g = gc0.borrow();
                    if g.tparam.is_some() {
                        let gn = g.name.clone();
                        drop(g);
                        die(format!(
                            "baris {line}: class generik '{gn}' butuh argumen tipe (mis. new {gn}<int>())"
                        ));
                    }
                }
                self.advance();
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
                let narg = args.len() as i64;
                let list = crate::parser::list_from(args);
                self.expect(u16::from(b')'), "')' setelah nama class");
                let mut n = self.newnode(ex::NEWOBJ, line);
                n.str_ = Some(cn);
                n.a = list;
                n.ival = narg;
                return n;
            }
        }
        if t.ty == T_ID {
            let p2 = self.ts[self.ti + 1].ty;
            // `x.unwrap()` — unwrap Option.
            if p2 == u16::from(b'.')
                && self.tokat(2, T_ID)
                && tok_text(&self.ts[self.ti + 2]) == "unwrap"
                && self.tokat(3, u16::from(b'('))
            {
                self.advance(); // 'x'
                self.advance(); // '.'
                self.advance(); // 'unwrap'
                self.expect(u16::from(b'('), "'(' setelah unwrap");
                self.expect(u16::from(b')'), "')' setelah 'unwrap'");
                let mut n = self.newnode(ex::UNWRAP, line);
                let mut obj = self.newnode(ex::VAR, line);
                obj.str_ = Some(tok_text(&t));
                n.a = Some(obj);
                return n;
            }
            if p2 == u16::from(b'(')
                || (p2 == u16::from(b'.')
                    && self.tokat(2, T_ID)
                    && self.tokat(3, u16::from(b'(')))
                || (p2 == T_DCOLON
                    && self.tokat(2, T_ID)
                    && self.tokat(3, u16::from(b'(')))
            {
                return self.call_node(line);
            }
            let mut n = self.newnode(ex::VAR, line);
            n.str_ = Some(tok_text(&t));
            self.advance();
            return n;
        }
        die(format!("baris {line}: ekspresi tidak dikenal"));
    }

    pub(crate) fn postfix(&mut self) -> Box<Node> {
        let mut l = self.primary();
        loop {
            if self.at(u16::from(b'.')) {
                if !self.tokat(1, T_ID) {
                    die(format!(
                        "baris {}: setelah '.' butuh nama field/metode",
                        l.line
                    ));
                }
                if tok_text(&self.ts[self.ti + 1]) == "length" {
                    self.advance();
                    self.advance();
                    let mut n = self.newnode(ex::LEN, l.line);
                    n.a = Some(l);
                    l = n;
                    break;
                }
                // `.unwrap()` — unwrap Option.
                
                if tok_text(&self.ts[self.ti + 1]) == "unwrap"
                    && self.ts[self.ti + 2].ty == u16::from(b'(') {
                    self.advance(); // '.'
                    self.advance(); // 'unwrap'
                    self.expect(u16::from(b'('), "'(' setelah unwrap");
                    self.expect(u16::from(b')'), "')' setelah 'unwrap'");
                    let mut n = self.newnode(ex::UNWRAP, l.line);
                    n.a = Some(l);
                    l = n;
                    continue;
                }
                if self.ts[self.ti + 2].ty != u16::from(b'(') {
                    self.advance();
                    let fname = self.peek_text();
                    self.advance();
                    let mut n = self.newnode(ex::FLD, l.line);
                    n.a = Some(l);
                    n.str_ = Some(fname);
                    l = n;
                    continue;
                }
                self.advance();
                let mname = self.peek_text();
                self.advance();
                let mut call = self.newnode(ex::CALL, l.line);
                // Build the full method name: `Console.println`, `obj.field.method`, etc.
                let base_name = l.str_.clone().unwrap_or_else(|| {
                    // Walk the AST to build a dotted name for chained access
                    let mut name = String::new();
                    let mut cur = l.as_ref();
                    loop {
                        if let Some(s) = &cur.str_ {
                            if name.is_empty() {
                                name = s.clone();
                            } else {
                                name = format!("{s}.{name}");
                            }
                        }
                        if let Some(a) = &cur.a {
                            cur = a;
                        } else {
                            break;
                        }
                    }
                    name
                });
                call.str_ = Some(format!("{base_name}.{mname}"));
                self.expect(u16::from(b'('), "'(' setelah nama metode array");
                let mut args: Vec<Box<Node>> = Vec::new();
                args.push(l);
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
                self.expect(u16::from(b')'), "')' setelah argumen metode array");
                let argc = args.len() as i64;
                call.a = crate::parser::list_from(args);
                call.ival = argc;
                l = call;
                continue;
            }
            if self.at(u16::from(b'[')) {
                self.advance();
                let mut n = self.newnode(ex::IDX, l.line);
                n.a = Some(l);
                n.b = Some(self.expr());
                self.expect(u16::from(b']'), "']' pada a[i]");
                l = n;
                continue;
            }
            break;
        }
        l
    }

    fn bin(&self, op: &str, a: Box<Node>, b: Box<Node>, line: u32) -> Box<Node> {
        let mut n = self.newnode(ex::BIN, line);
        n.str_ = Some(op.to_string());
        n.a = Some(a);
        n.b = Some(b);
        n
    }

    fn mul_chain(&mut self) -> Box<Node> {
        let mut l = self.postfix();
        while self.at(u16::from(b'*')) || self.at(u16::from(b'/')) || self.at(u16::from(b'%')) {
            let line = self.peek_line();
            let op = match self.ts[self.ti].ty {
                x if x == u16::from(b'*') => "*",
                x if x == u16::from(b'/') => "/",
                _ => "%",
            };
            self.advance();
            let r = self.postfix();
            l = self.bin(op, l, r, line);
        }
        l
    }

    fn add_chain(&mut self) -> Box<Node> {
        let mut l = self.mul_chain();
        while self.at(u16::from(b'+')) || self.at(u16::from(b'-')) {
            let line = self.peek_line();
            let op = if self.at(u16::from(b'+')) { "+" } else { "-" };
            self.advance();
            let r = self.mul_chain();
            l = self.bin(op, l, r, line);
        }
        l
    }

    fn shift_chain(&mut self) -> Box<Node> {
        let mut l = self.add_chain();
        while self.at(T_SHL) || self.at(T_SHR) || self.at(T_USHR) {
            let line = self.peek_line();
            let op = if self.at(T_SHL) {
                "<<"
            } else if self.at(T_SHR) {
                ">>"
            } else {
                ">>>"
            };
            self.advance();
            let r = self.add_chain();
            l = self.bin(op, l, r, line);
        }
        l
    }

    fn rel_chain(&mut self) -> Box<Node> {
        let mut l = self.shift_chain();
        while self.at(u16::from(b'<'))
            || self.at(u16::from(b'>'))
            || self.at(T_LE)
            || self.at(T_GE)
        {
            let line = self.peek_line();
            let op = if self.at(u16::from(b'<')) {
                "<"
            } else if self.at(u16::from(b'>')) {
                ">"
            } else if self.at(T_LE) {
                "<="
            } else {
                ">="
            };
            self.advance();
            let r = self.shift_chain();
            l = self.bin(op, l, r, line);
        }
        l
    }

    fn eq_chain(&mut self) -> Box<Node> {
        let mut l = self.rel_chain();
        while self.at(T_EQ) || self.at(T_NE) {
            let line = self.peek_line();
            let op = if self.at(T_EQ) { "==" } else { "!=" };
            self.advance();
            let r = self.rel_chain();
            l = self.bin(op, l, r, line);
        }
        l
    }

    fn band_chain(&mut self) -> Box<Node> {
        let mut l = self.eq_chain();
        while self.at(u16::from(b'&')) {
            let line = self.peek_line();
            self.advance();
            let r = self.eq_chain();
            l = self.bin("&", l, r, line);
        }
        l
    }

    fn bxor_chain(&mut self) -> Box<Node> {
        let mut l = self.band_chain();
        while self.at(u16::from(b'^')) {
            let line = self.peek_line();
            self.advance();
            let r = self.band_chain();
            l = self.bin("^", l, r, line);
        }
        l
    }

    fn bor_chain(&mut self) -> Box<Node> {
        let mut l = self.bxor_chain();
        while self.at(u16::from(b'|')) {
            let line = self.peek_line();
            self.advance();
            let r = self.bxor_chain();
            l = self.bin("|", l, r, line);
        }
        l
    }

    fn and_chain(&mut self) -> Box<Node> {
        let mut l = self.bor_chain();
        while self.at(T_AND) {
            let line = self.peek_line();
            self.advance();
            let r = self.bor_chain();
            l = self.bin("&&", l, r, line);
        }
        l
    }

    pub(crate) fn expr(&mut self) -> Box<Node> {
        let mut l = self.and_chain();
        while self.at(T_OR) {
            let line = self.peek_line();
            self.advance();
            let r = self.and_chain();
            l = self.bin("||", l, r, line);
        }
        if self.at(u16::from(b'?')) {
            let line = self.peek_line();
            let mut n = self.newnode(ex::TERN, line);
            n.a = Some(l);
            self.advance();
            n.b = Some(self.expr());
            self.expect(
                u16::from(b':'),
                "':' pada ekspresi ternary a ? b : c",
            );
            n.c = Some(self.expr());
            return n;
        }
        l
    }
}
