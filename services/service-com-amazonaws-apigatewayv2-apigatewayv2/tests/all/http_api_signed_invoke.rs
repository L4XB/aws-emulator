// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SIGNED half of the `execute-api` HTTP data plane: what a
//! deployed HTTP api stage answers a request that carries a SigV4 credential with, on an
//! emulator that verifies request signatures and on one that verifies none.
//!
//! The RULE under test, over a SET of requests rather than one recorded call: every request
//! addressed to a deployed stage is answered by THE STAGE, from the api's own records —
//! the integration's answer, or the status and sentence the route's own records earn it —
//! and never by a credential gate keyed to another signing name. An invoke is signed under
//! the data plane's own signing name (the `execute-api` service AWS publishes the invoke
//! endpoint and the `execute-api:Invoke` action under), which is not the signing name of
//! this service's control plane, so a gate keyed to the control plane's name would refuse
//! every correctly signed invoke before the stage was reached.
//!
//! What a route whose `AuthorizationType` is `AWS_IAM` admits is part of that answer: its
//! caller is admitted only by a credential the emulator serving the request can VERIFY under
//! this plane's signing name, so on an emulator that verifies signatures a credential it
//! cannot verify earns a `403`: an access key id it holds no secret for, and a credential
//! scoped to another service, are `{"message":"Forbidden"}`, exactly as carrying no credential
//! at all is, while a SIGNATURE that is not the one that credential's secret produces over
//! this request is answered with AWS's signature-mismatch message, which quotes back the
//! canonical request and the string-to-sign the gateway computed
//! ([`SIGNATURE_MISMATCH_SENTENCE`], and the test that reads those two values). On an emulator
//! that verifies none every presented credential is admitted as it stands, and a route "open to
//! everyone" (`NONE`) is reached either way, signed or not.
//!
//! The rows span what the rule generalises over: WHICH credential form the request carries
//! (an `Authorization` header, a session credential with its security token, a presigned
//! URL's query credential, a scope naming another Region, no credential at all), WHICH
//! `AuthorizationType` the route declares (`AWS_IAM` and `NONE`), WHICH path is named (a
//! route of the api and one it holds none for), HOW the request addresses the api (its
//! own endpoint host and the rewritten endpoint a client that resolves that host nowhere
//! uses) — and whether the emulator serving it verifies signatures at all, which every row
//! is sent against both of.
//!
//! Authentication is genuinely ON for the second pass: the control asserts a modelled
//! control-plane operation is refused by the same emulator, which is what makes those rows
//! evidence of anything. That a correctly signed invoke of an `AWS_IAM` route IS admitted by
//! a verifying emulator is pinned, with a real signature, in
//! `core/router/tests/all/apigatewayv2_iam_route_verifies_its_callers_signature.rs`.

use serde_json::{json, Value};
use smithy_server_runtime::{http, EmbeddedEmulator, MultiServiceRouter};

use crate::api_lifecycle::{as_str, call, emulator};
use crate::websocket_handshake_data_plane::{message, send, Answer};

/// The Region the control-plane requests are signed for, and so the Region the api's own
/// endpoint host names. It is [`crate::api_lifecycle::call`]'s own.
const REGION: &str = "eu-west-1";

/// The signing name an invoke of a deployed stage is signed under: the `execute-api`
/// service, which AWS publishes the invoke endpoint and the `execute-api:Invoke` action
/// under. NOT this service's own signing name, which is its control plane's (`apigateway`).
const INVOKE_SIGNING_NAME: &str = "execute-api";

/// The emulator's own endpoint, which a client that resolves the api's endpoint host
/// nowhere sends as the `Host` instead.
const OWN_ENDPOINT: &str = "127.0.0.1:9297";

/// The stage the api is deployed to.
const STAGE: &str = "live";

/// The status and sentence an ADMITTED request earns: its route's integration names a
/// backend this emulator cannot call, so the gateway answers as it does for an integration
/// that produced no response. Asserting it is how a case observes that the request reached
/// the integration at all.
const INTEGRATION_REACHED: u16 = 500;
const INTEGRATION_REACHED_MESSAGE: &str = "Internal Server Error";

/// The status and sentence an `AWS_IAM` route earns a caller it does not admit: one that
/// presented no AWS credential at all, and one whose credential the serving emulator cannot
/// verify.
const FORBIDDEN: u16 = 403;
const FORBIDDEN_MESSAGE: &str = "Forbidden";

