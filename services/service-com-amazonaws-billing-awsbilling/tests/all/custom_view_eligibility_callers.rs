// SPDX-License-Identifier: CC0-1.0

//! Which refusal each operation that asks whether a `CUSTOM` billing view is
//! stored under an ARN answers when none is, end to end over the awsJson1_0
//! wire.
//!
//! RULE: the eligibility question those operations share answers only whether the
//! ARN names a stored `CUSTOM` view — never whether the ARN resolves — so WHICH
//! refusal a negative answer earns belongs to the operation that asked, and the
//! askers fall in two classes. An operation whose contract is to EDIT or to END
//! the life of the view, or to read the resource-based policy attached to it,
//! asks that question BEFORE existence, so an own-account ARN naming a view of a
//! type the service manages and one naming nothing at all draw the SAME refusal
//! and cannot be told apart. The writer that narrows a view's source-view
//! association resolves the view's record FIRST — the order the other end of that
//! association takes — so the same two inputs draw two different refusals there:
//! the modeled `ResourceNotFoundException` (404) for the ARN no view of the plane
//! answers to, and its own 400 `ValidationException` for a view whose composition
//! is the service's.
//!
//! Sources (the model, not a recording): `smithy_query(query="operation",
//! operation="UpdateBillingView,DeleteBillingView,GetResourcePolicy,DisassociateSourceViews")`
//! — `DeleteBillingView` declares no `ResourceNotFoundException` at all, so its
//! absent ARN can only be the `ValidationException`, while
//! `DisassociateSourceViews` does declare it ("The specified ARN in the request
//! doesn't exist.") and resolves exactly one ARN, the view it acts on. The ARN
//! forms below come from those operations' `arn`/`resourceArn` patterns and the
//! view types from `smithy_query(query="shape", shape="BillingViewType")`.
//!
//! The rows cross all four callers with both input classes — five shapes of an
//! ARN nothing is stored under and every `BillingViewType` the service manages —
//! so no answer here is keyed to one request.
//!
//! The harness (`call`, `emulator_with_engine`, `plant_view`, …) is the one
//! `billing_views.rs` owns.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{
    call, emulator_with_engine, error_code, plant_source_views, plant_view, ACCOUNT_ID, PRIMARY_ARN,
};
use crate::rejection_fidelity::message;
// ONE sentence for an unresolvable billing-view ARN, asserted from the one place
// the suites that refuse such an ARN keep it.
use crate::unresolvable_billing_view_arn::expected_message as unresolved_sentence;

/// The `resourceType` every billing-view not-found payload of this service
/// reports (`state::BILLING_VIEW_RESOURCE_TYPE`).
const BILLING_VIEW_RESOURCE_TYPE: &str = "billingview";

/// The members a modeled `ResourceNotFoundException` reports and a refusal about
/// the KIND of a view must not: they say the ARN resolved to nothing.
const NOT_FOUND_MEMBERS: [&str; 2] = ["resourceId", "resourceType"];

/// What one refusal must carry over the wire.
struct Refusal {
    status: u16,
    code: &'static str,
    message: String,
    /// Whether the payload reports the refused ARN as a resource that resolved to
    /// nothing, which only the modeled not-found does.
    reports_the_resource: bool,
}

/// The modeled `ResourceNotFoundException` (404), whose payload names the ARN it
/// resolved to nothing and its resource type.
fn not_found(message: String) -> Refusal {
    Refusal {
        status: 404,
        code: "ResourceNotFoundException",
        message,
        reports_the_resource: true,
    }
}

/// A 400 `ValidationException` about which views admit what the request asked
/// for, which reports no resource members at all.
fn ineligible(message: String) -> Refusal {
    Refusal {
        status: 400,
        code: "ValidationException",
        message,
        reports_the_resource: false,
    }
}

/// The sentence pair a view-lifecycle writer refuses an ineligible ARN with, for
/// the past participle of the action asked for (`state::not_a_custom_view`),
/// written out here independently of the service code that builds it.
fn lifecycle_sentence(participle: &str) -> String {
    format!(
        "The Billing View ARN does not correspond to a Custom Billing View. \
         Only Custom Billing Views may be {participle}."
    )
}

/// The fixed sentence the resource-policy read answers for an ARN it has no
/// resource under.
const NO_POLICY_RESOURCE: &str = "The custom billing view does not exist.";

/// The fixed sentence `DisassociateSourceViews` words its own kind refusal with.
const NOT_A_CUSTOM_VIEW: &str = "Only custom billing views can have source views disassociated";

/// One asker of the eligibility question: the operation, the body it sends for
/// the ARN under test, and the refusal each input class earns from it.
struct Caller {
    operation: &'static str,
    body: fn(&str) -> Value,
    absent: fn(&str) -> Refusal,
    managed: fn(&str) -> Refusal,
}

