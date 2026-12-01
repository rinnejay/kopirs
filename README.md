# Kopi

Kopi adalah bahasa pemrograman bergaya Java dengan compiler dan mesin virtual
(VM) yang ditulis **100% dalam Rust**. Repo ini berisi implementasi Rust penuh:
front end (lexer, parser, type check), tiga backend codegen (bytecode KOP1,
assembly x86-64, assembly AArch64), assembler + penulis objek ELF64 mandiri,
VM bytecode dengan JIT interpreter, serta backend grafis/audio/jaringan.

Tidak ada lagi komponen C di repo ini.

## Struktur

| Path | Isi |
| :--- | :--- |
| `rust/kopicc-rs/` | Compiler `kopicc`: lexer, parser, resolver, codegen `vm`/`x64`/`a64` |
| `rust/kopi-obj/` | Assembler x86-64 + penulis objek ELF64 `ET_REL` (target `obj`), termasuk pass proteksi |
| `rust/kopivm-rs/` | VM bytecode KOP1: interpreter, closure, exception, arena, thread, `Net.*` (socket, TLS, GL/EGL, Vulkan, audio, X11) |
| `rust/app/` | CLI `kopi` (build, run, test, headless) yang menggabungkan compiler + VM |
| `lib/` | Standard library bahasa Kopi (`.kop`) |
| `examples/` | Contoh program dan proyek (game, server, Android, shader) |

## Build

Butuh Rust 1.85+ (edition 2024). Tidak ada dependensi C saat build.

```sh
cargo build --release --manifest-path rust/app/Cargo.toml
```

Biner: `rust/app/target/release/kopi`.

Biner terpisah juga bisa dibangun:

```sh
cargo build --release --manifest-path rust/kopicc-rs/Cargo.toml   # kopicc-rs
cargo build --release --manifest-path rust/kopivm-rs/Cargo.toml   # kopivm-rs
cargo build --release --manifest-path rust/kopi-obj/Cargo.toml    # kopi-obj
```

## Pakai

```sh
KOPI=rust/app/target/release/kopi

$KOPI build hello.kop               # bytecode KOP1 (default)
$KOPI run hello.kbc

$KOPI build hello.kop -t x64 -o hello.s   # assembly x86-64 (as/gcc/clang)
$KOPI build hello.kop -t a64 -o hello.s   # assembly AArch64
$KOPI build hello.kop -t obj -o hello.o   # objek ELF64 langsung, tanpa `as`
$KOPI build hello.kop -t obj --protect -o hello.o  # simbol di-hash + string dienkripsi
$KOPI headless hello.kbc            # VM tanpa terminal (Android/host)
```

`build` mencari standard library di `lib/` milik checkout ini; set `KOPPATH`
bila binary dipindah ke tempat lain.

Contoh:

```sh
cargo build --release --manifest-path rust/app/Cargo.toml
rust/app/target/release/kopi build examples/belanja.kop -o /tmp/belanja.kbc
rust/app/target/release/kopi run /tmp/belanja.kbc
```

## Target

| Target | Keluaran |
| :--- | :--- |
| `vm` (default) | bytecode portabel KOP1 `.kbc` |
| `x64` | teks assembly x86-64 untuk `as`/`gcc`/`clang` |
| `a64` (alias `arm64-glibc`, `arm64-bionic`) | teks assembly AArch64 |
| `obj` | objek relokatable ELF64 x86-64, langsung dari `kopi-obj` |

`--protect` (khusus `obj`) menyembunyikan simbol internal dengan nama hash,
menjadikannya `STB_LOCAL`, mengenkripsi literal string compile-time, dan
menambahkan section `.note.kopi` berisi SHA-256 `.text`.

## Uji

```sh
cargo test --manifest-path rust/kopivm-rs/Cargo.toml
cargo test --manifest-path rust/kopicc-rs/Cargo.toml
cargo test --manifest-path rust/kopi-obj/Cargo.toml
```

## Lisensi

Lihat `LICENSE`.
