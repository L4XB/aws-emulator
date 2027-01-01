// SPDX-License-Identifier: CC0-1.0

//! How this service STATES the refusals of a session lookup and of a value outside a
//! modelled constraint, driven as restJson1 requests through the same `MultiServiceRouter`
//! the production emulator mounts.
//!
//! Three rules are under test, each over a SET of inputs rather than over one request:
//!
//! * a lookup that resolves no session is refused with the sentence AWS words for that
//!   operation's own error class, naming the member the session was addressed by, and the
//!   404 body carries only the members AWS sends — no OAuth 2.0 `error` member;
//! * a per-session failure of the partial-failure batch names its error class by the
//!   exception NAME, not by the OAuth 2.0 enum value a top-level refusal's `error` member
//!   carries;
//! * a constraint clause quotes the value the request carried, IN FULL, and publishes a
//!   `@pattern` as the expression a value has to satisfy — unanchored, and with an
//!   identity ARN's partition stated over the partitions one can name.
//!
//! A session enters the store only through a grant ([`crate::state::sessions`]), so every
//! case that needs one opens it through this service's own `/v1/token` endpoint and reads
//! the ARN off the `signin_session` claim introspection reports — no case names a session
//! this emulator would not have minted.

use std::sync::Arc;

use ::bytes::Bytes;
use ::serde_json::{json, Value};
use ::smithy_server_runtime::MultiServiceRouter;

use crate::service::EmulatedService;

/// A SigV4 credential scope naming this service — what routes a request to signin. The
/// signature is never checked: the router below runs with request authentication off.
const SIGNED_FOR_SIGNIN: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/signin/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The region that credential scope names, and the one every ARN minted while serving a
/// request of this suite carries.
const REGION: &str = "us-east-1";

/// The account id the emulator answers for.
const EMULATOR_ACCOUNT: &str = "000000000000";

/// `CreateBearerToken`'s only grant type: `ClientCredentialsGrantType` is modelled
/// `^client_credentials$`.
const CLIENT_CREDENTIALS: &str = "client_credentials";

/// The expression this service publishes for an identity ARN, which is the one the model's
/// own `ExcludedPrincipal` declares, plus the account-wide wildcard branch
/// `PrincipalArnFilter` adds (`smithy_query(query="shape",
/// shape="PrincipalArnFilter,ExcludedPrincipal")`). Spelled out here rather than imported,
/// so a wrong rendering in `src` fails this test.
const PUBLISHED_PRINCIPAL_ARN_FILTER: &str = "arn:aws(-[a-z]+)*:((iam::[0-9]{12}:role/[a-zA-Z0-9_+=,.@-]{1,64})|(iam::[0-9]{12}:user/[a-zA-Z0-9_+=,.@-]{1,64})|(sts::[0-9]{12}:federated-user/[a-zA-Z0-9_+=,.@-]{2,193})|(iam::[0-9]{12}:root)|(iam::[0-9]{12}:[*]))";

/// `SessionArn`'s `@length` maximum (`smithy_query(query="shape",shape="SessionArn")`).
const SESSION_ARN_MAX: usize = 256;

/// `PrincipalArnFilter`'s `@length` minimum
/// (`smithy_query(query="shape",shape="PrincipalArnFilter")`).
const PRINCIPAL_ARN_MIN: usize = 20;

/// `RevocationReason`'s `@length` maximum
/// (`smithy_query(query="shape",shape="RevocationReason")`).
const REVOCATION_REASON_MAX: usize = 256;

/// `NextToken`'s `@length` maximum (`smithy_query(query="shape",shape="NextToken")`).
const PAGE_TOKEN_MAX: usize = 2048;

/// What the emulator answered: the status and the body parsed as JSON.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        let code = self.body["__type"].as_str().unwrap_or_default();
        code.rsplit('#').next().unwrap_or_default()
    }

    /// The `message` of an error payload, or the empty string.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    /// A member of the body as a string, or the empty string when it carries none.
    fn string(&self, member: &str) -> &str {
        self.body[member].as_str().unwrap_or_default()
    }
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::new(::engine::InMemoryEngine::new())));
    router
}

