# Konsultasi Neon (revisi F0) — review perubahan Kinema

## Konteks
Repo `C:\Users\Jack\kinema`. Perubahan yang sudah dilakukan (setelah konsultasi AE+Android sebelumnya):

### crates/core
- Modul sudah dipisah (`types/property/project/render/migration/lib`). `schema_version` + migrasi v0→v1 ada.
- Waktu keyframe internal **Tick i64 (60_000/s)**, API publik masih detik (`f64`) di `Property::at/key/key_at/remove_key/toggle_key/write` (konversi di dalam). Tes core 7/7 hijau.
- `render.rs` sekarang pakai **tiny-skia** (anti-aliased) menggantikan loop piksel manual; `Inverse` pakai **glam/Mat2**. Tes core 7/7 hijau.
- `property.rs`: `Interpolation` tambah varian `Bezier`, `Key<T>` tambah `bezier: Option<[f32;4]>` dengan `#[serde(default)]` (backward compat). Evaluasi `Bezier` saat ini **fallback ke easing smoothstep** (placeholder). Tes core masih hijau.

### crates/app
- `app.rs` diupdate untuk konversi tick→detik saat menampilkan key times di timeline; build `kinema-app` berhasil (sebelumnya), setelah perubahan core juga perlu dicek — terakhir build app berhasil di sesi sebelumnya; mohon verifikasi cepat.

### Belum dilakukan (rencana F0 lanjutan menurut Neon)
- Render worker di app (channel latest-wins), `RenderOptions`/preview scale (1/2,1/4), reuse buffer/pixmap strategy matang, perbaikan transform/anchor di renderer tiny-skia bila ada bug subtle, full bezier solver untuk keyframes, dll.

## Pertanyaan revisi (bernomor)
1. Review perubahan `Key.bezier` + `Interpolation::Bezier` (placeholder fallback ke ease): apa risiko serialisasi/migrasi dan apa pendekatan minimal yang aman sebelum implement solver penuh?
2. Review `render.rs` (tiny-skia + transform yang saya bangun): sebutkan bug/kelemahan potensial (terutama Solid, Ellipse path, urutan transform/anchor, warna alpha premultiplied vs straight, dst.) dan perbaikan konkret prioritas.
3. Apakah langkah berikutnya F0 yang paling aman dan berdampak: (A) perbaiki renderer dulu, (B) tambah render worker + preview scale di app, (C) lanjut model (bezier solver) dulu? Beri urutan rekomendasi.
4. Untuk “upload ke GitHub kalau acc”: apa checklist minimum sebelum push (tes, fmt, clippy optional, catatan migrasi format .json lama, lisensi sudah benar)?
5. Satu hal yang paling berbahaya kalau dilanjutkan tanpa diperbaiki sekarang?

## Larangan
- Jangan menyuruh publish/posting.
- Jangan mengubah file; ini hanya review.

## File boleh dibaca (path absolut)
- `C:\Users\Jack\kinema\README.md`
- `C:\Users\Jack\kinema\crates\core\src\property.rs`
- `C:\Users\Jack\kinema\crates\core\src\render.rs`
- `C:\Users\Jack\kinema\crates\core\src\project.rs`
- `C:\Users\Jack\kinema\crates\core\src\migration.rs`
- `C:\Users\Jack\kinema\crates\app\src\app.rs`
- `C:\Users\Jack\kinema\crates\app\src\main.rs`
