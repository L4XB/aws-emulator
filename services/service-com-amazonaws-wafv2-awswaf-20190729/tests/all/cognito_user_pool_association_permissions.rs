// SPDX-License-Identifier: CC0-1.0

//! Who may put a web ACL in front of an Amazon Cognito USER POOL, and who may take it away
//! — end to end over the wire.
//!
//! The rule under test: `AssociateWebACL` and `DisassociateWebACL` act on the PROTECTED
//! resource, so each is authorized against the action the service that OWNS that resource
//! publishes for the change the call makes, asked for on the resource's own ARN — "this
//! call requires permissions that are specific to the protected resource type" (both
//! operations' own documentation, each of which sends the reader to the per-kind permission
//! list in the WAF Developer Guide). Amazon Cognito publishes ONE ACTION PER DIRECTION for
//! a user pool — `cognito-idp:AssociateWebACL` for putting a web ACL in front of the pool
//! and `cognito-idp:DisassociateWebACL` for taking it away — where API Gateway publishes a
//! single action covering both (`crate::protected_resource_association_authorization`). So
//! a caller holding WAF's own actions, or the pool's action for the OTHER direction, is
//! refused with the AWS-common `AccessDeniedException`, the binding is left exactly as it
//! was, and a caller holding the action for the direction it asked for is served.
//!
//! The decision is the real one: the principals below are IAM's OWN records, written
//! through IAM's own operations over the same engine, and the evaluation is
//! `service_common::iam_authorization`, shared with every other service that authorizes.
//!
//! The tables span what the rule generalises over rather than the one reported call: both
//! directions, several pools (different pool ids and Regions), what the caller's policies
//! say (nothing, only WAF's own actions, the pool's action for the other direction, the
//! right action on that pool, on another pool, the owner's actions account-wide, an
//! explicit deny beside a wildcard allow) and which KIND of principal presents the
//! credential (a role session, an IAM user, the account's own credential).

use serde_json::json;

use crate::protected_resource_association_authorization::{
    allow, assert_access_denied, no_policy_allows, not_authorized, role_session, user,
    web_acl_in_front_of, EXPLICIT_DENY,
};
use crate::web_acl_lifecycle::{create_web_acl, Waf};

/// The action Amazon Cognito publishes for putting a web ACL in front of one of its user
/// pools, as this service's catalogue of protected-resource kinds carries it.
const ASSOCIATE: &str =
    service_com_amazonaws_wafv2_awswaf_20190729::state::COGNITO_ASSOCIATE_WEB_ACL_ACTION;

/// The action it publishes for taking that web ACL away again.
const DISASSOCIATE: &str =
    service_com_amazonaws_wafv2_awswaf_20190729::state::COGNITO_DISASSOCIATE_WEB_ACL_ACTION;

/// The ARN of the user pool `pool_id` in `region`: the form
/// `AssociateWebACLRequest$ResourceArn` documents for an Amazon Cognito user pool
/// ("arn:partition:cognito-idp:region:account-id:userpool/user-pool-id"), which is both what
/// the request carries and what a policy statement about that pool names.
fn pool_arn(region: &str, pool_id: &str) -> String {
    format!(
        "arn:aws:cognito-idp:{region}:{}:userpool/{pool_id}",
        ::engine::emulator_account_id()
    )
}

