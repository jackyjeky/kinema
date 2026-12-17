//! Project model: layers, compositions, projects.

use serde::{Deserialize, Serialize};

use crate::migration::SCHEMA_VERSION;
use crate::path::BezierPath;
use crate::property::Property;
use crate::types::{Id, Vec2};

/// What a layer draws (its colour is on the layer, animatable since schema v2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LayerKind {
    /// Fills the whole composition.
    Solid,
    /// A rectangle of this (animatable) size, centred on local (0,0).
    Rect { size: Property<Vec2> },
    /// An ellipse of this (animatable) bounding-box size, centred on local (0,0).
    Ellipse { size: Property<Vec2> },
    /// A bezier path (animatable), filled with the layer colour.
    Path { path: Property<BezierPath> },
    /// An image file (PNG/JPEG path; desktop MVP — bundled assets come with the
    /// Android AssetStore), drawn into this animatable size, centred on local (0,0).
    /// The layer colour is ignored for image layers.
    Image { asset: String, size: Property<Vec2> },
    /// A text block: `content` wrapped into `box_size` (animatable), drawn with the
    /// layer colour at `font_size` (animatable, in local pixels).
    Text {
        content: String,
        font_size: Property<f32>,
        box_size: Property<Vec2>,
        #[serde(default)]
        align: TextAlign,
    },
    /// Another composition nested in this one, drawn at the referenced comp's size.
    /// Self/mutual references are stopped by a recursion depth limit at render time.
    Precomp { comp_id: Id },
}

/// Horizontal alignment of text lines inside their box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

impl LayerKind {
    pub fn label(&self) -> &'static str {
        match self {
            LayerKind::Solid => "Solid",
            LayerKind::Rect { .. } => "Rectangle",
            LayerKind::Ellipse { .. } => "Ellipse",
            LayerKind::Path { .. } => "Path",
            LayerKind::Image { .. } => "Image",
            LayerKind::Text { .. } => "Text",
            LayerKind::Precomp { .. } => "Precomp",
        }
    }
}

/// A layer's transform. Position is where the anchor lands in the composition; scale is a
/// percentage (100 = unchanged); rotation is degrees clockwise.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Transform {
    pub anchor: Property<Vec2>,
    pub position: Property<Vec2>,
    pub scale: Property<Vec2>,
    pub rotation: Property<f32>,
    pub opacity: Property<f32>,
}

impl Transform {
    pub fn at(centre: Vec2) -> Self {
        Self {
            anchor: Property::new(Vec2::ZERO),
            position: Property::new(centre),
            scale: Property::new(Vec2::new(100.0, 100.0)),
            rotation: Property::new(0.0),
            opacity: Property::new(100.0),
        }
    }
}

/// How a layer's pixels combine with what is already drawn underneath.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlendMode {
    #[default]
    Normal,
    Add,
    Multiply,
    Screen,
    Overlay,
}

impl BlendMode {
    pub fn label(&self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Add => "Add",
            BlendMode::Multiply => "Multiply",
            BlendMode::Screen => "Screen",
            BlendMode::Overlay => "Overlay",
        }
    }

    /// The per-channel blend function `B(backdrop, source)` on straight colours 0..=1.
    pub fn blend(&self, cb: f32, cs: f32) -> f32 {
        match self {
            BlendMode::Normal => cs,
            BlendMode::Add => (cb + cs).min(1.0),
            BlendMode::Multiply => cb * cs,
            BlendMode::Screen => cb + cs - cb * cs,
            BlendMode::Overlay => {
                if cb <= 0.5 {
                    2.0 * cb * cs
                } else {
                    1.0 - 2.0 * (1.0 - cb) * (1.0 - cs)
                }
            }
        }
    }
}

/// How a track matte layer limits the layer it is attached to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatteMode {
    /// Show the layer where the matte is opaque.
    #[default]
    Alpha,
    AlphaInverted,
    /// Show the layer by the matte's luminance.
    Luma,
    LumaInverted,
}

