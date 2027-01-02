// SPDX-License-Identifier: CC0-1.0

//! Where the default body of the refusal of an UNPLACEABLE ROUTE ends, on each of the two LEGS
//! one api is reached on.
//!
//! THE RULE UNDER TEST, one level above any one request:
//!
//! > A request a deployed stage holds no method for is refused through the
//! > `MISSING_AUTHENTICATION_TOKEN` gateway response on either leg — `403`, the exception class
//! > `MissingAuthenticationTokenException` and the document that response type's own default
//! > template renders — and where that body ENDS is the LEG the request ARRIVED on: a request
//! > that arrived on a CUSTOM DOMAIN NAME of the account is answered the document followed by a
//! > single line terminator, while one that arrived on the api's own `execute-api` endpoint is
//! > answered the document and nothing past it. Nothing else about the request decides it — not
//! > the path asked for, not which of the record's mappings answered it, not the address the
//! > client stated, not how deep the path runs and not whether it carries a query string — and
//! > the `Content-Length` the answer announces counts exactly the bytes sent. An answer a METHOD
//! > served is the integration's own on both legs, with no byte of the endpoint's appended to
//! > it.
//!
//! Why it matters: a client that compares the refusal body byte for byte, hashes it, or reads
//! `Content-Length` (or the stage's own `$context.responseLength`) off it sees a different
//! document than the endpoint serves for every byte appended or dropped — and because the two
//! legs answer one and the same response type, status, sentence and exception class, the ending
//! is the ONLY thing a caller can tell them apart by.
//!
//! The rows span the dimension the sibling suites each hold fixed: they read one leg each — the
//! paths under a custom domain name that earn this class
//! ([`crate::missing_token_default_body_line_feed`]) and the refusal classes one record answers
//! ([`crate::custom_domain_refusal_body_terminator`]) — while these rows ask the SAME
//! unplaceable route on both, so the ending is read against the leg and against nothing else.
//!
//! Recorded behaviour of the `execute-api` data plane, which no Smithy model covers: the model
//! carries the gateway-response SURFACE only (`smithy_query(query="shape",
//! shape="com.amazonaws.apigateway#GatewayResponseType")` lists `MISSING_AUTHENTICATION_TOKEN`
//! among its values, and `PutGatewayResponse$statusCode` is constrained `^[1-5]\d\d$`) and
//! nothing of any body.
//!
//! Nothing is staged in a store: the api, its method, its integration, its deployment, the
//! custom domain name and both of its mappings are created through this service's own API, the
//! custom-domain rows dial the address the record published in this process, and the
//! `execute-api` rows are sent to the api's own invoke host.

use crate::custom_domain_arrival::{
    body_of, deployed_api, exchange, fronted_by, plain_get, RESOURCE, STAGE, STAGE_BODY,
};
use crate::custom_domain_refusal_body_terminator::header_value;
use crate::execute_api_data_plane::invoke;
use crate::rest_api_lifecycle::Gateway;

/// The custom domain name this suite's record is reached at.
const DOMAIN_NAME: &str = "arrival-leg.frontdoor.example.com";

/// The base paths the record maps to the deployed stage: the spelling that answers every path no
/// base path claims ("specify '(none)' if you do not want callers to specify any base path name
/// after the domain name", `BasePathMapping$basePath`) and a named one.
const UNCLAIMED_BASE_PATH: &str = "(none)";
const NAMED_BASE_PATH: &str = "v2";

/// The status, the exception class and the document every refusal of this suite carries.
const REFUSED_STATUS: u16 = 403;
const REFUSED_CLASS: &str = "MissingAuthenticationTokenException";
const REFUSED_DOCUMENT: &str = "{\"message\":\"Missing Authentication Token\"}";

/// What the endpoint sends past that document on each leg: one line terminator for a request
/// that arrived on a custom domain name of the account, and nothing at all for one that arrived
/// on the api's own `execute-api` endpoint.
const ONE_LINE_TERMINATOR: &str = "\n";
const NOTHING_PAST_THE_DOCUMENT: &str = "";

/// The header a client classifies an answer of this endpoint by.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// Which leg a row reaches the api on.
#[derive(Debug, Clone, Copy)]
enum Leg {
    /// The api's own default `execute-api` endpoint, whose path carries the stage.
    ApisOwnEndpoint,
    /// The custom domain name itself, as a client that pointed its own DNS record at the
    /// published host states it.
    DomainName,
    /// The `host:port` the record published for that DNS record to target, which is what a
    /// client of this emulator dials.
    PublishedAddress,
}

/// One request a row sends, and what the rule owes its answer.
struct Row {
    case: &'static str,
    leg: Leg,
    /// The path asked for: within the api's endpoint for the first leg (so it carries the
    /// stage), and under the custom domain name for the other two (where the record's own
    /// statements name the stage).
    path: &'static str,
    /// The bytes the endpoint sends PAST the rendered document on this leg.
    ending: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a single unmatched segment on the api's own endpoint",
        leg: Leg::ApisOwnEndpoint,
        path: "/prod/nowhere",
        ending: NOTHING_PAST_THE_DOCUMENT,
    },
    Row {
        case: "a deeper unmatched path carrying a query string on the api's own endpoint",
        leg: Leg::ApisOwnEndpoint,
        path: "/prod/nowhere/deeper?page=2",
        ending: NOTHING_PAST_THE_DOCUMENT,
    },
    Row {
        case: "a path spelled like the record's base path, on the api's own endpoint",
        leg: Leg::ApisOwnEndpoint,
        path: "/prod/v2/nowhere",
        ending: NOTHING_PAST_THE_DOCUMENT,
    },
    Row {
        case: "that same unmatched segment on the custom domain name, under (none)",
        leg: Leg::DomainName,
        path: "/nowhere",
        ending: ONE_LINE_TERMINATOR,
    },
    Row {
        case: "that same path addressed by the address the record published",
        leg: Leg::PublishedAddress,
        path: "/nowhere",
        ending: ONE_LINE_TERMINATOR,
    },
    Row {
        case: "a deeper unmatched path carrying a query string, under the named base path",
        leg: Leg::DomainName,
        path: "/v2/nowhere/deeper?page=2",
        ending: ONE_LINE_TERMINATOR,
    },
    Row {
        case: "a base path no mapping of the record claims, answered under (none)",
        leg: Leg::DomainName,
        path: "/v3/pets",
        ending: ONE_LINE_TERMINATOR,
    },
];

