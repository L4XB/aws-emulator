// SPDX-License-Identifier: CC0-1.0

//! Where the CAPTCHA application integration is PUBLISHED, and that the integration is
//! SERVED there — end to end over the wire.
//!
//! `ListAPIKeysResponse$ApplicationIntegrationURL` is "the CAPTCHA application integration
//! URL, for use in your JavaScript implementation" and
//! `GetWebACLResponse$ApplicationIntegrationURL` "the URL to use in SDK integrations"
//! (`smithy_query(query="doc",shape="ListAPIKeysResponse",member="ApplicationIntegrationURL")`):
//! an address a client LOADS the integration from — a script element in a page, a build step
//! that fetches it, a host allow-list entry something then loads from.
//!
//! The RULE asserted here: the member carries WAF's own integration host grammar — the
//! account's integration id as the leading host label, the Region of the namespace the call
//! addressed, and the label naming WHICH integration is published (`captcha-sdk` for the CAPTCHA
//! API, `sdk` for the intelligent-threat SDK) — written over an address of THIS EMULATOR: the
//! zone it may announce a name of its own in for the call that reported the member (the address
//! a forwarding front end states the client dialled, else the one the request states, else the
//! endpoint this process is served at) and the port that call was answered on. Behind it comes
//! the path the account's integration is served at: its integration id and the `/` a client
//! appends an entry point to, carried once in the CAPTCHA form and twice in the
//! intelligent-threat SDK one. A member whose whole purpose is to be FETCHED may not name a host
//! in AWS's own zone: that name resolves to the real service, or to nothing at all, for every
//! client of this emulator, so the integration could never be loaded from it.
//! Both halves are asserted on every row, because a published address whose path answers
//! nothing serves no integration however well-formed the URL is.
//!
//! The rows span what the rule generalises over — the address this process is served at (an
//! address literal, a named host, with and without a port, and no served port at all), the
//! host a client dialled (one naming a service, one of this emulator's own, another port),
//! what a forwarding front end states, and the Region the call was signed for, which the
//! published value names. Each row then LOADS the integration from the path the answer
//! published, and the entry points it serves are a table of their own.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::web_acl_lifecycle::visibility;

/// How many lowercase hex characters the account's integration id carries — the width the
/// recorded `ApplicationIntegrationURL` publishes it at, spelled out here independently of
/// the service's own constant.
const INTEGRATION_ID_LENGTH: usize = 12;

/// The zone AWS publishes its own client application integration in, which a URL this
/// emulator publishes must NOT name: a client of this emulator resolves nothing in it.
pub(crate) const AWS_INTEGRATION_ZONE: &str = "awswaf.com";

/// The Region most calls of this suite are signed for.
const TEST_REGION: &str = "us-west-2";

/// The base address the emulator of most rows is served at.
const SERVED_BASE: &str = "https://127.0.0.1:38081";

/// The authority that base names.
const SERVED_AUTHORITY: &str = "127.0.0.1:38081";

/// The `host[:port]` of this emulator's own the published integration labels stand in front of
/// for a call answered at [`SERVED_BASE`]: the zone a resolver answers with the interface this
/// emulator's listeners are bound on — an address literal names no zone — and the port it is
/// served on.
const SERVED_DOMAIN: &str = "localhost:38081";

/// The header a forwarding front end states the host a client dialled it at in.
const FORWARDED_HOST: &str = "x-forwarded-host";

/// The header it states the scheme in.
const FORWARDED_PROTO: &str = "x-forwarded-proto";

/// What one fetch of a published address answered.
#[derive(Debug)]
struct Fetched {
    status: u16,
    content_type: Option<String>,
    content_length: Option<String>,
    body: String,
}

