// SPDX-License-Identifier: CC0-1.0

//! What a stack reports ON ITSELF when CloudFormation refuses its deployment because a
//! physical name was ALREADY TAKEN, end to end over the awsQuery wire.
//!
//! RULE: a name conflict CLOUDFORMATION ITSELF establishes about a resource that was already
//! there when the operation began is a failure of the checks it runs BEFORE provisioning,
//! whichever stage of the operation reached it — the pre-deployment existence check, or the
//! deployment itself over CloudFormation's own record of which stack holds which name — so the
//! stack's own failed event reports it as the one summary every pre-deployment validation
//! reports: `DetailedStatus` `VALIDATION_FAILED` with the count of errors the checks found and
//! the pointer at `DescribeEvents`. That event is recorded whether or not the rollback the
//! failure owes begins at the same instant, because no other event of the stack accounts for a
//! refusal CloudFormation reached itself. A collision with a resource this very walk had just
//! created is NOT such a failure — nothing was already there for those checks to have found —
//! and is reported as the summary of the resources the operation could not create.
//!
//! Why it matters: a deployer reads the stack-level failure reason to learn why a rollback
//! happened and whether to call `DescribeEvents` for the per-resource detail, which is exactly
//! what that sentence instructs. With no such event the rollback is unexplained.
//!
//! The rows differ along what the rule generalises over: the resource type the contested name
//! is of and the service that owns it (Amazon ECR's pull through cache rule, Systems Manager's
//! parameter, IAM's role), WHO holds the name (another live stack of the Region, a client
//! outside any stack, a resource of the deploying stack itself, nobody), and HOW MANY of the
//! operation's declarations collide — one, and two, which is the summary's one variable part.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};

use crate::dynamic_references::put_parameter;
use crate::harness::{
    create_stack, resource_event_reason_in, router, settled_stack, stack_own_events, xml_text,
    StackOwnEvent, REGION,
};
use crate::stack_lifecycle::acknowledging_iam;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// `StackEvent$DetailedStatus` for an operation a pre-deployment validation failed, from the
/// model's `DetailedStatus` enum (`smithy_query(query="shape", shape="DetailedStatus")` lists
/// `[CONFIGURATION_COMPLETE, VALIDATION_FAILED]`).
const VALIDATION_FAILED: &str = "VALIDATION_FAILED";

/// The stack whose deployment takes the contested names, and the names it takes: the ECR
/// prefix, the parameter and the role every colliding row below asks for again.
const OWNER: &str = "conflict-summary-owner";
const OWNED_PREFIX: &str = "conflict-summary/cached";
const OWNED_PARAMETER: &str = "/conflict-summary/owned";
const OWNED_ROLE: &str = "conflict-summary-owned-role";

/// ...and the name a CLIENT holds, written through Systems Manager's own wire, so no stack of
/// the Region manages it: the row the pre-deployment check itself fails.
const UNMANAGED_PARAMETER: &str = "/conflict-summary/unmanaged";

/// The upstream the cached rules name: the registry Amazon ECR documents as serving
/// anonymously, so a rule needs no credential to be registered at all.
const UPSTREAM_REGISTRY_URL: &str = "public.ecr.aws";

/// What a stack reports for a failure of ANY of CloudFormation's pre-deployment validations:
/// the count of errors the checks found and where their detail is read. Spelled out here
/// because the wording is the requirement; the crate's own spelling of it is
/// `state::early_validation::validation_failure_summary`.
fn summary(errors: usize) -> String {
    format!(
        "Validation failed with {errors} error(s). Call DescribeEvents to retrieve the full \
         list of issues with resource and property details, resolve each error, then retry \
         the operation."
    )
}

/// The trust policy IAM accepts for the roles below: a document carrying a `Statement`.
fn trust_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "glue.amazonaws.com"},
            "Action": "sts:AssumeRole"
        }]
    })
}

/// A declaration of one `AWS::ECR::PullThroughCacheRule` under `prefix` — the two properties
/// its create requires.
fn rule(prefix: &str) -> Value {
    json!({
        "Type": "AWS::ECR::PullThroughCacheRule",
        "Properties": {
            "EcrRepositoryPrefix": prefix,
            "UpstreamRegistryUrl": UPSTREAM_REGISTRY_URL,
        },
    })
}

/// A declaration of one `AWS::SSM::Parameter` under `name`.
fn parameter(name: &str) -> Value {
    json!({
        "Type": "AWS::SSM::Parameter",
        "Properties": {"Name": name, "Type": "String", "Value": "declared"},
    })
}

