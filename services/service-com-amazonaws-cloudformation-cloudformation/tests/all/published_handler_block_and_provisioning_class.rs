// SPDX-License-Identifier: CC0-1.0

//! What the registry publishes about a resource type's HANDLERS, and the provisioning class it
//! reports and narrows a listing by.
//!
//! The rule every case here holds the service to: **the registry reports a published resource
//! type's handler block as the `handlers` member of its `Schema` — one entry per event that
//! type's resource provider answers, each declaring the `permissions` that handler requires —
//! and reports the type's `ProvisioningType` from which of those events the block declares:
//! `NON_PROVISIONABLE` for a block missing any of create, read and delete, `FULLY_MUTABLE` for
//! one that declares an update handler beside them, and `IMMUTABLE` for one that declares them
//! WITHOUT an update handler. `ListTypes` narrowed by `ProvisioningType` reports exactly the
//! records in the class it names, so the listing and the detailed read cannot disagree about
//! one type.**
//!
//! Why each half matters. The `handlers` block is what a client reads to learn which actions a
//! type supports and which IAM actions a least-privilege role for them has to carry: a block
//! with no `permissions` leaves a caller unable to build that role, and no block at all leaves
//! it unable to tell a type whose provider answers an event from one whose provider does not.
//! The class is the documented way to discover which types can be patched in place: with the
//! `IMMUTABLE` listing empty a caller concludes no type in the account must be replaced and
//! plans in-place updates for types that cannot take one.
//!
//! The tables are not written here: they are EVERY type whose handler block
//! `service_common::cfn_provisioning` records — the one catalogue the registry reports a type's
//! `handlers` and class from — so the rows differ along the owning service, along WHICH events
//! the block declares (every one, every one but `update`, every one but `list`, neither, none
//! at all) and therefore along all three provisioning classes. `published_type_schema` is the
//! sibling suite about the rest of that document, and `public_resource_type_records` about the
//! types the registry holds a record for at all.

use std::collections::BTreeSet;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use service_common::cfn_provisioning::{
    declared_handler_block, handler, handler_catalogued_resource_types, ALL_HANDLERS,
    PROVISIONING_HANDLERS,
};

use super::harness::{call, member, router, xml_blocks, xml_text, xml_texts};

/// The values the modelled `ProvisioningType` enum admits, spelled out rather than read from
/// the crate: "FULLY_MUTABLE | IMMUTABLE | NON_PROVISIONABLE"
/// (`smithy_query(query="shape", shape="ProvisioningType")`).
const FULLY_MUTABLE: &str = "FULLY_MUTABLE";
const IMMUTABLE: &str = "IMMUTABLE";
const NON_PROVISIONABLE: &str = "NON_PROVISIONABLE";

/// The scope the published records of every account's registry are in.
const PUBLIC: &str = "PUBLIC";

/// The extension kind a resource type is of.
const RESOURCE: &str = "RESOURCE";

/// The largest page the model admits, so a walk of a class takes as few calls as it can.
const LARGEST_PAGE: &str = "100";

/// The class the rule gives a handler block: the reading of `ProvisioningType` the member's own
/// documentation states, applied to the events the block declares.
fn class_of(handlers: &[&str]) -> &'static str {
    if !PROVISIONING_HANDLERS
        .iter()
        .all(|required| handlers.contains(required))
    {
        NON_PROVISIONABLE
    } else if handlers.contains(&handler::UPDATE) {
        FULLY_MUTABLE
    } else {
        IMMUTABLE
    }
}

/// Every type the workspace records a handler block for, with the events that block declares.
fn recorded_blocks() -> Vec<(&'static str, Vec<&'static str>)> {
    handler_catalogued_resource_types()
        .map(|type_name| {
            let block = declared_handler_block(type_name)
                .unwrap_or_else(|| panic!("{type_name} must have a recorded handler block"));
            (
                type_name,
                block.iter().map(|declared| declared.handler).collect(),
            )
        })
        .collect()
}

/// `DescribeType` for one published resource type, which must be served.
async fn describe_type(router: &MultiServiceRouter, type_name: &str) -> String {
    let (status, body) = call(
        router,
        "DescribeType",
        &[member("Type", RESOURCE), member("TypeName", type_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {type_name:?}: expected HTTP 200 from DescribeType, got {status} with {body}"
    );
    body
}

/// The `<Schema>` of a read, parsed.
fn schema_of(case: &str, body: &str) -> Value {
    let schema = xml_text(body, "Schema")
        .unwrap_or_else(|| panic!("case {case:?}: expected a <Schema>, got {body}"));
    serde_json::from_str(&schema).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the schema to be JSON, got {schema:?} ({error})")
    })
}

/// Every `TypeName` a listing narrowed to `provisioning_type` reports, walked page by page
/// until the listing ends — the pages of one listing partition it, so the set is what the
/// registry holds in that class.
async fn public_resource_types_in(
    router: &MultiServiceRouter,
    provisioning_type: &str,
) -> BTreeSet<String> {
    let mut listed: BTreeSet<String> = BTreeSet::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut members = vec![
            member("Type", RESOURCE),
            member("Visibility", PUBLIC),
            member("ProvisioningType", provisioning_type),
            member("MaxResults", LARGEST_PAGE),
        ];
        if let Some(token) = token.as_deref() {
            members.push(member("NextToken", token));
        }
        let (status, body) = call(router, "ListTypes", &members).await;
        assert_eq!(
            status, 200,
            "case {provisioning_type:?}: expected HTTP 200 from ListTypes page {pages}, got \
             {status} with {body}"
        );
        if let Some(element) = xml_blocks(&body, "TypeSummaries").into_iter().next() {
            for summary in xml_blocks(&element, "member") {
                if let Some(type_name) = xml_text(&summary, "TypeName") {
                    listed.insert(type_name);
                }
            }
        }
        token = xml_text(&body, "NextToken");
        pages += 1;
        assert!(
            pages < 1_000,
            "case {provisioning_type:?}: the listing did not end within {pages} pages"
        );
        if token.is_none() {
            return listed;
        }
    }
}

