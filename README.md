# Kinema

[![CI](https://github.com/jackyjeky/kinema/actions/workflows/ci.yml/badge.svg)](https://github.com/jackyjeky/kinema/actions/workflows/ci.yml)
[![Android APK](https://github.com/jackyjeky/kinema/actions/workflows/android.yml/badge.svg)](https://github.com/jackyjeky/kinema/actions/workflows/android.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A motion-graphics and compositing editor in Rust, After Effects-style, made to run on
**Android** (and on the desktop while it is developed). 100% Rust: the same editor code runs
in the window today and on a phone through `eframe` / `android-activity`.

**Download the latest Android APK** from the [latest release](https://github.com/jackyjeky/kinema/releases/tag/latest)
(refreshed automatically on every push to `main`).

## Status

Kinema is an early but working 2D motion editor. It is **not** After Effects and does not aim
to be identical to it: it aims to cover the common 2D motion-graphics workflow well.

| Area | State |
|---|---|
| Project model, keyframes, undo, JSON save/load with schema migration | Done |
| Shapes: solid, rectangle, ellipse, bezier path, image, text | Done |
| Animated transforms, colour, size, path, text, parented layers | Done |
| Masks (add / subtract / intersect, invert, feather) | Done |
| Effects: blur, brightness, contrast, saturation, invert, grayscale, directional blur, glow, drop shadow, transform | Done |
| Track mattes, blend modes | Done |
| Precompositions, pen tool, timeline key dragging and trimming | Done |
| Value graph editor with draggable easing handles | Done |
| Viewer gizmo (move / scale / rotate), zoom to cursor, pan | Done |
| Preview resolution, background render worker | Done |
| Motion blur (subframe averaging, preview toggle) | Done |
| Export: PNG, PNG sequence, MP4, WebM with alpha (desktop) | Done |
| Android APK, touch gestures (pinch / pan), touch-first buttons | Working, improving |
| Shape groups, text shaping, audio, 3D, expressions, tracker | Planned |

See [ROADMAP.md](ROADMAP.md) for the staged plan and what is left.

## Layout

```
crates/core   the project model: compositions, layers, animatable properties with keyframes,
              masks, effects, the CPU renderer (tiny-skia). No GUI dependency: an Android
              build, a CLI or a test runs it unchanged.
crates/app    the editor (egui/eframe): viewer, timeline, layers, properties, undo,
              project save / open. Exposes `android_main` for the APK.
android       the minimal Gradle project (NativeActivity) that packages the APK.
```

## Run

```sh
cargo run -p kinema-app
```

Keys: Space plays / pauses, ← / → step one frame, Ctrl+Z / Ctrl+Shift+Z (or Ctrl+Y) undo /
redo, Delete removes the selected layer, Esc pauses. Every one of these has a button too.

## Android

The editor runs on Android unchanged: `crates/app` is a `cdylib` exposing `android_main`
(through `android-activity`), and `crates/core` has no GUI dependency. Building needs the
Android SDK + NDK:

```sh
cargo install cargo-ndk
rustup target add aarch64-linux-android
cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release
```

`android/` is a minimal Gradle project (NativeActivity, no Java) and
`.github/workflows/android.yml` builds the APK on GitHub Actions, which has the SDK/NDK:
push to `main` and grab `kinema-debug-apk` from the run's artifacts, or the rolling release.

## Project files

Projects are JSON with a `schema_version` (currently 2; key times are integer ticks at
60_000 ticks/second). Files without a version (the early prototypes, key times as float
seconds) and v1 files (static colour/size) are migrated on load; files from a newer Kinema
are refused with an explanation instead of being misread.

## Licence

MIT. The core editor is free and open source; see [ROADMAP.md](ROADMAP.md) for where
commercial features (cloud sync, collaboration, marketplace) could live later.
