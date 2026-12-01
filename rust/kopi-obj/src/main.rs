//! Command line front end for the internal assembler.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut input: Option<String> = None;
    let mut output: Option<String> = None;
    let mut protect = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-o" => output = args.next(),
            "--protect" | "-p" => protect = true,
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other if other.starts_with('-') => {
                eprintln!("kopi-obj: error: argumen tidak dikenal: {other}");
                return ExitCode::from(1);
            }
            other => input = Some(other.to_string()),
        }
    }
    let Some(input) = input else {
        eprintln!("kopi-obj: error: butuh file .s");
        eprint!("{USAGE}");
        return ExitCode::from(1);
    };
    let output = output.unwrap_or_else(|| {
        let stem = input.strip_suffix(".s").unwrap_or(&input);
        format!("{stem}.o")
    });
    let text = match std::fs::read(&input) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("kopi-obj: error: tidak bisa membaca {input}: {e}");
            return ExitCode::from(1);
        }
    };
    match kopi_obj::assemble_with_options(&text, protect) {
        Ok(result) => {
            if let Err(e) = std::fs::write(&output, &result.bytes) {
                eprintln!("kopi-obj: error: tidak bisa menulis {output}: {e}");
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("kopi-obj: error: {e}");
            ExitCode::from(1)
        }
    }
}

const USAGE: &str = "kopi-obj — assembler internal x86-64 + penulis objek ELF64
  usage: kopi-obj <input.s> [-o output.o] [--protect]

  --protect  sembunyikan simbol internal (STB_LOCAL + nama hash) dan
             tambahkan .note.kopi berisi SHA-256 segmen .text
";
