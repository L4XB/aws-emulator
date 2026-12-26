// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the address a function URL is published at as EVERY OPERATION THAT
//! REPORTS IT reports it: a consumer handed that value by a READ of the configuration — not
//! by the create that minted it — reaches the function by dialling it.
//!
//! RULE under test: `FunctionUrlConfig$FunctionUrl` is "The HTTP URL endpoint for your
//! function", so every operation the model gives that member to
//! (`smithy_query(query="operation", operation="CreateFunctionUrlConfig,GetFunctionUrlConfig,UpdateFunctionUrlConfig,ListFunctionUrlConfigs")`:
//! each answers a required `FunctionUrl`) reports ONE address for one URL, and that address
//! is one THIS EMULATOR ANSWERS AT — an authority the core itself admits as its own
//! (`emulator_server::is_loopback_host`) and a port it bound, with the URL's identity carried
//! where the address can carry it. A name this process composes under a zone nothing on the
//! machine resolves, or a port nothing bound, is no endpoint at all however AWS-shaped it
//! reads: a client holding it never reaches the function, and neither does a consumer the
//! value was wired into as an address to forward to.
//!
//! The rows differ along what the rule generalises over: WHICH operation reported the address
//! (`GetFunctionUrlConfig`, `UpdateFunctionUrlConfig`, `GetFunctionUrlConfig` again once that
//! write landed, and the `ListFunctionUrlConfigs` entry), the endpoint the control-plane call
//! was addressed at (the emulator's own loopback endpoint and this service's AWS endpoint
//! host), and the path the client appends below the reported value (none, a nested path, a
//! path carrying a query). Every row DIALS the reported address over a real socket and reads
//! the answer back out of what the handler reported about the request it was handed, so a row
//! that answered without the request reaching the function fails here.
//!
//! The harness (`control_at`, `given_configured_url_at`, `given_function`,
//! `grant_public_access`, `router_on`) is the one `function_url_data_plane` builds, and the
//! dial and the "an address of this emulator's own" reading are the ones
//! `function_url_published_endpoint_is_dialable` states; `tests/all/main.rs` is this binary's
//! crate root, so both are reached through `crate::`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_url_data_plane::{
    control_at, given_configured_url_at, given_function, grant_public_access, router_on,
};
use crate::function_url_published_endpoint_is_dialable::{assert_an_own_address, dialled};

/// Where the function-URL configuration of one function is bound
/// (`smithy_query(query="operation", operation="GetFunctionUrlConfig")`: `/url`), and where
/// the list of them is (`ListFunctionUrlConfigs`: `/urls`).
const URL_URI: &str = "/2021-10-31/functions/{function}/url";
/// See [`URL_URI`].
const URLS_URI: &str = "/2021-10-31/functions/{function}/urls";

/// The emulator's own loopback endpoint, which a client that resolves no AWS hostname is
/// configured with.
const OWN_ENDPOINT: &str = "127.0.0.1:9297";

/// This service's own AWS endpoint host, which a client that resolves AWS's hostnames reaches
/// it at.
const SERVICE_HOST: &str = "lambda.us-east-1.amazonaws.com";

/// One function whose URL's published address every read below reports.
struct Backend {
    case: &'static str,
    function: &'static str,
    /// What the handler answers, so a dialled request is known to have reached THIS function.
    marker: &'static str,
    /// The endpoint the control-plane calls of this row are addressed at — the endpoint the
    /// client holding them is configured with.
    addressed_at: &'static str,
}

fn backends() -> Vec<Backend> {
    vec![
        Backend {
            case: "a client configured with the emulator's own loopback endpoint",
            function: "read-address-own-endpoint",
            marker: "OWN-ENDPOINT",
            addressed_at: OWN_ENDPOINT,
        },
        Backend {
            case: "a client that resolves AWS's own hosts",
            function: "read-address-aws-host",
            marker: "AWS-HOST",
            addressed_at: SERVICE_HOST,
        },
    ]
}

/// One operation that REPORTS the address of a function URL already created.
#[derive(Clone, Copy, Debug)]
enum Reader {
    /// `GetFunctionUrlConfig`, `GET /2021-10-31/functions/{FunctionName}/url`.
    Get,
    /// `UpdateFunctionUrlConfig`, `PUT /2021-10-31/functions/{FunctionName}/url`, restating
    /// the `AuthType` the URL already enforces: a write of the configuration reports the
    /// address too, and must report the one it was published at.
    Update,
    /// `ListFunctionUrlConfigs`, `GET /2021-10-31/functions/{FunctionName}/urls`, whose one
    /// entry is this URL's configuration.
    List,
}

/// The path a client appends below the reported value, and what the handler must then report
/// about the request it was handed: the path WITHIN the URL and the query beside it.
struct Appended {
    append: &'static str,
    reached: &'static str,
    query: &'static str,
}

/// One row: which operation reported the address, and the path the client then appended.
struct Read {
    case: &'static str,
    reader: Reader,
    appended: Appended,
}

