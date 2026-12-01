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
| `lib/sdk/core/` | API SDK inti (Math, Crypto, Net, Json, System, data, io, ...) |
| `lib/sdk/gameengine/` | API SDK game engine (UI, Anim, Render, Physics, ECS, audio, ...) |
| `examples/` | Contoh program dan proyek (game, server, Android, shader) |

## Sintaks bahasa (migrasi Kotlin/Rust)

Kopi sekarang mendukung gaya deklarasi modern selain gaya Java lama (keduanya masih kompatibel):

```kotlin
// Deklarasi fungsi modern (gaya Kotlin/Rust)
pub fn twice(x: int) : int {
    return x * 2;
}
fn main() { }                       // titik masuk otomatis static

// Variabel dengan inferensi tipe (gaya Rust/Kotlin)
let a = Math.abs(-7);               // tipe diturunkan
let b: int = Util.twice(a);         // tipe eksplisit
let mut x = 1;                      // `mut` diterima, tidak di-track

// Alias tipe
i32  -> int     i64  -> long     f32 -> float     f64 -> double
u8   -> uint8   bool -> boolean  any  -> Object

// Namespace (anggota selalu static, mirip Kotlin `object`)
namespace Util {
    pub fn twice(x: int) : int { return x * 2; }
}

// Modul — satu pernyataan bisa muat banyak modul, dan nama folder cukup
use Math;
use Math, Crypto, GameEngine;       // GameEngine memuat seluruh namespace gameengine

// Output console (migrasi dari System.out)
Console.println("halo");
Console.print("tidak ada newline ");
Console.printf("format %d\n", 5);
Console.printtable(arrayInt);       // cetak array sebagai tabel `index: nilai`
```

Gaya lama (`class`, `static int`, `public static void main`, `import "file.kop"`) masih bekerja.

## Ekstensi file dan output

| Ekstensi | Artisan | Output | Keterangan |
| :--- | :--- | :--- | :--- |
| `.kop` | sumber global (enum, class, trait, struct, impl) | `.kbc` | headless console (VM portabel) |
| `.kit` | **file header/abstract**: hanya `trait` dan `enum` | — | dimuat lewat `use Nama`; tidak dijalankan sendirian |
| `.kbc` | bytecode VM | dijalankan | `kopi run file.kbc` |
| `.kapp` | paket GUI | dijalankan | `kopi run file.kapp` (hanya via `.kop --gui` atau `-o x.kapp`) |

`.kit` bukan sumber eksekusi: hanya boleh berisi `trait` / `enum` (abstract API).
Konten lain (`class`, `struct`, `impl`) ditolak saat kompilasi `.kit` langsung.
`.kit` **tidak** otomatis menjadi `.kapp` — `.kapp` hanya dihasilkan dari `.kop`
dengan `--gui` atau `-o file.kapp`. Contoh `.kit`:

```kotlin
// Math.kit — header/abstract API
trait Numeric {
    static int abs(int x);
    static int min(int a, int b);
}
enum Status {
    OK = 0, ERR = 1
}
```

Dipakai di `.kop`:

```kotlin
use Math;           // mencari Math.kit terlebih dahulu, baru Math.kop
class Main {
    fn main() {
        Console.println("siap");
    }
}
```

## Class extends Trait

Kelas dapat meng-implementasikan trait:

```kotlin
trait Greet {
    fn sayHi() : void;
}

class Person : Greet {
    fn sayHi() : void {
        Console.println("Hello");
    }
}
```

## Namespace (C++-style)

Namespace digunakan untuk mengelompokkan class, trait, enum, struct, dan fungsi
ke dalam scope terpisah, menghindari konflik nama (mirip C++):

```kotlin
namespace MyApp {
    class Database {
        fn connect() : void { Console.println("DB connected"); }
    }
    class User {
        fn login() : void { Console.println("User logged in"); }
    }
}

namespace MyApp2 {
    class Database {
        fn connect() : void { Console.println("DB2 connected"); }
    }
}

fn main() {
    MyApp::Database().connect();   // DB connected
    MyApp::User().login();         // User logged in
    MyApp2::Database().connect();  // DB2 connected
}
```

Akses ke anggota namespace menggunakan `NamaNamespace::NamaAnggota()`.
Nested namespace didukung pada tingkat satu (`NS::Class()`).

Lambda dapat digunakan sebagai implementasi trait (memerlukan `new` yang sedang dalam tahap pengembangan):

```kotlin
scope((int x, int y) => Console.println(x + y));
```

## Ekstensi file dan output

| Ekstensi | Artisan | Output | Keterangan |
| :--- | :--- | :--- | :--- |
| `.kop` | sumber global (enum, class, trait, struct, impl) | `.kbc` | headless console (VM portabel) |
| `.kit` | **file header/abstract**: hanya `trait` dan `enum` | — | dimuat lewat `use Nama`; tidak dijalankan sendirian |
| `.kbc` | bytecode VM | dijalankan | `kopi run file.kbc` |
| `.kapp` | paket GUI | dijalankan | `kopi run file.kapp` (hanya via `.kop --gui` atau `-o x.kapp`) |

`.kit` bukan sumber eksekusi: hanya boleh berisi `trait` / `enum` (abstract API).
Konten lain (`class`, `struct`, `impl`) ditolak saat kompilasi `.ikon` langsung.
`.kit` **tidak** otomatis menjadi `.kapp` — `.kapp` hanya dihasilkan dari `.kop`
dengan `--gui` atau `-o file.kapp`. Contoh `.kit`:

```kotlin
// Math.kit — header/abstract API
trait Numeric {
    static int abs(int x);
    static int min(int a, int b);
}
enum Status {
    OK = 0, ERR = 1
}
```

Dipakai di `.kop`:

```kotlin
use Math;           // mencari Math.kit terlebih dahulu, baru Math.kop
class Main {
    fn main() {
        Console.println("siap");
    }
}
```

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

$KOPI build file.kit                # paket GUI (.kapp) dari .kit
$KOPI build hello.kop --gui -o hello.kapp
$KOPI run hello.kapp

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
