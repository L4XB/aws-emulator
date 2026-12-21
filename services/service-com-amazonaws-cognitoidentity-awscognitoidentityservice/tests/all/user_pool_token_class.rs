// SPDX-License-Identifier: CC0-1.0

//! WHICH token of a user-pool sign-in federates an identity pool: the one class of token a
//! `Logins` entry keyed by a provider whose logins are OpenID Connect identity tokens
//! admits.
//!
//! RULE: such an entry is a login only when the value presented IS that provider's identity
//! token — "Amazon Cognito user pool: `cognito-idp.<region>.amazonaws.com/<YOUR_USER_POOL_ID>`"
//! (`smithy_query(query="doc",shape="GetIdInput",member="Logins")`) names the issuer, and one
//! sign-in of it hands back "your user's ID token" beside "your user's access token" and the
//! refresh token (`smithy_query(query="shape",shape="AuthenticationResultType")`, the Amazon
//! Cognito user pools model) — so a token of ANOTHER class that the very same sign-in minted
//! is refused with the modelled `NotAuthorizedException`, resolves, links and mints no
//! identity, and buys no credential, while the identity token of that session federates
//! normally.
//!
//! WHICH sentence that refusal carries is read off the value: an access token is a
//! well-formed JWT naming its app client in `client_id` rather than in the `aud` an identity
//! token is required to carry, so the refusal names the claim it lacks ("Invalid login token.
//! Missing a required claim: aud"), while the opaque refresh credential is no identity token
//! at all ("Invalid login token. Not a valid OpenId Connect identity token.").
//!
//! The rows differ along what the rule generalises over: WHICH token of a sign-in is
//! presented (the identity token, the access token, the refresh token), WHICH sign-in and
//! whose it is (a second sign-in of the same user, a sign-in of another user of the same
//! pool), and — across the two suites — WHICH operation of this service the login is
//! presented to, since every one of them takes a `Logins` map of the same providers.
//!
//! The harness is `server_side_token_check`'s: this service beside the Amazon Cognito user
//! pools service on ONE engine, so every token presented below is one `cognito-idp` really
//! minted and signed, and the identity pool fronts the user pool that minted it.

use serde_json::{json, Value};

use crate::identity_pool_flow::error_code;
use crate::server_side_token_check::{logins, signed_in_session, user_pool, Emulator, UserPool};

/// The wire error code every refusal below carries.
const NOT_AUTHORIZED: &str = "NotAuthorizedException";

/// The HTTP status this service answers a modelled client error with ("the identity pool will
/// return a 400 Not Authorized error",
/// `smithy_query(query="doc",shape="CognitoIdentityProvider",member="ServerSideTokenCheck")`).
const REFUSED_STATUS: u16 = 400;

/// The sentences the refusals carry, spelled out here so the wire-visible text is pinned by
/// the test rather than read back out of the crate. The first is fixed text; the second's one
/// variable part is the name of the claim the presented value lacks, read from that value.
const NOT_AN_IDENTITY_TOKEN_MESSAGE: &str =
    "Invalid login token. Not a valid OpenId Connect identity token.";
const MISSING_AUDIENCE_MESSAGE: &str = "Invalid login token. Missing a required claim: aud";

/// The largest page `ListIdentities` serves (`smithy_query(query="shape",shape="QueryLimit")`,
/// `range 1..60`): the pools below hold far fewer identities than that, so one page is the
/// whole pool.
const WHOLE_POOL: u64 = 60;

/// The tokens ONE sign-in minted, as the client that signed in holds them.
struct Session {
    id_token: String,
    access_token: String,
    refresh_token: String,
}

/// One user of `pool`, created and signed in: every token of that sign-in.
async fn session(emulator: &Emulator, pool: &UserPool, username: &str) -> Session {
    emulator
        .user_pools_ok(
            "AdminCreateUser",
            &json!({"UserPoolId": &pool.user_pool_id, "Username": username}),
        )
        .await;
    signed_in(emulator, pool, username).await
}

/// One further sign-in of a user `pool` already holds: another session of the same user.
async fn signed_in(emulator: &Emulator, pool: &UserPool, username: &str) -> Session {
    let result = signed_in_session(emulator, pool, username).await;
    let token = |member: &str| {
        result[member]
            .as_str()
            .unwrap_or_else(|| panic!("AdminInitiateAuth answers an {member}: {result}"))
            .to_string()
    };
    Session {
        id_token: token("IdToken"),
        access_token: token("AccessToken"),
        refresh_token: token("RefreshToken"),
    }
}

