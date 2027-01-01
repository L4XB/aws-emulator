// SPDX-License-Identifier: CC0-1.0

//! The absolute URL a create answers with in its `Location` header.
//!
//! # The rule this module implements
//!
//! Every resource-creating operation of this API carries a required `Location` -> `ResourceURI`
//! bound with `@httpHeader("Location")` ("The unique URL representing the new hosted zone",
//! `smithy_query(query="operation",operation="CreateHostedZone")`), and a client FOLLOWS it:
//! it is the address the thing just created is read back and managed at. So the URL is rooted
//! at the endpoint the request was ADDRESSED to, the address the client is already talking to,
//! and its path is the created resource's own path, the one the operation that reads it back is
//! bound to.
//!
//! Which address that is, is read in this order:
//!
//! 1. the address a forwarding FRONT END states the client dialled IT at
//!    ([`addressing::forwarded_authority`]), where that is an address of this deployment
//!    ([`answers_on`]): a hop that re-addresses a request to this process replaces the
//!    endpoint the client stated with its own upstream, so that statement is the only
//!    surviving account of where the client is talking;
//! 2. else the endpoint the REQUEST itself stated, when that is an address of THIS DEPLOYMENT
//!    ([`answers_on`]) — the host a client was answered at, whatever name it reaches this
//!    process under: a loopback address, a hostname an operator points the client at, a name
//!    that resolves to a port forward or to this process's container, or this service's own
//!    endpoint host. The request carrying that address was ANSWERED here, so the next request
//!    of the same client to the same address is answered here too, and the port it names
//!    travels with it: this process cannot read the socket a request arrived on, it answers on
//!    every socket it has opened rather than only on the one base it publishes for itself, and
//!    a hop that moves the bytes of a TLS connection cannot rewrite the account the client
//!    wrote;
//! 3. else the address this process is SERVED at
//!    ([`::smithy_server_runtime::OperationContext::endpoint`], the data port's own published
//!    base): the one address a client of this machine can reach it at, which is the answer for
//!    a caller that addressed another service's endpoint host and for an in-process call that
//!    dialled nothing at all.
//!
//! An endpoint host of AWS's own naming ANOTHER service is never announced: a client that
//! followed a URL rooted there reaches a server that is not this one or, where it resolves
//! those zones for real, genuine infrastructure — carrying the credentials it is holding — even
//! though the create succeeded.
//!
//! Whichever of the three answers, the address is announced EXACTLY as it was written
//! ([`announced`]): the caller that follows this URL is the caller that just dialled that
//! authority, so the authority it wrote is the one that answers its next request, while any
//! other spelling of the same interface is an address that caller never used.
//!
//! One module for every create of this service, so no two of them can word the URL of the
//! resource they minted differently.

use ::service_common::data_plane_addressing as addressing;

/// The API version every path of this service's REST surface begins with: `CreateHostedZone`
/// is bound to `POST /2013-04-01/hostedzone` and `GetHostedZone` to
/// `GET /2013-04-01/hostedzone/{Id}`
/// (`smithy_query(query="operation",operation="CreateHostedZone,GetHostedZone")`), so the URL
/// a create announces carries it too.
const API_VERSION: &str = "2013-04-01";

/// This service's own name in an endpoint host: its `endpointPrefix`, which is also its
/// `sigv4Name` (`smithy_query(query="service_info")`), and so the label the front door
/// resolves this service from when a request addresses it by endpoint host.
const ENDPOINT_PREFIX: &str = "route53";

/// The absolute URL of a resource a create answers with, as its `Location` carries it.
///
/// `path` is the resource's path BELOW the API version prefix (`hostedzone/<id>`,
/// `keysigningkey/<zone id>/<name>`) — the same path the operation that reads the resource
/// back is bound to.
#[must_use]
pub fn resource_location(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    path: &str,
) -> String {
    let served = ctx.endpoint();
    format!(
        "{}/{API_VERSION}/{path}",
        announced_base(ctx.parts(), served.as_str())
    )
}

/// The base URL — `scheme://host[:port]`, no path — the announced URL names, for the request
/// `parts` on a process served at `served_base`: the module's own rule, over the readings it
/// composes.
fn announced_base(parts: &::http::request::Parts, served_base: &str) -> String {
    let served = addressing::served_endpoint_authority(served_base);
    let forwarded = addressing::forwarded_authority(&parts.headers)
        .filter(|forwarded| answers_on(forwarded, served.as_deref()));
    if let Some(forwarded) = forwarded {
        // The client dialled the front end, so the scheme that front end presents is the one
        // the announced address is dialled over; a front end that states none leaves this
        // process's own scheme standing.
        let scheme =
            addressing::forwarded_scheme(&parts.headers).unwrap_or(addressing::ANNOUNCED_SCHEME);
        return announced(scheme, &forwarded);
    }
    let stated = stated_endpoint(parts).filter(|stated| answers_on(stated, served.as_deref()));
    if let Some(stated) = stated {
        return announced(addressing::ANNOUNCED_SCHEME, &stated);
    }
    match served {
        Some(served) => announced(addressing::ANNOUNCED_SCHEME, &served),
        // An emulator served on no port at all reports the base it has
        // ([`::smithy_server_runtime::UNSERVED_URL_BASE`]), a host nothing resolves — the
        // truth about such a deployment, rather than a name of AWS's own that would send a
        // client to the real service.
        None => served_base.trim_end_matches('/').to_string(),
    }
}

