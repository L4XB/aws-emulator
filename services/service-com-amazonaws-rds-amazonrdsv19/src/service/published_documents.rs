// SPDX-License-Identifier: CC0-1.0

//! The AWS-owned STATIC DOCUMENTS served beside this service's API: the published IP-range
//! document and the published RDS CA truststore.
//!
//! # The rule this module implements
//!
//! Neither document is an API operation and no model covers either: each is a static HTTPS
//! document a client fetches with a plain `GET`, carrying no credential and naming no action.
//! Both are steps a client takes BEFORE it can use a database this emulator serves:
//!
//! * `ip-ranges.json` is what a caller "downloads" to learn which CIDRs a Region's services
//!   answer on, so it can write the security-group rule or the egress allow-list that lets it
//!   reach them ([`crate::state::ip_ranges_document`] states what this emulator publishes
//!   there, and why those are its own served ranges);
//! * the truststore bundles under `truststore.pki.rds.amazonaws.com` are the certificate
//!   authorities a driver pins to verify a database server's certificate
//!   ([`crate::state::rds_truststore`]).
//!
//! A document that is not served leaves a client with nothing to build a rule from and nothing
//! to verify a connection against — which is the whole reason this surface exists.
//!
//! # Where they are served
//!
//! Neither address names an operation of this model (every one of them is an `awsQuery`
//! `POST /` carrying `Action=`), so the same two seams carry them as carry every other
//! non-modelled plane of this tree:
//! [`Service::can_handle`](smithy_server_runtime::Service::can_handle) claims the request
//! ([`claims`]) and
//! [`Service::override_routing_error`](smithy_server_runtime::Service::override_routing_error)
//! answers it ([`serve`]) — which is also BEFORE authentication, because these documents are
//! fetched by requests that carry no credential at all.
//!
//! A client that resolves AWS's own names reaches each document at the host AWS publishes it
//! at (or at the host a front end states for it, which is the only statement of it that
//! survives the hop); a client configured with THIS emulator's one endpoint resolves no such
//! name and reaches that endpoint, where the same PATHS answer — the documents are published
//! under a path, so the path is what such a client can address.
//!
//! # What authorises a fetch
//!
//! Nothing, because nothing authorises one at AWS: both documents are served anonymously. So
//! this surface checks no credential, and it is drawn to be worth nothing to an
//! unauthenticated caller in exchange: it reads no state of the account, reports nothing about
//! any resource, and writes nothing at all. The claim is as narrow as the publication is: the
//! two read methods, on the published paths, and — on the truststore's own host — the paths
//! that host publishes nothing at, which are answered as the absent documents they are rather
//! than left to a front door that would call them an unknown service.

use super::*;

use crate::state::{ip_ranges_document, rds_truststore};

/// The methods a document is fetched with: `GET` carries the body and `HEAD` answers the same
/// response without it.
const READ_METHODS: [&str; 2] = ["GET", "HEAD"];

/// The media type the IP-range document is served under.
const IP_RANGES_CONTENT_TYPE: &str = "application/json";

/// The header an awsJson client names the operation it is calling in, which no document fetch
/// carries.
const AMZ_TARGET_HEADER: &str = "x-amz-target";

/// The query parameter a PRESIGNED request carries its credential scope in, which no document
/// fetch carries either.
const PRESIGNED_CREDENTIAL_PARAMETER: &str = "X-Amz-Credential";

/// WHICH document a request addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Addressed {
    /// The published IP-range document.
    IpRanges,
    /// A path of the published truststore host — served when it names a bundle, and answered as
    /// an absent document when it does not.
    Truststore,
}

/// What this surface reads off a request to decide whether it is a document fetch, in the two
/// shapes the framework hands a request in: the request's PARTS at the claim seam ([`claims`])
/// and the runtime-API request at the serving seam ([`serve`]).
///
/// Composed once, so the seam that CLAIMS a request and the one that ANSWERS it cannot read it
/// differently.
struct DocumentFetch<'a> {
    /// The request method.
    method: &'a str,
    /// Its path, with any scheme and authority removed.
    path: &'a str,
    /// The authority it ADDRESSED: the request target's own when it carries one, else its
    /// `Host`.
    addressed: Option<&'a str>,
    /// The authority a front end states the client dialled, when the request reached this
    /// process through one.
    forwarded: Option<&'a str>,
    /// Whether anything in the request names a SERVICE out of band — a SigV4 credential scope
    /// or an `X-Amz-Target` — which no document fetch carries.
    names_a_service_out_of_band: bool,
}

