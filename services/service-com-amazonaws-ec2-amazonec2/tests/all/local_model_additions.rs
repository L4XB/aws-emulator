// SPDX-License-Identifier: CC0-1.0

//! The crate's OVERLAY model held against the published snapshot, declaration for declaration.
//!
//! Two shapes of this service are declared from `smithy-model/local-additions.json` rather than
//! from the snapshot, because AWS answers each of them with one element the snapshot declares
//! nowhere on it (see `smithy-model/LOCAL-ADDITIONS.md`): `Host$RebootMigration` and
//! `DhcpOptions$Type`. The snapshot itself is kept EXACTLY as shipped.
//!
//! THE RULE: an overlay is a RESTATEMENT, not a second model. For each shape it declares, its
//! members are the snapshot's own members — same targets, same wire names — plus exactly the
//! element this service adds; and every shape those members target is restated at the same kind
//! the snapshot gives it, so nothing about the wire is invented here. A restatement that drops a
//! member, renames one on the wire or changes a target fails here, and so does a snapshot
//! refresh that finally declares the added element (which is the signal to delete the overlay
//! and go back to the snapshot's own shape).
//!
//! The rows are every shape the overlay restates and every added element, read off the two files
//! rather than listed by hand.

use std::collections::BTreeSet;

use serde_json::Value;

/// The element each restated shape adds beyond the snapshot's own members.
const ADDED: [(&str, &str); 2] = [
    ("com.amazonaws.ec2#Host", "RebootMigration"),
    ("com.amazonaws.ec2#DhcpOptions", "Type"),
];

/// The member entries this comparison holds equal: what the member targets and the two names the
/// wire reads off it. The snapshot also carries the documentation written for a human reader,
/// which the overlay leaves out — codegen reads none of it.
const WIRE_ENTRIES: [&str; 4] = [
    "target",
    "smithy.api#xmlName",
    "aws.protocols#ec2QueryName",
    "smithy.api#required",
];

/// The published snapshot, parsed.
fn snapshot() -> Value {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-ec2-amazonec2.json"
    ))
    .expect("the shipped model snapshot is readable");
    serde_json::from_str(&text).expect("the snapshot is a JSON document")
}

/// This crate's overlay, parsed.
fn overlay() -> Value {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/local-additions.json"
    ))
    .expect("the overlay model is readable");
    serde_json::from_str(&text).expect("the overlay is a JSON document")
}

/// The shape `id` declares in `model`, or a panic naming the case.
fn shape<'a>(case: &str, model: &'a Value, id: &str) -> &'a Value {
    model
        .get("shapes")
        .and_then(|shapes| shapes.get(id))
        .unwrap_or_else(|| panic!("case {case:?}: expected {id} to be declared"))
}

/// The member names `shape` declares.
fn member_names(case: &str, shape: &Value) -> BTreeSet<String> {
    shape
        .get("members")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("case {case:?}: expected a structure with members, got {shape}"))
        .keys()
        .cloned()
        .collect()
}

/// The entries of `member` the wire reads, as the comparison holds them.
fn wire_entries(member: &Value) -> Vec<(&'static str, Option<Value>)> {
    WIRE_ENTRIES
        .iter()
        .map(|entry| {
            let held = member
                .get(entry)
                .or_else(|| member.get("traits").and_then(|traits| traits.get(entry)))
                .cloned();
            (*entry, held)
        })
        .collect()
}

#[test]
fn the_overlay_restates_the_snapshots_members_and_adds_exactly_one_element() {
    let snapshot = snapshot();
    let overlay = overlay();

    for (id, added) in ADDED {
        let case = format!("{id}${added}");
        let case = case.as_str();
        let published = shape(case, &snapshot, id);
        let restated = shape(case, &overlay, id);

        let mut expected = member_names(case, published);
        assert!(
            !expected.contains(added),
            "case {case:?}: the snapshot now declares the element, so the overlay should give \
             way to the snapshot's own shape"
        );
        expected.insert(added.to_string());
        assert_eq!(
            member_names(case, restated),
            expected,
            "case {case:?}: the overlay restates the snapshot's members plus the added element"
        );

        // Every member the snapshot declares keeps its target and its wire names.
        for member in member_names(case, published) {
            let published_member = published
                .get("members")
                .and_then(|members| members.get(&member))
                .expect("a member the snapshot declares");
            let restated_member = restated
                .get("members")
                .and_then(|members| members.get(&member))
                .unwrap_or_else(|| panic!("case {case:?}: no restatement of {member}"));
            assert_eq!(
                wire_entries(restated_member),
                wire_entries(published_member),
                "case {case:?}: {member} must be restated as the snapshot declares it"
            );
        }
    }
}

#[test]
fn every_shape_the_overlay_restates_keeps_the_kind_the_snapshot_gives_it() {
    let snapshot = snapshot();
    let overlay = overlay();
    let restated = overlay
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the overlay declares shapes");

    for (id, shape) in restated {
        let case = id.as_str();
        let published = snapshot
            .get("shapes")
            .and_then(|shapes| shapes.get(id))
            .unwrap_or_else(|| panic!("case {case:?}: the overlay restates a shape the snapshot does not declare"));
        assert_eq!(
            shape.get("type"),
            published.get("type"),
            "case {case:?}: a restated shape keeps the snapshot's kind"
        );
        // A list's own member decides the element each item is written as, so it is restated too.
        if shape.get("type").and_then(Value::as_str) == Some("list") {
            let entries = |held: &Value| held.get("member").map(|member| wire_entries(member));
            assert_eq!(
                entries(shape),
                entries(published),
                "case {case:?}: a restated list keeps the snapshot's member target and element \
                 name"
            );
        }
        // An enum's values are the words the wire carries, so they are restated too.
        if shape.get("type").and_then(Value::as_str) == Some("enum") {
            let values = |held: &Value| -> BTreeSet<String> {
                held.get("members")
                    .and_then(Value::as_object)
                    .map(|members| {
                        members
                            .values()
                            .filter_map(|member| {
                                member
                                    .get("traits")
                                    .and_then(|traits| traits.get("smithy.api#enumValue"))
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            assert_eq!(
                values(shape),
                values(published),
                "case {case:?}: a restated enum carries the snapshot's values"
            );
        }
    }
}
