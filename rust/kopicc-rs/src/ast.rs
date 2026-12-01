//! AST and symbol tables, mirroring `src/ast.h`.
//!
//! Nodes are owned by their parent (`Box`) and chained through `next` for
//! statement/argument lists. Methods, classes, traits and enums are shared
//! handles because the resolver mutates them while walking the AST
//! (`Rc<RefCell<..>>` plays the role of the C raw pointers).

use std::cell::RefCell;
use std::rc::Rc;



/// Statement node kinds (`ST_*`).
pub mod st {
    /// Local declaration.
    pub const VAR: u8 = 20;
    /// Assignment.
    pub const ASSIGN: u8 = 21;
    /// `if`.
    pub const IF: u8 = 22;
    /// `while`.
    pub const WHILE: u8 = 23;
    /// `for`.
    pub const FOR: u8 = 24;
    /// `do..while`.
    pub const DO: u8 = 25;
    /// `break`.
    pub const BRK: u8 = 26;
    /// `continue`.
    pub const CONT: u8 = 27;
    /// `return`.
    pub const RETURN: u8 = 28;
    /// `System.out.print(ln)`.
    pub const PRINT: u8 = 29;
    /// Expression statement.
    pub const EXPR: u8 = 30;
    /// `a[i] = v`.
    pub const IDXASG: u8 = 31;
    /// `obj.field = v`.
    pub const FLDASG: u8 = 32;
    /// Block.
    pub const BLOCK: u8 = 33;
    /// `malloc { }`.
    pub const REGION: u8 = 34;
    /// `thread [h] { }`.
    pub const THREAD: u8 = 35;
    /// `throw`.
    pub const THROW: u8 = 36;
    /// `try { } catch (T e) { }`.
    pub const TRY: u8 = 37;
    /// `Console.printtable(arr)` — cetak isi array sebagai tabel `index: nilai`.
    pub const PRINTTBL: u8 = 38;
    /// `match expr { ... }` — pattern matching.
    pub const MATCH: u8 = 39;
}

/// Expression node kinds (`EX_*`).
pub mod ex {
    /// Integer/float literal.
    pub const INT: u8 = 0;
    /// `true` / `false`.
    pub const BOOL: u8 = 1;
    /// Variable read.
    pub const VAR: u8 = 2;
    /// Method call.
    pub const CALL: u8 = 3;
    /// Unary operator.
    pub const UN: u8 = 4;
    /// Binary operator.
    pub const BIN: u8 = 5;
    /// Ternary `? :`.
    pub const TERN: u8 = 6;
    /// Lambda.
    pub const ARROW: u8 = 7;
    /// Closure call.
    pub const FCALL: u8 = 8;
    /// Capture load.
    pub const ENVLOAD: u8 = 9;
    /// Array allocation.
    pub const NEWARR: u8 = 10;
    /// Indexing.
    pub const IDX: u8 = 11;
    /// `.length`.
    pub const LEN: u8 = 12;
    /// Builtin `Net.*`.
    pub const NET: u8 = 13;
    /// String literal.
    pub const STRLIT: u8 = 14;
    /// Cast.
    pub const CAST: u8 = 15;
    /// Template literal.
    pub const TSTR: u8 = 16;
    /// `new Class()`.
    pub const NEWOBJ: u8 = 17;
    /// Field read.
    pub const FLD: u8 = 18;
    /// Constructor call (impl).
    pub const PCALL: u8 = 19;
    /// `some(...)` — Option wrapper.
    pub const SOME: u8 = 30;
    /// `none` — Option empty.
    pub const NONE: u8 = 31;
    /// `expr.unwrap()` — unwrap Option.
    pub const UNWRAP: u8 = 32;
}

