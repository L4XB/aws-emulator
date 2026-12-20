// SPDX-License-Identifier: CC0-1.0

//! The `HandlerErrorCode` an `AWS::RDS::EventSubscription` whose declared event CATEGORY the
//! relational front door publishes none of for the declared source type is reported under, end
//! to end over the awsQuery wire.
//!
//! RULE under test: **the `AWS::RDS::EventSubscription` provider maps NONE of the exception
//! Amazon RDS answers for an event category that service publishes none of for the declared
//! source type, so the plugin that provider is written against reports the failure under its
//! own INTERNAL-FAILURE class rather than under the class that error code falls in — whichever
//! category and whichever source type the declaration named — while a refusal of that provider
//! carrying ANY OTHER code keeps the class its own code falls in.** The class is decided by the
//! CODE the owning service answered and never by the message it worded, and the quoted message
//! stays that service's own: it names the category it refused and the source type it refused it
//! for, each taken from the declaration.
//!
//! Why it matters: `HandlerErrorCode` is the machine-readable half of a CloudFormation resource
//! failure, and it is what a client branches on. Tooling that reads a missing-resource class
//! re-resolves or skips a dependency it believes vanished, so a provider fault filed under that
//! class sends every retry and triage decision down the wrong branch — and a rollback report
//! that asserts on the class cannot pass at all.
//!
//! The rows differ along what the rule generalises over: WHICH source type the declaration
//! scopes the subscription to, WHICH of that type's unpublished categories it names, and WHERE
//! in the declared list that category sits (alone, or after one the type does publish). The
//! contrast row is the same provider refused under ANOTHER code — a well-formed topic ARN
//! Amazon SNS holds no topic for, which that service's model answers under a code of its own at
//! the same HTTP status — and it keeps the class that code falls in, which is what makes the
//! mapping above per code rather than per provider. The accepted control deploys the same
//! template with a category the source type DOES publish and reads the subscription back
//! through Amazon RDS's own `DescribeEventSubscriptions`.
//!
//! Nothing here waits out a span: every case waits for the CONDITION — the stack settled, the
//! resource's event recorded — so what it observes never depends on how fast the host runs.

use service_com_amazonaws_cloudformation_cloudformation::ops::types::HANDLER_ERROR_CODE_VALUES;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{
    create_stack, failed_resource_reason, quoted_and_class, settled_stack_status, xml_text, REGION,
};
use crate::stack_lifecycle::{rds, router, ACCOUNT_ID};

/// The logical id of the topic every template declares and of the subscription declared on it.
const TOPIC_ID: &str = "Topic";
const SUBSCRIPTION_ID: &str = "EventSub";

/// The `HandlerErrorCode` class the registry plugin falls back to for an exception it has no
/// mapping for, and the class a refusal naming a resource that is NOT THERE falls in — both
/// values of the model's own `HandlerErrorCode` enum, which
/// [`every_class_these_rows_expect_is_one_the_model_declares`] holds them to.
const INTERNAL_FAILURE: &str = "InternalFailure";
const NOT_FOUND: &str = "NotFound";

/// What one row declares and what its failed resource must report.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `SourceType` the declaration scopes the subscription to.
    source_type: &'static str,
    /// The categories the declaration names, in the order it names them.
    categories: &'static [&'static str],
    /// The topic the declaration's `SnsTopicArn` names: the stack's OWN topic (`None`), or a
    /// well-formed ARN Amazon SNS holds no topic for.
    absent_topic: Option<&'static str>,
    /// The `HandlerErrorCode` class the failure must be reported under.
    class: &'static str,
}

