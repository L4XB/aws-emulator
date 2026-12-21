// SPDX-License-Identifier: CC0-1.0

//! What STS decides about a request's own SHAPE before it decides anything about the caller,
//! the identity material the request presents, or what the account has turned on.
//!
//! Three rules, each asserted over a table rather than over one recorded request.
//!
//! **A member's declared character class is applied as the validator applies it.** A Smithy
//! `@pattern` is an ECMA-262 regular expression, where the shorthand classes are the ASCII sets
//! — `\w` is `[A-Za-z0-9_]` and `\d` is `[0-9]` — and each member's own documentation says the
//! same of the class it declares ("upper- and lower-case alphanumeric characters with no spaces
//! … underscores or any of the following characters", `AssumeRoleRequest$SerialNumber`). A
//! value carrying a character outside that class is a defect of the REQUEST, so it earns the
//! constraint clause naming the member and quoting the expression — HTTP 400 `ValidationError`
//! — whatever the request would otherwise have been answered: an MFA challenge decided against
//! the devices the account holds, an authorization decision, a lookup reporting the value names
//! nothing.
//!
//! **An inline session policy is read as a document of the policy language.** A document that
//! declares no element at all states neither a version nor the statement that element set
//! requires ("AWS JSON policy elements"), so it is refused as a malformed policy document — and
//! the clause is the parse-stage sentence of that class over the position the parse reports,
//! which for a document with nothing in it to point at is the unlocatable pair.
//!
//! **A rule over the members a request CARRIES is decided before the account's feature state.**
//! "You can specify `Scope` only when `SubjectMode` is `OriginIdentity` and you request exactly
//! one audience" (`GetWebIdentityTokenRequest$Scope`) is a rule about the request alone, so it
//! is answered as a validation error whether or not the account has outbound web identity
//! federation turned on — enabling the feature would not make such a request mintable.
//!
//! Every call goes over the `application/x-www-form-urlencoded` awsQuery wire through the same
//! router the emulator serves with — signed (in the routing sense) for the operations the model
//! signs, and unsigned for the two federation exchanges the model makes anonymous.

use super::outbound_web_identity_token::enable_federation;
use super::sts_sessions::{
    call, element, emulator, emulator_account, emulator_with_iam, member, seed_demo_role,
    LONG_TERM_KEY,
};
use super::web_identity_federation::unsigned_call;

/// The error code STS answers a request refused over the values it carried.
const VALIDATION_ERROR: &str = "ValidationError";

/// The error code STS answers a session policy that is not a policy document with.
const MALFORMED_POLICY_DOCUMENT: &str = "MalformedPolicyDocument";

/// The code the account's outbound web identity federation being OFF is reported under, which
/// is what every row of the third rule would be answered with if the feature were consulted
/// first.
const FEDERATION_DISABLED: &str = "OutboundWebIdentityFederationDisabledException";

/// The sentence the parse-stage refusal of a policy document carries for a document the parse
/// can locate nothing in: the fixed text over the position the parser reports, which is a
/// position no document has.
const UNLOCATED_SYNTAX_ERROR: &str = "Syntax error at position (-1,-1)";

/// The documents the second rule's rows present, each a JSON object writing none of the
/// elements the policy language defines: one with nothing in it at all, and one whose keys that
/// language does not define.
const DOCUMENTS_WITH_NO_ELEMENT: [(&str, &str); 2] = [
    ("an object with nothing in it", "{}"),
    (
        "an object whose keys the policy language does not define",
        r#"{"Comment":"padding","Statements":[]}"#,
    ),
];

/// A document that DOES declare an element, for the contrast rows: the parse has something to
/// read, so this class of refusal does not arise and the request travels on.
const DOCUMENT_WITH_AN_ELEMENT: &str = r#"{"Version":"2012-10-17","Statement":[]}"#;

/// A SAML response long enough for `SAMLAssertionType` (length 4..100000). Nothing verifies it
/// in these rows: the point of each is what is decided BEFORE it is read.
const SAML_RESPONSE: &str = "cGxhY2Vob2xkZXI=";

/// A web identity token long enough for `clientTokenType` (length 4..20000), unverifiable for
/// the same reason.
const WEB_IDENTITY_TOKEN: &str = "not-a-jwt";

/// The clause a refusal of one member states, as AWS words a single constraint violation: the
/// count, the value as submitted, the member path and the requirement.
fn one_violation(value: &str, path: &str, expression: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {expression}"
    )
}