/// How many identities the pool holds, read back through `ListIdentities`: the evidence that a
/// refused call minted none.
async fn identity_count(emulator: &Emulator, case: &str, identity_pool_id: &str) -> usize {
    let page = emulator
        .identity_ok(
            "ListIdentities",
            &json!({"IdentityPoolId": identity_pool_id, "MaxResults": WHOLE_POOL}),
        )
        .await;
    page["Identities"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListIdentities answers an Identities list: {page}"))
        .len()
}

/// The provider names `DescribeIdentity` reports the identity as linked to — the evidence that
/// a refused call linked nothing.
async fn described_logins(emulator: &Emulator, case: &str, identity_id: &str) -> Vec<String> {
    let described = emulator
        .identity_ok("DescribeIdentity", &json!({"IdentityId": identity_id}))
        .await;
    described["Logins"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeIdentity answers a Logins list: {described}"))
        .iter()
        .map(|login| login.as_str().unwrap_or_default().to_string())
        .collect()
}

/// Assert that a call presenting a token of the wrong class was refused for what that value
/// is, with no identity and no credential in the answer.
fn assert_refused(case: &str, what: &str, status: u16, body: &Value, message: &str) {
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: {what} must be refused HTTP {REFUSED_STATUS}, got {status} with {body}"
    );
    let code = error_code(body);
    assert!(
        code.ends_with(NOT_AUTHORIZED),
        "case {case:?}: {what} must be refused {NOT_AUTHORIZED}, got {code:?} in {body}"
    );
    let answered = body["message"].as_str().unwrap_or_default();
    assert_eq!(
        answered, message,
        "case {case:?}: {what} must carry the message {message:?}, got {answered:?} in {body}"
    );
    for member in ["IdentityId", "Credentials", "Token"] {
        assert!(
            body.get(member).is_none(),
            "case {case:?}: a refused {what} carries no {member}, got {body}"
        );
    }
}

/// RULE: only the identity token of a user-pool sign-in federates; every other token of that
/// sign-in is no identity token, so `GetId` refuses it and mints nothing.
#[tokio::test]
async fn only_the_sessions_identity_token_mints_an_identity() {
    let emulator = Emulator::new();
    let pool = user_pool(&emulator, "token-class-pool").await;
    let identity_pool_id = emulator
        .identity_pool("token-class", &pool.provider_name, &pool.client_id, None)
        .await;

    let first = session(&emulator, &pool, "token-class-user").await;
    // A SECOND sign-in of the same user, and a sign-in of another user of the same pool:
    // neither session's access token is a login either, so the rule is about the token's
    // class rather than about one token's bytes or one user's standing.
    let again = signed_in(&emulator, &pool, "token-class-user").await;
    let other = session(&emulator, &pool, "token-class-other-user").await;

    // (case, the token presented, the refusal the pool answers — `None` where it federates)
    let rows: Vec<(&str, &str, Option<&str>)> = vec![
        ("the session's identity token", &first.id_token, None),
        (
            "the session's access token",
            &first.access_token,
            Some(MISSING_AUDIENCE_MESSAGE),
        ),
        (
            "the session's refresh token",
            &first.refresh_token,
            Some(NOT_AN_IDENTITY_TOKEN_MESSAGE),
        ),
        (
            "a second sign-in's identity token",
            &again.id_token,
            None,
        ),
        (
            "a second sign-in's access token",
            &again.access_token,
            Some(MISSING_AUDIENCE_MESSAGE),
        ),
        (
            "another user's identity token",
            &other.id_token,
            None,
        ),
        (
            "another user's access token",
            &other.access_token,
            Some(MISSING_AUDIENCE_MESSAGE),
        ),
    ];

    for (case, token, refusal) in rows {
        let before = identity_count(&emulator, case, &identity_pool_id).await;
        let presented = logins(&pool, token);
        let (status, body) = emulator
            .identity(
                "GetId",
                &json!({"IdentityPoolId": &identity_pool_id, "Logins": &presented}),
            )
            .await;
        let Some(message) = refusal else {
            assert_eq!(
                status, 200,
                "case {case:?}: the pool's identity token must federate, got {status} with {body}"
            );
            let identity_id = body["IdentityId"].as_str().unwrap_or_default();
            assert!(
                !identity_id.is_empty(),
                "case {case:?}: a served GetId answers an IdentityId, got {body}"
            );
            // And the identity it names is reached through the user pool's provider name,
            // which is the login the token presented.
            let linked = described_logins(&emulator, case, identity_id).await;
            assert_eq!(
                linked,
                vec![pool.provider_name.clone()],
                "case {case:?}: the identity must be linked to the user pool's provider name, \
                 got {linked:?}"
            );
            continue;
        };
        assert_refused(case, "GetId", status, &body, message);
        let after = identity_count(&emulator, case, &identity_pool_id).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused GetId mints no identity, the pool held {before} and now \
             holds {after}"
        );
    }
}

