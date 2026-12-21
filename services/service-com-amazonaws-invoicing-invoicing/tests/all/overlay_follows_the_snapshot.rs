// SPDX-License-Identifier: CC0-1.0

//! What this crate's OVERLAY model says, measured against the published snapshot beside it.
//!
//! RULE under test: **the overlay restates the snapshot's own declaration of every shape it
//! carries — same type, same members, same targets, same constraint traits — and differs
//! from it in exactly one place: the `ProcurementPortalName` value set, which it narrows to
//! the portals this service serves, in the order a refusal states them.**
//!
//! Why it is worth asserting: the overlay exists so one request's enum value set is the set
//! the service serves (see `smithy-model/LOCAL-ADDITIONS.md`), and a request read against it
//! is read against EVERY trait it declares. A member dropped from it, a `@length` or
//! `@pattern` left off one of its targets, or a `@required` that did not come across would
//! silently relax that request's validation while the suites beside this one — which drive
//! the portal value set — still passed. So the overlay is checked shape by shape against the
//! model it was taken from, with the ONE intended difference stated here and nowhere else.
//!
//! Documentation is not part of the comparison: the overlay carries none, because no
//! behaviour reads it and a sentence copied out of the snapshot would go stale on the next
//! refresh of it.
//!
//! The cases are every shape the overlay declares, whatever its kind — the request
//! structure, the enums, the strings, the lists and the structures their members reach — so
//! a shape added to the overlay is a case without being named here.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use service_com_amazonaws_invoicing_invoicing::ops::types::{
    PROCUREMENT_PORTAL_NAMES, PROCUREMENT_PORTAL_NAME_VALUES,
    PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL,
};

/// The overlay model this crate declares its one boundary request from.
const OVERLAY_MODEL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
);

/// The published model snapshot, kept exactly as shipped.
const SNAPSHOT_MODEL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-invoicing-invoicing.json"
);

/// The one shape the overlay declares DIFFERENTLY from the snapshot, which is the whole
/// reason it exists.
const NARROWED_SHAPE: &str = "com.amazonaws.invoicing#ProcurementPortalName";

/// The trait a model carries prose for a human reader under — left out of the comparison.
const DOCUMENTATION_TRAIT: &str = "smithy.api#documentation";

/// The `shapes` map of one model file, by shape id.
fn shapes_of(path: &str) -> BTreeMap<String, Value> {
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("expected to read {path}: {e}"));
    let model: Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("expected {path} to parse: {e}"));
    model
        .get("shapes")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("expected a shapes map in {path}"))
        .iter()
        .map(|(id, shape)| (id.clone(), shape.clone()))
        .collect()
}

/// `value` with every documentation trait removed, wherever it sits, and every trait map
/// left empty by that removal dropped with it — so two declarations that differ only in the
/// prose written around them compare equal.
fn without_documentation(value: &Value) -> Value {
    match value {
        Value::Object(fields) => {
            let mut stripped = Map::new();
            for (key, held) in fields {
                if key == DOCUMENTATION_TRAIT {
                    continue;
                }
                let held = without_documentation(held);
                if key == "traits" && held.as_object().is_some_and(Map::is_empty) {
                    continue;
                }
                stripped.insert(key.clone(), held);
            }
            Value::Object(stripped)
        }
        Value::Array(items) => Value::Array(items.iter().map(without_documentation).collect()),
        other => other.clone(),
    }
}

/// The values an `enum` shape declares, AS A SET: the member order of a parsed JSON object
/// does not survive parsing here, so nothing below reads an order off this (the order a
/// refusal has to state is asserted against the model TEXT, in
/// `portal_value_set_advertised.rs`).
fn enum_values(shape: &Value) -> Vec<String> {
    shape
        .get("members")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("expected an enum with members, got {shape}"))
        .iter()
        .map(|(name, member)| {
            member
                .get("traits")
                .and_then(|traits| traits.get("smithy.api#enumValue"))
                .and_then(Value::as_str)
                .unwrap_or(name.as_str())
                .to_string()
        })
        .collect()
}

#[test]
fn the_overlay_restates_the_snapshot_and_narrows_one_value_set() {
    let overlay = shapes_of(OVERLAY_MODEL);
    let snapshot = shapes_of(SNAPSHOT_MODEL);
    assert!(
        !overlay.is_empty(),
        "expected the overlay to declare the boundary request, got no shapes"
    );

    for (id, shape) in &overlay {
        let declared = snapshot.get(id).unwrap_or_else(|| {
            panic!("case {id}: expected the snapshot to declare every shape the overlay restates")
        });
        if id == NARROWED_SHAPE {
            continue;
        }
        assert_eq!(
            without_documentation(shape),
            without_documentation(declared),
            "case {id}: expected the overlay to restate the snapshot's own declaration"
        );
    }
}

#[test]
fn the_narrowed_value_set_is_the_portals_this_service_serves() {
    let overlay = shapes_of(OVERLAY_MODEL);
    let snapshot = shapes_of(SNAPSHOT_MODEL);
    let restated = enum_values(
        overlay
            .get(NARROWED_SHAPE)
            .unwrap_or_else(|| panic!("expected the overlay to declare {NARROWED_SHAPE}")),
    );
    let declared = enum_values(
        snapshot
            .get(NARROWED_SHAPE)
            .unwrap_or_else(|| panic!("expected the snapshot to declare {NARROWED_SHAPE}")),
    );

    // Every value the overlay admits is one the snapshot declares: the overlay narrows the
    // shared enum, it does not invent a value for it.
    for value in &restated {
        assert!(
            declared.contains(value),
            "case {value}: expected a value the snapshot declares, got {declared:?}"
        );
    }

    // And what it leaves out is exactly the value that names no procurement portal, so the
    // set the create admits is the crate's portal list.
    let mut left_out: Vec<&String> = declared
        .iter()
        .filter(|value| !restated.contains(value))
        .collect();
    left_out.sort();
    assert_eq!(
        left_out,
        vec![&PROCUREMENT_PORTAL_NAME_WITHOUT_PORTAL.to_string()],
        "expected the overlay to leave out exactly the value that names no portal, got \
         {left_out:?}"
    );
    let mut sorted = restated.clone();
    sorted.sort();
    let mut portals: Vec<String> = PROCUREMENT_PORTAL_NAMES
        .iter()
        .map(|portal| (*portal).to_string())
        .collect();
    portals.sort();
    assert_eq!(
        sorted, portals,
        "expected the narrowed set to be the portals this service serves, got {restated:?}"
    );
    assert_eq!(
        declared.len(),
        PROCUREMENT_PORTAL_NAME_VALUES.len(),
        "expected the rendered value set to hold every value the snapshot declares, got \
         {declared:?}"
    );
}