/// One emulator with the wafv2 service mounted, served at a base address this suite names.
///
/// A harness of this suite's own rather than the shared one, because what is asserted here is
/// the ADDRESSING: each row chooses the host the client dialled, the headers a front end in
/// front of the emulator added, the Region the call is signed for, and the URL it then
/// fetches.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    /// One emulator served at `base`.
    fn served_at(base: &str) -> Self {
        let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // This suite exercises addressing, not SigV4: the `Authorization` header below is
        // present so the request ROUTES and names a Region, and is never verified.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_wafv2_awswaf_20190729::EmulatedService::new(engine),
        );
        router.set_url_base(
            ::smithy_server_runtime::EndpointUrl::parse(base).expect("a bare https base URL"),
        );
        Self { router }
    }

    /// One awsJson1_1 call to wafv2 signed for `region`, as a client that dialled `host` makes
    /// it, carrying the `forwarded` headers a front end in front of this emulator would have
    /// added. It must answer 200.
    async fn call(
        &self,
        region: &str,
        operation: &str,
        body: Value,
        host: &str,
        forwarded: &[(&str, &str)],
    ) -> Value {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLEWAFV2/20260101/{region}/wafv2/\
             aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
        );
        let mut builder = ::http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", host)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AWSWAF_20190729.{operation}"))
            .header("authorization", authorization);
        for (name, value) in forwarded {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(::bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = String::from_utf8_lossy(response.body()).into_owned();
        assert_eq!(
            status, 200,
            "{operation} must succeed, got status {status} and body {payload}"
        );
        serde_json::from_str(&payload).expect("a JSON response body")
    }

    /// A fetch of `url`, as the client that was handed it makes one: the URL dialled exactly
    /// as published, with the authority it names as the `Host`.
    async fn fetch(&self, method: &str, url: &str) -> Fetched {
        let authority = authority_of(url);
        let request = ::http::Request::builder()
            .method(method)
            .uri(url)
            .header("host", authority)
            .body(::bytes::Bytes::new())
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        };
        Fetched {
            status: response.status().as_u16(),
            content_type: header("content-type"),
            content_length: header("content-length"),
            body: String::from_utf8_lossy(response.body()).into_owned(),
        }
    }
}

/// The authority a URL names: what follows its `scheme://`, up to the path.
pub(crate) fn authority_of(url: &str) -> &str {
    let after_scheme = url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or_else(|| panic!("a published URL carries a scheme, got {url:?}"));
    after_scheme.split('/').next().unwrap_or(after_scheme)
}

/// The `ApplicationIntegrationURL` a `ListAPIKeys` answer published, for a client that
/// dialled `host` behind `forwarded` and signed for `region`.
async fn published_url(
    emulator: &Emulator,
    region: &str,
    host: &str,
    forwarded: &[(&str, &str)],
) -> String {
    let listed = emulator
        .call(
            region,
            "ListAPIKeys",
            json!({ "Scope": "REGIONAL" }),
            host,
            forwarded,
        )
        .await;
    listed["ApplicationIntegrationURL"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("the listing must report an ApplicationIntegrationURL, got {listed}")
        })
        .to_string()
}

/// The scheme, the authority and the path of `url`, as a published address carries them.
fn url_parts(url: &str, case: &str) -> (String, String, String) {
    let (scheme, rest) = url.split_once("://").unwrap_or_else(|| {
        panic!("case {case:?}: a published URL carries a scheme, got {url:?}")
    });
    match rest.find('/') {
        Some(start) => (
            scheme.to_string(),
            rest[..start].to_string(),
            rest[start..].to_string(),
        ),
        None => (scheme.to_string(), rest.to_string(), String::new()),
    }
}

/// What a published integration URL must be, beside the URL itself: the form WAF publishes its
/// client application integration under, written over an address of this emulator's own.
///
/// Shared with the sibling suites that read the same member, so one reading of the published
/// form covers every operation that reports it.
pub(crate) struct PublishedForm<'a> {
    /// The scheme the value is published under — the one the call was answered over.
    pub(crate) scheme: &'a str,
    /// The Region label behind the integration id: the Region of the namespace the call
    /// addressed.
    pub(crate) region: &'a str,
    /// The label naming WHICH integration is published: [`CAPTCHA_SDK_LABEL`] for the CAPTCHA
    /// API a key listing publishes, [`CHALLENGE_SDK_LABEL`] for the intelligent-threat SDK a
    /// web ACL read publishes.
    pub(crate) label: &'a str,
    /// The `host[:port]` of this emulator's own the published labels stand in front of: the
    /// zone it may announce a name of its own in, and the port the call was answered on.
    pub(crate) domain: &'a str,
    /// How many times the integration id appears in the published path: once for the CAPTCHA
    /// form, twice for the SDK one.
    pub(crate) id_segments: usize,
}

/// The label WAF publishes the CAPTCHA JavaScript integration under, spelled out here
/// independently of the service's own constant: the recorded value's third host label.
pub(crate) const CAPTCHA_SDK_LABEL: &str = "captcha-sdk";

