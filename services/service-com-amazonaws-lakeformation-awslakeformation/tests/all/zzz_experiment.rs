// SPDX-License-Identifier: CC0-1.0

//! End-to-end suite for what the per-operation refusal layer does with a request it does NOT
//! refuse: nothing at all.
//!
//! RULE: the layer that states this service's own pre-handler refusals
//! (`src/service/modelled_input_refusal.rs`) answers only a request the model's own
//! constraints refuse. Every other request is handed to the operation's own handler, which
//! runs the whole framework sequence over the same bytes — so a request that breaks no
//! modelled rule is served exactly as it was before that layer existed, and what it wrote is
//! readable back.
//!
//! The rows span the members that layer reads: the account id a registration names (the class
//! it carries in the modelled error shape) and the description an LF-Tag expression carries
//! (the class whose clause it quotes in full), each at a value the model admits.

use serde_json::{json, Value};

use crate::glue_catalog::{account_catalog, emulator, lake_formation as call};

#[tokio::test]
async fn a_request_the_refusal_layer_does_not_refuse_is_served_by_the_handler() {
    // Rows differ along the value the member carries, each inside what the model admits: an
    // account id of exactly twelve digits, and a registration that names no account at all —
    // which takes the caller's own ("the Amazon Web Services account that owns the Glue
    // tables associated with specific Amazon S3 locations").
    let cases: Vec<(&str, &str, Option<String>, String)> = vec![
        (
            "an account id of twelve digits",
            "arn:aws:s3:::stated-owner/",
            Some("210987654321".to_string()),
            "210987654321".to_string(),
        ),
        (
            "no account named at all",
            "arn:aws:s3:::defaulted-owner/",
            None,
            account_catalog(),
        ),
    ];

    let router = emulator();
    for (case, resource_arn, stated, expected) in &cases {
        let mut body = json!({
            "ResourceArn": resource_arn,
            "UseServiceLinkedRole": true,
        });
        if let Some(account) = stated {
            body["ExpectedResourceOwnerAccount"] = json!(account);
        }
        let (status, payload) = call(&router, "RegisterResource", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the registration to be served, got {status} {payload:?}"
        );

        // The proof of the write: the registration reads back carrying that account.
        let (status, described) = call(
            &router,
            "DescribeResource",
            &json!({ "ResourceArn": resource_arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeResource to answer 200, got {status} {described:?}"
        );
        assert_eq!(
            described
                .get("ResourceInfo")
                .and_then(|info| info.get("ExpectedResourceOwnerAccount"))
                .and_then(Value::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected the registration to report the account it was made \
             with, got {described:?}"
        );
    }
}

#[tokio::test]
async fn a_description_the_model_admits_reaches_the_handler() {
    // The other member the layer reads, at the two values the model's `@length(min: 0, max:
    // 2048)` admits at its edges: none at all and exactly the maximum. Neither is refused by
    // the layer, so each reaches a handler — `CreateLFTagExpression` is scaffolded, so the
    // answer a request that passes every modelled constraint earns from it today is the
    // framework's 501 `NotImplemented`, not a 400.
    let cases: Vec<(&str, Option<String>)> = vec![
        ("no description at all", None),
        ("a description at the modelled maximum", Some("d".repeat(2048))),
    ];

    let router = emulator();
    for (case, description) in &cases {
        let mut body = json!({
            "Name": "weekly-report",
            "Expression": [{ "TagKey": "team", "TagValues": ["eng"] }],
        });
        if let Some(description) = description {
            body["Description"] = json!(description);
        }
        let (status, payload) = call(&router, "CreateLFTagExpression", &body).await;
        assert_eq!(
            status, 501,
            "case {case:?}: a value the model admits must reach the handler, got {payload:?}"
        );
    }
}
