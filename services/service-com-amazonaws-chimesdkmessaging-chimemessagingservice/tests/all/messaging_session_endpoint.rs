// SPDX-License-Identifier: CC0-1.0

//! `GetMessagingSessionEndpoint`, end to end over HTTP.
//!
//! Every case drives a real restJson1 request through the `MultiServiceRouter` this crate's
//! service is mounted in — the `GET /endpoints/messaging-session` route with its
//! `network-type` query parameter in, the serialized response out — so nothing here passes by
//! reading the handler's Rust types directly.
//!
//! The rule under test, which is about no single network type and no single address this
//! emulator happens to be served at: a discovery operation publishes an address the CLIENT
//! then DIALS, and the client composes the session URI out of it — prefixing the websocket
//! scheme and appending the session path — so the published value is a BARE `host[:port]`
//! authority, with no scheme and no path, naming the endpoint this emulator answered the
//! request on. Reporting it changes nothing a later caller sees.
//!
//! The rows therefore span what that rule generalises over: every `NetworkType` the model
//! declares plus the request that names none, every shape of base the core can publish a
//! served emulator at, the hosts a client can address the emulator by — those that are
//! addresses of this process and those that are not — and the address a forwarding front end
//! states the client dialled IT at, which is the only statement of that address that survives
//! the hop.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::Value;
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::EmulatedService;
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

/// The route the operation is bound at (`smithy_query(query="operation",
/// operation="GetMessagingSessionEndpoint")`: `GET /endpoints/messaging-session`).
const ROUTE: &str = "/endpoints/messaging-session";

/// The scheme a client prefixes the published value with, and the path it appends, when it
/// composes the session URI it dials.
///
/// Stated here only so a case can assert the published value carries NEITHER of them: what
/// this service owes a client is the authority alone.
const WEBSOCKET_SCHEME: &str = "wss://";
/// The path a messaging session is dialled at, under the published authority — appended by the
/// client, so no published value carries it.
const SESSION_PATH: &str = "/connect";

/// The address this emulator is served at wherever a case is not varying it: a loopback host
/// and a port, which is what the core's own data port looks like. It is none of the hosts an
/// addressing case below sends, so an answer carrying one of those is read apart from this.
const SERVED_AT: &str = "https://127.0.0.1:29355";

/// The `host[:port]` of [`SERVED_AT`].
const SERVED_AUTHORITY: &str = "127.0.0.1:29355";

/// One address this emulator can be served at (`MultiServiceRouter::set_url_base`, which is
/// what the core sets from its data port), and the `host[:port]` a client reaches it by
/// there.
///
/// The rows span the bases the core publishes: a loopback bind with a port, a second port on
/// the same host (so no single value satisfies two rows), an IPv6 bind, a named host with a
/// port, and the base of an emulator served on no port at all
/// (`smithy_server_runtime::UNSERVED_URL_BASE`, reached in process).
const SERVING_CASES: &[(&str, &str)] = &[
    ("https://127.0.0.1:29355", "127.0.0.1:29355"),
    ("https://127.0.0.1:9297", "127.0.0.1:9297"),
    ("https://[::1]:8443", "[::1]:8443"),
    ("https://emulator.test:443", "emulator.test:443"),
    (smithy_server_runtime::UNSERVED_URL_BASE, "emulator.invalid"),
];

/// One host a CLIENT can address this emulator by that is NOT an address of this process — in
/// the request authority and the `Host` header.
///
/// None of these rows names the interface the core binds its listeners on, so none of them is
/// an address a session could be opened at; the published value is the address this emulator
/// is served at instead. The rows span the forms such a host takes: a name of the caller's
/// own, an AWS Chime SDK Messaging endpoint host, and another AWS service's endpoint host.
const FOREIGN_ADDRESSING_CASES: &[(&str, &str)] = &[
    ("a host name of the caller's own", "chat.example.net"),
    (
        "the AWS endpoint host of this service",
        "messaging-chime.us-east-1.amazonaws.com",
    ),
    (
        "another AWS service's endpoint host",
        "s3.us-east-1.amazonaws.com",
    ),
];

/// One host a client reaches THIS process at — an address of the interface the core binds its
/// listeners on — and the authority the answer must publish for a request that reached the
/// emulator there.
///
/// The published value is the address the request arrived on, port and all: that is the
/// endpoint the session is opened at, and it is the one a client configured with a local
/// endpoint is already talking to. The rows span the spellings such an address takes: the
/// address the emulator is served at, a second port on the same host, the IPv4 loopback range
/// past `127.0.0.1`, the reserved loopback NAME, and a bracketed IPv6 loopback literal.
const OWN_ADDRESSING_CASES: &[(&str, &str, &str)] = &[
    (
        "the address this emulator is served at",
        "127.0.0.1:29355",
        "127.0.0.1:29355",
    ),
    (
        "loopback on another port",
        "127.0.0.1:31987",
        "127.0.0.1:31987",
    ),
    (
        "another address of the IPv4 loopback range",
        "127.0.0.2:8443",
        "127.0.0.2:8443",
    ),
    ("the loopback name", "localhost:9297", "localhost:9297"),
    (
        "a bracketed IPv6 loopback literal",
        "[::1]:65535",
        "[::1]:65535",
    ),
];

