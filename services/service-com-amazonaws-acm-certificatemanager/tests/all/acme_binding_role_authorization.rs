// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two decisions a request that HANDS this service an IAM role is
//! settled by, driven over the real wire path (an awsJson1_1 request through the
//! multi-service router into the mounted service).
//!
//! RULE A: binding a role to an ACME external account binding asks this service to act AS
//! that role, which is the IAM action `iam:PassRole` on the ROLE — a permission AWS keeps
//! separate from the permission to create the binding ("to pass a role to a service, a user
//! must have permission to pass the role to the service"). So a caller that may create the
//! binding but holds no readable grant of `iam:PassRole` for the role it names is refused
//! with `AccessDeniedException` naming THAT action on THAT role, and nothing is created; the
//! same call is served once the pass is granted. The grant is decided with
//! `iam:PassedToService` in the context, whose value is the principal this service would
//! assume the role as, and with the tags the ROLE holds under `aws:ResourceTag/<key>`, since
//! the role is the resource this action is performed on — so a pass scoped to another
//! service, or to another tag value, grants nothing here.
//!
//! RULE B: the role's TRUST policy is read for the session this service would make, which
//! passes no source identity and no session tags of its own: a statement narrowed by a
//! clause that session cannot satisfy is no grant for it, so a trust requiring
//! `sts:SourceIdentity` refuses the binding, the same clause written with IAM's `IfExists`
//! suffix — the spelling for "hold when the key carries no value" — admits it, and a clause
//! asserting the key is absent admits it too. A clause over a key this reading cannot decide
//! leaves the statement undecided, which never grants.
//!
//! The role, its trust document, the caller's policies and the session all live in the IAM
//! and STS stores of the SAME shared engine, so what is under test are the documents
//! `iam:CreateRole` / `iam:PutRolePolicy` write. Every accepted binding is read back through
//! a DIFFERENT operation (`DescribeAcmeExternalAccountBinding`), so a response that is not
//! computed from the persisted store cannot pass.
//!
//! The tables span what each rule generalises over: for RULE A what the caller's documents
//! say about the pass (nothing, every resource, exactly that role, another role, a pass
//! scoped to this service, one scoped to another service, one scoped to the tag the role
//! carries, one scoped to another tag value, an explicit deny beside an allow of everything);
//! for RULE B the operator and the qualifier the trust clause is written with.
//!
//! RULE A's rows name a role the IAM store holds with no trust document, which is evidence of
//! nothing about the trust relationship and so leaves the pass as the only decision in play;
//! RULE B's rows are made with the account's own credential, which no identity policy bounds,
//! so the trust document is the only decision in play there.

use serde_json::{json, Value};

use crate::acme_authorization::{
    call_as, given_role_policy, given_session, router_with_identity, session_arn, ACCOUNT_KEY_ID,
    SESSION_KEY_ID,
};
use crate::acme_domain_validation_lifecycle::endpoint_body;
use crate::acme_endpoint_lifecycle::create_endpoint;
use crate::acme_external_account_binding_lifecycle::describe_binding;
use crate::certificate_lifecycle::{error_code, error_message, ACCOUNT};

/// The IAM action a caller performs by handing a role to a service.
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The principal this service assumes a bound role as, which is the value of
/// `iam:PassedToService` for this hand-over and the principal a trust document has to name.
const SERVICE_PRINCIPAL: &str = "acm-acme.amazonaws.com";

/// The create's own action, which every row of RULE A grants.
const CREATE_ACTION: &str = "acm:CreateAcmeExternalAccountBinding";

/// The ARN this account holds the role `name` under.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// Record a role carrying `tags` and NO trust document in the IAM store of the shared
/// engine, as `iam:CreateRole` and `iam:TagRole` record one, and answer the ARN it is held
/// under.
///
/// A role carrying no trust document is evidence of nothing about the trust relationship
/// (RULE B's subject), so a row seeded with one isolates the hand-over decision.
fn given_tagged_role(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    name: &str,
    tags: &[(&str, &str)],
) -> String {
    use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
    let arn = role_arn(name);
    let store = iam::service_state(&**engine).expect("the IAM store");
    store.lock().roles.insert(
        iam::name_key(name),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: name.to_string(),
            role_id: "AROAEXAMPLEACMEPASS01".to_string(),
            arn: arn.clone(),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: None,
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: Some(
                tags.iter()
                    .map(|(key, value)| {
                        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Tag {
                            key: (*key).to_string(),
                            value: (*value).to_string(),
                        }
                    })
                    .collect(),
            ),
            role_last_used: None,
            source_role_template: None,
        },
    );
    arn
}

/// One policy statement.
fn statement(effect: &str, action: &str, resource: &str, condition: Option<Value>) -> Value {
    let mut entry = json!({ "Effect": effect, "Action": action, "Resource": resource });
    if let Some(condition) = condition {
        entry["Condition"] = condition;
    }
    entry
}

