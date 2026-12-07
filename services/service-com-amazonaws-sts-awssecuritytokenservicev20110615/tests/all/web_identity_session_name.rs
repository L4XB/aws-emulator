// SPDX-License-Identifier: CC0-1.0

//! WHAT NAMES the session `AssumeRoleWithWebIdentity` mints.
//!
//! RULE: the identity provider can name the session itself, by putting the
//! `https://aws.amazon.com/role_session_name` claim in the token it issues — when the token
//! carries that claim its value names the session, otherwise the request's `RoleSessionName`
//! names it; one of the two must name it, and where both do they must agree exactly,
//! including letter case (`AssumeRoleWithWebIdentityRequest$RoleSessionName`, this service's
//! model, which is why that member is not required of the request). An exchange nothing names
//! the session of, and one whose two names disagree, are refused `ValidationError`; a CLAIM
//! outside the length and character constraints the `RoleSessionName` parameter is held to is
//! a defect of the token and is refused `InvalidIdentityToken`.
//!
//! Whichever place the name came from, it is the name the session is KNOWN BY: it is the last
//! segment of the assumed-role ARN and the part of the assumed role id after the role's own
//! id, and the credential the exchange vends reports that same identity when it is read back
//! through `GetCallerIdentity`.
//!
//! Every row drives the real path end to end on one shared engine: the pool, its app client
//! and its user are created through Amazon Cognito's own operations, the OpenID Connect
//! provider is registered through `iam`'s own operation, the role's trust policy is the
//! document `iam:CreateRole` stored, and the presented token is signed with the very key that
//! pool publishes in its key set — so a token carrying the claim is as genuine an issuance as
//! the one a sign-in answers with.
//!
//! The rows differ along what the rule generalises over: WHICH place names the session, the
//! name's length across both modelled bounds, which characters of the admitted class it uses,
//! the letter case of the two names, and the JSON form of a claim that is no name at all.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts;

use super::sts_sessions::{
    element, emulator_account, member, query, STS_API_VERSION, STS_SIGNING_NAME,
};
use super::web_identity_federation::unsigned_call;
use super::web_identity_verification::{
    claims_of, create_federated_role, emulator_with_providers, register_provider, sign_in,
};

/// The claim an identity provider names the session in (same reference).
const SESSION_NAME_CLAIM: &str = "https://aws.amazon.com/role_session_name";

/// The role every exchange of this suite assumes.
const ROLE_NAME: &str = "web-identity-session-named";

/// The error code STS answers a value it will not accept with.
const VALIDATION_ERROR: &str = "ValidationError";

/// The modelled failure a defect of the TOKEN travels as.
const INVALID_IDENTITY_TOKEN: &str = "InvalidIdentityToken";

/// How AWS words the refusal of an exchange nothing names the session of.
const SESSION_NAME_REQUIRED_MESSAGE: &str =
    "RoleSessionName is required in the request or as the role_session_name claim of the \
     identity token";

/// How AWS words the refusal of an exchange whose two names disagree.
const SESSION_NAME_MISMATCH_MESSAGE: &str =
    "RoleSessionName in the request must match the role_session_name claim of the identity \
     token exactly, including letter case";

/// How AWS words the refusal of a session-name claim that is no role session name.
const SESSION_NAME_CLAIM_PATTERN_MESSAGE: &str =
    "The role_session_name claim of the identity token must match [a-zA-Z_0-9+=,.@-]{2,64}";

/// What a row expects of the exchange.
enum Expected {
    /// A federated session whose name is exactly this, wherever it came from.
    Named(String),
    /// HTTP 400 with this `<Code>` and exactly this message.
    Refused(&'static str, &'static str),
}

/// One row: what the token claims about the session name, what the request names, and what
/// the exchange must then answer.
struct Row {
    case: &'static str,
    /// The `https://aws.amazon.com/role_session_name` claim the presented token carries, or
    /// `None` for a token carrying no such claim at all.
    claimed: Option<Value>,
    /// The `RoleSessionName` the request names, or `None` for a request naming none.
    requested: Option<String>,
    expected: Expected,
}

