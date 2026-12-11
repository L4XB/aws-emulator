// SPDX-License-Identifier: CC0-1.0

//! Every input member of the `AssumeRole` family is judged on its OWN terms, and the refusal
//! carries the class and the sentence AWS words for THAT member.
//!
//! RULE: for each member of these operations, the service reads the value against what the
//! model constrains that member to — `PolicyDescriptorType$arn` is the ARN of an IAM managed
//! policy, `ProvidedContext$ProviderArn` names a context provider that exists,
//! `AssumeRoleWithSAMLRequest$RoleArn` and `$PrincipalArn` are the ARNs of a role and
//! of a SAML provider, an inline `Policy` is a document of the IAM JSON policy language,
//! `AssumeRoleWithWebIdentityRequest$ProviderId` is the host of a
//! supported OAuth 2.0 provider and is not carried beside an OpenID Connect ID token, and
//! `SerialNumber`/`TokenCode` are meaningful only as a pair — and a value outside it earns
//! that member's own error class, HTTP status and fixed sentence, never a neighbouring
//! member's.
//!
//! The rows differ along what the rule generalises over: which member carries the bad value,
//! what KIND of resource an ARN names, where a value sits relative to a published length
//! bound, which half of a pair is missing, and which operation of the family carries the
//! member. Every call goes over the awsQuery wire through the same `MultiServiceRouter` the
//! emulator serves with.

use super::sts_sessions::{
    call, element, emulator, emulator_account, member, seed_demo_role, LONG_TERM_KEY,
};
use super::web_identity_federation::{segment, unsigned_call};

/// The error code STS answers a value it refused on the input with, and the status it
/// answers it at.
const VALIDATION_ERROR: &str = "ValidationError";
const CLIENT_ERROR_STATUS: u16 = 400;

/// The error code STS answers a refusal of the CALLER with, and the status it carries.
const ACCESS_DENIED: &str = "AccessDenied";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The modelled error reserved for identity material the exchange could not act on, which no
/// row about an input member may earn.
const INVALID_IDENTITY_TOKEN: &str = "InvalidIdentityToken";

/// The modelled error a document that is no JSON policy document earns.
const MALFORMED_POLICY_DOCUMENT: &str = "MalformedPolicyDocument";

/// The fixed sentences AWS words each of these classes with.
const NOT_A_MANAGED_POLICY: &str =
    "At least one ARN in the request is not an IAM Managed Policy ARN.";
const INVALID_PROVIDER_ARN: &str = "Invalid ProviderArn.";
const INVALID_CONTEXT_ASSERTION: &str = "Invalid context assertion.";
const INVALID_REQUEST_ARN: &str = "Request ARN is invalid";
const INVALID_ROLE_ARN: &str = "Role ARN is invalid";
const INVALID_PRINCIPAL_ARN: &str = "Principal ARN is invalid";
const UNRECOGNIZED_OAUTH_PROVIDER: &str =
    "Unrecognized OAuth provider. Do not include a provider parameter when submitting \
     OpenIDConnect ID tokens";
const MFA_INCOMPLETE_PAIR: &str =
    "MultiFactorAuthentication failed, must provide both MFA serial number and one time pass \
     code.";
const MFA_SERIAL_NOT_ASSOCIATED: &str = concat!(
    "MultiFactorAuthentication failed, unable to validate MFA code.",
    "  Please verify your MFA serial number is valid and associated with this user."
);

/// Assert the refusal's status, code and whole message, naming the case and the body.
fn refused(case: &str, status: u16, body: &str, expected_status: u16, code: &str, message: &str) {
    assert_eq!(
        status, expected_status,
        "case {case:?}: expected HTTP {expected_status}, got {status} {body}"
    );
    assert_eq!(
        element(body, "Code").as_deref(),
        Some(code),
        "case {case:?}: expected the {code} code, got {body}"
    );
    let stated = member(case, body, "Message");
    assert_eq!(
        stated, message,
        "case {case:?}: expected {message:?}, got {stated:?}"
    );
    assert!(
        element(body, "Credentials").is_none(),
        "case {case:?}: a refused request must vend no credential, got {body}"
    );
}