impl MatteMode {
    pub fn label(&self) -> &'static str {
        match self {
            MatteMode::Alpha => "Alpha",
            MatteMode::AlphaInverted => "Alpha Inv",
            MatteMode::Luma => "Luma",
            MatteMode::LumaInverted => "Luma Inv",
        }
    }

    pub fn inverted(&self) -> bool {
        matches!(self, MatteMode::AlphaInverted | MatteMode::LumaInverted)
    }

    pub fn luma(&self) -> bool {
        matches!(self, MatteMode::Luma | MatteMode::LumaInverted)
    }
}

/// How a mask combines with the running mask factor (applied in list order).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaskMode {
    /// Show where this mask is (union with earlier masks).
    #[default]
    Add,
    /// Hide where this mask is.
    Subtract,
    /// Show only where this mask and everything before it overlap.
    Intersect,
}

/// A bezier-path mask on a layer, in the layer's local coordinates (same space as shapes).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    pub id: Id,
    pub name: String,
    pub path: Property<BezierPath>,
    pub mode: MaskMode,
    pub inverted: bool,
    /// 0..=100, animatable.
    pub opacity: Property<f32>,
    /// Feather radius in composition pixels (0 = hard edge).
    pub feather: f32,
    pub enabled: bool,
}

impl Mask {
    pub fn new(id: Id, name: impl Into<String>, path: BezierPath) -> Self {
        Self {
            id,
            name: name.into(),
            path: Property::new(path),
            mode: MaskMode::Add,
            inverted: false,
            opacity: Property::new(100.0),
            feather: 0.0,
            enabled: true,
        }
    }
}

/// A linear effect-stack entry. `amount`/`amount2`/`offset` are generic animatable
/// parameters whose meaning depends on `kind` (documented on `EffectInstance::new`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectKind {
    /// amount = blur radius in pixels.
    Blur,
    /// amount = -100..100 brightness shift.
    Brightness,
    /// amount = -100..100 contrast around mid grey.
    Contrast,
    /// amount = -100..100 saturation around luminance.
    Saturation,
    /// amount = intensity 0..100, amount2 = blur radius.
    Glow,
    /// amount = shadow blur radius, amount2 = shadow opacity 0..100, offset = shift.
    /// Shadow colour is black in this version.
    DropShadow,
    /// amount = mix 0..100 between the original and its inverted colour.
    Invert,
    /// amount = mix 0..100 between the original and luminance grey.
    Grayscale,
    /// amount = blur length in pixels, amount2 = direction in degrees.
    DirectionalBlur,
    /// amount = scale percent, amount2 = rotation degrees, offset = position shift.
    Transform,
}

