# Kopi Guys 3D — Complementary Reimagined Port

Proyek `kopi-guys` dengan renderer 3D **deferred GBuffer + multi-pass**
(OpenGL ES 3.2, dengan fallback forward untuk ES 2) yang memakai formula visual dari
shader pack **Complementary Reimagined r5.9.3** (lihat folder
`ComplementaryReimagined_r5.9.3/`).

Pack aslinya adalah pipeline **deferred** Minecraft (GBuffer + colortex + shadow map + TAA).
Pipeline inti pack sekarang benar-benar diimplementasikan: geometri ditulis ke GBuffer MRT,
lalu pass lighting fullscreen menghitung cahaya dari tekstur tersebut.

## Fitur game (Fall Guys clone)

- **Main menu** dengan preview 3D 8 bean, pilih 6 skin (CORAL/CYAN/GOLD/VIOLET/MINT/BLUE),
  banner **screenshot arena** (judul miring + nomor map + slogan berwarna aksen),
  tombol **PLAY**, **PILIH MAP**, dan **PAPAN SKOR**, plus rekor waktu terbaik sesi.
- **Layar PILIH MAP** (state 4): 8 kartu screenshot 16:9 dalam grid 4×2, kartu terpilih
  diberi bingkai aksen + label DIPILIH; navigasi A/D (kolom), W/S (baris), Enter main,
  Esc kembali. Map terpilih dipakai sebagai arena pertama kejuaraan.
- **Lintasan lebih luas**: 3 dek (lebar ±11,5 unit) dari z = −6 sampai z = 230,
  finish di z = 220. Ada 19 rintangan: spinner bar, blok bergerak, dan bumper memantul.
- **Papan skor** menampilkan rekor terbaik dan hasil lomba terakhir (nama + waktu).
- **Layar hasil** dengan klasemen 8 pelari, sorotan baris pemain, tombol ULANGI/MENU.
- **Animasi karakter ala Fall Guys**: langkah lebar dengan ayunan kaki besar, lengan
  pendek mengembang ke samping, badan bergoyang kiri-kanan (waddle) + goyang hadap,
  naik-turun tiap langkah, sepatu menapak datar, squash saat mendarat, stretch saat
  melayang, lean saat menikung, dan pose dive.
- **Fisika ragdoll saat benturan**: kena spinner/blok/bumper atau ditabrak bean lain
  membuat badan berputar di 3 sumbu, terpelanting, memantul di lantai, tangan-kaki
  menggelepar, lalu berdiri lagi dengan halus. Ada dorongan momentum antar-bean
  (kerumunan) dengan masa tenggang di garis start supaya tidak langsung jatuh.
- **Partikel 3D→2D**: konfeti saat mulai/finish, debu saat mendarat, bintang saat
  kena rintangan, plus screen-shake dan kilatan merah singkat.
- Kamera menu/result mengorbit halus; HUD waktu, posisi, progress bar, joystick analog,
  dan tombol JUMP/DIVE.

## Pipeline multi-pass
Engine Kopi sekarang punya API FBO/depth/MRT/lookup di `vm/gfx_gl.inc` + `Net`, sehingga
render dibagi menjadi:

1. **Shadow pass** — depth dari matahari di-render ke tekstur 1024² lalu di-pack ke RGB
   (24-bit) supaya portable tanpa `OES_depth_texture`. Sampling memakai PCF 3×3 + slope bias.
2. **Sky pass** (`ComplementaryGBuffer.skyBegin/drawLinear`) — langit dirender ke FBO
   **RGBA16F linear HDR** tanpa tonemap. Dipakai sebagai sumber warna langit/fog di lighting.
3. **Geometry pass → GBuffer MRT** (`ComplementaryRenderer3D.setGBuffer(1)`) — satu FBO dengan
   3 color attachment:
   - `RGBA8` albedo (linear, alpha 0 = latar langit, 1 = mesh)
   - `RGBA8` normal (encoded `n * 0.5 + 0.5`; **alpha = emissive 0..1**)
   - `RGBA32F` world position
   Ditambah depth renderbuffer 16-bit.
4. **Lighting pass** (`ComplementaryGBuffer.lighting`) — fullscreen quad membaca albedo,
   normal, posisi, langit HDR, dan shadow map; menjalankan `LightColor`, `ShadowFactor`,
   **cloud shadow**, **SSAO** (6 tap spiral dari buffer posisi/normal), **water** (refleksi
   langit screen-space + Fresnel + ripple + sun glint untuk mesh bertanda air), dan fog
   (jarak + altitude + rain). Pada jalur HDR output-nya **linear HDR** (tanpa
   tonemap); background (alpha 0) memakai langit linear apa adanya.
