// SPDX-License-Identifier: CC0-1.0

//! The EXECUTION ROLE a sandbox is handed, driven end to end over the wire path with IAM
//! mounted beside the control plane.
//!
//! RULE: an operation that stores a role the SERVICE RUNS AS resolves that role against the
//! account's IAM before anything is written — a role this account does not hold, or whose
//! trust policy does not admit this service's principal, is one no session could ever run
//! under, so the create is refused with the operation's modelled `ValidationException` and
//! no resource is left behind. A browser is such a resource: it reads the enterprise
//! policies it installs and delivers its session recordings AS its `executionRoleArn`.
//!
//! The rows span what the rule generalises over: a role that trusts this service, one that
//! trusts another service only, one that trusts several services including this one, one
//! that trusts nothing at all, roles IAM does not hold under several ARN shapes, and a
//! create that names no role — which stores none and so resolves nothing.
//!
//! The refusal's sentence is fixed per RESOURCE — a browser's role is refused as the
//! `Browser role` — and its one variable part is the caller's own `executionRoleArn`, quoted
//! back verbatim, which the refused rows vary the shape of.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

/// The Region every request here is signed for.
pub(crate) const REGION: &str = "us-east-1";

/// The service principal an AgentCore execution role's trust policy has to admit
/// (`awsService.cloudTrailEventSource` of this service's own model).
pub(crate) const AGENTCORE_PRINCIPAL: &str = "bedrock-agentcore.amazonaws.com";

/// Another service's principal, which an AgentCore role's trust policy naming only it does
/// not admit.
pub(crate) const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";

/// How this service words a BROWSER role it cannot take on: the sentence is fixed, naming the
/// resource whose role failed, and the caller's own `executionRoleArn` is the only part of it
/// that varies.
fn role_refusal(role_arn: &str) -> String {
    format!(
        "Browser role validation failed for '{role_arn}'. Please verify that the role exists \
         and its trust policy allows assumption by this service"
    )
}

/// The control plane with IAM beside it on one shared engine, so the role a create names is
/// resolved against the roles that service really holds.
///
/// Visible to the crate's other suites about an execution role: the SANDBOX and MEMORY
/// families resolve the same role through the same IAM
/// (`tests/all/sandbox_and_memory_execution_role_trust.rs`) and drive this harness rather
/// than a second copy of it.
pub(crate) fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (router, engine)
}

async fn send(router: &MultiServiceRouter, uri: &str, body: &Value) -> (u16, Value) {
    call(router, "PUT", uri, body).await
}

/// The same request under the method the route is bound to, for the families whose create is
/// not a `PUT`. A `Value::Null` body sends no body at all, which is what a read's route takes.
pub(crate) async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &Value,
) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    );
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization)
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if !body.is_null() {
        request = request.header("content-type", "application/json");
    }
    let payload = if body.is_null() {
        Bytes::new()
    } else {
        Bytes::from(serde_json::to_vec(body).expect("the request body serializes"))
    };
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Record the role `name` in IAM's own store, carrying a trust policy that admits
/// `principals`, and answer the ARN IAM holds it under.
pub(crate) fn given_role(
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    principals: &[&str],
) -> String {
    let arn = format!(
        "arn:aws:iam::{}:role/{name}",
        ::engine::emulator_account_id()
    );
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": principals},
            "Action": "sts:AssumeRole",
        }],
    });
    let store = iam::service_state(&**engine).expect("the IAM store of this engine");
    store.lock().roles.insert(
        iam::name_key(name),
        Role {
            path: "/".to_string(),
            role_name: name.to_string(),
            role_id: format!("AROAPROBE{name}"),
            arn: arn.clone(),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: (!principals.is_empty())
                .then(|| document.to_string()),
            description: None,
            max_session_duration: None,
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        },
    );
    arn
}

pub(crate) fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

pub(crate) fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// What a row's `executionRoleArn` names.
pub(crate) enum NamedRole {
    /// A role IAM holds, whose trust policy admits these principals.
    Held(&'static [&'static str]),
    /// An ARN naming no role of this account, built over this `role/…` resource — a bare
    /// name, or a name under an IAM path (`RoleArn`'s own pattern ends `:role/.+$`, so
    /// everything after `role/` is the caller's).
    Absent(&'static str),
    /// No `executionRoleArn` at all.
    None,
}

/// RULE (see the module docs): a browser is created only with a role this service can
/// assume.
#[tokio::test]
async fn a_browser_is_created_only_with_a_role_this_service_can_assume() {
    // (case, what the row's executionRoleArn names, whether the create is served)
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
            NamedRole::Absent("NoSuchBrowserRole"),
            false,
        ),
        (
            "an ARN naming no role of this account, under an IAM path",
            NamedRole::Absent("service-role/NoSuchBrowserRole"),
            false,
        ),
        (
            "an ARN naming no role of this account, with punctuation in the name",
            NamedRole::Absent("no.such_browser-role+probe=1"),
            false,
        ),
        ("a create that names no role", NamedRole::None, true),
    ];

    for (index, (case, named, served)) in rows.into_iter().enumerate() {
        let (router, engine) = emulator();
        let mut body = json!({
            "name": format!("roleBrowser{index}"),
            "networkConfiguration": {"networkMode": "PUBLIC"},
        });
        let role_arn = match named {
            NamedRole::Held(principals) => {
                let arn = given_role(&engine, &format!("BrowserRole{index}"), principals);
                body["executionRoleArn"] = json!(arn);
                Some(arn)
            }
            NamedRole::Absent(resource) => {
                let arn = format!(
                    "arn:aws:iam::{}:role/{resource}",
                    ::engine::emulator_account_id()
                );
                body["executionRoleArn"] = json!(arn);
                Some(arn)
            }
            NamedRole::None => None,
        };

        let (status, answered) = send(&router, "/browsers", &body).await;
        if served {
            assert_eq!(
                status, 202,
                "case {case:?}: expected the create to be served, got {status} ({answered})"
            );
            assert_eq!(
                text(&answered, "status"),
                "READY",
                "case {case:?}: the created browser reports its settled status, got {answered}"
            );
        } else {
            let role_arn = role_arn.as_deref().expect("a refused row names a role");
            assert_eq!(
                (
                    status,
                    error_code(&answered).as_str(),
                    text(&answered, "message")
                ),
                (400, "ValidationException", role_refusal(role_arn)),
                "case {case:?}: expected the modelled 400 naming the role, got {status} \
                 ({answered})"
            );
            // Nothing was written: the account holds no browser of that name, which a
            // second create of the SAME name proves by being served rather than conflicting
            // — once it names a role this service can assume.
            let arn = given_role(&engine, &format!("GoodRole{index}"), &[AGENTCORE_PRINCIPAL]);
            let mut again = body.clone();
            again["executionRoleArn"] = json!(arn);
            let (status, created) = send(&router, "/browsers", &again).await;
            assert_eq!(
                status, 202,
                "case {case:?}: the refused create left no browser behind, so the same name is \
                 free, got {status} ({created})"
            );
        }
    }
}