/// Every operation of this crate that asks the eligibility question, with the
/// refusal its own contract implies for each input class.
fn callers() -> Vec<Caller> {
    vec![
        Caller {
            operation: "UpdateBillingView",
            body: |arn| json!({ "arn": arn, "name": "renamed" }),
            absent: |_| ineligible(lifecycle_sentence("edited")),
            managed: |_| ineligible(lifecycle_sentence("edited")),
        },
        Caller {
            operation: "DeleteBillingView",
            body: |arn| json!({ "arn": arn }),
            absent: |_| ineligible(lifecycle_sentence("deleted")),
            managed: |_| ineligible(lifecycle_sentence("deleted")),
        },
        Caller {
            operation: "GetResourcePolicy",
            body: |arn| json!({ "resourceArn": arn }),
            absent: |_| not_found(NO_POLICY_RESOURCE.to_string()),
            managed: |_| not_found(NO_POLICY_RESOURCE.to_string()),
        },
        Caller {
            operation: "DisassociateSourceViews",
            body: |arn| json!({ "arn": arn, "sourceViews": [PRIMARY_ARN] }),
            absent: |arn| not_found(unresolved_sentence(arn)),
            managed: |_| ineligible(NOT_A_CUSTOM_VIEW.to_string()),
        },
    ]
}

/// Own-account ARNs no view is stored under, spanning the shape of a resource id
/// every caller's pattern admits: the shortest one, a plain one, a nested path,
/// one spelling every punctuation character both patterns share, and the longest
/// one — `GetResourcePolicy$resourceArn` bounds the whole resource segment at 71
/// characters, so `billingview/` plus 59 is the longest id all four callers take.
///
/// Its own table rather than the lifecycle suite's: that suite asks only
/// operations whose `arn` is a `BillingViewArn`, whose resource id runs to 76
/// characters, and an ARN that long is refused by the boundary validator of the
/// policy read's tighter `ResourceArn` pattern before any caller here is reached.
fn absent_arns() -> Vec<(String, String)> {
    let longest = format!("{}y", "z".repeat(58));
    [
        "a".to_string(),
        "census-probe-4".to_string(),
        "nested/path:segment_3".to_string(),
        "every.allowed+punctuation=is-here_@ok".to_string(),
        longest,
    ]
    .into_iter()
    .map(|resource_id| {
        (
            format!("nothing stored under {resource_id:?}"),
            format!("arn:aws:billing::{ACCOUNT_ID}:billingview/{resource_id}"),
        )
    })
    .collect()
}

/// Every `BillingViewType` beside `CUSTOM` names a view the service itself
/// maintains. Source: `smithy_query(query="shape", shape="BillingViewType")` —
/// PRIMARY, BILLING_GROUP, CUSTOM, BILLING_TRANSFER, BILLING_TRANSFER_SHOWBACK.
const MANAGED_VIEW_TYPES: [&str; 3] = [
    "BILLING_GROUP",
    "BILLING_TRANSFER",
    "BILLING_TRANSFER_SHOWBACK",
];

/// Store one view of each managed type, as the service would hold a view it
/// manages (`CreateBillingView` mints `CUSTOM` views only), beside the `PRIMARY`
/// view the account stands up with.
fn managed_arns(engine: &Arc<engine::InMemoryEngine>) -> Vec<(String, String)> {
    let mut stored = vec![("a stored PRIMARY view".to_string(), PRIMARY_ARN.to_string())];
    for view_type in MANAGED_VIEW_TYPES {
        let arn = format!(
            "arn:aws:billing::{ACCOUNT_ID}:billingview/census-{}",
            view_type.to_lowercase().replace('_', "-")
        );
        plant_view(engine, &arn, |view| {
            view.billing_view_type = view_type.to_string();
            view.name = format!("{view_type} view");
            view.source_views.clear();
            view.tags.clear();
        });
        stored.push((format!("a stored {view_type} view"), arn));
    }
    stored
}

/// Send one row's request and hold its answer to the refusal the rule requires.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    caller: &Caller,
    arn: &str,
    expected: &Refusal,
) {
    let (status, body) = call(router, caller.operation, &(caller.body)(arn)).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (expected.status, expected.code),
        "case {case:?}: expected {} {}, got {status} {body:?}",
        expected.status,
        expected.code
    );
    assert_eq!(
        message(&body),
        expected.message,
        "case {case:?}: expected {:?}, got {:?}",
        expected.message,
        message(&body)
    );
    for member in NOT_FOUND_MEMBERS {
        assert_eq!(
            body.get(member).is_some(),
            expected.reports_the_resource,
            "case {case:?}: {member:?} is reported only by the not-found refusal, got {body:?}"
        );
    }
    if expected.reports_the_resource {
        assert_eq!(
            (body["resourceId"].as_str(), body["resourceType"].as_str()),
            (Some(arn), Some(BILLING_VIEW_RESOURCE_TYPE)),
            "case {case:?}: the not-found payload names the refused ARN, got {body:?}"
        );
    }
}

