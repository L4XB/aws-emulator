// SPDX-License-Identifier: CC0-1.0

//! Who may put a web ACL in front of a protected resource, and who may take it away —
//! end to end over the wire.
//!
//! The rule under test: `AssociateWebACL` and `DisassociateWebACL` act on the PROTECTED
//! resource, which belongs to another service, so each is authorized against the action
//! that service publishes for SETTING the web ACL in front of one of its resources, asked
//! for on the protected resource's own ARN — "this call requires permissions that are
//! specific to the protected resource type" (both operations' own documentation, each of
//! which sends the reader to the per-kind permission list in the WAF Developer Guide).
//! For an API Gateway REST API stage that action is `apigateway:SetWebACL` on the stage
//! itself, so a caller holding only WAF's own actions is refused with the AWS-common
//! `AccessDeniedException` and the binding is left exactly as it was, while a caller
//! holding the stage's own action is served. Which action it is comes from the owning
//! service, so a kind whose owner publishes one action per DIRECTION (an Amazon Cognito
//! user pool's `cognito-idp:AssociateWebACL` and `cognito-idp:DisassociateWebACL`) is
//! judged by the one for the call that was made.
//!
//! The decision is the real one: the principals below are IAM's OWN records, written
//! through IAM's own operations over the same engine (`CreateRole` + `PutRolePolicy`,
//! `CreateUser` + `PutUserPolicy` + `CreateAccessKey`), and the evaluation is
//! `service_common::iam_authorization`, shared with every other service that authorizes.
//!
//! The tables span what the rule generalises over rather than the one reported call: both
//! operations, several stages (different APIs, stage names and Regions), what the caller's
//! policies say (nothing, only WAF's own actions, the stage's own action on that stage, on
//! another stage, account-wide, an explicit deny beside a wildcard allow), which KIND of
//! principal presents the credential (a role session, an IAM user, the account's own
//! credential) and which KIND of protected resource is addressed (one whose owner's action
//! this catalogue carries, and one it does not).

use serde_json::{json, Value};

use crate::web_acl_lifecycle::{create_web_acl, Waf};

/// The region the stages below live in, which is also the one the harness signs for.
const REGION: &str = "us-west-2";

/// The action API Gateway publishes for setting the web ACL in front of one of its REST
/// API stages, as this service's catalogue of protected-resource kinds carries it.
const SET_WEB_ACL: &str = service_com_amazonaws_wafv2_awswaf_20190729::state::API_GATEWAY_SET_WEB_ACL_ACTION;

/// The action Amazon Cognito publishes for putting a web ACL in front of one of its user
/// pools, as this service's catalogue carries it — a kind whose owner publishes one action
/// per direction rather than one covering both.
const ASSOCIATE_WEB_ACL_ON_A_USER_POOL: &str =
    service_com_amazonaws_wafv2_awswaf_20190729::state::COGNITO_ASSOCIATE_WEB_ACL_ACTION;

/// The AWS-common error code an authorization refusal carries, and the status this
/// endpoint answers it under.
pub(crate) const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// The status this `awsJson1_1` endpoint answers that refusal under, which is the status it
/// answers every refusal of the caller under: the error class travels in the body's
/// `__type`.
pub(crate) const ACCESS_DENIED_STATUS: u16 = 400;

/// Assert that `body` answered at `status` is this endpoint's authorization refusal.
pub(crate) fn assert_access_denied(case: &str, status: u16, body: &Value) {
    let code = body["__type"].as_str().unwrap_or_default();
    assert_eq!(
        status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected {ACCESS_DENIED_STATUS} {ACCESS_DENIED_CODE}, got {status} \
         with {body}"
    );
    assert!(
        code.ends_with(ACCESS_DENIED_CODE),
        "case {case:?}: expected the error code {ACCESS_DENIED_CODE}, got {code:?} in {body}"
    );
}

