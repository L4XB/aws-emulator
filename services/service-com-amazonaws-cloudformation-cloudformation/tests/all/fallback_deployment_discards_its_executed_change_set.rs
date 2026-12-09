// SPDX-License-Identifier: CC0-1.0

//! The FALLBACK leg of a deployment tool's deploy: the change that no data-plane write can
//! carry is reconciled through a change set, and the record of that execution is discarded
//! straight afterwards — driven the whole way over the awsQuery wire, with the resource read
//! back through the service that owns it.
//!
//! The rule every row here holds the service to: **`DeleteChangeSet` discards a change-set
//! record whenever CloudFormation has no operation of its own in flight on it, so a record in a
//! TERMINAL `ExecutionStatus` — the record of an execution that was carried out among them — is
//! answered HTTP 200 with the operation's own empty result, and the call takes away nothing but
//! that record: the stack stays in the status its execution left it in, keeps the
//! `LastUpdatedTime` that execution set, and the property values that execution applied are
//! still the ones the owning service holds.**
//!
//! A deployment tool issues that delete unconditionally after every deployment that updates a
//! stack, so a refusal there aborts the whole deployment: the configuration change the fallback
//! was reconciling is reported as a failed deploy even though the stack update itself completed,
//! and the caller cannot tell a failed update from a refused clean-up.
//!
//! The rows differ along what the rule generalises over: which non-hotswappable property the
//! fallback change set changes and to what — `Timeout` at the bottom of its modelled range, at
//! the top of AWS's published function-timeout quota, and `Timeout` together with `MemorySize` —
//! and the form the delete addresses the executed record by (its own ARN, and the name it
//! deployed under beside its stack). Every expected value is computed here from what the row
//! declares.
//!
//! `change_set_status_refusals.rs` holds the same guard over every `ExecutionStatus` the model
//! declares and `executed_plan_discarded_each_deploy.rs` over the repeated plan-execute-discard
//! cycle; this suite is the one place the discard follows a real property change applied through
//! a change set and read back out of the service that owns the resource.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    change_set_status, execution_status,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{
    assert_empty_delete_result, awaiting_execution_status, create_change_set, delete_change_set,
    describe_change_set, execute_change_set, settle_the_store, stack_once_settled,
};
use crate::harness::{create_stack, member, refusal, router_with_engine, xml_text};
use crate::hotswapped_function_code::lambda;
use crate::stack_declared_function_identity::{inline_source, trust_policy, MANAGED_POLICY_ARN};
use crate::stack_lifecycle::acknowledging_iam;

/// The runtime and handler every row declares, and so the file the inline source is archived
/// under.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "index.handler";

/// The logical ids every row's template declares its two resources under.
const FUNCTION_LOGICAL_ID: &str = "Fn";
const ROLE_LOGICAL_ID: &str = "ExecRole";

/// The ONE change-set name every row plans its fallback deployment under, as a deployment tool
/// does: the name is free again only once the record created under it has been discarded.
const DEPLOY_SET: &str = "cdk-deploy-change-set";

/// The `Timeout` and `MemorySize` every row's first deployment declares, so each row's fallback
/// moves at least one of them.
const CREATED_TIMEOUT: i64 = 10;
const CREATED_MEMORY: i64 = 192;

/// How long a wait keeps looking for the condition it is about, and how often it looks. Far
/// longer than the span this emulator gives any transition, so neither a loaded nor a fast host
/// can decide a row: what is asserted is the CONDITION, never the time it took.
const DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// How a request addresses the record of the execution: the two forms `ChangeSetName` admits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddressedBy {
    /// The executed record's own ARN, which names it on its own.
    Arn,
    /// The name the plan deployed under, with the stack it belonged to beside it.
    NameAndStack,
}

/// One row: the stack it deploys and the configuration its fallback change set states.
struct Row {
    case: &'static str,
    stack: &'static str,
    updated_timeout: i64,
    updated_memory: i64,
    addressed_by: AddressedBy,
}

