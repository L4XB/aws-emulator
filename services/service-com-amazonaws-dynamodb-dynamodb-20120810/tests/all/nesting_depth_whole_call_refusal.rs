// SPDX-License-Identifier: CC0-1.0

//! What a MULTI-ACTION write does with the attribute-depth quota: the call it refuses, the
//! sentence it refuses with, and what it leaves behind.
//!
//! The quota is documented ("DynamoDB supports nested attributes up to 32 levels deep" —
//! "Service, Account, and Table Quotas") and the refusal is the service-common
//! `ValidationException` at HTTP 400, whose message is the quota lead-in, a `: ` separator and
//! the detail clause saying WHAT about the request nested too deeply. The sentence itself is
//! pinned per surface by [`crate::nesting_depth_detail_clause`]; what is pinned HERE is the
//! scope of the refusal on the two surfaces that carry SEVERAL actions in one call.
//!
//! RULE: a value nested past the quota is decided on the REQUEST, before any action of it is
//! applied, so the whole call is refused with that one sentence as a top-level
//! `ValidationException` — whichever action of the call carried the value and wherever in the
//! list it sits — nothing the call asked for is applied, and the refusal is reported ONLY
//! through that error: never as a batched write's per-table residue (`UnprocessedItems`,
//! which reports what the service did not get to, not what it refused) and never as a
//! cancelled transaction (`CancellationReasons`), which is why the refusal is not
//! `TransactionCanceledException`.
//!
//! The rows vary what the rule generalises over: which surface carries the actions, which
//! action kind holds the over-deep value (a batched `PutRequest`, a transaction's `Put`, its
//! `ConditionCheck`'s condition value), where in the list it sits (first and last), the
//! datatype that nests it (`L`, `M` and the two alternating) and how far past the quota it
//! goes (one level and nine). The companion rows at EXACTLY the documented depth are what
//! makes the refusals a boundary rather than a blanket one: those calls are served, report an
//! empty residue and read back whole.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok, stored_item};

/// The table every row writes to or reads through: one string partition key, so an over-deep
/// value is always carried by a non-key attribute.
const TABLE: &str = "NestingWholeCall";

/// The partition key attribute of that table.
const KEY: &str = "pk";

/// The item a row's sibling action addresses: stored by [`seeded`], so a sibling `Delete`,
/// `Update` or `ConditionCheck` of a refused call has something to have left alone.
const SEEDED: &str = "seed";

/// What [`SEEDED`] holds, so a refused call that asked to change or remove it is shown not to
/// have.
const SEEDED_DOC: &str = "untouched";

/// The documented depth a value may nest to, read off the store so the rows cannot drift from
/// the ceiling the service holds.
const MAX_ATTRIBUTE_DEPTH: usize =
    service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_ATTRIBUTE_DEPTH;

/// AWS's sentence for a value past that quota, WHOLE — the quota lead-in, the `: ` separator
/// and the detail clause naming the item's attributes — as the multi-action surfaces state it:
/// bare, as a top-level validation of the call rather than as one counted member violation.
/// Written out here rather than read off the crate under test, so the WORDING is what these
/// rows are held to.
const NESTING_EXCEEDED: &str = "Nesting Levels have exceeded supported limits: Attributes in \
                                the item have nested levels beyond supported limit";

/// Which datatype a row nests its value in: a list, a map, or the two alternating so both
/// nesting members of `AttributeValue` are walked on the way down.
#[derive(Clone, Copy, Debug)]
enum Nesting {
    Lists,
    Maps,
    Alternating,
}

/// Every datatype a row nests through.
const NESTINGS: [Nesting; 3] = [Nesting::Lists, Nesting::Maps, Nesting::Alternating];

/// How far past the quota a row goes: one level, and nine — the sentence and the scope of the
/// refusal are the same either way.
const PAST: [usize; 2] = [1, 9];

