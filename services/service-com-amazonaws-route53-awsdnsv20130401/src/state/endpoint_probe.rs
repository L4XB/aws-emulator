// SPDX-License-Identifier: CC0-1.0

//! The PROBE a health checker makes of an endpoint-type health check's endpoint, and the
//! description it reports what it observed as.
//!
//! `HealthCheckConfig$Type` documents what each endpoint type's probe DOES, and this module
//! does it:
//!
//! * `TCP` — "Route 53 tries to establish a TCP connection";
//! * `HTTP` / `HTTPS` — "tries to establish a TCP connection. If successful, Route 53 submits
//!   an HTTP request and waits for an HTTP status code of 200 or greater and less than 400";
//! * `HTTP_STR_MATCH` / `HTTPS_STR_MATCH` — the same request, and then it "searches the first
//!   5,120 bytes of the response body for the string that you specify in `SearchString`"
//!   ([`MAX_SEARCHED_BODY_BYTES`]). "If the string appears in the response body, Route 53
//!   considers the resource healthy", and "Route 53 considers case when searching for
//!   SearchString in the response body" — so the test is a case-sensitive substring test, and
//!   it is applied to the body of THIS probe, which is what makes the reported status follow a
//!   body that changes under a health check nobody touched.
//!
//! Where the request goes is read off the same configuration ([`probe_target`]): the scheme
//! from the type, the endpoint from `IPAddress` ("Route 53 sends health check requests to the
//! specified IPv4 or IPv6 address") or else from `FullyQualifiedDomainName` ("If you don't
//! specify a value for `IPAddress`, Route 53 sends a DNS request to resolve the domain name
//! that you specify in `FullyQualifiedDomainName`"), the `Host` header from
//! `FullyQualifiedDomainName` — with `:Port` appended when the port is not the one the scheme
//! is reached on, which is the rule that member spells out — and the path from `ResourcePath`.
//! An endpoint of THIS emulator is published as the `host:port` a client dials, so a
//! configuration naming one is dialled at the port that authority carries
//! ([`dialled_authority`]): the port is what picks one listener out of the addresses this
//! machine serves, and the name alone reaches nothing.
//!
//! The probe is made over the emulator's own IN-PROCESS transport
//! (`OperationContext::callback`, the handle the health-check writes hand this plane) and
//! carries NO credential, which is what a health checker sends: no socket is opened, no name
//! is resolved and nothing leaves this process, so what a checker can observe is exactly what
//! a service of this emulator serves to everyone. What it IS attributed is the checker's own
//! ADDRESS ([`SOURCE_ADDRESS_HEADER`]): a checker's request arrives from an address inside a
//! block `GetCheckerIpRanges` publishes — the address the observation is reported under
//! ([`super::checker_address`]) — and that publication exists so a customer can admit the
//! checkers and nobody else, so an endpoint whose access control is conditioned on those
//! blocks answers a probe exactly as it answers Route 53's own. An endpoint nothing here
//! serves is one no checker of this emulator can connect to, and it is reported as the
//! transport failure it is
//! ([`STATUS_CONNECTION_FAILED`]) rather than as a success nothing observed. A configuration
//! that names only an endpoint's HOST holds half of a published address, and the probe is
//! carried to the whole of it ([`at_the_published_plane`]), since this emulator cannot bind the
//! port a scheme is served on and publishes each plane at a port of its own.
//! The one endpoint
//! a checker does not dial is the API that HOLDS the health check ([`aimed_at_this_service`],
//! which reads both the address the request is dialled at and the name it carries):
//! a checker is a client outside the service it reports to, so a probe is never a call back
//! onto this plane, and one round of probing is bounded as a whole in the time it may take
//! ([`super::health_check_status`]).

use ::std::time::Duration;

use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::EmbeddedEmulator;

use super::{
    checker_address, checker_regions_of, health_check_member_given, ServedPlanes,
    ENDPOINT_HEALTH_CHECK_TYPES, HEALTH_CHECK_TYPE_TCP, STATUS_FAILURE_PREFIX,
    STATUS_SUCCESS_PREFIX, STATUS_TCP_CONNECTION_ESTABLISHED, STRING_MATCH_HEALTH_CHECK_TYPES,
    TLS_HEALTH_CHECK_TYPES,
};
use crate::ops::types::HealthCheckConfig;

/// How much of the response body a string-match probe searches.
///
/// `HealthCheckType`'s own documentation for `HTTP_STR_MATCH` and `HTTPS_STR_MATCH`: Route 53
/// "searches the first 5,120 bytes of the response body for the string that you specify in
/// SearchString", so a marker further into the body than that is not found.
pub const MAX_SEARCHED_BODY_BYTES: usize = 5_120;

/// What a string-match probe reports when it reached the endpoint and the endpoint's answer
/// did NOT carry `SearchString`.
///
/// `StatusReport$Status` is "a description of the status of the health check endpoint as
/// reported by one of the Amazon Route 53 health checkers", free text the model constrains in
/// no way, and this is the description the service reports for a failure of the string match
/// itself — a different fact about the endpoint from a connection that could not be made or an
/// answer the request types reject, each of which has its own description below. The wording
/// is the one MEASURED against the service for this failure class (the recorded replay this
/// plane was written from, us-west-2): the whole of it is fixed text, with nothing in it taken
/// from the request.
pub const STATUS_STRING_MATCH_FAILURE: &str = "Failure: STRING_MATCH_FAILURE";

/// What a probe reports when it could not reach the endpoint at all: nothing in this emulator
/// serves the address the configuration names — or the address is this plane's own API, which
/// its checkers do not dial ([`addresses_this_service`]) — so the checker got no answer out of
/// it.
///
/// That is the fact a checker reports when its request is not answered, and the description
/// the service words such a report as. The service distinguishes finer causes of "no answer"
/// (a name that resolves to nothing, a connection refused, a handshake that failed); none of
/// them is derivable here, because the in-process transport reports only that no service
/// claimed the request — so every unanswered probe is reported as the one class this module
/// can tell, and the classes it CAN tell apart (the string match, the answered status) have
/// their own descriptions.
pub const STATUS_CONNECTION_FAILED: &str = "Failure: Connection timed out";

/// The endpoint prefix of the API this plane belongs to: a host whose first label is this is
/// Route 53's own endpoint (`route53.amazonaws.com`), which is the one address a checker of
/// this emulator does not dial.
const OWN_ENDPOINT_PREFIX: &str = "route53";

/// The scheme a probe of a type that negotiates TLS ([`TLS_HEALTH_CHECK_TYPES`]) is sent over,
/// and the one every other endpoint type's is.
const SECURE_SCHEME: &str = "https";
/// See [`SECURE_SCHEME`].
const PLAINTEXT_SCHEME: &str = "http";

/// The port a probe is sent to when the configuration names none: the port the scheme the
/// type's request is made over is served on.
const HTTPS_PORT: i32 = 443;
/// See [`HTTPS_PORT`].
const HTTP_PORT: i32 = 80;

/// The highest port a TCP service is reached on, which bounds the port an endpoint's published
/// authority may name ([`dialled_authority`]).
const MAX_PORT: i32 = 65_535;

/// The path a probe requests when `ResourcePath` names none — the root of the endpoint, which
/// is what a request carrying no path addresses.
const DEFAULT_RESOURCE_PATH: &str = "/";

/// The header a request states the address it was MADE FROM in, and so the header a probe
/// states the checker's own address ([`ProbeTarget::checker`]) in.
///
/// The one spelling every service of this emulator reads a request's source address from
/// (`aws:SourceIp` in a policy decision, the `sourceIPAddress` of a published event), whose
/// first entry is the address the request was made from. Nothing of the probe's own identity
/// travels with it beyond that: a checker holds no credential.
const SOURCE_ADDRESS_HEADER: &str = "x-forwarded-for";

/// How long one probe waits for the endpoint's answer before reporting that it did not reach
/// it.
///
/// The emulator's own bound, not an AWS span: it bounds the work one probe round can hold, so
/// a checker clock cannot be parked on an in-process call that never completes.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// The lowest and the first excluded HTTP status of an answer the request types accept:
/// `HealthCheckType` — Route 53 "waits for an HTTP status code of 200 or greater and less than
/// 400".
const LOWEST_HEALTHY_STATUS: u16 = 200;
/// See [`LOWEST_HEALTHY_STATUS`].
const FIRST_UNHEALTHY_STATUS: u16 = 400;

