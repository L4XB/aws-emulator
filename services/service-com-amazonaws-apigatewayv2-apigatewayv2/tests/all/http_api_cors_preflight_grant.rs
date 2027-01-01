// SPDX-License-Identifier: CC0-1.0

//! WHAT a CORS-enabled HTTP api's stage answers an `OPTIONS` request with, and WHEN that
//! answer carries a grant.
//!
//! RULE: **an `OPTIONS` request that no route of a CORS-enabled HTTP api's serving deployment
//! matches is answered `204` by the gateway itself, and that answer carries the
//! configuration's `Access-Control-*` headers only where the configuration admits EVERYTHING
//! the request asks about — the `Origin` it came from (matched against an `AllowOrigins` entry
//! spelled out, or as a pattern whose `*` stands for a run of one or more characters), the
//! method a non-empty `Access-Control-Request-Method` names, and every field name
//! `Access-Control-Request-Headers` lists, compared without regard to case. An `OPTIONS`
//! request missing the `Origin` or the requested method is answered that same `204` with no
//! `Access-Control-*` header at all, and the granted answer states `AllowMethods` sorted and
//! comma-joined while the control plane keeps reporting the collection as configured.**
//!
//! `smithy_query(query="shape", shape="Cors")` is where each member comes from —
//! `AllowOrigins` "a collection of allowed origins", `AllowMethods` "a collection of allowed
//! HTTP methods", `AllowHeaders` "a collection of allowed headers", `MaxAge` "the number of
//! seconds that the browser should cache preflight request results" (`range` -1..86400) — and
//! `Api$CorsConfiguration` ("Supported only for HTTP APIs") is why the gateway and not a
//! backend answers for it. The model states no matching rule for any of the collections, so
//! the matching asserted here is the service's recorded behaviour.
//!
//! The rows span what the rule generalises over: where a wildcard sits inside an
//! `AllowOrigins` entry and how much of an origin it stands for, which of the browser-set
//! fields an `OPTIONS` request carries (both, the method empty, the method absent, the origin
//! absent), how many names `Access-Control-Request-Headers` asks about and whether each is
//! listed, the case each is written in, and the order `AllowMethods` is configured in. What
//! the configuration admits is read from the api's record on every request, so each table also
//! widens the configuration through `UpdateApi` — which patches the document member by member,
//! leaving what it does not name as it was — and asserts the same request is then granted.
//!
//! `http_api_cors_data_plane` spans WHICH headers a configured api states on the answers its
//! routes earn; this suite is about the answer the gateway gives when no route matches the
//! `OPTIONS` request at all.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{call, emulator};
use crate::http_api_cors_data_plane::{deploy_with_route_key, invoke, Answer, Backend};

/// The status the gateway answers an `OPTIONS` request of a CORS-enabled api with, where no
/// route of the serving deployment matches it.
const PREFLIGHT: u16 = 204;

/// The status an api carrying NO configuration answers that same request with: the endpoint has
/// nothing at that address, and no configuration answers for it.
const NOT_FOUND: u16 = 404;

/// The one route every api here holds — a `GET` key, so nothing of the api matches an `OPTIONS`
/// request and the gateway is the one that answers it.
const ROUTE_KEY: &str = "GET /items";
const ROUTE_PATH: &str = "/items";

/// Deploy an api carrying `cors` over that route, and answer the host its `ApiEndpoint` names
/// beside its id.
async fn deployed(
    emulator: &MultiServiceRouter,
    case: &str,
    cors: Option<Value>,
) -> (String, String) {
    deploy_with_route_key(emulator, case, cors, Backend::AwsProxy, ROUTE_KEY).await
}

/// The `Access-Control-*` headers one answer must carry, as the map the answer reports.
fn wanted(expected: &[(&str, &str)]) -> BTreeMap<String, String> {
    expected
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect()
}

/// Assert an answer's status and its exact `Access-Control-*` header set.
fn answered(case: &str, answer: &Answer, status: u16, expected: &[(&str, &str)]) {
    assert_eq!(
        answer.status,
        status,
        "case {case:?}: expected HTTP {status}, got {}",
        answer.summary()
    );
    let expected = wanted(expected);
    assert_eq!(
        answer.cors,
        expected,
        "case {case:?}: expected the CORS headers {expected:?}, got {}",
        answer.summary()
    );
}