/// The label it publishes the intelligent-threat (challenge) SDK under.
pub(crate) const CHALLENGE_SDK_LABEL: &str = "sdk";

/// The form a key listing publishes, for a call answered in `region` at `domain`: the CAPTCHA
/// integration, carrying the account's integration id once in its path.
pub(crate) fn captcha_form<'a>(region: &'a str, domain: &'a str) -> PublishedForm<'a> {
    PublishedForm {
        scheme: "https",
        region,
        label: CAPTCHA_SDK_LABEL,
        domain,
        id_segments: 1,
    }
}

/// The form a web ACL read publishes for a web ACL that integrates with its application: the
/// intelligent-threat SDK, carrying the integration id twice in its path.
pub(crate) fn sdk_form<'a>(region: &'a str, domain: &'a str) -> PublishedForm<'a> {
    PublishedForm {
        label: CHALLENGE_SDK_LABEL,
        id_segments: 2,
        ..captcha_form(region, domain)
    }
}

/// The integration id `url` carries, asserting the whole published form: the account's
/// integration id as the leading host label, then the Region, then the label naming which
/// integration, then an address of this emulator's own, over a path of that same id repeated
/// `form.id_segments` times with its trailing `/`.
pub(crate) fn asserted_published_form(url: &str, form: &PublishedForm<'_>, case: &str) -> String {
    let (scheme, authority, path) = url_parts(url, case);
    let id = path
        .trim_matches('/')
        .split('/')
        .next()
        .unwrap_or_default()
        .to_string();
    assert!(
        id.chars().count() == INTEGRATION_ID_LENGTH
            && id.chars().all(|digit| matches!(digit, '0'..='9' | 'a'..='f')),
        "case {case:?}: the first path segment must be the {INTEGRATION_ID_LENGTH}-character \
         lowercase hex integration id, got {path:?} in {url:?}"
    );
    // The whole published address, asserted as ONE string: WAF's host grammar over the address
    // this emulator answered the call at, and the id repeated as the published form carries it.
    let segments = vec![id.as_str(); form.id_segments].join("/");
    let PublishedForm {
        scheme: expected_scheme,
        region,
        label,
        domain,
        ..
    } = form;
    assert_eq!(
        url,
        format!("{expected_scheme}://{id}.{region}.{label}.{domain}/{segments}/"),
        "case {case:?}: the URL must carry WAF's integration host grammar over this emulator's \
         own address, got {url:?}"
    );
    // Read the other way round as well: the leading host label is the integration id the path
    // names, so a client that splits the host recovers the same integration.
    let labels: Vec<&str> = authority.split('.').collect();
    assert_eq!(
        (labels.first().copied(), labels.get(1).copied(), labels.get(2).copied()),
        (Some(id.as_str()), Some(*region), Some(*label)),
        "case {case:?}: the host must name the integration, the Region and which integration, \
         got {url:?}"
    );
    assert_eq!(
        &scheme, expected_scheme,
        "case {case:?}: the URL must be published over the scheme the call was answered over, \
         got {url:?}"
    );
    // A member a client FETCHES may not name AWS's own integration zone: nothing of it
    // resolves for a client of this emulator.
    assert!(
        !authority.contains(AWS_INTEGRATION_ZONE),
        "case {case:?}: the published address must be written over an address this emulator \
         answers on, got {url:?}"
    );
    id
}

/// Load the integration from the URL `url` an answer published, asserting that the address
/// serves it: the client script at the URL itself — which is the address a page loads the
/// integration from — and at each entry point WAF's client application integration is loaded
/// by. Every fetch dials the URL exactly as published, so what is asserted is that a client
/// holding it loads the integration.
async fn asserted_integration_is_served(emulator: &Emulator, url: &str, case: &str) {
    for address in [
        url.to_string(),
        format!("{url}jsapi.js"),
        format!("{url}challenge.js"),
    ] {
        let script = emulator.fetch("GET", &address).await;
        assert_eq!(
            script.status, 200,
            "case {case:?}: {address:?} must serve the integration script, got {script:?}"
        );
        assert_eq!(
            script.content_type.as_deref(),
            Some("text/javascript"),
            "case {case:?}: {address:?} must be served as a script, got {script:?}"
        );
        assert!(
            script.body.contains("AwsWafIntegration") && script.body.contains("AwsWafCaptcha"),
            "case {case:?}: {address:?} must serve the client integration, defining the \
             CAPTCHA API a page that loads jsapi.js reads and the challenge API a page that \
             loads challenge.js reads, got {script:?}"
        );
    }
}

