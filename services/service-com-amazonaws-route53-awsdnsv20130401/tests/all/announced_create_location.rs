// SPDX-License-Identifier: CC0-1.0

//! Where a create's `Location` header points when this emulator is SERVED on a port of its
//! own — the configuration a client that FOLLOWS the header runs in.
//!
//! # The rule under test
//!
//! Every resource-creating operation of this API answers a required `Location` -> `ResourceURI`
//! bound to the `Location` header ("The unique URL representing the new hosted zone",
//! `smithy_query(query="operation",operation="CreateHostedZone")`), and a client DIALS that URL
//! next: it is the address the resource just created is read back and managed at. So the value
//! is rooted at the endpoint the request was ADDRESSED to — the address the client is already
//! talking to — and beneath that authority its path is the created resource's own path.
//!
//! Which authority that is, the suite drives through the service's whole surface rather than
//! through the reading alone: the address a forwarding front end states the client dialled, the
//! endpoint the request itself stated where that is an address of this deployment, and
//! otherwise the address this process is served at. A host naming ANOTHER service of AWS's own
//! is never announced, because a client following such a URL would reach the wrong server, or
//! leave this environment altogether, although the create succeeded; that leg is driven over
//! the reading itself in the state module's own tests, since the front door answers no request
//! addressed to another server's host at all.
//!
//! Whichever answers, the address is announced spelled exactly as the client wrote it: the
//! caller that follows the header is the caller that just dialled that authority, so the
//! authority it wrote, port included, is the one that answers its next request.
//!
//! The rows differ along what the rule generalises over: which of those three answers the
//! request earns, the form of the endpoint it states (this process's own served address, the
//! same interface on another port, the loopback interface by name, this service's published
//! endpoint host, nothing at all), and the host, port and scheme a front end states. Each row
//! is checked on THREE creates whose paths are shaped differently — a top-level resource
//! (`CreateHostedZone`), a nested one (`CreateKeySigningKey`) and a second top-level one
//! (`CreateReusableDelegationSet`) — because one builder words all of them, and the hosted
//! zone's URL is then FETCHED at the path it announces, which is what "dereferenceable" means.

use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::hosted_zone_records::create_zone_body;
use crate::key_signing_keys::{create_signing_kms_key, emulator_with_store};

/// The base URL a SERVED emulator reports for itself: the core publishes its data port as
/// `https://<dialable host>:<the port it bound>`, so the base names a loopback address and a
/// port. This is the configuration the rule is about — the one a client on this machine dials.
const SERVED_BASE: &str = "https://127.0.0.1:37443";

/// The base every URL announced for a client that dialled [`SERVED_BASE`] is rooted at: the
/// address that client wrote, port included, which is the one it resolved and was answered at.
const ANNOUNCED_BASE: &str = "https://127.0.0.1:37443";

/// This service's own published endpoint host: its `endpointPrefix` under the zone AWS
/// publishes its endpoints in (`smithy_query(query="service_info")` reports the prefix
/// `route53`), which is the host an SDK with no endpoint override addresses and the host the
/// front door resolves this service from.
const SERVICE_ENDPOINT: &str = "route53.amazonaws.com";

/// One HTTP exchange: the status, the `Location` header and the body.
struct Answer {
    status: u16,
    location: Option<String>,
    body: String,
}

/// Send one request carrying exactly `headers`, so a row states the endpoint it means and
/// nothing else states one for it.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &str,
    headers: &[(&str, &str)],
) -> Answer {
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header(http::header::CONTENT_TYPE, "application/xml");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(bytes::Bytes::from(body.to_owned()))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        location: response
            .headers()
            .get(http::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string),
        body: String::from_utf8_lossy(response.body()).to_string(),
    }
}

/// The contents of the first `<name>` element of `xml`, or a panic naming the case. Nested to
/// read a member of one element (`inner(case, &inner(case, body, "HostedZone"), "Id")`), so a
/// member name another element also carries cannot be read off the wrong one.
fn inner(case: &str, xml: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let after = xml
        .split_once(&open)
        .unwrap_or_else(|| panic!("case {case:?}: the body must carry {open}, got {xml}"))
        .1;
    after
        .split_once(&close)
        .unwrap_or_else(|| panic!("case {case:?}: the body must close {open}, got {xml}"))
        .0
        .to_string()
}

