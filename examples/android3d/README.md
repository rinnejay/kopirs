# Kopi 3D — penampil model OBJ untuk Android

Aplikasi Android native yang **seluruh render dan UI-nya ditulis dengan
bahasa Kopi**. Java hanya menyediakan `SurfaceView`, siklus hidup
Activity, dan meneruskan sentuhan/tombol ke VM.

- Render 3D: `lib/game/render/3d` (`Renderer3D`, `Camera3D`) di atas
  `GlesSubmit` (EGL/GLES2).
- Model: `lib/game/obj` (`KcmModel` untuk aset biner KCM, `ObjReader`
  + `ObjModel` sebagai fallback OBJ + MTL + tekstur PNG).
- Overlay UI: `lib/game/ui` (`Widget`, `FlexLayout`, `UIManager`,
  `UIRenderer`) lalu dijembatani ke GPU oleh `lib/game/ui/UiGles.kop`.
- Font: atlas TTF anti-aliased (`fonts/ui.kfa`, dibakar dari Roboto)
  dengan metrik proporsional; fallback bitmap 5x7 `FontAtlas` +
  `TextRenderer`.

## Font (TTF)

UI tidak memakai font bitmap 5x7 lagi. Saat build, `tools/bake_font.py`
membakar glyph ASCII 32..126 dari Roboto Regular menjadi atlas alpha
`app/assets/fonts/ui.kfa` (512x200, ±100 KB) beserta metrik per glyph:
rect atlas, bearing X/Y, dan advance proporsional.

```sh
python3 tools/bake_font.py /system/fonts/RobotoStatic-Regular.ttf \
    app/assets/fonts/ui.kfa 48
```

- `FontAtlas` memuat KFA sekali (lazy), lalu `TextRenderer` menggambar
  tiap glyph dengan lebar/advance aslinya.
- `UiGles.textAt` tetap menerima tinggi cap dalam piksel, jadi semua
  ukuran font lama tidak berubah.
- Padding tengah tombol dan lebar toast memakai `FontAtlas.measure()`
  agar label tetap simetris.
- Bila `ui.kfa` tidak ada, semuanya otomatis kembali ke atlas 5x7.
- Lisensi Roboto: Apache 2.0 (lihat `app/assets/fonts/NOTICE.txt`).

## Kontrol

| Aksi | Efek |
|---|---|
| Geser satu jari di area 3D | orbit kamera (yaw/pitch) + inersia |
| Cubit dua jari | zoom (jarak kamera) |
| Geser dua jari | pan target kamera (bersamaan dengan zoom) |
| Double-tap area 3D | reset kamera & rotasi |
| Tombol **AUTO** | rotasi model otomatis on/off |
| Tombol **LIGHT** | ganti arah cahaya (3 mode) |
| Tombol **RESET** | kembalikan kamera & rotasi |
| Spasi / R / L (keyboard) | AUTO / RESET / LIGHT |
| Menu **FILE** | buka inspector, reset kamera, tutup panel |
| Menu **VIEW** | auto-rotate, ganti cahaya, fullscreen, demo animasi |
| Menu **HELP** | dialog About / petunjuk tombol |
| Tombol **MORE** | menu cepat (orbit reset, auto, light) |
| Title bar jendela | geser untuk memindahkan panel |
| Tombol `_` / `O` / `X` | minimize / maximize (fullscreen) / close |
| Back | keluar dari aplikasi |

Model yang dibundel: Kenney *sedan-sports* (`app/assets/models`).

![Render headless 1280x720](screenshot.png)

## Waktu muat (startup)

Dulu APK menunggu layar kosong cukup lama karena `ObjReader` mem-parse
teks OBJ/MTL baris demi baris (±4,8 detik untuk model ini). Sekarang
model dibundel sebagai **KCM** (Kopi Compiled Model): geometri
terkuantisasi + material + tekstur RGBA8 dalam satu file biner, dibaca
langsung oleh `KcmModel` tanpa parsing teks atau decode PNG.