impl EffectKind {
    pub fn label(&self) -> &'static str {
        match self {
            EffectKind::Blur => "Blur",
            EffectKind::Brightness => "Brightness",
            EffectKind::Contrast => "Contrast",
            EffectKind::Saturation => "Saturation",
            EffectKind::Glow => "Glow",
            EffectKind::DropShadow => "Drop Shadow",
            EffectKind::Invert => "Invert",
            EffectKind::Grayscale => "Grayscale",
            EffectKind::DirectionalBlur => "Directional Blur",
            EffectKind::Transform => "Transform",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EffectInstance {
    pub id: Id,
    pub kind: EffectKind,
    pub enabled: bool,
    pub amount: Property<f32>,
    pub amount2: Property<f32>,
    pub offset: Property<Vec2>,
}

impl EffectInstance {
    pub fn new(id: Id, kind: EffectKind) -> Self {
        let (amount, amount2, offset) = match kind {
            EffectKind::Blur => (8.0, 0.0, Vec2::ZERO),
            EffectKind::Brightness | EffectKind::Contrast | EffectKind::Saturation => {
                (0.0, 0.0, Vec2::ZERO)
            }
            EffectKind::Glow => (50.0, 12.0, Vec2::ZERO),
            EffectKind::DropShadow => (8.0, 60.0, Vec2::new(8.0, 8.0)),
            EffectKind::Invert | EffectKind::Grayscale => (100.0, 0.0, Vec2::ZERO),
            EffectKind::DirectionalBlur => (12.0, 0.0, Vec2::ZERO),
            EffectKind::Transform => (100.0, 0.0, Vec2::ZERO),
        };
        Self {
            id,
            kind,
            enabled: true,
            amount: Property::new(amount),
            amount2: Property::new(amount2),
            offset: Property::new(offset),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Layer {
    pub id: Id,
    pub name: String,
    pub kind: LayerKind,
    /// RGBA, 0..=1, animatable.
    pub color: Property<[f32; 4]>,
    pub transform: Transform,
    pub in_point: f64,
    pub out_point: f64,
    pub enabled: bool,
    #[serde(default)]
    pub masks: Vec<Mask>,
    #[serde(default)]
    pub effects: Vec<EffectInstance>,
    /// Parent layer: this layer's transform is applied inside the parent's.
    #[serde(default)]
    pub parent: Option<Id>,
    #[serde(default)]
    pub blend: BlendMode,
    /// A layer used as this layer's track matte (it is then not drawn on its own, as in
    /// After Effects).
    #[serde(default)]
    pub matte: Option<Id>,
    #[serde(default)]
    pub matte_mode: MatteMode,
}

impl Layer {
    /// The layer's position (anchor included) at `time`, for the UI's handles.
    pub fn position_at(&self, time: f64) -> Vec2 {
        self.transform.position.at(time)
    }

    pub fn visible_at(&self, time: f64) -> bool {
        self.enabled && time >= self.in_point && time <= self.out_point
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Comp {
    pub id: Id,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub frame_rate: f64,
    /// Seconds.
    pub duration: f64,
    /// RGBA, 0..=1.
    pub background: [f32; 4],
    /// Bottom to top in drawing order; the UI shows the last one first, as After Effects does.
    pub layers: Vec<Layer>,
}

impl Comp {
    pub fn new(id: Id, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            width: 1920,
            height: 1080,
            frame_rate: 30.0,
            duration: 10.0,
            background: [0.1, 0.1, 0.12, 1.0],
            layers: Vec::new(),
        }
    }

    pub fn centre(&self) -> Vec2 {
        Vec2::new(self.width as f32 / 2.0, self.height as f32 / 2.0)
    }

    pub fn layer(&self, id: Id) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }

    pub fn layer_mut(&mut self, id: Id) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.id == id)
    }

    pub fn layer_at(&self, time: f64, point: Vec2) -> Option<Id> {
        crate::render::hit_test(std::slice::from_ref(self), self, time, point)
    }

    /// Sets a layer's parent, refusing self-parenting and cycles.
    pub fn set_parent(&mut self, id: Id, parent: Option<Id>) -> bool {
        if Some(id) == parent {
            return false;
        }
        // Walk up from the proposed parent: if we meet `id`, this would form a cycle.
        let mut cur = parent;
        let mut steps = 0;
        while let Some(p) = cur {
            if p == id {
                return false;
            }
            steps += 1;
            if steps > self.layers.len() {
                return false; // a pre-existing cycle in loaded data: refuse rather than loop
            }
            cur = self.layer(p).and_then(|l| l.parent);
        }
        match self.layer_mut(id) {
            Some(l) => {
                l.parent = parent;
                true
            }
            None => false,
        }
    }

    /// Moves a layer by `delta` in the drawing order (+1 = up/on top, -1 = down), clamped.
    /// Returns whether anything moved.
    pub fn move_layer(&mut self, id: Id, delta: i32) -> bool {
        let Some(i) = self.layers.iter().position(|l| l.id == id) else {
            return false;
        };
        let j = (i as i64 + delta as i64).clamp(0, self.layers.len() as i64 - 1) as usize;
        if i == j {
            return false;
        }
        let layer = self.layers.remove(i);
        self.layers.insert(j, layer);
        true
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub comps: Vec<Comp>,
    pub active_comp: usize,
    pub next_id: Id,
}

fn default_schema_version() -> u32 {
    0
}

impl Default for Project {
    fn default() -> Self {
        Self::new()
    }
}

impl Project {
    pub fn new() -> Self {
        let mut next_id = 1;
        let comp = Comp::new(next_id, "Main Comp");
        next_id += 1;
        let mut p = Self {
            schema_version: SCHEMA_VERSION,
            comps: vec![comp],
            active_comp: 0,
            next_id,
        };
        p.add_layer(
            LayerKind::Rect {
                size: Property::new(Vec2::new(320.0, 180.0)),
            },
            "Rectangle 1",
        );
        p
    }

    pub fn id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn comp(&self) -> &Comp {
        // Invariant (enforced by `new` and by migration on load): comps is never empty
        // and active_comp is in range. Fall back to the first comp instead of panicking.
        self.comps
            .get(self.active_comp)
            .or_else(|| self.comps.first())
            .expect("a project always has at least one comp")
    }

    pub fn comp_mut(&mut self) -> &mut Comp {
        if self.comps.is_empty() {
            self.comps.push(Comp::new(1, "Main Comp"));
        }
        if self.active_comp >= self.comps.len() {
            self.active_comp = 0;
        }
        let i = self.active_comp;
        &mut self.comps[i]
    }

    pub fn add_layer(&mut self, kind: LayerKind, name: impl Into<String>) -> Id {
        let id = self.id();
        let (centre, duration) = (self.comp().centre(), self.comp().duration);
        let color = match kind {
            LayerKind::Solid => [0.25, 0.55, 0.95, 1.0],
            LayerKind::Rect { .. } => [0.95, 0.45, 0.35, 1.0],
            LayerKind::Ellipse { .. } => [0.35, 0.85, 0.55, 1.0],
            LayerKind::Path { .. } => [0.95, 0.75, 0.35, 1.0],
            LayerKind::Image { .. } | LayerKind::Text { .. } | LayerKind::Precomp { .. } => {
                [1.0, 1.0, 1.0, 1.0]
            }
        };
        let color = Property::new(color);
        let layer = Layer {
            id,
            name: name.into(),
            kind,
            color,
            transform: Transform::at(centre),
            in_point: 0.0,
            out_point: duration,
            enabled: true,
            masks: Vec::new(),
            effects: Vec::new(),
            parent: None,
            blend: BlendMode::Normal,
            matte: None,
            matte_mode: MatteMode::Alpha,
        };
        self.comp_mut().layers.push(layer);
        id
    }

    /// Hit-test against every composition (so nested precomps pick correctly).
    pub fn layer_at(&self, time: f64, point: Vec2) -> Option<Id> {
        crate::render::hit_test(&self.comps, self.comp(), time, point)
    }

    /// Renders the active composition, resolving precomps from the whole project.
    pub fn render(&self, time: f64, opts: crate::render::RenderOptions) -> crate::render::Frame {
        crate::render::render_project(self, time, opts)
    }

    /// Adds a new empty composition and returns its id.
    pub fn add_comp(&mut self, name: impl Into<String>) -> Id {
        let id = self.id();
        self.comps.push(Comp::new(id, name));
        id
    }

    pub fn comp_by_id(&self, id: Id) -> Option<&Comp> {
        self.comps.iter().find(|c| c.id == id)
    }

    pub fn remove_layer(&mut self, id: Id) -> bool {
        let comp = self.comp_mut();
        let Some(i) = comp.layers.iter().position(|l| l.id == id) else {
            return false;
        };
        comp.layers.remove(i);
        true
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// Load a project. Files newer than this build (`schema_version > SCHEMA_VERSION`) are
    /// refused rather than silently misread. Older files are migrated first: pre-v1 files
    /// (no `schema_version`, key times as float seconds) and v1 files (static colour/size).
    pub fn from_json(text: &str) -> Result<Self, String> {
        let mut value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let version = value
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        if version > SCHEMA_VERSION as u64 {
            return Err(format!(
                "project schema v{version} is newer than supported v{SCHEMA_VERSION}; update Kinema"
            ));
        }
        crate::migration::migrate_value(&mut value, version);
        let mut p: Self = serde_json::from_value(value).map_err(|e| e.to_string())?;
        crate::migration::migrate(&mut p);
        Ok(p)
    }
}