/// The `Location` a create answered, or a panic naming the case: the member is `@required`, so
/// a served create always carries it.
fn location(case: &str, answer: &Answer) -> String {
    answer
        .location
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: a create must answer a Location, got body {}", answer.body))
}

/// A SERVED emulator: this service and Key Management Service on one engine (a key-signing key
/// publishes the DNSSEC material of a customer managed key, so both are mounted), reporting
/// [`SERVED_BASE`] for itself as a process serving a data port does.
fn served_emulator() -> MultiServiceRouter {
    let (mut router, _engine) = emulator_with_store();
    router.set_url_base(EndpointUrl::parse(SERVED_BASE).expect("the served base must parse"));
    router
}

/// One row: the endpoint the request states, and the base the announced URL must be rooted at.
struct Row {
    case: &'static str,
    /// The headers the request carries — the endpoint it states, where it states one.
    headers: &'static [(&'static str, &'static str)],
    /// The `scheme://authority` every URL this request's creates announce has to carry.
    expected_base: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a client that dialled this process's own served address",
        headers: &[("host", "127.0.0.1:37443")],
        expected_base: ANNOUNCED_BASE,
    },
    Row {
        // The same interface as [`SERVED_BASE`], differing from it in the PORT alone: the
        // request was answered at the socket it names, so that socket is one this process
        // answers on whatever port the base it publishes for itself carries.
        case: "a client that dialled the served interface on another port",
        headers: &[("host", "127.0.0.1:37417")],
        expected_base: "https://127.0.0.1:37417",
    },
    Row {
        // The loopback interface by its reserved NAME (RFC 6761) rather than by address, on a
        // port of its own: the same interface this process's listeners are bound on.
        case: "a client that dialled the loopback interface by name",
        headers: &[("host", "localhost:42387")],
        expected_base: "https://localhost:42387",
    },
    Row {
        case: "a client that resolves this service's published endpoint host",
        headers: &[("host", SERVICE_ENDPOINT)],
        expected_base: "https://route53.amazonaws.com",
    },
    Row {
        case: "a request stating no endpoint at all",
        headers: &[],
        expected_base: ANNOUNCED_BASE,
    },
    Row {
        case: "a front end stating where the client dialled it",
        headers: &[
            ("host", "127.0.0.1:37443"),
            ("x-forwarded-host", "127.0.0.1"),
            ("x-forwarded-port", "8443"),
        ],
        expected_base: "https://127.0.0.1:8443",
    },
    Row {
        case: "a front end that terminated a plaintext hop",
        headers: &[
            ("host", "127.0.0.1:37443"),
            ("x-forwarded-host", "localhost:8080"),
            ("x-forwarded-proto", "http"),
        ],
        expected_base: "http://localhost:8080",
    },
];

