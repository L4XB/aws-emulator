// SPDX-License-Identifier: CC0-1.0

//! The WHOLE wire answer `ApplyPendingMaintenanceAction` gives a request whose `resourceArn`
//! names no cluster of this service.
//!
//! THE RULE: an ARN-resolving write resolves the resource it is about against state BEFORE it
//! judges a member against a value domain only the documentation states, and it reports that miss
//! as the modelled not-found shape's complete answer — HTTP 404, the shape named in
//! `x-amzn-errortype` by its own name alone, the SAME shape in the body's `__type`, and every
//! member the model marks `@required` on it populated: the resource class's fixed sentence in
//! `message`, the identifier the request handed over in `resourceId`, and the class's AWS resource
//! type name in `resourceType`. A member's documented domain is reached only once that resource is
//! there, where the same value is still refused HTTP 400 `ValidationException` — a shape carrying
//! neither structured member.
//!
//! The sibling suites assert the two halves separately: `refused_opt_in_records_no_pending_action`
//! pins the status, the sentence and what a refused opt-in leaves in state, and
//! `error_type_header_form` pins the header's form over other operations. What no suite asserts is
//! the one answer a restJson1 client actually branches on for THIS operation — the header, the
//! body's shape name and all three required members of one response, read together — so that is
//! what this suite pins.
//!
//! The rows span what the rule generalises over: WHICH spelling `applyAction` carries (each action
//! the documentation lists, and spellings outside that list, including the one the Amazon RDS view
//! of the same surface uses), WHICH opt-in `optInType` asks for (every value the enum declares,
//! with the date `APPLY_ON` requires named in the documented form, named outside it, and omitted)
//! and WHICH absent identifier the request names (an id nothing was created under, an id spelled
//! as a name, an identifier of this service's other resource class, and one in another region).
//! The recorded case — an action outside the list, `IMMEDIATE`, against a cluster id nothing was
//! created under — is one of its rows.
//!
//! Every assertion goes through the real request path, so what it pins is the emulator's HTTP
//! behaviour rather than an internal helper.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The request plumbing, the `@httpLabel` percent-encoder, the body's shape-name reader and the
// independent oracle for the header's form already exist beside this suite: imported rather than
// copied, so there is one harness for the wire.
use crate::error_type_header_form::{
    answer, create_arn, emulator, error_code, label, shape_named_on_the_wire, ACCOUNT, REGION,
};

/// The error shape the model declares for a resource that cannot be located.
///
/// Source: `smithy_query(query="operation", operation="ApplyPendingMaintenanceAction")` lists
/// `ResourceNotFoundException` (httpError 404) among this operation's errors.
const NOT_FOUND_SHAPE: &str = "ResourceNotFoundException";

/// The error shape the model declares for a request this service will not take as written.
const VALIDATION_SHAPE: &str = "ValidationException";

/// The members the model marks `@required` on the not-found shape, all three of which a client
/// reads to learn WHICH resource was missing.
///
/// Source: `smithy_query(query="shape", shape="ResourceNotFoundException")` — `message`,
/// `resourceId` and `resourceType`.
const REQUIRED_NOT_FOUND_MEMBERS: [&str; 3] = ["message", "resourceId", "resourceType"];

/// The sentence a cluster lookup that finds nothing answers, spelled out here rather than read off
/// the crate so a change of wording fails this suite.
const CLUSTER_NOT_FOUND: &str = "Unable to find the cluster";

/// The AWS resource type name a cluster's refusals report in `resourceType`.
///
/// Source: `ResourceNotFoundException$resourceType` is "The type of the resource that could not be
/// found"; the class this operation looks an ARN up in is the elastic `Cluster`
/// (`smithy_query(query="operation", operation="GetCluster")` answers `cluster`).
const CLUSTER_TYPE: &str = "Cluster";

/// The maintenance actions a caller may ask to have applied.
///
/// Source: `ApplyPendingMaintenanceActionInput$applyAction` doc — "Valid actions are:
/// ENGINE_UPDATE ENGINE_UPGRADE SECURITY_UPDATE OS_UPDATE MASTER_USER_PASSWORD_UPDATE".
const DOCUMENTED_ACTIONS: [&str; 5] = [
    "ENGINE_UPDATE",
    "ENGINE_UPGRADE",
    "SECURITY_UPDATE",
    "OS_UPDATE",
    "MASTER_USER_PASSWORD_UPDATE",
];

