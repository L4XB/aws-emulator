// SPDX-License-Identifier: CC0-1.0

//! One organization, two services, and the REQUEST that puts the caller into the topology
//! Firewall Manager's management-account gate is served in: accepting the invitation to
//! join an organization another account manages.
//!
//! RULE: membership of an AWS Organizations organization is per-account state a REQUEST
//! writes — `CreateOrganization` makes the caller that organization's management account,
//! and `AcceptHandshake` on an invitation to join ("Only a member account can accept the
//! following handshakes: Invitation to join (INVITE)") makes it a MEMBER of the
//! organization that invited it, whose `Organization$MasterAccountId` is another account.
//! An account that has sent neither belongs to none and reads HTTP 404
//! `AWSOrganizationsNotInUseException`. Which of the three it stands in is what every
//! organization-scoped service answers from: an operation only the organization's
//! management account can perform — Firewall Manager's `ListAdminAccountsForOrganization`
//! ("This operation can be called only from the organization's management account") and a
//! `GetAdminScope` of ANOTHER account's scope — is refused for a member caller with the
//! modelled `InvalidOperationException` (HTTP 400) naming the calling account and the
//! management account Organizations reports, while the calls that are not reserved to that
//! account are answered from Firewall Manager's own state.
//!
//! Only a cross-service suite can pin this: the membership and the request that writes it
//! are AWS Organizations', the gate and the lookups are Firewall Manager's, and a client
//! reaches both over the wire. Both services are mounted on ONE engine, exactly as
//! `core/router/src/lib.rs` mounts them, and every assertion goes over the awsJson1_1 wire
//! each service publishes — including the join itself, which is a request here rather than
//! a write into the store.
//!
//! The rows span what the rule generalises over: the topology the call is made in (no
//! organization, a membership this request joined, an organization of the caller's own),
//! the operation and the form of its payload (no members, a page bound, several forms of
//! the modelled `AWSAccountId` `^[0-9]+$`, the caller's own account), the Region the
//! request is signed for, and repeated calls.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The two control planes' wire harness — the signed call, the per-service helpers, the
// account the emulator presents and the refusal's wording — lives in the suite that pins
// the read side of the same rule, so this suite drives the same services through it rather
// than keeping a second copy.
use crate::fms_admin_scope_is_the_management_accounts_read::{
    build_router_with_engine, caller, error_code, error_message, fms,
    management_account_refusal, organizations, reported_management_account, REGIONS,
};
// The Firewall Manager side's own helpers — onboarding an organization and walking the
// administrator enumeration — live in the suite that pins the enumeration.
use crate::fms_organization_administration_enumeration::{
    associate_default_administrator, enumerated_administrators,
};

/// Account ids the scope read is driven for, spanning the forms the model's `AWSAccountId`
/// admits (`^[0-9]+$`, length 1..1024): a 12-digit id, the shortest well-formed id, and one
/// longer than an account id ever is. None of them is a registered Firewall Manager
/// administrator.
const UNREGISTERED_ACCOUNTS: [&str; 3] = ["999999999999", "4", "123456789012345678"];

/// An `AdminAccount` that does not satisfy the member's modelled pattern `^[0-9]+$`, used
/// as the positive control that input validation precedes every gate.
const MALFORMED_ACCOUNT: &str = "not-an-account-id";

/// The `ActionType` of an invitation to join an organization (`smithy_query(query="shape",
/// shape="ActionType")`).
const ACTION_INVITE: &str = "INVITE";

