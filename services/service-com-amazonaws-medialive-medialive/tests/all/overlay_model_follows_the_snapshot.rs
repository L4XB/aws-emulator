// SPDX-License-Identifier: CC0-1.0

//! The overlay model this crate declares a shape from, checked shape for shape
//! against the published snapshot it restates — and the one type that overlay
//! renders, checked against the overlay.
//!
//! RULE: where the published model snapshot omits a member AWS answers with, the
//! shape stays declared ONCE in this crate — from the overlay model beside the
//! snapshot — and that overlay is a faithful restatement of the snapshot it
//! shadows: for every shape it copies, the same shape type, the same member
//! targets and wire names, the same enum value set, the same map key/value and
//! list element targets, plus only the members the snapshot does not declare. A
//! refresh of the snapshot that moves any of those makes the local declaration
//! serve a wire the model no longer describes, so it has to fail here.
//!
//! Why this needs its own suite: `#[smithy_macros::smithy(shape = …)]` validates
//! the local declaration against the OVERLAY, so a refresh that re-targets a
//! member, adds an enum value or renames a wire key still compiles — the overlay
//! is what codegen reads, and it is the file that goes stale. `crate::
//! sdi_source_tags_and_statuses` pins the overlay's own member list against the
//! snapshot's; this suite pins the shapes those members TARGET, which is the rest
//! of the closure codegen reads, and the type the overlay renders.
//!
//! The rows span the overlay's shapes rather than one of them: every shape it
//! declares, which is one structure, three enums, a map, a list and a string —
//! one row per shape kind the overlay can carry.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};
use service_com_amazonaws_medialive_medialive::ops::types::SDI_SOURCE_SCHEMA;

/// The published snapshot, kept exactly as shipped, and the overlay beside it
/// that restates one of its shapes with the member AWS answers with. Both are
/// embedded at COMPILE time from the copies the crate ships, so the expectation
/// is derived from the same files codegen reads and the suite touches no file at
/// run time.
const SNAPSHOT: &str = include_str!("../../smithy-model/com-amazonaws-medialive-medialive.json");
const OVERLAY: &str = include_str!("../../smithy-model/local-additions.json");

/// The Smithy traits this suite reads off a member.
const JSON_NAME: &str = "smithy.api#jsonName";
const ENUM_VALUE: &str = "smithy.api#enumValue";

/// The shape id the overlay shadows, and the members it adds to the snapshot's
/// own list (see `smithy-model/LOCAL-ADDITIONS.md`).
const SHADOWED_SHAPE: &str = "com.amazonaws.medialive#SdiSource";
const ADDED_MEMBERS: [&str; 1] = ["Tags"];

/// The Smithy unit shape, which an enum member targets and no model file of a
/// service declares.
const UNIT: &str = "smithy.api#Unit";

/// The shapes one model file declares, by shape id.
fn shapes(model: &str, which: &str) -> Map<String, Value> {
    let parsed: Value = serde_json::from_str(model)
        .unwrap_or_else(|error| panic!("expected {which} to be Smithy JSON: {error}"));
    parsed["shapes"]
        .as_object()
        .cloned()
        .unwrap_or_else(|| panic!("expected {which} to carry a shapes object, got {parsed:?}"))
}

/// One shape's definition, as far as codegen reads it: its slots, each with the
/// target or value it declares, with documentation and every other trait left out
/// — a structure's members by target and wire name, an enum's members by value,
/// a map's key and value targets, a list's element target, and nothing for a
/// scalar.
fn definition(shape: &Value) -> BTreeMap<String, String> {
    let mut slots = BTreeMap::new();
    let shape_type = shape.get("type").and_then(Value::as_str).unwrap_or_default();
    let trait_of = |node: &Value, name: &str| -> Option<String> {
        node.get("traits")?.get(name)?.as_str().map(str::to_string)
    };
    let target_of = |node: &Value| -> String {
        node.get("target")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };

    if let Some(members) = shape.get("members").and_then(Value::as_object) {
        for (name, member) in members {
            let descriptor = match shape_type {
                // An enum member's value is what it contributes to the wire; its
                // target is always the unit shape.
                "enum" | "intEnum" => format!(
                    "value {}",
                    trait_of(member, ENUM_VALUE).unwrap_or_else(|| "<none>".to_string())
                ),
                _ => format!(
                    "{} as {}",
                    target_of(member),
                    trait_of(member, JSON_NAME).unwrap_or_else(|| name.clone())
                ),
            };
            slots.insert(name.clone(), descriptor);
        }
    }
    for slot in ["key", "value", "member"] {
        if let Some(inner) = shape.get(slot) {
            slots.insert(slot.to_string(), target_of(inner));
        }
    }
    slots
}

/// Every shape id the overlay's own definitions target.
fn targets(overlay: &Map<String, Value>) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    for shape in overlay.values() {
        if let Some(members) = shape.get("members").and_then(Value::as_object) {
            for member in members.values() {
                if let Some(target) = member.get("target").and_then(Value::as_str) {
                    seen.insert(target.to_string());
                }
            }
        }
        for slot in ["key", "value", "member"] {
            if let Some(target) = shape.get(slot).and_then(|inner| inner.get("target")) {
                if let Some(target) = target.as_str() {
                    seen.insert(target.to_string());
                }
            }
        }
    }
    seen
}