/// `POST uri` with `body`, signed for this service, and the answer it earned.
async fn post(router: &MultiServiceRouter, uri: &str, body: Value) -> Answer {
    let request = ::http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", "signin.us-east-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_SIGNIN)
        .header("content-type", "application/json")
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        ::serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "POST {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// Open one sign-in session through this service's own bearer-token grant and answer the
/// ARN of the session it opened, read off the `signin_session` claim introspection reports.
async fn opened_session(router: &MultiServiceRouter, resource: &str) -> String {
    let created = post(
        router,
        "/v1/token?x-amz-token-request-type=bearer",
        json!({"grant_type": CLIENT_CREDENTIALS, "resource": resource}),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the precondition: the bearer-token grant must be served, got {} with {:?}",
        created.status, created.body
    );
    // `CreateBearerTokenResponse$accessToken` is `@jsonName("access_token")`, the RFC 6749
    // §5.1 spelling the endpoint answers in.
    let token = created.string("access_token").to_string();
    let claims = post(
        router,
        "/v1/introspect?x-amz-client-auth-method=iam",
        json!({"token": token}),
    )
    .await;
    let session = claims.string("signin_session").to_string();
    assert!(
        !session.is_empty(),
        "the precondition: a minted token must name the session it is bound to, got {:?}",
        claims.body
    );
    session
}

/// A well-formed session ARN of this emulator's own shape that names no session: the form
/// `state::sessions` mints, with `session_id` supplied by the caller.
fn session_arn(session_id: &str) -> String {
    format!("arn:aws:signin:{REGION}:{EMULATOR_ACCOUNT}:session/{session_id}")
}

/// Every operation this service models, by the routing key the protocol resolves for it
/// (`smithy_query(query="digest")`).
const MODELLED_OPERATIONS: &[&str] = &[
    "BatchRevokeSessions",
    "CreateBearerToken",
    "CreateOAuth2Token",
    "CreateOAuth2TokenWithIAM",
    "CreateOAuth2TokenWithTokenExchange",
    "DeleteConsoleAuthorizationConfiguration",
    "DeleteResourcePermissionStatement",
    "GetConsoleAuthorizationConfiguration",
    "GetResourcePolicy",
    "GetSession",
    "IntrospectOAuth2TokenWithIAM",
    "ListResourcePermissionStatements",
    "ListSessions",
    "PutConsoleAuthorizationConfiguration",
    "PutResourcePermissionStatement",
    "RevokeOAuth2TokenWithIAM",
];

/// RULE: every operation this service models is served behind the layer that quotes a
/// clause's value as the request carried it — an operation left out of the table keeps the
/// framework's elision, which is the defect that layer removes, so the list is not left to
/// review.
#[test]
fn every_modelled_operation_is_served_behind_the_quoting_layer() {
    let service = EmulatedService::new(Arc::new(::engine::InMemoryEngine::new()));
    for operation in MODELLED_OPERATIONS {
        assert!(
            service.operations.get(operation).is_some(),
            "case {operation:?}: every modelled operation must be served behind the quoting \
             layer, and this one is not in the table"
        );
    }
}

/// RULE: wrapping an operation leaves the signing requirement exactly as the model states
/// it — the wrappers answer the schemes of the operation behind them, whatever they are, so
/// the anonymous `/v1/token` form stays anonymous and every signed operation stays signed.
#[test]
fn wrapping_an_operation_declares_the_operations_own_schemes() {
    use ::smithy_server_runtime::ErasedOperation;

    let engine = Arc::new(::engine::InMemoryEngine::new());
    let service = EmulatedService::new(Arc::clone(&engine));
    /// One row: the operation's own declared schemes beside the wrapped table entry's.
    macro_rules! rows {
        ($($module:ident :: $operation:ident),+ $(,)?) => {
            [$((
                <crate::ops::$module::$operation<::engine::InMemoryEngine>
                    as ::smithy_server_runtime::Operation>::NAME,
                crate::ops::$module::$operation::new(Arc::clone(&engine)).auth_schemes(),
            )),+]
        };
    }
    for (operation, modelled) in rows!(
        create_o_auth2_token::CreateOAuth2Token,
        create_o_auth2_token_with_iam::CreateOAuth2TokenWithIAM,
        create_bearer_token::CreateBearerToken,
        get_session::GetSession,
        batch_revoke_sessions::BatchRevokeSessions,
    ) {
        let served = service
            .operations
            .get(operation)
            .unwrap_or_else(|| panic!("case {operation:?}: the table must serve it"))
            .auth_schemes();
        assert_eq!(
            served, modelled,
            "case {operation:?}: expected the wrapped operation to declare the modelled \
             schemes {modelled:?}, got {served:?}"
        );
    }
}

