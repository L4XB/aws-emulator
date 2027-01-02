// SPDX-License-Identifier: CC0-1.0

//! The BYTES a refusal carries on a REST CUSTOM DOMAIN NAME's own address, and how they
//! compare with the bytes the same refusal carries on the api's own `execute-api` endpoint.
//!
//! THE RULE UNDER TEST, one level above any one record:
//!
//! > A refusal body the endpoint rendered ITSELF — the document a gateway RESPONSE TYPE's own
//! > default template produces for the class — is sent as those bytes followed by the ending the
//! > LEG the request arrived on gives them, and the `Content-Length` the answer
//! > announces is their own length. On the CUSTOM DOMAIN NAME leg, the refusal of a route no
//! > deployed method serves ends one line terminator past its document, while the refusal the
//! > record's own FRONT DOOR turns a request reaching no api of the account away with ends at
//! > its document; neither depends on the path asked for, on which of the record's mappings
//! > answered it or on the address the client stated. An answer a METHOD served is the
//! > integration's own and carries no byte of this endpoint's either.
//!
//! Why it matters: a client that compares a refusal body byte for byte, hashes it, or reads
//! `Content-Length` (or the stage's own `$context.responseLength`) sees a different document
//! than AWS serves for every byte appended or dropped — and because the refused status, sentence
//! and exception class are the same on both legs, those bytes are all a caller can tell the two
//! apart by.
//!
//! The rows span what the rule generalises over: the HOST the request arrived on (the record's
//! own name, the `host:port` it published for a DNS record to target, and a host no record of
//! the account is reached at), WHICH mapping answered the path (the `(none)` mapping that answers
//! every path no base path claims, and a named base path), the refusal CLASS (the
//! `MISSING_AUTHENTICATION_TOKEN` body the data plane answers a path the deployment holds no
//! method for, and the `Forbidden` body the front door turns a request reaching no api of the
//! account away with), and — as the control — the answer of the method that IS served. The same
//! unplaceable route on the api's OWN endpoint is the sibling suite
//! [`crate::unplaceable_route_body_by_arrival_leg`]'s subject.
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
const DOMAIN_NAME: &str = "framing.frontdoor.example.com";
const UNFRONTED_NAME: &str = "elsewhere.frontdoor.example.com";

/// The base paths the record maps to the deployed stage: a named one, and the spelling that
/// answers every path no base path claims ("specify '(none)' if you do not want callers to
/// specify any base path name after the domain name", `BasePathMapping$basePath`).
const BASE_PATH: &str = "shop";
const UNCLAIMED_BASE_PATH: &str = "(none)";

