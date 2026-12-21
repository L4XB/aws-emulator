// SPDX-License-Identifier: CC0-1.0

//! WHICH value a constraint clause states at a NUMERIC bound and at an enum value set, over the
//! wire (`POST /`, `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE: a `ValidationException` clause names the input POSITION that failed and states the value
//! the request carried there as the LAYER serving that operation words it — the value as
//! submitted, in single quotes, for the operations of the ACME surface
//! (`Value '<the value as submitted>' at '<member path>' failed to satisfy constraint:
//! <requirement>`), the position alone for the certificate and tag operations
//! (`Value of the input at '<member path>' failed to satisfy constraint: <requirement>`), and the
//! position alone in a shorter phrase for the Certificate inventory operations
//! (`Value at '<member path>' failed to satisfy constraint: <requirement>`). WHICH
//! LAYER refused is the whole of it: not which member carried the value, not what KIND of
//! constraint it broke, and not how deep the position sits.
//!
//! The suites beside this one assert that split at the STRING positions, one `@pattern` or
//! `@length` maximum at a time ([`crate::constraint_clause_subject_per_layer`],
//! [`crate::refusal_message_templates`]). This one asserts it at the two kinds no string position
//! has:
//!
//! 1. an integer `@range` bound — read off the model at EVERY operation that declares one, which
//!    is every paged list operation of both layers, so the page-size refusals of the ACME list
//!    operations and of the certificate ones are asserted against one rule with the bounds the
//!    model publishes rather than one page size a trace happened to submit; and
//! 2. an enum value set on a member reached through a UNION and two structures, at every member
//!    of that nested scope, beside a member of the SAME value set on the other layer — so what
//!    the two clauses differ in is the layer and not the enum, the depth or the token.
//!
//! The rows span the constraint kinds (`@range` minimum, `@range` maximum, enum value set), the
//! member depth (a top-level page size, a member four steps in), the value forms (one past a
//! bound, far past it, a token of the wrong case, a token of neither set, a token with a legal
//! value as its prefix), both published bounds of every bounded member and both wording layers.
//! Each bounded member is also driven at both its published bounds, which are served, so a
//! refusal above is the bound's doing rather than a member this emulator cannot take.
//!
//! The envelope (`N validation error(s) detected: `), the clause ORDER and the stated order of the
//! enums this service publishes one for have their own suites
//! ([`crate::validation_message_rendering`], [`crate::constraint_clause_sequence`],
//! [`crate::stated_enum_value_sets`]) and are not restated here.

use std::sync::LazyLock;

use serde_json::{json, Value};

use crate::acme_domain_validation_lifecycle::{
    create_validation, describe_validation, endpoint_body, DOMAIN_SCOPE_OPTIONS, HOSTED_ZONE_ID,
};
use crate::acme_endpoint_lifecycle::create_endpoint;
use crate::certificate_lifecycle::{call, error_code, error_message, router};

/// The model snapshot this crate is generated from, embedded at compile time: the bounded
/// positions below are read off it, so the suite asks the model which members carry a numeric
/// bound and what that bound is instead of carrying a copy of the answer.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-acm-certificatemanager.json"
));

/// The word ACM's ACME operations carry in their names: an operation of that surface is refused
/// by the layer whose clause QUOTES the value, and no certificate, tag or inventory operation
/// carries it.
const ACME: &str = "Acme";

/// The word ACM's Certificate inventory operations carry in their names: an operation of that
/// surface states a position in the shorter phrase of its own layer, and no other operation of
/// this service carries it.
const INVENTORY: &str = "Inventory";

/// How a clause of the layer serving the certificate and tag operations names the subject of a
/// position the request carried a value at: the position alone.
const WITHHOLDING_SUBJECT: &str = "Value of the input at";

/// How a clause of the layer serving the Certificate inventory operations names that same
/// subject: the position alone, in that surface's shorter phrase.
const INVENTORY_SUBJECT: &str = "Value at";

