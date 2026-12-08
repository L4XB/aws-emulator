// SPDX-License-Identifier: CC0-1.0

//! What the CLEANUP PHASE of a resumed update rollback does, and what the event that CLOSES
//! such a rollback says.
//!
//! RULE under test, in two halves:
//!
//! 1. **A rollback that reaches `UPDATE_ROLLBACK_COMPLETE_CLEANUP_IN_PROGRESS` removes the
//!    resources only the failed update's template declared — the stack no longer records them,
//!    so nothing of them may be left in the services that own them — and each removal is
//!    reported as that resource's own `DELETE_IN_PROGRESS` and then `DELETE_COMPLETE` event,
//!    recorded after the phase's own event and before the stack's terminal
//!    `UPDATE_ROLLBACK_COMPLETE`. The events of the whole resumption carry the
//!    `ClientRequestToken` the `ContinueUpdateRollback` call presented.**
//! 2. **The stack's terminal `UPDATE_ROLLBACK_COMPLETE` event carries the skipped-resources
//!    `ResourceStatusReason` exactly when CloudFormation ITSELF picked the resources the
//!    rollback skipped — the `ForceRollback` spelling, which "skips resources currently in the
//!    UPDATE_FAILED state... Use this instead of listing each resource individually in
//!    ResourcesToSkip" — and carries no reason at all when the caller named the resources to
//!    leave behind, or when the resumption put every resource back.**
//!
//! Why the two are one suite: both are what the LAST stage of a resumed rollback reports, and a
//! row driving one drives the other.
//!
//! Every row drives the emulator through its own wire: the stack operations over
//! CloudFormation's awsQuery endpoint, and the custom resources' providers answering with the
//! plain, unsigned HTTP `PUT` to the published `ResponseURL` a provider really makes.
//!
//! The rows differ along what the rule generalises over: HOW MANY resources only the failed
//! update declared (one, two) and whether their own create had failed or succeeded; how the
//! resumption disposes of the resource the rollback could not put back (named in
//! `ResourcesToSkip`, selected by `ForceRollback`, or put back after all); and whether the
//! resumption carried a `ClientRequestToken` at all.//!
//! Every wait is a poll for a CONDITION — a provider request published out of band, a status
//! the clock owes — under a generous deadline; nothing sleeps for a span and nothing asserts on
//! elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::provisioning::custom_resource::ProviderRequest;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_resource_providers::{awaited_request, emulator, provider_token, put_response};
use crate::harness::{call, create_stack, member, settled_stack_status, xml_blocks, xml_text, REGION};

/// The sentences this suite holds the service to, spelled out HERE rather than imported from
/// the crate, because each sentence IS the requirement: a reworded message must fail this suite
/// rather than travel into it from the implementation.
///
/// What CloudFormation reports on the stack's own `UPDATE_ROLLBACK_COMPLETE` event when the
/// rollback it closes skipped resources — all fixed text, no variable part.
const SKIPPED_RESOURCES_REASON: &str = "One or more resources were skipped during UpdateRollback. \
     These resources were not rolled back and may have drifted from the template. Run drift \
     detection (DetectStackDrift) to review their current state before your next update.";

/// The `ResourceStatusReason` of a resource the resumption was told to SKIP.
const SKIPPED_DURING_UPDATE_ROLLBACK: &str = "Resource skipped during UpdateRollback";

/// The `StackStatusReason` the event that opens an operation a CLIENT started carries.
const USER_INITIATED: &str = "User Initiated";

/// The logical id of the resource in force before the failed update — the one whose revert the
/// provider refuses, so the rollback fails and has to be resumed.
const KEEPER: &str = "Keeper";

/// The `PhysicalResourceId` its provider minted, carried on every later answer about it so no
/// answer is read as a replacement.
const MINTED: &str = "keeper-instance";

/// How long a condition is polled for before a row calls the stack stuck, and how often it is
/// looked at. The deadline is far longer than any span this service gives a transition, so a
/// loaded host cannot fail a row; what is asserted is the condition, never the time it took.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// One event row of the resumption, as a client reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Event {
    logical_id: String,
    resource_status: String,
    reason: Option<String>,
    client_request_token: Option<String>,
}