/// RULE: a `PolicyArns` entry names an IAM managed policy; a well-formed ARN of any other
/// resource is refused on the input, with the fixed sentence AWS words for the class, by
/// every operation that carries the member.
#[tokio::test]
async fn a_policy_arn_that_is_no_managed_policy_is_refused_by_every_mint_that_carries_one() {
    let account = emulator_account();
    // (case, the ARN named as a managed session policy, whether the mint is served)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "an AWS-managed policy",
            "arn:aws:iam::aws:policy/ReadOnlyAccess".to_string(),
            true,
        ),
        (
            "an AWS-managed policy filed under a path",
            "arn:aws:iam::aws:policy/job-function/SystemAdministrator".to_string(),
            true,
        ),
        (
            "the account's own policy",
            format!("arn:aws:iam::{account}:policy/session-scope"),
            true,
        ),
        (
            "a policy of another partition",
            "arn:aws-us-gov:iam::123456789012:policy/session-scope".to_string(),
            true,
        ),
        (
            "an IAM role",
            format!("arn:aws:iam::{account}:role/demo"),
            false,
        ),
        (
            "an IAM user",
            format!("arn:aws:iam::{account}:user/emulator"),
            false,
        ),
        (
            "an IAM group",
            format!("arn:aws:iam::{account}:group/admins"),
            false,
        ),
        (
            "a policy ARN of another vendor",
            format!("arn:aws:s3:::policy/{account}"),
            false,
        ),
        (
            "a policy ARN carrying a region",
            format!("arn:aws:iam:us-east-1:{account}:policy/session-scope"),
            false,
        ),
        (
            "an ARN at the length floor that names no policy",
            "arn:aws:iam::aws:pol".to_string(),
            false,
        ),
        (
            "a policy name on its own",
            "ReadOnlyAccessReadOnly".to_string(),
            false,
        ),
    ];

    for action in ["AssumeRole", "GetFederationToken"] {
        for (case, arn, served) in &rows {
            let case = format!("{action}: {case}");
            let (router, engine) = emulator();
            let (role_arn, _role_id) = seed_demo_role(&engine);
            let mut params = vec![("PolicyArns.member.1.arn", arn.clone())];
            if action == "AssumeRole" {
                params.push(("RoleArn", role_arn));
                params.push(("RoleSessionName", "managed".to_string()));
            } else {
                params.push(("Name", "managed".to_string()));
            }

            let (status, body) = call(&router, LONG_TERM_KEY, action, &params).await;
            if *served {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a managed policy ARN must be served, got {status} {body}"
                );
                assert!(
                    element(&body, "AccessKeyId").is_some(),
                    "case {case:?}: expected minted credentials, got {body}"
                );
                continue;
            }
            refused(
                &case,
                status,
                &body,
                CLIENT_ERROR_STATUS,
                VALIDATION_ERROR,
                NOT_A_MANAGED_POLICY,
            );
            // The sentence is the class's own: it echoes none of the request.
            assert!(
                !body.contains(arn.as_str()),
                "case {case:?}: the refusal must not quote the submitted ARN, got {body}"
            );
        }
    }
}