/// The same integration, fetched at an authority of this emulator's own rather than at the
/// one the row's answer published: the path the URL names, at `authority`.
///
/// A client that resolves nothing but this emulator's endpoint has that address already, so
/// the integration the published URL names has to be loadable there too.
async fn asserted_integration_is_served_at(
    emulator: &Emulator,
    authority: &str,
    url: &str,
    case: &str,
) {
    let path = url
        .split_once("://")
        .and_then(|(_scheme, rest)| rest.split_once('/'))
        .map(|(_authority, path)| path.to_string())
        .unwrap_or_else(|| panic!("case {case:?}: the published URL must carry a path, got {url:?}"));
    let address = format!("https://{authority}/{path}jsapi.js");
    let script = emulator.fetch("GET", &address).await;
    assert!(
        script.status == 200
            && script.body.contains("AwsWafIntegration")
            && script.body.contains("AwsWafCaptcha"),
        "case {case:?}: {address:?} must serve the integration at this emulator's own \
         address, got {script:?}"
    );
}

/// One row: what it is, the base the emulator is served at, the Region the call is signed
/// for, the host the client dialled, the headers a front end added, and the scheme and
/// `host[:port]` of this emulator's own the published labels therefore stand in front of.
type AddressRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static str,
    &'static str,
);

/// The rows every assertion about WHERE the integration is published is read over: the
/// addresses a call can be answered at, which is the only thing the published value depends
/// on beside the Region.
///
/// Held once so the two operations that report the member — the key listing and the web ACL
/// read — are read over the SAME set of addresses: the member is composed from the request's
/// own address at both call sites, so neither may be spanned narrower than the other.
const ADDRESS_ROWS: &[AddressRow] = &[
    (
        "a client that dialled a host naming a service",
        SERVED_BASE,
        TEST_REGION,
        "wafv2.example.com",
        &[],
        "https",
        SERVED_DOMAIN,
    ),
    (
        "a client that dialled this emulator's own endpoint",
        SERVED_BASE,
        TEST_REGION,
        SERVED_AUTHORITY,
        &[],
        "https",
        SERVED_DOMAIN,
    ),
    (
        "a client that dialled another port than the one this process answers on",
        SERVED_BASE,
        TEST_REGION,
        "127.0.0.1:9443",
        &[],
        "https",
        "localhost:9443",
    ),
    (
        "the address a front end states the client dialled",
        SERVED_BASE,
        TEST_REGION,
        "wafv2.example.com",
        &[(FORWARDED_HOST, "10.0.0.5:8443")],
        "https",
        "localhost:8443",
    ),
    (
        "the scheme a front end states the client dialled over",
        SERVED_BASE,
        TEST_REGION,
        "wafv2.example.com",
        &[(FORWARDED_HOST, "10.0.0.5"), (FORWARDED_PROTO, "http")],
        "http",
        "localhost",
    ),
    (
        "an emulator served at a named host rather than an address literal",
        "https://wafv2-integration.invalid",
        TEST_REGION,
        "wafv2.example.com",
        &[],
        "https",
        "wafv2-integration.invalid",
    ),
    (
        "a call signed for another Region",
        SERVED_BASE,
        "eu-central-1",
        "wafv2.example.com",
        &[],
        "https",
        SERVED_DOMAIN,
    ),
];

