// SPDX-License-Identifier: CC0-1.0

//! Which pairs of crawler policies `CreateCrawler` will register.
//!
//! RULE: an incremental crawl reads "only folders that were added since the last crawler run"
//! (`RecrawlPolicy$RecrawlBehavior`), so it sees a fraction of the dataset and cannot be the
//! source of a table's schema: a create stating that recrawl behaviour together with a
//! schema-change policy that writes what the crawl finds into the catalog's tables
//! (`UpdateBehavior` `UPDATE_IN_DATABASE`) asks for two settings that exclude each other and is
//! refused with the operation's modelled `InvalidInputException`, registering nothing — while
//! either setting beside any other value of the other one is registered and read back.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows span the product of the two policies: every modelled `RecrawlBehavior`
//! (`CRAWL_EVERYTHING`, `CRAWL_NEW_FOLDERS_ONLY`, `CRAWL_EVENT_MODE` — the generated
//! `RECRAWL_BEHAVIOR_VALUES`, `smithy_query shape=RecrawlBehavior`) against every modelled
//! `UpdateBehavior` (`LOG`, `UPDATE_IN_DATABASE`, `smithy_query shape=UpdateBehavior`), plus
//! the writes that state one policy and not the other.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The IAM role every create below names.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/AWSGlueServiceRole-test";

/// Every `RecrawlBehavior` the model publishes. Source: the generated
/// `RECRAWL_BEHAVIOR_VALUES` (`smithy_query shape=RecrawlBehavior`).
const RECRAWL_BEHAVIORS: [&str; 3] = [
    "CRAWL_EVENT_MODE",
    "CRAWL_EVERYTHING",
    "CRAWL_NEW_FOLDERS_ONLY",
];

/// Every `UpdateBehavior` the model publishes. Source: the generated `UPDATE_BEHAVIOR_VALUES`
/// (`smithy_query shape=UpdateBehavior`).
const UPDATE_BEHAVIORS: [&str; 2] = ["LOG", "UPDATE_IN_DATABASE"];

/// Every `DeleteBehavior` the model publishes. Source: the generated `DELETE_BEHAVIOR_VALUES`
/// (`smithy_query shape=DeleteBehavior`). The delete behaviour is no part of the rule, so each
/// row of the table below pairs its update behaviour with one of these in turn, which is what
/// shows the refusal turns on the UPDATE behaviour alone.
const DELETE_BEHAVIORS: [&str; 3] = ["DELETE_FROM_DATABASE", "DEPRECATE_IN_DATABASE", "LOG"];

/// A `CreateCrawler` body naming the required members, plus whatever `extra` adds.
fn crawler_body(name: &str, extra: Value) -> Value {
    let mut body = json!({
        "Name": name,
        "Role": ROLE,
        "DatabaseName": "analytics",
        "Targets": { "S3Targets": [{ "Path": "s3://crawler-bucket/data/" }] },
    });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            body[member] = value.clone();
        }
    }
    body
}

/// The `Crawler` structure `GetCrawler` reports for `name`.
async fn get_crawler(router: &MultiServiceRouter, name: &str) -> Value {
    let body = ok(router, "GetCrawler", &json!({ "Name": name })).await;
    body.get("Crawler")
        .cloned()
        .unwrap_or_else(|| panic!("GetCrawler must report a Crawler, got {body}"))
}

/// The policies a create states, as the members it carries.
fn policies(recrawl: &str, update: &str, delete: &str) -> Value {
    json!({
        "RecrawlPolicy": { "RecrawlBehavior": recrawl },
        "SchemaChangePolicy": { "UpdateBehavior": update, "DeleteBehavior": delete },
    })
}

