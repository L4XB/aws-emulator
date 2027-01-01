// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the ADDRESSES a CloudWatchOmni domain is announced at —
//! `Domain.domainEndpointUrl` ("The HTTPS endpoint URL for accessing the domain") and every
//! `Domain.customEndpointUrls` entry ("Additional endpoint URLs derived from the domain
//! name").
//!
//! The RULE this suite asserts: both members carry the identity they belong to — the domain's
//! id for `domainEndpointUrl`, the domain's name for each `customEndpointUrls` entry — as the
//! LEFTMOST HOST LABEL over the ONE suffix the address the request reached this emulator at
//! names: that address's own name where this emulator was reached at a NAME, and the zone RFC
//! 6761 reserves for the loopback interface the core binds its listeners on (`localhost` and
//! every name under it) where it was reached at an ADDRESS LITERAL or at one of AWS's own hosts,
//! neither of which is a zone of this emulator's to name. Either way the port the request was
//! dialled on travels with it, and nothing of the identity sits in the path. It follows that
//!
//! * the announced address FOLLOWS the request: a caller reached at one address of this
//!   emulator is handed the suffix that address names, and never a zone AWS serves;
//! * every operation that reports a domain (the create, the read, the patch) announces one
//!   pair of addresses per address this emulator answers on, and a read leaves the record
//!   alone;
//! * the announced address is one this emulator SERVES: a fetch of it renders the stored
//!   domain, and an address of the same shape naming a domain this emulator does not hold
//!   renders no domain. The same page is answered under this service's own plane path, which is
//!   how a client that resolves nothing but this emulator's own endpoint reaches it.
//!
//! Each row of each table differs along what the rule generalises over — the form the
//! request carried its host in (a `Host` header, an absolute-form target, neither), the
//! address shapes a client reaches an emulator on (an IPv4 address, a loopback name, a
//! bracketed IPv6 literal, a name with no port), a host naming the service itself, and which
//! of the two endpoint members is read. Every assertion names its case and the actual value.

use std::sync::Arc;

use aws_smithy_schema::codec::{Codec, FinishSerializer};
use aws_smithy_schema::serde::ShapeSerializer;
use aws_smithy_schema_server::{CborCodec, DeserializableStruct};
use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, Service,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::create_domain::CreateDomain;
use omni::ops::get_domain::GetDomain;
use omni::ops::types::{
    CreateDomainInput, Domain, GetDomainInput, GetDomainOutput, UpdateDomainInput,
    GET_DOMAIN_INPUT_SCHEMA,
};
use omni::ops::update_domain::UpdateDomain;

/// The region the suite signs for.
pub(crate) const REGION: &str = "us-west-2";

/// The base URL this emulator announces an address of its own at when a request reached it at
/// no address of its own at all — a caller that addressed one of AWS's own hosts, or an
/// in-process call — on an emulator served on no port, which is how this suite's harness
/// stands it up. `smithy_server_runtime::UNSERVED_URL_BASE` is that base: a name RFC 6761
/// reserves so that nothing resolves it, which is the truth about such a deployment.
pub(crate) const UNSERVED_BASE: &str = "https://emulator.invalid";

/// The reserved path a domain's endpoint is ALSO answered BY ID at, for a client that resolves
/// nothing but the one endpoint URL it is configured with: the namespace segment this tree
/// reserves for a data plane, this service's own plane and the addressing that says an id
/// follows. It is answered beside the announced host and announced by nothing.
///
/// Written out here rather than read off the code under test, so the suite states the
/// addressing it expects.
pub(crate) const DOMAIN_BY_ID_PATH: &str = "/_aws/cloudwatch-omni/domain";

/// The same path for a domain addressed BY NAME, which is what `customEndpointUrls` is
/// "derived from the domain name" means on such an address.
pub(crate) const DOMAIN_BY_NAME_PATH: &str = "/_aws/cloudwatch-omni/domain-name";