/// RULE: the `Location` of every create is rooted at the endpoint the request was ADDRESSED to —
/// the one a front end states the client dialled, else the one the request stated where that
/// names something of this process, else the address this process is served at — with the
/// created resource's own path beneath it.
#[tokio::test]
async fn a_created_resource_is_announced_at_an_endpoint_this_emulator_answers_on() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = served_emulator();
        let kms_arn = create_signing_kms_key(&router, case).await;

        // 1. A top-level resource: the hosted zone the create minted.
        let created = call(
            &router,
            "POST",
            "/2013-04-01/hostedzone",
            &create_zone_body("announced.example.com", &format!("zone-{index}"), ""),
            row.headers,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: creating the hosted zone must be served, got {} with body {}",
            created.status, created.body
        );
        let zone_id =
            inner(case, &inner(case, &created.body, "HostedZone"), "Id").replace("/hostedzone/", "");
        let announced = location(case, &created);
        let expected = format!("{}/2013-04-01/hostedzone/{zone_id}", row.expected_base);
        assert_eq!(
            announced, expected,
            "case {case:?}: expected the hosted zone announced at {expected:?}, got {announced:?}"
        );

        // The path the header names is the one the zone is read back at, so a client that
        // follows the header reaches the resource the create made. The request is dispatched in
        // process, so what this asserts is the PATH beneath the announced authority; which
        // authority is announced is the assertion above.
        let path = announced
            .strip_prefix(row.expected_base)
            .unwrap_or_else(|| panic!("case {case:?}: {announced:?} must be rooted at the base"));
        let fetched = call(&router, "GET", path, "", row.headers).await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: the announced path {path:?} must serve the zone, got {} with body {}",
            fetched.status, fetched.body
        );
        assert!(
            fetched.body.contains(&zone_id),
            "case {case:?}: the announced path {path:?} must read back zone {zone_id:?}, got body {}",
            fetched.body
        );

        // 2. A NESTED resource: the key-signing key of that zone, whose path carries both the
        // zone's id and the key's own name.
        let key_name = "ksk_announced";
        let key = call(
            &router,
            "POST",
            "/2013-04-01/keysigningkey",
            &format!(
                "<CreateKeySigningKeyRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
                 <CallerReference>ksk-{zone_id}</CallerReference>\
                 <HostedZoneId>{zone_id}</HostedZoneId>\
                 <KeyManagementServiceArn>{kms_arn}</KeyManagementServiceArn>\
                 <Name>{key_name}</Name><Status>ACTIVE</Status>\
                 </CreateKeySigningKeyRequest>"
            ),
            row.headers,
        )
        .await;
        assert_eq!(
            key.status, 201,
            "case {case:?}: creating the key-signing key must be served, got {} with body {}",
            key.status, key.body
        );
        let announced = location(case, &key);
        let expected = format!(
            "{}/2013-04-01/keysigningkey/{zone_id}/{key_name}",
            row.expected_base
        );
        assert_eq!(
            announced, expected,
            "case {case:?}: expected the key announced at {expected:?}, got {announced:?}"
        );

        // 3. A second top-level resource, created through a different handler: one builder
        // words both, so both are rooted at the same base.
        let set = call(
            &router,
            "POST",
            "/2013-04-01/delegationset",
            &format!(
                "<CreateReusableDelegationSetRequest \
                 xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
                 <CallerReference>set-{zone_id}</CallerReference>\
                 </CreateReusableDelegationSetRequest>"
            ),
            row.headers,
        )
        .await;
        assert_eq!(
            set.status, 201,
            "case {case:?}: creating the delegation set must be served, got {} with body {}",
            set.status, set.body
        );
        let set_id = inner(case, &inner(case, &set.body, "DelegationSet"), "Id")
            .replace("/delegationset/", "");
        let announced = location(case, &set);
        let expected = format!("{}/2013-04-01/delegationset/{set_id}", row.expected_base);
        assert_eq!(
            announced, expected,
            "case {case:?}: expected the delegation set announced at {expected:?}, got \
             {announced:?}"
        );
    }
}

/// Every address of the loopback interface this test addresses a create at, each naming a PORT
/// other than [`SERVED_BASE`]'s, beside the authority announced for it: the two ends of the
/// range a TCP port is numbered in, a conventional alternate HTTPS port, an ephemeral port of
/// the kind a data port bound at zero lands on, and the interface written as its reserved name
/// (RFC 6761). The PORT travels in every row, and so does the SPELLING: the client is handed
/// back the authority it wrote. (The same interface written as an IPv6 literal is driven over
/// the reading itself in the state module's tests, because the front door resolves no service
/// from a bracketed host.)
const ADDRESSED_AUTHORITIES: &[(&str, &str)] = &[
    ("127.0.0.1:1", "127.0.0.1:1"),
    ("127.0.0.1:8443", "127.0.0.1:8443"),
    ("127.0.0.1:42387", "127.0.0.1:42387"),
    ("127.0.0.1:65535", "127.0.0.1:65535"),
    ("localhost:42387", "localhost:42387"),
];