4b. **Volumetric light pass** (`ComplementaryGBuffer.volumetric`) — fullscreen quad
   setengah resolusi ray-march dari kamera (12 sampel, distribusi `t²`) menembus kabut.
   Tiap sampel diproyeksikan ke shadow map matahari (1 tap + dither ruang), lalu
   diakumulasi dengan bobot slice fog dan phase Henyey-Greenstein (`g=0.72`). Warna
   memakai `LightColor` yang sama dengan pass lighting. Piksel langit memakai arah sinar
   dari basis kamera; piksel mesh berhenti di world-position GBuffer sehingga objek
   benar-benar menghalangi shaft di belakangnya. Output setengah resolusi di-upsample
   bilinear oleh composite.
5. **Bright pass → bloom HDR** — scene HDR (RGBA16F) di-threshold (`uThresh=1.0`, HDR)
   ke buffer setengah resolusi RGBA16F, lalu Gaussian separable H/V.
6. **Composite pass** — tambah bloom **di ruang linear**, tambah volumetric, lalu
   `DoCompTonemap` + `DoBSLColorSaturation` (jalur HDR), + vignette + film grain
   (sekali per frame, bukan per material). Jalur LDR menambahkan volumetric setelah
   tonemap dengan gain yang meniru rolloff tonemap supaya area terang tidak putih.
   Overlay hujan/salju digambar di sini (screen-space, setelah tonemap, sebelum vignette).
6b. **FXAA pass** — composite menulis ke buffer LDR RGBA8 penuh, lalu FXAA 3.11
   (console/quality: luma edge detect, arah tepi, 4 tap blend) membaca buffer itu dan
   menulis ke framebuffer default. FXAA engine dimatikan (`Net.glSetAA(0)`) supaya tidak
   dobel. HUD digambar **setelah** FXAA sehingga teks tetap tajam. Kalau FBO/program FXAA
   gagal, composite langsung ke layar (tanpa antialias, tidak crash).
7. **HUD pass** — kembali ke framebuffer default. Tekstur scene dilepas dari unit 0 dulu
   supaya tombol HUD tidak mengambil isi scene.

Pass geometri/lighting memakai `#version 300 es` (butuh GLES3 / MRT). Sky, shadow, bloom,
dan composite tetap ES 1.00. Ada dua fallback otomatis:
- `glCreateFBOMRT` gagal (perangkat ES2) → jalur **forward** lama
  (`sceneBegin` + `sky.draw` + mesh forward).
- FBO scene HDR (`RGBA16F`) gagal → `post.hdr = 0`, tonemap kembali dilakukan di shader
  lighting/forward (`uTonemap`/`uMode`) dan bloom bekerja pada LDR.

Parity diuji headless dengan waktu dan `dt` tetap: deferred vs forward berbeda rata-rata
**< 0.4/255**; jalur HDR vs jalur LDR (termasuk volumetric) berbeda rata-rata
**0.71/255** (max ~78 hanya di belasan piksel tepi objek yang bergerak antar-run).
FXAA mengubah rata-rata **0.05/255** dengan ~900 piksel tepi berubah (max 116 pada
satu piksel tangga siluet) — menghaluskan tepi tanpa halo. Outlier lain hanya di tepi
siluet/specular akibat normal RGBA8.

## Yang sudah di-port

### Pencahayaan & atmosfer (shader 3D)
- `lib/colors/lightAndAmbientColors.glsl` — tint cahaya/ambient noon, sunset, night, rain
- `lib/colors/skyColors.glsl` — palet langit noon / sunset / night
- `lib/atmospherics/sky.glsl` — gradien `GetSky` + sunset band + fake ground scattering
- `lib/atmospherics/fog/mainFog.glsl` — atmospheric fog (jarak + altitude + rain)
- `program/composite5.glsl` — Lottes tonemap + sRGB (`LinearToRGB`) + BSL saturation/vibrance
  + dark desaturation + white path
- Uniform `skyColor` ala Iris/vanilla: warna biome dikali `clamp(2·SdotU + 0.5, 0, 1)`.
  (Sebelumnya keliru dikali `sunVisibility`, sehingga langit malam terlalu terang dan
  matahari terbit/terbenam kehilangan warna hangatnya.)
