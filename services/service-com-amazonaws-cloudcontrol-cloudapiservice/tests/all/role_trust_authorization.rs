// SPDX-License-Identifier: CC0-1.0

//! Whether this service can ASSUME the role a request hands it, read from the account's own IAM
//! records.
//!
//! The rule every case here holds the service to: **`RoleArn` is "the ARN of the IAM role for
//! Cloud Control API to use when performing this resource operation"
//! (`smithy_query(query="doc",shape="CreateResourceInput",member="RoleArn")`), so the operation
//! is carried out AS that role — which means assuming it, and a service may assume a role only
//! where the role's trust policy lets its principal take `sts:AssumeRole`. A role this account
//! HOLDS whose trust policy withholds that grant from every principal that would do the assuming
//! is therefore one this service is not authorized to act as: every operation that takes the
//! member refuses the request with HTTP 403 `AccessDeniedException`, before anything the request
//! names is resolved. A role whose trust policy DOES admit one of those principals, and a role of
//! the published form the account holds no record of, are each carried out.**
//!
//! Why it matters: the role is the only thing standing between a caller and the permissions the
//! operation runs with. A service that acts as a role whose owner never trusted it to would let
//! any caller that can name a role borrow that role's permissions, and a client reading the
//! accepted answer would believe a trust relationship exists that does not.
//!
//! The rows differ along what the rule generalises over: WHICH principal the trust policy admits
//! (the service's own, the one its resource handlers run under, both of them, another principal
//! of the same service, another service entirely), whether the grant is withheld by naming
//! another principal, by an explicit `Deny` over the right one, or by naming another action, and
//! whether the account holds the role at all — each against every operation of this service that
//! takes the member.
//!
//! `role_authorization`'s own unit tests hold the neighbouring half of the same step: which
//! values name a role at all.

use serde_json::{json, Value};

use super::emulator::{code, message, Emulator};

/// The type every row acts on: a customer managed policy, whose owning service is the same IAM
/// the roles below live in, so one emulator holds both.
const MANAGED_POLICY: &str = "AWS::IAM::ManagedPolicy";

/// The modelled refusal a role this service may not act as is stated with, and the status this
/// awsJson1_0 service answers it with.
const ACCESS_DENIED: &str = "AccessDeniedException";
const REFUSAL_STATUS: u16 = 403;

/// How this service words a role it may not assume, around the ARN the request carried — spelled
/// out here rather than read from the crate, so the rows pin the text.
fn unable_to_assume(role_arn: &str) -> String {
    format!(
        "Unable to assume role {role_arn}: the role is either invalid or does not grant \
         CloudFormation permission to assume it"
    )
}

/// One statement of a trust policy: `principal` may take `action` on the role.
fn statement(effect: &str, principal: &str, action: &str) -> Value {
    json!({
        "Effect": effect,
        "Principal": { "Service": principal },
        "Action": action,
    })
}

/// A trust policy carrying `statements`.
fn trust(statements: Vec<Value>) -> String {
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// The text of the FIRST `<tag>` element of an awsQuery answer, which is how the role the IAM
/// service created reports the ARN it assigned.
fn element_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].to_string())
}

/// Create the role `name` with `document` as its trust policy through IAM's OWN API, answering
/// the ARN that service assigned it.
async fn given_role(emulator: &Emulator, name: &str, document: &str) -> String {
    let (status, body) = emulator
        .iam(
            "CreateRole",
            &[
                ("RoleName", name),
                ("AssumeRolePolicyDocument", document),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "role {name:?}: expected HTTP 200 from iam:CreateRole, got {status} with {body}"
    );
    element_text(&body, "Arn")
        .unwrap_or_else(|| panic!("role {name:?}: expected an <Arn> in {body}"))
}

/// Every operation of this service that takes a `RoleArn`, each asked with `role_arn` — the
/// answers a row judges.
async fn answers_with(
    emulator: &Emulator,
    role_arn: &str,
    policy_name: &str,
) -> Vec<(&'static str, (u16, Value))> {
    let identifier = engine::emulator_arn("iam", "", &format!("policy/{policy_name}"));
    let desired = json!({
        "ManagedPolicyName": policy_name,
        "PolicyDocument": {
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "s3:GetObject",
                "Resource": "arn:aws:s3:::example/*",
            }],
        },
    });
    vec![
        (
            "CreateResource",
            emulator
                .cc(
                    "CreateResource",
                    json!({
                        "TypeName": MANAGED_POLICY,
                        "DesiredState": desired.to_string(),
                        "RoleArn": role_arn,
                    }),
                )
                .await,
        ),
        (
            "GetResource",
            emulator
                .cc(
                    "GetResource",
                    json!({
                        "TypeName": MANAGED_POLICY,
                        "Identifier": identifier,
                        "RoleArn": role_arn,
                    }),
                )
                .await,
        ),
        (
            "UpdateResource",
            emulator
                .cc(
                    "UpdateResource",
                    json!({
                        "TypeName": MANAGED_POLICY,
                        "Identifier": identifier,
                        "PatchDocument": json!([
                            { "op": "add", "path": "/Description", "value": "patched" }
                        ])
                        .to_string(),
                        "RoleArn": role_arn,
                    }),
                )
                .await,
        ),
        (
            "DeleteResource",
            emulator
                .cc(
                    "DeleteResource",
                    json!({
                        "TypeName": MANAGED_POLICY,
                        "Identifier": identifier,
                        "RoleArn": role_arn,
                    }),
                )
                .await,
        ),
        (
            "ListResources",
            emulator
                .cc(
                    "ListResources",
                    json!({ "TypeName": MANAGED_POLICY, "RoleArn": role_arn }),
                )
                .await,
        ),
    ]
}

