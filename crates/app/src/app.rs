//! The Kinema editor window: viewer, timeline, layers and properties.
//!
//! Every edit goes through the same small helpers, so the model stays the single source of
//! truth and one undo snapshot covers a drag or a burst of typing.

use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Vec2 as EVec2,
};
use kinema_core::{
    tick_to_seconds, world_transform, BezierPath, BezierVertex, BlendMode, EffectInstance,
    EffectKind, Frame, Id, LayerKind, Mask, MaskMode, Project, Property, RenderOptions, TextAlign,
    Vec2,
};

/// One render job for the worker thread. `gen` increases with every request so stale
/// results (superseded while the user was scrubbing) can be dropped on arrival.
struct RenderRequest {
    gen: u64,
    project: Project,
    time: f64,
    scale: f32,
    motion_blur: Option<kinema_core::MotionBlur>,
}

/// What a layers-panel row asks for, applied after the list is drawn.
enum RowAction {
    Select(Id),
    Toggle(Id),
    Delete(Id),
    /// Move the layer by delta in the drawing order (+1 = up/on top).
    Move(Id, i32),
}

/// A transform property the properties panel can edit.
#[derive(Clone, Copy, PartialEq)]
enum Prop {
    Anchor,
    Position,
    Scale,
    Rotation,
    Opacity,
    Color,
    Size,
    Path,
    FontSize,
    TextBox,
}

/// One edit the properties panel collected: applied after its rows are drawn, so the undo
/// snapshot is taken before anything changes.
enum Edit {
    Scalar(Prop, f32),
    Vec2(Prop, Vec2),
    Color([f32; 4]),
    TextContent(String),
    TextAlignSet(TextAlign),
    Parent(Option<Id>),
    PrecompComp(Id),
    Blend(BlendMode),
    Matte(Option<Id>),
    MatteMode(kinema_core::MatteMode),
    InterpKey(Prop, kinema_core::Interpolation),
    Rename(String),
    InOut(f64, f64),
    PathVertex(usize, BezierVertex),
    PathAddVertex,
    PathDeleteVertex(usize),
    PathClosed(BezierPath),
    MaskAdd,
    MaskDelete(usize),
    MaskModeSet(usize, MaskMode),
    MaskInvert(usize, bool),
    MaskEnabled(usize, bool),
    MaskOpacity(usize, f32),
    MaskOpacityKey(usize),
    MaskFeather(usize, f32),
    MaskVertex(usize, usize, BezierVertex),
    FxAdd(EffectKind),
    FxDelete(usize),
    FxMove(usize, i32),
    FxEnabled(usize, bool),
    FxAmount(usize, f32),
    FxAmount2(usize, f32),
    FxOffset(usize, Vec2),
    FxKeyAmount(usize),
    FxKeyAmount2(usize),
    FxKeyOffset(usize),
    Toggle(Prop),
}

/// A property a timeline row can move keys on.
#[derive(Clone, Copy, PartialEq)]
enum Target {
    Anchor,
    Position,
    Scale,
    Rotation,
    Opacity,
    Color,
    Size,
    Path,
    FontSize,
    TextBox,
}

/// One timeline row: layer id, name, its in/out points, and per-property key times (seconds).
struct TimelineRow {
    id: Id,
    name: String,
    in_point: f64,
    out_point: f64,
    props: Vec<(&'static str, Target, Vec<f64>)>,
    all_keys: Vec<f64>,
}

/// What a property strip asks for.
enum StripResult {
    Seek(f64),
    DragKey { from: f64, to: f64 },
}

/// What a layer bar asks for.
enum BarAction {
    Seek(f64),
    TrimIn(f64),
    TrimOut(f64),
}

/// Moves a key on the property `target` points at.
fn move_target_key(layer: &mut kinema_core::Layer, target: Target, from: f64, to: f64) {
    let _ = match target {
        Target::Anchor => layer.transform.anchor.move_key(from, to),
        Target::Position => layer.transform.position.move_key(from, to),
        Target::Scale => layer.transform.scale.move_key(from, to),
        Target::Rotation => layer.transform.rotation.move_key(from, to),
        Target::Opacity => layer.transform.opacity.move_key(from, to),
        Target::Color => layer.color.move_key(from, to),
        Target::Size => match &mut layer.kind {
            LayerKind::Rect { size }
            | LayerKind::Ellipse { size }
            | LayerKind::Image { size, .. } => size.move_key(from, to),
            _ => false,
        },
        Target::Path => match &mut layer.kind {
            LayerKind::Path { path } => path.move_key(from, to),
            _ => false,
        },
        Target::FontSize => match &mut layer.kind {
            LayerKind::Text { font_size, .. } => font_size.move_key(from, to),
            _ => false,
        },
        Target::TextBox => match &mut layer.kind {
            LayerKind::Text { box_size, .. } => box_size.move_key(from, to),
            _ => false,
        },
    };
}

#[derive(Clone, Copy, PartialEq)]
enum Dialog {
    None,
    Save,
    Open,
    ExportPng,
    ExportSeq,
    ExportVideo,
    ExportWebm,
    AddImage,
    CompSettings,
}

/// What a drag in the Viewer does.
#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Select,
    /// Adds path vertices; dragging from a new vertex bends its tangent.
    Pen,
}

/// The scale / rotate handles around a selected layer.
#[derive(Clone, Copy, PartialEq)]
enum GizmoHandle {
    Scale,
    Rotate,
}

/// Which bezier handle of which key is being dragged in the graph editor.
#[derive(Clone, Copy)]
enum GraphDrag {
    Out(f64),
    In(f64),
}

/// A gizmo drag in progress: what it grabbed and the values at drag start.
#[derive(Clone, Copy)]
struct GizmoDrag {
    handle: GizmoHandle,
    /// Pointer minus anchor, in comp space, when the drag started.
    start_vec: Vec2,
    start_scale: Vec2,
    start_rotation: f32,
}

/// Editable fields of the composition settings dialog.
#[derive(Clone)]
struct CompDraft {
    name: String,
    width: u32,
    height: u32,
    frame_rate: f64,
    duration: f64,
    background: [f32; 4],
}

pub struct KinemaApp {
    project: Project,
    time: f64,
    playing: bool,
    selected: Option<Id>,
    undo: Vec<Project>,
    redo: Vec<Project>,
    last_undo: Option<Instant>,
    frame: Option<Frame>,
    texture: Option<egui::TextureHandle>,
    texture_dirty: bool,
    frame_dirty: bool,
    zoom: f32,
    /// Viewer pan in screen pixels (two-finger drag / middle mouse drag).
    pan: EVec2,
    tool: Tool,
    /// The vertex the pen is currently dragging a tangent for.
    pen_vertex: Option<usize>,
    /// Preview resolution fed to the renderer (1.0 = full, 0.5 = half, 0.25 = quarter).
    preview_scale: f32,
    /// Motion blur in the preview (8 subframes, 180-degree shutter).
    motion_blur: bool,
    render_tx: Option<Sender<RenderRequest>>,
    render_rx: Option<Receiver<(u64, Frame)>>,
    render_gen: u64,
    render_pending: bool,
    /// The key being dragged in the timeline: its property and original time.
    key_drag: Option<(Target, f64)>,
    gizmo: Option<GizmoDrag>,
    comp_draft: Option<CompDraft>,
    storage: crate::DesktopStorage,
    graph_open: bool,
    graph_target: Option<Target>,
    graph_drag: Option<GraphDrag>,
    status: String,
    path: String,
    dialog: Dialog,
}

