// SPDX-License-Identifier: CC0-1.0

//! Who may be told WHICH web ACL is in front of a protected resource — end to end over the
//! wire.
//!
//! The rule under test: `GetWebACLForResource` hands back the retrieved web ACL's whole
//! configuration, and that is a READ of that web ACL, which the operation says itself —
//! "this call uses GetWebACL, to verify that your account has permission to access the
//! retrieved web ACL. If you get an error that indicates that your account isn't authorized
//! to perform wafv2:GetWebACL on the resource …" (its own documentation). So the caller has
//! to hold `wafv2:GetWebACL` ON THE RETRIEVED WEB ACL's own ARN: a caller whose
//! identity-based policies do not allow it is refused with the AWS-common
//! `AccessDeniedException` and the configuration is not disclosed, while a caller that holds
//! it is answered the same tree `GetWebACL` answers. A resource that carries no binding
//! retrieved no web ACL at all, so there is nothing to read and nothing to disclose: the
//! null web ACL `GetWebACLForResourceResponse$WebACL` documents is still the answer.
//!
//! The decision is the real one: the principals below are IAM's OWN records, written
//! through IAM's own operations over the same engine, and the evaluation is
//! `service_common::iam_authorization`, shared with every other service that authorizes.
//!
//! The tables span what the rule generalises over rather than the one reported call: what
//! the caller's policies say (nothing, every WAF action EXCEPT the read, the read on that
//! web ACL, the read on another web ACL, WAF's actions account-wide, an explicit deny
//! beside a wildcard allow), which KIND of protected resource the report is asked about,
//! which KIND of principal presents the credential, and whether the resource carries a
//! binding at all.

use serde_json::{json, Value};

use crate::protected_resource_association_authorization::{
    allow, assert_access_denied, no_policy_allows, not_authorized, role_session, user,
    EXPLICIT_DENY,
};
use crate::web_acl_associations::PROTECTED_RESOURCES;
use crate::web_acl_lifecycle::{create_web_acl, rule, sqli_statement, Waf};

/// WAF's own action for reading a web ACL, as this service names it — the permission this
/// report needs on the web ACL it retrieved.
const GET_WEB_ACL: &str = service_com_amazonaws_wafv2_awswaf_20190729::state::GET_WEB_ACL_ACTION;

/// The documented protected-resource forms a REGIONAL web ACL can be put in front of, which
/// is every row of the shared catalogue except the two served from CloudFront's edge (an
/// Amplify application of either generation takes a CLOUDFRONT-scoped web ACL).
fn regional_resources() -> Vec<(&'static str, &'static str)> {
    PROTECTED_RESOURCES
        .iter()
        .filter(|(_, _, resource_type)| {
            crate::web_acl_associations::web_acl_scope(resource_type) == "REGIONAL"
        })
        .map(|(case, arn, _)| (*case, *arn))
        .collect()
}

/// The web ACL a `GetWebACLForResource` response reports, or `None` when it reports the
/// null web ACL `GetWebACLForResourceResponse$WebACL` documents for a resource that carries
/// no binding.
fn reported_web_acl(body: &Value) -> Option<&Value> {
    body.get("WebACL").filter(|web_acl| !web_acl.is_null())
}