/// Every recorded handler block is published as the type's `handlers`, each handler with the
/// permissions it requires, and the permissions the read reports are the union of those lists.
#[tokio::test]
async fn a_recorded_handler_block_is_published_with_each_handlers_permissions() {
    let router = router();
    let recorded = recorded_blocks();
    assert!(
        recorded.len() > 1,
        "expected the workspace to record a handler block for more than one type, got {recorded:?}"
    );
    // The rows must span a block that declares EVERY event and one that declares none, or the
    // table would say nothing about either end of the rule.
    assert!(
        recorded
            .iter()
            .any(|(_, handlers)| handlers.len() == ALL_HANDLERS.len()),
        "expected a recorded type whose provider answers every event, got {recorded:?}"
    );
    assert!(
        recorded.iter().any(|(_, handlers)| handlers.is_empty()),
        "expected a recorded type whose provider declares no handler, got {recorded:?}"
    );

    for (type_name, handlers) in &recorded {
        let body = describe_type(&router, type_name).await;
        let schema = schema_of(type_name, &body);
        let block = schema.get("handlers").and_then(Value::as_object);
        if handlers.is_empty() {
            // A type with no handler package states no block at all: an empty one would be a
            // claim about a member its schema does not carry.
            assert!(
                block.is_none(),
                "case {type_name:?}: a type whose provider declares no handler must state no \
                 handlers member, got {schema:?}"
            );
        } else {
            let block = block.unwrap_or_else(|| {
                panic!("case {type_name:?}: expected a handlers block, got {schema:?}")
            });
            let declared: Vec<&String> = block.keys().collect();
            let mut expected: Vec<&&str> = handlers.iter().collect();
            expected.sort_unstable();
            let mut named: Vec<&String> = declared.clone();
            named.sort();
            assert_eq!(
                named.iter().map(|name| name.as_str()).collect::<Vec<&str>>(),
                expected.iter().map(|name| **name).collect::<Vec<&str>>(),
                "case {type_name:?}: expected the handlers {expected:?}, got {declared:?} in \
                 {schema:?}"
            );
            // Each handler states what it needs to run, as the IAM actions of the calls it
            // makes: a block without them is a block no role can be built from.
            for one in handlers {
                let permissions = block
                    .get(*one)
                    .and_then(|declared| declared.get("permissions"))
                    .and_then(Value::as_array)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {type_name:?}/{one:?}: expected the handler to declare its \
                             permissions, got {schema:?}"
                        )
                    });
                assert!(
                    !permissions.is_empty(),
                    "case {type_name:?}/{one:?}: expected at least one permission, got {schema:?}"
                );
                for permission in permissions {
                    let action = permission.as_str().unwrap_or_default();
                    let (prefix, operation) = action.split_once(':').unwrap_or_default();
                    assert!(
                        !prefix.is_empty() && !operation.is_empty(),
                        "case {type_name:?}/{one:?}: expected {action:?} to be an IAM action of \
                         the form <service prefix>:<operation name>, got {schema:?}"
                    );
                }
            }
            // And what the read reports as the permissions of the extension is the UNION of
            // those lists, so the two halves of one record cannot disagree.
            let union: BTreeSet<String> = handlers
                .iter()
                .flat_map(|one| {
                    block
                        .get(*one)
                        .and_then(|declared| declared.get("permissions"))
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                })
                .filter_map(|permission| permission.as_str().map(str::to_string))
                .collect();
            let element = xml_blocks(&body, "SchemaHandlerPermissions")
                .into_iter()
                .next()
                .unwrap_or_else(|| {
                    panic!("case {type_name:?}: expected a SchemaHandlerPermissions, got {body}")
                });
            let reported: Vec<String> = xml_texts(&element, "member");
            assert_eq!(
                reported,
                union.iter().cloned().collect::<Vec<String>>(),
                "case {type_name:?}: expected the reported permissions to be the union of the \
                 block's, got {reported:?} from {body}"
            );
        }

        // The class the same read reports is the one the block decides.
        let expected = class_of(handlers);
        let reported = xml_text(&body, "ProvisioningType");
        assert_eq!(
            reported.as_deref(),
            Some(expected),
            "case {type_name:?}: expected <ProvisioningType> {expected:?} for the handler block \
             {handlers:?}, got {reported:?}"
        );
    }
}

/// A listing narrowed by `ProvisioningType` reports a recorded type exactly when that type's
/// handler block puts it in the class the request named.
#[tokio::test]
async fn a_listing_narrowed_by_provisioning_type_reports_the_types_of_that_class() {
    let router = router();
    let recorded = recorded_blocks();

    for class in [IMMUTABLE, FULLY_MUTABLE, NON_PROVISIONABLE] {
        let listed = public_resource_types_in(&router, class).await;
        let of_this_class: Vec<&&str> = recorded
            .iter()
            .filter(|(_, handlers)| class_of(handlers) == class)
            .map(|(type_name, _)| type_name)
            .collect();
        assert!(
            !of_this_class.is_empty(),
            "case {class:?}: expected the handler catalogue to record a type in this class"
        );
        for (type_name, handlers) in &recorded {
            let belongs = class_of(handlers) == class;
            assert_eq!(
                listed.contains(*type_name),
                belongs,
                "case {class:?}/{type_name:?}: the handler block {handlers:?} puts the type \
                 {} this class, and the listing of {} records says otherwise",
                if belongs { "in" } else { "outside" },
                listed.len()
            );
        }
    }
}