impl KinemaApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let project = Project::new();
        let selected = project.comp().layers.last().map(|l| l.id);
        // Render worker: renders off the UI thread, always working on the newest request
        // (queued jobs are drained to the latest before each render).
        let (req_tx, req_rx) = std::sync::mpsc::channel::<RenderRequest>();
        let (res_tx, res_rx) = std::sync::mpsc::channel::<(u64, Frame)>();
        std::thread::spawn(move || {
            while let Ok(mut req) = req_rx.recv() {
                while let Ok(newer) = req_rx.try_recv() {
                    req = newer;
                }
                let frame = kinema_core::render_project(
                    &req.project,
                    req.time,
                    RenderOptions {
                        scale: req.scale,
                        motion_blur: req.motion_blur,
                    },
                );
                if res_tx.send((req.gen, frame)).is_err() {
                    break;
                }
            }
        });
        let (render_tx, render_rx) = (Some(req_tx), Some(res_rx));
        Self {
            project,
            time: 0.0,
            playing: false,
            selected,
            undo: Vec::new(),
            redo: Vec::new(),
            last_undo: None,
            frame: None,
            texture: None,
            texture_dirty: false,
            frame_dirty: true,
            zoom: 1.0,
            pan: EVec2::ZERO,
            tool: Tool::Select,
            pen_vertex: None,
            preview_scale: 1.0,
            motion_blur: false,
            render_tx,
            render_rx,
            render_gen: 0,
            render_pending: false,
            key_drag: None,
            gizmo: None,
            comp_draft: None,
            storage: crate::DesktopStorage,
            graph_open: false,
            graph_target: None,
            graph_drag: None,
            status: "Space plays, Ctrl+Z undoes. Drag a value, click K to key it.".into(),
            path: "kinema-project.json".into(),
            dialog: Dialog::None,
        }
    }

    // ------------------------------------------------------------ state helpers

    fn motion_blur_setting(&self) -> Option<kinema_core::MotionBlur> {
        if self.motion_blur {
            Some(kinema_core::MotionBlur {
                shutter: 0.5,
                samples: 8,
            })
        } else {
            None
        }
    }

    fn seek(&mut self, time: f64) {
        self.time = time.clamp(0.0, self.project.comp().duration);
        self.frame_dirty = true;
    }

    fn frame_step(&mut self, frames: i64) {
        let fps = self.project.comp().frame_rate.max(1.0);
        let t = ((self.time * fps).round() + frames as f64) / fps;
        self.seek(t);
    }

    /// Starts one undo step: a snapshot is taken when the last one is more than 400 ms old,
    /// so a whole drag or a burst of typing is a single step.
    fn begin_edit(&mut self) {
        let now = Instant::now();
        if self
            .last_undo
            .is_none_or(|t| now.duration_since(t).as_millis() > 400)
        {
            self.undo.push(self.project.clone());
            if self.undo.len() > 64 {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        self.last_undo = Some(now);
    }

    fn undo(&mut self) {
        if let Some(p) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.project, p));
            self.frame_dirty = true;
            self.last_undo = None;
        }
    }

    fn redo(&mut self) {
        if let Some(p) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.project, p));
            self.frame_dirty = true;
            self.last_undo = None;
        }
    }

    fn add_layer(&mut self, kind: LayerKind) {
        self.begin_edit();
        let label = kind.label();
        let n = self.project.comp().layers.len() + 1;
        let id = self.project.add_layer(kind, format!("{label} {n}"));
        self.selected = Some(id);
        self.frame_dirty = true;
    }

    /// Copies the selected layer, names it "... copy", nudges it and selects the copy.
    fn duplicate_selected(&mut self) {
        let Some(id) = self.selected else { return };
        let Some(original) = self.project.comp().layer(id).cloned() else {
            return;
        };
        self.begin_edit();
        let new_id = self.project.id();
        let index = self
            .project
            .comp()
            .layers
            .iter()
            .position(|l| l.id == id)
            .map(|i| i + 1)
            .unwrap_or(0);
        let time = self.time;
        let mut copy = original;
        copy.id = new_id;
        copy.name = format!("{} copy", copy.name);
        let pos = copy.transform.position.at(time);
        copy.transform
            .position
            .write(time, Vec2::new(pos.x + 20.0, pos.y + 20.0));
        self.project.comp_mut().layers.insert(index, copy);
        self.selected = Some(new_id);
        self.frame_dirty = true;
    }

    fn delete_selected(&mut self) {
        let Some(id) = self.selected else { return };
        self.begin_edit();
        if self.project.remove_layer(id) {
            self.selected = None;
            self.frame_dirty = true;
        }
    }

    fn save(&mut self) {
        use crate::ProjectStorage;
        match self.storage.write(&self.path, &self.project.to_json()) {
            Ok(()) => self.status = format!("Saved {}", self.path),
            Err(e) => self.status = format!("Save failed: {e}"),
        }
    }

    /// Export the current frame as a full-resolution PNG to `self.path`.
    fn export_png(&mut self) {
        let frame =
            kinema_core::render_project(&self.project, self.time, RenderOptions::at_scale(1.0));
        match frame.write_png(&self.path) {
            Ok(()) => self.status = format!("Exported PNG {}", self.path),
            Err(e) => self.status = format!("PNG export failed: {e}"),
        }
    }

    /// Export every frame as `frame_0000.png` … into the folder at `self.path` (full res).
    fn export_sequence(&mut self) {
        let comp = self.project.comp().clone();
        let fps = comp.frame_rate;
        if !(fps.is_finite() && fps > 0.0) || !(comp.duration.is_finite() && comp.duration > 0.0) {
            self.status = "Sequence export needs a positive frame rate and duration".into();
            return;
        }
        let total = ((comp.duration * fps).round() as usize).min(10_000);
        if let Err(e) = std::fs::create_dir_all(&self.path) {
            self.status = format!("Sequence export failed: creating {}: {e}", self.path);
            return;
        }
        for i in 0..total {
            let t = i as f64 / fps;
            let frame = kinema_core::render_project(&self.project, t, RenderOptions::at_scale(1.0));
            let file = format!(
                "{}/frame_{i:04}.png",
                self.path.trim_end_matches(['/', '\\'])
            );
            if let Err(e) = frame.write_png(&file) {
                self.status = format!("Sequence export failed at frame {i}: {e}");
                return;
            }
        }
        self.status = format!("Exported {total} PNG frames to {}", self.path);
    }

    /// Export the composition as an H.264 MP4 through ffmpeg.
    fn export_video(&mut self) {
        let (w, h, fps, duration) = {
            let c = self.project.comp();
            (c.width.max(1), c.height.max(1), c.frame_rate, c.duration)
        };
        if !(fps.is_finite() && fps > 0.0) || !(duration.is_finite() && duration > 0.0) {
            self.status = "Video export needs a positive frame rate and duration".into();
            return;
        }
        let total = ((duration * fps).round() as usize).min(10_000);
        let frames = (0..total).map(|i| {
            kinema_core::render_project(&self.project, i as f64 / fps, RenderOptions::at_scale(1.0))
        });
        match kinema_core::export_mp4(&self.path, w, h, fps, frames) {
            Ok(n) => self.status = format!("Exported {n} frames to {}", self.path),
            Err(e) => self.status = format!("Video export failed: {e}"),
        }
    }

    /// Export the composition as a VP9 WebM with an alpha channel.
    fn export_webm(&mut self) {
        let (w, h, fps, duration) = {
            let c = self.project.comp();
            (c.width.max(1), c.height.max(1), c.frame_rate, c.duration)
        };
        if !(fps.is_finite() && fps > 0.0) || !(duration.is_finite() && duration > 0.0) {
            self.status = "WebM export needs a positive frame rate and duration".into();
            return;
        }
        let total = ((duration * fps).round() as usize).min(10_000);
        let frames = (0..total).map(|i| {
            kinema_core::render_project(&self.project, i as f64 / fps, RenderOptions::at_scale(1.0))
        });
        match kinema_core::export_webm(&self.path, w, h, fps, frames) {
            Ok(n) => self.status = format!("Exported {n} frames to {}", self.path),
            Err(e) => self.status = format!("WebM export failed: {e}"),
        }
    }

    fn open(&mut self) {
        use crate::ProjectStorage;
        let result = self
            .storage
            .read(&self.path)
            .and_then(|text| Project::from_json(&text));
        match result {
            Ok(p) => {
                self.project = p;
                self.selected = None;
                self.time = 0.0;
                self.frame_dirty = true;
                self.undo.clear();
                self.redo.clear();
                self.status = format!("Opened {}", self.path);
            }
            Err(e) => self.status = format!("Open failed: {e}"),
        }
    }

    // ------------------------------------------------------------ the rendered frame

    fn ensure_frame(&mut self) {
        // Collect finished renders first (stale generations are dropped), then dispatch a
        // new job if the picture changed. Falls back to a synchronous render if the worker
        // channel is gone, so the viewer never stays blank.
        let mut received: Vec<(u64, Frame)> = Vec::new();
        if let Some(rx) = &self.render_rx {
            while let Ok(item) = rx.try_recv() {
                received.push(item);
            }
        }
        for (gen, frame) in received {
            if gen == self.render_gen {
                self.frame = Some(frame);
                self.texture_dirty = true;
                self.render_pending = false;
            }
        }
        if self.frame_dirty || (self.frame.is_none() && !self.render_pending) {
            self.render_gen += 1;
            let gen = self.render_gen;
            let sent = self.render_tx.as_ref().is_some_and(|tx| {
                tx.send(RenderRequest {
                    gen,
                    project: self.project.clone(),
                    time: self.time,
                    scale: self.preview_scale,
                    motion_blur: self.motion_blur_setting(),
                })
                .is_ok()
            });
            if sent {
                self.render_pending = true;
                self.frame_dirty = false;
            } else {
                self.frame = Some(kinema_core::render(
                    self.project.comp(),
                    self.time,
                    RenderOptions {
                        scale: self.preview_scale,
                        motion_blur: self.motion_blur_setting(),
                    },
                ));
                self.texture_dirty = true;
                self.frame_dirty = false;
                self.render_pending = false;
            }
        }
    }

    fn upload(&mut self, ctx: &egui::Context) {
        if !self.texture_dirty {
            return;
        }
        let Some(f) = &self.frame else { return };
        // tiny-skia pixmaps are premultiplied; upload them as such (unmultiplied would darken edges).
        let image = egui::ColorImage::from_rgba_premultiplied(
            [f.width as usize, f.height as usize],
            &f.pixels,
        );
        match &mut self.texture {
            Some(t) => t.set(image, egui::TextureOptions::LINEAR),
            None => {
                self.texture = Some(ctx.load_texture("viewer", image, egui::TextureOptions::LINEAR))
            }
        }
        self.texture_dirty = false;
    }

    // ------------------------------------------------------------ keyboard and playback

    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let (space, left, right, undo, redo, delete, duplicate, escape) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.modifiers.command && i.key_pressed(egui::Key::Z) && !i.modifiers.shift,
                i.modifiers.command
                    && (i.key_pressed(egui::Key::Y)
                        || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
                i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
                i.modifiers.command && i.key_pressed(egui::Key::D),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if space {
            self.playing = !self.playing;
        }
        if left {
            self.frame_step(-1);
        }
        if right {
            self.frame_step(1);
        }
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if delete {
            self.delete_selected();
        }
        if duplicate {
            self.duplicate_selected();
        }
        if escape {
            self.playing = false;
        }
    }

    fn advance(&mut self, ctx: &egui::Context) {
        if !self.playing {
            return;
        }
        let dt = ctx.input(|i| i.stable_dt).min(0.1) as f64;
        let duration = self.project.comp().duration;
        self.time = if duration > 0.0 {
            (self.time + dt) % duration
        } else {
            0.0
        };
        self.frame_dirty = true;
        ctx.request_repaint();
    }

    // ------------------------------------------------------------ panels

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::menu::bar(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("New Project").clicked() {
                    self.project = Project::new();
                    self.selected = None;
                    self.time = 0.0;
                    self.frame_dirty = true;
                    ui.close_menu();
                }
                if ui.button("Open...").clicked() {
                    self.dialog = Dialog::Open;
                    ui.close_menu();
                }
                if ui.button("Save").clicked() {
                    self.save();
                    ui.close_menu();
                }
                if ui.button("Save As...").clicked() {
                    self.dialog = Dialog::Save;
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("Export PNG (this frame)...").clicked() {
                    if !self.path.ends_with(".png") {
                        self.path = "frame.png".to_string();
                    }
                    self.dialog = Dialog::ExportPng;
                    ui.close_menu();
                }
                if ui.button("Export WebM (alpha)...").clicked() {
                    if !self.path.ends_with(".webm") {
                        self.path = "kinema.webm".to_string();
                    }
                    self.dialog = Dialog::ExportWebm;
                    ui.close_menu();
                }
                if ui.button("Export Video (MP4)...").clicked() {
                    if !self.path.ends_with(".mp4") {
                        self.path = "kinema.mp4".to_string();
                    }
                    self.dialog = Dialog::ExportVideo;
                    ui.close_menu();
                }
                if ui.button("Export PNG Sequence...").clicked() {
                    if self.path.ends_with(".png") || self.path.ends_with(".json") {
                        self.path = "export".to_string();
                    }
                    self.dialog = Dialog::ExportSeq;
                    ui.close_menu();
                }
                if ui.button("Exit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                if ui
                    .add_enabled(!self.undo.is_empty(), egui::Button::new("Undo"))
                    .clicked()
                {
                    self.undo();
                    ui.close_menu();
                }
                if ui
                    .add_enabled(!self.redo.is_empty(), egui::Button::new("Redo"))
                    .clicked()
                {
                    self.redo();
                    ui.close_menu();
                }
            });
            ui.menu_button("Composition", |ui| {
                if ui.button("New Comp").clicked() {
                    self.begin_edit();
                    let n = self.project.comps.len() + 1;
                    self.project.add_comp(format!("Comp {n}"));
                    self.project.active_comp = self.project.comps.len() - 1;
                    self.selected = None;
                    self.frame_dirty = true;
                    ui.close_menu();
                }
                if ui
                    .add_enabled(
                        self.project.comps.len() > 1,
                        egui::Button::new("Delete Comp"),
                    )
                    .clicked()
                {
                    self.begin_edit();
                    let i = self.project.active_comp;
                    self.project.comps.remove(i);
                    self.project.active_comp = i.min(self.project.comps.len() - 1);
                    self.selected = None;
                    self.frame_dirty = true;
                    ui.close_menu();
                }
                if ui.button("Comp Settings...").clicked() {
                    let c = self.project.comp();
                    self.comp_draft = Some(CompDraft {
                        name: c.name.clone(),
                        width: c.width,
                        height: c.height,
                        frame_rate: c.frame_rate,
                        duration: c.duration,
                        background: c.background,
                    });
                    self.dialog = Dialog::CompSettings;
                    ui.close_menu();
                }
            });
            ui.menu_button("Layer", |ui| {
                if ui.button("New Solid").clicked() {
                    self.add_layer(LayerKind::Solid);
                    ui.close_menu();
                }
                if ui.button("New Rectangle").clicked() {
                    self.add_layer(LayerKind::Rect {
                        size: Property::new(Vec2::new(320.0, 180.0)),
                    });
                    ui.close_menu();
                }
                if ui.button("New Ellipse").clicked() {
                    self.add_layer(LayerKind::Ellipse {
                        size: Property::new(Vec2::new(240.0, 240.0)),
                    });
                    ui.close_menu();
                }
                if ui.button("New Image...").clicked() {
                    if self.path.ends_with(".json") {
                        self.path = "image.png".to_string();
                    }
                    self.dialog = Dialog::AddImage;
                    ui.close_menu();
                }
                if ui.button("New Text").clicked() {
                    self.add_layer(LayerKind::Text {
                        content: "Text".to_string(),
                        font_size: Property::new(72.0),
                        box_size: Property::new(Vec2::new(480.0, 160.0)),
                        align: TextAlign::Left,
                    });
                    ui.close_menu();
                }
                if ui.button("New Precomp").clicked() {
                    self.begin_edit();
                    let n = self.project.comps.len() + 1;
                    let comp_id = self.project.add_comp(format!("Precomp {n}"));
                    let id = self
                        .project
                        .add_layer(LayerKind::Precomp { comp_id }, format!("Precomp {n}"));
                    self.selected = Some(id);
                    self.frame_dirty = true;
                    ui.close_menu();
                }
                if ui.button("New Path").clicked() {
                    self.add_layer(LayerKind::Path {
                        path: Property::new(BezierPath::rectangle(Vec2::new(320.0, 180.0))),
                    });
                    ui.close_menu();
                }
                if ui
                    .add_enabled(self.selected.is_some(), egui::Button::new("Duplicate"))
                    .clicked()
                {
                    self.duplicate_selected();
                    ui.close_menu();
                }
                if ui
                    .add_enabled(self.selected.is_some(), egui::Button::new("Delete"))
                    .clicked()
                {
                    self.delete_selected();
                    ui.close_menu();
                }
            });
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .button(if self.playing { "Pause" } else { "Play" })
                .clicked()
            {
                self.playing = !self.playing;
            }
            if ui.button("|<").on_hover_text("Go to start").clicked() {
                self.seek(0.0);
            }
            if ui.button("<").on_hover_text("Previous frame").clicked() {
                self.frame_step(-1);
            }
            if ui.button(">").on_hover_text("Next frame").clicked() {
                self.frame_step(1);
            }
            ui.separator();
            for (label, tool) in [("Select", Tool::Select), ("Pen", Tool::Pen)] {
                if ui.selectable_label(self.tool == tool, label).clicked() {
                    self.tool = tool;
                    self.pen_vertex = None;
                }
            }
            ui.separator();
            // Active composition switcher (precomps are edited like any comp).
            let active = self.project.comp().name.clone();
            egui::ComboBox::from_id_salt("comp-switcher")
                .selected_text(active)
                .show_ui(ui, |ui| {
                    for (i, c) in self.project.comps.iter().enumerate() {
                        if ui
                            .selectable_label(self.project.active_comp == i, &c.name)
                            .clicked()
                        {
                            self.project.active_comp = i;
                            self.selected = None;
                            self.frame_dirty = true;
                        }
                    }
                });
            let (fps, duration) = (self.project.comp().frame_rate, self.project.comp().duration);
            ui.monospace(timecode(self.time, fps));
            ui.monospace(format!(
                "frame {:.0} / {:.0}",
                (self.time * fps).round(),
                (duration * fps).round()
            ));
            ui.separator();
            if ui.button("Fit").clicked() {
                self.zoom = 1.0;
                self.pan = EVec2::ZERO;
            }
            if ui.button("-").clicked() {
                self.zoom = (self.zoom / 1.25).clamp(0.05, 16.0);
            }
            if ui.button("+").clicked() {
                self.zoom = (self.zoom * 1.25).clamp(0.05, 16.0);
            }
            ui.monospace(format!("{:.0}%", self.zoom * 100.0));
            ui.separator();
            // Touch-first: every keyboard action also has a button.
            if ui
                .add_enabled(!self.undo.is_empty(), egui::Button::new("Undo"))
                .clicked()
            {
                self.undo();
            }
            if ui
                .add_enabled(!self.redo.is_empty(), egui::Button::new("Redo"))
                .clicked()
            {
                self.redo();
            }
            if ui
                .add_enabled(self.selected.is_some(), egui::Button::new("Delete"))
                .clicked()
            {
                self.delete_selected();
            }
            ui.separator();
            ui.label("Preview:");
            for (label, scale) in [("Full", 1.0_f32), ("1/2", 0.5), ("1/4", 0.25)] {
                if ui
                    .selectable_label(self.preview_scale == scale, label)
                    .clicked()
                {
                    self.preview_scale = scale;
                    self.frame_dirty = true;
                }
            }
            if ui
                .selectable_label(self.motion_blur, "MB")
                .on_hover_text("Motion blur in the preview (8 samples)")
                .clicked()
            {
                self.motion_blur = !self.motion_blur;
                self.frame_dirty = true;
            }
            ui.separator();
            ui.label(&self.status);
        });
    }

    fn layers(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Layers");
            ui.label(format!("({})", self.project.comp().layers.len()));
        });
        let rows: Vec<(Id, String, bool)> = self
            .project
            .comp()
            .layers
            .iter()
            .rev()
            .map(|l| (l.id, l.name.clone(), l.enabled))
            .collect();
        let mut action = None;
        egui::ScrollArea::vertical()
            .max_height(200.0)
            .id_salt("layers")
            .show(ui, |ui| {
                for (id, name, enabled) in rows {
                    ui.horizontal(|ui| {
                        let mut e = enabled;
                        if ui
                            .checkbox(&mut e, "")
                            .on_hover_text("Show / hide")
                            .changed()
                        {
                            action = Some(RowAction::Toggle(id));
                        }
                        if ui
                            .selectable_label(self.selected == Some(id), name)
                            .clicked()
                        {
                            action = Some(RowAction::Select(id));
                        }
                        if ui.small_button("^").on_hover_text("Move up").clicked() {
                            action = Some(RowAction::Move(id, 1));
                        }
                        if ui.small_button("v").on_hover_text("Move down").clicked() {
                            action = Some(RowAction::Move(id, -1));
                        }
                        if ui
                            .small_button("x")
                            .on_hover_text("Delete the layer")
                            .clicked()
                        {
                            action = Some(RowAction::Delete(id));
                        }
                    });
                }
            });
        match action {
            Some(RowAction::Select(id)) => self.selected = Some(id),
            Some(RowAction::Toggle(id)) => {
                self.begin_edit();
                if let Some(l) = self.project.comp_mut().layer_mut(id) {
                    l.enabled = !l.enabled;
                }
                self.frame_dirty = true;
            }
            Some(RowAction::Delete(id)) => {
                self.selected = Some(id);
                self.delete_selected();
            }
            Some(RowAction::Move(id, delta)) => {
                self.begin_edit();
                self.project.comp_mut().move_layer(id, delta);
                self.frame_dirty = true;
            }
            None => {}
        }
    }

    fn properties(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.selected else {
            ui.label("Select a layer.");
            return;
        };
        let Some(layer) = self.project.comp().layer(id) else {
            ui.label("Select a layer.");
            return;
        };
        let mut name = layer.name.clone();
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut name).desired_width(180.0));
        });
        ui.heading("Transform");
        let t = self.time;
        let mut edits = Vec::new();
        if name != layer.name {
            edits.push(Edit::Rename(name));
        }
        // Colour (animatable since schema v2).
        ui.horizontal(|ui| {
            ui.add_sized([70.0, 18.0], egui::Label::new("Color"));
            let mut c = layer.color.at(t);
            if ui.color_edit_button_rgba_unmultiplied(&mut c).changed() {
                edits.push(Edit::Color(c));
            }
            if key_button(ui, layer.color.animated()) {
                edits.push(Edit::Toggle(Prop::Color));
            }
        });
        // Shape size or path vertices, depending on the layer kind.
        match &layer.kind {
            LayerKind::Rect { size }
            | LayerKind::Ellipse { size }
            | LayerKind::Image { size, .. } => {
                edits.extend(vec2_row(
                    ui,
                    "Size",
                    Prop::Size,
                    size.at(t),
                    size.animated(),
                ));
            }
            LayerKind::Path { path } => {
                let current_path = path.at(t);
                ui.horizontal(|ui| {
                    ui.add_sized([70.0, 18.0], egui::Label::new("Path"));
                    if key_button(ui, path.animated()) {
                        edits.push(Edit::Toggle(Prop::Path));
                    }
                    if ui.small_button("+ vertex").clicked() {
                        edits.push(Edit::PathAddVertex);
                    }
                    let mut closed = current_path.closed;
                    if ui.checkbox(&mut closed, "closed").changed() {
                        let mut next = current_path.clone();
                        next.closed = closed;
                        edits.push(Edit::PathClosed(next));
                    }
                });
                let current = path.at(t);
                for (i, v) in current.vertices.iter().enumerate() {
                    let (mut px, mut py) = (v.pos.x, v.pos.y);
                    let (mut ix, mut iy) = (v.in_tangent.x, v.in_tangent.y);
                    let (mut ox, mut oy) = (v.out_tangent.x, v.out_tangent.y);
                    ui.horizontal(|ui| {
                        ui.small(format!("V{i}"));
                        let mut changed = false;
                        changed |= ui.add(egui::DragValue::new(&mut px).speed(0.5)).changed();
                        changed |= ui.add(egui::DragValue::new(&mut py).speed(0.5)).changed();
                        changed |= ui
                            .add(egui::DragValue::new(&mut ix).speed(0.5))
                            .on_hover_text("In tangent")
                            .changed();
                        changed |= ui.add(egui::DragValue::new(&mut iy).speed(0.5)).changed();
                        changed |= ui
                            .add(egui::DragValue::new(&mut ox).speed(0.5))
                            .on_hover_text("Out tangent")
                            .changed();
                        changed |= ui.add(egui::DragValue::new(&mut oy).speed(0.5)).changed();
                        if current.vertices.len() > 2
                            && ui
                                .small_button("x")
                                .on_hover_text("Delete vertex")
                                .clicked()
                        {
                            edits.push(Edit::PathDeleteVertex(i));
                        }
                        if changed {
                            edits.push(Edit::PathVertex(
                                i,
                                BezierVertex {
                                    pos: Vec2::new(px, py),
                                    in_tangent: Vec2::new(ix, iy),
                                    out_tangent: Vec2::new(ox, oy),
                                },
                            ));
                        }
                    });
                }
            }
            LayerKind::Text {
                content,
                font_size,
                box_size,
                align,
            } => {
                let mut text = content.clone();
                if ui
                    .add(egui::TextEdit::multiline(&mut text).desired_width(220.0))
                    .changed()
                {
                    edits.push(Edit::TextContent(text));
                }
                edits.extend(scalar_row(
                    ui,
                    "Font size",
                    Prop::FontSize,
                    font_size.at(t),
                    font_size.animated(),
                ));
                edits.extend(vec2_row(
                    ui,
                    "Text box",
                    Prop::TextBox,
                    box_size.at(t),
                    box_size.animated(),
                ));
                ui.horizontal(|ui| {
                    ui.label("Align");
                    for (label, mode) in [
                        ("Left", TextAlign::Left),
                        ("Center", TextAlign::Center),
                        ("Right", TextAlign::Right),
                    ] {
                        if ui.selectable_label(*align == mode, label).clicked() {
                            edits.push(Edit::TextAlignSet(mode));
                        }
                    }
                });
            }
            LayerKind::Precomp { comp_id } => {
                let current = self
                    .project
                    .comp_by_id(*comp_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| "(missing comp)".to_string());
                egui::ComboBox::from_label("Source comp")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for c in &self.project.comps {
                            if ui.selectable_label(c.id == *comp_id, &c.name).clicked() {
                                edits.push(Edit::PrecompComp(c.id));
                            }
                        }
                    });
            }
            LayerKind::Solid => {}
        }
        if let LayerKind::Image { asset, .. } = &layer.kind {
            ui.horizontal(|ui| {
                ui.label("Asset");
                ui.monospace(asset);
            });
        }
        egui::ComboBox::from_label("Blend")
            .selected_text(layer.blend.label())
            .show_ui(ui, |ui| {
                for mode in [
                    BlendMode::Normal,
                    BlendMode::Add,
                    BlendMode::Multiply,
                    BlendMode::Screen,
                    BlendMode::Overlay,
                ] {
                    if ui
                        .selectable_label(layer.blend == mode, mode.label())
                        .clicked()
                    {
                        edits.push(Edit::Blend(mode));
                    }
                }
            });
        // Track matte: another layer limits this one (and stops drawing itself).
        let matte_name = layer
            .matte
            .and_then(|mid| self.project.comp().layer(mid))
            .map(|l| l.name.clone());
        egui::ComboBox::from_label("Matte")
            .selected_text(matte_name.unwrap_or_else(|| "None".to_string()))
            .show_ui(ui, |ui| {
                if ui.selectable_label(layer.matte.is_none(), "None").clicked() {
                    edits.push(Edit::Matte(None));
                }
                for other in self.project.comp().layers.iter() {
                    if other.id == id {
                        continue;
                    }
                    if ui
                        .selectable_label(layer.matte == Some(other.id), &other.name)
                        .clicked()
                    {
                        edits.push(Edit::Matte(Some(other.id)));
                    }
                }
            });
        if layer.matte.is_some() {
            ui.horizontal(|ui| {
                ui.label("Matte type");
                for mode in [
                    kinema_core::MatteMode::Alpha,
                    kinema_core::MatteMode::AlphaInverted,
                    kinema_core::MatteMode::Luma,
                    kinema_core::MatteMode::LumaInverted,
                ] {
                    if ui
                        .selectable_label(layer.matte_mode == mode, mode.label())
                        .clicked()
                    {
                        edits.push(Edit::MatteMode(mode));
                    }
                }
            });
        }
        // Parenting: choose another layer whose transform this one follows.
        let parent_name = layer
            .parent
            .and_then(|pid| self.project.comp().layer(pid))
            .map(|l| l.name.clone());
        let mut chosen: Option<Option<Id>> = None;
        egui::ComboBox::from_label("Parent")
            .selected_text(parent_name.unwrap_or_else(|| "None".to_string()))
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(layer.parent.is_none(), "None")
                    .clicked()
                {
                    chosen = Some(None);
                }
                for other in self.project.comp().layers.iter() {
                    if other.id == id {
                        continue;
                    }
                    if ui
                        .selectable_label(layer.parent == Some(other.id), &other.name)
                        .clicked()
                    {
                        chosen = Some(Some(other.id));
                    }
                }
            });
        if let Some(p) = chosen {
            edits.push(Edit::Parent(p));
        }
        // Effects on this layer (linear stack, applied in order).
        ui.separator();
        ui.horizontal(|ui| {
            ui.heading("Effects");
            ui.menu_button("+ effect", |ui| {
                for kind in [
                    EffectKind::Blur,
                    EffectKind::Brightness,
                    EffectKind::Contrast,
                    EffectKind::Saturation,
                    EffectKind::Invert,
                    EffectKind::Grayscale,
                    EffectKind::DirectionalBlur,
                    EffectKind::Glow,
                    EffectKind::DropShadow,
                    EffectKind::Transform,
                ] {
                    if ui.button(kind.label()).clicked() {
                        edits.push(Edit::FxAdd(kind));
                        ui.close_menu();
                    }
                }
            });
        });
        for (fi, fx) in layer.effects.iter().enumerate() {
            ui.horizontal(|ui| {
                let mut enabled = fx.enabled;
                if ui.checkbox(&mut enabled, "").changed() {
                    edits.push(Edit::FxEnabled(fi, enabled));
                }
                ui.label(fx.kind.label());
                if ui.small_button("^").on_hover_text("Move up").clicked() {
                    edits.push(Edit::FxMove(fi, 1));
                }
                if ui.small_button("v").on_hover_text("Move down").clicked() {
                    edits.push(Edit::FxMove(fi, -1));
                }
                if ui
                    .small_button("x")
                    .on_hover_text("Delete effect")
                    .clicked()
                {
                    edits.push(Edit::FxDelete(fi));
                }
            });
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                let (a_label, a2_label) = match fx.kind {
                    EffectKind::Blur => ("Radius", ""),
                    EffectKind::Brightness => ("Brightness", ""),
                    EffectKind::Contrast => ("Contrast", ""),
                    EffectKind::Saturation => ("Saturation", ""),
                    EffectKind::Invert => ("Mix", ""),
                    EffectKind::Grayscale => ("Mix", ""),
                    EffectKind::DirectionalBlur => ("Length", "Angle"),
                    EffectKind::Glow => ("Intensity", "Radius"),
                    EffectKind::DropShadow => ("Blur", "Opacity"),
                    EffectKind::Transform => ("Scale %", "Rotation"),
                };
                ui.small(a_label);
                let mut a = fx.amount.at(t);
                if ui.add(egui::DragValue::new(&mut a).speed(0.5)).changed() {
                    edits.push(Edit::FxAmount(fi, a));
                }
                if key_button(ui, fx.amount.animated()) {
                    edits.push(Edit::FxKeyAmount(fi));
                }
                if !a2_label.is_empty() {
                    ui.small(a2_label);
                    let mut a2 = fx.amount2.at(t);
                    if ui.add(egui::DragValue::new(&mut a2).speed(0.5)).changed() {
                        edits.push(Edit::FxAmount2(fi, a2));
                    }
                    if key_button(ui, fx.amount2.animated()) {
                        edits.push(Edit::FxKeyAmount2(fi));
                    }
                }
                if matches!(fx.kind, EffectKind::DropShadow | EffectKind::Transform) {
                    ui.small("Offset");
                    let mut off = fx.offset.at(t);
                    if ui
                        .add(egui::DragValue::new(&mut off.x).speed(0.5))
                        .changed()
                        || ui
                            .add(egui::DragValue::new(&mut off.y).speed(0.5))
                            .changed()
                    {
                        edits.push(Edit::FxOffset(fi, off));
                    }
                    if key_button(ui, fx.offset.animated()) {
                        edits.push(Edit::FxKeyOffset(fi));
                    }
                }
            });
        }
        // Masks on this layer.
        ui.separator();
        ui.horizontal(|ui| {
            ui.heading("Masks");
            if ui.small_button("+ mask").clicked() {
                edits.push(Edit::MaskAdd);
            }
        });
        for (mi, mask) in layer.masks.iter().enumerate() {
            ui.horizontal(|ui| {
                let mut enabled = mask.enabled;
                if ui.checkbox(&mut enabled, "").changed() {
                    edits.push(Edit::MaskEnabled(mi, enabled));
                }
                ui.label(&mask.name);
                for (label, mode) in [
                    ("Add", MaskMode::Add),
                    ("Sub", MaskMode::Subtract),
                    ("Intersect", MaskMode::Intersect),
                ] {
                    if ui.selectable_label(mask.mode == mode, label).clicked() {
                        edits.push(Edit::MaskModeSet(mi, mode));
                    }
                }
                if ui.small_button("x").on_hover_text("Delete mask").clicked() {
                    edits.push(Edit::MaskDelete(mi));
                }
            });
            ui.horizontal(|ui| {
                let mut inverted = mask.inverted;
                if ui.checkbox(&mut inverted, "Invert").changed() {
                    edits.push(Edit::MaskInvert(mi, inverted));
                }
                ui.label("Opacity");
                let mut op = mask.opacity.at(t);
                if ui
                    .add(egui::DragValue::new(&mut op).range(0.0..=100.0).speed(0.5))
                    .changed()
                {
                    edits.push(Edit::MaskOpacity(mi, op));
                }
                if key_button(ui, mask.opacity.animated()) {
                    edits.push(Edit::MaskOpacityKey(mi));
                }
                ui.label("Feather");
                let mut feather = mask.feather;
                if ui
                    .add(
                        egui::DragValue::new(&mut feather)
                            .range(0.0..=256.0)
                            .speed(0.5),
                    )
                    .changed()
                {
                    edits.push(Edit::MaskFeather(mi, feather));
                }
            });
            let mpath = mask.path.at(t);
            for (vi, v) in mpath.vertices.iter().enumerate() {
                let (mut px, mut py) = (v.pos.x, v.pos.y);
                let (mut ix, mut iy) = (v.in_tangent.x, v.in_tangent.y);
                let (mut ox, mut oy) = (v.out_tangent.x, v.out_tangent.y);
                ui.horizontal(|ui| {
                    ui.small(format!("V{vi}"));
                    let mut changed = false;
                    changed |= ui.add(egui::DragValue::new(&mut px).speed(0.5)).changed();
                    changed |= ui.add(egui::DragValue::new(&mut py).speed(0.5)).changed();
                    changed |= ui.add(egui::DragValue::new(&mut ix).speed(0.5)).changed();
                    changed |= ui.add(egui::DragValue::new(&mut iy).speed(0.5)).changed();
                    changed |= ui.add(egui::DragValue::new(&mut ox).speed(0.5)).changed();
                    changed |= ui.add(egui::DragValue::new(&mut oy).speed(0.5)).changed();
                    if changed {
                        edits.push(Edit::MaskVertex(
                            mi,
                            vi,
                            BezierVertex {
                                pos: Vec2::new(px, py),
                                in_tangent: Vec2::new(ix, iy),
                                out_tangent: Vec2::new(ox, oy),
                            },
                        ));
                    }
                });
            }
        }
        let tr = &layer.transform;
        edits.extend(vec2_row(
            ui,
            "Anchor",
            Prop::Anchor,
            tr.anchor.at(t),
            tr.anchor.animated(),
        ));
        edits.extend(vec2_row(
            ui,
            "Position",
            Prop::Position,
            tr.position.at(t),
            tr.position.animated(),
        ));
        edits.extend(vec2_row(
            ui,
            "Scale",
            Prop::Scale,
            tr.scale.at(t),
            tr.scale.animated(),
        ));
        edits.extend(scalar_row(
            ui,
            "Rotation",
            Prop::Rotation,
            tr.rotation.at(t),
            tr.rotation.animated(),
        ));
        edits.extend(scalar_row(
            ui,
            "Opacity",
            Prop::Opacity,
            tr.opacity.at(t),
            tr.opacity.animated(),
        ));
        // Interpolation of the key under the playhead, per property.
        edits.extend(interp_combo(ui, &tr.anchor, t, Prop::Anchor));
        edits.extend(interp_combo(ui, &tr.position, t, Prop::Position));
        edits.extend(interp_combo(ui, &tr.scale, t, Prop::Scale));
        edits.extend(interp_combo(ui, &tr.rotation, t, Prop::Rotation));
        edits.extend(interp_combo(ui, &tr.opacity, t, Prop::Opacity));
        edits.extend(interp_combo(ui, &layer.color, t, Prop::Color));
        match &layer.kind {
            LayerKind::Rect { size }
            | LayerKind::Ellipse { size }
            | LayerKind::Image { size, .. } => {
                edits.extend(interp_combo(ui, size, t, Prop::Size));
            }
            LayerKind::Path { path } => {
                edits.extend(interp_combo(ui, path, t, Prop::Path));
            }
            LayerKind::Text {
                font_size,
                box_size,
                ..
            } => {
                edits.extend(interp_combo(ui, font_size, t, Prop::FontSize));
                edits.extend(interp_combo(ui, box_size, t, Prop::TextBox));
            }
            LayerKind::Solid | LayerKind::Precomp { .. } => {}
        }
        let (mut in_point, mut out_point) = (layer.in_point, layer.out_point);
        ui.horizontal(|ui| {
            ui.label("In / Out");
            let mut changed = false;
            changed |= ui
                .add(egui::DragValue::new(&mut in_point).speed(0.02))
                .changed();
            changed |= ui
                .add(egui::DragValue::new(&mut out_point).speed(0.02))
                .changed();
            if changed {
                edits.push(Edit::InOut(in_point, out_point));
            }
        });
        if edits.is_empty() {
            return;
        }
        self.begin_edit();
        let time = self.time;
        let duration = self.project.comp().duration;
        let mut new_mask_id = if edits.iter().any(|e| matches!(e, Edit::MaskAdd)) {
            Some(self.project.id())
        } else {
            None
        };
        let fx_adds = edits.iter().filter(|e| matches!(e, Edit::FxAdd(_))).count();
        let mut new_fx_ids: Vec<Id> = (0..fx_adds).map(|_| self.project.id()).collect();
        let mut parent_edit: Option<Option<Id>> = None;
        let Some(layer) = self.project.comp_mut().layer_mut(id) else {
            return;
        };
        for e in edits {
            match e {
                Edit::Parent(p) => parent_edit = Some(p),
                Edit::Rename(s) => layer.name = s,
                Edit::Blend(m) => layer.blend = m,
                Edit::Matte(m) => layer.matte = m,
                Edit::MatteMode(m) => layer.matte_mode = m,
                Edit::InterpKey(p, interp) => {
                    let _ = match p {
                        Prop::Anchor => layer.transform.anchor.set_interpolation(time, interp),
                        Prop::Position => layer.transform.position.set_interpolation(time, interp),
                        Prop::Scale => layer.transform.scale.set_interpolation(time, interp),
                        Prop::Rotation => layer.transform.rotation.set_interpolation(time, interp),
                        Prop::Opacity => layer.transform.opacity.set_interpolation(time, interp),
                        Prop::Color => layer.color.set_interpolation(time, interp),
                        Prop::Size => match &mut layer.kind {
                            LayerKind::Rect { size }
                            | LayerKind::Ellipse { size }
                            | LayerKind::Image { size, .. } => size.set_interpolation(time, interp),
                            _ => false,
                        },
                        Prop::Path => match &mut layer.kind {
                            LayerKind::Path { path } => path.set_interpolation(time, interp),
                            _ => false,
                        },
                        Prop::FontSize => match &mut layer.kind {
                            LayerKind::Text { font_size, .. } => {
                                font_size.set_interpolation(time, interp)
                            }
                            _ => false,
                        },
                        Prop::TextBox => match &mut layer.kind {
                            LayerKind::Text { box_size, .. } => {
                                box_size.set_interpolation(time, interp)
                            }
                            _ => false,
                        },
                    };
                }
                Edit::PrecompComp(cid) => {
                    if matches!(layer.kind, LayerKind::Precomp { .. }) {
                        layer.kind = LayerKind::Precomp { comp_id: cid };
                    }
                }
                Edit::Scalar(p, v) => match p {
                    Prop::Rotation => layer.transform.rotation.write(time, v),
                    Prop::Opacity => layer.transform.opacity.write(time, v),
                    Prop::FontSize => {
                        if let LayerKind::Text { font_size, .. } = &mut layer.kind {
                            font_size.write(time, v.max(0.0));
                        }
                    }
                    _ => {}
                },
                Edit::Vec2(p, v) => match p {
                    Prop::Anchor => layer.transform.anchor.write(time, v),
                    Prop::Position => layer.transform.position.write(time, v),
                    Prop::Scale => layer.transform.scale.write(time, v),
                    Prop::Size => match &mut layer.kind {
                        LayerKind::Rect { size }
                        | LayerKind::Ellipse { size }
                        | LayerKind::Image { size, .. } => size.write(time, v),
                        _ => {}
                    },
                    Prop::TextBox => {
                        if let LayerKind::Text { box_size, .. } = &mut layer.kind {
                            box_size.write(time, v);
                        }
                    }
                    _ => {}
                },
                Edit::Color(c) => layer.color.write(time, c),
                Edit::TextContent(s) => {
                    if let LayerKind::Text { content, .. } = &mut layer.kind {
                        *content = s;
                    }
                }
                Edit::TextAlignSet(mode) => {
                    if let LayerKind::Text { align, .. } = &mut layer.kind {
                        *align = mode;
                    }
                }
                Edit::MaskAdd => {
                    if let Some(mid) = new_mask_id.take() {
                        let name = format!("Mask {}", layer.masks.len() + 1);
                        layer.masks.push(Mask::new(
                            mid,
                            name,
                            BezierPath::rectangle(Vec2::new(160.0, 120.0)),
                        ));
                    }
                }
                Edit::MaskDelete(i) => {
                    if i < layer.masks.len() {
                        layer.masks.remove(i);
                    }
                }
                Edit::MaskModeSet(i, mode) => {
                    if let Some(m) = layer.masks.get_mut(i) {
                        m.mode = mode;
                    }
                }
                Edit::MaskInvert(i, v) => {
                    if let Some(m) = layer.masks.get_mut(i) {
                        m.inverted = v;
                    }
                }
                Edit::MaskEnabled(i, v) => {
                    if let Some(m) = layer.masks.get_mut(i) {
                        m.enabled = v;
                    }
                }
                Edit::MaskOpacity(i, v) => {
                    if let Some(m) = layer.masks.get_mut(i) {
                        m.opacity.write(time, v.clamp(0.0, 100.0));
                    }
                }
                Edit::MaskOpacityKey(i) => {
                    if let Some(m) = layer.masks.get_mut(i) {
                        m.opacity.toggle_key(time);
                    }
                }
                Edit::MaskFeather(i, v) => {
                    if let Some(m) = layer.masks.get_mut(i) {
                        m.feather = if v.is_finite() { v.max(0.0) } else { 0.0 };
                    }
                }
                Edit::FxAdd(kind) => {
                    if !new_fx_ids.is_empty() {
                        let fx_id = new_fx_ids.remove(0);
                        layer.effects.push(EffectInstance::new(fx_id, kind));
                    }
                }
                Edit::FxDelete(i) => {
                    if i < layer.effects.len() {
                        layer.effects.remove(i);
                    }
                }
                Edit::FxMove(i, delta) => {
                    let len = layer.effects.len();
                    if i < len && len > 1 {
                        let j = (i as i32 + delta).clamp(0, len as i32 - 1) as usize;
                        if i != j {
                            layer.effects.swap(i, j);
                        }
                    }
                }
                Edit::FxEnabled(i, v) => {
                    if let Some(fx) = layer.effects.get_mut(i) {
                        fx.enabled = v;
                    }
                }
                Edit::FxAmount(i, v) => {
                    if let Some(fx) = layer.effects.get_mut(i) {
                        fx.amount.write(time, v);
                    }
                }
                Edit::FxAmount2(i, v) => {
                    if let Some(fx) = layer.effects.get_mut(i) {
                        fx.amount2.write(time, v);
                    }
                }
                Edit::FxOffset(i, v) => {
                    if let Some(fx) = layer.effects.get_mut(i) {
                        fx.offset.write(time, v);
                    }
                }
                Edit::FxKeyAmount(i) => {
                    if let Some(fx) = layer.effects.get_mut(i) {
                        fx.amount.toggle_key(time);
                    }
                }
                Edit::FxKeyAmount2(i) => {
                    if let Some(fx) = layer.effects.get_mut(i) {
                        fx.amount2.toggle_key(time);
                    }
                }
                Edit::FxKeyOffset(i) => {
                    if let Some(fx) = layer.effects.get_mut(i) {
                        fx.offset.toggle_key(time);
                    }
                }
                Edit::MaskVertex(mi, vi, v) => {
                    if let Some(m) = layer.masks.get_mut(mi) {
                        let mut next = m.path.at(time);
                        if vi < next.vertices.len() {
                            next.vertices[vi] = v;
                            m.path.write(time, next);
                        }
                    }
                }
                Edit::InOut(i, o) => {
                    layer.in_point = i.clamp(0.0, duration.max(0.0));
                    layer.out_point = o.clamp(layer.in_point, duration.max(layer.in_point));
                }
                Edit::PathVertex(i, v) => {
                    if let LayerKind::Path { path } = &mut layer.kind {
                        let mut next = path.at(time);
                        if i < next.vertices.len() {
                            next.vertices[i] = v;
                            path.write(time, next);
                        }
                    }
                }
                Edit::PathAddVertex => {
                    if let LayerKind::Path { path } = &mut layer.kind {
                        let mut next = path.at(time);
                        next.vertices.push(BezierVertex::new(Vec2::ZERO));
                        path.write(time, next);
                    }
                }
                Edit::PathClosed(p) => {
                    if let LayerKind::Path { path } = &mut layer.kind {
                        path.write(time, p);
                    }
                }
                Edit::PathDeleteVertex(i) => {
                    if let LayerKind::Path { path } = &mut layer.kind {
                        let mut next = path.at(time);
                        if next.vertices.len() > 2 && i < next.vertices.len() {
                            next.vertices.remove(i);
                            path.write(time, next);
                        }
                    }
                }
                Edit::Toggle(p) => match p {
                    Prop::Anchor => layer.transform.anchor.toggle_key(time),
                    Prop::Position => layer.transform.position.toggle_key(time),
                    Prop::Scale => layer.transform.scale.toggle_key(time),
                    Prop::Rotation => layer.transform.rotation.toggle_key(time),
                    Prop::Opacity => layer.transform.opacity.toggle_key(time),
                    Prop::Color => layer.color.toggle_key(time),
                    Prop::FontSize => {
                        if let LayerKind::Text { font_size, .. } = &mut layer.kind {
                            font_size.toggle_key(time);
                        }
                    }
                    Prop::TextBox => {
                        if let LayerKind::Text { box_size, .. } = &mut layer.kind {
                            box_size.toggle_key(time);
                        }
                    }
                    Prop::Size => match &mut layer.kind {
                        LayerKind::Rect { size }
                        | LayerKind::Ellipse { size }
                        | LayerKind::Image { size, .. } => size.toggle_key(time),
                        _ => {}
                    },
                    Prop::Path => {
                        if let LayerKind::Path { path } = &mut layer.kind {
                            path.toggle_key(time);
                        }
                    }
                },
            }
        }
        if let Some(p) = parent_edit {
            // set_parent refuses cycles; nothing happens if it would loop.
            self.project.comp_mut().set_parent(id, p);
        }
        self.frame_dirty = true;
    }

    fn timeline(&mut self, ui: &mut egui::Ui) {
        let (duration, fps) = (self.project.comp().duration, self.project.comp().frame_rate);
        ui.horizontal(|ui| {
            ui.heading("Timeline");
            ui.monospace(timecode(self.time, fps));
            if ui
                .selectable_label(self.graph_open, "Graph")
                .on_hover_text("Value graph with draggable easing handles (Rotation / Opacity)")
                .clicked()
            {
                self.graph_open = !self.graph_open;
            }
            ui.small("drag a key dot to retime it · drag a layer bar's ends to trim");
        });
        let rows: Vec<TimelineRow> = self
            .project
            .comp()
            .layers
            .iter()
            .rev()
            .map(|l| {
                let tr = &l.transform;
                let mut props: Vec<(&'static str, Target, Vec<f64>)> = vec![
                    (
                        "Anchor",
                        Target::Anchor,
                        tr.anchor
                            .keys
                            .iter()
                            .map(|k| tick_to_seconds(k.time))
                            .collect(),
                    ),
                    (
                        "Position",
                        Target::Position,
                        tr.position
                            .keys
                            .iter()
                            .map(|k| tick_to_seconds(k.time))
                            .collect(),
                    ),
                    (
                        "Scale",
                        Target::Scale,
                        tr.scale
                            .keys
                            .iter()
                            .map(|k| tick_to_seconds(k.time))
                            .collect(),
                    ),
                    (
                        "Rotation",
                        Target::Rotation,
                        tr.rotation
                            .keys
                            .iter()
                            .map(|k| tick_to_seconds(k.time))
                            .collect(),
                    ),
                    (
                        "Opacity",
                        Target::Opacity,
                        tr.opacity
                            .keys
                            .iter()
                            .map(|k| tick_to_seconds(k.time))
                            .collect(),
                    ),
                    (
                        "Color",
                        Target::Color,
                        l.color
                            .keys
                            .iter()
                            .map(|k| tick_to_seconds(k.time))
                            .collect(),
                    ),
                ];
                match &l.kind {
                    LayerKind::Rect { size }
                    | LayerKind::Ellipse { size }
                    | LayerKind::Image { size, .. } => props.push((
                        "Size",
                        Target::Size,
                        size.keys.iter().map(|k| tick_to_seconds(k.time)).collect(),
                    )),
                    LayerKind::Path { path } => props.push((
                        "Path",
                        Target::Path,
                        path.keys.iter().map(|k| tick_to_seconds(k.time)).collect(),
                    )),
                    LayerKind::Text {
                        font_size,
                        box_size,
                        ..
                    } => {
                        props.push((
                            "FontSize",
                            Target::FontSize,
                            font_size
                                .keys
                                .iter()
                                .map(|k| tick_to_seconds(k.time))
                                .collect(),
                        ));
                        props.push((
                            "TextBox",
                            Target::TextBox,
                            box_size
                                .keys
                                .iter()
                                .map(|k| tick_to_seconds(k.time))
                                .collect(),
                        ));
                    }
                    LayerKind::Solid | LayerKind::Precomp { .. } => {}
                }
                let mut all_keys: Vec<f64> = props
                    .iter()
                    .flat_map(|(_, _, k)| k.iter().copied())
                    .collect();
                all_keys.sort_by(f64::total_cmp);
                all_keys.dedup();
                TimelineRow {
                    id: l.id,
                    name: l.name.clone(),
                    in_point: l.in_point,
                    out_point: l.out_point,
                    props,
                    all_keys,
                }
            })
            .collect();
        let mut seek = None;
        let mut select = None;
        let mut bar_action: Option<(Id, BarAction)> = None;
        let mut key_move: Option<(Id, Target, f64, f64)> = None;
        let mut graph_edit: Option<(Id, Target, f64, [f32; 4])> = None;
        egui::ScrollArea::vertical()
            .id_salt("timeline")
            .show(ui, |ui| {
                if let Some(t) = ruler(ui, self.time, duration, 20.0) {
                    seek = Some(t);
                }
                for row in rows {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [110.0, 20.0],
                            egui::SelectableLabel::new(self.selected == Some(row.id), &row.name),
                        )
                        .clicked()
                        .then(|| select = Some(row.id));
                        if let Some(a) = layer_bar(
                            ui,
                            self.time,
                            duration,
                            row.id,
                            row.in_point,
                            row.out_point,
                            &row.all_keys,
                            20.0,
                        ) {
                            bar_action = Some((row.id, a));
                        }
                    });
                    if self.selected == Some(row.id) {
                        for (label, target, keys) in row.props {
                            ui.horizontal(|ui| {
                                ui.add_space(24.0);
                                if ui
                                    .add_sized(
                                        [90.0, 16.0],
                                        egui::SelectableLabel::new(
                                            self.graph_target == Some(target),
                                            egui::RichText::new(label).small(),
                                        ),
                                    )
                                    .clicked()
                                {
                                    self.graph_target = Some(target);
                                }
                                if let Some(res) = key_strip(
                                    ui,
                                    self.time,
                                    duration,
                                    &keys,
                                    16.0,
                                    &mut self.key_drag,
                                    target,
                                ) {
                                    match res {
                                        StripResult::Seek(t) => seek = Some(t),
                                        StripResult::DragKey { from, to } => {
                                            key_move = Some((row.id, target, from, to))
                                        }
                                    }
                                }
                            });
                        }
                    }
                }
                if self.graph_open {
                    if let (Some(id), Some(target)) = (self.selected, self.graph_target) {
                        if let Some(layer) = self.project.comp().layer(id) {
                            if let Some((key_time, handles)) = graph_strip(
                                ui,
                                self.time,
                                duration,
                                layer,
                                target,
                                &mut self.graph_drag,
                            ) {
                                graph_edit = Some((id, target, key_time, handles));
                            }
                        }
                    }
                }
            });
        if let Some(id) = select {
            self.selected = Some(id);
        }
        if let Some(t) = seek {
            self.seek(t);
        }
        match bar_action {
            Some((id, BarAction::Seek(t))) => {
                self.selected = Some(id);
                self.seek(t);
            }
            Some((id, BarAction::TrimIn(t))) => {
                self.begin_edit();
                let duration = self.project.comp().duration;
                if let Some(l) = self.project.comp_mut().layer_mut(id) {
                    l.in_point = t.clamp(0.0, l.out_point.min(duration));
                }
                self.frame_dirty = true;
            }
            Some((id, BarAction::TrimOut(t))) => {
                self.begin_edit();
                let duration = self.project.comp().duration;
                if let Some(l) = self.project.comp_mut().layer_mut(id) {
                    l.out_point = t.clamp(l.in_point, duration.max(l.in_point));
                }
                self.frame_dirty = true;
            }
            None => {}
        }
        if let Some((id, target, from, to)) = key_move {
            self.begin_edit();
            if let Some(l) = self.project.comp_mut().layer_mut(id) {
                move_target_key(l, target, from, to);
            }
            self.frame_dirty = true;
        }
        if let Some((id, target, key_time, handles)) = graph_edit {
            self.begin_edit();
            if let Some(l) = self.project.comp_mut().layer_mut(id) {
                let _ = match target {
                    Target::Rotation => l.transform.rotation.set_bezier(key_time, Some(handles)),
                    Target::Opacity => l.transform.opacity.set_bezier(key_time, Some(handles)),
                    _ => false,
                };
            }
            self.frame_dirty = true;
        }
    }

    /// Pen: add a vertex to the selected path layer (creating one if needed) at a comp point.
    fn pen_add(&mut self, comp_point: Vec2) {
        self.begin_edit();
        let time = self.time;
        let selected_is_path = self
            .selected
            .and_then(|id| self.project.comp().layer(id))
            .is_some_and(|l| matches!(l.kind, LayerKind::Path { .. }));
        if !selected_is_path {
            let n = self.project.comp().layers.len() + 1;
            let id = self.project.add_layer(
                LayerKind::Path {
                    path: Property::new(BezierPath {
                        vertices: Vec::new(),
                        closed: false,
                    }),
                },
                format!("Path {n}"),
            );
            self.selected = Some(id);
        }
        let Some(id) = self.selected else { return };
        let local = self
            .project
            .comp()
            .layer(id)
            .and_then(|l| world_transform(self.project.comp(), l, time).invert())
            .map(|inv| inv.apply(comp_point));
        let Some(local) = local else { return };
        let mut new_index = None;
        if let Some(layer) = self.project.comp_mut().layer_mut(id) {
            if let LayerKind::Path { path } = &mut layer.kind {
                let mut p = path.at(time);
                p.vertices.push(BezierVertex::new(local));
                new_index = Some(p.vertices.len() - 1);
                path.write(time, p);
            }
        }
        self.pen_vertex = new_index;
        self.frame_dirty = true;
    }

    /// Pen: while dragging from a just-added vertex, mirror its tangents around it.
    fn pen_bend(&mut self, comp_point: Vec2) {
        let (Some(id), Some(i)) = (self.selected, self.pen_vertex) else {
            return;
        };
        let time = self.time;
        let Some(inv) = self
            .project
            .comp()
            .layer(id)
            .and_then(|l| world_transform(self.project.comp(), l, time).invert())
        else {
            return;
        };
        let local = inv.apply(comp_point);
        if let Some(layer) = self.project.comp_mut().layer_mut(id) {
            if let LayerKind::Path { path } = &mut layer.kind {
                let mut p = path.at(time);
                if let Some(v) = p.vertices.get_mut(i) {
                    let tangent = Vec2::new(local.x - v.pos.x, local.y - v.pos.y);
                    v.out_tangent = tangent;
                    v.in_tangent = Vec2::new(-tangent.x, -tangent.y);
                    path.write(time, p);
                }
            }
        }
        self.frame_dirty = true;
    }

    /// Half the layer's local bounding box (for the viewer's gizmo).
    fn layer_half_size(&self, id: Id) -> Option<EVec2> {
        let comp = self.project.comp();
        let layer = comp.layer(id)?;
        let t = self.time;
        let half = match &layer.kind {
            LayerKind::Solid => EVec2::new(comp.width as f32 / 2.0, comp.height as f32 / 2.0),
            LayerKind::Rect { size }
            | LayerKind::Ellipse { size }
            | LayerKind::Image { size, .. } => {
                let s = size.at(t);
                EVec2::new(s.x.abs() / 2.0, s.y.abs() / 2.0)
            }
            LayerKind::Text { box_size, .. } => {
                let s = box_size.at(t);
                EVec2::new(s.x.abs() / 2.0, s.y.abs() / 2.0)
            }
            LayerKind::Path { path } => {
                let p = path.at(t);
                let (mut mx, mut my) = (0.0_f32, 0.0_f32);
                for v in &p.vertices {
                    mx = mx.max(v.pos.x.abs());
                    my = my.max(v.pos.y.abs());
                }
                EVec2::new(mx.max(4.0), my.max(4.0))
            }
            LayerKind::Precomp { comp_id } => self
                .project
                .comp_by_id(*comp_id)
                .map(|c| EVec2::new(c.width as f32 / 2.0, c.height as f32 / 2.0))
                .unwrap_or(EVec2::splat(32.0)),
        };
        Some(half)
    }

    fn viewer(&mut self, ui: &mut egui::Ui) {
        let (cw, ch) = (
            self.project.comp().width as f32,
            self.project.comp().height as f32,
        );
        let avail = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, Rounding::ZERO, Color32::from_gray(16));
        let scale = ((rect.width() - 40.0) / cw)
            .min((rect.height() - 40.0) / ch)
            .max(0.01)
            * self.zoom;
        let image_rect =
            Rect::from_center_size(rect.center() + self.pan, EVec2::new(cw * scale, ch * scale));
        painter.rect_filled(image_rect, Rounding::ZERO, Color32::from_gray(38));
        if let Some(t) = &self.texture {
            painter.image(
                t.id(),
                image_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        painter.rect_stroke(
            image_rect,
            Rounding::ZERO,
            Stroke::new(1.0_f32, Color32::from_gray(90)),
        );
        if response.hovered() {
            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            if scroll != 0.0 {
                let old = self.zoom;
                let new_zoom = (self.zoom * (1.0 + scroll * 0.002)).clamp(0.05, 16.0);
                // Zoom around the pointer: the comp point under it stays put.
                let k = new_zoom / old;
                if let Some(p) = ui.input(|i| i.pointer.hover_pos()) {
                    let c_old = rect.center() + self.pan;
                    self.pan += (p - c_old) * (1.0 - k);
                }
                self.zoom = new_zoom;
            }
        }
        // Touch: pinch to zoom and a two-finger drag to pan (Android phones).
        if response.hovered() {
            let (zoom_delta, pan_delta, two_finger) = ui.input(|i| match i.multi_touch() {
                Some(t) => (t.zoom_delta, t.translation_delta, true),
                None => (1.0, EVec2::ZERO, false),
            });
            if two_finger {
                if (zoom_delta - 1.0).abs() > 1e-3 {
                    self.zoom = (self.zoom * zoom_delta).clamp(0.05, 16.0);
                }
                self.pan += pan_delta;
            }
            // Middle mouse drag pans on desktop too.
            if response.dragged_by(egui::PointerButton::Middle) {
                self.pan += response.drag_delta();
            }
        }
        let comp_point = |p: Pos2| {
            Vec2::new(
                (p.x - image_rect.min.x) / scale,
                (p.y - image_rect.min.y) / scale,
            )
        };
        // Gizmo of the selected layer: bounding box, anchor cross, scale corners and a
        // rotate handle. Only in Select mode.
        let mut gizmo_handles: Vec<(GizmoHandle, Pos2)> = Vec::new();
        if self.tool == Tool::Select {
            if let Some(id) = self.selected {
                if let (Some(layer), Some(half)) =
                    (self.project.comp().layer(id), self.layer_half_size(id))
                {
                    let world = world_transform(self.project.comp(), layer, self.time);
                    let to_screen = |v: Vec2| {
                        let c = world.apply(v);
                        Pos2::new(
                            image_rect.min.x + c.x * scale,
                            image_rect.min.y + c.y * scale,
                        )
                    };
                    let corners: Vec<Pos2> = [
                        (-half.x, -half.y),
                        (half.x, -half.y),
                        (half.x, half.y),
                        (-half.x, half.y),
                    ]
                    .iter()
                    .map(|(x, y)| to_screen(Vec2::new(*x, *y)))
                    .collect();
                    painter.add(egui::Shape::closed_line(
                        corners.clone(),
                        Stroke::new(1.0_f32, Color32::from_rgb(120, 200, 255)),
                    ));
                    let a_screen = to_screen(layer.transform.anchor.at(self.time));
                    let accent = Color32::from_rgb(255, 180, 60);
                    painter.line_segment(
                        [
                            a_screen - EVec2::new(8.0, 0.0),
                            a_screen + EVec2::new(8.0, 0.0),
                        ],
                        Stroke::new(1.0_f32, accent),
                    );
                    painter.line_segment(
                        [
                            a_screen - EVec2::new(0.0, 8.0),
                            a_screen + EVec2::new(0.0, 8.0),
                        ],
                        Stroke::new(1.0_f32, accent),
                    );
                    for c in &corners {
                        painter.rect_filled(
                            Rect::from_center_size(*c, EVec2::splat(8.0)),
                            Rounding::same(1.0),
                            Color32::from_rgb(120, 200, 255),
                        );
                        gizmo_handles.push((GizmoHandle::Scale, *c));
                    }
                    let top_mid = corners[0] + (corners[1] - corners[0]) / 2.0;
                    let dir = (top_mid - a_screen).normalized();
                    let rot = top_mid + dir * 24.0;
                    painter.circle_filled(rot, 4.0, accent);
                    gizmo_handles.push((GizmoHandle::Rotate, rot));
                }
            }
        }
        match self.tool {
            Tool::Select => {
                if response.clicked() {
                    if let Some(p) = response.interact_pointer_pos() {
                        self.selected = self.project.layer_at(self.time, comp_point(p));
                    }
                }
                if response.drag_started() {
                    if let Some(p) = response.interact_pointer_pos() {
                        let handle = gizmo_handles
                            .iter()
                            .find(|(_, hp)| hp.distance(p) <= 10.0)
                            .map(|(h, _)| *h);
                        if let Some(handle) = handle {
                            if let Some(id) = self.selected {
                                if let Some(layer) = self.project.comp().layer(id) {
                                    let world =
                                        world_transform(self.project.comp(), layer, self.time);
                                    let anchor_comp =
                                        world.apply(layer.transform.anchor.at(self.time));
                                    let cp = comp_point(p);
                                    self.gizmo = Some(GizmoDrag {
                                        handle,
                                        start_vec: Vec2::new(
                                            cp.x - anchor_comp.x,
                                            cp.y - anchor_comp.y,
                                        ),
                                        start_scale: layer.transform.scale.at(self.time),
                                        start_rotation: layer.transform.rotation.at(self.time),
                                    });
                                }
                            }
                        } else if let Some(hit) = self.project.layer_at(self.time, comp_point(p)) {
                            self.selected = Some(hit);
                        }
                    }
                }
                if let Some(g) = self.gizmo {
                    if response.dragged() {
                        if let Some(p) = response.interact_pointer_pos() {
                            if let Some(id) = self.selected {
                                if let Some(layer) = self.project.comp().layer(id) {
                                    let world =
                                        world_transform(self.project.comp(), layer, self.time);
                                    let anchor_comp =
                                        world.apply(layer.transform.anchor.at(self.time));
                                    let cp = comp_point(p);
                                    let cur = Vec2::new(cp.x - anchor_comp.x, cp.y - anchor_comp.y);
                                    self.begin_edit();
                                    let time = self.time;
                                    if let Some(layer) = self.project.comp_mut().layer_mut(id) {
                                        match g.handle {
                                            GizmoHandle::Scale => {
                                                let d0 = (g.start_vec.x * g.start_vec.x
                                                    + g.start_vec.y * g.start_vec.y)
                                                    .sqrt()
                                                    .max(1e-3);
                                                let d1 = (cur.x * cur.x + cur.y * cur.y).sqrt();
                                                let k = (d1 / d0).clamp(0.01, 100.0);
                                                layer.transform.scale.write(
                                                    time,
                                                    Vec2::new(
                                                        g.start_scale.x * k,
                                                        g.start_scale.y * k,
                                                    ),
                                                );
                                            }
                                            GizmoHandle::Rotate => {
                                                let a0 = g.start_vec.y.atan2(g.start_vec.x);
                                                let a1 = cur.y.atan2(cur.x);
                                                let delta = (a1 - a0).to_degrees();
                                                layer
                                                    .transform
                                                    .rotation
                                                    .write(time, g.start_rotation + delta);
                                            }
                                        }
                                    }
                                    self.frame_dirty = true;
                                }
                            }
                        }
                    }
                    if response.drag_stopped() {
                        self.gizmo = None;
                    }
                } else if response.dragged() {
                    // Move the layer (writes a Position key when it is animated).
                    let delta = response.drag_delta();
                    if delta.length_sq() > 0.0 {
                        if let Some(id) = self.selected {
                            self.begin_edit();
                            let time = self.time;
                            if let Some(layer) = self.project.comp_mut().layer_mut(id) {
                                let pos = layer.transform.position.at(time);
                                layer.transform.position.write(
                                    time,
                                    Vec2::new(pos.x + delta.x / scale, pos.y + delta.y / scale),
                                );
                            }
                            self.frame_dirty = true;
                        }
                    }
                }
            }
            Tool::Pen => {
                if response.clicked() || response.drag_started() {
                    if let Some(p) = response.interact_pointer_pos() {
                        self.pen_add(comp_point(p));
                    }
                }
                if response.dragged() {
                    if let Some(p) = response.interact_pointer_pos() {
                        self.pen_bend(comp_point(p));
                    }
                }
                if response.drag_stopped() {
                    self.pen_vertex = None;
                }
            }
        }
        // Vertex and tangent overlay for the selected path layer.
        if let Some(id) = self.selected {
            if let Some(layer) = self.project.comp().layer(id) {
                if let LayerKind::Path { path } = &layer.kind {
                    let p = path.at(self.time);
                    let world = world_transform(self.project.comp(), layer, self.time);
                    let to_screen = |v: Vec2| {
                        let c = world.apply(v);
                        Pos2::new(
                            image_rect.min.x + c.x * scale,
                            image_rect.min.y + c.y * scale,
                        )
                    };
                    for v in &p.vertices {
                        let s = to_screen(v.pos);
                        painter.line_segment(
                            [s, to_screen(v.out_handle())],
                            Stroke::new(1.0_f32, Color32::from_gray(160)),
                        );
                        painter.line_segment(
                            [s, to_screen(v.in_handle())],
                            Stroke::new(1.0_f32, Color32::from_gray(110)),
                        );
                        painter.circle_filled(s, 3.5, Color32::from_rgb(120, 220, 255));
                    }
                }
            }
        }
        let text_pos = image_rect.min + EVec2::new(6.0, 6.0);
        let label = if self.preview_scale < 1.0 {
            format!(
                "{} - {}x{} - {:.0}% - preview {:.0}%",
                self.project.comp().name,
                self.project.comp().width,
                self.project.comp().height,
                self.zoom * 100.0,
                self.preview_scale * 100.0
            )
        } else {
            format!(
                "{} - {}x{} - {:.0}%",
                self.project.comp().name,
                self.project.comp().width,
                self.project.comp().height,
                self.zoom * 100.0
            )
        };
        painter.text(
            text_pos,
            Align2::LEFT_TOP,
            label,
            FontId::proportional(12.0),
            Color32::from_gray(160),
        );
    }

    fn dialog(&mut self, ctx: &egui::Context) {
        if self.dialog == Dialog::None {
            return;
        }
        let kind = self.dialog;
        if kind == Dialog::CompSettings {
            let Some(mut draft) = self.comp_draft.clone() else {
                self.dialog = Dialog::None;
                return;
            };
            let mut open = true;
            let mut action = None;
            egui::Window::new("Comp Settings")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Name");
                        ui.text_edit_singleline(&mut draft.name);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Width");
                        ui.add(egui::DragValue::new(&mut draft.width).range(1..=8192));
                        ui.label("Height");
                        ui.add(egui::DragValue::new(&mut draft.height).range(1..=8192));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Frame rate");
                        ui.add(
                            egui::DragValue::new(&mut draft.frame_rate)
                                .range(1.0..=240.0)
                                .speed(0.1),
                        );
                        ui.label("Duration (s)");
                        ui.add(
                            egui::DragValue::new(&mut draft.duration)
                                .range(0.1..=3600.0)
                                .speed(0.05),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Background");
                        let mut c = draft.background;
                        if ui.color_edit_button_rgba_unmultiplied(&mut c).changed() {
                            draft.background = c;
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() {
                            action = Some(true);
                        }
                        if ui.button("Cancel").clicked() {
                            action = Some(false);
                        }
                    });
                });
            self.comp_draft = Some(draft.clone());
            if action == Some(true) {
                self.begin_edit();
                let c = self.project.comp_mut();
                c.name = draft.name;
                c.width = draft.width.clamp(1, 8192);
                c.height = draft.height.clamp(1, 8192);
                if draft.frame_rate.is_finite() && draft.frame_rate > 0.0 {
                    c.frame_rate = draft.frame_rate;
                }
                if draft.duration.is_finite() && draft.duration > 0.0 {
                    c.duration = draft.duration;
                }
                c.background = draft.background;
                self.frame_dirty = true;
                self.dialog = Dialog::None;
                self.comp_draft = None;
            } else if action == Some(false) || !open {
                self.dialog = Dialog::None;
                self.comp_draft = None;
            }
            return;
        }
        let title = match kind {
            Dialog::Save => "Save Project As",
            Dialog::Open => "Open Project",
            Dialog::ExportPng => "Export PNG (this frame)",
            Dialog::ExportSeq => "Export PNG Sequence (folder)",
            Dialog::ExportVideo => "Export Video (MP4, needs ffmpeg)",
            Dialog::ExportWebm => "Export WebM with alpha (needs ffmpeg + VP9)",
            Dialog::AddImage => "Add Image (PNG/JPEG path)",
            Dialog::None | Dialog::CompSettings => return,
        };
        let mut open = true;
        let mut path = std::mem::take(&mut self.path);
        let mut action = None;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("Path");
                ui.text_edit_singleline(&mut path);
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        action = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        action = Some(false);
                    }
                });
            });
        self.path = path;
        match action {
            Some(true) => {
                self.dialog = Dialog::None;
                match kind {
                    Dialog::Save => self.save(),
                    Dialog::Open => self.open(),
                    Dialog::ExportPng => self.export_png(),
                    Dialog::ExportSeq => self.export_sequence(),
                    Dialog::ExportVideo => self.export_video(),
                    Dialog::ExportWebm => self.export_webm(),
                    Dialog::AddImage => {
                        let asset = self.path.clone();
                        self.add_layer(LayerKind::Image {
                            asset,
                            size: Property::new(Vec2::new(320.0, 240.0)),
                        });
                    }
                    Dialog::None | Dialog::CompSettings => {}
                }
            }
            Some(false) => self.dialog = Dialog::None,
            None => {}
        }
        if !open {
            self.dialog = Dialog::None;
        }
    }
}

