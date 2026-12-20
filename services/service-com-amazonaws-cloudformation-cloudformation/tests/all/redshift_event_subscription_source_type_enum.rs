// SPDX-License-Identifier: CC0-1.0

//! The KIND OF SOURCE an event notification subscription publishes events for, held to the set
//! its resource type's registry schema states — refused BEFORE anything is provisioned, and the
//! refusal readable as the operation's own validation event.
//!
//! The rule under test: **a declared property value outside the `enum` its resource type's
//! registry schema states for that property fails the stage that runs before any provider is
//! invoked, which records one `VALIDATION_ERROR` operation event for the resource that declared
//! it — `PROPERTY_VALIDATION`, `FAILED`, handled by `FAIL`, the reason `<value> is not a valid
//! enum value. Supported values: [<the set>]` and the JSON pointer of the property in the
//! submitted template — and the stack rolls back having created nothing; a value the set admits
//! passes the stage and the declaration goes on to the service that owns the resource.**
//!
//! The rows differ along what the rule generalises over: how the stated value differs from one
//! the schema states (a kind of source the set does not carry at all, a spelling differing only
//! in case, another service's spelling of the same idea, the empty value), WHICH value of the set
//! is stated (the first, one in the middle, the last — including ones the report leading here did
//! not cite), and a declaration stating no kind of source at all, which carries no value for this
//! question to judge.
//!
//! Amazon Redshift itself is not mounted beside CloudFormation in this crate's harness, so what
//! an ADMITTED row shows is that the stage let the declaration through to provisioning: the
//! resource reports events of its own and no validation result at all. That the subscription is
//! then really created in that service is
//! `core/router/tests/all/cloudformation_provisions_redshift_event_subscriptions.rs`, where the
//! three crates are mounted together.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::enum_properties::{
    enum_failure_reason, ENUM_PROPERTIES, REDSHIFT_EVENT_SUBSCRIPTION_SOURCE_TYPE_VALUES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::PROPERTY_VALIDATION;
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack_status, xml_blocks, xml_text, REGION,
};

/// The resource type every body below declares, and the logical id it declares it under.
const EVENT_SUBSCRIPTION: &str = "AWS::Redshift::EventSubscription";
const DECLARED: &str = "Subscription";

/// The property whose value set the type's schema states.
const SOURCE_TYPE: &str = "SourceType";

/// The `EventType` a validation result is reported under, from the model's own `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// `OperationEvent$ValidationStatus` for a validation the declaration did not pass, and
/// `OperationEvent$ValidationFailureMode` for one whose failure was handled by FAILING the
/// operation.
const FAILED: &str = "FAILED";
const FAIL: &str = "FAIL";

/// An Amazon SNS topic ARN of the form a subscription publishes to, for the declarations below
/// to name.
const TOPIC_ARN: &str = "arn:aws:sns:us-east-1:000000000000:redshift-events";

/// One row: the property document a template declares for the subscription, and the value the
/// stage must refuse — `None` for a document whose every judged value the set admits.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    properties: Value,
    refused: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        // The reported case: a kind of source the schema's set does not carry at all.
        Row {
            case: "a kind of source the schema does not state",
            stack_name: "subscription-source-type-unknown",
            properties: json!({
                "SubscriptionName": "events-unknown-source",
                "SnsTopicArn": TOPIC_ARN,
                "SourceType": "not-a-real-source-type",
                "EventCategories": ["monitoring"],
            }),
            refused: Some("not-a-real-source-type"),
        },
        // ...a value differing from one the schema states only in CASE: the set is the schema's
        // spelling, so this is as much outside it as a value it does not carry at all.
        Row {
            case: "a kind of source differing from one the schema states only in case",
            stack_name: "subscription-source-type-cased",
            properties: json!({
                "SubscriptionName": "events-cased-source",
                "SnsTopicArn": TOPIC_ARN,
                "SourceType": "Cluster",
            }),
            refused: Some("Cluster"),
        },
        // ...another service's spelling of the same idea, which this type's schema does not state.
        Row {
            case: "a kind of source another service's subscriptions are scoped to",
            stack_name: "subscription-source-type-foreign",
            properties: json!({
                "SubscriptionName": "events-foreign-source",
                "SnsTopicArn": TOPIC_ARN,
                "SourceType": "db-instance",
            }),
            refused: Some("db-instance"),
        },
        // ...and the empty value, which is no value of the set either.
        Row {
            case: "a kind of source stated as the empty value",
            stack_name: "subscription-source-type-empty",
            properties: json!({
                "SubscriptionName": "events-empty-source",
                "SnsTopicArn": TOPIC_ARN,
                "SourceType": "",
            }),
            refused: Some(""),
        },
        // The FIRST value of the set, which is the one the report leading here cited.
        Row {
            case: "a subscription scoped to the clusters of the account",
            stack_name: "subscription-source-type-cluster",
            properties: json!({
                "SubscriptionName": "events-cluster-source",
                "SnsTopicArn": TOPIC_ARN,
                "SourceType": "cluster",
                "EventCategories": ["monitoring"],
            }),
            refused: None,
        },
        // ...one in the MIDDLE of it and the LAST of it, neither of which that report cited.
        Row {
            case: "a subscription scoped to the cluster security groups of the account",
            stack_name: "subscription-source-type-security-group",
            properties: json!({
                "SubscriptionName": "events-security-group-source",
                "SnsTopicArn": TOPIC_ARN,
                "SourceType": "cluster-security-group",
            }),
            refused: None,
        },
        Row {
            case: "a subscription scoped to the scheduled actions of the account",
            stack_name: "subscription-source-type-scheduled-action",
            properties: json!({
                "SubscriptionName": "events-scheduled-action-source",
                "SnsTopicArn": TOPIC_ARN,
                "SourceType": "scheduled-action",
            }),
            refused: None,
        },
        // A declaration stating no kind of source at all carries no value for this question to
        // judge, so the stage reports nothing about it.
        Row {
            case: "a subscription stating no kind of source at all",
            stack_name: "subscription-source-type-absent",
            properties: json!({
                "SubscriptionName": "events-no-source",
                "SnsTopicArn": TOPIC_ARN,
                "EventCategories": ["monitoring"],
            }),
            refused: None,
        },
    ]
}

