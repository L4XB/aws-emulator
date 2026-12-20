// SPDX-License-Identifier: CC0-1.0

//! The Amazon Neptune EVENT SUBSCRIPTION resource type a stack declares, end to end over the
//! awsQuery wire.
//!
//! RULE under test: **a resource type CloudFormation publishes for a service is a type a
//! template may declare, and a declared resource of it is created in the service that OWNS it,
//! under the handle the stack publishes — so `CreateStack` accepts the template, the owning
//! service reports the resource while the stack stands, holds none of it once the stack is
//! deleted, and a declaration that service REFUSES fails the resource with its own refusal and
//! rolls the stack back.** A type the emulator leaves out of its registry is refused outright
//! with `Template format error: Unrecognized resource types: [<types>]`, which creates nothing
//! and reports nothing about the resource, so every row here asserts the whole round trip
//! rather than only the acceptance — and no row may ever see that refusal.
//!
//! The service that owns this type is the one relational front door Amazon Neptune's control
//! plane is served on (its model carries `sigv4Name: rds` and `endpointPrefix: rds`, and its
//! event-subscription actions are spelled identically to Amazon RDS's), so a client's own
//! `DescribeEventSubscriptions` and `ListTagsForResource` — the calls an AWS SDK Neptune client
//! makes — are what read back what a completed stack created, which is where the rows below
//! read it back.
//!
//! What the accepted rows span: whether the template NAMES the subscription or leaves
//! CloudFormation to generate the name, whether the subscription scopes itself to a source type
//! and event categories or to none at all, which source type it names, whether it asks to be
//! activated, whether it declares tags of its own, and the template spelling (YAML and JSON).
//! The refused rows span how a `SourceType` falls outside the set the owning service accepts: a
//! value that is no source type at all, a valid one in the wrong case, and a plural — each held
//! to the sentence that service PUBLISHES the admissible set in, read from its own catalogue
//! rather than written out here.

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use service_com_amazonaws_rds_amazonrdsv19::state::{
    invalid_event_subscription_source_type_message, EVENT_SUBSCRIPTION_SOURCE_TYPES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, failed_resource_reason, quoted_and_class,
    settled_stack_status, stack_event_reasons,
};
use crate::stack_lifecycle::{
    call, create_stack, member, output_value, rds, router, settled_stack, sns, xml_text, xml_texts,
    REGION,
};

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which no row of this suite may ever see: `AWS::Neptune::EventSubscription` is a type Amazon
/// Web Services publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The name the exception a refused `AWS::Neptune::*` provider call raises states the service
/// under: this control plane's own `sdkId`, which is the name of the SDK client its handlers
/// hold — not the `Rds` the shared signing name resolves to.
const NEPTUNE_SDK_SERVICE: &str = "Neptune";

/// The status the relational front door answers a `SourceType` outside the subscribable set
/// with, and the `HandlerErrorCode` class such a refusal of the REQUEST falls in.
const REFUSED_STATUS: u16 = 400;
const INVALID_REQUEST: &str = "InvalidRequest";

/// The key every stack of this suite carries its own tag under, which CloudFormation propagates
/// to each resource it creates — a tag no declaration here carries, so a resource holding it
/// holds it because the deployment gave it one.
const STACK_TAG_KEY: &str = "sim2real";

/// The output keys every template of this suite publishes: the subscription's `Ref` (its name)
/// and the topic's (its ARN).
const SUBSCRIPTION_REF: &str = "SubscriptionRef";
const TOPIC_REF: &str = "TopicRef";

/// The logical id every template gives the subscription, which is the resource a failed row's
/// own diagnosis is read off.
const SUBSCRIPTION_LOGICAL_ID: &str = "Subscription";

/// The error code the owning service answers for a subscription it does not hold, and the
/// Amazon SNS code and sentence for a topic it no longer holds — what the rollback and the
/// stack deletion each have to leave behind.
const SUBSCRIPTION_NOT_FOUND: &str = "SubscriptionNotFound";
const SNS_NOT_FOUND: &str = "NotFound";
const SNS_TOPIC_GONE: &str = "Topic does not exist";

/// How long a row waits for the owning service to stop holding what a stack's deletion or
/// rollback removed, and how often it looks again.
///
/// Generous on purpose: the removal is due at an INSTANT the stack's own clock records, and
/// what is waited FOR is the service no longer holding the resource, so the wait ends as soon
/// as that holds rather than after a span of wall clock.
const GONE_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(60);
const GONE_POLL_INTERVAL: ::std::time::Duration = ::std::time::Duration::from_millis(50);