/// The ARN of the stage `stage_name` of the REST API `rest_api_id`, in `region`: the form
/// `AssociateWebACLRequest$ResourceArn` documents for an API Gateway REST API, which is
/// both what the request carries and what a policy statement about that stage names.
fn stage_arn(region: &str, rest_api_id: &str, stage_name: &str) -> String {
    format!("arn:aws:apigateway:{region}::/restapis/{rest_api_id}/stages/{stage_name}")
}

/// A principal a call is signed as: the access key id it presents, and the ARN a refusal
/// must blame it by.
pub(crate) struct Principal {
    pub(crate) access_key_id: String,
    pub(crate) arn: String,
}

/// One policy document allowing `actions` on `resources`.
pub(crate) fn allow(actions: Value, resources: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": resources }],
    })
    .to_string()
}

/// Percent-encode one `application/x-www-form-urlencoded` component, leaving only RFC
/// 3986's unreserved characters literal — so a policy document's braces and quotes survive
/// the round trip to IAM.
fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The text between `<name>` and `</name>` in an awsQuery response.
fn xml_element(document: &str, name: &str) -> Option<String> {
    let opened = document.split_once(&format!("<{name}>"))?.1;
    Some(opened.split_once(&format!("</{name}>"))?.0.to_string())
}

/// One awsQuery setup call to IAM, signed with the account's own credential.
async fn iam(waf: &Waf, action: &str, params: &[(&str, String)]) -> String {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = ::http::Request::builder()
        .method("POST")
        .uri("https://iam.amazonaws.com/")
        .header("host", "iam.amazonaws.com")
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={}/20260101/{REGION}/iam/aws4_request, \
                 SignedHeaders=host, Signature=00",
                Waf::DEFAULT_ACCESS_KEY_ID
            ),
        )
        .body(::bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let (status, text) = waf.dispatch(request).await;
    assert_eq!(
        status, 200,
        "case {action:?}: the IAM setup call must succeed, got {status} with {text}"
    );
    text
}

/// Create a customer-managed policy carrying `document` and answer its ARN — IAM's own
/// `CreatePolicy`, the other way an operator writes a grant.
pub(crate) async fn create_policy(waf: &Waf, policy_name: &str, document: &str) -> String {
    let created = iam(
        waf,
        "CreatePolicy",
        &[
            ("PolicyName", policy_name.to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    )
    .await;
    xml_element(&created, "Arn")
        .unwrap_or_else(|| panic!("CreatePolicy answers the policy's Arn, got {created}"))
}

/// Attach the managed policy `policy_arn` to the role `role_name` — IAM's own
/// `AttachRolePolicy`.
pub(crate) async fn attach_role_policy(waf: &Waf, role_name: &str, policy_arn: &str) {
    iam(
        waf,
        "AttachRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyArn", policy_arn.to_string()),
        ],
    )
    .await;
}

/// Put `document` in force on the role `role_name` as the inline policy `policy_name`, the
/// way an operator grants a live role — IAM's own `PutRolePolicy`, which replaces whatever
/// document that name held.
pub(crate) async fn put_role_policy(waf: &Waf, role_name: &str, policy_name: &str, document: &str) {
    iam(
        waf,
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", policy_name.to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    )
    .await;
}

/// Delete the inline policy `policy_name` from the role `role_name`, the way an operator
/// withdraws a grant — IAM's own `DeleteRolePolicy`.
pub(crate) async fn delete_role_policy(waf: &Waf, role_name: &str, policy_name: &str) {
    iam(
        waf,
        "DeleteRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", policy_name.to_string()),
        ],
    )
    .await;
}