/// The document in force on the caller: the create's own action, plus whatever the row says
/// about the hand-over.
fn caller_document(pass_role: Vec<Value>) -> Value {
    let mut statements = vec![statement("Allow", CREATE_ACTION, "*", None)];
    statements.extend(pass_role);
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// RULE A: the hand-over is decided on `iam:PassRole` for the role the request names, under
/// `iam:PassedToService`, so a caller that may create the binding is refused until its
/// documents allow that pass for that role to THIS service.
#[tokio::test]
async fn handing_this_service_a_role_needs_pass_role_on_that_role() {
    let (router, engine) = router_with_identity();
    let endpoint = create_endpoint(&router, "pass role host", &endpoint_body()).await;
    given_session(&engine);
    // The role the request hands over carries one tag, which is what `aws:ResourceTag` on
    // the pass is decided against: the ROLE is the resource this action is performed on.
    let bound = given_tagged_role(&engine, "acme-eab-bound", &[("team", "platform")]);
    let other = role_arn("acme-eab-other");

    // (case, what the caller's documents say about the pass, whether the create is served)
    let rows: Vec<(&str, Vec<Value>, bool)> = vec![
        ("no grant of the pass at all", vec![], false),
        (
            "a pass of every resource",
            vec![statement("Allow", PASS_ROLE_ACTION, "*", None)],
            true,
        ),
        (
            "a pass of exactly the role the request names",
            vec![statement("Allow", PASS_ROLE_ACTION, &bound, None)],
            true,
        ),
        (
            "a pass of another role only",
            vec![statement("Allow", PASS_ROLE_ACTION, &other, None)],
            false,
        ),
        (
            "a pass scoped to the service this role is handed to",
            vec![statement(
                "Allow",
                PASS_ROLE_ACTION,
                "*",
                Some(json!({
                    "StringEquals": { "iam:PassedToService": SERVICE_PRINCIPAL },
                })),
            )],
            true,
        ),
        (
            "a pass scoped to another service",
            vec![statement(
                "Allow",
                PASS_ROLE_ACTION,
                "*",
                Some(json!({
                    "StringEquals": { "iam:PassedToService": "ec2.amazonaws.com" },
                })),
            )],
            false,
        ),
        (
            "a pass scoped to the tag the role carries",
            vec![statement(
                "Allow",
                PASS_ROLE_ACTION,
                "*",
                Some(json!({ "StringEquals": { "aws:ResourceTag/team": "platform" } })),
            )],
            true,
        ),
        (
            "a pass scoped to another tag value",
            vec![statement(
                "Allow",
                PASS_ROLE_ACTION,
                "*",
                Some(json!({ "StringEquals": { "aws:ResourceTag/team": "other" } })),
            )],
            false,
        ),
        (
            "an explicit deny of the pass beside an allow of every resource",
            vec![
                statement("Allow", PASS_ROLE_ACTION, "*", None),
                statement("Deny", PASS_ROLE_ACTION, &bound, None),
            ],
            false,
        ),
    ];

    let mut created: Vec<String> = Vec::new();
    for (case, pass_role, served) in rows {
        let explicit_deny = case.starts_with("an explicit deny");
        given_role_policy(&engine, Some(&caller_document(pass_role)));
        let (status, answer) = call_as(
            &router,
            SESSION_KEY_ID,
            "CreateAcmeExternalAccountBinding",
            &json!({ "AcmeEndpointArn": endpoint, "RoleArn": bound }),
        )
        .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: the create must be served, got {status} {answer}"
            );
            let arn = answer["ExternalAccountBinding"]["AcmeExternalAccountBindingArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the create reported no ARN: {answer}"))
                .to_string();
            let described = describe_binding(&router, case, &arn).await;
            assert_eq!(
                described["RoleArn"].as_str(),
                Some(bound.as_str()),
                "case {case:?}: expected the stored RoleArn {bound}, got {described}"
            );
            created.push(arn);
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: expected HTTP 403, got {status} {answer}"
            );
            assert_eq!(
                error_code(&answer),
                "AccessDeniedException",
                "case {case:?}: expected an AccessDeniedException, got {answer}"
            );
            let reason = if explicit_deny {
                "with an explicit deny in an identity-based policy".to_string()
            } else {
                format!("because no identity-based policy allows the {PASS_ROLE_ACTION} action")
            };
            assert_eq!(
                error_message(&answer),
                format!(
                    "User: {} is not authorized to perform: {PASS_ROLE_ACTION} on resource: \
                     {bound} {reason}",
                    session_arn()
                ),
                "case {case:?}: expected IAM's refusal wording for the pass, got {answer}"
            );
        }

        // A refused create stored nothing: the endpoint holds exactly the bindings the
        // served rows made.
        let (status, listed) = call_as(
            &router,
            ACCOUNT_KEY_ID,
            "ListAcmeExternalAccountBindings",
            &json!({ "AcmeEndpointArn": endpoint }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the owner must list the bindings, got {status} {listed}"
        );
        let mut reported: Vec<String> = listed["ExternalAccountBindings"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no binding list in {listed}"))
            .iter()
            .map(|binding| {
                binding["AcmeExternalAccountBindingArn"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        reported.sort();
        let mut expected = created.clone();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected exactly the bindings the served rows created"
        );
    }
}

/// A trust document granting this service's principal every STS action the assume performs,
/// narrowed by `condition` where a row states one.
fn trust_document(condition: Option<Value>) -> String {
    let mut entry = json!({
        "Effect": "Allow",
        "Principal": { "Service": SERVICE_PRINCIPAL },
        "Action": ["sts:AssumeRole", "sts:SetSourceIdentity", "sts:TagSession"],
    });
    if let Some(condition) = condition {
        entry["Condition"] = condition;
    }
    json!({ "Version": "2012-10-17", "Statement": [entry] }).to_string()
}

/// Record a role carrying `trust` in the IAM store of the shared engine, as
/// `iam:CreateRole` records one, and answer the ARN it is held under.
fn given_role(engine: &std::sync::Arc<engine::InMemoryEngine>, name: &str, trust: &str) -> String {
    use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
    let arn = role_arn(name);
    let store = iam::service_state(&**engine).expect("the IAM store");
    store.lock().roles.insert(
        iam::name_key(name),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: name.to_string(),
            role_id: format!("AROAEXAMPLEACMETRUST{:02}", name.len()),
            arn: arn.clone(),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: Some(trust.to_string()),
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

/// RULE B: the trust document is read for the session this service would make, which states
/// no source identity and no session tags, so a clause is decided against a request that
/// carries no value for those keys.
#[tokio::test]
async fn a_trust_clause_is_decided_against_the_session_this_service_would_make() {
    let (router, engine) = router_with_identity();
    let endpoint = create_endpoint(&router, "trust host", &endpoint_body()).await;

    // (case, the clause the trust statement carries, whether the create is accepted)
    let rows: Vec<(&str, Option<Value>, bool)> = vec![
        ("a trust that states no clause at all", None, true),
        (
            "a trust requiring a source identity",
            Some(json!({ "StringEquals": { "sts:SourceIdentity": "acme-issuer" } })),
            false,
        ),
        (
            "the same requirement written with the IfExists suffix",
            Some(json!({
                "StringEqualsIfExists": { "sts:SourceIdentity": "acme-issuer" },
            })),
            true,
        ),
        (
            "a trust asserting the source identity is absent",
            Some(json!({ "Null": { "sts:SourceIdentity": "true" } })),
            true,
        ),
        (
            "a trust asserting the source identity is present",
            Some(json!({ "Null": { "sts:SourceIdentity": "false" } })),
            false,
        ),
        (
            "a trust requiring a session tag",
            Some(json!({ "StringEquals": { "aws:RequestTag/team": "platform" } })),
            false,
        ),
        (
            "a trust allowing any session tag key the assume passes",
            Some(json!({
                "ForAllValues:StringEquals": { "aws:TagKeys": ["team"] },
            })),
            true,
        ),
        (
            "a trust over a key this reading cannot decide",
            Some(json!({ "StringEquals": { "sts:RoleSessionName": "acme" } })),
            false,
        ),
    ];

    for (index, (case, condition, accepted)) in rows.into_iter().enumerate() {
        let role = given_role(
            &engine,
            &format!("acme-trust-role-{index}"),
            &trust_document(condition),
        );
        let (status, answer) = call_as(
            &router,
            ACCOUNT_KEY_ID,
            "CreateAcmeExternalAccountBinding",
            &json!({ "AcmeEndpointArn": endpoint, "RoleArn": role }),
        )
        .await;
        if accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: the create must be accepted for {role}, got {status} {answer}"
            );
            let arn = answer["ExternalAccountBinding"]["AcmeExternalAccountBindingArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the create reported no ARN: {answer}"))
                .to_string();
            let described = describe_binding(&router, case, &arn).await;
            assert_eq!(
                described["RoleArn"].as_str(),
                Some(role.as_str()),
                "case {case:?}: expected the stored RoleArn {role}, got {described}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: the create must be refused for {role}, got {status} {answer}"
            );
            assert_eq!(
                error_code(&answer),
                "AccessDeniedException",
                "case {case:?}: expected an AccessDeniedException, got {answer}"
            );
            assert_eq!(
                error_message(&answer),
                format!(
                    "Unable to assume role for {role}. Verify that the role exists and its trust \
                     policy grants {SERVICE_PRINCIPAL} access to sts:AssumeRole, \
                     sts:SetSourceIdentity, and sts:TagSession."
                ),
                "case {case:?}: expected this service's wording, got {answer}"
            );
        }
    }
}