/// RULE: the integration URL an answer publishes carries WAF's integration host grammar — the
/// account's integration id, the Region of the namespace the call addressed and the label
/// naming which integration — over an address of THIS EMULATOR that serves the integration at
/// the path the value names.
#[tokio::test]
async fn the_published_integration_url_is_served_at_the_path_it_names() {
    for (case, base, region, host, forwarded, scheme, domain) in ADDRESS_ROWS {
        let emulator = Emulator::served_at(base);
        let url = published_url(&emulator, region, host, forwarded).await;
        let id = asserted_published_form(
            &url,
            &PublishedForm {
                scheme,
                ..captcha_form(region, domain)
            },
            case,
        );
        asserted_integration_is_served(&emulator, &url, case).await;
        asserted_integration_is_served_at(&emulator, authority_of(base), &url, case).await;

        // The integration is the ACCOUNT's, so the same id whatever address the call was
        // answered at: what a call decides is where the integration is served from, not
        // which integration the value names.
        let again = published_url(&emulator, TEST_REGION, authority_of(base), &[]).await;
        let also = asserted_published_form(
            &again,
            &captcha_form(TEST_REGION, &published_domain_of(base)),
            case,
        );
        assert_eq!(
            also, id,
            "case {case:?}: the integration id is the account's, got {also:?} against {id:?}"
        );
    }
}

/// The `host[:port]` of this emulator's own the published labels stand in front of, for an
/// emulator served at `base` and reached at its own endpoint: the zone it may announce a name
/// of its own in — the loopback zone for an address literal, the served name itself for a name
/// an operator serves it under — and the port it is served on.
///
/// Spelled out here rather than read from the service, so the suite states the expected form
/// independently of the composition under test.
fn published_domain_of(base: &str) -> String {
    let authority = authority_of(base);
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|digit| digit.is_ascii_digit()) => {
            (host, Some(port))
        }
        _ => (authority, None),
    };
    let zone = match host.parse::<std::net::IpAddr>().is_ok() {
        true => "localhost",
        false => host,
    };
    match port {
        Some(port) => format!("{zone}:{port}"),
        None => zone.to_string(),
    }
}

/// RULE, read the other way round: the published URL decomposes into an authority this
/// emulator answers on, behind the labels WAF's grammar puts in front of it — never a host in
/// AWS's own integration zone — and a path whose single segment is the account's integration
/// id.
///
/// Read by decomposing the URL rather than by composing the expected one, so the form is
/// asserted twice over independently of [`asserted_published_form`]. The rows span the
/// address the emulator answers on — an address literal, a host an operator serves it under,
/// with and without a port, and no served port at all — and the Region the call was answered
/// in, which the published value names.
#[tokio::test]
async fn the_published_authority_is_an_address_this_emulator_answers_on() {
    // (case, the base the emulator is served at, the Region the call is signed for)
    let rows: &[(&str, &str, &str)] = &[
        ("an emulator served on a loopback address", SERVED_BASE, TEST_REGION),
        ("a call answered in another Region", SERVED_BASE, "eu-central-1"),
        (
            "a call answered in a Region of another partition",
            SERVED_BASE,
            "cn-north-1",
        ),
        (
            "an emulator served under a name of its own",
            "https://waf-front-door.internal:8443",
            TEST_REGION,
        ),
        (
            "an emulator served under a name of its own on no port",
            "https://waf-front-door.internal",
            TEST_REGION,
        ),
        (
            "an emulator served on no port at all",
            ::smithy_server_runtime::UNSERVED_URL_BASE,
            TEST_REGION,
        ),
    ];
    for (case, base, region) in rows {
        let emulator = Emulator::served_at(base);
        let url = published_url(&emulator, region, "wafv2.example.com", &[]).await;
        let (_scheme, authority, path) = url_parts(&url, case);
        let published_id = path.trim_matches('/').to_string();
        assert_eq!(
            published_id.chars().count(),
            INTEGRATION_ID_LENGTH,
            "case {case:?}: the single path segment is the account's integration id, got \
             {path:?} in {url:?}"
        );
        // The authority decomposes into WAF's own labels — the integration the path names, the
        // Region, the integration's label — and then the address this emulator answers on.
        let expected_labels = format!("{published_id}.{region}.{CAPTCHA_SDK_LABEL}.");
        assert_eq!(
            authority.strip_prefix(&expected_labels).map(str::to_string),
            Some(published_domain_of(base)),
            "case {case:?}: the published authority is WAF's integration host grammar over the \
             address this emulator answers on, got {authority:?} in {url:?}"
        );
        assert!(
            !authority.contains(AWS_INTEGRATION_ZONE),
            "case {case:?}: the published authority must not be a host in AWS's own \
             integration zone, which no client of this emulator resolves, got {authority:?}"
        );

        // The path identifies the integration AND leads to it: a client dialling the
        // published URL as published loads the integration.
        asserted_integration_is_served(&emulator, &url, case).await;
    }
}