/// The request parts a row drives its calls with: a SigV4 credential scope naming this
/// service and the Region the handlers record, the request target `uri`, and the `Host`
/// header the client stated, when it stated one.
pub(crate) fn signed_parts(host: Option<&str>, uri: &str) -> http::request::Parts {
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(uri)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/cloudwatch/aws4_request, \
                 SignedHeaders=host, Signature=emulator"
            ),
        );
    if let Some(host) = host {
        builder = builder.header("host", host);
    }
    let (parts, ()) = builder
        .body(())
        .expect("a well-formed request")
        .into_parts();
    parts
}

/// The modelled request target this service's operations are addressed at.
pub(crate) const MODELLED_TARGET: &str = "/service/CloudWatchOmniFrontend/operation/Unused";

/// One emulator: one shared engine and the service mounted on a router, driven through
/// whichever request parts a case hands it.
///
/// Shared with the sibling suites that drive the same addresses
/// (`crate::domain_endpoint_identity_label`), so one harness stands up one emulator.
pub(crate) struct Omni {
    engine: Arc<engine::InMemoryEngine>,
    service: omni::EmulatedService<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Omni {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        // The router's service and the operations constructed below hold the SAME engine, so
        // both front doors read and write one store.
        router.register_service(omni::EmulatedService::new(Arc::clone(&engine)));
        Self {
            service: omni::EmulatedService::new(Arc::clone(&engine)),
            engine,
            router,
        }
    }

    fn ctx<'a>(&'a self, parts: &'a http::request::Parts) -> OperationContext<'a> {
        OperationContext::new(
            parts,
            self.service.definition().identity(),
            EmbeddedEmulator::from_router(self.router.clone()),
        )
    }

    /// The account's domain, created through the handler that persists it, for a request
    /// carrying `parts`.
    pub(crate) async fn create_domain(&self, parts: &http::request::Parts, name: &str) -> Domain {
        CreateDomain::new(Arc::clone(&self.engine))
            .handle(
                CreateDomainInput {
                    name: name.to_string(),
                    identity_providers: vec!["IAM".to_string()],
                    client_token: Some(format!("token-{name}")),
                    ..Default::default()
                },
                &self.ctx(parts),
            )
            .await
            .unwrap_or_else(|error| panic!("case {name:?}: the domain create failed: {error:?}"))
            .domain
    }

    pub(crate) async fn get_domain(&self, parts: &http::request::Parts, domain_id: &str) -> Domain {
        GetDomain::new(Arc::clone(&self.engine))
            .handle(
                GetDomainInput {
                    domain_id: domain_id.to_string(),
                },
                &self.ctx(parts),
            )
            .await
            .unwrap_or_else(|error| panic!("GetDomain({domain_id}) failed: {error:?}"))
            .domain
    }

    pub(crate) async fn rename_domain(
        &self,
        parts: &http::request::Parts,
        domain_id: &str,
        name: &str,
    ) -> Domain {
        UpdateDomain::new(Arc::clone(&self.engine))
            .handle(
                UpdateDomainInput {
                    domain_id: domain_id.to_string(),
                    name: Some(name.to_string()),
                    ..Default::default()
                },
                &self.ctx(parts),
            )
            .await
            .unwrap_or_else(|error| panic!("UpdateDomain({domain_id}) failed: {error:?}"))
            .domain
    }

    /// Dispatch one GET (or HEAD) over HTTP through the router, as a client HOLDING an
    /// announced endpoint URL and a credential does: the URL as it was handed out, and the
    /// SigV4 credential every caller of this emulator signs with — a domain is reached
    /// through an authenticated session, so this is the fetch that is answered the domain.
    pub(crate) async fn fetch(&self, method: &str, url: &str) -> (u16, String, String) {
        self.dispatch(self.request(method, url, None, true)).await
    }

    /// [`Self::fetch`] for a client that presents NO credential at all.
    pub(crate) async fn fetch_unsigned(&self, method: &str, url: &str) -> (u16, String, String) {
        self.dispatch(self.request(method, url, None, false)).await
    }

