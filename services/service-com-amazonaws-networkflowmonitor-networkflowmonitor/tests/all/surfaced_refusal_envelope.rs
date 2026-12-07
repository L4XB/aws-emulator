// SPDX-License-Identifier: CC0-1.0

//! How this service closes the refusals it does NOT decide itself.
//!
//! THE RULE UNDER TEST: three conditions of this service are decided by the plane behind its
//! front door rather than by the front door that answers — the MONITOR a request addresses by
//! name, the SCOPE a create's body refers to, and the SCOPE ARN a scope-resource request
//! addresses — and the answer a client reads for one of them is that call's own: the
//! condition's sentence, then the envelope the call is reported inside. That envelope's labels
//! are fixed text (`" (Service: "`, `", Status Code: "`, `", Request ID: "`, `") (SDK Attempt
//! Count: "`), the service it names is this API's `sdkId`
//! (`smithy_query(query="service_info")`: `NetworkFlowMonitor`), the status it states is the
//! status THIS answer carries (the `@httpError` of the class the condition is refused under,
//! `smithy_query(query="shape",shape="ResourceNotFoundException,ValidationException,
//! AccessDeniedException")`: 404, 400, 403), the request id is the id THIS answer names its
//! request by — the one its own header carries, fresh per call — and the attempt count is 1,
//! a refusal of the caller's own input not being retried.
//!
//! Every OTHER refusal of this service closes at its sentence: the front door decided it, so
//! there is no surfaced call to report. The second suite pins that half, so the rule is a rule
//! about which conditions are surfaced and not a trailer appended to everything.
//!
//! The rows span what the rule generalises over: the condition, the modelled class and status
//! it is refused under, EVERY operation that reports that condition (both monitor kinds'
//! readers, deletes and updates, both creates that take a scope reference, and all three
//! scope-resource operations), the HTTP method, the Region the request is signed for (which
//! the sentence's own ARN is built from) and the form of the identifier that cannot be one.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::harness::{
    answered_call, client_token, extra_region, targets, Answer, Emulator, ACCOUNT_ID, REGION,
    SIGNING_NAME,
};

/// The ARN resource type of a monitor, and of a PERFORMANCE monitor
/// (`state::MONITOR_RESOURCE`, `state::PERFORMANCE_MONITOR_RESOURCE`).
const MONITOR_RESOURCE: &str = "monitor";
const PERFORMANCE_MONITOR_RESOURCE: &str = "performance-monitor";

/// How a monitor of either kind is reported missing: the fixed prefix, the ARN the monitor
/// would carry, and the fixed close.
fn monitor_absent(region: &str, resource_type: &str, name: &str) -> String {
    format!("Monitor [arn:aws:{SIGNING_NAME}:{region}:{ACCOUNT_ID}:{resource_type}/{name}] doesn't exist")
}

/// The sentence a create is refused with when the scope its body refers to resolves to
/// nothing.
const SCOPE_REFERENCE_DENIED: &str = "scope supplied doesn't exist";

/// The sentence a scope-resource request is refused with when the identifier it addresses the
/// scope by could be no ARN this service ever minted.
const SCOPE_ARN_NOT_VALID: &str = "The provided Scope ARN is not valid";

/// A `PerformanceMonitorTarget` for the `index`-th VPC: the one target type the model
/// declares, and an `identifier` inside its 20..128 length
/// (`smithy_query(query="shape",shape="PerformanceMonitorTarget")`).
fn vpc_target(index: usize) -> Value {
    json!({
        "type": "AWS::EC2::VPC",
        "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-{index:017x}"),
    })
}

/// A `scopeArn` of the form this service mints, naming a scope no store of this suite holds.
fn absent_scope_arn(scope_id: &str) -> String {
    format!("arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:scope/{scope_id}")
}

/// Assert `answer` is the surfaced refusal the rule prescribes, and report the id it names its
/// request by so a caller can compare two refusals' ids.
///
/// The id is read out of the HEADER and then required to be the one the MESSAGE states, so the
/// two halves of one answer cannot name different calls.
fn assert_surfaced(case: &str, answer: &Answer, status: u16, class: &str, sentence: &str) -> String {
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected HTTP {status}, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        class,
        "case {case:?}: expected the class {class:?}, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    assert!(
        ::service_common::query_error_envelope::is_request_id(&answer.request_id),
        "case {case:?}: the answer must name its request in the header AWS reports it in, got \
         {:?}",
        answer.request_id
    );
    let expected = format!("{sentence}{}", answered_call(status, &answer.request_id));
    assert_eq!(
        answer.text("message"),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.text("message")
    );
    answer.request_id.clone()
}