- Vignette + film grain dipindah ke composite supaya hanya diterapkan sekali per frame
- **Cloud shadows** prosedural (`CloudShadow` di shader lighting & forward): posisi dunia
  diproyeksikan ke lapisan awan (altitude 175) searah matahari, noise fbm yang sama dengan
  langit dievaluasi → bayangan awan bergerak konsisten dengan awan yang terlihat.
  Kekuatan 0.8, di-gate oleh `L.y` supaya tidak muncul saat matahari rendah.
- **SSAO** murah di shader lighting: 6 sampel spiral dari buffer posisi/normal GBuffer,
  menggelapkan ambient + sebagian cahaya langsung di krekungan/kontak (mis. bawah karakter).
- **Specular GGX/Cook-Torrance** (D_GGX + G_Schlick + F_Schlick) menggantikan Blinn-Phong;
  roughness diturunkan dari `specPower`. Fresnel membatasi firefly (`min(ggx,10)`).
- **Emissive per-material**: disimpan di alpha tekstur normal GBuffer (`uEmissive`), lalu
  ditambahkan di lighting/forward. Slime laut, gapura finish, dan bumper menyala; lebih kuat
  saat malam (`0.5 + 1.5·nightFactor`).
- **Air reflektif (laut)**: mesh bertanda air (`uWater`) menulis alpha albedo 0.75.
  Laut sekarang berupa **grid 340×480** (`ArenaBuilder.createOcean`) dengan gelombang
  vertex 3 komponen di shader GBuffer **dan** forward: posisi Y digeser sinus dan normal
  dihitung analitik dari turunan gelombang (bukan normal datar), jadi swell, specular,
  dan refleksi benar-benar bergerak. Di lighting, normal juga digerakkan ripple fbm,
  arah `reflect()` direproyeksikan ke tekstur langit HDR untuk refleksi **screen-space**,
  ditambah Fresnel, sun glint GGX, dan emissive. Tetap depth-correct karena dirender di
  jalur opaque GBuffer (ter-occlude deck/karakter). Air tidak ikut shadow pass (seperti
  pack asli: air tidak cast shadow) — sekaligus hemat ~6.5k triangle/frame.
- **Volumetric light ray-marched** (`lib/atmospherics/volumetricLight/volumetricLight.glsl`
  versi ringkas): 12 sampel per piksel setengah resolusi, uji shadow map, bobot fog +
  phase Henyey-Greenstein. Berbeda dari light shaft radial lama, cahaya benar-benar
  terhalang mesh (ray berhenti di world-position GBuffer) dan muncul sebagai haze/glow
  di sekitar matahari. Fallback forward ES2 tetap memakai radial blur lama.
- **FXAA 3.11** di pass terpisah: composite → buffer LDR → FXAA → layar, HUD setelahnya.
- **Wetness (permukaan basah)**: `rainFactor` menggelapkan albedo 14%, menurunkan roughness
  0.10, dan menaikkan specular 1.1×. Diterapkan identik di jalur deferred lighting dan
  forward, jadi genangan terlihat lebih gelap dan berkilau saat hujan.
- **Overlay cuaca screen-space** di composite: dua lapis streak hujan (miring, bergerak
  cepat) atau tiga lapis serpih salju (turun pelan + goyang sinusoidal). Intensitas
  diredupkan oleh luma scene supaya tidak menyala di langit gelap. Tidak memakai geometri
  atau FBO tambahan.

### Langit (`src/ComplementarySky.kop`, fullscreen quad)
- Gradien `GetSky` penuh (up/middle/down, sunset band, night colors)
- Awan prosedural bergerak (fbm, dua lapis: lapisan utama + lapisan tinggi tipis) dengan
  self-shadow ke arah matahari (`sunLit`) dan warna mengikuti waktu/rain
- Awan malam digelapkan + diberi tint biru bulan (`nightFactor`) supaya tidak putih terang
- Sun disk + glare (formula `glare`/`glareColor` dari pack)
- Moon disk (berlawanan arah matahari) + bintang berkelip
- Damping ground di bawah horizon (`doGround`) supaya void tidak berwarna aneh
- Alpha 0 di langit dipakai composite sebagai mask untuk light shaft (mesh alpha 1)
- Dither anti-banding + tonemap