/// RULE: the authority a create announces is the one its request was ADDRESSED at, the port
/// included, whenever that address is one of this deployment's — the base this process
/// publishes for itself answers only a request that addressed no endpoint of this deployment. A
/// process answers on every socket it has opened rather than only on the one base it publishes,
/// and the port is the client's own account of where it dialled, so the published base's port is
/// no reason to announce an address the client never dialled.
#[tokio::test]
async fn a_create_announces_the_address_its_request_was_addressed_at() {
    let router = served_emulator();
    let kms_arn = create_signing_kms_key(&router, "addressed authorities").await;
    for (index, (authority, announced_authority)) in ADDRESSED_AUTHORITIES.iter().enumerate() {
        let case = *authority;
        let headers: &[(&str, &str)] = &[("host", authority)];

        let created = call(
            &router,
            "POST",
            "/2013-04-01/hostedzone",
            &create_zone_body("addressed.example.com", &format!("addressed-{index}"), ""),
            headers,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: creating the hosted zone must be served, got {} with body {}",
            created.status, created.body
        );
        let zone_id = inner(case, &inner(case, &created.body, "HostedZone"), "Id")
            .replace("/hostedzone/", "");
        let announced = location(case, &created);
        let expected = format!("https://{announced_authority}/2013-04-01/hostedzone/{zone_id}");
        assert_eq!(
            announced, expected,
            "case {case:?}: expected the hosted zone announced at {expected:?}, got {announced:?}"
        );

        // The path the announced URL names is the one the zone is read back at, so a client
        // that follows the header reaches the resource the create made. The request is
        // dispatched in process, so what this asserts is the PATH beneath the authority; which
        // authority is announced is the assertion above.
        let fetched = call(
            &router,
            "GET",
            &format!("/2013-04-01/hostedzone/{zone_id}"),
            "",
            headers,
        )
        .await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: the announced path must serve the zone, got {} with body {}",
            fetched.status, fetched.body
        );

        // The nested create of the same request's endpoint is announced there too, so the
        // rule holds for every create of this service rather than for one of them.
        let key_name = format!("ksk_addressed_{index}");
        let key = call(
            &router,
            "POST",
            "/2013-04-01/keysigningkey",
            &format!(
                "<CreateKeySigningKeyRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
                 <CallerReference>ksk-{zone_id}</CallerReference>\
                 <HostedZoneId>{zone_id}</HostedZoneId>\
                 <KeyManagementServiceArn>{kms_arn}</KeyManagementServiceArn>\
                 <Name>{key_name}</Name><Status>ACTIVE</Status>\
                 </CreateKeySigningKeyRequest>"
            ),
            headers,
        )
        .await;
        assert_eq!(
            key.status, 201,
            "case {case:?}: creating the key-signing key must be served, got {} with body {}",
            key.status, key.body
        );
        let announced = location(case, &key);
        let expected = format!(
            "https://{announced_authority}/2013-04-01/keysigningkey/{zone_id}/{key_name}"
        );
        assert_eq!(
            announced, expected,
            "case {case:?}: expected the key announced at {expected:?}, got {announced:?}"
        );
    }
}

/// One hop: what a forwarding front end states about where the client dialled IT, and the base
/// every URL announced for that client has to be rooted at.
struct Hop {
    case: &'static str,
    /// The `host[:port]` the front end states the client dialled it at.
    forwarded_host: &'static str,
    /// The port it states separately, for a host that names none; empty when it states none.
    forwarded_port: &'static str,
    /// The scheme it states it presented; empty when it states none.
    forwarded_proto: &'static str,
    expected_base: &'static str,
}

/// The hops this test drives, differing along what the rule generalises over: the FORM of the
/// address the client dialled (a name in an operator's own zone, a single-label container name,
/// a name carrying no port, an address of another interface), whether the port is stated in the
/// host or on its own, the scheme the front end presented, and an endpoint host of AWS's own
/// naming a service that is not this one.
const HOPS: &[Hop] = &[
    Hop {
        case: "an alias in an operator's own zone",
        forwarded_host: "zones.internal.example:8443",
        forwarded_port: "",
        forwarded_proto: "",
        expected_base: "https://zones.internal.example:8443",
    },
    Hop {
        case: "the container name a client resolves this emulator by",
        forwarded_host: "aws-emulator",
        forwarded_port: "9297",
        forwarded_proto: "",
        expected_base: "https://aws-emulator:9297",
    },
    Hop {
        case: "a front end that terminated a plaintext hop",
        forwarded_host: "gateway.example.com",
        forwarded_port: "",
        forwarded_proto: "http",
        expected_base: "http://gateway.example.com",
    },
    Hop {
        case: "a front end reached at an address of another interface",
        forwarded_host: "198.51.100.7:8443",
        forwarded_port: "",
        forwarded_proto: "",
        expected_base: "https://198.51.100.7:8443",
    },
    Hop {
        // Another service's endpoint host is no address of this deployment to announce: the
        // endpoint the request itself was answered at stands instead.
        case: "a front end pointed at another service's endpoint host",
        forwarded_host: "kms.us-east-1.amazonaws.com",
        forwarded_port: "",
        forwarded_proto: "",
        expected_base: ANNOUNCED_BASE,
    },
];