/// RULE: the report discloses the retrieved web ACL only to a caller IAM allows to read
/// THAT web ACL — and a refused report discloses nothing and changes nothing.
#[tokio::test]
async fn the_report_needs_wafv2_get_web_acl_on_the_retrieved_web_acl() {
    let (waf, engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(
        &waf,
        "REGIONAL",
        "reported-acl",
        json!([rule("block-sqli", sqli_statement())]),
    )
    .await;
    let (_, other_acl_arn, _) =
        create_web_acl(&waf, "REGIONAL", "another-acl", json!([])).await;

    // (case, the caller's inline policies, the clause IAM refuses with, or `None` when the
    // report is served)
    let rows: &[(&str, Vec<String>, Option<String>)] = &[
        (
            "a role holding nothing at all",
            Vec::new(),
            Some(no_policy_allows(GET_WEB_ACL)),
        ),
        (
            "a role holding every WAF action except the web ACL read",
            vec![allow(
                json!([
                    "wafv2:GetWebACLForResource",
                    "wafv2:AssociateWebACL",
                    "wafv2:ListWebACLs",
                    "wafv2:ListResourcesForWebACL",
                ]),
                json!("*"),
            )],
            Some(no_policy_allows(GET_WEB_ACL)),
        ),
        (
            "a role holding the read on ANOTHER web ACL",
            vec![allow(json!(GET_WEB_ACL), json!(&other_acl_arn))],
            Some(no_policy_allows(GET_WEB_ACL)),
        ),
        (
            "a role denied the read beside a wildcard allow",
            vec![
                allow(json!("*"), json!("*")),
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Deny",
                        "Action": GET_WEB_ACL,
                        "Resource": &web_acl_arn,
                    }],
                })
                .to_string(),
            ],
            Some(EXPLICIT_DENY.to_string()),
        ),
        (
            "a role holding the read on that web ACL",
            vec![allow(json!(GET_WEB_ACL), json!(&web_acl_arn))],
            None,
        ),
        (
            "a role holding WAF's actions account-wide",
            vec![allow(json!("wafv2:*"), json!("*"))],
            None,
        ),
    ];

    // What the account's own credential is answered, which is what a served caller must be
    // answered too and what a refused one must not change.
    let resources = regional_resources();
    for (_, resource_arn) in &resources {
        waf.ok(
            "AssociateWebACL",
            json!({ "ResourceArn": resource_arn, "WebACLArn": &web_acl_arn }),
        )
        .await;
    }
    let as_the_account = waf
        .ok(
            "GetWebACLForResource",
            json!({ "ResourceArn": resources[0].1 }),
        )
        .await;

    for (index, (case, policies, refusal)) in rows.iter().enumerate() {
        let principal = role_session(
            &waf,
            &engine,
            &format!("acl-reader-{index}"),
            "/emulator/",
            &format!("report{index}"),
            policies,
        )
        .await;
        // Every documented resource kind a REGIONAL web ACL protects, so the decision is
        // about the web ACL that was retrieved and not about the kind of resource it was
        // reached through.
        for (resource_case, resource_arn) in &resources {
            let case = format!("{case}, asked about {resource_case}");
            let (status, body) = waf
                .call_as(
                    &principal.access_key_id,
                    "GetWebACLForResource",
                    json!({ "ResourceArn": resource_arn }),
                )
                .await;
            match refusal {
                Some(reason) => {
                    assert_access_denied(&case, status, &body);
                    assert_eq!(
                        body["Message"].as_str().unwrap_or_default(),
                        not_authorized(&principal.arn, GET_WEB_ACL, &web_acl_arn, reason),
                        "case {case:?}: expected IAM's refusal sentence naming the web ACL, \
                         got {body}"
                    );
                    assert!(
                        reported_web_acl(&body).is_none(),
                        "case {case:?}: a refused report must disclose no web ACL, got {body}"
                    );
                }
                None => {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: expected the report to be served, got {status} with \
                         {body}"
                    );
                    assert_eq!(
                        body["WebACL"], as_the_account["WebACL"],
                        "case {case:?}: expected the web ACL the account's own credential is \
                         answered ({}), got {body}",
                        as_the_account["WebACL"]
                    );
                }
            }
        }
    }

    // None of the refusals disturbed anything: the account's own credential is answered
    // exactly what it was answered before.
    let still = waf
        .ok(
            "GetWebACLForResource",
            json!({ "ResourceArn": resources[0].1 }),
        )
        .await;
    assert_eq!(
        still, as_the_account,
        "the refused reports must leave the report unchanged, got {still}"
    );
}