/// RULE: a `sessionArn` that resolves to no session this caller has is refused 404 with the
/// sentence `GetSession` states for a session that does not answer, and the body carries
/// `message` alone — no OAuth 2.0 `error` member, which a top-level refusal of another
/// resource class of this service does carry.
///
/// The rows span the ways a well-formed ARN can resolve to nothing: an id no grant opened,
/// an ARN of another Region, one of another account, one whose resource segment names a
/// different resource, and a session of the caller's own read under a `principalArn` filter
/// that names another identity — which the model says "is reported as not found".
#[tokio::test]
async fn a_session_that_does_not_answer_is_refused_with_the_operations_own_sentence() {
    let router = emulator();
    let own = opened_session(&router, "ecr.amazonaws.com").await;

    let cases: Vec<(&str, Value)> = vec![
        (
            "an id no grant opened",
            json!({"sessionArn": session_arn("00000000-0000-4000-8000-000000000000")}),
        ),
        (
            "an id of another shape entirely",
            json!({"sessionArn": session_arn("not-a-minted-id")}),
        ),
        (
            "an ARN of another Region",
            json!({"sessionArn": format!(
                "arn:aws:signin:eu-west-1:{EMULATOR_ACCOUNT}:session/11111111-1111-4111-8111-111111111111"
            )}),
        ),
        (
            "an ARN of another account",
            json!({"sessionArn": format!(
                "arn:aws:signin:{REGION}:210987654321:session/11111111-1111-4111-8111-111111111111"
            )}),
        ),
        (
            "an ARN naming another resource of this service",
            json!({"sessionArn": format!("arn:aws:signin:{REGION}:{EMULATOR_ACCOUNT}:token/abc")}),
        ),
        (
            "the caller's own session under a filter naming another identity",
            json!({
                "sessionArn": own.clone(),
                "principalArn": format!("arn:aws:iam::{EMULATOR_ACCOUNT}:user/someone-else"),
            }),
        ),
    ];

    for (case, request) in cases {
        let answer = post(&router, "/get-session", request).await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.message()),
            (
                404,
                "ResourceNotFoundException",
                crate::state::ACTIVE_SESSION_NOT_FOUND_MESSAGE
            ),
            "case {case:?}: expected the 404 this lookup states, got {} with {:?}",
            answer.status,
            answer.body
        );
        assert!(
            answer.body.get("error").is_none(),
            "case {case:?}: the 404 carries no error member, got {:?}",
            answer.body
        );
    }

    // And the session the filtered read could not see is still there, under no filter at
    // all: the refusal reports what the caller may see, it does not remove anything.
    let read = post(&router, "/get-session", json!({"sessionArn": own.clone()})).await;
    assert_eq!(
        (read.status, read.string("sessionArn")),
        (200, own.as_str()),
        "the caller's own session must still be served, got {} with {:?}",
        read.status,
        read.body
    );
}