### Bayangan (`ComplementaryRenderer3D` + pass shadow)
- Shadow map 1024² dari arah matahari, PCF 3×3
- Bias kecil + slope bias (`bias * (1 + 1.5·(1−NdotL))`) dan polygon offset di pass shadow
  untuk mencegah acne
- Polygon offset kecil pada plat wajah/mata/mahkota supaya tidak z-fighting dengan badan
  (depth renderbuffer 16-bit pada FBO scene/GBuffer)

### Geometri & normal
- Semua mesh memakai winding CCW-dari-luar sehingga normal Newell menghadap keluar.
  Sebelumnya top/bottom box, sisi cylinder, ring badan, sisi mahkota, dan keenam face kotak
  kaki terbalik → atap lintasan tidak kena matahari/cloud shadow dan karakter ter-shading
  salah. Semua sudah diperbaiki dan diverifikasi di siang/sunrise/sunset/malam.
- `ArenaBuilder.createOcean` memakai winding khusus (+Y) karena `Mesh.plane` bawaan
  menghasilkan normal −Y; grid laut diverifikasi terlihat dari atas (bukan culling).
- Posisi/target kamera di-lerp **in-place** (lihat catatan memori) supaya konvergen walau
  frame rate rendah.

### Siklus waktu & cuaca
`Main.update()` mengubah `timeOfDay` 0..1: `0=midnight, 0.25=sunrise, 0.5=noon, 0.75=sunset`
(mulai siang, satu hari ~10 menit). Tekan **N** untuk mengganti cuaca:
cerah → hujan (`rainFactor` target 0.92) → salju (0.78) → cerah. Transisi di-ease
(`dt*0.7`) supaya awan/cahaya tidak berkedip; label `RAIN`/`SNOW` muncul di HUD.
`rainFactor` juga bisa diatur langsung lewat `ComplementaryRenderer3D.setRainFactor`.

## File kunci
- `src/ComplementaryGBuffer.kop` — GBuffer MRT 3 attachment + sky FBO HDR + lighting pass
  + volumetric ray-march (`LightColor`, `ShadowFactor`, fog, tonemap, BSL) ber-`#version 300 es`
- `src/ComplementaryRenderer3D.kop` — shader forward + shader GBuffer ES3, upload mesh, shadow pass
- `src/ComplementaryDeferred.kop` — pass shadow, bright/blur bloom, composite, FXAA,
  overlay cuaca, semua FBO (scene/bloom/shadow/LDR)
- `src/ComplementarySky.kop` — quad fullscreen langit Complementary (`draw` tonemap / `drawLinear` HDR)
- `src/Main.kop` — state menu/play/result/scoreboard/pilih-map, skin, arena, animasi bean,
  orkestrasi pass, game loop, siklus waktu, screenshot frame 0/30/60
- `src/MapBanner.kop` — kartu banner: tekstur screenshot, bayangan, gradasi bawah, bingkai
  aksen. Pemuatan lazy (satu kartu per frame) supaya masuk menu tidak tersendat
- `assets/maps/map0..7.rgba` — screenshot 640×360×4 mentah (dipakai game, tanpa decode)
  + `map0..7.png` untuk dokumentasi/cadangan; dibuat ulang lewat `tools/capture_maps.sh`
- `lib/game/render/backend/GlesSubmit.kop` — `preallocSnapshots()` (buffer screenshot dialokasikan
  sebelum loop supaya aman dengan `memMark/memReset`)

## Cara Menjalankan
```sh
cd kopi-guys
../../bin/kopicc src/Main.kop -t vm -o build/kopi_guys_final.kbc
../../bin/kopivm build/kopi_guys_final.kbc
```
atau `./build.sh`.

### Build APK Android
Host Android (SurfaceView + JNI `libkopivm.so`) dan toolchain-nya dipakai ulang
dari project lain di repo ini — **tanpa mengunduh Android SDK**:
```sh
cd android
./build_apk.sh
```
- `android.jar` dari `~/kopi/android/sdk`, keystore dari
  `~/kopi/android/debug.keystore`, pola packaging dari `~/kopi/android3d`.
- Hasil: `android/dist/KopiGuys3D-1.0.apk` (package `com.rinnejay.kopiguys`,
  label "Kopi Guys 3D", `arm64-v8a`, minSdk 24, glEs 3.0), juga disalin ke
  `/storage/emulated/0/Download`.
- Saat jalan di Android, program meminta fullscreen + sensor-landscape +
  keep-screen-on lewat `Net.platform`; snapshot PPM otomatis dimatikan
  (deteksi CAPS host), jadi tidak ada tulis file `/build/...` di perangkat.