/// Spellings the documented list does NOT carry, each well inside the modelled `InputString`
/// length (1..256) so the request itself is well formed and only its value is outside the domain.
const UNDOCUMENTED_ACTIONS: [&str; 4] = [
    // The spelling the Amazon RDS view of DocumentDB maintenance uses for the same surface.
    "system-update",
    // A documented action, lowercased.
    "engine_upgrade",
    // An action neither view documents.
    "CERTIFICATE_ROTATION",
    // A documented action with a leading space.
    " OS_UPDATE",
];

/// A date in the documented `applyOn` form.
///
/// Source: `ApplyPendingMaintenanceActionInput$applyOn` doc — "Format: yyyy/MM/dd
/// HH:mm-yyyy/MM/dd HH:mm".
const APPLY_ON_WINDOW: &str = "2028/05/09 01:30-2028/05/09 02:30";

/// Every opt-in the operation accepts and — for the one that requires a date of its own — that
/// date in the documented form, outside it, and omitted.
///
/// Source: `smithy_query(query="shape", shape="OptInType")` declares `IMMEDIATE`,
/// `NEXT_MAINTENANCE`, `APPLY_ON` and `UNDO_OPT_IN`.
fn opt_in_variants() -> Vec<(&'static str, Option<&'static str>)> {
    vec![
        ("IMMEDIATE", None),
        ("NEXT_MAINTENANCE", None),
        ("UNDO_OPT_IN", None),
        ("APPLY_ON", Some(APPLY_ON_WINDOW)),
        ("APPLY_ON", Some("every other Sunday")),
        ("APPLY_ON", None),
    ]
}

/// An `ApplyPendingMaintenanceAction` request body.
fn apply_body(resource_arn: &str, action: &str, opt_in_type: &str, apply_on: Option<&str>) -> Value {
    let mut body = json!({
        "resourceArn": resource_arn,
        "applyAction": action,
        "optInType": opt_in_type,
    });
    if let Some(date) = apply_on {
        body["applyOn"] = json!(date);
    }
    body
}

/// A well-formed ARN of `segment` kind in `region`, so a refusal of it can only be about the
/// resource it names.
fn arn_of(region: &str, segment: &str, id: &str) -> String {
    format!("arn:aws:docdb-elastic:{region}:{ACCOUNT}:{segment}/{id}")
}

/// Identifiers this store holds nothing under, differing in the form of the id, the resource class
/// the ARN names and the region it names.
fn absent_identifiers() -> Vec<(&'static str, String)> {
    vec![
        (
            "a cluster id nothing was created under",
            arn_of(REGION, "cluster", "00000000-0000-0000-0000-000000000000"),
        ),
        (
            "a cluster id spelled as a name",
            arn_of(REGION, "cluster", "never-created"),
        ),
        (
            "an identifier of this service's other resource class",
            arn_of(
                REGION,
                "cluster-snapshot",
                "33333333-4444-5555-6666-777777777777",
            ),
        ),
        (
            "a cluster id in another region",
            arn_of("ap-south-1", "cluster", "88888888-9999-aaaa-bbbb-cccccccccccc"),
        ),
    ]
}

/// Drive one opt-in and assert the complete wire answer of the cluster class's not-found refusal.
async fn assert_not_found_wire_answer(
    router: &MultiServiceRouter,
    case: &str,
    resource_arn: &str,
    body: Value,
) {
    let (status, error_type, response) = answer(router, "POST", "/pending-action", Some(body)).await;
    assert_eq!(
        status, 404,
        "case {case:?}: a request naming no cluster is the modelled not-found status 404, got \
         {status} with {response}"
    );
    // The header carries the shape's name and nothing else, and the body names the same shape.
    let named = shape_named_on_the_wire(case, &error_type);
    assert_eq!(
        named, NOT_FOUND_SHAPE,
        "case {case:?}: expected the shape {NOT_FOUND_SHAPE:?} on the wire, got {named:?}"
    );
    assert_eq!(
        error_code(&response),
        NOT_FOUND_SHAPE,
        "case {case:?}: the body must name {NOT_FOUND_SHAPE:?}, got {response}"
    );
    for member in REQUIRED_NOT_FOUND_MEMBERS {
        assert!(
            response.get(member).and_then(Value::as_str).is_some(),
            "case {case:?}: the required member {member:?} must be present, got {response}"
        );
    }
    assert_eq!(
        response.get("message").and_then(Value::as_str),
        Some(CLUSTER_NOT_FOUND),
        "case {case:?}: expected the fixed sentence of the cluster class, got {response}"
    );
    assert_eq!(
        response.get("resourceId").and_then(Value::as_str),
        Some(resource_arn),
        "case {case:?}: resourceId must be the identifier the request handed over, got {response}"
    );
    assert_eq!(
        response.get("resourceType").and_then(Value::as_str),
        Some(CLUSTER_TYPE),
        "case {case:?}: resourceType must be the class that was looked up, got {response}"
    );
}