/// The status every refusal of this suite is answered under, and the bodies and exception
/// classes the two classes carry — the `MISSING_AUTHENTICATION_TOKEN` default body and the
/// `ACCESS_DENIED` one, each its document alone.
///
/// Recorded behaviour of the `execute-api` data plane, which no Smithy model describes: the
/// model carries the gateway-response surface only (`smithy_query(query="shape",
/// shape="com.amazonaws.apigateway#GatewayResponseType")` lists `MISSING_AUTHENTICATION_TOKEN`
/// and `ACCESS_DENIED` among its values, and `PutGatewayResponse$statusCode` is constrained
/// `^[1-5]\d\d$`) and nothing of any body.
const REFUSED_STATUS: u16 = 403;
/// The default body of that response type as the custom domain name's leg SENDS it: its document
/// and the single line terminator that leg sends past it.
const MISSING_TOKEN_DOCUMENT: &str = "{\"message\":\"Missing Authentication Token\"}";
const ONE_LINE_TERMINATOR: &str = "\n";
const MISSING_TOKEN_CLASS: &str = "MissingAuthenticationTokenException";
/// The front door's own refusal of a request reaching no api of the account, which ends at its
/// document.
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
    /// The document the answer carries, which its own ending follows.
    document: &'static str,
    /// What the endpoint sends PAST that document for this refusal.
    ending: &'static str,
    /// The exception class it names.
    class: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a path the mapped stage holds no method for, under the (none) mapping",
        stated: Stated::TheDomainName,
        path: "/nowhere",
        document: MISSING_TOKEN_DOCUMENT,
        ending: ONE_LINE_TERMINATOR,
        class: MISSING_TOKEN_CLASS,
    },
    Row {
        case: "that same path addressed by the address the record published",
        stated: Stated::ThePublishedAddress,
        path: "/nowhere",
        document: MISSING_TOKEN_DOCUMENT,
        ending: ONE_LINE_TERMINATOR,
        class: MISSING_TOKEN_CLASS,
    },
    Row {
        case: "a path the mapped stage holds no method for, under the named base path",
        stated: Stated::TheDomainName,
        path: "/shop/nowhere",
        document: MISSING_TOKEN_DOCUMENT,
        ending: ONE_LINE_TERMINATOR,
        class: MISSING_TOKEN_CLASS,
    },
    Row {
        case: "a deeper unmatched path carrying a query string",
        stated: Stated::ThePublishedAddress,
        path: "/shop/nowhere/deeper?page=2",
        document: MISSING_TOKEN_DOCUMENT,
        ending: ONE_LINE_TERMINATOR,
        class: MISSING_TOKEN_CLASS,
    },
    Row {
        case: "a host no custom domain name of the account is reached at",
        stated: Stated::AHostNoRecordIsReachedAt,
        path: "/nowhere",
        document: FORBIDDEN_DOCUMENT,
        ending: "",
        class: FORBIDDEN_CLASS,
    },
    Row {
        case: "the served method's own path, reached at a host no record answers",
        stated: Stated::AHostNoRecordIsReachedAt,
        path: "/pets",
        document: FORBIDDEN_DOCUMENT,
        ending: "",
        class: FORBIDDEN_CLASS,
    },
];

/// RULE: every refusal a request on a custom domain name earns carries the rendered document
/// followed by the ending its own leg gives it, under the
/// length the answer announces and beside the
/// exception class of its own gateway response — and the method that IS served
/// answers the integration's own body with nothing appended to it.
#[tokio::test]
async fn a_refusal_on_a_custom_domain_name_ends_where_its_own_leg_ends_it() {
    let gateway = Gateway::new();
    let api = deployed_api(&gateway, "custom-domain-refusal-framing", false).await;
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
        assert_refused(row.case, &answer, row.document, row.ending, row.class);
    }

    // The control: the method the stage DOES serve answers the integration's own document, so
    // the framing above is the refusal renderer's and not a rule of every answer.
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

    // And the SAME route miss on the api's own `execute-api` endpoint, which ends AT its
    // document: the ending is the arrival LEG's, which the sibling suite
    // `crate::unplaceable_route_body_by_arrival_leg` reads across both legs.
    let case = "the same route miss on the api's own execute-api endpoint";
    let on_the_api = invoke(&gateway, &api, "GET", &format!("/{STAGE}/nowhere"), &[]).await;
    assert_eq!(
        (on_the_api.status, on_the_api.body.as_str()),
        (REFUSED_STATUS, MISSING_TOKEN_DOCUMENT),
        "case {case:?}: expected {REFUSED_STATUS} {MISSING_TOKEN_DOCUMENT:?}, got {} with {:?}",
        on_the_api.status,
        on_the_api.body
    );
    assert_eq!(
        on_the_api.header("content-length"),
        Some(MISSING_TOKEN_DOCUMENT.len().to_string().as_str()),
        "case {case:?}: expected the announced length {}, got {:?}",
        MISSING_TOKEN_DOCUMENT.len(),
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
/// body byte for byte — the document its own class renders, followed by the ending its own leg
/// sends — and that the length the answer announces is that body's own, which a renderer
/// appending or dropping a byte would misstate.
fn assert_refused(case: &str, answer: &str, document: &str, ending: &str, class: &str) {
    let expected = format!("{document}{ending}");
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
///
/// `pub(crate)` for the sibling `missing_token_default_body_line_feed` and
/// `unplaceable_route_body_by_arrival_leg` suites, which read the announced length off the same
/// published address through this one reader.
pub(crate) fn header_value<'a>(answer: &'a str, name: &str) -> Option<&'a str> {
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
