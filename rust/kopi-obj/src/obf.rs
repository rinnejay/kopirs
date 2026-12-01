//! Compile-time string encryption used by the `--protect` pass.
//!
//! Every `.asciz`/`.string` literal that lives in `.rodata` is rewritten as an
//! encrypted `.byte` block in `.data` (writable, so the decoder can run in
//! place), a descriptor table records `(address, length, key)`, and a small
//! decoder is prepended to `main`. The transform works on the emitted GAS text,
//! so the verified assembly back end stays untouched and default builds are
//! byte-identical.

/// Keystream step; the decoder adds this to the key register each byte.
const STEP: u32 = 157;

fn keystream_byte(key: u8, index: usize) -> u8 {
    (u32::from(key) + index as u32 * STEP) as u8
}

/// Unescapes a GAS string literal (same rules as the assembler parser).
fn unescape(s: &[u8]) -> Option<Vec<u8>> {
    let start = s.iter().position(|&b| b == b'"')?;
    let mut out = Vec::new();
    let mut i = start + 1;
    while i < s.len() {
        match s[i] {
            b'"' => break,
            b'\\' => {
                i += 1;
                if i >= s.len() {
                    break;
                }
                match s[i] {
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'0' => out.push(0),
                    b'\\' => out.push(b'\\'),
                    b'"' => out.push(b'"'),
                    b'\'' => out.push(b'\''),
                    b'x' => {
                        let mut value = 0u8;
                        let mut digits = 0;
                        while digits < 2 && i + 1 < s.len() && s[i + 1].is_ascii_hexdigit() {
                            i += 1;
                            value = value * 16 + hex_value(s[i]);
                            digits += 1;
                        }
                        out.push(value);
                    }
                    b'0'..=b'7' => {
                        let mut value = u32::from(s[i] - b'0');
                        let mut digits = 1;
                        while digits < 3 && i + 1 < s.len() && (b'0'..=b'7').contains(&s[i + 1]) {
                            i += 1;
                            value = value * 8 + u32::from(s[i] - b'0');
                            digits += 1;
                        }
                        out.push(value as u8);
                    }
                    other => out.push(other),
                }
                i += 1;
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    Some(out)
}

fn hex_value(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        _ => b - b'A' + 10,
    }
}

fn is_label_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$' | b'@')
}

/// Splits `label: rest` when the line carries a label.
fn split_label(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    let pos = bytes.iter().position(|&b| b == b':')?;
    if pos == 0 || !bytes[..pos].iter().all(|&b| is_label_byte(b)) {
        return None;
    }
    Some((&line[..pos], line[pos + 1..].trim_start()))
}

/// Decoder emission; `$N` is replaced with the descriptor count.
const DECODER: &str = "\
\t.section .text\n\
kopi_str_dec:\n\
\tpushq %rbx\n\
\tpushq %r12\n\
\tpushq %r13\n\
\tpushq %r14\n\
\tleaq kopi_str_desc(%rip), %rbx\n\
\tmovq $@N@, %r12\n\
.Lkopi_dec_next:\n\
\ttestq %r12, %r12\n\
\tje .Lkopi_dec_end\n\
\tmovq (%rbx), %r13\n\
\tmovq 8(%rbx), %r14\n\
\taddq %r13, %r14\n\
\tmovq 16(%rbx), %rax\n\
.Lkopi_dec_byte:\n\
\tcmpq %r14, %r13\n\
\tjae .Lkopi_dec_done\n\
\tmovzbl (%r13), %edx\n\
\txorl %eax, %edx\n\
\tmovb %dl, (%r13)\n\
\taddl $157, %eax\n\
\tincq %r13\n\
\tjmp .Lkopi_dec_byte\n\
.Lkopi_dec_done:\n\
\taddq $24, %rbx\n\
\tdecq %r12\n\
\tjmp .Lkopi_dec_next\n\
.Lkopi_dec_end:\n\
\tpopq %r14\n\
\tpopq %r13\n\
\tpopq %r12\n\
\tpopq %rbx\n\
\tret\n";

/// Encrypts every `.rodata` string literal and appends a decoder called from
/// `main`. Returns `None` when the input has no eligible literal, so callers
/// keep the plain object unchanged.
pub fn encrypt_strings(text: &[u8]) -> Option<Vec<u8>> {
    let src = std::str::from_utf8(text).ok()?;
    let mut section = 0u8; // 0 .text, 1 .data, 2 .bss, 3 .rodata
    let mut out = String::with_capacity(text.len() + 512);
    let mut blobs: Vec<(String, Vec<u8>, u8)> = Vec::new();
    let mut in_main = false;
    let mut injected = false;

    for line in src.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let t = body.trim();

        let next_section = match t {
            ".text" | ".section .text" | ".pushsection .text" => Some(0),
            ".data" | ".section .data" | ".pushsection .data" => Some(1),
            ".bss" | ".section .bss" | ".pushsection .bss" => Some(2),
            ".rodata" | ".section .rodata" | ".pushsection .rodata" => Some(3),
            _ => None,
        };
        if let Some(s) = next_section {
            section = s;
            out.push_str(line);
            continue;
        }

        if t == "main:" {
            in_main = true;
        }
        if in_main && t == "andq $-16, %rsp" && !injected {
            out.push_str(line);
            if !line.ends_with('\n') {
                out.push('\n');
            }
            out.push_str("\tcall kopi_str_dec\n");
            injected = true;
            in_main = false;
            continue;
        }

        if section == 3 {
            if let Some((label, rest)) = split_label(t) {
                if rest.starts_with(".asciz") || rest.starts_with(".string") {
                    if let Some(raw) = unescape(rest.as_bytes()) {
                        let key = (blobs.len() as u32 * 131 + 0x5a) as u8;
                        let enc: Vec<u8> = raw
                            .iter()
                            .enumerate()
                            .map(|(i, &b)| b ^ keystream_byte(key, i))
                            .collect();
                        blobs.push((label.to_string(), enc, key));
                        continue;
                    }
                }
            }
        }

        out.push_str(line);
    }

    if blobs.is_empty() || !injected {
        return None;
    }

    out.push_str("\n\t.section .data\n");
    for (label, enc, _) in &blobs {
        out.push_str(label);
        out.push_str(":\n\t.byte ");
        for (i, b) in enc.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&b.to_string());
        }
        // Terminator kept separate so an empty literal still emits a byte.
        if enc.is_empty() {
            out.push_str("0\n");
        } else {
            out.push_str(",0\n");
        }
    }

    out.push_str("\t.align 8\nkopi_str_desc:\n");
    for (label, enc, key) in &blobs {
        out.push_str("\t.quad ");
        out.push_str(label);
        out.push('\n');
        out.push_str(&format!("\t.quad {}\n\t.quad {}\n", enc.len(), key));
    }
    out.push_str(&DECODER.replace("@N@", &blobs.len().to_string()));
    Some(out.into_bytes())
}