/// The ARNs `ListBillingViews` reports, in the order it reports them — the
/// control that a refused call stored nothing and brought no ARN into existence.
async fn listed_arns(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, listed) = call(router, "ListBillingViews", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the control list must answer 200, got {status} {listed:?}"
    );
    listed["billingViews"]
        .as_array()
        .map(|views| {
            views
                .iter()
                .map(|view| view["arn"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn each_asker_of_the_eligibility_question_answers_the_refusal_its_own_contract_implies() {
    let (router, engine) = emulator_with_engine();
    let absent = absent_arns();
    let managed = managed_arns(&engine);
    let before = listed_arns(&router, "before the refusals").await;

    for caller in callers() {
        for (arn_case, arn) in &absent {
            let case = format!("{} on {arn_case}", caller.operation);
            assert_refused(&router, &case, &caller, arn, &(caller.absent)(arn)).await;
        }
        for (arn_case, arn) in &managed {
            let case = format!("{} on {arn_case}", caller.operation);
            assert_refused(&router, &case, &caller, arn, &(caller.managed)(arn)).await;
        }
    }

    let after = listed_arns(&router, "after the refusals").await;
    assert_eq!(
        after, before,
        "case \"after the refusals\": a refused call writes nothing"
    );
}

#[tokio::test]
async fn an_eligible_view_takes_every_one_of_those_calls() {
    // The positive control: the refusals above are about the view the ARN names,
    // not about the requests, so a stored CUSTOM view answers all four — and each
    // answer is read back out of the store rather than taken from the response.
    let (router, engine) = emulator_with_engine();
    let sources: Vec<String> = (0..2)
        .map(|index| format!("arn:aws:billing::{ACCOUNT_ID}:billingview/census-source-{index}"))
        .collect();
    plant_source_views(&engine, &sources);

    let (status, created) = call(
        &router,
        "CreateBillingView",
        &json!({
            "name": "census-eligible",
            "sourceViews": sources,
            "clientToken": "census-eligible",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"create\": expected the eligible view to be created, got {status} {created:?}"
    );
    let arn = created["arn"].as_str().unwrap_or_default().to_string();

    // The policy read has a resource under this ARN, and reports no document
    // while no share attaches one.
    let (status, policy) = call(&router, "GetResourcePolicy", &json!({ "resourceArn": arn })).await;
    assert_eq!(
        (status, policy["resourceArn"].as_str(), policy.get("policy")),
        (200, Some(arn.as_str()), None),
        "case \"GetResourcePolicy\": expected the resolved ARN and no document, got {status} {policy:?}"
    );

    // The association writer resolves the same ARN and narrows the stored set.
    let (status, answered) = call(
        &router,
        "DisassociateSourceViews",
        &json!({ "arn": arn, "sourceViews": [sources[0].clone()] }),
    )
    .await;
    assert_eq!(
        (status, answered["arn"].as_str()),
        (200, Some(arn.as_str())),
        "case \"DisassociateSourceViews\": got {status} {answered:?}"
    );
    let (status, listed) =
        call(&router, "ListSourceViewsForBillingView", &json!({ "arn": arn })).await;
    let remaining: Vec<String> = listed["sourceViews"]
        .as_array()
        .map(|views| {
            views
                .iter()
                .map(|view| view.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        (status, remaining.as_slice()),
        (200, &[sources[1].clone()][..]),
        "case \"DisassociateSourceViews\": the removal reads back, got {status} {listed:?}"
    );

    // Both lifecycle writers take the same ARN.
    let (status, updated) = call(
        &router,
        "UpdateBillingView",
        &json!({ "arn": arn, "name": "census-edited" }),
    )
    .await;
    assert_eq!(
        (status, updated["arn"].as_str()),
        (200, Some(arn.as_str())),
        "case \"UpdateBillingView\": got {status} {updated:?}"
    );
    let (status, read) = call(&router, "GetBillingView", &json!({ "arn": arn })).await;
    assert_eq!(
        (status, read["billingView"]["name"].as_str()),
        (200, Some("census-edited")),
        "case \"UpdateBillingView\": the edit reads back, got {status} {read:?}"
    );

    let (status, deleted) = call(&router, "DeleteBillingView", &json!({ "arn": arn })).await;
    assert_eq!(
        (status, deleted["arn"].as_str()),
        (200, Some(arn.as_str())),
        "case \"DeleteBillingView\": got {status} {deleted:?}"
    );
    let (status, read) = call(&router, "GetBillingView", &json!({ "arn": arn })).await;
    assert_eq!(
        (status, error_code(&read).as_str()),
        (404, "ResourceNotFoundException"),
        "case \"DeleteBillingView\": the view is gone for the next caller, got {status} {read:?}"
    );
}