    /// Dispatch one GET (or HEAD) the way a client that RESOLVED an announced host sends it:
    /// an origin-form target and the announced `host[:port]` in the `Host` header, which is
    /// what reaches this emulator over the wire once the name resolves to the interface it is
    /// bound on. Presents a credential, like [`Self::fetch`].
    pub(crate) async fn fetch_at_host(
        &self,
        method: &str,
        host: &str,
        path: &str,
    ) -> (u16, String, String) {
        self.dispatch(self.request(method, path, Some(host), true))
            .await
    }

    /// [`Self::fetch_at_host`] for a client that presents NO credential at all.
    pub(crate) async fn fetch_at_host_unsigned(
        &self,
        method: &str,
        host: &str,
        path: &str,
    ) -> (u16, String, String) {
        self.dispatch(self.request(method, path, Some(host), false))
            .await
    }

    /// One fetch: the method, the target, the `Host` header when the caller resolved a name,
    /// and whether it presents a credential.
    fn request(
        &self,
        method: &str,
        uri: &str,
        host: Option<&str>,
        signed: bool,
    ) -> http::Request<bytes::Bytes> {
        let mut builder = http::Request::builder().method(method).uri(uri);
        if let Some(host) = host {
            builder = builder.header("host", host);
        }
        if signed {
            builder = builder.header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/cloudwatch/aws4_request, \
                     SignedHeaders=host, Signature=emulator"
                ),
            );
        }
        builder
            .body(bytes::Bytes::new())
            .expect("a well-formed fetch")
    }

    /// The status, the media type and the body of one dispatched request.
    async fn dispatch(&self, request: http::Request<bytes::Bytes>) -> (u16, String, String) {
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let media_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        (
            status,
            media_type,
            String::from_utf8_lossy(response.body()).to_string(),
        )
    }

    /// `GetDomain` over the rpcv2Cbor wire through the router, for a request whose `Host`
    /// header the row chose — the path a real client takes.
    async fn get_domain_over_the_wire(&self, host: &str, domain_id: &str) -> Domain {
        let codec = CborCodec::default();
        let mut serializer = codec.create_serializer();
        serializer
            .write_struct(
                GET_DOMAIN_INPUT_SCHEMA,
                &GetDomainInput {
                    domain_id: domain_id.to_string(),
                },
            )
            .expect("the input shape serializes");
        let request = http::Request::builder()
            .method("POST")
            .uri("/service/CloudWatchOmniFrontend/operation/GetDomain")
            .header("content-type", "application/cbor")
            .header("smithy-protocol", "rpc-v2-cbor")
            .header("host", host)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/cloudwatch/aws4_request, \
                     SignedHeaders=host, Signature=emulator"
                ),
            )
            .body(bytes::Bytes::from(serializer.finish()))
            .expect("a well-formed rpcv2Cbor request");
        let response = self.router.dispatch(request).await;
        assert_eq!(
            response.status().as_u16(),
            200,
            "case {host:?}: GetDomain over the wire answered {}: {:?}",
            response.status(),
            String::from_utf8_lossy(response.body())
        );
        let body = response.body().clone();
        let mut deserializer = codec.create_deserializer(&body);
        GetDomainOutput::deserialize(&mut deserializer)
            .expect("the output deserializes")
            .domain
    }
}

