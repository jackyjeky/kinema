//! Project schema migration helpers.
//!
//! Format history:
//! - v0 (no `schema_version`): prototype files; key times were float seconds, layer colour
//!   and shape sizes were static values.
//! - v1: key times are integer ticks (60_000/s); `schema_version` field present.
//! - v2: layer colour and Rect/Ellipse sizes became animatable `Property`s; path layers added.

use serde_json::{json, Map, Value};

use crate::types::seconds_to_tick;

/// Current project schema version.
pub const SCHEMA_VERSION: u32 = 2;

/// Migrate a deserialized project to the current schema version (in place).
/// Also restores invariants a malformed/foreign file may have broken (empty comps,
/// out-of-range active comp), so later indexing can never panic.
pub fn migrate(project: &mut crate::project::Project) {
    if project.schema_version < SCHEMA_VERSION {
        // Earlier structural changes were already applied to the JSON value before
        // deserialization (see `migrate_value`); here we only stamp the version.
        project.schema_version = SCHEMA_VERSION;
    }
    if project.comps.is_empty() {
        project
            .comps
            .push(crate::project::Comp::new(1, "Main Comp"));
        project.next_id = project.next_id.max(2);
    }
    if project.active_comp >= project.comps.len() {
        project.active_comp = 0;
    }
}

/// Bring a JSON value from `version` up to the current schema, in place.
pub fn migrate_value(value: &mut Value, version: u64) {
    if version == 0 {
        migrate_v0_value(value);
    }
    if version < 2 {
        migrate_v1_value(value);
    }
}

/// Convert a v0 JSON value (key `time` as float seconds) to tick-based v1.
/// A keyframe object is recognised by having both `value` and `interpolation` fields;
/// layer `in_point`/`out_point` therefore stay untouched (they are seconds in every version).
pub fn migrate_v0_value(value: &mut Value) {
    match value {
        Value::Object(map) => {
            let is_key = map.contains_key("value") && map.contains_key("interpolation");
            if is_key {
                if let Some(t) = map.get("time").and_then(Value::as_f64) {
                    map.insert("time".to_string(), Value::Number(seconds_to_tick(t).into()));
                }
            }
            for v in map.values_mut() {
                migrate_v0_value(v);
            }
        }
        Value::Array(items) => {
            for v in items.iter_mut() {
                migrate_v0_value(v);
            }
        }
        _ => {}
    }
}

fn as_property(value: &Value) -> Value {
    json!({ "value": value.clone(), "keys": [] })
}

/// v1 -> v2: wrap static layer `color` and Rect/Ellipse `size` into animatable properties
/// (`{"value": ..., "keys": []}`). Objects already in property shape are left alone.
pub fn migrate_v1_value(value: &mut Value) {
    match value {
        Value::Object(map) => {
            // Layer colour: a layer object has both `kind` and `color` fields.
            if map.contains_key("kind") {
                if let Some(color) = map.get("color").cloned() {
                    // Only wrap a bare [r,g,b,a] array, not an existing property object.
                    if color.is_array() {
                        map.insert("color".to_string(), as_property(&color));
                    }
                }
                if let Some(kind) = map.get_mut("kind") {
                    wrap_kind_size(kind);
                }
            }
            for v in map.values_mut() {
                migrate_v1_value(v);
            }
        }
        Value::Array(items) => {
            for v in items.iter_mut() {
                migrate_v1_value(v);
            }
        }
        _ => {}
    }
}

fn wrap_kind_size(kind: &mut Value) {
    let Some(map) = kind.as_object_mut() else {
        return;
    };
    let has_size = map.contains_key("Rect") || map.contains_key("Ellipse");
    if !has_size {
        return;
    }
    for tag in ["Rect", "Ellipse"] {
        if let Some(inner) = map.get_mut(tag) {
            wrap_size_field(inner);
        }
    }
}

fn wrap_size_field(inner: &mut Value) {
    let Some(map) = inner.as_object_mut() else {
        return;
    };
    let map: &mut Map<String, Value> = map;
    if let Some(size) = map.get("size").cloned() {
        // Bare size is a plain {"x","y"} vec2 object (externally tagged enum content);
        // an already-animatable size is a property object with a `value` field.
        if size.as_object().is_some_and(|o| !o.contains_key("value")) {
            map.insert("size".to_string(), as_property(&size));
        }
    }
}