/// The sentence AWS refuses a SIGNATURE that is not the one the presented credential's secret
/// produces over the request with, up to the two values it then quotes back.
///
/// `pub(crate)` with the two labels and [`assert_sentence`]: every suite of this crate that
/// drives a forged signature at one of the two `execute-api` planes expects the same answer.
/// It is the tree's one statement of that sentence
/// (`service_common::authentication_refusal`), so a row asserts what AWS words rather than a
/// copy of it.
pub(crate) const SIGNATURE_MISMATCH_SENTENCE: &str =
    service_common::authentication_refusal::SIGNATURE_MISMATCH_MESSAGE;

/// The lines AWS introduces each quoted value with, after that sentence.
pub(crate) const CANONICAL_STRING_LABEL: &str =
    "The Canonical String for this request should have been";
pub(crate) const STRING_TO_SIGN_LABEL: &str = "The String-to-Sign should have been";

/// Assert the `message` an `execute-api` refusal carries is the sentence `expected`.
///
/// For every class but one that is the sentence itself. A SIGNATURE MISMATCH is the one AWS
/// words with values of the request being signed — the canonical request and the string-to-sign
/// the gateway computed, which carry the authority dialled, the instant signed at and the
/// credential scope — so what is asserted there is the FIXED text: the sentence it opens with
/// and the two labels it quotes each value under.
pub(crate) fn assert_sentence(case: &str, stated: &str, expected: &str) {
    if expected == SIGNATURE_MISMATCH_SENTENCE {
        assert!(
            stated.starts_with(SIGNATURE_MISMATCH_SENTENCE)
                && stated.contains(CANONICAL_STRING_LABEL)
                && stated.contains(STRING_TO_SIGN_LABEL),
            "case {case:?}: expected the signature-mismatch message quoting the canonical \
             request and the string-to-sign, got {stated:?}"
        );
        return;
    }
    assert_eq!(
        stated, expected,
        "case {case:?}: expected the sentence {expected:?}, got {stated:?}"
    );
}

/// The status and sentence a request matching no route of the api earns.
const NOT_FOUND: u16 = 404;
const NOT_FOUND_MESSAGE: &str = "Not Found";

/// The code the emulator's own credential gate refuses an unverifiable request with — the
/// answer that must never stand in front of the data plane. It is the gate's, not AWS's:
/// the control below asserts it on a MODELLED operation, which is where it belongs.
const CREDENTIAL_GATE_CODE: &str = "AccessDenied";

/// A value in the shape of a SigV4 signature: 64 lowercase hex characters, as
/// `AWS4-HMAC-SHA256` produces.
const SIGNATURE: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// A value in the shape of a session token, as temporary credentials carry one.
const SESSION_TOKEN: &str = "FwoGZXIvYXdzEBYaDEVNVUxBVE9SU0VTU0lPTg";

/// The `x-amz-date` a header-signed request carries, and the date part of its scope.
const AMZ_DATE: &str = "20261021T000000Z";
const SCOPE_DATE: &str = "20261021";

/// The `Authorization` header a request signed for `region` under the data plane's own
/// signing name carries.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 \
         Credential=AKIDEXAMPLE/{SCOPE_DATE}/{region}/{INVOKE_SIGNING_NAME}/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature={SIGNATURE}"
    )
}

/// The query a presigned URL signed for `region` carries its credential in.
fn presigned_query(region: &str) -> String {
    format!(
        "?X-Amz-Algorithm=AWS4-HMAC-SHA256\
         &X-Amz-Credential=AKIDEXAMPLE%2F{SCOPE_DATE}%2F{region}%2F{INVOKE_SIGNING_NAME}\
         %2Faws4_request\
         &X-Amz-Date={AMZ_DATE}&X-Amz-Expires=300&X-Amz-SignedHeaders=host\
         &X-Amz-Signature={SIGNATURE}"
    )
}

/// What a client needs to address the deployed api.
struct Deployed {
    api_id: String,
    endpoint_host: String,
}

