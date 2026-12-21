// SPDX-License-Identifier: CC0-1.0

//! WHICH app client of a user pool an identity pool federates, and what a token of another
//! client earns.
//!
//! RULE: a `CognitoIdentityProviders` entry names "an Amazon Cognito user pool and its client
//! ID" (`smithy_query(query="shape",shape="CognitoIdentityProvider")`), so the app client is
//! part of WHICH provider the pool is configured with: a `Logins` entry keyed by that user
//! pool is admitted only where the identity token presented was issued for an app client the
//! pool's entries name — the `aud` claim of an identity token is the client it was issued for
//! — and a token of any other client of the very same user pool is from no provider this
//! identity pool supports (`NotAuthorizedException`, "Token is not from a supported provider
//! of this identity pool."), resolving, linking and minting nothing. An entry that stores no
//! `ClientId` names no app client, so it states no such restriction and admits the identity
//! token of any client of that user pool.
//!
//! And the value has to be that provider's IDENTITY token: an ACCESS token of the same
//! sign-in is a well-formed JSON Web Token that names its app client in `client_id` rather
//! than in the `aud` an identity token is required to carry, so it is refused by the claim it
//! lacks ("Invalid login token. Missing a required claim: aud") whichever client minted it
//! and whether or not the pool's entry restricts the client.
//!
//! The rows differ along what the rules generalise over: WHICH app client of the user pool
//! minted the token (the one the pool names, another one), WHICH class of token of that
//! sign-in is presented, WHICH sign-in and whose it is (a second sign-in on the same client, a
//! sign-in of another user), and whether the pool's entry names an app client at all — and,
//! in the second suite, which operation of this service the login is presented to.
//!
//! The harness is `server_side_token_check`'s: this service beside the Amazon Cognito user
//! pools service on ONE engine, so every token below is one `cognito-idp` really minted and
//! signed for the app client it names.

use serde_json::{json, Value};

use crate::identity_pool_flow::error_code;
use crate::server_side_token_check::{
    logins, user_pool, Emulator, UserPool,
};

/// The wire error code every refusal below carries.
const NOT_AUTHORIZED: &str = "NotAuthorizedException";

/// The HTTP status this service answers a modelled client error with ("the identity pool will
/// return a 400 Not Authorized error",
/// `smithy_query(query="doc",shape="CognitoIdentityProvider",member="ServerSideTokenCheck")`).
const REFUSED_STATUS: u16 = 400;

/// The sentences the refusals carry, spelled out here so the wire-visible text is pinned by
/// the test rather than read back out of the crate. The first is fixed text; the second's one
/// variable part is the name of the claim the presented value lacks, read from that value.
const UNSUPPORTED_PROVIDER_MESSAGE: &str =
    "Token is not from a supported provider of this identity pool.";
const MISSING_AUDIENCE_MESSAGE: &str = "Invalid login token. Missing a required claim: aud";

/// A password satisfying Amazon Cognito's default policy, as the harness's own sign-in uses.
const PASSWORD: &str = "Str0ng!pass";

/// The largest page `ListIdentities` serves (`smithy_query(query="shape",shape="QueryLimit")`,
/// `range 1..60`): the pools below hold far fewer identities than that, so one page is the
/// whole pool.
const WHOLE_POOL: u64 = 60;

/// A second app client of `pool`, serving the same administrative password sign-in: answers
/// its client id.
async fn another_app_client(emulator: &Emulator, pool: &UserPool, name: &str) -> String {
    let client = emulator
        .user_pools_ok(
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": &pool.user_pool_id,
                "ClientName": name,
                "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
            }),
        )
        .await;
    client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient answers a ClientId: {client}"))
        .to_string()
}