/// One AST node; a generic four-child node like the C `Node`.
#[derive(Debug, Default, Clone)]
pub struct Node {
    /// Node kind (`ex::*` or `st::*`).
    pub kind: u8,
    /// Name / operator / string literal.
    pub str_: Option<String>,
    /// Literal value or resolved slot/index/scratch.
    pub ival: i64,
    /// Float literal or folded float value.
    pub fval: f64,
    /// Constant pool index, malloc byte size, compound-assign flag.
    pub cp: i64,
    /// Declaration or result type.
    pub dty: u8,
    /// Already passed through `type_expr`.
    pub typed: bool,
    /// Source line.
    pub line: u32,
    /// Source file, for diagnostics.
    pub file: Option<Rc<str>>,
    /// Class name of an object declaration / field access.
    pub cls: Option<String>,
    /// Resolved call target (`EX_CALL`).
    pub meth: Option<MethodRef>,
    /// Lambda method (`EX_ARROW`).
    pub lam: Option<MethodRef>,
    /// Generic child 1.
    pub a: Option<Box<Node>>,
    /// Generic child 2.
    pub b: Option<Box<Node>>,
    /// Generic child 3.
    pub c: Option<Box<Node>>,
    /// Generic child 4.
    pub d: Option<Box<Node>>,
    /// Next statement/argument in the list.
    pub next: Option<Box<Node>>,
}

impl Node {
    /// Empty node of `kind` at `line`.
    #[must_use]
    pub fn new(kind: u8, line: u32) -> Self {
        Self {
            kind,
            line,
            ..Self::default()
        }
    }

    /// Node with a string payload.
    #[must_use]
    pub fn with_str(kind: u8, line: u32, text: impl Into<String>) -> Self {
        let mut n = Self::new(kind, line);
        n.str_ = Some(text.into());
        n
    }

    /// Replaces the node while keeping the list link, like `*e = *other`.
    pub fn replace_with(&mut self, mut other: Node) {
        let next = self.next.take();
        *self = other;
        other = Node::default();
        drop(other);
        self.next = next;
    }
}

/// Appends `chain` after the last node of `head`, keeping order.
pub fn append_chain(head: &mut Option<Box<Node>>, chain: Option<Box<Node>>) {
    let Some(chain) = chain else { return };
    match head {
        None => *head = Some(chain),
        Some(first) => {
            let mut cur: &mut Box<Node> = first;
            loop {
                if cur.next.is_none() {
                    break;
                }
                cur = cur.next.as_mut().unwrap();
            }
            cur.next = Some(chain);
        }
    }
}

/// Appends one node to the end of a list.
pub fn push_node(head: &mut Option<Box<Node>>, node: Box<Node>) {
    append_chain(head, Some(node));
}

/// Method parameter.
#[derive(Debug, Clone, Default)]
pub struct Param {
    /// Parameter name.
    pub name: String,
    /// Declared type.
    pub ty: u8,
    /// Class name when the parameter is an object reference.
    pub cls: Option<String>,
}

/// A method (user, lambda, constructor, or trait copy).
#[derive(Debug, Default)]
pub struct Method {
    /// Owning class name.
    pub cls: String,
    /// Method name (`Lam_*`, `__ctor`, `__new`, ... for synthesized ones).
    pub name: String,
    /// Return type.
    pub ret: u8,
    /// Parameters, in order.
    pub params: Vec<Param>,
    /// Statement list.
    pub body: Option<Box<Node>>,
    /// Method table index.
    pub index: i32,
    /// Frame slot count (params first, then locals).
    pub nlocals: i32,
    /// Number of captured variables.
    pub ncapt: usize,
    /// Creating frame slot of capture `j`.
    pub captslot: [i64; 32],
    /// Local copy slot of capture `j`.
    pub capcopy: [i32; 32],
    /// Type of capture `j`.
    pub captty: [u8; 32],
    /// Hidden lambda body (not resolved again).
    pub hidden: bool,
    /// `static T X = v;` desugared into `X()`.
    pub is_constfield: bool,
    /// Instance method (first parameter is `this`).
    pub is_inst: bool,
    /// Class return type when `ret == T_ARI`.
    pub retcls: Option<String>,
}