- Kontrol sentuh HUD tetap; keycode keyboard dipetakan ke kode PC
  (WASD/panah/Spasi/Shift/E/N/R) oleh `MainActivity`.
- Joystick kiri bersifat **analog**: arah 360° dan kecepatan mengikuti
  jauhnya kenop dari pusat (dead zone 14%), jadi mendorong sedikit =
  berjalan pelan. Tombol **JUMP/DIVE** di kanan punya area sentuh yang
  sama persis dengan gambar HUD, mendukung multi-touch (jari joystick
  dan jari tombol dipisah per pointer), dan menyala saat ditekan.
  Lompat punya buffer 0,13 detik agar tekanan sesaat sebelum mendarat
  tetap dijalankan.

Screenshot headless ditulis ke `build/kopiguys_smooth_frame{0,30,60}.ppm`.
Kontrol:
- **Menu**: ketuk swatch/panah untuk ganti skin, **PLAY** untuk mulai,
  **PAPAN SKOR** untuk melihat rekor. Keyboard: panah kiri/kanan ganti skin,
  Enter/Spasi main.
- **Lomba**: **WASD/panah** gerak, **Spasi** lompat, **Shift/E** dive,
  **R** ulangi lomba, **M/Esc** kembali ke menu, **N** ganti cuaca
  (cerah → hujan → salju). Sentuh: joystick kiri analog + tombol JUMP/DIVE.
- **Hasil**: **R/Spasi** ulangi, **M/Esc** menu. Tombol ULANGI/MENU bisa disentuh.
Konversi ke PNG dulu sebelum dilihat:
```sh
python3 ../../android3d/tools/ppm2png.py build/kopiguys_smooth_frame0.ppm build/frame0.png
```

> Setiap kali source shader berubah, hapus cache shader: `rm -f ~/.cache/kopi/*.ksb`.
> Kalau tidak, program lama yang sudah ter-cache akan dipakai lagi.

> Catatan memori: loop frame memakai `Net.memMark()/Net.memReset()` supaya arena VM tidak
> penuh setelah puluhan frame. Buffer screenshot dialokasikan sekali di awal lewat
> `GlesSubmit.preallocSnapshots()`. **Jangan menyimpan objek hasil `new` dari `update()`
> ke frame berikutnya** — arena-nya sudah di-reset. Posisi/target kamera di-lerp in-place
> di field `Vec3` yang sudah ada karena alasan ini.

## Batasan (jujur)
Tidak mungkin identik piksel-per-piksel dengan pack asli karena perbedaan arsitektur.
Yang **belum** ada:

- Refleksi air baru **refleksi langit** screen-space + Fresnel/ripple/glint; refleksi
  geometri (deck/karakter) via SSR penuh dan refraksi/translucency belum ada
- TAA (butuh history buffer) dan motion blur
- Volumetric light sudah ray-marched, tetapi hanya **12 sampel/piksel setengah resolusi**,
  jangkauan 128 unit, satu tap shadow + dither (belum ada pass denoise/bilateral);
  artinya shaft halus dan sedikit bergrain, bukan sehalus pack asli. Belum ada
  volumetric cloud/beam dari blocklight.
- Blocklight/lightmap voxel (emissive per-material sudah ada; lightmap dunia belum)
- Hand/held-light pass dan subsurface scattering
- Hujan/salju adalah **overlay screen-space**, bukan partikel 3D: tidak ada splash,
  riak genangan, atau akumulasi salju di permukaan. Efeknya hanya visual layar + wetness
  material + langit/cahaya mendung.
- FXAA menghaluskan tepi berdasarkan luma saja (bukan TAA); tepi sangat kontras masih bisa
  sedikit bergetar saat kamera bergerak.
- Bloom HDR sudah ada, tetapi masih **satu level** Gaussian (pack memakai mip-chain)
- SSAO masih 6 tap screen-space tanpa blur bilateral (belum sehalus pack)

FXAA internal engine dinonaktifkan (`Net.glSetAA(0)`) karena FBO-nya bentrok dengan
FBO shadow/scene/GBuffer buatan sendiri.

GBuffer memakai GLES3 (`glCreateFBOMRT`, `glDrawBuffers`) dan memerlukan
`EXT_color_buffer_float` untuk attachment posisi `RGBA32F`; perangkat uji
(Mali-G52 MC2, GLES 3.2) mendukung keduanya.