Packer juga membakar geometri yang **sudah dinormalisasi ke unit box**
beserta meta tiap face (normal Newell, pusat, radius²). Runtime cukup
membaca array tersebut — tidak ada lagi perhitungan normal/bounding
sphere per face saat start. Metadata ini memakai 20 byte/face dan tetap
kompatibel dengan KCM lama (tanpa flag bit2, runtime kembali menghitung
sendiri).

Urutan startup:

1. `MainActivity.onCreate` langsung membaca `viewer.kbc` di **thread
   latar** (`kopi-preload`) sambil SurfaceView disiapkan.
2. Begitu Surface siap, VM dijalankan; parse bytecode hanya ±2 ms.
3. Viewer membangun UI lalu **mempresentasikan frame UI pertama**
   sebelum model dimuat, jadi layar tidak pernah blank menunggu model.
4. Model KCM dimuat (±40 ms) tanpa normalisasi ulang, lalu frame 3D
   pertama.
5. Bila driver memakai FXAA, pembuatan FBO ditunda sampai frame UI
   pertama sudah di-swap, jadi layar tampil lebih dulu.

Profil headless (`KOPI_PROFILE=1 ./test_headless.sh 3 ...`):

| Fase | Peluncuran pertama | Peluncuran berikutnya |
|---|---|---|
| `kbc-load` (parse bytecode) | ~2 ms | ~2 ms |
| `gles-init` (EGL + shader) | ~550–565 ms | ~495–520 ms |
| `ui-build` | ~5 ms | ~5 ms |
| `first-ui` (swap UI + setup FXAA) | ~80–95 ms | ~45–60 ms |
| `kcm-load` | ~38–45 ms | ~38–45 ms |
| `obj-norm` | ~0 ms | ~0 ms |
| `first-frame` (3D tampil) | ~100 ms | ~95–115 ms |

Total dari eksekusi bytecode sampai frame 3D ±0,70 detik pada
peluncuran berikutnya di headless (software GL); frame UI sudah di-swap
sekitar 0,50 detik. Di perangkat dengan driver GPU nyata, `gles-init`
biasanya jauh lebih cepat. Angka bisa berbeda, tetapi jalur berat
(parse OBJ, normalisasi per face, kompilasi GLSL berulang) sudah hilang.

## Shader: validasi build + cache biner driver

Shader GLSL tidak bisa "dikompilasi portabel" di `kopicc`: GLES hanya
menerima executable yang dibuat driver GPU per perangkat. Yang dilakukan
Kopi ada dua tahap:

1. **Saat build** — `build_apk.sh` menjalankan
   `tools/check_shaders.py`. Semua pasangan shader yang diteruskan ke
   `Net.glCreateProgram(vs, fs)` diekstrak dari `.kop` lalu dikompilasi
   dengan `glslangValidator` (GLSL ES 1.00). Error shader ketahuan saat
   build, bukan saat aplikasi dibuka. Bila `glslangValidator` tidak ada,
   tahap ini dilewati.
2. **Saat runtime** — setelah program pertama kali di-link,
   `vm/gfx_gl.inc` menyimpan `glGetProgramBinary` (GLES3 atau ekstensi
   `GL_OES_get_program_binary`) ke direktori cache aplikasi
   (`Context.getCacheDir()`). Peluncuran berikutnya memuat biner itu
   lewat `glProgramBinary` sehingga tidak ada compile/link GLSL sama
   sekali. Kunci cache = hash sumber vertex+fragment + vendor/renderer/
   versi driver; biner dari driver lain otomatis ditolak dan dihapus.

Di APK, direktori cache diisi lewat
`AndroidKopiVM.setCacheDir(...)` di `MainActivity`. Untuk headless:

```sh
KOPI_CACHE=/tmp/kopi-cache KOPI_CACHE_DEBUG=1 \
    KOPI_PROFILE=1 bin/kopivm viewer.kbc 3 out.ppm
```