/// Send one preflight: the `Origin`, the method it asks about, and optionally the headers it
/// asks about.
async fn preflight(
    emulator: &MultiServiceRouter,
    host: &str,
    origin: &str,
    asked_method: &str,
    asked_headers: Option<&str>,
) -> Answer {
    let mut headers: Vec<(&str, &str)> = vec![
        ("origin", origin),
        ("access-control-request-method", asked_method),
    ];
    if let Some(asked_headers) = asked_headers {
        headers.push(("access-control-request-headers", asked_headers));
    }
    invoke(emulator, host, "OPTIONS", ROUTE_PATH, &headers).await
}

/// RULE: an `AllowOrigins` entry admits an origin by naming it or as a pattern whose `*` stands
/// for a run of one or more characters of it; the request's own origin is what the grant echoes,
/// except under the bare wildcard entry, which is answered as itself.
#[tokio::test]
async fn a_wildcard_inside_an_allow_origins_entry_grants_the_origins_it_stands_for() {
    // (case, the AllowOrigins collection, the request's Origin, the origin the grant echoes)
    let rows: &[(&str, &[&str], &str, Option<&str>)] = &[
        (
            "a scheme-wide pattern over one https origin",
            &["https://*"],
            "https://app.example.test",
            Some("https://app.example.test"),
        ),
        (
            "that same pattern over another https origin entirely",
            &["https://*"],
            "https://books.other.test:8443",
            Some("https://books.other.test:8443"),
        ),
        (
            "the scheme the pattern does not cover",
            &["https://*"],
            "http://app.example.test",
            None,
        ),
        (
            "the bare scheme the pattern was appended to",
            &["https://*"],
            "https://",
            None,
        ),
        (
            "a pattern inside the host, over a subdomain of it",
            &["https://*.example.test"],
            "https://app.example.test",
            Some("https://app.example.test"),
        ),
        (
            "that pattern over the bare domain under it",
            &["https://*.example.test"],
            "https://example.test",
            None,
        ),
        (
            "an origin a second entry of the collection spells out",
            &["https://*.example.test", "http://localhost:3000"],
            "http://localhost:3000",
            Some("http://localhost:3000"),
        ),
        (
            "the bare wildcard entry, answered as itself",
            &["*"],
            "https://app.example.test",
            Some("*"),
        ),
    ];

    for (case, origins, origin, echoed) in rows {
        let emulator = emulator();
        // `MaxAge` -1 is the modelled minimum of `Cors$MaxAge` (`range` min -1), and the
        // configured value is what the grant reports.
        let cors = json!({
            "allowOrigins": origins,
            "allowMethods": ["PUT"],
            "maxAge": -1
        });
        let (_api_id, host) = deployed(&emulator, case, Some(cors)).await;
        let answer = preflight(&emulator, &host, origin, "PUT", None).await;
        let expected: Vec<(&str, &str)> = match echoed {
            Some(echoed) => vec![
                ("access-control-allow-origin", echoed),
                ("access-control-allow-methods", "PUT"),
                ("access-control-max-age", "-1"),
            ],
            None => Vec::new(),
        };
        answered(case, &answer, PREFLIGHT, &expected);
    }
}

