// SPDX-License-Identifier: CC0-1.0

//! What a stack reports as its `StackStatusReason` once the create that failed has been ROLLED
//! BACK, and what the DEPLOYMENT MODE an operation ran in says about the status it completed
//! in — end to end over the awsQuery wire.
//!
//! RULE under test: **`StackStatusReason` explains the status the stack IS in. A create whose
//! rollback was carried out rests in `ROLLBACK_COMPLETE` — the rollback succeeded, so there is
//! nothing to explain and the member is absent — while the failure that forced it is reported
//! where it belongs: on the event of the resource that failed and on the transitions that
//! failed (the create's own failed status, which a stack asked to KEEP its failed state rests
//! in and reports, and the event that opened the rollback). The one thing a completed status
//! does report is what the deployment MODE says about it: `DeploymentConfig$Mode` `EXPRESS`
//! "complete[s] the stack operation when resource configuration is applied, without waiting
//! for resources to become ready to serve traffic. Resources continue becoming ready in the
//! background", so every status an EXPRESS operation COMPLETES in says so, and an EXPRESS
//! create that FAILS names its mode inside the summary of the resources it could not
//! create.**
//!
//! Why it matters: a present `StackStatusReason` on a terminal status is read as the reason
//! for THAT status, so a create-failure carried onto a completed rollback mis-attributes the
//! failure and defeats the standard way of telling a clean rollback from `ROLLBACK_FAILED`
//! ("rolled back cleanly == no status reason"). The mode-specific wording is the only place
//! the operation says which deployment mode produced the state it ended in.
//!
//! The rows span what the rule generalises over: WHOSE failure the rollback followed — a
//! resource the owning service refused, a pre-deployment validation CloudFormation itself
//! failed the operation at, and a diagnostic CloudFormation reached with nothing asked of
//! anybody — whether the caller asked for the failed state to be KEPT (`DisableRollback`), and
//! the deployment mode the operation ran in (`STANDARD`, the default of a request that names
//! none, and `EXPRESS`), for an operation that completed and for one that failed.

use serde_json::json;
use service_com_amazonaws_cloudformation_cloudformation::state::{
    create_action, resource_failure_summary, status, EXPRESS_OPERATION_COMPLETED,
};use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack, stack_own_events, xml_blocks, xml_text,
    REGION,
};

/// The logical id of the resource whose create the owning service refuses in the rows that
/// fail on a RESOURCE: its `Name` resolves to the name the resource declared ahead of it
/// already holds, so the collision is only reachable once that first resource exists.
const COLLIDING: &str = "B";

/// What an EXPRESS operation reports about a status it COMPLETED in, spelled out here rather
/// than taken from the implementation: the wording is the requirement, so a reworded sentence
/// must fail this suite.
const EXPRESS_COMPLETED: &str = "Stack operation completed using Express Mode. Resources may \
                                 continue becoming available in the background.";

/// ...and what an EXPRESS create reports for the resources it could not create, likewise
/// spelled out: the fixed text around the comma-separated logical ids, with the mode named in
/// the verb.
fn express_failure_summary(logical_ids: &str) -> String {
    format!("The following resource(s) failed to create via Express Mode: [{logical_ids}]. ")
}

/// A template whose second parameter asks AWS Systems Manager for the name its first one
/// holds: the first is created, and the second is refused by the service that owns it.
fn colliding_parameters(stack: &str) -> String {
    json!({
        "Resources": {
            "A": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": format!("/{stack}/held"),
                    "Type": "String",
                    "Value": "the first value",
                },
            },
            COLLIDING: {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": {"Ref": "A"},
                    "Type": "String",
                    "Value": "the second value",
                },
            },
        },
    })
    .to_string()
}

/// A template CLOUDFORMATION itself cannot deploy: the value it configures its one resource
/// with imports an export name no stack of the Region publishes, so nothing is asked of any
/// owning service at all.
fn importing_nothing_published() -> String {
    json!({
        "Resources": {
            "Param": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Type": "String",
                    "Value": {"Fn::ImportValue": "no-stack-exports-this-name"},
                },
            },
        },
    })
    .to_string()
}

