// SPDX-License-Identifier: CC0-1.0

//! WHICH subject a constraint clause opens with, asserted across this service's modelled
//! surface (`POST /`, `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE: a `ValidationException` clause names the input POSITION that failed and states the
//! value the request carried there as the LAYER serving that operation words it — the value as
//! submitted, in single quotes, for the operations of the ACME surface
//! (`Value '<the value as submitted>' at '<member path>' failed to satisfy constraint:
//! <requirement>`), the position alone for the certificate and tag operations
//! (`Value of the input at '<member path>' failed to satisfy constraint: <requirement>`), and
//! the position alone in a shorter phrase for the organization-scoped Certificate inventory
//! operations (`Value at '<member path>' failed to satisfy constraint: <requirement>`). WHICH
//! LAYER refused is the whole of it: not which member carried the value, not which shape
//! declared the constraint, and not which constraint it broke.
//!
//! The suites beside this one asserted that split over hand-picked rows
//! ([`crate::constraint_clause_value_forms`], [`crate::refusal_message_templates`],
//! [`crate::tag_surface_refusal_subject`]), one position at a time. This one asks the MODEL what
//! the positions are: a row is every top-level member whose target string shape declares a
//! `@pattern` or a `@length` maximum and that a request carrying that member ALONE reaches, read
//! off the model snapshot this crate is generated from, so the split is asserted at the call
//! sites the service has rather than at the ones a trace happened to record — which is what a
//! single shared message builder, reached from both layers, has to hold at. A position the model
//! adds later becomes a row with nothing restated here; a position on an input with a further
//! required member is reached by the suites that build those whole requests, named on
//! [`constrained_positions`].
//!
//! The two tables span the constraint kinds a scalar string member declares (`@pattern`, the
//! `@length` maximum), the member classes those positions fall into (resource identifiers of
//! five ARN shapes, a certificate identifier, a domain name, a request token and the opaque
//! pagination tokens), both wording layers, and — in the length table — values past the
//! validating walk's own 256-byte echo ceiling, which the quoting layer restores and the
//! withholding layer never states at all.
//!
//! The envelope itself (`N validation error(s) detected: `), the clause ORDER, the nested and
//! collection member paths, the absent-member subject and the positions with no submitted text
//! to state have their own suites ([`crate::validation_message_rendering`],
//! [`crate::constraint_clause_sequence`], [`crate::constraint_clause_value_forms`]) and are not
//! restated here.

use std::sync::LazyLock;

use serde_json::{json, Value};

use crate::certificate_lifecycle::{call, error_code, error_message, router};

/// The model snapshot this crate is generated from, embedded at compile time: the rows below
/// are read off it, so the suite asks the model what the constrained positions are instead of
/// carrying a copy of the answer.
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

/// The text every `@pattern` row submits.
///
/// A space and an exclamation mark, which the character grammars this model declares at its
/// identifier, domain, token, account-id and tag positions each exclude, so one text is outside
/// every one of them and the rows differ in the MEMBER rather than in the value. It is also
/// short enough to be stated whole, so what a clause is asserted to carry is the request's own
/// bytes. A position whose expression DOES admit it is no row of the pattern table
/// ([`admits`]), there being no refusal for the model to call for; its subject is asserted by
/// the length table instead.
const OUT_OF_CHARSET: &str = "not an acm value!";

/// What the validating walk renders in place of a value longer than its echo ceiling. The
/// quoting layer restores the submitted bytes, so no clause may state this marker.
const ELISION: &str = "... [";

/// How the Smithy AST spells the traits the rows are read from.
const PATTERN_TRAIT: &str = "smithy.api#pattern";
const LENGTH_TRAIT: &str = "smithy.api#length";
const JSON_NAME_TRAIT: &str = "smithy.api#jsonName";
const REQUIRED_TRAIT: &str = "smithy.api#required";

/// One position the rule is asserted at: an operation, the member of its input, the wire name
/// a request carries that member under, the path a clause names it by, what the member's target
/// shape constrains, and which layer's wording its operation is served behind.
struct Position {
    operation: String,
    wire_name: String,
    path: String,
    pattern: Option<String>,
    max_length: Option<usize>,
    layer: Layer,
}