/// The template a row deploys: the custom resource in force, plus one declaration per logical
/// id in `added` — the resources only the failed update declares, each depending on the one
/// before it so the walk reaches them in a fixed order.
fn template(marker: &str, added: &[&str]) -> String {
    let mut resources = serde_json::Map::new();
    resources.insert(
        KEEPER.to_string(),
        json!({
            "Type": "Custom::Phase",
            "Properties": { "ServiceToken": provider_token(), "Marker": marker },
        }),
    );
    let mut previous = KEEPER.to_string();
    for logical_id in added {
        resources.insert(
            (*logical_id).to_string(),
            json!({
                "Type": "Custom::Phase",
                "DependsOn": previous,
                "Properties": { "ServiceToken": provider_token(), "Marker": marker },
            }),
        );
        previous = (*logical_id).to_string();
    }
    json!({ "Resources": Value::Object(resources) }).to_string()
}

/// The next provider request this stack is holding about `logical_id` that the row has not
/// answered yet, polled for because a stack operation publishes its request out of band.
async fn next_request(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    stack: &str,
    logical_id: &str,
    seen: &[String],
) -> (String, ProviderRequest) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        if let Some((stack_id, request, _)) = awaited_request(engine, stack, logical_id)
            .filter(|(_, request, _)| !seen.contains(&request.request_id))
        {
            return (stack_id, request);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no provider request arrived for {logical_id} of {stack:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// What a row answers one awaited provider request with: which resource it is about, which
/// `RequestType` it must have been sent under, and what the provider says about it.
struct Answer<'a> {
    logical_id: &'a str,
    request_type: &'a str,
    outcome: &'a str,
    reason: Option<&'a str>,
}

/// Poll the next request about `answer.logical_id` and answer it the way a provider does — the
/// plain, unsigned `PUT` to the `ResponseURL` that request published — asserting the
/// `RequestType` it was sent under.
///
/// The request's id is remembered in `seen`, so a later stage's request is never mistaken for
/// this one. The answer carries the id the request already names where it names one, so an
/// `Update` or a `Delete` is never read as a replacement, and a minted id for a `Create`.
async fn request_answered(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    stack: &str,
    seen: &mut Vec<String>,
    answer: Answer<'_>,
) {
    let logical_id = answer.logical_id;
    let (stack_id, request) = next_request(engine, case, stack, logical_id, seen).await;
    assert_eq!(
        request.request_type, answer.request_type,
        "case {case:?}: expected a {} request about {logical_id}, got {request:?}",
        answer.request_type
    );
    seen.push(request.request_id.clone());
    let physical = request
        .physical_resource_id
        .clone()
        .unwrap_or_else(|| format!("{MINTED}-{logical_id}"));
    let mut document = json!({ "Status": answer.outcome, "PhysicalResourceId": physical });
    if let Some(reason) = answer.reason {
        document["Reason"] = Value::String(reason.to_string());
    }
    let (code, body) = put_response(
        router,
        engine,
        &stack_id,
        logical_id,
        &request.request_id,
        &document,
    )
    .await;
    assert!(
        (200..300).contains(&code),
        "case {case:?}: expected the provider's answer about {logical_id} to be accepted, got \
         {code} {body}"
    );
}

/// Every event the stack recorded, OLDEST FIRST: `DescribeStackEvents` "returns all stack
/// related events for a specified stack in reverse chronological order", so the whole page is
/// read and then un-reversed.
async fn events(router: &MultiServiceRouter, case: &str, stack: &str) -> Vec<Event> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    let mut oldest_first: Vec<Event> = xml_blocks(&body, "member")
        .iter()
        .filter_map(|event| {
            Some(Event {
                logical_id: xml_text(event, "LogicalResourceId")?,
                resource_status: xml_text(event, "ResourceStatus")?,
                reason: xml_text(event, "ResourceStatusReason"),
                client_request_token: xml_text(event, "ClientRequestToken"),
            })
        })
        .collect();
    oldest_first.reverse();
    oldest_first
}

/// The events of the resumption: the ones carrying the token that call presented, or — for a
/// call that presented none — the ones recorded after `already`.
async fn resumption_events(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    token: Option<&str>,
    already: usize,
) -> Vec<Event> {
    let recorded = events(router, case, stack).await;
    match token {
        Some(token) => recorded
            .into_iter()
            .filter(|event| event.client_request_token.as_deref() == Some(token))
            .collect(),
        None => recorded.into_iter().skip(already).collect(),
    }
}