/// How the Smithy AST spells the traits the rows are read from.
const RANGE_TRAIT: &str = "smithy.api#range";
const REQUIRED_TRAIT: &str = "smithy.api#required";
const JSON_NAME_TRAIT: &str = "smithy.api#jsonName";

/// The shapes a numeric `@range` is declared on in this model, by Smithy type, each beside the
/// domain of the wire type it is carried as — so a probe past a bound stays a value of that type
/// and tests the BOUND rather than the deserializer.
const NUMERIC_TYPES: &[(&str, i64, i64)] = &[
    ("byte", i8::MIN as i64, i8::MAX as i64),
    ("short", i16::MIN as i64, i16::MAX as i64),
    ("integer", i32::MIN as i64, i32::MAX as i64),
    ("long", i64::MIN, i64::MAX),
];

/// The one required member this suite fills on an operation whose bounded member it drives: the
/// ACME endpoint the ACME list operations page over, created through the wire.
const ENDPOINT_MEMBER: &str = "AcmeEndpointArn";

/// The zone the domain names below sit under: a label per row keeps each create a validation of
/// its OWN domain, which is what a served create needs (a second validation of a domain an
/// endpoint already validates is a conflict, asserted by
/// [`crate::acme_domain_validation_lifecycle`]).
const DOMAIN_ZONE: &str = "example.com";

/// `com.amazonaws.acm#CertificateExport`, in declaration order
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#CertificateExport")`) — the enum of the
/// certificate layer's contrast row, whose value set is the same two values
/// `com.amazonaws.acm#DomainScopeOption` declares.
const CERTIFICATE_EXPORT: &[&str] = &["ENABLED", "DISABLED"];

/// One position carrying a numeric bound: the operation, the wire name a request carries the
/// member under, the path a clause names it by, the bounds the model declares, whether the input
/// requires the ACME endpoint beside it, and whether the operation's layer quotes the rejected
/// value.
struct Bounded {
    operation: String,
    wire_name: String,
    path: String,
    min: Option<i64>,
    max: Option<i64>,
    domain: (i64, i64),
    needs_endpoint: bool,
    quoting: bool,
}

/// Every such position the model declares, parsed once for the whole suite.
static BOUNDED: LazyLock<Vec<Bounded>> = LazyLock::new(bounded_positions);

/// Every enum position the rule is asserted at, built once for the whole suite.
static ENUM_POSITIONS: LazyLock<Vec<EnumPosition>> = LazyLock::new(enum_positions);