/// RULE: a request that reached this emulator through a FRONT END is announced the address that
/// front end states the client dialled it at, whatever name that is — the client resolves that
/// name and nothing else, so it is the one address a URL handed to it leads back to — and only
/// an endpoint host of AWS's own naming another service is refused, because a client following
/// such a URL would be sent to a server that is not this one.
#[tokio::test]
async fn a_create_announces_the_address_a_front_end_states_the_client_dialled() {
    let router = served_emulator();
    let kms_arn = create_signing_kms_key(&router, "forwarded endpoints").await;
    for (index, hop) in HOPS.iter().enumerate() {
        let case = hop.case;
        // The front end re-addressed the request to the socket this process is served on, which
        // is what the `Host` field carries after the hop.
        let mut headers: Vec<(&str, &str)> = vec![
            ("host", "127.0.0.1:37443"),
            ("x-forwarded-host", hop.forwarded_host),
        ];
        if !hop.forwarded_port.is_empty() {
            headers.push(("x-forwarded-port", hop.forwarded_port));
        }
        if !hop.forwarded_proto.is_empty() {
            headers.push(("x-forwarded-proto", hop.forwarded_proto));
        }

        let created = call(
            &router,
            "POST",
            "/2013-04-01/hostedzone",
            &create_zone_body("forwarded.example.com", &format!("forwarded-{index}"), ""),
            &headers,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: creating the hosted zone must be served, got {} with body {}",
            created.status, created.body
        );
        let zone_id =
            inner(case, &inner(case, &created.body, "HostedZone"), "Id").replace("/hostedzone/", "");
        let announced = location(case, &created);
        let expected = format!("{}/2013-04-01/hostedzone/{zone_id}", hop.expected_base);
        assert_eq!(
            announced, expected,
            "case {case:?}: expected the hosted zone announced at {expected:?}, got {announced:?}"
        );

        // The nested create of the same request's endpoint is announced there too, so one hop
        // is read the same way by every create of this service.
        let key_name = format!("ksk_forwarded_{index}");
        let key = call(
            &router,
            "POST",
            "/2013-04-01/keysigningkey",
            &format!(
                "<CreateKeySigningKeyRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
                 <CallerReference>ksk-{zone_id}</CallerReference>\
                 <HostedZoneId>{zone_id}</HostedZoneId>\
                 <KeyManagementServiceArn>{kms_arn}</KeyManagementServiceArn>\
                 <Name>{key_name}</Name><Status>ACTIVE</Status>\
                 </CreateKeySigningKeyRequest>"
            ),
            &headers,
        )
        .await;
        assert_eq!(
            key.status, 201,
            "case {case:?}: creating the key-signing key must be served, got {} with body {}",
            key.status, key.body
        );
        let announced = location(case, &key);
        let expected = format!(
            "{}/2013-04-01/keysigningkey/{zone_id}/{key_name}",
            hop.expected_base
        );
        assert_eq!(
            announced, expected,
            "case {case:?}: expected the key announced at {expected:?}, got {announced:?}"
        );

        // The path the header names is the one the zone is read back at, so a client that
        // follows the announced URL reaches the resource the create made.
        let fetched = call(
            &router,
            "GET",
            &format!("/2013-04-01/hostedzone/{zone_id}"),
            "",
            &headers,
        )
        .await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: the announced path must serve the zone, got {} with body {}",
            fetched.status, fetched.body
        );
    }
}