impl eframe::App for KinemaApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.keys(ctx);
        self.advance(ctx);
        self.ensure_frame();
        if self.render_pending {
            ctx.request_repaint();
        }
        self.upload(ctx);
        egui::TopBottomPanel::top("menubar").show(ctx, |ui| self.menu_bar(ui));
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| self.toolbar(ui));
        egui::TopBottomPanel::bottom("timeline")
            .resizable(true)
            .default_height(260.0)
            .show(ctx, |ui| self.timeline(ui));
        egui::SidePanel::left("side")
            .resizable(true)
            .default_width(330.0)
            .show(ctx, |ui| {
                self.layers(ui);
                ui.separator();
                self.properties(ui);
            });
        egui::CentralPanel::default().show(ctx, |ui| self.viewer(ui));
        self.dialog(ctx);
    }
}

// ---------------------------------------------------------------- widgets

fn scalar_row(
    ui: &mut egui::Ui,
    label: &str,
    id: Prop,
    value: f32,
    animated: bool,
) -> Option<Edit> {
    let mut edit = None;
    ui.horizontal(|ui| {
        ui.add_sized([70.0, 18.0], egui::Label::new(label));
        let mut v = value;
        if ui.add(egui::DragValue::new(&mut v).speed(0.5)).changed() {
            edit = Some(Edit::Scalar(id, v));
        }
        if key_button(ui, animated) {
            edit = Some(Edit::Toggle(id));
        }
    });
    edit
}