/// Drive one row up to the stack resting in `UPDATE_ROLLBACK_FAILED`: the create, then an
/// update that declares `added` beside the resource in force and fails, then the rollback that
/// failure owes, which the provider refuses to carry out.
///
/// `failing` names the added resources whose own `Create` the provider refuses; the rest it
/// answers, so a row can mix a resource the failed update really created with one it did not.
async fn parked_in_update_rollback_failed(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    stack: &str,
    added: &[&str],
    failing: &[&str],
    seen: &mut Vec<String>,
) {
    let (code, created) = create_stack(router, stack, &template("v1", &[]), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to be accepted, got {code} {created}"
    );
    request_answered(
        router,
        engine,
        case,
        stack,
        seen,
        Answer {
            logical_id: KEEPER,
            request_type: "Create",
            outcome: "SUCCESS",
            reason: None,
        },
    )
    .await;
    let settled = settled_stack_status(case, router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the answered create to complete, got {settled:?}"
    );

    // The update changes the resource in force and ADDS the ones only it declares. The change
    // goes through; the added resources this row names fail, which is what fails the update.
    let (code, updated) = call(
        router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", &template("v2", added)),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected UpdateStack to be accepted, got {code} {updated}"
    );
    request_answered(
        router,
        engine,
        case,
        stack,
        seen,
        Answer {
            logical_id: KEEPER,
            request_type: "Update",
            outcome: "SUCCESS",
            reason: None,
        },
    )
    .await;
    for logical_id in added {
        let fails = failing.contains(logical_id);
        request_answered(
            router,
            engine,
            case,
            stack,
            seen,
            Answer {
                logical_id,
                request_type: "Create",
                outcome: if fails { "FAILED" } else { "SUCCESS" },
                reason: fails.then_some("the provider refused the create"),
            },
        )
        .await;
    }

    // The failed update owes a rollback, which asks the provider for the previous declaration
    // of the resource in force — and THAT is the request this row refuses, so the rollback
    // cannot be carried through and the stack rests in the one status a rollback is resumed
    // from.
    request_answered(
        router,
        engine,
        case,
        stack,
        seen,
        Answer {
            logical_id: KEEPER,
            request_type: "Update",
            outcome: "FAILED",
            reason: Some("the provider refused to put it back"),
        },
    )
    .await;
    let settled = settled_stack_status(case, router, REGION, stack).await;
    assert_eq!(
        settled,
        status::UPDATE_ROLLBACK_FAILED,
        "case {case:?}: expected the refused rollback to rest in {}, got {settled:?}",
        status::UPDATE_ROLLBACK_FAILED
    );
}

/// The index of the first event matching a predicate, named in the failure.
fn position(case: &str, rows: &[Event], what: &str, matching: impl Fn(&Event) -> bool) -> usize {
    rows.iter().position(matching).unwrap_or_else(|| {
        panic!("case {case:?}: expected the resumption to record {what}, got {rows:?}")
    })
}

/// One row of the cleanup table.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The logical ids only the failed update's template declares, in declaration order.
    added: &'static [&'static str],
    /// Which of them the provider refused to create, so the row spans both a resource the
    /// failed update really made and one it did not.
    failing: &'static [&'static str],
    /// The members the resumption carries besides `StackName`.
    resumption: &'static [(&'static str, &'static str)],
    /// The `ClientRequestToken` the resumption presents, where the row presents one.
    token: Option<&'static str>,
}

const CLEANUP_ROWS: &[Row] = &[
    Row {
        case: "one resource the failed update added, whose own create failed",
        stack: "cleanup-one-failed",
        added: &[BREAKER],
        failing: &[BREAKER],
        resumption: &[("ResourcesToSkip.member.1", KEEPER)],
        token: Some("continue-one-failed"),
    },
    Row {
        case: "two resources the failed update added, one created and one not",
        stack: "cleanup-two-mixed",
        added: &["Extra", BREAKER],
        failing: &[BREAKER],
        resumption: &[("ForceRollback", "true")],
        token: None,
    },
];