/// Every `NetworkType` the model declares (`smithy_query(query="shape", shape="NetworkType")`:
/// `IPV4_ONLY`, `DUAL_STACK`), plus the request that names none — the member is optional.
const NETWORK_TYPE_CASES: &[(&str, Option<&str>)] = &[
    ("no network-type at all", None),
    ("IPV4_ONLY", Some("IPV4_ONLY")),
    ("DUAL_STACK", Some("DUAL_STACK")),
];

/// The most UTF-8 characters the published `Url` may carry: `UrlType` is `@length(0..4096)`
/// (`smithy_query(query="shape", shape="UrlType")`).
const MAX_URL_LENGTH: usize = 4096;

/// One answer, reduced to what the wire contract pins: the HTTP status and the JSON body.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// The published `Endpoint.Url`, or `None` when the answer carries no such member.
    fn published_url(&self) -> Option<&str> {
        self.body.get("Endpoint")?.get("Url")?.as_str()
    }

    /// The modelled error code, from the restJson1 `__type` discriminator.
    fn error_code(&self) -> &str {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
    }
}

/// The emulator under test: this one service mounted in the production router, served at one
/// address.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    /// An emulator served at `base` — the published URL the core hands its router when its
    /// data port starts, and so the address every value a handler publishes names.
    fn served_at(base: &str) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's own concern and is driven elsewhere.
        router.set_request_authentication(false);
        router.set_url_base(
            EndpointUrl::parse(base).unwrap_or_else(|| panic!("{base} is a usable endpoint base")),
        );
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    fn new() -> Self {
        Self::served_at(SERVED_AT)
    }

    /// `GetMessagingSessionEndpoint` as a client calls it: the modelled route, the
    /// `network-type` query parameter when the case names one, addressed to `host`.
    async fn get_endpoint(&self, network_type: Option<&str>, host: &str) -> Reply {
        self.get_endpoint_forwarded(network_type, host, &[]).await
    }

    /// [`Emulator::get_endpoint`] with the fields a forwarding front end writes when it
    /// re-addresses a client's request to this process, each as `(name, value)`.
    async fn get_endpoint_forwarded(
        &self,
        network_type: Option<&str>,
        host: &str,
        forwarded: &[(&str, &str)],
    ) -> Reply {
        let uri = match network_type {
            Some(network_type) => format!("https://{host}{ROUTE}?network-type={network_type}"),
            None => format!("https://{host}{ROUTE}"),
        };
        let mut builder = http::Request::builder()
            .method("GET")
            .uri(uri)
            .header("host", host)
            // The SigV4 credential scope is what routes a request to its service.
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/us-east-1/chime/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            );
        for (name, value) in forwarded {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(Bytes::new())
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }
}

/// Assert one answer publishes exactly `expected`, as a bare authority: no scheme, no path, no
/// query, and inside the modelled length bound.
fn assert_publishes(case: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        (reply.status, reply.published_url()),
        (200, Some(expected)),
        "case {case:?}: expected HTTP 200 publishing {expected:?}, got {} {:?}",
        reply.status,
        reply.body
    );
    let published = reply.published_url().unwrap_or_default();
    assert!(
        !published.contains("://") && !published.starts_with(WEBSOCKET_SCHEME),
        "case {case:?}: the published address must carry no URI scheme, got {published:?}"
    );
    assert!(
        !published.contains('/') && !published.contains('?') && !published.ends_with(SESSION_PATH),
        "case {case:?}: the published address must be a bare host authority with no path, \
         got {published:?}"
    );
    assert!(
        published.chars().count() <= MAX_URL_LENGTH,
        "case {case:?}: the published Url must stay inside the modelled {MAX_URL_LENGTH}-character \
         bound, got {} characters",
        published.chars().count()
    );
}

/// RULE: the published endpoint is the bare `host[:port]` of the address this emulator answers
/// on — whatever network type the request asked for, and wherever the emulator is served. A
/// caller that reached this emulator at a host of no address of this process is told the
/// address this process is served at.
#[tokio::test]
async fn the_published_endpoint_is_the_bare_authority_this_emulator_answers_on() {
    for (base, authority) in SERVING_CASES {
        let emulator = Emulator::served_at(base);
        for (addressing, host) in FOREIGN_ADDRESSING_CASES {
            for (name, network_type) in NETWORK_TYPE_CASES {
                let case = format!("served at {base} / reached by {addressing} / {name}");
                let reply = emulator.get_endpoint(*network_type, host).await;
                assert_publishes(&case, &reply, authority);
                let published = reply.published_url().unwrap_or_default();
                assert!(
                    !published.contains(host),
                    "case {case:?}: a host naming no address of this process must not be \
                     published, got {published:?}"
                );
            }
        }
    }
}