/// The categories a source type publishes are recorded behaviour, read here from the ONE
/// catalogue the relational front door answers `DescribeEventCategories` from
/// (`service_common::rds_event_categories::EVENT_CATEGORIES`) — so a row naming a category that
/// catalogue publishes for its source type would be a row about an accepted subscription and is
/// refused by [`every_refused_row_names_a_category_its_source_type_does_not_publish`] instead of
/// silently passing.
fn published_for(source_type: &str) -> &'static [&'static str] {
    service_common::rds_event_categories::event_categories_of(source_type)
        .unwrap_or_else(|| panic!("{source_type:?} is a source type the catalogue publishes"))
}

const ROWS: &[Row] = &[
    Row {
        case: "a parameter group's subscription naming a category only an instance publishes",
        stack: "cfn-rds-events-parameter-group",
        source_type: "db-parameter-group",
        categories: &["backup"],
        absent_topic: None,
        class: INTERNAL_FAILURE,
    },
    Row {
        case: "a snapshot's subscription naming an unpublished category after a published one",
        stack: "cfn-rds-events-snapshot",
        source_type: "db-snapshot",
        categories: &["creation", "failover"],
        absent_topic: None,
        class: INTERNAL_FAILURE,
    },
    Row {
        case: "a cluster's subscription naming a category that control plane does not publish",
        stack: "cfn-rds-events-cluster",
        source_type: "db-cluster",
        categories: &["backup"],
        absent_topic: None,
        class: INTERNAL_FAILURE,
    },
    Row {
        case: "a proxy's subscription naming a category of another source type",
        stack: "cfn-rds-events-proxy",
        source_type: "db-proxy",
        categories: &["restoration"],
        absent_topic: None,
        class: INTERNAL_FAILURE,
    },
    Row {
        case: "the same provider refused for a topic Amazon SNS holds none of",
        stack: "cfn-rds-events-absent-topic",
        source_type: "db-cluster",
        // Every category this row names IS published for its source type, so the only thing
        // the owning service has to refuse is the topic the subscription would publish to.
        categories: &["failover"],
        absent_topic: Some("cfn-rds-events-no-such-topic"),
        class: NOT_FOUND,
    },
];

/// The template one row deploys: an Amazon SNS topic and a subscription over it, scoped to the
/// row's source type and categories.
///
/// `absent_topic` is the row's own: a subscription whose `SnsTopicArn` is a `Ref` to the topic
/// the stack created, or one naming a topic of the same account and Region that nothing holds.
fn template(row: &Row) -> String {
    let topic_arn = match row.absent_topic {
        // `arn:<partition>:sns:<region>:<account>:<topic name>`, the form an `SnsTopicArn`
        // takes — well formed, so what the owning service refuses is the TOPIC rather than the
        // value's shape.
        Some(name) => format!("\"arn:aws:sns:{REGION}:{ACCOUNT_ID}:{name}\""),
        None => format!("{{\"Ref\":\"{TOPIC_ID}\"}}"),
    };
    let categories: Vec<String> = row
        .categories
        .iter()
        .map(|category| format!("\"{category}\""))
        .collect();
    format!(
        r#"{{"Resources":{{
    "{TOPIC_ID}":{{"Type":"AWS::SNS::Topic","Properties":{{"TopicName":"{}-topic"}}}},
    "{SUBSCRIPTION_ID}":{{"Type":"AWS::RDS::EventSubscription","Properties":{{
      "SubscriptionName":"{}-sub",
      "SnsTopicArn":{topic_arn},
      "SourceType":"{}",
      "Enabled":true,
      "EventCategories":[{}]}}}}}}}}"#,
        row.stack,
        row.stack,
        row.source_type,
        categories.join(","),
    )
}

/// How the relational front door words the refusal of a category a source type publishes none
/// of: the fixed text `Category : `, ` not found for source type ` and the closing `.`, with the
/// category and the source type the DECLARATION named carried into it.
fn category_not_found(category: &str, source_type: &str) -> String {
    format!("Category : {category} not found for source type {source_type}.")
}

