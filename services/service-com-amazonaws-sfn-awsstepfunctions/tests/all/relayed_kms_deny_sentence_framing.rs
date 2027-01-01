// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHERE the KMS sentence ends in a Step Functions refusal that
//! relays a KMS authorization verdict, driven over each service's own wire protocol
//! through the production `MultiServiceRouter` with Step Functions, IAM and KMS mounted
//! on ONE engine — the shape `core/router/src/lib.rs` mounts them in — so the documents
//! the decision reads are the ones IAM's and KMS's own handlers wrote.
//!
//! The rule under test: Step Functions does not word these refusals itself, it RELAYS
//! the sentence its KMS call failed with, so the message is that sentence followed,
//! after ONE space and nothing else, by the framing the AWS SDK renders an exception of
//! that generation with — `(Service: Kms, Status Code: <status>, Request ID: <id>) (SDK
//! Attempt Count: <n>)`. A refusal an explicit `Deny` decided ends on the clause naming
//! the document that denied it, with no sentence-terminating stop between that clause
//! and the framing: a caller attributing a denial matches the clause immediately before
//! the framing, so one extra character is a different message.
//!
//! The rows differ along what the rule generalises over: WHICH Step Functions call
//! relays the verdict (a create that commits a state machine to the key, a read of an
//! execution's data, a read of its history, and a write into a running execution),
//! WHICH use of the key was withheld (`kms:DescribeKey`, `kms:GenerateDataKey`,
//! `kms:Decrypt` — the three a state machine's key is asked for), and WHICH document
//! carried the `Deny` (the key's own resource-based policy, and the caller's
//! identity-based policy).
//!
//! The harness (`Chain`, `customer_managed`, the key policies) is
//! `execution_data_encryption`'s, the execution role is
//! `role_log_and_key_authorization`'s and the activity definition is `activity_tasks`';
//! `tests/all/main.rs` is this binary's crate root, so each is reached through
//! `crate::<suite>`.

use serde_json::{json, Value};

use crate::activity_tasks::activity_definition;
use crate::execution_data_encryption::{
    customer_managed, granting_policy, relayed_kms_sentence, Chain, KMS_ACCESS_DENIED,
    KMS_ACCESS_DENIED_STATUS, SFN,
};
use crate::role_log_and_key_authorization::{data_key_policy, role};
use crate::state_machine_lifecycle::{error_code, string, HELLO_DEFINITION};

/// The version every policy document below declares.
const POLICY_VERSION: &str = "2012-10-17";

/// The IAM action a request that hands this service a role performs, which every caller
/// below is allowed so that nothing but the key's use is under test.
const PASS_ROLE: &str = "iam:PassRole";

/// The bound the scheduling state declares on its task: longer than this suite takes, so
/// no bound the clock owes closes a task while a row is being driven.
const TASK_BOUND_SECONDS: u32 = 300;

/// The execution's input, which is the first datum the key seals.
const EXECUTION_INPUT: &str = r#"{"marker":"start"}"#;

/// The error and the cause a stop carries, inside the modelled lengths (0..256, 0..32768).
const STOP_ERROR: &str = "OperatorStopped";
const STOP_CAUSE: &str = "the operator stopped the run";

/// Which document carried the `Deny` — the only thing that varies between the two
/// refusals, and what the clause the sentence closes on names.
#[derive(Clone, Copy, Debug)]
enum Document {
    /// The key's own key policy, the resource-based document it carries.
    Key,
    /// The calling principal's own identity-based policy.
    Identity,
}

impl Document {
    /// The clause the relayed sentence closes on, which is the tree's one spelling of it
    /// (`service_common::iam_authorization`'s `RESOURCE_POLICY_EXPLICIT_DENY` and
    /// `IDENTITY_POLICY_EXPLICIT_DENY`), written out here so this suite pins the text
    /// rather than restating whatever the code holds.
    fn clause(self) -> &'static str {
        match self {
            Self::Key => "with an explicit deny in a resource-based policy",
            Self::Identity => "with an explicit deny in an identity-based policy",
        }
    }
}