/// RULE: a client that reached this process at one of its own addresses is told that very
/// address — the endpoint the session is opened at — port and all, rather than another port
/// the deployment happens to be configured with.
#[tokio::test]
async fn the_published_endpoint_is_the_address_the_request_reached_this_emulator_at() {
    // Served at a port none of the rows below addresses, so an answer carrying the reached
    // address is read apart from the configured base.
    let emulator = Emulator::served_at("https://127.0.0.1:29355");
    for (addressing, host, expected) in OWN_ADDRESSING_CASES {
        for (name, network_type) in NETWORK_TYPE_CASES {
            let case = format!("reached at {addressing} / {name}");
            let reply = emulator.get_endpoint(*network_type, host).await;
            assert_publishes(&case, &reply, expected);
        }
    }
}

/// RULE: the address published is the one the CLIENT dialled, and behind a forwarding front
/// end that statement is the only one that survives the hop — a front end re-addressing the
/// request to this process replaces the client's `Host` with its own upstream — so what the
/// front end states outranks what the request states about itself.
///
/// The rows span how such a front end states the client's address: a host carrying its own
/// port, a host whose port is stated in the companion field, and a host that names a service
/// rather than an address of this emulator (where the front end's statement says nothing about
/// where this process answers, so the address the request itself reached is published).
#[tokio::test]
async fn the_published_endpoint_is_what_a_forwarding_front_end_states_the_client_dialled() {
    /// One forwarded request: the `Host` the request itself carries, the fields the front end
    /// wrote, and the authority the answer must publish.
    struct ForwardedCase {
        case: &'static str,
        host: &'static str,
        forwarded: &'static [(&'static str, &'static str)],
        expected: &'static str,
    }

    let emulator = Emulator::served_at(SERVED_AT);
    let rows = [
        ForwardedCase {
            case: "the front end states a host carrying its own port",
            host: SERVED_AUTHORITY,
            forwarded: &[("x-forwarded-host", "127.0.0.1:44301")],
            expected: "127.0.0.1:44301",
        },
        ForwardedCase {
            case: "the front end states the port beside the host",
            host: SERVED_AUTHORITY,
            forwarded: &[
                ("x-forwarded-host", "localhost"),
                ("x-forwarded-port", "44302"),
            ],
            expected: "localhost:44302",
        },
        ForwardedCase {
            case: "the front end states a host that names a service",
            host: "127.0.0.1:44303",
            forwarded: &[("x-forwarded-host", "messaging-chime.us-east-1.amazonaws.com")],
            expected: "127.0.0.1:44303",
        },
    ];
    for row in rows {
        for (name, network_type) in NETWORK_TYPE_CASES {
            let labelled = format!("{} / {name}", row.case);
            let reply = emulator
                .get_endpoint_forwarded(*network_type, row.host, row.forwarded)
                .await;
            assert_publishes(&labelled, &reply, row.expected);
        }
    }
}

/// RULE: a discovery read reports and changes nothing, so the same call answers the same
/// address however many times it is made, and in whatever order the network types are asked
/// for.
#[tokio::test]
async fn repeating_the_call_publishes_the_same_address() {
    let emulator = Emulator::new();
    let mut answered = Vec::new();
    for round in 0..2 {
        for (name, network_type) in NETWORK_TYPE_CASES.iter().rev() {
            let case = format!("round {round} / {name}");
            let reply = emulator.get_endpoint(*network_type, SERVED_AUTHORITY).await;
            assert_publishes(&case, &reply, SERVED_AUTHORITY);
            answered.push(reply.published_url().unwrap_or_default().to_string());
        }
    }
    assert!(
        answered.windows(2).all(|pair| pair[0] == pair[1]),
        "every call must publish one address, got {answered:?}"
    );
}

/// RULE: a `network-type` outside the catalog the model declares breaks a modelled
/// constraint, so the request boundary refuses it with HTTP 400 `ValidationException` before
/// the handler runs — it is not served as though the member had been left out.
///
/// The rows are the tokens next to the catalog: a value of the right shape that the enum does
/// not carry, a lower-cased spelling of one it does, and an empty value.
#[tokio::test]
async fn a_network_type_outside_the_modelled_catalog_is_refused() {
    let emulator = Emulator::new();
    for network_type in ["IPV6_ONLY", "dual_stack", ""] {
        let reply = emulator
            .get_endpoint(Some(network_type), SERVED_AUTHORITY)
            .await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (400, "ValidationException"),
            "case {network_type:?}: expected HTTP 400 ValidationException, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}
