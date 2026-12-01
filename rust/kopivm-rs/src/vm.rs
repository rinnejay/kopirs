//! KOP1 interpreter, ported from `vm/kopivm.c`, `vm/vm_core.inc` and
//! `vm/vm_ops_*.inc`.
//!
//! Values are 64-bit slots like the C implementation. Arrays, objects and
//! packed strings live in one arena, a handle is `index + 1`, and slot 0 of a
//! block holds its length (or the method index for closures).

use std::collections::HashMap;
use std::ffi::CString;
use std::fmt;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use crate::kbc::{Method, Program, MAX_LOCALS};
use crate::{audio, gfx, gl, host, os, vk};

/// Maximum operand stack (`MAXSTACK`).
const MAX_STACK: usize = 1 << 20;
/// Maximum call frames (`MAXFRAMES`).
const MAX_FRAMES: usize = 4096;
/// Maximum pending exception handlers (`MAXHAND`).
const MAX_HANDLERS: usize = 256;
/// Default arena size in slots (`HEAPLEN`).
const HEAPLEN: usize = 1 << 22;
/// `AUTOCAP` in slots (4 GiB of address space, as in the C mmap arena).
const AUTOCAP: usize = (4096 * 1024 * 1024) / 8;

/// Runtime error; the binary prints it through [`Vm::report`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmError(pub String);

impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for VmError {}

fn err<T>(message: impl Into<String>) -> Result<T, VmError> {
    Err(VmError(message.into()))
}

/// Opcode bytes (`src/gen_vm.c`, `OP_HALT = 0`).
pub mod op {
    /// Halt and return.
    pub const HALT: u8 = 0;
    /// Push 32-bit immediate.
    pub const ICONST: u8 = 1;
    /// Load local.
    pub const ILOAD: u8 = 2;
    /// Store local.
    pub const ISTORE: u8 = 3;
    /// Drop top of stack.
    pub const POP: u8 = 4;
    /// 32-bit add.
    pub const ADD: u8 = 5;
    /// 32-bit subtract.
    pub const SUB: u8 = 6;
    /// 32-bit multiply.
    pub const MUL: u8 = 7;
    /// 64-bit divide.
    pub const DIV: u8 = 8;
    /// 64-bit modulo.
    pub const MOD: u8 = 9;
    /// 64-bit negate.
    pub const NEG: u8 = 10;
    /// Logical not.
    pub const NOT: u8 = 11;
    /// Less than.
    pub const LT: u8 = 12;
    /// Greater than.
    pub const GT: u8 = 13;
    /// Less or equal.
    pub const LE: u8 = 14;
    /// Greater or equal.
    pub const GE: u8 = 15;
    /// Equal.
    pub const EQ: u8 = 16;
    /// Not equal.
    pub const NE: u8 = 17;
    /// Jump.
    pub const JMP: u8 = 18;
    /// Jump when false.
    pub const JMPF: u8 = 19;
    /// Jump when true.
    pub const JMPT: u8 = 20;
    /// Call direct.
    pub const CALL: u8 = 21;
    /// Return.
    pub const RET: u8 = 22;
    /// Print int and newline.
    pub const PRINTILN: u8 = 23;
    /// Print int.
    pub const PRINTI: u8 = 24;
    /// Print pool string and newline.
    pub const PRINTSLN: u8 = 25;
    /// Print pool string.
    pub const PRINTS: u8 = 26;
    /// Make closure.
    pub const NEWCLO: u8 = 27;
    /// Call indirect.
    pub const CALLIND: u8 = 28;
    /// Load closure capture.
    pub const ENVLOAD: u8 = 29;
    /// Read array slot.
    pub const IDXR: u8 = 30;
    /// Write array slot.
    pub const IDXW: u8 = 31;
    /// Array length.
    pub const ALEN: u8 = 32;
    /// Allocate array.
    pub const NEWARR: u8 = 33;
    /// Native builtin.
    pub const NET: u8 = 34;
    /// 32-bit and.
    pub const BAND: u8 = 35;
    /// 32-bit or.
    pub const BOR: u8 = 36;
    /// 32-bit xor.
    pub const BXOR: u8 = 37;
    /// 32-bit shift left.
    pub const SHL: u8 = 38;
    /// 32-bit arithmetic shift right.
    pub const SHR: u8 = 39;
    /// 32-bit logical shift right.
    pub const USHR: u8 = 40;
    /// 64-bit bitwise not.
    pub const BNOT: u8 = 41;
    /// Push 64-bit immediate.
    pub const ICONST64: u8 = 42;
    /// 64-bit add.
    pub const ADD64: u8 = 43;
    /// 64-bit subtract.
    pub const SUB64: u8 = 44;
    /// 64-bit multiply.
    pub const MUL64: u8 = 45;
    /// 64-bit signed divide.
    pub const DIV64: u8 = 46;
    /// 64-bit signed modulo.
    pub const MOD64: u8 = 47;
    /// 64-bit unsigned divide.
    pub const UDIV64: u8 = 48;
    /// 64-bit unsigned modulo.
    pub const UMOD64: u8 = 49;
    /// 64-bit and.
    pub const AND64: u8 = 50;
    /// 64-bit or.
    pub const OR64: u8 = 51;
    /// 64-bit xor.
    pub const XOR64: u8 = 52;
    /// 64-bit shift left.
    pub const SHL64: u8 = 53;
    /// 64-bit arithmetic shift right.
    pub const SHR64: u8 = 54;
    /// 64-bit logical shift right.
    pub const USHR64: u8 = 55;
    /// 64-bit negate.
    pub const NEG64: u8 = 56;
    /// 64-bit bitwise not.
    pub const BNOT64: u8 = 57;
    /// 64-bit less than.
    pub const LT64: u8 = 58;
    /// 64-bit greater than.
    pub const GT64: u8 = 59;
    /// 64-bit less or equal.
    pub const LE64: u8 = 60;
    /// 64-bit greater or equal.
    pub const GE64: u8 = 61;
    /// 64-bit unsigned less than.
    pub const LTU64: u8 = 62;
    /// 64-bit unsigned greater than.
    pub const GTU64: u8 = 63;
    /// 64-bit unsigned less or equal.
    pub const LEU64: u8 = 64;
    /// 64-bit unsigned greater or equal.
    pub const GEU64: u8 = 65;
    /// 64-bit equal.
    pub const EQ64: u8 = 66;
    /// 64-bit not equal.
    pub const NE64: u8 = 67;
    /// Float add.
    pub const FADD: u8 = 68;
    /// Float subtract.
    pub const FSUB: u8 = 69;
    /// Float multiply.
    pub const FMUL: u8 = 70;
    /// Float divide.
    pub const FDIV: u8 = 71;
    /// Float modulo.
    pub const FMOD: u8 = 72;
    /// Float negate.
    pub const FNEG: u8 = 73;
    /// Float less than.
    pub const FLT: u8 = 74;
    /// Float greater than.
    pub const FGT: u8 = 75;
    /// Float less or equal.
    pub const FLE: u8 = 76;
    /// Float greater or equal.
    pub const FGE: u8 = 77;
    /// Float equal.
    pub const FEQ: u8 = 78;
    /// Float not equal.
    pub const FNE: u8 = 79;
    /// Numeric conversion.
    pub const CONV: u8 = 80;
    /// Numeric normalisation.
    pub const NORM: u8 = 81;
    /// Print number with type tag.
    pub const PRINTNUM: u8 = 82;
    /// Print buffer of bytes.
    pub const PRINTBUF: u8 = 83;
    /// Source line marker.
    pub const LINE: u8 = 84;
    /// Source file marker.
    pub const SRCFILE: u8 = 85;
    /// Read packed byte.
    pub const IDXB: u8 = 86;
    /// Print packed string.
    pub const PRINTSTR: u8 = 87;
    /// Manual heap mark.
    pub const MARK: u8 = 88;
    /// Manual heap reset.
    pub const MRESET: u8 = 89;
    /// Enter `malloc{}` arena.
    pub const RENTER: u8 = 90;
    /// Leave `malloc{}` arena.
    pub const RLEAVE: u8 = 91;
    /// Compare local and jump when true.
    pub const CMP_JMPT: u8 = 92;
    /// Compare local and jump when false.
    pub const CMP_JMPF: u8 = 93;
    /// Increment local.
    pub const IINC: u8 = 94;
    /// Binary op on two locals, push result.
    pub const BIN_L: u8 = 95;
    /// Binary op against a local, store result.
    pub const OP_STORE: u8 = 96;
    /// Read array via two locals.
    pub const IDXR_L: u8 = 97;
    /// Write array via two locals.
    pub const IDXW_L: u8 = 98;
    /// Loop increment and compare.
    pub const LOOP: u8 = 99;
    /// Loop increment against a bound local.
    pub const LOOP_R: u8 = 100;
    /// Multiply and add a local.
    pub const MULADD: u8 = 101;
    /// Add a shifted local.
    pub const ADDSHR: u8 = 102;
    /// Allocate byte buffer.
    pub const NEWARR_B: u8 = 103;
    /// Read signed byte.
    pub const IDXR_B: u8 = 104;
    /// Read unsigned byte.
    pub const IDXR_UB: u8 = 105;
    /// Write byte.
    pub const IDXW_B: u8 = 106;
    /// Push exception handler.
    pub const TRYENTER: u8 = 107;
    /// Pop exception handler.
    pub const TRYLEAVE: u8 = 108;
    /// Throw.
    pub const THROW: u8 = 109;
    /// Unused bounds check.
    pub const BOUNDS_CHECK: u8 = 110;
    /// `Console.printtable`: cetak array sebagai tabel `index: nilai`.
    pub const PRINTTBL: u8 = 111;
    /// `some(...)` — Option wrapper (push value, tag as Some).
    pub const SOME: u8 = 112;
    /// `none` — Option empty (push null tag).
    pub const NONE: u8 = 113;
    /// `expr.unwrap()` — unwrap Option, panic if None.
    pub const UNWRAP: u8 = 114;
    /// `match` case jump-if-true.
    pub const MATCH_JMPT: u8 = 115;
    /// `match` case jump-if-false.
    pub const MATCH_JMPF: u8 = 116;
}

// Type tags (`Ty` in `src/ast.h`).
const T_INT: u8 = 0;
const T_BOOL: u8 = 1;
const T_STR: u8 = 3;
const T_LONG: u8 = 6;
const T_DOUBLE: u8 = 7;
const T_FLOAT: u8 = 8;
const T_UINT8: u8 = 9;
const T_UINT16: u8 = 10;
const T_UINT32: u8 = 11;
const T_UINT64: u8 = 12;
const T_BYTE: u8 = 13;
const T_SHORT: u8 = 14;

struct Frame {
    mid: usize,
    pc: usize,
    retbase: usize,
    line: u16,
    file: Option<Vec<u8>>,
    locals: Vec<i64>,
}

struct Handler {
    ssp: usize,
    snf: usize,
    smeth: usize,
    spc: usize,
}

#[derive(Default)]
struct ThreadRec {
    ret: i64,
    done: bool,
}

struct ChanState {
    buf: std::collections::VecDeque<i64>,
    cap: usize,
    closed: bool,
}

struct Chan {
    state: Mutex<ChanState>,
    not_empty: Condvar,
    not_full: Condvar,
}

struct PMutex {
    locked: Mutex<bool>,
    cv: Condvar,
}

type ThreadSlot = Arc<(Mutex<ThreadRec>, Condvar)>;

struct Shared {
    prog: Arc<Program>,
    heap: Mutex<Vec<i64>>,
    threads: Mutex<HashMap<i64, ThreadSlot>>,
    chans: Mutex<HashMap<i64, Arc<Chan>>>,
    mutexes: Mutex<HashMap<i64, Arc<PMutex>>>,
    next: AtomicI64,
    argv: Vec<Vec<u8>>,
    out: Mutex<()>,
    stdin: Mutex<()>,
}

/// Where printed bytes go; keeps the interpreter independent of a terminal.
pub enum Output {
    /// Write to file descriptor 1.
    Stdout,
    /// Collect in memory (tests).
    Buffer(Vec<u8>),
}

/// A VM instance over one loaded program.
pub struct Vm {
    shared: Arc<Shared>,
    id: i64,
    stack: Vec<i64>,
    frames: Vec<Frame>,
    handlers: Vec<Handler>,
    output: Output,
    heap_cap: usize,
    heap_auto: bool,
    arena_base: usize,
    arenas: Vec<(usize, bool, usize)>,
}

impl Vm {
    /// Creates a VM for `prog`; `argv` is what `Net.argv` sees.
    #[must_use]
    pub fn new(prog: Program, argv: Vec<Vec<u8>>) -> Self {
        if !prog.assets.is_empty() {
            gfx::install_assets(&prog.assets);
        }
        Self::with_shared(
            Arc::new(Shared {
                prog: Arc::new(prog),
                heap: Mutex::new(Vec::new()),
                threads: Mutex::new(HashMap::new()),
                chans: Mutex::new(HashMap::new()),
                mutexes: Mutex::new(HashMap::new()),
                next: AtomicI64::new(1),
                argv,
                out: Mutex::new(()),
                stdin: Mutex::new(()),
            }),
            1,
            Output::Stdout,
        )
    }

    fn with_shared(shared: Arc<Shared>, id: i64, output: Output) -> Self {
        Self {
            shared,
            id,
            stack: Vec::with_capacity(1024),
            frames: Vec::new(),
            handlers: Vec::new(),
            output,
            heap_cap: HEAPLEN,
            heap_auto: false,
            arena_base: 0,
            arenas: Vec::new(),
        }
    }