/// An identity policy allowing every Step Functions action, the pass of the execution
/// role and every KMS action — with `denied` explicitly denied where a row puts the
/// `Deny` in the caller's own document.
fn caller_policy(denied: Option<&str>) -> Value {
    let mut statements = vec![json!({
        "Effect": "Allow",
        "Action": ["states:*", "kms:*", PASS_ROLE],
        "Resource": "*",
    })];
    if let Some(action) = denied {
        statements.push(json!({
            "Effect": "Deny",
            "Action": action,
            "Resource": "*",
        }));
    }
    json!({ "Version": POLICY_VERSION, "Statement": statements })
}

/// The key's own policy with `action` explicitly DENIED to one named principal, beside
/// the statement delegating the key to the account that owns it: an `Allow` wide enough
/// to serve the call, beaten by the explicit `Deny` in the same document.
fn key_policy_denying(principal: &str, action: &str) -> Value {
    let mut statements = granting_policy()
        .get("Statement")
        .and_then(Value::as_array)
        .cloned()
        .expect("the shared granting key policy states its Statement array");
    statements.push(json!({
        "Sid": "DenyTheCallerOneUse",
        "Effect": "Deny",
        "Principal": { "AWS": principal },
        "Action": action,
        "Resource": "*",
    }));
    json!({ "Version": POLICY_VERSION, "Statement": statements })
}

/// The records a row's call addresses: the execution that is still running, the role its
/// state machine acts as, the key itself and the row's own name.
struct Fixture {
    execution: String,
    role_arn: String,
    key: String,
    name: String,
}

/// One row: the call that relays the verdict, the use of the key withheld from the
/// caller, and the document that withholds it.
struct Row {
    case: &'static str,
    operation: &'static str,
    /// The KMS operation withheld, spelled as a policy statement's `Action` names it,
    /// without this service's `kms:` namespace.
    withheld: &'static str,
    document: Document,
    /// The request body, built from the records the fixture holds.
    request: fn(&Fixture) -> Value,
}

/// A create that commits a NEW state machine to the key, which READS the key and then
/// mints the data key its payloads go under.
fn create_request(fixture: &Fixture) -> Value {
    json!({
        "name": format!("{}-created", fixture.name),
        "definition": HELLO_DEFINITION,
        "roleArn": fixture.role_arn,
        "encryptionConfiguration": customer_managed(&fixture.key),
    })
}

/// A read or a write addressing the execution the fixture started.
fn execution_request(fixture: &Fixture) -> Value {
    json!({ "executionArn": fixture.execution })
}

/// A stop, which seals the error and the cause the caller supplied into that execution.
fn stop_request(fixture: &Fixture) -> Value {
    json!({
        "executionArn": fixture.execution,
        "error": STOP_ERROR,
        "cause": STOP_CAUSE,
    })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a create whose read of the key the key's own policy denies",
            operation: "CreateStateMachine",
            withheld: "DescribeKey",
            document: Document::Key,
            request: create_request,
        },
        Row {
            case: "a create whose read of the key the caller's own policy denies",
            operation: "CreateStateMachine",
            withheld: "DescribeKey",
            document: Document::Identity,
            request: create_request,
        },
        Row {
            case: "a create whose data-key mint the key's own policy denies",
            operation: "CreateStateMachine",
            withheld: "GenerateDataKey",
            document: Document::Key,
            request: create_request,
        },
        Row {
            case: "a create whose data-key mint the caller's own policy denies",
            operation: "CreateStateMachine",
            withheld: "GenerateDataKey",
            document: Document::Identity,
            request: create_request,
        },
        Row {
            case: "a history read the key's own policy denies the decrypt of",
            operation: "GetExecutionHistory",
            withheld: "Decrypt",
            document: Document::Key,
            request: execution_request,
        },
        Row {
            case: "a history read the caller's own policy denies the decrypt of",
            operation: "GetExecutionHistory",
            withheld: "Decrypt",
            document: Document::Identity,
            request: execution_request,
        },
        Row {
            case: "a read of the execution's data the caller's own policy denies",
            operation: "DescribeExecution",
            withheld: "Decrypt",
            document: Document::Identity,
            request: execution_request,
        },
        Row {
            case: "a stop whose decrypt the key's own policy denies",
            operation: "StopExecution",
            withheld: "Decrypt",
            document: Document::Key,
            request: stop_request,
        },
        Row {
            case: "a stop whose decrypt the caller's own policy denies",
            operation: "StopExecution",
            withheld: "Decrypt",
            document: Document::Identity,
            request: stop_request,
        },
    ]
}