/// Create an IAM role under `path` carrying `policies` as its inline policies, record a
/// SESSION of it, and answer the credential that session is presented by.
///
/// The role and its documents are IAM's OWN records, written through IAM's own operations.
/// The session is recorded where the operation that MINTS a temporary credential records
/// it — the role-session record in the IAM store of this same engine, keyed by the access
/// key id the credential is presented under, which is the one place a serving service can
/// read which principal such a credential speaks for. Written here rather than minted
/// through the token service, because that service's own dependencies reach this one.
///
/// `path` is carried so the role is held under an ARN that is NOT its session's: an
/// assumed-role session ARN carries no path, so a decision taken on the session ARN alone
/// would find no document at all.
pub(crate) async fn role_session(
    waf: &Waf,
    engine: &::std::sync::Arc<::engine::InMemoryEngine>,
    role_name: &str,
    path: &str,
    session_name: &str,
    policies: &[String],
) -> Principal {
    use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_state;

    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id()) },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    iam(
        waf,
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("Path", path.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    for (index, policy) in policies.iter().enumerate() {
        iam(
            waf,
            "PutRolePolicy",
            &[
                ("RoleName", role_name.to_string()),
                ("PolicyName", format!("inline-{index}")),
                ("PolicyDocument", policy.clone()),
            ],
        )
        .await;
    }
    let account = ::engine::emulator_account_id();
    let session_arn = format!("arn:aws:sts::{account}:assumed-role/{role_name}/{session_name}");
    let access_key_id = format!(
        "ASIA{}",
        session_name.to_uppercase().replace(['-', '_'], "")
    );
    let minted = iam_state::now();
    let store =
        iam_state::service_state(&**engine).expect("the IAM service is mounted on this engine");
    store.lock().record_role_session(
        &access_key_id,
        iam_state::RoleSessionRecord {
            session_arn: session_arn.clone(),
            role_arn: iam_state::role_arn(path, role_name),
            expires: ::aws_smithy_types::DateTime::from_secs(minted.secs() + 3_600),
            scope: Default::default(),
            tags: Vec::new(),
            federated_claims: Vec::new(),
        },
        minted,
    );
    Principal {
        access_key_id,
        arn: session_arn,
    }
}

/// Create an IAM user carrying `policy` as its inline policy, mint a long-term access key
/// for it, and answer that credential — the other kind of principal a signed call can
/// speak for.
pub(crate) async fn user(waf: &Waf, user_name: &str, policy: &str) -> Principal {
    let created = iam(waf, "CreateUser", &[("UserName", user_name.to_string())]).await;
    let arn = xml_element(&created, "Arn")
        .unwrap_or_else(|| panic!("CreateUser answers the user's Arn, got {created}"));
    iam(
        waf,
        "PutUserPolicy",
        &[
            ("UserName", user_name.to_string()),
            ("PolicyName", "inline".to_string()),
            ("PolicyDocument", policy.to_string()),
        ],
    )
    .await;
    let minted = iam(waf, "CreateAccessKey", &[("UserName", user_name.to_string())]).await;
    Principal {
        access_key_id: xml_element(&minted, "AccessKeyId")
            .unwrap_or_else(|| panic!("CreateAccessKey answers an AccessKeyId, got {minted}")),
        arn,
    }
}

/// The web ACL `GetWebACLForResource` reports in front of `resource_arn`, read with the
/// account's own credential so what a refused caller did or did not change is observed
/// independently of that caller's own permissions.
pub(crate) async fn web_acl_in_front_of(waf: &Waf, resource_arn: &str) -> Option<String> {
    let reported = waf
        .ok(
            "GetWebACLForResource",
            json!({ "ResourceArn": resource_arn }),
        )
        .await;
    reported["WebACL"]["ARN"].as_str().map(str::to_string)
}

/// The refusal IAM words an identity-based authorization failure with: who was refused,
/// which action, on which resource, and which of IAM's rules refused it.
pub(crate) fn not_authorized(principal: &str, action: &str, resource: &str, reason: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         {reason}"
    )
}

/// The clause IAM closes that sentence with when no readable statement allows the action —
/// its DEFAULT deny.
pub(crate) fn no_policy_allows(action: &str) -> String {
    format!("because no identity-based policy allows the {action} action")
}