/// RULE: putting a web ACL in front of a user pool needs the pool owner's own
/// `AssociateWebACL` action on that pool — so a caller without it binds nothing, and one
/// holding it is served.
#[tokio::test]
async fn attaching_to_a_user_pool_needs_the_pools_own_association_action() {
    let (waf, engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(&waf, "REGIONAL", "pool-front-door", json!([])).await;

    // (case, the pool addressed, the caller's inline policies, the clause IAM refuses with,
    // or `None` when the call is served)
    let rows: &[(&str, String, Vec<String>, Option<String>)] = &[
        (
            "a role holding nothing at all",
            pool_arn("us-west-2", "us-west-2_aBcDeFgHi"),
            Vec::new(),
            Some(no_policy_allows(ASSOCIATE)),
        ),
        (
            "a role holding only WAF's own actions",
            pool_arn("us-west-2", "us-west-2_jKlMnOpQr"),
            vec![allow(json!("wafv2:*"), json!("*"))],
            Some(no_policy_allows(ASSOCIATE)),
        ),
        (
            "a role holding the pool's REMOVAL action only",
            pool_arn("eu-west-1", "eu-west-1_sTuVwXyZa"),
            vec![allow(json!(DISASSOCIATE), json!("*"))],
            Some(no_policy_allows(ASSOCIATE)),
        ),
        (
            "a role holding the action on ANOTHER pool",
            pool_arn("us-west-2", "us-west-2_bCdEfGhIj"),
            vec![allow(
                json!(ASSOCIATE),
                json!(pool_arn("us-west-2", "us-west-2_zZzZzZzZz")),
            )],
            Some(no_policy_allows(ASSOCIATE)),
        ),
        (
            "a role denied the action beside a wildcard allow",
            pool_arn("ap-southeast-2", "ap-southeast-2_kLmNoPqRs"),
            vec![
                allow(json!("*"), json!("*")),
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Deny",
                        "Action": ASSOCIATE,
                        "Resource": pool_arn("ap-southeast-2", "ap-southeast-2_kLmNoPqRs"),
                    }],
                })
                .to_string(),
            ],
            Some(EXPLICIT_DENY.to_string()),
        ),
        (
            "a role holding the action on that pool",
            pool_arn("us-west-2", "us-west-2_tUvWxYzAb"),
            vec![allow(
                json!(ASSOCIATE),
                json!(pool_arn("us-west-2", "us-west-2_tUvWxYzAb")),
            )],
            None,
        ),
        (
            "a role holding the pool owner's actions account-wide",
            pool_arn("us-east-1", "us-east-1_cDeFgHiJk"),
            vec![allow(json!("cognito-idp:*"), json!("*"))],
            None,
        ),
        (
            "a role holding the action on every pool of one Region",
            pool_arn("us-west-2", "us-west-2_lMnOpQrSt"),
            vec![allow(json!(ASSOCIATE), json!(pool_arn("us-west-2", "*")))],
            None,
        ),
    ];

    for (index, (case, pool, policies, refusal)) in rows.iter().enumerate() {
        let principal = role_session(
            &waf,
            &engine,
            &format!("pool-operator-{index}"),
            "/emulator/",
            &format!("attach{index}"),
            policies,
        )
        .await;
        let (status, body) = waf
            .call_as(
                &principal.access_key_id,
                "AssociateWebACL",
                json!({ "ResourceArn": pool, "WebACLArn": &web_acl_arn }),
            )
            .await;
        // Read with the account's own credential, so what the caller did or did not change
        // is observed independently of that caller's own permissions.
        let bound = web_acl_in_front_of(&waf, pool).await;
        match refusal {
            Some(reason) => {
                assert_access_denied(case, status, &body);
                // Which of IAM's two rules refused is part of the sentence, and the row says
                // which one its policies earn.
                assert_eq!(
                    body["Message"].as_str().unwrap_or_default(),
                    not_authorized(&principal.arn, ASSOCIATE, pool, reason),
                    "case {case:?}: expected IAM's refusal sentence, got {body}"
                );
                assert_eq!(
                    bound, None,
                    "case {case:?}: a refused attach must bind nothing, got {bound:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the attach to be served, got {status} with {body}"
                );
                assert_eq!(
                    bound.as_deref(),
                    Some(web_acl_arn.as_str()),
                    "case {case:?}: expected the web ACL in front of the pool, got {bound:?}"
                );
            }
        }
    }
}