/// One stack declaring a topic and a subscription on it that the owning service ACCEPTS.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    /// The name the template states, or `None` where CloudFormation generates it.
    declared_name: Option<&'static str>,
    /// The `SourceType` the subscription is scoped to, or `None` where it names none.
    source_type: Option<&'static str>,
    /// The `Enabled` the owning service must report, declared or defaulted by it.
    enabled: &'static str,
    /// The tag the DECLARATION asks for, if any, which the subscription must carry beside the
    /// stack's own propagated one.
    declared_tag: Option<(&'static str, &'static str)>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a named subscription scoped to a cluster source type and two of its categories, \
               activated, carrying a tag of its own",
        stack: "cfn-neptune-events-named",
        template: concat!(
            "Resources:\n",
            "  Topic:\n",
            "    Type: AWS::SNS::Topic\n",
            "    Properties:\n",
            "      TopicName: cfn-neptune-events-named-topic\n",
            "  Subscription:\n",
            "    Type: AWS::Neptune::EventSubscription\n",
            "    Properties:\n",
            "      SubscriptionName: cfn-neptune-events-named-sub\n",
            "      SnsTopicArn: !Ref Topic\n",
            "      SourceType: db-cluster\n",
            "      EventCategories:\n",
            "        - failover\n",
            "        - failure\n",
            "      Enabled: true\n",
            "      Tags:\n",
            "        - Key: tier\n",
            "          Value: graph\n",
            "Outputs:\n",
            "  TopicRef:\n",
            "    Value: !Ref Topic\n",
            "  SubscriptionRef:\n",
            "    Value: !Ref Subscription\n",
        ),
        declared_name: Some("cfn-neptune-events-named-sub"),
        source_type: Some("db-cluster"),
        enabled: "true",
        declared_tag: Some(("tier", "graph")),
    },
    Row {
        case: "an unnamed subscription scoped to nothing and left to be activated",
        stack: "cfn-neptune-events-generated",
        template: concat!(
            "Resources:\n",
            "  Topic:\n",
            "    Type: AWS::SNS::Topic\n",
            "  Subscription:\n",
            "    Type: AWS::Neptune::EventSubscription\n",
            "    Properties:\n",
            "      SnsTopicArn: !Ref Topic\n",
            "Outputs:\n",
            "  TopicRef:\n",
            "    Value: !Ref Topic\n",
            "  SubscriptionRef:\n",
            "    Value: !Ref Subscription\n",
        ),
        declared_name: None,
        source_type: None,
        enabled: "true",
        declared_tag: None,
    },
    Row {
        case: "a JSON-spelled subscription scoped to an instance source type, created \
               deactivated",
        stack: "cfn-neptune-events-json",
        template: concat!(
            r#"{"Resources":{"#,
            r#""Topic":{"Type":"AWS::SNS::Topic"},"#,
            r#""Subscription":{"Type":"AWS::Neptune::EventSubscription","Properties":{"#,
            r#""SubscriptionName":"cfn-neptune-events-json-sub","#,
            r#""SnsTopicArn":{"Ref":"Topic"},"#,
            r#""SourceType":"db-instance","#,
            r#""EventCategories":["availability","maintenance"],"#,
            r#""Enabled":false,"#,
            r#""Tags":[{"Key":"estate","Value":"probe"}]}}},"#,
            r#""Outputs":{"#,
            r#""TopicRef":{"Value":{"Ref":"Topic"}},"#,
            r#""SubscriptionRef":{"Value":{"Ref":"Subscription"}}}}"#,
        ),
        declared_name: Some("cfn-neptune-events-json-sub"),
        source_type: Some("db-instance"),
        enabled: "false",
        declared_tag: Some(("estate", "probe")),
    },
];

/// Submit `template` as `stack_name` carrying the stack's own tag, and hold the submission to
/// the registry half of the rule: a type Amazon Web Services publishes is ADMITTED, so no row
/// ever sees the template-format refusal.
async fn submitted(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status_code, body) = create_stack(
        router,
        stack_name,
        template,
        &[
            member("Tags.member.1.Key", STACK_TAG_KEY),
            member("Tags.member.1.Value", stack_name),
        ],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: a type Amazon Web Services publishes must be recognised, got {body}"
    );
    assert_eq!(
        status_code, 200,
        "case {case:?}: CreateStack must answer 200, got {status_code} {body}"
    );
    body
}