/// WHICH layer words the clauses of one operation, read off its NAME — the one thing that
/// decides the subject a clause opens with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Layer {
    /// The ACME surface: the clause quotes the value as submitted.
    Quoting,
    /// The certificate and tag operations: the position alone.
    Withholding,
    /// The Certificate inventory operations: the position alone, in the shorter phrase.
    Inventory,
}

impl Layer {
    /// The layer serving `operation`.
    fn of(operation: &str) -> Self {
        if operation.contains(ACME) {
            Self::Quoting
        } else if operation.contains(INVENTORY) {
            Self::Inventory
        } else {
            Self::Withholding
        }
    }

    /// The subject a clause of this layer opens with over the value `submitted` the request
    /// carried at `path`.
    fn subject(self, path: &str, submitted: &str) -> String {
        match self {
            Self::Quoting => format!("Value '{submitted}' at '{path}'"),
            Self::Withholding => format!("{WITHHOLDING_SUBJECT} '{path}'"),
            Self::Inventory => format!("{INVENTORY_SUBJECT} '{path}'"),
        }
    }
}

/// Every such position the model declares, parsed once for the whole suite.
static POSITIONS: LazyLock<Vec<Position>> = LazyLock::new(constrained_positions);

/// Every top-level member of every operation input whose TARGET is a string shape declaring a
/// `@pattern` or a `@length` maximum.
///
/// The target shape rather than the member: this model declares its constraints on the shapes
/// and not on the members that reach them, which is what makes one shape's rule hold at every
/// member that targets it. Only string shapes are rows — an enum, a number and a blob are
/// stated by rules of their own, each with its own suite.
///
/// A row is a position a request carrying THAT MEMBER ALONE reaches, so an input declaring a
/// further required member is not one: a structure missing a required member is refused for the
/// absent member, and the constraint on the member that IS present is never reached. The
/// positions on those inputs are asserted by the suites that build their whole requests
/// ([`crate::refusal_message_templates`] for `CreateAcmeDomainValidation`'s `domainName` and its
/// nested `prevalidationOptions.dnsPrevalidation.hostedZoneId`,
/// [`crate::tag_surface_refusal_subject`] for the tag-bearing inputs).
fn constrained_positions() -> Vec<Position> {
    let model: Value = serde_json::from_str(MODEL).expect("the model snapshot parses as JSON");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model snapshot declares shapes");

    let mut positions: Vec<Position> = Vec::new();
    let bound = bound_operations(shapes);
    for (id, shape) in shapes {
        if shape["type"] != json!("operation") {
            continue;
        }
        let operation = id.split('#').next_back().unwrap_or(id).to_string();
        // Only an operation the SERVICE shape binds is routable, and only a routable one answers
        // the modelled refusal: an operation shape the model declares and binds nowhere would
        // draw the framework's routing refusal instead.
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
            .filter(|(_, declared)| {
                declared["traits"]
                    .as_object()
                    .is_some_and(|traits| traits.contains_key(REQUIRED_TRAIT))
            })
            .map(|(name, _)| name.as_str())
            .collect();
        for (member, declared) in members {
            // Skip a position whose input declares a required member OTHER than this one: such a
            // request is refused for the absent member and never reaches this position.
            if required.iter().any(|&name| name != member.as_str()) {
                continue;
            }
            let Some(target) = declared["target"].as_str() else {
                continue;
            };
            let Some(targeted) = shapes.get(target) else {
                continue;
            };
            if targeted["type"] != json!("string") {
                continue;
            }
            let traits = &targeted["traits"];
            let pattern = traits[PATTERN_TRAIT]
                .as_str()
                .filter(|expression| !admits(expression, OUT_OF_CHARSET))
                .map(str::to_string);
            let max_length = traits[LENGTH_TRAIT]["max"]
                .as_u64()
                .and_then(|max| usize::try_from(max).ok());
            if pattern.is_none() && max_length.is_none() {
                continue;
            }
            positions.push(Position {
                operation: operation.clone(),
                // awsJson1_1 carries a member under its `jsonName` when the model states one,
                // and under the member's own name otherwise.
                wire_name: declared["traits"][JSON_NAME_TRAIT]
                    .as_str()
                    .unwrap_or(member)
                    .to_string(),
                path: aws_smithy_schema_server::constraints::path::member(member),
                pattern,
                max_length,
                layer: Layer::of(&operation),
            });
        }
    }
    positions.sort_by(|left, right| {
        (&left.operation, &left.path).cmp(&(&right.operation, &right.path))
    });
    positions
}