/// Create an HTTP api with a Lambda-backed `AWS_PROXY` integration behind two routes — one
/// `AWS_IAM`, one `NONE` — and an auto-deploying stage.
async fn deploy(emulator: &MultiServiceRouter) -> Deployed {
    let (status, api) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "signed-invoke-api", "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case CreateApi: expected 201, got {status} {api}"
    );
    let api_id = as_str(&api, "apiId");
    let endpoint = as_str(&api, "apiEndpoint");
    let endpoint_host = endpoint
        .split_once("://")
        .map_or(endpoint.as_str(), |(_scheme, host)| host)
        .to_string();

    let (status, integration) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(json!({
            "integrationType": "AWS_PROXY",
            "integrationUri": format!("arn:aws:lambda:{REGION}:000000000000:function:echo"),
            "payloadFormatVersion": "2.0"
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case CreateIntegration: expected 201, got {status} {integration}"
    );
    let integration_id = as_str(&integration, "integrationId");

    for (route_key, authorization_type) in [("GET /signed", "AWS_IAM"), ("GET /open", "NONE")] {
        let (status, route) = call(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/routes"),
            Some(json!({
                "routeKey": route_key,
                "target": format!("integrations/{integration_id}"),
                "authorizationType": authorization_type,
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case CreateRoute({route_key}): expected 201, got {status} {route}"
        );
    }

    let (status, stage) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": STAGE, "autoDeploy": true })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case CreateStage: expected 201, got {status} {stage}"
    );
    assert!(
        stage.get("deploymentId").and_then(Value::as_str).is_some(),
        "case CreateStage: an auto-deploying stage must carry a deployment, got {stage}"
    );

    Deployed {
        api_id,
        endpoint_host,
    }
}

/// Assert the emulator really does verify credentials: a modelled control-plane operation
/// carrying the harness's unsigned credential scope is refused by it, with the status and
/// the code the emulator's credential gate answers — not merely with some non-success a
/// routing failure would also produce.
async fn assert_authenticating(emulator: &MultiServiceRouter) {
    let (status, body) = call(emulator, "GET", "/v2/apis", None).await;
    let code = body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert_eq!(
        (status, code),
        (403, CREDENTIAL_GATE_CODE),
        "case \"the control: request authentication is on\": expected the credential gate's \
         403 {CREDENTIAL_GATE_CODE}, got {status} {body}"
    );
}

/// One invoke of the deployed stage: how it is addressed, what it carries, and the answer
/// the api's own records earn it — on an emulator that verifies no signature, and on one
/// that verifies them.
struct Row<'c> {
    case: &'c str,
    method: &'c str,
    /// The endpoint the request is SENT to: the api's own, or the emulator's own.
    host: String,
    /// The path as a client writes it, with any presigned query.
    path: String,
    headers: &'c [(&'c str, &'c str)],
    /// The status and sentence an emulator that verifies NO signature answers.
    answered: (u16, &'c str),
    /// The status and sentence an emulator that VERIFIES signatures answers, which differs
    /// only where the row presents a credential that emulator cannot verify to a route that
    /// requires one.
    verified: (u16, &'c str),
}

/// Assert one invoke was answered with the status and `{"message": …}` sentence expected.
fn answered(case: &str, answer: &Answer, status: u16, sentence: &str) {
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected {status}, got {}",
        answer.summary()
    );
    assert_sentence(case, &message(answer), sentence);
}

#[tokio::test]
async fn every_signed_invoke_of_a_deployed_http_stage_is_answered_by_the_stage() {
    let mut emulator = emulator();
    let deployed = deploy(&emulator).await;

    let header = authorization(REGION);
    let other_region = authorization("ap-southeast-2");
    let session: &[(&str, &str)] = &[
        ("authorization", header.as_str()),
        ("x-amz-date", AMZ_DATE),
        ("x-amz-security-token", SESSION_TOKEN),
    ];
    let signed: &[(&str, &str)] = &[("authorization", header.as_str()), ("x-amz-date", AMZ_DATE)];
    let signed_elsewhere: &[(&str, &str)] = &[
        ("authorization", other_region.as_str()),
        ("x-amz-date", AMZ_DATE),
    ];
    let unsigned: &[(&str, &str)] = &[];

    let stage_path = format!("/{STAGE}");
    let rewritten = format!("/_aws/execute-api/{}/{STAGE}", deployed.api_id);
    let rows = vec![
        Row {
            case: "an AWS_IAM route, signed in the Authorization header",
            method: "GET",
            host: deployed.endpoint_host.clone(),
            path: format!("{stage_path}/signed"),
            headers: signed,
            answered: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
            verified: (FORBIDDEN, FORBIDDEN_MESSAGE),
        },
        Row {
            case: "an AWS_IAM route, signed with a temporary credential and its session token",
            method: "GET",
            host: deployed.endpoint_host.clone(),
            path: format!("{stage_path}/signed"),
            headers: session,
            answered: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
            verified: (FORBIDDEN, FORBIDDEN_MESSAGE),
        },
        Row {
            case: "an AWS_IAM route, with a credential scope naming another Region",
            method: "GET",
            host: deployed.endpoint_host.clone(),
            path: format!("{stage_path}/signed"),
            headers: signed_elsewhere,
            answered: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
            verified: (FORBIDDEN, FORBIDDEN_MESSAGE),
        },
        Row {
            case: "an AWS_IAM route, reached as a presigned URL carrying its credential in the \
                   query",
            method: "GET",
            host: deployed.endpoint_host.clone(),
            path: format!("{stage_path}/signed{}", presigned_query(REGION)),
            headers: unsigned,
            answered: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
            verified: (FORBIDDEN, FORBIDDEN_MESSAGE),
        },
        Row {
            case: "an AWS_IAM route, signed and addressed at the rewritten endpoint",
            method: "GET",
            host: OWN_ENDPOINT.to_string(),
            path: format!("{rewritten}/signed"),
            headers: signed,
            answered: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
            verified: (FORBIDDEN, FORBIDDEN_MESSAGE),
        },
        Row {
            case: "a route open to everyone, signed anyway",
            method: "GET",
            host: deployed.endpoint_host.clone(),
            path: format!("{stage_path}/open"),
            headers: signed,
            answered: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
            verified: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
        },
        Row {
            case: "a route open to everyone, carrying no credential at all",
            method: "GET",
            host: deployed.endpoint_host.clone(),
            path: format!("{stage_path}/open"),
            headers: unsigned,
            answered: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
            verified: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
        },
        Row {
            case: "an AWS_IAM route reached with no credential at all",
            method: "GET",
            host: deployed.endpoint_host.clone(),
            path: format!("{stage_path}/signed"),
            headers: unsigned,
            answered: (FORBIDDEN, FORBIDDEN_MESSAGE),
            verified: (FORBIDDEN, FORBIDDEN_MESSAGE),
        },
        Row {
            case: "a signed request to a path the api holds no route for",
            method: "GET",
            host: deployed.endpoint_host.clone(),
            path: format!("{stage_path}/absent"),
            headers: signed,
            answered: (NOT_FOUND, NOT_FOUND_MESSAGE),
            verified: (NOT_FOUND, NOT_FOUND_MESSAGE),
        },
        Row {
            case: "a signed request naming a verb no route of the api declares",
            method: "DELETE",
            host: deployed.endpoint_host.clone(),
            path: format!("{stage_path}/open"),
            headers: signed,
            answered: (NOT_FOUND, NOT_FOUND_MESSAGE),
            verified: (NOT_FOUND, NOT_FOUND_MESSAGE),
        },
    ];

    // FIRST PASS: an emulator that verifies no signature at all. Every credential is accepted
    // as presented, so what each row is answered is the api's own records alone.
    for row in &rows {
        let answer = send(&emulator, &row.host, row.method, &row.path, row.headers).await;
        let (status, sentence) = row.answered;
        answered(
            &format!("{} [an emulator verifying no signature]", row.case),
            &answer,
            status,
            sentence,
        );
    }

    // SECOND PASS: the SAME emulator, now verifying request signatures as it does when it is
    // started with request authentication on. Only the rows that present a credential this
    // emulator cannot verify to a route that requires one change.
    emulator.set_request_authentication(true);
    assert_authenticating(&emulator).await;
    for row in &rows {
        let answer = send(&emulator, &row.host, row.method, &row.path, row.headers).await;
        let (status, sentence) = row.verified;
        answered(
            &format!("{} [an emulator verifying signatures]", row.case),
            &answer,
            status,
            sentence,
        );
    }
}

/// RULE: a verifying emulator admits an `AWS_IAM` route's caller on the signature it can
/// VERIFY — the one the credential this emulator published produces over this very request,
/// under the data plane's own signing name — and on nothing else: the same request signed for
/// another signing name is the route's own `403` `{"message":"Forbidden"}`, one altered after
/// it was signed is `403` with AWS's signature-mismatch message, and a route open to everyone
/// is reached either way.
#[tokio::test]
async fn an_aws_iam_route_admits_the_caller_whose_signature_this_emulator_verifies() {
    let mut emulator = emulator();
    let deployed = deploy(&emulator).await;

    // From here on the SAME emulator verifies request signatures, as it does when it is
    // started with request authentication on.
    emulator.set_request_authentication(true);
    assert_authenticating(&emulator).await;
    // A handle onto that emulator, which is what carries the credential it accepts: the one
    // identity an in-process caller can sign as, and the one its own verifier resolves.
    let callback = EmbeddedEmulator::from_router(emulator.clone());

    let stage_path = format!("/{STAGE}");
    // The rows span what the rule generalises over: WHICH signing name the signature is
    // computed under (this plane's own, and this service's control plane), whether the request
    // was ALTERED after it was signed (so the signature is one over another request), and
    // which `AuthorizationType` the route it reaches declares.
    let cases = &[
        SignedRow {
            case: "an AWS_IAM route, signed for this plane's own signing name",
            signing_name: INVOKE_SIGNING_NAME,
            route: "signed",
            altered: false,
            answered: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
        },
        SignedRow {
            case: "an AWS_IAM route, signed for this service's control plane instead",
            signing_name: "apigateway",
            route: "signed",
            altered: false,
            answered: (FORBIDDEN, FORBIDDEN_MESSAGE),
        },
        SignedRow {
            case: "an AWS_IAM route, correctly signed and then altered",
            signing_name: INVOKE_SIGNING_NAME,
            route: "signed",
            altered: true,
            answered: (FORBIDDEN, SIGNATURE_MISMATCH_SENTENCE),
        },
        SignedRow {
            case: "a route open to everyone, signed for this plane's own signing name",
            signing_name: INVOKE_SIGNING_NAME,
            route: "open",
            altered: false,
            answered: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
        },
        SignedRow {
            case: "a route open to everyone, correctly signed and then altered",
            signing_name: INVOKE_SIGNING_NAME,
            route: "open",
            altered: true,
            answered: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
        },
    ];

    for row in cases {
        let (case, signing_name, altered) = (row.case, row.signing_name, row.altered);
        let (status, sentence) = row.answered;
        let path = format!("{stage_path}/{}", row.route);
        let mut request = http::Request::builder()
            .method("GET")
            .uri(format!("https://{}{path}", deployed.endpoint_host))
            .header("host", &deployed.endpoint_host)
            .body(Vec::new())
            .expect("a well-formed request");
        // The signature the emulator's own verifier re-computes, made with the credential that
        // emulator vends through the one signer this tree has for an in-process caller.
        ::service_common::in_process_sigv4::sign_callback_request(
            &mut request,
            signing_name,
            REGION,
            &callback,
        )
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the request must sign: {error}"));
        let signed: Vec<(String, String)> = request
            .headers()
            .iter()
            // `send` carries the `Host` itself, and a field line stated twice is a different
            // canonical request from the one the signature was computed over.
            .filter(|(name, _)| name.as_str() != "host")
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    value.to_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        let headers: Vec<(&str, &str)> = signed
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        // Altering the request AFTER it was signed leaves the signature one over a request
        // nobody sent, which is the other half of "verified": a query parameter the signature
        // does not cover.
        let sent = if altered {
            format!("{path}?altered=1")
        } else {
            path.clone()
        };
        let answer = send(&emulator, &deployed.endpoint_host, "GET", &sent, &headers).await;
        answered(case, &answer, status, sentence);
    }
}

/// One row of the signed table: which signing name the signature is computed under, which
/// route it reaches, whether the request is altered after it was signed, and the answer that
/// earns.
struct SignedRow<'c> {
    case: &'c str,
    signing_name: &'c str,
    route: &'c str,
    altered: bool,
    answered: (u16, &'c str),
}

/// One row of the mismatch table: how the request was altered after it was signed, and what the
/// canonical request the refusal quotes back has to state about the request that arrived.
struct MismatchRow<'c> {
    case: &'c str,
    /// The query the request is SENT with, which its signature does not cover.
    sent_query: &'c str,
    /// A header SIGNED with one value and SENT with another: `(name, signed, sent)`.
    rewritten_header: Option<(&'c str, &'c str, &'c str)>,
    /// What the quoted canonical request has to state, beside the verb and the path.
    stated: &'c [&'c str],
}

/// The value the refusal quotes under `label`: the text between the single quotes after it.
fn quoted(stated: &str, label: &str) -> String {
    let after = stated
        .split_once(label)
        .map_or("", |(_before, rest)| rest)
        .trim_start();
    let opened = after.strip_prefix('\'').unwrap_or(after);
    opened
        .split_once('\'')
        .map_or(opened, |(value, _rest)| value)
        .to_string()
}

/// RULE: a request to an `AWS_IAM` route whose SigV4 signature does not verify is refused `403`
/// with AWS's signature-mismatch message: the fixed sentence, then \u2014 each under its own label
/// \u2014 the canonical request and the string-to-sign THIS gateway computed from the request as it
/// ARRIVED (its verb, its path, its canonical query string, the headers its own `SignedHeaders`
/// element declares, and the credential scope and instant that element names). Those are the
/// two values a signing client diffs against its own to find which part of the request its
/// signer read differently, so they state the request that was sent rather than the one the
/// signature covered.
#[tokio::test]
async fn a_signature_that_does_not_verify_is_refused_with_the_canonical_request_it_computed() {
    let mut emulator = emulator();
    let deployed = deploy(&emulator).await;
    emulator.set_request_authentication(true);
    assert_authenticating(&emulator).await;
    let callback = EmbeddedEmulator::from_router(emulator.clone());
    let path = format!("/{STAGE}/signed");

    // The rows span HOW a correctly signed request can arrive altered — a query parameter the
    // signature does not cover, two of them (which the canonical query string states in its
    // own order, by name), and a signed header whose value was rewritten on the way — because
    // what the rule generalises over is which part of the request the two quoted values state.
    let rows: &[MismatchRow<'_>] = &[
        MismatchRow {
            case: "a query parameter added after signing",
            sent_query: "?altered=1",
            rewritten_header: None,
            stated: &["altered=1"],
        },
        MismatchRow {
            case: "two query parameters added after signing",
            sent_query: "?second=b&first=a",
            rewritten_header: None,
            stated: &["first=a&second=b"],
        },
        MismatchRow {
            case: "a signed header rewritten after signing",
            sent_query: "",
            rewritten_header: Some(("x-amz-meta-case", "signed", "rewritten")),
            stated: &["x-amz-meta-case:rewritten"],
        },
    ];

    for row in rows {
        let case = row.case;
        let mut builder = http::Request::builder()
            .method("GET")
            .uri(format!("https://{}{path}", deployed.endpoint_host))
            .header("host", &deployed.endpoint_host);
        if let Some((name, signed, _sent)) = row.rewritten_header {
            builder = builder.header(name, signed);
        }
        let mut request = builder
            .body(Vec::new())
            .expect("a well-formed request");
        ::service_common::in_process_sigv4::sign_callback_request(
            &mut request,
            INVOKE_SIGNING_NAME,
            REGION,
            &callback,
        )
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the request must sign: {error}"));
        let signed: Vec<(String, String)> = request
            .headers()
            .iter()
            // `send` carries the `Host` itself, and a field line stated twice is a different
            // canonical request from the one the signature was computed over.
            .filter(|(name, _)| name.as_str() != "host")
            .map(|(name, value)| {
                let value = match row.rewritten_header {
                    Some((rewritten, _signed, sent)) if name.as_str() == rewritten => {
                        sent.to_string()
                    }
                    _ => value.to_str().unwrap_or_default().to_string(),
                };
                (name.as_str().to_string(), value)
            })
            .collect();
        let headers: Vec<(&str, &str)> = signed
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let sent = format!("{path}{}", row.sent_query);
        let answer = send(&emulator, &deployed.endpoint_host, "GET", &sent, &headers).await;
        assert_eq!(
            answer.status,
            FORBIDDEN,
            "case {case:?}: expected {FORBIDDEN}, got {}",
            answer.summary()
        );
        let stated = message(&answer);
        assert_sentence(case, &stated, SIGNATURE_MISMATCH_SENTENCE);
        let canonical = quoted(&stated, CANONICAL_STRING_LABEL);
        assert!(
            canonical.starts_with("GET\n"),
            "case {case:?}: expected the canonical request to open with the verb sent, got \
             {canonical:?}"
        );
        assert!(
            canonical.contains(&path),
            "case {case:?}: expected the canonical request to state the path addressed \
             ({path:?}), got {canonical:?}"
        );
        for expected in row.stated {
            assert!(
                canonical.contains(expected),
                "case {case:?}: expected the canonical request to state {expected:?}, got \
                 {canonical:?}"
            );
        }
        let string_to_sign = quoted(&stated, STRING_TO_SIGN_LABEL);
        let scope = format!("/{REGION}/{INVOKE_SIGNING_NAME}/aws4_request");
        assert!(
            string_to_sign.starts_with("AWS4-HMAC-SHA256\n") && string_to_sign.contains(&scope),
            "case {case:?}: expected the string-to-sign to state the algorithm and the \
             credential scope {scope:?}, got {string_to_sign:?}"
        );
    }
}
