### Verifikasi Cepat `crates/app` (Statis)
Karena ini mode review read-only, tidak ada command/build yang dijalankan. Secara statis di [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs) dan [main.rs](file:///C:/Users/Jack/kinema/crates/app/src/main.rs):
- Penambahan `Interpolation::Bezier` dan `Key.bezier` di [property.rs](file:///C:/Users/Jack/kinema/crates/core/src/property.rs#L31-L52) **tidak memecah kompilasi `kinema-app`**, karena `app.rs` tidak melakukan `match` terhadap `Interpolation`, tidak mengonstruksi `Key` secara langsung, dan hanya membaca `k.time` lalu meneruskannya ke `tick_to_seconds` ([app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L451-L457)).
- Tetap jalankan `cargo test --workspace` dan `cargo check --workspace --all-targets` lokal untuk konfirmasi akhir.

---

### 1. Review `Key.bezier` + `Interpolation::Bezier` (Serialisasi, Migrasi, Pendekatan Minimal Aman)

**Risiko yang ditemukan:**
1. **Ilusi migrasi v0 → v1 (risiko terbesar di serialisasi):** Di [project.rs](file:///C:/Users/Jack/kinema/crates/core/src/project.rs#L205-L209), `from_json` langsung melakukan `serde_json::from_str::<Project>(text)?` *sebelum* memanggil [migration.rs](file:///C:/Users/Jack/kinema/crates/core/src/migration.rs#L7-L13). Padahal `Key.time` sudah berubah dari `f64` detik ke `i64` tick (`60_000/s`):
   - File JSON lama dengan `"time": 1.5` (atau bahkan `"time": 0.0`) akan **langsung gagal deserialize** sebelum `migrate()` sempat jalan.
   - Jika ada nilai integer seperti `"time": 1` (1 detik), itu akan terbaca sebagai `1` tick (`1/60000` dtk) dan `migrate()` hanya menimpa `schema_version = 1` tanpa konversi.
   - `migrate()` juga belum menolak `schema_version > SCHEMA_VERSION` (file dari versi aplikasi lebih baru bisa terbuka diam-diam lalu korup saat disimpan).
2. **`Property::key()` diam-diam menghapus `interpolation` & `bezier`:** Di [property.rs](file:///C:/Users/Jack/kinema/crates/core/src/property.rs#L117-L124), saat menimpa keyframe yang sudah ada (`Ok(i) => self.keys[i] = k`), setiap edit nilai lewat `write()` me-reset `interpolation` ke `Linear` dan `bezier` ke `None`.
3. **JSON bloat:** `Key.bezier` memakai `#[serde(default)]` tetapi belum memakai `#[serde(skip_serializing_if = "Option::is_none")]`, sehingga semua key `Linear`/`Hold`/`Ease` ikut menulis `"bezier": null`.
4. **Silent behavior drift & ambiguitas semantik:**
   - Jika file sudah sempat menyimpan `Interpolation::Bezier` dengan handle kustom sementara evaluasi masih fallback ke smoothstep ([property.rs](file:///C:/Users/Jack/kinema/crates/core/src/property.rs#L97-L101)), maka begitu solver penuh masuk, animasi proyek lama akan berubah mendadak.
   - Komentar di [property.rs](file:///C:/Users/Jack/kinema/crates/core/src/property.rs#L49) menyebut `[x1,y1,x2,y2] (0..1)`. Untuk motion graphics, biasanya `x1, x2` dibatasi `0.0..=1.0` (monoton di sumbu waktu agar bisa di-invert), sedangkan `y1, y2` boleh di luar `0..1` untuk *overshoot/anticipation*. Juga perlu jelas bahwa ini **temporal easing per-segmen** (gaya CSS), bukan *per-key in/out tangent* gaya AE (jika nanti pindah ke gaya AE, butuh migrasi v1→v2).
   - State ilegal bisa terjadi (`interpolation: Linear` tapi `bezier: Some(...)`, atau `Bezier` tapi `None`).

**Pendekatan minimal yang aman sebelum solver penuh:**
- Tambahkan `#[serde(skip_serializing_if = "Option::is_none")]` pada `Key.bezier`.
- Perbaiki `Property::key()` pada cabang `Ok(i)` agar hanya memperbarui `self.keys[i].value = value;` (mempertahankan `interpolation` dan `bezier`).
- Jangan expose `Interpolation::Bezier` ke UI sebelum solver aktif, dan tetapkan default handle kanonik (mis. `[0.42, 0.0, 0.58, 1.0]`, sangat dekat dengan smoothstep) serta aturan validasi: `x1, x2` di-clamp `0.0..=1.0`, `y1, y2` harus `is_finite()`.
- Untuk migrasi ke depan: jika ingin mendukung migrasi struktural nyata (seperti `f64 -> i64`), lakukan migrasi di level `serde_json::Value` dulu sebelum deserialisasi ke `Project` (atau nyatakan v1 sebagai baseline baru jika belum ada file user lama, plus tambahkan error bila `schema_version > SCHEMA_VERSION`).

---

### 2. Review `render.rs` (tiny-skia + Transform + `app.rs` upload)

**Bug & kelemahan konkret (diurutkan berdasarkan prioritas):**

1. **[P0 — Bug Geometri] Double-offset `anchor` pada `Rect` dan `Ellipse` + tidak sinkron dengan `hit_test`:**
   - Matriks `transform` di [render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L106-L117) sudah benar menghitung `T(pos) * R(rot) * S(sx, sy) * T(-anchor)` (konsisten dengan `Inverse::apply` di [render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L53-L58)).
   - **Tetapi** path `Rect` ([render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L137-L148)) dan `Ellipse` ([render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L149-L167)) justru dipusatkan di `(anchor.x, anchor.y)` alih-alih `(0.0, 0.0)`.
   - Akibatnya: `(anchor + offset) - anchor = offset` — **mengubah `Anchor` sama sekali tidak berpengaruh secara visual** pada `Rect`/`Ellipse` (pivot rotasi tetap di tengah objek), sementara `coverage()` di [render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L61-L82) mengecek terhadap `(0.0, 0.0)`. Begitu `anchor != (0, 0)`, gambar di Viewer dan area klik `hit_test` langsung meleset.
   - **Perbaikan:** Bangun path `Rect` di `(-hx, -hy)..(+hx, +hy)` dan `Ellipse` di `cx = 0.0, cy = 0.0` (dan perjelas komentar di [project.rs](file:///C:/Users/Jack/kinema/crates/core/src/project.rs#L14-L17) bahwa pusat bentuk ada di local origin `(0, 0)`).

2. **[P0 — Bug Geometri] `LayerKind::Solid` hanya menggambar di kuadran kanan-bawah (1/4 layar) & meleset dari `hit_test`:**
   - `Project::add_layer` ([project.rs](file:///C:/Users/Jack/kinema/crates/core/src/project.rs#L172-L192)) memberi default `Transform::at(centre)` (`anchor = (0,0)`, `position = (w/2, h/2)`).
   - Di [render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L125-L136), `Solid` membuat path `(0,0)..(w,h)` lalu merendernya dengan `transform` tersebut, sehingga solid bergeser ke `(w/2, h/2)..(1.5w, 1.5h)` — **3/4 layar tidak terisi**, sedangkan `coverage(Solid)` ([render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L63)) mengembalikan `1.0` di seluruh koordinat tak hingga.
   - **Perbaikan (pilih satu kontrak yang konsisten antara `render` dan `hit_test`):**
     - *Gaya AE (disarankan):* `Solid` digambar terpusat di `(-w/2, -h/2)..(+w/2, +h/2)` dengan `transform` (jadi bisa digeser/skala/rotasi seperti AE), dan `coverage()` juga mengecek batas `±w/2, ±h/2` (dengan meneruskan ukuran comp atau menambahkan `size` di `Solid` nanti).
     - *Gaya backdrop penuh:* gambar `(0,0)..(w,h)` dengan `Transform::identity()` (mengabaikan transform) agar sesuai dengan `coverage() => 1.0`.

3. **[P1 — Bug Warna] Premultiplied alpha vs Straight RGBA (`tiny-skia` → `egui`):**
   - `tiny_skia::Pixmap::data()` ([render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L171)) menyimpan piksel dalam **RGBA8 premultiplied**.
   - [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L185) memuatnya dengan `egui::ColorImage::from_rgba_unmultiplied(...)`, yang akan melakukan premultiply **kedua kalinya**. Saat `comp.background` opaque (`a = 1.0`) bug ini tersembunyi, tetapi begitu latar transparan/semi-transparan dipakai, pinggiran anti-aliased dan layer semi-transparan akan gelap (dark halo).
   - **Perbaikan:** Tetapkan kontrak `Frame.pixels` sebagai **premultiplied RGBA8** (dokumentasikan eksplisit), ganti `app.rs` ke `egui::ColorImage::from_rgba_premultiplied(...)` (lebih cepat juga), dan sediakan helper unpremultiply khusus saat nanti export PNG/video.

4. **[P1 — Keamanan/Crash & Edge Cases di `render.rs`]:**
   - **Color unclamped:** `Color::from_rgba(...)` di [render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L89) dan [render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L121) mengembalikan `None` jika ada channel `< 0.0`, `> 1.0`, atau `NaN`, lalu `.unwrap_or(Color::BLACK)` diam-diam mengubah layer/background menjadi hitam pekat. Clamp setiap komponen ke `0.0..=1.0` (dan guard `is_finite()`).
   - **Mismatch dimensi saat `Pixmap::new` gagal:** [render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L86) fallback ke `Pixmap::new(1, 1)` tetapi line 172 tetap mengembalikan `Frame { width: w, height: h, pixels }` (`pixels.len() == 4`), yang akan **panic** di `egui` atau `Frame::pixel()`. Gunakan `pixmap.width()` / `pixmap.height()` (atau batasi dimensi maksimum comp).
   - **Scale/size nol & `Rect` negatif:** Jika `scale.x == 0` atau `scale.y == 0`, skip di `render()` maupun `hit_test()` (saat ini `Inverse` meng-clamp ke `1e-6`, jadi klik tepat di `pos` bisa tetap kena layer berskala 0%). Untuk `Rect`, pakai `.abs()` pada `size` (seperti `Ellipse` dan `coverage`), atau langsung pakai `PathBuilder::from_rect` / `PathBuilder::from_oval` dari `tiny_skia` (lebih ringkas dan akurat tanpa konstanta kappa manual; tetap early-return bila `rx <= 0.0 || ry <= 0.0`).

5. **[P2 — Performa Alokasi]:**
   - `pixmap.data().to_vec()` ([render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L171)) menduplikasi ~8.3 MB tiap frame (total ~16.6 MB alokasi/frame pada 1080p). Ganti langsung ke `pixmap.take()` untuk memindahkan `Vec<u8>` tanpa copy (0-copy, 1 baris), sebelum nanti ditingkatkan ke reuse buffer (`PixmapMut::from_bytes` / `Renderer` struct).

---

### 3. Urutan Langkah F0 Berikutnya yang Paling Aman & Berdampak

**Urutan rekomendasi: `(A) Perbaiki renderer dulu` → `(B) Render worker + preview scale + buffer reuse di app` → `(C) Model (full bezier solver + UI interpolation)`.**

Alasan:
1. **(A) dulu (wajib):** Memperbaiki 3 bug nyata (`anchor` double-offset, `Solid` kuadran kanan-bawah, premultiplied alpha + clamping + `pixmap.take()`) sekaligus mendefinisikan `RenderOptions { scale }` dan API buffer reuse di `crates/core`. Jika (B) dikerjakan duluan, worker akan memproses transform/warna yang salah dan API `render()` harus dirombak dua kali.
2. **(B) kedua:** Setelah kontrak `render(comp, time, opts)` + `Frame` premultiplied bersih, barulah pasang worker thread (*latest-wins* / generation counter), preview scale (`1/2`, `1/4`) saat drag/playback, dan `from_rgba_premultiplied` di `app.rs`. Ini memberi dampak responsivitas terbesar (terutama untuk target Android).
3. **(C) ketiga:** Solver cubic-bezier 1D (Newton-Raphson + fallback bisection ~30 baris) relatif kecil dan terisolasi, apalagi UI pemilihan interpolation/handles belum ada. Catatan: perbaikan kecil higiene di `property.rs` (`skip_serializing_if` + `Property::key` preserve interpolation) sebaiknya ikut dibereskan lebih awal bersama (A).

---

### 4. Checklist Minimum Sebelum Push ke GitHub (Jika Nanti Memutuskan Push)

- **Build & Test penuh (workspace):**
  - `cargo test --workspace` hijau (tambahkan minimal 3 unit test regresi di `core`: `Rect`/`Ellipse` dengan `anchor != 0` cocok antara `render` & `hit_test`, `Solid` default mengisi penuh area yang diharapkan, dan warna/alpha pada background transparan).
  - `cargo check --workspace --all-targets` memastikan `kinema-app` ikut terverifikasi.
- **Formatting & Lint:**
  - `cargo fmt --all -- --check` bersih.
  - `cargo clippy --workspace --all-targets` (bereskan warning jelas, mis. redundant cast `rot_deg.to_radians() as f32` di [render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L107)).
- **Catatan migrasi & format `.json`:**
  - Dokumentasikan secara eksplisit (di commit/CHANGELOG/README) bahwa `schema_version = 1` menggunakan `Key.time` bertipe tick `i64 (60_000/s)` sehingga tidak kompatibel dengan file `.json` prototipe lama bertipe `f64` — **atau** implementasikan migrasi berbasis `serde_json::Value` sebelum `serde_json::from_str::<Project>`.
  - Tambahkan guard penolakan jika `schema_version > SCHEMA_VERSION`.
- **Lisensi & Kebersihan Repo:**
  - Pastikan file `LICENSE` ada di root repo dan nilainya cocok dengan field `license` di `Cargo.toml` serta pernyataan open-source di [README.md](file:///C:/Users/Jack/kinema/README.md#L48).
  - Cek [README.md](file:///C:/Users/Jack/kinema/README.md#L43): ada penyebutan `"like EffectCraft's"` — pastikan memang disengaja untuk publik atau ganti dengan deskripsi generik.
  - Pastikan `.gitignore` mengecualikan `target/` dan file save lokal seperti `kinema-project.json`.

---

### 5. Satu Hal Paling Berbahaya Jika Dilanjutkan Tanpa Diperbaiki Sekarang

**Ketidakkonsistenan kontrak geometri/transform antara `render()` dan `hit_test()` di [render.rs](file:///C:/Users/Jack/kinema/crates/core/src/render.rs#L124-L168) (double-offset `anchor` di `Rect`/`Ellipse` + `Solid` yang tergeser ke kuadran kanan-bawah).**

Kenapa ini yang paling berbahaya:
- Seluruh fitur fondasi editor motion-graphics berikutnya — *preview scaling*, *transform gizmo/handles* di Viewer, *parenting*, *masks*, *precomp*, dan *visual tests* — bergantung pada satu kontrak koordinat lokal ↔ komposisi yang 100% konsisten antara renderer dan hit-test.
- Jika fitur-fitur baru (worker, preview scale, gizmo) dibangun di atas kontrak `render.rs` yang sekarang, setiap offset yang salah akan "tertanam" lewat workaround di UI atau test, sehingga makin mahal dan berisiko tinggi untuk dibongkar nanti. (Runner-up terdekat: premultiplied alpha mismatch di [app.rs](file:///C:/Users/Jack/kinema/crates/app/src/app.rs#L185) dan pola migrasi pasca-deserialisasi di [project.rs](file:///C:/Users/Jack/kinema/crates/core/src/project.rs#L205-L209)).

---STDERR---
