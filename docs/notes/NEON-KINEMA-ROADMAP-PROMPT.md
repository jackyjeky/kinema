# Konsultasi Neon (proaktif) — roadmap Kinema ke arah “mirip After Effects” (realistis)

## Konteks faktual (ukur)
Repo: `C:\Users\Jack\kinema` (workspace Rust).
- `crates/core`: model Komposisi/Layer (Solid, Rect, Ellipse), transform animatable (Anchor/Position/Scale/Rotation/Opacity) dengan keyframe Linear/Hold/Ease, renderer CPU, hit-test `layer_at`, simpan/muat JSON. Tes: `cargo +stable-x86_64-pc-windows-gnu test -p kinema-core` -> 7/7 hijau (terbaru).
- `crates/app`: egui/eframe editor (viewer zoom/fit + klik pilih, timeline dengan playhead + diamond key, panel layers, panel properties + tombol K, undo/redo, play/pause/step, save/open dialog sederhana). Build `kinema-app` berhasil (hanya warning float f32 minor).
- Belum ada: pen/bezier path, mask, text layer, parenting/precomp, efek/effect registry, graph editor easing handles, export (PNG/video), gesture Android (`android_main`), multi-layer blending lanjutan.

Target user: ingin hasil “100% mirip After Effects tanpa kesalahan”. Ini tidak realistis dalam waktu singkat/tim kecil. Saya butuh saran Neon sebagai senior (arsitektur + prioritas).

## Pertanyaan (jawab bernomor, konkret)
1. Definisikan “cukup mirip AE untuk pengguna umum” dalam 3–5 milestone terukur (deliverable per milestone), urutkan. Apa milestone pertama yang paling berdampak setelah MVP ini?
2. Untuk pen/bezier path + mask dasar di Rust/egui: pendekatan paling pragmatis apa (data model, penyimpanan keyframe path jika perlu, hit-test/renderer) tanpa overengineering? Sebutkan risiko utama dan cara mitigasi.
3. Arsitektur renderer/effects: sebaiknya tetap CPU sederhana dulu, atau desain effect graph ringan sejak awal? Beri rekomendasi konkret untuk 2–3 langkah ke depan.
4. Strategi Android (eframe/android-activity): hal apa yang harus “dikunci” sekarang di core/app agar port Android tidak merusak arsitektur? (mis. pemisahan input, file picker, thread)
5. Apa yang HARUS dihindari agar tidak mengulang jebakan (scope creep, premature optimization, format proyek yang sulit di-migrate)?
6. Satu rencana 2 minggu kerja (asumsi solo dev, Rust nyaman) dengan task harian/berkelompok yang realistis untuk milestone #1 dari jawabanmu.

## Larangan
- Jangan menyuruh publish/posting apapun.
- Jangan mengubah file di repo ini.
- Jangan menulis ulang naskah/fitur secara final; ini hanya konsultasi roadmap.

## File yang boleh dibaca (path absolut)
- `C:\Users\Jack\kinema\README.md`
- `C:\Users\Jack\kinema\crates\core\src\lib.rs`
- `C:\Users\Jack\kinema\crates\app\src\app.rs`
- `C:\Users\Jack\kinema\crates\app\src\main.rs`
- `C:\Users\Jack\kinema\crates\core\Cargo.toml`
- `C:\Users\Jack\kinema\crates\app\Cargo.toml`