#[test]
fn every_class_these_rows_expect_is_one_the_model_declares() {
    for class in [INTERNAL_FAILURE, NOT_FOUND] {
        assert!(
            HANDLER_ERROR_CODE_VALUES.contains(&class),
            "case {class:?}: not a HandlerErrorCode the model declares, which are \
             {HANDLER_ERROR_CODE_VALUES:?}"
        );
    }
}

#[test]
fn every_refused_row_names_a_category_its_source_type_does_not_publish() {
    for row in ROWS {
        let published = published_for(row.source_type);
        let unpublished: Vec<&str> = row
            .categories
            .iter()
            .copied()
            .filter(|category| !published.contains(category))
            .collect();
        let expected = usize::from(row.absent_topic.is_none());
        assert_eq!(
            unpublished.len(),
            expected,
            "case {:?}: expected {expected} of {:?} to be outside the categories \
             {:?} publishes ({published:?}), got {unpublished:?}",
            row.case,
            row.categories,
            row.source_type,
        );
    }
}

#[tokio::test]
async fn an_undefined_category_is_reported_under_the_plugins_internal_failure_class() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let (code, created) = create_stack(&router, row.stack, &template(row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );

        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the refused declaration to roll the stack back, got \
             {settled:?}"
        );

        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            row.stack,
            SUBSCRIPTION_ID,
            resource_status::CREATE_FAILED,
        )
        .await;
        let (quoted, class) = quoted_and_class(case, &reason);
        assert_eq!(
            class, row.class,
            "case {case:?}: expected the failure filed under {:?}, got {class:?} in {reason:?}",
            row.class
        );

        // The quoted message is the owning service's own, and for a refused category it names
        // the category it refused and the source type it refused it for.
        if row.absent_topic.is_none() {
            let published = published_for(row.source_type);
            let refused = row
                .categories
                .iter()
                .find(|category| !published.contains(*category))
                .expect("a row whose declaration names an unpublished category");
            let sentence = category_not_found(refused, row.source_type);
            assert!(
                quoted.starts_with(&sentence),
                "case {case:?}: expected the refusal to open with {sentence:?}, got {quoted:?}"
            );
        }

        // Nothing the refused declaration asked for is left behind in the service that owns it.
        let (read_code, reported) = rds(
            &router,
            "DescribeEventSubscriptions",
            &[("SubscriptionName", &format!("{}-sub", row.stack))],
        )
        .await;
        assert_eq!(
            read_code, 404,
            "case {case:?}: expected the rolled-back subscription to be absent, got {read_code} \
             {reported}"
        );
    }
}

#[tokio::test]
async fn a_published_category_is_accepted_and_read_back_from_the_owning_service() {
    // The control: the same declaration with a category the source type DOES publish, which is
    // what says the rows above fail on the category and nothing else.
    let case = "a parameter group's subscription naming the category it publishes";
    let row = Row {
        case,
        stack: "cfn-rds-events-published",
        source_type: "db-parameter-group",
        categories: &["configuration change"],
        absent_topic: None,
        class: INTERNAL_FAILURE,
    };
    let router = router();
    let (code, created) = create_stack(&router, row.stack, &template(&row), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );

    let settled = settled_stack_status(case, &router, REGION, row.stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the accepted declaration to complete, got {settled:?}"
    );

    let name = format!("{}-sub", row.stack);
    let (read_code, reported) = rds(
        &router,
        "DescribeEventSubscriptions",
        &[("SubscriptionName", &name)],
    )
    .await;
    assert_eq!(
        read_code, 200,
        "case {case:?}: DescribeEventSubscriptions({name}) must answer 200, got {read_code} \
         {reported}"
    );
    assert_eq!(
        xml_text(&reported, "CustSubscriptionId").as_deref(),
        Some(name.as_str()),
        "case {case:?}: expected the subscription the stack created, got {reported}"
    );
    assert_eq!(
        xml_text(&reported, "SourceType").as_deref(),
        Some(row.source_type),
        "case {case:?}: expected the declared source type, got {reported}"
    );
}