/// A token `user_pool_id`'s own identity-token key really signed over `claims`.
///
/// The pool publishes the verifying half of that key in the key set STS reads a presented
/// token against, so this is an issuance of that provider — the only way a suite can state
/// what an identity provider CLAIMS, the pool's own sign-in answering with the claims the
/// pool mints rather than the ones a row states.
fn pool_signed_token(
    engine: &Arc<engine::InMemoryEngine>,
    user_pool_id: &str,
    claims: &Value,
) -> String {
    let pools = cognito_idp::state::service_state(&**engine)
        .unwrap_or_else(|| panic!("the user pools store must be on this engine"));
    let store = pools.lock();
    let pool = store
        .pool(user_pool_id)
        .unwrap_or_else(|| panic!("the pool {user_pool_id} must exist"));
    pool.signing_keys()
        .for_use(cognito_idp::state::SigningKeyUse::IdToken)
        .signed_compact_jws(claims)
        .unwrap_or_else(|| panic!("the pool must sign the token"))
}

/// One `AssumeRoleWithWebIdentity`, made the way a web identity client makes it — unsigned,
/// holding no Amazon Web Services credential — naming `requested` only when the row does.
async fn exchange(
    router: &MultiServiceRouter,
    role_arn: &str,
    token: &str,
    requested: Option<&str>,
) -> (u16, String) {
    let mut params = vec![
        ("RoleArn", role_arn.to_string()),
        ("WebIdentityToken", token.to_string()),
    ];
    if let Some(requested) = requested {
        params.push(("RoleSessionName", requested.to_string()));
    }
    unsigned_call(router, "AssumeRoleWithWebIdentity", &params).await
}