/// The one subscription the owning service reports under `name`, or `None` where it holds none.
async fn reported_subscription(router: &MultiServiceRouter, name: &str) -> Option<String> {
    let (code, body) = rds(
        router,
        "DescribeEventSubscriptions",
        &[("SubscriptionName", name)],
    )
    .await;
    (code == 200).then_some(body)
}

/// Read the owning service until it no longer holds the subscription `name`, and answer that
/// last read — the 200 it kept answering where the deadline passed first, which is what the
/// caller's assertion then names.
async fn until_subscription_gone(router: &MultiServiceRouter, name: &str) -> (u16, String) {
    let deadline = ::tokio::time::Instant::now() + GONE_DEADLINE;
    loop {
        let answered = rds(
            router,
            "DescribeEventSubscriptions",
            &[("SubscriptionName", name)],
        )
        .await;
        if answered.0 != 200 || ::tokio::time::Instant::now() >= deadline {
            return answered;
        }
        ::tokio::time::sleep(GONE_POLL_INTERVAL).await;
    }
}

/// The same wait for the Amazon SNS topic the stack declared beside the subscription.
async fn until_topic_gone(router: &MultiServiceRouter, topic_arn: &str) -> (u16, String) {
    let deadline = ::tokio::time::Instant::now() + GONE_DEADLINE;
    loop {
        let answered = sns(router, "GetTopicAttributes", &[("TopicArn", topic_arn)]).await;
        if answered.0 != 200 || ::tokio::time::Instant::now() >= deadline {
            return answered;
        }
        ::tokio::time::sleep(GONE_POLL_INTERVAL).await;
    }
}

/// Hold the topic a stack declared to being GONE from Amazon SNS, under that service's own
/// not-found code and the sentence it words for a topic it no longer holds.
async fn assert_topic_gone(router: &MultiServiceRouter, case: &str, topic_arn: &str) {
    let (status_code, reported) = until_topic_gone(router, topic_arn).await;
    assert_eq!(
        status_code, 404,
        "case {case:?}: the topic {topic_arn} must be gone from Amazon SNS, got {status_code} \
         {reported}"
    );
    assert_eq!(
        xml_text(&reported, "Code").as_deref(),
        Some(SNS_NOT_FOUND),
        "case {case:?}: the topic must be gone under Amazon SNS's own code, got {reported}"
    );
    assert_eq!(
        xml_text(&reported, "Message").as_deref(),
        Some(SNS_TOPIC_GONE),
        "case {case:?}: Amazon SNS must word the deleted topic its own way, got {reported}"
    );
}

/// Hold one resource's tags, as the owning service reports them by the ARN it minted, to the
/// pairs the declaration asked for and the one CloudFormation propagates for the stack itself.
///
/// Containment rather than equality: CloudFormation gives every resource it creates its own
/// `aws:cloudformation:*` tags beside the stack's, and which of those it adds is no part of
/// this rule.
async fn assert_tags(router: &MultiServiceRouter, case: &str, arn: &str, wanted: &[(&str, &str)]) {
    let (status_code, body) = rds(router, "ListTagsForResource", &[("ResourceName", arn)]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: ListTagsForResource({arn}) must answer 200, got {status_code} {body}"
    );
    let held: Vec<(String, String)> = xml_texts(&body, "Key")
        .into_iter()
        .zip(xml_texts(&body, "Value"))
        .collect();
    for (key, value) in wanted {
        assert!(
            held.iter()
                .any(|(held_key, held_value)| held_key == key && held_value == value),
            "case {case:?}: the subscription must carry the tag ({key}, {value}), got {held:?}"
        );
    }
}