/// RULE: the permission is about the web ACL the call RETRIEVED, so a resource that carries
/// no binding retrieved none and is answered the null web ACL whoever asks — while the same
/// caller is refused the resource that IS protected.
#[tokio::test]
async fn a_resource_carrying_no_binding_is_reported_to_any_caller() {
    let (waf, engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(&waf, "REGIONAL", "half-bound-acl", json!([])).await;
    let resources = regional_resources();
    let (bound_case, bound_arn) = resources[0];
    let principal = role_session(
        &waf,
        &engine,
        "no-read-role",
        "/emulator/",
        "unbound",
        &[allow(json!("wafv2:AssociateWebACL"), json!("*"))],
    )
    .await;

    waf.ok(
        "AssociateWebACL",
        json!({ "ResourceArn": bound_arn, "WebACLArn": &web_acl_arn }),
    )
    .await;

    for (case, resource_arn) in resources.iter().skip(1) {
        let (status, body) = waf
            .call_as(
                &principal.access_key_id,
                "GetWebACLForResource",
                json!({ "ResourceArn": resource_arn }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a resource carrying no binding must be reported, got {status} with \
             {body}"
        );
        assert!(
            reported_web_acl(&body).is_none(),
            "case {case:?}: expected the null web ACL, got {body}"
        );
    }

    let (status, body) = waf
        .call_as(
            &principal.access_key_id,
            "GetWebACLForResource",
            json!({ "ResourceArn": bound_arn }),
        )
        .await;
    assert_access_denied(bound_case, status, &body);

    // And the parameter is still judged ahead of any of this: an ARN no web ACL can be put
    // in front of is the same refusal for this caller as for any other, because nothing was
    // retrieved to read.
    waf.refused(
        "GetWebACLForResource",
        json!({ "ResourceArn": "arn:aws:s3:::a-bucket-is-not-protected" }),
        "WAFInvalidParameterException",
        "an ARN of no protected resource kind",
    )
    .await;
}

/// RULE: the decision is about the PRINCIPAL the credential speaks for — so an IAM user is
/// judged on its own policies, and the account's own published credential, which holds no
/// IAM policies, is not bounded by this gate.
#[tokio::test]
async fn every_kind_of_principal_is_judged_on_its_own_policies_for_the_report() {
    let (waf, _engine) = Waf::mounting_iam();
    let (_, web_acl_arn, _) = create_web_acl(&waf, "REGIONAL", "principal-acl", json!([])).await;
    let (_, resource_arn) = regional_resources()[0];
    waf.ok(
        "AssociateWebACL",
        json!({ "ResourceArn": resource_arn, "WebACLArn": &web_acl_arn }),
    )
    .await;

    let refused_user = user(
        &waf,
        "no-read-user",
        &allow(json!("wafv2:AssociateWebACL"), json!("*")),
    )
    .await;
    let (status, body) = waf
        .call_as(
            &refused_user.access_key_id,
            "GetWebACLForResource",
            json!({ "ResourceArn": resource_arn }),
        )
        .await;
    let case = "an IAM user without the web ACL read";
    assert_access_denied(case, status, &body);
    assert_eq!(
        body["Message"].as_str().unwrap_or_default(),
        not_authorized(
            &refused_user.arn,
            GET_WEB_ACL,
            &web_acl_arn,
            &no_policy_allows(GET_WEB_ACL)
        ),
        "case {case:?}: expected IAM's sentence naming the user, got {body}"
    );

    let allowed_user = user(
        &waf,
        "acl-reader-user",
        &allow(json!(GET_WEB_ACL), json!(&web_acl_arn)),
    )
    .await;
    let (status, body) = waf
        .call_as(
            &allowed_user.access_key_id,
            "GetWebACLForResource",
            json!({ "ResourceArn": resource_arn }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"an IAM user holding the web ACL read\": expected the report to be served, got \
         {status} with {body}"
    );
    assert_eq!(
        body["WebACL"]["ARN"].as_str(),
        Some(web_acl_arn.as_str()),
        "case \"an IAM user holding the web ACL read\": expected the bound web ACL, got {body}"
    );

    // The account's own published credential holds no IAM policies at all, so it is not
    // bounded here — which is also what lets the setup calls above run.
    let reported = waf
        .ok("GetWebACLForResource", json!({ "ResourceArn": resource_arn }))
        .await;
    assert_eq!(
        reported["WebACL"]["ARN"].as_str(),
        Some(web_acl_arn.as_str()),
        "case \"the account's own credential\": expected the bound web ACL, got {reported}"
    );
}