#[tokio::test]
async fn the_token_names_the_session_when_it_carries_the_claim_and_the_request_names_it_otherwise()
{
    let (router, engine) = emulator_with_providers();
    let signed_in = sign_in(&router, "session-naming").await;
    let user_pool_id = signed_in
        .issuer
        .rsplit('/')
        .next()
        .expect("the pool's issuer URL ends in the pool id")
        .to_string();
    let provider = signed_in.issuer.trim_start_matches("https://").to_string();
    let provider_arn = register_provider(&router, &signed_in.issuer, &signed_in.client_id).await;
    let role_arn = create_federated_role(
        &router,
        ROLE_NAME,
        &provider_arn,
        &provider,
        &signed_in.client_id,
    )
    .await;
    let expiry = claims_of(&signed_in.id_token)["exp"]
        .as_i64()
        .expect("the pool's token carries an expiry");

    // The longest and the shortest a role session name may be: `roleSessionNameType`
    // (length 2..64, this service's model), stated here so a row can present each bound and
    // one character past it.
    let longest = "n".repeat(64);
    let too_long = "n".repeat(65);

    let rows: Vec<Row> = vec![
        Row {
            case: "the token names the session and the request names none",
            claimed: Some(json!("named-by-the-provider")),
            requested: None,
            expected: Expected::Named("named-by-the-provider".to_string()),
        },
        Row {
            case: "the token names a session of the shortest admitted length",
            claimed: Some(json!("ab")),
            requested: None,
            expected: Expected::Named("ab".to_string()),
        },
        Row {
            case: "the token names a session of the longest admitted length",
            claimed: Some(json!(longest)),
            requested: None,
            expected: Expected::Named(longest.clone()),
        },
        Row {
            // Every character beyond the alphanumerics the class admits: the underscore of
            // `\w` and `+=,.@-` (`roleSessionNameType`'s pattern).
            case: "the token names a session using every admitted punctuation",
            claimed: Some(json!("a_1+2=3,4.5@6-7")),
            requested: None,
            expected: Expected::Named("a_1+2=3,4.5@6-7".to_string()),
        },
        Row {
            case: "the token carries no such claim and the request names the session",
            claimed: None,
            requested: Some("named-by-the-request".to_string()),
            expected: Expected::Named("named-by-the-request".to_string()),
        },
        Row {
            // A claim written as JSON null names nothing, so the request names the session
            // exactly as for a token whose issuer named none.
            case: "the claim is null and the request names the session",
            claimed: Some(Value::Null),
            requested: Some("named-by-the-request".to_string()),
            expected: Expected::Named("named-by-the-request".to_string()),
        },
        Row {
            case: "both name the session and the two agree",
            claimed: Some(json!("agreed-name")),
            requested: Some("agreed-name".to_string()),
            expected: Expected::Named("agreed-name".to_string()),
        },
        Row {
            case: "both name a session of the longest admitted length and the two agree",
            claimed: Some(json!(longest)),
            requested: Some(longest.clone()),
            expected: Expected::Named(longest.clone()),
        },
        Row {
            case: "nothing names the session",
            claimed: None,
            requested: None,
            expected: Expected::Refused(VALIDATION_ERROR, SESSION_NAME_REQUIRED_MESSAGE),
        },
        Row {
            case: "the claim is null and the request names no session either",
            claimed: Some(Value::Null),
            requested: None,
            expected: Expected::Refused(VALIDATION_ERROR, SESSION_NAME_REQUIRED_MESSAGE),
        },
        Row {
            // "They must match exactly, including letter case": one casing of a name is not
            // the other.
            case: "the two names differ only in letter case",
            claimed: Some(json!("Analyst")),
            requested: Some("analyst".to_string()),
            expected: Expected::Refused(VALIDATION_ERROR, SESSION_NAME_MISMATCH_MESSAGE),
        },
        Row {
            case: "the two names are different names",
            claimed: Some(json!("named-by-the-provider")),
            requested: Some("named-by-the-request".to_string()),
            expected: Expected::Refused(VALIDATION_ERROR, SESSION_NAME_MISMATCH_MESSAGE),
        },
        Row {
            case: "the claimed name is one character short of the minimum",
            claimed: Some(json!("a")),
            requested: None,
            expected: Expected::Refused(
                INVALID_IDENTITY_TOKEN,
                SESSION_NAME_CLAIM_PATTERN_MESSAGE,
            ),
        },
        Row {
            case: "the claimed name is one character past the maximum",
            claimed: Some(json!(too_long)),
            requested: None,
            expected: Expected::Refused(
                INVALID_IDENTITY_TOKEN,
                SESSION_NAME_CLAIM_PATTERN_MESSAGE,
            ),
        },
        Row {
            case: "the claimed name carries a space",
            claimed: Some(json!("not a name")),
            requested: None,
            expected: Expected::Refused(
                INVALID_IDENTITY_TOKEN,
                SESSION_NAME_CLAIM_PATTERN_MESSAGE,
            ),
        },
        Row {
            case: "the claimed name carries a character the class does not admit",
            claimed: Some(json!("a/b")),
            requested: None,
            expected: Expected::Refused(
                INVALID_IDENTITY_TOKEN,
                SESSION_NAME_CLAIM_PATTERN_MESSAGE,
            ),
        },
        Row {
            case: "the claim is a number",
            claimed: Some(json!(123_456)),
            requested: None,
            expected: Expected::Refused(
                INVALID_IDENTITY_TOKEN,
                SESSION_NAME_CLAIM_PATTERN_MESSAGE,
            ),
        },
        Row {
            case: "the claim is a list of names",
            claimed: Some(json!(["named-by-the-provider"])),
            requested: None,
            expected: Expected::Refused(
                INVALID_IDENTITY_TOKEN,
                SESSION_NAME_CLAIM_PATTERN_MESSAGE,
            ),
        },
        Row {
            // The claim is the TOKEN's own evidence: a claim that is no name is a defect of
            // the token whatever the request names, so a request naming a perfectly good
            // session does not make such a token exchangeable.
            case: "the claim is no name and the request names a good session",
            claimed: Some(json!(
                "far too long a name for a role session, well past the sixty-four characters"
            )),
            requested: Some("named-by-the-request".to_string()),
            expected: Expected::Refused(
                INVALID_IDENTITY_TOKEN,
                SESSION_NAME_CLAIM_PATTERN_MESSAGE,
            ),
        },
    ];

    for row in rows {
        let case = row.case;
        let mut claims = json!({
            "iss": signed_in.issuer,
            "aud": signed_in.client_id,
            "sub": signed_in.sub,
            "exp": expiry,
        });
        if let Some(claimed) = row.claimed {
            claims
                .as_object_mut()
                .expect("the claim set is a JSON object")
                .insert(SESSION_NAME_CLAIM.to_string(), claimed);
        }
        let token = pool_signed_token(&engine, &user_pool_id, &claims);
        let (status, body) = exchange(&router, &role_arn, &token, row.requested.as_deref()).await;
        match row.expected {
            Expected::Named(name) => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the exchange to be served, got {status} {body}"
                );
                let assumed_role_arn = format!(
                    "arn:aws:sts::{}:assumed-role/{ROLE_NAME}/{name}",
                    emulator_account()
                );
                assert_eq!(
                    element(&body, "Arn").as_deref(),
                    Some(assumed_role_arn.as_str()),
                    "case {case:?}: expected the assumed-role ARN {assumed_role_arn}, got {body}"
                );
                // The assumed role id is the role's own id and the session's name: the
                // session name is the part after the colon, whichever place it came from.
                let assumed_role_id = member(case, &body, "AssumedRoleId");
                assert!(
                    assumed_role_id.ends_with(&format!(":{name}")),
                    "case {case:?}: expected an assumed role id naming the session {name:?}, \
                     got {assumed_role_id:?}"
                );
                // The session is REAL: the credential it vended reports the same identity
                // when it is read back.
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
                    Some(assumed_role_arn.as_str()),
                    "case {case:?}: expected the session to report {assumed_role_arn}, got {read}"
                );
                assert_eq!(
                    element(&read, "UserId").as_deref(),
                    Some(assumed_role_id.as_str()),
                    "case {case:?}: expected the session to report the user id \
                     {assumed_role_id:?}, got {read}"
                );
            }
            Expected::Refused(code, message) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} {body}"
                );
                assert_eq!(
                    element(&body, "Code").as_deref(),
                    Some(code),
                    "case {case:?}: expected <Code>{code}</Code>, got {body}"
                );
                // XML requires `&` escaped inside a text node; an awsQuery client decodes it
                // before the sentence reaches application code.
                let reported = member(case, &body, "Message").replace("&amp;", "&");
                assert_eq!(
                    reported, message,
                    "case {case:?}: expected the message {message:?}, got {reported:?}"
                );
                assert!(
                    element(&body, "Credentials").is_none(),
                    "case {case:?}: a refused exchange must vend no credential, got {body}"
                );
            }
        }
    }
}

