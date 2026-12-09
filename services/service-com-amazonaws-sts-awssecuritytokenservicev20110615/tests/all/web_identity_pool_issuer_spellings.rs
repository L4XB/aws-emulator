// SPDX-License-Identifier: CC0-1.0

//! Which SPELLING of the issuer of an identity provider this emulator SERVES the account may
//! register its OpenID Connect provider under.
//!
//! RULE: an issuer this emulator serves answers for more than one spelling of the ONE issuer
//! — the host AWS documents for it, which its tokens carry in `iss`, and the address of this
//! emulator through which a client reached the resource that issues them — and every one of
//! them names the same identity provider. So the provider the account resolves for a
//! presented token, the `Federated` principal its role's trust policy may name and the
//! condition keys the exchange is decided under are read from EVERY spelling of that issuer,
//! and a client that registered the provider under the endpoint it dials federates the same
//! token as one that registered the documented host. A URL that names no issuer the token
//! came from resolves no provider at all, whichever spelling it is written in, and the token
//! is refused as one the exchange could not validate.
//!
//! Every row drives the real path end to end on ONE shared engine, through the owning
//! services' own operations: the pool, its app client and its user are created in Amazon
//! Cognito, the ID token comes from a real sign-in, the provider is registered through
//! `iam:CreateOpenIDConnectProvider` and the role's trust policy is the document
//! `iam:CreateRole` stored. The rows differ along what the rule generalises over: which
//! spelling of the issuer the account registered and wrote its trust policy with — the
//! documented regional host, the address of this emulator the pool was created through, that
//! address on another port — and, for the refusals, a spelling that names another pool of
//! this emulator and one that names an issuer outside it.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::sts_sessions::{
    element, emulator_account, member, query, LONG_TERM_KEY, STS_API_VERSION, STS_SIGNING_NAME,
};
use super::web_identity_verification::{
    create_federated_role, emulator_with_providers, exchange, register_provider, sign_in_at,
    SignedIn,
};

/// IAM's awsQuery API version: the role under test is written by IAM's own operation.
const IAM_API_VERSION: &str = "2010-05-08";

/// The regional endpoint of the user-pool service: the host a client that resolves AWS's own
/// hostnames reaches a pool at, and the authority every pool of that Region publishes its
/// token issuer on.
const REGIONAL_COGNITO_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// This emulator's own address, which names no service: the authority a client pointed at a
/// locally served emulator dials, and therefore the base URL it builds an issuer from.
const EMULATOR_AUTHORITY: &str = "127.0.0.1:9297";

/// The same emulator bound on another port, so nothing is keyed to one of them.
const OTHER_EMULATOR_AUTHORITY: &str = "127.0.0.1:18443";

/// An issuer OUTSIDE this emulator, which names no pool here.
const FOREIGN_ISSUER: &str = "https://login.example.test/oauth2";

/// How AWS words the refusal of a token verification material was read for that did not
/// establish a trusted issuance — among them a token of an issuer the account resolves no
/// identity provider for.
const UNVALIDATED_TOKEN_MESSAGE: &str = "The web identity token provided could not be \
     validated. See the AssumeRoleWithWebIdentity documentation for requirements.";

/// The identifier an issuer URL names its provider by: the URL with its scheme dropped,
/// which is the form IAM keys a provider under and a trust policy spells it in.
fn provider_identifier(issuer: &str) -> String {
    issuer
        .trim_start_matches("https://")
        .trim_end_matches('/')
        .to_string()
}

/// The pool id an issuer's path names: a user pool's issuer carries the pool's own id as its
/// whole path.
fn pool_id_of(issuer: &str) -> String {
    issuer
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .expect("an issuer carries a path")
        .to_string()
}

/// Which spelling of an issuer a row registers its OpenID Connect provider under.
#[derive(Debug, Clone, Copy)]
enum Spelling {
    /// The `iss` the token itself carries: the documented regional host of a pool of that
    /// Region, followed by the pool's id.
    TokensOwn,
    /// The address of this emulator the pool was created through, followed by the pool's id
    /// — what a client that dials this emulator builds from the endpoint it is configured
    /// with.
    ReachedAddress,
    /// That same address, followed by ANOTHER pool's id: an issuer of this emulator, but not
    /// of the pool the token came from.
    AnotherPoolAtTheAddress,
    /// An issuer outside this emulator altogether.
    Outside,
}

/// What a row expects of the exchange.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// A session of the role, vended for the token the pool signed.
    Federated,
    /// HTTP 400 with this `<Code>` and the sentence its class carries.
    Refused(&'static str),
}