fn vec2_row(ui: &mut egui::Ui, label: &str, id: Prop, value: Vec2, animated: bool) -> Option<Edit> {
    let mut edit = None;
    ui.horizontal(|ui| {
        ui.add_sized([70.0, 18.0], egui::Label::new(label));
        let (mut x, mut y) = (value.x, value.y);
        let (rx, ry) = (
            ui.add(egui::DragValue::new(&mut x).speed(0.5)),
            ui.add(egui::DragValue::new(&mut y).speed(0.5)),
        );
        if rx.changed() || ry.changed() {
            edit = Some(Edit::Vec2(id, Vec2::new(x, y)));
        }
        if key_button(ui, animated) {
            edit = Some(Edit::Toggle(id));
        }
    });
    edit
}

/// When a key exists at `time`, a small combo to change its interpolation.
fn interp_combo<T: kinema_core::Animatable>(
    ui: &mut egui::Ui,
    p: &Property<T>,
    time: f64,
    prop: Prop,
) -> Option<Edit> {
    use kinema_core::Interpolation;
    let key = p.key_at(time)?;
    let mut edit = None;
    ui.horizontal(|ui| {
        ui.add_space(76.0);
        for (label, interp) in [
            ("Lin", Interpolation::Linear),
            ("Hold", Interpolation::Hold),
            ("Ease", Interpolation::Ease),
            ("Bez", Interpolation::Bezier),
        ] {
            if ui.small(label).clicked() && key.interpolation != interp {
                edit = Some(Edit::InterpKey(prop, interp));
            }
        }
    });
    edit
}