/// RULE: each half of a `ProvidedContext` is judged on its own terms — a `ProviderArn` that
/// names no context provider is the REQUEST's defect (`ValidationError`), while an assertion
/// this service did not issue is the ASSERTION's (`InvalidContextAssertion`), each with its
/// own fixed sentence. Outside the member's OWN modelled length bounds the boundary walk
/// answers first, stating the constraint the value broke; those bounds are pinned beside the
/// rule in `crate::state`'s own suite.
#[tokio::test]
async fn a_provided_context_is_refused_by_the_member_that_is_wrong() {
    // The length bounds of `arnType`, which the provider ARN targets.
    const ARN_MIN: usize = 20;
    const ARN_MAX: usize = 2048;
    let identity_center = "arn:aws:iam::aws:contextProvider/IdentityCenter";
    // How the boundary walk states a length constraint this member's value broke.
    let outside_bounds = |value: &str, bound: &str| {
        format!(
            "1 validation error detected: Value '{value}' at \
             'providedContexts.1.member.providerArn' failed to satisfy constraint: Member must \
             have length {bound}"
        )
    };
    // (case, the ProviderArn the context carries, the ContextAssertion, the expected
    // code and sentence)
    let rows: Vec<(&str, Option<String>, &str, &str, String)> = vec![
        (
            "a value at the length floor, too short to name any context provider",
            Some("a".repeat(ARN_MIN)),
            "trusted-assertion",
            VALIDATION_ERROR,
            INVALID_PROVIDER_ARN.to_string(),
        ),
        (
            "a value one character below the member's floor",
            Some("a".repeat(ARN_MIN - 1)),
            "trusted-assertion",
            VALIDATION_ERROR,
            outside_bounds(
                &"a".repeat(ARN_MIN - 1),
                &format!("greater than or equal to {ARN_MIN}"),
            ),
        ),
        (
            "the published provider padded to the length ceiling",
            Some(format!(
                "{identity_center}{}",
                "A".repeat(ARN_MAX - identity_center.len())
            )),
            "trusted-assertion",
            VALIDATION_ERROR,
            INVALID_PROVIDER_ARN.to_string(),
        ),
        (
            "a value one character above the member's ceiling",
            Some("a".repeat(ARN_MAX + 1)),
            "trusted-assertion",
            VALIDATION_ERROR,
            outside_bounds(
                &"a".repeat(ARN_MAX + 1),
                &format!("less than or equal to {ARN_MAX}"),
            ),
        ),
        (
            // The member's own character class is enforced upstream too: the walk states the
            // pattern the value broke. What this rule decides is the FORM of a value inside
            // the class.
            "an ARN naming another IAM resource",
            Some(format!("arn:aws:iam::{}:role/demo", emulator_account())),
            "trusted-assertion",
            VALIDATION_ERROR,
            INVALID_PROVIDER_ARN.to_string(),
        ),
        (
            "an ARN of another vendor",
            Some("arn:aws:sso:::contextProvider/IdentityCenter".to_string()),
            "trusted-assertion",
            VALIDATION_ERROR,
            INVALID_PROVIDER_ARN.to_string(),
        ),
        (
            "the published Identity Center context provider",
            Some(identity_center.to_string()),
            "trusted-assertion",
            "InvalidContextAssertion",
            INVALID_CONTEXT_ASSERTION.to_string(),
        ),
        (
            "a context provider nobody published",
            Some("arn:aws:iam::aws:contextProvider/Invented".to_string()),
            "trusted-assertion",
            VALIDATION_ERROR,
            INVALID_PROVIDER_ARN.to_string(),
        ),
        (
            "a workload identity provider, which no account holds here",
            Some(format!(
                "arn:aws:iam::{}:workload-identity-provider/payments",
                emulator_account()
            )),
            "trusted-assertion",
            VALIDATION_ERROR,
            INVALID_PROVIDER_ARN.to_string(),
        ),
        (
            // At the assertion's own length floor the value is inside the member's bounds, so
            // the rule decides it; below the floor the boundary walk answers first.
            "an assertion at its own length floor",
            Some(identity_center.to_string()),
            "abcd",
            "InvalidContextAssertion",
            INVALID_CONTEXT_ASSERTION.to_string(),
        ),
        (
            "no provider ARN at all",
            None,
            "assertion-without-a-provider",
            "InvalidContextAssertion",
            INVALID_CONTEXT_ASSERTION.to_string(),
        ),
    ];

    let (router, engine) = emulator();
    let (role_arn, _role_id) = seed_demo_role(&engine);
    for (case, provider_arn, assertion, code, message) in rows {
        let mut params = vec![
            ("RoleArn", role_arn.clone()),
            ("RoleSessionName", "contexts".to_string()),
            (
                "ProvidedContexts.member.1.ContextAssertion",
                assertion.to_string(),
            ),
        ];
        if let Some(provider_arn) = &provider_arn {
            params.push((
                "ProvidedContexts.member.1.ProviderArn",
                provider_arn.clone(),
            ));
        }
        let (status, body) = call(&router, LONG_TERM_KEY, "AssumeRole", &params).await;
        refused(case, status, &body, CLIENT_ERROR_STATUS, code, &message);
    }
}