/// One row of the table: the call that is refused, and the answer the rule requires of it.
struct SurfacedRow {
    /// What this row varies, named in every assertion.
    case: String,
    status: u16,
    /// The error class the model declares for this condition, as the protocol renders it.
    class: &'static str,
    sentence: String,
    answer: Answer,
}

/// THE RULE: every operation that reports one of the three surfaced conditions answers the
/// condition's sentence closed by the envelope of the call that decided it.
#[tokio::test]
async fn every_surfaced_refusal_closes_with_the_call_that_decided_it() {
    let emulator = Emulator::new();
    // A live scope and a live monitor, so a refusal below is about the identifier the row
    // names rather than about an empty store.
    let live_scope = emulator.scope_for_monitors().await;
    let held = emulator
        .create_monitor(json!({
            "monitorName": "surfaced-probe-held",
            "scopeArn": live_scope,
            "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-held" }],
            "clientToken": client_token(51),
        }))
        .await;
    assert_eq!(
        held.status, 200,
        "the held monitor must be created: got {} with body {}",
        held.status, held.body
    );

    // Identifiers of the modelled form that no store of this suite holds.
    let absent = "surfaced-probe-absent";
    let absent_scope = absent_scope_arn("00000000-0000-4000-8000-0000000000ff");
    let monitor_body = |name: &str, scope: &str| {
        json!({
            "monitorName": name,
            "scopeArn": scope,
            "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-row" }],
        })
    };

    let mut rows: Vec<SurfacedRow> = vec![
        SurfacedRow {
            case: "GetMonitor on a name the store holds nothing under".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: monitor_absent(REGION, MONITOR_RESOURCE, absent),
            answer: emulator.get_monitor(absent).await,
        },
        SurfacedRow {
            case: "DeleteMonitor on that same name".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: monitor_absent(REGION, MONITOR_RESOURCE, absent),
            answer: emulator.delete_monitor(absent).await,
        },
        SurfacedRow {
            case: "UpdateMonitor on that same name".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: monitor_absent(REGION, MONITOR_RESOURCE, absent),
            answer: emulator
                .update_monitor(absent, json!({ "clientToken": client_token(52) }))
                .await,
        },
        SurfacedRow {
            case: "GetPerformanceMonitor on a name the store holds nothing under".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: monitor_absent(REGION, PERFORMANCE_MONITOR_RESOURCE, absent),
            answer: emulator.get_performance_monitor(absent).await,
        },
        SurfacedRow {
            case: "DeletePerformanceMonitor on that same name".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: monitor_absent(REGION, PERFORMANCE_MONITOR_RESOURCE, absent),
            answer: emulator.delete_performance_monitor(absent).await,
        },
        SurfacedRow {
            case: "UpdatePerformanceMonitor on that same name".to_string(),
            status: 404,
            class: "ResourceNotFoundException",
            sentence: monitor_absent(REGION, PERFORMANCE_MONITOR_RESOURCE, absent),
            answer: emulator
                .update_performance_monitor(absent, json!({ "targetsToAdd": [vpc_target(1)] }))
                .await,
        },
        SurfacedRow {
            case: "CreateMonitor naming a scope nothing resolves".to_string(),
            status: 403,
            class: "AccessDeniedException",
            sentence: SCOPE_REFERENCE_DENIED.to_string(),
            answer: emulator
                .create_monitor(monitor_body("surfaced-unparented", &absent_scope))
                .await,
        },
        SurfacedRow {
            case: "CreatePerformanceMonitor naming a scope nothing resolves".to_string(),
            status: 403,
            class: "AccessDeniedException",
            sentence: SCOPE_REFERENCE_DENIED.to_string(),
            answer: emulator
                .create_performance_monitor(json!({
                    "monitorName": "surfaced-unparented-perf",
                    "targets": [vpc_target(2)],
                    "scopeArn": absent_scope,
                }))
                .await,
        },
    ];

    // The scope-resource operations, over two identifiers that could be no scope ARN this
    // service ever minted — the catalog of malformed forms the wire suite spans that class
    // with, so one table of forms serves both suites.
    for (fault, scope_id) in crate::wire_status_and_error_classes::MALFORMED_SCOPE_IDS
        .iter()
        .take(2)
    {
        rows.extend([
            SurfacedRow {
                case: format!("GetScope / {fault}"),
                status: 400,
                class: "ValidationException",
                sentence: SCOPE_ARN_NOT_VALID.to_string(),
                answer: emulator.get_scope(scope_id).await,
            },
            SurfacedRow {
                case: format!("DeleteScope / {fault}"),
                status: 400,
                class: "ValidationException",
                sentence: SCOPE_ARN_NOT_VALID.to_string(),
                answer: emulator.delete_scope(scope_id).await,
            },
            SurfacedRow {
                case: format!("UpdateScope / {fault}"),
                status: 400,
                class: "ValidationException",
                sentence: SCOPE_ARN_NOT_VALID.to_string(),
                answer: emulator.update_scope(scope_id, json!({})).await,
            },
        ]);
    }

    // The same conditions under a request signed for ANOTHER Region: the sentence's ARN is
    // built from the Region the request was signed for, and the envelope is unchanged by it.
    let elsewhere = extra_region(5);
    let abroad = Emulator::new_in(elsewhere);
    rows.push(SurfacedRow {
        case: format!("GetMonitor signed for {elsewhere}"),
        status: 404,
        class: "ResourceNotFoundException",
        sentence: monitor_absent(elsewhere, MONITOR_RESOURCE, absent),
        answer: abroad.get_monitor(absent).await,
    });
    rows.push(SurfacedRow {
        case: format!("GetScope signed for {elsewhere}"),
        status: 400,
        class: "ValidationException",
        sentence: SCOPE_ARN_NOT_VALID.to_string(),
        answer: abroad.get_scope("not-a-scope-identifier").await,
    });

    let mut statuses: BTreeSet<u16> = BTreeSet::new();
    let mut ids: Vec<String> = Vec::new();
    for row in &rows {
        ids.push(assert_surfaced(
            &row.case,
            &row.answer,
            row.status,
            row.class,
            &row.sentence,
        ));
        statuses.insert(row.status);
    }

    // The three statuses the three surfaced conditions are modelled under, so the table is
    // not one class repeated.
    assert_eq!(
        statuses,
        BTreeSet::from([400u16, 403, 404]),
        "the rows must span the statuses the surfaced conditions are refused under, got \
         {statuses:?}"
    );
    // Per REFUSAL, not per condition: no two of the answers above named one call.
    let distinct: BTreeSet<&String> = ids.iter().collect();
    assert_eq!(
        distinct.len(),
        ids.len(),
        "each refusal names its own call, got {ids:?}"
    );
}

