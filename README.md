# Kinema

A motion-graphics and compositing editor in Rust, After Effects-style, made to run on Android
(and on the desktop while it is developed). 100% Rust: the same code runs in the window today
and on a phone through `eframe` / `android-activity`.

## Layout

```
crates/core   the project model: compositions, layers, animatable properties with keyframes,
              the CPU frame renderer. No GUI dependency: it is the part an Android build, a
              CLI or a test runs unchanged.
crates/app    the editor window (egui/eframe): viewer, timeline, layers, properties, undo,
              project save / open.
```

## Run

```sh
cargo run -p kinema-app
```

Keys: Space plays / pauses, ← / → step one frame, Ctrl+Z / Ctrl+Shift+Z (or Ctrl+Y) undo / redo,
Delete removes the selected layer, Esc pauses.

## What works (MVP)

- Compositions (size, frame rate, duration, background) with a layer list.
- Solid, rectangle, ellipse, bezier-path, image (PNG/JPEG file) and text layers, with Anchor Point, Position, Scale,
  Rotation, Opacity, Colour, shape Size and Path all animatable: the `K` button keys the
  property at the playhead, keys show as dots in the Timeline and can be clicked to jump to
  them. Path vertices (position and in/out tangents) are editable in the properties panel.
  Layers can be dragged directly in the Viewer (writes Position keys) and In/Out points are
  editable numerically.
- Text layers with editable content, animatable font size and box size, word wrap and
  Left/Center/Right alignment (rasterized with fontdue from a system font).
- Blend modes per layer (Normal/Add/Multiply/Screen/Overlay) and track mattes
  (Alpha/Luma, normal or inverted) from any other layer.
- Per-layer effect stack: Blur, Brightness, Contrast, Saturation, Invert, Grayscale,
  Directional Blur, Glow, Drop Shadow and Transform, each
  with animatable parameters (K buttons), reorderable by add/remove order and toggled per effect.
- Per-layer bezier masks (Add / Subtract / Intersect, inverted, animatable opacity, feather),
  applied in the renderer and respected by picking.
- Linear, Hold, Ease and cubic-Bezier key interpolation.
- An anti-aliased `tiny-skia` CPU renderer that composites the layers at the playhead
  (transform, opacity, in / out points), shown in the Viewer with fit / zoom. Rendering runs
  on a worker thread (newest request wins) and can be dropped to 1/2 or 1/4 preview resolution
  from the toolbar when scrubbing or playing.
- Click a layer in the Viewer to select it; the selected layer shows a gizmo (bounding box,
  anchor cross) with corner handles to scale and a handle to rotate, dragged in the Viewer.
  Zoom is around the pointer, and the Viewer can be panned (middle mouse / two fingers).
- Comp Settings dialog (name, size, frame rate, duration, background), layer rename, and
  file access behind a `ProjectStorage` trait (desktop filesystem; Android SAF plugs in later).
- Timeline editing: drag a key dot on a property row to retime it, drag a layer bar's ends
  to trim its in/out points (clicking the bar seeks), and move layers up/down in stacking order.
- Parenting: a layer can follow another layer's transform (dropdown in the properties panel,
  cycle-safe). Drawing and picking share one world matrix.
- Precompositions: nest a comp as a layer (New Precomp, source comp switchable), edit it by
  switching the active comp in the toolbar; self/mutual references are depth-limited at render.
- Pen tool in the Viewer: click adds path vertices (creating a Path layer if none is
  selected), dragging from a vertex bends mirrored tangents; vertices and handles are drawn.
- Undo / redo (a whole drag or a burst of typing is one step), project save / open as JSON.
- Export the current frame as PNG, the whole composition as a PNG sequence
  (`frame_0000.png` …), an H.264 MP4 video, or a VP9 WebM with alpha, through ffmpeg
  (desktop; Android will use MediaCodec), always at full resolution.

Project files carry a `schema_version` (currently 2; key times are integer ticks at
60_000 ticks/second). Files without a version (the early prototypes, key times as float
seconds) and v1 files (static colour/size) are migrated on load; files from a newer Kinema
are refused with an explanation instead of being misread.

## Android

The editor is written to run on Android unchanged: `crates/app` is a `cdylib` exposing
`android_main` (through `android-activity` / `game-activity`), and `crates/core` has no GUI
dependency. Building needs the Android SDK + NDK on the machine (not needed just to use or
test the desktop app):

```sh
cargo install cargo-ndk
rustup target add aarch64-linux-android
cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release
```

The `android/` folder is a minimal Gradle project (NativeActivity, no Java) and
`.github/workflows/android.yml` builds the APK on GitHub Actions (which has the SDK/NDK):
push to `main` and download `kinema-debug-apk` from the run's artifacts.

## Roadmap

1. **Editing depth**: shape groups, mask drawing with the pen. (Pen tool, parenting and
   precompositions work.)
2. **Keyframes**: easing handle editing in the UI and a graph editor, keyframe clipboard.
   (Dragging keys on the timeline already works.)
3. **Effects**: more of the registry (transform, tint, directional blur), effect reordering
   in the UI, and presets. (Blur, brightness, contrast, saturation, glow and drop shadow
   already work.)
4. **Export**: a render queue and hardware encoders on Android. (PNG, PNG sequence,
   MP4 and alpha WebM through ffmpeg already work.)
5. **Android**: an `android_main` entry point with `android-activity`, touch gestures (pinch
   zoom, two-finger pan), and a build recipe with `cargo-ndk`.
6. **Business**: the core editor stays free and open source; a paid tier is for the things
   professionals need (cloud sync, collaboration, template and preset marketplace, support).