`KOPI_CACHE_DEBUG=1` mencetak `CACHE miss/hit/save <hash>`. Tanpa
`KOPI_CACHE`, direktori default `$HOME/.cache/kopi`. Cache aman
dihapus kapan saja; program akan mengompilasi ulang sekali lagi.

Packer KCM otomatis dijalankan `build_apk.sh`:

```sh
python3 tools/pack_kcm.py app/assets/models/sedan-sports.obj \
    app/assets/models/sedan-sports.kcm
```

Untuk uji regresi, paksa jalur OBJ lama dengan `KOPI_OBJ=1`; viewer akan
jatuh ke `ObjReader.fromFile` bila file KCM tidak ada/rusak.

## UI interaktif

Overlay UI tidak hanya tombol datar: ia punya state hover/tekan/ripple,
jendela popup yang bisa digeser, menu dropdown, toast, dialog, tab, dan
ratusan preset animasi.

- **Jendela popup** (`lib/game/ui/Window.kop`): title bar bisa digeser,
  tombol minimize, maximize/fullscreen, restore, dan close. Jendela hidup
  di layer popup `UIManager` di luar pohon layout root, jadi tidak
  mengganggu Flex layout dan selalu di atas scene 3D.
- **Menu & panel** (`lib/game/ui/Menu.kop`): menu bar, dropdown, context
  menu, toast, tab strip + halaman, toolbar, sidebar/drawer, dan dialog
  modal. Semua memakai `Widget` biasa ditambah *role* (`ROLE_MENU`,
  `ROLE_MIN`, `ROLE_TAB`, `ROLE_DIALOG_OK`, ...) sehingga `UIManager`
  bisa menangani klik tanpa callback pointer.
- **Animasi** (`lib/game/ui/Anim.kop`): 33 kurva easing dan katalog
  **20 keluarga × 20 varian = 400 tipe** (`fade`, `slide`, `scale`,
  `pop`, `bounce`, `pulse`, `shake`, `glow`, `ripple`, `flip`, `wobble`,
  `breathe`, `flash`, `shimmer`, `drop`, `rise`, `zoom`, `swing`,
  `elastic`, `spring`). Preset dimainkan lewat nama, mis.
  `Anim.play(w, "slide-left-fast")` atau `Anim.play(w, "pop-in")`.
- **State hidup**: hover/press/focus dianimasikan halus, tombol menyusut
  saat ditekan, ripple menyebar dari titik sentuh, toggle menggeser knop
  dan membaur ke warna aksen, slider membesar saat disentuh, dan fokus
  memakai cincin berdenyut.

![Menu dropdown dan toast](screenshot-menu.png)

![Dialog modal](screenshot-dialog.png)

Contoh memakai toolkit:

```kopi
import Window;
import Menu;
import Anim;

Widget win = Window.make("INSPECTOR", 24.0f, 60.0f, 280.0f, 190.0f, s);
Widget body = win.winBody;
body.addChild(Menu.tabStrip(titles, s));
ui.addWindow(win);                  // masuk layer popup
Anim.play(win, "pop-in-fast");

Widget dd = Menu.dropdown(items, 150.0f * s, s);
ui.openMenuAt(dd, x, y, 0);         // dropdown di posisi layar
ui.showToast(Menu.toast("Saved", s));
```

Klik pada tombol ber-role diproses `UIManager` (`Window.minimize`,
`Window.maximize`, `Window.close`, `Menu.selectTab`, aksi dialog), lalu
host membaca aksi menu lewat `Menu.takeAction` / `Menu.takeIndex`.


## Gaya UI bawaan (Bootstrap/Tailwind-like)

Widget UI tidak lagi tampil sebagai kotak datar. Sejak lapisan gaya ada
di `lib/game/ui`, semua layout mendapat **sudut membulat, gradien
halus, border, dan bayangan lembut** secara default — mirip card/button
Bootstrap atau Tailwind:

| Elemen | Gaya bawaan |
|---|---|
| Panel / card | radius 10, border 1 px, bayangan lembut, gradien tipis |
| Tombol | radius 8, gradien vertikal, border, bayangan jatuh |
| Input / slider / toggle | radius 6–999 (pill), border, isian bergradien |
| Tooltip | radius 6, latar gelap, bayangan |
| Progress / divider | pill / garis tipis dengan warna tema |

Gaya berasal dari `Theme` (palet slate gelap dan gray/blue terang),
tetapi bisa diubah per widget:

```kopi
Widget card = Widget.make(Widget.PANEL());
card.setRadius(12.0f);
card.setBorder(1.0f, Color.rgba(148, 163, 184, 90));
card.setShadow(10.0f, 0.0f, 3.0f, Color.rgba(0, 0, 0, 90));
card.setGradient(0, 1);          // 0 = sheen otomatis dari fill
```

`gradientDir`: `0` mati, `1` atas→bawah, `2` kiri→kanan, `3` diagonal.
Bila warna gradien `0`, shader menurunkan sheen otomatis dari warna
isi (untuk fill putih memakai versi sedikit lebih gelap agar tetap
terlihat). Widget lama yang dibangun langsung lewat `new Widget()`
tetap datar; gaya modern diberikan oleh factory (`Widget.make`,
`Button.make`, dst.) dan `Theme.apply`.

Di GPU, satu widget bergaya tetap **satu perintah gambar**: `UIRenderer`
menyimpan metadata gaya per perintah, lalu `UiGles` merendernya dengan
shader SDF (rounded-rect + border + shadow) sehingga hasilnya tajam di
semua ukuran dan tetap kompatibel dengan AA.

## Anti-aliasing

Mode default **AUTO**: coba MSAA 4x/2x dari EGLConfig; bila driver
tidak menyediakannya, seluruh frame dirender ke FBO lalu di-resolve
dengan pass **FXAA**. AA berlaku untuk semua yang digambar — segitiga
mesh 3D, sprite 2D, rect/border UI, glyph font, dan tekstur.

| Mode | Arti |
|---|---|
| `auto` | MSAA bila tersedia, jika tidak FXAA (default) |
| `msaa` | paksa MSAA; fallback FXAA bila driver menolak |
| `fxaa` | paksa FBO + FXAA |
| `off` | tanpa anti-aliasing |

Pilih lewat env saat menjalankan headless, atau argumen ketiga viewer
(`frames`, `screenshot.ppm`, `aa`):

```sh
KOPI_AA=fxaa ./test_headless.sh 3 /data/data/com.termux/files/usr/tmp/opencode/kopi3d.ppm
```

API Kopi: `lib/game/render/AntiAlias.kop`

```kopi
import AntiAlias;

AntiAlias.configure(AntiAlias.AUTO());   // sebelum UiGles.init()
UiGles ui = new UiGles(w, h);
ui.init();

System.out.println(AntiAlias.status()); // "AA 4X" / "AA FXAA" / "AA OFF"
AntiAlias.smooth(tex);                  // linear + mipmap (model/dunia)
AntiAlias.linear(tex);                  // linear tanpa mipmap (atlas font)
AntiAlias.pixel(tex);                   // nearest (pixel art)
```

Tekstur PNG (`Png.upload`) otomatis memakai linear + mipmap; atlas font
memakai linear tanpa mipmap supaya sel glyph tidak saling bleed. Label
status AA di kanan atas menampilkan mode yang benar-benar aktif.

Uji cepat:

```sh
./test_aa.sh
./test_shader_cache.sh   # peluncuran kedua harus memakai cache biner
```

## Bangun APK

Butuh `aapt`, `javac`, `dx`, `zipalign`, `apksigner`, `keytool`,
`python3`, dan `clang` (target aarch64 Android). `android.jar` dipakai
ulang dari `../android/sdk/android.jar` — tidak mengunduh SDK.

```sh
cd android3d
./build_apk.sh
```