/// RULE: the grant is computed from the api's stored configuration, so widening `AllowOrigins`
/// through `UpdateApi` grants an origin the same request was refused before — and the `Cors`
/// members that patch does not name keep the values the api was serving.
#[tokio::test]
async fn widening_allow_origins_grants_the_origin_the_same_preflight_was_refused() {
    let case = "an http origin under an https-only wildcard, then under both";
    let emulator = emulator();
    let (api_id, host) = deployed(
        &emulator,
        case,
        Some(json!({
            "allowOrigins": ["https://*"],
            "allowMethods": ["PUT"],
            "maxAge": -1
        })),
    )
    .await;
    let origin = "http://shop.example.test";

    let before = preflight(&emulator, &host, origin, "PUT", None).await;
    answered(
        &format!("{case}: before the update"),
        &before,
        PREFLIGHT,
        &[],
    );

    let (status, updated) = call(
        &emulator,
        "PATCH",
        &format!("/v2/apis/{api_id}"),
        // Only the collection that changes: `UpdateApi` is a patch of the stored document, so
        // the methods and the max age the api was serving stay as they are.
        Some(json!({
            "corsConfiguration": { "allowOrigins": ["https://*", "http://*"] }
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: UpdateApi must answer 201, got {status} {updated}"
    );

    let after = preflight(&emulator, &host, origin, "PUT", None).await;
    answered(
        &format!("{case}: after the update"),
        &after,
        PREFLIGHT,
        &[
            ("access-control-allow-origin", origin),
            ("access-control-allow-methods", "PUT"),
            ("access-control-max-age", "-1"),
        ],
    );

    // And the api reports the widened collection beside the members the patch left unsaid.
    let (status, api) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetApi must answer 200, got {status} {api}"
    );
    let reported = api.get("corsConfiguration").cloned().unwrap_or(Value::Null);
    assert_eq!(
        reported,
        json!({
            "allowOrigins": ["https://*", "http://*"],
            "allowMethods": ["PUT"],
            "maxAge": -1
        }),
        "case {case:?}: GetApi must report the patched configuration, got {reported}"
    );
}

/// One row of [`an_options_request_that_is_not_a_complete_preflight_is_answered_without_a_grant`]:
/// the browser-set fields the `OPTIONS` request carries, and what it must be answered with.
struct OptionsRow {
    case: &'static str,
    headers: &'static [(&'static str, &'static str)],
    status: u16,
    grant: &'static [(&'static str, &'static str)],
}

/// The one origin the configurations below allow.
const ALLOWED_ORIGIN: &str = "https://app.example.test";

/// RULE: every `OPTIONS` request of a CORS-enabled stage is ANSWERED `204`, and only a complete
/// preflight — one carrying both an `Origin` and a non-empty `Access-Control-Request-Method` —
/// can carry a grant; an api carrying no configuration answers the same request with the `404`
/// an address it has nothing at earns.
#[tokio::test]
async fn an_options_request_that_is_not_a_complete_preflight_is_answered_without_a_grant() {
    let origin = ALLOWED_ORIGIN;
    let rows: &[OptionsRow] = &[
        OptionsRow {
            case: "a complete preflight",
            headers: &[
                ("origin", ALLOWED_ORIGIN),
                ("access-control-request-method", "DELETE"),
            ],
            status: PREFLIGHT,
            grant: &[
                ("access-control-allow-origin", ALLOWED_ORIGIN),
                ("access-control-allow-methods", "DELETE"),
            ],
        },
        OptionsRow {
            case: "an OPTIONS request carrying only an Origin",
            headers: &[("origin", ALLOWED_ORIGIN)],
            status: PREFLIGHT,
            grant: &[],
        },
        OptionsRow {
            case: "an OPTIONS request whose requested method is empty",
            headers: &[
                ("origin", ALLOWED_ORIGIN),
                ("access-control-request-method", ""),
            ],
            status: PREFLIGHT,
            grant: &[],
        },
        OptionsRow {
            case: "an OPTIONS request carrying no Origin at all",
            headers: &[("access-control-request-method", "DELETE")],
            status: PREFLIGHT,
            grant: &[],
        },
        OptionsRow {
            case: "an OPTIONS request carrying neither field",
            headers: &[],
            status: PREFLIGHT,
            grant: &[],
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = emulator();
        let (_api_id, host) = deployed(
            &emulator,
            case,
            Some(json!({ "allowOrigins": [origin], "allowMethods": ["DELETE"] })),
        )
        .await;
        let answer = invoke(&emulator, &host, "OPTIONS", ROUTE_PATH, row.headers).await;
        answered(case, &answer, row.status, row.grant);
    }

    // The same requests against an api carrying NO configuration: nothing answers for a CORS
    // rule it does not have, so the endpoint's own answer for an address it has nothing at is
    // what they get.
    let emulator = emulator();
    let (_api_id, host) = deployed(&emulator, "an api carrying no CorsConfiguration", None).await;
    for row in rows {
        let case = format!("{}, against an api carrying no CorsConfiguration", row.case);
        let answer = invoke(&emulator, &host, "OPTIONS", ROUTE_PATH, row.headers).await;
        answered(&case, &answer, NOT_FOUND, &[]);
    }
}

/// RULE: a preflight is granted only where `AllowHeaders` admits every field name
/// `Access-Control-Request-Headers` lists, compared without regard to case.
#[tokio::test]
async fn a_preflight_asking_about_a_header_outside_allow_headers_is_granted_nothing() {
    let origin = "https://app.example.test";
    let listed = "x-ledger-key";
    let unlisted = "x-audit-trace";
    // (case, what Access-Control-Request-Headers asked about, whether the preflight is granted)
    let rows: &[(&str, Option<&str>, bool)] = &[
        ("the listed header", Some(listed), true),
        ("the listed header in another case", Some("X-Ledger-Key"), true),
        ("a header the collection does not list", Some(unlisted), false),
        (
            "that header beside the listed one",
            Some("x-ledger-key,x-audit-trace"),
            false,
        ),
        ("no requested headers at all", None, true),
    ];

    for (case, asked, granted) in rows {
        let emulator = emulator();
        let (_api_id, host) = deployed(
            &emulator,
            case,
            Some(json!({
                "allowOrigins": [origin],
                "allowMethods": ["POST"],
                "allowHeaders": [listed]
            })),
        )
        .await;
        let answer = preflight(&emulator, &host, origin, "POST", *asked).await;
        let expected: Vec<(&str, &str)> = if *granted {
            vec![
                ("access-control-allow-origin", origin),
                ("access-control-allow-methods", "POST"),
                ("access-control-allow-headers", listed),
            ]
        } else {
            Vec::new()
        };
        answered(case, &answer, PREFLIGHT, &expected);
    }

    // Widening the collection grants the preflight that named the header outside it.
    let case = "the unlisted header, once AllowHeaders covers it";
    let emulator = emulator();
    let (api_id, host) = deployed(
        &emulator,
        case,
        Some(json!({
            "allowOrigins": [origin],
            "allowMethods": ["POST"],
            "allowHeaders": [listed]
        })),
    )
    .await;
    let (status, updated) = call(
        &emulator,
        "PATCH",
        &format!("/v2/apis/{api_id}"),
        // Only the collection that changes: the origins and methods the api was serving are
        // members this patch does not name, so they stay as they are.
        Some(json!({
            "corsConfiguration": { "allowHeaders": [listed, unlisted] }
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: UpdateApi must answer 201, got {status} {updated}"
    );
    let answer = preflight(&emulator, &host, origin, "POST", Some(unlisted)).await;
    answered(
        case,
        &answer,
        PREFLIGHT,
        &[
            ("access-control-allow-origin", origin),
            ("access-control-allow-methods", "POST"),
            ("access-control-allow-headers", "x-ledger-key,x-audit-trace"),
        ],
    );
}

/// RULE: the granted answer states `AllowMethods` sorted and comma-joined, whatever order the
/// collection was configured in, while `GetApi` keeps reporting it as configured.
#[tokio::test]
async fn the_granted_methods_are_sorted_while_get_api_reports_the_configured_order() {
    let origin = "https://app.example.test";
    // (case, the collection as configured, the method the preflight asks about, the header
    // value the grant must carry)
    let rows: &[(&str, &[&str], &str, &str)] = &[
        (
            "a collection configured out of order",
            &["PUT", "POST", "GET", "DELETE"],
            "GET",
            "DELETE,GET,POST,PUT",
        ),
        (
            "the same methods configured in order",
            &["DELETE", "GET", "POST", "PUT"],
            "GET",
            "DELETE,GET,POST,PUT",
        ),
        ("one method", &["PUT"], "PUT", "PUT"),
        ("the wildcard entry", &["*"], "PATCH", "*"),
    ];

    for (case, configured, asked, header) in rows {
        let emulator = emulator();
        let (api_id, host) = deployed(
            &emulator,
            case,
            Some(json!({ "allowOrigins": [origin], "allowMethods": configured })),
        )
        .await;
        let answer = preflight(&emulator, &host, origin, asked, None).await;
        answered(
            case,
            &answer,
            PREFLIGHT,
            &[
                ("access-control-allow-origin", origin),
                ("access-control-allow-methods", header),
            ],
        );

        // The stored order is the control plane's to report, and the header's ordering does
        // not touch it.
        let (status, api) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetApi must answer 200, got {status} {api}"
        );
        let reported = api
            .get("corsConfiguration")
            .and_then(|cors| cors.get("allowMethods"))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            reported,
            json!(configured),
            "case {case:?}: GetApi must report AllowMethods as configured, got {reported}"
        );
    }
}