/// THE RULE's variable part, isolated: two refusals of ONE condition differ in the request id
/// and in nothing else, and that id is the one each answer's own header carries.
///
/// The rows differ along the condition (and so along the class and the status), so the
/// invariant is pinned for each of the three surfaced conditions rather than for one of them.
#[tokio::test]
async fn two_refusals_of_one_condition_differ_only_in_the_id() {
    let emulator = Emulator::new();
    let absent = "surfaced-repeat-probe";
    let absent_scope = absent_scope_arn("00000000-0000-4000-8000-0000000000fe");

    // (case, the status, the class, the sentence) for a condition refused twice below.
    let conditions: [(&str, u16, &str, String); 3] = [
        (
            "a monitor the store holds nothing under",
            404,
            "ResourceNotFoundException",
            monitor_absent(REGION, MONITOR_RESOURCE, absent),
        ),
        (
            "a create naming a scope nothing resolves",
            403,
            "AccessDeniedException",
            SCOPE_REFERENCE_DENIED.to_string(),
        ),
        (
            "a scope addressed by an identifier that could be no ARN",
            400,
            "ValidationException",
            SCOPE_ARN_NOT_VALID.to_string(),
        ),
    ];

    for (case, status, class, sentence) in conditions {
        let mut ids: Vec<String> = Vec::new();
        for attempt in 0..3 {
            let row_case = format!("{case} / attempt {attempt}");
            let answer = match status {
                404 => emulator.get_monitor(absent).await,
                403 => {
                    emulator
                        .create_monitor(json!({
                            "monitorName": format!("surfaced-repeat-{attempt}"),
                            "scopeArn": absent_scope,
                            "localResources": [
                                { "type": "AWS::EC2::VPC", "identifier": "vpc-repeat" }
                            ],
                        }))
                        .await
                }
                _ => emulator.get_scope("not-a-scope-identifier").await,
            };
            ids.push(assert_surfaced(
                &row_case, &answer, status, class, &sentence,
            ));
        }
        let distinct: BTreeSet<&String> = ids.iter().collect();
        assert_eq!(
            distinct.len(),
            ids.len(),
            "case {case:?}: three refusals of one condition are three calls, so each names its \
             own, got {ids:?}"
        );
    }
}

/// One row of the table below: a call the FRONT DOOR itself refuses, and the sentence its
/// whole message must be.
struct FrontDoorRow {
    /// What this row varies, named in every assertion.
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    status: u16,
    sentence: String,
}