/// Half 1 of the rule: the resumption's cleanup phase takes down what only the failed update
/// declared, reports each removal as that resource's own two events between the phase and the
/// stack's terminal status, and stamps the whole resumption with the call's token.
#[tokio::test]
async fn the_cleanup_phase_removes_what_only_the_failed_update_declared() {
    for row in CLEANUP_ROWS {
        let case = row.case;
        let (router, engine) = emulator(case).await;
        let mut seen: Vec<String> = Vec::new();
        parked_in_update_rollback_failed(
            &router, &engine, case, row.stack, row.added, row.failing, &mut seen,
        )
        .await;
        let before = events(&router, case, row.stack).await.len();

        let mut members = vec![member("StackName", row.stack)];
        for (key, value) in row.resumption {
            members.push(member(key, value));
        }
        if let Some(token) = row.token {
            members.push(member("ClientRequestToken", token));
        }
        let (code, resumed) = call(&router, "ContinueUpdateRollback", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the resumption to be served, got {code} {resumed}"
        );

        // The cleanup takes the added resources down through the providers that own them: each
        // is asked to DELETE the resource, and the answer is what carries the removal through.
        for logical_id in row.added {
            request_answered(
                &router,
                &engine,
                case,
                row.stack,
                &mut seen,
                Answer {
                    logical_id,
                    request_type: "Delete",
                    outcome: "SUCCESS",
                    reason: None,
                },
            )
            .await;
        }

        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the resumption to reach {}, got {settled:?}",
            status::UPDATE_ROLLBACK_COMPLETE
        );

        let rows = resumption_events(&router, case, row.stack, row.token, before).await;
        // The resumption opens as the client's own operation, and the skipped resource reports
        // the completion it reached without being put back.
        let opened = position(case, &rows, "its opening event", |event| {
            event.logical_id == row.stack
                && event.resource_status == status::UPDATE_ROLLBACK_IN_PROGRESS
                && event.reason.as_deref() == Some(USER_INITIATED)
        });
        let phase = position(case, &rows, "the cleanup phase's own event", |event| {
            event.logical_id == row.stack
                && event.resource_status == status::UPDATE_ROLLBACK_COMPLETE_CLEANUP_IN_PROGRESS
        });
        let terminal = position(case, &rows, "its terminal event", |event| {
            event.logical_id == row.stack
                && event.resource_status == status::UPDATE_ROLLBACK_COMPLETE
        });
        assert!(
            opened < phase && phase < terminal,
            "case {case:?}: expected the cleanup phase between the resumption's opening and its \
             completion, got {rows:?}"
        );
        // ...and each resource only the failed update declared is REMOVED inside that phase:
        // the event that opens the removal, then the one that completes it, both after the
        // phase and before the stack's terminal status.
        for logical_id in row.added {
            let opening = position(
                case,
                &rows,
                &format!("{logical_id}'s {}", resource_status::DELETE_IN_PROGRESS),
                |event| {
                    event.logical_id == *logical_id
                        && event.resource_status == resource_status::DELETE_IN_PROGRESS
                },
            );
            let removed = position(
                case,
                &rows,
                &format!("{logical_id}'s {}", resource_status::DELETE_COMPLETE),
                |event| {
                    event.logical_id == *logical_id
                        && event.resource_status == resource_status::DELETE_COMPLETE
                },
            );
            assert!(
                phase < opening && opening < removed && removed < terminal,
                "case {case:?}: expected {logical_id} to be removed inside the cleanup phase, \
                 got {rows:?}"
            );
        }
        // Every event of the resumption carries the token the call presented.
        if let Some(token) = row.token {
            let tokens: Vec<Option<String>> = rows
                .iter()
                .map(|event| event.client_request_token.clone())
                .collect();
            assert!(
                tokens.iter().all(|carried| carried.as_deref() == Some(token)),
                "case {case:?}: expected every event of the resumption to carry {token:?}, got \
                 {tokens:?}"
            );
        }
        // ...and the resources only the failed update declared are gone from the stack's own
        // record: the rollback put the stack back to the shape it had before that update.
        let (code, described) = call(
            &router,
            "DescribeStackResources",
            &[member("StackName", row.stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStackResources must answer 200, got {code} {described}"
        );
        let reported: Vec<String> = xml_blocks(&described, "member")
            .iter()
            .filter_map(|block| xml_text(block, "LogicalResourceId"))
            .collect();
        for logical_id in row.added {
            assert!(
                !reported.contains(&(*logical_id).to_string()),
                "case {case:?}: expected the rolled-back stack to record none of {:?}, got \
                 {reported:?}",
                row.added
            );
        }
    }
}

/// The logical id of the resource only the failed update declares in the rows below: its own
/// create is what fails that update, and the cleanup of each resumption takes it down.
const BREAKER: &str = "Breaker";

/// One row of the completion-reason table: how the resumption disposes of the resource the
/// rollback could not put back, and what the event that completes it then states.
struct Completion {
    case: &'static str,
    stack: &'static str,
    /// The members the resumption carries besides `StackName`.
    resumption: &'static [(&'static str, &'static str)],
    /// Whether the resumption has to ask the provider for the previous declaration again:
    /// true where it skips nothing.
    asks_again: bool,
    /// Whether the event that completes the rollback states what it left behind.
    states_the_skip: bool,
}

const COMPLETION_ROWS: &[Completion] = &[
    Completion {
        case: "ForceRollback leaves the selection to CloudFormation",
        stack: "completion-forced",
        resumption: &[("ForceRollback", "true")],
        asks_again: false,
        states_the_skip: true,
    },
    Completion {
        case: "the caller names the resource to skip itself",
        stack: "completion-skipped",
        resumption: &[("ResourcesToSkip.member.1", KEEPER)],
        asks_again: false,
        states_the_skip: false,
    },
    Completion {
        case: "the resumption skips nothing and the provider puts the resource back",
        stack: "completion-complete",
        resumption: &[],
        asks_again: true,
        states_the_skip: false,
    },
];

/// Half 2 of the rule: the event that completes a rollback CloudFormation was told to force
/// past what it could not put back states exactly what that left behind, while a rollback whose
/// caller named the resources itself, and one carried through in full, state nothing.
#[tokio::test]
async fn the_completion_states_the_skipped_resources_reason_only_for_a_forced_rollback() {
    for row in COMPLETION_ROWS {
        let case = row.case;
        let (router, engine) = emulator(case).await;
        let mut seen: Vec<String> = Vec::new();
        parked_in_update_rollback_failed(
            &router,
            &engine,
            case,
            row.stack,
            &[BREAKER],
            &[BREAKER],
            &mut seen,
        )
        .await;
        let before = events(&router, case, row.stack).await.len();

        let mut members = vec![member("StackName", row.stack)];
        for (key, value) in row.resumption {
            members.push(member(key, value));
        }
        let (code, resumed) = call(&router, "ContinueUpdateRollback", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the resumption to be served, got {code} {resumed}"
        );
        if row.asks_again {
            // A resumption that skips nothing still owes the previous declaration, so the
            // provider is asked for it again — and this row answers that it was put back.
            request_answered(
                &router,
                &engine,
                case,
                row.stack,
                &mut seen,
                Answer {
                    logical_id: KEEPER,
                    request_type: "Update",
                    outcome: "SUCCESS",
                    reason: None,
                },
            )
            .await;
        }
        // Either way the cleanup takes down the resource only the failed update declared,
        // which its provider is asked to delete.
        request_answered(
            &router,
            &engine,
            case,
            row.stack,
            &mut seen,
            Answer {
                logical_id: BREAKER,
                request_type: "Delete",
                outcome: "SUCCESS",
                reason: None,
            },
        )
        .await;
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the resumption to reach {}, got {settled:?}",
            status::UPDATE_ROLLBACK_COMPLETE
        );

        let rows = resumption_events(&router, case, row.stack, None, before).await;
        let terminal = rows
            .iter()
            .rfind(|event| event.logical_id == row.stack)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the resumption to record the stack's own events, \
                     got {rows:?}"
                )
            });
        assert_eq!(
            terminal.resource_status,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the stack's last event to be {}, got {terminal:?}",
            status::UPDATE_ROLLBACK_COMPLETE
        );
        let expected = row
            .states_the_skip
            .then(|| SKIPPED_RESOURCES_REASON.to_string());
        assert_eq!(
            terminal.reason, expected,
            "case {case:?}: expected the completion to read {expected:?}, got {terminal:?}"
        );
        // ...and a resource that WAS skipped says so on its own event, which is what the
        // stack-level sentence is the summary of.
        let skipped = rows.iter().find(|event| {
            event.logical_id == KEEPER
                && event.reason.as_deref() == Some(SKIPPED_DURING_UPDATE_ROLLBACK)
        });
        assert_eq!(
            skipped.is_some(),
            !row.asks_again,
            "case {case:?}: expected a skipped resource's own event exactly where one was \
             skipped, got {rows:?}"
        );
    }
}