Hasil: `android3d/dist/Kopi3D-1.0.apk` (arm64-v8a), dan salinan di
`/storage/emulated/0/Download/` bila folder itu bisa ditulis.

Skrip akan:
1. mengompilasi `src/Viewer.kop` → `app/assets/viewer.kbc`;
2. mengemas ulang model OBJ/MTL/PNG → `app/assets/models/*.kcm`
   (`tools/pack_kcm.py`);
3. membangun `jniLibs/arm64-v8a/libkopivm.so` (JNI + EGL/GLES)
   langsung dari `vm/` dan `vm-android/`;
4. mengemas manifest, resource ikon, aset model, dan bytecode;
5. menandatangani dengan `android/debug.keystore`.

## Uji tanpa Android

VM yang sama bisa merender ke pbuffer EGL di Termux:

```sh
cd android3d
./test_headless.sh 3 /data/data/com.termux/files/usr/tmp/opencode/kopi3d.ppm
python3 tools/ppm2png.py /data/data/com.termux/files/usr/tmp/opencode/kopi3d.ppm \
    /data/data/com.termux/files/usr/tmp/opencode/kopi3d.png
```

Untuk mengambil tangkapan layar UI dalam keadaan terbuka, pakai mode
demo (hanya untuk headless): `KOPI_DEMO=menu` (dropdown + toast),
`dialog`, `full` (jendela fullscreen), atau `tabs` (tab LIGHT).

```sh
KOPI_DEMO=menu ./test_headless.sh 6 /data/data/com.termux/files/usr/tmp/opencode/menu.ppm
```

## Struktur

```
android3d/
├── app/
│   ├── AndroidManifest.xml
│   ├── assets/                 viewer.kbc + models/ + fonts/ui.kfa
│   ├── res/mipmap-*/           ikon
│   └── src/
│       ├── com/rinnejay/kopi3d/MainActivity.java
│       └── com/rinnejay/kopiide/AndroidKopiVM.java
├── jniLibs/arm64-v8a/libkopivm.so
├── src/Viewer.kop              aplikasi Kopi
├── tools/                      ikon, konversi PPM, pack_kcm.py
├── build_apk.sh
├── test_headless.sh
├── test_aa.sh
└── test_shader_cache.sh
```

`AndroidKopiVM` sengaja tetap di paket `com.rinnejay.kopiide` agar nama
simbol JNI di `vm-android/kopivm_android.c` langsung cocok tanpa diubah.

## Catatan

- Semua pengaturan jendela dikendalikan **program Kopi**, bukan Java:
  fullscreen/immersive, gambar sampai area poni, orientasi, refresh rate,
  dan layar tetap menyala diminta lewat `Net.platform(op, a, b)`
  (lihat bagian awal `Viewer.kop`). VM native meneruskannya ke host
  Android; `MainActivity` hanya menyediakan Surface + input.
  - `op` 1 = fullscreen (`a`: 0/1)
  - `op` 2 = refresh (`a`: Hz, 0 = mode tertinggi)
  - `op` 3 = orientasi (`a`: 0 unspecified, 1 landscape, 2 portrait,
    3 reverse-landscape, 4 reverse-portrait, 5 sensor-landscape,
    6 sensor-portrait, 7 full-sensor)
  - `op` 4 = keep-screen-on (`a`: 0/1)
- Aplikasi berjalan *landscape*, immersive fullscreen, dan menahan
  layar tetap menyala.
- Saat Activity pause, surface Android hilang → VM otomatis pindah ke
  pbuffer 1x1 dan berhenti merender (`Net.glSize() == -1`), lalu resume
  ke surface baru tanpa kehilangan tekstur/konteks GL.
- Verifikasi lokal hanya lewat render headless + inspeksi APK; `adb`/
  `pm` tidak tersedia di lingkungan ini.
- Jika aplikasi crash di perangkat, stack trace ditulis ke
  `Android/data/com.rinnejay.kopi3d/files/crash.txt`.