/// One administrative password sign-in of `username` ON `client_id`: the
/// `AuthenticationResult` of that sign-in, whose identity token names that app client as the
/// audience it was issued for.
async fn session_on(
    emulator: &Emulator,
    pool: &UserPool,
    client_id: &str,
    username: &str,
) -> Value {
    emulator
        .user_pools_ok(
            "AdminSetUserPassword",
            &json!({
                "UserPoolId": &pool.user_pool_id,
                "Username": username,
                "Password": PASSWORD,
                "Permanent": true,
            }),
        )
        .await;
    let signed_in = emulator
        .user_pools_ok(
            "AdminInitiateAuth",
            &json!({
                "UserPoolId": &pool.user_pool_id,
                "ClientId": client_id,
                "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                "AuthParameters": {"USERNAME": username, "PASSWORD": PASSWORD},
            }),
        )
        .await;
    signed_in["AuthenticationResult"].clone()
}

/// One created user of `pool`, signed in on `client_id`.
async fn user_signed_in_on(
    emulator: &Emulator,
    pool: &UserPool,
    client_id: &str,
    username: &str,
) -> Value {
    emulator
        .user_pools_ok(
            "AdminCreateUser",
            &json!({"UserPoolId": &pool.user_pool_id, "Username": username}),
        )
        .await;
    session_on(emulator, pool, client_id, username).await
}

/// The token `member` of a sign-in's `AuthenticationResult`.
fn token(session: &Value, member: &str) -> String {
    session[member]
        .as_str()
        .unwrap_or_else(|| panic!("AdminInitiateAuth answers a {member}: {session}"))
        .to_string()
}

/// An identity pool fronted by `provider_name`, whose single `CognitoIdentityProviders` entry
/// names `client_id` when one is given and names no app client when none is: the one variable
/// the rule turns on. Answers its `IdentityPoolId`.
async fn identity_pool(emulator: &Emulator, name: &str, provider_name: &str, client_id: Option<&str>) -> String {
    let mut provider = json!({"ProviderName": provider_name});
    if let (Some(client_id), Some(members)) = (client_id, provider.as_object_mut()) {
        members.insert("ClientId".to_string(), json!(client_id));
    }
    let created = emulator
        .identity_ok(
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": name,
                "AllowUnauthenticatedIdentities": false,
                "CognitoIdentityProviders": [provider],
            }),
        )
        .await;
    created["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateIdentityPool answers an IdentityPoolId: {created}"))
        .to_string()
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

/// The provider names `DescribeIdentity` reports the identity as linked to.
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

/// Assert a call presenting a login the pool does not admit was refused with `message`, and
/// answered nothing a served call answers.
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