/// Every pair of policies, with the pair that excludes itself refused and every other pair
/// registered and reported back unchanged.
#[tokio::test]
async fn a_create_states_a_recrawl_behaviour_its_schema_change_policy_can_hold() {
    let router = emulator();

    let mut index = 0usize;
    for recrawl in RECRAWL_BEHAVIORS {
        for update in UPDATE_BEHAVIORS {
            for delete in DELETE_BEHAVIORS {
                let case = format!("{recrawl} beside {update}/{delete}");
                let name = format!("policy-crawler-{index}");
                index += 1;
                let body = crawler_body(&name, policies(recrawl, update, delete));
                let excluded =
                    recrawl == "CRAWL_NEW_FOLDERS_ONLY" && update == "UPDATE_IN_DATABASE";

                if excluded {
                    let (status, answer) = call(&router, "CreateCrawler", &body).await;
                    assert_eq!(
                        status, 400,
                        "case {case:?}: the create must be refused with 400, got {status} \
                         with {answer}"
                    );
                    assert!(
                        error_code(&answer).ends_with("InvalidInputException"),
                        "case {case:?}: expected InvalidInputException, got {}",
                        error_code(&answer)
                    );
                    assert_eq!(
                        error_message(&answer),
                        messages::INCREMENTAL_CRAWL_CANNOT_REWRITE_TABLES,
                        "case {case:?}: expected the service's own wording, got {:?}",
                        error_message(&answer)
                    );
                    // Nothing was registered: the name is still free.
                    let (status, answer) =
                        call(&router, "GetCrawler", &json!({ "Name": &name })).await;
                    assert_eq!(
                        status, 400,
                        "case {case:?}: the refused create registered nothing, got {status} \
                         with {answer}"
                    );
                    assert!(
                        error_code(&answer).ends_with("EntityNotFoundException"),
                        "case {case:?}: expected the crawler to be absent, got {}",
                        error_code(&answer)
                    );
                    continue;
                }

                ok(&router, "CreateCrawler", &body).await;
                let stored = get_crawler(&router, &name).await;
                assert_eq!(
                    stored.pointer("/RecrawlPolicy/RecrawlBehavior").and_then(Value::as_str),
                    Some(recrawl),
                    "case {case:?}: the create must store the recrawl behaviour it was sent, \
                     got {stored}"
                );
                assert_eq!(
                    stored
                        .pointer("/SchemaChangePolicy/UpdateBehavior")
                        .and_then(Value::as_str),
                    Some(update),
                    "case {case:?}: the create must store the update behaviour it was sent, \
                     got {stored}"
                );
            }
        }
    }
}

/// A create that states only ONE of the two policies states no pair that excludes itself, so
/// it is registered: the member it left out is no behaviour the request asked for.
#[tokio::test]
async fn a_create_stating_one_policy_alone_is_registered() {
    let router = emulator();

    // (case, the policy members the create carries)
    let rows: &[(&str, Value)] = &[
        (
            "the incremental recrawl behaviour with no schema-change policy",
            json!({ "RecrawlPolicy": { "RecrawlBehavior": "CRAWL_NEW_FOLDERS_ONLY" } }),
        ),
        (
            "a schema-change policy that rewrites tables with no recrawl policy",
            json!({ "SchemaChangePolicy": { "UpdateBehavior": "UPDATE_IN_DATABASE" } }),
        ),
        (
            "the incremental recrawl behaviour beside a delete behaviour alone",
            json!({
                "RecrawlPolicy": { "RecrawlBehavior": "CRAWL_NEW_FOLDERS_ONLY" },
                "SchemaChangePolicy": { "DeleteBehavior": "DELETE_FROM_DATABASE" },
            }),
        ),
        ("neither policy", json!({})),
    ];

    for (index, (case, members)) in rows.iter().enumerate() {
        let name = format!("partial-policy-crawler-{index}");
        ok(
            &router,
            "CreateCrawler",
            &crawler_body(&name, members.clone()),
        )
        .await;
        let stored = get_crawler(&router, &name).await;
        assert_eq!(
            stored.get("Name").and_then(Value::as_str),
            Some(name.as_str()),
            "case {case:?}: the create must register the crawler, got {stored}"
        );
    }
}