/// RULE: `SerialNumber` and `TokenCode` are meaningful only as a pair, so a request carrying
/// one without the other is refused as an INCOMPLETE request — a different sentence from the
/// one a code that failed to validate against a device earns — on every operation whose input
/// carries the pair.
#[tokio::test]
async fn half_an_mfa_challenge_is_refused_as_an_incomplete_pair() {
    let serial = format!("arn:aws:iam::{}:mfa/emulator", emulator_account());
    // (case, the SerialNumber, the TokenCode, the sentence expected)
    let rows: Vec<(&str, Option<String>, Option<&str>, &str)> = vec![
        (
            "a serial with no code beside it",
            Some(serial.clone()),
            None,
            MFA_INCOMPLETE_PAIR,
        ),
        (
            "a code with no serial beside it",
            None,
            Some("123456"),
            MFA_INCOMPLETE_PAIR,
        ),
        (
            "another serial with no code beside it",
            Some("GAHT12345678".to_string()),
            None,
            MFA_INCOMPLETE_PAIR,
        ),
        (
            "a complete challenge naming a device the account does not hold",
            Some(serial.clone()),
            Some("123456"),
            MFA_SERIAL_NOT_ASSOCIATED,
        ),
    ];

    for action in ["AssumeRole", "GetSessionToken"] {
        for (case, serial_number, token_code, message) in &rows {
            let case = format!("{action}: {case}");
            let (router, engine) = emulator();
            let (role_arn, _role_id) = seed_demo_role(&engine);
            let mut params: Vec<(&str, String)> = Vec::new();
            if action == "AssumeRole" {
                params.push(("RoleArn", role_arn));
                params.push(("RoleSessionName", "mfa".to_string()));
            }
            if let Some(serial_number) = serial_number {
                params.push(("SerialNumber", serial_number.clone()));
            }
            if let Some(token_code) = token_code {
                params.push(("TokenCode", (*token_code).to_string()));
            }

            let (status, body) = call(&router, LONG_TERM_KEY, action, &params).await;
            refused(
                &case,
                status,
                &body,
                ACCESS_DENIED_STATUS,
                ACCESS_DENIED,
                message,
            );
        }
    }
}

/// RULE: the SAML exchange reads each of its two ARN members against the resource form that
/// member documents and refuses a value outside it as the request's own defect, with AWS's
/// fixed sentence for that member — leaving `InvalidIdentityToken` for identity material the
/// exchange really could not act on.
#[tokio::test]
async fn the_saml_exchange_refuses_each_malformed_arn_member_in_its_own_words() {
    let account = emulator_account();
    let role = format!("arn:aws:iam::{account}:role/demo");
    let provider = format!("arn:aws:iam::{account}:saml-provider/corp");
    // A base64 value that is no SAML response: the identity material of every row, so the
    // refusal a row earns is decided by its ARNs alone.
    let assertion = "dGhlLWFzc2VydGlvbg==";
    // (case, the RoleArn, the PrincipalArn, the code and sentence expected)
    let rows: Vec<(&str, String, String, &str, &str)> = vec![
        (
            "a role ARN truncated at the length floor",
            "arn:aws:iam::aws:rol".to_string(),
            provider.clone(),
            VALIDATION_ERROR,
            INVALID_REQUEST_ARN,
        ),
        (
            "a role ARN naming an IAM user",
            format!("arn:aws:iam::{account}:user/emulator"),
            provider.clone(),
            VALIDATION_ERROR,
            INVALID_REQUEST_ARN,
        ),
        (
            "a role ARN carrying a region",
            format!("arn:aws:iam:us-east-1:{account}:role/demo"),
            provider.clone(),
            VALIDATION_ERROR,
            INVALID_REQUEST_ARN,
        ),
        (
            "a role ARN of another vendor",
            format!("arn:aws:sts::{account}:role/demo"),
            provider.clone(),
            VALIDATION_ERROR,
            INVALID_REQUEST_ARN,
        ),
        (
            // IAM bounds a role name at 64 characters and a SAML provider's at 128
            // (`roleNameType`, `SAMLProviderNameType`), so a name past either names no
            // resource IAM could hold — a bound the ARN's own 2048-character ceiling leaves
            // room for. A value that DOES address a role and cannot name one is the role's
            // own defect; a value that addresses no role at all is the request ARN's.
            "a role name one character past IAM's own maximum",
            format!("arn:aws:iam::{account}:role/{}", "R".repeat(65)),
            provider.clone(),
            VALIDATION_ERROR,
            INVALID_ROLE_ARN,
        ),
        (
            "a role name outside IAM's own character class",
            format!("arn:aws:iam::{account}:role/a role"),
            provider.clone(),
            VALIDATION_ERROR,
            INVALID_ROLE_ARN,
        ),
        (
            "a role name at IAM's own maximum, with a provider name past its own",
            format!("arn:aws:iam::{account}:role/{}", "R".repeat(64)),
            format!("arn:aws:iam::{account}:saml-provider/{}", "P".repeat(129)),
            VALIDATION_ERROR,
            INVALID_PRINCIPAL_ARN,
        ),
        (
            "a provider name at IAM's own maximum",
            role.clone(),
            format!("arn:aws:iam::{account}:saml-provider/{}", "P".repeat(128)),
            INVALID_IDENTITY_TOKEN,
            "Specified provider doesn't exist",
        ),
        (
            "a principal ARN truncated at the length floor",
            role.clone(),
            "arn:aws:iam::aws:rol".to_string(),
            VALIDATION_ERROR,
            INVALID_PRINCIPAL_ARN,
        ),
        (
            "a principal ARN naming a role",
            role.clone(),
            format!("arn:aws:iam::{account}:role/demo"),
            VALIDATION_ERROR,
            INVALID_PRINCIPAL_ARN,
        ),
        (
            "a principal ARN naming an OpenID Connect provider",
            role.clone(),
            format!("arn:aws:iam::{account}:oidc-provider/idp.example"),
            VALIDATION_ERROR,
            INVALID_PRINCIPAL_ARN,
        ),
        (
            "both members malformed",
            "arn:aws:iam::aws:rol".to_string(),
            "arn:aws:iam::aws:rol".to_string(),
            VALIDATION_ERROR,
            INVALID_REQUEST_ARN,
        ),
        (
            "two well-formed ARNs the account registered no provider for",
            role.clone(),
            provider.clone(),
            INVALID_IDENTITY_TOKEN,
            "Specified provider doesn't exist",
        ),
    ];

    let (router, _engine) = emulator();
    for (case, role_arn, principal_arn, code, message) in rows {
        let params = vec![
            ("RoleArn", role_arn),
            ("PrincipalArn", principal_arn),
            ("SAMLAssertion", assertion.to_string()),
        ];
        let (status, body) = unsigned_call(&router, "AssumeRoleWithSAML", &params).await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body}"
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some(code),
            "case {case:?}: expected the {code} code, got {body}"
        );
        let stated = member(case, &body, "Message");
        assert!(
            stated.starts_with(message),
            "case {case:?}: expected a message opening {message:?}, got {stated:?}"
        );
        // A refusal about an ARN states the class and nothing of the request.
        if code == VALIDATION_ERROR {
            assert_eq!(
                stated, message,
                "case {case:?}: expected exactly {message:?}, got {stated:?}"
            );
        }
        assert!(
            element(&body, "Credentials").is_none(),
            "case {case:?}: a refused exchange must vend no credential, got {body}"
        );
    }
}