    /// Redirects printed output (tests).
    pub fn set_output(&mut self, output: Output) {
        self.output = output;
    }

    /// Takes the buffered output, when [`Output::Buffer`] is used.
    #[must_use]
    pub fn take_output(&mut self) -> Vec<u8> {
        match std::mem::replace(&mut self.output, Output::Stdout) {
            Output::Buffer(bytes) => bytes,
            Output::Stdout => Vec::new(),
        }
    }

    /// Number of methods in the loaded program.
    #[must_use]
    pub fn method_count(&self) -> usize {
        self.shared.prog.methods.len()
    }

    /// A method by index (diagnostics).
    #[must_use]
    pub fn method(&self, index: usize) -> Option<&Method> {
        self.shared.prog.methods.get(index)
    }

    fn emit(&mut self, bytes: &[u8]) {
        match &mut self.output {
            Output::Buffer(buffer) => buffer.extend_from_slice(bytes),
            Output::Stdout => {
                let _guard = self.shared.out.lock().unwrap();
                os::write_all(1, bytes);
            }
        }
    }

    fn pop(&mut self) -> Result<i64, VmError> {
        self.stack
            .pop()
            .ok_or_else(|| VmError("stack korup".into()))
    }

    fn push(&mut self, value: i64) -> Result<(), VmError> {
        if self.stack.len() >= MAX_STACK {
            return err("operand stack penuh");
        }
        self.stack.push(value);
        Ok(())
    }

    // ── heap helpers ──────────────────────────────────────────────────

    fn oom(&self) -> String {
        let bytes = (self.heap_cap as i64) * 8;
        let auto_ = if self.heap_auto { "otomatis " } else { "" };
        let hint = if self.heap_auto {
            "pakai malloc<N> untuk batas lain"
        } else {
            "naikkan malloc<...>"
        };
        if bytes >= (1 << 20) {
            format!(
                "arena malloc habis — batas {auto_}{} MB terlampaui ({hint})",
                bytes >> 20
            )
        } else {
            format!(
                "arena malloc habis — batas {auto_}{} KB terlampaui ({hint})",
                bytes >> 10
            )
        }
    }

    fn alloc(&self, n: usize) -> Result<usize, VmError> {
        let mut heap = self.shared.heap.lock().unwrap();
        let used = heap.len().saturating_sub(self.arena_base);
        if n > self.heap_cap.saturating_sub(used) {
            drop(heap);
            return Err(VmError(self.oom()));
        }
        let start = heap.len();
        heap.resize(start + n, 0);
        Ok(start)
    }

    fn handle(start: usize) -> i64 {
        (start + 1) as i64
    }

    fn base(&self, heap: &[i64], handle: i64) -> Result<usize, VmError> {
        if handle <= 0 {
            return err("referensi null / tidak valid (di luar arena)");
        }
        let index = (handle - 1) as usize;
        if index >= heap.len() {
            return err("referensi null / tidak valid (di luar arena)");
        }
        Ok(index)
    }

    fn array_base(&self, heap: &[i64], handle: i64, what: &str) -> Result<usize, VmError> {
        if handle <= 0 || (handle - 1) as usize >= heap.len() {
            return err(what);
        }
        Ok((handle - 1) as usize)
    }

    fn mk_packed(&mut self, bytes: &[u8]) -> Result<i64, VmError> {
        let slots = bytes.len().div_ceil(8);
        let start = self.alloc(slots + 1)?;
        {
            let mut heap = self.shared.heap.lock().unwrap();
            heap[start] = bytes.len() as i64;
            for (i, &byte) in bytes.iter().enumerate() {
                setb(&mut heap, start, i, i64::from(byte));
            }
        }
        Ok(Self::handle(start))
    }

    fn mk_unpacked(&mut self, bytes: &[u8]) -> Result<i64, VmError> {
        let start = self.alloc(bytes.len() + 1)?;
        {
            let mut heap = self.shared.heap.lock().unwrap();
            heap[start] = bytes.len() as i64;
            for (i, &byte) in bytes.iter().enumerate() {
                heap[start + 1 + i] = i64::from(byte);
            }
        }
        Ok(Self::handle(start))
    }

    fn unpacked_bytes(&self, handle: i64, maxlen: usize, what: &str) -> Result<Vec<u8>, VmError> {
        let heap = self.shared.heap.lock().unwrap();
        let base = self.array_base(&heap, handle, what)?;
        let len = heap[base].max(0) as usize;
        let len = len.min(maxlen);
        Ok((0..len)
            .map(|i| (heap[base + 1 + i] & 0xff) as u8)
            .collect())
    }

    fn packed_bytes(&self, handle: i64, what: &str) -> Result<Vec<u8>, VmError> {
        let heap = self.shared.heap.lock().unwrap();
        let base = self.array_base(&heap, handle, what)?;
        let len = heap[base].max(0) as usize;
        Ok((0..len).map(|i| getb(&heap, base, i) as u8).collect())
    }

    /// Copies the payload of a `long[]` array (`a[1..]`) out of the heap.
    fn array_values(&self, handle: i64, what: &str) -> Result<Vec<i64>, VmError> {
        let heap = self.shared.heap.lock().unwrap();
        let base = self.array_base(&heap, handle, what)?;
        let len = heap[base].max(0) as usize;
        let end = (base + 1 + len).min(heap.len());
        Ok(heap[base + 1..end].to_vec())
    }

    /// Copies the first `n` bytes of `values` back into a `long[]` array.
    fn write_back(&self, handle: i64, values: &[i64], n: usize) -> Result<(), VmError> {
        let mut heap = self.shared.heap.lock().unwrap();
        let base = self.array_base(&heap, handle, "tulis balik array tidak valid")?;
        let cap = heap[base].max(0) as usize;
        for (i, value) in values.iter().take(n).enumerate() {
            if i >= cap || base + 1 + i >= heap.len() {
                break;
            }
            heap[base + 1 + i] = *value;
        }
        Ok(())
    }

    // ── run ───────────────────────────────────────────────────────────

    /// Runs the entry method and returns the C `vm_loop` value.
    ///
    /// # Errors
    ///
    /// Returns [`VmError`] for a corrupt image, a runtime fault, or an
    /// unported builtin.
    pub fn run(&mut self) -> Result<i64, VmError> {
        let entry = self
            .shared
            .prog
            .entry()
            .ok_or_else(|| VmError("tidak ada metode main".into()))?;
        let mut locals = vec![0i64; MAX_LOCALS];
        locals[0] = 0;
        self.frames.push(Frame {
            mid: entry,
            pc: 0,
            retbase: 0,
            line: 0,
            file: None,
            locals,
        });
        self.stack.clear();
        self.execute()
    }

    /// Runs a closure body as a new thread would.
    fn run_closure(&mut self, cm: usize, closure: i64) -> Result<i64, VmError> {
        let mut locals = vec![0i64; MAX_LOCALS];
        locals[0] = closure;
        self.frames.push(Frame {
            mid: cm,
            pc: 0,
            retbase: 0,
            line: 0,
            file: None,
            locals,
        });
        self.stack.clear();
        self.execute()
    }

