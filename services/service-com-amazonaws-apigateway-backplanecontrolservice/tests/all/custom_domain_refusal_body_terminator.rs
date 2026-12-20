// SPDX-License-Identifier: CC0-1.0

//! The BYTES a refusal carries on a REST CUSTOM DOMAIN NAME's own address, and how they
//! compare with the bytes the same refusal carries on the api's own `execute-api` endpoint.
//!
//! THE RULE UNDER TEST, one level above any one record:
//!
//! > A refusal body the endpoint rendered ITSELF — the document a gateway RESPONSE TYPE's own
//! > default template produces for the class — is sent as that document terminated by exactly
//! > one LF, and the `Content-Length` the answer announces counts that byte. WHICH HOST the
//! > request arrived on is no part of it: a request to a custom domain name of the account is
//! > answered the same bytes, the same status and the same exception class as the same
//! > refusal on the api's own `execute-api` endpoint, whether the refusal was taken by the
//! > data plane behind the record's base path mappings or by the record's own front door
//! > turning the request away. An answer a METHOD served is the integration's own and carries
//! > no terminator of this endpoint's.
//!
//! Why it matters: a client that compares a refusal body byte for byte, hashes it, or reads
//! `Content-Length` (or the stage's own `$context.responseLength`) sees one byte fewer than
//! AWS serves for every terminator dropped — and a renderer per host would answer two
//! different lengths for one refusal, so the host a client happened to use would decide
//! whether its fixture matched.
//!
//! The rows span what the rule generalises over: the HOST the request arrived on (the record's
//! own name, the `host:port` it published for a DNS record to target, a host no record of the
//! account is reached at, and the api's own `execute-api` endpoint), WHICH mapping answered
//! the path (the `(none)` mapping that answers every path no base path claims, and a named
//! base path), the refusal CLASS (the `MISSING_AUTHENTICATION_TOKEN` body the data plane
//! answers a path the deployment holds no method for, and the `Forbidden` body the front door
//! turns a request reaching no api of the account away with), and — as the control — the
//! answer of the method that IS served.
//!
//! Nothing is staged in a store: the api, its method, its integration, its deployment, the
//! domain name and both mappings are created through this service's own API, and the client
//! dials the address the record published in this process.

use crate::custom_domain_arrival::{
    body_of, deployed_api, exchange, fronted_by, plain_get, RESOURCE, STAGE, STAGE_BODY,
};
use crate::execute_api_data_plane::invoke;
use crate::rest_api_lifecycle::Gateway;

/// The custom domain name the api is fronted by, and a name no record of the account is
/// reached at — which is what the front door's own refusal is read on.
const DOMAIN_NAME: &str = "terminator.frontdoor.example.com";
const UNFRONTED_NAME: &str = "elsewhere.frontdoor.example.com";

/// The base paths the record maps to the deployed stage: a named one, and the spelling that
/// answers every path no base path claims ("specify '(none)' if you do not want callers to
/// specify any base path name after the domain name", `BasePathMapping$basePath`).
const BASE_PATH: &str = "shop";
const UNCLAIMED_BASE_PATH: &str = "(none)";

/// What the endpoint sends after a body it rendered itself: one LF, and nothing else.
const TERMINATOR: &str = "\n";

/// The status every refusal of this suite is answered under, and the documents and exception
/// classes the two classes carry.
///
/// Recorded behaviour of the `execute-api` data plane, which no Smithy model describes: the
/// model carries the gateway-response surface only (`smithy_query(query="shape",
/// shape="com.amazonaws.apigateway#GatewayResponseType")` lists `MISSING_AUTHENTICATION_TOKEN`
/// and `ACCESS_DENIED` among its values, and `PutGatewayResponse$statusCode` is constrained
/// `^[1-5]\d\d$`) and nothing of any body.
const REFUSED_STATUS: u16 = 403;
const MISSING_TOKEN_DOCUMENT: &str = "{\"message\":\"Missing Authentication Token\"}";
const MISSING_TOKEN_CLASS: &str = "MissingAuthenticationTokenException";
const FORBIDDEN_DOCUMENT: &str = "{\"message\":\"Forbidden\"}";
const FORBIDDEN_CLASS: &str = "ForbiddenException";

/// The header a client classifies an answer of this endpoint by.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// Which host a row states on the connection it opens to the published address.
#[derive(Debug, Clone, Copy)]
enum Stated {
    /// The record's own domain name.
    TheDomainName,
    /// The `host:port` the record published for a caller's DNS record to target.
    ThePublishedAddress,
    /// A host no custom domain name of the account is reached at, which reaches no api at all.
    AHostNoRecordIsReachedAt,
}

/// One request this suite sends to the published address.
struct Row {
    case: &'static str,
    stated: Stated,
    /// The path asked for under the host.
    path: &'static str,
    /// The document the answer is owed, which the endpoint terminates.
    document: &'static str,
    /// The exception class it names.
    class: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a path the mapped stage holds no method for, under the (none) mapping",
        stated: Stated::TheDomainName,
        path: "/nowhere",
        document: MISSING_TOKEN_DOCUMENT,
        class: MISSING_TOKEN_CLASS,
    },
    Row {
        case: "that same path addressed by the address the record published",
        stated: Stated::ThePublishedAddress,
        path: "/nowhere",
        document: MISSING_TOKEN_DOCUMENT,
        class: MISSING_TOKEN_CLASS,
    },
    Row {
        case: "a path the mapped stage holds no method for, under the named base path",
        stated: Stated::TheDomainName,
        path: "/shop/nowhere",
        document: MISSING_TOKEN_DOCUMENT,
        class: MISSING_TOKEN_CLASS,
    },
    Row {
        case: "a deeper unmatched path carrying a query string",
        stated: Stated::ThePublishedAddress,
        path: "/shop/nowhere/deeper?page=2",
        document: MISSING_TOKEN_DOCUMENT,
        class: MISSING_TOKEN_CLASS,
    },
    Row {
        case: "a host no custom domain name of the account is reached at",
        stated: Stated::AHostNoRecordIsReachedAt,
        path: "/nowhere",
        document: FORBIDDEN_DOCUMENT,
        class: FORBIDDEN_CLASS,
    },
    Row {
        case: "the served method's own path, reached at a host no record answers",
        stated: Stated::AHostNoRecordIsReachedAt,
        path: "/pets",
        document: FORBIDDEN_DOCUMENT,
        class: FORBIDDEN_CLASS,
    },
];