/// Every top-level member of every bound operation's input that carries a numeric `@range`,
/// read off the model snapshot.
///
/// A row is a position a request carrying that member — plus, where the input requires it, the
/// ACME endpoint — reaches: an input with any OTHER required member is not one, because such a
/// request is refused for the absent member and the bound is never reached.
fn bounded_positions() -> Vec<Bounded> {
    let model: Value = serde_json::from_str(MODEL).expect("the model snapshot parses as JSON");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model snapshot declares shapes");
    let bound = bound_operations(shapes);

    let mut positions: Vec<Bounded> = Vec::new();
    for (id, shape) in shapes {
        if shape["type"] != json!("operation") {
            continue;
        }
        let operation = id.split('#').next_back().unwrap_or(id).to_string();
        // Only an operation the SERVICE shape binds is routable, and only a routable one answers
        // the modelled refusal.
        if !bound.contains(operation.as_str()) {
            continue;
        }
        let Some(input) = shape["input"]["target"].as_str() else {
            continue;
        };
        let Some(members) = shapes.get(input).and_then(|input| input["members"].as_object()) else {
            continue;
        };
        let required: Vec<&str> = members
            .iter()
            .filter(|(_, declared)| has_trait(declared, REQUIRED_TRAIT))
            .map(|(name, _)| name.as_str())
            .collect();
        // Every required member must be one this suite can fill.
        if required.iter().any(|name| *name != ENDPOINT_MEMBER) {
            continue;
        }
        for (member, declared) in members {
            let Some(target) = declared["target"].as_str() else {
                continue;
            };
            // The target is either a shape this model declares or a PRELUDE shape it does not,
            // which names its own Smithy type (`smithy.api#Integer`).
            let targeted = shapes.get(target);
            let Some((_, low, high)) = numeric_domain(target, targeted) else {
                continue;
            };
            // A `@range` sits on the MEMBER where the target is a prelude shape, and on the
            // target shape where the model declares one of its own.
            let range = if declared["traits"][RANGE_TRAIT].is_object() {
                &declared["traits"][RANGE_TRAIT]
            } else {
                targeted.map_or(&Value::Null, |targeted| &targeted["traits"][RANGE_TRAIT])
            };
            let (min, max) = (range["min"].as_i64(), range["max"].as_i64());
            if min.is_none() && max.is_none() {
                continue;
            }
            positions.push(Bounded {
                operation: operation.clone(),
                // awsJson1_1 carries a member under its `jsonName` when the model states one,
                // and under the member's own name otherwise.
                wire_name: declared["traits"][JSON_NAME_TRAIT]
                    .as_str()
                    .unwrap_or(member)
                    .to_string(),
                path: aws_smithy_schema_server::constraints::path::member(member),
                min,
                max,
                domain: (low, high),
                needs_endpoint: required.contains(&ENDPOINT_MEMBER),
                quoting: operation.contains(ACME),
            });
        }
    }
    positions.sort_by(|left, right| {
        (&left.operation, &left.path).cmp(&(&right.operation, &right.path))
    });
    positions
}

/// Whether `node` — a shape or one of its members — carries the trait `trait_id`.
fn has_trait(node: &Value, trait_id: &str) -> bool {
    node["traits"]
        .as_object()
        .is_some_and(|traits| traits.contains_key(trait_id))
}

/// The numeric Smithy type of the shape `target` names and the domain of values it carries, or
/// `None` where that shape is not a numeric one.
///
/// The type comes from the model where it declares the shape, and from the shape's own name where
/// it does not — a PRELUDE shape (`smithy.api#Integer`) names its type.
fn numeric_domain(target: &str, declared: Option<&Value>) -> Option<(&'static str, i64, i64)> {
    let named = match declared {
        Some(declared) => declared["type"].as_str().unwrap_or_default().to_string(),
        None => target.strip_prefix("smithy.api#")?.to_lowercase(),
    };
    NUMERIC_TYPES
        .iter()
        .find(|(smithy_type, _, _)| *smithy_type == named)
        .copied()
}

/// Every operation the SERVICE shape binds, by short name — the surface a request can name at all.
fn bound_operations(
    shapes: &serde_json::Map<String, Value>,
) -> std::collections::BTreeSet<&str> {
    shapes
        .values()
        .filter(|shape| shape["type"] == json!("service"))
        .filter_map(|service| service["operations"].as_array())
        .flatten()
        .filter_map(|operation| operation["target"].as_str())
        .filter_map(|target| target.split('#').next_back())
        .collect()
}

/// The subject a clause of `operation` about `path` opens with, over the value `submitted` the
/// request carried there — read off the LAYER serving the operation, so each row asserts the RULE
/// rather than a per-row expectation.
fn subject(operation: &str, path: &str, submitted: &str) -> String {
    if operation.contains(ACME) {
        format!("Value '{submitted}' at '{path}'")
    } else if operation.contains(INVENTORY) {
        format!("{INVENTORY_SUBJECT} '{path}'")
    } else {
        format!("{WITHHOLDING_SUBJECT} '{path}'")
    }
}

/// The whole message a single-clause refusal of `operation` at `path` must answer with.
fn expected_message(operation: &str, path: &str, submitted: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: {} failed to satisfy constraint: {requirement}",
        subject(operation, path, submitted)
    )
}

