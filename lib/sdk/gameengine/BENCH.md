# Benchmark — Kopi Game Engine

Benchmark inti engine untuk memantau regresi performa. Bukan bagian dari
`test.sh` (waktu bervariasi antar mesin), jalankan manual:

```sh
make kopicc kopivm
./kopicc test/bench.kop -t vm  -o /tmp/bench.kbc && ./kopivm /tmp/bench.kbc
./kopicc test/bench.kop -t a64 -o /tmp/bench.s   && cc /tmp/bench.s -o /tmp/bench.bin && /tmp/bench.bin
```

Sumber: `test/bench.kop`.

Benchmark ini mengukur jalur engine Kopi (VM/a64). Panggilan GPU/audio
native (`Net.vk*`, `Net.gl*`, `Net.audio*`) hanya aktif di VM Android
host/device; di a64 builtin tersebut mengembalikan 0 sehingga angka a64
murni beban engine. Untuk mengukur backend nyata, jalankan
`test/androidvmtest.kop` dengan `kopivm-android-host` di perangkat.

## Hasil acuan

Lingkungan: Termux (Android, aarch64), tanpa JIT dimatikan (JIT aktif),
heap VM default 32 MB slot. Angka adalah wall-clock `Net.mono()` dari
dalam program, jadi sudah termasuk overhead interpreter/VM.

| Benchmark | Beban | VM (ms) | a64 (ms) |
|-----------|-------|---------|----------|
| `math.vec2` | 50 000 × `Vec2.add` | 82 | — |
| `physics.steps` | 100 box, 60 step | 454 | — |
| `ui.layout` | 100 widget, 200 × `Layout.apply` | 2064 | — |
| `render.quads` | 10 × 10 000 sprite `draw` | 425 | — |
| `anim.update` | 1 000 × `Animator.update` | 5 | — |
| `audio.voices` | 1 000 × `playSound` + 1 mix | 172 | — |
| `ecs.entities` | 10 000 × create + 2 set | 71 | — |

> Kolom a64 belum diukur pada mesin yang sama; lihat riwayat di bawah
> setelah pengukuran dijalankan.

Rasio VM:a64 diharapkan ~5-15× (kode native vs interpreter bytecode).
Yang dipantau adalah **regresi relatif** pada kolom yang sama, bukan
selisih antar backend.

## Titik panas (hot spot) yang diketahui

1. **`ui.layout`** — `Layout.apply` menelusuri pohon lewat linked list dan
   menghitung ulang ukuran tiap anak setiap panggilan. Kandidat cache
   `dirty` flag per widget.
2. **`physics.steps`** — solver iteratif O(contacts × iterations); normal
   untuk 100 body bertumpuk.
3. **`render.quads`** — biaya per `draw` didominasi validasi + penulisan
   vertex ke array; batching sudah O(1) per quad.
4. **`Net.vkDrawIndexed`/`Net.glDrawIndexed`** — satu crossing VM→driver
   per draw; batching di `SpriteBatch` tetap penting untuk mengurangi
   jumlah draw call, bukan jumlah vertex.

## Cara mencatat hasil baru

1. Jalankan kedua target pada mesin yang sama, kondisi idle.
2. Salin baris `nama <iters> iters <ms> ms` ke tabel di atas (atau
   tambahkan tabel bertanggal bila ingin riwayat).
3. Simpan juga versi commit agar perbandingan sah.