/// RULE: `ProviderId` names the host of a supported OAuth 2.0 identity provider and is not a
/// parameter an OpenID Connect exchange carries at all, so a request carrying one otherwise
/// is refused as the caller's own — HTTP 403 `AccessDenied` with AWS's sentence for the class
/// — ahead of any reading of the token.
#[tokio::test]
async fn a_provider_id_the_exchange_does_not_recognize_is_refused_as_access_denied() {
    let role = format!("arn:aws:iam::{}:role/demo", emulator_account());
    // An OpenID Connect ID token's form: a compact JWS, which is what tells an ID token from
    // an OAuth 2.0 access token.
    let id_token = format!(
        "{}.{}.{}",
        segment(r#"{"alg":"RS256","typ":"JWT"}"#),
        segment(r#"{"iss":"https://idp.example","exp":4102444800}"#),
        segment("a-signature-this-emulator-cannot-check")
    );
    // An OAuth 2.0 access token, which is no JWT at all.
    let access_token = "Atza|IQEBLjAsAhQ5zvEMpcJtest";
    // (case, the ProviderId, the token presented, refused as an unrecognized provider)
    let rows: Vec<(&str, Option<&str>, &str, bool)> = vec![
        (
            "a provider at the member's length floor",
            Some("idp."),
            access_token,
            true,
        ),
        (
            "an OpenID Connect issuer host",
            Some("accounts.google.com"),
            access_token,
            true,
        ),
        (
            "a supported OAuth provider beside an ID token",
            Some("www.amazon.com"),
            id_token.as_str(),
            true,
        ),
        (
            "the other supported OAuth provider beside an ID token",
            Some("graph.facebook.com"),
            id_token.as_str(),
            true,
        ),
        (
            "a supported OAuth provider spelled as a URL",
            Some("https://www.amazon.com"),
            access_token,
            true,
        ),
        (
            "a supported OAuth provider carrying a port",
            Some("www.amazon.com:443"),
            access_token,
            true,
        ),
        (
            "a host nobody supports",
            Some("idp.example"),
            access_token,
            true,
        ),
        ("no provider named at all", None, id_token.as_str(), false),
        ("no provider named beside an access token", None, access_token, false),
    ];

    let (router, _engine) = emulator();
    for (case, provider_id, token, unrecognized) in rows {
        let mut params = vec![
            ("RoleArn", role.clone()),
            ("RoleSessionName", "web".to_string()),
            ("WebIdentityToken", token.to_string()),
        ];
        if let Some(provider_id) = provider_id {
            params.push(("ProviderId", provider_id.to_string()));
        }
        let (status, body) = unsigned_call(&router, "AssumeRoleWithWebIdentity", &params).await;
        if unrecognized {
            refused(
                case,
                status,
                &body,
                ACCESS_DENIED_STATUS,
                ACCESS_DENIED,
                UNRECOGNIZED_OAUTH_PROVIDER,
            );
            continue;
        }
        // Without the parameter the exchange judges the TOKEN instead, which is a different
        // class entirely: the rule refuses the parameter, not the request.
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some(INVALID_IDENTITY_TOKEN),
            "case {case:?}: expected the token's own class, got {status} {body}"
        );
    }
}

/// RULE: an inline session policy is a document of the IAM JSON policy language, so a
/// statement whose `Effect` names neither decision that language defines is refused as a
/// malformed policy document, with the effect the statement stated — and every operation that
/// takes an inline policy reads it the same way.
#[tokio::test]
async fn a_session_policy_statement_must_decide_by_an_effect_the_policy_language_defines() {
    let account = emulator_account();
    // One statement, deciding by `effect`, written as a client writes a session policy.
    let policy = |effect: &str| {
        format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"{effect}\",\
             \"Action\":\"s3:GetObject\",\"Resource\":\"*\"}}]}}"
        )
    };
    // (case, the effect the statement states, refused)
    let rows = [
        ("the language's allow decision", "Allow", false),
        ("the language's deny decision", "Deny", false),
        ("an allow carrying a letter of its own", "Allowé", true),
        ("another word for a decision", "Permit", true),
        ("a decision of another language", "Enabled", true),
    ];

    for (case, effect, refused_document) in rows {
        let document = policy(effect);
        // Every operation that carries an inline `Policy`, each with the rest of what it
        // requires; the two federation exchanges are called UNSIGNED, as a client holding no
        // Amazon Web Services credential calls them.
        // One call of an operation that takes an inline session policy: the action, the
        // parameters it requires, and whether a client of it holds a credential.
        type PolicyCall = (&'static str, Vec<(&'static str, String)>, bool);
        let calls: [PolicyCall; 4] = [
            (
                "AssumeRole",
                vec![
                    ("RoleArn", format!("arn:aws:iam::{account}:role/demo")),
                    ("RoleSessionName", "policy".to_string()),
                    ("Policy", document.clone()),
                ],
                true,
            ),
            (
                "GetFederationToken",
                vec![
                    ("Name", "policy".to_string()),
                    ("Policy", document.clone()),
                ],
                true,
            ),
            (
                "AssumeRoleWithSAML",
                vec![
                    ("RoleArn", format!("arn:aws:iam::{account}:role/demo")),
                    (
                        "PrincipalArn",
                        format!("arn:aws:iam::{account}:saml-provider/corp"),
                    ),
                    ("SAMLAssertion", "dGhlLWFzc2VydGlvbg==".to_string()),
                    ("Policy", document.clone()),
                ],
                false,
            ),
            (
                "AssumeRoleWithWebIdentity",
                vec![
                    ("RoleArn", format!("arn:aws:iam::{account}:role/demo")),
                    ("RoleSessionName", "policy".to_string()),
                    ("WebIdentityToken", "not-a-jwt".to_string()),
                    ("Policy", document.clone()),
                ],
                false,
            ),
        ];

        for (action, params, signed) in calls {
            let case = format!("{action}: {case}");
            let (router, engine) = emulator();
            seed_demo_role(&engine);
            let (status, body) = if signed {
                call(&router, LONG_TERM_KEY, action, &params).await
            } else {
                unsigned_call(&router, action, &params).await
            };
            let code = element(&body, "Code");
            if refused_document {
                assert_eq!(
                    (status, code.as_deref()),
                    (CLIENT_ERROR_STATUS, Some(MALFORMED_POLICY_DOCUMENT)),
                    "case {case:?}: expected a malformed policy document, got {status} {body}"
                );
                let stated = member(&case, &body, "Message");
                assert_eq!(
                    stated,
                    format!("Invalid effect: {effect}"),
                    "case {case:?}: expected the effect the statement stated, got {stated:?}"
                );
                continue;
            }
            // A document the language reads is not refused for its effect: what answers is
            // the operation's own next decision, never this class.
            assert_ne!(
                code.as_deref(),
                Some(MALFORMED_POLICY_DOCUMENT),
                "case {case:?}: a document the language reads must not be malformed, got {body}"
            );
        }
    }
}
