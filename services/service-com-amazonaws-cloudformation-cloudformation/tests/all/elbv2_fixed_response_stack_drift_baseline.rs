// SPDX-License-Identifier: CC0-1.0

//! The drift baseline of a FIXED-RESPONSE Elastic Load Balancing v2 stack after CloudFormation
//! ITSELF changed it.
//!
//! **The rule under test.** A resource matches its template-declared properties until something
//! changes it OUTSIDE the stack, and a stack UPDATE is CloudFormation changing it from the
//! inside: the properties an update declares are the expected side of every later comparison, so
//! a stack that has just been updated detects `IN_SYNC` with `DriftedStackResourceCount` 0,
//! however many of its declared properties the update moved.
//!
//! Why it matters: drift detection exists to answer "has anything changed outside my stack?". A
//! client that updates a stack and then gates its next step on `IN_SYNC` must not be told its
//! own, just-applied change is drift — a verdict that counts CloudFormation's own writes as
//! out-of-band changes is a permanent false positive for every stack that is ever updated.
//!
//! The rows differ along WHICH declared property the update moves, and so along which call of the
//! owning service applies it: the load balancer's idle timeout (an entry of its attribute
//! collection, applied by `ModifyLoadBalancerAttributes`), a rule's priority (applied by
//! `SetRulePriorities`, a member of no modify call), and both at once. Each row first holds the
//! owning service to the value the update declared, so a row cannot pass on an update that never
//! reached the resource.
//!
//! The estate is the one the sibling suite [`crate::elbv2_stack_drift_baseline`] reads the
//! freshly-deployed baseline over, deployed from that suite's own template, so the two cannot
//! talk about different stacks.

use crate::ec2_network_stack_drift::{drift_report, physical_id, settled_detection};
use crate::elbv2_resource_provisioning::poll_to_terminal;
use crate::elbv2_stack_drift_baseline::{template, Shape, DECLARED_IDLE_TIMEOUT, IDLE_TIMEOUT};
use crate::stack_lifecycle::{
    call, create_stack, elbv2, list_members, member, router, xml_text, xml_texts,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    drift_detection_status, resource_drift_status, status, DRIFT_STATUS_IN_SYNC,
};
use smithy_server_runtime::MultiServiceRouter;

/// The stack every row updates, and the network it is written from.
const STACK: &str = "elbv2-base-updated";
const NETWORK: &str = "10.25";

/// The priorities the stack's two rules are declared at when it is created.
const CREATED_PRIORITIES: &[&str] = &["10", "20"];

/// One row: what the update re-declares.
struct Row {
    case: &'static str,
    /// The idle timeout the update declares for the load balancer.
    idle_timeout: &'static str,
    /// The priorities the update declares for the two rules.
    priorities: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "an update that moves the load balancer's idle timeout",
        idle_timeout: "60",
        priorities: CREATED_PRIORITIES,
    },
    Row {
        case: "an update that moves the first rule's priority",
        idle_timeout: "60",
        priorities: &["5", "20"],
    },
    Row {
        case: "an update that moves both at once",
        idle_timeout: "30",
        priorities: &["7", "40"],
    },
];

/// The value Elastic Load Balancing reports one attribute of the load balancer at.
async fn reported_attribute(
    case: &str,
    router: &MultiServiceRouter,
    load_balancer_arn: &str,
    key: &str,
) -> Option<String> {
    let (status_code, answered) = elbv2(
        router,
        "DescribeLoadBalancerAttributes",
        &[member("LoadBalancerArn", load_balancer_arn)],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: DescribeLoadBalancerAttributes must answer 200, got {status_code} \
         {answered}"
    );
    // Each pair is read INSIDE the `Attributes` entry that carries it, so a value from a
    // neighbouring entry cannot be taken for this key's.
    list_members(&answered, "Attributes").into_iter().find_map(|entry| {
        (xml_text(&entry, "Key").as_deref() == Some(key)).then(|| {
            xml_text(&entry, "Value").unwrap_or_default()
        })
    })
}

/// The priority Elastic Load Balancing reports one rule at, read by the rule's own ARN.
async fn reported_priority(case: &str, router: &MultiServiceRouter, rule_arn: &str) -> String {
    let (status_code, answered) =
        elbv2(router, "DescribeRules", &[member("RuleArns.member.1", rule_arn)]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: DescribeRules({rule_arn}) must answer 200, got {status_code} {answered}"
    );
    xml_texts(&answered, "Priority").first().cloned().unwrap_or_default()
}