/// A value nesting `levels` deep, counting the value itself: `levels - 1` containers of the
/// requested datatype around one scalar leaf.
fn nested(levels: usize, how: Nesting) -> Value {
    let mut value = json!({"S": "leaf"});
    for level in 1..levels {
        let as_list = match how {
            Nesting::Lists => true,
            Nesting::Maps => false,
            Nesting::Alternating => level % 2 == 0,
        };
        value = if as_list {
            json!({"L": [value]})
        } else {
            json!({"M": {"inner": value}})
        };
    }
    value
}

/// An emulator holding that table with [`SEEDED`] stored in it.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": KEY, "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": KEY, "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "seed the whole-call nesting table", TABLE).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE,
               "Item": {KEY: {"S": SEEDED}, "doc": {"S": SEEDED_DOC}}}),
    )
    .await;
    router
}

/// Assert that [`SEEDED`] is exactly as [`seeded`] left it — what a refused call that asked to
/// change or delete it must have done.
async fn assert_seed_untouched(router: &MultiServiceRouter, case: &str) {
    let held = stored_item(router, case, TABLE, KEY, SEEDED).await;
    assert_eq!(
        held,
        json!({KEY: {"S": SEEDED}, "doc": {"S": SEEDED_DOC}}),
        "case {case:?}: a refused call leaves the stored item as it was, got {held}"
    );
}

/// Assert that nothing is stored under `id` — what every action of a refused call must have
/// written.
async fn assert_absent(router: &MultiServiceRouter, case: &str, id: &str) {
    let held = stored_item(router, case, TABLE, KEY, id).await;
    assert_eq!(
        held,
        Value::Null,
        "case {case:?}: a refused call stores nothing, but {id:?} is readable as {held}"
    );
}