/// The values a bounded position is driven with that the model REFUSES, each with what it
/// exercises and the requirement its clause must state.
///
/// One past each published bound and far past each, so the limit a clause states is the model's
/// rather than the value's. Every probe is a value of the member's own wire type — clamped to its
/// domain, and dropped where the bound sits at the edge of it — so a row tests the BOUND and never
/// the deserializer.
fn refused_values(row: &Bounded) -> Vec<(String, i64, String)> {
    let (low, high) = row.domain;
    let mut cases: Vec<(String, i64, String)> = Vec::new();
    if let Some(min) = row.min {
        let requirement = format!("Member must have value greater than or equal to {min}");
        for (what, probe) in [
            ("one below the modelled minimum", min.saturating_sub(1)),
            (
                "far below the modelled minimum, past zero",
                min.saturating_sub(97).max(low),
            ),
        ] {
            if probe < min && probe >= low && !cases.iter().any(|(_, seen, _)| *seen == probe) {
                cases.push((what.to_string(), probe, requirement.clone()));
            }
        }
    }
    if let Some(max) = row.max {
        let requirement = format!("Member must have value less than or equal to {max}");
        for (what, probe) in [
            ("one above the modelled maximum", max.saturating_add(1)),
            (
                "far above the modelled maximum",
                max.saturating_add(1_000).min(high),
            ),
        ] {
            if probe > max && probe <= high && !cases.iter().any(|(_, seen, _)| *seen == probe) {
                cases.push((what.to_string(), probe, requirement.clone()));
            }
        }
    }
    cases
}

/// Assert the row set really spans the service: both layers, with several operations on each, and
/// more than one distinct maximum, so the table cannot pass by exercising one call site or one
/// bound.
fn assert_spans_the_surface(rows: &[Bounded]) {
    for quoting in [true, false] {
        let operations: std::collections::BTreeSet<&str> = rows
            .iter()
            .filter(|row| row.quoting == quoting)
            .map(|row| row.operation.as_str())
            .collect();
        assert!(
            operations.len() > 1,
            "case setup (quoting = {quoting}): the model must declare a bounded member on \
             several operations of that layer, got {operations:?}"
        );
    }
    let maxima: std::collections::BTreeSet<Option<i64>> = rows.iter().map(|row| row.max).collect();
    assert!(
        maxima.len() > 1,
        "case setup: the rows must span more than one modelled maximum, got {maxima:?}"
    );
}

/// The request body driving `row` with `submitted` at its bounded member.
fn bounded_body(row: &Bounded, endpoint: &str, submitted: i64) -> Value {
    let mut body = json!({ row.wire_name.clone(): submitted });
    if row.needs_endpoint {
        body[ENDPOINT_MEMBER] = json!(endpoint);
    }
    body
}

/// RULE at every numeric bound the model declares: the clause names the position and states the
/// submitted value exactly as the layer serving that operation words it — the ACME surface quoting
/// the number the request carried, the certificate surface stating the position alone.
#[tokio::test]
async fn a_numeric_bound_clause_states_the_subject_of_its_own_layer() {
    let router = router();
    let endpoint = create_endpoint(
        &router,
        "the endpoint the bounded ACME list operations page over",
        &endpoint_body(),
    )
    .await;
    let rows = &*BOUNDED;
    assert_spans_the_surface(rows);

    for row in rows {
        let cases = refused_values(row);
        assert!(
            !cases.is_empty(),
            "case setup ({} at {}): a bounded member must have a probe outside its bound within \
             its own wire type",
            row.path,
            row.operation
        );
        for (what, submitted, requirement) in cases {
            let case = format!("{} at {} ({what})", row.path, row.operation);
            let body = bounded_body(row, &endpoint, submitted);
            let (status, response) = call(&router, &row.operation, &body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ValidationException"),
                "case {case:?}: a value outside the modelled bound must be refused 400 \
                 ValidationException, got {status} {response}"
            );
            let stated = error_message(&response);
            let expected = expected_message(
                &row.operation,
                &row.path,
                &submitted.to_string(),
                &requirement,
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the clause its layer states, got {stated:?}"
            );
            if row.quoting {
                assert!(
                    !stated.contains(WITHHOLDING_SUBJECT),
                    "case {case:?}: the ACME layer states the submitted value, never the \
                     withholding subject, got {stated:?}"
                );
            } else {
                assert!(
                    !stated.contains(&format!("'{submitted}'")),
                    "case {case:?}: the certificate and tag layer states no part of the \
                     submitted value, got {stated:?}"
                );
            }
        }
    }
}

