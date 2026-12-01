//! Lexer tests: token types, literal decoding, positions and error messages.

use kopicc::lex_text;
use kopicc::token::*;
use kopicc::ty::{T_DOUBLE, T_FLOAT, T_INT, T_LONG, T_UINT32, T_UINT64};

fn lex(src: &str) -> Vec<kopicc::Tok> {
    lex_text(src.as_bytes(), "t.kop", 1).expect("lex")
}

fn types(src: &str) -> Vec<u16> {
    lex(src).iter().map(|t| t.ty).collect()
}

#[test]
fn keywords_and_punctuation() {
    let ts = types("class Main { public static void main () { } }");
    assert_eq!(
        ts,
        vec![
            KW_CLASS,
            T_ID,
            b'{' as u16,
            KW_PUBLIC,
            KW_STATIC,
            KW_VOID,
            T_ID,
            b'(' as u16,
            b')' as u16,
            b'{' as u16,
            b'}' as u16,
            b'}' as u16,
            T_EOF
        ]
    );
}

#[test]
fn every_operator_maps_to_its_token() {
    let src = "++ -- += -= *= /= %= => << >> >>> &= |= ^= <<= >>= >>>= && || == != <= >= :: &&&";
    let ts = types(src);
    assert_eq!(
        &ts[..27],
        &[
            T_PP, T_MM, T_ADDEQ, T_SUBEQ, T_MULEQ, T_DIVEQ, T_MODEQ, T_ARROW, T_SHL, T_SHR, T_USHR,
            T_ANDEQ, T_OREQ, T_XOREQ, T_SHLEQ, T_SHREQ, T_USHREQ, T_AND, T_OR, T_EQ, T_NE, T_LE,
            T_GE, T_DCOLON, T_AND, b'&' as u16, T_EOF,
        ]
    );
}

#[test]
fn integer_literals_pick_their_type() {
    let ts = lex("42 2147483648 9223372036854775807 1l 2u 3ul 0xff 0b1010");
    let kinds: Vec<(i64, u8)> = ts[..8].iter().map(|t| (t.num, t.numty)).collect();
    assert_eq!(
        kinds,
        vec![
            (42, T_INT),
            (2_147_483_648, T_LONG),
            (9_223_372_036_854_775_807, T_LONG),
            (1, T_LONG),
            (2, T_UINT32),
            (3, T_UINT64),
            (255, T_INT),
            (10, T_INT),
        ]
    );
}

#[test]
fn float_literals_keep_their_precision() {
    let ts = lex("1.5 2.5f 3d 1e3 1.5e-2");
    let values: Vec<f64> = ts[..5].iter().map(|t| t.fnum).collect();
    assert_eq!(values, vec![1.5, 2.5, 3.0, 1000.0, 0.015]);
    let kinds: Vec<u8> = ts[..5].iter().map(|t| t.numty).collect();
    assert_eq!(
        kinds,
        vec![T_DOUBLE, T_FLOAT, T_DOUBLE, T_DOUBLE, T_DOUBLE]
    );
}

#[test]
fn string_escapes_decode_like_c() {
    let ts = lex(r#""a\n\t\"\\\x41\u00e9""#);
    assert_eq!(ts[0].text.as_deref(), Some(b"a\n\t\"\\A\xc3\xa9".as_slice()));
}

#[test]
fn template_body_is_raw_and_may_nest() {
    let ts = lex("`halo {nama} dan {`inner {x}`}!`");
    assert_eq!(ts[0].ty, TK_TSTR);
    assert_eq!(
        ts[0].text.as_deref(),
        Some(b"halo {nama} dan {`inner {x}`}!".as_slice())
    );
}

#[test]
fn comments_and_lines_are_tracked() {
    let ts = lex("// satu\nint x; /* dua\n tiga */ x");
    assert_eq!(ts[0].line, 2);
    assert_eq!(ts[3].line, 3);
    assert_eq!(ts[3].col, 10);
}

#[test]
fn unterminated_string_reports_the_line() {
    let e = lex_text(b"int x = \"abc\n", "t.kop", 7).unwrap_err();
    assert_eq!(e.0, "baris 7: string tidak ditutup");
}

#[test]
fn unterminated_comment_reports_the_line() {
    let e = lex_text(b"x\n/* belum\n", "t.kop", 1).unwrap_err();
    assert_eq!(e.0, "baris 2: komentar /* tidak ditutup");
}

#[test]
fn unknown_character_is_reported() {
    let e = lex_text(b"int x = 1 $ 2;", "t.kop", 1).unwrap_err();
    assert_eq!(e.0, "baris 1: karakter tidak dikenal '$'");
}