/// THE OTHER HALF: a refusal the front door decides itself closes at its sentence, so nothing
/// follows it — there is no surfaced call to report.
///
/// The rows span the layer that refuses (a handler of this service and the request boundary),
/// the class and status (400, 402, 404, 409), the plane (the scope control plane, the listings,
/// the query interface) and both kinds of sentence: one built from the request and one wholly
/// fixed.
#[tokio::test]
async fn a_refusal_the_front_door_decides_closes_at_its_sentence() {
    let emulator = Emulator::new();
    let live_scope = emulator.scope_for_monitors().await;
    let held = "front-door-held";
    let created = emulator
        .create_monitor(json!({
            "monitorName": held,
            "scopeArn": live_scope,
            "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-front" }],
            "clientToken": client_token(61),
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "the held monitor must be created: got {} with body {}",
        created.status, created.body
    );

    // A well-formed `scopeId` the store holds no scope under: the scope control plane's own
    // not-found, which the front door answers out of its own directory.
    let unheld_scope = "00000000-0000-4000-8000-0000000000fd";
    let rows: Vec<FrontDoorRow> = vec![
        FrontDoorRow {
            case: "GetScope on a well-formed id the store holds nothing under",
            method: "GET",
            uri: format!("/scopes/{unheld_scope}"),
            body: None,
            status: 404,
            sentence: format!(
                "There's no scope with ARN: \
                 [arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:scope/{unheld_scope}]"
            ),
        },
        FrontDoorRow {
            case: "a workload-insights start under a scope nothing resolves",
            method: "POST",
            uri: format!("/workloadInsights/{unheld_scope}/topContributorsQueries"),
            body: Some(json!({
                "startTime": "2026-01-01T00:00:00Z",
                "endTime": "2026-01-01T01:00:00Z",
                "metricName": "TIMEOUTS",
                "destinationCategory": "INTRA_AZ",
            })),
            status: 400,
            sentence: "Specified scope does not exist.".to_string(),
        },
        FrontDoorRow {
            case: "a workload-insights results read whose scopeId could be no identifier",
            method: "GET",
            uri: "/workloadInsights/not-a-scope-identifier/topContributorsQueries/\
                  00000000-0000-4000-9000-000000000001/results"
                .to_string(),
            body: None,
            status: 400,
            sentence: crate::wire_status_and_error_classes::SCOPE_ID_NOT_VALID.to_string(),
        },
        FrontDoorRow {
            case: "a listing resuming from a cursor this service never issued",
            method: "GET",
            uri: "/monitors?nextToken=zzzz".to_string(),
            body: None,
            status: 400,
            sentence: "NextToken provided isn't valid.".to_string(),
        },
        FrontDoorRow {
            case: "a page size past the declared maximum, raised at the request boundary",
            method: "GET",
            uri: "/monitors?maxResults=26".to_string(),
            body: None,
            status: 400,
            sentence: "1 validation error detected: Value '26' at 'maxResults' failed to \
                       satisfy constraint: Member must have value less than or equal to 25"
                .to_string(),
        },
        FrontDoorRow {
            case: "a second scope slot in the Region",
            method: "POST",
            uri: "/scopes".to_string(),
            body: Some(json!({
                "targets": targets(&[("123456789012", "us-east-1")]),
                "clientToken": client_token(62),
            })),
            status: 402,
            // `state::SCOPE_QUOTA` is one scope per account and Region.
            sentence: format!(
                "Maximum limit of [1] for resource [scope] exceeded for account [{ACCOUNT_ID}]."
            ),
        },
        FrontDoorRow {
            case: "a monitor name the store already holds",
            method: "POST",
            uri: "/monitors".to_string(),
            body: Some(json!({
                "monitorName": held,
                "scopeArn": live_scope,
                "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-front" }],
            })),
            status: 409,
            sentence: "Cannot create a monitor which already exists".to_string(),
        },
    ];

    let mut statuses: BTreeSet<u16> = BTreeSet::new();
    for row in &rows {
        let answer = emulator.call(row.method, &row.uri, row.body.clone()).await;
        assert_eq!(
            answer.status, row.status,
            "case {:?}: expected HTTP {}, got {} with body {}",
            row.case, row.status, answer.status, answer.body
        );
        assert_eq!(
            answer.text("message"),
            row.sentence,
            "case {:?}: expected the sentence alone, got {:?}",
            row.case,
            answer.text("message")
        );
        // Two refusals of such a condition carry ONE body, the id travelling in the header
        // alone — which is only true because no surfaced call is reported in the words.
        let again = emulator.call(row.method, &row.uri, row.body.clone()).await;
        assert_eq!(
            again.body, answer.body,
            "case {:?}: one condition carries one body, got {} then {}",
            row.case, answer.body, again.body
        );
        assert_ne!(
            again.request_id, answer.request_id,
            "case {:?}: each refusal names its own call, got {:?} twice",
            row.case, answer.request_id
        );
        statuses.insert(answer.status);
    }
    assert_eq!(
        statuses,
        BTreeSet::from([400u16, 402, 404, 409]),
        "the rows must span the statuses the front door refuses a client with, got {statuses:?}"
    );
}