/// RULE: only an identity token issued for an app client the pool's `CognitoIdentityProviders`
/// names federates; another client's token of the same user pool is from no provider the pool
/// supports, and an access token of either client lacks the claim an identity token carries.
#[tokio::test]
async fn only_an_app_client_the_pool_names_federates_a_user_pool_login() {
    let emulator = Emulator::new();
    let pool = user_pool(&emulator, "app-client-pool").await;
    let other_client = another_app_client(&emulator, &pool, "app-client-pool-second").await;

    // Two identity pools fronting the SAME user pool: one naming the first app client, one
    // naming no app client at all.
    let names_the_client =
        identity_pool(&emulator, "app-client-named", &pool.provider_name, Some(&pool.client_id))
            .await;
    let names_no_client =
        identity_pool(&emulator, "app-client-any", &pool.provider_name, None).await;

    // Sign-ins on each app client: the user signs in twice on the unnamed client, and a second
    // user signs in on the named one, so the rule is about WHICH CLIENT minted the token rather
    // than about one token's bytes or one user's standing.
    let first = user_signed_in_on(&emulator, &pool, &pool.client_id, "app-client-user").await;
    let elsewhere = session_on(&emulator, &pool, &other_client, "app-client-user").await;
    let elsewhere_again = session_on(&emulator, &pool, &other_client, "app-client-user").await;
    let another_user =
        user_signed_in_on(&emulator, &pool, &pool.client_id, "app-client-other-user").await;

    // (case, the identity pool, the value presented, the refusal — `None` where it federates)
    let rows: Vec<(&str, &String, String, Option<&str>)> = vec![
        (
            "the named app client's identity token",
            &names_the_client,
            token(&first, "IdToken"),
            None,
        ),
        (
            "another app client's identity token",
            &names_the_client,
            token(&elsewhere, "IdToken"),
            Some(UNSUPPORTED_PROVIDER_MESSAGE),
        ),
        (
            "a second sign-in on that other app client",
            &names_the_client,
            token(&elsewhere_again, "IdToken"),
            Some(UNSUPPORTED_PROVIDER_MESSAGE),
        ),
        (
            "another user's identity token from the named app client",
            &names_the_client,
            token(&another_user, "IdToken"),
            None,
        ),
        (
            "the named app client's access token",
            &names_the_client,
            token(&first, "AccessToken"),
            Some(MISSING_AUDIENCE_MESSAGE),
        ),
        (
            "an entry naming no app client, the first client's identity token",
            &names_no_client,
            token(&first, "IdToken"),
            None,
        ),
        (
            "an entry naming no app client, the other client's identity token",
            &names_no_client,
            token(&elsewhere, "IdToken"),
            None,
        ),
        (
            "an entry naming no app client, an access token",
            &names_no_client,
            token(&first, "AccessToken"),
            Some(MISSING_AUDIENCE_MESSAGE),
        ),
    ];

    for (case, identity_pool_id, presented, refusal) in rows {
        let before = identity_count(&emulator, case, identity_pool_id).await;
        let (status, body) = emulator
            .identity(
                "GetId",
                &json!({
                    "IdentityPoolId": identity_pool_id,
                    "Logins": logins(&pool, &presented),
                }),
            )
            .await;
        let Some(message) = refusal else {
            assert_eq!(
                status, 200,
                "case {case:?}: an admitted login must reach an identity, got {status} with {body}"
            );
            let identity_id = body["IdentityId"].as_str().unwrap_or_default();
            assert!(
                !identity_id.is_empty(),
                "case {case:?}: a served GetId answers an IdentityId, got {body}"
            );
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
        let after = identity_count(&emulator, case, identity_pool_id).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused GetId mints no identity, the pool held {before} and now \
             holds {after}"
        );
    }
}

/// RULE: the same reading governs every operation handed a `Logins` map, so another app
/// client's token buys nothing anywhere — and leaves the identity the named client's token
/// federated exactly as it was.
#[tokio::test]
async fn every_operation_taking_a_login_refuses_another_app_clients_token() {
    let emulator = Emulator::new();
    let pool = user_pool(&emulator, "app-client-ops-pool").await;
    let other_client = another_app_client(&emulator, &pool, "app-client-ops-second").await;
    // The role-seeded fixture pool, so the served half can vend a credential too.
    let identity_pool_id = emulator
        .identity_pool("app-client-ops", &pool.provider_name, &pool.client_id, None)
        .await;

    let admitted_session =
        user_signed_in_on(&emulator, &pool, &pool.client_id, "app-client-ops-user").await;
    let admitted = logins(&pool, &token(&admitted_session, "IdToken"));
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
        "the named app client's identity token vends a credential, got {vended}"
    );
    let linked_before = described_logins(&emulator, "before the refusals", &identity_id).await;

    // The very same user, signed in on the app client the pool does not name.
    let unlisted = session_on(&emulator, &pool, &other_client, "app-client-ops-user").await;
    let refused = logins(&pool, &token(&unlisted, "IdToken"));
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
            UNSUPPORTED_PROVIDER_MESSAGE,
        );
    }

    // Nothing the refusals touched: the identity keeps the login it was federated by, and the
    // named client's token still vends for it.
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
        "the named app client's token must still vend after the refusals, got {status} with \
         {body}"
    );
    assert!(
        !body["Credentials"]["AccessKeyId"].is_null(),
        "the vend after the refusals carries a credential, got {body}"
    );
}
