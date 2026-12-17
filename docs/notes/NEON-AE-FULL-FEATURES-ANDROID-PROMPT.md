# Konsultasi Neon (proaktif) — Daftar fitur After Effects + cara membangun di Android (Kinema, Rust)

## Konteks faktual (Kinema saat ini, repo `C:\Users\Jack\kinema`)
- `crates/core` (Rust, no GUI): model Comp/Layer (Solid, Rect, Ellipse), transform animatable (Anchor/Position/Scale/Rotation/Opacity) dengan keyframe Linear/Hold/Ease, waktu internal tick (60k/detik), API detik publik; renderer CPU saat ini (loop piksel sederhana) + Affine2 via glam untuk inverse/transform; `layer_at` hit-test; simpan/muat JSON + `schema_version` + migrasi dasar. Tes core 7/7 hijau.
- `crates/app` (egui/eframe, desktop): viewer zoom/fit + klik pilih, timeline (playhead, diamond key), layers panel, properties + tombol K, undo/redo, play/step, save/open. Build berhasil.
- Belum ada: path/bezier, mask, text, image footage, parenting/precomp, efek registry, graph editor easing, export video/PNG sequence, Android entry (`android_main`), gesture touch, `tiny-skia`, worker render, dll. (lihat README).

Tujuan user: “minta Neon list semua fitur yang ada di After Effects, trus gimana cara buatnya di HP (Android)”. Lalu user ingin saya membangun sesuai daftar itu bertahap, akhir sesi minta Neon revisi lagi, baru kalau acc upload ke GitHub (repo Kinema belum di-init git di mesin ini).

## Pertanyaan (jawab bernomor, sangat terstruktur)
1. **Peta fitur AE (komprehensif tapi terkelompok)**: buat daftar kelompok fitur utama AE (mis. Project/Comp, Layer types, Transform, Keyframes/Graph Editor, Masks, Shapes/Vector, Text, Effects & Presets, Parenting/Null/Precomp, 3D Camera/Lights/3D Layers, Expressions, Track Mattes/Blending, Render Queue/Export, Collaboration/Team Projects tidak relevan untuk solo, dll.). Untuk setiap kelompok, sebutkan subfitur penting yang “wajib ada” untuk use-case umum motion graphics 2D/mobile vs yang “nice-to-have/advanced”. Jangan hanya bullet kosong: beri contoh konkret.
2. **Realitas “semua fitur AE”**: jelaskan dengan jujur apa yang tidak realistis direplikasi oleh tim kecil/solo dalam Rust mobile app (dan kenapa), serta definisikan target “AE-like untuk use-case X” yang layak.
3. **Strategi build di Android (Kinema)**: stack yang disarankan (tetap egui/eframe + android-activity? atau pertimbangan lain?), rendering (CPU sekarang vs tiny-skia vs wgpu), penyimpanan file (SAF), input sentuh (gestur, hit target), performa (preview scale, render thread), ukuran APK, font/text rendering di Android, dan batasan praktis. Beri rekomendasi arsitektur lapis (core/app split sekarang sudah benar? apa yang harus dikunci).
4. **Roadmap bertahap ke “paritas praktis”**: usulkan fase F0..Fn (deliverable terukur per fase), urutan yang meminimalkan rework, estimasi relatif kompleksitas (S/M/L), dan dependensi. Sertakan milestone “export video/PNG di Android” dan “editing nyaman di layar sentuh”.
5. **Daftar fitur prioritas tinggi (Top 20–30)** untuk versi 1.0 Kinema di Android yang memberi nilai terbesar bagi pembuat konten mobile/shorts, beserta catatan implementasi singkat per item (data model + renderer/app impact).
6. **Risiko terbesar & mitigasi**: format proyek, kinerja, kompatibilitas font, eksekusi efek berat di HP, lisensi/font aset, dll., dengan saran konkret.

## Larangan
- Jangan menyuruh publish/posting apapun.
- Jangan mengubah file di repo ini.
- Ini konsultasi perencanaan; jawaban harus actionable dan terstruktur (heading/list). Jangan mengarang klaim bahwa “semua fitur AE bisa 1:1 mudah”.
 

## File yang boleh dibaca (path absolut)
- `C:\Users\Jack\kinema\README.md`
- `C:\Users\Jack\kinema\crates\core\src\lib.rs`
- `C:\Users\Jack\kinema\crates\core\src\project.rs`
- `C:\Users\Jack\kinema\crates\core\src\render.rs`
- `C:\Users\Jack\kinema\crates\core\src\property.rs`
- `C:\Users\Jack\kinema\crates\app\src\app.rs`
- `C:\Users\Jack\kinema\crates\app\src\main.rs`
