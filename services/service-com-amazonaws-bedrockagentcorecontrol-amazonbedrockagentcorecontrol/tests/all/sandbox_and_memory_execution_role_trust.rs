// SPDX-License-Identifier: CC0-1.0

//! The EXECUTION ROLE a code interpreter and a memory are handed, driven end to end over the
//! wire path with IAM mounted beside the control plane.
//!
//! RULE: an operation that stores a role the SERVICE RUNS AS resolves that role against the
//! account's IAM before anything is written — a role this account does not hold, or whose
//! trust policy does not admit this service's principal, is one no session of it could ever
//! run under, so the write is refused with the operation's modelled `ValidationException` and
//! no resource is left behind. A code interpreter is such a resource ("the IAM role that
//! provides permissions for the code interpreter to access Amazon Web Services services"), and
//! so is a memory, whose strategies extract and consolidate its records as the role the
//! request names — on the create and, for a memory, on the update that supplies one.
//!
//! The rows span what the rule generalises over: the FAMILY the role is handed to, the
//! operation that hands it over, a role that trusts this service, one that trusts another
//! service only, one that trusts several services including this one, one that trusts nothing
//! at all, roles IAM does not hold under several ARN shapes, and a request that names no role
//! — which stores none and so resolves nothing.
//!
//! The harness is `tests/all/browser_execution_role_trust.rs`'s, which pins the same rule for a
//! browser: one shared engine carrying both the control plane and the IAM store the role is
//! resolved against, so the trust documents under test are the ones IAM's own handlers write.

use serde_json::{json, Value};

use crate::browser_execution_role_trust::{
    call, emulator, error_code, given_role, text, NamedRole, AGENTCORE_PRINCIPAL, LAMBDA_PRINCIPAL,
};

/// How the SANDBOX family words an execution role it cannot take on: the sentence is fixed,
/// naming the resource whose role failed, and the caller's own value is the only part of it that
/// varies.
fn sandbox_role_refusal(subject: &str, role_arn: &str) -> String {
    format!(
        "{subject} role validation failed for '{role_arn}'. Please verify that the role exists \
         and its trust policy allows assumption by this service"
    )
}

/// How the MEMORY family words it: its own class, naming the OPERATION that failed and the
/// remedy, and quoting nothing of the request — the member that failed is reported in the
/// `fieldList` instead.
fn memory_role_refusal(operation: &str) -> String {
    format!("Validation failed during {operation}: Please provide a role with a valid trust policy")
}

/// One family's write that hands this service a role: the route it is bound to, the member the
/// role arrives in, the sentence that family refuses an unassumable role with, and where the
/// created resource's status is read back from.
struct Handover {
    case: &'static str,
    method: &'static str,
    uri: &'static str,
    member: &'static str,
    /// The sentence the family refuses `role_arn` with.
    refusal: fn(&str) -> String,
    /// The request body every row of this family sends, beside the role member.
    body: fn(&str) -> Value,
    /// Where the served answer carries the resource's status.
    status_pointer: &'static str,
    /// The status a served create reports.
    served_status: &'static str,
}

/// The families this suite drives: the two this rule was not enforced for.
const HANDOVERS: &[Handover] = &[
    Handover {
        case: "a code interpreter",
        method: "PUT",
        uri: "/code-interpreters",
        member: "executionRoleArn",
        refusal: code_interpreter_refusal,
        body: code_interpreter_body,
        status_pointer: "/status",
        served_status: "READY",
    },
    Handover {
        case: "a memory",
        method: "POST",
        uri: "/memories/create",
        member: "memoryExecutionRoleArn",
        refusal: create_memory_refusal,
        body: memory_body,
        status_pointer: "/memory/status",
        served_status: "CREATING",
    },
];

/// The sandbox sentence for a code interpreter's own role.
fn code_interpreter_refusal(role_arn: &str) -> String {
    sandbox_role_refusal("CodeInterpreter", role_arn)
}

/// The memory sentence for the create, which quotes none of the request.
fn create_memory_refusal(_role_arn: &str) -> String {
    memory_role_refusal("CreateMemory")
}

/// The body a code interpreter create carries beside its role: the required name and network
/// configuration (`smithy_query operation=CreateCodeInterpreter`).
fn code_interpreter_body(name: &str) -> Value {
    json!({
        "name": name,
        "networkConfiguration": {"networkMode": "SANDBOX"},
    })
}

/// The body a memory create carries beside its role: the required name and event expiry
/// (`smithy_query operation=CreateMemory`, whose `eventExpiryDuration` is 3..3650 days).
fn memory_body(name: &str) -> Value {
    json!({
        "name": name,
        "eventExpiryDuration": 30,
    })
}

/// What a row's answer must be.
fn assert_row(
    case: &str,
    handover: &Handover,
    served: bool,
    role_arn: Option<&str>,
    status: u16,
    answered: &Value,
) {
    if served {
        assert_eq!(
            status, 202,
            "case {case:?}: expected the write to be served, got {status} ({answered})"
        );
        let reported = answered
            .pointer(handover.status_pointer)
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            reported, handover.served_status,
            "case {case:?}: the created resource reports its own status, got {answered}"
        );
    } else {
        let role_arn = role_arn.expect("a refused row names a role");
        assert_eq!(
            (
                status,
                error_code(answered).as_str(),
                text(answered, "message")
            ),
            (400, "ValidationException", (handover.refusal)(role_arn)),
            "case {case:?}: expected the modelled 400 naming the role, got {status} ({answered})"
        );
    }
}

