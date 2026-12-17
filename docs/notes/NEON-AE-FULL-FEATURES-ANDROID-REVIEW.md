Berikut rencana teknis dan konsultasi arsitektur untuk **Kinema** berdasarkan inspeksi langsung kode saat ini ([README.md](file:///C:/Users/Jack/kinema/README.md), [lib.rs](file:///C:/Users/Jack/kinema/crates/core/src/lib.rs), [project.rs](file:///C:/Users/Jack/kinema/crates/core/src/project.rs), [property.rs](file:///C:/Users/Jack/kinema/crates/core/src/property.rs), [render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs), [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs), [main.rs](file:///C:/Users/Jack/kinema/crates/app/src/main.rs)).

---

## 1. Peta Fitur After Effects (Komprehensif & Terkelompok)

Pengelompokan berikut memisahkan mana yang **Wajib Ada** (memberi ~80% kebutuhan *2D motion graphics* & konten mobile/Shorts) dan mana yang **Nice-to-Have / Advanced**.

### 1.1 Project, Composition & Asset Management
- **Wajib Ada**: Multi-composition; preset resolusi & FPS (9:16 `1080×1920`, 16:9 `1920×1080`, 1:1 `1080×1080`, 24/30/60 fps); background color/transparan; Asset Bin (import PNG/JPEG/WebP, MP3/WAV, TTF/OTF, MP4); format proyek portabel (mis. `.kinema` zip bundle agar media & font ikut terbawa).
- **Nice-to-Have / Advanced**: Proxy workflow otomatis (video 4K → 720p saat edit); relink missing footage; Watch Folders; Dynamic Link; Collect Files lintas mesin; Team Projects / Collaboration *(tidak relevan untuk solo v1.0)*.

### 1.2 Layer Types
- **Wajib Ada**: `Solid`, `Shape` (Rect/Ellipse/Polystar/Bezier Path), `Text`, `Image`, `Audio`, `Null Object` (kontroler tanpa visual), `Precomp` (nested comp), `Adjustment Layer` (efek berlaku ke semua layer di bawahnya).
- **Nice-to-Have / Advanced**: `Video` footage layer (dengan audio & trim), `Guide Layer` (tampil di preview, tidak ikut render export), `Camera` & `Light` (3D), `3D Model` (`.glb`/`.obj`).

### 1.3 Transform & Layer Controls
- **Wajib Ada**: Anchor Point, Position, Scale (dengan tombol kunci rasio X/Y), Rotation, Opacity; In/Out trim bar; Split layer di playhead; Duplicate & reorder z-index; Hide/Solo/Lock; snapping ke tepi/tengah kanvas (*alignment & safe margin*).
- **Nice-to-Have / Advanced**: Motion Blur per layer (shutter angle & samples saat export); Separate Dimensions (pisah Position X dan Y agar punya kurva easing sendiri); Shy layers; Collapse Transformations / Continuously Rasterize; 3D Transform (Z Position, Orientation, X/Y/Z Rotation).

### 1.4 Keyframes, Timeline & Graph Editor
- **Wajib Ada**: Interpolasi Linear, Hold, dan **Cubic Bezier** (dengan handle yang bisa ditarik); **Graph Editor** (kurva kecepatan/nilai + preset cepat: *Ease In/Out, Expo, Back/Overshoot, Spring*); multi-select, geser, copy-paste, dan time-reverse keyframe; zoom/pan timeline; layer/comp markers (mis. penanda beat musik).
- **Nice-to-Have / Advanced**: Spatial Bezier path (lintasan Position melengkung di viewer + Auto-Orient along path); Roving Across Time; Time Remapping (speed ramp/freeze frame pada video/precomp); Optical Flow frame blending.

### 1.5 Shapes & Vector Graphics
- **Wajib Ada**: Parametric shapes (Rectangle + corner radius animatable, Ellipse, Polystar); Custom Bezier Path (Pen tool sederhana: tambah/edit titik & handle); Fill (solid + linear/radial gradient); Stroke (width, color, cap/join, dashed line); **Trim Paths** (Start, End, Offset — sangat vital untuk animasi garis, ikon, dan UI).
- **Nice-to-Have / Advanced**: Repeater (duplikasi radial/grid animatable); Round Corners modifier; Merge Paths (boolean union/subtract); Offset Paths; Wiggle Paths; Twist / Pucker & Bloat; import SVG / `.ai`.

### 1.6 Masks, Track Mattes & Blending Modes
- **Wajib Ada**: Mask pada layer (Rect/Ellipse/Bezier Path, mode Add/Subtract, Feather, Expansion, Opacity, Invert — contoh: *text reveal* keluar dari kotak tak terlihat); **Track Matte** (Alpha Matte & Luma Matte + Inverted — contoh: gambar tampil hanya di dalam bentuk teks); Blending modes inti: `Normal`, `Multiply`, `Screen`, `Overlay`, `Add`, `Soft Light`, `Difference`.
- **Nice-to-Have / Advanced**: 30+ blending modes lengkap (`Color Dodge`, `Hard Mix`, `Luminosity`, dll.); Mask Path animation (morphing); Variable Mask Feather; Preserve Underlying Transparency; AI Rotobrush / foreground segmentation.

### 1.7 Text & Typography
- **Wajib Ada**: Point & Box text; custom font `.ttf`/`.otf` + font bawaan; Font Size, Color, Alignment, Tracking (letter spacing), Leading (line height); Stroke/Outline & Drop Shadow; **Text Animator dasar** (Range Selector Start/End/Offset berdasarkan karakter atau kata untuk Position/Scale/Rotation/Opacity — contoh: *kinetic typography* & subtitle animasi).
- **Nice-to-Have / Advanced**: Text on a Path (teks melengkung mengikuti bezier); Per-character 3D; Variable Font axes animatable; kompleksitas OpenType/ligature/RTL/mixed BiDi penuh; Emoji berwarna (COLR/sbix).

### 1.8 Effects & Presets
- **Wajib Ada**: Arsitektur **Effect Stack** (berurutan per layer, parameter animatable, bisa di-bypass, bisa simpan preset):
  - *Blur*: Gaussian Blur, Directional/Motion Blur.
  - *Stylize / Glow*: Glow, Drop Shadow, Outline/Stroke, Vignette, Chromatic Aberration (RGB Split), Mosaic/Pixelate.
  - *Color*: Brightness/Contrast, Hue/Saturation, Exposure/Gamma, Tint, Fill, Curves/Levels.
  - *Distort & Transition*: Wave Warp, Turbulent Displace, Glitch/Displacement Map, Linear/Radial Wipe.
- **Nice-to-Have / Advanced**: Chroma Key / Keylight pro; Particle system (Particular/CC Particle World); Camera Lens Blur (bokeh fisik); Warp Stabilizer; Content-Aware Fill; 32-bit float linear/ACES color pipeline; ekosistem plugin pihak ketiga.

### 1.9 Parenting, Null Objects & Precompositions
- **Wajib Ada**: **Parenting** (`parent_id`, mewarisi transform posisi/skala/rotasi dari induk, plus deteksi siklus); **Null Object** (untuk rig kamera 2D palsu: zoom/shake banyak layer sekaligus); **Precompose** (menggabungkan beberapa layer jadi satu nested comp yang bisa diberi efek/mask bersama).
- **Nice-to-Have / Advanced**: Puppet Pin / Mesh Deformation; IK rigging karakter (ala Duik); Master Properties / Essential Graphics (mengubah parameter isi precomp dari luar).

### 1.10 Audio & Sync
- **Wajib Ada**: Import MP3/WAV; preview **waveform** di timeline; playback audio sinkron dengan playhead; Volume & Fade In/Out animatable; audio beat markers; muxing audio ke export MP4.
- **Nice-to-Have / Advanced**: Audio Spectrum / Audio Waveform visual generator (reaktif musik); EQ/Reverb/Pitch shift; multi-channel surround.

### 1.11 3D Layers, Camera & Lights
- **Wajib Ada (versi praktis mobile)**: *2.5D perspective tilt / card flip* (proyeksi perspektif per-layer tanpa Z-buffer global) sudah menutup sebagian besar kebutuhan transisi Shorts.
- **Nice-to-Have / Advanced**: True 3D layer intersection (Z-buffer), 3D Camera (FOV, Depth of Field), Spot/Point/Ambient Lights + Cast Shadows, Cinema 4D / Advanced 3D renderer.

### 1.12 Expressions & Automation
- **Wajib Ada (pendekatan mobile)**: **No-Code Motion Behaviors / Modifiers** yang ditempel ke properti (contoh: `Wiggle(freq, amp)`, `LoopOut(cycle/pingpong)`, `Overshoot/Spring`, `Number Counter` untuk teks angka). Jauh lebih cepat dan ergonomis di HP dibanding mengetik JavaScript.
- **Nice-to-Have / Advanced**: Full JavaScript/Rhai expression engine (`thisComp.layer()`, `time`, `valueAtTime()`), scripting/macro UI.

### 1.13 Tracking, Stabilizing & Keying
- **Wajib Ada**: *(Tidak wajib untuk v1.0 2D motion graphics)*.
- **Nice-to-Have / Advanced**: 2D Point Tracker (tempel teks ke objek bergerak); Planar Tracker (Mocha-style); Simple Chroma Key (green screen); 3D Camera Tracker.

### 1.14 Render Queue, Export & Caching
- **Wajib Ada**: Export **MP4 (H.264 + AAC)** (720p/1080p, 30/60fps, pilih bitrate); Export **PNG Sequence** & single PNG frame (dukungan alpha transparan); preview resolution scale (`Full`, `Half`, `Quarter`); progress bar + cancel; simpan langsung ke Galeri Android.
- **Nice-to-Have / Advanced**: Export WebM/VP9 dengan alpha, GIF/WebP animasi; Render Queue batch banyak comp; ProRes/DNxHR/EXR; RAM/disk cache persisten; headless CLI renderer.

---

## 2. Realitas "Semua Fitur AE" & Target yang Layak

### Mengapa Replikasi 1:1 After Effects Tidak Realistis untuk Solo/Tim Kecil di Mobile
1. **Skala 30+ tahun rekayasa**: AE adalah gabungan dari minimal 8 *engine* besar yang masing-masing biasanya dikerjakan tim terpisah: *vector engine*, *32-bit color-managed compositor*, *3D renderer*, *video/audio NLE decoder*, *JS expression VM*, *computer vision/ML* (Rotobrush, 3D Camera Tracker, Content-Aware Fill), *particle simulator*, dan *C++ plugin SDK*.
2. **Batas fisik & OS Android**:
   - **Thermal throttling**: Render CPU/GPU berat terus-menerus selama 2–5 menit menurunkan clock HP hingga 40–60%.
   - **Memori (LMK / OOM Killer)**: HP kelas menengah (4–6 GB RAM) agresif membunuh app jika penggunaan RAM menembus ~800 MB–1.5 GB.
   - **Fragmentasi driver GPU**: Driver Vulkan di Mali/PowerVR/Adreno lawas memiliki perilaku tidak konsisten pada compute shader kompleks.
3. **Ergonomi layar sentuh**: AE dibangun untuk layar ≥24 inci, presisi kursor 1px, dan ratusan shortcut keyboard. Memindahkan UI AE mentah-mentah ke layar 6 inci akan menghasilkan aplikasi yang tidak nyaman dipakai.
4. **Lisensi codec & plugin**: Ekosistem AE bertumpu pada plugin C++ tertutup (Particular, Element 3D, Sapphire) dan codec berlisensi (ProRes, software H.264/H.265).

### Target "AE-like" yang Realistis & Bernilai Tinggi untuk Kinema
> **Target v1.0**: *"2D Motion Graphics & Compositing Studio bergaya After Effects (kelas Alight Motion / NodeVideo 2D) — ringan, deterministik, offline-first, 100% portabel antara Desktop dan Android."*

Artinya:
- **Fokus 2D presisi tinggi**: Keyframe + Graph Editor yang enak dipakai, Vector Shapes + Trim Paths, Kinetic Typography, Masks/Track Mattes, Parenting/Precomp, 15–20 efek inti, Audio sync, dan Export MP4/PNG cepat via hardware HP.
- **Bukan target v1.0**: Full 3D scene/lighting, Rotobrush/AI tracking, JavaScript expression IDE penuh, color grading 32-bit ACES, atau video editing multi-track panjang 30 menit (fokus durasi 5 detik – 3 menit).

---

## 3. Strategi Build di Android (Kinema)

### 3.1 Evaluasi Arsitektur Lapis Saat Ini (`core` vs `app`)
Pemisahan `crates/core` (tanpa GUI) dan `crates/app` di Kinema **sudah tepat**, namun sebelum menambah banyak fitur, beberapa hal di kode saat ini **wajib dikunci/direfaktor** agar tidak terjadi rework besar:

1. **Pecah tanggung jawab menjadi 4 lapis/crate**:
   - `crates/core`: Data model (`Project`, `Comp`, `Layer`, `Property`, `EffectSpec`), evaluasi nilai per `Tick`, migrasi JSON, validasi graph (parenting/precomp cycle check). Tetap *pure Rust* tanpa IO/GUI.
   - `crates/render`: Engine rasterisasi & compositing (`tiny-skia` → hybrid `wgpu`), effect pipeline, text layout (`cosmic-text`), dan `AssetStore` (decoded images, fonts, audio waveforms).
   - `crates/platform`: Trait abstraksi OS (`StorageProvider`, `FontProvider`, `VideoEncoder`, `AudioPlayer`) — implementasi Desktop (`std::fs`, `cpal`, CLI/encoder) vs Android (JNI ke Kotlin: SAF, `MediaStore`, `MediaCodec`, `Oboe`).
   - `crates/app`: UI `egui`/`eframe` dengan dua mode layout (*Desktop* dan *Mobile Touch*).
2. **Hal spesifik yang perlu dikunci di kode `crates/core` sekarang**:
   - **Satuan waktu konsisten**: Di [project.rs](file:///C:/Users/Jack/kinema/crates/core/src/project.rs#L61-L62), `in_point`, `out_point`, dan `duration` masih `f64` detik, sedangkan `Key.time` di [property.rs](file:///C:/Users/Jack/kinema/crates/core/src/property.rs#L44) sudah `i64` tick (`60_000/s`). Konversikan semua batas waktu internal ke `Tick` (`i64`) agar split/trim/snap bebas *floating-point drift*.
   - **Relaksasi `Lerp` & ekstensi `Key<T>`**: Di [property.rs](file:///C:/Users/Jack/kinema/crates/core/src/property.rs#L8), `pub trait Lerp: Copy` menghalangi tipe heap seperti `BezierPath` atau `TextDoc` menjadi `Property<T>`. Ubah ke `Lerp: Clone` dan tambahkan field opsional bezier tangent (`#[serde(default)]`) pada `Key<T>` sekarang. Juga ubah `Layer.color` menjadi `Property<[f32; 4]>` (`Lerp` untuk `[f32; 4]` sudah ada!).
   - **Pisahkan binary aset dari `Project`**: Di [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L102), undo menyimpan hingga 64 kali `self.project.clone()`. Ini tetap cepat dan aman *hanya jika* `Project` menyimpan `AssetId` + metadata ringan, sedangkan piksel gambar/font/audio tinggal di `AssetStore` terpisah.
   - **Tanda tangan renderer & transform matrix**: Di [render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L83), `render(comp: &Comp, time: f64)` perlu diubah ke `render(project: &Project, assets: &AssetStore, comp_id: Id, time: Tick, opts: RenderOptions)` agar mendukung precomp, footage, dan `preview_scale`. Ganti struct `Inverse` ([render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L23-L58)) ke `glam::Affine2` agar parenting chain + bounding-box culling + on-canvas gizmo memakai satu sumber matematika.

### 3.2 Stack UI Android: Tetap `egui`/`eframe` + `android-activity`?
- **Rekomendasi v0.x – v1.0: Tetap `eframe` + `egui` + `android-activity` (backend `game-activity`, BUKAN `native-activity`) + Thin Kotlin/Gradle Shell.**
  - *Alasan*: Satu basis kode UI untuk Desktop & Android, iterasi super cepat di desktop (`cargo run -p kinema-app`), dan menggambar timeline, waveform, bezier path, serta graph editor di `egui::Painter` jauh lebih ringkas daripada custom View Android.
  - *Kenapa `game-activity`*: Menangani IME/soft-keyboard, lifecycle, dan *window insets* (notch/gesture bar) jauh lebih baik daripada `native-activity` murni, serta memudahkan pemanggilan API Android (SAF, `MediaCodec`, `MediaStore`, Foreground Service) lewat Kotlin + JNI.
  - *Wajib Adaptive UI*: Layout saat ini di [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L581-L589) (`SidePanel::left(330.0)`) tidak muat di layar HP portrait (lebar logis 360–412 dp). Di mobile, ubah otomatis menjadi: **Top Bar tipis → Viewer (45% tinggi) → Transport/Tool Strip → Timeline (35–40%) → Contextual Bottom Sheet** (Properties, Effects, Graph Editor, Add Layer muncul saat dibutuhkan).
  - *Opsi masa depan (v2.0)*: Jika suatu saat ingin UI 100% native Jetpack Compose, arsitektur `core` + `render` tetap 100% bisa dipakai ulang via UniFFI/JNI.

### 3.3 Strategi Rendering: CPU Sekarang vs `tiny-skia` vs `wgpu`
- **CPU loop saat ini ([render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L86-L115))**: Mengalokasikan `vec![[f32; 4]; w * h]` (~33 MB/frame di 1080p) lalu iterasi semua piksel per layer secara skalar di **UI thread** tanpa anti-aliasing dan tanpa culling. Di HP, 5–10 layer 1080p akan turun ke ~1–3 FPS dan membekukan sentuhan.
- **Rekomendasi 2 Tahap**:
  1. **Tahap 1 (F0–F5): `tiny-skia` di Worker Thread**:
     - Pure Rust, SIMD ARM NEON otomatis di Android, anti-aliasing vector berkualitas tinggi, sudah punya stroke/dash/join, gradient, alpha mask, dan blend modes.
     - 100% deterministik antara unit test, Desktop, dan Android (tidak bergantung bug driver GPU).
     - Dengan *preview scale* `1/2` (540×960) atau `1/4` (270×480) + buffer pooling + bounding-box clipping, sangat mampu 30–60 FPS di HP menengah untuk 2D shapes/text/images.
  2. **Tahap 2 (F6): Hybrid `tiny-skia` + `wgpu` (GPU Compositor & Effects)**:
     - Begitu masuk efek berat (Gaussian Blur radius besar, Glow, Chromatic Aberration, Turbulent Displace, banyak layer 1080p), rasterisasi vector/text tetap pakai `tiny-skia` (di-cache sebagai tekstur), lalu compositing + shader efek dijalankan di GPU via `wgpu` (backend Vulkan dengan fallback GLES3 untuk HP lawas). Pertahankan fallback CPU untuk unit test & device bermasalah.

### 3.4 Penyimpanan File (Android Scoped Storage / SAF)
- Kode saat ini (`std::fs::write(&self.path, ...)` di [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L146)) tidak akan bisa menulis ke storage publik di Android 10+ (API 29+).
- **Pola yang benar**:
  - **Working directory internal**: Simpan proyek aktif & auto-save di `Context.getFilesDir()/projects/<id>/` (akses `std::fs` penuh tanpa izin khusus).
  - **Import media & Open/Save `.kinema` eksternal**: Panggil **SAF** (`ACTION_OPEN_DOCUMENT`, `ACTION_CREATE_DOCUMENT`) dari Kotlin bridge; salin aset impor ke folder proyek internal agar tidak putus saat URI permission dicabut Android.
  - **Export Video/PNG ke Galeri**: Tulis melalui Android **`MediaStore`** (`MediaStore.Video.Media` / `MediaStore.Images.Media`) agar hasil export langsung muncul di Galeri tanpa izin storage lawas.

### 3.5 Input Sentuh (Gestur, Hit Target & Presisi)
- **Hit target minimum 44–48 dp** (saat ini checkbox, tombol `x`, `K`, dan strip tinggi 16–20px di [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L469-L658) terlalu kecil untuk jari).
- **Viewer**: 1 jari drag layer/gizmo handle; 2 jari pinch-zoom + pan (`ctx.input(|i| i.multi_touch())`); double-tap Fit; tombol lock/reset anchor.
- **Timeline**: 1 jari scrub playhead; 2 jari pinch horizontal zoom waktu; long-press + drag geser keyframe atau trim bar; snap radius **16–20 dp** (bukan `5.0` px seperti [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L657)).
- **Input presisi**: Sediakan tombol nudge `±1px` / `±1 frame`, slider lebar dengan mode fine-scrub (geser jari menjauh secara vertikal untuk perlambat sensitivitas), dan keypad angka.

### 3.6 Performa, Threading & Memori
- **Dedicated Render Worker Thread (Latest-Wins)**: UI thread *tidak pernah* memanggil `render()` secara sinkron seperti [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L174). Kirim `RenderRequest { rev, snapshot, time, scale }`; jika request baru datang saat worker sibuk, batalkan/lewati frame lama.
- **Adaptive Preview Scale**: Otomatis turun ke `1/2` atau `1/4` saat scrub/drag/playback, lalu render ulang `1/1` saat berhenti (*idle*).
- **Reusable Buffers & Layer Cache**: Reuse `Pixmap` target agar tidak alokasi puluhan MB tiap frame; cache hasil rasterisasi layer yang properti kontennya tidak berubah antar frame.

### 3.7 Ukuran APK & Strategi Video Codec
- **Jangan bundle FFmpeg penuh** (menambah 15–30 MB, risiko lisensi GPL/LGPL, dan software encoding lambat/panas di HP).
- **Gunakan Android native `MediaCodec` + `MediaMuxer`** via JNI: tambahan ukuran **0 MB**, *hardware-accelerated* H.264 + AAC, hemat baterai, dan 5–10× lebih cepat dari software encoder.
- Optimasi ukuran Rust: `--release`, `lto = "thin"`, `strip = true`, `panic = "abort"`, distribusi AAB atau fokus ABI `arm64-v8a` (95%+ HP Android aktif).
- Estimasi ukuran APK v1.0 (`eframe` + `tiny-skia` + `cosmic-text` + `symphonia` + JNI `MediaCodec`): **~10–18 MB**.

### 3.8 Font & Text Rendering di Android
- Gunakan **`cosmic-text`** (dibangun di atas `rustybuzz` + `swash` + `fontdb`) di `crates/render`.
- **Strategi font Android**:
  1. Bundle 2–3 font open-source (SIL OFL) ringan di aset APK (mis. Inter, Montserrat, Roboto/Noto Sans) sebagai fallback deterministik lintas Desktop & Android.
  2. Muat font sistem Android dari `/system/fonts` secara *read-only* sebagai pilihan tambahan.
  3. Izinkan import `.ttf`/`.otf` via SAF dan simpan salinannya di dalam bundle proyek `.kinema`.

### 3.9 Batasan Praktis Android yang Wajib Ditangani
- **App Lifecycle**: Android bisa mematikan proses saat pindah aplikasi → wajib **auto-save draft** tiap beberapa detik & pada callback `onPause`.
- **Background Export**: Export video >15 detik harus dijalankan di **Android Foreground Service** (dengan notifikasi progress) agar OS tidak memutus proses saat layar mati.
- **Safe Area / Insets**: Hormati *notch*, *punch-hole*, dan *gesture navigation bar* agar toolbar/timeline tidak terpotong.

---

## 4. Roadmap Bertahap ke "Paritas Praktis" (F0–F7)

Urutan dirancang untuk **meminimalkan rework**: fondasi data model + `tiny-skia` + worker thread dikunci dulu (F0), lalu Android dijalankan lebih awal (F1) agar masalah touch/SAF/insets tidak menumpuk di akhir.

```mermaid
flowchart LR
    F0["F0: Core Hygiene & tiny-skia Worker"] --> F1["F1: Android Shell & Touch"]
    F1 --> F2["F2: Gizmo, Timeline Pro & Graph Editor"]
    F2 --> F3["F3: Shapes, Trim Paths, Text & Image"]
    F3 --> F4["F4: Masks, Mattes, Blend & Precomp"]
    F4 --> F5["F5: Audio & Export MP4/PNG Android"]
    F5 --> F6["F6: Effects, wgpu & Motion Behaviors"]
    F6 --> F7["F7: Video Layer, Motion Blur & Polish v1.0"]
```

| Fase | Fokus Utama | Kompleksitas | Dependensi | Deliverable Terukur |
| :--- | :--- | :---: | :--- | :--- |
| **F0** | **Fondasi Core, Schema Hygiene & Async `tiny-skia`**<br>• Semua waktu ke `Tick`, `Lerp: Clone`, `Key` bezier fields, `Layer.color` animatable, `AssetId` terpisah dari `Project`<br>• Ganti pixel loop `render.rs` → `tiny-skia` + `glam::Affine2` + `RenderOptions` (`preview_scale`)<br>• Pisah Render Worker Thread (latest-wins) + buffer reuse | **M** | — | Unit test core + render hijau; 1080p playback 30fps di desktop mulus tanpa blocking UI; anti-aliasing bersih. |
| **F1** | **Android Bootstrap & Responsive Touch Shell**<br>• `cargo-ndk` + Gradle wrapper (`GameActivity`), `android_main`, WindowInsets<br>• Adaptive mobile layout (Viewer atas, Timeline bawah, Bottom Sheet)<br>• Pinch zoom/pan viewer, touch target ≥48dp, auto-save internal + SAF open/save `.kinema` | **M** | F0 | APK `arm64-v8a` berjalan lancar di HP fisik; buat/edit/simpan/buka proyek via SAF tanpa crash saat rotate/pause. |
| **F2** | **On-Canvas Gizmo, Timeline Pro & Graph Editor**<br>• Transform handles di viewer (drag, scale, rotate, anchor, snap guides)<br>• Timeline zoom/pan, trim bar in/out, split, duplicate, reorder layer<br>• Multi-keyframe select/drag/copy-paste, Cubic Bezier easing + **Graph Editor** + preset kurva | **M–L** | F1 | **Milestone: "Editing nyaman di layar sentuh"** — mampu membuat animasi transisi & easing presisi 100% di HP tanpa keyboard. |
| **F3** | **Vector Shapes, Trim Paths, Text & Image Footage**<br>• Shape layer (Rect corner radius, Ellipse, Polystar, Pen/Bezier Path, Fill/Gradient, Stroke/Dash, **Trim Paths**)<br>• Text layer (`cosmic-text`, bundled + custom TTF, outline/shadow, basic range animator)<br>• Image layer (PNG/JPEG/WebP via SAF + `AssetStore`) + **Parenting & Null Object** | **L** | F0, F2 | Bisa membuat intro, lower-third, dan *kinetic typography* lengkap di HP dengan aset gambar & font custom. |
| **F4** | **Masks, Track Mattes, Blending & Precompositions**<br>• Layer Masks (Rect/Ellipse/Path, Add/Subtract, Feather, Expansion, Invert)<br>• Track Matte (Alpha & Luma) + 7 Blending Modes inti<br>• Nested **Precomp** (`LayerKind::Comp` + cycle check) & Adjustment Layer | **M–L** | F3 | Mampu membangun scene compositing berlapis (text reveal mask, reusable precomp component, additive glow overlay). |
| **F5** | **Audio Sync & Export Pipeline Android (MP4 / PNG)**<br>• Audio layer (MP3/WAV decode, waveform timeline, playback sync, volume/fade keyframe, beat markers)<br>• Headless deterministic frame exporter: PNG single/sequence (alpha) + **MP4 H.264/AAC via Android `MediaCodec`/`MediaMuxer`**<br>• Foreground Service + progress/cancel + simpan ke Galeri (`MediaStore`) | **L** | F1, F4 | **Milestone: "Export video/PNG di Android"** — export proyek 1080p 30/60fps ber-audio ke Galeri HP secara stabil di background. |
| **F6** | **Effects Stack, `wgpu` Acceleration & Behaviors**<br>• Effect Registry (Blur, Glow, Drop Shadow, Color, Vignette, Chromatic Aberration, Wave/Glitch, Wipe)<br>• Hybrid GPU compositor & shader efek (`wgpu` Vulkan/GLES3 + CPU fallback)<br>• No-code Motion Behaviors (`Wiggle`, `LoopOut`, `Overshoot/Spring`) + Preset library | **L** | F4, F5 | 15+ efek stackable berjalan lancar di preview 1/2 scale (30fps+) dan export 1080p bersih. |
| **F7** | **Video Footage, Motion Blur & Hardening v1.0**<br>• Video layer import (hardware decode `MediaCodec` + frame cache LRU)<br>• Export Motion Blur (multi-sample shutter angle)<br>• Crash recovery, memory budget profiler di HP 4GB RAM, audit lisensi | **M–L** | F5, F6 | Release Candidate Kinema v1.0 stabil untuk produksi konten Shorts/Reels harian. |

---

## 5. Top 25 Fitur Prioritas Tinggi untuk Kinema v1.0 di Android

Berikut 25 fitur dengan rasio dampak/usaha tertinggi untuk kreator mobile/Shorts, lengkap dengan dampaknya ke kode:

1. **Composition Presets (9:16, 16:9, 1:1) & Comp Settings UI**
   - *Model*: Tambah preset helper & edit `width`/`height`/`frame_rate`/`duration`/`background` (sudah ada di `Comp`, belum ada UI editnya).
   - *Render/App*: Modal Comp Settings + update ukuran texture/viewport secara dinamis.
2. **On-Canvas Transform Gizmo & Snap Guides**
   - *Model*: Pakai `Affine2` forward/inverse + bounding box lokal per `LayerKind`.
   - *Render/App*: Gambar kotak seleksi, 4 sudut scale, handle rotasi, crosshair anchor, dan garis snap tengah/tepi via `egui::Painter`; drag langsung menulis ke `Transform` lewat `begin_edit()`.
3. **Pinch-to-Zoom & Two-Finger Pan (Viewer & Timeline)**
   - *Model*: Tidak ada perubahan.
   - *Render/App*: Tambah `viewer_pan: Vec2`, `timeline_zoom`, `timeline_scroll`; baca `ctx.input(|i| i.multi_touch())` agar 2 jari tidak bentrok dengan 1 jari drag layer.
4. **Timeline Trim Bars (In/Out), Split, Duplicate & Reorder Layer**
   - *Model*: Konversi `in_point`/`out_point` ke `Tick`; tambah `start_time: Tick` (untuk offset precomp/audio/video); helper `split_layer(id, tick)`, `duplicate_layer(id)`, `move_layer(from, to)`.
   - *Render/App*: Render bar berwarna per layer dengan handle kiri/kanan ≥44dp dan tombol reorder/drag.
5. **Cubic Bezier Keyframe Easing + Mobile Graph Editor**
   - *Model*: Perluas `Key<T>` dengan `out_handle: [f32; 2]`, `in_handle: [f32; 2]` (default linear) + solver Newton-Raphson / LUT untuk kurva cubic bezier waktu.
   - *Render/App*: Bottom sheet Graph Editor dengan 2 handle sentuh besar + bar preset cepat (*Ease Out, Ease In-Out, Overshoot, Linear, Hold*).
6. **Multi-Keyframe Select, Drag, Copy/Paste & Snap**
   - *Model*: Helper batch `move_keys`, `delete_keys`, `copy_keys`/`paste_keys` berbasis offset `Tick`.
   - *Render/App*: Selection state `Vec<KeyRef>` di timeline; snap radius adaptif touch (18dp) ke playhead dan marker.
7. **`tiny-skia` Anti-Aliased Vector Renderer + Adaptive Preview Scale**
   - *Model*: `RenderOptions { scale: f32, quality: RenderQuality }`.
   - *Render/App*: Ganti per-pixel loop di [render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs) dengan `tiny_skia::Pixmap`, `PathBuilder`, `Paint`; otomatis `scale = 0.5` saat scrub/play dan `1.0` saat idle.
8. **Async Render Worker Thread + Layer/Buffer Caching**
   - *Model*: `Project` & `Comp` murah di-snapshot (`Arc` untuk data besar).
   - *Render/App*: Thread worker khusus dengan channel latest-wins; upload RGBA ke `egui::TextureHandle` hanya saat frame baru selesai.
9. **Shape Layer Lengkap (Corner Radius, Polystar, Custom Bezier Path, Fill/Gradient, Stroke/Dash)**
   - *Model*: `LayerKind::Shape(ShapeContent)` berisi `ShapePath` (parametric atau `Vec<BezierVertex>`), `FillStyle` (Solid/Linear/Radial Gradient), `StrokeStyle` (width, color, cap, join, dash — semua `Property<...>`).
   - *Render/App*: Rasterisasi via `tiny-skia`; editor titik bezier sederhana di viewer + inspector Fill/Stroke.
10. **Trim Paths Modifier pada Shape Layer**
    - *Model*: `TrimPaths { start: Property<f32>, end: Property<f32>, offset: Property<f32> }` pada `ShapeContent`.
    - *Render/App*: Flatten/subdivide kurva bezier berdasarkan panjang busur (*arc-length parameterization*) sebelum di-stroke `tiny-skia`.
11. **Text Layer (`cosmic-text`) + Custom Font Import + Outline/Shadow**
    - *Model*: `LayerKind::Text(TextLayer)` (string, `FontRef`, size, tracking, leading, align, box width, fill/stroke/shadow properties).
    - *Render/App*: Layout via `cosmic-text`, rasterisasi glyph ke path/pixmap, cache glyph per font/size; UI font picker (bundled + system + import SAF).
12. **Kinetic Text Animator (Per-Word / Per-Char Range Selector)**
    - *Model*: `TextAnimator { unit: Char|Word|Line, start: Property<f32>, end: Property<f32>, offset: Property<f32>, position_offset, scale, rotation, opacity }`.
    - *Render/App*: Terapkan transform lokal per glyph/cluster hasil layout `cosmic-text` berdasarkan bobot range selector (smooth falloff).
13. **Image Layer (PNG/JPEG/WebP) + `AssetStore` & Portable `.kinema` Bundle**
    - *Model*: `Project.assets: Vec<AssetMeta>` + `LayerKind::Image { asset_id: AssetId }`.
    - *Render/App*: Decode & downsample gambar raksasa (>2048px) saat load ke `AssetStore`; simpan `.kinema` sebagai arsip ZIP berisi `project.json` + `assets/` + `fonts/`.
14. **Parenting Hierarchy & Null Object Layer**
    - *Model*: Tambah `Layer.parent_id: Option<Id>` dan `LayerKind::Null`; fungsi `world_transform(comp, layer_id, time)` dengan deteksi siklus (*cycle guard*).
    - *Render/App*: Komposisi `Affine2` berantai di renderer & hit-test; dropdown Parent picker di inspector layer.
15. **Precomposition (Nested Comp) & Adjustment Layer**
    - *Model*: `LayerKind::Comp { comp_id: Id, start_offset: Tick }` + `LayerKind::Adjustment`; validasi graf comp agar tidak rekursif.
    - *Render/App*: Render sub-comp ke offscreen `Pixmap` (dengan cache per `(comp_id, local_tick, scale)`) lalu composite ke parent comp.
16. **Layer Masks (Rect/Ellipse/Bezier, Add/Subtract, Feather, Invert)**
    - *Model*: `Layer.masks: Vec<Mask>` (`path`, `mode`, `inverted`, `feather: Property<f32>`, `expansion: Property<f32>`, `opacity: Property<f32>`).
    - *Render/App*: Render mask ke single-channel `tiny_skia::Mask`, terapkan separable blur untuk feather, lalu kalikan ke alpha layer sebelum composite.
17. **Track Mattes (Alpha & Luma Matte)**
    - *Model*: `Layer.matte: Option<TrackMatte { source_layer_id: Id, mode: Alpha|AlphaInv|Luma|LumaInv }>`.
    - *Render/App*: Render matte layer ke buffer sementara (jangan tampilkan langsung di stack utama), ekstrak alpha/luma, aplikasikan ke layer target.
18. **Blending Modes Inti (Multiply, Screen, Overlay, Add, Soft Light, Difference)**
    - *Model*: `Layer.blend_mode: BlendMode` (default `Normal`).
    - *Render/App*: Map langsung ke `tiny_skia::BlendMode` (dan nantinya ke shader `wgpu`).
19. **Effect Registry & Core Effects (Gaussian Blur, Glow, Drop Shadow)**
    - *Model*: `Layer.effects: Vec<EffectInstance { id, kind: String, enabled, params: BTreeMap<String, Property<ParamValue>> }>`.
    - *Render/App*: Trait `Effect` di `crates/render` beroperasi pada offscreen layer buffer (dengan *padding/expansion margin* agar blur/shadow tidak terpotong batas layer).
20. **Color & Stylize Effects (Brightness/Contrast, Hue/Sat, Tint, Fill, Vignette, Chromatic Aberration, Wave/Glitch, Wipe)**
    - *Model*: Memakai `EffectInstance` yang sama tanpa ubah skema `Layer`.
    - *Render/App*: Implementasi SIMD-friendly CPU pass dulu, lalu dipindah ke fragment shader `wgpu` di F6.
21. **Motion Behaviors / No-Code Expressions (Wiggle, LoopOut, Overshoot/Spring)**
    - *Model*: `Property<T>.modifiers: Vec<Behavior>` dievaluasi secara deterministik sesudah interpolasi keyframe (seed tetap berdasarkan `layer.id` + `prop_id` agar Wiggle tidak acak antar render!).
    - *Render/App*: UI "+ Add Behavior" di samping setiap properti (tanpa mengetik kode).
22. **Audio Layer (MP3/WAV) + Waveform Timeline + Beat Markers**
    - *Model*: `LayerKind::Audio { asset_id, gain: Property<f32>, muted }` + `Comp.markers: Vec<Marker { time: Tick, label, color }>`.
    - *Render/App*: Decode audio via `symphonia` (atau Android `MediaExtractor`), bangun peak-waveform cache untuk digambar di strip timeline, playback via `oboe` (Android) / `cpal` (desktop) dengan master clock audio agar tidak desync.
23. **Export MP4 (H.264 + AAC) via Android `MediaCodec`/`MediaMuxer` + Save ke Galeri**
    - *Model*: `ExportPreset { width, height, fps, bitrate, format }`.
    - *Render/App*: Loop deterministik `frame = 0..total_frames` → kirim frame RGBA/NV12 ke `MediaCodec` encoder via JNI → mux dengan audio AAC lewat `MediaMuxer` → simpan ke `MediaStore.Video`.
24. **Export PNG Sequence / Single Frame PNG (Alpha Transparan) + Foreground Service**
    - *Model*: Opsi `transparent_bg: bool` pada `ExportPreset`.
    - *Render/App*: Encode PNG via crate `png` (Rust murni); di Android jalankan export di Foreground Service agar tahan layar mati, tampilkan progress + tombol Cancel.
25. **Auto-Save Draft, Crash Recovery & SAF Import/Export `.kinema`**
    - *Model*: Metadata `dirty` flag + format bundle `.kinema` berversi.
    - *Render/App*: Auto-save debounced ke internal storage + hook `onPause`; Kotlin SAF bridge untuk Share/Import/Export proyek.

---

## 6. Risiko Terbesar & Mitigasi Konkret

| Risiko | Dampak Jika Diabaikan | Mitigasi Konkret |
| :--- | :--- | :--- |
| **1. Kerapuhan Format Proyek (Breaking Schema)** | Update aplikasi membuat proyek lama user gagal dibuka atau animasi bergeser. | • Gunakan `schema_version` + fungsi migrasi berjenjang (`v1→v2→v3`) + `#[serde(default)]` pada setiap field baru.<br>• Tambah **golden JSON fixture tests** di `crates/core` untuk setiap versi skema agar migrasi lama tidak pernah rusak.<br>• Simpan proyek ekspor sebagai `.kinema` ZIP bundle (`project.json` + `assets/` + `fonts/`), bukan path absolut lokal. |
| **2. Performa, Thermal Throttling & OOM Android** | Preview patah-patah, HP panas, atau app langsung force-close dibunuh Android LMK. | • Pisahkan `AssetStore` dari `Project` agar 64 snapshot undo tidak menyalin bitmap.<br>• Downsample otomatis aset gambar >2048px untuk preview; pasang hard cap LRU cache (mis. 150–250 MB).<br>• Reuse `Pixmap` buffer + preview scale otomatis `1/2` / `1/4` saat scrub + batasi thread render worker (mis. 2–4 core, sisakan core untuk UI/thermal). |
| **3. Kompatibilitas Font & Text Shaping** | Proyek yang dibuat di HP A / Desktop berubah layout atau kotak kosong (`□□□`) saat dibuka di HP B. | • Bundle 2–3 font SIL OFL di APK sebagai fallback pasti.<br>• Gunakan `cosmic-text` (`rustybuzz`) di semua platform agar metrics & shaping identik.<br>• Saat export bundle `.kinema`, sertakan opsi embed font custom + tampilkan banner *Missing Font* dengan pilihan substitusi yang jelas. |
| **4. Efek Berat & Fragmentasi Driver GPU** | Gaussian Blur/Glow besar melambat di CPU, tapi shader Vulkan bisa crash di GPU Mali/PowerVR tua. | • Gunakan separable 2-pass blur / Dual Kawase downsample blur (kompleksitas $O(r)$ → $O(1)$ per pass).<br>• Di `wgpu`, aktifkan fallback GLES3 + opsi *Safe Mode (CPU Render)* di Settings jika inisialisasi GPU gagal.<br>• Pisahkan kualitas Preview (fast approximation) vs Export (full accuracy). |
| **5. Desync Audio–Video saat Playback & Export** | Animasi beat-sync meleset beberapa frame dari musik setelah di-export. | • Saat playback, jadikan **audio clock** sebagai sumber waktu utama (bukan hanya `stable_dt` seperti [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L237)).<br>• Saat export, render *strictly deterministic* berdasarkan `frame_index` & `Tick` dengan PTS eksplisit ke `MediaCodec`, dan resample seluruh track audio ke format seragam `48 kHz stereo PCM` sebelum encode AAC. |
| **6. Lifecycle Android, IME & Background Kill** | Keyboard tidak muncul saat edit teks, timeline tertutup notch, atau export mati saat pindah ke WhatsApp. | • Wajib pakai `game-activity` + thin Kotlin wrapper (hindari `native-activity` murni).<br>• Baca `WindowInsets` untuk padding aman UI.<br>• Auto-save pada `onPause` + jalankan export video di Android **Foreground Service** dengan notifikasi progress. |
| **7. Lisensi Codec, Font & Dependency** | Risiko pelanggaran GPL/patent H.264 atau distribusi ilegal font sistem/komersial. | • Gunakan Android `MediaCodec`/`MediaMuxer` (menghindari patent & binary bloat software H.264/FFmpeg).<br>• Pasang `cargo-deny` di CI/build lokal untuk memblokir crate berlisensi GPL/AGPL tanpa sengaja.<br>• Jangan pernah meng-embed font dari `/system/fonts` ke file `.kinema` yang dibagikan; hanya embed font OFL atau font milik user dengan peringatan lisensi. |

---

### Ringkasan Langkah Pertama yang Disarankan
Jika rencana ini disetujui, eksekusi paling bersih dimulai dari **F0** di repo Kinema:
1. Kunci perubahan `crates/core` (`Tick` seragam, `Lerp: Clone`, `Key` bezier handles, `Layer.color` animatable, `AssetId`, `Affine2`).
2. Ganti renderer loop piksel di [render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs) ke `tiny-skia` + `RenderOptions` dan pindahkan eksekusinya ke worker thread di [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs).
3. Pastikan seluruh tes core & render hijau, baru masuk **F1** (`cargo-ndk` + `game-activity` Android bootstrap).

Apakah ada bagian dari prioritas fase (F0–F7), target fitur v1.0, atau pilihan stack Android (`eframe` + `game-activity` + `tiny-skia` → `wgpu` + `MediaCodec`) yang ingin Anda sesuaikan sebelum mulai membangun bertahap?

---STDERR---