/// The base URL `scheme://host[:port]` for one address of this deployment, with the authority
/// spelled EXACTLY as it was written — an address literal stays a literal, a name stays that
/// name, and the port travels with either.
///
/// The caller that FOLLOWS this URL is the caller that just dialled that authority: it resolved
/// the host it wrote, it was answered here, and so the same authority answers its next request.
/// Re-spelling it hands that caller an address it never used, and two spellings of one interface
/// are not one address to a client: a name can resolve to an address of another family, where
/// this process may have no listener, or, for a caller off this machine, to that caller's own
/// interface. So the account the request itself carries is announced as carried.
fn announced(scheme: &str, authority: &str) -> String {
    format!("{scheme}://{authority}")
}

/// The endpoint the request STATED: its `Host` field, else the authority of an absolute-form
/// request target ([`addressing::addressed_host`], the tree's one reading of the host a client
/// stated), and `None` for a request stating none or stating a value that is not shaped like a
/// host at all.
fn stated_endpoint(parts: &::http::request::Parts) -> Option<String> {
    let host_header = parts
        .headers
        .get(::http::header::HOST)
        .and_then(|value| value.to_str().ok());
    addressing::addressed_host(&parts.uri.to_string(), host_header)
        .filter(|stated| addressing::is_host_shaped(stated))
}