/// The URL `spelling` registers, for a token of `signed_in` taken through `host`, where
/// `other_pool` is another pool of this emulator.
fn registered_url(
    spelling: Spelling,
    signed_in: &SignedIn,
    host: &str,
    other_pool: &SignedIn,
) -> String {
    match spelling {
        Spelling::TokensOwn => signed_in.issuer.clone(),
        Spelling::ReachedAddress => {
            format!("https://{host}/{}", pool_id_of(&signed_in.issuer))
        }
        Spelling::AnotherPoolAtTheAddress => {
            format!("https://{host}/{}", pool_id_of(&other_pool.issuer))
        }
        Spelling::Outside => FOREIGN_ISSUER.to_string(),
    }
}

/// Sign in to a pool created through `host`, register `spelling` of an issuer as an OpenID
/// Connect provider of the account, create a role admitting that provider for the token's own
/// audience under that provider's own condition-key prefix, and exchange the token.
async fn federate(
    router: &MultiServiceRouter,
    name: &str,
    host: &str,
    spelling: Spelling,
    other_pool: &SignedIn,
) -> (u16, String) {
    let signed_in = sign_in_at(router, name, host).await;
    let url = registered_url(spelling, &signed_in, host, other_pool);
    let identifier = provider_identifier(&url);
    let provider_arn = register_provider(router, &url, &signed_in.client_id).await;
    assert_eq!(
        provider_arn,
        format!(
            "arn:aws:iam::{}:oidc-provider/{identifier}",
            emulator_account()
        ),
        "case {name:?}: the provider is keyed under the issuer it was registered with"
    );
    let role_arn = create_federated_role(
        router,
        &format!("{name}-spelling"),
        &provider_arn,
        &identifier,
        &signed_in.client_id,
    )
    .await;
    let (status, body) = exchange(router, &role_arn, &signed_in.id_token).await;
    (status, body)
}

/// RULE: a genuine user-pool ID token is federated when the account registered its provider
/// under ANY spelling of that pool's issuer, and refused when the registered URL names no
/// issuer of the pool the token came from.
#[tokio::test]
async fn a_pool_token_is_federated_under_every_spelling_of_its_own_issuer() {
    let (router, _engine) = emulator_with_providers();
    // Another pool of the same account, so the row that registers a provider for ANOTHER
    // pool's issuer names a pool this emulator really holds.
    let other_pool = sign_in_at(&router, "spelling-other", EMULATOR_AUTHORITY).await;

    // (case, pool name, the endpoint the pool is created through, the spelling registered,
    // what the exchange answers)
    let rows: Vec<(&str, &str, &str, Spelling, Expected)> = vec![
        (
            "the documented regional host the token names",
            "spelling-documented",
            REGIONAL_COGNITO_HOST,
            Spelling::TokensOwn,
            Expected::Federated,
        ),
        (
            "the address of this emulator the pool was created through",
            "spelling-address",
            EMULATOR_AUTHORITY,
            Spelling::ReachedAddress,
            Expected::Federated,
        ),
        (
            "that address on another port",
            "spelling-other-port",
            OTHER_EMULATOR_AUTHORITY,
            Spelling::ReachedAddress,
            Expected::Federated,
        ),
        (
            "the documented host, for a pool created through this emulator's address",
            "spelling-documented-at-address",
            EMULATOR_AUTHORITY,
            Spelling::TokensOwn,
            Expected::Federated,
        ),
        (
            "an address of this emulator naming another pool",
            "spelling-another-pool",
            EMULATOR_AUTHORITY,
            Spelling::AnotherPoolAtTheAddress,
            Expected::Refused("InvalidIdentityToken"),
        ),
        (
            "an issuer outside this emulator",
            "spelling-outside",
            EMULATOR_AUTHORITY,
            Spelling::Outside,
            Expected::Refused("InvalidIdentityToken"),
        ),
    ];

    for (case, name, host, spelling, expected) in rows {
        let (status, body) = federate(&router, name, host, spelling, &other_pool).await;
        match expected {
            Expected::Federated => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the exchange of a genuine pool token to be \
                     served, got {status} {body}"
                );
                let assumed = member(case, &body, "Arn");
                assert!(
                    assumed.starts_with("arn:aws:sts::")
                        && assumed.contains(&format!(":assumed-role/{name}-spelling/")),
                    "case {case:?}: expected an assumed-role ARN of the role, got \
                     {assumed:?}"
                );
                assert!(
                    !member(case, &body, "AccessKeyId").is_empty(),
                    "case {case:?}: a served exchange vends a credential, got {body}"
                );
                // The session is real: the credential the exchange vended resolves to that
                // very assumed-role identity when it is read back.
                let access_key_id = member(case, &body, "AccessKeyId");
                let (status, read) = query(
                    &router,
                    &access_key_id,
                    STS_SIGNING_NAME,
                    STS_API_VERSION,
                    "GetCallerIdentity",
                    &[],
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the vended credential must resolve, got {status} {read}"
                );
                assert_eq!(
                    element(&read, "Arn").as_deref(),
                    Some(assumed.as_str()),
                    "case {case:?}: expected the session to report {assumed}, got {read}"
                );
            }
            Expected::Refused(code) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} {body}"
                );
                assert_eq!(
                    element(&body, "Code").as_deref(),
                    Some(code),
                    "case {case:?}: expected <Code>{code}</Code>, got {body}"
                );
                assert_eq!(
                    element(&body, "Message").as_deref(),
                    Some(UNVALIDATED_TOKEN_MESSAGE),
                    "case {case:?}: expected the sentence its class carries, got {body}"
                );
                assert!(
                    element(&body, "AccessKeyId").is_none(),
                    "case {case:?}: a refused exchange vends no credential, got {body}"
                );
            }
        }
    }
}

