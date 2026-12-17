//! Kinema's core: the project model (compositions, layers, animatable properties with
//! keyframes) and a straightforward CPU renderer that composites them at a time.
//!
//! Nothing here knows about a window: the app crate draws this model, and an Android build
//! runs the same code.

pub mod migration;
pub mod path;
pub mod project;
pub mod property;
pub mod render;
pub mod types;

pub use path::{BezierPath, BezierVertex};
pub use project::{
    BlendMode, Comp, EffectInstance, EffectKind, Layer, LayerKind, Mask, MaskMode, MatteMode,
    Project, TextAlign, Transform,
};
pub use property::{Animatable, Interpolation, Key, Property};
pub use render::default_font_path;
pub use render::{
    export_mp4, export_webm, render, render_project, world_transform, Affine, Frame, MotionBlur,
    RenderOptions,
};
pub use types::{seconds_to_tick, tick_to_seconds, Id, Tick, Vec2, TICKS_PER_SECOND};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_property_blends_between_keys_and_holds_at_the_ends() {
        let mut p = Property::new(0.0f32);
        p.key(1.0, 10.0);
        p.key(3.0, 30.0);
        assert_eq!(p.at(0.0), 10.0, "before the first key");
        assert_eq!(p.at(1.0), 10.0);
        assert_eq!(p.at(2.0), 20.0, "halfway is linear");
        assert_eq!(p.at(3.0), 30.0);
        assert_eq!(p.at(9.0), 30.0, "after the last key");
        p.keys[0].interpolation = Interpolation::Hold;
        assert_eq!(p.at(2.0), 10.0, "a hold key keeps its value");
        p.keys[0].interpolation = Interpolation::Ease;
        let e = p.at(1.5);
        assert!(10.0 < e && e < 20.0, "ease stays inside: {e}");
    }

    #[test]
    fn keys_stay_sorted_and_one_time_holds_one_key() {
        let mut p = Property::new(0.0f32);
        for (t, v) in [(2.0, 2.0), (0.5, 1.0), (1.0, 1.5), (2.0, 9.0)] {
            p.key(t, v);
        }
        let times: Vec<_> = p.keys.iter().map(|k| tick_to_seconds(k.time)).collect();
        assert!((times[0] - 0.5).abs() < 1e-6);
        assert!((times[1] - 1.0).abs() < 1e-6);
        assert!((times[2] - 2.0).abs() < 1e-6);
        assert_eq!(p.at(2.0), 9.0, "the second key at 2.0 replaced the first");
        assert!(p.remove_key(1.0));
        assert!(!p.remove_key(1.0), "already gone");
        p.toggle_key(1.0);
        assert!(p.key_at(1.0).is_some(), "the stopwatch adds one back");
        p.toggle_key(1.0);
        assert!(p.key_at(1.0).is_none(), "and removes it again");
    }

    fn rect_comp() -> Comp {
        let mut c = Comp::new(1, "Test");
        c.width = 100;
        c.height = 100;
        c.frame_rate = 30.0;
        c.duration = 5.0;
        c.background = [0.0, 0.0, 0.0, 1.0];
        c.layers.push(Layer {
            id: 2,
            name: "Rectangle 1".into(),
            kind: LayerKind::Rect {
                size: Property::new(Vec2::new(20.0, 20.0)),
            },
            color: Property::new([1.0, 0.0, 0.0, 1.0]),
            transform: Transform::at(Vec2::new(50.0, 50.0)),
            in_point: 0.0,
            out_point: 5.0,
            enabled: true,
            masks: Vec::new(),
            effects: Vec::new(),
            parent: None,
            blend: BlendMode::Normal,
            matte: None,
            matte_mode: MatteMode::Alpha,
        });
        c
    }

    #[test]
    fn a_centred_rect_draws_only_where_it_is() {
        let f = render(&rect_comp(), 0.0, RenderOptions::default());
        assert_eq!(f.width, 100);
        assert_eq!(f.pixel(50, 50), [255, 0, 0, 255], "inside");
        assert_eq!(f.pixel(10, 10), [0, 0, 0, 255], "outside, the background");
        assert_eq!(
            f.pixel(40, 50),
            [255, 0, 0, 255],
            "the left edge (40) is inside"
        );
        assert_eq!(f.pixel(39, 50), [0, 0, 0, 255], "one before it is not");
    }

    #[test]
    fn position_opacity_and_time_change_what_is_drawn() {
        let mut c = rect_comp();
        c.layers[0].transform.position = Property::new(Vec2::new(20.0, 50.0));
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(f.pixel(20, 50), [255, 0, 0, 255], "moved left");
        assert_eq!(f.pixel(50, 50), [0, 0, 0, 255], "nothing where it was");
        c.layers[0].transform.opacity = Property::new(50.0);
        let f = render(&c, 0.0, RenderOptions::default());
        let [r, _, _, a] = f.pixel(20, 50);
        assert_eq!(a, 255, "a half-opaque red over the background stays opaque");
        assert!((r as i32 - 128).abs() <= 2, "half red over black: {r}");
        c.layers[0].out_point = 1.0;
        assert_eq!(
            render(&c, 2.0, RenderOptions::default()).pixel(20, 50),
            [0, 0, 0, 255],
            "past its out point"
        );
        assert_eq!(
            render(&c, 0.5, RenderOptions::default()).pixel(20, 50)[0],
            128,
            "still inside before it"
        );
    }

    #[test]
    fn scale_and_rotation_of_a_rect() {
        let mut c = rect_comp();
        c.layers[0].transform.scale = Property::new(Vec2::new(200.0, 200.0));
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(f.pixel(30, 50), [255, 0, 0, 255], "twice as wide");
        c.layers[0].transform.scale = Property::new(Vec2::new(100.0, 100.0));
        c.layers[0].transform.rotation = Property::new(45.0);
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(f.pixel(50, 50), [255, 0, 0, 255], "the centre stays");
        assert_eq!(
            f.pixel(45, 45),
            [255, 0, 0, 255],
            "a corner swings in: the diamond is covered"
        );
        assert_eq!(
            f.pixel(41, 41),
            [0, 0, 0, 255],
            "still outside the rotated square"
        );
    }

    #[test]
    fn a_click_finds_the_topmost_layer_under_it() {
        let mut c = rect_comp();
        let id = c.layers[0].id;
        assert_eq!(
            c.layer_at(0.0, Vec2::new(50.0, 50.0)),
            Some(id),
            "inside the rect"
        );
        assert_eq!(c.layer_at(0.0, Vec2::new(10.0, 10.0)), None, "outside it");
        // A second, smaller rect on top wins where both are.
        c.layers.push(Layer {
            id: 3,
            name: "Top".into(),
            kind: LayerKind::Rect {
                size: Property::new(Vec2::new(4.0, 4.0)),
            },
            color: Property::new([0.0, 1.0, 0.0, 1.0]),
            transform: Transform::at(Vec2::new(50.0, 50.0)),
            in_point: 0.0,
            out_point: 5.0,
            enabled: true,
            masks: Vec::new(),
            effects: Vec::new(),
            parent: None,
            blend: BlendMode::Normal,
            matte: None,
            matte_mode: MatteMode::Alpha,
        });
        assert_eq!(
            c.layer_at(0.0, Vec2::new(50.0, 50.0)),
            Some(3),
            "the top layer wins"
        );
        assert_eq!(
            c.layer_at(0.0, Vec2::new(45.0, 50.0)),
            Some(id),
            "the lower one shows around it"
        );
        c.layers[1].enabled = false;
        assert_eq!(
            c.layer_at(0.0, Vec2::new(50.0, 50.0)),
            Some(id),
            "a hidden layer is not picked"
        );
    }

    #[test]
    fn a_rect_with_an_anchor_offset_draws_where_hit_testing_picks_it() {
        // Regression: renderer and hit-test must share one anchor contract (shape around
        // local 0, anchor is the pivot at Position). Anchor (10,0) at position (50,50)
        // therefore puts the 20px rect centre at comp x=40, spanning 30..50.
        let mut c = rect_comp();
        c.layers[0].transform.anchor = Property::new(Vec2::new(10.0, 0.0));
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(
            f.pixel(35, 50),
            [255, 0, 0, 255],
            "drawn left of position by the anchor"
        );
        assert_eq!(f.pixel(55, 50), [0, 0, 0, 255], "not drawn right of it");
        assert_eq!(c.layer_at(0.0, Vec2::new(35.0, 50.0)), Some(2));
        assert_eq!(c.layer_at(0.0, Vec2::new(55.0, 50.0)), None);
    }

    #[test]
    fn a_negative_scale_flips_instead_of_vanishing() {
        let mut c = rect_comp();
        c.layers[0].transform.scale = Property::new(Vec2::new(-100.0, 100.0));
        c.layers[0].transform.anchor = Property::new(Vec2::new(10.0, 0.0));
        // Flipped: centre = pos - R*S*anchor = 50 - (-10) = 60, spanning 50..70.
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(
            f.pixel(65, 50),
            [255, 0, 0, 255],
            "flipped rect covers the right side"
        );
        assert_eq!(f.pixel(35, 50), [0, 0, 0, 255], "and not the left side");
        assert_eq!(
            c.layer_at(0.0, Vec2::new(65.0, 50.0)),
            Some(2),
            "hit-test flips too"
        );
        assert_eq!(c.layer_at(0.0, Vec2::new(35.0, 50.0)), None);
    }

    #[test]
    fn bezier_keys_ease_and_rewriting_a_key_keeps_its_interpolation() {
        let mut p = Property::new(0.0f32);
        p.key(0.0, 0.0);
        p.key(1.0, 100.0);
        p.keys[0].interpolation = Interpolation::Bezier;
        // Default handles (0.42,0,0.58,1): symmetric, so midpoint is ~50 and ends are exact.
        assert!(
            (p.at(0.5) - 50.0).abs() < 1.0,
            "bezier midpoint: {}",
            p.at(0.5)
        );
        assert!(p.at(0.25) < 25.0, "slow start: {}", p.at(0.25));
        // Dragging the value (write -> key) must not reset the interpolation.
        p.write(0.0, 5.0);
        assert_eq!(p.keys[0].interpolation, Interpolation::Bezier);
        assert_eq!(p.at(0.0), 5.0);
    }

    #[test]
    fn preview_scale_shrinks_the_frame() {
        let f = render(&rect_comp(), 0.0, RenderOptions::at_scale(0.5));
        assert_eq!((f.width, f.height), (50, 50));
        assert_eq!(f.pixel(25, 25), [255, 0, 0, 255], "centre stays centred");
    }

    #[test]
    fn a_v0_project_with_float_key_times_loads_as_ticks() {
        let mut p = Project::new();
        p.comp_mut().layers[0]
            .transform
            .position
            .key(1.5, Vec2::new(1.0, 2.0));
        // Hand-build the old on-disk shape: no schema_version, float second times.
        let mut v: serde_json::Value = serde_json::from_str(&p.to_json()).unwrap();
        v.as_object_mut().unwrap().remove("schema_version");
        let keys = v["comps"][0]["layers"][0]["transform"]["position"]["keys"]
            .as_array_mut()
            .unwrap();
        keys[0]["time"] = serde_json::json!(1.5);
        let back = Project::from_json(&v.to_string()).expect("v0 file loads");
        assert_eq!(
            back.schema_version, 2,
            "v0 files migrate all the way to current"
        );
        let pos = back.comp().layers[0].transform.position.at(1.5);
        assert_eq!(pos, Vec2::new(1.0, 2.0));
    }

    #[test]
    fn a_newer_schema_is_refused() {
        let mut p = Project::new();
        p.schema_version = 999;
        assert!(Project::from_json(&p.to_json()).is_err());
    }

    #[test]
    fn a_path_layer_draws_and_picks_like_a_shape() {
        let mut c = rect_comp();
        c.layers.clear();
        c.layers.push(Layer {
            id: 7,
            name: "Path 1".into(),
            kind: LayerKind::Path {
                path: Property::new(BezierPath::rectangle(Vec2::new(40.0, 20.0))),
            },
            color: Property::new([0.0, 1.0, 0.0, 1.0]),
            transform: Transform::at(Vec2::new(50.0, 50.0)),
            in_point: 0.0,
            out_point: 5.0,
            enabled: true,
            masks: Vec::new(),
            effects: Vec::new(),
            parent: None,
            blend: BlendMode::Normal,
            matte: None,
            matte_mode: MatteMode::Alpha,
        });
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(f.pixel(50, 50), [0, 255, 0, 255], "inside the path rect");
        assert_eq!(f.pixel(50, 35), [0, 0, 0, 255], "above it (half-height 10)");
        assert_eq!(
            c.layer_at(0.0, Vec2::new(60.0, 50.0)),
            Some(7),
            "hit-test inside"
        );
        assert_eq!(
            c.layer_at(0.0, Vec2::new(75.0, 50.0)),
            None,
            "hit-test outside"
        );
    }

    #[test]
    fn colour_and_shape_size_can_be_keyframed() {
        let mut c = rect_comp();
        let layer = &mut c.layers[0];
        layer.color.key(0.0, [1.0, 0.0, 0.0, 1.0]);
        layer.color.key(1.0, [0.0, 0.0, 1.0, 1.0]);
        if let LayerKind::Rect { size } = &mut layer.kind {
            size.key(0.0, Vec2::new(20.0, 20.0));
            size.key(1.0, Vec2::new(60.0, 20.0));
        }
        let mid = render(&c, 0.5, RenderOptions::default());
        let [r, _, b, _] = mid.pixel(50, 50);
        assert!(
            (r as i32 - 128).abs() <= 2 && (b as i32 - 128).abs() <= 2,
            "halfway red->blue: {r},{b}"
        );
        assert_eq!(
            mid.pixel(35, 50),
            [128, 0, 128, 255],
            "grown to 40 wide at t=0.5 (half 20: x 30..70)"
        );
    }

    #[test]
    fn a_v1_project_with_static_colour_and_size_loads_as_properties() {
        let p = Project::new();
        let mut v: serde_json::Value = serde_json::from_str(&p.to_json()).unwrap();
        v["schema_version"] = serde_json::json!(1);
        let layer = &mut v["comps"][0]["layers"][0];
        layer["color"] = layer["color"]["value"].clone();
        layer["kind"]["Rect"]["size"] = layer["kind"]["Rect"]["size"]["value"].clone();
        let back = Project::from_json(&v.to_string()).expect("v1 file loads");
        assert_eq!(back.schema_version, 2);
        let l = back.comp().layer(back.comp().layers[0].id).unwrap();
        assert_eq!(l.color.at(0.0), [0.95, 0.45, 0.35, 1.0]);
        match &l.kind {
            LayerKind::Rect { size } => assert_eq!(size.at(0.0), Vec2::new(320.0, 180.0)),
            other => panic!("expected rect, got {other:?}"),
        }
    }

    #[test]
    fn a_frame_encodes_as_png_with_the_right_signature() {
        let f = render(&rect_comp(), 0.0, RenderOptions::default());
        let bytes = f.encode_png().expect("a rendered frame encodes");
        assert_eq!(&bytes[..8], &[137, 80, 78, 71, 13, 10, 26, 10], "PNG magic");
        assert!(
            bytes.len() > 100,
            "a 100x100 frame is not empty: {} bytes",
            bytes.len()
        );
    }

    #[test]
    fn a_mask_reveals_only_part_of_a_layer() {
        let mut c = rect_comp(); // 20x20 red rect at 50,50
        let mut mask = Mask::new(9, "Mask 1", BezierPath::rectangle(Vec2::new(10.0, 20.0)));
        c.layers[0].masks.push(mask.clone());
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(f.pixel(50, 50), [255, 0, 0, 255], "inside the mask shows");
        assert_eq!(
            f.pixel(42, 50),
            [0, 0, 0, 255],
            "outside the mask (left half) is hidden"
        );
        assert_eq!(
            c.layer_at(0.0, Vec2::new(50.0, 50.0)),
            Some(2),
            "pick inside mask"
        );
        assert_eq!(
            c.layer_at(0.0, Vec2::new(42.0, 50.0)),
            None,
            "pick outside mask"
        );

        // Subtract flips it: the middle disappears, the sides show.
        mask.mode = MaskMode::Subtract;
        c.layers[0].masks[0] = mask;
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(
            f.pixel(50, 50),
            [0, 0, 0, 255],
            "subtracted middle is hidden"
        );
        assert_eq!(
            f.pixel(42, 50),
            [255, 0, 0, 255],
            "subtract leaves the side"
        );

        // Inverted Add behaves like Subtract here.
        let mut inv = Mask::new(10, "Inv", BezierPath::rectangle(Vec2::new(10.0, 20.0)));
        inv.inverted = true;
        c.layers[0].masks.clear();
        c.layers[0].masks.push(inv);
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(
            f.pixel(42, 50),
            [255, 0, 0, 255],
            "inverted mask shows outside it"
        );
    }

    #[test]
    fn an_image_layer_draws_its_file_scaled_to_its_size() {
        let path = std::env::temp_dir().join(format!("kinema-test-{}.png", std::process::id()));
        let src = Frame {
            width: 2,
            height: 2,
            pixels: [255, 0, 0, 255].repeat(4),
        };
        src.write_png(path.to_str().unwrap()).unwrap();
        let mut c = rect_comp();
        c.layers.clear();
        c.layers.push(Layer {
            id: 11,
            name: "Image 1".into(),
            kind: LayerKind::Image {
                asset: path.to_string_lossy().into_owned(),
                size: Property::new(Vec2::new(20.0, 20.0)),
            },
            color: Property::new([1.0, 1.0, 1.0, 1.0]),
            transform: Transform::at(Vec2::new(50.0, 50.0)),
            in_point: 0.0,
            out_point: 5.0,
            enabled: true,
            masks: Vec::new(),
            effects: Vec::new(),
            parent: None,
            blend: BlendMode::Normal,
            matte: None,
            matte_mode: MatteMode::Alpha,
        });
        let f = render(&c, 0.0, RenderOptions::default());
        let _ = std::fs::remove_file(&path);
        assert_eq!(f.pixel(50, 50), [255, 0, 0, 255], "image drawn at centre");
        assert_eq!(f.pixel(50, 20), [0, 0, 0, 255], "outside the image rect");
        assert_eq!(
            c.layer_at(0.0, Vec2::new(50.0, 50.0)),
            Some(11),
            "image picks like a rect"
        );
    }

    #[test]
    fn a_text_layer_draws_glyphs_in_its_box() {
        if crate::render::default_font_path().is_none() {
            return; // no system font on this machine: rendering is a no-op by design
        }
        let mut c = rect_comp();
        c.layers.clear();
        c.layers.push(Layer {
            id: 12,
            name: "Text 1".into(),
            kind: LayerKind::Text {
                content: "A".into(),
                font_size: Property::new(48.0),
                box_size: Property::new(Vec2::new(100.0, 100.0)),
                align: TextAlign::Center,
            },
            color: Property::new([1.0, 1.0, 1.0, 1.0]),
            transform: Transform::at(Vec2::new(50.0, 50.0)),
            in_point: 0.0,
            out_point: 5.0,
            enabled: true,
            masks: Vec::new(),
            effects: Vec::new(),
            parent: None,
            blend: BlendMode::Normal,
            matte: None,
            matte_mode: MatteMode::Alpha,
        });
        let f = render(&c, 0.0, RenderOptions::default());
        let inked = (0..100_u32)
            .flat_map(|y| (0..100_u32).map(move |x| (x, y)))
            .filter(|&(x, y)| f.pixel(x, y) != [0, 0, 0, 255])
            .count();
        assert!(inked > 20, "the glyph should ink pixels, got {inked}");
        assert_eq!(f.pixel(2, 2), [0, 0, 0, 255], "corner stays background");
        assert_eq!(
            c.layer_at(0.0, Vec2::new(50.0, 50.0)),
            Some(12),
            "text picks by its box"
        );
    }

    #[test]
    fn a_blur_effect_spreads_the_layer_edges() {
        let mut c = rect_comp(); // 20x20 red at 40..60
        let mut fx = EffectInstance::new(21, EffectKind::Blur);
        fx.amount = Property::new(8.0);
        c.layers[0].effects.push(fx);
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(f.pixel(50, 50), [255, 0, 0, 255], "centre stays solid");
        let edge = f.pixel(36, 50);
        assert!(edge[0] > 20, "blur bleeds red outside the rect: {edge:?}");
    }

    #[test]
    fn brightness_contrast_and_saturation_respond_to_amount() {
        let mut c = rect_comp();
        c.layers[0].color = Property::new([0.2, 0.2, 0.2, 1.0]);
        let mut bright = EffectInstance::new(22, EffectKind::Brightness);
        bright.amount = Property::new(40.0);
        c.layers[0].effects.push(bright);
        let f = render(&c, 0.0, RenderOptions::default());
        assert!(
            f.pixel(50, 50)[0] > 120,
            "brightened grey: {:?}",
            f.pixel(50, 50)
        );

        let mut c = rect_comp();
        let mut con = EffectInstance::new(23, EffectKind::Contrast);
        con.amount = Property::new(-100.0);
        c.layers[0].effects.push(con);
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(
            f.pixel(50, 50),
            [128, 128, 128, 255],
            "contrast -100 flattens to mid grey"
        );

        let mut c = rect_comp();
        let mut sat = EffectInstance::new(24, EffectKind::Saturation);
        sat.amount = Property::new(-100.0);
        c.layers[0].effects.push(sat);
        let f = render(&c, 0.0, RenderOptions::default());
        let [r, g, b, _] = f.pixel(50, 50);
        assert!(
            r == g && g == b && r > 30 && r < 90,
            "desaturated red is luminance grey: {r},{g},{b}"
        );
    }

    #[test]
    fn invert_grayscale_directional_blur_and_transform_effects() {
        let mut c = rect_comp(); // red 20x20 at 50,50
        c.layers[0]
            .effects
            .push(EffectInstance::new(31, EffectKind::Invert));
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(f.pixel(50, 50), [0, 255, 255, 255], "red inverts to cyan");

        let mut c = rect_comp();
        c.layers[0]
            .effects
            .push(EffectInstance::new(32, EffectKind::Grayscale));
        let f = render(&c, 0.0, RenderOptions::default());
        let [r, g, b, _] = f.pixel(50, 50);
        assert!(
            r == g && g == b && (r as i32 - 54).abs() <= 2,
            "luminance grey: {r},{g},{b}"
        );

        let mut c = rect_comp();
        let mut dir = EffectInstance::new(33, EffectKind::DirectionalBlur);
        dir.amount = Property::new(16.0);
        c.layers[0].effects.push(dir);
        let f = render(&c, 0.0, RenderOptions::default());
        assert!(
            f.pixel(65, 50)[0] > 10,
            "horizontal blur smears right: {:?}",
            f.pixel(65, 50)
        );
        assert_eq!(f.pixel(50, 65), [0, 0, 0, 255], "and not vertically");

        let mut c = rect_comp();
        let mut tr = EffectInstance::new(34, EffectKind::Transform);
        tr.amount = Property::new(200.0);
        c.layers[0].effects.push(tr);
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(
            f.pixel(33, 50),
            [255, 0, 0, 255],
            "scaled 2x covers x 30..70"
        );
        assert_eq!(f.pixel(28, 50), [0, 0, 0, 255], "but not beyond");
    }

    #[test]
    fn a_drop_shadow_lands_at_its_offset() {
        let mut c = rect_comp();
        c.background = [1.0, 1.0, 1.0, 1.0];
        let mut fx = EffectInstance::new(25, EffectKind::DropShadow);
        fx.amount = Property::new(0.0);
        fx.amount2 = Property::new(100.0);
        fx.offset = Property::new(Vec2::new(10.0, 0.0));
        c.layers[0].effects.push(fx);
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(
            f.pixel(50, 50),
            [255, 0, 0, 255],
            "layer itself drawn on top"
        );
        assert_eq!(
            f.pixel(65, 50),
            [0, 0, 0, 255],
            "black shadow shifted right by 10"
        );
        assert_eq!(
            f.pixel(35, 50),
            [255, 255, 255, 255],
            "no shadow on the left"
        );
    }

    #[test]
    fn a_key_interpolation_can_be_changed_at_a_time() {
        let mut p = Property::new(0.0f32);
        p.key(0.0, 0.0);
        p.key(1.0, 10.0);
        assert!(p.set_interpolation(0.0, Interpolation::Hold));
        assert_eq!(p.at(0.5), 0.0, "a hold key keeps its value");
        assert!(
            !p.set_interpolation(0.7, Interpolation::Ease),
            "no key at 0.7"
        );
    }

    #[test]
    fn a_key_bezier_handle_changes_the_easing() {
        let mut p = Property::new(0.0f32);
        p.key(0.0, 0.0);
        p.key(1.0, 100.0);
        // A slow start then rush: y1 = 0, x1 high.
        assert!(p.set_bezier(0.0, Some([0.9, 0.0, 0.1, 1.0])));
        assert_eq!(p.keys[0].interpolation, Interpolation::Bezier);
        // x1 = 0.9: time rushes ahead of the value, so a quarter of the way in the value is far
        // below a quarter of the range.
        let slow = p.at(0.25);
        assert!(slow < 15.0, "slow start: {slow}");
        // Default ease-in-out is symmetric at the midpoint.
        assert!(p.set_bezier(0.0, Some([0.42, 0.0, 0.58, 1.0])));
        assert!((p.at(0.5) - 50.0).abs() < 1.0);
        assert!(
            !p.set_bezier(0.7, Some([0.1, 0.1, 0.9, 0.9])),
            "no key at 0.7"
        );
    }

    #[test]
    fn moving_a_key_keeps_its_value_and_replaces_the_target() {
        let mut p = Property::new(0.0f32);
        p.key(1.0, 10.0);
        p.key(2.0, 20.0);
        assert!(p.move_key(1.0, 1.5));
        assert!(p.key_at(1.0).is_none());
        assert_eq!(p.at(1.5), 10.0, "the value travelled with the key");
        assert!(!p.move_key(9.0, 3.0), "nothing at 9");
        assert!(p.move_key(2.0, 1.5), "moving onto an existing key");
        assert_eq!(p.keys.len(), 1);
        assert_eq!(p.at(1.5), 20.0, "the moved key wins");
    }

    #[test]
    fn layers_move_up_and_down_in_drawing_order() {
        let mut c = rect_comp();
        let id = c.layers[0].id;
        c.layers.push(Layer {
            id: 5,
            name: "Second".into(),
            kind: LayerKind::Rect {
                size: Property::new(Vec2::new(4.0, 4.0)),
            },
            color: Property::new([0.0, 1.0, 0.0, 1.0]),
            transform: Transform::at(Vec2::new(50.0, 50.0)),
            in_point: 0.0,
            out_point: 5.0,
            enabled: true,
            masks: Vec::new(),
            effects: Vec::new(),
            parent: None,
            blend: BlendMode::Normal,
            matte: None,
            matte_mode: MatteMode::Alpha,
        });
        assert!(c.move_layer(id, 1), "the first layer goes up");
        assert_eq!(c.layers[1].id, id);
        assert!(!c.move_layer(id, 1), "already on top");
        assert!(c.move_layer(id, -1));
        assert_eq!(c.layers[0].id, id);
        assert!(!c.move_layer(999, 1), "unknown id");
    }

    #[test]
    fn a_parent_carries_its_child_along_and_cycles_are_refused() {
        let mut c = rect_comp(); // rect at 50,50
        let child = c.layers[0].id;
        // Parent: a layer at 10,10 with rotation 90.
        c.layers.push(Layer {
            id: 30,
            name: "Parent".into(),
            kind: LayerKind::Rect {
                size: Property::new(Vec2::new(4.0, 4.0)),
            },
            color: Property::new([0.0, 0.0, 1.0, 1.0]),
            transform: {
                let mut t = Transform::at(Vec2::new(10.0, 10.0));
                t.rotation = Property::new(90.0);
                t
            },
            in_point: 0.0,
            out_point: 5.0,
            enabled: true,
            masks: Vec::new(),
            effects: Vec::new(),
            parent: None,
            blend: BlendMode::Normal,
            matte: None,
            matte_mode: MatteMode::Alpha,
        });
        assert!(c.set_parent(child, Some(30)));
        // The child's origin (50,50) in parent space is rotated 90 deg -> (-50,50),
        // then translated by the parent's position (10,10) -> (-40,60).
        let world = world_transform(&c, c.layer(child).unwrap(), 0.0);
        let centre = world.apply(Vec2::ZERO);
        assert!(
            (centre.x + 40.0).abs() < 1e-3 && (centre.y - 60.0).abs() < 1e-3,
            "centre: {centre:?}"
        );
        // A point 10 right of the child origin ends 10 down in the world (+90 deg).
        let right = world.apply(Vec2::new(10.0, 0.0));
        assert!(
            (right.x - centre.x).abs() < 1e-3 && (right.y - centre.y - 10.0).abs() < 1e-3,
            "rotated child axis: {right:?} vs centre {centre:?}"
        );
        // Untangle for the pixel check: no parent rotation -> the child sits at (60,60).
        c.layer_mut(30).unwrap().transform.rotation = Property::new(0.0);
        assert_eq!(
            c.layer_at(0.0, Vec2::new(60.0, 60.0)),
            Some(child),
            "picked where drawn"
        );
        assert_eq!(
            c.layer_at(0.0, Vec2::new(45.0, 45.0)),
            None,
            "not at the old spot"
        );
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(
            f.pixel(60, 60),
            [255, 0, 0, 255],
            "drawn 10,10 from the parent origin"
        );
        // Cycles: child cannot parent itself or its parent.
        assert!(!c.set_parent(child, Some(child)));
        assert!(!c.set_parent(30, Some(child)), "would form a cycle");
    }

    #[test]
    fn a_precomp_draws_the_nested_composition_and_self_reference_stops() {
        let mut p = Project::new(); // Main Comp, 1920x1080, one rect
                                    // A tiny nested comp with a green rect in the middle.
        let sub_id = p.add_comp("Nested");
        p.active_comp = p.comps.len() - 1;
        p.comp_mut().width = 100;
        p.comp_mut().height = 100;
        p.comp_mut().background = [0.0, 0.0, 0.0, 1.0];
        p.add_layer(
            LayerKind::Rect {
                size: Property::new(Vec2::new(20.0, 20.0)),
            },
            "Green",
        );
        // Make it green and centred.
        let i = p.comp().layers.len() - 1;
        p.comp_mut().layers[i].color = Property::new([0.0, 1.0, 0.0, 1.0]);
        p.comp_mut().layers[i].transform.position = Property::new(Vec2::new(50.0, 50.0));
        // Main comp: clear it, add the precomp layer in the middle.
        p.active_comp = 0;
        p.comp_mut().width = 100;
        p.comp_mut().height = 100;
        p.comp_mut().background = [0.0, 0.0, 0.0, 1.0];
        p.comp_mut().layers.clear();
        p.add_layer(LayerKind::Precomp { comp_id: sub_id }, "Precomp 1");
        let i = p.comp().layers.len() - 1;
        p.comp_mut().layers[i].transform.position = Property::new(Vec2::new(50.0, 50.0));

        let f = p.render(0.0, RenderOptions::default());
        assert_eq!(
            f.pixel(50, 50),
            [0, 255, 0, 255],
            "nested green rect shows through"
        );
        assert_eq!(f.pixel(10, 10), [0, 0, 0, 255], "background elsewhere");
        assert_eq!(
            p.layer_at(0.0, Vec2::new(50.0, 50.0)),
            Some(p.comp().layers[i].id)
        );

        // Self-reference: a comp containing a precomp of itself must not loop forever.
        p.comp_mut().layers[i].kind = LayerKind::Precomp {
            comp_id: p.comp().id,
        };
        let f = p.render(0.0, RenderOptions::default());
        assert_eq!((f.width, f.height), (100, 100), "still renders a frame");
    }

    #[test]
    fn frames_export_to_an_mp4_when_ffmpeg_is_available() {
        let out = std::env::temp_dir().join(format!("kinema-test-{}.mp4", std::process::id()));
        let out_str = out.to_string_lossy().into_owned();
        let comp = rect_comp();
        let frames = (0..10).map(|i| render(&comp, i as f64 / 10.0, RenderOptions::default()));
        match export_mp4(&out_str, 100, 100, 10.0, frames) {
            Ok(n) => {
                assert_eq!(n, 10);
                let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
                assert!(size > 0, "the mp4 has bytes: {size}");
            }
            Err(e) => {
                // No ffmpeg on this machine: the function must fail cleanly, not panic.
                assert!(e.contains("ffmpeg"), "clean error: {e}");
            }
        }
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn a_multiply_blend_darkens_and_screen_lightens() {
        let mut c = rect_comp();
        c.background = [0.5, 0.5, 0.5, 1.0];
        c.layers[0].color = Property::new([0.5, 0.5, 0.5, 1.0]);
        c.layers[0].blend = BlendMode::Multiply;
        let f = render(&c, 0.0, RenderOptions::default());
        let [r, _, _, _] = f.pixel(50, 50);
        assert!((r as i32 - 64).abs() <= 2, "0.5 * 0.5 = 0.25 grey: {r}");
        c.layers[0].blend = BlendMode::Screen;
        let f = render(&c, 0.0, RenderOptions::default());
        let [r, _, _, _] = f.pixel(50, 50);
        assert!(
            (r as i32 - 191).abs() <= 2,
            "0.5 screen 0.5 = 0.75 grey: {r}"
        );
        c.layers[0].blend = BlendMode::Normal;
        let f = render(&c, 0.0, RenderOptions::default());
        assert!(
            (f.pixel(50, 50)[0] as i32 - 128).abs() <= 2,
            "normal replaces"
        );
    }

    #[test]
    fn a_track_matte_limits_the_layer_to_the_matte_shape() {
        let mut c = rect_comp(); // 20x20 red at 50,50
        let matte_id = 40;
        c.layers.push(Layer {
            id: matte_id,
            name: "Matte".into(),
            kind: LayerKind::Rect {
                size: Property::new(Vec2::new(4.0, 4.0)),
            },
            color: Property::new([1.0, 1.0, 1.0, 1.0]),
            transform: Transform::at(Vec2::new(50.0, 50.0)),
            in_point: 0.0,
            out_point: 5.0,
            enabled: true,
            masks: Vec::new(),
            effects: Vec::new(),
            parent: None,
            blend: BlendMode::Normal,
            matte: None,
            matte_mode: MatteMode::Alpha,
        });
        c.layers[0].matte = Some(matte_id);
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(
            f.pixel(50, 50),
            [255, 0, 0, 255],
            "red shows through the matte"
        );
        assert_eq!(f.pixel(45, 50), [0, 0, 0, 255], "outside the matte nothing");
        assert_eq!(
            f.pixel(50, 45),
            [0, 0, 0, 255],
            "the matte layer itself is not drawn"
        );
        // Inverted alpha flips it.
        c.layers[0].matte_mode = MatteMode::AlphaInverted;
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(f.pixel(50, 50), [0, 0, 0, 255], "inverted hides the middle");
        assert_eq!(f.pixel(45, 50), [255, 0, 0, 255], "and shows the rest");
        // Luma with a black matte shows nothing.
        c.layers[0].matte_mode = MatteMode::Luma;
        c.layers[1].color = Property::new([0.0, 0.0, 0.0, 1.0]);
        let f = render(&c, 0.0, RenderOptions::default());
        assert_eq!(f.pixel(50, 50), [0, 0, 0, 255], "luma 0 hides");
    }

    #[test]
    fn frames_export_to_a_transparent_webm_when_ffmpeg_supports_vp9() {
        let out = std::env::temp_dir().join(format!("kinema-test-{}.webm", std::process::id()));
        let out_str = out.to_string_lossy().into_owned();
        let comp = rect_comp();
        let frames = (0..10).map(|i| render(&comp, i as f64 / 10.0, RenderOptions::default()));
        match export_webm(&out_str, 100, 100, 10.0, frames) {
            Ok(n) => {
                assert_eq!(n, 10);
                let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
                assert!(size > 0, "the webm has bytes: {size}");
            }
            Err(e) => {
                // ffmpeg without libvpx: clean error, no panic.
                assert!(e.contains("ffmpeg"), "clean error: {e}");
            }
        }
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn motion_blur_smears_a_moving_layer() {
        let mut c = rect_comp(); // 20x20 red at 50,50
        c.frame_rate = 4.0; // a slow frame rate makes the per-frame motion big enough to see
        c.layers[0]
            .transform
            .position
            .key(0.0, Vec2::new(30.0, 50.0));
        c.layers[0]
            .transform
            .position
            .key(1.0, Vec2::new(70.0, 50.0));
        let sharp = render(&c, 0.5, RenderOptions::default());
        let blurred = render(
            &c,
            0.5,
            RenderOptions {
                scale: 1.0,
                motion_blur: Some(MotionBlur {
                    shutter: 0.5,
                    samples: 8,
                }),
            },
        );
        // At t=0.5 the layer is at x=50, so its right edge is at 60. One pixel past it is
        // background in the sharp frame, but the shutter's later subframes reach it.
        let probe_x = 61;
        assert_eq!(
            sharp.pixel(probe_x, 50),
            [0, 0, 0, 255],
            "sharp frame: nothing there"
        );
        assert!(
            blurred.pixel(probe_x, 50)[0] > 0,
            "blurred: smeared into it"
        );
    }

    #[test]
    fn a_project_round_trips_through_json() {
        let p = Project::new();
        let back = Project::from_json(&p.to_json()).unwrap();
        assert_eq!(back.comp().layers.len(), p.comp().layers.len());
        assert_eq!(back.comp().width, p.comp().width);
        assert_eq!(back.next_id, p.next_id);
    }
}