/// `(StackStatus, StackStatusReason)` the stack SETTLED on, the reason as the empty string
/// where it reports none.
async fn settled(case: &str, router: &MultiServiceRouter, stack: &str) -> (String, String) {
    let body = settled_stack(case, router, REGION, stack).await;
    (
        xml_text(&body, "StackStatus").unwrap_or_default(),
        xml_text(&body, "StackStatusReason").unwrap_or_default(),
    )
}

/// One row of the rollback table: the template whose create fails, and the sentence the
/// FAILURE itself is worded with — which is what the create's own failed status reports and
/// what the event opening the rollback carries, never what the rolled-back stack reports.
struct RolledBack {
    case: &'static str,
    stack: &'static str,
    template: String,
    /// The fixed text the failure's own sentence carries, which is asserted as a fragment so
    /// the row states the CLASS of failure rather than one implementation's whole wording.
    failure: String,
}

fn rollback_rows() -> Vec<RolledBack> {
    vec![
        RolledBack {
            case: "a resource the owning service refused",
            stack: "reason-rollback-refused",
            template: colliding_parameters("reason-rollback-refused"),
            failure: resource_failure_summary(create_action(false), [COLLIDING]),
        },
        RolledBack {
            case: "a diagnostic CloudFormation reached before asking any owning service",
            stack: "reason-rollback-diagnosed",
            template: importing_nothing_published(),
            failure: "No export named no-stack-exports-this-name found.".to_string(),
        },
    ]
}

/// A create whose rollback was carried out reports NO `StackStatusReason`, whatever failed it
/// — while the failure itself is still on the stack's own event stream.
#[tokio::test]
async fn a_rolled_back_create_reports_no_status_reason() {
    for row in rollback_rows() {
        let case = row.case;
        let router = router();
        let (code, body) = create_stack(&router, row.stack, &row.template, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted — the deployment is what fails — got \
             {code} {body}"
        );
        let (reported, reason) = settled(case, &router, row.stack).await;
        assert_eq!(
            reported,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the failed create to roll back, got {reported:?} \
             ({reason:?})"
        );
        assert!(
            reason.is_empty(),
            "case {case:?}: expected no reason on the rolled-back stack, got {reason:?}"
        );
        // ...and the failure is still reported: the stack's own event stream carries it, which
        // is where a client that polled the operation reads what went wrong.
        let events = stack_own_events(&router, case, row.stack).await;
        assert!(
            events
                .iter()
                .any(|event| event.reason.contains(row.failure.trim_end())),
            "case {case:?}: expected a stack-level event carrying {:?}, got {events:?}",
            row.failure
        );
    }
}

/// The CONTROL for the same rule: a create whose failed state the caller asked to KEEP rests
/// in `CREATE_FAILED`, and that status does report the failure — so the absence above is the
/// completed ROLLBACK's, not a lost diagnostic.
#[tokio::test]
async fn a_create_that_keeps_its_failed_state_reports_the_failure() {
    for row in rollback_rows() {
        let case = row.case;
        let router = router();
        let (code, body) = create_stack(
            &router,
            row.stack,
            &row.template,
            &[member("DisableRollback", "true")],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {body}"
        );
        let (reported, reason) = settled(case, &router, row.stack).await;
        assert_eq!(
            reported,
            status::CREATE_FAILED,
            "case {case:?}: expected the kept failed state, got {reported:?} ({reason:?})"
        );
        assert!(
            reason.contains(row.failure.trim_end()),
            "case {case:?}: expected the failed status to report {:?}, got {reason:?}",
            row.failure
        );
    }
}

