//! Tokens produced by the Kopi lexer.
//!
//! The numeric values match `src/lex.h`; the parser compares token types, so
//! the constants are the contract, not the names.

/// End of file.
pub const T_EOF: u16 = 0;
/// Integer or float literal.
pub const T_NUM: u16 = 1;
/// Quoted string literal (already unescaped).
pub const TK_STR: u16 = 2;
/// Backtick template literal (raw body, interpolations intact).
pub const TK_TSTR: u16 = 3;
/// Identifier.
pub const T_ID: u16 = 4;

/// First keyword value; identifiers and literals stay below 256 so single
/// character operators can use their ASCII code.
pub const KW_CLASS: u16 = 256;
/// `public`
pub const KW_PUBLIC: u16 = 257;
/// `private`
pub const KW_PRIVATE: u16 = 258;
/// `static`
pub const KW_STATIC: u16 = 259;
/// `final`
pub const KW_FINAL: u16 = 260;
/// `int`
pub const KW_INT: u16 = 261;
/// `boolean`
pub const KW_BOOL: u16 = 262;
/// `void`
pub const KW_VOID: u16 = 263;
/// `String`
pub const KW_STRING: u16 = 264;
/// `long`
pub const KW_LONG: u16 = 265;
/// `double`
pub const KW_DOUBLE: u16 = 266;
/// `float`
pub const KW_FLOAT: u16 = 267;
/// `uint8`
pub const KW_UINT8: u16 = 268;
/// `uint16`
pub const KW_UINT16: u16 = 269;
/// `uint32`
pub const KW_UINT32: u16 = 270;
/// `uint64`
pub const KW_UINT64: u16 = 271;
/// `byte`
pub const KW_BYTE: u16 = 272;
/// `short`
pub const KW_SHORT: u16 = 273;
/// `int8`
pub const KW_INT8: u16 = 274;
/// `int16`
pub const KW_INT16: u16 = 275;
/// `if`
pub const KW_IF: u16 = 276;
/// `else`
pub const KW_ELSE: u16 = 277;
/// `while`
pub const KW_WHILE: u16 = 278;
/// `for`
pub const KW_FOR: u16 = 279;
/// `return`
pub const KW_RETURN: u16 = 280;
/// `do`
pub const KW_DO: u16 = 281;
/// `true`
pub const KW_TRUE: u16 = 282;
/// `false`
pub const KW_FALSE: u16 = 283;
/// `break`
pub const KW_BREAK: u16 = 284;
/// `continue`
pub const KW_CONTINUE: u16 = 285;
/// `import`
pub const KW_IMPORT: u16 = 286;
/// `fn`
pub const KW_FN: u16 = 287;
/// `json`
pub const KW_JSON: u16 = 288;
/// `switch`
pub const KW_SWITCH: u16 = 289;
/// `case`
pub const KW_CASE: u16 = 290;
/// `default`
pub const KW_DEFAULT: u16 = 291;
/// `malloc`
pub const KW_MALLOC: u16 = 292;
/// `thread`
pub const KW_THREAD: u16 = 293;
/// `wait`
pub const KW_WAIT: u16 = 294;
/// `enum`
pub const KW_ENUM: u16 = 295;
/// `trait`
pub const KW_TRAIT: u16 = 296;
/// `impl`
pub const KW_IMPL: u16 = 297;
/// `struct`
pub const KW_STRUCT: u16 = 298;
/// `throw`
pub const KW_THROW: u16 = 299;
/// `try`
pub const KW_TRY: u16 = 300;
/// `catch`
pub const KW_CATCH: u16 = 301;

/// `kit` (include file lokal tanpa ekstensi)
pub const KW_KIT: u16 = 330;

/// `++`
pub const T_PP: u16 = 302;
/// `--`
pub const T_MM: u16 = 303;
/// `+=`
pub const T_ADDEQ: u16 = 304;
/// `-=`
pub const T_SUBEQ: u16 = 305;
/// `*=`
pub const T_MULEQ: u16 = 306;
/// `/=`
pub const T_DIVEQ: u16 = 307;
/// `%=`
pub const T_MODEQ: u16 = 308;
/// `=>` (lambda arrow)
pub const T_ARROW: u16 = 309;
/// `<<`
pub const T_SHL: u16 = 310;
/// `>>`
pub const T_SHR: u16 = 311;
/// `>>>`
pub const T_USHR: u16 = 312;
/// `&=`
pub const T_ANDEQ: u16 = 313;
/// `|=`
pub const T_OREQ: u16 = 314;
/// `^=`
pub const T_XOREQ: u16 = 315;
/// `<<=`
pub const T_SHLEQ: u16 = 316;
/// `>>=`
pub const T_SHREQ: u16 = 317;
/// `>>>=`
pub const T_USHREQ: u16 = 318;
/// `&&`
pub const T_AND: u16 = 319;
/// `||`
pub const T_OR: u16 = 320;
/// `==`
pub const T_EQ: u16 = 321;
/// `!=`
pub const T_NE: u16 = 322;
/// `<=`
pub const T_LE: u16 = 323;
/// `>=`
pub const T_GE: u16 = 324;
/// `::` (trait default call, v1.47)
pub const T_DCOLON: u16 = 325;
/// `use`
pub const KW_USE: u16 = 326;
/// `namespace`
pub const KW_NAMESPACE: u16 = 327;
/// `let`
pub const KW_LET: u16 = 328;
/// `Object` (akar semua tipe rujukan)
pub const KW_OBJECT: u16 = 329;

/// `option` (Nullable wrapper type)
pub const KW_OPTION: u16 = 331;
/// `some` (Option variant)
pub const KW_SOME: u16 = 332;
/// `none` (Option empty variant)
pub const KW_NONE: u16 = 333;
/// `match` (pattern matching)
pub const KW_MATCH: u16 = 334;

/// One token, mirroring `Tok` in `src/lex.h`.
#[derive(Debug, Clone, PartialEq)]
pub struct Tok {
    /// Token type (see the constants above).
    pub ty: u16,
    /// Identifier text, unescaped string, or raw template body.
    pub text: Option<Vec<u8>>,
    /// Integer literal bits (`T_NUM` only).
    pub num: i64,
    /// Float/double literal value (`T_NUM` only).
    pub fnum: f64,
    /// Numeric literal type tag (`T_INT`, `T_LONG`, ... from `ast::Ty`).
    pub numty: u8,
    /// 1-based source line.
    pub line: u32,
    /// 1-based column of the first character.
    pub col: u32,
    /// Source file name, shared between tokens of one file.
    pub file: std::rc::Rc<str>,
}

impl Tok {
    /// The token text as bytes, empty when the token has none.
    #[must_use]
    pub fn text_bytes(&self) -> &[u8] {
        self.text.as_deref().unwrap_or(b"")
    }
}