/// The addresses a request reaches this emulator at, each paired with the BASE its answer must
/// announce the domain on: the address the request itself carried, where it carried one of
/// this emulator's own, and the base an emulator served on no port reports for a caller that
/// reached no address of its own ([`UNSERVED_BASE`]).
///
/// The rows span what the rule generalises over: an IP literal with a port, a loopback name on
/// another port, a bracketed IPv6 literal, an address with no port, a second address of the
/// interface, an absolute-form target carrying no header, one of AWS's own hosts (which is what
/// an in-process call of another service addresses), any other named host, and no host at all.
///
/// A host that names a SERVICE is not an address of this emulator's — the front door's own host
/// reader takes the first label of any name but a loopback one
/// (`emulator_server::service_from_host`) — so those rows are announced the served base.
///
/// Rows: (case, the `Host` header the request carried, the request target, the announced base).
pub(crate) fn reached_addresses() -> Vec<(&'static str, Option<&'static str>, &'static str, String)>
{
    vec![
        (
            "an IPv4 literal with a port",
            Some("127.0.0.1:9297"),
            MODELLED_TARGET,
            "https://127.0.0.1:9297".to_string(),
        ),
        (
            "the loopback name on another port",
            Some("localhost:19297"),
            MODELLED_TARGET,
            "https://localhost:19297".to_string(),
        ),
        (
            "a bracketed IPv6 literal",
            Some("[::1]:443"),
            MODELLED_TARGET,
            "https://[::1]:443".to_string(),
        ),
        (
            "an address with no port",
            Some("127.0.0.1"),
            MODELLED_TARGET,
            "https://127.0.0.1".to_string(),
        ),
        (
            "another loopback address of the interface",
            Some("127.0.0.2:19297"),
            MODELLED_TARGET,
            "https://127.0.0.2:19297".to_string(),
        ),
        (
            "an absolute-form target and no header",
            None,
            "https://192.0.2.10:8443/service/CloudWatchOmniFrontend/operation/Unused",
            "https://192.0.2.10:8443".to_string(),
        ),
        (
            "a caller that addressed one of AWS's own hosts",
            Some("cloudwatch-omni.us-west-2.amazonaws.com"),
            MODELLED_TARGET,
            UNSERVED_BASE.to_string(),
        ),
        (
            "a caller that addressed some other named host",
            Some("omni.endpoint.example.test:8443"),
            MODELLED_TARGET,
            UNSERVED_BASE.to_string(),
        ),
        (
            "no host at all",
            None,
            MODELLED_TARGET,
            UNSERVED_BASE.to_string(),
        ),
    ]
}

/// The scheme and the `host[:port]` of `base`, as a client dialling it reads them.
pub(crate) fn scheme_and_authority(case: &str, base: &str) -> (String, String) {
    let (scheme, authority) = base
        .split_once("://")
        .unwrap_or_else(|| panic!("case {case:?}: {base:?} carries no scheme"));
    (scheme.to_string(), authority.to_string())
}

/// Whether `authority` names an ADDRESS rather than a name — the authority a label cannot be
/// prefixed to, since no resolver answers `<label>.<address>`.
pub(crate) fn authority_is_an_address(authority: &str) -> bool {
    authority_host(authority).parse::<std::net::IpAddr>().is_ok()
        || authority_host(authority).is_empty()
}

/// The host of `authority`, with any userinfo, port, brackets and IPv6 zone id removed — the
/// name part a resolver is asked for.
fn authority_host(authority: &str) -> &str {
    let without_userinfo = authority.rsplit('@').next().unwrap_or(authority);
    // A bracketed IPv6 literal carries its own colons inside the brackets, so its host is what
    // sits between them; any other authority is split on the port separator.
    let host = match without_userinfo.split_once(']') {
        Some((bracketed, _port)) => bracketed.trim_start_matches('['),
        None => without_userinfo
            .split(':')
            .next()
            .unwrap_or(without_userinfo),
    };
    // A zone id is part of no DNS name.
    host.split('%').next().unwrap_or(host)
}

/// The port `authority` names, when it names one.
fn authority_port(authority: &str) -> Option<&str> {
    let without_userinfo = authority.rsplit('@').next().unwrap_or(authority);
    let after_host = match without_userinfo.find(']') {
        Some(end) => &without_userinfo[end + 1..],
        None => without_userinfo,
    };
    after_host
        .rsplit_once(':')
        .map(|(_host, port)| port)
        .filter(|port| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The name RFC 6761 reserves for the loopback interface the core binds its listeners on.
pub(crate) const LOOPBACK_ZONE: &str = "localhost";

/// The zones AWS publishes its OWN service endpoints in, which are no names of this emulator's
/// (`service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES` — the partitions'
/// `dnsSuffix` and the short-form suffixes).
pub(crate) const AWS_ENDPOINT_ZONES: [&str; 4] =
    ["amazonaws.com", "amazonaws.com.cn", "api.aws", "on.aws"];

/// The SUFFIX an identity label sits over on an emulator reached at `base`, spelled out by this
/// suite rather than read off the code under test: the reached host's own name where that host
/// is a NAME, and the name RFC 6761 reserves for the loopback interface where it is an ADDRESS
/// LITERAL or a host AWS publishes its own endpoints at — carrying, either way, the port the
/// request was dialled on.
pub(crate) fn announced_suffix(case: &str, base: &str) -> String {
    let (_scheme, authority) = scheme_and_authority(case, base);
    let host = authority_host(&authority).to_ascii_lowercase();
    let names_an_aws_endpoint = AWS_ENDPOINT_ZONES
        .iter()
        .any(|zone| host == *zone || host.ends_with(&format!(".{zone}")));
    let zone = match authority_is_an_address(&authority) || names_an_aws_endpoint {
        true => LOOPBACK_ZONE.to_string(),
        false => host,
    };
    match authority_port(&authority) {
        Some(port) => format!("{zone}:{port}"),
        None => zone,
    }
}

/// The address a domain's `domainEndpointUrl` must be announced at, on an emulator reached at
/// `base`: the domain's ID as the leftmost host label over the suffix that base names.
pub(crate) fn expected_id_endpoint(case: &str, base: &str, domain_id: &str) -> String {
    expected_endpoint(case, base, domain_id)
}

/// The same for a `customEndpointUrls` entry, which carries the domain's NAME.
pub(crate) fn expected_name_endpoint(case: &str, base: &str, name: &str) -> String {
    expected_endpoint(case, base, name)
}

/// The address `identity` must be announced at, on an emulator reached at `base`, spelled out
/// by this suite rather than read off the code under test: the identity as the LEFTMOST host
/// label over the suffix that base names ([`announced_suffix`]), addressing the root of that
/// host with no path at all.
pub(crate) fn expected_endpoint(case: &str, base: &str, identity: &str) -> String {
    let (scheme, _authority) = scheme_and_authority(case, base);
    format!("{scheme}://{identity}.{}", announced_suffix(case, base))
}

/// Assert that `domain` announces both endpoint members with the identity each belongs to as the
/// LEFTMOST HOST LABEL over the ONE suffix the address the request reached this emulator at
/// names, and nothing of either identity in a path.
pub(crate) fn assert_announced_on(case: &str, domain: &Domain, base: &str) {
    let expected_id_endpoint = expected_id_endpoint(case, base, &domain.domain_id);
    assert_eq!(
        domain.domain_endpoint_url, expected_id_endpoint,
        "case {case:?}: expected domainEndpointUrl {expected_id_endpoint:?}, got {:?}",
        domain.domain_endpoint_url
    );
    let name = domain
        .name
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: the created domain reports its name"));
    let expected_custom = vec![expected_name_endpoint(case, base, &name)];
    let custom = domain.custom_endpoint_urls.clone().unwrap_or_default();
    assert_eq!(
        custom, expected_custom,
        "case {case:?}: expected customEndpointUrls {expected_custom:?}, got {custom:?}"
    );
    let expected = announced_suffix(case, base);
    for (member, url) in [
        ("domainEndpointUrl", &domain.domain_endpoint_url),
        ("customEndpointUrls[0]", &custom[0]),
    ] {
        let announced = announced_authority_of(case, url);
        assert!(
            announced.ends_with(&expected),
            "case {case:?}: {member} sits on the one address this emulator was reached at \
             ({base:?} -> {expected:?}), got {url:?}"
        );
    }
}

/// The `host[:port]` an announced URL addresses, read as a client dialling it would.
pub(crate) fn announced_authority_of(case: &str, url: &str) -> String {
    let (_scheme, rest) = url
        .split_once("://")
        .unwrap_or_else(|| panic!("case {case:?}: {url:?} carries no scheme"));
    rest.split('/').next().unwrap_or_default().to_string()
}

/// RULE: both endpoint members are announced on the address the request reached this emulator
/// at, each carrying the identity it belongs to, whichever shape that address has and
/// whichever form the request carried it in.
#[tokio::test]
async fn every_operation_announces_the_address_the_request_reached() {
    // Rows differ along the form the host arrived in and the address shape it named — see
    // [`reached_addresses`].
    for (case, host, uri, base) in reached_addresses() {
        // One emulator per row: an account holds at most one domain, so each row creates its
        // own.
        let omni = Omni::new();
        let parts = signed_parts(host, uri);
        let created = omni.create_domain(&parts, "omni-announced").await;
        assert_announced_on(&format!("{case} (CreateDomain)"), &created, &base);

        let fetched = omni.get_domain(&parts, &created.domain_id).await;
        assert_announced_on(&format!("{case} (GetDomain)"), &fetched, &base);

        let renamed = omni
            .rename_domain(&parts, &created.domain_id, "omni-announced-renamed")
            .await;
        assert_announced_on(&format!("{case} (UpdateDomain)"), &renamed, &base);
    }
}

/// RULE: the announced address follows the REQUEST, so a reader reached at one address of this
/// emulator is handed that address — and the read writes nothing, so the record each reader
/// sees is the same domain.
#[tokio::test]
async fn every_reader_is_announced_its_own_address_and_the_read_leaves_the_record_alone() {
    let omni = Omni::new();
    let first = signed_parts(Some("127.0.0.1:9297"), MODELLED_TARGET);
    let second = signed_parts(Some("localhost:19297"), MODELLED_TARGET);
    let created = omni.create_domain(&first, "omni-two-addresses").await;
    assert_announced_on(
        "the create's own address",
        &created,
        "https://127.0.0.1:9297",
    );

    // Rows differ along the address the reader was reached at, in both orders, so neither
    // read can be answered from a value the other one left behind.
    for (case, parts, base) in [
        ("the other address", &second, "https://localhost:19297"),
        (
            "the create's address again",
            &first,
            "https://127.0.0.1:9297",
        ),
        (
            "the other address once more",
            &second,
            "https://localhost:19297",
        ),
    ] {
        let fetched = omni.get_domain(parts, &created.domain_id).await;
        assert_announced_on(case, &fetched, base);
        assert_eq!(
            (
                fetched.domain_id.as_str(),
                fetched.name.as_deref(),
                fetched.domain_arn.as_str(),
                fetched.status.as_str()
            ),
            (
                created.domain_id.as_str(),
                created.name.as_deref(),
                created.domain_arn.as_str(),
                created.status.as_str()
            ),
            "case {case:?}: a read changed the domain it reports, got {fetched:?}"
        );
    }
}

/// RULE: the response announces the address the request reached over the wire too — the whole
/// point being that a client can open what it was handed.
#[tokio::test]
async fn the_wire_response_announces_the_host_the_request_carried() {
    let omni = Omni::new();
    let parts = signed_parts(Some("127.0.0.1:9297"), MODELLED_TARGET);
    let created = omni.create_domain(&parts, "omni-wire-endpoints").await;

    // Rows differ along the host the wire client stated: an address with a port, the loopback
    // name on another port, and a bracketed IPv6 literal.
    for host in ["127.0.0.1:9297", "localhost:19297", "[::1]:443"] {
        let domain = omni.get_domain_over_the_wire(host, &created.domain_id).await;
        assert_announced_on(host, &domain, &format!("https://{host}"));
    }
}

/// RULE: the announced address is one this emulator SERVES — a fetch of either endpoint
/// renders the stored domain, the local path addressing reaches the same page, and an address
/// of the same shape naming a domain this emulator does not hold renders none.
#[tokio::test]
async fn a_fetch_of_an_announced_endpoint_reaches_the_stored_domain() {
    let omni = Omni::new();
    let parts = signed_parts(Some("127.0.0.1:9297"), MODELLED_TARGET);
    let created = omni.create_domain(&parts, "omni-served").await;
    let name = created.name.clone().expect("the create reports its name");
    let custom = created
        .custom_endpoint_urls
        .clone()
        .unwrap_or_default()
        .first()
        .cloned()
        .expect("the create reports an endpoint derived from its name");

    // Rows differ along which announced endpoint is opened and how: the id-addressed URL as
    // handed out, the name-addressed one, the id-addressed URL with the trailing slash a
    // browser normalises an address to, and a HEAD that asks only what is there.
    for (case, method, url) in [
        (
            "the id-addressed endpoint",
            "GET",
            created.domain_endpoint_url.clone(),
        ),
        ("the name-derived endpoint", "GET", custom.clone()),
        (
            "the id-addressed endpoint with a trailing slash",
            "GET",
            format!("{}/", created.domain_endpoint_url),
        ),
        (
            "a HEAD of the id-addressed endpoint",
            "HEAD",
            created.domain_endpoint_url.clone(),
        ),
        (
            "the local id path on another address of this emulator",
            "GET",
            format!(
                "https://localhost:19297{DOMAIN_BY_ID_PATH}/{}",
                created.domain_id
            ),
        ),
        (
            "the local name path on another address of this emulator",
            "GET",
            format!("https://localhost:19297{DOMAIN_BY_NAME_PATH}/{name}"),
        ),
    ] {
        let (status, media_type, body) = omni.fetch(method, &url).await;
        assert_eq!(
            status, 200,
            "case {case:?}: fetching {url:?} answered {status}: {body:?}"
        );
        assert!(
            media_type.starts_with("text/html"),
            "case {case:?}: expected a web page, got content-type {media_type:?}"
        );
        if method == "GET" {
            for stated in [created.domain_id.as_str(), name.as_str(), REGION] {
                assert!(
                    body.contains(stated),
                    "case {case:?}: expected the page to state {stated:?}, got {body:?}"
                );
            }
        } else {
            assert!(
                body.is_empty(),
                "case {case:?}: a HEAD carries no body, got {body:?}"
            );
        }
    }

    // Rows differ along what the address of this shape names: a domain id this emulator holds
    // nothing under and a domain name it holds nothing under — neither of which may render a
    // domain.
    let announced_authority = "127.0.0.1:9297";
    for (case, url) in [
        (
            "an id this emulator holds no domain under",
            format!("https://{announced_authority}{DOMAIN_BY_ID_PATH}/d-doesnotexist"),
        ),
        (
            "a name this emulator holds no domain under",
            format!("https://{announced_authority}{DOMAIN_BY_NAME_PATH}/omni-nothing"),
        ),
    ] {
        let (status, _media_type, body) = omni.fetch("GET", &url).await;
        assert_eq!(
            status, 404,
            "case {case:?}: fetching {url:?} answered {status}: {body:?}"
        );
        assert!(
            !body.contains(&created.domain_id),
            "case {case:?}: expected no domain, got {body:?}"
        );
    }

    // A path BELOW an announced endpoint is not that endpoint: the endpoint is one page at the
    // root of its host rather than a path space, so nothing there renders the domain's page.
    let (status, _media_type, body) = omni
        .fetch("GET", &format!("{}/auth/code", created.domain_endpoint_url))
        .await;
    assert_ne!(
        status, 200,
        "case \"a path below the endpoint\": expected no page, got {status}: {body:?}"
    );
    assert!(
        !body.contains(REGION),
        "case \"a path below the endpoint\": expected no domain page, got {body:?}"
    );
}