    fn execute(&mut self) -> Result<i64, VmError> {
        'reload: loop {
            if self.frames.is_empty() {
                return Ok(self.stack.first().copied().unwrap_or(0));
            }
            let fi = self.frames.len() - 1;
            let mid = self.frames[fi].mid;
            let code = self.shared.prog.methods[mid].code.clone();
            let clen = code.len();
            let mut pc = self.frames[fi].pc;
            if pc >= clen {
                return err("pc luar batas — bytecode korup");
            }
            loop {
                let byte = code[pc];
                pc += 1;
                match byte {
                    op::HALT => return Ok(self.stack.first().copied().unwrap_or(0)),
                    op::ICONST => {
                        let v = i32::from_le_bytes(read4(&code, pc)?);
                        pc += 4;
                        self.push(i64::from(v))?;
                    }
                    op::ILOAD => {
                        let slot = usize::from(read2(&code, pc)?);
                        pc += 2;
                        if slot >= MAX_LOCALS {
                            return err("slot lokal luar batas");
                        }
                        let v = self.frames[fi].locals[slot];
                        self.push(v)?;
                    }
                    op::ISTORE => {
                        let slot = usize::from(read2(&code, pc)?);
                        pc += 2;
                        if slot >= MAX_LOCALS {
                            return err("slot lokal luar batas");
                        }
                        let v = self.pop()?;
                        self.frames[fi].locals[slot] = v;
                    }
                    op::POP => {
                        self.pop()?;
                    }
                    op::ADD | op::SUB | op::MUL => {
                        let b = self.pop()?;
                        let a = self.pop()?;
                        let r = match byte {
                            op::ADD => i64::from((a as i32).wrapping_add(b as i32)),
                            op::SUB => i64::from((a as i32).wrapping_sub(b as i32)),
                            _ => i64::from((a as i32).wrapping_mul(b as i32)),
                        };
                        self.push(r)?;
                    }
                    op::DIV | op::MOD => {
                        let b = self.pop()?;
                        let a = self.pop()?;
                        if b == 0 {
                            return err(if byte == op::DIV {
                                "pembagian dengan nol"
                            } else {
                                "modulus dengan nol"
                            });
                        }
                        self.push(if byte == op::DIV {
                            a.wrapping_div(b)
                        } else {
                            a.wrapping_rem(b)
                        })?;
                    }
                    op::NEG => {
                        let a = self.pop()?;
                        self.push(a.wrapping_neg())?;
                    }
                    op::NOT => {
                        let a = self.pop()?;
                        self.push(i64::from(a == 0))?;
                    }
                    op::LT | op::GT | op::LE | op::GE | op::EQ | op::NE => {
                        let b = self.pop()?;
                        let a = self.pop()?;
                        let r = match byte {
                            op::LT => a < b,
                            op::GT => a > b,
                            op::LE => a <= b,
                            op::GE => a >= b,
                            op::EQ => a == b,
                            _ => a != b,
                        };
                        self.push(i64::from(r))?;
                    }
                    op::BAND | op::BOR | op::BXOR | op::SHL | op::SHR | op::USHR => {
                        let b = self.pop()?;
                        let a = self.pop()?;
                        let (x, y) = (a as i32, b as i32);
                        let r = match byte {
                            op::BAND => x & y,
                            op::BOR => x | y,
                            op::BXOR => x ^ y,
                            op::SHL => x.wrapping_shl((y & 31) as u32),
                            op::SHR => x >> ((y & 31) as u32),
                            _ => ((x as u32) >> ((y & 31) as u32)) as i32,
                        };
                        self.push(i64::from(r))?;
                    }
                    op::BNOT => {
                        let a = self.pop()?;
                        self.push(!a)?;
                    }
                    op::JMP => {
                        let target = u32::from_le_bytes(read4(&code, pc)?) as usize;
                        pc = target;
                    }
                    op::JMPF | op::JMPT | op::MATCH_JMPT | op::MATCH_JMPF => {
                        let target = u32::from_le_bytes(read4(&code, pc)?) as usize;
                        pc += 4;
                        let a = self.pop()?;
                        let should_jump = match byte {
                            op::JMPT | op::MATCH_JMPT => a != 0,
                            op::JMPF | op::MATCH_JMPF => a == 0,
                            _ => false,
                        };
                        if should_jump {
                            if target > clen {
                                return err("target lompatan luar batas");
                            }
                            pc = target;
                        }
                    }
                    op::CALL => {
                        let cm = usize::from(read2(&code, pc)?);
                        let cn = usize::from(read2(&code, pc + 2)?);
                        pc += 4;
                        self.frames[fi].pc = pc;
                        self.call(cm, cn)?;
                        continue 'reload;
                    }
                    op::RET => {
                        let value = self.pop()?;
                        let retbase = self.frames[fi].retbase;
                        self.frames.pop();
                        self.stack.truncate(retbase);
                        self.push(value)?;
                        continue 'reload;
                    }
                    op::PRINTILN => {
                        let v = self.pop()?;
                        self.emit(format!("{v}\n").as_bytes());
                    }
                    op::PRINTI => {
                        let v = self.pop()?;
                        self.emit(format!("{v}").as_bytes());
                    }
                    op::PRINTSLN => {
                        let index = usize::from(read2(&code, pc)?);
                        pc += 2;
                        let text = self.pool_text(index);
                        self.emit(&text);
                        self.emit(b"\n");
                    }
                    op::PRINTS => {
                        let index = usize::from(read2(&code, pc)?);
                        pc += 2;
                        let text = self.pool_text(index);
                        self.emit(&text);
                    }
                    op::NEWCLO => {
                        let cm = usize::from(read2(&code, pc)?);
                        let cn = usize::from(read2(&code, pc + 2)?);
                        pc += 4;
                        if cm >= self.shared.prog.methods.len() {
                            return err("closure: metode luar batas");
                        }
                        if self.shared.prog.methods[cm].nparams == 0 {
                            return err("closure: metode tanpa env");
                        }
                        let start = self.alloc(3 + cn)?;
                        {
                            let mut heap = self.shared.heap.lock().unwrap();
                            heap[start] = cm as i64;
                            heap[start + 1] = cn as i64;
                            heap[start + 2] = i64::from(self.shared.prog.methods[cm].nparams - 1);
                            for k in 0..cn {
                                let slot = usize::from(read2(&code, pc)?);
                                pc += 2;
                                if slot >= MAX_LOCALS {
                                    return err("slot capture luar batas");
                                }
                                heap[start + 3 + k] = self.frames[fi].locals[slot];
                            }
                        }
                        self.push(Self::handle(start))?;
                    }
                    op::CALLIND => {
                        let cn = usize::from(read2(&code, pc)?);
                        pc += 2;
                        let closure = self.pop()?;
                        let (cm, nuser, ncap) = {
                            let heap = self.shared.heap.lock().unwrap();
                            let base = self.array_base(
                                &heap,
                                closure,
                                "nilai lambda tidak valid (env di luar heap)",
                            )?;
                            (heap[base], heap[base + 2], heap[base + 1])
                        };
                        if cm < 0 || cm as usize >= self.shared.prog.methods.len() {
                            return err("closure korup (index metode)");
                        }
                        let cm = cm as usize;
                        let nargs = i64::from(self.shared.prog.methods[cm].nparams);
                        if cn as i64 != nuser || cn as i64 != nargs - 1 || ncap < 0 {
                            return err("jumlah argumen lambda tidak cocok");
                        }
                        self.frames[fi].pc = pc;
                        self.call_indirect(cm, cn, closure)?;
                        continue 'reload;
                    }
                    op::ENVLOAD => {
                        let cj = usize::from(read2(&code, pc)?);
                        pc += 2;
                        let closure = self.frames[fi].locals[0];
                        let value = {
                            let heap = self.shared.heap.lock().unwrap();
                            let base = self.array_base(&heap, closure, "env lambda tidak valid")?;
                            let ncap = heap[base + 1];
                            if cj as i64 >= ncap {
                                return err("capture korup");
                            }
                            heap[base + 3 + cj]
                        };
                        self.push(value)?;
                    }
                    op::IDXR => {
                        let idx = self.pop()?;
                        let handle = self.pop()?;
                        let value = {
                            let heap = self.shared.heap.lock().unwrap();
                            let base = self.array_base(
                                &heap,
                                handle,
                                "array tidak valid (di luar arena)",
                            )?;
                            let len = heap[base];
                            if idx < 0 || len <= idx {
                                return Err(VmError(format!("indeks array di luar batas ({idx})")));
                            }
                            heap[base + 1 + idx as usize]
                        };
                        self.push(value)?;
                    }
                    op::IDXW => {
                        let idx = self.pop()?;
                        let handle = self.pop()?;
                        let value = self.pop()?;
                        let mut heap = self.shared.heap.lock().unwrap();
                        let base =
                            self.array_base(&heap, handle, "array tidak valid (di luar arena)")?;
                        let len = heap[base];
                        if idx < 0 || len <= idx {
                            return Err(VmError(format!("indeks array di luar batas ({idx})")));
                        }
                        heap[base + 1 + idx as usize] = value;
                    }
                    op::ALEN => {
                        let handle = self.pop()?;
                        let len = {
                            let heap = self.shared.heap.lock().unwrap();
                            let base = self.base(&heap, handle)?;
                            heap[base]
                        };
                        self.push(len)?;
                    }
                    op::IDXB => {
                        let idx = self.pop()?;
                        let handle = self.pop()?;
                        let value = {
                            let heap = self.shared.heap.lock().unwrap();
                            let base = self.array_base(
                                &heap,
                                handle,
                                "string tidak valid (di luar arena)",
                            )?;
                            let len = heap[base];
                            if idx < 0 || len <= idx {
                                return Err(VmError(format!(
                                    "indeks string di luar batas ({idx})"
                                )));
                            }
                            getb(&heap, base, idx as usize)
                        };
                        self.push(value)?;
                    }
                    op::NEWARR => {
                        let n = self.pop()?;
                        if n < 0 {
                            return Err(VmError(format!("ukuran array negatif ({n})")));
                        }
                        let start = self.alloc(n as usize + 1)?;
                        self.shared.heap.lock().unwrap()[start] = n;
                        self.push(Self::handle(start))?;
                    }
                    op::NEWARR_B => {
                        let n = self.pop()?;
                        if n < 0 {
                            return Err(VmError(format!("ukuran array negatif ({n})")));
                        }
                        let slots = (n as usize).div_ceil(8);
                        let start = self.alloc(slots + 1)?;
                        self.shared.heap.lock().unwrap()[start] = n;
                        self.push(Self::handle(start))?;
                    }
                    op::IDXR_B | op::IDXR_UB => {
                        let idx = self.pop()?;
                        let handle = self.pop()?;
                        let value = {
                            let heap = self.shared.heap.lock().unwrap();
                            let base = self.array_base(
                                &heap,
                                handle,
                                "buffer byte tidak valid (di luar arena)",
                            )?;
                            let len = heap[base];
                            if idx < 0 || len <= idx {
                                return Err(VmError(format!(
                                    "indeks buffer di luar batas ({idx})"
                                )));
                            }
                            let value = getb(&heap, base, idx as usize) as u8;
                            if byte == op::IDXR_B {
                                i64::from(value as i8)
                            } else {
                                i64::from(value)
                            }
                        };
                        self.push(value)?;
                    }
                    op::IDXW_B => {
                        let idx = self.pop()?;
                        let handle = self.pop()?;
                        let value = self.pop()?;
                        let mut heap = self.shared.heap.lock().unwrap();
                        let base = self.array_base(
                            &heap,
                            handle,
                            "buffer byte tidak valid (di luar arena)",
                        )?;
                        let len = heap[base];
                        if idx < 0 || len <= idx {
                            return Err(VmError(format!("indeks buffer di luar batas ({idx})")));
                        }
                        let shift = (idx as usize & 7) * 8;
                        let slot = &mut heap[base + 1 + (idx as usize >> 3)];
                        *slot = (*slot & !(0xff_i64 << shift)) | ((value & 0xff) << shift);
                    }
                    op::NET => {
                        let bi = read2(&code, pc)?;
                        pc += 2;
                        self.net(bi, &code, &mut pc)?;
                    }
                    op::ICONST64 => {
                        let raw = read8(&code, pc)?;
                        pc += 8;
                        self.push(i64::from_le_bytes(raw))?;
                    }
                    op::ADD64 | op::SUB64 | op::MUL64 | op::AND64 | op::OR64 | op::XOR64 => {
                        let b = self.pop()?;
                        let a = self.pop()?;
                        let r = match byte {
                            op::ADD64 => a.wrapping_add(b),
                            op::SUB64 => a.wrapping_sub(b),
                            op::MUL64 => a.wrapping_mul(b),
                            op::AND64 => a & b,
                            op::OR64 => a | b,
                            _ => a ^ b,
                        };
                        self.push(r)?;
                    }
                    op::DIV64 | op::MOD64 | op::UDIV64 | op::UMOD64 => {
                        let b = self.pop()?;
                        let a = self.pop()?;
                        if b == 0 {
                            return err(if byte == op::DIV64 || byte == op::UDIV64 {
                                "pembagian dengan nol"
                            } else {
                                "modulus dengan nol"
                            });
                        }
                        let r = match byte {
                            op::DIV64 => a.wrapping_div(b),
                            op::MOD64 => a.wrapping_rem(b),
                            op::UDIV64 => ((a as u64) / (b as u64)) as i64,
                            _ => ((a as u64) % (b as u64)) as i64,
                        };
                        self.push(r)?;
                    }
                    op::SHL64 | op::SHR64 | op::USHR64 => {
                        let mask = i64::from(*code.get(pc).ok_or_else(shift_err)?);
                        pc += 1;
                        let b = self.pop()?;
                        let a = self.pop()?;
                        let c = (b & mask) as u32;
                        let r = match byte {
                            op::SHL64 => ((a as u64) << c) as i64,
                            op::SHR64 => a >> c,
                            _ => ((a as u64) >> c) as i64,
                        };
                        self.push(r)?;
                    }
                    op::NEG64 => {
                        let a = self.pop()?;
                        self.push(a.wrapping_neg())?;
                    }
                    op::BNOT64 => {
                        let a = self.pop()?;
                        self.push(!a)?;
                    }
                    op::LT64 | op::GT64 | op::LE64 | op::GE64 | op::EQ64 | op::NE64 => {
                        let b = self.pop()?;
                        let a = self.pop()?;
                        let r = match byte {
                            op::LT64 => a < b,
                            op::GT64 => a > b,
                            op::LE64 => a <= b,
                            op::GE64 => a >= b,
                            op::EQ64 => a == b,
                            _ => a != b,
                        };
                        self.push(i64::from(r))?;
                    }
                    op::LTU64 | op::GTU64 | op::LEU64 | op::GEU64 => {
                        let b = self.pop()? as u64;
                        let a = self.pop()? as u64;
                        let r = match byte {
                            op::LTU64 => a < b,
                            op::GTU64 => a > b,
                            op::LEU64 => a <= b,
                            _ => a >= b,
                        };
                        self.push(i64::from(r))?;
                    }
                    op::FADD | op::FSUB | op::FMUL | op::FDIV | op::FMOD => {
                        let sub = *code.get(pc).ok_or_else(shift_err)?;
                        pc += 1;
                        let b = self.pop()?;
                        let a = self.pop()?;
                        let r = if sub == 0 {
                            let (x, y) = (f32::from_bits(a as u32), f32::from_bits(b as u32));
                            let v = match byte {
                                op::FADD => x + y,
                                op::FSUB => x - y,
                                op::FMUL => x * y,
                                op::FDIV => x / y,
                                _ => {
                                    let q = dtrunc_safe(f64::from(x / y));
                                    (f64::from(x) - q * f64::from(y)) as f32
                                }
                            };
                            i64::from(v.to_bits())
                        } else {
                            let (x, y) = (f64::from_bits(a as u64), f64::from_bits(b as u64));
                            let v = match byte {
                                op::FADD => x + y,
                                op::FSUB => x - y,
                                op::FMUL => x * y,
                                op::FDIV => x / y,
                                _ => {
                                    let q = dtrunc_safe(x / y);
                                    x - q * y
                                }
                            };
                            v.to_bits() as i64
                        };
                        self.push(r)?;
                    }
                    op::FNEG => {
                        let sub = *code.get(pc).ok_or_else(shift_err)?;
                        pc += 1;
                        let a = self.pop()?;
                        let r = if sub == 0 {
                            i64::from((-f32::from_bits(a as u32)).to_bits())
                        } else {
                            (-f64::from_bits(a as u64)).to_bits() as i64
                        };
                        self.push(r)?;
                    }
                    op::FLT | op::FGT | op::FLE | op::FGE | op::FEQ | op::FNE => {
                        let sub = *code.get(pc).ok_or_else(shift_err)?;
                        pc += 1;
                        let b = self.pop()?;
                        let a = self.pop()?;
                        let r = if sub == 0 {
                            let (x, y) = (f32::from_bits(a as u32), f32::from_bits(b as u32));
                            match byte {
                                op::FLT => x < y,
                                op::FGT => x > y,
                                op::FLE => x <= y,
                                op::FGE => x >= y,
                                op::FEQ => x == y,
                                _ => x != y,
                            }
                        } else {
                            let (x, y) = (f64::from_bits(a as u64), f64::from_bits(b as u64));
                            match byte {
                                op::FLT => x < y,
                                op::FGT => x > y,
                                op::FLE => x <= y,
                                op::FGE => x >= y,
                                op::FEQ => x == y,
                                _ => x != y,
                            }
                        };
                        self.push(i64::from(r))?;
                    }
                    op::CONV => {
                        let from = *code.get(pc).ok_or_else(shift_err)?;
                        let to = *code.get(pc + 1).ok_or_else(shift_err)?;
                        pc += 2;
                        let v = self.pop()?;
                        self.push(conv_val(v, from, to))?;
                    }
                    op::NORM => {
                        let ty = *code.get(pc).ok_or_else(shift_err)?;
                        pc += 1;
                        let top = self
                            .stack
                            .last_mut()
                            .ok_or_else(|| VmError("stack korup".into()))?;
                        *top = norm_val(*top, ty);
                    }
                    op::PRINTNUM => {
                        let ty = *code.get(pc).ok_or_else(shift_err)?;
                        let newline = *code.get(pc + 1).ok_or_else(shift_err)?;
                        pc += 2;
                        let v = self.pop()?;
                        let mut text = print_num(v, ty);
                        if newline != 0 {
                            text.push('\n');
                        }
                        self.emit(text.as_bytes());
                    }
                    op::PRINTBUF => {
                        let newline = *code.get(pc).ok_or_else(shift_err)?;
                        pc += 1;
                        let handle = self.pop()?;
                        let bytes = {
                            let heap = self.shared.heap.lock().unwrap();
                            let base = self.array_base(
                                &heap,
                                handle,
                                "buffer tidak valid (di luar arena)",
                            )?;
                            let len = heap[base].max(0) as usize;
                            (0..len)
                                .map(|i| (heap[base + 1 + i] & 0xff) as u8)
                                .collect::<Vec<u8>>()
                        };
                        self.emit(&bytes);
                        if newline != 0 {
                            self.emit(b"\n");
                        }
                    }
                    op::PRINTSTR => {
                        let newline = *code.get(pc).ok_or_else(shift_err)?;
                        pc += 1;
                        let handle = self.pop()?;
                        let bytes =
                            self.packed_bytes(handle, "string tidak valid (di luar arena)")?;
                        self.emit(&bytes);
                        if newline != 0 {
                            self.emit(b"\n");
                        }
                    }
                    op::LINE => {
                        let line = read2(&code, pc)?;
                        pc += 2;
                        if line != 0 {
                            self.frames[fi].line = line;
                        }
                    }
                    op::SRCFILE => {
                        let index = usize::from(read2(&code, pc)?);
                        pc += 2;
                        if let Some(name) = self.shared.prog.const_pool.get(index) {
                            self.frames[fi].file = Some(name.clone());
                        }
                    }
                    op::MARK => {
                        let used = self.shared.heap.lock().unwrap().len() as i64;
                        let mark = used - self.arena_base as i64;
                        self.push(mark)?;
                    }
                    op::MRESET => {
                        let mut mark = self.pop()?;
                        if mark < 0 {
                            mark = 0;
                        }
                        let mut heap = self.shared.heap.lock().unwrap();
                        let base = self.arena_base as i64;
                        let used = heap.len() as i64 - base;
                        if mark > used {
                            mark = used;
                        }
                        heap.truncate((base + mark) as usize);
                    }
                    op::RENTER => {
                        let bytes = u32::from_le_bytes(read4(&code, pc)?);
                        pc += 4;
                        if self.arenas.len() >= 64 {
                            return err("terlalu banyak malloc{} bersarang");
                        }
                        let (cap, auto) = if bytes == 0 {
                            (AUTOCAP, true)
                        } else {
                            let maplen = (u64::from(bytes) + 7) & !7u64;
                            if maplen == 0 {
                                return err("ukuran arena malloc tidak valid");
                            }
                            ((maplen / 8) as usize, false)
                        };
                        let used = self.shared.heap.lock().unwrap().len();
                        self.arenas.push((self.heap_cap, self.heap_auto, used));
                        self.heap_cap = cap;
                        self.heap_auto = auto;
                        self.arena_base = used;
                    }
                    op::RLEAVE => {
                        let Some((cap, auto, mark)) = self.arenas.pop() else {
                            return err("internal: keluar arena tanpa masuk");
                        };
                        self.shared.heap.lock().unwrap().truncate(mark);
                        self.heap_cap = cap;
                        self.heap_auto = auto;
                        self.arena_base = mark;
                    }
                    op::CMP_JMPT | op::CMP_JMPF => {
                        let ty = *code.get(pc).ok_or_else(shift_err)?;
                        let cmp = *code.get(pc + 1).ok_or_else(shift_err)?;
                        let slot = usize::from(read2(&code, pc + 2)?);
                        let imm = i32::from_le_bytes(read4(&code, pc + 4)?);
                        let target = u32::from_le_bytes(read4(&code, pc + 8)?) as usize;
                        pc += 12;
                        if slot >= MAX_LOCALS {
                            return err("slot lokal luar batas");
                        }
                        let v = self.frames[fi].locals[slot];
                        let cond = if ty != 0 {
                            cmp_i64(v, i64::from(imm), cmp)
                        } else {
                            cmp_i32(v as i32, imm, cmp)
                        };
                        let cond = if byte == op::CMP_JMPF { !cond } else { cond };
                        if cond {
                            if target > clen {
                                return err("target lompatan luar batas");
                            }
                            pc = target;
                        }
                    }
                    op::IINC => {
                        let ty = *code.get(pc).ok_or_else(shift_err)?;
                        let slot = usize::from(read2(&code, pc + 2)?);
                        let delta = i32::from_le_bytes(read4(&code, pc + 3)?);
                        pc += 7;
                        if slot >= MAX_LOCALS {
                            return err("slot lokal luar batas");
                        }
                        let v = self.frames[fi].locals[slot].wrapping_add(i64::from(delta));
                        self.frames[fi].locals[slot] =
                            if ty != 0 { v } else { i64::from(v as i32) };
                    }
                    op::BIN_L => {
                        let ty = *code.get(pc).ok_or_else(shift_err)?;
                        let bo = *code.get(pc + 1).ok_or_else(shift_err)?;
                        let sa = usize::from(read2(&code, pc + 2)?);
                        let sb = usize::from(read2(&code, pc + 4)?);
                        pc += 6;
                        if sa >= MAX_LOCALS || sb >= MAX_LOCALS {
                            return err("slot lokal luar batas");
                        }
                        let x = self.frames[fi].locals[sa];
                        let y = self.frames[fi].locals[sb];
                        let r = binop(ty, bo, x, y);
                        self.push(r)?;
                    }
                    op::OP_STORE => {
                        let ty = *code.get(pc).ok_or_else(shift_err)?;
                        let bo = *code.get(pc + 1).ok_or_else(shift_err)?;
                        let slot = usize::from(read2(&code, pc + 2)?);
                        pc += 4;
                        if slot >= MAX_LOCALS {
                            return err("slot lokal luar batas");
                        }
                        let y = self.pop()?;
                        let x = self.frames[fi].locals[slot];
                        self.frames[fi].locals[slot] = binop(ty, bo, x, y);
                    }
                    op::IDXR_L | op::IDXW_L => {
                        let sa = usize::from(read2(&code, pc)?);
                        let sb = usize::from(read2(&code, pc + 2)?);
                        pc += 4;
                        if sa >= MAX_LOCALS || sb >= MAX_LOCALS {
                            return err("slot lokal luar batas");
                        }
                        let handle = self.frames[fi].locals[sa];
                        let idx = self.frames[fi].locals[sb];
                        if byte == op::IDXR_L {
                            let value = {
                                let heap = self.shared.heap.lock().unwrap();
                                let base = self.array_base(
                                    &heap,
                                    handle,
                                    "array tidak valid (di luar arena)",
                                )?;
                                let len = heap[base];
                                if idx < 0 || len <= idx {
                                    return Err(VmError(format!(
                                        "indeks array di luar batas ({idx})"
                                    )));
                                }
                                heap[base + 1 + idx as usize]
                            };
                            self.push(value)?;
                        } else {
                            let value = self.pop()?;
                            let mut heap = self.shared.heap.lock().unwrap();
                            let base = self.array_base(
                                &heap,
                                handle,
                                "array tidak valid (di luar arena)",
                            )?;
                            let len = heap[base];
                            if idx < 0 || len <= idx {
                                return Err(VmError(format!("indeks array di luar batas ({idx})")));
                            }
                            heap[base + 1 + idx as usize] = value;
                        }
                    }
                    op::LOOP => {
                        let ty = *code.get(pc).ok_or_else(shift_err)?;
                        let cmp = *code.get(pc + 1).ok_or_else(shift_err)?;
                        let slot = usize::from(read2(&code, pc + 2)?);
                        let delta = i32::from_le_bytes(read4(&code, pc + 4)?);
                        let imm = i32::from_le_bytes(read4(&code, pc + 8)?);
                        let target = u32::from_le_bytes(read4(&code, pc + 12)?) as usize;
                        pc += 16;
                        if slot >= MAX_LOCALS {
                            return err("slot lokal luar batas");
                        }
                        let mut v = self.frames[fi].locals[slot].wrapping_add(i64::from(delta));
                        if ty == 0 {
                            v = i64::from(v as i32);
                        }
                        self.frames[fi].locals[slot] = v;
                        let cond = if ty != 0 {
                            cmp_i64(v, i64::from(imm), cmp)
                        } else {
                            cmp_i32(v as i32, imm, cmp)
                        };
                        if cond {
                            if target > clen {
                                return err("target lompatan luar batas");
                            }
                            pc = target;
                        }
                    }
                    op::LOOP_R => {
                        let cmp = *code.get(pc + 1).ok_or_else(shift_err)?;
                        let slot = usize::from(read2(&code, pc + 2)?);
                        let delta = i32::from_le_bytes(read4(&code, pc + 4)?);
                        let bound = usize::from(read2(&code, pc + 8)?);
                        let target = u32::from_le_bytes(read4(&code, pc + 10)?) as usize;
                        pc += 14;
                        if slot >= MAX_LOCALS || bound >= MAX_LOCALS {
                            return err("slot lokal luar batas");
                        }
                        let v = (self.frames[fi].locals[slot] as i32).wrapping_add(delta);
                        self.frames[fi].locals[slot] = i64::from(v);
                        let bd = self.frames[fi].locals[bound] as i32;
                        if cmp_i32(v, bd, cmp) {
                            if target > clen {
                                return err("target lompatan luar batas");
                            }
                            pc = target;
                        }
                    }
                    op::MULADD => {
                        let slot = usize::from(read2(&code, pc)?);
                        let mul = i32::from_le_bytes(read4(&code, pc + 2)?);
                        let add = i32::from_le_bytes(read4(&code, pc + 6)?);
                        pc += 10;
                        if slot >= MAX_LOCALS {
                            return err("slot lokal luar batas");
                        }
                        let x = self.frames[fi].locals[slot] as i32;
                        let r = x.wrapping_mul(mul).wrapping_add(add);
                        self.frames[fi].locals[slot] = i64::from(r);
                    }
                    op::ADDSHR => {
                        let sx = usize::from(read2(&code, pc)?);
                        let sy = usize::from(read2(&code, pc + 2)?);
                        let sh = *code.get(pc + 4).ok_or_else(shift_err)?;
                        pc += 5;
                        if sx >= MAX_LOCALS || sy >= MAX_LOCALS {
                            return err("slot lokal luar batas");
                        }
                        let x = self.frames[fi].locals[sx] as i32;
                        let y = self.frames[fi].locals[sy] as u32;
                        let r = (x as u32).wrapping_add(y >> sh) as i32;
                        self.frames[fi].locals[sx] = i64::from(r);
                    }
                    op::TRYENTER => {
                        let target = u32::from_le_bytes(read4(&code, pc)?) as usize;
                        pc += 4;
                        if self.handlers.len() >= MAX_HANDLERS {
                            return err("try/catch bersarang terlalu dalam");
                        }
                        self.handlers.push(Handler {
                            ssp: self.stack.len(),
                            snf: self.frames.len(),
                            smeth: mid,
                            spc: target,
                        });
                    }
                    op::TRYLEAVE => {
                        if !self.handlers.is_empty() {
                            self.handlers.pop();
                        }
                    }
                    op::THROW => {
                        let value = self.pop()?;
                        let Some(handler) = self.handlers.pop() else {
                            return err("exception tidak tertangkap");
                        };
                        self.stack.truncate(handler.ssp);
                        self.frames.truncate(handler.snf);
                        let last = self.frames.len() - 1;
                        self.frames[last].mid = handler.smeth;
                        self.frames[last].pc = handler.spc;
                        self.push(value)?;
                        continue 'reload;
                    }
                    op::BOUNDS_CHECK => return err("operasi tidak dikenal"),
                    op::PRINTTBL => {
                        let handle = self.pop()?;
                        let heap = self.shared.heap.lock().unwrap();
                        let base =
                            self.array_base(&heap, handle, "Console.printtable: array tidak valid")?;
                        let len = heap[base].max(0) as usize;
                        let mut out = String::new();
                        for i in 0..len {
                            let v = heap
                                .get(base + 1 + i)
                                .copied()
                                .unwrap_or(0);
                            out.push_str(&format!("{i}: {v}\n"));
                        }
                        drop(heap);
                        self.emit(out.as_bytes());
                    }
                    /// `some(x)` — tandai nilai di tumpukan sebagai Some (hanya pass-through).
                    op::SOME => {
                        // Nilai sudah ada di tumpukan; SOME hanya menandainya.
                        // Tidak perlu operasi tambahan.
                    }
                    /// `none` — dorong sentinel None (i64::MIN).
                    op::NONE => {
                        self.push(i64::MIN)?;
                    }
                    /// `expr.unwrap()` — ambil nilai dari Option, panic jika None.
                    op::UNWRAP => {
                        let v = self.pop()?;
                        if v == i64::MIN {
                            return err("unwrap pada None");
                        }
                        self.push(v)?;
                    }
                    other => {
                        let _ = other;
                        return Err(VmError("operasi tidak dikenal".to_string()));
                    }
                }
            }
        }
    }

    fn pool_text(&self, index: usize) -> Vec<u8> {
        self.shared
            .prog
            .const_pool
            .get(index)
            .cloned()
            .unwrap_or_default()
    }

    fn call(&mut self, cm: usize, cn: usize) -> Result<(), VmError> {
        if cm >= self.shared.prog.methods.len() {
            return err("metode luar batas");
        }
        let (nparams, nlocals) = {
            let m = &self.shared.prog.methods[cm];
            (usize::from(m.nparams), usize::from(m.nlocals))
        };
        if cn != nparams {
            return err("jumlah argumen argumen tidak cocok");
        }
        if self.frames.len() >= MAX_FRAMES {
            return err("call stack meluap");
        }
        if nlocals >= MAX_LOCALS {
            return err("terlalu banyak local");
        }
        let base = self
            .stack
            .len()
            .checked_sub(cn)
            .ok_or_else(|| VmError("stack korup".into()))?;
        let mut locals = vec![0i64; MAX_LOCALS];
        locals[..cn].copy_from_slice(&self.stack[base..base + cn]);
        self.stack.truncate(base);
        self.frames.push(Frame {
            mid: cm,
            pc: 0,
            retbase: base,
            line: 0,
            file: None,
            locals,
        });
        Ok(())
    }

    fn call_indirect(&mut self, cm: usize, cn: usize, closure: i64) -> Result<(), VmError> {
        if self.frames.len() >= MAX_FRAMES {
            return err("call stack meluap");
        }
        if usize::from(self.shared.prog.methods[cm].nlocals) >= MAX_LOCALS {
            return err("terlalu banyak local (lambda)");
        }
        let base = self
            .stack
            .len()
            .checked_sub(cn)
            .ok_or_else(|| VmError("stack korup (CALLIND args)".into()))?;
        let mut locals = vec![0i64; MAX_LOCALS];
        locals[0] = closure;
        locals[1..=cn].copy_from_slice(&self.stack[base..base + cn]);
        self.stack.truncate(base);
        self.frames.push(Frame {
            mid: cm,
            pc: 0,
            retbase: base,
            line: 0,
            file: None,
            locals,
        });
        Ok(())
    }

    // ── builtins ──────────────────────────────────────────────────────

    fn spawn_thread(&self, closure: i64) -> Result<i64, VmError> {
        let cm = {
            let heap = self.shared.heap.lock().unwrap();
            let base =
                self.array_base(&heap, closure, "thread: badan bukan lambda tanpa parameter")?;
            let cm = heap[base];
            let nuser = heap[base + 2];
            if cm < 0
                || cm as usize >= self.shared.prog.methods.len()
                || self.shared.prog.methods[cm as usize].nparams != 1
                || nuser != 0
            {
                return err("thread: badan bukan lambda tanpa parameter");
            }
            cm as usize
        };
        let slot = Arc::new((Mutex::new(ThreadRec::default()), Condvar::new()));
        let handle = self.shared.next.fetch_add(1, Ordering::SeqCst);
        self.shared
            .threads
            .lock()
            .unwrap()
            .insert(handle, Arc::clone(&slot));
        let id = self.shared.next.fetch_add(1, Ordering::SeqCst);
        let shared = Arc::clone(&self.shared);
        let slot2 = Arc::clone(&slot);
        let spawned = std::thread::Builder::new().spawn(move || {
            let mut vm = Vm::with_shared(shared, id, Output::Stdout);
            let result = vm.run_closure(cm, closure);
            let ret = match result {
                Ok(v) => v,
                Err(e) => {
                    eprint!("{}", vm.report(&e));
                    std::process::exit(1);
                }
            };
            let (lock, cv) = &*slot2;
            let mut state = lock.lock().unwrap();
            state.ret = ret;
            state.done = true;
            cv.notify_all();
        });
        if spawned.is_err() {
            self.shared.threads.lock().unwrap().remove(&handle);
            return Ok(0);
        }
        Ok(handle)
    }

    fn thread_join(&self, handle: i64) -> i64 {
        let slot = self.shared.threads.lock().unwrap().get(&handle).cloned();
        let Some(slot) = slot else { return 0 };
        let (lock, cv) = &*slot;
        let mut state = lock.lock().unwrap();
        while !state.done {
            state = cv.wait(state).unwrap();
        }
        state.ret
    }

    fn net(&mut self, bi: u16, code: &[u8], pc: &mut usize) -> Result<(), VmError> {
        match bi {
            0 => {
                let kind = self.pop()? as i32;
                let domain = self.pop()? as i32;
                self.push(os::sys_socket(domain, kind))?;
            }
            1 => {
                let port = self.pop()?;
                let ip = self.pop()?;
                let fd = self.pop()? as i32;
                self.push(os::sys_connect(fd, ip, port))?;
            }
            2 => {
                let fd = self.pop()? as i32;
                let mut byte = [0u8; 1];
                let n = os::sys_read(fd, &mut byte);
                if n < 0 {
                    return err("Net.rdb: read gagal");
                }
                self.push(if n == 0 { -1 } else { i64::from(byte[0]) })?;
            }
            3 => {
                let value = self.pop()?;
                let fd = self.pop()? as i32;
                let byte = [(value & 0xff) as u8];
                let n = os::write_all(fd, &byte);
                self.push(if n == 1 {
                    0
                } else if n < 0 {
                    n
                } else {
                    -1
                })?;
            }
            4 => {
                let fd = self.pop()? as i32;
                self.push(os::sys_close(fd))?;
            }
            5 | 6 => {
                let index = usize::from(read2(code, *pc)?);
                *pc += 2;
                let text = self.pool_text(index);
                if bi == 5 {
                    let handle = self.mk_packed(&text)?;
                    self.push(handle)?;
                } else {
                    self.push(os::sys_open(&text, 0, 0))?;
                }
            }
            7 | 33 => {
                // recvb(fd, buf) / recv1(fd, buf): unpacked byte slots.
                let handle = self.pop()?;
                let fd = self.pop()? as i32;
                let mut buf = vec![0u8; 4096];
                let cap = {
                    let heap = self.shared.heap.lock().unwrap();
                    let base = self.array_base(&heap, handle, "Net.recvb: buffer tidak valid")?;
                    let len = heap[base].max(0) as usize;
                    if bi == 33 {
                        len.min(4000)
                    } else {
                        len
                    }
                };
                buf.truncate(cap);
                let n = os::sys_read(fd, &mut buf);
                if n < 0 {
                    self.push(if bi == 33 { n } else { -1 })?;
                } else {
                    let mut heap = self.shared.heap.lock().unwrap();
                    let base = self.array_base(&heap, handle, "Net.recvb: buffer tidak valid")?;
                    for (i, byte) in buf.iter().take(n as usize).enumerate() {
                        heap[base + 1 + i] = i64::from(*byte);
                    }
                    drop(heap);
                    self.push(n)?;
                }
            }
            8 | 43 => {
                // sendb(fd, buf): unpacked (8) or packed (43).
                let handle = self.pop()?;
                let fd = self.pop()? as i32;
                let bytes = if bi == 8 {
                    self.unpacked_bytes(handle, usize::MAX, "Net.sendb: buffer tidak valid")?
                } else {
                    self.packed_bytes(handle, "Net.sendb: buffer tidak valid")?
                };
                let mut sent = 0usize;
                let mut result = 0i64;
                while sent < bytes.len() {
                    let want = (bytes.len() - sent).min(4096);
                    let n = os::sys_send(fd, &bytes[sent..sent + want]);
                    if n <= 0 {
                        result = if n < 0 { n } else { -1 };
                        break;
                    }
                    sent += n as usize;
                }
                self.push(if result < 0 { -1 } else { 0 })?;
            }
            9 => {
                let port = self.pop()?;
                let ip = self.pop()?;
                let fd = self.pop()? as i32;
                self.push(os::sys_bind(fd, ip, port))?;
            }
            10 => {
                let handle = self.pop()?;
                let port = self.pop()?;
                let ip = self.pop()?;
                let fd = self.pop()? as i32;
                let bytes = self.unpacked_bytes(handle, 1200, "Net.sendto: buffer tidak valid")?;
                self.push(os::sys_sendto(fd, ip, port, &bytes))?;
            }
            11 => {
                // recvfrom(fd, buf, from): unpacked.
                let from = self.pop()?;
                let buf = self.pop()?;
                let fd = self.pop()? as i32;
                let cap = {
                    let heap = self.shared.heap.lock().unwrap();
                    let base = self.array_base(&heap, buf, "Net.sendto: buffer tidak valid")?;
                    heap[base].max(0) as usize
                };
                let mut tmp = vec![0u8; 1200.min(cap.max(1))];
                let (n, ip, port) = os::sys_recvfrom(fd, &mut tmp);
                if n < 0 {
                    self.push(n)?;
                } else {
                    let mut heap = self.shared.heap.lock().unwrap();
                    let b = self.array_base(&heap, buf, "Net.sendto: buffer tidak valid")?;
                    for (i, byte) in tmp.iter().take(n as usize).enumerate() {
                        heap[b + 1 + i] = i64::from(*byte);
                    }
                    let f = self.array_base(&heap, from, "Net.sendto: buffer tidak valid")?;
                    heap[f + 1] = ip;
                    heap[f + 2] = port;
                    drop(heap);
                    self.push(n)?;
                }
            }
            12 => {
                let how = self.pop()? as i32;
                let fd = self.pop()? as i32;
                self.push(os::sys_shutdown(fd, how))?;
            }
            13 => {
                let _mode = self.pop()?;
                let flags = self.pop()? as i32;
                let path = self.pop()?;
                let bytes = self.unpacked_bytes(path, 4000, "Net.openb: path tidak valid")?;
                self.push(os::sys_open(&bytes, flags, _mode as i32))?;
            }
            14 => {
                let path = self.pop()?;
                let bytes = self.unpacked_bytes(path, 4000, "Net.mkdirb: path tidak valid")?;
                self.push(os::sys_mkdir(&bytes))?;
            }
            15 => {
                let path = self.pop()?;
                let bytes = self.unpacked_bytes(path, 4000, "Net.unlinkb: path tidak valid")?;
                self.push(os::sys_unlink(&bytes))?;
            }
            16 => {
                let new = self.pop()?;
                let old = self.pop()?;
                let new = self.unpacked_bytes(new, 4000, "Net.renameb: path tidak valid")?;
                let old = self.unpacked_bytes(old, 4000, "Net.renameb: path tidak valid")?;
                self.push(os::sys_rename(&old, &new))?;
            }
            17 => {
                let whence = self.pop()? as i32;
                let off = self.pop()?;
                let fd = self.pop()? as i32;
                self.push(os::sys_lseek(fd, off, whence))?;
            }
            18 => self.push(os::sys_time())?,
            19 => self.push(os::sys_mono())?,
            20 => {
                let ms = self.pop()?;
                self.push(os::sys_sleep(ms))?;
            }
            21 => {
                let code = self.pop()? as i32;
                std::process::exit(code);
            }
            22 => {
                let b = self.pop()?;
                let a = self.pop()?;
                let mut bytes = self.packed_bytes(a, "Net.cat: string/buffer tidak valid")?;
                bytes.extend(self.packed_bytes(b, "Net.cat: string/buffer tidak valid")?);
                let handle = self.mk_packed(&bytes)?;
                self.push(handle)?;
            }
            23 | 24 => {
                let b = self.pop()?;
                let a = self.pop()?;
                let (ab, bb) = {
                    let heap = self.shared.heap.lock().unwrap();
                    let ab = self.array_base(&heap, a, "Net.sequal/sne: string tidak valid")?;
                    let bb = self.array_base(&heap, b, "Net.sequal/sne: string tidak valid")?;
                    (ab, bb)
                };
                let heap = self.shared.heap.lock().unwrap();
                let mut eq = heap[ab] == heap[bb];
                let mut i = 0;
                while eq && i < heap[ab] {
                    if getb(&heap, ab, i as usize) != getb(&heap, bb, i as usize) {
                        eq = false;
                    }
                    i += 1;
                }
                drop(heap);
                self.push(i64::from(if bi == 24 { !eq } else { eq }))?;
            }
            25 => {
                let backlog = self.pop()? as i32;
                let fd = self.pop()? as i32;
                self.push(os::sys_listen(fd, backlog))?;
            }
            26 => {
                let fd = self.pop()? as i32;
                self.push(os::sys_accept(fd))?;
            }
            27 => {
                let value = self.pop()? as i32;
                let opt = self.pop()? as i32;
                let level = self.pop()? as i32;
                let fd = self.pop()? as i32;
                self.push(os::sys_setsockopt(fd, level, opt, value))?;
            }
            28 => {
                let used = self.shared.heap.lock().unwrap().len() as i64;
                let mark = used - self.arena_base as i64;
                self.push(mark)?;
            }
            29 => {
                let mut mark = self.pop()?;
                if mark < 0 {
                    mark = 0;
                }
                let mut heap = self.shared.heap.lock().unwrap();
                let base = self.arena_base as i64;
                let used = heap.len() as i64 - base;
                if mark > used {
                    mark = used;
                }
                heap.truncate((base + mark) as usize);
                drop(heap);
                self.push(0)?;
            }
            30 => self.push(self.shared.argv.len() as i64)?,
            31 => {
                let i = self.pop()?;
                let text = if i >= 0 {
                    self.shared
                        .argv
                        .get(i as usize)
                        .cloned()
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                let handle = self.mk_packed(&text)?;
                self.push(handle)?;
            }
            32 => {
                let name = self.pop()?;
                let bytes = self.unpacked_bytes(name, 4000, "Net.getenv: nama tidak valid")?;
                let key = String::from_utf8_lossy(&bytes).into_owned();
                let value = std::env::var_os(&key)
                    .map(|v| v.to_string_lossy().into_owned().into_bytes())
                    .unwrap_or_default();
                let handle = self.mk_packed(&value)?;
                self.push(handle)?;
            }
            34 => {
                let fd = self.pop()? as i32;
                self.push(os::sys_setnonblock(fd))?;
            }
            35 => {
                let key = {
                    let _guard = self.shared.stdin.lock().unwrap();
                    os::sys_key()
                };
                self.push(key)?;
            }
            36 => {
                let on = self.pop()?;
                let cmd = if on != 0 {
                    "stty raw -echo 2>/dev/null"
                } else {
                    "stty sane 2>/dev/null"
                };
                let _ = std::process::Command::new("sh").arg("-c").arg(cmd).status();
                self.push(0)?;
            }
            37 => {
                let fd = self.pop()? as i32;
                self.push(os::sys_localport(fd))?;
            }
            38 => {
                let ms = self.pop()?;
                let fd = self.pop()? as i32;
                self.push(os::sys_timeout(fd, ms))?;
            }
            39 => {
                let ms = self.pop()? as i32;
                let revents = self.pop()?;
                let fds = self.pop()?;
                let list = self.unpacked_bytes(fds, usize::MAX, "Net.pollfd: fds tidak valid")?;
                let fds: Vec<i32> = list.iter().map(|b| i32::from(*b)).collect();
                let mut rev = vec![0i64; fds.len()];
                let count = os::sys_poll(&fds, &mut rev, ms);
                let mut heap = self.shared.heap.lock().unwrap();
                let base = self.array_base(&heap, revents, "Net.pollfd: revents tidak valid")?;
                for (i, v) in rev.iter().enumerate() {
                    heap[base + 1 + i] = *v;
                }
                drop(heap);
                self.push(count)?;
            }
            40 => {
                let src = self.pop()?;
                let len = {
                    let heap = self.shared.heap.lock().unwrap();
                    let base =
                        self.array_base(&heap, src, "Net.mkstr: sumber bukan array valid")?;
                    heap[base].max(0) as usize
                };
                let mut bytes = Vec::with_capacity(len);
                {
                    let heap = self.shared.heap.lock().unwrap();
                    let base =
                        self.array_base(&heap, src, "Net.mkstr: sumber bukan array valid")?;
                    for i in 0..len {
                        let b = heap[base + 1 + i];
                        if !(0..=255).contains(&b) {
                            return Err(VmError(format!("Net.mkstr: byte di luar 0..255 ({b})")));
                        }
                        bytes.push(b as u8);
                    }
                }
                let handle = self.mk_packed(&bytes)?;
                self.push(handle)?;
            }
            41 => {
                let src = self.pop()?;
                let bytes = self.packed_bytes(src, "Net.strbytes: sumber bukan string valid")?;
                let handle = self.mk_unpacked(&bytes)?;
                self.push(handle)?;
            }
            42 | 44 => {
                // recv4 / recv1 packed.
                let handle = self.pop()?;
                let fd = self.pop()? as i32;
                let cap = {
                    let heap = self.shared.heap.lock().unwrap();
                    let base = self.array_base(&heap, handle, "Net.recv1: buffer tidak valid")?;
                    let len = heap[base].max(0) as usize;
                    if bi == 44 {
                        len.min(4000)
                    } else {
                        len
                    }
                };
                let mut tmp = vec![0u8; cap.max(1)];
                let n = os::sys_read(fd, &mut tmp[..cap]);
                if n < 0 {
                    self.push(if bi == 44 { -os::errno() as i64 } else { -1 })?;
                } else {
                    let mut heap = self.shared.heap.lock().unwrap();
                    let base = self.array_base(&heap, handle, "Net.recv1: buffer tidak valid")?;
                    for (i, byte) in tmp.iter().take(n as usize).enumerate() {
                        setb(&mut heap, base, i, i64::from(*byte));
                    }
                    drop(heap);
                    self.push(n)?;
                }
            }
            45 => {
                let handle = self.pop()?;
                let port = self.pop()?;
                let ip = self.pop()?;
                let fd = self.pop()? as i32;
                let bytes = self.packed_bytes(handle, "Net.sendto: buffer tidak valid")?;
                let bytes = &bytes[..bytes.len().min(1200)];
                self.push(os::sys_sendto(fd, ip, port, bytes))?;
            }
            46 => {
                let from = self.pop()?;
                let buf = self.pop()?;
                let fd = self.pop()? as i32;
                {
                    let heap = self.shared.heap.lock().unwrap();
                    self.array_base(&heap, from, "Net.recvfrom: array dari alamat tidak valid")?;
                    self.array_base(&heap, buf, "Net.recvfrom: buffer tidak valid")?;
                }
                let mut tmp = vec![0u8; 1200];
                let (n, ip, port) = os::sys_recvfrom(fd, &mut tmp);
                if n < 0 {
                    self.push(n)?;
                } else {
                    let mut heap = self.shared.heap.lock().unwrap();
                    let b = self.array_base(&heap, buf, "Net.recvfrom: buffer tidak valid")?;
                    for (i, byte) in tmp.iter().take(n as usize).enumerate() {
                        setb(&mut heap, b, i, i64::from(*byte));
                    }
                    let f = self.array_base(
                        &heap,
                        from,
                        "Net.recvfrom: array dari alamat tidak valid",
                    )?;
                    heap[f + 1] = ip;
                    heap[f + 2] = port;
                    drop(heap);
                    self.push(n)?;
                }
            }
            47 => {
                let closure = self.pop()?;
                let handle = self.spawn_thread(closure)?;
                self.push(handle)?;
            }
            48 => {
                let handle = self.pop()?;
                self.push(self.thread_join(handle))?;
            }
            49 => {
                let handle = self.pop()?;
                let done = {
                    let slot = self.shared.threads.lock().unwrap().get(&handle).cloned();
                    match slot {
                        Some(slot) => slot.0.lock().unwrap().done,
                        None => true,
                    }
                };
                self.push(i64::from(!done))?;
            }
            50 => {
                let handle = self.pop()?;
                let ret = {
                    let slot = self.shared.threads.lock().unwrap().get(&handle).cloned();
                    match slot {
                        Some(slot) => {
                            let state = slot.0.lock().unwrap();
                            if state.done {
                                state.ret
                            } else {
                                0
                            }
                        }
                        None => 0,
                    }
                };
                self.push(ret)?;
            }
            51 => self.push(self.id)?,
            52 => {
                std::thread::yield_now();
                self.push(0)?;
            }
            53 => {
                let cap = self.pop()?.max(1) as usize;
                let handle = self.shared.next.fetch_add(1, Ordering::SeqCst);
                self.shared.chans.lock().unwrap().insert(
                    handle,
                    Arc::new(Chan {
                        state: Mutex::new(ChanState {
                            buf: std::collections::VecDeque::with_capacity(cap),
                            cap,
                            closed: false,
                        }),
                        not_empty: Condvar::new(),
                        not_full: Condvar::new(),
                    }),
                );
                self.push(handle)?;
            }
            54 | 59 => {
                let value = self.pop()?;
                let handle = self.pop()?;
                let chan = self.shared.chans.lock().unwrap().get(&handle).cloned();
                let result = match chan {
                    Some(chan) => {
                        let mut state = chan.state.lock().unwrap();
                        while state.buf.len() == state.cap && !state.closed {
                            state = chan.not_full.wait(state).unwrap();
                        }
                        if state.closed {
                            -1
                        } else {
                            state.buf.push_back(value);
                            chan.not_empty.notify_one();
                            0
                        }
                    }
                    None => -1,
                };
                self.push(result)?;
            }
            55 | 58 => {
                let handle = self.pop()?;
                let chan = self.shared.chans.lock().unwrap().get(&handle).cloned();
                let value = match chan {
                    Some(chan) => {
                        let mut state = chan.state.lock().unwrap();
                        while state.buf.is_empty() && !state.closed {
                            state = chan.not_empty.wait(state).unwrap();
                        }
                        match state.buf.pop_front() {
                            Some(v) => {
                                chan.not_full.notify_one();
                                v
                            }
                            None => 0,
                        }
                    }
                    None => 0,
                };
                self.push(value)?;
            }
            56 => {
                let handle = self.pop()?;
                let chan = self.shared.chans.lock().unwrap().get(&handle).cloned();
                let r = match chan {
                    Some(chan) => {
                        let mut state = chan.state.lock().unwrap();
                        state.closed = true;
                        chan.not_empty.notify_all();
                        chan.not_full.notify_all();
                        0
                    }
                    None => -1,
                };
                self.push(r)?;
            }
            57 => {
                let handle = self.pop()?;
                let chan = self.shared.chans.lock().unwrap().get(&handle).cloned();
                let n = match chan {
                    Some(chan) => chan.state.lock().unwrap().buf.len() as i64,
                    None => 0,
                };
                self.push(n)?;
            }
            60 => {
                let handle = self.shared.next.fetch_add(1, Ordering::SeqCst);
                self.shared.mutexes.lock().unwrap().insert(
                    handle,
                    Arc::new(PMutex {
                        locked: Mutex::new(false),
                        cv: Condvar::new(),
                    }),
                );
                self.push(handle)?;
            }
            61 => {
                let handle = self.pop()?;
                let m = self.shared.mutexes.lock().unwrap().get(&handle).cloned();
                match m {
                    Some(m) => {
                        let mut locked = m.locked.lock().unwrap();
                        while *locked {
                            locked = m.cv.wait(locked).unwrap();
                        }
                        *locked = true;
                        drop(locked);
                        self.push(0)?;
                    }
                    None => self.push(-1)?,
                }
            }
            62 => {
                let handle = self.pop()?;
                let m = self.shared.mutexes.lock().unwrap().get(&handle).cloned();
                match m {
                    Some(m) => {
                        *m.locked.lock().unwrap() = false;
                        m.cv.notify_one();
                        self.push(0)?;
                    }
                    None => self.push(-1)?,
                }
            }
            63 => {
                let handle = self.pop()?;
                let chan = self.shared.chans.lock().unwrap().get(&handle).cloned();
                let closed = match chan {
                    Some(chan) => chan.state.lock().unwrap().closed,
                    None => false,
                };
                self.push(i64::from(closed))?;
            }
            64 => {
                let handle = self.pop()?;
                let m = self.shared.mutexes.lock().unwrap().get(&handle).cloned();
                let got = match m {
                    Some(m) => {
                        let mut locked = m.locked.lock().unwrap();
                        if *locked {
                            false
                        } else {
                            *locked = true;
                            true
                        }
                    }
                    None => false,
                };
                self.push(i64::from(got))?;
            }
            65 | 66 => {
                let ok = self.pop()?;
                let handle = self.pop()?;
                let chan = self.shared.chans.lock().unwrap().get(&handle).cloned();
                let (value, got) = match chan {
                    Some(chan) => {
                        let mut state = chan.state.lock().unwrap();
                        while state.buf.is_empty() && !state.closed {
                            state = chan.not_empty.wait(state).unwrap();
                        }
                        match state.buf.pop_front() {
                            Some(v) => {
                                chan.not_full.notify_one();
                                (v, 1)
                            }
                            None => (0, 0),
                        }
                    }
                    None => (0, 0),
                };
                {
                    let mut heap = self.shared.heap.lock().unwrap();
                    let base = self.array_base(&heap, ok, "chanrecvok: ok array tidak valid")?;
                    heap[base + 1] = got;
                }
                self.push(value)?;
            }
            other => {
                if !self.net_gfx(other)? {
                    return Err(VmError(format!(
                        "Net builtin {other} belum diporting ke Rust"
                    )));
                }
            }
        }
        Ok(())
    }

    // ── native extension builtins (`vm/vm_ops_gfx.inc`) ───────────────

    fn heap_len(&self, handle: i64, what: &str) -> Result<usize, VmError> {
        let heap = self.shared.heap.lock().unwrap();
        let base = self.array_base(&heap, handle, what)?;
        Ok(heap[base].max(0) as usize)
    }

    /// Handles the `Net.*` extension builtins that are pure OS calls.
    ///
    /// Returns `Ok(false)` when `bi` is not implemented here.
    fn net_gfx(&mut self, bi: u16) -> Result<bool, VmError> {
        match bi {
            90 => {
                let handle = self.pop()?;
                let rate = self.pop()? as i32;
                let channels = self.pop()? as i32;
                let pcm = {
                    let heap = self.shared.heap.lock().unwrap();
                    let base =
                        self.array_base(&heap, handle, "Net.audioCreateBuffer: buffer tidak valid")?;
                    let n = heap[base].max(0) as usize;
                    (0..n).map(|i| heap[base + 1 + i]).collect::<Vec<_>>()
                };
                self.push(i64::from(audio::create_buffer(channels, rate, &pcm)))?;
            }
            91 => {
                let r#loop = self.pop()? != 0;
                let pitch = f32::from_bits(self.pop()? as u32);
                let volume = f32::from_bits(self.pop()? as u32);
                let buffer = self.pop()? as i32;
                self.push(i64::from(audio::play(buffer, volume, pitch, r#loop)))?;
            }
            92 => {
                let id = self.pop()? as i32;
                audio::stop(id);
                self.push(0)?;
            }
            93 => {
                let fz = f32::from_bits(self.pop()? as u32);
                let fy = f32::from_bits(self.pop()? as u32);
                let fx = f32::from_bits(self.pop()? as u32);
                let z = f32::from_bits(self.pop()? as u32);
                let y = f32::from_bits(self.pop()? as u32);
                let x = f32::from_bits(self.pop()? as u32);
                audio::set_listener(x, y, z, fx, fy, fz);
                self.push(0)?;
            }
            94 => {
                let z = f32::from_bits(self.pop()? as u32);
                let y = f32::from_bits(self.pop()? as u32);
                let x = f32::from_bits(self.pop()? as u32);
                let id = self.pop()? as i32;
                audio::set_source_pos(id, x, y, z);
                self.push(0)?;
            }
            95 => {
                let backend = self.pop()? as i32;
                self.push(i64::from(audio::init(backend)))?;
            }
            96 => {
                audio::shutdown();
                self.push(0)?;
            }
            100 => {
                let ts = self.pop()?;
                let y = f32::from_bits(self.pop()? as u32);
                let x = f32::from_bits(self.pop()? as u32);
                let pointer = self.pop()?;
                let action = self.pop()?;
                gfx::input_push(gfx::InputEvent {
                    kind: gfx::INPUT_TOUCH,
                    action,
                    a: pointer,
                    x,
                    y,
                    ts,
                    ..gfx::InputEvent::default()
                });
                self.push(0)?;
            }
            101 => {
                let action = self.pop()?;
                let key = self.pop()?;
                gfx::input_push(gfx::InputEvent {
                    kind: gfx::INPUT_KEY,
                    action,
                    a: key,
                    ..gfx::InputEvent::default()
                });
                self.push(0)?;
            }
            102 => {
                let value = f32::from_bits(self.pop()? as u32);
                let button = self.pop()?;
                let device = self.pop()?;
                gfx::input_push(gfx::InputEvent {
                    kind: gfx::INPUT_GAMEPAD,
                    a: device,
                    b: button,
                    z: value,
                    ..gfx::InputEvent::default()
                });
                self.push(0)?;
            }
            110 => {
                let handle = self.pop()?;
                let path = self.packed_bytes(handle, "Net.assetOpen: path tidak valid")?;
                self.push(i64::from(gfx::asset_open(&path)))?;
            }
            111 => {
                let len = self.pop()? as i32;
                let handle = self.pop()?;
                let fd = self.pop()? as i32;
                let cap = self.heap_len(handle, "Net.assetRead: buffer tidak valid")?;
                let mut buf = vec![0i64; cap];
                let n = gfx::asset_read(fd, &mut buf, len);
                if n > 0 {
                    let mut heap = self.shared.heap.lock().unwrap();
                    let base = self.array_base(&heap, handle, "Net.assetRead: buffer tidak valid")?;
                    for (i, byte) in buf.iter().take(n as usize).enumerate() {
                        heap[base + 1 + i] = *byte;
                    }
                }
                self.push(i64::from(n))?;
            }
            112 => {
                let fd = self.pop()? as i32;
                gfx::asset_close(fd);
                self.push(0)?;
            }
            113 => {
                let handle = self.pop()?;
                let path = self.packed_bytes(handle, "Net.assetSize: path tidak valid")?;
                self.push(gfx::asset_size(&path))?;
            }
            120 => {
                let port = self.pop()? as i32;
                let handle = self.pop()?;
                let host = self.packed_bytes(handle, "Net.socketOpen: host tidak valid")?;
                let host = &host[..host.len().min(256)];
                self.push(i64::from(gfx::socket_open(host, port)))?;
            }
            121 => {
                let len = self.pop()? as i32;
                let handle = self.pop()?;
                let fd = self.pop()? as i32;
                let cap = self.heap_len(handle, "Net.socketRead: buffer tidak valid")?;
                let mut buf = vec![0i64; cap];
                let n = gfx::socket_read(fd, &mut buf, len);
                if n > 0 {
                    let mut heap = self.shared.heap.lock().unwrap();
                    let base =
                        self.array_base(&heap, handle, "Net.socketRead: buffer tidak valid")?;
                    for (i, byte) in buf.iter().take(n as usize).enumerate() {
                        heap[base + 1 + i] = *byte;
                    }
                }
                self.push(i64::from(n))?;
            }
            122 => {
                let len = self.pop()? as i32;
                let handle = self.pop()?;
                let fd = self.pop()? as i32;
                // The C code reads raw 64-bit slots and keeps the low byte.
                let raw = {
                    let heap = self.shared.heap.lock().unwrap();
                    let base =
                        self.array_base(&heap, handle, "Net.socketWrite: buffer tidak valid")?;
                    let n = (len.max(0) as usize)
                        .min(heap[base].max(0) as usize)
                        .min(heap.len() - base - 1);
                    (0..n).map(|i| heap[base + 1 + i]).collect::<Vec<_>>()
                };
                self.push(i64::from(gfx::socket_write(fd, &raw, len)))?;
            }
            123 => {
                let fd = self.pop()? as i32;
                gfx::socket_close(fd);
                self.push(0)?;
            }
            124 => {
                self.push(gfx::caps())?;
            }
            80 => {
                let hh = self.pop()? as i32;
                let ww = self.pop()? as i32;
                let surface = self.pop()?;
                let r = vk::init(surface, ww, hh);
                self.push(if r == 0 { 1 } else { i64::from(r) })?;
            }
            81 => {
                let layout = self.pop()? as i32;
                let fh = self.pop()?;
                let vh = self.pop()?;
                let frag = self.packed_bytes(fh, "Net.vkCreatePipeline: frag tidak valid")?;
                let vert = self.packed_bytes(vh, "Net.vkCreatePipeline: vert tidak valid")?;
                self.push(i64::from(vk::create_pipeline(&vert, &frag, layout)))?;
            }
            82 => {
                let first_instance = self.pop()? as i32;
                let vertex_offset = self.pop()? as i32;
                let first_index = self.pop()? as i32;
                let instances = self.pop()? as i32;
                let count = self.pop()? as i32;
                let ib = self.pop()? as i32;
                let vb = self.pop()? as i32;
                let p = self.pop()? as i32;
                self.push(i64::from(vk::draw_indexed(
                    p,
                    vb,
                    ib,
                    count,
                    instances,
                    first_index,
                    vertex_offset,
                    first_instance,
                )))?;
            }
            83 => {
                let dh = self.pop()?;
                let count = self.pop()? as i32;
                let kind = self.pop()? as i32;
                let data = self.array_values(dh, "Net.vkCreateBuffer: buffer tidak valid")?;
                self.push(i64::from(vk::create_buffer(
                    kind,
                    count,
                    data.len() as i32,
                    &data,
                )))?;
            }
            84 => {
                let dh = self.pop()?;
                let off = self.pop()? as i32;
                let id = self.pop()? as i32;
                let data = self.array_values(dh, "Net.vkUpdateBuffer: buffer tidak valid")?;
                self.push(i64::from(vk::update_buffer(
                    id,
                    off,
                    data.len() as i32,
                    &data,
                )))?;
            }
            85 => {
                let dh = self.pop()?;
                let fmt = self.pop()? as i32;
                let hh = self.pop()? as i32;
                let ww = self.pop()? as i32;
                let data = self.array_values(dh, "Net.vkCreateTexture: buffer tidak valid")?;
                self.push(i64::from(vk::create_texture(
                    ww,
                    hh,
                    fmt,
                    data.len() as i32,
                    &data,
                )))?;
            }
            86 => {
                let hh = self.pop()? as i32;
                let ww = self.pop()? as i32;
                let y = self.pop()? as i32;
                let x = self.pop()? as i32;
                vk::set_viewport(x, y, ww, hh);
                self.push(0)?;
            }
            87 => {
                self.push(i64::from(vk::present()))?;
            }
            88 => {
                let dh = self.pop()?;
                let count = self.pop()? as i32;
                let data = self.array_values(dh, "Net.vkCreateIndexBuffer: buffer tidak valid")?;
                self.push(i64::from(vk::create_index_buffer(
                    count,
                    data.len() as i32,
                    &data,
                )))?;
            }
            89 => {
                let rgba = self.pop()? as i32;
                vk::clear(rgba);
                self.push(0)?;
            }
            125 => {
                let hh = self.pop()? as i32;
                let ww = self.pop()? as i32;
                let surface = self.pop()?;
                let r = gl::init(surface, ww, hh);
                self.push(if r == 0 { 1 } else { i64::from(r) })?;
            }
            126 => {
                let hh = self.pop()? as i32;
                let ww = self.pop()? as i32;
                let y = self.pop()? as i32;
                let x = self.pop()? as i32;
                gl::set_viewport(x, y, ww, hh);
                self.push(0)?;
            }
            127 => {
                let fh = self.pop()?;
                let vh = self.pop()?;
                let frag = String::from_utf8_lossy(
                    &self.packed_bytes(fh, "Net.glCreateProgram: frag tidak valid")?,
                )
                .into_owned();
                let vert = String::from_utf8_lossy(
                    &self.packed_bytes(vh, "Net.glCreateProgram: vert tidak valid")?,
                )
                .into_owned();
                self.push(i64::from(gl::create_program(&vert, &frag)))?;
            }
            128 => {
                let dh = self.pop()?;
                let count = self.pop()? as i32;
                let kind = self.pop()? as i32;
                let data = self.array_values(dh, "Net.glCreateBuffer: buffer tidak valid")?;
                self.push(i64::from(gl::create_buffer(
                    kind,
                    count,
                    data.len() as i32,
                    &data,
                )))?;
            }
            129 => {
                let dh = self.pop()?;
                let off = self.pop()? as i32;
                let id = self.pop()? as i32;
                let data = self.array_values(dh, "Net.glUpdateBuffer: buffer tidak valid")?;
                self.push(i64::from(gl::update_buffer(
                    id,
                    off,
                    data.len() as i32,
                    &data,
                )))?;
            }
            130 => {
                let dh = self.pop()?;
                let count = self.pop()? as i32;
                let data = self.array_values(dh, "Net.glCreateIndexBuffer: buffer tidak valid")?;
                self.push(i64::from(gl::create_index_buffer(
                    count,
                    data.len() as i32,
                    &data,
                )))?;
            }
            131 => {
                let dh = self.pop()?;
                let fmt = self.pop()? as i32;
                let hh = self.pop()? as i32;
                let ww = self.pop()? as i32;
                let data = self.array_values(dh, "Net.glCreateTexture: buffer tidak valid")?;
                self.push(i64::from(gl::create_texture(
                    ww,
                    hh,
                    fmt,
                    data.len() as i32,
                    &data,
                )))?;
            }
            132 => {
                let id = self.pop()? as i32;
                gl::bind_texture(id);
                self.push(0)?;
            }
            133 => {
                let b = f32::from_bits(self.pop()? as u32);
                let r = f32::from_bits(self.pop()? as u32);
                let t = f32::from_bits(self.pop()? as u32);
                let l = f32::from_bits(self.pop()? as u32);
                gl::set_projection(l, t, r, b);
                self.push(0)?;
            }
            134 => {
                let inst = self.pop()? as i32;
                let count = self.pop()? as i32;
                let ib = self.pop()? as i32;
                let vb = self.pop()? as i32;
                let p = self.pop()? as i32;
                self.push(i64::from(gl::draw_indexed(p, vb, ib, count, inst)))?;
            }
            135 => {
                let rgba = self.pop()? as i32;
                gl::clear(rgba);
                self.push(0)?;
            }
            136 => {
                gl::present();
                self.push(0)?;
            }
            137 => {
                let oh = self.pop()?;
                let hh = self.pop()? as i32;
                let ww = self.pop()? as i32;
                let y = self.pop()? as i32;
                let x = self.pop()? as i32;
                let cap = self.array_values(oh, "Net.glReadPixels: buffer tidak valid")?.len();
                let mut buf = vec![0i64; cap + 1];
                buf[0] = cap as i64;
                let n = gl::read_pixels(x, y, ww, hh, &mut buf);
                if n > 0 {
                    self.write_back(oh, &buf[1..], n as usize)?;
                }
                self.push(i64::from(n))?;
            }
            138 => {
                let oh = self.pop()?;
                let hh = self.pop()? as i32;
                let ww = self.pop()? as i32;
                let y = self.pop()? as i32;
                let x = self.pop()? as i32;
                let cap = self.array_values(oh, "Net.vkReadPixels: buffer tidak valid")?.len();
                let mut buf = vec![0i64; cap + 1];
                buf[0] = cap as i64;
                let n = vk::read_pixels(x, y, ww, hh, &mut buf);
                if n > 0 {
                    self.write_back(oh, &buf[1..], n as usize)?;
                }
                self.push(i64::from(n))?;
            }
            139 => {
                let b = f32::from_bits(self.pop()? as u32);
                let r = f32::from_bits(self.pop()? as u32);
                let t = f32::from_bits(self.pop()? as u32);
                let l = f32::from_bits(self.pop()? as u32);
                vk::set_projection(l, t, r, b);
                self.push(0)?;
            }
            140 => {
                vk::shutdown();
                self.push(0)?;
            }
            141 => {
                gl::shutdown();
                self.push(0)?;
            }
            142 => {
                self.push(i64::from(gl::size()))?;
            }
            144 => {
                let v = f32::from_bits(self.pop()? as u32);
                let nh = self.pop()?;
                let p = self.pop()? as i32;
                let name = self.packed_bytes(nh, "Net.glUniform1f: nama tidak valid")?;
                self.push(i64::from(gl::uniform1f_export(p, &name, v)))?;
            }
            145 => {
                let nn = self.pop()? as i32;
                let dh = self.pop()?;
                let off = self.pop()? as i32;
                let id = self.pop()? as i32;
                let data = self.array_values(dh, "Net.glUpdateBufferN: buffer tidak valid")?;
                self.push(i64::from(gl::update_buffer(id, off, nn, &data)))?;
            }
            146 => {
                let z = f32::from_bits(self.pop()? as u32);
                let y = f32::from_bits(self.pop()? as u32);
                let x = f32::from_bits(self.pop()? as u32);
                let nh = self.pop()?;
                let p = self.pop()? as i32;
                let name = self.packed_bytes(nh, "Net.glUniform3f: nama tidak valid")?;
                self.push(i64::from(gl::uniform3f_export(p, &name, x, y, z)))?;
            }
            147 => {
                let w = f32::from_bits(self.pop()? as u32);
                let z = f32::from_bits(self.pop()? as u32);
                let y = f32::from_bits(self.pop()? as u32);
                let x = f32::from_bits(self.pop()? as u32);
                let nh = self.pop()?;
                let p = self.pop()? as i32;
                let name = self.packed_bytes(nh, "Net.glUniform4f: nama tidak valid")?;
                self.push(i64::from(gl::uniform4f_export(p, &name, x, y, z, w)))?;
            }
            148 => {
                self.push(i64::from(gl::samples()))?;
            }
            149 => {
                let mode = self.pop()? as i32;
                self.push(i64::from(gl::set_aa(mode)))?;
            }
            150 => {
                self.push(i64::from(gl::fxaa()))?;
            }
            151 => {
                let off = self.pop()? as i32;
                let dh = self.pop()?;
                let fmt = self.pop()? as i32;
                let hh = self.pop()? as i32;
                let ww = self.pop()? as i32;
                let mut heap = self.shared.heap.lock().unwrap();
                let base = self.array_base(&heap, dh, "Net.glCreateTexture8: buffer tidak valid")?;
                let avail = heap[base].max(0) as usize;
                let room = (heap.len() - base - 1) * 8;
                let n = avail.min(room);
                // SAFETY: the payload bytes live in `heap[base + 1..]` and the
                // slice never exceeds the allocated block.
                let bytes = unsafe {
                    std::slice::from_raw_parts(heap.as_ptr().add(base + 1).cast::<u8>(), n)
                };
                let id = gl::create_texture8(ww, hh, fmt, n as i32, bytes, off);
                drop(heap);
                self.push(i64::from(id))?;
            }
            153 => {
                let pb = self.pop()? as i32;
                let pa = self.pop()? as i32;
                let po = self.pop()? as i32;
                let mut r = host::platform(po, pa, pb);
                if po == 2 {
                    let hz = if pa > 0 { pa as f32 } else { 0.0 };
                    let hr = gl::request_hz(hz);
                    if r < 0 {
                        r = hr;
                    }
                }
                self.push(i64::from(r))?;
            }
            154 => {
                let mh = self.pop()?;
                let nh = self.pop()?;
                let p = self.pop()? as i32;
                let name = self.packed_bytes(nh, "Net.glUniformMat4: nama tidak valid")?;
                let m = self.array_values(mh, "Net.glUniformMat4: matriks tidak valid")?;
                self.push(i64::from(gl::uniform_mat4(
                    p,
                    &name,
                    m.len() as i32,
                    &m,
                )))?;
            }
            155 => {
                let tex_id = self.pop()? as i32;
                let count = self.pop()? as i32;
                let ib = self.pop()? as i32;
                let vb = self.pop()? as i32;
                let p = self.pop()? as i32;
                self.push(i64::from(gl::draw_mesh3d(p, vb, ib, count, tex_id)))?;
            }
            156 => {
                let hh = self.pop()? as i32;
                let ww = self.pop()? as i32;
                self.push(i64::from(gl::create_fbo(ww, hh)))?;
            }
            157 => {
                let id = self.pop()? as i32;
                self.push(i64::from(gl::bind_fbo(id)))?;
            }
            158 => {
                let id = self.pop()? as i32;
                self.push(i64::from(gl::fbo_color_tex(id)))?;
            }
            159 => {
                let id = self.pop()? as i32;
                let unit = self.pop()? as i32;
                self.push(i64::from(gl::bind_tex_unit(unit, id)))?;
            }
            160 => {
                let unit = self.pop()? as i32;
                let nh = self.pop()?;
                let p = self.pop()? as i32;
                let name = self.packed_bytes(nh, "Net.glUniformSampler: nama tidak valid")?;
                self.push(i64::from(gl::uniform_sampler(p, &name, unit)))?;
            }
            161 => {
                let on = self.pop()? != 0;
                self.push(i64::from(gl::set_depth_test(on)))?;
            }
            162 => {
                let on = self.pop()? != 0;
                self.push(i64::from(gl::set_depth_mask(on)))?;
            }
            163 => {
                let on = self.pop()? != 0;
                self.push(i64::from(gl::set_blend(on)))?;
            }
            164 => {
                let hh = self.pop()? as i32;
                let ww = self.pop()? as i32;
                let y = self.pop()? as i32;
                let x = self.pop()? as i32;
                gl::set_viewport(x, y, ww, hh);
                self.push(0)?;
            }
            165 => {
                let uy = f32::from_bits(self.pop()? as u32);
                let ux = f32::from_bits(self.pop()? as u32);
                let nh = self.pop()?;
                let p = self.pop()? as i32;
                let name = self.packed_bytes(nh, "Net.glUniform2f: nama tidak valid")?;
                self.push(i64::from(gl::uniform2f_export(p, &name, ux, uy)))?;
            }
            166 => {
                let mag = self.pop()? as i32;
                let mn = self.pop()? as i32;
                let id = self.pop()? as i32;
                self.push(i64::from(gl::tex_params(id, mn, mag)))?;
            }
            167 => {
                let units = f32::from_bits(self.pop()? as u32);
                let factor = f32::from_bits(self.pop()? as u32);
                let on = self.pop()? != 0;
                self.push(i64::from(gl::set_polygon_offset(on, factor, units)))?;
            }
            168 => {
                let ff = self.pop()? != 0;
                let hh = self.pop()? as i32;
                let ww = self.pop()? as i32;
                let nn = self.pop()? as i32;
                self.push(i64::from(gl::create_fbo_mrt(nn, ww, hh, ff)))?;
            }
            169 => {
                let idx = self.pop()? as i32;
                let id = self.pop()? as i32;
                self.push(i64::from(gl::fbo_color_tex_n(id, idx)))?;
            }
            170 => {
                let hh = self.pop()? as i32;
                let ww = self.pop()? as i32;
                self.push(i64::from(gl::create_fbo_hdr(ww, hh)))?;
            }
            171 => {
                let mag = self.pop()? as i32;
                let mn = self.pop()? as i32;
                let id = self.pop()? as i32;
                self.push(i64::from(gl::tex_params(id, mn, mag)))?;
            }
            171 => {
                let mag = self.pop()? as i32;
                let mn = self.pop()? as i32;
                let id = self.pop()? as i32;
                self.push(i64::from(gl::tex_params(id, mn, mag)))?;
            }
            143 => {
                let handle = self.pop()?;
                let capacity = self.heap_len(handle, "Net.inputEvent: buffer tidak valid")?;
                match gfx::input_pop() {
                    Some(ev) if capacity >= 6 => {
                        let mut heap = self.shared.heap.lock().unwrap();
                        let base =
                            self.array_base(&heap, handle, "Net.inputEvent: buffer tidak valid")?;
                        heap[base + 1] = ev.kind;
                        heap[base + 2] = ev.action;
                        heap[base + 3] = ev.a;
                        heap[base + 4] = i64::from((ev.x * 1000.0) as i32 as i64);
                        heap[base + 5] = i64::from((ev.y * 1000.0) as i32 as i64);
                        heap[base + 6] = i64::from((ev.z * 1000.0) as i32 as i64);
                        drop(heap);
                        self.push(1)?;
                    }
                    _ => self.push(0)?,
                }
            }
            152 => {
                let len = self.pop()? as i32;
                let handle = self.pop()?;
                let fd = self.pop()? as i32;
                let cap = self.heap_len(handle, "Net.assetRead: buffer tidak valid")?;
                let mut bytes = vec![0u8; cap];
                let n = gfx::asset_read_packed(fd, &mut bytes, len);
                if n > 0 {
                    let mut heap = self.shared.heap.lock().unwrap();
                    let base = self.array_base(&heap, handle, "Net.assetRead: buffer tidak valid")?;
                    let room = (heap.len() - base - 1) * 8;
                    let take = (n as usize).min(room).min(bytes.len());
                    // SAFETY: the payload is a raw byte buffer after the
                    // length slot, exactly as `gfx_asset_read_packed` writes.
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            bytes.as_ptr(),
                            heap.as_mut_ptr().add(base + 1).cast::<u8>(),
                            take,
                        );
                    }
                }
                self.push(i64::from(n))?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Builds the C-compatible `dievm` report for `err`.
    #[must_use]
    pub fn report(&self, err: &VmError) -> String {
        let mut out = format!("kopivm: error: {}\n", err.0);
        if let Some(hint) = rt_hint(&err.0) {
            out.push_str(&format!("  saran: {hint}\n"));
        }
        if !self.frames.is_empty() {
            out.push_str("  stack trace (terdalam dulu):\n");
            for frame in self.frames.iter().rev() {
                let name = String::from_utf8_lossy(&self.shared.prog.methods[frame.mid].name);
                let file = match &frame.file {
                    Some(f) => String::from_utf8_lossy(f).into_owned(),
                    None => "?".to_string(),
                };
                out.push_str(&format!("    at {name} ({file}:{})\n", frame.line));
            }
        }
        out
    }
}

fn rt_hint(message: &str) -> Option<&'static str> {
    if message.contains("indeks array di luar batas") {
        Some("indeks valid 0..panjang-1; periksa batas loop dan nilai indeks.")
    } else if message.contains("array tidak valid") {
        Some("pastikan array dibuat dengan `new` dan tidak dipakai setelah blok malloc{} berakhir.")
    } else if message.contains("pembagian dengan nol") {
        Some("pastikan pembagi != 0 sebelum operasi pembagian/modulo.")
    } else if message.contains("arena malloc habis") {
        Some("naikkan batas dengan `malloc<64mb>`, atau gunakan `malloc { }` (otomatis).")
    } else if message.contains("ukuran array negatif") {
        Some("ukuran `new int[n]` harus >= 0.")
    } else if message.contains("magic tidak cocok") {
        Some("file .kbc rusak/versi lain; kompilasi ulang dengan kopicc yang sama.")
    } else if message.contains("bukan file KOP1") {
        Some("jalankan `kopicc file.kop -t vm -o file.kbc` lalu `kopivm file.kbc`.")
    } else {
        None
    }
}

fn shift_err() -> VmError {
    VmError("operand terpotong".into())
}

fn read2(code: &[u8], at: usize) -> Result<u16, VmError> {
    code.get(at..at + 2)
        .ok_or_else(shift_err)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn read4(code: &[u8], at: usize) -> Result<[u8; 4], VmError> {
    code.get(at..at + 4)
        .ok_or_else(shift_err)
        .map(|b| [b[0], b[1], b[2], b[3]])
}

fn read8(code: &[u8], at: usize) -> Result<[u8; 8], VmError> {
    let b = code.get(at..at + 8).ok_or_else(shift_err)?;
    let mut out = [0u8; 8];
    out.copy_from_slice(b);
    Ok(out)
}

fn getb(heap: &[i64], base: usize, index: usize) -> i64 {
    (heap[base + 1 + (index >> 3)] >> ((index & 7) * 8)) & 0xff
}

fn setb(heap: &mut [i64], base: usize, index: usize, value: i64) {
    let slot = &mut heap[base + 1 + (index >> 3)];
    let shift = (index & 7) * 8;
    *slot = (*slot & !(0xff_i64 << shift)) | ((value & 0xff) << shift);
}

fn cmp_i32(x: i32, y: i32, c: u8) -> bool {
    match c {
        0 => x < y,
        1 => x <= y,
        2 => x > y,
        3 => x >= y,
        4 => x == y,
        _ => x != y,
    }
}

fn cmp_i64(x: i64, y: i64, c: u8) -> bool {
    match c {
        0 => x < y,
        1 => x <= y,
        2 => x > y,
        3 => x >= y,
        4 => x == y,
        _ => x != y,
    }
}

fn arith_i32(x: i64, y: i64, op: u8) -> i64 {
    let (a, b) = (x as i32, y as i32);
    match op {
        0 => i64::from(a.wrapping_add(b)),
        1 => i64::from(a.wrapping_sub(b)),
        2 => i64::from(a.wrapping_mul(b)),
        3 => i64::from(a & b),
        4 => i64::from(a | b),
        _ => i64::from(a ^ b),
    }
}

fn binop(ty: u8, op: u8, x: i64, y: i64) -> i64 {
    if ty != 0 {
        match op {
            0 => x.wrapping_add(y),
            1 => x.wrapping_sub(y),
            2 => x.wrapping_mul(y),
            3 => x & y,
            4 => x | y,
            _ => x ^ y,
        }
    } else {
        arith_i32(x, y, op)
    }
}

fn norm_val(v: i64, t: u8) -> i64 {
    match t {
        T_INT => i64::from(v as i32),
        T_LONG | T_UINT64 => v,
        T_UINT8 => i64::from(v as u8),
        T_UINT16 => i64::from(v as u16),
        T_BYTE => i64::from(v as i8),
        T_SHORT => i64::from(v as i16),
        T_UINT32 => i64::from(v as u32),
        _ => v,
    }
}

fn is_float(t: u8) -> bool {
    t == T_FLOAT || t == T_DOUBLE
}

fn is_uint(t: u8) -> bool {
    matches!(t, T_UINT8 | T_UINT16 | T_UINT32 | T_UINT64)
}

fn conv_val(v: i64, from: u8, to: u8) -> i64 {
    if from == to {
        return v;
    }
    if is_float(from) {
        let d = if from == T_FLOAT {
            f64::from(f32::from_bits(v as u32))
        } else {
            f64::from_bits(v as u64)
        };
        if is_float(to) {
            return if to == T_FLOAT {
                i64::from((d as f32).to_bits())
            } else {
                d.to_bits() as i64
            };
        }
        let t = dtrunc_safe(d);
        let r = if t >= 9_223_372_036_854_775_807.0 {
            i64::MAX
        } else if t <= -9_223_372_036_854_775_808.0 {
            i64::MIN
        } else {
            t as i64
        };
        return norm_val(r, to);
    }
    if is_float(to) {
        let d = if is_uint(from) {
            v as u64 as f64
        } else {
            v as f64
        };
        return if to == T_FLOAT {
            i64::from((d as f32).to_bits())
        } else {
            d.to_bits() as i64
        };
    }
    norm_val(v, to)
}

fn dtrunc_safe(x: f64) -> f64 {
    if x >= 9_223_372_036_854_775_807.0 || x <= -9_223_372_036_854_775_808.0 {
        return x;
    }
    x.trunc()
}

fn print_num(v: i64, ty: u8) -> String {
    match ty {
        T_LONG => v.to_string(),
        T_UINT64 => (v as u64).to_string(),
        T_UINT8 | T_UINT16 | T_UINT32 => (v as u32).to_string(),
        T_BYTE | T_SHORT => v.to_string(),
        T_FLOAT => os::format_g(f64::from(f32::from_bits(v as u32)), 9),
        _ => os::format_g(f64::from_bits(v as u64), 15),
    }
}

// Keep every tag referenced: they document the compiler's tag mapping even
// where this VM does not branch on them.
const _: [u8; 4] = [T_BOOL, T_STR, T_BYTE, T_SHORT];
/// Keep the `CString` import used on platforms where paths are byte strings.
const _: fn() = || {
    let _ = CString::new("");
};