/// The clause IAM closes it with when a readable statement DENIES the action explicitly.
pub(crate) const EXPLICIT_DENY: &str = "with an explicit deny in an identity-based policy";

/// RULE: detaching a web ACL from a protected resource is authorized by the OWNING
/// service's set-web-ACL action on that resource — so a caller holding only WAF's own
/// actions is refused, with IAM's sentence naming that action, and the binding survives.
#[tokio::test]
async fn detaching_needs_the_owning_services_set_web_acl_action() {
    let (waf, engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(&waf, "REGIONAL", "front-door", json!([])).await;

    // (case, the stage addressed, the role's inline policies, the clause IAM refuses with)
    let waf_only = allow(
        json!(["wafv2:GetWebACL", "wafv2:DisassociateWebACL"]),
        json!("*"),
    );
    let rows: &[(&str, String, Vec<String>, String)] = &[
        (
            "a role holding only WAF's own actions",
            stage_arn(REGION, "a1b2c3d4e5", "prod"),
            vec![waf_only.clone()],
            no_policy_allows(SET_WEB_ACL),
        ),
        (
            "a role holding nothing at all",
            stage_arn(REGION, "f6g7h8i9j0", "beta"),
            Vec::new(),
            no_policy_allows(SET_WEB_ACL),
        ),
        (
            "a role holding the action on ANOTHER stage",
            stage_arn(REGION, "k1l2m3n4o5", "v1"),
            vec![allow(
                json!(SET_WEB_ACL),
                json!(stage_arn(REGION, "zzzzzzzzzz", "prod")),
            )],
            no_policy_allows(SET_WEB_ACL),
        ),
        (
            "a role denied the action beside a wildcard allow",
            stage_arn(REGION, "p6q7r8s9t0", "canary"),
            vec![
                allow(json!("*"), json!("*")),
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Deny",
                        "Action": SET_WEB_ACL,
                        "Resource": stage_arn(REGION, "p6q7r8s9t0", "canary"),
                    }],
                })
                .to_string(),
            ],
            EXPLICIT_DENY.to_string(),
        ),
    ];

    for (index, (case, stage, policies, reason)) in rows.iter().enumerate() {
        waf.ok(
            "AssociateWebACL",
            json!({ "ResourceArn": stage, "WebACLArn": &web_acl_arn }),
        )
        .await;
        let principal = role_session(
            &waf,
            &engine,
            &format!("waf-operator-{index}"),
            "/emulator/",
            &format!("probe{index}"),
            policies,
        )
        .await;
        let (status, body) = waf
            .call_as(
                &principal.access_key_id,
                "DisassociateWebACL",
                json!({ "ResourceArn": stage }),
            )
            .await;
        assert_access_denied(case, status, &body);
        // Which of IAM's two rules refused is part of the sentence, and the row says which
        // one its policies earn: an explicit deny names itself, and everything else falls to
        // IAM's default deny, whose clause names the action no policy allowed.
        assert_eq!(
            body["Message"].as_str().unwrap_or_default(),
            not_authorized(&principal.arn, SET_WEB_ACL, stage, reason),
            "case {case:?}: expected IAM's refusal sentence, got {body}"
        );
        let still = web_acl_in_front_of(&waf, stage).await;
        assert_eq!(
            still.as_deref(),
            Some(web_acl_arn.as_str()),
            "case {case:?}: the refused call must leave the binding alone, got {still:?}"
        );
    }
}