/// RULE (see the module docs): a sandbox and a memory are created only with a role this
/// service can assume.
#[tokio::test]
async fn a_sandbox_and_a_memory_are_created_only_with_a_role_this_service_can_assume() {
    // (case, what the row's role member names, whether the write is served)
    let rows: [(&str, NamedRole, bool); 8] = [
        (
            "a role that trusts this service",
            NamedRole::Held(&[AGENTCORE_PRINCIPAL]),
            true,
        ),
        (
            "a role that trusts several services, this one among them",
            NamedRole::Held(&[LAMBDA_PRINCIPAL, AGENTCORE_PRINCIPAL]),
            true,
        ),
        (
            "a role whose trust policy names only another service",
            NamedRole::Held(&[LAMBDA_PRINCIPAL]),
            false,
        ),
        (
            "a role carrying no trust policy at all",
            NamedRole::Held(&[]),
            false,
        ),
        (
            "an ARN naming no role of this account",
            NamedRole::Absent("NoSuchSandboxRole"),
            false,
        ),
        (
            "an ARN naming no role of this account, under an IAM path",
            NamedRole::Absent("service-role/NoSuchSandboxRole"),
            false,
        ),
        (
            "an ARN naming no role of this account, with punctuation in the name",
            NamedRole::Absent("no.such_sandbox-role+probe=1"),
            false,
        ),
        ("a request that names no role", NamedRole::None, true),
    ];

    for handover in HANDOVERS {
        for (index, (case, named, served)) in rows.iter().enumerate() {
            let case = format!("{}: {case}", handover.case);
            let (router, engine) = emulator();
            let mut body = (handover.body)(&format!("roleProbe{index}"));
            let role_arn = match named {
                NamedRole::Held(principals) => {
                    let arn = given_role(&engine, &format!("SandboxRole{index}"), principals);
                    body[handover.member] = json!(arn);
                    Some(arn)
                }
                NamedRole::Absent(resource) => {
                    let arn = format!(
                        "arn:aws:iam::{}:role/{resource}",
                        ::engine::emulator_account_id()
                    );
                    body[handover.member] = json!(arn);
                    Some(arn)
                }
                NamedRole::None => None,
            };

            let (status, answered) = call(&router, handover.method, handover.uri, &body).await;
            assert_row(
                &case,
                handover,
                *served,
                role_arn.as_deref(),
                status,
                &answered,
            );
            if *served {
                continue;
            }
            // Nothing was written: the same name is still free, which a second write of it
            // proves by being served once it names a role this service can assume.
            let arn = given_role(&engine, &format!("GoodRole{index}"), &[AGENTCORE_PRINCIPAL]);
            let mut again = body.clone();
            again[handover.member] = json!(arn);
            let (status, created) = call(&router, handover.method, handover.uri, &again).await;
            assert_eq!(
                status, 202,
                "case {case:?}: the refused write left nothing behind, so the same name is \
                 free, got {status} ({created})"
            );
        }
    }
}

/// RULE: the same resolution decides an UPDATE that supplies a memory's execution role — the
/// role it would extract as — and a role this service cannot assume leaves the stored memory
/// exactly as it was.
#[tokio::test]
async fn a_memory_update_stores_only_a_role_this_service_can_assume() {
    let (router, engine) = emulator();
    let trusted = given_role(&engine, "MemoryUpdateRole", &[AGENTCORE_PRINCIPAL]);
    let mut created_body = memory_body("updateProbe");
    created_body["memoryExecutionRoleArn"] = json!(trusted);
    let (status, created) = call(&router, "POST", "/memories/create", &created_body).await;
    assert_eq!(
        status, 202,
        "setup: the memory must be created, got {status} ({created})"
    );
    let memory_id = created
        .pointer("/memory/id")
        .and_then(Value::as_str)
        .expect("a created memory reports its id")
        .to_string();

    // (case, the role the update names, whether the update is served)
    let rows: [(&str, NamedRole, bool); 3] = [
        (
            "a role that trusts another service only",
            NamedRole::Held(&[LAMBDA_PRINCIPAL]),
            false,
        ),
        (
            "an ARN naming no role of this account",
            NamedRole::Absent("NoSuchMemoryRole"),
            false,
        ),
        (
            "a role that trusts this service",
            NamedRole::Held(&[AGENTCORE_PRINCIPAL]),
            true,
        ),
    ];

    for (index, (case, named, served)) in rows.into_iter().enumerate() {
        let role_arn = match named {
            NamedRole::Held(principals) => {
                given_role(&engine, &format!("MemoryUpdate{index}"), principals)
            }
            NamedRole::Absent(resource) => format!(
                "arn:aws:iam::{}:role/{resource}",
                ::engine::emulator_account_id()
            ),
            NamedRole::None => unreachable!("every update row names a role"),
        };
        let (status, answered) = call(
            &router,
            "PUT",
            &format!("/memories/{memory_id}/update"),
            &json!({"memoryExecutionRoleArn": role_arn}),
        )
        .await;
        if served {
            assert_eq!(
                status, 202,
                "case {case:?}: expected the update to be served, got {status} ({answered})"
            );
        } else {
            assert_eq!(
                (
                    status,
                    error_code(&answered).as_str(),
                    text(&answered, "message")
                ),
                (
                    400,
                    "ValidationException",
                    memory_role_refusal("UpdateMemory")
                ),
                "case {case:?}: expected the modelled 400 naming the operation, got {status} \
                 ({answered})"
            );
        }
        // Whatever the verdict, the stored role is the one the last SERVED write left.
        let (status, read) = call(
            &router,
            "GET",
            &format!("/memories/{memory_id}/details"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the memory must still be readable, got {status} ({read})"
        );
        let stored = read
            .pointer("/memory/memoryExecutionRoleArn")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let expected = if served { role_arn.as_str() } else { &trusted };
        assert_eq!(
            stored, expected,
            "case {case:?}: expected the stored role to be {expected:?}, got {read}"
        );
    }
}
