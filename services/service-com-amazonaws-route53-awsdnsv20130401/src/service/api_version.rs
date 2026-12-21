// SPDX-License-Identifier: CC0-1.0

//! WHICH PUBLISHED API VERSION a request was sent at, and how a request sent at an earlier
//! one reaches the operation that serves it.
//!
//! Route 53 addresses every operation under the API version it was published at — this
//! model binds them all under `/2013-04-01/…` ([`MODELLED`]) — and the versions published
//! BEFORE it are still served: a client pinned to an older SDK, or a hand-rolled signer,
//! sends the same request under its own version prefix and Route 53 answers it with the
//! same operation. Only the generated routing table knows the modelled prefix alone, so a
//! request at an earlier version names no operation at all and is answered the protocol's
//! routing failure instead of the operation's own answer.
//!
//! Two things are therefore needed, and both live here:
//!
//! * the request ADDRESSED AT ITS MODELLED PATH ([`at_modelled_version`]), which is what the
//!   dispatch seam routes and deserializes, so the version prefix changes nothing about
//!   which operation runs or how its path labels are read;
//! * the version it was SENT at ([`of_the_request`]), put in scope around the dispatch
//!   ([`serving`]) for the one decision that depends on it — an element this model's surface
//!   adds over those versions is no element of their request schema
//!   ([`ADDED_SINCE_THE_EARLIER_VERSIONS`], whose own documentation states how narrow that
//!   list is).
//!
//! The earlier versions are the ones Route 53 published before the modelled one
//! ([`EARLIER`]); a prefix that is no published version of this API is left alone, so a
//! request addressed at nothing this service serves is still refused as one.

use std::future::Future;

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_types::body::SdkBody;

/// The API version this model binds every operation under: the one every `@http` URI of
/// this model opens with (`CreateHostedZone POST /2013-04-01/hostedzone`).
pub const MODELLED: &str = "2013-04-01";

/// The API versions Route 53 published BEFORE [`MODELLED`], newest first.
///
/// Source: the dated API versions of this service's own endpoint — the date prefix an SDK
/// built against each one signs and sends. A request at any of them reaches the same
/// operation, which is why they are listed rather than matched by shape: a date-looking
/// prefix this API never published names no version of it.
pub const EARLIER: &[&str] = &["2012-12-12", "2012-02-29", "2011-05-05", "2010-10-01"];

/// The elements this model's surface ADDS over the versions still served ([`EARLIER`]).
///
/// Each API version has its own request schema, and an element published after a version is no
/// element of it: a document sent at that version carrying one is not a document the version
/// can read, so it is refused as invalid XML rather than evaluated
/// ([`crate::service::xml_schema`]).
///
/// SCOPE, stated so it is not mistaken for a per-version schema: this is ONE list, applied to
/// every earlier version alike, and it holds only the elements this emulator has evidence for
/// — `Failover`, the member that gives a record set failover routing and the health checking
/// it answers by. The versions in between added other members, and this emulator has no source
/// for which version each arrived at, so a document carrying one of THOSE is read at an earlier
/// version exactly as it is at the modelled one. Deriving the real per-version element sets
/// needs each version's published schema, which is not in this checkout; until it is, the list
/// stays a statement about this model's own additions rather than a schema per version.
pub const ADDED_SINCE_THE_EARLIER_VERSIONS: &[&str] = &["Failover"];

/// The elements the request schema of the version the request being served was sent at does
/// not define: none at the modelled version, and [`ADDED_SINCE_THE_EARLIER_VERSIONS`] at an
/// earlier one.
#[must_use]
pub fn elements_not_defined_here() -> &'static [&'static str] {
    if request_predates_modelled() {
        ADDED_SINCE_THE_EARLIER_VERSIONS
    } else {
        &[]
    }
}

tokio::task_local! {
    /// The API version the request this task is serving was sent at, put in scope by
    /// [`serving`] around that request's whole run.
    ///
    /// Absent means this task is serving no request, and then every decision reads the
    /// modelled version — the one the model itself describes.
    static SENT_AT_VERSION: String;
}

/// The API version `uri`'s path opens with, when it is one this API published.
#[must_use]
pub fn addressed_version(uri: &str) -> Option<&'static str> {
    let first = ::service_common::uri_path(uri)
        .trim_start_matches('/')
        .split('/')
        .next()?;
    [MODELLED]
        .iter()
        .chain(EARLIER)
        .find(|version| **version == first)
        .copied()
}

/// Whether `uri` is addressed at an API version EARLIER than the modelled one.
#[must_use]
pub fn is_earlier_than_modelled(uri: &str) -> bool {
    addressed_version(uri).is_some_and(|version| version != MODELLED)
}