#[tokio::test]
async fn an_opt_in_naming_no_cluster_answers_the_whole_not_found_shape_whatever_its_members_carry()
{
    let router = emulator();
    // A cluster DOES exist throughout, so every row names an identifier genuinely absent from a
    // store that is not empty.
    create_arn(&router, "wireanswerholds").await;

    for (which, absent) in absent_identifiers() {
        for action in DOCUMENTED_ACTIONS.iter().chain(UNDOCUMENTED_ACTIONS.iter()) {
            for (opt_in_type, apply_on) in opt_in_variants() {
                let case = format!(
                    "{which} / applyAction {action:?} / optInType {opt_in_type} / applyOn \
                     {apply_on:?}"
                );
                assert_not_found_wire_answer(
                    &router,
                    &case,
                    &absent,
                    apply_body(&absent, action, opt_in_type, apply_on),
                )
                .await;
            }
        }
    }
}

#[tokio::test]
async fn the_member_domains_are_still_judged_once_the_cluster_resolves() {
    // The other side of the rule, which is what makes the answers above an answer about the
    // resource rather than a value this service stopped judging: against a cluster that IS there
    // the same values are refused 400 ValidationException — a shape that names itself the same
    // way on the wire and carries neither structured member of the not-found shape.
    let router = emulator();
    let held = create_arn(&router, "wiredomainholds").await;

    let mut cases: Vec<(String, Value)> = Vec::new();
    for action in UNDOCUMENTED_ACTIONS {
        cases.push((
            format!("applyAction {action:?} outside the documented list"),
            apply_body(&held, action, "IMMEDIATE", None),
        ));
    }
    cases.push((
        "applyOn outside the documented format".to_string(),
        apply_body(
            &held,
            DOCUMENTED_ACTIONS[0],
            "APPLY_ON",
            Some("every other Sunday"),
        ),
    ));
    cases.push((
        "the date APPLY_ON requires, omitted".to_string(),
        apply_body(&held, DOCUMENTED_ACTIONS[0], "APPLY_ON", None),
    ));

    for (case, body) in cases {
        let (status, error_type, response) =
            answer(&router, "POST", "/pending-action", Some(body)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a member outside its documented domain is refused 400 once the \
             cluster resolves, got {status} with {response}"
        );
        let named = shape_named_on_the_wire(&case, &error_type);
        assert_eq!(
            named, VALIDATION_SHAPE,
            "case {case:?}: expected the shape {VALIDATION_SHAPE:?} on the wire, got {named:?}"
        );
        assert_eq!(
            error_code(&response),
            VALIDATION_SHAPE,
            "case {case:?}: the body must name {VALIDATION_SHAPE:?}, got {response}"
        );
        assert!(
            response.get("resourceId").is_none() && response.get("resourceType").is_none(),
            "case {case:?}: the validation shape declares neither structured member of the \
             not-found shape, got {response}"
        );
    }
}

#[tokio::test]
async fn an_opt_in_on_a_cluster_that_is_there_is_not_answered_the_not_found_shape() {
    // The scope of the rule: the not-found answer belongs to an ARN that resolves to nothing. A
    // documented action on a cluster this service DOES hold is answered about that cluster's
    // actions — never 404 — even though the emulator schedules none for a new cluster.
    let router = emulator();
    let held = create_arn(&router, "wirescopeholds").await;

    for action in DOCUMENTED_ACTIONS {
        let case = format!("applyAction {action:?} on a cluster that is there");
        let (status, _, response) = answer(
            &router,
            "POST",
            "/pending-action",
            Some(apply_body(&held, action, "NEXT_MAINTENANCE", None)),
        )
        .await;
        assert_ne!(
            status, 404,
            "case {case:?}: a cluster that resolves is never the not-found refusal, got {status} \
             with {response}"
        );
        assert_ne!(
            error_code(&response),
            NOT_FOUND_SHAPE,
            "case {case:?}: a cluster that resolves is never answered {NOT_FOUND_SHAPE:?}, got \
             {response}"
        );
    }

    // And the cluster is still readable through its own reader afterwards, so none of the refused
    // calls above removed it.
    let (status, _, response) =
        answer(&router, "GET", &format!("/cluster/{}", label(&held)), None).await;
    assert_eq!(
        status, 200,
        "the cluster must still be readable after the refused opt-ins, got {status} with \
         {response}"
    );
}