/// RULE: every refusal a request on a custom domain name earns carries the rendered document
/// terminated by exactly one LF, under the length the answer announces and beside the
/// exception class of its own gateway response — and those are the same bytes the api's own
/// `execute-api` endpoint answers the same refusal with, while the method that IS served
/// answers the integration's own body with nothing appended to it.
#[tokio::test]
async fn a_refusal_on_a_custom_domain_name_is_terminated_by_one_line_feed() {
    let gateway = Gateway::new();
    let api = deployed_api(&gateway, "custom-domain-refusal-terminator", false).await;
    let published = fronted_by(
        &gateway,
        DOMAIN_NAME,
        &api,
        &[UNCLAIMED_BASE_PATH, BASE_PATH],
    )
    .await;

    for row in ROWS {
        let host = match row.stated {
            Stated::TheDomainName => DOMAIN_NAME.to_string(),
            Stated::ThePublishedAddress => published.clone(),
            Stated::AHostNoRecordIsReachedAt => UNFRONTED_NAME.to_string(),
        };
        let answer = exchange(row.case, &published, &plain_get(&host, row.path)).await;
        assert_refused(row.case, &answer, row.document, row.class);
    }

    // The control: the method the stage DOES serve answers the integration's own document, so
    // the terminator above is the refusal renderer's and not a byte appended to every answer.
    let served_path = format!("/{RESOURCE}");
    let served = exchange(
        "the method the mapped stage serves",
        &published,
        &plain_get(DOMAIN_NAME, &served_path),
    )
    .await;
    assert!(
        served.starts_with("HTTP/1.1 200"),
        "case {:?}: expected the mapped stage's own 200, got {served:?}",
        "the method the mapped stage serves"
    );
    assert_eq!(
        body_of(&served),
        STAGE_BODY,
        "case {:?}: expected the integration's own body {STAGE_BODY:?} as it wrote it, got {:?}",
        "the method the mapped stage serves",
        body_of(&served)
    );

    // And the SAME refusal on the api's own `execute-api` endpoint: one renderer answers both
    // hosts, so the bytes and the announced length are the ones every row above read.
    let case = "the same route miss on the api's own execute-api endpoint";
    let terminated = format!("{MISSING_TOKEN_DOCUMENT}{TERMINATOR}");
    let on_the_api = invoke(&gateway, &api, "GET", &format!("/{STAGE}/nowhere"), &[]).await;
    assert_eq!(
        (on_the_api.status, on_the_api.body.as_str()),
        (REFUSED_STATUS, terminated.as_str()),
        "case {case:?}: expected {REFUSED_STATUS} {terminated:?}, got {} with {:?}",
        on_the_api.status,
        on_the_api.body
    );
    assert_eq!(
        on_the_api.header("content-length"),
        Some(terminated.len().to_string().as_str()),
        "case {case:?}: expected the announced length {}, got {:?}",
        terminated.len(),
        on_the_api.header("content-length")
    );
    assert_eq!(
        on_the_api.header(ERROR_TYPE_HEADER),
        Some(MISSING_TOKEN_CLASS),
        "case {case:?}: expected the class {MISSING_TOKEN_CLASS:?}, got {:?}",
        on_the_api.header(ERROR_TYPE_HEADER)
    );
}

/// Assert one refused answer read off the wire: its status, the exception class it names, the
/// body byte for byte — the document and its one terminator — and that the length the answer
/// announces counts that byte, which a renderer that dropped it would understate.
fn assert_refused(case: &str, answer: &str, document: &str, class: &str) {
    let expected = format!("{document}{TERMINATOR}");
    assert!(
        answer.starts_with(&format!("HTTP/1.1 {REFUSED_STATUS}")),
        "case {case:?}: expected HTTP {REFUSED_STATUS}, got {answer:?}"
    );
    assert_eq!(
        body_of(answer),
        expected,
        "case {case:?}: expected the body {expected:?} byte for byte, got {:?}",
        body_of(answer)
    );
    assert_eq!(
        header_value(answer, "content-length"),
        Some(expected.len().to_string().as_str()),
        "case {case:?}: expected the announced length {}, got {:?}",
        expected.len(),
        header_value(answer, "content-length")
    );
    assert_eq!(
        header_value(answer, ERROR_TYPE_HEADER),
        Some(class),
        "case {case:?}: expected the class {class:?}, got {:?}",
        header_value(answer, ERROR_TYPE_HEADER)
    );
}

/// One header field of a raw HTTP answer, by a name compared case-insensitively as an HTTP
/// field name compares.
fn header_value<'a>(answer: &'a str, name: &str) -> Option<&'a str> {
    let head = answer
        .split_once("\r\n\r\n")
        .map_or(answer, |(head, _body)| head);
    head.lines().skip(1).find_map(|line| {
        let (field, value) = line.split_once(':')?;
        field
            .trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim())
    })
}