/// `req` addressed at its MODELLED path: the same method, headers and body, with an
/// earlier API version's prefix replaced by [`MODELLED`]. `None` for a request already at
/// the modelled version, at no published version at all, or whose body is not buffered
/// (it cannot be copied without consuming it).
#[must_use]
pub fn at_modelled_version(req: &RtRequest) -> Option<RtRequest> {
    let uri = req.uri();
    let earlier = addressed_version(uri).filter(|version| *version != MODELLED)?;
    let rewritten_uri = uri.replacen(&format!("/{earlier}"), &format!("/{MODELLED}"), 1);
    let body = req.body().bytes()?.to_vec();
    let mut rewritten = RtRequest::new(SdkBody::from(body));
    rewritten.set_uri(rewritten_uri).ok()?;
    rewritten.set_method(req.method()).ok()?;
    for (name, value) in req.headers().iter() {
        // `append`, not `insert`: `iter` yields one entry per value, so a repeated header
        // keeps every value it arrived with.
        rewritten
            .headers_mut()
            .append(name.to_string(), value.to_string());
    }
    Some(rewritten)
}

/// Serve `served` with the API version `req` was sent at in scope.
///
/// It adds nothing to the request walk: the future handed in is the dispatch itself,
/// awaited unchanged.
pub async fn serving<T>(req: &RtRequest, served: impl Future<Output = T>) -> T {
    let version = addressed_version(req.uri()).unwrap_or(MODELLED);
    SENT_AT_VERSION.scope(version.to_string(), served).await
}

/// The API version the request being served was sent at, and [`MODELLED`] outside a
/// dispatch.
#[must_use]
pub fn of_the_request() -> String {
    SENT_AT_VERSION
        .try_with(String::clone)
        .unwrap_or_else(|_| MODELLED.to_string())
}

/// Whether the request being served was sent at an API version EARLIER than the modelled
/// one.
#[must_use]
pub fn request_predates_modelled() -> bool {
    of_the_request() != MODELLED
}

/// The XML namespace the request schema of the version the request being served was sent at
/// declares its elements in.
///
/// Every document of this API is in the dated namespace of the version it was sent at — the
/// `xmlns` a request body carries and the one a schema violation names the elements it
/// expected with ([`crate::service::xml_schema`]).
#[must_use]
pub fn document_namespace() -> String {
    format!("https://route53.amazonaws.com/doc/{}/", of_the_request())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request to `uri`, with a body so it can be re-addressed.
    fn request(uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from("<ChangeResourceRecordSetsRequest/>"));
        req.set_method("POST").expect("the method must be valid");
        req.set_uri(uri).expect("the uri must be valid");
        req
    }

    /// Only a published API version is recognised, and only an earlier one is re-addressed
    /// — the modelled one, a date this API never published and a path with no version at
    /// all are left exactly as they arrived.
    #[test]
    fn an_earlier_published_version_is_readdressed_and_nothing_else_is() {
        // (case, the path as sent, the path the dispatch must route)
        let rows: [(&str, String, Option<String>); 6] = [
            (
                "the modelled version",
                format!("/{MODELLED}/hostedzone/Z1/rrset/"),
                None,
            ),
            (
                "an earlier published version",
                "/2012-02-29/hostedzone/Z1/rrset/".to_string(),
                Some(format!("/{MODELLED}/hostedzone/Z1/rrset/")),
            ),
            (
                "the earliest published version",
                "/2010-10-01/hostedzone/Z1/rrset/".to_string(),
                Some(format!("/{MODELLED}/hostedzone/Z1/rrset/")),
            ),
            (
                "a date this API never published",
                "/2015-01-01/hostedzone/Z1/rrset/".to_string(),
                None,
            ),
            ("no version at all", "/hostedzone/Z1/rrset/".to_string(), None),
            (
                "an earlier version with a query string",
                "/2012-02-29/hostedzone?maxitems=1".to_string(),
                Some(format!("/{MODELLED}/hostedzone?maxitems=1")),
            ),
        ];
        for (case, sent, expected) in rows {
            let req = request(&sent);
            let readdressed = at_modelled_version(&req);
            let actual = readdressed.as_ref().map(|out| out.uri().to_string());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the dispatch to route {expected:?}, got {actual:?}"
            );
            if let Some(readdressed) = readdressed {
                assert_eq!(
                    readdressed.method(),
                    "POST",
                    "case {case:?}: the method must be carried over"
                );
                assert_eq!(
                    readdressed.body().bytes(),
                    req.body().bytes(),
                    "case {case:?}: the body must be carried over byte for byte"
                );
            }
        }
    }

    /// The version in scope is the one the request was sent at, and the modelled one
    /// outside a dispatch.
    #[tokio::test]
    async fn the_version_in_scope_is_the_one_the_request_was_sent_at() {
        for (case, sent, expected) in [
            ("the modelled version", format!("/{MODELLED}/hostedzone"), MODELLED),
            (
                "an earlier published version",
                "/2012-02-29/hostedzone".to_string(),
                "2012-02-29",
            ),
            (
                "a date this API never published",
                "/2015-01-01/hostedzone".to_string(),
                MODELLED,
            ),
        ] {
            let actual = serving(&request(&sent), async { of_the_request() }).await;
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the version {expected:?} in scope, got {actual:?}"
            );
        }
        assert_eq!(
            of_the_request(),
            MODELLED,
            "outside a dispatch the modelled version is the one in scope"
        );
    }
}