/// RULE: the integration serves the entry points a page loads it by, and nothing else under
/// its address.
///
/// The rows span what the reading generalises over: the integration URL itself, the index
/// spelled out, each documented entry point, a script name the integration does not publish,
/// a path nested below it, and an address under an integration id that is not this account's.
#[tokio::test]
async fn the_integration_serves_the_entry_points_a_page_loads_it_by() {
    let emulator = Emulator::served_at(SERVED_BASE);
    let url = published_url(&emulator, TEST_REGION, SERVED_AUTHORITY, &[]).await;
    let id = asserted_published_form(&url, &captcha_form(TEST_REGION, SERVED_DOMAIN), "the URL");
    let elsewhere = format!(
        "https://{SERVED_AUTHORITY}/{}/jsapi.js",
        "0".repeat(INTEGRATION_ID_LENGTH)
    );

    // (case, the address fetched, whether the integration serves it)
    let rows: &[(&str, String, bool)] = &[
        ("the integration URL itself", url.clone(), true),
        ("the index naming the entry points", format!("{url}index.html"), true),
        ("the CAPTCHA JavaScript API", format!("{url}jsapi.js"), true),
        (
            "the challenge JavaScript API",
            format!("{url}challenge.js"),
            true,
        ),
        (
            "the SDK form of the same integration",
            format!("https://{SERVED_AUTHORITY}/{id}/{id}/challenge.js"),
            true,
        ),
        (
            "an entry point the integration does not publish",
            format!("{url}sdk.js"),
            false,
        ),
        (
            "a path nested below the integration",
            format!("{url}nested/jsapi.js"),
            false,
        ),
        (
            "an integration id that is not this account's",
            elsewhere,
            false,
        ),
    ];
    for (case, address, served) in rows {
        let answered = emulator.fetch("GET", address).await;
        assert_eq!(
            answered.status == 200,
            *served,
            "case {case:?}: fetching {address:?} must {} be served, got {answered:?}",
            if *served { "" } else { "not" }
        );
    }

    // A `HEAD` asks only what is there: the same answer without the body, still reporting
    // the document's own size.
    let script_url = format!("{url}jsapi.js");
    let fetched = emulator.fetch("GET", &script_url).await;
    let head = emulator.fetch("HEAD", &script_url).await;
    assert_eq!(
        (
            head.status,
            head.content_length.as_deref(),
            head.body.as_str()
        ),
        (200, fetched.content_length.as_deref(), ""),
        "case \"a HEAD of an entry point\": expected the GET's own status and length with no \
         body, got {head:?} against {fetched:?}"
    );

    // The integration is a document a client READS: a write to its address is not served as
    // one, and the integration is unchanged afterwards.
    let written = emulator.fetch("PUT", &script_url).await;
    assert_ne!(
        written.status, 200,
        "case \"a write to the integration's address\": expected it not to be served, got \
         {written:?}"
    );
    let after = published_url(&emulator, TEST_REGION, SERVED_AUTHORITY, &[]).await;
    assert_eq!(
        asserted_published_form(&after, &captcha_form(TEST_REGION, SERVED_DOMAIN), "after a write"),
        id,
        "case \"after a write\": the account's integration must be unchanged, got {after:?}"
    );
}