/// What ONE probe of a health check's endpoint observed: the description the checker reports
/// it as, and whether the criterion the check's `Type` sets was met.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeReport {
    /// The `StatusReport$Status` every checker of this health check reports for this probe
    /// round.
    pub status: String,
    /// Whether this probe counts as a passing health check, which is what the check's
    /// aggregate assessment (and so its CloudWatch series) is folded from.
    pub healthy: bool,
}

impl ProbeReport {
    /// A probe whose criterion was met.
    fn passed(status: String) -> Self {
        Self {
            status,
            healthy: true,
        }
    }

    /// A probe whose criterion was not met.
    fn failed(status: String) -> Self {
        Self {
            status,
            healthy: false,
        }
    }
}

/// Where a probe of `config` is sent, or `None` for a configuration that names no endpoint to
/// probe (a type that reads an alarm, combines children or follows a routing control).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeTarget {
    /// The absolute request URI: the scheme the type's request is made over, the endpoint the
    /// checker connects to, its port and the path `ResourcePath` names.
    pub uri: String,
    /// The `Host` header the request carries, which is the name the endpoint serves under.
    pub host: String,
    /// The ENDPOINT the checker connects to, as the configuration names it and without the
    /// port: the `IPAddress` where the configuration carries one, else the name
    /// `FullyQualifiedDomainName` resolves. It is what [`ProbeTarget::uri`]'s authority is
    /// built from, so it and the `Host` header can name two different hosts — which is why
    /// the one endpoint a checker does not dial is checked against BOTH
    /// ([`aimed_at_this_service`]).
    pub endpoint: String,
    /// The PORT the probe is dialled at: the `Port` the configuration names, the port the
    /// scheme is served on when it names none, or the port the endpoint's own published
    /// authority carries ([`dialled_authority`]). With [`ProbeTarget::endpoint`] it is the
    /// address the probe reached, which is what a rejected answer's description names
    /// ([`reached_endpoint_address`]).
    pub port: i32,
    /// The port the SCHEME this probe's REQUEST is sent over is served on — 443 for the types
    /// that negotiate TLS and 80 for the other request types ([`HTTPS_PORT`], [`HTTP_PORT`]) —
    /// and `None` for a `TCP` check, which "tries to establish a TCP connection" and nothing
    /// more, so it names a port of its own and has no scheme to take a default from.
    ///
    /// It is what tells a configuration that named a PARTICULAR socket from one that named
    /// none: a value equal to it is the port a client holding only a HOST dials, so it picks
    /// out no listener of its own ([`at_the_published_plane`]).
    pub scheme_port: Option<i32>,
    /// The CHECKER's own address the probe is made from: the address of the first health
    /// checker the observation is reported under ([`super::checker_address`]), which is an
    /// address inside a block `GetCheckerIpRanges` publishes. `None` only for a configuration
    /// no health-checking Region resolves an address for, where the probe states no address of
    /// its own.
    pub checker: Option<String>,
}

/// Where a probe of `config` goes, following `HealthCheckConfig`'s own rules for the endpoint,
/// the `Host` header and the path (see the module docs).
pub fn probe_target(config: &HealthCheckConfig) -> Option<ProbeTarget> {
    let kind = config.r#type.as_str();
    if !ENDPOINT_HEALTH_CHECK_TYPES.contains(&kind) {
        return None;
    }
    let secure = TLS_HEALTH_CHECK_TYPES.contains(&kind);
    let scheme = if secure { SECURE_SCHEME } else { PLAINTEXT_SCHEME };
    let scheme_port = if secure { HTTPS_PORT } else { HTTP_PORT };
    let port = config.port.unwrap_or(scheme_port);
    let given = |member: Option<&'_ String>| -> Option<String> {
        member
            .map(|value| value.trim().to_string())
            .filter(|value| health_check_member_given(Some(value)))
            // A fully qualified domain name may be written with the root label's dot
            // (`site.example.com.`), which names the same host; the authority a request
            // carries and the `Host` header it sends write it without.
            .map(|value| value.trim_end_matches('.').to_string())
            .filter(|value| !value.is_empty())
    };
    let address = given(config.ip_address.as_ref());
    let domain = given(config.fully_qualified_domain_name.as_ref());
    // The endpoint the checker connects to is the address when the configuration names one,
    // and otherwise the name it resolves; the `Host` header is the NAME, falling back to the
    // address — "If you don't specify a value for FullyQualifiedDomainName, Route 53
    // substitutes the value of IPAddress in the Host header".
    let endpoint = address.clone().or_else(|| domain.clone())?;
    let named = domain.or(address)?;
    // An endpoint of THIS emulator is published as the `host:port` a client dials, so a
    // configuration naming one is dialled at the port that authority carries rather than at the
    // port the scheme is served on: the port is what picks one listener out of the addresses
    // this machine serves, and a client handed such an address reaches the resource behind it
    // only with that port. The same reading every other address of a served plane in this store
    // goes through ([`super::alias_target_planes`], which resolves an `AliasTarget$DNSName`
    // written as a published `host:port`).
    let dialled = dialled_authority(&endpoint);
    let port = dialled.as_ref().map_or(port, |(_host, port)| *port);
    let endpoint = dialled.map_or(endpoint, |(host, _port)| host);
    // A literal IPv6 address is bracketed in a URI's authority (RFC 3986 §3.2.2).
    let authority = if endpoint.contains(':') {
        format!("[{endpoint}]")
    } else {
        endpoint.clone()
    };
    // "If you specify a value of 80 for Port and HTTP or HTTP_STR_MATCH for Type, Route 53
    // passes the value of FullyQualifiedDomainName to the endpoint in the Host header […] If
    // you specify another value for Port and any value except TCP for Type, Route 53 passes
    // FullyQualifiedDomainName:Port". A `TCP` check sends no request and so no header of its
    // own; the name it connects to is what addresses the endpoint for it. A name that already
    // spells the authority carries its port as the configuration wrote it.
    let host = if port == scheme_port
        || kind == HEALTH_CHECK_TYPE_TCP
        || dialled_authority(&named).is_some()
    {
        named
    } else {
        format!("{named}:{port}")
    };
    Some(ProbeTarget {
        uri: format!("{scheme}://{authority}:{port}{}", resource_path(config)),
        host,
        endpoint,
        port,
        scheme_port: (kind != HEALTH_CHECK_TYPE_TCP).then_some(scheme_port),
        checker: checker_source_address(config),
    })
}

/// The `host:port` a configuration's endpoint value spells, when it spells one: the host a
/// client dials and the port it dials it on.
///
/// A resource of this emulator publishes its endpoint as that pair
/// (`service_common::data_plane_addressing::listener_authority`), so a health check pointed at
/// one carries it in the member that names the endpoint. `None` for every other endpoint value:
/// a LITERAL address is an address and carries no port of its own — an IPv6 literal's own
/// colons least of all — and a bare name names no port.
///
/// The host and the port are read by the one shared reading of how a client addresses a data
/// plane, so an authority written with a bracketed IPv6 literal is read as that literal.
fn dialled_authority(endpoint: &str) -> Option<(String, i32)> {
    if endpoint.parse::<::std::net::IpAddr>().is_ok() {
        return None;
    }
    let host = ::service_common::data_plane_addressing::host_only(endpoint)
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let port = ::service_common::data_plane_addressing::addressed_port(Some(endpoint))?;
    (!host.is_empty() && (1..=MAX_PORT).contains(&port)).then_some((host, port))
}

/// The address a probe of `config` is made FROM: the address of the first health checker the
/// observation is reported under — the Regions this check is checked from in the modelled
/// `HealthCheckRegion` order ([`checker_regions_of`]), each with the address it reports under
/// ([`checker_address`]).
///
/// `GetCheckerIpRanges` publishes "a list of the IP ranges used by Amazon Route 53 health
/// checkers to check the health of your resources", which exists so a customer can admit the
/// checkers and nobody else; a checker's request therefore arrives from an address inside one
/// of those blocks, and this is that address. The reported observation and the request are
/// attributed the SAME address, so what a peer endpoint's access control reads is the address
/// the API says the checker checks from.
fn checker_source_address(config: &HealthCheckConfig) -> Option<String> {
    checker_regions_of(config)
        .into_iter()
        .find_map(checker_address)
}

/// The path a probe of `config` requests: `ResourcePath` as it was given — "the path, if any,
/// that you want Amazon Route 53 to request when performing health checks", which "can also
/// include query string parameters" — and the endpoint's root for a configuration that names
/// none. A path that does not open at the root is requested under it, which is where a request
/// can address it at all.
fn resource_path(config: &HealthCheckConfig) -> String {
    let path = config
        .resource_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .unwrap_or(DEFAULT_RESOURCE_PATH);
    if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    }
}

