//! Type tags and type predicates from `src/ast.h`.

/// `int`
pub const T_INT: u8 = 0;
/// `boolean`
pub const T_BOOL: u8 = 1;
/// `void`
pub const T_VOID: u8 = 2;
/// `String`
pub const T_STR: u8 = 3;
/// `fn` (closure)
pub const T_FN: u8 = 4;
/// Array of 64-bit slots (classic `int[]`).
pub const T_ARI: u8 = 5;
/// `long`
pub const T_LONG: u8 = 6;
/// `double`
pub const T_DOUBLE: u8 = 7;
/// `float`
pub const T_FLOAT: u8 = 8;
/// `uint8`
pub const T_UINT8: u8 = 9;
/// `uint16`
pub const T_UINT16: u8 = 10;
/// `uint32`
pub const T_UINT32: u8 = 11;
/// `uint64`
pub const T_UINT64: u8 = 12;
/// `byte`
pub const T_BYTE: u8 = 13;
/// `short`
pub const T_SHORT: u8 = 14;
/// `long[]`
pub const T_LNGARR: u8 = 15;
/// `String[]`
pub const T_STRARR: u8 = 16;
/// `byte[]` (packed)
pub const T_BYTEARR: u8 = 17;
/// `uint8[]` (packed)
pub const T_U8ARR: u8 = 18;
/// `double[]`
pub const T_DBLARR: u8 = 19;
/// `float[]`
pub const T_FLTARR: u8 = 20;
/// Generic type parameter inside a template class.
pub const T_TVAR: u8 = 21;
/// Inferred local (`let x = ...`); resolved before code generation.
pub const T_INFER: u8 = 0xFF;
/// `Option<T>` — nullable wrapper type.
pub const T_OPTION: u8 = 0xFE;

/// `T_FLOAT` or `T_DOUBLE`.
#[must_use]
pub fn ty_is_float(t: u8) -> bool {
    t == T_FLOAT || t == T_DOUBLE
}

/// One of the unsigned integer types.
#[must_use]
pub fn ty_is_uint(t: u8) -> bool {
    matches!(t, T_UINT8 | T_UINT16 | T_UINT32 | T_UINT64)
}

/// Any signed or unsigned integer (not `boolean`).
#[must_use]
pub fn ty_is_int(t: u8) -> bool {
    t == T_INT || t == T_LONG || t == T_BYTE || t == T_SHORT || ty_is_uint(t)
}

/// Any numeric type.
#[must_use]
pub fn ty_is_num(t: u8) -> bool {
    ty_is_int(t) || ty_is_float(t)
}

/// Any array type.
#[must_use]
pub fn ty_is_arr(t: u8) -> bool {
    matches!(
        t,
        T_ARI | T_LNGARR | T_STRARR | T_BYTEARR | T_U8ARR | T_DBLARR | T_FLTARR
    )
}

/// `byte[]` / `uint8[]`, which share the packed 1-byte-per-element layout.
#[must_use]
pub fn ty_is_packedarr(t: u8) -> bool {
    t == T_BYTEARR || t == T_U8ARR
}

/// Types laid out as a header slot plus byte elements (`String`, packed arrays).
#[must_use]
pub fn ty_is_bufish(t: u8) -> bool {
    t == T_ARI || t == T_STR || t == T_BYTEARR || t == T_U8ARR
}

/// Option wrapper type.
#[must_use]
pub fn ty_is_option(t: u8) -> bool {
    t == T_OPTION
}

/// Check if a type is nullable (Option or reference type).
#[must_use]
pub fn ty_is_nullable(t: u8) -> bool {
    t == T_OPTION || t == T_STR || ty_is_arr(t) || t == T_FN || t == T_ARI
}

/// Element type of an array type; other types map to themselves.
#[must_use]
pub fn ty_elem(t: u8) -> u8 {
    match t {
        T_ARI => T_INT,
        T_LNGARR => T_LONG,
        T_STRARR => T_STR,
        T_BYTEARR => T_BYTE,
        T_U8ARR => T_UINT8,
        T_DBLARR => T_DOUBLE,
        T_FLTARR => T_FLOAT,
        other => other,
    }
}

/// Bit width, 0 for non-numeric types.
#[must_use]
pub fn ty_width(t: u8) -> i32 {
    match t {
        T_INT | T_UINT32 => 32,
        T_LONG | T_UINT64 => 64,
        T_UINT8 | T_BYTE => 8,
        T_UINT16 | T_SHORT => 16,
        T_FLOAT => 32,
        T_DOUBLE => 64,
        _ => 0,
    }
}

/// Promotion rank: wider or more general types rank higher.
#[must_use]
pub fn ty_rank(t: u8) -> i32 {
    match t {
        T_UINT8 | T_BYTE => 1,
        T_UINT16 | T_SHORT => 2,
        T_UINT32 => 3,
        T_INT => 4,
        T_UINT64 => 5,
        T_LONG => 6,
        T_FLOAT => 7,
        T_DOUBLE => 8,
        _ => 0,
    }
}

/// Common type of a binary numeric operation.
#[must_use]
pub fn ty_promote(a: u8, b: u8) -> u8 {
    if ty_is_float(a) || ty_is_float(b) {
        return if ty_rank(a) >= ty_rank(b) { a } else { b };
    }
    if !ty_is_int(a) || !ty_is_int(b) {
        return T_INT;
    }
    let ua = ty_is_uint(a);
    let ub = ty_is_uint(b);
    if ua == ub {
        return if ty_width(a) >= ty_width(b) { a } else { b };
    }
    let sg = if ua { b } else { a };
    let un = if ua { a } else { b };
    if ty_width(sg) > ty_width(un) {
        return sg;
    }
    if ty_width(un) < 32 {
        return T_INT;
    }
    T_LONG
}

/// Whether `src` may widen implicitly to `dst` without a cast.
#[must_use]
pub fn ty_can_implicit(dst: u8, src: u8) -> bool {
    if dst == src {
        return true;
    }
    if !ty_is_num(dst) || !ty_is_num(src) {
        return false;
    }
    if ty_is_float(dst) {
        return !ty_is_float(src) || ty_rank(dst) >= ty_rank(src);
    }
    if ty_is_float(src) {
        return false;
    }
    if ty_is_uint(dst) == ty_is_uint(src) {
        return ty_width(dst) >= ty_width(src);
    }
    if ty_is_uint(dst) {
        return ty_width(dst) > ty_width(src) && src != T_LONG;
    }
    ty_width(dst) >= ty_width(src)
}