/// One row of [`a_batch_reports_a_session_it_could_not_revoke_by_the_exception_name`]: the
/// case, the ARNs the request names, the ARNs that must be revoked, and the ARNs that must
/// be reported as per-session failures.
type BatchCase = (&'static str, Vec<String>, Vec<String>, Vec<String>);

/// RULE: `BatchRevokeSessions` reports a session it could not revoke as an `errors` entry
/// whose `code` is the exception NAME of the class it failed under and whose `message` is
/// that class's own sentence, with `sessionArn` the one part taken from the request — and
/// the two lists together name every ARN the request carried, each exactly once, in order.
///
/// The rows span the sizes `sessionArns` admits (`@length(min: 1, max: 5)`) and where a
/// failing entry sits: alone, first, last, between two that succeed, and a whole batch of
/// them.
#[tokio::test]
async fn a_batch_reports_a_session_it_could_not_revoke_by_the_exception_name() {
    let router = emulator();
    let mut opened = Vec::new();
    for resource in ["ecr.amazonaws.com", "glue.amazonaws.com", "a"] {
        opened.push(opened_session(&router, resource).await);
    }
    let unknown: Vec<String> = ["a", "b", "c", "d", "e"]
        .iter()
        .map(|tag| session_arn(&format!("{}1111-1111-4111-8111-111111111111", tag.repeat(8))))
        .collect();

    // (case, the ARNs the request names, the ARNs that must be revoked, the ARNs that must
    // be reported as failures)
    let cases: Vec<BatchCase> = vec![
        (
            "one entry, which names no session",
            vec![unknown[0].clone()],
            Vec::new(),
            vec![unknown[0].clone()],
        ),
        (
            "the failing entry first",
            vec![unknown[1].clone(), opened[0].clone()],
            vec![opened[0].clone()],
            vec![unknown[1].clone()],
        ),
        (
            "the failing entry last",
            vec![opened[1].clone(), unknown[2].clone()],
            vec![opened[1].clone()],
            vec![unknown[2].clone()],
        ),
        (
            "a failing entry between two that succeed",
            vec![opened[0].clone(), unknown[3].clone(), opened[2].clone()],
            vec![opened[0].clone(), opened[2].clone()],
            vec![unknown[3].clone()],
        ),
        (
            "five entries, none of which names a session",
            unknown.clone(),
            Vec::new(),
            unknown.clone(),
        ),
    ];

    for (case, named, revoked, failed) in cases {
        let answer = post(
            &router,
            "/batch-revoke-sessions",
            json!({"sessionArns": named}),
        )
        .await;
        let expected_revoked: Vec<Value> = revoked
            .iter()
            .map(|session_arn| json!({"sessionArn": session_arn}))
            .collect();
        let expected_errors: Vec<Value> = failed
            .iter()
            .map(|session_arn| {
                json!({
                    "sessionArn": session_arn,
                    "code": "ResourceNotFoundException",
                    "message": crate::state::SESSION_NOT_FOUND_MESSAGE,
                })
            })
            .collect();
        assert_eq!(
            (
                answer.status,
                &answer.body["revokedSessions"],
                &answer.body["errors"]
            ),
            (
                200,
                &Value::Array(expected_revoked),
                &Value::Array(expected_errors)
            ),
            "case {case:?}: expected every named ARN reported once, got {} with {:?}",
            answer.status,
            answer.body
        );
    }
}

/// One row of [`a_constraint_clause_quotes_the_submitted_value_and_the_published_pattern`]:
/// the case, the route, the request, the member the clause is stated at, and the
/// requirement(s) it must state, in order.
struct ClauseCase {
    case: &'static str,
    route: &'static str,
    request: Value,
    /// The value the clause must quote — the one the request carried, whole.
    quoted: String,
    member: &'static str,
    requirements: Vec<String>,
}

/// The AWS constraint envelope over `clauses`: `1 validation error detected: <clause>` for
/// one, `N validation errors detected: <clause>; <clause>` for more.
fn envelope(clauses: &[String]) -> String {
    match clauses {
        [one] => format!("1 validation error detected: {one}"),
        many => format!(
            "{} validation errors detected: {}",
            many.len(),
            many.join("; ")
        ),
    }
}

/// RULE: a constraint clause quotes the value the request carried, in full and exactly as
/// submitted, and states the requirement the value broke — a `@pattern` as the expression
/// this service publishes, which for an identity ARN names the partition over the
/// partitions one can have.
///
/// The rows span what the rule generalises over: which member, which constraint class
/// (`@length` minimum, `@length` maximum, `@pattern`), how far past the echo ceiling the
/// framework's own walk elides at (256 bytes) the value is, how many clauses one member
/// earns, and which operation carried it.
#[tokio::test]
async fn a_constraint_clause_quotes_the_submitted_value_and_the_published_pattern() {
    let pattern_clause = format!(
        "Member must satisfy regular expression pattern: {PUBLISHED_PRINCIPAL_ARN_FILTER}"
    );
    let under_minimum =
        format!("Member must have length greater than or equal to {PRINCIPAL_ARN_MIN}");
    // A value one byte past `SessionArn`'s maximum, and one far past it: both are past the
    // ceiling the framework's validating walk elides an echoed value at, so both are where
    // the elision would show. A third sits exactly AT the maximum, which is inside it.
    let prefix = session_arn("");
    let one_past = format!(
        "{prefix}{}",
        "x".repeat(SESSION_ARN_MAX + 1 - prefix.len())
    );
    let far_past = "y".repeat(4 * SESSION_ARN_MAX);
    let at_the_maximum = format!("{prefix}{}", "z".repeat(SESSION_ARN_MAX - prefix.len()));
    let over_long_reason = "r".repeat(REVOCATION_REASON_MAX + 1);
    let over_long_token = "t".repeat(PAGE_TOKEN_MAX + 1);
    // Under the minimum AND outside the pattern: two clauses about one member, in the order
    // the validating walk checks the constraints.
    let short_principal = "arn:aws:iam::123456".to_string();
    assert_eq!(
        (one_past.len(), at_the_maximum.len()),
        (SESSION_ARN_MAX + 1, SESSION_ARN_MAX),
        "the rows must straddle SessionArn's maximum"
    );

    let cases = vec![
        ClauseCase {
            case: "a sessionArn one byte past its maximum",
            route: "/get-session",
            request: json!({"sessionArn": one_past}),
            quoted: one_past.clone(),
            member: "sessionArn",
            requirements: vec![format!(
                "Member must have length less than or equal to {SESSION_ARN_MAX}"
            )],
        },
        ClauseCase {
            case: "a sessionArn far past its maximum",
            route: "/get-session",
            request: json!({"sessionArn": far_past}),
            quoted: far_past.clone(),
            member: "sessionArn",
            requirements: vec![format!(
                "Member must have length less than or equal to {SESSION_ARN_MAX}"
            )],
        },
        ClauseCase {
            case: "a principalArn under its minimum and outside its pattern",
            route: "/batch-revoke-sessions",
            request: json!({"sessionArns": [session_arn("x")], "principalArn": short_principal}),
            quoted: short_principal.clone(),
            member: "principalArn",
            requirements: vec![under_minimum.clone(), pattern_clause.clone()],
        },
        ClauseCase {
            case: "a principalArn long enough but outside its pattern",
            route: "/batch-revoke-sessions",
            request: json!({
                "sessionArns": [session_arn("x")],
                "principalArn": format!("arn:aws:iam::{EMULATOR_ACCOUNT}:group/Admins"),
            }),
            quoted: format!("arn:aws:iam::{EMULATOR_ACCOUNT}:group/Admins"),
            member: "principalArn",
            requirements: vec![pattern_clause.clone()],
        },
        ClauseCase {
            case: "the same principalArn rule on the lookup",
            route: "/get-session",
            request: json!({
                "sessionArn": session_arn("x"),
                "principalArn": "arn:aws:iam::12345:user/short-account",
            }),
            quoted: "arn:aws:iam::12345:user/short-account".to_string(),
            member: "principalArn",
            requirements: vec![pattern_clause.clone()],
        },
        ClauseCase {
            case: "the same principalArn rule on the listing",
            route: "/list-sessions",
            request: json!({"principalArn": short_principal}),
            quoted: short_principal.clone(),
            member: "principalArn",
            requirements: vec![under_minimum.clone(), pattern_clause.clone()],
        },
        ClauseCase {
            case: "a revocation reason one byte past its maximum",
            route: "/batch-revoke-sessions",
            request: json!({"sessionArns": [session_arn("x")], "reason": over_long_reason}),
            quoted: over_long_reason.clone(),
            member: "reason",
            requirements: vec![format!(
                "Member must have length less than or equal to {REVOCATION_REASON_MAX}"
            )],
        },
        ClauseCase {
            case: "a continuation token one byte past its maximum",
            route: "/list-sessions",
            request: json!({"nextToken": over_long_token}),
            quoted: over_long_token.clone(),
            member: "nextToken",
            requirements: vec![format!(
                "Member must have length less than or equal to {PAGE_TOKEN_MAX}"
            )],
        },
    ];

    let router = emulator();
    for ClauseCase {
        case,
        route,
        request,
        quoted,
        member,
        requirements,
    } in cases
    {
        let answer = post(&router, route, request).await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {} with {:?}",
            answer.status,
            answer.body
        );
        let clauses: Vec<String> = requirements
            .iter()
            .map(|requirement| {
                format!(
                    "Value '{quoted}' at '{member}' failed to satisfy constraint: {requirement}"
                )
            })
            .collect();
        let expected = envelope(&clauses);
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
    }

    // A value AT the bound is inside it: the same member at its maximum reaches the
    // handler, which answers for the session it names rather than refusing the value.
    let admitted = post(
        &router,
        "/get-session",
        json!({"sessionArn": at_the_maximum}),
    )
    .await;
    assert_eq!(
        (admitted.status, admitted.error_code()),
        (404, "ResourceNotFoundException"),
        "a sessionArn at its maximum is admitted and looked up, got {} with {:?}",
        admitted.status,
        admitted.body
    );
}