/// Probe the endpoint `config` names over `transport` and report what the checker observed, or
/// `None` for a configuration with no endpoint to probe.
///
/// `served` is the register of the data planes this emulator answers at, which is where the
/// ADDRESS a probed endpoint is reached at is read from ([`rejected_answer_description`]).
///
/// Call it with no store guard held: it awaits an answer from another service of this
/// emulator.
pub async fn probe(
    transport: &EmbeddedEmulator,
    served: &ServedPlanes,
    config: &HealthCheckConfig,
) -> Option<ProbeReport> {
    let target = probe_target(config)?;
    // The one endpoint a checker of this emulator does not dial: the API that HOLDS the
    // health check. A checker is a client outside the service it reports to, so a probe that
    // came back round onto this plane would be a checker assessing the thing that made it —
    // and the answer it carried would say nothing about any endpoint. Nothing dials it, so
    // nothing answers the checker, which is the report below.
    if aimed_at_this_service(&target) {
        return Some(ProbeReport::failed(STATUS_CONNECTION_FAILED.to_string()));
    }
    // A configuration that names only the HOST of an endpoint this emulator published holds
    // half of that address, and the probe is carried to the whole of it
    // ([`at_the_published_plane`]).
    let target = at_the_published_plane(served, target);
    // An endpoint this emulator serves NOTHING at is one no checker of it can connect to, so
    // nothing is dialled for it: a request carried to an address nobody published can only be
    // answered by whichever mounted service happens to claim the shape of that request, and
    // such an answer says nothing about the endpoint the configuration names
    // ([`served_by_this_emulator`]).
    if !served_by_this_emulator(served, &target) {
        return Some(ProbeReport::failed(STATUS_CONNECTION_FAILED.to_string()));
    }
    Some(match fetch(transport, &target).await {
        // Nothing answered the checker, so there is no connection and no answer to assess —
        // whatever the type would have done with one.
        Fetched::Unreachable => ProbeReport::failed(STATUS_CONNECTION_FAILED.to_string()),
        Fetched::Answered { status, body } => {
            assess(config, status, body.as_deref(), served, &target)
        }
    })
}

/// `target` with the ADDRESS of the plane this emulator published for the endpoint it names,
/// for a configuration that named only that endpoint's HOST — and `target` unchanged for every
/// other one.
///
/// A client is handed an endpoint of this emulator as the `host:port` of the listener the
/// owning service opened, and a member that carries no port of its own — a hostname a client
/// read out of such a value, a `FullyQualifiedDomainName` beside a `Port` — can only carry the
/// host. Such a client dials the port its SCHEME is served on
/// ([`ProbeTarget::scheme_port`]); AWS serves every endpoint of its own there, while this
/// emulator could not bind it, because one port serves one listener and it has a listener per
/// resource. So the address the configuration names and the address the endpoint answers at are
/// the same endpoint written two ways, and the probe is carried to the one a listener is really
/// open on ([`ServedPlanes::sole_plane_on_interface`], which answers nothing where the host
/// names more than one plane and so names no one of them).
///
/// Only a configuration that named NO port of its own is read this way: a port is half of an
/// address, so a value carrying one names that socket and nothing else — and an address a plane
/// IS published at is already whole, which is why the register is asked for it first.
///
/// What travels is then the request a client dialling that address sends: its authority and its
/// `Host` are the published ones, which is what the owning plane resolves its resource by
/// (several of them serve one resource per address), while the PATH, the scheme and the
/// checker's own address are the configuration's as before.
fn at_the_published_plane(served: &ServedPlanes, target: ProbeTarget) -> ProbeTarget {
    if target.scheme_port != Some(target.port)
        || served.serves(&format!("{}:{}", target.endpoint, target.port))
    {
        return target;
    }
    let Some(published) = served.sole_plane_on_interface(&target.endpoint) else {
        return target;
    };
    // Never onto a plane of THIS service: a checker is a client outside the service it reports
    // to ([`aimed_at_this_service`] keeps a probe off this plane by the names it carries, and
    // an address this service published is the same plane by another name).
    if served.served_by(&published).as_deref() == Some(OWN_ENDPOINT_PREFIX) {
        return target;
    }
    let host = ::service_common::data_plane_addressing::host_only(&published).to_string();
    let Some(port) = ::service_common::data_plane_addressing::addressed_port(Some(&published))
    else {
        return target;
    };
    // The probe's own URI, re-addressed: the scheme the type's request is made over and the
    // path the configuration asks for are its own, and only the authority moves.
    let (scheme, rest) = match target.uri.split_once("://") {
        Some(split) => split,
        None => return target,
    };
    let path = rest
        .find('/')
        .map_or(DEFAULT_RESOURCE_PATH, |opens| &rest[opens..])
        .to_string();
    let authority = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.clone()
    };
    let uri = format!("{scheme}://{authority}:{port}{path}");
    ProbeTarget {
        uri,
        host: published,
        endpoint: host,
        port,
        ..target
    }
}

/// Whether a probe of `target` would reach THIS service's own API at all.
///
/// BOTH names the target carries are read, because a configuration can carry two: the request
/// is dialled at [`ProbeTarget::endpoint`] (the `IPAddress` where one is given) while it
/// carries [`ProbeTarget::host`] as its `Host` header (the
/// `FullyQualifiedDomainName` where one is given), so a check naming this plane as the address
/// to connect to and anything at all as the name would otherwise be dialled — a probe round is
/// driven from the status plane, so a probe that re-entered it would make a checker's work
/// recurse. Either name reaching this service is the fact [`probe`] reports as the connection
/// nothing made.
fn aimed_at_this_service(target: &ProbeTarget) -> bool {
    [target.endpoint.as_str(), target.host.as_str()]
        .into_iter()
        .any(addresses_this_service)
}

/// Whether this emulator serves ANYTHING at the endpoint `target` names — the question that
/// decides whether there is a connection for a checker to make at all.
///
/// A health check's endpoint is the caller's own, and the only endpoints a checker of this
/// emulator can reach are the ones this emulator itself serves. There are two of those, and a
/// target naming either is dialled:
///
/// * an endpoint a service of this emulator PUBLISHED, as the `host:port` a client dials or as
///   a name it announced that address under ([`ServedPlanes::serves`], the one register of
///   what answers where);
/// * another service's own AWS endpoint — a host in the DNS zones AWS publishes its service
///   endpoints in (`service_common::data_plane_addressing::addresses_an_aws_endpoint`), which
///   this emulator answers for by host, such as a bucket's static-website endpoint. Either
///   name the target carries may be that endpoint: the address dialled, or the name the `Host`
///   header states.
///
/// Every other value is an address of the caller's that nothing here stands behind — a
/// customer's own server, a name no service published. A request carried to one of those over
/// the in-process transport can only be answered by whichever mounted service claims the SHAPE
/// of the request, and that answer describes that service rather than the endpoint, so a probe
/// of such an endpoint observes the connection nothing made instead of fabricating a status
/// out of a stray answer.
///
/// The address is the one the probe is really carried to, which for a configuration naming only
/// an endpoint's HOST is the address the owning service published for it
/// ([`at_the_published_plane`], asked before this reading).
fn served_by_this_emulator(served: &ServedPlanes, target: &ProbeTarget) -> bool {
    use ::service_common::data_plane_addressing::addresses_an_aws_endpoint;

    if served.serves(&format!("{}:{}", target.endpoint, target.port)) {
        return true;
    }
    [target.endpoint.as_str(), target.host.as_str()]
        .into_iter()
        .any(addresses_an_aws_endpoint)
}

/// Whether `host` addresses THIS service's own API — the plane that holds the health check and
/// makes the probe — read by the front door's own host reader
/// (`service_common::data_plane_addressing::service_named_by_host`), so a probe reads a host
/// exactly as the router routes one.
///
/// The PORT is taken off first: a `Host` header carries one for a port the scheme is not served
/// on ([`probe_target`]), and a port is not part of the name the router reads.
fn addresses_this_service(host: &str) -> bool {
    ::service_common::data_plane_addressing::service_named_by_host(named_host(host))
        .is_some_and(|named| named == OWN_ENDPOINT_PREFIX)
}

/// `host` without the port an authority or a `Host` header may carry, which is not part of the
/// name: a bracketed IPv6 literal is the address between its brackets, and a name is everything
/// in front of a trailing `:<port>`. A bare IPv6 literal carries colons of its own and keeps
/// them.
fn named_host(host: &str) -> &str {
    if let Some(bracketed) = host.strip_prefix('[') {
        return bracketed.split(']').next().unwrap_or(bracketed);
    }
    match host.rsplit_once(':') {
        Some((name, port))
            if !name.contains(':') && !port.is_empty() && port.chars().all(|digit| digit.is_ascii_digit()) =>
        {
            name
        }
        _ => host,
    }
}