/// RULE: the same action authorizes the ATTACH, so a caller without it binds nothing — and
/// the grant is read for the action and the resource it names, so a caller holding the
/// stage's own action is served and the binding is the one it asked for.
#[tokio::test]
async fn attaching_needs_the_same_action_and_a_grant_serves_both_calls() {
    let (waf, engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(&waf, "REGIONAL", "front-door", json!([])).await;

    // (case, the stage addressed, the role's inline policy, whether the call is served)
    let rows: &[(&str, String, String, bool)] = &[
        (
            "only WAF's own actions",
            stage_arn(REGION, "a1b2c3d4e5", "prod"),
            allow(json!("wafv2:*"), json!("*")),
            false,
        ),
        (
            "the stage's own action on that stage",
            stage_arn(REGION, "f6g7h8i9j0", "beta"),
            allow(json!(SET_WEB_ACL), json!(stage_arn(REGION, "f6g7h8i9j0", "beta"))),
            true,
        ),
        (
            "the owning service's actions account-wide",
            stage_arn(REGION, "k1l2m3n4o5", "v1"),
            allow(json!("apigateway:*"), json!("*")),
            true,
        ),
        (
            "the stage's own action on every stage of one API",
            stage_arn(REGION, "p6q7r8s9t0", "canary"),
            allow(
                json!(SET_WEB_ACL),
                json!(stage_arn(REGION, "p6q7r8s9t0", "*")),
            ),
            true,
        ),
    ];

    for (index, (case, stage, policy, served)) in rows.iter().enumerate() {
        let principal = role_session(
            &waf,
            &engine,
            &format!("stage-operator-{index}"),
            "/emulator/",
            &format!("attach{index}"),
            ::std::slice::from_ref(policy),
        )
        .await;
        let (status, body) = waf
            .call_as(
                &principal.access_key_id,
                "AssociateWebACL",
                json!({ "ResourceArn": stage, "WebACLArn": &web_acl_arn }),
            )
            .await;
        let bound = web_acl_in_front_of(&waf, stage).await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the attach to be served, got {status} with {body}"
            );
            assert_eq!(
                bound.as_deref(),
                Some(web_acl_arn.as_str()),
                "case {case:?}: expected the web ACL to be in front of the stage, got {bound:?}"
            );
            // And the SAME grant serves the detach, which is the same permission.
            let (status, body) = waf
                .call_as(
                    &principal.access_key_id,
                    "DisassociateWebACL",
                    json!({ "ResourceArn": stage }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the detach to be served, got {status} with {body}"
            );
            let left = web_acl_in_front_of(&waf, stage).await;
            assert_eq!(
                left, None,
                "case {case:?}: expected the binding to be gone, got {left:?}"
            );
        } else {
            assert_access_denied(case, status, &body);
            assert_eq!(
                bound, None,
                "case {case:?}: a refused attach must bind nothing, got {bound:?}"
            );
        }
    }
}