/// The rows. `Timeout` is varied across the range AWS publishes for it — 1 second is the bottom
/// of the Lambda API model's `Timeout` range (`smithy_query(query="shape",shape="Timeout")` gives
/// 1..5400) and 900 is the top of AWS's published Lambda quota "Function timeout: 900 seconds (15
/// minutes)", the narrower of the two — and one row moves a second property with it, so the rule
/// is driven over the kinds of non-hotswappable change a fallback reconciles rather than over one
/// of them.
const ROWS: &[Row] = &[
    Row {
        case: "a Timeout change to the bottom of the modelled range, discarded by ARN",
        stack: "fallback-timeout-bottom",
        updated_timeout: 1,
        updated_memory: CREATED_MEMORY,
        addressed_by: AddressedBy::Arn,
    },
    Row {
        case: "a Timeout change to the top of the published quota, discarded by the name it \
               deployed under",
        stack: "fallback-timeout-top",
        updated_timeout: 900,
        updated_memory: CREATED_MEMORY,
        addressed_by: AddressedBy::NameAndStack,
    },
    Row {
        case: "a Timeout and MemorySize change together, discarded by the name it deployed under",
        stack: "fallback-timeout-and-memory",
        updated_timeout: 42,
        updated_memory: 320,
        addressed_by: AddressedBy::NameAndStack,
    },
];

/// The function name a row's template declares, and so the physical id the stack publishes.
fn function_name(row: &Row) -> String {
    format!("{}-fn", row.stack)
}

/// The template a row deploys: the execution role the function runs as, and the function itself
/// with the `Timeout` and `MemorySize` this stage declares.
fn template(row: &Row, timeout: i64, memory: i64) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE_LOGICAL_ID: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": trust_policy(),
                    "ManagedPolicyArns": [MANAGED_POLICY_ARN],
                },
            },
            FUNCTION_LOGICAL_ID: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": function_name(row),
                    "Runtime": RUNTIME,
                    "Handler": HANDLER,
                    "Role": {"Fn::GetAtt": [ROLE_LOGICAL_ID, "Arn"]},
                    "Timeout": timeout,
                    "MemorySize": memory,
                    "Code": {"ZipFile": inline_source(RUNTIME)},
                },
            },
        },
    })
    .to_string()
}

/// What `GetFunctionConfiguration` reports for `name` right now.
async fn reported_configuration(case: &str, router: &MultiServiceRouter, name: &str) -> Value {
    let answered = lambda(
        router,
        "GET",
        &format!("/2015-03-31/functions/{name}/configuration"),
        &[],
        &[],
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected AWS Lambda to hold the function {name:?}, got {} with body {}",
        answered.status, answered.body
    );
    answered.body
}