/// One row: why it is a row, the trust policy the role carries, and whether this service can
/// assume it.
struct Row {
    case: &'static str,
    /// The role's name, which is also what the policy each operation names is called after, so
    /// no two rows act on one resource.
    name: &'static str,
    /// The statements of the role's trust policy, or `None` for a role the account never held.
    statements: Option<Vec<Value>>,
    /// Whether the account's records show a role this service may assume.
    assumable: bool,
}

/// The principal this API assumes a role as, the CloudFormation ones its resource handlers run
/// under, and two principals that are neither.
const OWN_PRINCIPAL: &str = "cloudcontrolapi.amazonaws.com";
const SERVICE_PRINCIPAL: &str = "cloudformation.amazonaws.com";
const HANDLER_PRINCIPAL: &str = "resources.cloudformation.amazonaws.com";
const ANOTHER_PRINCIPAL: &str = "hooks.cloudformation.amazonaws.com";
const ANOTHER_SERVICE: &str = "lambda.amazonaws.com";

/// The action a role is assumed by, and one that is not it.
const ASSUME_ROLE: &str = "sts:AssumeRole";
const ANOTHER_ACTION: &str = "sts:TagSession";

#[tokio::test]
async fn a_role_whose_trust_policy_withholds_this_service_fails_authorization() {
    let emulator = Emulator::with_iam();
    let rows = vec![
        Row {
            case: "a role trusting the principal this API assumes it as",
            name: "cc-trusting-this-api",
            statements: Some(vec![statement("Allow", OWN_PRINCIPAL, ASSUME_ROLE)]),
            assumable: true,
        },
        Row {
            case: "a role trusting the service principal CloudFormation assumes it as",
            name: "cc-trusting-the-service",
            statements: Some(vec![statement("Allow", SERVICE_PRINCIPAL, ASSUME_ROLE)]),
            assumable: true,
        },
        Row {
            case: "a role trusting the principal the resource handlers run under",
            name: "cc-trusting-the-handlers",
            statements: Some(vec![statement("Allow", HANDLER_PRINCIPAL, ASSUME_ROLE)]),
            assumable: true,
        },
        Row {
            case: "a role trusting both of them",
            name: "cc-trusting-both",
            statements: Some(vec![
                statement("Allow", SERVICE_PRINCIPAL, ASSUME_ROLE),
                statement("Allow", HANDLER_PRINCIPAL, ASSUME_ROLE),
            ]),
            assumable: true,
        },
        Row {
            case: "a role trusting another principal of the same service",
            name: "cc-trusting-another-principal",
            statements: Some(vec![statement("Allow", ANOTHER_PRINCIPAL, ASSUME_ROLE)]),
            assumable: false,
        },
        Row {
            case: "a role trusting another service entirely",
            name: "cc-trusting-another-service",
            statements: Some(vec![statement("Allow", ANOTHER_SERVICE, ASSUME_ROLE)]),
            assumable: false,
        },
        Row {
            case: "a role whose trust policy denies the principal it also allows",
            name: "cc-denying-the-service",
            statements: Some(vec![
                statement("Allow", SERVICE_PRINCIPAL, ASSUME_ROLE),
                statement("Deny", SERVICE_PRINCIPAL, ASSUME_ROLE),
            ]),
            assumable: false,
        },
        Row {
            case: "a role trusting the service for another action than assuming it",
            name: "cc-trusting-another-action",
            statements: Some(vec![statement("Allow", SERVICE_PRINCIPAL, ANOTHER_ACTION)]),
            assumable: false,
        },
        Row {
            // No record of the role at all: it may belong to another account, so the account's
            // records are evidence of nothing and the operation is carried out.
            case: "a role of the published form the account holds no record of",
            name: "cc-never-created",
            statements: None,
            assumable: true,
        },
    ];

    for Row {
        case,
        name,
        statements,
        assumable,
    } in rows
    {
        let role_arn = match statements {
            Some(statements) => given_role(&emulator, name, &trust(statements)).await,
            None => engine::emulator_arn("iam", "", &format!("role/{name}")),
        };
        let refusal = unable_to_assume(&role_arn);
        for (operation, (status, body)) in answers_with(&emulator, &role_arn, name).await {
            let case = format!("{case} ({operation})");
            if assumable {
                assert_ne!(
                    message(&body),
                    refusal,
                    "case {case:?}: the account's records show no reason this service could not \
                     assume the role, so the call must be carried out, got {status} with body \
                     {body:?}"
                );
            } else {
                assert_eq!(
                    (status, code(&body), message(&body)),
                    (REFUSAL_STATUS, ACCESS_DENIED.to_string(), refusal.clone()),
                    "case {case:?}: expected HTTP {REFUSAL_STATUS} {ACCESS_DENIED} \
                     {refusal:?}, got {status} with body {body:?}"
                );
            }
        }
    }
}