impl DocumentFetch<'_> {
    /// Which document this request fetches, or `None` when it fetches none.
    fn addresses(&self) -> Option<Addressed> {
        if !READ_METHODS.contains(&self.method) {
            return None;
        }
        // The truststore's own HOST is claimed whole: a path it publishes nothing at is the
        // absent document it is, answered here rather than reported as an unknown service.
        if self.addresses_host(rds_truststore::TRUSTSTORE_HOST) {
            return Some(Addressed::Truststore);
        }
        if self.addresses_host(ip_ranges_document::IP_RANGES_HOST) {
            return (self.path == ip_ranges_document::IP_RANGES_PATH)
                .then_some(Addressed::IpRanges);
        }
        // A client configured with this emulator's one endpoint resolves neither name and
        // reaches that endpoint, where the published PATHS answer.
        if !self.reaches_the_emulators_own_endpoint() {
            return None;
        }
        if self.path == ip_ranges_document::IP_RANGES_PATH {
            return Some(Addressed::IpRanges);
        }
        rds_truststore::bundle_at(self.path)
            .is_some()
            .then_some(Addressed::Truststore)
    }

    /// Whether the request addressed `host` — by the authority it dialled, or by the one a front
    /// end states for it — with any userinfo and port removed and the case a client wrote it in
    /// ignored, as a `Host` header is compared.
    fn addresses_host(&self, host: &str) -> bool {
        [self.addressed, self.forwarded]
            .into_iter()
            .flatten()
            .any(|authority| {
                ::service_common::data_plane_addressing::host_only(authority)
                    .eq_ignore_ascii_case(host)
            })
    }

    /// Whether the request addressed THIS emulator's own endpoint, as a client that resolves
    /// none of AWS's names does.
    ///
    /// Drawn so it can take no request another surface answers: the host is one this process
    /// ANSWERS ON — the loopback interface by any of its spellings, the address an operator bound
    /// it on, or any host under a wildcard bind — and NOT an endpoint AWS itself publishes, so
    /// every service's own endpoint, this service's included, keeps answering as the service it
    /// names; and nothing in the request names a service out of band, so no request of an SDK
    /// client is ever taken for a document fetch.
    fn reaches_the_emulators_own_endpoint(&self) -> bool {
        use ::service_common::data_plane_addressing::{
            addresses_an_aws_endpoint, host_names_the_bound_interface, host_only,
        };
        !self.names_a_service_out_of_band
            && self.addressed.is_some_and(|authority| {
                let host = host_only(authority);
                !addresses_an_aws_endpoint(host) && host_names_the_bound_interface(host)
            })
    }
}

/// Whether `parts` is a fetch of one of the published documents — the claim seam's reading of
/// [`DocumentFetch`].
///
/// Every other request is left unclaimed rather than answered: this surface publishes two
/// documents, and a request outside them is for something else.
pub fn claims(parts: &::http::request::Parts) -> bool {
    let forwarded = ::service_common::data_plane_addressing::forwarded_authority(&parts.headers);
    DocumentFetch {
        method: parts.method.as_str(),
        path: parts.uri.path(),
        addressed: ::service_common::data_plane_addressing::addressed_authority_of(
            parts.uri.authority().map(::http::uri::Authority::as_str),
            parts
                .headers
                .get(::http::header::HOST)
                .and_then(|value| value.to_str().ok()),
        ),
        forwarded: forwarded.as_deref(),
        names_a_service_out_of_band: ::emulator_server::service_from_sigv4(&parts.headers).is_some()
            || ::emulator_server::service_from_sigv4_query(&parts.uri).is_some()
            || ::emulator_server::service_from_target(&parts.headers).is_some(),
    }
    .addresses()
    .is_some()
}

/// [`claims`] for the runtime-API request the serving seam is handed: the same reading, off the
/// shape that seam holds.
fn addressed_document(req: &RtRequest) -> Option<Addressed> {
    let header = |name: &str| req.headers().get(name);
    DocumentFetch {
        method: req.method(),
        path: ::service_common::request_path(req.uri()),
        addressed: ::service_common::data_plane_addressing::addressed_authority(
            req.uri(),
            header(::http::header::HOST.as_str()),
        ),
        forwarded: header(::service_common::data_plane_addressing::FORWARDED_HOST_HEADER),
        names_a_service_out_of_band: header(::http::header::AUTHORIZATION.as_str()).is_some()
            || header(AMZ_TARGET_HEADER).is_some()
            || req.uri().contains(PRESIGNED_CREDENTIAL_PARAMETER),
    }
    .addresses()
}

/// Answer one fetch of a published document, or `None` for a request this surface does not
/// serve — which the front door answers instead.
///
/// A pure READ: it reports a published document and writes nothing, so fetching one twice
/// answers the same and changes nothing a later caller sees. A `HEAD` answers the same response
/// without its body, which is what that method is.
pub fn serve(req: &RtRequest) -> Option<RtResponse> {
    let path = ::service_common::request_path(req.uri()).to_string();
    let (body, content_type) = match addressed_document(req)? {
        Addressed::IpRanges => (
            Some(ip_ranges_document::ip_ranges_document()),
            IP_RANGES_CONTENT_TYPE,
        ),
        Addressed::Truststore => (
            rds_truststore::bundle_at(&path).map(|bundle| bundle.to_string()),
            rds_truststore::BUNDLE_CONTENT_TYPE,
        ),
    };
    // A path this truststore publishes nothing at: the document is absent, which is what the
    // fetch is told rather than being served an empty body it would parse as a truststore.
    let Some(body) = body else {
        return Some(absent_document());
    };
    let carries_the_body = req.method() == "GET";
    let mut response = RtResponse::new(
        ::aws_smithy_runtime_api::http::StatusCode::try_from(200)
            .expect("200 is a valid status code"),
        if carries_the_body {
            ::aws_smithy_types::body::SdkBody::from(body.clone())
        } else {
            ::aws_smithy_types::body::SdkBody::empty()
        },
    );
    response
        .headers_mut()
        .insert("content-type", content_type);
    response
        .headers_mut()
        .insert("content-length", body.len().to_string());
    Some(response)
}

/// What a fetch of a path the truststore publishes nothing at is answered with: HTTP 404 and
/// nothing else — the status a static document that does not exist is refused with.
fn absent_document() -> RtResponse {
    let mut response = RtResponse::new(
        ::aws_smithy_runtime_api::http::StatusCode::try_from(404)
            .expect("404 is a valid status code"),
        ::aws_smithy_types::body::SdkBody::empty(),
    );
    response.headers_mut().insert("content-length", "0");
    response
}