/// The configuration AWS Lambda reports for `name` once it has no update of its own in flight:
/// "During this time, you can't modify the function, but you can still invoke it", so the wait is
/// for `LastUpdateStatus` no longer being `InProgress` rather than for a span.
async fn settled_configuration(case: &str, router: &MultiServiceRouter, name: &str) -> Value {
    let giving_up = Instant::now() + DEADLINE;
    loop {
        let reported = reported_configuration(case, router, name).await;
        let in_flight = reported
            .get("LastUpdateStatus")
            .and_then(Value::as_str)
            .is_some_and(|status| status == "InProgress");
        if !in_flight {
            return reported;
        }
        assert!(
            Instant::now() < giving_up,
            "case {case:?}: expected the function {name:?} to settle, last read {reported}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The numeric member `member` of a reported configuration.
fn reported_number(configuration: &Value, member: &str) -> Option<i64> {
    configuration.get(member).and_then(Value::as_i64)
}

/// RULE: the record of an execution CloudFormation has carried out is discarded on request — the
/// empty result, HTTP 200 — and the delete takes away nothing else: the stack keeps the status and
/// the `LastUpdatedTime` that execution left it with, and the property values it applied are the
/// ones the owning service still holds.
#[tokio::test]
async fn the_fallback_deployments_executed_change_set_is_discarded_and_its_change_stays_applied() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = router_with_engine();
        let function = function_name(row);

        // ---- The deployment the fallback updates. ----
        let created = template(row, CREATED_TIMEOUT, CREATED_MEMORY);
        let (code, body) = create_stack(&router, row.stack, &created, &acknowledging_iam(&[])).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {body}"
        );
        let deployed = stack_once_settled(case, &router, &engine, row.stack, DEADLINE).await;
        assert_eq!(
            xml_text(&deployed, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: the stack must deploy, got {deployed}"
        );
        assert_eq!(
            xml_text(&deployed, "LastUpdatedTime"),
            None,
            "case {case:?}: a stack nothing has updated reports no LastUpdatedTime, got {deployed}"
        );
        let configuration = settled_configuration(case, &router, &function).await;
        assert_eq!(
            reported_number(&configuration, "Timeout"),
            Some(CREATED_TIMEOUT),
            "case {case:?}: expected the declared Timeout {CREATED_TIMEOUT}, got {configuration}"
        );

        // ---- The fallback: the non-hotswappable change goes through a change set. ----
        let revised = template(row, row.updated_timeout, row.updated_memory);
        let (code, planned) = create_change_set(
            &router,
            row.stack,
            DEPLOY_SET,
            &acknowledging_iam(&[
                member("ChangeSetType", "UPDATE"),
                member("TemplateBody", &revised),
            ]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the fallback must be planned, got {code} {planned}"
        );
        let arn = xml_text(&planned, "Id").unwrap_or_else(|| {
            panic!("case {case:?}: CreateChangeSet answers the change set's ARN")
        });
        settle_the_store(&router, &engine).await;
        let (code, described) = describe_change_set(&router, &arn, None).await;
        assert_eq!(
            (
                code,
                xml_text(&described, "Status").unwrap_or_default(),
                xml_text(&described, "ExecutionStatus").unwrap_or_default(),
            ),
            (
                200,
                change_set_status::CREATE_COMPLETE.to_string(),
                execution_status::AVAILABLE.to_string(),
            ),
            "case {case:?}: expected a plan ready to execute, got {code} {described}"
        );

        let (code, body) = execute_change_set(&router, &arn, None).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the fallback plan must execute, got {code} {body}"
        );
        awaiting_execution_status(
            case,
            &router,
            &engine,
            &arn,
            execution_status::EXECUTE_COMPLETE,
            DEADLINE,
        )
        .await;
        let updated = stack_once_settled(case, &router, &engine, row.stack, DEADLINE).await;
        assert_eq!(
            xml_text(&updated, "StackStatus").as_deref(),
            Some("UPDATE_COMPLETE"),
            "case {case:?}: the fallback deployment must complete, got {updated}"
        );
        let last_updated = xml_text(&updated, "LastUpdatedTime").unwrap_or_else(|| {
            panic!("case {case:?}: an updated stack reports a LastUpdatedTime, got {updated}")
        });

        // ---- The delete the deployment tool issues straight afterwards. ----
        let (addressed, stack) = match row.addressed_by {
            AddressedBy::Arn => (arn.as_str(), None),
            AddressedBy::NameAndStack => (DEPLOY_SET, Some(row.stack)),
        };
        let (code, body) = delete_change_set(&router, addressed, stack).await;
        assert_empty_delete_result(case, code, &body);

        // The record the delete took away is gone: a read of it is the modelled not-found.
        let (code, body) = describe_change_set(&router, &arn, None).await;
        assert_eq!(
            (code, refusal(&body)),
            (
                404,
                (
                    "ChangeSetNotFound".to_string(),
                    format!("ChangeSet [{arn}] does not exist"),
                ),
            ),
            "case {case:?}: expected the discarded record to read back as not found, got {code} \
             {body}"
        );

        // ...and the delete took nothing else: the stack is where its execution left it, and the
        // change that execution applied is the one AWS Lambda holds.
        let after = stack_once_settled(case, &router, &engine, row.stack, DEADLINE).await;
        assert_eq!(
            (
                xml_text(&after, "StackStatus").unwrap_or_default(),
                xml_text(&after, "LastUpdatedTime").unwrap_or_default(),
            ),
            ("UPDATE_COMPLETE".to_string(), last_updated),
            "case {case:?}: discarding a plan leaves its stack alone, got {after}"
        );
        let configuration = settled_configuration(case, &router, &function).await;
        assert_eq!(
            (
                reported_number(&configuration, "Timeout"),
                reported_number(&configuration, "MemorySize"),
            ),
            (Some(row.updated_timeout), Some(row.updated_memory)),
            "case {case:?}: expected the fallback's Timeout {} and MemorySize {} to still be \
             held, got {configuration}",
            row.updated_timeout,
            row.updated_memory
        );
    }
}