/// RULE (the control): a value AT each published bound passes the validating layer, so every
/// refusal above is the modelled bound's doing rather than a member this emulator cannot take at
/// all.
///
/// An operation whose handler is still scaffolded answers its own `NotImplemented` AFTER that
/// layer accepted the value, which is the same evidence: the bound did not refuse it.
#[tokio::test]
async fn a_value_at_each_published_bound_is_accepted() {
    let router = router();
    let endpoint = create_endpoint(
        &router,
        "the endpoint the bounded ACME list operations page over",
        &endpoint_body(),
    )
    .await;

    for row in &*BOUNDED {
        for (what, accepted) in [("the modelled minimum", row.min), ("the modelled maximum", row.max)]
        {
            let Some(accepted) = accepted else {
                continue;
            };
            let case = format!("{} at {} ({what} = {accepted})", row.path, row.operation);
            let body = bounded_body(row, &endpoint, accepted);
            let (status, response) = call(&router, &row.operation, &body).await;
            let scaffolded = status == 501 && error_code(&response) == "NotImplemented";
            assert!(
                status == 200 || scaffolded,
                "case {case:?}: a value at the modelled bound must pass the validating layer — \
                 served, or answered by that operation's own stub — got {status} {response}"
            );
        }
    }
}

/// RULE (the control): the positions the two layers' refusals of these two constraint kinds are
/// recorded at ARE rows of the tables above — the page size of every ACME list operation and the
/// nested domain-scope member on the quoting layer, a certificate operation's own page size on the
/// withholding one — so neither table can pass by spanning nothing that matters.
#[test]
fn the_recorded_positions_are_rows_of_the_tables() {
    // (operation, the member path a clause names, whether its layer quotes the rejected value)
    let recorded = [
        ("ListAcmeAccounts", "maxResults", true),
        ("ListAcmeEndpoints", "maxResults", true),
        ("ListAcmeExternalAccountBindings", "maxResults", true),
        ("ListCertificates", "maxItems", false),
    ];
    for (operation, path, quoting) in recorded {
        let row = BOUNDED
            .iter()
            .find(|row| row.operation == operation && row.path == path)
            .unwrap_or_else(|| {
                panic!("case {operation}.{path}: the model must declare this bounded position")
            });
        assert_eq!(
            (row.quoting, row.min.is_some(), row.max.is_some()),
            (quoting, true, true),
            "case {operation}.{path}: expected a row of the layer quoting = {quoting}, bounded at \
             both ends, got quoting = {}, min {:?}, max {:?}",
            row.quoting,
            row.min,
            row.max
        );
    }

    let nested = "prevalidationOptions.dnsPrevalidation.domainScope.subdomains";
    let positions = &*ENUM_POSITIONS;
    assert!(
        positions
            .iter()
            .any(|position| position.path == nested && position.quoting),
        "case {nested}: the nested domain-scope member must be a row of the quoting layer, got {:?}",
        positions
            .iter()
            .map(|position| position.path.as_str())
            .collect::<Vec<&str>>()
    );
}