/// RULE: a role session name is `roleSessionNameType` — two to sixty-four characters of
/// `^[\w+=,.@-]*$` (this service's model) — wherever the name comes from, which is why this
/// crate reads it in ONE place ([`sts::state::is_role_session_name`]): the `RoleSessionName`
/// a request names, the session-name claim of a web identity token, and the session-name
/// attribute a SAML assertion asserts are all held to it.
///
/// The rows span the catalogue of that class: both published bounds and one character past
/// each, every admitted punctuation (the source is the member's own pattern, quoted above),
/// and characters from the classes it does not admit.
#[test]
fn a_role_session_name_is_two_to_sixty_four_characters_of_the_modelled_class() {
    let longest = "n".repeat(64);
    let too_long = "n".repeat(65);
    // One row: the value, and whether it is a role session name.
    let rows: Vec<(&str, &str, bool)> = vec![
        ("the shortest admitted name", "ab", true),
        ("one character short of the minimum", "a", false),
        ("no name at all", "", false),
        ("the longest admitted name", longest.as_str(), true),
        ("one character past the maximum", too_long.as_str(), false),
        ("digits only", "0123456789", true),
        ("mixed case letters", "AnalystSession", true),
        ("every admitted punctuation", "a_1+2=3,4.5@6-7", true),
        ("a space inside the name", "two words", false),
        ("a slash", "a/b", false),
        ("a colon", "role:session", false),
        ("a non-ASCII letter", "séance", false),
    ];

    for (case, value, expected) in rows {
        let held = sts::state::is_role_session_name(value);
        assert_eq!(
            held, expected,
            "case {case:?}: expected is_role_session_name({value:?}) to be {expected}, got \
             {held}"
        );
    }
}