/// The set the catalogue the stage judges against holds for the property, read from that
/// catalogue rather than restated here, so the suite and the rule cannot drift apart.
fn stated_values() -> &'static [&'static str] {
    ENUM_PROPERTIES
        .iter()
        .find(|row| row.resource_type == EVENT_SUBSCRIPTION && row.property == [SOURCE_TYPE])
        .map(|row| row.values)
        .unwrap_or_else(|| panic!("the value set of {EVENT_SUBSCRIPTION} {SOURCE_TYPE} is catalogued"))
}

/// The validation RESULTS the operation's own events report for `stack`: one tuple per event
/// carrying a validation, in the order they are reported, read across every page.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String, String, String, String)> {
    let mut found = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut members = vec![member("StackName", stack)];
        if let Some(token) = &next {
            members.push(member("NextToken", token));
        }
        let (code, body) = call(router, "DescribeEvents", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the operation's events must be readable, got {code} {body}"
        );
        found.extend(
            xml_blocks(&body, "member")
                .iter()
                .filter(|event| xml_text(event, "EventType").as_deref() == Some(VALIDATION_ERROR))
                .map(|event| {
                    (
                        xml_text(event, "LogicalResourceId").unwrap_or_default(),
                        xml_text(event, "ValidationName").unwrap_or_default(),
                        xml_text(event, "ValidationStatus").unwrap_or_default(),
                        xml_text(event, "ValidationFailureMode").unwrap_or_default(),
                        xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                        xml_text(event, "ValidationPath").unwrap_or_default(),
                    )
                }),
        );
        next = xml_text(&body, "NextToken");
        if next.is_none() {
            return found;
        }
    }
}

/// How many events `stack` recorded about the resource it declared, which is how a declaration
/// refused before provisioning is told from one that went on to it: the refused operation asks
/// nothing of the service that owns the resource, so that resource reports no event at all.
async fn resource_events(router: &MultiServiceRouter, case: &str, stack: &str) -> usize {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "LogicalResourceId").as_deref() == Some(DECLARED))
        .count()
}

/// Every row: a kind of source the type's schema does not state fails the stack before anything
/// is provisioned — the one validation result naming the resource, the rejected value, the set
/// and the property's own pointer, and no event about the resource at all — while a value the set
/// admits passes the stage and reaches provisioning.
#[tokio::test]
async fn a_source_type_outside_its_schemas_enum_fails_property_validation() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let template = json!({
            "Resources": {
                DECLARED: { "Type": EVENT_SUBSCRIPTION, "Properties": row.properties }
            }
        })
        .to_string();

        let (code, created) = create_stack(&router, row.stack_name, &template, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the body declares a type AWS publishes \
             — got {code} {created}"
        );

        let settled = settled_stack_status(case, &router, REGION, row.stack_name).await;
        let results = validation_results(&router, case, row.stack_name).await;
        let events = resource_events(&router, case, row.stack_name).await;
        let Some(judged) = row.refused else {
            assert!(
                results.is_empty(),
                "case {case:?}: expected a value the set admits to pass the stage, got {results:?}"
            );
            assert!(
                events > 0,
                "case {case:?}: expected the admitted declaration to reach provisioning, got no \
                 event about the resource"
            );
            continue;
        };
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected a value outside the set to roll the stack back, got \
             {settled:?}"
        );
        assert_eq!(
            results,
            vec![(
                DECLARED.to_string(),
                PROPERTY_VALIDATION.to_string(),
                FAILED.to_string(),
                FAIL.to_string(),
                enum_failure_reason(judged, stated_values()),
                format!("/Resources/{DECLARED}/Properties/{SOURCE_TYPE}"),
            )],
            "case {case:?}: expected the one validation result the refused value owes, got \
             {results:?}"
        );
        assert_eq!(
            events, 0,
            "case {case:?}: a refusal before provisioning must record no event about the \
             resource, got {events} of them"
        );
    }
}

/// The set the stage holds the property to is the one the owning service's own API states for it,
/// in that enum's declaration order — which is the order a refusal lists it back in.
#[test]
fn the_stated_kinds_of_source_are_the_owning_apis_own_enum() {
    let catalogued = stated_values();
    assert_eq!(
        catalogued, REDSHIFT_EVENT_SUBSCRIPTION_SOURCE_TYPE_VALUES,
        "expected the catalogue to hold the schema's set, got {catalogued:?}"
    );
    // The sentence lists the set in that order, which is what a template author acts on.
    let reason = enum_failure_reason("not-a-real-source-type", catalogued);
    assert_eq!(
        reason,
        format!(
            "not-a-real-source-type is not a valid enum value. Supported values: [{}]",
            catalogued.join(", ")
        ),
        "expected the schema validator's sentence, got {reason:?}"
    );
}