/// Assert the refusal is the top-level validation of the whole call, stating the quota's whole
/// sentence and reporting nothing per action.
fn assert_whole_call_refusal(case: &str, status: u16, answered: &Value) {
    assert_eq!(
        (status, error_code(answered).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected 400 ValidationException, got {status} with {answered}"
    );
    let stated = message(answered);
    assert_eq!(
        stated, NESTING_EXCEEDED,
        "case {case:?}: expected {NESTING_EXCEEDED:?}, got {stated:?}"
    );
    for per_action in ["UnprocessedItems", "CancellationReasons", "ItemCollectionMetrics"] {
        assert_eq!(
            answered.get(per_action),
            None,
            "case {case:?}: the refusal reports nothing per action, but it carries \
             {per_action:?}: {answered}"
        );
    }
}

#[tokio::test]
async fn a_batched_write_carrying_an_over_deep_value_lands_none_of_its_actions() {
    let router = seeded().await;

    // The rows vary where the over-deep `PutRequest` sits among the siblings it travels
    // with, what those siblings ask for (another put, and the delete of the stored item),
    // the datatype nesting the value and how far past the quota it goes.
    for how in NESTINGS {
        for past in PAST {
            let levels = MAX_ATTRIBUTE_DEPTH + past;
            let deep = json!({"PutRequest": {"Item": {KEY: {"S": "batch-deep"},
                                                      "doc": nested(levels, how)}}});
            let sibling = json!({"PutRequest": {"Item": {KEY: {"S": "batch-sibling"},
                                                         "doc": {"S": "fine"}}}});
            let removal = json!({"DeleteRequest": {"Key": {KEY: {"S": SEEDED}}}});
            for (position, requests) in [
                ("listed first", vec![deep.clone(), sibling.clone(), removal.clone()]),
                ("listed last", vec![sibling.clone(), removal.clone(), deep.clone()]),
            ] {
                let case = format!(
                    "a batched write whose over-deep PutRequest is {position}, nesting {levels} \
                     levels of {how:?}"
                );
                let (status, answered) = call(
                    &router,
                    "BatchWriteItem",
                    json!({"RequestItems": {TABLE: requests}}),
                )
                .await;
                assert_whole_call_refusal(&case, status, &answered);
                assert_absent(&router, &case, "batch-deep").await;
                assert_absent(&router, &case, "batch-sibling").await;
                assert_seed_untouched(&router, &case).await;
            }
        }
    }
}

#[tokio::test]
async fn a_transaction_carrying_an_over_deep_value_applies_none_of_its_actions() {
    let router = seeded().await;

    // The rows vary which action kind holds the over-deep value — the item a `Put` writes and
    // the value a `ConditionCheck` compares against — beside the same two siblings, and where
    // that action sits in the list.
    for how in NESTINGS {
        for past in PAST {
            let levels = MAX_ATTRIBUTE_DEPTH + past;
            let deep_actions = [
                (
                    "a Put of an over-deep item",
                    json!({"Put": {"TableName": TABLE,
                                   "Item": {KEY: {"S": "tx-deep"},
                                            "doc": nested(levels, how)}}}),
                ),
                (
                    "a ConditionCheck comparing against an over-deep value",
                    json!({"ConditionCheck": {"TableName": TABLE,
                                              "Key": {KEY: {"S": SEEDED}},
                                              "ConditionExpression": "doc = :v",
                                              "ExpressionAttributeValues": {
                                                  ":v": nested(levels, how)}}}),
                ),
            ];
            let sibling = json!({"Put": {"TableName": TABLE,
                                         "Item": {KEY: {"S": "tx-sibling"},
                                                  "doc": {"S": "fine"}}}});
            let change = json!({"Update": {"TableName": TABLE,
                                           "Key": {KEY: {"S": SEEDED}},
                                           "UpdateExpression": "SET doc = :changed",
                                           "ExpressionAttributeValues": {
                                               ":changed": {"S": "changed"}}}});
            for (carrier, action) in deep_actions {
                for (position, actions) in [
                    ("listed first", vec![action.clone(), sibling.clone(), change.clone()]),
                    ("listed last", vec![sibling.clone(), change.clone(), action.clone()]),
                ] {
                    let case = format!(
                        "a transaction whose {carrier} is {position}, nesting {levels} levels \
                         of {how:?}"
                    );
                    let (status, answered) =
                        call(&router, "TransactWriteItems", json!({"TransactItems": actions}))
                            .await;
                    assert_whole_call_refusal(&case, status, &answered);
                    assert_absent(&router, &case, "tx-deep").await;
                    assert_absent(&router, &case, "tx-sibling").await;
                    assert_seed_untouched(&router, &case).await;
                }
            }
        }
    }
}

#[tokio::test]
async fn a_multi_action_write_at_the_documented_depth_is_served_whole() {
    let router = seeded().await;

    // Exactly AT the quota, through both multi-action surfaces and every datatype that nests
    // a value: the call is served, the batched write reports an EMPTY residue (nothing was
    // left unprocessed), and each value reads back to its leaf.
    for how in NESTINGS {
        let case = format!("a batched write of values nesting {MAX_ATTRIBUTE_DEPTH} of {how:?}");
        let admitted = nested(MAX_ATTRIBUTE_DEPTH, how);
        let batched_id = format!("batch-at-depth-{how:?}");
        let transacted_id = format!("tx-at-depth-{how:?}");
        let answered = ok(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": {TABLE: [
                {"PutRequest": {"Item": {KEY: {"S": batched_id}, "doc": admitted.clone()}}},
                {"DeleteRequest": {"Key": {KEY: {"S": "never-stored"}}}},
            ]}}),
        )
        .await;
        assert_eq!(
            answered["UnprocessedItems"],
            json!({}),
            "case {case:?}: a served batched write leaves nothing unprocessed, got {answered}"
        );
        ok(
            &router,
            "TransactWriteItems",
            json!({"TransactItems": [
                {"Put": {"TableName": TABLE,
                         "Item": {KEY: {"S": transacted_id}, "doc": admitted.clone()}}},
            ]}),
        )
        .await;
        for (surface, id) in [("batched", &batched_id), ("transacted", &transacted_id)] {
            let held = stored_item(&router, &case, TABLE, KEY, id).await;
            assert_eq!(
                held,
                json!({KEY: {"S": id}, "doc": admitted}),
                "case {case:?} ({surface}): the value at the quota reads back whole, got {held}"
            );
        }
    }
}
