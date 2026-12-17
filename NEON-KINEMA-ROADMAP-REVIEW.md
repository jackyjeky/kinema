Berdasarkan pembacaan langsung atas [README.md](file:///C:/Users/Jack/kinema/README.md), [lib.rs](file:///C:/Users/Jack/kinema/crates/core/src/lib.rs), [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs), [main.rs](file:///C:/Users/Jack/kinema/crates/app/src/main.rs), [Cargo.toml (core)](file:///C:/Users/Jack/kinema/crates/core/Cargo.toml), dan [Cargo.toml (app)](file:///C:/Users/Jack/kinema/crates/app/Cargo.toml), fondasi MVP Kinema sudah bersih (pemisahan `core` tanpa GUI sudah tepat).

Namun, mengejar **"100% mirip After Effects tanpa kesalahan"** adalah jebakan. AE dibangun 30+ tahun oleh tim besar. Untuk solo dev / tim kecil, target yang tepat adalah **"80% workflow motion-graphics harian terasa familiar seperti AE, cepat, stabil, dan jalan mulus di Desktop + Android"**.

Berikut rekomendasi arsitektur dan roadmap konkret untuk 6 pertanyaan Anda.

---

### 1. Definisi “Cukup Mirip AE untuk Pengguna Umum” dalam 5 Milestone Terukur

Untuk pengguna umum (motion graphics 2D, explainer, Reels/Shorts, UI motion, intro/title), rasa “mirip AE” datang dari **6 hal inti**: manipulasi langsung di viewport, timeline + easing yang responsif, bentuk vektor/teks/gambar + mask, hierarki (parenting/precomp/blend), efek esensial (blur/color/glow/shadow), dan bisa *export* hasil nyata. Mereka **tidak** butuh 3D engine, expression JS penuh, planar tracker, atau rotoscope AI.

Urutan milestone (dari fondasi ke diferensiasi):

1. **Milestone 1 — Usable Motion Editor & Core Foundations *(Paling Berdampak)***
   - **Deliverable**:
     - Viewport direct manipulation: gizmo bounding box, drag untuk geser `Position`, handle `Scale`/`Rotation`, indikator `Anchor`, plus pan & zoom ke kursor.
     - Timeline interaktif: layer bar (`in_point`–`out_point`) bisa digeser/trim, keyframe bisa di-drag & diganti interpolasinya (`Linear`/`Hold`/`Ease`/cubic preset), reorder z-order layer.
     - Inspector lengkap untuk MVP: color picker animatable, edit ukuran shape, edit nama layer, dan Comp Settings.
     - Renderer anti-aliased + preview resolution (`Full`, `1/2`, `1/4`) + background render thread.
     - Fondasi data aman: `schema_version`, waktu berbasis integer tick, dan abstraksi storage.
   - **Ukuran selesai**: User bisa membuat animasi 5–10 detik multi-layer dengan gerakan halus **100% lewat UI** tanpa menyentuh JSON, preview lancar ≥30fps di 1/2 scale.

2. **Milestone 2 — Vector Paths, Basic Masks, Text/Image & PNG Export**
   - **Deliverable**:
     - Pen/Bezier path layer (Fill + Stroke), edit vertex & tangent handle di viewport, keyframe path dasar.
     - Mask per layer (`Add`/`Subtract`/`Intersect`, invert, opacity, feather ringan).
     - Text layer (font rasterizer pure-Rust) & Image layer dengan `AssetStore` terpisah dari undo snapshot.
     - Export PNG single frame & PNG sequence (menutup loop “buat → simpan hasil”).
   - **Ukuran selesai**: User bisa membuat lower-third / title card bertopeng (masked text reveal) dengan gambar/logo dan mengekspornya menjadi PNG sequence bersih.

3. **Milestone 3 — AE Motion Feel & Compositing Structure**
   - **Deliverable**:
     - Cubic-Bezier easing handles (Value/Speed Graph Editor ringan di panel timeline).
     - Parenting (`parent: Option<Id>`, world transform via `Affine2`) & Null layer.
     - Precomposition (layer merujuk `comp_id` lain + deteksi siklus).
     - Blend modes inti (`Normal`, `Add`, `Multiply`, `Screen`, `Overlay`) + Alpha/Luma Track Matte.
   - **Ukuran selesai**: Bisa membuat animasi kompleks bergaya AE (orbit/rig sederhana dengan parenting, precomp berulang, dan kurva easing kustom ala *Easy Ease*).

4. **Milestone 4 — Linear Effect Stack, RAM Preview & Video Export**
   - **Deliverable**:
     - `EffectRegistry` + stack efek per layer (dimulai dari: Box/Gaussian Blur, Brightness/Contrast/Hue-Sat/Tint, Drop Shadow, Glow, Transform).
     - LRU Frame Cache (RAM preview dengan indikator bar hijau di timeline seperti AE).
     - Export video MP4/WebM (desktop via sidecar/CLI FFmpeg atau encoder Rust bertahap; Android via MediaCodec nanti).
   - **Ukuran selesai**: User bisa menumpuk 3 efek animatable pada layer/precomp, memutar RAM preview real-time, lalu export MP4 siap pakai.

5. **Milestone 5 — Android Port & Touch Ergonomics**
   - **Deliverable**:
     - `android_main` (`cdylib` + `cargo-ndk`), integrasi SAF file picker, auto-save lifecycle.
     - Adaptive layout (mode layar kecil/HP berbasis bottom-sheet/tab vs docked desktop).
     - Multi-touch viewport (pinch-to-zoom, 2-finger pan) dan hit-target sentuh ≥40dp.
   - **Ukuran selesai**: Proyek `.kinema.json` yang dibuat di Windows dibuka di HP Android, diedit dengan gestur sentuh, diputar ≥24–30fps di preview 1/2, dan disimpan kembali tanpa error.

**Kenapa Milestone 1 paling berdampak sekarang?**
Saat ini di [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L502-L530) user belum bisa drag layer di viewer, belum bisa edit warna/in-out/interpolasi di UI, dan di [lib.rs](file:///C:/Users/Jack/kinema/crates/core/src/lib.rs#L446-L484) renderer masih hard-edge (`0.0`/`1.0`) serta mengulang loop penuh 2 juta piksel per layer secara sinkron di UI thread. Menambah Pen Tool atau Effect di atas kondisi ini hanya membuat fitur bertumpuk tapi tidak nyaman dipakai dan langsung lag.

---

### 2. Pendekatan Pragmatis Pen/Bezier Path + Mask Dasar di Rust/egui

#### Data Model
- **Simpan tangent sebagai offset relatif terhadap vertex** (seperti AE), sehingga saat vertex digeser, handle ikut bergerak otomatis:
  ```rust
  pub struct BezierVertex {
      pub pos: Vec2,
      pub in_tangent: Vec2,   // relatif terhadap pos
      pub out_tangent: Vec2,  // relatif terhadap pos
  }
  pub struct BezierPath {
      pub vertices: Vec<BezierVertex>,
      pub closed: bool,
  }
  pub enum MaskMode { Add, Subtract, Intersect }
  pub struct Mask {
      pub id: Id,
      pub name: String,
      pub path: Property<BezierPath>,
      pub mode: MaskMode,
      pub inverted: bool,
      pub opacity: Property<f32>,
      pub feather: Property<f32>,
      pub enabled: bool,
  }
  ```
- **Ubah trait `Lerp: Copy`** di [lib.rs](file:///C:/Users/Jack/kinema/crates/core/src/lib.rs#L29-L31) menjadi `Animatable: Clone` (`fn lerp(&self, other: &Self, t: f32) -> Self`), karena `BezierPath` memiliki `Vec` dan tidak bisa `Copy`.

#### Penyimpanan & Interpolasi Keyframe Path
- **Simpan langsung sebagai struktur JSON** (`Vec<BezierVertex>`), bukan string SVG path (SVG hanya untuk importer/exporter di masa depan).
- **Aturan interpolasi pragmatis**:
  - Jika `a.vertices.len() == b.vertices.len()` dan `a.closed == b.closed` → lerp `pos`, `in_tangent`, `out_tangent` per indeks.
  - Jika jumlah vertex berbeda → **fallback otomatis ke `Hold`** (jangan dulu membangun algoritma *vertex-count matching / topological morph* yang rumit). Jika suatu saat butuh morph beda jumlah titik, cukup lakukan *deterministic subdivision* saat evaluasi `at(t)` tanpa mengubah data keyframe asli.

#### Renderer & Hit-Test (Tanpa Overengineering)
- **Jangan tulis rasterizer bezier anti-aliased dari nol.** Gunakan **`tiny-skia`** di `kinema-core`: 100% pure Rust (mudah di-build ke Windows & Android ARM64), punya anti-aliasing, fill rule (`Winding`/`EvenOdd`), stroke, `Transform`, blend mode, dan `tiny_skia::Mask` bawaan.
- **Pipeline Mask**:
  1. Rasterisasi tiap mask aktif ke buffer alpha 1-channel (seukuran AABB layer, bukan full canvas).
  2. Gabungkan berdasarkan `MaskMode` (`Add`: saturating add/`max`, `Subtract`: `dst * (1 - m)`, `Intersect`: `min`), lalu terapkan `inverted` dan `opacity`.
  3. Untuk `feather > 0`: gunakan **3-pass separable box blur** pada buffer alpha 1-channel (kompleksitas $O(1)$ per piksel, visual hampir identik Gaussian, implementasi ~40 baris).
  4. Kalikan alpha hasil render layer dengan mask sebelum composite.
- **Hit-Test**:
  - *Body path*: flatten kurva ke polyline (toleransi ~1–2px) → cek AABB dulu → point-in-polygon (winding/even-odd).
  - *Handle/Vertex di egui*: proyeksikan vertex & tangent ke screen-space, prioritaskan hit: `Tangent Handle aktif > Vertex > Segmen (untuk tambah titik) > Layer Body`.

#### Risiko Utama & Mitigasi
| Risiko | Mitigasi |
|---|---|
| Jumlah vertex berbeda antar keyframe bikin crash/morph acak | Fallback `Hold` secara eksplisit + tampilkan peringatan halus di UI. |
| Feather besar bikin FPS anjlok saat scrubbing | Rasterisasi & blur mask hanya di AABB layer yang terpotong viewport + gunakan preview scale `1/2` atau `1/4` saat drag/play. |
| Klik Pen Tool bentrok dengan drag/select layer | Pisahkan `ToolMode` eksplisit (`Select`, `Pen`, `Hand`) sejak awal, jangan menebak intent dari klik tunggal. |
| Self-intersecting path tampak bolong tak terduga | Ekspos opsi `FillRule` (default `Winding`/Non-Zero, opsi `EvenOdd`). |

---

### 3. Arsitektur Renderer & Effects: CPU Sederhana vs Effect Graph

**Rekomendasi tegas: Tetap CPU renderer dulu, dan gunakan *Linear Effect Stack per layer* (bukan node/effect graph).**

Alasannya:
- Mental model After Effects memang **Layer Stack + Linear Effect Stack** per layer (ditambah Precomp & Adjustment Layer), bukan DAG node graph seperti Nuke/Fusion. Membangun node graph justru menjauhkan UX dari AE sekaligus menambah kompleksitas cycle detection, routing buffer, dan UI graph.
- Pindah ke GPU (`wgpu`) terlalu dini akan menggandakan beban kerja (harus menulis shader untuk tiap shape, mask, feather, text, blend, dan effect) serta membuka lubang bug berat di Android (kehilangan GPU context saat app *background/resume*).

**3 Langkah Konkret ke Depan:**
1. **Upgrade CPU Renderer ke `tiny-skia` + `RenderOptions`**
   - Tambahkan `RenderOptions { scale: f32, quality: Preview | Final }` ke `render(comp, tick, &opts)`.
   - Gunakan premultiplied RGBA buffer yang di-reuse (menghentikan alokasi ulang ~40MB/frame yang saat ini terjadi di [lib.rs](file:///C:/Users/Jack/kinema/crates/core/src/lib.rs#L449-L483)).
   - Terapkan AABB culling agar layer kecil tidak menyapu seluruh 1920×1080 piksel.
2. **Desain `EffectRegistry` Berbasis Linear Stack (Data-Driven)**
   - Kunci urutan evaluasi layer sejak awal (mengikuti AE):
     `Source Raster -> Masks (local space) -> Linear Effect Stack -> Layer Transform (Affine2) -> Opacity & BlendMode -> Comp Buffer`.
   - Model data efek disimpan sebagai `EffectInstance { id, kind: String, enabled: bool, params: BTreeMap<String, Property<ParamValue>> }` di `Layer.effects: Vec<EffectInstance>`.
   - Eksekutor di `core` berupa `trait EffectProcessor: Send + Sync` yang didaftarkan di `EffectRegistry`. Ini membuat serialisasi proyek terpisah bersih dari implementasi algoritma efek.
3. **Worker Thread + LRU Frame Cache (Evaluasi GPU Nanti Berdasarkan Profiling)**
   - Jalankan `render()` di background thread dengan pola *latest-request-wins* (membatalkan/mengabaikan frame usang saat user scrubbing cepat) + cache frame berdasarkan hash state.
   - Baru pertimbangkan backend `wgpu` di tahap lanjut **hanya jika** hasil profiling di Android menunjukkan bottleneck nyata di atas ~33ms/frame pada preview 720p. Karena kontrak `Renderer` & `EffectRegistry` sudah terisolasi di `core`, mengganti backend nanti tidak akan merusak format proyek atau UI.

---

### 4. Yang Harus “Dikunci” Sekarang agar Port Android Tidak Merusak Arsitektur

Melihat langsung [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs) dan [main.rs](file:///C:/Users/Jack/kinema/crates/app/src/main.rs), ada **6 batas arsitektur** yang harus dikunci sekarang sebelum codebase membesar:

1. **Pecah `crates/app` menjadi `lib.rs` + `main.rs` tipis**
   - Saat ini `crates/app` hanya binary (`main.rs`). Pindahkan seluruh UI/aplikasi ke `lib.rs` agar `main.rs` hanya bootstrap desktop (~15 baris), sehingga nanti `android_main` (`cdylib`) tinggal memanggil entry point `KinemaApp` yang identik.
2. **Abstraksi Storage/I/O Berbasis Bytes (Bukan `std::fs` & Path String)**
   - Saat ini [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L145-L168) memanggil `std::fs::write`/`read_to_string` ke `"kinema-project.json"` dengan dialog ketik path manual. Di Android, CWD tidak bisa ditulis dan file eksternal memakai Android SAF (`content://` URI).
   - Kunci trait `PlatformHost` / `ProjectStorage` (mis. `request_open()`, `request_save(bytes)`, `autosave_dir()`). Desktop mengimplementasikan lewat `rfd` + `std::fs`, Android lewat SAF/internal storage.
3. **Pisahkan Panel Widget dari Layout Shell (Responsive UI)**
   - Di [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L581-L589), `SidePanel::left` (330px) + `TopBottomPanel::bottom` (260px) akan menghabiskan seluruh layar HP.
   - Pastikan fungsi `viewer_ui`, `timeline_ui`, `layers_ui`, `properties_ui` tidak tahu posisi panelnya. `update()` memilih *Desktop Docked Layout* vs *Compact/Mobile Tabbed Layout* berdasarkan `ctx.screen_rect().size()`.
4. **Abstraksi Kamera Viewport & Input Touch-First**
   - Saat ini [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L515-L526) hanya membaca `raw_scroll_delta.y` (mouse wheel) dan `clicked()`, serta aksi Undo/Delete bergantung shortcut keyboard (`keys()`).
   - Kunci sekarang:
     - `ViewportCamera { pan, zoom }` yang menerima event mouse **dan** `egui` `multi_touch()` (pinch zoom + 2-finger pan).
     - Semua aksi keyboard (Undo, Redo, Delete, Toggle Key, Tool Switch) harus punya tombol UI eksplisit.
     - Parameterisasi `hit_radius` & tinggi baris (dot keyframe `3.0px` di [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L647) terlalu kecil untuk jari; butuh mode touch ~18–22pt).
5. **Render & Export Wajib Non-Blocking (Off Main Thread)**
   - Saat ini `ensure_frame()` di [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L172-L178) memblokir UI thread. Di Android ini cepat memicu jank dan ANR (*Application Not Responding*). Pindahkan ke worker thread + channel sejak M1.
6. **Pisahkan Binary Assets dari `Project` (Demi RAM & Undo)**
   - Saat ini `undo: Vec<Project>` di [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L48) meng-clone `Project` hingga 64 kali. Jika nanti gambar/font dimasukkan ke `Project`, HP Android akan OOM. Kunci aturan: `Project` hanya menyimpan metadata & `AssetId`; data binary ada di `AssetStore` berbasis `Arc<[u8]>`. Juga pertahankan dependensi **pure Rust** agar build `cargo-ndk` tidak tersangkut library C/C++.

---

### 5. Jebakan yang HARUS Dihindari

Berdasarkan kondisi aktual kode saat ini:

1. **Format Proyek Tanpa Versioning & Migrasi**
   - [Project](file:///C:/Users/Jack/kinema/crates/core/src/lib.rs#L294-L299) belum memiliki `schema_version: u32` dan field struct belum memakai `#[serde(default)]`. Setiap kali menambah `masks`, `effects`, `parent`, atau mengubah `color` menjadi `Property`, file lama langsung gagal dibuka. **Wajib**: tambah `schema_version`, `#[serde(default)]`, dan modul migrasi `v0 -> v1 -> ...` sebelum fitur baru masuk.
2. **Waktu `f64` dengan Perbandingan Persis (`k.time == time`)**
   - Di [lib.rs](file:///C:/Users/Jack/kinema/crates/core/src/lib.rs#L123-L138), `key_at`, `key`, dan `remove_key` membandingkan `f64` secara eksak. Kombinasi `frame_step` (`round() / fps`) dan klik timeline akan menimbulkan drift floating-point (mis. `0.03333333333333333` vs `0.03333333333333334`) yang melahirkan **keyframe duplikat** berjarak $10^{-16}$ detik. **Wajib**: pindah ke integer tick (`i64`, mis. `60_000 ticks/detik`, habis dibagi 24/25/30/50/60/120 fps).
3. **Bug Tersembunyi Negative Scale & God-File**
   - [Inverse::new](file:///C:/Users/Jack/kinema/crates/core/src/lib.rs#L406) memakai `.abs()` pada scale sehingga flip horizontal/vertikal (scale `-100%`) hilang diam-diam. Ganti ke matriks `Affine2` (2x3) sekarang agar langsung siap untuk parenting.
   - Jangan biarkan `lib.rs` (607 baris) dan `app.rs` (678 baris) tumbuh menjadi file 3000+ baris sebelum dipecah per modul (`model`, `render`, `viewer`, `timeline`, `inspector`).
4. **Scope Creep Fitur Berat AE**
   - Hindari memasukkan sebelum M5: 3D layers/camera, JavaScript expression engine, audio timeline/DSP penuh, sistem plugin dinamis (`.dll`/`.so`), dan menulis encoder video H.264 dari nol.
5. **Premature Optimization (GPU/SIMD Terlalu Dini)**
   - Jangan menulis backend `wgpu` atau SIMD manual sebelum menyelesaikan bottleneck paling murah: AABB culling, `tiny-skia`, buffer reuse, dan preview resolution `1/2`–`1/4`.

---

### 6. Rencana Kerja 2 Minggu (Solo Dev, Rust Nyaman) — Milestone #1

Target: Menyelesaikan **Milestone 1 (Usable Motion Editor & Core Foundations)** dalam 10 hari kerja fokus (~4–6 jam/hari).

| Hari | Fokus | Task Konkret | Kriteria Selesai / Verifikasi |
|---|---|---|---|
| **Hari 1–2** | **Fondasi Core & Migrasi Data** | • Pecah `crates/core` ke modul (`types`, `property`, `project`, `render`, `migration`).<br>• Tambah `schema_version: 1` + `#[serde(default)]` + loader backward-compatible untuk JSON MVP (v0).<br>• Ganti key time ke `Tick = i64` (`60_000` ticks/s) + helper konversi frame/detik.<br>• Ubah `Lerp: Copy` → `Animatable: Clone`; jadikan `Layer.color` dan ukuran shape animatable (`Property`).<br>• Ganti `Inverse` manual ke `Affine2` (mendukung negative scale/flip). | `cargo test -p kinema-core` 100% hijau; tes baru untuk tick exactness, negative scale flip, dan load JSON MVP lama. |
| **Hari 3–4** | **Upgrade CPU Renderer (`tiny-skia`)** | • Tambah `tiny-skia` ke `kinema-core`, ganti loop piksel hard-edge dengan anti-aliased fill + `Affine2` transform.<br>• Tambah `RenderOptions { scale: f32 }` (`1.0`, `0.5`, `0.25`) dan reuse `Pixmap`/frame buffer.<br>• Samakan transform hit-test `layer_at` dengan matriks render. | Pinggiran lingkaran & kotak miring halus (anti-aliased); 1920×1080 dengan 10 layer render <15ms di scale `0.5`; unit test pixel & hit-test hijau. |
| **Hari 5–6** | **Struktur App + Viewport Direct Manipulation** | • Pisahkan `crates/app` menjadi `lib.rs` + `main.rs` tipis; pecah modul (`viewer`, `timeline`, `panels`, `storage`).<br>• Tambah trait `ProjectStorage` (sementara implementasi desktop) agar `app` tidak memanggil `std::fs` langsung.<br>• Di Viewer: `ViewportCamera` (pan middle-drag / Space+drag, zoom ke kursor, hook `multi_touch()`).<br>• Gambar selection bounding box + anchor reticle; implementasikan drag layer untuk mengubah `Position` + handle sudut untuk `Scale` & `Rotation`. | Drag layer di viewer langsung menggerakkan layer (dan menulis keyframe bila properti animated); 1 drag penuh = 1 langkah `Ctrl+Z`. |
| **Hari 7–8** | **Timeline & Inspector Fungsional** | • Di Timeline: tampilkan bar `in_point`–`out_point` tiap layer (bisa digeser & trim ujung kiri/kanan).<br>• Drag keyframe di strip untuk memindahkan waktu; klik/konteks menu untuk ganti interpolasi (`Linear`, `Hold`, `Ease`, preset Cubic-Bezier).<br>• Tambah reorder z-order layer (tombol naik/turun atau drag).<br>• Di Inspector: color picker + tombol `K`, edit ukuran Rect/Ellipse, rename layer, Comp Settings modal, dan dropdown preview resolution (`Full`/`1/2`/`1/4`). | Bisa membuat animasi multi-layer (ubah warna, ukuran, in/out trim, urutan layer, easing) sepenuhnya dari UI. |
| **Hari 9** | **Background Render Worker & Touch-Safe UI** | • Pindahkan pemanggilan `render()` ke worker thread (channel *latest-request-wins*) agar UI tidak pernah stutter saat scrubbing/playback.<br>• Tambah tombol toolbar untuk Undo/Redo/Delete/Add Layer + konstanta ukuran hit-target (persiapan mode touch). | Scrubbing cepat di 1080p tidak memblokir responsivitas UI; playback 30fps terasa stabil. |
| **Hari 10** | **Stabilisasi, Bersih Warning & Dogfooding** | • Bersihkan seluruh warning compiler (`f32` dll).<br>• Tambah tes integrasi core (round-trip JSON v1, keyframe move, negative scale, preview scale).<br>• Dogfooding nyata: buat 1 komposisi 5 detik (≥5 layer animasi) dari nol di UI → save → reopen → play → edit ulang, perbaiki bug UX yang muncul. | `cargo test` hijau, `cargo build` bersih tanpa warning, skenario dogfooding berjalan mulus dari awal sampai akhir. |

---

Jika roadmap ini sudah sejalan dengan prioritas Anda, beri tahu bagian mana yang ingin diperdalam (misalnya detail desain `Tick`/`Affine2` atau rancangan `PlatformHost` untuk Android) sebelum Anda mulai mengeksekusi Milestone 1.

---STDERR---
