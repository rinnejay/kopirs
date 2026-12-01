//! ELF64 `ET_REL` writer for x86-64.
//!
//! Produces the exact section set a linker needs: `.text`, `.data`, `.bss`,
//! `.rodata`, `.rela.text`, `.rela.data`, `.symtab`, `.strtab`, `.shstrtab`.
//! The writer is deliberately small and self-contained: no external
//! assembler, no `libelf`, no `cc`.

/// `SHT_PROGBITS`.
pub const SHT_PROGBITS: u32 = 1;
/// `SHT_SYMTAB`.
pub const SHT_SYMTAB: u32 = 2;
/// `SHT_STRTAB`.
pub const SHT_STRTAB: u32 = 3;
/// `SHT_RELA`.
pub const SHT_RELA: u32 = 4;
/// `SHT_NOBITS`.
pub const SHT_NOBITS: u32 = 8;

/// `SHF_WRITE`.
pub const SHF_WRITE: u64 = 0x1;
/// `SHF_ALLOC`.
pub const SHF_ALLOC: u64 = 0x2;
/// `SHF_EXECINSTR`.
pub const SHF_EXECINSTR: u64 = 0x4;

/// `STB_LOCAL`.
pub const STB_LOCAL: u8 = 0;
/// `STB_GLOBAL`.
pub const STB_GLOBAL: u8 = 1;

/// `STT_NOTYPE`.
pub const STT_NOTYPE: u8 = 0;
/// `STT_OBJECT`.
pub const STT_OBJECT: u8 = 1;
/// `STT_SECTION`.
pub const STT_SECTION: u8 = 3;

/// `SHN_UNDEF`.
pub const SHN_UNDEF: u16 = 0;
/// `SHN_COMMON`.
pub const SHN_COMMON: u16 = 0xfff2;

/// `EM_X86_64`.
pub const EM_X86_64: u16 = 62;

/// `R_X86_64_64`.
pub const R_X86_64_64: u32 = 1;
/// `R_X86_64_PC32`.
pub const R_X86_64_PC32: u32 = 2;
/// `R_X86_64_PLT32`.
pub const R_X86_64_PLT32: u32 = 4;
/// `R_X86_64_32S`.
pub const R_X86_64_32S: u32 = 11;
/// `R_X86_64_GOTPCREL` relocation type (32-bit GOT-relative).
pub const R_X86_64_GOTPCREL: u32 = 9;
/// `R_X86_64_REX_GOTPCRELX` relocation type (relaxable GOT load).
pub const R_X86_64_REX_GOTPCRELX: u32 = 42;

/// One symbol table entry.
#[derive(Clone, Debug)]
pub struct Symbol {
    /// Name as it appears in `.strtab` (empty for section symbols).
    pub name: String,
    /// `(bind << 4) | kind`.
    pub info: u8,
    /// Section index, `SHN_UNDEF` or `SHN_COMMON`.
    pub shndx: u16,
    /// Address (section offset) or alignment for `SHN_COMMON`.
    pub value: u64,
    /// Object size, used for `SHN_COMMON` alignment too.
    pub size: u64,
}

impl Symbol {
    /// Builds a symbol entry.
    #[must_use]
    pub fn new(name: &str, bind: u8, kind: u8, shndx: u16, value: u64, size: u64) -> Self {
        Self {
            name: name.to_string(),
            info: (bind << 4) | kind,
            shndx,
            value,
            size,
        }
    }
}

/// One relocation entry.
#[derive(Clone, Debug)]
pub struct Reloc {
    /// Offset inside the relocated section.
    pub offset: u64,
    /// Index into the symbol table.
    pub sym: u32,
    /// `R_X86_64_*` type.
    pub rtype: u32,
    /// Addend.
    pub addend: i64,
}