/// A declaration of one `AWS::IAM::Role` under `name` — a type whose namespace is the
/// ACCOUNT's rather than a Region's.
fn role(name: &str) -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {"RoleName": name, "AssumeRolePolicyDocument": trust_policy()},
    })
}

/// A template out of the declarations given, each under its logical id.
fn template(declarations: &[(&str, Value)]) -> String {
    let resources: serde_json::Map<String, Value> = declarations
        .iter()
        .map(|(logical_id, declaration)| ((*logical_id).to_string(), declaration.clone()))
        .collect();
    json!({"Resources": resources}).to_string()
}

/// What one row expects of the stack whose deployment is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Expected {
    /// CloudFormation's pre-provisioning checks failed the operation, with this many errors:
    /// the stack's own `CREATE_FAILED` event carries the summary over them.
    Validations(usize),
    /// The operation failed on its RESOURCES, whose logical ids the summary names: no event of
    /// the stack reports a `CREATE_FAILED` it never rested in.
    Resources(&'static [&'static str]),
    /// Nothing holds the names the template asks for: the stack deploys.
    Deployed,
}

/// One row: the stack, the template it deploys, what the request acknowledges, and the
/// outcome.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: String,
    extra: Vec<(String, String)>,
    expected: Expected,
    /// The logical id of one resource the OWNING stack's name was asked for again, and the
    /// name itself: CloudFormation reports THAT collision on the resource, naming the stack
    /// that holds it. `None` where no resource of the row has an event at all — the
    /// pre-deployment check failed the operation before anything was asked of any owning
    /// service — or where the stack holding the name is the deploying stack itself, whose own
    /// collisions `rolled_back_resource_keeps_its_physical_id.rs` owns.
    on_the_resource: Option<(&'static str, &'static str)>,
}

/// The rows, in the order the test drives them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a pull through cache rule prefix another live stack of the Region manages",
            stack: "conflict-summary-rule",
            template: template(&[("Rule", rule(OWNED_PREFIX))]),
            extra: Vec::new(),
            expected: Expected::Validations(1),
            on_the_resource: Some(("Rule", OWNED_PREFIX)),
        },
        Row {
            case: "a parameter name another live stack of the Region manages",
            stack: "conflict-summary-parameter",
            template: template(&[("Param", parameter(OWNED_PARAMETER))]),
            extra: Vec::new(),
            expected: Expected::Validations(1),
            on_the_resource: Some(("Param", OWNED_PARAMETER)),
        },
        Row {
            case: "a role name another live stack manages: the ACCOUNT's own namespace",
            stack: "conflict-summary-role",
            template: template(&[("Role", role(OWNED_ROLE))]),
            extra: acknowledging_iam(&[]),
            expected: Expected::Validations(1),
            on_the_resource: Some(("Role", OWNED_ROLE)),
        },
        Row {
            case: "two declarations, each under a name another live stack manages",
            stack: "conflict-summary-two",
            template: template(&[
                ("Param", parameter(OWNED_PARAMETER)),
                ("Rule", rule(OWNED_PREFIX)),
            ]),
            extra: Vec::new(),
            expected: Expected::Validations(2),
            on_the_resource: Some(("Rule", OWNED_PREFIX)),
        },
        Row {
            case: "a parameter name a client holds outside any stack, which the \
                   pre-deployment check itself fails",
            stack: "conflict-summary-unmanaged",
            template: template(&[("Param", parameter(UNMANAGED_PARAMETER))]),
            extra: Vec::new(),
            expected: Expected::Validations(1),
            on_the_resource: None,
        },
        Row {
            case: "a name a resource of the deploying stack itself takes, which was not there \
                   when the operation began",
            stack: "conflict-summary-same-stack",
            template: template(&[
                ("A", parameter("/conflict-summary/mine")),
                ("B", parameter("/conflict-summary/mine")),
            ]),
            extra: Vec::new(),
            expected: Expected::Resources(&["B"]),
            on_the_resource: None,
        },
        Row {
            case: "one name another stack manages beside one the walk itself takes, so not \
                   every failure is a validation's",
            stack: "conflict-summary-mixed",
            template: template(&[
                ("A", parameter("/conflict-summary/mixed")),
                ("B", parameter("/conflict-summary/mixed")),
                ("C", parameter(OWNED_PARAMETER)),
            ]),
            extra: Vec::new(),
            expected: Expected::Resources(&["B", "C"]),
            on_the_resource: Some(("C", OWNED_PARAMETER)),
        },
        Row {
            case: "names nobody holds",
            stack: "conflict-summary-free",
            template: template(&[
                ("Param", parameter("/conflict-summary/free")),
                ("Rule", rule("conflict-summary/free")),
            ]),
            extra: Vec::new(),
            expected: Expected::Deployed,
            on_the_resource: None,
        },
    ]
}

