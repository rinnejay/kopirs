# `kopi-obj-mtl-loader` — Wavefront `.obj` + `.mtl` untuk Kopi

Contoh proyek 3D di `examples/`: parser **Wavefront OBJ/MTL** yang terintegrasi
dengan pipeline render Kopi (`Mesh`, `Renderer3D`, `Camera3D`, `Png`,
`GlesSubmit`). Proyek ini juga menjadi tempat uji regresi loader sebelum
modulnya dipakai `lib/game/obj/`.

## Struktur

```text
examples/kopi-obj-mtl-loader/
├── build.sh                 # kompilasi + jalankan semua test/viewer (VM)
├── lib/game/obj/            # salinan paket loader (snapshot proyek)
│   ├── MtlMaterial.kop      # parser .mtl + upload tekstur GLES
│   ├── ObjModel.kop         # sub-mesh multi-material, AABB, render 2-pass
│   └── ObjReader.kop        # parser .obj (v, vt, vn, quad/N-gon, mtllib, usemtl, o, g, s)
├── examples/                # program uji & viewer
│   ├── obj_mtl_viewer.kop          # viewer 3D + GlesSubmit + Camera3D
│   ├── test_obj_mtl.kop            # unit test parser (tanpa GPU)
│   ├── test_real_obj_mtl.kop       # muat file OBJ/MTL sungguhan
│   ├── test_real_obj_mtl_viewer.kop# render 60 frame
│   └── test_classarr*.kop          # regresi class array / null
├── assets/models/           # sedan-sports + roda (OBJ/MTL/PNG)
└── build/                   # hasil kompilasi & snapshot .ppm/.png (git-ignore)
```

> Modul loader versi terbaru yang dipakai pustaka standar ada di
> `lib/game/obj/` repo ini (`ObjParser`, `ObjPart`, `MtlEntry`,
> `MtlLibrary`, `KcmModel`, …). Folder `lib/` di proyek contoh adalah
> salinan mandiri agar paket ini bisa dibagikan terpisah.

## Menjalankan

Dari root repo:

```sh
make                                   # pastikan kopicc & kopivm sudah ada
sh examples/kopi-obj-mtl-loader/build.sh
```

Script mencari `kopicc`/`kopivm` di root repo (dua tingkat di atas folder
proyek), lalu menjalankan semua test dan viewer ke `build/`. Hasil render
berupa snapshot `.ppm` (dan `.png` bila `ppm2png.kbc` tersedia).

Contoh manual:

```sh
cd examples/kopi-obj-mtl-loader
export KOPPATH=../../lib
../../bin/kopicc examples/test_real_obj_mtl.kop -t vm -o build/t.kbc
../../bin/kopivm build/t.kbc
```

## Pemakaian di program Kopi

```java
import ObjReader;
import ObjModel;
import Renderer3D;
import Camera3D;
import Mat4;
import GlesSubmit;

ObjModel model = ObjReader.fromFile("assets/models/mobil.obj");
model.normalizeToUnitBox();
model.uploadTextures(); // panggil setelah gs.init()

// Di dalam render loop:
model.draw(r3d, Mat4.rotationY(angle), cam, gs, (float)W, (float)H);
```

`ObjModel` menyimpan satu sub-mesh per material dan menggambar dua tahap
(opaque lalu transparan) memakai alpha dari `d`/`Tr` MTL.
