// SPDX-License-Identifier: CC0-1.0

//! What the PARENT's `AWS::CloudFormation::Stack` resource records when the nested stack's
//! CREATE did not go through, end to end over the awsQuery wire.
//!
//! RULE: a nested stack whose create failed is never coming up, so the sentence the parent's
//! resource records for it is TERMINAL — the child's own stack id, that the embedded stack was
//! not successfully created, and the child's own failure summary joined to that with a colon —
//! and it names no status of the child at all. Only a change to a child that EXISTS is reported
//! as the reading the parent took (`… was not successfully updated. Currently in <status> with
//! reason: …`), because such a child carries on rolling its own update back; the pinning of
//! that other half of the rule lives in
//! `nested_child_rollback_fails_the_parent_at_that_reading.rs`.
//!
//! Why it matters: the parent's `ResourceStatusReason` is the only machine-readable account a
//! deploy pipeline has of which child resource failed a nested deployment. A reason of another
//! shape is not matched, so the failure is reported with no attributable resource — and a
//! reason naming the status the child was passing through describes, once the parent has
//! settled, a state the child has long left.
//!
//! The rows differ along what the rule generalises over: WHICH service refuses the child's
//! resource (Amazon CloudWatch Logs' retention catalogue, Amazon RDS' parameter range), and how
//! many resources the child declares beside the refused one — so the clause after the colon is
//! the child's own summary of the resources that failed, whatever failed them.

use serde_json::json;

use crate::harness::{
    call, create_stack, failed_resource_reason, member, router_with_engine, xml_blocks, xml_text,
    REGION,
};
use crate::nested_stack_failure_reason::settled_status;
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::template_by_reference::{create_staging_bucket, stage};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    failed_action, resource_failure_summary, resource_status, status,
};
use smithy_server_runtime::MultiServiceRouter;

/// The logical id the parent declares its failing nested stack under, and the one the child
/// declares the resource that cannot be created under.
const FAILING_CHILD: &str = "FailingStack";
const REFUSED: &str = "Rejected";

/// The wording a reason about a child that carries on takes, which a FAILED CREATE's terminal
/// sentence must not take.
const READING_WORDING: &str = "Currently in ";

/// One row: a parent whose nested stack cannot come up, and what refuses the child's resource.
struct Row {
    case: &'static str,
    /// The prefix every name of the row is built from, so the rows share one router without
    /// colliding.
    name: &'static str,
    /// The child's own template, whose resource under [`REFUSED`] the owning service refuses.
    child_template: String,
}

/// A retention outside the catalogue Amazon CloudWatch Logs publishes, which that service
/// refuses — the recorded shape of the defect.
///
/// Source: the `retentionInDays` catalogue `PutRetentionPolicy` admits
/// (`smithy_query(query="doc",shape="PutRetentionPolicyRequest",member="retentionInDays")`),
/// which 4 is not a member of.
const REFUSED_RETENTION: i64 = 4;

/// A `max_connections` outside the domain Amazon RDS publishes for this engine family, which
/// that service refuses when the group's parameters are applied — as
/// `nested_child_rollback_fails_the_parent_at_that_reading.rs` takes it.
const FAMILY: &str = "mysql8.0";
const REFUSED_PARAMETER_VALUE: &str = "200000";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a child whose only resource Amazon CloudWatch Logs refuses",
            name: "nested-create-reason-logs",
            child_template: json!({
                "Resources": {
                    REFUSED: {
                        "Type": "AWS::Logs::LogGroup",
                        "Properties": {
                            "LogGroupName": "nested-create-reason-logs-group",
                            "RetentionInDays": REFUSED_RETENTION,
                        }
                    }
                }
            })
            .to_string(),
        },
        Row {
            case: "a child whose second resource Amazon RDS refuses",
            name: "nested-create-reason-rds",
            child_template: json!({
                "Resources": {
                    "Kept": {
                        "Type": "AWS::Logs::LogGroup",
                        "Properties": {"LogGroupName": "nested-create-reason-rds-group"}
                    },
                    REFUSED: {
                        "Type": "AWS::RDS::DBParameterGroup",
                        "Properties": {
                            "Description": "the nested create reason probe",
                            "Family": FAMILY,
                            "DBParameterGroupName": "nested-create-reason-rds-params",
                            "Parameters": {"max_connections": REFUSED_PARAMETER_VALUE},
                        }
                    }
                }
            })
            .to_string(),
        },
    ]
}

/// The staged key the row's child template is submitted by.
fn child_key(row: &Row) -> String {
    format!("{}-child.json", row.name)
}

/// The parent's template: one nested stack, addressing the child that cannot come up.
fn parent_template(row: &Row) -> String {
    json!({
        "Resources": {
            FAILING_CHILD: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {"TemplateURL": staged_url(&child_key(row))}
            }
        }
    })
    .to_string()
}

/// The `PhysicalResourceId` and `ResourceStatusReason` the parent recorded on the
/// `CREATE_FAILED` event of `logical_id`, waited for the way a client's waiter waits for it.
async fn failed_create_event(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> (String, String) {
    let reason = failed_resource_reason(
        case,
        router,
        REGION,
        stack,
        logical_id,
        resource_status::CREATE_FAILED,
    )
    .await;
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    let physical_resource_id = xml_blocks(&body, "member")
        .iter()
        .find(|event| {
            xml_text(event, "LogicalResourceId").as_deref() == Some(logical_id)
                && xml_text(event, "ResourceStatus").as_deref()
                    == Some(resource_status::CREATE_FAILED)
        })
        .and_then(|event| xml_text(event, "PhysicalResourceId"))
        .unwrap_or_default();
    (physical_resource_id, reason)
}

#[tokio::test]
async fn a_failed_nested_create_is_reported_as_the_terminal_embedded_sentence() {
    let (router, engine) = router_with_engine();
    create_staging_bucket(&router).await;

    for row in rows() {
        let case = row.case;
        stage(&router, &child_key(&row), &row.child_template).await;

        let (code, body) = create_stack(&router, row.name, &parent_template(&row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the parent must be accepted, got {code} {body}"
        );
        let settled = settled_status(case, &router, &engine, row.name).await;
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the parent to roll back, got {settled:?}"
        );

        let (child_stack, reason) =
            failed_create_event(case, &router, row.name, FAILING_CHILD).await;
        // The event names the child stack CloudFormation created for the resource...
        let prefix = format!("arn:aws:cloudformation:{REGION}:");
        assert!(
            child_stack.starts_with(&prefix)
                && child_stack.contains(&format!("{}-{FAILING_CHILD}-", row.name)),
            "case {case:?}: expected the failed event to name the child stack, got \
             {child_stack:?}"
        );
        // ...and the reason is the terminal sentence about it, carrying the child's own
        // summary of the resources that failed.
        let expected = format!(
            "Embedded stack {child_stack} was not successfully created: {}",
            resource_failure_summary(failed_action::CREATE, [REFUSED])
        );
        assert_eq!(
            reason, expected,
            "case {case:?}: expected {expected:?}, got {reason:?}"
        );
        assert!(
            !reason.contains(READING_WORDING),
            "case {case:?}: expected the terminal sentence to name no status of the child, got \
             {reason:?}"
        );
    }
}