/// RULE: the documents in force are read per request, so GRANTING the pool's action to the
/// principal that was just refused is what makes the very same call succeed — and taking it
/// away again refuses it once more.
#[tokio::test]
async fn granting_the_pools_action_serves_the_call_that_was_refused() {
    let (waf, engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(&waf, "REGIONAL", "granted-acl", json!([])).await;
    let pool = pool_arn("us-west-2", "us-west-2_gRaNtEdPo");
    let principal = role_session(
        &waf,
        &engine,
        "granted-role",
        "/emulator/",
        "granted",
        &[allow(json!("wafv2:*"), json!("*"))],
    )
    .await;

    let associate = || {
        waf.call_as(
            &principal.access_key_id,
            "AssociateWebACL",
            json!({ "ResourceArn": &pool, "WebACLArn": &web_acl_arn }),
        )
    };

    let (status, body) = associate().await;
    assert_access_denied("before the grant", status, &body);

    // IAM's own write, the way an operator grants a live role.
    crate::protected_resource_association_authorization::put_role_policy(
        &waf,
        "granted-role",
        "pool-association",
        &allow(json!(ASSOCIATE), json!(&pool)),
    )
    .await;

    let (status, body) = associate().await;
    assert_eq!(
        status, 200,
        "case \"after the grant\": expected the same call to be served, got {status} with {body}"
    );
    let bound = web_acl_in_front_of(&waf, &pool).await;
    assert_eq!(
        bound.as_deref(),
        Some(web_acl_arn.as_str()),
        "case \"after the grant\": expected the web ACL in front of the pool, got {bound:?}"
    );

    // And deleting that document lifts the grant again, so the next call is refused.
    crate::protected_resource_association_authorization::delete_role_policy(
        &waf,
        "granted-role",
        "pool-association",
    )
    .await;
    let (status, body) = associate().await;
    assert_access_denied("after the grant was deleted", status, &body);

    // The same grant written as a customer-managed policy ATTACHED to the role is the other
    // way an operator writes one, and it is in force exactly as the inline document was.
    let policy_arn = crate::protected_resource_association_authorization::create_policy(
        &waf,
        "pool-association-policy",
        &allow(json!(ASSOCIATE), json!(&pool)),
    )
    .await;
    crate::protected_resource_association_authorization::attach_role_policy(
        &waf,
        "granted-role",
        &policy_arn,
    )
    .await;
    let (status, body) = associate().await;
    assert_eq!(
        status, 200,
        "case \"after the managed policy was attached\": expected the call to be served, got \
         {status} with {body}"
    );
}

/// RULE: taking the web ACL away needs the pool owner's `DisassociateWebACL` action, which
/// is a DIFFERENT action from the one that authorizes the attach — so the grant that served
/// the attach does not serve the detach, and the binding survives a refused detach.
#[tokio::test]
async fn detaching_from_a_user_pool_needs_the_pools_own_removal_action() {
    let (waf, engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(&waf, "REGIONAL", "pool-front-door", json!([])).await;

    // (case, the pool addressed, the caller's one inline policy, the clause IAM refuses the
    // DETACH with, or `None` when the detach is served)
    let rows: &[(&str, String, String, Option<String>)] = &[
        (
            "the attach grant alone",
            pool_arn("us-west-2", "us-west-2_aBcDeFgHi"),
            allow(json!(ASSOCIATE), json!("*")),
            Some(no_policy_allows(DISASSOCIATE)),
        ),
        (
            "only WAF's own actions",
            pool_arn("eu-central-1", "eu-central-1_jKlMnOpQr"),
            allow(json!("wafv2:*"), json!("*")),
            Some(no_policy_allows(DISASSOCIATE)),
        ),
        (
            "both of the pool's actions on that pool",
            pool_arn("us-west-2", "us-west-2_sTuVwXyZa"),
            allow(
                json!([ASSOCIATE, DISASSOCIATE]),
                json!(pool_arn("us-west-2", "us-west-2_sTuVwXyZa")),
            ),
            None,
        ),
        (
            "the pool owner's actions account-wide",
            pool_arn("us-west-2", "us-west-2_bCdEfGhIj"),
            allow(json!("cognito-idp:*"), json!("*")),
            None,
        ),
    ];

    for (index, (case, pool, policy, refusal)) in rows.iter().enumerate() {
        // The binding is written with the account's own credential, so every row starts from
        // a pool that IS protected whatever the row's policy allows.
        waf.ok(
            "AssociateWebACL",
            json!({ "ResourceArn": pool, "WebACLArn": &web_acl_arn }),
        )
        .await;
        let principal = role_session(
            &waf,
            &engine,
            &format!("pool-remover-{index}"),
            "/emulator/",
            &format!("detach{index}"),
            ::std::slice::from_ref(policy),
        )
        .await;
        let (status, body) = waf
            .call_as(
                &principal.access_key_id,
                "DisassociateWebACL",
                json!({ "ResourceArn": pool }),
            )
            .await;
        let left = web_acl_in_front_of(&waf, pool).await;
        match refusal {
            Some(reason) => {
                assert_access_denied(case, status, &body);
                assert_eq!(
                    body["Message"].as_str().unwrap_or_default(),
                    not_authorized(&principal.arn, DISASSOCIATE, pool, reason),
                    "case {case:?}: expected IAM's refusal sentence, got {body}"
                );
                assert_eq!(
                    left.as_deref(),
                    Some(web_acl_arn.as_str()),
                    "case {case:?}: the refused detach must leave the binding alone, got \
                     {left:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the detach to be served, got {status} with {body}"
                );
                assert_eq!(
                    left, None,
                    "case {case:?}: expected the binding to be gone, got {left:?}"
                );
            }
        }
    }
}

/// RULE: the decision is about the PRINCIPAL the credential speaks for, whichever kind it
/// is — so an IAM user's own policies decide its calls exactly as a role session's do, and
/// the account's own published credential, which holds no IAM policies, is not bounded by
/// this gate.
#[tokio::test]
async fn every_kind_of_principal_is_judged_on_its_own_policies_for_a_pool() {
    let (waf, _engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(&waf, "REGIONAL", "pool-front-door", json!([])).await;
    let pool = pool_arn("us-west-2", "us-west-2_uVwXyZaBc");

    // An IAM user holding only WAF's own actions is refused, named by its OWN ARN.
    let refused_user = user(
        &waf,
        "waf-only-pool-user",
        &allow(json!("wafv2:*"), json!("*")),
    )
    .await;
    let (status, body) = waf
        .call_as(
            &refused_user.access_key_id,
            "AssociateWebACL",
            json!({ "ResourceArn": &pool, "WebACLArn": &web_acl_arn }),
        )
        .await;
    let case = "an IAM user holding only WAF's actions";
    assert_access_denied(case, status, &body);
    assert_eq!(
        body["Message"].as_str().unwrap_or_default(),
        not_authorized(
            &refused_user.arn,
            ASSOCIATE,
            &pool,
            &no_policy_allows(ASSOCIATE)
        ),
        "case {case:?}: expected IAM's sentence naming the user, got {body}"
    );

    // An IAM user holding the pool's own action is served.
    let allowed_user = user(
        &waf,
        "pool-operator-user",
        &allow(json!(ASSOCIATE), json!(&pool)),
    )
    .await;
    let (status, body) = waf
        .call_as(
            &allowed_user.access_key_id,
            "AssociateWebACL",
            json!({ "ResourceArn": &pool, "WebACLArn": &web_acl_arn }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"an IAM user holding the pool's action\": expected the attach to be served, got \
         {status} with {body}"
    );

    // The account's own published credential holds no IAM policies at all, so it is not
    // bounded here — which is also what lets the setup calls above run.
    let (status, body) = waf
        .call("DisassociateWebACL", json!({ "ResourceArn": &pool }))
        .await;
    assert_eq!(
        status, 200,
        "case \"the account's own credential\": expected the detach to be served, got {status} \
         with {body}"
    );
    let left = web_acl_in_front_of(&waf, &pool).await;
    assert_eq!(
        left, None,
        "case \"the account's own credential\": expected the binding to be gone, got {left:?}"
    );
}