/// RULE, on the other operation that reports the member: the URL `GetWebACL` publishes for a
/// web ACL that integrates with its application is the same account integration in its SDK
/// form — the integration id twice — served at the path it names.
#[tokio::test]
async fn a_web_acl_read_publishes_the_same_served_integration() {
    let case = "a web ACL running a managed rule group that integrates with the application";
    let emulator = Emulator::served_at(SERVED_BASE);
    let name = "served-integration-acl";
    let host = SERVED_AUTHORITY;
    let created = emulator
        .call(
            TEST_REGION,
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": "REGIONAL",
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                // A web ACL integrates with its application either by having WAF inject the
                // SDK — which only a global-namespace web ACL may ask for
                // (`crate::challenge_sdk_injection_qualifying_rule`) — or by running a
                // managed rule group in a configuration that asks the application to run
                // WAF's own client SDK, which is what this row does so the read stays in one
                // Region.
                "Rules": crate::web_acl_application_integration::targeted_bot_control_rules(),
            }),
            host,
            &[],
        )
        .await;
    let id = created["Summary"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create must answer an Id, got {created}"))
        .to_string();

    let read = emulator
        .call(
            TEST_REGION,
            "GetWebACL",
            json!({ "Name": name, "Scope": "REGIONAL", "Id": id }),
            host,
            &[],
        )
        .await;
    let url = read["ApplicationIntegrationURL"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the read must report an URL, got {read}"));
    let integration = asserted_published_form(url, &sdk_form(TEST_REGION, SERVED_DOMAIN), case);
    asserted_integration_is_served(&emulator, url, case).await;

    // Both members name the ONE integration of the account, each in the form its own caller
    // loads: the CAPTCHA API from the listing, the SDK from the web ACL.
    let listed = published_url(&emulator, TEST_REGION, host, &[]).await;
    assert_eq!(
        asserted_published_form(&listed, &captcha_form(TEST_REGION, SERVED_DOMAIN), case),
        integration,
        "case {case:?}: both operations publish the account's one integration, got \
         {listed:?} against {url:?}"
    );
}

/// RULE, over the SET of addresses a call can be answered at and over BOTH operations that
/// report the member: every `ApplicationIntegrationURL` this service publishes is composed on
/// the base this emulator announced for the call that reported it — the address a forwarding
/// front end states the client dialled, else the one the request states, else the endpoint
/// this process is served at — and the integration is served at the path that URL names.
///
/// The rows are the ones every other reading of the published address is spanned over
/// ([`ADDRESS_ROWS`]), applied HERE to the web ACL read as well as to the key listing: the
/// address is a property of the REQUEST rather than of the operation, so one reading of it
/// covers both call sites and neither may fall back to a host of AWS's own — which is what a
/// client of this emulator resolves nothing in — for any address a call can arrive at.
#[tokio::test]
async fn every_published_member_names_the_address_the_call_was_answered_at() {
    for (case, base, region, host, forwarded, scheme, domain) in ADDRESS_ROWS {
        let emulator = Emulator::served_at(base);
        let name = "announced-integration-acl";
        // A web ACL that runs a managed rule group in a configuration asking the application
        // to run WAF's own client SDK, which is what makes the read report the member at all
        // (`crate::web_acl_application_integration`).
        let created = emulator
            .call(
                region,
                "CreateWebACL",
                json!({
                    "Name": name,
                    "Scope": "REGIONAL",
                    "DefaultAction": { "Allow": {} },
                    "VisibilityConfig": visibility(name),
                    "Rules": crate::web_acl_application_integration::targeted_bot_control_rules(),
                }),
                host,
                forwarded,
            )
            .await;
        let id = created["Summary"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create must answer an Id, got {created}"))
            .to_string();

        let read = emulator
            .call(
                region,
                "GetWebACL",
                json!({ "Name": name, "Scope": "REGIONAL", "Id": id }),
                host,
                forwarded,
            )
            .await;
        let sdk_url = read["ApplicationIntegrationURL"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the read must report an URL, got {read}"))
            .to_string();
        let sdk_integration = asserted_published_form(
            &sdk_url,
            &PublishedForm {
                scheme,
                ..sdk_form(region, domain)
            },
            case,
        );
        asserted_integration_is_served(&emulator, &sdk_url, case).await;

        // The same call address, read through the other operation that publishes the member:
        // the CAPTCHA form of the same account integration, over the same announced address.
        let listed = published_url(&emulator, region, host, forwarded).await;
        let captcha_integration = asserted_published_form(
            &listed,
            &PublishedForm {
                scheme,
                ..captcha_form(region, domain)
            },
            case,
        );
        asserted_integration_is_served(&emulator, &listed, case).await;
        assert_eq!(
            captcha_integration, sdk_integration,
            "case {case:?}: both operations publish the account's one integration, got \
             {listed:?} against {sdk_url:?}"
        );

        // Neither published address may name a host in AWS's own integration zone: a client
        // of this emulator resolves nothing there, so the integration could never be loaded.
        for (member, published) in [
            ("ListAPIKeys.ApplicationIntegrationURL", &listed),
            ("GetWebACL.ApplicationIntegrationURL", &sdk_url),
        ] {
            assert!(
                !authority_of(published).contains(AWS_INTEGRATION_ZONE),
                "case {case:?} / {member}: the published address must be written over an \
                 address this emulator answers on, got {published:?}"
            );
        }
    }
}