/// Every operation the SERVICE shape binds, by short name — the surface a request can name at all
/// (the binding `smithy_query(query="list_operations")` reports, read the way
/// [`crate::modelled_operation_surface`] reads it).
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

/// Whether the Smithy `@pattern` `expression` admits `value`.
///
/// A `@pattern` is a FIND rather than a total match, so an expression anchored at neither end
/// can admit any text at all; and an expression that does not compile is read as admitting the
/// value, which is how the validating walk reads one too. Decided by the maintained regular
/// expression engine rather than by the code under test, so a row is a refusal the MODEL calls
/// for.
fn admits(expression: &str, value: &str) -> bool {
    match regex::Regex::new(expression) {
        Ok(compiled) => compiled.is_match(value),
        Err(_) => true,
    }
}

/// The subject a clause of `position` opens with over the value `submitted` the request carried
/// there — read off the layer serving the operation, so each row asserts the RULE rather than a
/// per-row expectation.
fn subject(position: &Position, submitted: &str) -> String {
    position.layer.subject(&position.path, submitted)
}

/// The clause a refusal of `position` must state: its subject and the requirement it failed.
fn clause(position: &Position, submitted: &str, requirement: &str) -> String {
    format!(
        "{} failed to satisfy constraint: {requirement}",
        subject(position, submitted)
    )
}

/// Assert that the row set really spans the service: every layer, with several operations on
/// each, so neither table can pass by exercising one call site.
fn assert_spans_the_surface(rows: &[&Position], what: &str) {
    for (layer, least) in [
        (Layer::Quoting, 4),
        (Layer::Withholding, 4),
        // The inventory surface declares such a position on each of its three
        // certificate-addressed list operations.
        (Layer::Inventory, 2),
    ] {
        let operations: std::collections::BTreeSet<&str> = rows
            .iter()
            .filter(|row| row.layer == layer)
            .map(|row| row.operation.as_str())
            .collect();
        assert!(
            operations.len() > least,
            "case setup ({what}, layer = {layer:?}): the model must declare such positions on \
             several operations of that layer, got {operations:?}"
        );
    }
}