/// One answer read off whichever leg a row reached, in the terms the rule is stated in.
struct Answered {
    status: u16,
    body: String,
    /// The `Content-Length` the answer announced, as it was written.
    announced: Option<String>,
    class: Option<String>,
}

/// RULE: the refusal of a route no deployed method serves carries the rendered document followed
/// by the ending the LEG the request arrived on gives it — one line terminator on a custom
/// domain name of the account, nothing on the api's own `execute-api` endpoint — under the
/// length the answer announces and beside the one exception class both legs name, while the
/// method that IS served answers the integration's own document on either leg.
#[tokio::test]
async fn an_unplaceable_route_ends_where_the_leg_it_arrived_on_ends_it() {
    let gateway = Gateway::new();
    let api = deployed_api(&gateway, "unplaceable-route-arrival-leg", false).await;
    let published = fronted_by(
        &gateway,
        DOMAIN_NAME,
        &api,
        &[UNCLAIMED_BASE_PATH, NAMED_BASE_PATH],
    )
    .await;

    for row in ROWS {
        let answered = answer_of(row, &gateway, &api, &published).await;
        let expected = format!("{REFUSED_DOCUMENT}{}", row.ending);
        assert_eq!(
            answered.status, REFUSED_STATUS,
            "case {:?}: expected HTTP {REFUSED_STATUS}, got {} with {:?}",
            row.case, answered.status, answered.body
        );
        assert_eq!(
            answered.body, expected,
            "case {:?}: expected the body {expected:?} byte for byte, got {:?}",
            row.case, answered.body
        );
        // Stated again over the ENDING alone, so a row whose whole body happens to match still
        // says which bytes stand past the document: exactly the ending its leg sends, and no
        // other whitespace.
        let past = &answered.body[answered.body.trim_end().len()..];
        assert_eq!(
            past, row.ending,
            "case {:?}: expected {:?} past the document, got {past:?}",
            row.case, row.ending
        );
        assert_eq!(
            answered.announced.as_deref(),
            Some(expected.len().to_string().as_str()),
            "case {:?}: expected the announced length {}, got {:?}",
            row.case,
            expected.len(),
            answered.announced
        );
        assert_eq!(
            answered.class.as_deref(),
            Some(REFUSED_CLASS),
            "case {:?}: expected the class {REFUSED_CLASS:?}, got {:?}",
            row.case,
            answered.class
        );
    }

    // The control, on both legs: the method the stage DOES serve answers the integration's own
    // document, so the endings above are the refusal renderer's and not a rule of every answer.
    for (case, leg, path) in [
        (
            "the method the deployment serves, on the api's own endpoint",
            Leg::ApisOwnEndpoint,
            format!("/{STAGE}/{RESOURCE}"),
        ),
        (
            "the method the mapped stage serves, on the custom domain name",
            Leg::DomainName,
            format!("/{RESOURCE}"),
        ),
    ] {
        let served = read_leg(leg, &gateway, &api, &published, &path, case).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected the stage's own 200, got {} with {:?}",
            served.status, served.body
        );
        assert_eq!(
            served.body, STAGE_BODY,
            "case {case:?}: expected the integration's own body {STAGE_BODY:?} as it wrote it, \
             got {:?}",
            served.body
        );
    }
}

/// The answer `row` earns, read off the leg it names.
async fn answer_of(row: &Row, gateway: &Gateway, api: &str, published: &str) -> Answered {
    read_leg(row.leg, gateway, api, published, row.path, row.case).await
}

/// One exchange on `leg`: the api's own invoke endpoint, or a connection to the address the
/// record published stating the host `leg` names.
async fn read_leg(
    leg: Leg,
    gateway: &Gateway,
    api: &str,
    published: &str,
    path: &str,
    case: &str,
) -> Answered {
    let host = match leg {
        Leg::ApisOwnEndpoint => {
            let invoked = invoke(gateway, api, "GET", path, &[]).await;
            return Answered {
                status: invoked.status,
                body: invoked.body.clone(),
                announced: invoked.header("content-length").map(str::to_owned),
                class: invoked.header(ERROR_TYPE_HEADER).map(str::to_owned),
            };
        }
        Leg::DomainName => DOMAIN_NAME.to_string(),
        Leg::PublishedAddress => published.to_string(),
    };
    let answer = exchange(case, published, &plain_get(&host, path)).await;
    Answered {
        status: status_of(&answer, case),
        body: body_of(&answer).to_string(),
        announced: header_value(&answer, "content-length").map(str::to_owned),
        class: header_value(&answer, ERROR_TYPE_HEADER).map(str::to_owned),
    }
}

/// The status code of a raw HTTP answer read off a published address.
fn status_of(answer: &str, case: &str) -> u16 {
    answer
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("case {case}: the answer carries no status line: {answer:?}"))
}
