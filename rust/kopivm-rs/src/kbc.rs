//! KOP1 image reader, matching `vm/vm_core.inc::load_bytes`.
//!
//! ```text
//! "KOP1" u16 methods u16 constants
//! method: u8 name_len, name, u16 nparams, u16 nlocals, u32 code_len, code
//! const : u32 len, bytes
//! optional trailing version byte (2)
//! ```

/// Maximum methods the reference VM accepts (`MAXM`).
pub const MAX_METHODS: usize = 4096;
/// Maximum locals per frame (`MAXLOC`).
pub const MAX_LOCALS: usize = 256;

/// A parsed KOP1 program.
#[derive(Debug, Clone)]
pub struct Program {
    /// Methods in emission order.
    pub methods: Vec<Method>,
    /// Interned strings (NUL-terminated in the C loader).
    pub const_pool: Vec<Vec<u8>>,
    /// JSON manifest from a `.kapp` package (empty for plain `.kbc`).
    pub manifest: Vec<u8>,
    /// Assets packed inside a `.kapp`, by relative path.
    pub assets: Vec<(String, Vec<u8>)>,
}

/// One method.
#[derive(Debug, Clone)]
pub struct Method {
    /// Method name.
    pub name: Vec<u8>,
    /// Parameter count (`nargs`).
    pub nparams: u16,
    /// Local slots to zero on entry.
    pub nlocals: u16,
    /// Instructions.
    pub code: Vec<u8>,
}

/// Why an image was rejected. The message text matches the C `dievm` calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError(pub &'static str);

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ParseError {}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
    end: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize, what: &'static str) -> Result<&'a [u8], ParseError> {
        let stop = self
            .pos
            .checked_add(n)
            .filter(|&s| s <= self.end)
            .ok_or(ParseError(what))?;
        let slice = &self.bytes[self.pos..stop];
        self.pos = stop;
        Ok(slice)
    }

    fn u8(&mut self, what: &'static str) -> Result<u8, ParseError> {
        Ok(self.take(1, what)?[0])
    }

    fn u16(&mut self, what: &'static str) -> Result<u16, ParseError> {
        let b = self.take(2, what)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self, what: &'static str) -> Result<u32, ParseError> {
        let b = self.take(4, what)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

/// Parses a KOP1 image exactly like the C loader.
///
/// # Errors
///
/// Returns [`ParseError`] with the reference message for a short image, bad
/// magic, or any truncated field.
pub fn parse(bytes: &[u8]) -> Result<Program, ParseError> {
    // `.kapp` GUI package: manifest + asset blob + KOP1 entry point.
    if bytes.len() >= 24 && &bytes[0..4] == b"KAPP" {
        return parse_kapp(bytes);
    }
    if bytes.len() < 8 || &bytes[0..4] != b"KOP1" {
        return Err(ParseError("magic tidak cocok — bukan file KOP1"));
    }
    let mut rd = Reader {
        bytes,
        pos: 4,
        end: bytes.len(),
    };
    let method_count = usize::from(rd.u16("berkas korup (bytecode terpotong)")?);
    let pool_count = usize::from(rd.u16("berkas korup (bytecode terpotong)")?);
    if method_count > MAX_METHODS {
        return Err(ParseError("terlalu banyak metode"));
    }

    let mut methods = Vec::with_capacity(method_count);
    for _ in 0..method_count {
        let name_len = usize::from(rd.u8("berkas korup (nama)")?);
        if rd.pos + name_len >= rd.end {
            return Err(ParseError("berkas korup (nama)"));
        }
        let name = rd.take(name_len, "berkas korup (nama)")?.to_vec();
        let nparams = rd.u16("berkas korup (bytecode terpotong)")?;
        let nlocals = rd.u16("berkas korup (bytecode terpotong)")?;
        let code_len = rd.u32("berkas korup (bytecode terpotong)")? as usize;
        let code = rd.take(code_len, "berkas korup (kode)")?.to_vec();
        methods.push(Method {
            name,
            nparams,
            nlocals,
            code,
        });
    }

    let mut const_pool = Vec::with_capacity(pool_count);
    for _ in 0..pool_count {
        let len = rd.u32("berkas korup (bytecode terpotong)")? as usize;
        let mut text = rd.take(len, "berkas korup (string)")?.to_vec();
        // C stores cpool[i] as a NUL-terminated C string; bytes past the first
        // NUL are not printable.
        if let Some(nul) = text.iter().position(|&b| b == 0) {
            text.truncate(nul);
        }
        const_pool.push(text);
    }

    Ok(Program {
        methods,
        const_pool,
        manifest: Vec::new(),
        assets: Vec::new(),
    })
}

/// Reads a `.kapp` container:
/// `KAPP` u16 version u16 flags u32 manifest_len u32 entry_len
/// u32 asset_count u32 blob_len, then manifest JSON, asset records, KOP1.
fn parse_kapp(bytes: &[u8]) -> Result<Program, ParseError> {
    let rd32 = |at: usize| -> usize {
        u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize
    };
    let manifest_len = rd32(8);
    let entry_len = rd32(12);
    let asset_count = rd32(16);
    let blob_len = rd32(20);
    let manifest_at: usize = 24;
    let blob_at = manifest_at
        .checked_add(manifest_len)
        .ok_or(ParseError("paket .kapp terpotong"))?;
    let entry_at = blob_at
        .checked_add(blob_len)
        .ok_or(ParseError("paket .kapp terpotong"))?;
    let entry_end = entry_at
        .checked_add(entry_len)
        .filter(|&s| s <= bytes.len())
        .ok_or(ParseError("paket .kapp terpotong"))?;
    if entry_at > bytes.len() || blob_at > bytes.len() {
        return Err(ParseError("paket .kapp terpotong"));
    }
    let manifest = bytes[manifest_at..blob_at].to_vec();
    let mut assets = Vec::with_capacity(asset_count.min(4096));
    let mut at = blob_at;
    for _ in 0..asset_count {
        if at + 2 > blob_at + blob_len {
            return Err(ParseError("tabel aset .kapp terpotong"));
        }
        let name_len = usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]));
        at += 2;
        if at + name_len + 4 > blob_at + blob_len {
            return Err(ParseError("tabel aset .kapp terpotong"));
        }
        let name = String::from_utf8_lossy(&bytes[at..at + name_len]).into_owned();
        at += name_len;
        let data_len = u32::from_le_bytes([
            bytes[at],
            bytes[at + 1],
            bytes[at + 2],
            bytes[at + 3],
        ]) as usize;
        at += 4;
        if at + data_len > blob_at + blob_len {
            return Err(ParseError("aset .kapp terpotong"));
        }
        assets.push((name, bytes[at..at + data_len].to_vec()));
        at += data_len;
    }
    let mut program = parse(&bytes[entry_at..entry_end])?;
    program.manifest = manifest;
    program.assets = assets;
    Ok(program)
}

impl Program {
    /// Finds the entry method: the first `main` taking zero or one argument.
    #[must_use]
    pub fn entry(&self) -> Option<usize> {
        self.methods
            .iter()
            .position(|m| m.name == b"main" && m.nparams <= 1)
    }
}