/// Whether the endpoint `stated` is an address of THIS DEPLOYMENT, for a process served at
/// `served` — the question that decides whether the client is handed back the address it says
/// it is talking to.
///
/// A SERVING process answers at every address a client reaches it at, and the client's own
/// statement is the only account of which that was: an operator points a client at this
/// emulator under whatever name that client resolves — a loopback address, a hostname alias, a
/// name that resolves to a port forward or to the container this process runs in — and the
/// request carrying that name WAS answered here, so the next request of that client to the same
/// name is answered here as well. Announcing anything else hands that client an address that is
/// not reachable from where it runs, although the create succeeded.
///
/// The hosts that are NOT this deployment's to announce are the ones AWS publishes its own
/// endpoints at ([`addressing::addresses_an_aws_endpoint`]), except the one naming THIS service
/// ([`addressing::service_named_by_host`], the front door's own reading of which service a host
/// resolves to): a client that followed a URL rooted at another service's endpoint host reaches
/// a server that is not this one or, where it resolves those zones for real, genuine
/// infrastructure, carrying the credentials it is holding. This service's own endpoint host is
/// announced because the request stating it was answered here, and the front door answers the
/// next request to the same host the same way.
///
/// A process served nowhere has opened no listener, so no address a request states is an
/// address of it at all — except that same endpoint host, which the front door resolves to this
/// service however this process is reached.
fn answers_on(stated: &str, served: Option<&str>) -> bool {
    if addressing::addresses_an_aws_endpoint(stated) {
        return addressing::service_named_by_host(stated).as_deref() == Some(ENDPOINT_PREFIX);
    }
    served.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The base an emulator served on no port reports for itself.
    const UNSERVED: &str = ::smithy_server_runtime::UNSERVED_URL_BASE;

    /// A served base naming a loopback address and a port, as the core publishes one for its
    /// data port.
    const SERVED: &str = "https://127.0.0.1:37443";

    /// The request `parts` of a `CreateHostedZone` call carrying `headers`.
    fn parts(headers: &[(&str, &str)]) -> ::http::request::Parts {
        let mut request = ::http::Request::builder()
            .method("POST")
            .uri("/2013-04-01/hostedzone");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request
            .body(())
            .expect("the request must build")
            .into_parts()
            .0
    }

    /// One row: the endpoint the request states, the base the process reports for itself, and
    /// the base the announced URL has to be rooted at.
    struct Row {
        case: &'static str,
        headers: &'static [(&'static str, &'static str)],
        served_base: &'static str,
        expected: &'static str,
    }

    /// RULE: the announced base is the endpoint the request was ADDRESSED to, spelled as the
    /// client wrote it — the one a front end states the client dialled, else the one the
    /// request stated where that is an address of this deployment, else the address this
    /// process is served at.
    #[test]
    fn the_announced_base_is_an_endpoint_this_process_answers_on() {
        // The rows span what the rule generalises over: which of the three legs answers, the
        // form of the stated endpoint (a loopback address on the served port, the same
        // interface on another port, the loopback name, a hostname an operator points a client
        // at, a single-label container name, this service's endpoint host, another service's
        // endpoint host, an absolute-form target, no statement at all), the scheme and port a
        // front end states, and whether this process is served at all.
        let rows: &[Row] = &[
            Row {
                case: "a request stating this process's own served address",
                headers: &[("host", "127.0.0.1:37443")],
                served_base: SERVED,
                expected: "https://127.0.0.1:37443",
            },
            Row {
                case: "a request stating the served interface on another port",
                headers: &[("host", "127.0.0.1:37417")],
                served_base: SERVED,
                expected: "https://127.0.0.1:37417",
            },
            Row {
                case: "a request stating the loopback interface by name and another port",
                headers: &[("host", "localhost:42387")],
                served_base: SERVED,
                expected: "https://localhost:42387",
            },
            Row {
                case: "a request stating the loopback interface with no port",
                headers: &[("host", "127.0.0.1")],
                served_base: SERVED,
                expected: "https://127.0.0.1",
            },
            Row {
                // A hostname an operator points a client at (a reverse proxy, a port forward,
                // a corporate DNS name): the request stating it was ANSWERED here, so the
                // client is handed back the address it is talking to rather than one that is
                // unreachable from where it runs.
                case: "a request stating a hostname an operator points a client at",
                headers: &[("host", "zone-reader.example.com:8443")],
                served_base: SERVED,
                expected: "https://zone-reader.example.com:8443",
            },
            Row {
                // The single-label name a container network resolves to the container this
                // process runs in, on the port it publishes.
                case: "a request stating a container name",
                headers: &[("host", "aws-emulator:9297")],
                served_base: SERVED,
                expected: "https://aws-emulator:9297",
            },
            Row {
                // An address of another interface of this machine, which is the one spelling
                // of that interface a client off this machine can reach.
                case: "a request stating a routable address of this machine",
                headers: &[("host", "198.51.100.7:8443")],
                served_base: SERVED,
                expected: "https://198.51.100.7:8443",
            },
            Row {
                case: "a request stating this service's own endpoint",
                headers: &[("host", "route53.amazonaws.com")],
                served_base: SERVED,
                expected: "https://route53.amazonaws.com",
            },
            Row {
                case: "a request stating another service's endpoint",
                headers: &[("host", "kms.us-east-1.amazonaws.com")],
                served_base: SERVED,
                expected: "https://127.0.0.1:37443",
            },
            Row {
                // A short-form endpoint zone of AWS's own, naming a service that is not this
                // one: somebody else's host however it is spelled.
                case: "a request stating another service's short-form endpoint",
                headers: &[("host", "dsql.us-west-2.on.aws")],
                served_base: SERVED,
                expected: "https://127.0.0.1:37443",
            },
            Row {
                case: "a request stating no endpoint at all",
                headers: &[],
                served_base: SERVED,
                expected: "https://127.0.0.1:37443",
            },
            Row {
                case: "a front end stating where the client dialled it",
                headers: &[
                    ("host", "127.0.0.1:37443"),
                    ("x-forwarded-host", "127.0.0.1"),
                    ("x-forwarded-port", "8443"),
                ],
                served_base: SERVED,
                expected: "https://127.0.0.1:8443",
            },
            Row {
                case: "a front end stating a plaintext hop",
                headers: &[
                    ("host", "127.0.0.1:37443"),
                    ("x-forwarded-host", "localhost:8080"),
                    ("x-forwarded-proto", "http"),
                ],
                served_base: SERVED,
                expected: "http://localhost:8080",
            },
            Row {
                case: "a chain of front ends, the client's own hop at its head",
                headers: &[("x-forwarded-host", "localhost:9443, 10.0.0.5")],
                served_base: SERVED,
                expected: "https://localhost:9443",
            },
            Row {
                // The alias a front end states the client dialled IT at: the client resolves
                // that name and nothing else, so it is the address a URL handed to it has to
                // lead back to.
                case: "a front end stating the hostname the client dialled it at",
                headers: &[
                    ("host", "127.0.0.1:37443"),
                    ("x-forwarded-host", "zones.internal.example:8443"),
                ],
                served_base: SERVED,
                expected: "https://zones.internal.example:8443",
            },
            Row {
                // A front end pointed at another service's endpoint host states an address
                // this deployment does not answer as, so the endpoint the request itself
                // stated stands.
                case: "a front end stating another service's endpoint",
                headers: &[
                    ("host", "127.0.0.1:37443"),
                    ("x-forwarded-host", "kms.us-east-1.amazonaws.com"),
                ],
                served_base: SERVED,
                expected: "https://127.0.0.1:37443",
            },
            Row {
                case: "an emulator served on no port, reached in process",
                headers: &[],
                served_base: UNSERVED,
                expected: UNSERVED,
            },
            Row {
                case: "an emulator served on no port, with an endpoint stated",
                headers: &[("host", "127.0.0.1:37417")],
                served_base: UNSERVED,
                expected: UNSERVED,
            },
        ];
        for row in rows {
            let announced = announced_base(&parts(row.headers), row.served_base);
            assert_eq!(
                announced, row.expected,
                "case {:?}: expected the base {:?}, got {announced:?}",
                row.case, row.expected
            );
        }
    }

    /// RULE: an address of this deployment is announced EXACTLY as the request wrote it — the
    /// announced authority is the addressed authority character for character, never another
    /// spelling of the same interface, because the caller that follows the URL is the caller
    /// that dialled that authority and resolved that host.
    #[test]
    fn an_addressed_authority_is_announced_as_the_client_wrote_it() {
        // One address of this deployment per spelling a client can write it in: the loopback
        // interface as an IPv4 literal, as an IPv6 literal, under the name reserved for it,
        // with and without a port, an address of another interface of this machine, a
        // hostname an operator points a client at, and a single-label container name. Each is
        // announced back as written, so no row states an expectation of its own: the
        // expectation IS the input.
        for addressed in [
            "127.0.0.1:37443",
            "127.0.0.1:42387",
            "127.0.0.1",
            "[::1]:42387",
            "[::1]",
            "localhost:42387",
            "localhost",
            "198.51.100.7:8443",
            "zone-reader.example.com:8443",
            "aws-emulator:9297",
        ] {
            let announced = announced_base(&parts(&[("host", addressed)]), SERVED);
            let expected = format!("https://{addressed}");
            assert_eq!(
                announced, expected,
                "case {addressed:?}: expected the base {expected:?}, got {announced:?}"
            );
        }
    }

    /// RULE: the endpoint a request STATED is the `Host` field the client wrote — the client's
    /// own account of where it is talking, which is what a URL announced to it has to lead
    /// back to ([`addressing::addressed_host`]) — and the authority of an absolute-form request
    /// target is that statement for a request carrying no `Host` field at all.
    #[test]
    fn the_stated_endpoint_is_the_address_the_client_wrote() {
        // Both forms at once, each naming a different authority: a request another service
        // RELAYED addresses the next hop in its target and passes the client's own `Host`
        // along, and the announced URL is dialled by that client.
        let mut request = ::http::Request::builder()
            .method("POST")
            .uri("https://127.0.0.1:37443/2013-04-01/hostedzone")
            .header("host", "127.0.0.1:37417")
            .body(())
            .expect("the request must build")
            .into_parts()
            .0;
        let announced = announced_base(&request, SERVED);
        assert_eq!(
            announced, "https://127.0.0.1:37417",
            "the client's own `Host` is the endpoint it stated, got {announced:?}"
        );
        // With no `Host` field, the target's own authority is the only statement there is.
        request.headers.remove(::http::header::HOST);
        let announced = announced_base(&request, SERVED);
        assert_eq!(
            announced, "https://127.0.0.1:37443",
            "an absolute-form target states the endpoint it names, got {announced:?}"
        );
    }

    /// RULE: the port a request was ADDRESSED at is the port announced, whatever port the base
    /// this process publishes for itself names — a process answers on every socket it opened
    /// rather than only on the one base it publishes, and the port is the client's own account
    /// of where it dialled.
    #[test]
    fn the_port_the_request_was_addressed_at_outranks_the_published_one() {
        // Each row states a port of the loopback interface other than the published base's,
        // spanning the ends of the port range and the ephemeral ports a data port bound at
        // zero lands on, and names the authority announced for it: the same socket, written
        // the way the client wrote it.
        for (stated, expected_authority) in [
            ("127.0.0.1:1", "127.0.0.1:1"),
            ("127.0.0.1:8443", "127.0.0.1:8443"),
            ("127.0.0.1:42387", "127.0.0.1:42387"),
            ("127.0.0.1:65535", "127.0.0.1:65535"),
            ("[::1]:42387", "[::1]:42387"),
            ("localhost:42387", "localhost:42387"),
        ] {
            let announced = announced_base(&parts(&[("host", stated)]), SERVED);
            let expected = format!("https://{expected_authority}");
            assert_eq!(
                announced, expected,
                "case {stated:?}: expected the base {expected:?}, got {announced:?}"
            );
        }
    }
}
