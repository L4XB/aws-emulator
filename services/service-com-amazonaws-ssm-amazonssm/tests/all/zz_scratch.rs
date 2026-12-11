// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE a `PutInventory` refusing an item's `Context` carries.
//!
//! RULE under test: **a `Context` stated for an inventory type that defines no properties is
//! refused `UnsupportedInventoryItemContextException` (HTTP 400) whose message is the service's
//! own refusal text around the inventory TYPE the context was stated for — the only variable
//! part of it — and never the Smithy DOCUMENTATION of the error shape, which names no type at
//! all.** The type is in the message and in the error's own `TypeName` member, which the shape
//! declares (`smithy_query(query="shape",shape="UnsupportedInventoryItemContextException")`:
//! members `TypeName` and `Message`) precisely because one call can carry several items and the
//! caller has to learn WHICH of them was refused.
//!
//! Why it matters: a client matching on the service's wording never matches a doc string, and a
//! client that submitted several items cannot tell which type the refusal was about when the
//! message names none.
//!
//! The rows differ along what the rule generalises over: the FORM of the custom type name (a
//! plain one, one carrying punctuation, one at the length its shape admits), WHICH item of a
//! multi-item put carries the context, and how many properties that context states. Every case
//! goes through the front door a client uses — the shared harness in `all/parameter_store.rs`
//! dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` through the multi-service
//! router — and the ONE thing seeded through the engine is a registered managed node, because
//! no call of this service registers one.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_inventory::{item, put, register, NODE};
use crate::parameter_store::{error_code, error_message, router_with_engine, REGION};

/// The prefix a type name of the caller's own namespace carries
/// (`smithy_query(query="shape",shape="InventoryItemTypeName")`: `pattern ^(AWS|Custom):.*$`).
const CUSTOM_PREFIX: &str = "Custom:";

/// The longest a type name may be (the same shape: `length 1..100`), which one row's name is
/// built to.
const MAX_TYPE_NAME: usize = 100;

/// The sentence the service refuses such a put with, written out here independently of it:
/// fixed text around the type name the item carried.
fn unsupported_context(type_name: &str) -> String {
    format!("Inventory item context is not supported for inventory type ({type_name}).")
}

/// A router with just this service mounted, holding one registered node.
fn service() -> MultiServiceRouter {
    let (router, engine) = router_with_engine();
    register(&engine, REGION, NODE);
    router
}

/// One item of `type_name` carrying `context`.
fn item_with_context(type_name: &str, context: Value) -> Value {
    let mut item = item(type_name, json!([{ "RackLocation": "Bay B/Row 4" }]));
    item["Context"] = context;
    item
}

/// RULE: the refusal names the type the context was stated for, whatever that type is called and
/// whichever item of the put carried it.
#[tokio::test]
async fn the_refusal_names_the_inventory_type_the_context_was_stated_for() {
    let padded = format!(
        "{CUSTOM_PREFIX}{}",
        "N".repeat(MAX_TYPE_NAME - CUSTOM_PREFIX.len())
    );

    // (case, the items the put carries, the type the refusal must name)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a plain custom type",
            json!([item_with_context(
                "Custom:MyType",
                json!({ "ExecutionId": "f8b1a0c4" })
            )]),
            "Custom:MyType".to_string(),
        ),
        (
            "a name carrying punctuation",
            json!([item_with_context(
                "Custom:my-type.v2/east",
                json!({ "ExecutionType": "Command" })
            )]),
            "Custom:my-type.v2/east".to_string(),
        ),
        (
            "a name at the length its shape admits",
            json!([item_with_context(&padded, json!({ "ComplianceType": "Custom:X" }))]),
            padded.clone(),
        ),
        (
            "several properties on the only item",
            json!([item_with_context(
                "Custom:Several",
                json!({
                    "ExecutionId": "f8b1a0c4",
                    "ExecutionType": "Command",
                    "ComplianceType": "Custom:RackCompliance",
                })
            )]),
            "Custom:Several".to_string(),
        ),
        (
            // The type the refusal names is the one of the OFFENDING item, not of the first.
            "the second item of two carries it",
            json!([
                item("Custom:First", json!([{ "RackLocation": "Bay A" }])),
                item_with_context("Custom:Second", json!({ "ExecutionId": "f8b1a0c4" })),
            ]),
            "Custom:Second".to_string(),
        ),
    ];

    for (case, items, named) in rows {
        let router = service();
        let (status, body) = put(&router, REGION, NODE, items).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "UnsupportedInventoryItemContextException"),
            "case {case:?}: expected the put to be refused, got {status} with {body}"
        );
        let wanted = unsupported_context(&named);
        assert_eq!(
            error_message(&body),
            wanted,
            "case {case:?}: expected {wanted:?}, got {body}"
        );
        assert_eq!(
            body["TypeName"].as_str(),
            Some(named.as_str()),
            "case {case:?}: expected the error to name that type in its own member, got {body}"
        );
    }
}