impl Method {
    /// Method with the given owning class and name.
    #[must_use]
    pub fn new(cls: &str, name: &str) -> Self {
        Self {
            cls: cls.to_string(),
            name: name.to_string(),
            ..Self::default()
        }
    }

    /// Parameter count, as the C `nparams` field.
    #[must_use]
    pub fn nparams(&self) -> i32 {
        self.params.len() as i32
    }
}

/// Method handle shared between the symbol table and AST nodes.
pub type MethodRef = Rc<RefCell<Method>>;

/// Instance field.
#[derive(Debug, Clone, Default)]
pub struct Field {
    /// Field name.
    pub name: String,
    /// Slot in the instance tape.
    pub idx: i32,
    /// Field type.
    pub ty: u8,
    /// Class name for `T_ARI` fields.
    pub cls: Option<String>,
}

/// A class or struct.
#[derive(Debug, Default)]
pub struct Class {
    /// Class name.
    pub name: String,
    /// Fields in reverse declaration order (the C list order).
    pub fields: Vec<Field>,
    /// Number of fields.
    pub nfields: i32,
    /// Generic type parameter name, if any.
    pub tparam: Option<String>,
    /// Template methods kept out of `prog.methods`.
    pub gmethods: Vec<MethodRef>,
}

/// Handle for a class.
pub type ClassRef = Rc<RefCell<Class>>;

/// Trait method declaration.
#[derive(Debug, Default)]
pub struct TraitMethod {
    /// Method name.
    pub name: String,
    /// Return type.
    pub ret: u8,
    /// Parameters.
    pub params: Vec<Param>,
    /// Default body, if any.
    pub body: Option<Box<Node>>,
    /// Class return type.
    pub retcls: Option<String>,
}

/// A trait.
#[derive(Debug, Default)]
pub struct TraitDef {
    /// Trait name.
    pub name: String,
    /// Methods in reverse declaration order (the C list order).
    pub methods: Vec<TraitMethod>,
}

/// Handle for a trait.
pub type TraitRef = Rc<RefCell<TraitDef>>;

/// One enum constant.
#[derive(Debug, Clone)]
pub struct EnumConst {
    /// Constant name.
    pub name: String,
    /// Constant value.
    pub val: i64,
}

/// An enum declaration.
#[derive(Debug, Default)]
pub struct EnumDef {
    /// Enum name.
    pub name: String,
    /// Constants in reverse declaration order (the C list order).
    pub consts: Vec<EnumConst>,
}

/// Handle for an enum.
pub type EnumRef = Rc<RefCell<EnumDef>>;

/// A namespace declaration (C++-style scope container).
#[derive(Debug, Default)]
pub struct NamespaceDef {
    /// Namespace name.
    pub name: String,
    /// Classes declared inside this namespace.
    pub classes: Vec<ClassRef>,
    /// Enums declared inside this namespace.
    pub enums: Vec<EnumRef>,
    /// Traits declared inside this namespace.
    pub traits: Vec<TraitRef>,
    /// Structs declared inside this namespace.
    pub structs: Vec<ClassRef>,
    /// Standalone functions declared inside this namespace.
    pub fns: Vec<MethodRef>,
    /// Nested namespaces.
    pub namespaces: Vec<NamespaceRef>,
}

/// Handle for a namespace.
pub type NamespaceRef = Rc<RefCell<NamespaceDef>>;