/// Hold a settled detection over the stack to `IN_SYNC` with nothing drifted, and every resource
/// its report names to `IN_SYNC` — the verdict a stack only CloudFormation has ever changed owes.
async fn assert_in_sync(case: &str, router: &MultiServiceRouter) {
    let (detection, stack_drift, count) = settled_detection(case, router, STACK).await;
    assert_eq!(
        detection,
        drift_detection_status::DETECTION_COMPLETE,
        "case {case:?}: expected the detection to complete, got {detection:?}"
    );
    let report = drift_report(case, router, STACK).await;
    let rendered: Vec<String> = report
        .iter()
        .map(|(id, record)| format!("{id}={} {:?}", record.status, record.differences))
        .collect();
    assert_eq!(
        stack_drift, DRIFT_STATUS_IN_SYNC,
        "case {case:?}: expected the stack to report {DRIFT_STATUS_IN_SYNC}, got \
         {stack_drift:?}; its report: {rendered:?}"
    );
    assert_eq!(
        count, "0",
        "case {case:?}: expected no drifted resource, got {count:?}; its report: {rendered:?}"
    );
    let named: Vec<&str> = report.iter().map(|(id, _)| id.as_str()).collect();
    for logical_id in ["Alb", "Listener", "FirstRule", "SecondRule"] {
        assert!(
            named.contains(&logical_id),
            "case {case:?}: expected {logical_id} to be checked, got {named:?}"
        );
    }
    for (logical_id, record) in &report {
        assert_eq!(
            record.status,
            resource_drift_status::IN_SYNC,
            "case {case:?}: expected {logical_id} to match its declaration, got {status:?} with \
             {differences:?}; the whole report: {rendered:?}",
            status = record.status,
            differences = record.differences,
        );
    }
}

/// A stack CloudFormation itself updated is compared against the template that update carried, so
/// it detects `IN_SYNC` with nothing drifted.
#[tokio::test]
async fn a_stack_cloudformation_itself_updated_detects_in_sync() {
    let router = router();
    let created = template(
        &Shape::FixedResponseRules,
        STACK,
        NETWORK,
        CREATED_PRIORITIES,
        DECLARED_IDLE_TIMEOUT,
    );
    let (status_code, body) = create_stack(&router, STACK, &created, &[]).await;
    assert_eq!(
        status_code, 200,
        "CreateStack must answer 200, got {status_code} {body}"
    );
    let described = poll_to_terminal(&router, "the deployment", STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "expected the stack to deploy, got {described}"
    );
    assert_in_sync("as deployed", &router).await;

    for row in ROWS {
        let case = row.case;
        let updated = template(
            &Shape::FixedResponseRules,
            STACK,
            NETWORK,
            row.priorities,
            row.idle_timeout,
        );
        let (status_code, body) = call(
            &router,
            "UpdateStack",
            &[member("StackName", STACK), member("TemplateBody", &updated)],
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: UpdateStack must answer 200, got {status_code} {body}"
        );
        let described = poll_to_terminal(&router, case, STACK).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::UPDATE_COMPLETE),
            "case {case:?}: expected the update to complete, got {described}"
        );

        // The update really reached the resources: the owning service reports what it declared,
        // which is the expected side every comparison below is made against.
        let alb = physical_id(case, &router, STACK, "Alb").await;
        assert_eq!(
            reported_attribute(case, &router, &alb, IDLE_TIMEOUT).await,
            Some(row.idle_timeout.to_string()),
            "case {case:?}: expected the load balancer to hold the declared {IDLE_TIMEOUT}"
        );
        for (logical_id, priority) in ["FirstRule", "SecondRule"].iter().zip(row.priorities) {
            let rule = physical_id(case, &router, STACK, logical_id).await;
            let held = reported_priority(case, &router, &rule).await;
            assert_eq!(
                held, *priority,
                "case {case:?}: expected {logical_id} to evaluate at the declared priority \
                 {priority:?}, got {held:?}"
            );
        }

        assert_in_sync(case, &router).await;
    }
}
