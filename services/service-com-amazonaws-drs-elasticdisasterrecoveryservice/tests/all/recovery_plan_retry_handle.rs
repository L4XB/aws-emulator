// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what a RETRIED `CreateRecoveryPlan` hands a client: the
//! plan the `clientToken` already minted, reported as that plan NOW stands, and the one
//! handle every later call of the plan's life resolves it by.
//!
//! Every test drives the service the way the router does — one buffered
//! `http::Request` per call through `MultiServiceRouter::dispatch` — so what is
//! asserted is the wire behaviour (status, JSON body), not a handler's Rust return
//! value. The harness (the router, `call_in`, `Answer`, the plan and tag helpers) is
//! the one `replication_configuration_template_lifecycle`, `recovery_plan_lifecycle`,
//! `recovery_plan_update_and_delete` and `resource_tags` build; the engine is read
//! directly only to COUNT stored plans, which no operation of this service reports.
//!
//! The rule under test, asserted over a TABLE of inputs rather than one request:
//! `clientToken` is modelled `@idempotencyToken`, so it names ONE request — a create
//! repeating a request a token was already spent on reports the plan that token minted,
//! as the store holds it at the moment of the repeat, and adds nothing to the store. The
//! `recoveryPlanArn` it reports is therefore the SAME handle the first create reported,
//! and that handle addresses exactly one plan: the enumeration reports it once, the
//! tagging route resolves the plan's own tag set under it, and a delete through it takes
//! that single plan away.
//!
//! That the repeat reports the STORED plan rather than the request echoed back is what
//! the rows which change the plan between the create and the repeat pin: after an update
//! or a tag write, the plan the repeat reports no longer agrees with the request body
//! that repeat carries.
//!
//! Which requests count as repeats of one another — and the refusal for a token spent on
//! a request with other parameters — is `recovery_plan_create_conflicts`, and that the
//! ARN a FIRST create reports is the plan's handle is `minted_resource_identity` (rules 3
//! and 4); this suite is about the plan a REPEAT hands back: that it is the stored plan as
//! it then stands, under that same one handle, across Regions, token forms, repeat counts
//! and changes made to the plan in between.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::minted_resource_identity::listed_plan_arns_in;
use crate::recovery_plan_lifecycle::{arn_of, create, get, plan_of, stored_plans};
use crate::recovery_plan_update_and_delete::{delete, update};
use crate::replication_configuration_template_lifecycle::{call_in, drs_with_engine};
use crate::resource_tags::{
    list_tags, reported_tags, tag_resource, untag_resource, TAG_MUTATION_SUCCESS_STATUS,
};

/// The Region most rows sign for. A token is spent within the Region it was carried in
/// and a plan's ARN carries that Region, so other rows sign for other Regions.
const REGION: &str = "eu-west-1";

/// The name the row that updates the plan moves it to, which is NOT the name the create
/// — and so the repeat of that create — asks for.
const RENAMED: &str = "The name the update gave it";

/// What happens to the plan between the create and the repeat of that create.
#[derive(Debug, Clone, Copy)]
enum Between {
    /// Nothing: the repeat follows the create directly, as an SDK retry does.
    Nothing,
    /// A key is added to the plan's tag set through the tagging route.
    Tagged,
    /// A key the create associated is removed from it.
    Untagged,
    /// The plan is renamed and re-described by `UpdateRecoveryPlan`.
    Updated,
}

/// One row: a create, what happens to the plan it minted, and how often that create is
/// then repeated.
struct Row {
    case: &'static str,
    region: &'static str,
    token: String,
    /// The create's body, less its `clientToken`.
    body: Value,
    between: Between,
    retries: usize,
}

/// Perform whatever the row says happens to the plan between its create and the repeat.
async fn change_in_between(router: &MultiServiceRouter, row: &Row, plan_arn: &str) {
    let case = row.case;
    match row.between {
        Between::Nothing => {}
        Between::Tagged => {
            let answer =
                tag_resource(router, row.region, plan_arn, &json!({"added": "after the create"}))
                    .await;
            assert_eq!(
                answer.status, TAG_MUTATION_SUCCESS_STATUS,
                "case {case}: expected the tag write to be served, got {answer:?}"
            );
        }
        Between::Untagged => {
            let answer = untag_resource(router, row.region, plan_arn, &["env"]).await;
            assert_eq!(
                answer.status, TAG_MUTATION_SUCCESS_STATUS,
                "case {case}: expected the tag removal to be served, got {answer:?}"
            );
        }
        Between::Updated => {
            let answer = update(
                router,
                row.region,
                plan_arn,
                &json!({"name": RENAMED, "description": "what the update wrote"}),
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {case}: expected the update to be served, got {answer:?}"
            );
        }
    }
}

/// Assert that the plan as the store now holds it has MOVED off the request the repeat
/// carries, so that "the repeat reports the stored plan" cannot be satisfied by echoing
/// the request back.
fn assert_moved_off_the_request(row: &Row, plan: &Value, request: &Value) {
    let case = row.case;
    match row.between {
        Between::Nothing => {}
        Between::Tagged | Between::Untagged => assert_ne!(
            plan.get("tags"),
            request.get("tags"),
            "case {case}: the tag write must have moved the plan off the tag set the \
             request states, got {plan}"
        ),
        Between::Updated => assert_ne!(
            plan.get("name"),
            request.get("name"),
            "case {case}: the update must have moved the plan off the name the request \
             states, got {plan}"
        ),
    }
}