/// One position an enum value set is asserted at: what it exercises, the operation, the member at
/// the leaf of the position, the path a clause names it by, the value set the enum declares, and
/// whether the operation's layer quotes the rejected token.
struct EnumPosition {
    what: String,
    operation: &'static str,
    member: String,
    path: String,
    domain: String,
    values: &'static [&'static str],
    quoting: bool,
}

/// Every member of `com.amazonaws.acm#DomainScope` that targets
/// `com.amazonaws.acm#DomainScopeOption`, read off the model snapshot: the enum positions
/// `CreateAcmeDomainValidation` reaches through its required union member and two structures, so a
/// member added to that scope later becomes a row with nothing restated here.
fn nested_scope_members() -> Vec<String> {
    let model: Value = serde_json::from_str(MODEL).expect("the model snapshot parses as JSON");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model snapshot declares shapes");
    let scope = shapes
        .get("com.amazonaws.acm#DomainScope")
        .expect("the model declares the domain scope of a DNS prevalidation");
    scope["members"]
        .as_object()
        .expect("a structure declares members")
        .iter()
        .filter(|(_, declared)| declared["target"] == json!("com.amazonaws.acm#DomainScopeOption"))
        .map(|(name, _)| name.clone())
        .collect()
}

/// The positions the enum rule is asserted at: every member of the nested domain scope on the
/// ACME surface, and a member of the SAME value set on the certificate surface — so the two
/// clauses differ in the LAYER alone.
fn enum_positions() -> Vec<EnumPosition> {
    let mut positions: Vec<EnumPosition> = nested_scope_members()
        .into_iter()
        .map(|member| {
            let leaf = aws_smithy_schema_server::constraints::path::member(&member);
            EnumPosition {
                what: format!("{member} of the domain scope, four steps in through a union"),
                operation: "CreateAcmeDomainValidation",
                path: format!("prevalidationOptions.dnsPrevalidation.domainScope.{leaf}"),
                domain: format!("{}.{DOMAIN_ZONE}", leaf.to_lowercase()),
                member,
                values: DOMAIN_SCOPE_OPTIONS,
                quoting: true,
            }
        })
        .collect();
    positions.push(EnumPosition {
        what: "the same value set on the certificate surface".to_string(),
        operation: "ListCertificates",
        member: "exportOption".to_string(),
        path: "includes.exportOption".to_string(),
        domain: String::new(),
        values: CERTIFICATE_EXPORT,
        quoting: false,
    });
    positions
}

/// The request body putting `token` at `position`.
fn enum_body(position: &EnumPosition, endpoint: &str, token: &str) -> Value {
    if position.quoting {
        json!({
            "AcmeEndpointArn": endpoint,
            "DomainName": position.domain.clone(),
            "PrevalidationOptions": {
                "DnsPrevalidation": {
                    "HostedZoneId": HOSTED_ZONE_ID,
                    "DomainScope": { position.member.clone(): token },
                },
            },
        })
    } else {
        json!({ "Includes": { position.member.clone(): token } })
    }
}

/// The tokens every enum position is driven with that are outside its value set, each with what
/// it exercises.
///
/// They differ in FORM, not only in spelling: a token of a vocabulary of its own, a legal value
/// lower-cased, a legal value with a suffix, and a token of another enum of this service — so no
/// row can pass by matching one recorded token.
fn out_of_set_tokens(values: &[&str]) -> Vec<(String, String)> {
    let legal = values.first().copied().unwrap_or_default();
    vec![
        ("a token of neither set".to_string(), "PARTIAL".to_string()),
        (
            "a legal value lower-cased, which an enum matches exactly".to_string(),
            legal.to_lowercase(),
        ),
        (
            "a legal value with a suffix".to_string(),
            format!("{legal}_EXCEPT_ONE"),
        ),
        (
            "a value of another enum of this service".to_string(),
            "PRE_APPROVED".to_string(),
        ),
    ]
}