/// One RUNNING execution of a state machine encrypted under `key` and acting as
/// `role_arn`: the records the reads and the write above address. Made with the
/// account's own published credential, which no identity policy governs, so the setup
/// is unaffected by whatever a row withholds from the caller afterwards.
async fn running_execution(chain: &Chain, name: &str, key: &str, role_arn: &str) -> Fixture {
    let activity = string(
        &chain
            .sfn("CreateActivity", &json!({ "name": format!("{name}-activity") }))
            .await,
        "activityArn",
    );
    let machine = string(
        &chain
            .sfn(
                "CreateStateMachine",
                &json!({
                    "name": name,
                    "definition": activity_definition(
                        &activity,
                        json!({ "TimeoutSeconds": TASK_BOUND_SECONDS }),
                    ),
                    "roleArn": role_arn,
                    "encryptionConfiguration": customer_managed(key),
                }),
            )
            .await,
        "stateMachineArn",
    );
    let execution = string(
        &chain
            .sfn(
                "StartExecution",
                &json!({ "stateMachineArn": machine, "input": EXECUTION_INPUT }),
            )
            .await,
        "executionArn",
    );
    Fixture {
        execution,
        role_arn: role_arn.to_string(),
        key: key.to_string(),
        name: name.to_string(),
    }
}

/// Assert `answer` is the relayed refusal: KMS's own sentence, then the SDK framing, with
/// nothing between them but the one space the framing opens with.
///
/// The sentence is compared WHOLE, which is what says where it ends: a stop after the
/// clause naming the document would leave a sentence this never equals. Splitting the
/// framing off is `execution_data_encryption`'s one parser for it
/// ([`relayed_kms_sentence`]), which also reads its fixed text and its two per-call values.
fn assert_relayed(case: &str, status: u16, answer: &Value, sentence: &str) {
    assert_eq!(
        (status, error_code(answer).as_str()),
        (KMS_ACCESS_DENIED_STATUS, KMS_ACCESS_DENIED),
        "case {case:?}: expected the relayed KMS refusal, got {status} with {answer:?}"
    );
    let message = answer
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert_eq!(
        relayed_kms_sentence(case, message),
        sentence,
        "case {case:?}: expected the relayed sentence to end on the clause naming the \
         document, with no stop before the framing, got {message:?}"
    );
}

/// RULE, end to end: every Step Functions refusal relaying a KMS explicit-deny verdict
/// carries KMS's own sentence — the principal, the use of the key asked for, the key, and
/// the clause naming the document that denied it — closed by that clause and followed
/// straight by the SDK framing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_relayed_explicit_deny_ends_on_the_clause_naming_the_document() {
    for (index, row) in rows().into_iter().enumerate() {
        let Row {
            case,
            operation,
            withheld,
            document,
            request,
        } = row;
        let action = format!("kms:{withheld}");

        let chain = Chain::new();
        let (caller_key, caller_arn) = chain
            .iam_user(
                &format!("relayed-deny-caller-{index}"),
                &caller_policy(match document {
                    Document::Key => None,
                    Document::Identity => Some(&action),
                }),
            )
            .await;
        let role_arn = role(
            &chain,
            &format!("RelayedDenyRole{index}"),
            &data_key_policy(),
        )
        .await;
        let key = chain.create_key(&granting_policy()).await;
        let fixture =
            running_execution(&chain, &format!("relayed-deny-{index}"), &key, &role_arn).await;

        // The key's own policy carries the deny for the rows about that document; for the
        // others it keeps delegating to the account, which leaves the caller's own
        // document — the one carrying the deny — as what decides.
        if matches!(document, Document::Key) {
            chain
                .put_policy(&key, &key_policy_denying(&caller_arn, &action))
                .await;
        }

        let (status, answer) = chain
            .call_as(&caller_key, &SFN, operation, &request(&fixture))
            .await;
        let sentence = format!(
            "User: {caller_arn} is not authorized to perform: {action} on resource: {key} {}",
            document.clause()
        );
        assert_relayed(case, status, &answer, &sentence);
    }
}
