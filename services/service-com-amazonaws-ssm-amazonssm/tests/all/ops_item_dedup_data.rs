// SPDX-License-Identifier: CC0-1.0

//! The DEDUPLICATION data an OpsItem carries: what it refuses a second create with, and
//! whether an edit may change it.
//!
//! Two rules under test, both about the reserved `/aws/dedup` operational-data key:
//!
//! 1. **an OpsItem's deduplication data is written when the item is CREATED and is immutable
//!    from then on — an edit that writes another value under the reserved dedup key, or that
//!    names that key among the keys to remove, is refused
//!    `OpsItemInvalidParameterException` and the item keeps the dedup string it was created
//!    with, while every other operational-data key is an edit's to add, change and remove;**
//! 2. **a write whose dedup string an OPEN OpsItem already carries is refused
//!    `OpsItemAlreadyExistsException` NAMING that item — both in the refusal's message and in
//!    its `OpsItemId` member — so the caller can act on the work item that already stands for
//!    this work.**
//!
//! Why they matter: OpsCenter deduplication is what keeps one work item per piece of work. If
//! the dedup string can be rewritten or removed, a later create AWS would deduplicate opens a
//! second item for work already being done; and if the refusal does not name the existing
//! item, the caller handed it cannot find the item to act on, so the documented remediation
//! path is unavailable.
//!
//! The rows differ along what the rules generalise over: whether the edit changes, re-sends
//! or removes the dedup data, which other key it touches beside it, and whether the item it
//! would collide with is still open.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` —
//! and every assertion is read back through `GetOpsItem`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ops_items::{create_ok, get_ok, minimal};
use crate::parameter_store::{call, error_code, error_message, router};

/// The reserved operational-data key carrying an OpsItem's dedup string.
const DEDUP_KEY: &str = "/aws/dedup";

/// The sentence OpsCenter refuses an edit of that data with: wholly fixed text.
const DEDUP_IMMUTABLE: &str = "Dedup object in the Operational data cannot be updated.";

/// The value the reserved key carries: a JSON document whose `dedupString` member is the
/// string the create deduplicates on.
fn dedup_value(dedup: &str) -> Value {
    json!({"Value": json!({"dedupString": dedup}).to_string(), "Type": "SearchableString"})
}

/// A create body carrying `dedup` as its deduplication data.
fn create_with_dedup(title: &str, dedup: &str) -> Value {
    let mut body = minimal(title);
    body["OperationalData"] = json!({DEDUP_KEY: dedup_value(dedup)});
    body
}

/// `UpdateOpsItem` with `body`, returning `(status, body)`.
async fn update(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "UpdateOpsItem", body).await
}

/// The dedup string `GetOpsItem` reports for `ops_item_id`, as the value its reserved key
/// carries.
async fn held_dedup(router: &MultiServiceRouter, case: &str, ops_item_id: &str) -> Value {
    get_ok(router, case, ops_item_id).await["OperationalData"][DEDUP_KEY]["Value"].clone()
}

/// RULE 1: an edit may not change or remove an OpsItem's deduplication data, and the item
/// keeps what it was created with.
#[tokio::test]
async fn an_ops_items_dedup_data_is_immutable() {
    let router = router();
    let opened = create_ok(
        &router,
        "the item the edits are made to",
        &create_with_dedup("dedup-immutability", "disk-full:/dev/sda1"),
    )
    .await;
    let id = opened["OpsItemId"].as_str().unwrap_or_default().to_string();
    let original = held_dedup(&router, "the item as created", &id).await;
    assert_eq!(
        original,
        json!(json!({"dedupString": "disk-full:/dev/sda1"}).to_string()),
        "setup: the create must store the dedup data it carried, got {original}"
    );

    // (case, the edit's members beside the id, whether it is refused)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a dedup string changed to another",
            json!({"OperationalData": {DEDUP_KEY: dedup_value("disk-full:/dev/sdb1")}}),
            true,
        ),
        (
            "the dedup key listed among the keys to remove",
            json!({"OperationalDataToDelete": [DEDUP_KEY]}),
            true,
        ),
        (
            "the dedup key removed beside another key",
            json!({"OperationalDataToDelete": ["team", DEDUP_KEY]}),
            true,
        ),
        (
            "a dedup value that carries no dedup string at all",
            json!({"OperationalData": {DEDUP_KEY: {"Value": "not-a-document"}}}),
            true,
        ),
        (
            "another key added, leaving the dedup data alone",
            json!({"OperationalData": {"team": {"Value": "storage"}}}),
            false,
        ),
        (
            "that other key removed again",
            json!({"OperationalDataToDelete": ["team"]}),
            false,
        ),
        (
            "the dedup data re-sent exactly as it stands",
            json!({"OperationalData": {DEDUP_KEY: dedup_value("disk-full:/dev/sda1")}}),
            false,
        ),
    ];

    for (case, members, refused) in rows {
        let mut body = json!({"OpsItemId": id});
        for (member, value) in members.as_object().cloned().unwrap_or_default() {
            body[member] = value;
        }
        let (status, answered) = update(&router, &body).await;
        if refused {
            assert_eq!(
                (status, error_code(&answered)),
                (400, "OpsItemInvalidParameterException".to_string()),
                "case {case:?}: expected the edit to be refused, got {status} with {answered}"
            );
            assert!(
                error_message(&answered).starts_with(DEDUP_IMMUTABLE),
                "case {case:?}: expected the refusal to state {DEDUP_IMMUTABLE:?}, got {}",
                error_message(&answered)
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the edit to be applied, got {status} with {answered}"
            );
        }
        // Either way the item still carries the dedup data it was created with: a refused
        // edit changes nothing, and an admitted one changes something else.
        let now_held = held_dedup(&router, case, &id).await;
        assert_eq!(
            now_held, original,
            "case {case:?}: expected the item to keep the dedup data it was created with, got \
             {now_held}"
        );
    }

    // And the data still deduplicates: a create carrying that dedup string is refused while
    // this item is open.
    let (status, refused) = call(
        &router,
        "CreateOpsItem",
        &create_with_dedup("a second item for the same work", "disk-full:/dev/sda1"),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused)),
        (400, "OpsItemAlreadyExistsException".to_string()),
        "the dedup string must still deduplicate after the edits, got {status} with {refused}"
    );
}