/// One row of the deployment-mode table: what the request states for `DeploymentConfig`, and
/// what the stack must then report.
struct Mode {
    case: &'static str,
    stack: &'static str,
    /// The `DeploymentConfig` members the request states, as the wire carries them.
    stated: Vec<(String, String)>,
    /// Whether the template's create FAILS, or completes.
    fails: bool,
    /// The `Mode` the stack must report back, which is the default for a request that named
    /// none.
    reported_mode: &'static str,
    /// The `DisableRollback` the stack must report inside that configuration — the value the
    /// MODE puts in force where the request stated none.
    reported_disable_rollback: &'static str,
    /// The status the operation settles in.
    settles_in: &'static str,
    /// The `StackStatusReason` the settled stack must report.
    reason: String,
}

fn mode_rows() -> Vec<Mode> {
    vec![
        Mode {
            case: "EXPRESS, whose mode default keeps the failed state",
            stack: "express-failed",
            stated: vec![member("DeploymentConfig.Mode", "EXPRESS")],
            fails: true,
            reported_mode: "EXPRESS",
            reported_disable_rollback: "true",
            settles_in: status::CREATE_FAILED,
            // The mode is named inside the summary of what it could not create.
            reason: express_failure_summary(COLLIDING),
        },
        Mode {
            case: "EXPRESS with the rollback asked for explicitly",
            stack: "express-rolled-back",
            stated: vec![
                member("DeploymentConfig.Mode", "EXPRESS"),
                member("DeploymentConfig.DisableRollback", "false"),
            ],
            fails: true,
            reported_mode: "EXPRESS",
            reported_disable_rollback: "false",
            settles_in: status::ROLLBACK_COMPLETE,
            // The rollback was CARRIED OUT, so what the status reports is the mode's own word
            // about an operation it completed.
            reason: EXPRESS_COMPLETED.to_string(),
        },
        Mode {
            case: "EXPRESS over a template that deploys",
            stack: "express-completed",
            stated: vec![member("DeploymentConfig.Mode", "EXPRESS")],
            fails: false,
            reported_mode: "EXPRESS",
            reported_disable_rollback: "true",
            settles_in: status::CREATE_COMPLETE,
            reason: EXPRESS_COMPLETED.to_string(),
        },
        Mode {
            case: "STANDARD stated, which keeps nothing and says nothing",
            stated: vec![member("DeploymentConfig.Mode", "STANDARD")],
            stack: "standard-rolled-back",
            fails: true,
            reported_mode: "STANDARD",
            reported_disable_rollback: "false",
            settles_in: status::ROLLBACK_COMPLETE,
            reason: String::new(),
        },
        Mode {
            case: "no DeploymentConfig at all, which runs in the documented default mode",
            stack: "default-rolled-back",
            stated: Vec::new(),
            fails: true,
            reported_mode: "STANDARD",
            reported_disable_rollback: "false",
            settles_in: status::ROLLBACK_COMPLETE,
            reason: String::new(),
        },
        Mode {
            case: "no DeploymentConfig over a template that deploys",
            stack: "default-completed",
            stated: Vec::new(),
            fails: false,
            reported_mode: "STANDARD",
            reported_disable_rollback: "false",
            settles_in: status::CREATE_COMPLETE,
            reason: String::new(),
        },
    ]
}

/// A template that deploys: one parameter, with nothing for any name to collide with.
fn one_parameter(stack: &str) -> String {
    json!({
        "Resources": {
            "A": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": format!("/{stack}/held"),
                    "Type": "String",
                    "Value": "the only value",
                },
            },
        },
    })
    .to_string()
}

