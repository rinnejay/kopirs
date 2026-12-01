//! Dumps the token stream of a `.kop` file in the same canonical form as the C
//! lexer harness, so the two can be compared byte for byte.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: dump_tokens <file.kop>");
        return ExitCode::from(2);
    };
    let toks = match kopicc::lex_file(&path) {
        Ok(toks) => toks,
        Err(e) => {
            eprintln!("lex error: {e}");
            return ExitCode::from(1);
        }
    };
    let mut out = String::new();
    for tok in &toks {
        out.push_str(&format!(
            "{}\t{}\t{}\t",
            tok.ty, tok.line, tok.col
        ));
        match &tok.text {
            Some(text) => {
                for byte in text {
                    out.push_str(&format!("{byte:02x}"));
                }
            }
            None => out.push('-'),
        }
        out.push_str(&format!(
            "\t{}\t{:016x}\t{}\n",
            tok.num,
            tok.fnum.to_bits(),
            tok.numty
        ));
    }
    print!("{out}");
    ExitCode::SUCCESS
}