/// Join an organization another account manages, over the AWS Organizations wire: read the
/// invitation this account has received, accept it, and answer the management account
/// `DescribeOrganization` then reports.
async fn join_by_accepting_the_invitation(router: &MultiServiceRouter) -> String {
    let (status, body) = organizations(router, "ListHandshakesForAccount", &json!({})).await;
    assert_eq!(
        status, 200,
        "setup ListHandshakesForAccount: expected 200, got {status} with {body}"
    );
    let invitation = body["Handshakes"]
        .as_array()
        .and_then(|handshakes| {
            handshakes
                .iter()
                .find(|handshake| handshake["Action"].as_str() == Some(ACTION_INVITE))
                .cloned()
        })
        .unwrap_or_else(|| {
            panic!("setup: expected an invitation to join awaiting an answer, got {body}")
        });
    let handshake_id = invitation["Id"].as_str().unwrap_or_default().to_string();

    let (status, body) = organizations(
        router,
        "AcceptHandshake",
        &json!({ "HandshakeId": handshake_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup AcceptHandshake({handshake_id}): expected 200, got {status} with {body}"
    );
    let management = reported_management_account(router, "an organization joined by invitation").await;
    assert_ne!(
        management,
        caller(),
        "setup: accepting an invitation joins an organization ANOTHER account manages, got \
         {management}"
    );
    management
}

/// Every management-account-only call this suite drives: a name for the assertion
/// messages, the operation, and the payload a client sends.
fn management_account_only_calls() -> Vec<(String, &'static str, Value)> {
    let mut calls: Vec<(String, &'static str, Value)> = vec![
        (
            "the enumeration with no members at all".to_string(),
            "ListAdminAccountsForOrganization",
            json!({}),
        ),
        (
            "the enumeration with a page bound".to_string(),
            "ListAdminAccountsForOrganization",
            json!({ "MaxResults": 1 }),
        ),
    ];
    for account in UNREGISTERED_ACCOUNTS {
        calls.push((
            format!("a scope read of {account}"),
            "GetAdminScope",
            json!({ "AdminAccount": account }),
        ));
    }
    calls
}

/// The calls that are NOT reserved to the organization's management account, each with the
/// modelled refusal Firewall Manager's own lookup answers for an account that is no
/// administrator: they are the positive controls, and they answer the same way in every
/// topology.
async fn assert_answered_from_firewall_managers_own_state(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
) {
    let (status, body) = fms(router, "GetAdminAccount", region, &json!({})).await;
    let code = error_code(&body);
    assert_eq!(
        (status, code.as_str()),
        (400, "ResourceNotFoundException"),
        "case {case} in {region}: an organization with no Firewall Manager administrator is \
         this read's own not-found, got {status} / {code:?} with {body}"
    );
    assert_eq!(
        error_message(&body),
        "",
        "case {case} in {region}: that not-found carries no message, got {body}"
    );

    let (status, body) = fms(
        router,
        "GetAdminScope",
        region,
        &json!({ "AdminAccount": caller() }),
    )
    .await;
    let code = error_code(&body);
    assert_eq!(
        (status, code.as_str()),
        (400, "ResourceNotFoundException"),
        "case {case} in {region}: an account reading its OWN scope is answered from the \
         read's own lookup, got {status} / {code:?} with {body}"
    );
}

/// Input validation precedes every gate: an `AdminAccount` outside the member's modelled
/// pattern is refused for the VALUE, in every topology.
async fn assert_malformed_account_is_refused(router: &MultiServiceRouter, region: &str, case: &str) {
    let (status, body) = fms(
        router,
        "GetAdminScope",
        region,
        &json!({ "AdminAccount": MALFORMED_ACCOUNT }),
    )
    .await;
    let code = error_code(&body);
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case {case} in {region}: a malformed AdminAccount is refused for its value, got \
         {status} / {code:?} with {body}"
    );
    // The framework's own refusal envelope carries the sentence under `message`, where a
    // modelled error of this service carries `Message`; either spelling is the refusal's
    // text, so both are read.
    let message = body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or_default()
        .to_string();
    assert!(
        message.contains(MALFORMED_ACCOUNT) && message.contains("^[0-9]+$"),
        "case {case} in {region}: the refusal names the value and the pattern it must \
         satisfy, got {message:?} with {body}"
    );
}

/// RULE: the request that joins an organization another account manages is what opens
/// Firewall Manager's management-account gate — before it the caller belongs to no
/// organization, after it every management-account-only call is refused with the modelled
/// `InvalidOperationException` naming the caller and the management account Organizations
/// reports, while the calls not reserved to that account keep answering from Firewall
/// Manager's own state.
#[tokio::test]
async fn joining_an_organization_by_invitation_opens_the_management_account_gate() {
    let (router, _engine) = build_router_with_engine();

    // Before the join: the caller belongs to no organization, and the calls that are not
    // reserved to a management account are already answered from Firewall Manager's state.
    let (status, body) = organizations(&router, "DescribeOrganization", &json!({})).await;
    let code = error_code(&body);
    assert_eq!(
        (status, code.as_str()),
        (404, "AWSOrganizationsNotInUseException"),
        "an account that has answered no invitation belongs to no organization, got {status} \
         / {code:?} with {body}"
    );
    for region in REGIONS {
        assert_answered_from_firewall_managers_own_state(&router, region, "no organization").await;
        assert_malformed_account_is_refused(&router, region, "no organization").await;
    }

    // The join, over the wire.
    let management = join_by_accepting_the_invitation(&router).await;
    let expected = management_account_refusal(caller(), &management);

    for region in REGIONS {
        for (case, operation, request) in management_account_only_calls() {
            // Twice: a refusal is not a one-shot that a repeat turns into an answer.
            for round in 1..=2 {
                let (status, body) = fms(&router, operation, region, &request).await;
                let code = error_code(&body);
                assert_eq!(
                    (status, code.as_str()),
                    (400, "InvalidOperationException"),
                    "case {case:?} in {region}, call {round}: expected the modelled \
                     InvalidOperationException, got {status} / {code:?} with {body}"
                );
                assert_eq!(
                    error_message(&body),
                    expected,
                    "case {case:?} in {region}, call {round}: expected the refusal to name the \
                     calling account and the management account Organizations reports, got \
                     {body}"
                );
                assert!(
                    body.get("AdminAccounts").is_none() && body.get("AdminScope").is_none(),
                    "case {case:?} in {region}, call {round}: a refused call discloses no \
                     administration, got {body}"
                );
            }
        }

        // ...and the calls that are not reserved to the management account still answer
        // from Firewall Manager's own state in this topology.
        assert_answered_from_firewall_managers_own_state(&router, region, "a joined membership")
            .await;
        assert_malformed_account_is_refused(&router, region, "a joined membership").await;
    }

    // The membership the join wrote is what the refusal names: it is read back from
    // Organizations, unchanged by the refusals above.
    let reported = reported_management_account(&router, "after the refusals").await;
    assert_eq!(
        reported, management,
        "the refusals must leave the membership the join wrote as it was, got {reported}"
    );
}

/// The control, on the other topology a request can reach: an account that LEFT the
/// organization it joined and created one of its own is that organization's management
/// account, so the same calls are answered from Firewall Manager's own state — the
/// enumeration reports the administrator the organization holds, and a scope read of an
/// account that is no administrator is that read's own not-found.
#[tokio::test]
async fn the_management_account_of_its_own_organization_is_not_refused() {
    let (router, _engine) = build_router_with_engine();
    let management = join_by_accepting_the_invitation(&router).await;
    assert_ne!(
        management,
        caller(),
        "setup: the caller must first belong to an organization it does not manage"
    );

    let (status, body) = organizations(&router, "LeaveOrganization", &json!({})).await;
    assert_eq!(
        status, 200,
        "setup LeaveOrganization: a member account leaves the organization it joined, got \
         {status} with {body}"
    );
    let (status, body) = organizations(&router, "CreateOrganization", &json!({})).await;
    assert_eq!(
        status, 200,
        "setup CreateOrganization: expected 200, got {status} with {body}"
    );
    let own = reported_management_account(&router, "an organization of the caller's own").await;
    assert_eq!(
        own,
        caller(),
        "setup: the account that created the organization is its management account, got {own}"
    );

    // Onboarding the organization to Firewall Manager is not reserved to the management
    // account; the enumeration the member caller was refused is then served for it.
    associate_default_administrator(&router, "an organization of the caller's own").await;
    for region in REGIONS {
        let reported = enumerated_administrators(&router, region, "the caller's own organization")
            .await;
        assert_eq!(
            reported,
            vec![caller().to_string()],
            "region {region}: the management account's enumeration reports the administrator \
             the organization holds, got {reported:?}"
        );

        for account in UNREGISTERED_ACCOUNTS {
            let (status, body) = fms(
                &router,
                "GetAdminScope",
                region,
                &json!({ "AdminAccount": account }),
            )
            .await;
            let code = error_code(&body);
            assert_eq!(
                (status, code.as_str()),
                (400, "ResourceNotFoundException"),
                "case GetAdminScope({account}) in {region} as the management account: an \
                 account that is no administrator is this read's own not-found, got {status} \
                 / {code:?} with {body}"
            );
        }
        assert_malformed_account_is_refused(&router, region, "the caller's own organization").await;
    }
}