/// RULE at every `@pattern` position of the table: the clause names the position and states the
/// submitted value exactly as the layer serving that operation words it.
///
/// ONE text outside the expression is submitted at each position in turn, so the rows differ
/// along the MEMBER and its operation — the two things the rule must not depend on.
#[tokio::test]
async fn a_pattern_clause_states_the_subject_of_its_own_layer() {
    let router = router();
    let rows: Vec<&Position> = POSITIONS
        .iter()
        .filter(|position| position.pattern.is_some())
        .collect();
    assert_spans_the_surface(&rows, "@pattern positions");

    for position in rows {
        let pattern = position.pattern.as_deref().unwrap_or_default();
        let what = format!("{} at {}", position.path, position.operation);
        let (status, response) = call(
            &router,
            &position.operation,
            &json!({ position.wire_name.clone(): OUT_OF_CHARSET }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {what:?}: a value outside the modelled expression must be refused 400 \
             ValidationException, got {status} {response}"
        );
        let stated = error_message(&response);
        let expected = clause(
            position,
            OUT_OF_CHARSET,
            &format!(
                "Member must satisfy regular expression pattern: {}",
                service_common::validation::whole_value_expression(pattern)
            ),
        );
        assert!(
            stated.contains(&expected),
            "case {what:?}: expected the clause {expected:?}, got {stated:?}"
        );
        if position.layer == Layer::Quoting {
            assert!(
                !stated.contains(WITHHOLDING_SUBJECT),
                "case {what:?}: the ACME layer states the submitted value, never the \
                 withholding subject, got {stated:?}"
            );
        } else {
            assert!(
                !stated.contains(OUT_OF_CHARSET),
                "case {what:?}: a layer that states the position alone states no part of the \
                 submitted value, got {stated:?}"
            );
        }
    }
}

/// RULE at every `@length` maximum the model declares on a string shape: the same split, on a
/// value PAST a bound rather than outside an expression — and, for a member whose maximum is at
/// or past the validating walk's 256-byte echo ceiling, on a value the walk holds only its own
/// elision of, which the quoting layer restores and the withholding layer never states.
#[tokio::test]
async fn a_length_clause_states_the_subject_of_its_own_layer() {
    let router = router();
    let rows: Vec<&Position> = POSITIONS
        .iter()
        .filter(|position| position.max_length.is_some())
        .collect();
    assert_spans_the_surface(&rows, "@length maxima");

    for position in rows {
        let max = position.max_length.unwrap_or_default();
        let what = format!(
            "{} at {} ({max} + 1 characters)",
            position.path, position.operation
        );
        // One character past the modelled maximum. The text itself is a legal lower-case run,
        // so the bound is what the value breaks.
        let submitted = "x".repeat(max + 1);
        let (status, response) = call(
            &router,
            &position.operation,
            &json!({ position.wire_name.clone(): submitted.clone() }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {what:?}: a value past the modelled maximum must be refused 400 \
             ValidationException, got {status} {}",
            error_message(&response)
        );
        let stated = error_message(&response);
        let expected = clause(
            position,
            &submitted,
            &format!("Member must have length less than or equal to {max}"),
        );
        assert!(
            stated.contains(&expected),
            "case {what:?}: expected the length clause its layer states, got {stated:?}"
        );
        assert!(
            !stated.contains(ELISION),
            "case {what:?}: no clause may state the walk's own elision of a long value, got \
             {stated:?}"
        );
        if position.layer == Layer::Quoting {
            assert!(
                !stated.contains(WITHHOLDING_SUBJECT),
                "case {what:?}: the ACME layer states the submitted value, never the \
                 withholding subject, got {stated:?}"
            );
        } else {
            assert!(
                !stated.contains(&submitted),
                "case {what:?}: a layer that states the position alone states no part of the \
                 submitted value, got {stated:?}"
            );
        }
    }
}

/// RULE (the control): the positions each layer's recorded refusals were read off are among
/// the rows above — so no table can pass by spanning nothing that matters.
///
/// The members named here are the identifier, domain and token positions whose refusals this
/// service's layers are recorded at; each must be a row of the table its operation's layer puts
/// it on.
#[test]
fn the_recorded_positions_are_rows_of_the_tables() {
    // (operation, member path, the layer its refusals are worded by)
    let recorded = [
        (
            "DeleteAcmeExternalAccountBinding",
            "acmeExternalAccountBindingArn",
            Layer::Quoting,
        ),
        (
            "DescribeAcmeExternalAccountBinding",
            "acmeExternalAccountBindingArn",
            Layer::Quoting,
        ),
        ("DeleteCertificate", "certificateArn", Layer::Withholding),
        ("DescribeCertificate", "certificateArn", Layer::Withholding),
        // The inventory surface's recorded refusals: the certificate identifier its list
        // operations address one certificate by.
        (
            "ListInventoryUsages",
            "certificateIdentifier",
            Layer::Inventory,
        ),
        (
            "ListInventoryRelatedResources",
            "certificateIdentifier",
            Layer::Inventory,
        ),
    ];

    for (operation, path, layer) in recorded {
        let found = POSITIONS
            .iter()
            .find(|position| position.operation == operation && position.path == path)
            .unwrap_or_else(|| {
                panic!("case {operation}.{path}: the model must declare this constrained position")
            });
        assert!(
            found.pattern.is_some() && found.max_length.is_some(),
            "case {operation}.{path}: expected both a @pattern and a @length maximum, got \
             {:?} and {:?}",
            found.pattern,
            found.max_length
        );
        assert_eq!(
            found.layer, layer,
            "case {operation}.{path}: expected the layer {layer:?}"
        );
    }
}