fn key_button(ui: &mut egui::Ui, animated: bool) -> bool {
    ui.selectable_label(animated, "K")
        .on_hover_text("Keyframe at the playhead")
        .clicked()
}

/// Shared background: ruler ticks and the playhead over a strip rect.
fn draw_ruler(painter: &egui::Painter, rect: Rect, playhead: f64, duration: f64) {
    painter.rect_filled(rect, Rounding::ZERO, Color32::from_rgb(28, 28, 32));
    let x = |t: f64| rect.min.x + (t / duration.max(1e-6)) as f32 * rect.width();
    let step = nice_step(duration);
    let mut s = 0.0;
    while s <= duration {
        let xs = x(s);
        painter.line_segment(
            [Pos2::new(xs, rect.min.y), Pos2::new(xs, rect.max.y)],
            Stroke::new(1.0_f32, Color32::from_gray(48)),
        );
        s += step;
    }
    let px = x(playhead);
    painter.line_segment(
        [Pos2::new(px, rect.min.y), Pos2::new(px, rect.max.y)],
        Stroke::new(1.5_f32, Color32::from_rgb(235, 80, 80)),
    );
}

fn time_at(rect: Rect, p: Pos2, duration: f64) -> f64 {
    (((p.x - rect.min.x) / rect.width()) as f64 * duration).clamp(0.0, duration)
}