/// A section that carries bytes (or a size for `NOBITS`).
pub struct Section {
    /// Section name including the leading dot.
    pub name: &'static str,
    /// ELF section type.
    pub sh_type: u32,
    /// ELF flags.
    pub flags: u64,
    /// Alignment in bytes.
    pub align: u64,
    /// Raw contents (`NOBITS` sections leave this empty).
    pub data: Vec<u8>,
    /// Logical size (`NOBITS` only).
    pub size: u64,
}

/// Everything the writer needs to lay out an object file.
pub struct Object {
    /// `.text` bytes.
    pub text: Vec<u8>,
    /// `.data` bytes.
    pub data: Vec<u8>,
    /// `.rodata` bytes.
    pub rodata: Vec<u8>,
    /// `.bss` size.
    pub bss_size: u64,
    /// Alignment of `.text`, `.data`, `.bss`, `.rodata`, in that order.
    pub aligns: [u64; 4],
    /// Symbols; all `STB_LOCAL` entries must come first.
    pub symbols: Vec<Symbol>,
    /// Index of the first global symbol.
    pub first_global: u32,
    /// Relocations for `.text`.
    pub text_relocs: Vec<Reloc>,
    /// Relocations for `.data`.
    pub data_relocs: Vec<Reloc>,
    /// Relocations for `.rodata`.
    pub rodata_relocs: Vec<Reloc>,
    /// Optional `.note.kopi` payload (integrity hash).
    pub note: Option<Vec<u8>>,
}

struct Shdr {
    name: &'static str,
    sh_type: u32,
    flags: u64,
    align: u64,
    offset: u64,
    size: u64,
    link: u32,
    info: u32,
    entsize: u64,
}

fn align_up(value: usize, align: usize) -> usize {
    if align <= 1 {
        value
    } else {
        value.div_ceil(align) * align
    }
}