/// Program-wide symbol tables (`Prog` in C).
#[derive(Debug, Default)]
pub struct Prog {
    /// Classes in reverse declaration order (the C list order).
    pub classes: Vec<ClassRef>,
    /// Enums in reverse declaration order.
    pub enums: Vec<EnumRef>,
    /// Traits in reverse declaration order.
    pub traits: Vec<TraitRef>,
    /// Methods in the C list order (new methods are prepended).
    pub methods: Vec<MethodRef>,
    /// Standalone functions (not inside a class).
    pub fns: Vec<MethodRef>,
    /// Namespaces (C++-style scope containers).
    pub namespaces: Vec<NamespaceRef>,
    /// Method count.
    pub nmethods: i32,
    /// Entry method index, `-1` when absent.
    pub mainidx: i32,
    /// Interned string pool.
    pub cpool: Vec<String>,
    /// Class currently being parsed.
    pub curcls: Option<String>,
    /// Function currently being parsed (standalone, not in class).
    pub curfn: Option<String>,
    /// Namespace currently being parsed (for qualified names).
    pub(crate) curns: Option<String>,
}

impl Prog {
    /// New empty program.
    #[must_use]
    pub fn new() -> Self {
        Self {
            mainidx: -1,
            ..Self::default()
        }
    }

    /// Interns `s`; returns its index (linear dedup like `cp_push`).
    pub fn cp_push(&mut self, s: &str) -> i32 {
        for (i, e) in self.cpool.iter().enumerate() {
            if e == s {
                return i as i32;
            }
        }
        self.cpool.push(s.to_string());
        (self.cpool.len() - 1) as i32
    }

    /// First method with this class and name.
    #[must_use]
    pub fn find_method(&self, cls: &str, name: &str) -> Option<MethodRef> {
        self.methods
            .iter()
            .find(|m| {
                let m = m.borrow();
                m.cls == cls && m.name == name
            })
            .cloned()
    }

    /// First method flagged as a static constant field.
    #[must_use]
    pub fn find_constfield(&self, cls: &str, name: &str) -> Option<MethodRef> {
        self.methods
            .iter()
            .find(|m| {
                let m = m.borrow();
                m.is_constfield && m.cls == cls && m.name == name
            })
            .cloned()
    }

    /// First class with this name.
    #[must_use]
    pub fn find_class(&self, name: &str) -> Option<ClassRef> {
        self.classes
            .iter()
            .find(|c| c.borrow().name == name)
            .cloned()
    }

    /// First enum with this name.
    #[must_use]
    pub fn find_enum(&self, name: &str) -> Option<EnumRef> {
        self.enums
            .iter()
            .find(|e| e.borrow().name == name)
            .cloned()
    }

    /// First trait with this name.
    #[must_use]
    pub fn find_trait(&self, name: &str) -> Option<TraitRef> {
        self.traits
            .iter()
            .find(|t| t.borrow().name == name)
            .cloned()
    }

    /// First namespace with this name.
    #[must_use]
    pub fn find_namespace(&self, name: &str) -> Option<NamespaceRef> {
        self.namespaces
            .iter()
            .find(|n| n.borrow().name == name)
            .cloned()
    }

    /// Looks up `mem` in enum `en`.
    #[must_use]
    pub fn enum_lookup(&self, en: &str, mem: &str) -> Option<i64> {
        let ed = self.find_enum(en)?;
        let ed = ed.borrow();
        ed.consts.iter().find(|c| c.name == mem).map(|c| c.val)
    }
}

/// Deep copy used when copying trait/generic method bodies.
///
/// Mirrors the C `clone_node`: type/typing caches and the resolved method
/// pointer are cleared, everything else is copied.
#[must_use]
pub fn clone_node(n: &Option<Box<Node>>) -> Option<Box<Node>> {
    n.as_ref().map(|node| {
        let mut c = Node::new(node.kind, node.line);
        c.str_ = node.str_.clone();
        c.ival = node.ival;
        c.fval = node.fval;
        c.cp = node.cp;
        c.dty = node.dty;
        c.file = node.file.clone();
        c.cls = node.cls.clone();
        c.a = clone_node(&node.a);
        c.b = clone_node(&node.b);
        c.c = clone_node(&node.c);
        c.d = clone_node(&node.d);
        c.next = clone_node(&node.next);
        Box::new(c)
    })
}