/// RULE: the decision is about the PRINCIPAL the credential speaks for, whichever kind it
/// is — so an IAM user's own policies decide its calls exactly as a role session's do, and
/// the account's own published credential, which holds no IAM policies, is not bounded by
/// this gate.
#[tokio::test]
async fn every_kind_of_principal_is_judged_on_its_own_policies() {
    let (waf, _engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(&waf, "REGIONAL", "front-door", json!([])).await;
    let stage = stage_arn(REGION, "u1v2w3x4y5", "prod");

    // An IAM user holding only WAF's own actions is refused, named by its OWN ARN.
    let refused_user = user(&waf, "waf-only-user", &allow(json!("wafv2:*"), json!("*"))).await;
    let (status, body) = waf
        .call_as(
            &refused_user.access_key_id,
            "AssociateWebACL",
            json!({ "ResourceArn": &stage, "WebACLArn": &web_acl_arn }),
        )
        .await;
    assert_access_denied(
        "an IAM user holding only WAF's actions",
        status,
        &body,
    );
    assert_eq!(
        body["Message"].as_str().unwrap_or_default(),
        not_authorized(
            &refused_user.arn,
            SET_WEB_ACL,
            &stage,
            &no_policy_allows(SET_WEB_ACL)
        ),
        "case \"an IAM user holding only WAF's actions\": expected IAM's sentence naming the \
         user, got {body}"
    );

    // An IAM user holding the stage's own action is served.
    let allowed_user = user(
        &waf,
        "stage-operator-user",
        &allow(json!(SET_WEB_ACL), json!(&stage)),
    )
    .await;
    let (status, body) = waf
        .call_as(
            &allowed_user.access_key_id,
            "AssociateWebACL",
            json!({ "ResourceArn": &stage, "WebACLArn": &web_acl_arn }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"an IAM user holding the stage's action\": expected the attach to be served, \
         got {status} with {body}"
    );

    // The account's own published credential holds no IAM policies at all, so it is not
    // bounded here — which is also what lets the setup calls above run.
    let (status, body) = waf
        .call(
            "DisassociateWebACL",
            json!({ "ResourceArn": &stage }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the account's own credential\": expected the detach to be served, got \
         {status} with {body}"
    );
    let left = web_acl_in_front_of(&waf, &stage).await;
    assert_eq!(
        left, None,
        "case \"the account's own credential\": expected the binding to be gone, got {left:?}"
    );

    // A principal the IAM store holds no record for at all presents a credential this gate
    // does not bound either, exactly as the account's own does.
    let (status, body) = waf
        .call_as(
            "AKIDNOSUCHPRINCIPAL00",
            "AssociateWebACL",
            json!({ "ResourceArn": &stage, "WebACLArn": &web_acl_arn }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a credential IAM holds no record for\": expected the attach to be served, got \
         {status} with {body}"
    );
}

/// RULE: the action is the one the OWNING service publishes, read off the KIND of resource
/// the request addresses — so the same WAF-only caller is refused on a kind whose owner
/// publishes an action, by IAM's sentence naming THAT action, and served on a kind this
/// catalogue carries no owner's action for.
#[tokio::test]
async fn the_action_refused_on_is_the_one_the_owning_service_publishes() {
    let (waf, engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(&waf, "REGIONAL", "front-door", json!([])).await;
    let principal = role_session(
        &waf,
        &engine,
        "waf-only-role",
        "/emulator/",
        "kinds",
        &[allow(json!("wafv2:*"), json!("*"))],
    )
    .await;

    // (case, the resource addressed, the action its owner publishes for putting a web ACL in
    // front of it, or `None` for a kind this catalogue carries none for)
    let rows: &[(&str, String, Option<&str>)] = &[
        (
            "an API Gateway REST API stage",
            stage_arn(REGION, "a1b2c3d4e5", "prod"),
            Some(SET_WEB_ACL),
        ),
        (
            "an Application Load Balancer",
            format!(
                "arn:aws:elasticloadbalancing:{REGION}:123456789012:loadbalancer/app/prod-alb/\
                 50dc6c495c0c9188"
            ),
            None,
        ),
        (
            "an AppSync GraphQL API",
            format!("arn:aws:appsync:{REGION}:123456789012:apis/abcdefghijklmnopqrstuvwxyz"),
            None,
        ),
        (
            "a Cognito user pool",
            format!("arn:aws:cognito-idp:{REGION}:123456789012:userpool/{REGION}_aBcDeFgHi"),
            Some(ASSOCIATE_WEB_ACL_ON_A_USER_POOL),
        ),
    ];

    for (case, resource_arn, published) in rows {
        let (status, body) = waf
            .call_as(
                &principal.access_key_id,
                "AssociateWebACL",
                json!({ "ResourceArn": resource_arn, "WebACLArn": &web_acl_arn }),
            )
            .await;
        if let Some(action) = published {
            assert_access_denied(case, status, &body);
            assert_eq!(
                body["Message"].as_str().unwrap_or_default(),
                not_authorized(
                    &principal.arn,
                    action,
                    resource_arn,
                    &no_policy_allows(action)
                ),
                "case {case:?}: expected IAM's sentence naming {action}, got {body}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the attach to be served, got {status} with {body}"
            );
            let bound = web_acl_in_front_of(&waf, resource_arn).await;
            assert_eq!(
                bound.as_deref(),
                Some(web_acl_arn.as_str()),
                "case {case:?}: expected the web ACL to be in front of the resource, got \
                 {bound:?}"
            );
        }
    }
}