/// RULE: the same reading governs every operation that is handed a `Logins` map, so a token
/// of the wrong class buys nothing anywhere — and leaves the identity its session's identity
/// token federated exactly as it was.
#[tokio::test]
async fn every_operation_taking_a_login_refuses_a_token_of_another_class() {
    let emulator = Emulator::new();
    let pool = user_pool(&emulator, "token-class-ops-pool").await;
    let identity_pool_id = emulator
        .identity_pool("token-class-ops", &pool.provider_name, &pool.client_id, None)
        .await;
    let user = session(&emulator, &pool, "token-class-ops-user").await;

    // The identity the session's IDENTITY token federates, and the credential it goes on to
    // vend: the served half of the rule, and the state every refusal below must leave alone.
    let admitted = logins(&pool, &user.id_token);
    let got = emulator
        .identity_ok(
            "GetId",
            &json!({"IdentityPoolId": &identity_pool_id, "Logins": &admitted}),
        )
        .await;
    let identity_id = got["IdentityId"]
        .as_str()
        .unwrap_or_else(|| panic!("GetId answers an IdentityId: {got}"))
        .to_string();
    let vended = emulator
        .identity_ok(
            "GetCredentialsForIdentity",
            &json!({"IdentityId": &identity_id, "Logins": &admitted}),
        )
        .await;
    assert!(
        !vended["Credentials"]["AccessKeyId"].is_null(),
        "the identity token vends a credential for the identity it federated, got {vended}"
    );
    let linked_before = described_logins(&emulator, "before the refusals", &identity_id).await;

    // Every operation of this service that takes a `Logins` map, each handed the ACCESS token
    // of the very session whose identity token was just served.
    let refused = logins(&pool, &user.access_token);
    let rows: Vec<(&str, Value)> = vec![
        (
            "GetId",
            json!({"IdentityPoolId": &identity_pool_id, "Logins": &refused}),
        ),
        (
            "GetOpenIdToken",
            json!({"IdentityId": &identity_id, "Logins": &refused}),
        ),
        (
            "GetCredentialsForIdentity",
            json!({"IdentityId": &identity_id, "Logins": &refused}),
        ),
        (
            "UnlinkIdentity",
            json!({
                "IdentityId": &identity_id,
                "Logins": &refused,
                "LoginsToRemove": [&pool.provider_name],
            }),
        ),
    ];

    for (operation, body) in rows {
        let (status, answered) = emulator.identity(operation, &body).await;
        assert_refused(
            operation,
            operation,
            status,
            &answered,
            MISSING_AUDIENCE_MESSAGE,
        );
    }

    // Nothing the refusals touched: the identity keeps the login it was federated by, and the
    // identity token of the same session still vends for it.
    let linked_after = described_logins(&emulator, "after the refusals", &identity_id).await;
    assert_eq!(
        linked_after, linked_before,
        "the refused calls must leave the identity's links alone, {linked_before:?} became \
         {linked_after:?}"
    );
    let (status, body) = emulator
        .identity(
            "GetCredentialsForIdentity",
            &json!({"IdentityId": &identity_id, "Logins": &admitted}),
        )
        .await;
    assert_eq!(
        status, 200,
        "the identity token must still vend after the refusals, got {status} with {body}"
    );
    assert!(
        !body["Credentials"]["AccessKeyId"].is_null(),
        "the vend after the refusals carries a credential, got {body}"
    );
}