/// A repeated create reports the plan its `clientToken` minted — the same
/// `recoveryPlanArn`, and every member as the store now holds it — stores nothing more,
/// and hands back the ONE handle the enumeration, the tagging route and the delete all
/// resolve that plan by.
///
/// The rows differ along what the rule generalises over: the Region signed for, the form
/// and length of the token (`ClientIdempotencyToken`, length 0..64, including the UUID
/// form an SDK fills an `@idempotencyToken` member with), what else the create states
/// (a description, several tags, or neither), how many times the create is repeated, and
/// what happened to the plan in between.
#[tokio::test]
async fn a_repeated_create_reports_the_plans_one_handle() {
    let rows = vec![
        Row {
            case: "a bare create, repeated once straight after",
            region: REGION,
            token: "retry-plain".to_string(),
            body: json!({"name": "Bare"}),
            between: Between::Nothing,
            retries: 1,
        },
        Row {
            case: "a described and tagged create, repeated three times",
            region: "us-west-2",
            token: "retry-thrice".to_string(),
            body: json!({
                "name": "Described and tagged",
                "description": "Recovers the order-processing tier",
                "tags": {"env": "prod", "team": "dr"},
            }),
            between: Between::Nothing,
            retries: 3,
        },
        Row {
            case: "a token in the UUID form an SDK fills in, after the plan was tagged",
            region: "ap-southeast-2",
            token: "8d6b2d4e-1f3a-4c57-9b0e-2a7c5d1f4e63".to_string(),
            body: json!({"name": "Tagged in between", "tags": {"env": "prod"}}),
            between: Between::Tagged,
            retries: 1,
        },
        Row {
            case: "a token of the greatest modelled length, after a tag was removed",
            region: REGION,
            token: "t".repeat(64),
            body: json!({
                "name": "Untagged in between",
                "tags": {"env": "prod", "team": "dr"},
            }),
            between: Between::Untagged,
            retries: 2,
        },
        Row {
            case: "a create repeated after an update renamed and re-described the plan",
            region: "eu-central-1",
            token: "retry-after-update".to_string(),
            body: json!({
                "name": "Updated in between",
                "description": "the description the create asked for",
            }),
            between: Between::Updated,
            retries: 1,
        },
    ];

    for row in &rows {
        let case = row.case;
        // One engine per row, so the only plan in the store is the one the row minted.
        let (router, engine) = drs_with_engine();
        let mut request = row.body.clone();
        request["clientToken"] = json!(row.token);

        let first = create(&router, row.region, &request).await;
        let handle = arn_of(&first);

        change_in_between(&router, row, &handle).await;

        // The plan as the store NOW holds it: what every repeat has to report.
        let stored = get(&router, row.region, &handle).await;
        assert_eq!(
            stored.status, 200,
            "case {case}: the plan the create minted must read back, got {stored:?}"
        );
        let plan = plan_of(&stored).clone();
        assert_moved_off_the_request(row, &plan, &request);

        for attempt in 1..=row.retries {
            let repeat = call_in(&router, row.region, "CreateRecoveryPlan", &request).await;
            assert_eq!(
                repeat.status, 201,
                "case {case}, repeat {attempt}: expected 201, got {repeat:?}"
            );
            assert_eq!(
                arn_of(&repeat),
                handle,
                "case {case}, repeat {attempt}: the repeat must report the plan the token \
                 minted, got {repeat:?}"
            );
            assert_eq!(
                plan_of(&repeat),
                &plan,
                "case {case}, repeat {attempt}: the repeat must report the stored plan as \
                 it now stands, got {repeat:?}"
            );
            assert_eq!(
                stored_plans(&engine),
                1,
                "case {case}, repeat {attempt}: a repeat must add no plan to the store"
            );
        }

        // The handle the repeats reported addresses exactly one plan: the enumeration
        // reports it once, and the tagging route resolves that plan's own tag set by it.
        assert_eq!(
            listed_plan_arns_in(&router, row.region).await,
            vec![handle.clone()],
            "case {case}: the Region must hold exactly the plan the token minted"
        );
        let tags = list_tags(&router, row.region, &handle).await;
        assert_eq!(
            tags.status, 200,
            "case {case}: the handle must resolve a plan for the tagging route, got {tags:?}"
        );
        assert_eq!(
            reported_tags(&tags),
            plan.get("tags"),
            "case {case}: the handle must address the plan's own tag set, got {tags:?}"
        );

        // And a delete through that handle takes the ONE plan away, so the repeats left
        // nothing of their own behind.
        let removed = delete(&router, row.region, &handle).await;
        assert_eq!(
            removed.status, 200,
            "case {case}: expected the plan to delete, got {removed:?}"
        );
        assert_eq!(
            removed.member("recoveryPlanArn").and_then(Value::as_str),
            Some(handle.as_str()),
            "case {case}: the delete must echo the handle it was given, got {removed:?}"
        );
        assert_eq!(
            stored_plans(&engine),
            0,
            "case {case}: the plan the repeats reported was the only one in the store"
        );
        let gone = get(&router, row.region, &handle).await;
        assert_eq!(
            gone.status, 404,
            "case {case}: the deleted plan must stop being reported, got {gone:?}"
        );
    }
}