/// What the criterion `config`'s `Type` sets makes of an answer: `status` came back from the
/// endpoint, so the connection was established, and `body` is the bytes it carried where the
/// checker could read them (`None` for an answer whose body it could not). `target` is where the
/// probe was made and `served` the register of this emulator's planes, which together name the
/// address a REJECTED answer's description reports ([`reached_endpoint_address`]).
///
/// Separated from the fetch so the rule each type is assessed by is decided by the
/// configuration and the answer alone.
fn assess(
    config: &HealthCheckConfig,
    status: u16,
    body: Option<&[u8]>,
    served: &ServedPlanes,
    target: &ProbeTarget,
) -> ProbeReport {
    let kind = config.r#type.as_str();
    // "TCP: Route 53 tries to establish a TCP connection" — and nothing beyond it, so an
    // answer of any status is a connection that was established.
    if kind == HEALTH_CHECK_TYPE_TCP {
        return ProbeReport::passed(STATUS_TCP_CONNECTION_ESTABLISHED.to_string());
    }
    // The request types "wait for an HTTP status code of 200 or greater and less than 400",
    // which the string-match types' own request is subject to as well: a status outside that
    // range is the failure, and the body is not searched.
    if !(LOWEST_HEALTHY_STATUS..FIRST_UNHEALTHY_STATUS).contains(&status) {
        return ProbeReport::failed(rejected_answer_description(status, served, target));
    }
    // Only the string-match types read the body at all, so an answer the checker could not
    // read a body out of still passes an `HTTP`, `HTTPS` or `TCP` check on its status.
    if STRING_MATCH_HEALTH_CHECK_TYPES.contains(&kind) {
        // The string is searched for in the BYTES the endpoint answered with, case included,
        // so a body that is not text is searched exactly as one that is.
        let needle = config.search_string.as_deref().unwrap_or_default();
        let found = body.is_some_and(|body| {
            holds_search_string(
                &body[..body.len().min(MAX_SEARCHED_BODY_BYTES)],
                needle.as_bytes(),
            )
        });
        if !found {
            return ProbeReport::failed(STATUS_STRING_MATCH_FAILURE.to_string());
        }
    }
    ProbeReport::passed(http_status_description(STATUS_SUCCESS_PREFIX, status))
}

/// Whether `body` carries `needle`, as the case-sensitive substring test
/// `HealthCheckConfig$SearchString` documents ("Route 53 considers case when searching for
/// SearchString in the response body").
///
/// A check with no string to search for has nothing that can appear in a body, so nothing
/// matches — the configuration a create or an update would have to have persisted for that to
/// be asked ([`super::health_check_config_problem`] refuses a string-match type that names no
/// `SearchString`).
fn holds_search_string(body: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return false;
    }
    body.windows(needle.len()).any(|window| window == needle)
}

/// What a checker's description of a REJECTED answer names the address it reached the endpoint
/// at, after the status itself.
///
/// `StatusReport$Status` is "a description of the status of the health check endpoint as
/// reported by one of the Amazon Route 53 health checkers", and the description of an answer the
/// request types rejected carries one more fact than the status: the address the checker
/// RESOLVED the endpoint to, which is what tells an operator WHICH endpoint behind a name
/// answered that way. The wording is the one MEASURED against the service for this failure class
/// — the whole of it fixed text, with the address itself the one variable part.
const STATUS_RESOLVED_ADDRESS: &str = ". Resolved IP: ";

/// The address a checker reached `target`'s endpoint at, as the description of a rejected
/// answer names it ([`STATUS_RESOLVED_ADDRESS`]).
///
/// Read off the endpoint the probe was MADE to, and asked only of a probe that endpoint
/// ANSWERED ([`assess`]) — which is itself the proof that this emulator serves it:
///
/// * an `IPAddress` — "Route 53 sends health check requests to the specified IPv4 or IPv6
///   address", so the address the configuration names IS the address reached, read through this
///   store's own reading of an address written as a name ([`super::dns_name_address`]);
/// * an endpoint this emulator publishes a plane at — the address that plane is reached at, read
///   through the register of served planes
///   ([`super::alias_target_planes::ServedPlanes::served_address`], the one reading of a served
///   endpoint's address this crate makes);
/// * every other name the probe was ANSWERED from: the answer came from this process, whose
///   planes the core binds on the loopback interface, so that interface is what the checker
///   reached.
fn reached_endpoint_address(served: &ServedPlanes, target: &ProbeTarget) -> String {
    if let Some(address) = super::dns_name_address(&target.endpoint) {
        return address.to_string();
    }
    let authority = format!("{}:{}", target.endpoint, target.port);
    served.served_address(&authority).map_or_else(
        || ::std::net::Ipv4Addr::LOCALHOST.to_string(),
        |address| address.to_string(),
    )
}

/// The description a checker reports for an answer the request types REJECTED: the status the
/// endpoint gave, its reason phrase, and the address the checker reached it at
/// ([`reached_endpoint_address`]).
fn rejected_answer_description(
    status: u16,
    served: &ServedPlanes,
    target: &ProbeTarget,
) -> String {
    format!(
        "{}{STATUS_RESOLVED_ADDRESS}{}",
        http_status_description(STATUS_FAILURE_PREFIX, status),
        reached_endpoint_address(served, target)
    )
}

/// The description a checker reports an ANSWER as: the prefix the observation is reported
/// under and the status the endpoint answered with, named as the status line names it
/// (`Success: HTTP Status Code 200, OK`).
fn http_status_description(prefix: &str, status: u16) -> String {
    match ::http::StatusCode::from_u16(status)
        .ok()
        .and_then(|code| code.canonical_reason())
    {
        Some(reason) => format!("{prefix}HTTP Status Code {status}, {reason}"),
        // A status no reason phrase is registered for is still the status the endpoint
        // answered with.
        None => format!("{prefix}HTTP Status Code {status}"),
    }
}

/// What one fetch of the endpoint came back with.
enum Fetched {
    /// The endpoint answered: the status, and the bytes it carried where the checker could
    /// read them — `None` for an answer whose body was not there to read, which is a body the
    /// string-match types searched nothing in and the other types never look at.
    Answered {
        status: u16,
        body: Option<Vec<u8>>,
    },
    /// Nothing in this emulator serves that endpoint, or the transport could not carry the
    /// request: the checker reached nothing.
    Unreachable,
}