/// RULE: the stack's own failed event carries the pre-deployment validation summary for every
/// name conflict CloudFormation established about a resource that was already there, and the
/// resource-failure summary for a collision the operation's own walk created.
#[tokio::test]
async fn a_name_already_taken_is_reported_on_the_stack_as_a_validation_failure() {
    let router = router();

    // The stack that takes the contested names: one deployment, three owning services.
    let (code, body) = create_stack(
        &router,
        OWNER,
        &template(&[
            ("Rule", rule(OWNED_PREFIX)),
            ("Param", parameter(OWNED_PARAMETER)),
            ("Role", role(OWNED_ROLE)),
        ]),
        &acknowledging_iam(&[]),
    )
    .await;
    assert_eq!(
        code, 200,
        "the owning stack must be accepted, got {code} {body}"
    );
    let described = settled_stack("the owning stack", &router, REGION, OWNER).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "the owning stack must complete, got {described}"
    );
    // The stack CloudFormation names on every collision below: its own `StackId`, which is
    // what a client reads to find who holds the contested name.
    let owner_id = xml_text(&described, "StackId").expect("the owning stack's id");

    // ...and the name a client holds outside any stack, written through the owning service's
    // own wire.
    put_parameter(
        &router,
        "a client's own parameter",
        UNMANAGED_PARAMETER,
        "String",
        "live",
    )
    .await;

    for row in rows() {
        let case = row.case;
        let (code, body) = create_stack(&router, row.stack, &row.template, &row.extra).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} {body}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        let wanted = match row.expected {
            Expected::Deployed => status::CREATE_COMPLETE,
            _ => status::ROLLBACK_COMPLETE,
        };
        assert_eq!(
            settled, wanted,
            "case {case:?}: expected the stack to settle {wanted}, got {settled:?} ({described})"
        );

        let own = stack_own_events(&router, case, row.stack).await;
        let failed: Vec<&StackOwnEvent> = own
            .iter()
            .filter(|event| event.resource_status == resource_status::CREATE_FAILED)
            .collect();
        match row.expected {
            Expected::Validations(errors) => {
                let expected = StackOwnEvent {
                    resource_status: resource_status::CREATE_FAILED.to_string(),
                    detailed_status: VALIDATION_FAILED.to_string(),
                    reason: summary(errors),
                };
                assert_eq!(
                    failed.into_iter().cloned().collect::<Vec<_>>(),
                    vec![expected.clone()],
                    "case {case:?}: expected exactly the stack's own failure event \
                     {expected:?}, got {own:?}"
                );
            }
            Expected::Resources(logical_ids) => {
                assert!(
                    failed.is_empty(),
                    "case {case:?}: expected no stack-level {} event for a failure the \
                     resources are what reached, got {own:?}",
                    resource_status::CREATE_FAILED
                );
                // What accounts for that failure is the rollback's own event, naming every
                // resource the operation could not create and nothing about a validation.
                let opened = own
                    .iter()
                    .find(|event| event.resource_status == status::ROLLBACK_IN_PROGRESS)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a rollback event, got {own:?}")
                    });
                let named = format!(
                    "The following resource(s) failed to create: [{}]. ",
                    logical_ids.join(", ")
                );
                assert!(
                    opened.reason.contains(&named)
                        && !opened.reason.contains("Validation failed with"),
                    "case {case:?}: expected the rollback to be opened on {named:?}, got \
                     {opened:?}"
                );
            }
            Expected::Deployed => assert!(
                failed.is_empty(),
                "case {case:?}: expected no failure event on a stack that deployed, got {own:?}"
            ),
        }

        // The two levels say different things on purpose: the stack's own event carries the
        // count and the pointer at the detail, while the RESOURCE's event — where the
        // deployment got as far as asking at all — carries CloudFormation's own sentence
        // naming the stack that holds the name, which is the half the summary does not say.
        if let Some((logical_id, contested)) = row.on_the_resource {
            let on_the_resource = resource_event_reason_in(
                &router,
                REGION,
                row.stack,
                logical_id,
                resource_status::CREATE_FAILED,
            )
            .await;
            let expected = format!("{contested} already exists in stack {owner_id}");
            assert_eq!(
                on_the_resource, expected,
                "case {case:?}: expected the collision reason {expected:?} on {logical_id}, got \
                 {on_the_resource:?}"
            );
        }
    }
}