/// The ruler row: a click or drag anywhere sets the time.
fn ruler(ui: &mut egui::Ui, playhead: f64, duration: f64, height: f32) -> Option<f64> {
    let width = ui.available_width().max(60.0);
    let (rect, response) =
        ui.allocate_exact_size(EVec2::new(width, height), Sense::click_and_drag());
    draw_ruler(&ui.painter_at(rect), rect, playhead, duration);
    if !(response.clicked() || response.dragged()) {
        return None;
    }
    let p = response.interact_pointer_pos()?;
    Some(time_at(rect, p, duration))
}

/// A layer's in/out bar. Dragging its ends trims the layer; clicking the bar seeks.
#[allow(clippy::too_many_arguments)]
fn layer_bar(
    ui: &mut egui::Ui,
    playhead: f64,
    duration: f64,
    id: Id,
    in_point: f64,
    out_point: f64,
    keys: &[f64],
    height: f32,
) -> Option<BarAction> {
    let width = ui.available_width().max(60.0);
    let (rect, response) =
        ui.allocate_exact_size(EVec2::new(width, height), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    draw_ruler(&painter, rect, playhead, duration);
    let x = |t: f64| rect.min.x + (t / duration.max(1e-6)) as f32 * rect.width();
    let bar = Rect::from_x_y_ranges(
        x(in_point)..=x(out_point),
        rect.min.y + 3.0..=rect.max.y - 3.0,
    );
    painter.rect_filled(bar, Rounding::same(2.0), Color32::from_rgb(70, 110, 170));
    for k in keys {
        painter.circle_filled(
            Pos2::new(x(*k), rect.center().y),
            3.0,
            Color32::from_rgb(240, 200, 90),
        );
    }
    let grab = 6.0;
    let in_rect = Rect::from_min_max(
        Pos2::new(bar.min.x - grab, bar.min.y),
        Pos2::new(bar.min.x + grab, bar.max.y),
    );
    let out_rect = Rect::from_min_max(
        Pos2::new(bar.max.x - grab, bar.min.y),
        Pos2::new(bar.max.x + grab, bar.max.y),
    );
    let in_resp = ui.interact(in_rect, ui.id().with(("trim-in", id)), Sense::drag());
    let out_resp = ui.interact(out_rect, ui.id().with(("trim-out", id)), Sense::drag());
    let pointer_time =
        |r: &egui::Response| r.interact_pointer_pos().map(|p| time_at(rect, p, duration));
    if in_resp.dragged() || in_resp.drag_stopped() {
        if let Some(t) = pointer_time(&in_resp) {
            return Some(BarAction::TrimIn(t));
        }
    }
    if out_resp.dragged() || out_resp.drag_stopped() {
        if let Some(t) = pointer_time(&out_resp) {
            return Some(BarAction::TrimOut(t));
        }
    }
    let hover_handle = in_resp.hovered() || out_resp.hovered();
    if !hover_handle && (response.clicked() || response.dragged()) {
        let p = response.interact_pointer_pos()?;
        return Some(BarAction::Seek(time_at(rect, p, duration)));
    }
    None
}

/// A property's key strip. Dragging a key dot retimes it (`drag` remembers which key is
/// being dragged across frames); clicking elsewhere seeks, snapping onto nearby dots.
fn key_strip(
    ui: &mut egui::Ui,
    playhead: f64,
    duration: f64,
    keys: &[f64],
    height: f32,
    drag: &mut Option<(Target, f64)>,
    target: Target,
) -> Option<StripResult> {
    let width = ui.available_width().max(60.0);
    let (rect, response) =
        ui.allocate_exact_size(EVec2::new(width, height), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    draw_ruler(&painter, rect, playhead, duration);
    let x = |t: f64| rect.min.x + (t / duration.max(1e-6)) as f32 * rect.width();
    for k in keys {
        painter.circle_filled(
            Pos2::new(x(*k), rect.center().y),
            3.5,
            Color32::from_rgb(240, 200, 90),
        );
    }
    let p = response.interact_pointer_pos();
    let nearest_key = |px: f32| {
        keys.iter()
            .copied()
            .filter(|k| (x(*k) - px).abs() <= 6.0)
            .min_by(|a, b| (x(*a) - px).abs().total_cmp(&(x(*b) - px).abs()))
    };
    if response.drag_started() {
        if let Some(p) = p {
            if let Some(k) = nearest_key(p.x) {
                *drag = Some((target, k));
            }
        }
    }
    if response.dragged() || response.drag_stopped() {
        if let (Some((tg, from)), Some(p)) = (*drag, p) {
            if tg == target {
                let to = time_at(rect, p, duration);
                *drag = if response.drag_stopped() {
                    None
                } else {
                    Some((target, to))
                };
                return Some(StripResult::DragKey { from, to });
            }
        }
    }
    if response.clicked() {
        if let Some(p) = p {
            let t = time_at(rect, p, duration);
            return Some(StripResult::Seek(nearest_key(p.x).unwrap_or(t)));
        }
    }
    None
}

/// Value graph for one scalar property: the curve over time, its keys, and the easing
/// handles of the key nearest the playhead (drag them to reshape the interpolation).
/// Returns the key time and the new handles when they were dragged.
fn graph_strip(
    ui: &mut egui::Ui,
    playhead: f64,
    duration: f64,
    layer: &kinema_core::Layer,
    target: Target,
    drag: &mut Option<GraphDrag>,
) -> Option<(f64, [f32; 4])> {
    let sample: fn(&kinema_core::Layer, f64) -> f32 = match target {
        Target::Rotation => |l, t| l.transform.rotation.at(t),
        Target::Opacity => |l, t| l.transform.opacity.at(t),
        _ => {
            ui.small("The graph shows Rotation and Opacity for now.");
            return None;
        }
    };
    let keys: Vec<(f64, Option<[f32; 4]>)> = match target {
        Target::Rotation => layer
            .transform
            .rotation
            .keys
            .iter()
            .map(|k| (tick_to_seconds(k.time), k.bezier))
            .collect(),
        Target::Opacity => layer
            .transform
            .opacity
            .keys
            .iter()
            .map(|k| (tick_to_seconds(k.time), k.bezier))
            .collect(),
        _ => return None,
    };
    if keys.len() < 2 {
        ui.small("Add at least two keys to see the graph.");
        return None;
    }
    let width = ui.available_width().max(60.0);
    let (rect, response) =
        ui.allocate_exact_size(EVec2::new(width, 120.0), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, Rounding::ZERO, Color32::from_rgb(22, 22, 26));

    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for (t, _) in &keys {
        let v = sample(layer, *t);
        lo = lo.min(v);
        hi = hi.max(v);
    }
    if hi <= lo {
        lo -= 1.0;
        hi += 1.0;
    }
    let pad = (hi - lo) * 0.15;
    let (lo, hi) = (lo - pad, hi + pad);

    let x = |t: f64| rect.min.x + (t / duration.max(1e-6)) as f32 * rect.width();
    let y = |v: f32| rect.max.y - ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * rect.height();

    let mut pts = Vec::with_capacity(161);
    for i in 0..=160 {
        let t = duration * i as f64 / 160.0;
        pts.push(Pos2::new(x(t), y(sample(layer, t))));
    }
    painter.add(egui::Shape::line(
        pts,
        Stroke::new(1.0_f32, Color32::from_rgb(120, 200, 255)),
    ));
    for (t, _) in &keys {
        painter.circle_filled(
            Pos2::new(x(*t), y(sample(layer, *t))),
            3.5,
            Color32::from_rgb(240, 200, 90),
        );
    }
    let px = x(playhead);
    painter.line_segment(
        [Pos2::new(px, rect.min.y), Pos2::new(px, rect.max.y)],
        Stroke::new(1.0_f32, Color32::from_rgb(235, 80, 80)),
    );

    // Handles of the key nearest the playhead, for the segment that follows it.
    let (i, t0) = keys
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (a.0 - playhead).abs().total_cmp(&(b.0 - playhead).abs()))
        .map(|(i, k)| (i, k.0))?;
    let t1 = keys.get(i + 1)?.0;
    let (v0, v1) = (sample(layer, t0), sample(layer, t1));
    let handles = keys[i].1.unwrap_or([0.42, 0.0, 0.58, 1.0]);
    let kp0 = Pos2::new(x(t0), y(v0));
    let kp1 = Pos2::new(x(t1), y(v1));
    let h1 = Pos2::new(
        x(t0 + handles[0] as f64 * (t1 - t0)),
        y(v0 + handles[1] * (v1 - v0)),
    );
    let h2 = Pos2::new(
        x(t0 + handles[2] as f64 * (t1 - t0)),
        y(v0 + handles[3] * (v1 - v0)),
    );
    painter.line_segment([kp0, h1], Stroke::new(1.0_f32, Color32::from_gray(120)));
    painter.line_segment([kp1, h2], Stroke::new(1.0_f32, Color32::from_gray(120)));
    painter.circle_filled(h1, 4.0, Color32::from_rgb(240, 200, 90));
    painter.circle_filled(h2, 4.0, Color32::from_rgb(120, 220, 255));

    if response.drag_started() {
        if let Some(p) = response.interact_pointer_pos() {
            if h1.distance(p) <= 10.0 {
                *drag = Some(GraphDrag::Out(t0));
            } else if h2.distance(p) <= 10.0 {
                *drag = Some(GraphDrag::In(t0));
            }
        }
    }
    if response.dragged() || response.drag_stopped() {
        if let (Some(d), Some(p)) = (*drag, response.interact_pointer_pos()) {
            let dt = match d {
                GraphDrag::Out(t) | GraphDrag::In(t) => t,
            };
            if (dt - t0).abs() < 1e-9 {
                let span_x = (x(t1) - x(t0)).max(1e-3);
                let span_y = y(v1) - y(v0);
                let mut next = handles;
                let u = ((p.x - x(t0)) / span_x).clamp(0.0, 1.0);
                let v = if span_y.abs() > 1e-3 {
                    ((p.y - y(v0)) / span_y).clamp(-2.0, 3.0)
                } else {
                    0.0
                };
                match d {
                    GraphDrag::Out(_) => {
                        next[0] = u;
                        next[1] = v;
                    }
                    GraphDrag::In(_) => {
                        next[2] = u;
                        next[3] = v;
                    }
                }
                if response.drag_stopped() {
                    *drag = None;
                }
                return Some((t0, next));
            }
        }
    }
    None
}

fn nice_step(duration: f64) -> f64 {
    if duration <= 5.0 {
        1.0
    } else if duration <= 20.0 {
        2.0
    } else {
        5.0
    }
}

/// Timecode `m:ss.ff` at `fps`.
fn timecode(t: f64, fps: f64) -> String {
    let fps = fps.max(1.0);
    let total = (t.max(0.0) * fps).round() as i64;
    let f = total % fps as i64;
    let s = total / fps as i64;
    format!("{}:{:02}.{:02}", s / 60, s % 60, f)
}
