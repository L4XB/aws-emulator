// SPDX-License-Identifier: CC0-1.0

//! What the shipped model says about SIGNING this service's requests, pinned against the
//! snapshot itself.
//!
//! RULE: every request to this service is signed, under the one signing scheme and signing
//! name the service shape declares, and no operation of it is reachable unsigned — an
//! operation either inherits the service's scheme list or declares a non-empty subset of
//! it, and none of them is declared as optionally authenticated.
//!
//! Why this suite exists: the model under `smithy-model/` is an upstream snapshot, refreshed
//! wholesale from time to time, and the scheme set it declares is what the emulator's own
//! request verification is driven by. A refresh that dropped `aws.auth#sigv4` from the
//! service shape, renamed the signing name a credential scope has to carry, or added an
//! optionally-authenticated operation would change WHO may call this service without
//! changing a line of this crate's source, so it is read here, off the snapshot, rather
//! than assumed.
//!
//! The rows span the surface the rule covers: the service shape, and every one of the
//! operations bound to it.

use std::collections::BTreeSet;

use serde_json::Value;

/// The snapshot, embedded at COMPILE time from the copy the crate ships, so the reading is
/// of the same file codegen and the dispatch boundary are driven by.
const SNAPSHOT: &str = include_str!("../../smithy-model/com-amazonaws-medialive-medialive.json");

/// The Smithy traits this suite reads.
const AUTH: &str = "smithy.api#auth";
const OPTIONAL_AUTH: &str = "smithy.api#optionalAuth";
const SIGV4: &str = "aws.auth#sigv4";

/// The signing name a credential scope must carry to reach this service, as the service's
/// own `aws.auth#sigv4` declares it (`smithy_query(query="service_info")`: `sigv4Name`
/// `medialive`, `authSchemes` `["sigv4"]`).
const SIGNING_NAME: &str = "medialive";

/// The shapes the snapshot declares, by shape id.
fn shapes() -> serde_json::Map<String, Value> {
    let parsed: Value = serde_json::from_str(SNAPSHOT)
        .unwrap_or_else(|error| panic!("expected the shipped snapshot to be Smithy JSON: {error}"));
    parsed["shapes"]
        .as_object()
        .cloned()
        .unwrap_or_else(|| panic!("expected the snapshot to carry a shapes object"))
}

/// The one shape of `type` `service`, with its id.
fn service(shapes: &serde_json::Map<String, Value>) -> (String, Value) {
    let mut found: Vec<(String, Value)> = shapes
        .iter()
        .filter(|(_, shape)| shape.get("type").and_then(Value::as_str) == Some("service"))
        .map(|(id, shape)| (id.clone(), shape.clone()))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "expected the snapshot to declare exactly one service shape, got {:?}",
        found.iter().map(|(id, _)| id).collect::<Vec<_>>()
    );
    found.pop().expect("one service shape")
}

/// The scheme ids a `smithy.api#auth` list names, or `None` when the shape declares no list.
fn declared_schemes(shape: &Value) -> Option<BTreeSet<String>> {
    let list = shape.get("traits")?.get(AUTH)?.as_array()?;
    Some(
        list.iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
    )
}

/// RULE, the service half: the service shape declares the sigv4 scheme, under the signing
/// name a caller's credential scope has to carry, and its scheme list names that scheme and
/// nothing else.
#[test]
fn the_service_shape_declares_the_signed_scheme_and_its_signing_name() {
    let shapes = shapes();
    let (id, service) = service(&shapes);

    let sigv4 = service
        .get("traits")
        .and_then(|traits| traits.get(SIGV4))
        .unwrap_or_else(|| {
            panic!("case {id:?}: expected the service shape to declare {SIGV4}, got {service:?}")
        });
    assert_eq!(
        sigv4.get("name").and_then(Value::as_str),
        Some(SIGNING_NAME),
        "case {id:?}: expected the signing name {SIGNING_NAME:?}, got {sigv4:?}"
    );

    let schemes = declared_schemes(&service).unwrap_or_else(|| {
        panic!("case {id:?}: expected the service shape to declare a scheme list, got {service:?}")
    });
    assert_eq!(
        schemes,
        BTreeSet::from([SIGV4.to_string()]),
        "case {id:?}: expected the scheme list to name {SIGV4} alone, got {schemes:?}"
    );
    assert!(
        service
            .get("traits")
            .and_then(|traits| traits.get(OPTIONAL_AUTH))
            .is_none(),
        "case {id:?}: expected no optionally-authenticated declaration on the service, got \
         {service:?}"
    );
}

/// RULE, the operation half: no operation of this service is reachable unsigned. Every
/// operation the service binds either inherits the service's scheme list or declares a
/// non-empty subset of it, and none declares itself optionally authenticated.
#[test]
fn no_operation_of_this_service_weakens_the_services_scheme_set() {
    let shapes = shapes();
    let (service_id, service) = service(&shapes);
    let service_schemes = declared_schemes(&service).unwrap_or_else(|| {
        panic!("case {service_id:?}: expected the service shape to declare a scheme list")
    });

    let bound: Vec<String> = service
        .get("operations")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {service_id:?}: expected the service to bind operations"))
        .iter()
        .filter_map(|entry| entry.get("target").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    assert!(
        !bound.is_empty(),
        "case {service_id:?}: expected the service to bind at least one operation"
    );

    for id in bound {
        let operation = shapes
            .get(&id)
            .unwrap_or_else(|| panic!("case {id:?}: the service binds a shape the snapshot does not declare"));
        assert_eq!(
            operation.get("type").and_then(Value::as_str),
            Some("operation"),
            "case {id:?}: expected a bound operation shape, got {:?}",
            operation.get("type")
        );
        assert!(
            operation
                .get("traits")
                .and_then(|traits| traits.get(OPTIONAL_AUTH))
                .is_none(),
            "case {id:?}: an operation declared optionally authenticated is reachable unsigned"
        );
        if let Some(schemes) = declared_schemes(operation) {
            assert!(
                !schemes.is_empty(),
                "case {id:?}: an empty scheme list leaves the operation reachable unsigned"
            );
            assert!(
                schemes.is_subset(&service_schemes),
                "case {id:?}: expected a subset of the service's schemes {service_schemes:?}, \
                 got {schemes:?}"
            );
        }
    }
}