/// Send one request to `target` over the in-process transport and read the answer.
///
/// The request carries NO credential, which is what a health checker sends: "Route 53
/// submits an HTTP request" to an endpoint of the caller's, holding nothing of the caller's
/// own and nothing of the service's. So a probe observes exactly what the endpoint serves to
/// everyone — a surface this emulator serves unsigned answers it, and one that requires a
/// signature answers its own refusal, which is reported as the answer it is.
///
/// It does state WHERE IT CAME FROM ([`ProbeTarget::checker`], stated in
/// [`SOURCE_ADDRESS_HEADER`]): a checker's request arrives from one of the published checker
/// addresses, which is what an endpoint admitting exactly those blocks answers normally and
/// what every service of this emulator reads a request's source address from.
async fn fetch(transport: &EmbeddedEmulator, target: &ProbeTarget) -> Fetched {
    use ::aws_smithy_runtime_api::client::http::HttpConnector as _;

    let building = ::http::Request::get(target.uri.as_str())
        .header(::http::header::HOST, target.host.as_str());
    let building = match target.checker.as_deref() {
        Some(checker) => building.header(SOURCE_ADDRESS_HEADER, checker),
        None => building,
    };
    let built = building.body(SdkBody::empty());
    let Ok(request) = built else {
        // A URI or a host the transport cannot even be handed is an endpoint nothing was
        // asked about, which is the same fact as one nothing serves.
        return Fetched::Unreachable;
    };
    let Ok(request) = ::aws_smithy_runtime_api::http::Request::try_from(request) else {
        return Fetched::Unreachable;
    };
    let answered = ::tokio::time::timeout(PROBE_TIMEOUT, transport.http_connector().call(request));
    let Ok(Ok(response)) = answered.await else {
        ::tracing::debug!(
            uri = target.uri.as_str(),
            "a health checker's probe did not reach the endpoint the configuration names"
        );
        return Fetched::Unreachable;
    };
    let status = response.status().as_u16();
    // Only the prefix a probe can read is taken out of the answer: the string-match types
    // search the first [`MAX_SEARCHED_BODY_BYTES`] of the body and the other types read none
    // of it, so an endpoint of this emulator serving a large object cannot make a probe round
    // copy it.
    let body = response
        .into_body()
        .bytes()
        .map(|bytes| bytes[..bytes.len().min(MAX_SEARCHED_BODY_BYTES)].to_vec());
    // The front door's own refusal of a call that reached no service is not an endpoint's
    // answer: nothing here serves that address.
    if body
        .as_deref()
        .is_some_and(::service_common::in_process_refusal::is_transport_refusal)
    {
        return Fetched::Unreachable;
    }
    Fetched::Answered { status, body }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A configuration of `kind` pointed at `domain`, with the search string `needle` where
    /// the type takes one.
    fn config(kind: &str, needle: &str) -> HealthCheckConfig {
        HealthCheckConfig {
            r#type: kind.to_string(),
            fully_qualified_domain_name: Some("site.example.com".to_string()),
            search_string: (!needle.is_empty()).then(|| needle.to_string()),
            ..HealthCheckConfig::default()
        }
    }

    /// What a probe of `config` makes of an answer, assessed against the endpoint that
    /// configuration really names ([`probe_target`]) — so a row reads the description a
    /// checker of that endpoint reports, the address it reached included. The register of
    /// served planes is empty here, which is the position every address is in before a service
    /// publishes one: a crate-local row has no second service to publish anything.
    fn assessed(config: &HealthCheckConfig, status: u16, body: Option<&[u8]>) -> ProbeReport {
        let Some(target) = probe_target(config) else {
            return ProbeReport::failed(STATUS_CONNECTION_FAILED.to_string());
        };
        assess(config, status, body, &ServedPlanes::default(), &target)
    }

    #[test]
    fn a_string_match_probe_searches_the_answered_body_for_the_configured_string() {
        // The rows differ along what the rule generalises over: whether the string is in the
        // body, where it sits, its case, the case of the body, a string that is a prefix of a
        // longer word, a body that carries the string past the searched prefix and one that
        // carries it just inside it, and a body that is not text at all.
        let far = format!("{}MARKER", "p".repeat(MAX_SEARCHED_BODY_BYTES));
        let near = format!(
            "{}MARKER",
            "p".repeat(MAX_SEARCHED_BODY_BYTES - "MARKER".len())
        );
        let rows: Vec<(&str, &str, &[u8], bool)> = vec![
            ("the string is the whole body", "MARKER", b"MARKER", true),
            (
                "the string sits inside the body",
                "MARKER",
                b"<html>MARKER</html>",
                true,
            ),
            (
                "the body no longer carries the string",
                "MARKER",
                b"<html>maintenance</html>",
                false,
            ),
            (
                "the body carries the string in another case",
                "MARKER",
                b"<html>marker</html>",
                false,
            ),
            (
                "the configured string is in another case",
                "marker",
                b"<html>MARKER</html>",
                false,
            ),
            (
                "the string is a prefix of a longer word",
                "MARK",
                b"<html>MARKER</html>",
                true,
            ),
            ("an empty body", "MARKER", b"", false),
            (
                "the string sits just inside the searched prefix",
                "MARKER",
                near.as_bytes(),
                true,
            ),
            (
                "the string sits past the searched prefix",
                "MARKER",
                far.as_bytes(),
                false,
            ),
            (
                "a body that is not text",
                "MARKER",
                &[0x00, 0xff, b'M', b'A', b'R', b'K', b'E', b'R', 0x00],
                true,
            ),
            (
                "a check with no string to search for",
                "",
                b"<html>MARKER</html>",
                false,
            ),
        ];
        for (case, needle, body, healthy) in rows {
            for kind in STRING_MATCH_HEALTH_CHECK_TYPES {
                let report = assessed(&config(kind, needle), 200, Some(body));
                assert_eq!(
                    report.healthy, healthy,
                    "case {case:?} ({kind}): expected healthy {healthy}, got {report:?}"
                );
                let expected_prefix = if healthy {
                    STATUS_SUCCESS_PREFIX
                } else {
                    STATUS_FAILURE_PREFIX
                };
                assert!(
                    report.status.starts_with(expected_prefix),
                    "case {case:?} ({kind}): expected a status opening with \
                     {expected_prefix:?}, got {:?}",
                    report.status
                );
                if !healthy {
                    assert_eq!(
                        report.status, STATUS_STRING_MATCH_FAILURE,
                        "case {case:?} ({kind}): a body that does not carry the string is a \
                         string-match failure, got {:?}",
                        report.status
                    );
                }
            }
        }
    }

    #[test]
    fn the_request_types_accept_the_statuses_their_type_documents() {
        // `HealthCheckType`: "waits for an HTTP status code of 200 or greater and less than
        // 400". The rows are both published bounds, one past each of them, and the statuses in
        // between a client is most likely to see.
        let rows: Vec<(&str, u16, bool)> = vec![
            ("one below the accepted range", 199, false),
            ("the lowest accepted status", 200, true),
            ("a redirect", 301, true),
            ("the highest accepted status", 399, true),
            ("the first rejected status", 400, false),
            ("an endpoint that is not serving", 503, false),
        ];
        for (case, status, healthy) in rows {
            for kind in ["HTTP", "HTTPS"] {
                let report = assessed(&config(kind, ""), status, Some(b"<html>page</html>"));
                assert_eq!(
                    report.healthy, healthy,
                    "case {case:?} ({kind}): expected healthy {healthy} for status {status}, \
                     got {report:?}"
                );
                assert!(
                    report.status.contains(&format!("HTTP Status Code {status}")),
                    "case {case:?} ({kind}): the description names the status the endpoint \
                     answered with, got {:?}",
                    report.status
                );
            }
            // A string-match check's request is subject to the same statuses, and its body is
            // searched only for an answer inside the accepted range.
            let report = assessed(&config("HTTP_STR_MATCH", "page"), status, Some(b"page"));
            assert_eq!(
                report.healthy, healthy,
                "case {case:?} (HTTP_STR_MATCH): expected healthy {healthy} for status \
                 {status}, got {report:?}"
            );
        }
        // The description of the lowest accepted status is the one this crate names as the
        // answer of an endpoint that is serving.
        let serving = assessed(&config("HTTP", ""), LOWEST_HEALTHY_STATUS, Some(b"page"));
        assert_eq!(
            serving.status,
            crate::state::STATUS_HTTP_OK,
            "the description of a {LOWEST_HEALTHY_STATUS} answer is the one the store names, \
             got {serving:?}"
        );
    }

    #[test]
    fn a_rejected_answer_is_described_with_the_address_the_checker_reached_the_endpoint_at() {
        // The rule: the description of an answer the request types REJECTED names the status,
        // its reason phrase and the address the checker reached the endpoint at; an answer the
        // types ACCEPT names the status alone. The rows differ along what the rule generalises
        // over: how the endpoint is named (an IPv4 literal, an IPv6 literal, a name of the
        // loopback zone a plane of this emulator is reached in, a name under one of AWS's own
        // zones, an address behind a name of the caller's), the request type, and the status.
        // (case, address, domain, the address the description names)
        let rows: [(&str, &str, &str, &str); 5] = [
            (
                "an endpoint named by its IPv4 address",
                "192.0.2.10",
                "",
                "192.0.2.10",
            ),
            (
                "an endpoint named by its IPv6 address",
                "2001:db8::10",
                "",
                "2001:db8::10",
            ),
            (
                "a name of the loopback zone this emulator serves its planes in",
                "",
                "site.localhost",
                "127.0.0.1",
            ),
            (
                "a name under one of AWS's own zones, which this emulator serves in process",
                "",
                "site.s3-website-us-west-2.amazonaws.com",
                "127.0.0.1",
            ),
            (
                "the loopback address itself, behind a name of the caller's",
                "127.0.0.1",
                "site.example.com",
                "127.0.0.1",
            ),
        ];
        for (case, address, domain, resolved) in rows {
            for kind in ["HTTP", "HTTPS", "HTTP_STR_MATCH", "HTTPS_STR_MATCH"] {
                let check = HealthCheckConfig {
                    r#type: kind.to_string(),
                    ip_address: (!address.is_empty()).then(|| address.to_string()),
                    fully_qualified_domain_name: (!domain.is_empty()).then(|| domain.to_string()),
                    search_string: Some("MARKER".to_string()),
                    ..HealthCheckConfig::default()
                };
                for status in [403u16, 404, FIRST_UNHEALTHY_STATUS, 503] {
                    let report = assessed(&check, status, Some(b"MARKER"));
                    let reason = ::http::StatusCode::from_u16(status)
                        .ok()
                        .and_then(|code| code.canonical_reason())
                        .expect("a registered status carries a reason phrase");
                    let expected = format!(
                        "{STATUS_FAILURE_PREFIX}HTTP Status Code {status}, {reason}\
                         {STATUS_RESOLVED_ADDRESS}{resolved}"
                    );
                    assert_eq!(
                        report.status, expected,
                        "case {case:?} ({kind}, {status}): expected {expected:?}, got {:?}",
                        report.status
                    );
                    assert!(
                        !report.healthy,
                        "case {case:?} ({kind}, {status}): a rejected answer is not healthy, \
                         got {report:?}"
                    );
                }
                // The other half of the rule: an ACCEPTED answer is described by its status
                // alone, whatever the checker resolved.
                let accepted = assessed(&check, LOWEST_HEALTHY_STATUS, Some(b"MARKER"));
                assert_eq!(
                    accepted.status,
                    crate::state::STATUS_HTTP_OK,
                    "case {case:?} ({kind}): an accepted answer names the status alone, got {:?}",
                    accepted.status
                );
            }
        }
    }

    #[test]
    fn a_tcp_probe_reports_the_connection_it_established() {
        // A TCP check "tries to establish a TCP connection" and nothing more, so the status
        // the endpoint answered with and the body it carried are immaterial to it.
        for (case, status, body) in [
            ("an endpoint serving a page", 200u16, b"MARKER".as_slice()),
            ("an endpoint answering an error", 503, b"".as_slice()),
        ] {
            let report = assessed(&config(HEALTH_CHECK_TYPE_TCP, ""), status, Some(body));
            assert!(
                report.healthy && report.status == STATUS_TCP_CONNECTION_ESTABLISHED,
                "case {case:?}: expected the established-connection report, got {report:?}"
            );
        }
    }

    #[test]
    fn only_the_string_match_types_need_a_body_they_could_read() {
        // An answer whose body the checker could not read is still an answer: the types whose
        // criterion is the status alone pass on it, and the types that search the body find
        // nothing in a body they do not have.
        // (case, type, healthy)
        let rows: &[(&str, &str, bool)] = &[
            ("a connection check", HEALTH_CHECK_TYPE_TCP, true),
            ("a request check", "HTTP", true),
            ("a TLS request check", "HTTPS", true),
            ("a string-match check", "HTTP_STR_MATCH", false),
            ("a TLS string-match check", "HTTPS_STR_MATCH", false),
        ];
        for (case, kind, healthy) in rows {
            let report = assessed(&config(kind, "MARKER"), LOWEST_HEALTHY_STATUS, None);
            assert_eq!(
                report.healthy, *healthy,
                "case {case:?}: expected healthy {healthy} for an answer with no readable \
                 body, got {report:?}"
            );
        }
    }

    /// One row of the addressing table: a configuration, and where a probe of it goes.
    struct AddressRow {
        case: &'static str,
        kind: &'static str,
        address: &'static str,
        domain: &'static str,
        port: Option<i32>,
        path: &'static str,
        uri: &'static str,
        host: &'static str,
    }

    #[test]
    fn the_probe_is_addressed_as_the_configuration_describes_it() {
        let rows: Vec<AddressRow> = vec![
            AddressRow {
                case: "a name on the port its scheme is served on",
                kind: "HTTP_STR_MATCH",
                address: "",
                domain: "site.example.com",
                port: Some(80),
                path: "/",
                uri: "http://site.example.com:80/",
                host: "site.example.com",
            },
            AddressRow {
                case: "a TLS type on its own port",
                kind: "HTTPS_STR_MATCH",
                address: "",
                domain: "site.example.com",
                port: Some(443),
                path: "/index.html",
                uri: "https://site.example.com:443/index.html",
                host: "site.example.com",
            },
            AddressRow {
                case: "a port the scheme is not served on, which the Host header carries",
                kind: "HTTP",
                address: "",
                domain: "site.example.com",
                port: Some(8080),
                path: "/health",
                uri: "http://site.example.com:8080/health",
                host: "site.example.com:8080",
            },
            AddressRow {
                case: "an address with a name to pass in the Host header",
                kind: "HTTP",
                address: "192.0.2.10",
                domain: "site.example.com",
                port: Some(80),
                path: "",
                uri: "http://192.0.2.10:80/",
                host: "site.example.com",
            },
            AddressRow {
                case: "an address with no name at all",
                kind: "TCP",
                address: "192.0.2.10",
                domain: "",
                port: Some(443),
                path: "",
                uri: "http://192.0.2.10:443/",
                host: "192.0.2.10",
            },
            AddressRow {
                case: "a TCP check of a name on a port of its own, which sends no Host of its own",
                kind: "TCP",
                address: "",
                domain: "db.example.com",
                port: Some(5432),
                path: "",
                uri: "http://db.example.com:5432/",
                host: "db.example.com",
            },
            AddressRow {
                case: "an IPv6 address, bracketed in the authority",
                kind: "HTTP",
                address: "2001:db8::1",
                domain: "",
                port: None,
                path: "/",
                uri: "http://[2001:db8::1]:80/",
                host: "2001:db8::1",
            },
            AddressRow {
                case: "a path carrying a query string, which the member admits",
                kind: "HTTP",
                address: "",
                domain: "site.example.com",
                port: None,
                path: "/welcome.html?language=jp",
                uri: "http://site.example.com:80/welcome.html?language=jp",
                host: "site.example.com",
            },
            AddressRow {
                case: "a path that does not open at the root",
                kind: "HTTP",
                address: "",
                domain: "site.example.com",
                port: None,
                path: "health",
                uri: "http://site.example.com:80/health",
                host: "site.example.com",
            },
            AddressRow {
                case: "a name written with the root label's dot",
                kind: "HTTP_STR_MATCH",
                address: "",
                domain: "site.example.com.",
                port: None,
                path: "/",
                uri: "http://site.example.com:80/",
                host: "site.example.com",
            },
            // An endpoint of THIS emulator is published as the `host:port` a client dials, so
            // a configuration naming one is dialled at the port that authority carries — the
            // port the scheme is served on names no listener of it.
            AddressRow {
                case: "an endpoint published as a loopback authority",
                kind: "HTTPS",
                address: "",
                domain: "127.0.0.1:36731",
                port: Some(443),
                path: "/",
                uri: "https://127.0.0.1:36731/",
                host: "127.0.0.1:36731",
            },
            AddressRow {
                case: "the same authority under a name, on a type that sends a request",
                kind: "HTTP",
                address: "",
                domain: "site.localhost:9297",
                port: Some(80),
                path: "/health",
                uri: "http://site.localhost:9297/health",
                host: "site.localhost:9297",
            },
            AddressRow {
                case: "an authority spelling a bracketed IPv6 literal",
                kind: "HTTP",
                address: "",
                domain: "[2001:db8::1]:8080",
                port: Some(80),
                path: "/",
                uri: "http://[2001:db8::1]:8080/",
                host: "[2001:db8::1]:8080",
            },
        ];
        for row in rows {
            let case = row.case;
            let config = HealthCheckConfig {
                r#type: row.kind.to_string(),
                ip_address: (!row.address.is_empty()).then(|| row.address.to_string()),
                fully_qualified_domain_name: (!row.domain.is_empty())
                    .then(|| row.domain.to_string()),
                port: row.port,
                resource_path: (!row.path.is_empty()).then(|| row.path.to_string()),
                ..HealthCheckConfig::default()
            };
            let target = probe_target(&config)
                .unwrap_or_else(|| panic!("case {case:?}: an endpoint check has a target"));
            assert_eq!(
                (target.uri.as_str(), target.host.as_str()),
                (row.uri, row.host),
                "case {case:?}: expected the probe to be addressed to {:?} with Host {:?}, got \
                 {target:?}",
                row.uri,
                row.host
            );
        }
    }

    /// Whether `address` lies inside the `a.b.c.d/nn` block `cidr`.
    ///
    /// The test's own reading of a published block, so the probe plane and this table cannot
    /// agree on a wrong one.
    fn inside(cidr: &str, address: &str) -> bool {
        let (network, prefix) = cidr
            .split_once('/')
            .unwrap_or_else(|| panic!("the published block {cidr:?} carries a prefix length"));
        let network: u32 = network
            .parse::<::std::net::Ipv4Addr>()
            .unwrap_or_else(|_| panic!("the published block {cidr:?} carries an address"))
            .into();
        let address: u32 = address
            .parse::<::std::net::Ipv4Addr>()
            .unwrap_or_else(|_| panic!("the checker address {address:?} is an address"))
            .into();
        let prefix: u32 = prefix
            .parse()
            .unwrap_or_else(|_| panic!("the published block {cidr:?} carries a prefix length"));
        // The published bounds of an IPv4 prefix length: a /0 covers the whole space and a /32
        // one address, so anything past 32 is not a block at all.
        assert!(
            prefix <= 32,
            "the published block {cidr:?} carries a prefix length of at most 32"
        );
        let mask = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);
        network & mask == address & mask
    }

    #[test]
    fn the_probe_is_made_from_the_address_of_the_checker_it_is_reported_under() {
        // A checker's request arrives from an address inside a block `GetCheckerIpRanges`
        // publishes, which is the address the observation is reported under. The rows differ
        // along what decides WHICH checker that is — the Regions the configuration asks to be
        // checked from: none named (every health-checking Region), one named, several named,
        // the last of them named, and a Region the enum does not carry beside one it does.
        let every: Vec<String> = Vec::new();
        let rows: Vec<(&str, Option<Vec<String>>)> = vec![
            ("no Region named, so every health checker", None),
            ("an empty Region list, read the same way", Some(every)),
            (
                "one Region named",
                Some(vec!["eu-west-1".to_string()]),
            ),
            (
                "several Regions named, reported in the modelled order",
                Some(vec!["us-west-2".to_string(), "ap-southeast-1".to_string()]),
            ),
            (
                "the last Region of the modelled list",
                Some(vec!["us-west-2".to_string()]),
            ),
            (
                "a Region the enum does not carry beside one it does",
                Some(vec!["eu-central-9".to_string(), "sa-east-1".to_string()]),
            ),
        ];
        let blocks = crate::state::checker_ip_ranges();
        for (case, regions) in rows {
            for kind in ENDPOINT_HEALTH_CHECK_TYPES {
                let config = HealthCheckConfig {
                    regions: regions.clone(),
                    ..config(kind, "MARKER")
                };
                let target = probe_target(&config)
                    .unwrap_or_else(|| panic!("case {case:?} ({kind}): an endpoint check has a target"));
                let checker = target.checker.clone().unwrap_or_else(|| {
                    panic!("case {case:?} ({kind}): expected the probe to state a checker address, got {target:?}")
                });
                // It is the address the FIRST checker the observation is reported under
                // reports from, and it lies inside a published block — the two facts an
                // endpoint admitting exactly those blocks is checked by.
                let reported = checker_regions_of(&config)
                    .into_iter()
                    .find_map(checker_address);
                assert_eq!(
                    Some(checker.clone()),
                    reported,
                    "case {case:?} ({kind}): expected the probe to be made from the address of \
                     the checker it is reported under, got {checker:?} against {reported:?}"
                );
                assert!(
                    blocks.iter().any(|block| inside(block, &checker)),
                    "case {case:?} ({kind}): expected {checker:?} inside a block \
                     GetCheckerIpRanges publishes, got none of {blocks:?}"
                );
            }
        }
    }

    #[test]
    fn a_probe_is_never_aimed_at_the_api_that_holds_the_health_check() {
        // A configuration carries TWO names — the endpoint the checker connects to
        // (`IPAddress`) and the name the request carries (`FullyQualifiedDomainName`) — and
        // either of them naming this service's own API is a probe that would come back round
        // onto the plane that made it. The rows differ along WHICH member names it, the port
        // (the one the scheme is served on, which the `Host` header carries no port for, and
        // another, which it does), the root label's dot, and an endpoint of another service of
        // this emulator, which a checker does dial.
        let rows: [(&str, &str, &str, Option<i32>, bool); 8] = [
            (
                "the name is this service's own endpoint",
                "",
                "route53.amazonaws.com",
                Some(80),
                true,
            ),
            (
                "the name is this service's own endpoint on another port",
                "",
                "route53.amazonaws.com",
                Some(8080),
                true,
            ),
            (
                "the name is this service's own endpoint, written with the root label's dot",
                "",
                "route53.amazonaws.com.",
                None,
                true,
            ),
            (
                "the ADDRESS the checker connects to is this service, behind another name",
                "route53.amazonaws.com",
                "site.example.com",
                Some(80),
                true,
            ),
            (
                "the address is this service on a port of its own",
                "route53.amazonaws.com",
                "site.example.com",
                Some(8080),
                true,
            ),
            (
                "a regional endpoint of this service",
                "",
                "route53.us-west-2.amazonaws.com",
                None,
                true,
            ),
            (
                "another service of this emulator, which a checker does dial",
                "",
                "site.s3-website-us-west-2.amazonaws.com",
                Some(80),
                false,
            ),
            (
                "an endpoint of the caller's own",
                "192.0.2.10",
                "site.example.com",
                Some(8080),
                false,
            ),
        ];
        for (case, address, domain, port, own) in rows {
            let config = HealthCheckConfig {
                r#type: "HTTP_STR_MATCH".to_string(),
                ip_address: (!address.is_empty()).then(|| address.to_string()),
                fully_qualified_domain_name: (!domain.is_empty()).then(|| domain.to_string()),
                port,
                search_string: Some("MARKER".to_string()),
                ..HealthCheckConfig::default()
            };
            let target = probe_target(&config)
                .unwrap_or_else(|| panic!("case {case:?}: an endpoint check has a target"));
            assert_eq!(
                aimed_at_this_service(&target),
                own,
                "case {case:?}: expected aimed at this service {own}, got {target:?}"
            );
        }
    }

    #[test]
    fn a_check_that_probes_no_endpoint_has_nothing_to_probe() {
        // The types that read a CloudWatch alarm, combine child health checks or follow a
        // routing control have no endpoint, so there is no probe to make of them.
        for kind in ["CALCULATED", "CLOUDWATCH_METRIC", "RECOVERY_CONTROL"] {
            let target = probe_target(&config(kind, ""));
            assert!(
                target.is_none(),
                "case {kind:?}: a check that probes no endpoint has no probe target, got \
                 {target:?}"
            );
        }
    }

    /// Only an endpoint this emulator SERVES is one a checker of it can connect to: another
    /// service's own endpoint is dialled, and an address or name of the caller's own — which
    /// nothing here stands behind — is not, whichever of the two members the configuration
    /// names it in.
    ///
    /// The register of served planes is empty here, which is the position every published
    /// address is in before a service opens a listener for it; the rows that are served are
    /// therefore the ones served BY HOST, and a crate-local row has no second service to
    /// publish an address for.
    #[test]
    fn only_an_endpoint_this_emulator_serves_is_dialled() {
        // (case, IPAddress, FullyQualifiedDomainName, Port, is served by this emulator)
        let rows: [(&str, &str, &str, Option<i32>, bool); 8] = [
            (
                "a bucket's static-website endpoint, which this emulator answers for",
                "",
                "site.s3-website-us-west-2.amazonaws.com",
                Some(80),
                true,
            ),
            (
                "a service endpoint under the dual-stack zone",
                "",
                "api.lambda.us-east-1.api.aws",
                Some(443),
                true,
            ),
            (
                "a function URL under the short-form zone",
                "",
                "abc123.lambda-url.us-east-1.on.aws",
                Some(443),
                true,
            ),
            (
                "a service endpoint named only in the Host header",
                "198.51.100.7",
                "site.s3-website-us-west-2.amazonaws.com",
                Some(80),
                true,
            ),
            (
                "an address of the caller's own",
                "192.0.2.77",
                "",
                Some(80),
                false,
            ),
            (
                "an IPv6 address of the caller's own",
                "2001:db8::77",
                "",
                Some(443),
                false,
            ),
            (
                "a domain name no service of this emulator published",
                "",
                "origin.example.test",
                Some(80),
                false,
            ),
            (
                "an address of the caller's own behind a name of their own",
                "192.0.2.78",
                "origin.example.test",
                Some(8080),
                false,
            ),
        ];
        for (case, address, domain, port, served) in rows {
            let config = HealthCheckConfig {
                r#type: "HTTP".to_string(),
                ip_address: (!address.is_empty()).then(|| address.to_string()),
                fully_qualified_domain_name: (!domain.is_empty()).then(|| domain.to_string()),
                port,
                ..HealthCheckConfig::default()
            };
            let target = probe_target(&config)
                .unwrap_or_else(|| panic!("case {case:?}: an endpoint check has a target"));
            assert_eq!(
                served_by_this_emulator(&ServedPlanes::default(), &target),
                served,
                "case {case:?}: expected served by this emulator {served}, got {target:?}"
            );
        }
    }

    /// A configuration that names only an endpoint's HOST is probed at the ADDRESS the owning
    /// service published for that endpoint: this emulator cannot bind the port a scheme is
    /// served on, so each plane answers at a port of its own, and a client holding only the host
    /// dials that scheme's port. A configuration that names a port of its own names that socket
    /// and is probed there; an interface carrying more than one plane names no one of them.
    #[test]
    fn a_configuration_naming_only_the_host_is_probed_at_the_published_plane() {
        /// One row: what the configuration names, what this emulator has published, and the
        /// authority the probe is carried to (`None` where the configuration's own address
        /// stands).
        struct Row {
            case: &'static str,
            kind: &'static str,
            address: &'static str,
            domain: &'static str,
            port: Option<i32>,
            resource_path: &'static str,
            published: &'static [&'static str],
            probed: Option<&'static str>,
            served: bool,
        }
        // The rows differ along what the rule generalises over: the scheme the type's request
        // is sent over and so the port that scheme is served on, the spelling of the interface
        // (its literal and the name RFC 6761 reserves for it), the path the check requests, how
        // many planes stand on the interface, a port the configuration names of its own, and an
        // endpoint of the caller's own. The interface is named in `FullyQualifiedDomainName`
        // throughout, because `IPAddress` is the member whose own documentation forbids a
        // non-routable address (`super::super::public_endpoint_address` refuses one), so no
        // stored configuration names this interface there.
        let rows: &[Row] = &[
            Row {
                case: "an https endpoint named by host alone, one plane on that interface",
                kind: "HTTPS",
                address: "",
                domain: "127.0.0.1",
                port: Some(443),
                resource_path: "/",
                published: &["127.0.0.1:46867"],
                probed: Some("127.0.0.1:46867"),
                served: true,
            },
            Row {
                case: "the same endpoint with the configuration naming no port at all",
                kind: "HTTPS",
                address: "",
                domain: "127.0.0.1",
                port: None,
                resource_path: "/",
                published: &["127.0.0.1:46867"],
                probed: Some("127.0.0.1:46867"),
                served: true,
            },
            Row {
                case: "an http endpoint of the same interface, at its own scheme's port",
                kind: "HTTP",
                address: "",
                domain: "127.0.0.1",
                port: Some(80),
                resource_path: "/",
                published: &["127.0.0.1:46867"],
                probed: Some("127.0.0.1:46867"),
                served: true,
            },
            Row {
                case: "the interface under the name RFC 6761 reserves for it",
                kind: "HTTPS",
                address: "",
                domain: "localhost",
                port: Some(443),
                resource_path: "/",
                published: &["127.0.0.1:46867"],
                probed: Some("127.0.0.1:46867"),
                served: true,
            },
            Row {
                // The PATH the check requests is the configuration's, wherever the address
                // behind it came from.
                case: "a check requesting a path of its own",
                kind: "HTTPS_STR_MATCH",
                address: "",
                domain: "127.0.0.1",
                port: Some(443),
                resource_path: "/probe?page=2",
                published: &["127.0.0.1:46867"],
                probed: Some("127.0.0.1:46867"),
                served: true,
            },
            Row {
                // An address the configuration names WHOLE is the address it names: the
                // register answers for it already.
                case: "the published address, port and all",
                kind: "HTTPS",
                address: "",
                domain: "127.0.0.1",
                port: Some(46_867),
                resource_path: "/",
                published: &["127.0.0.1:46867"],
                probed: None,
                served: true,
            },
            Row {
                case: "a port of that interface nothing is published on",
                kind: "HTTPS",
                address: "",
                domain: "127.0.0.1",
                port: Some(8443),
                resource_path: "/",
                published: &["127.0.0.1:46867"],
                probed: None,
                served: false,
            },
            Row {
                // Two planes stand there, so the host alone names no one of them.
                case: "two planes published on the same interface",
                kind: "HTTPS",
                address: "",
                domain: "127.0.0.1",
                port: Some(443),
                resource_path: "/",
                published: &["127.0.0.1:46867", "127.0.0.1:46868"],
                probed: None,
                served: false,
            },
            Row {
                case: "an interface this emulator has published nothing on",
                kind: "HTTPS",
                address: "",
                domain: "127.0.0.1",
                port: Some(443),
                resource_path: "/",
                published: &[],
                probed: None,
                served: false,
            },
            Row {
                // "TCP: Route 53 tries to establish a TCP connection" and nothing more, so the
                // port it names is a port of its own rather than a scheme's default.
                case: "a TCP check of the interface at the port the request types' scheme uses",
                kind: "TCP",
                address: "",
                domain: "127.0.0.1",
                port: Some(80),
                resource_path: "/",
                published: &["127.0.0.1:46867"],
                probed: None,
                served: false,
            },
            Row {
                case: "another machine's address at the same port",
                kind: "HTTPS",
                address: "198.51.100.7",
                domain: "",
                port: Some(443),
                resource_path: "/",
                published: &["127.0.0.1:46867"],
                probed: None,
                served: false,
            },
            Row {
                case: "a name of the caller's own at the same port",
                kind: "HTTPS",
                address: "",
                domain: "origin.example.test",
                port: Some(443),
                resource_path: "/",
                published: &["127.0.0.1:46867"],
                probed: None,
                served: false,
            },
        ];

        for row in rows {
            let engine = ::engine::InMemoryEngine::new();
            let planes = ::service_common::published_data_planes::PublishedPlanes::of(&engine)
                .expect("the shared engine vends the register of published planes");
            for address in row.published {
                planes.publish(address, "lambda");
            }
            let served = ServedPlanes::of(&engine);
            let config = HealthCheckConfig {
                r#type: row.kind.to_string(),
                ip_address: (!row.address.is_empty()).then(|| row.address.to_string()),
                fully_qualified_domain_name: (!row.domain.is_empty())
                    .then(|| row.domain.to_string()),
                port: row.port,
                resource_path: Some(row.resource_path.to_string()),
                search_string: (row.kind.ends_with("STR_MATCH")).then(|| "SERVING".to_string()),
                ..HealthCheckConfig::default()
            };
            let named = probe_target(&config)
                .unwrap_or_else(|| panic!("case {:?}: an endpoint check has a target", row.case));
            let target = at_the_published_plane(&served, named.clone());
            let named_address = format!("{}:{}", named.endpoint, named.port);
            let expected = row.probed.unwrap_or(named_address.as_str()).to_string();
            assert_eq!(
                format!("{}:{}", target.endpoint, target.port),
                expected,
                "case {:?}: expected the probe to be carried to {expected:?}, got {target:?}",
                row.case
            );
            // The request carried there is the one a client dialling that address sends: its
            // authority and `Host` are that address, and the path is the configuration's.
            assert_eq!(
                target.uri,
                format!(
                    "{scheme}://{expected}{path}",
                    scheme = if row.kind.starts_with("HTTPS") {
                        SECURE_SCHEME
                    } else {
                        PLAINTEXT_SCHEME
                    },
                    path = row.resource_path
                ),
                "case {:?}: expected the probe's own URI, got {target:?}",
                row.case
            );
            if row.probed.is_some() {
                assert_eq!(
                    target.host, expected,
                    "case {:?}: a request dialling a published address states it, got {target:?}",
                    row.case
                );
            }
            assert_eq!(
                served_by_this_emulator(&served, &target),
                row.served,
                "case {:?}: expected served by this emulator {}, got {target:?}",
                row.case,
                row.served
            );
        }
    }

    /// The plane a probe is carried to is never one of THIS service's own: a checker is a client
    /// outside the service it reports to, so an address this service published on the interface
    /// leaves the configuration's own address standing, while another service's is resolved.
    #[test]
    fn a_plane_this_service_published_is_not_the_one_a_probe_is_carried_to() {
        for (case, publisher, resolved) in [
            ("another service's own plane", "lambda", true),
            ("a plane of the service that holds the check", OWN_ENDPOINT_PREFIX, false),
        ] {
            let engine = ::engine::InMemoryEngine::new();
            ::service_common::published_data_planes::PublishedPlanes::of(&engine)
                .expect("the shared engine vends the register of published planes")
                .publish("127.0.0.1:46867", publisher);
            let served = ServedPlanes::of(&engine);
            let config = HealthCheckConfig {
                r#type: "HTTPS".to_string(),
                fully_qualified_domain_name: Some("127.0.0.1".to_string()),
                port: Some(443),
                ..HealthCheckConfig::default()
            };
            let named = probe_target(&config).expect("an endpoint check has a target");
            let target = at_the_published_plane(&served, named);
            assert_eq!(
                target.port == 46_867,
                resolved,
                "case {case:?}: expected the probe to be carried to the published plane \
                 {resolved}, got {target:?}"
            );
        }
    }
}