/// Serializes the object into an ELF64 relocatable file.
#[must_use]
pub fn write_object(obj: &Object) -> Vec<u8> {
    // Symbol names go into `.strtab`; section names into `.shstrtab`.
    let mut strtab: Vec<u8> = vec![0];
    let mut sym_offsets = Vec::with_capacity(obj.symbols.len());
    for sym in &obj.symbols {
        if sym.name.is_empty() {
            sym_offsets.push(0);
        } else {
            sym_offsets.push(strtab.len() as u32);
            strtab.extend_from_slice(sym.name.as_bytes());
            strtab.push(0);
        }
    }

    let mut symtab = vec![0u8; 24];
    for (i, sym) in obj.symbols.iter().enumerate() {
        let off = sym_offsets[i];
        symtab.extend_from_slice(&off.to_le_bytes());
        symtab.push(sym.info);
        symtab.push(0);
        symtab.extend_from_slice(&sym.shndx.to_le_bytes());
        symtab.extend_from_slice(&sym.value.to_le_bytes());
        symtab.extend_from_slice(&sym.size.to_le_bytes());
    }

    let mut rela_text = Vec::new();
    for r in &obj.text_relocs {
        push_rela(&mut rela_text, r);
    }
    let mut rela_data = Vec::new();
    for r in &obj.data_relocs {
        push_rela(&mut rela_data, r);
    }
    let mut rela_rodata = Vec::new();
    for r in &obj.rodata_relocs {
        push_rela(&mut rela_rodata, r);
    }

    // Section indices: 0 null, 1 .text, 2 .data, 3 .bss, 4 .rodata,
    // 5 .rela.text, 6 .rela.data, 7 .rela.rodata, 8 .symtab, 9 .strtab,
    // 10 .shstrtab, 11 .note.kopi (optional).
    let note_index = 11;
    let mut sections: Vec<Shdr> = Vec::new();
    sections.push(Shdr {
        name: "",
        sh_type: 0,
        flags: 0,
        align: 0,
        offset: 0,
        size: 0,
        link: 0,
        info: 0,
        entsize: 0,
    });
    sections.push(Shdr {
        name: ".text",
        sh_type: SHT_PROGBITS,
        flags: SHF_ALLOC | SHF_EXECINSTR,
        align: obj.aligns[0],
        offset: 0,
        size: obj.text.len() as u64,
        link: 0,
        info: 0,
        entsize: 0,
    });
    sections.push(Shdr {
        name: ".data",
        sh_type: SHT_PROGBITS,
        flags: SHF_ALLOC | SHF_WRITE,
        align: obj.aligns[1],
        offset: 0,
        size: obj.data.len() as u64,
        link: 0,
        info: 0,
        entsize: 0,
    });
    sections.push(Shdr {
        name: ".bss",
        sh_type: SHT_NOBITS,
        flags: SHF_ALLOC | SHF_WRITE,
        align: obj.aligns[2],
        offset: 0,
        size: obj.bss_size,
        link: 0,
        info: 0,
        entsize: 0,
    });
    sections.push(Shdr {
        name: ".rodata",
        sh_type: SHT_PROGBITS,
        flags: SHF_ALLOC,
        align: obj.aligns[3],
        offset: 0,
        size: obj.rodata.len() as u64,
        link: 0,
        info: 0,
        entsize: 0,
    });
    sections.push(Shdr {
        name: ".rela.text",
        sh_type: SHT_RELA,
        flags: 0,
        align: 8,
        offset: 0,
        size: rela_text.len() as u64,
        link: 8,
        info: 1,
        entsize: 24,
    });
    sections.push(Shdr {
        name: ".rela.data",
        sh_type: SHT_RELA,
        flags: 0,
        align: 8,
        offset: 0,
        size: rela_data.len() as u64,
        link: 8,
        info: 2,
        entsize: 24,
    });
    sections.push(Shdr {
        name: ".rela.rodata",
        sh_type: SHT_RELA,
        flags: 0,
        align: 8,
        offset: 0,
        size: rela_rodata.len() as u64,
        link: 8,
        info: 4,
        entsize: 24,
    });
    sections.push(Shdr {
        name: ".symtab",
        sh_type: SHT_SYMTAB,
        flags: 0,
        align: 8,
        offset: 0,
        size: symtab.len() as u64,
        link: 9,
        info: obj.first_global,
        entsize: 24,
    });
    sections.push(Shdr {
        name: ".strtab",
        sh_type: SHT_STRTAB,
        flags: 0,
        align: 1,
        offset: 0,
        size: strtab.len() as u64,
        link: 0,
        info: 0,
        entsize: 0,
    });

    // Append the optional integrity note, then `.shstrtab` itself.
    if obj.note.is_some() {
        sections.push(Shdr {
            name: ".note.kopi",
            sh_type: SHT_PROGBITS,
            flags: SHF_ALLOC,
            align: 4,
            offset: 0,
            size: obj.note.as_ref().map_or(0, Vec::len) as u64,
            link: 0,
            info: 0,
            entsize: 0,
        });
    }
    sections.push(Shdr {
        name: ".shstrtab",
        sh_type: SHT_STRTAB,
        flags: 0,
        align: 1,
        offset: 0,
        size: 0,
        link: 0,
        info: 0,
        entsize: 0,
    });

    // `.shstrtab` holds every section name, including its own.
    let mut shstrtab: Vec<u8> = vec![0];
    let mut name_offsets: Vec<u32> = Vec::with_capacity(sections.len());
    for sh in &sections {
        if sh.name.is_empty() {
            name_offsets.push(0);
        } else {
            name_offsets.push(shstrtab.len() as u32);
            shstrtab.extend_from_slice(sh.name.as_bytes());
            shstrtab.push(0);
        }
    }
    let shstr_idx = sections.len() - 1;
    sections[shstr_idx].size = shstrtab.len() as u64;
    let note_idx = sections.len().checked_sub(2).filter(|_| obj.note.is_some());

    // Lay out file offsets.
    let mut cursor = 64usize;
    let mut bodies: Vec<Option<&[u8]>> = Vec::new();
    bodies.push(None);
    bodies.push(Some(&obj.text));
    bodies.push(Some(&obj.data));
    bodies.push(None);
    bodies.push(Some(&obj.rodata));
    bodies.push(Some(&rela_text));
    bodies.push(Some(&rela_data));
    bodies.push(Some(&rela_rodata));
    bodies.push(Some(&symtab));
    bodies.push(Some(&strtab));
    if obj.note.is_some() {
        bodies.push(None);
    }
    bodies.push(Some(&shstrtab));

    for (i, sh) in sections.iter_mut().enumerate() {
        let align = usize::try_from(sh.align).unwrap_or(1).max(1);
        if sh.sh_type != SHT_NOBITS {
            cursor = align_up(cursor, align);
        }
        sh.offset = cursor as u64;
        if sh.sh_type != SHT_NOBITS {
            cursor += usize::try_from(sh.size).unwrap_or(0);
        }
    }

    let shoff = align_up(cursor, 8);
    let total = shoff + sections.len() * 64;
    let mut out = vec![0u8; total];

    // ELF header.
    out[0..4].copy_from_slice(b"\x7fELF");
    out[4] = 2; // ELFCLASS64
    out[5] = 1; // ELFDATA2LSB
    out[6] = 1; // EV_CURRENT
    out[7] = 0; // System V
    out[16..18].copy_from_slice(&1u16.to_le_bytes()); // ET_REL
    out[18..20].copy_from_slice(&EM_X86_64.to_le_bytes());
    out[20..24].copy_from_slice(&1u32.to_le_bytes());
    out[40..48].copy_from_slice(&(shoff as u64).to_le_bytes());
    out[52..54].copy_from_slice(&64u16.to_le_bytes());
    out[58..60].copy_from_slice(&64u16.to_le_bytes());
    out[60..62].copy_from_slice(&(sections.len() as u16).to_le_bytes());
    out[62..64].copy_from_slice(&(shstr_idx as u16).to_le_bytes());

    // Section bodies.
    let mut body_index = 0usize;
    for sh in &sections {
        if let Some(Some(bytes)) = bodies.get(body_index) {
            let start = sh.offset as usize;
            out[start..start + bytes.len()].copy_from_slice(bytes);
        }
        body_index += 1;
    }
    if let Some(note) = &obj.note {
        if let Some(index) = note_idx {
            let start = sections[index].offset as usize;
            out[start..start + note.len()].copy_from_slice(note);
        }
    }

    // Section headers.
    for (i, sh) in sections.iter().enumerate() {
        let base = shoff + i * 64;
        let name = name_offsets[i];
        out[base..base + 4].copy_from_slice(&name.to_le_bytes());
        out[base + 4..base + 8].copy_from_slice(&sh.sh_type.to_le_bytes());
        out[base + 8..base + 16].copy_from_slice(&sh.flags.to_le_bytes());
        out[base + 24..base + 32].copy_from_slice(&sh.offset.to_le_bytes());
        out[base + 32..base + 40].copy_from_slice(&sh.size.to_le_bytes());
        out[base + 40..base + 44].copy_from_slice(&sh.link.to_le_bytes());
        out[base + 44..base + 48].copy_from_slice(&sh.info.to_le_bytes());
        out[base + 48..base + 56].copy_from_slice(&sh.align.to_le_bytes());
        out[base + 56..base + 64].copy_from_slice(&sh.entsize.to_le_bytes());
    }

    out
}

fn push_rela(out: &mut Vec<u8>, r: &Reloc) {
    out.extend_from_slice(&r.offset.to_le_bytes());
    let info = (u64::from(r.sym) << 32) | u64::from(r.rtype);
    out.extend_from_slice(&info.to_le_bytes());
    out.extend_from_slice(&r.addend.to_le_bytes());
}