#[tokio::test]
async fn a_declared_neptune_event_subscription_is_created_in_the_service_that_owns_it() {
    for row in ROWS {
        let router = router();
        let created = submitted(&router, row.case, row.stack, row.template).await;
        let stack_id = xml_text(&created, "StackId")
            .unwrap_or_else(|| panic!("case {:?}: expected a StackId, got {created}", row.case));

        let described = settled_stack(&router, row.case, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {:?}: expected the stack to reach {}, got {described} with the reasons it \
             recorded {:?}",
            row.case,
            status::CREATE_COMPLETE,
            stack_event_reasons(&router, REGION, row.stack).await
        );

        // "Ref returns the subscription name": the handle the stack publishes is the name the
        // declaration states, or the one CloudFormation generated for the resource.
        let name = output_value(&described, SUBSCRIPTION_REF).unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the stack to publish the subscription's Ref, got \
                 {described}",
                row.case
            )
        });
        match row.declared_name {
            Some(declared) => assert_eq!(
                name, declared,
                "case {:?}: the declared name is the subscription's handle, got {name:?}",
                row.case
            ),
            None => assert!(
                name.starts_with(row.stack) && name.len() > row.stack.len(),
                "case {:?}: a generated name is built from the stack and the logical id, got \
                 {name:?}",
                row.case
            ),
        }
        let topic_arn = output_value(&described, TOPIC_REF).unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the stack to publish the topic's Ref, got {described}",
                row.case
            )
        });

        // The whole of the rule: the subscription exists in the service that OWNS it, under
        // the name the stack published, with the scope, the activation and the topic the
        // declaration asked for.
        let subscription = reported_subscription(&router, &name)
            .await
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected the owning service to report the subscription {name:?}",
                    row.case
                )
            });
        assert_eq!(
            xml_text(&subscription, "CustSubscriptionId").as_deref(),
            Some(name.as_str()),
            "case {:?}: expected the subscription to be held under the name the stack \
             published, got {subscription}",
            row.case
        );
        assert_eq!(
            xml_text(&subscription, "SourceType").as_deref(),
            row.source_type,
            "case {:?}: expected the subscription to be scoped to {:?}, got {subscription}",
            row.case,
            row.source_type
        );
        assert_eq!(
            xml_text(&subscription, "Enabled").as_deref(),
            Some(row.enabled),
            "case {:?}: expected the subscription to report Enabled {}, got {subscription}",
            row.case,
            row.enabled
        );
        assert_eq!(
            xml_text(&subscription, "SnsTopicArn").as_deref(),
            Some(topic_arn.as_str()),
            "case {:?}: expected the subscription to publish to the topic the same stack \
             created, got {subscription}",
            row.case
        );

        // The tags it carries are the declared ones AND the one the stack propagates, read
        // back through the owning service by the ARN it reports for the subscription.
        let arn = xml_text(&subscription, "EventSubscriptionArn").unwrap_or_default();
        assert!(
            !arn.is_empty(),
            "case {:?}: the owning service must report an ARN for the subscription, got \
             {subscription}",
            row.case
        );
        let mut wanted = vec![(STACK_TAG_KEY, row.stack)];
        wanted.extend(row.declared_tag);
        assert_tags(&router, row.case, &arn, &wanted).await;

        // ...and deleting the stack takes the subscription and the topic away again: nothing
        // of the stack is left in either owning service.
        let (status_code, deleted) =
            call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            status_code, 200,
            "case {:?}: DeleteStack must answer 200, got {status_code} {deleted}",
            row.case
        );
        let reached = settled_stack_status(row.case, &router, REGION, &stack_id).await;
        assert_eq!(
            reached,
            status::DELETE_COMPLETE,
            "case {:?}: the deletion must complete, got {reached:?} with reasons {:?}",
            row.case,
            stack_event_reasons(&router, REGION, &stack_id).await
        );
        let (status_code, reported) = until_subscription_gone(&router, &name).await;
        assert_eq!(
            status_code, 404,
            "case {:?}: deleting the stack must delete the subscription it created, got \
             {status_code} {reported}",
            row.case
        );
        assert_eq!(
            xml_text(&reported, "Code").as_deref(),
            Some(SUBSCRIPTION_NOT_FOUND),
            "case {:?}: it must be gone under the owning service's own not-found code, got \
             {reported}",
            row.case
        );
        assert_topic_gone(&router, row.case, &topic_arn).await;
    }
}

/// One `SourceType` the owning service refuses, with how it falls outside the subscribable
/// set.
struct RefusedRow {
    case: &'static str,
    stack: &'static str,
    source_type: &'static str,
}

/// Values no subscription may name, each differing from the accepted set in another way: a
/// value that is no source type at all, an accepted one in the wrong case, and a plural.
const REFUSED_ROWS: &[RefusedRow] = &[
    RefusedRow {
        case: "a value that names no event source type at all",
        stack: "cfn-neptune-events-bogus",
        source_type: "sim2real-bogus-source-type",
    },
    RefusedRow {
        case: "an accepted source type in the wrong case",
        stack: "cfn-neptune-events-case",
        source_type: "DB-Cluster",
    },
    RefusedRow {
        case: "a plural of an accepted source type",
        stack: "cfn-neptune-events-plural",
        source_type: "db-clusters",
    },
];