/// RULE: every shape the overlay declares restates the snapshot's shape of the same
/// id — same shape type, same slots — and only the shadowed structure may carry
/// more, namely exactly the members the snapshot does not declare.
#[test]
fn the_overlay_restates_every_snapshot_shape_it_copies() {
    let snapshot = shapes(SNAPSHOT, "the model snapshot");
    let overlay = shapes(OVERLAY, "the overlay model");
    assert!(
        !overlay.is_empty(),
        "expected the overlay to declare at least one shape"
    );

    for (id, declared) in &overlay {
        let shadowed = snapshot.get(id).unwrap_or_else(|| {
            panic!(
                "case {id:?}: the overlay restates shapes of the snapshot, which declares no \
                 {id:?} any more"
            )
        });
        assert_eq!(
            declared.get("type"),
            shadowed.get("type"),
            "case {id:?}: expected the overlay to restate the snapshot's shape type {:?}, got {:?}",
            shadowed.get("type"),
            declared.get("type")
        );

        let expected = definition(shadowed);
        let restated = definition(declared);
        for (slot, descriptor) in &expected {
            assert_eq!(
                restated.get(slot),
                Some(descriptor),
                "case {id:?}: expected the overlay to restate {slot:?} as the snapshot declares \
                 it ({descriptor:?}), got {:?}",
                restated.get(slot)
            );
        }

        let added: Vec<&str> = restated
            .keys()
            .filter(|slot| !expected.contains_key(*slot))
            .map(String::as_str)
            .collect();
        let allowed: Vec<&str> = if id == SHADOWED_SHAPE {
            ADDED_MEMBERS.to_vec()
        } else {
            Vec::new()
        };
        assert_eq!(
            added, allowed,
            "case {id:?}: expected the overlay to add only what the snapshot does not declare, \
             got {added:?}"
        );
    }
}

/// RULE: the overlay carries the whole closure codegen reads — every shape its own
/// definitions target is declared in it, so the local declaration is rendered from
/// the overlay alone. A refresh that re-targets a member at a shape the overlay does
/// not carry fails here.
#[test]
fn the_overlay_declares_every_shape_its_definitions_target() {
    let overlay = shapes(OVERLAY, "the overlay model");
    for target in targets(&overlay) {
        assert!(
            target == UNIT || overlay.contains_key(&target),
            "case {target:?}: expected the overlay to declare every shape its own members \
             target, it declares {:?}",
            overlay.keys().collect::<Vec<_>>()
        );
    }
}

/// RULE: the shadowed shape is declared ONCE in this crate, from the overlay, so the
/// single type every operation reports it through declares the overlay's full member
/// list under the model's wire names. A refresh that re-renders the shape into a
/// module generated against the snapshot cannot even be imported here (the name is
/// then an ambiguous re-export), and a local declaration that lost the added member
/// fails on the member list.
#[test]
fn the_single_declared_type_renders_the_overlays_member_list() {
    let overlay = shapes(OVERLAY, "the overlay model");
    let shadowed = overlay
        .get(SHADOWED_SHAPE)
        .unwrap_or_else(|| panic!("expected the overlay to declare {SHADOWED_SHAPE:?}"));
    let members = shadowed["members"]
        .as_object()
        .unwrap_or_else(|| panic!("expected {SHADOWED_SHAPE:?} to be a structure with members"));

    let local = SHADOWED_SHAPE.split('#').next_back().unwrap_or_default();
    assert_eq!(
        SDI_SOURCE_SCHEMA.shape_id().shape_name(),
        local,
        "expected the rendered type to carry the shape id of the shape it stands for, got {:?}",
        SDI_SOURCE_SCHEMA.shape_id().shape_name()
    );

    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut indices: BTreeSet<usize> = BTreeSet::new();
    for member in SDI_SOURCE_SCHEMA.members() {
        let name = member
            .member_name()
            .unwrap_or_else(|| panic!("a member schema of {local} names no member"))
            .to_string();
        let declared = members.get(&name).unwrap_or_else(|| {
            panic!(
                "case {name:?}: the rendered type declares a member the overlay does not; the \
                 overlay declares {:?}",
                members.keys().collect::<Vec<_>>()
            )
        });
        let expected = declared
            .get("traits")
            .and_then(|traits| traits.get(JSON_NAME))
            .and_then(Value::as_str);
        assert_eq!(
            member.json_name().map(|json| json.value()),
            expected,
            "case {name:?}: expected the overlay's wire name {expected:?}, got {:?}",
            member.json_name().map(|json| json.value())
        );
        assert!(
            seen.insert(name.clone()),
            "case {name:?}: the member is declared twice"
        );
        let index = member
            .member_index()
            .unwrap_or_else(|| panic!("case {name:?}: a member schema carries no index"));
        assert!(
            indices.insert(index),
            "case {name:?}: index {index} is used twice"
        );
    }

    let missing: Vec<&String> = members.keys().filter(|name| !seen.contains(*name)).collect();
    assert!(
        missing.is_empty(),
        "expected the rendered type to declare every member the overlay declares; missing {} \
         ({missing:?})",
        missing.len()
    );
    assert_eq!(
        indices.last().copied(),
        Some(members.len() - 1),
        "expected the member indices to be 0..{}, got {indices:?}",
        members.len()
    );
}