/// RULE 2: the duplicate refusal names the OpsItem that already stands for the work, in its
/// message and in its `OpsItemId` member — and the string stops deduplicating once that item
/// is resolved.
#[tokio::test]
async fn the_duplicate_refusal_names_the_open_ops_item() {
    let router = router();

    // One row per write that may collide: the create that opens a second item for the work,
    // and the edit that would point another item at it.
    let opened = create_ok(
        &router,
        "the item that holds the dedup string",
        &create_with_dedup("the work already being done", "node-unreachable:i-1"),
    )
    .await;
    let existing = opened["OpsItemId"].as_str().unwrap_or_default().to_string();
    let other = create_ok(&router, "an item with no dedup data", &minimal("unrelated work")).await
        ["OpsItemId"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let colliding_create = create_with_dedup("the same work again", "node-unreachable:i-1");
    let rows: Vec<(&str, &str, &Value)> = vec![(
        "a create carrying the open item's dedup string",
        "CreateOpsItem",
        &colliding_create,
    )];

    for (case, operation, body) in rows {
        let (status, refused) = call(&router, operation, body).await;
        let expected = format!("OpsItem already exists., existing opsitem id: {existing}");
        assert_eq!(
            (status, error_code(&refused), error_message(&refused)),
            (
                400,
                "OpsItemAlreadyExistsException".to_string(),
                expected.clone()
            ),
            "case {case:?}: expected a 400 stating {expected:?}, got {status} with {refused}"
        );
        assert_eq!(
            refused["OpsItemId"].as_str(),
            Some(existing.as_str()),
            "case {case:?}: expected the refusal to carry the existing item's id in its \
             OpsItemId member, got {refused}"
        );
    }

    // An EDIT cannot reach that collision at all: an item's dedup data is written by the
    // create, so pointing another item at the same work is refused as the immutable data it
    // would change (RULE 1), and the other item keeps carrying none.
    let (status, refused) = update(
        &router,
        &json!({
            "OpsItemId": other,
            "OperationalData": {DEDUP_KEY: dedup_value("node-unreachable:i-1")},
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused)),
        (400, "OpsItemInvalidParameterException".to_string()),
        "case \"an edit pointing another item at the same work\": expected the edit to be \
         refused, got {status} with {refused}"
    );
    assert_eq!(
        get_ok(&router, "the other item", &other).await["OperationalData"][DEDUP_KEY],
        Value::Null,
        "case \"an edit pointing another item at the same work\": expected the other item to \
         carry no dedup data"
    );

    // Finished work no longer deduplicates: once the item is resolved, the same create opens
    // an item of its own.
    let (status, resolved) = update(
        &router,
        &json!({"OpsItemId": existing, "Status": "Resolved"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the item must be resolvable, got {status} with {resolved}"
    );
    let second = create_ok(
        &router,
        "the create once the first item is resolved",
        &create_with_dedup("the same work, later", "node-unreachable:i-1"),
    )
    .await;
    assert_ne!(
        second["OpsItemId"].as_str(),
        Some(existing.as_str()),
        "expected a NEW item once the first was resolved, got {second}"
    );
}