/// The template of a refused row: the same document the accepted rows declare, with the
/// `SourceType` the row names.
fn refused_template(source_type: &str, subscription_name: &str) -> String {
    format!(
        concat!(
            "Resources:\n",
            "  Topic:\n",
            "    Type: AWS::SNS::Topic\n",
            "  Subscription:\n",
            "    Type: AWS::Neptune::EventSubscription\n",
            "    Properties:\n",
            "      SubscriptionName: {name}\n",
            "      SnsTopicArn: !Ref Topic\n",
            "      SourceType: {source_type}\n",
            "      Enabled: true\n",
            "Outputs:\n",
            "  TopicRef:\n",
            "    Value: !Ref Topic\n",
            "  SubscriptionRef:\n",
            "    Value: !Ref Subscription\n",
        ),
        name = subscription_name,
        source_type = source_type,
    )
}

#[tokio::test]
async fn a_source_type_the_owning_service_refuses_rolls_the_stack_back() {
    // The sentence that service PUBLISHES the subscribable set in, read from its own catalogue:
    // fixed text, then every source type it accepts, so the row asserts the rule rather than
    // one recorded string.
    let sentence = invalid_event_subscription_source_type_message();

    for row in REFUSED_ROWS {
        assert!(
            !EVENT_SUBSCRIPTION_SOURCE_TYPES.contains(&row.source_type),
            "case {:?}: expected the row to lie outside the subscribable set, got \
             {EVENT_SUBSCRIPTION_SOURCE_TYPES:?}",
            row.case
        );
        let router = router();
        let subscription_name = format!("{}-sub", row.stack);
        let template = refused_template(row.source_type, &subscription_name);

        // CloudFormation does NOT refuse the template: the value is the owning service's to
        // judge, so the stack is ACCEPTED and then rolled back.
        submitted(&router, row.case, row.stack, &template).await;
        let reached = settled_stack_status(row.case, &router, REGION, row.stack).await;
        assert_eq!(
            reached,
            status::ROLLBACK_COMPLETE,
            "case {:?}: a value the owning service refuses must roll the stack back, got \
             {reached} with reasons {:?}",
            row.case,
            stack_event_reasons(&router, REGION, row.stack).await
        );

        // WHY it failed is the resource's own diagnosis: the exception the provider's SDK
        // raised, quoted in the registry handler's envelope.
        let reason = failed_resource_reason(
            row.case,
            &router,
            REGION,
            row.stack,
            SUBSCRIPTION_LOGICAL_ID,
            resource_status::CREATE_FAILED,
        )
        .await;
        let (quoted, class) = quoted_and_class(row.case, &reason);
        assert!(
            quoted.starts_with(&sentence),
            "case {:?}: the quoted message must open with the owning service's own sentence \
             {sentence:?}, got {quoted:?}",
            row.case
        );
        assert!(
            !quoted.contains(row.source_type),
            "case {:?}: the sentence states the PARAMETER and echoes no part of the refused \
             value, got {quoted:?}",
            row.case
        );
        assert_eq!(
            class, INVALID_REQUEST,
            "case {:?}: a refusal of the request falls in the {INVALID_REQUEST} class, got \
             {class:?} in {reason:?}",
            row.case
        );
        assert_sdk_diagnostic_with_attempts(row.case, &quoted, NEPTUNE_SDK_SERVICE, REFUSED_STATUS);

        // ...and the rollback leaves neither the subscription nor the topic behind.
        let (status_code, reported) = until_subscription_gone(&router, &subscription_name).await;
        assert_eq!(
            status_code, 404,
            "case {:?}: the rolled-back stack must leave no subscription behind, got \
             {status_code} {reported}",
            row.case
        );
        let topic_arn = recorded_topic_arn(&router, row.stack).await;
        assert_topic_gone(&router, row.case, &topic_arn).await;
    }
}

/// The ARN Amazon SNS held the rolled-back stack's topic under, read off the stack's own
/// record of the resource: the physical id of an `AWS::SNS::Topic` IS its ARN, so a rolled-back
/// resource still tells which topic to look for.
async fn recorded_topic_arn(router: &MultiServiceRouter, stack: &str) -> String {
    let (status_code, body) = call(
        router,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "DescribeStackEvents({stack}) must answer 200, got {status_code} {body}"
    );
    xml_texts(&body, "PhysicalResourceId")
        .into_iter()
        .find(|id| id.contains(":sns:"))
        .unwrap_or_else(|| panic!("expected the stack {stack} to record its topic, got {body}"))
}