/// The deployment mode decides what the status an operation settles in reports, and the
/// resolved configuration is projected back onto the stack.
#[tokio::test]
async fn the_deployment_mode_decides_what_the_settled_status_reports() {
    // The sentence the implementation carries is the one spelled out in this suite, so no
    // caller of it can drift from the wording AWS reports.
    assert_eq!(
        EXPRESS_OPERATION_COMPLETED, EXPRESS_COMPLETED,
        "expected the mode's completion sentence to read as AWS words it"
    );
    for row in mode_rows() {
        let case = row.case;
        let router = router();
        let template = if row.fails {
            colliding_parameters(row.stack)
        } else {
            one_parameter(row.stack)
        };
        let (code, body) = create_stack(&router, row.stack, &template, &row.stated).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {body}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let reported = xml_text(&described, "StackStatus").unwrap_or_default();
        let reason = xml_text(&described, "StackStatusReason").unwrap_or_default();
        assert_eq!(
            reported, row.settles_in,
            "case {case:?}: expected the operation to settle in {:?}, got {reported:?} \
             ({reason:?})",
            row.settles_in
        );
        assert_eq!(
            reason, row.reason,
            "case {case:?}: expected the stack to report {:?}, got {reason:?}",
            row.reason
        );
        // "DeploymentConfig": the configuration the stack's operations run under is reported
        // on every stack, with the mode's own resolved `DisableRollback` for a request that
        // stated none.
        let configs = xml_blocks(&described, "DeploymentConfig");
        let [config] = configs.as_slice() else {
            panic!("case {case:?}: expected one DeploymentConfig, got {described}");
        };
        assert_eq!(
            (
                xml_text(config, "Mode").unwrap_or_default(),
                xml_text(config, "DisableRollback").unwrap_or_default()
            ),
            (
                row.reported_mode.to_string(),
                row.reported_disable_rollback.to_string()
            ),
            "case {case:?}: expected the resolved deployment configuration, got {config}"
        );
    }
}

/// The EXPRESS wording is the deployment's, not one resource's: a failed EXPRESS create names
/// its mode in the stack-level summary while the refusal of the resource that failed stays on
/// that resource's own event, word for word the same as a standard deployment's.
#[tokio::test]
async fn the_express_wording_is_the_deployments_and_not_the_resources() {
    for (case, stack, express) in [
        ("EXPRESS", "express-resource-reason", true),
        ("STANDARD", "standard-resource-reason", false),
    ] {
        let router = router();
        let mut stated = vec![member("DisableRollback", "true")];
        if express {
            stated.push(member("DeploymentConfig.Mode", "EXPRESS"));
        }
        let (code, body) =
            create_stack(&router, stack, &colliding_parameters(stack), &stated).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {body}"
        );
        let (reported, reason) = settled(case, &router, stack).await;
        // The summaries are spelled out here, so what is pinned is the WORDING: the standard
        // one is the mode-independent sentence, the EXPRESS one names the mode in its verb.
        let expected = if express {
            express_failure_summary(COLLIDING)
        } else {
            format!("The following resource(s) failed to create: [{COLLIDING}]. ")
        };
        assert_eq!(
            (reported.as_str(), reason.as_str()),
            (status::CREATE_FAILED, expected.as_str()),
            "case {case:?}: expected the mode's own summary {expected:?} on the failed create"
        );
        // ...and the one the implementation composes is that same sentence, so no caller of
        // the shared formatter can drift from the wording above.
        assert_eq!(
            resource_failure_summary(create_action(express), [COLLIDING]),
            expected,
            "case {case:?}: expected the composed summary to read as AWS words it"
        );
        let (code, events) = call(
            &router,
            "DescribeStackEvents",
            &[member("StackName", stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStackEvents must answer 200, got {code} {events}"
        );
        assert!(
            !events.contains("Express Mode") || express,
            "case {case:?}: a standard deployment must name no mode anywhere, got {events}"
        );
        let refusal = crate::harness::failed_resource_reason(
            case,
            &router,
            REGION,
            stack,
            COLLIDING,
            service_com_amazonaws_cloudformation_cloudformation::state::resource_status::CREATE_FAILED,
        )
        .await;
        // The RESOURCE's own diagnosis is the owning service's account of the collision, so
        // the mode is nowhere in it: what the mode decides is the stack-level summary
        // asserted above, and the two modes read the same here.
        assert!(
            !refusal.contains("Express Mode") && refusal.contains("already exists"),
            "case {case:?}: expected the collision on the resource's own event and no \
             deployment mode in it, got {refusal:?}"
        );
    }
}