/// RULE at every enum position of the table: a token outside the value set is refused with the
/// clause its own layer words — the ACME surface quoting the token as submitted at the dotted
/// lowerCamel path through the union and both structures, the certificate surface naming that
/// position alone — over the same value set in both.
#[tokio::test]
async fn an_enum_clause_states_the_subject_of_its_own_layer() {
    let router = router();
    let endpoint = create_endpoint(
        &router,
        "the endpoint the domain validations hang off",
        &endpoint_body(),
    )
    .await;
    let positions = &*ENUM_POSITIONS;
    assert!(
        positions.iter().filter(|row| row.quoting).count() > 1
            && positions.iter().any(|row| !row.quoting),
        "case setup: the table must span both layers, got {} rows",
        positions.len()
    );

    for position in positions {
        for (form, token) in out_of_set_tokens(position.values) {
            let case = format!("{} ({form})", position.what);
            let body = enum_body(position, &endpoint, &token);
            let (status, response) = call(&router, position.operation, &body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ValidationException"),
                "case {case:?}: a token outside the value set must be refused 400 \
                 ValidationException, got {status} {response}"
            );
            let stated = error_message(&response);
            let expected = expected_message(
                position.operation,
                &position.path,
                &token,
                &format!(
                    "Member must satisfy enum value set: [{}]",
                    position.values.join(", ")
                ),
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the clause its layer states, got {stated:?}"
            );
            if position.quoting {
                assert!(
                    !stated.contains(WITHHOLDING_SUBJECT),
                    "case {case:?}: the ACME layer states the submitted token, never the \
                     withholding subject, got {stated:?}"
                );
            } else {
                assert!(
                    !stated.contains(&token),
                    "case {case:?}: the certificate and tag layer states no part of the \
                     submitted token, got {stated:?}"
                );
            }
        }
    }
}

/// RULE (the control): a token INSIDE the value set is served at every member of the nested
/// domain scope, and the refused requests above wrote nothing — so the refusals are the value
/// set's doing rather than a position this emulator cannot take, and a refusal is not a create.
#[tokio::test]
async fn a_token_inside_the_nested_value_set_is_created_and_read_back() {
    let router = router();
    let endpoint = create_endpoint(
        &router,
        "the endpoint the domain validations hang off",
        &endpoint_body(),
    )
    .await;

    for position in ENUM_POSITIONS.iter().filter(|row| row.quoting) {
        // The LAST value the enum declares, an entry the recorded refusal does not cite.
        let legal = position
            .values
            .last()
            .copied()
            .unwrap_or_else(|| panic!("case {:?}: the enum declares no value", position.what));
        // One refused request first, so the create below cannot be the refusal's doing.
        let (status, _) = call(
            &router,
            position.operation,
            &enum_body(position, &endpoint, "PARTIAL"),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {:?}: a token outside the value set must be refused",
            position.what
        );

        let case = format!("{} = {legal}", position.what);
        let body = enum_body(position, &endpoint, legal);
        let arn = create_validation(&router, &case, &body).await;
        let validation = describe_validation(&router, &case, &arn).await;
        assert_eq!(
            validation["PrevalidationDetails"]["DnsPrevalidation"]["DomainScope"],
            body["PrevalidationOptions"]["DnsPrevalidation"]["DomainScope"],
            "case {case:?}: expected the stored domain scope to be reported, got {validation}"
        );
    }

    // Exactly the created validations are stored: every refusal above wrote nothing.
    let created = ENUM_POSITIONS.iter().filter(|row| row.quoting).count();
    let (status, listed) = call(
        &router,
        "ListAcmeDomainValidations",
        &json!({ "AcmeEndpointArn": endpoint }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case setup: ListAcmeDomainValidations must succeed, got {status} {listed}"
    );
    assert_eq!(
        listed["AcmeDomainValidations"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        created,
        "case: only the served creates may be stored, got {listed}"
    );
}
