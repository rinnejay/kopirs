# Kopi Shader Compiler (`.kshader`) — Spesifikasi, Arsitektur & Test Suite v0.1

Dokumen ini dirancang sebagai **instruksi kerja lengkap dan tegas** untuk AI agent yang akan membangun *shader compiler / transpiler* bahasa shader Kopi (`.kshader`) menjadi **GLSL** (target Vulkan & OpenGL ES / Android) dengan alur lanjutan ke **SPIR-V**.

---

## 1. Prinsip Utama & Aturan Anti-"Ngawur"

1. **Multiplatform Wajib (Linux, Windows, Android):**
   - Jangan pernah menggunakan pemisah direktori (`/` atau `\`) secara *hardcoded* untuk merakit path; gunakan utilitas path/string yang aman dan konsisten lintas OS.
   - Jangan pernah memanggil perintah shell spesifik OS (`rm -rf`, `ls`, `dir`, `cmd /c`, `/bin/sh`) untuk manipulasi file/direktori.
   - Jika memanggil *compiler* eksternal (seperti `glslc` atau `glslangValidator`), tangani nama executable lintas platform (misalnya `.exe` di Windows vs binary standar di Linux/Android) dan periksa *exit code* secara eksplisit.
2. **Kompatibilitas Lintas Backend (Vulkan + GLES / Android):**
   - **Target Vulkan (`vk`):** Hasilkan GLSL `#version 450` dengan `layout(location = N)` eksplisit dan `layout(set = S, binding = B)` eksplisit.
   - **Target OpenGL ES / Android (`gles`):** Hasilkan GLSL ES `#version 310 es` dengan deklarasi presisi eksplisit (`precision highp float;` atau `precision mediump float;` sesuai kebutuhan) agar tidak gagal kompilasi pada GPU mobile (Mali, Adreno, dll.).
3. **Zero Silent Fallback (Dilarang Mengasal):**
   - Jika terjadi kesalahan leksikal, sintaks, tipe data, variabel tidak terdeklarasi, duplikasi nama/lokasi, atau *stage* tidak lengkap:
     - **Hentikan kompilasi segera** dengan pesan error yang jelas dan mencantumkan **nomor baris (`line`) dan kolom (`column`)**.
     - **Jangan menulis file output yang setengah jadi atau kosong** untuk input yang gagal.
     - **Jangan menebak tipe atau memaksakan konversi implisit yang tidak valid** (misalnya `vec4 = vec2` tanpa konstruktor eksplisit).

---

## 2. Struktur Direktori Proyek

```text
kop_shader_compiler/
├── SPEC.md
├── src/
│   ├── main.kop
│   ├── lexer.kop
│   ├── ast.kop
│   ├── parser.kop
│   ├── checker.kop
│   ├── codegen_glsl_vk.kop
│   └── codegen_glsl_es.kop
├── examples/
│   └── basic_unlit.kshader
└── tests/
    └── cases/
        ├── pos_01_basic_unlit.kshader
        ├── pos_02_textured_bindings.kshader
        ├── neg_01_missing_semicolon.kshader
        ├── neg_02_type_mismatch.kshader
        ├── neg_03_undeclared_var.kshader
        ├── neg_04_duplicate_location.kshader
        └── neg_05_missing_fragment_stage.kshader
```

> **Catatan Adaptasi Sintaks `.kop`:** Sesuaikan deklarasi variabel, fungsi, *struct*/*map*, dan *loop* pada seluruh file `.kop` agar 100% sesuai dengan spesifikasi bahasa Kopi (`kopicc`) dan modul standar (`io/File`, `text/Str`, `core/List`, `core/Map`, `system/Args`, dll.) yang tersedia di repositori target.

---

## 3. Spesifikasi Bahasa Sumber (`.kshader` v0.1)

### 3.1 Tipe Data Dasar
- `float`
- `vec2`
- `vec3`
- `vec4`
- `mat4`
- `sampler2D`

### 3.2 Struktur Dokumen
```text
shader <Ident> {
    <DeklarasiTopLevel>*
    <BlokStage>+
}
```

### 3.3 Deklarasi Top-Level
1. **Uniform:**
   - `uniform <Type> <Ident>;`
   - `uniform <Type> <Ident> @binding(<Int>, <Int>);` *(format: `@binding(set, binding)`)*
2. **Input Vertex (`in`):**
   - `in <Type> <Ident> @location(<Int>);`
3. **Output / Varying antar Stage (`out`):**
   - `out <Type> <Ident> @location(<Int>);`

### 3.4 Blok Stage & Built-in Khusus
- `stage vertex { <Statement>* }`
  - Built-in output wajib: `position` bertipe `vec4` -> dipetakan ke `gl_Position` pada GLSL.
- `stage fragment { <Statement>* }`
  - Built-in output wajib: `color` bertipe `vec4` -> dipetakan ke variabel output warna fragmen (`layout(location = 0) out vec4 fragColor;` atau sesuai konvensi target).

### 3.5 Statement & Ekspresi Dasar
- Deklarasi variabel lokal di dalam `stage`: `<Type> <Ident> = <Expr>;`
- Assignment: `<Target> = <Expr>;` (mendukung *swizzle* seperti `.xy`, `.xyz`, `.rgb`, `.rgba` jika valid).
- Ekspresi: literal angka (`float`/`int`), identifier, panggilan konstruktor tipe (`vec2(...)`, `vec3(...)`, `vec4(...)`), akses *member/swizzle*, operasi aritmetika (`+`, `-`, `*`, `/`), dan tanda kurung `(...)`.
- Komentar: `// ...` hingga akhir baris dan `/* ... */` (lintas baris diperbolehkan, posisi `line` & `column` harus akurat).

---

## 4. Kontrak Detail Tiap Modul

### 4.1 `src/lexer.kop`
- Mengubah teks sumber `.kshader` menjadi daftar *token* berurutan dengan informasi `kind`, `lexeme`, `line`, dan `column`.
- Menghasilkan token `EOF` di akhir aliran.
- Menolak karakter tidak dikenal dengan format error:
  `[LexerError line <L>:<C>] Unexpected character '<ch>'`

### 4.2 `src/ast.kop`
- Mendefinisikan struktur data representasi program shader (`ShaderProgram`), deklarasi (`UniformDecl`, `IoDecl`), blok *stage* (`StageBlock`), serta *statement* dan *expression* AST.
- Menyediakan helper format error terstandar agar `parser.kop` dan `checker.kop` konsisten.

### 4.3 `src/parser.kop`
- Melakukan *recursive descent parsing* dari daftar token menjadi `ShaderProgram`.
- Memvalidasi struktur sintaks (`shader`, `{`, `}`, `;`, `@location(...)`, `@binding(...)`, `stage vertex`, `stage fragment`).
- Menolak duplikasi nama identifier pada *scope* yang sama.
- Jika gagal, mengembalikan error dengan lokasi baris & kolom token bermasalah.

### 4.4 `src/checker.kop`
Melakukan validasi semantik sebelum *code generation*:
1. **Kelengkapan stage:** Wajib memiliki `stage vertex` dan `stage fragment` (tidak boleh duplikat nama *stage* yang sama).
2. **Keberadaan simbol & scope:** Setiap variabel/identifier yang dibaca atau di-assign harus sudah dideklarasikan atau merupakan *built-in* yang sah di *stage* tersebut (`position` di `vertex`, `color` di `fragment`).
3. **Kesesuaian tipe (*type checking*):**
   - Tipe assignment harus kompatibel dengan tipe target.
   - Konstruktor vektor (`vec2`, `vec3`, `vec4`) harus divalidasi jumlah komponen skalar/vektornya (misalnya `vec4(vec3_val, 1.0)` valid; `vec4(vec2_val)` tanpa komponen cukup tidak valid).
   - *Swizzle* harus valid untuk tipe vektor asal dan panjang komponennya sesuai target.
4. **Keunikan slot:** `@location(N)` tidak boleh bentrok pada arah (`in` vs `out`) yang sama; `@binding(S, B)` tidak boleh bentrok pada pasangan `(set, binding)` yang sama.
5. **Output wajib:** `stage vertex` harus melakukan assignment ke `position`; `stage fragment` harus melakukan assignment ke `color`.

### 4.5 `src/codegen_glsl_vk.kop`
- Menerima `ShaderProgram` yang sudah lolos `checker.kop`.
- Menghasilkan kode **GLSL `#version 450`** untuk *vertex* dan *fragment*:
  - Menyertakan `layout(location = ...)` pada `in` dan `out`.
  - Menyertakan `layout(set = S, binding = B)` pada `uniform` (jika `@binding` ditentukan; atau fallback deterministik jika diatur oleh spesifikasi).
  - Memetakan `position` -> `gl_Position` dan `color` -> `layout(location = 0) out vec4 fragColor;`.

### 4.6 `src/codegen_glsl_es.kop`
- Menerima `ShaderProgram` yang sudah lolos `checker.kop`.
- Menghasilkan kode **GLSL ES `#version 310 es`** untuk *vertex* dan *fragment*:
  - Menyertakan deklarasi presisi yang sesuai (`precision highp float;`, dll.).
  - Menjaga kompatibilitas *layout location* dan tipe data ES 3.10.

### 4.7 `src/main.kop`
- Memparsing argumen CLI:
  - `--input <file.kshader>` (wajib)
  - `--out-dir <directory>` (wajib)
  - `--target <vk|gles|both>` (opsional, default: `both`)
- Menjalankan pipeline: `readFile` -> `lex` -> `parse` -> `check` -> `codegen` -> `ensureDir` -> `writeFile`.
- Keluar dengan kode non-zero (`1`) bila ada error dan mencetak pesan error yang jelas.

---

## 5. Contoh Input (`examples/basic_unlit.kshader`)

```text
shader BasicUnlit {
    uniform mat4 uMVP @binding(0, 0);
    uniform vec3 uTint @binding(0, 1);

    in vec3 aPos @location(0);
    in vec3 aColor @location(1);

    out vec3 vColor @location(0);

    stage vertex {
        vColor = aColor * uTint;
        position = uMVP * vec4(aPos, 1.0);
    }

    stage fragment {
        color = vec4(vColor, 1.0);
    }
}
```

---

## 6. Test Cases Wajib (Positif & Negatif)

Agent AI wajib menyusun dan menjalankan pengujian otomatis/terukur untuk seluruh kasus di bawah ini:

### 6.1 Kasus Positif (Harus Berhasil Dikompilasi)
1. **`pos_01_basic_unlit.kshader`:** Shader dasar dengan `uniform` (`mat4`, `vec3`), `in`, `out`, `stage vertex`, dan `stage fragment` menghasilkan output valid untuk target `vk` dan `gles`.
2. **`pos_02_textured_bindings.kshader`:** Shader dengan `sampler2D`, `vec2` UV, variabel lokal di dalam `stage`, dan *swizzle* valid (`.xy`, `.rgb`) menghasilkan kode GLSL yang valid.

### 6.2 Kasus Negatif (Wajib Gagal dengan Error Jelas + Line/Col, Tanpa Output Korup)
1. **`neg_01_missing_semicolon.kshader`:** Hilang titik koma `;` pada deklarasi atau statement -> gagal di `parser` dengan nomor baris & kolom.
2. **`neg_02_type_mismatch.kshader`:** `position = vec2(0.0, 1.0);` atau assignment `vec3` ke `float` -> gagal di `checker` dengan pesan kesalahan tipe.
3. **`neg_03_undeclared_var.kshader`:** Menggunakan identifier yang belum dideklarasikan -> gagal di `checker`.
4. **`neg_04_duplicate_location.kshader`:** Dua input vertex memakai `@location(0)` -> gagal di `checker`.
5. **`neg_05_missing_fragment_stage.kshader`:** Hanya memiliki `stage vertex` tanpa `stage fragment` -> gagal di `checker`.

### 6.3 Checklist Verifikasi Multiplatform
- [ ] Berjalan di **Linux** dan **Windows** (termasuk path dengan spasi atau pemisah direktori OS masing-masing).
- [ ] Kompatibel dengan lingkungan **Android** (misalnya Termux / pengujian *target* `gles` `#version 310 es`).
- [ ] Saat input gagal pada `neg_01` s.d. `neg_05`, exit code bukan `0` dan tidak ada file shader baru yang dihasilkan dari input gagal tersebut.