/// RULE, the condition-key side: the keys the exchange publishes are prefixed with the
/// identifier of the provider the ACCOUNT registered for the token's issuer, so a clause the
/// client wrote under the spelling it registered decides the token — and a clause under a
/// prefix naming no provider of this issuer decides nothing and withholds the grant.
#[tokio::test]
async fn a_clause_is_decided_under_the_spelling_the_account_registered() {
    let (router, _engine) = emulator_with_providers();
    let signed_in = sign_in_at(&router, "spelling-condition", EMULATOR_AUTHORITY).await;
    let registered = format!(
        "https://{EMULATOR_AUTHORITY}/{}",
        pool_id_of(&signed_in.issuer)
    );
    let identifier = provider_identifier(&registered);
    let provider_arn = register_provider(&router, &registered, &signed_in.client_id).await;

    // (case, the prefix the audience clause is written under, whether the role admits the
    // token)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "the spelling the account registered",
            identifier.clone(),
            true,
        ),
        (
            "the documented spelling the token itself carries",
            provider_identifier(&signed_in.issuer),
            true,
        ),
        (
            "the registered spelling with its scheme kept",
            registered.clone(),
            false,
        ),
        (
            "a prefix naming no provider of this issuer",
            format!("{identifier}.not-this-provider"),
            false,
        ),
    ];

    for (index, (case, prefix, admits)) in rows.into_iter().enumerate() {
        let role_arn = create_federated_role(
            &router,
            &format!("spelling-condition-{index}"),
            &provider_arn,
            &prefix,
            &signed_in.client_id,
        )
        .await;
        let (status, body) = exchange(&router, &role_arn, &signed_in.id_token).await;
        if admits {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the exchange to be served, got {status} {body}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: a clause that decides nothing must withhold the grant, got \
                 {status} {body}"
            );
            assert!(
                element(&body, "Credentials").is_none(),
                "case {case:?}: a refused exchange vends no credential, got {body}"
            );
        }
    }
}

/// Create, through IAM's own operation, a role whose trust policy admits `principal` for the
/// web-identity assume under no condition at all — so what the row is about is the PRINCIPAL
/// and nothing else — answering the role's ARN.
async fn create_role_trusting(
    router: &MultiServiceRouter,
    role_name: &str,
    principal: &str,
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Federated": principal },
            "Action": ["sts:AssumeRoleWithWebIdentity"],
        }],
    })
    .to_string();
    let (status, body) = query(
        router,
        LONG_TERM_KEY,
        "iam",
        IAM_API_VERSION,
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("Path", "/".to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateRole({role_name:?}) must succeed, got {status} {body}"
    );
    member("create a federated role", &body, "Arn")
}

/// RULE, the principal side: the `Federated` principal a trust policy may name is the
/// provider the account registered — by its ARN or by its bare identifier — for every
/// spelling of the one issuer, so a policy written with the ARN IAM answered admits the
/// token whichever spelling that ARN carries.
#[tokio::test]
async fn the_registered_providers_arn_names_the_federated_principal() {
    let (router, _engine) = emulator_with_providers();
    let signed_in = sign_in_at(&router, "spelling-principal", EMULATOR_AUTHORITY).await;
    let registered = format!(
        "https://{EMULATOR_AUTHORITY}/{}",
        pool_id_of(&signed_in.issuer)
    );
    let identifier = provider_identifier(&registered);
    let provider_arn = register_provider(&router, &registered, &signed_in.client_id).await;

    // (case, the `Federated` principal the trust policy names, whether it admits the token)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "the ARN IAM answered for the registered issuer",
            provider_arn.clone(),
            true,
        ),
        (
            "the documented identifier of the same issuer",
            provider_identifier(&signed_in.issuer),
            true,
        ),
        (
            "the ARN of a provider of another issuer",
            format!(
                "arn:aws:iam::{}:oidc-provider/{identifier}.not-this-provider",
                emulator_account()
            ),
            false,
        ),
    ];

    for (index, (case, principal, admits)) in rows.into_iter().enumerate() {
        let role_arn = create_role_trusting(
            &router,
            &format!("spelling-principal-{index}"),
            &principal,
        )
        .await;
        let (status, body) = exchange(&router, &role_arn, &signed_in.id_token).await;
        if admits {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the exchange to be served, got {status} {body}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: a principal naming another provider admits nothing, got \
                 {status} {body}"
            );
        }
    }
}