fn reads() -> Vec<Read> {
    vec![
        Read {
            case: "GetFunctionUrlConfig, followed verbatim",
            reader: Reader::Get,
            appended: Appended {
                append: "",
                reached: "/",
                query: "",
            },
        },
        Read {
            case: "UpdateFunctionUrlConfig, with a nested path below it",
            reader: Reader::Update,
            appended: Appended {
                append: "orders/42",
                reached: "/orders/42",
                query: "",
            },
        },
        Read {
            case: "GetFunctionUrlConfig once that write landed, with a path carrying a query",
            reader: Reader::Get,
            appended: Appended {
                append: "orders?page=2",
                reached: "/orders",
                query: "page=2",
            },
        },
        Read {
            case: "the ListFunctionUrlConfigs entry, with a nested path below it",
            reader: Reader::List,
            appended: Appended {
                append: "status/live",
                reached: "/status/live",
                query: "",
            },
        },
    ]
}

/// The handler every backend runs: it reports the marker of the function it is, the path the
/// event carried and the query beside it, so every assertion below is about a document the
/// RUN produced.
///
/// Shared with `function_url_announced_address_is_the_one_served`, which drives the same
/// reporting handler over the configuration's lifecycle, so the two suites read one handler
/// rather than a copy each.
pub(crate) fn reporting_handler(marker: &str) -> String {
    format!(
        r#"
def lambda_handler(event, context):
    return {{
        "marker": "{marker}",
        "reached": event["rawPath"],
        "query": event.get("rawQueryString", ""),
    }}
"#
    )
}

/// The `FunctionUrl` `reader` reports for `backend`'s URL.
async fn reported(router: &MultiServiceRouter, backend: &Backend, read: &Read) -> String {
    let function = backend.function;
    let (method, uri, body, expected_status) = match read.reader {
        Reader::Get => (
            "GET",
            URL_URI.replace("{function}", function),
            Value::Null,
            200,
        ),
        Reader::Update => (
            "PUT",
            URL_URI.replace("{function}", function),
            json!({ "AuthType": "NONE" }),
            200,
        ),
        Reader::List => (
            "GET",
            URLS_URI.replace("{function}", function),
            Value::Null,
            200,
        ),
    };
    let case = read.case;
    let answer = control_at(router, backend.addressed_at, method, &uri, &body).await;
    assert_eq!(
        answer.status,
        expected_status,
        "case {:?}/{case:?}: the read must answer {expected_status}, got {}",
        backend.case,
        answer.summary()
    );
    let document = answer.json();
    let reported = match read.reader {
        Reader::List => document
            .get("FunctionUrlConfigs")
            .and_then(Value::as_array)
            .and_then(|configs| configs.first())
            .and_then(|config| config.get("FunctionUrl")),
        Reader::Get | Reader::Update => document.get("FunctionUrl"),
    }
    .and_then(Value::as_str);
    reported
        .unwrap_or_else(|| {
            panic!(
                "case {:?}/{case:?}: the read must report a FunctionUrl, got {}",
                backend.case,
                answer.text()
            )
        })
        .to_string()
}

/// RULE: every operation that reports a function URL's address reports the ONE address it was
/// published at, and that address is one this emulator answers at — so a client holding
/// nothing but what a read answered dials it and reaches the URL's own function, at the
/// reported root and at every path it appends below it.
#[tokio::test]
async fn every_read_reports_one_published_address_this_emulator_serves() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let backends = backends();
    let reads = reads();

    for backend in &backends {
        given_function(&router, backend.function, &reporting_handler(backend.marker)).await;
        let created = given_configured_url_at(
            &router,
            backend.addressed_at,
            backend.function,
            None,
            "NONE",
            &Value::Null,
        )
        .await;
        grant_public_access(&router, backend.function, None).await;
        // The address the CREATE published, as the value it answered carries it: the
        // reference every read below is held to.
        let published = format!("https://{}{}", created.host, created.base_path);

        for read in &reads {
            let case = format!("{} read by {}", backend.case, read.case);
            let reported = reported(&router, backend, read).await;
            assert_eq!(
                reported, published,
                "case {case:?}: every operation reporting a function URL's address must report \
                 the one it was published at, got {reported:?}"
            );
            let (authority, base) = assert_an_own_address(&case, &reported);

            let target = format!("{base}{}", read.appended.append);
            let served = dialled(&case, &authority, &target).await;
            assert_eq!(
                served.status, 200,
                "case {case:?}: the reported address must serve {target:?}, got {}",
                served.raw
            );
            let document: Value = serde_json::from_str(&served.body).unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: expected the function's own document, got {error}: {:?}",
                    served.body
                )
            });
            // (the member the handler reported, what the request it was handed must carry)
            let expected: &[(&str, &str)] = &[
                ("marker", backend.marker),
                ("reached", read.appended.reached),
                ("query", read.appended.query),
            ];
            for (member, want) in expected {
                let value = document.get(*member).and_then(Value::as_str);
                assert_eq!(
                    value,
                    Some(*want),
                    "case {case:?}: expected the handler to report {member} as {want:?}, got \
                     {value:?} in {:?}",
                    served.body
                );
            }
        }
    }
}
