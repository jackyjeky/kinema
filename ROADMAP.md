# Roadmap

The goal: a practical 2D motion-graphics editor for desktop and Android that feels familiar
to After Effects users, in the parts they actually use daily. "Identical to After Effects"
is not the goal (and not realistic); "covers the common workflow well" is.

## Milestones

### M1 - Usable motion editor and core foundations  [done]
- [x] Viewer viewport: pan, zoom to cursor
- [x] Viewer gizmo: move, scale handles, rotate handle, anchor indicator
- [x] Timeline: layer in/out bars with trimming, draggable keys, interpolation per key
- [x] Inspector: transform, colour, shape size, path vertices, text, masks, effects, parent,
      matte, blend, rename
- [x] Anti-aliased renderer (tiny-skia), preview resolution 1/2 and 1/4, background render worker
- [x] Safe data foundations: schema version + migrations, integer tick time, storage trait

### M2 - Vector paths, masks, text/image and PNG export  [done]
- [x] Bezier path layer + pen tool in the Viewer
- [x] Masks per layer (add/subtract/intersect, invert, feather, animatable opacity)
- [x] Text layer (fontdue, wrap, alignment, animatable size) and image layer
- [x] PNG frame and PNG sequence export

### M3 - Motion feel and compositing structure  [mostly done]
- [x] Parenting and null-like layers
- [x] Precompositions (nested comps, cycle-safe)
- [x] Blend modes (normal, add, multiply, screen, overlay)
- [x] Track mattes (alpha / luma, normal / inverted)
- [x] Value graph editor with draggable easing handles (Rotation / Opacity) and
      Linear/Hold/Ease/Bezier presets per key

### M4 - Effects, RAM preview and video export  [mostly done]
- [x] Effect stack: blur, brightness, contrast, saturation, invert, grayscale,
      directional blur, glow, drop shadow, transform
- [x] MP4 (H.264) and WebM (VP9 + alpha) export on desktop
- [ ] RAM preview / frame cache with the timeline indicator
- [ ] Render queue
- [ ] More effects (tint, warp, noise, sharpen, ...) and effect presets

### M5 - Android and touch ergonomics  [in progress]
- [x] `android_main`, APK build in CI, rolling release
- [x] Pinch zoom, two-finger pan, touch-first toolbar buttons
- [ ] Soft keyboard / IME for text editing (needs GameActivity)
- [ ] SAF file picker for open/save
- [ ] Compact layout (tabs / bottom sheet) for phone screens

## Beyond the milestones

- [ ] Shape groups and shape operators (merge, trim paths, repeater)
- [ ] Text shaping and kerning (cosmic-text / rustybuzz), font picker, text animators
- [ ] Audio import, waveform and synced playback
- [x] Motion blur (subframe averaging; preview toggle with 8 samples, 180-degree shutter)
- [ ] 3D layers, camera and lights
- [ ] Expressions (sandboxed interpreter)
- [ ] Motion tracking and stabilisation
- [ ] Asset store (images/fonts bundled into the project) for Android
- [ ] GPU renderer (wgpu) once the CPU path is profiled as the bottleneck

## Non-goals

- Bit-identical output or file compatibility with Adobe After Effects.
- Adobe code, assets or fonts: everything here is original and clean-room.