/// One member whose declared expression writes a shorthand class, and the two values that
/// settle the rule for it.
struct Member {
    /// What this row is.
    case: &'static str,
    /// The operation the member belongs to.
    action: &'static str,
    /// The form parameter the value travels in.
    parameter: &'static str,
    /// The member path a clause names it at.
    path: &'static str,
    /// The declared expression as a clause quotes it: the model's text without the whole-value
    /// pair it wraps the class in.
    expression: &'static str,
    /// A value the class admits.
    admitted: &'static str,
    /// The same value with ONE character outside the class.
    refused: &'static str,
    /// What else the call carries, so the request reaches the member under test.
    beside: Vec<(&'static str, String)>,
}

/// RULE: a member whose declared `@pattern` writes a shorthand class is held to the ASCII set
/// that class means, in the input-validation plane — HTTP 400 `ValidationError` with the clause
/// naming the member and quoting the declared expression — before the request's caller, its MFA
/// device or anything else it names is resolved.
///
/// The rows span what the rule generalises over: WHICH expression (each of the five this model
/// writes a shorthand class in), WHICH member targets it (the MFA pair, the session name, the
/// external id, the source identity, the federated user's name, the access key id), WHICH
/// operation carries it (`AssumeRole`, `GetSessionToken`, `GetFederationToken`,
/// `GetAccessKeyInfo` — so one shape's rule is not keyed to one operation), and HOW the value
/// reaches outside ASCII (an accented letter, a letter of another script, a digit of another
/// script), in different places in the value. Each row also sends the ADMITTED counterpart,
/// which must not be refused for that member at all.
#[tokio::test]
async fn a_declared_character_class_is_applied_before_anything_the_request_names_is_resolved() {
    let (router, engine) = emulator();
    let (role_arn, _role_id) = seed_demo_role(&engine);
    let assume = |extra: Vec<(&'static str, String)>| {
        let mut beside = vec![
            ("RoleArn", role_arn.clone()),
            ("RoleSessionName", "probe".to_string()),
        ];
        beside.extend(extra);
        beside
    };

    let rows: Vec<Member> = vec![
        Member {
            // The MFA pair is presented in full, so a request that got past the class would be
            // answered by the challenge the account cannot validate.
            case: "an accented letter in an MFA serial number",
            action: "AssumeRole",
            parameter: "SerialNumber",
            path: "serialNumber",
            expression: r"[\w+=/:,.@-]*",
            admitted: "Token_9key",
            refused: "Tokén_9key",
            beside: assume(vec![("TokenCode", "123456".to_string())]),
        },
        Member {
            case: "a letter of another script in an MFA serial number of GetSessionToken",
            action: "GetSessionToken",
            parameter: "SerialNumber",
            path: "serialNumber",
            expression: r"[\w+=/:,.@-]*",
            admitted: "GAHT12345678",
            refused: "GAHT1234567\u{30c8}",
            beside: vec![("TokenCode", "123456".to_string())],
        },
        Member {
            case: "a digit of another script in an MFA one-time pass code",
            action: "AssumeRole",
            parameter: "TokenCode",
            path: "tokenCode",
            expression: r"[\d]*",
            admitted: "123456",
            refused: "12345\u{0661}",
            beside: assume(vec![(
                "SerialNumber",
                format!("arn:aws:iam::{}:mfa/user", emulator_account()),
            )]),
        },
        Member {
            case: "an accented letter in a role session name",
            action: "AssumeRole",
            parameter: "RoleSessionName",
            path: "roleSessionName",
            expression: r"[\w+=,.@-]*",
            admitted: "session-one",
            refused: "séssion-one",
            beside: vec![("RoleArn", role_arn.clone())],
        },
        Member {
            case: "a letter of another script in an external id",
            action: "AssumeRole",
            parameter: "ExternalId",
            path: "externalId",
            expression: r"[\w+=,.@:\/-]*",
            admitted: "shared-secret-1",
            refused: "shared-secret-\u{30c8}",
            beside: assume(Vec::new()),
        },
        Member {
            case: "an accented letter in a source identity",
            action: "AssumeRole",
            parameter: "SourceIdentity",
            path: "sourceIdentity",
            expression: r"[\w+=,.@-]*",
            admitted: "alice",
            refused: "alicé",
            beside: assume(Vec::new()),
        },
        Member {
            case: "an accented letter in a federated user's name",
            action: "GetFederationToken",
            parameter: "Name",
            path: "name",
            expression: r"[\w+=,.@-]*",
            admitted: "Bob",
            refused: "Bób",
            beside: Vec::new(),
        },
        Member {
            case: "an accented letter in an access key id",
            action: "GetAccessKeyInfo",
            parameter: "AccessKeyId",
            path: "accessKeyId",
            expression: r"[\w]*",
            admitted: "AKIAIOSFODNN7EXAMPLE",
            refused: "AKIAIOSFODNN7EXAMPLé",
            beside: Vec::new(),
        },
    ];

    for row in rows {
        let case = row.case;
        let refuse = |value: &str| {
            let mut params = row.beside.clone();
            params.push((row.parameter, value.to_string()));
            params
        };

        let (status, body) = call(&router, LONG_TERM_KEY, row.action, &refuse(row.refused)).await;
        assert_eq!(
            (status, element(&body, "Code").as_deref()),
            (400, Some(VALIDATION_ERROR)),
            "case {case:?}: expected a 400 {VALIDATION_ERROR}, got {status} {body}"
        );
        let message = member(case, &body, "Message");
        assert_eq!(
            message,
            one_violation(row.refused, row.path, row.expression),
            "case {case:?}: expected the clause to name {:?} and quote {:?}, got {message:?}",
            row.path,
            row.expression
        );

        // The same request with the value inside the class is NOT refused for this member:
        // whatever answers it, the answer is about something other than the member's class.
        let (status, body) = call(&router, LONG_TERM_KEY, row.action, &refuse(row.admitted)).await;
        let at_this_member = format!("at '{}'", row.path);
        assert!(
            !body.contains(&at_this_member),
            "case {case:?}: expected no clause about {:?} for the admitted value, got {status} \
             {body}",
            row.path
        );
    }
}

/// One operation that takes an inline session policy, and the caller and members a call of it
/// needs to reach the document at all.
struct PolicyBearer {
    case: &'static str,
    action: &'static str,
    /// Whether the call is SIGNED in the routing sense: the two federation exchanges the model
    /// makes anonymous are sent unsigned, as a conforming client sends them.
    signed: bool,
    beside: Vec<(&'static str, String)>,
    /// The `<Code>` the call is answered with once the document declares an element, which is
    /// what each row would have been answered had the document been read later.
    without_the_defect: &'static str,
}

/// RULE: an inline session policy that declares none of the elements the policy language
/// defines is refused as a malformed policy document — HTTP 400 `MalformedPolicyDocument` with
/// the parse-stage sentence of that class over the unlocatable position — by every operation
/// that takes one, and a document that does declare an element is read on as before.
///
/// The rows span what the rule generalises over: WHICH operation carries the document
/// (`AssumeRole`, `GetFederationToken`, `AssumeRoleWithSAML`, `AssumeRoleWithWebIdentity`),
/// whether the call is signed or anonymous, WHICH document writes no element (one with nothing
/// in it, one whose keys the language does not define), and WHAT each of those requests would
/// otherwise be answered with — a session for the two the caller is entitled to, an unresolvable
/// provider and an unverifiable token for the two federation exchanges — which is the contrast
/// each row's last call makes.
#[tokio::test]
async fn an_inline_session_policy_with_no_element_is_refused_as_a_malformed_document() {
    let (router, engine) = emulator();
    let (role_arn, _role_id) = seed_demo_role(&engine);
    let unregistered = format!(
        "arn:aws:iam::{}:saml-provider/absent-idp",
        emulator_account()
    );

    let rows: Vec<PolicyBearer> = vec![
        PolicyBearer {
            case: "AssumeRole, by a caller its trust policy admits",
            action: "AssumeRole",
            signed: true,
            beside: vec![
                ("RoleArn", role_arn.clone()),
                ("RoleSessionName", "probe".to_string()),
            ],
            // The mint is served once the document is one: a role this caller may assume.
            without_the_defect: "served",
        },
        PolicyBearer {
            case: "GetFederationToken, by the long-term credential it requires",
            action: "GetFederationToken",
            signed: true,
            beside: vec![("Name", "probe".to_string())],
            without_the_defect: "served",
        },
        PolicyBearer {
            case: "AssumeRoleWithSAML, naming a provider the account does not hold",
            action: "AssumeRoleWithSAML",
            signed: false,
            beside: vec![
                ("RoleArn", role_arn.clone()),
                ("PrincipalArn", unregistered.clone()),
                ("SAMLAssertion", SAML_RESPONSE.to_string()),
            ],
            without_the_defect: "InvalidIdentityToken",
        },
        PolicyBearer {
            case: "AssumeRoleWithWebIdentity, presenting a token nothing verifies",
            action: "AssumeRoleWithWebIdentity",
            signed: false,
            beside: vec![
                ("RoleArn", role_arn.clone()),
                ("RoleSessionName", "probe".to_string()),
                ("WebIdentityToken", WEB_IDENTITY_TOKEN.to_string()),
            ],
            without_the_defect: "InvalidIdentityToken",
        },
    ];

    for row in rows {
        let case = row.case;
        let sent = |document: &str| {
            let mut params = row.beside.clone();
            params.push(("Policy", document.to_string()));
            params
        };
        let answer = |params: Vec<(&'static str, String)>| {
            let router = &router;
            async move {
                if row.signed {
                    call(router, LONG_TERM_KEY, row.action, &params).await
                } else {
                    unsigned_call(router, row.action, &params).await
                }
            }
        };

        for (document_case, document) in DOCUMENTS_WITH_NO_ELEMENT {
            let case = format!("{case}: {document_case}");
            let (status, body) = answer(sent(document)).await;
            assert_eq!(
                (status, element(&body, "Code").as_deref()),
                (400, Some(MALFORMED_POLICY_DOCUMENT)),
                "case {case:?}: expected a 400 {MALFORMED_POLICY_DOCUMENT}, got {status} {body}"
            );
            let message = member(&case, &body, "Message");
            assert_eq!(
                message, UNLOCATED_SYNTAX_ERROR,
                "case {case:?}: expected {UNLOCATED_SYNTAX_ERROR:?}, got {message:?}"
            );
            assert!(
                element(&body, "Credentials").is_none(),
                "case {case:?}: a refused mint must vend no credential, got {body}"
            );
        }

        // A document that DOES declare an element is read on: the row is answered by whatever
        // comes after the document, which is a credential for the two entitled callers and the
        // identity material's own refusal for the two federation exchanges.
        let (status, body) = answer(sent(DOCUMENT_WITH_AN_ELEMENT)).await;
        match row.without_the_defect {
            "served" => assert_eq!(
                (status, element(&body, "AccessKeyId").is_some()),
                (200, true),
                "case {case:?}: expected the mint to be served once the document declares an \
                 element, got {status} {body}"
            ),
            expected => assert_eq!(
                (status, element(&body, "Code").as_deref()),
                (400, Some(expected)),
                "case {case:?}: expected a 400 {expected} once the document declares an element, \
                 got {status} {body}"
            ),
        }
    }
}

/// The sentence each `Scope` rule is refused with, as fixed text of its class.
const SCOPE_NEEDS_ORIGIN_IDENTITY: &str =
    "Scope can be specified only when SubjectMode is OriginIdentity.";
const SCOPE_NEEDS_ONE_AUDIENCE: &str =
    "Scope can be specified only when the request names exactly one audience.";
const SCOPE_REPEATS_A_VALUE: &str = "Scope must not repeat a scope value.";

/// One `GetWebIdentityToken` request, and what the rule over the members it carries answers.
struct ScopedRequest {
    case: &'static str,
    /// The `Scope` the request names, or `None` for one that names none.
    scope: Option<&'static str>,
    /// The `SubjectMode` it names, or `None` for one that names none — which asks for the
    /// default, `AWSIdentity`.
    subject_mode: Option<&'static str>,
    audiences: &'static [&'static str],
    /// The status and `<Code>` the request is answered with, and the message where the answer is
    /// a rule about the request.
    expected: (u16, &'static str, Option<&'static str>),
}

/// The rows both legs of the third rule share: the answer to each is a fact about the request's
/// own members, so it does not change with what the account has enabled.
fn scoped_requests() -> Vec<ScopedRequest> {
    vec![
        ScopedRequest {
            case: "a scope with no subject mode named, so the default AWSIdentity",
            scope: Some("read"),
            subject_mode: None,
            audiences: &["https://relying.party.test"],
            expected: (400, VALIDATION_ERROR, Some(SCOPE_NEEDS_ORIGIN_IDENTITY)),
        },
        ScopedRequest {
            case: "a scope beside the AWSIdentity subject mode, named outright",
            scope: Some("read write"),
            subject_mode: Some("AWSIdentity"),
            audiences: &["https://relying.party.test"],
            expected: (400, VALIDATION_ERROR, Some(SCOPE_NEEDS_ORIGIN_IDENTITY)),
        },
        ScopedRequest {
            case: "a scope beside OriginIdentity and two audiences",
            scope: Some("read"),
            subject_mode: Some("OriginIdentity"),
            audiences: &["https://relying.party.test", "https://other.party.test"],
            expected: (400, VALIDATION_ERROR, Some(SCOPE_NEEDS_ONE_AUDIENCE)),
        },
        ScopedRequest {
            case: "a scope repeating one of its values",
            scope: Some("read read"),
            subject_mode: Some("OriginIdentity"),
            audiences: &["https://relying.party.test"],
            expected: (400, VALIDATION_ERROR, Some(SCOPE_REPEATS_A_VALUE)),
        },
    ]
}

/// RULE: the rules over the members a `GetWebIdentityToken` request carries — `Scope` only
/// beside `SubjectMode` `OriginIdentity` and exactly one audience, and no scope value repeated —
/// are decided from those members alone, so the same request earns the same validation error
/// whether the account's outbound web identity federation is off or on.
///
/// The rows span what the rule generalises over: which of the three member rules the request
/// breaks, whether `SubjectMode` is named or left to its default, how many audiences the request
/// names, and how many scope values it carries — each asserted with the feature OFF, where the
/// account has no issuer at all, and again with it ON.
#[tokio::test]
async fn the_rules_over_the_members_a_token_request_carries_are_decided_before_the_feature_state() {
    let (router, _engine) = emulator_with_iam();

    for (leg, enabled) in [("the feature off", false), ("the feature on", true)] {
        if enabled {
            enable_federation(&router).await;
        }
        for row in scoped_requests() {
            let case = format!("{leg}: {}", row.case);
            let (status, body) = call(&router, LONG_TERM_KEY, "GetWebIdentityToken", &params(&row)).await;
            let (expected_status, expected_code, expected_message) = row.expected;
            assert_eq!(
                (status, element(&body, "Code").as_deref()),
                (expected_status, Some(expected_code)),
                "case {case:?}: expected {expected_status} {expected_code}, got {status} {body}"
            );
            if let Some(expected_message) = expected_message {
                let message = member(&case, &body, "Message");
                assert_eq!(
                    message, expected_message,
                    "case {case:?}: expected {expected_message:?}, got {message:?}"
                );
            }
            assert!(
                element(&body, "WebIdentityToken").is_none(),
                "case {case:?}: a refused request must vend no token, got {body}"
            );
        }

        // The control for the leg: the same request WITHOUT a scope reaches the account's
        // feature state, which is what the rows above are decided ahead of.
        let control = ScopedRequest {
            case: "no scope at all",
            scope: None,
            subject_mode: None,
            audiences: &["https://relying.party.test"],
            expected: (0, "", None),
        };
        let (status, body) = call(
            &router,
            LONG_TERM_KEY,
            "GetWebIdentityToken",
            &params(&control),
        )
        .await;
        if enabled {
            assert_eq!(
                (status, element(&body, "WebIdentityToken").is_some()),
                (200, true),
                "case {leg:?}: expected a token for a request naming no scope, got {status} {body}"
            );
        } else {
            assert_eq!(
                (status, element(&body, "Code").as_deref()),
                (403, Some(FEDERATION_DISABLED)),
                "case {leg:?}: expected the feature refusal for a request naming no scope, got \
                 {status} {body}"
            );
        }
    }
}

/// The form parameters one `GetWebIdentityToken` row carries.
fn params(row: &ScopedRequest) -> Vec<(&'static str, String)> {
    let mut params: Vec<(&'static str, String)> = vec![("SigningAlgorithm", "RS256".to_string())];
    for (index, audience) in row.audiences.iter().enumerate() {
        let name: &'static str = match index {
            0 => "Audience.member.1",
            1 => "Audience.member.2",
            _ => unreachable!("no row names more than two audiences"),
        };
        params.push((name, (*audience).to_string()));
    }
    if let Some(scope) = row.scope {
        params.push(("Scope", scope.to_string()));
    }
    if let Some(subject_mode) = row.subject_mode {
        params.push(("SubjectMode", subject_mode.to_string()));
    }
    params
}
