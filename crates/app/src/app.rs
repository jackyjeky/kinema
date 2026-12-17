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
    tick_to_seconds, BezierPath, BezierVertex, Comp, EffectInstance, EffectKind, Frame, Id,
    LayerKind, Mask, MaskMode, Project, Property, RenderOptions, TextAlign, Vec2,
};

/// One render job for the worker thread. `gen` increases with every request so stale
/// results (superseded while the user was scrubbing) can be dropped on arrival.
struct RenderRequest {
    gen: u64,
    comp: Comp,
    time: f64,
    scale: f32,
}

/// What a layers-panel row asks for, applied after the list is drawn.
enum RowAction {
    Select(Id),
    Toggle(Id),
    Delete(Id),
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
    InOut(f64, f64),
    PathVertex(usize, BezierVertex),
    PathAddVertex,
    PathDeleteVertex(usize),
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
    FxEnabled(usize, bool),
    FxAmount(usize, f32),
    FxAmount2(usize, f32),
    FxOffset(usize, Vec2),
    FxKeyAmount(usize),
    FxKeyAmount2(usize),
    FxKeyOffset(usize),
    Toggle(Prop),
}

/// One timeline row: layer id, name, all its key times (seconds), and per-property key times.
type TimelineRow = (Id, String, Vec<f64>, Vec<(&'static str, Vec<f64>)>);

#[derive(Clone, Copy, PartialEq)]
enum Dialog {
    None,
    Save,
    Open,
    ExportPng,
    ExportSeq,
    AddImage,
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
    /// Preview resolution fed to the renderer (1.0 = full, 0.5 = half, 0.25 = quarter).
    preview_scale: f32,
    render_tx: Option<Sender<RenderRequest>>,
    render_rx: Option<Receiver<(u64, Frame)>>,
    render_gen: u64,
    render_pending: bool,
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
                let frame =
                    kinema_core::render(&req.comp, req.time, RenderOptions { scale: req.scale });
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
            preview_scale: 1.0,
            render_tx,
            render_rx,
            render_gen: 0,
            render_pending: false,
            status: "Space plays, Ctrl+Z undoes. Drag a value, click K to key it.".into(),
            path: "kinema-project.json".into(),
            dialog: Dialog::None,
        }
    }

    // ------------------------------------------------------------ state helpers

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

    fn delete_selected(&mut self) {
        let Some(id) = self.selected else { return };
        self.begin_edit();
        if self.project.remove_layer(id) {
            self.selected = None;
            self.frame_dirty = true;
        }
    }

    fn save(&mut self) {
        match std::fs::write(&self.path, self.project.to_json()) {
            Ok(()) => self.status = format!("Saved {}", self.path),
            Err(e) => self.status = format!("Save failed: {e}"),
        }
    }

    /// Export the current frame as a full-resolution PNG to `self.path`.
    fn export_png(&mut self) {
        let frame =
            kinema_core::render(self.project.comp(), self.time, RenderOptions { scale: 1.0 });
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
            let frame = kinema_core::render(&comp, t, RenderOptions { scale: 1.0 });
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

    fn open(&mut self) {
        let result = std::fs::read_to_string(&self.path)
            .map_err(|e| e.to_string())
            .and_then(|text| Project::from_json(&text).map_err(|e| e.to_string()));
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
                    comp: self.project.comp().clone(),
                    time: self.time,
                    scale: self.preview_scale,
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
        let (space, left, right, undo, redo, delete, escape) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.modifiers.command && i.key_pressed(egui::Key::Z) && !i.modifiers.shift,
                i.modifiers.command
                    && (i.key_pressed(egui::Key::Y)
                        || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
                i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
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
                if ui.button("New Path").clicked() {
                    self.add_layer(LayerKind::Path {
                        path: Property::new(BezierPath::rectangle(Vec2::new(320.0, 180.0))),
                    });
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
            }
            if ui.button("-").clicked() {
                self.zoom = (self.zoom / 1.25).clamp(0.05, 16.0);
            }
            if ui.button("+").clicked() {
                self.zoom = (self.zoom * 1.25).clamp(0.05, 16.0);
            }
            ui.monospace(format!("{:.0}%", self.zoom * 100.0));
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
        ui.heading(format!("Transform - {}", layer.name));
        let t = self.time;
        let mut edits = Vec::new();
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
                ui.horizontal(|ui| {
                    ui.add_sized([70.0, 18.0], egui::Label::new("Path"));
                    if key_button(ui, path.animated()) {
                        edits.push(Edit::Toggle(Prop::Path));
                    }
                    if ui.small_button("+ vertex").clicked() {
                        edits.push(Edit::PathAddVertex);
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
            LayerKind::Solid => {}
        }
        if let LayerKind::Image { asset, .. } = &layer.kind {
            ui.horizontal(|ui| {
                ui.label("Asset");
                ui.monospace(asset);
            });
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
                    EffectKind::Glow,
                    EffectKind::DropShadow,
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
                    EffectKind::Glow => ("Intensity", "Radius"),
                    EffectKind::DropShadow => ("Blur", "Opacity"),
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
                if fx.kind == EffectKind::DropShadow {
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
        let Some(layer) = self.project.comp_mut().layer_mut(id) else {
            return;
        };
        for e in edits {
            match e {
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
        self.frame_dirty = true;
    }

    fn timeline(&mut self, ui: &mut egui::Ui) {
        let (duration, fps) = (self.project.comp().duration, self.project.comp().frame_rate);
        ui.horizontal(|ui| {
            ui.heading("Timeline");
            ui.monospace(timecode(self.time, fps));
            if ui.small_button("Fit time").clicked() {
                // The timeline always shows the whole comp; this is a reminder of its span.
                self.status = format!("The whole composition: {duration:.2} s");
            }
        });
        let rows: Vec<TimelineRow> = self
            .project
            .comp()
            .layers
            .iter()
            .rev()
            .map(|l| {
                let tr = &l.transform;
                let mut all = Vec::new();
                let mut props: Vec<(&'static str, Vec<f64>)> = vec![
                    (
                        "Anchor",
                        tr.anchor
                            .keys
                            .iter()
                            .map(|k| tick_to_seconds(k.time))
                            .collect(),
                    ),
                    (
                        "Position",
                        tr.position
                            .keys
                            .iter()
                            .map(|k| tick_to_seconds(k.time))
                            .collect(),
                    ),
                    (
                        "Scale",
                        tr.scale
                            .keys
                            .iter()
                            .map(|k| tick_to_seconds(k.time))
                            .collect(),
                    ),
                    (
                        "Rotation",
                        tr.rotation
                            .keys
                            .iter()
                            .map(|k| tick_to_seconds(k.time))
                            .collect(),
                    ),
                    (
                        "Opacity",
                        tr.opacity
                            .keys
                            .iter()
                            .map(|k| tick_to_seconds(k.time))
                            .collect(),
                    ),
                ];
                props.push((
                    "Color",
                    l.color
                        .keys
                        .iter()
                        .map(|k| tick_to_seconds(k.time))
                        .collect(),
                ));
                match &l.kind {
                    LayerKind::Rect { size }
                    | LayerKind::Ellipse { size }
                    | LayerKind::Image { size, .. } => props.push((
                        "Size",
                        size.keys.iter().map(|k| tick_to_seconds(k.time)).collect(),
                    )),
                    LayerKind::Path { path } => props.push((
                        "Path",
                        path.keys.iter().map(|k| tick_to_seconds(k.time)).collect(),
                    )),
                    LayerKind::Text {
                        font_size,
                        box_size,
                        ..
                    } => {
                        props.push((
                            "FontSize",
                            font_size
                                .keys
                                .iter()
                                .map(|k| tick_to_seconds(k.time))
                                .collect(),
                        ));
                        props.push((
                            "TextBox",
                            box_size
                                .keys
                                .iter()
                                .map(|k| tick_to_seconds(k.time))
                                .collect(),
                        ));
                    }
                    LayerKind::Solid => {}
                }
                for (_, keys) in &props {
                    all.extend(keys.iter().copied());
                }
                all.sort_by(f64::total_cmp);
                all.dedup();
                (l.id, l.name.clone(), all, props)
            })
            .collect();
        let mut seek = None;
        let mut select = None;
        egui::ScrollArea::vertical()
            .id_salt("timeline")
            .show(ui, |ui| {
                if let Some(t) = strip(ui, self.time, duration, &[], 20.0) {
                    seek = Some(t);
                }
                for (id, name, keys, props) in rows {
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(self.selected == Some(id), name)
                            .clicked()
                        {
                            select = Some(id);
                        }
                        if let Some(t) = strip(ui, self.time, duration, &keys, 20.0) {
                            seek = Some(t);
                        }
                    });
                    if self.selected == Some(id) {
                        for (label, keys) in props {
                            ui.horizontal(|ui| {
                                ui.add_space(24.0);
                                ui.small(label);
                                if let Some(t) = strip(ui, self.time, duration, &keys, 16.0) {
                                    seek = Some(t);
                                }
                            });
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
        let image_rect = Rect::from_center_size(rect.center(), EVec2::new(cw * scale, ch * scale));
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
                self.zoom = (self.zoom * (1.0 + scroll * 0.002)).clamp(0.05, 16.0);
            }
        }
        if response.clicked() {
            if let Some(p) = response.interact_pointer_pos() {
                let comp_point = Vec2::new(
                    (p.x - image_rect.min.x) / scale,
                    (p.y - image_rect.min.y) / scale,
                );
                self.selected = self.project.comp().layer_at(self.time, comp_point);
            }
        }
        // Direct manipulation: dragging a layer in the viewer moves its Position
        // (writing a keyframe when Position is animated, one undo step per drag burst).
        if response.drag_started() {
            if let Some(p) = response.interact_pointer_pos() {
                let comp_point = Vec2::new(
                    (p.x - image_rect.min.x) / scale,
                    (p.y - image_rect.min.y) / scale,
                );
                if let Some(hit) = self.project.comp().layer_at(self.time, comp_point) {
                    self.selected = Some(hit);
                }
            }
        }
        if response.dragged() {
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
        let title = match kind {
            Dialog::Save => "Save Project As",
            Dialog::Open => "Open Project",
            Dialog::ExportPng => "Export PNG (this frame)",
            Dialog::ExportSeq => "Export PNG Sequence (folder)",
            Dialog::AddImage => "Add Image (PNG/JPEG path)",
            Dialog::None => return,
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
                    Dialog::AddImage => {
                        let asset = self.path.clone();
                        self.add_layer(LayerKind::Image {
                            asset,
                            size: Property::new(Vec2::new(320.0, 240.0)),
                        });
                    }
                    Dialog::None => {}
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

fn key_button(ui: &mut egui::Ui, animated: bool) -> bool {
    ui.selectable_label(animated, "K")
        .on_hover_text("Keyframe at the playhead")
        .clicked()
}

/// A time strip: a ruler of the whole composition, the keys as dots, the playhead, and a click
/// or drag anywhere setting the time (a click on a dot lands on that key exactly).
fn strip(
    ui: &mut egui::Ui,
    playhead: f64,
    duration: f64,
    keys: &[f64],
    height: f32,
) -> Option<f64> {
    let width = ui.available_width().max(60.0);
    let (rect, response) =
        ui.allocate_exact_size(EVec2::new(width, height), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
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
    for k in keys {
        painter.circle_filled(
            Pos2::new(x(*k), rect.center().y),
            3.0,
            Color32::from_rgb(240, 200, 90),
        );
    }
    let px = x(playhead);
    painter.line_segment(
        [Pos2::new(px, rect.min.y), Pos2::new(px, rect.max.y)],
        Stroke::new(1.5_f32, Color32::from_rgb(235, 80, 80)),
    );
    if !(response.clicked() || response.dragged()) {
        return None;
    }
    let p = response.interact_pointer_pos()?;
    let t = ((p.x - rect.min.x) / rect.width()) as f64 * duration;
    // Snapping to a nearby dot makes a key easy to land on.
    let snap = keys
        .iter()
        .copied()
        .filter(|k| (x(*k) - p.x).abs() <= 5.0)
        .min_by(|a, b| (x(*a) - p.x).abs().total_cmp(&(x(*b) - p.x).abs()));
    Some(snap.unwrap_or(t).clamp(0.0, duration))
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
