// SPDX-License-Identifier: CC0-1.0

//! The CROSS-ORIGIN half of a function URL: what the stored `Cors` settings make of a
//! request to the endpoint, and what the endpoint answers a browser's PREFLIGHT.
//!
//! # The rule
//!
//! `FunctionUrlConfig$Cors` is "the cross-origin resource sharing (CORS) settings for your
//! function URL", and it is the ENDPOINT's setting rather than the function's: so the
//! endpoint — not the handler — applies it.
//!
//! * A CORS PREFLIGHT is answered by the endpoint itself, with NOTHING invoked: a preflight
//!   is the browser asking the endpoint what it permits, which is a question only the stored
//!   configuration answers. The answer states the permission as the configured collections
//!   ([`answered_preflight`]) — the admitted origin, `AllowMethods`, `AllowHeaders`,
//!   `MaxAge` and `AllowCredentials` — at HTTP 200 with no body, beside the `Vary: Origin`
//!   that says the permission was computed from the origin the request came from. A preflight
//!   the configuration does not cover — one whose origin it does not admit, that asks about a
//!   method it does not allow, or that asks to send a header it does not list — is answered
//!   the same 200 carrying NO `Access-Control-*`
//!   header at all and no `Vary` either: nothing of CORS is ENFORCED by this endpoint, and the
//!   browser that asked — handed no permission for the request it was about to make — is what
//!   refuses that request.
//! * Every OTHER request is served exactly as a request carrying no `Origin` is — the
//!   function RUNS and its own response is answered — and the permission is ADDED to that
//!   answer for an admitted origin ([`decoration`]): the `Access-Control-Allow-Origin` the
//!   collection admitted, `ExposeHeaders` and `AllowCredentials`. A request whose origin the
//!   configuration does not admit is not refused here and carries no such header: the
//!   headers are what a BROWSER enforces with, so this endpoint states the permission and
//!   never withholds the function's answer for it.
//! * A URL configured with no `Cors` at all states no permission: nothing is added to its
//!   answers, and a preflight to it is a request like any other, which the function itself
//!   answers.
//!
//! A preflight is recognised the way the Fetch standard defines one — an `OPTIONS` request
//! carrying `Origin` and `Access-Control-Request-Method` ([`preflight_of`]) — so an
//! `OPTIONS` request a client made for its own sake is not mistaken for one.
//!
//! An origin and a method are matched EXACTLY against the collection that admits them, and an
//! asked header name without regard to case (an HTTP field name is case-insensitive, unlike a
//! URL), or through the wildcard entry that collection documents ("you can grant access to all
//! origins using the wildcard character (`*`)", "the HTTP methods that are allowed when
//! calling your function URL. For example: `GET`, `POST`, `DELETE`, or the wildcard
//! character (`*`)"). A collection the configuration leaves out admits nothing: a
//! configuration that lists no origin names no origin that may reach the function URL, one
//! that lists no method names no method a cross-origin caller may use, and one that lists no
//! header names none such a caller may send.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_types::body::SdkBody;

use crate::ops::types::Cors;

/// The entry either collection carries to stand for every value, as both members document.
const WILDCARD: &str = "*";

/// The header a browser states the requesting origin in (RFC 6454 §7).
const ORIGIN_HEADER: &str = "origin";

/// The ORIGIN as this plane reads it: the header the browser stated, or — for a request
/// forwarded from the address this function URL is published on — the reserved name that leg
/// carries it under ([`crate::state::function_url_endpoint::CLIENT_ORIGIN_HEADER`]).
///
/// A browser-set header is not copied onto that leg, because the leg is this emulator calling
/// itself and the emulator's own front door refuses a request carrying one as a cross-site
/// browser request; the listener has already made that decision against this URL's own
/// `Cors$AllowOrigins`. So the value the CORS answer is built from is read HERE, once, from
/// either place a request can carry it.
fn stated_origin(req: &RtRequest) -> Option<&str> {
    let stated = |name: &str| {
        req.headers()
            .get(name)
            .map(str::trim)
            .filter(|origin| !origin.is_empty())
    };
    stated(ORIGIN_HEADER).or_else(|| {
        stated(crate::state::function_url_endpoint::CLIENT_ORIGIN_HEADER)
    })
}

/// The header a PREFLIGHT states the method it is asking about in (Fetch,
/// "CORS-preflight request").
const REQUEST_METHOD_HEADER: &str = "access-control-request-method";

/// The header a PREFLIGHT states the request HEADERS it is asking about in (Fetch,
/// "CORS-preflight request"), as the comma-separated list of names it is sent as. A preflight
/// that asks about none states it not at all.
const REQUEST_HEADERS_HEADER: &str = "access-control-request-headers";

/// The method a CORS preflight is made with.
const PREFLIGHT_METHOD: &str = "OPTIONS";

/// The status the endpoint answers a preflight it admits with.
const PREFLIGHT_STATUS: u16 = 200;

/// `Cors$AllowOrigins`, "the origins that can access your function URL".
const ALLOW_ORIGIN_HEADER: &str = "access-control-allow-origin";

/// `Cors$AllowMethods`, "the HTTP methods that are allowed when calling your function URL".
const ALLOW_METHODS_HEADER: &str = "access-control-allow-methods";

/// `Cors$AllowHeaders`, "the HTTP headers that origins can include in requests to your
/// function URL".
const ALLOW_HEADERS_HEADER: &str = "access-control-allow-headers";

/// `Cors$ExposeHeaders`, "the HTTP headers in your function response that you want to expose
/// to origins that call your function URL".
const EXPOSE_HEADERS_HEADER: &str = "access-control-expose-headers";

/// `Cors$AllowCredentials`, "whether to allow cookies or other credentials in requests to
/// your function URL".
const ALLOW_CREDENTIALS_HEADER: &str = "access-control-allow-credentials";

/// `Cors$MaxAge`, "the maximum amount of time, in seconds, that web browsers can cache
/// results of a preflight request".
const MAX_AGE_HEADER: &str = "access-control-max-age";

/// The one value `Access-Control-Allow-Credentials` carries when credentials are allowed
/// (Fetch, "`Access-Control-Allow-Credentials` response header"); the header is omitted
/// altogether when they are not.
const CREDENTIALS_ALLOWED: &str = "true";

/// How one collection travels as the single header value it is sent as (RFC 9110 §5.3).
const LIST_SEPARATOR: &str = ",";

/// What a PREFLIGHT asks the endpoint about: the origin it is made from, the method the
/// browser is asking permission for, and the request headers it is asking permission to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Preflight<'r> {
    /// The `Origin` the request carries.
    origin: &'r str,
    /// The method `Access-Control-Request-Method` asks about.
    method: &'r str,
    /// The names `Access-Control-Request-Headers` asks about, as the list it was sent as, or
    /// `None` for a preflight that asks about no header.
    headers: Option<&'r str>,
}

/// The preflight `req` is, or `None` when it is not one.
///
/// A preflight is an `OPTIONS` request carrying both of the headers a browser sends on one,
/// each non-empty — the Fetch standard's own definition — so an `OPTIONS` request a client
/// made for its own sake is served like any other request and reaches the function. The
/// method is compared EXACTLY: an HTTP method is case-sensitive (RFC 9110 §9.1), so another
/// spelling of it is another method.
pub(super) fn preflight_of(req: &RtRequest) -> Option<Preflight<'_>> {
    if req.method() != PREFLIGHT_METHOD {
        return None;
    }
    let header = |name| req.headers().get(name).map(str::trim).filter(|value| !value.is_empty());
    Some(Preflight {
        origin: stated_origin(req)?,
        method: header(REQUEST_METHOD_HEADER)?,
        headers: header(REQUEST_HEADERS_HEADER),
    })
}

/// The endpoint's own answer to the preflight `asked`, for a URL configured with `cors`: HTTP
/// 200, stating the permission the configuration grants what was ASKED FOR, and stating
/// nothing at all when it grants none.
///
/// Nothing is invoked for it — see the module's own header — so the answer carries no body and
/// nothing of the function. Nothing is REFUSED for it either, whatever it asked: `Cors`
/// selects the `Access-Control-*` headers an answer carries and gates nothing, so a preflight
/// the configuration does not cover is answered the same 200 carrying NO permission, and the
/// BROWSER that asked — handed no permission for the cross-origin request it was about to make
/// — is what refuses that request.
///
/// A permission is granted only where the configuration admits EVERYTHING the preflight asked
/// about: the origin it came from, the method it asks about and every header it asks to send.
/// "The origins that can access your function URL", "the HTTP methods that are allowed when
/// calling your function URL" and "the HTTP headers that origins can include in requests to
/// your function URL" are what the browser was asking permission for, so an answer stating the
/// permission for anything the configuration does not list would grant a page access the
/// configuration withholds.
///
/// `Vary: Origin` is stated beside that permission, because it is computed from the request's
/// `Origin`: a cache that kept one of these answers for another origin's preflight would hand
/// a page a permission this configuration never granted it. An answer stating NO permission
/// states no `Vary` either — there is nothing in it that an origin varies.
pub(super) fn answered_preflight(cors: &Cors, asked: &Preflight<'_>) -> RtResponse {
    let mut permitted: Vec<(&'static str, String)> = Vec::new();
    let granted = admitted(cors.allow_origins.as_deref(), asked.origin)
        .filter(|_| admitted(cors.allow_methods.as_deref(), asked.method).is_some())
        .filter(|_| admits_every_asked_header(cors.allow_headers.as_deref(), asked.headers));
    if let Some(origin) = granted {
        permitted.push((ALLOW_ORIGIN_HEADER, origin));
        if let Some(methods) = joined(cors.allow_methods.as_deref()) {
            permitted.push((ALLOW_METHODS_HEADER, methods));
        }
        if let Some(headers) = joined(cors.allow_headers.as_deref()) {
            permitted.push((ALLOW_HEADERS_HEADER, headers));
        }
        if let Some(max_age) = cors.max_age {
            permitted.push((MAX_AGE_HEADER, max_age.to_string()));
        }
        permitted.extend(credentials(cors));
        permitted.push((VARY_HEADER, ORIGIN_HEADER_NAME.to_string()));
    }
    let mut response = RtResponse::new(super::plane_status(PREFLIGHT_STATUS), SdkBody::empty());
    decorate(&mut response, &permitted);
    response
}

/// The header an answer names the request fields it was computed from in (RFC 9110 §12.5.5),
/// and the one field a preflight's answer is computed from — stated as the `Origin` header is
/// NAMED there, in the capitalisation that field name is written in.
const VARY_HEADER: &str = "vary";
/// See [`VARY_HEADER`].
const ORIGIN_HEADER_NAME: &str = "Origin";

/// Whether `allowed` — "the HTTP headers that origins can include in requests to your function
/// URL" — admits EVERY header name a preflight asked about, which is what it has to for the
/// permission to be granted at all ([`answered_preflight`]).
///
/// `asked` is the list `Access-Control-Request-Headers` carried, so each name is one entry of
/// it; a preflight that asked about no header at all asks for nothing here and is admitted. A
/// name is matched against the collection without regard to case, because an HTTP field name
/// is case-insensitive (RFC 9110 §5.1) — unlike an origin, which is a URL — and through the
/// wildcard entry the member documents. A collection the configuration left out or left empty
/// admits no header, so a preflight that asks about one is granted nothing.
fn admits_every_asked_header(allowed: Option<&[String]>, asked: Option<&str>) -> bool {
    asked
        .into_iter()
        .flat_map(|asked| asked.split(LIST_SEPARATOR))
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .all(|name| admits_header(allowed, name))
}

/// Whether `allowed` admits the one asked header `name`; see [`admits_every_asked_header`].
fn admits_header(allowed: Option<&[String]>, name: &str) -> bool {
    allowed.is_some_and(|allowed| {
        allowed
            .iter()
            .any(|entry| entry == WILDCARD || entry.eq_ignore_ascii_case(name))
    })
}

/// The permission to ADD to whatever a URL configured with `cors` answers `req` — empty for
/// a request carrying no `Origin`, and for one whose origin the configuration does not
/// admit.
///
/// `AllowMethods` and `AllowHeaders` are not stated here and `ExposeHeaders` is: the first
/// two answer the question a PREFLIGHT asks, while "the HTTP headers in your function
/// response that you want to expose" is about the response this one decorates.
pub(super) fn decoration(cors: &Cors, req: &RtRequest) -> Vec<(&'static str, String)> {
    let Some(origin) = stated_origin(req) else {
        return Vec::new();
    };
    let Some(admitted) = admitted(cors.allow_origins.as_deref(), origin) else {
        return Vec::new();
    };
    let mut permitted: Vec<(&'static str, String)> = vec![(ALLOW_ORIGIN_HEADER, admitted)];
    if let Some(exposed) = joined(cors.expose_headers.as_deref()) {
        permitted.push((EXPOSE_HEADERS_HEADER, exposed));
    }
    permitted.extend(credentials(cors));
    permitted
}

/// Add `permitted` to `response`.
///
/// Each header is SET rather than appended: the permission is the endpoint's own statement
/// of what the configuration grants, so a function that answered a header of the same name
/// does not leave the browser two values to choose between. A value no header can carry is
/// dropped rather than panicking on the request's path — a collection holding one states
/// nothing instead of failing the call — and is logged, since the configuration that holds
/// it was accepted by the control plane.
pub(super) fn decorate(response: &mut RtResponse, permitted: &[(&'static str, String)]) {
    for (name, value) in permitted {
        if response
            .headers_mut()
            .try_insert(*name, value.clone())
            .is_err()
        {
            ::tracing::info!(
                header = %name,
                "a function URL's CORS settings hold a value no response header can carry, \
                 so that permission is not stated"
            );
        }
    }
}

/// The value `Access-Control-Allow-Origin` carries for `origin` when `allowed` admits it, or
/// `None` when it does not.
///
/// An exact entry is echoed back, and the wildcard entry is answered AS the wildcard, which
/// is what it grants: "you can grant access to all origins using the wildcard character".
/// A collection the configuration left out, or left empty, admits no origin at all.
fn admitted(allowed: Option<&[String]>, value: &str) -> Option<String> {
    let allowed = allowed?;
    if allowed.iter().any(|entry| entry == value) {
        return Some(value.to_string());
    }
    allowed
        .iter()
        .any(|entry| entry == WILDCARD)
        .then(|| WILDCARD.to_string())
}

/// One collection as the single header value it is sent as, or `None` for a collection the
/// configuration left out or left empty.
fn joined(values: Option<&[String]>) -> Option<String> {
    values
        .filter(|values| !values.is_empty())
        .map(|values| values.join(LIST_SEPARATOR))
}

/// The credentials permission, stated only when the configuration allows them: the header's
/// one value is `true`, so a configuration that does not allow them states nothing rather
/// than stating `false`.
fn credentials(cors: &Cors) -> Option<(&'static str, String)> {
    (cors.allow_credentials == Some(true))
        .then(|| (ALLOW_CREDENTIALS_HEADER, CREDENTIALS_ALLOWED.to_string()))
}

#[cfg(test)]
mod tests {
    //! What the configuration makes of a request, over the collections a `Cors` can hold.
    //! The whole answer on the wire — the status, the body and the run that did or did not
    //! happen — is pinned in `tests/all/function_url_cors.rs`.

    use super::*;

    /// One row of the preflight READING: the case, the request's method, the headers a
    /// browser set on it, and whether it is a preflight.
    type PreflightRow<'r> = (&'r str, &'r str, &'r [(&'r str, &'r str)], bool);

    /// One row of the ADMISSION reading: the case, the collection, the value, and what the
    /// header carries for it.
    type AdmittedRow<'r> = (&'r str, Option<&'r [String]>, &'r str, Option<&'r str>);

    /// One row of the DECORATION: the case, the request's headers, and what the answer
    /// states.
    type DecorationRow<'r> = (&'r str, &'r [(&'r str, &'r str)], &'r [(&'r str, &'r str)]);

    /// One row of the PREFLIGHT answer: the case, the configuration, the origin the preflight
    /// came from, the method and the headers it asks about, and the permission the answer
    /// states.
    type AnsweredPreflightRow<'r> = (
        &'r str,
        Cors,
        &'r str,
        &'r str,
        Option<&'r str>,
        Option<&'r str>,
    );

    /// One request to a function URL: the method, and the headers a browser sets on it.
    fn request(method: &str, headers: &[(&str, &str)]) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method(method)
            .expect("the test request's method is a valid one");
        for (name, value) in headers {
            req.headers_mut()
                .insert((*name).to_string(), (*value).to_string());
        }
        req
    }

    /// One `Cors` holding the collections `allow_origins` and `allow_methods`, and no header
    /// collection ([`cors_allowing`] holds one).
    fn cors(allow_origins: Option<&[&str]>, allow_methods: Option<&[&str]>) -> Cors {
        cors_allowing(allow_origins, allow_methods, None)
    }

    /// One `Cors` holding all three collections a preflight is answered from.
    fn cors_allowing(
        allow_origins: Option<&[&str]>,
        allow_methods: Option<&[&str]>,
        allow_headers: Option<&[&str]>,
    ) -> Cors {
        let collection =
            |values: Option<&[&str]>| values.map(|v| v.iter().map(|e| (*e).to_string()).collect());
        Cors {
            allow_origins: collection(allow_origins),
            allow_methods: collection(allow_methods),
            allow_headers: collection(allow_headers),
            ..Cors::default()
        }
    }

    /// RULE: a preflight is an `OPTIONS` request carrying both of the headers a browser
    /// sends on one, and nothing else is one. The rows span the method — including another
    /// spelling of it, which is another method — each header's presence, and an empty value
    /// for each.
    #[test]
    fn only_a_request_carrying_both_preflight_headers_is_one() {
        let origin = ("origin", "https://example.test");
        let asked = ("access-control-request-method", "GET");
        // (case, method, headers, is a preflight)
        let rows: &[PreflightRow<'_>] = &[
            ("a preflight", "OPTIONS", &[origin, asked], true),
            (
                "a request whose method is another spelling of OPTIONS",
                "options",
                &[origin, asked],
                false,
            ),
            ("an OPTIONS request of the caller's own", "OPTIONS", &[], false),
            ("an OPTIONS request carrying only an origin", "OPTIONS", &[origin], false),
            (
                "an OPTIONS request carrying only the asked method",
                "OPTIONS",
                &[asked],
                false,
            ),
            (
                "an OPTIONS request whose origin is empty",
                "OPTIONS",
                &[("origin", ""), asked],
                false,
            ),
            (
                "an OPTIONS request whose asked method is empty",
                "OPTIONS",
                &[origin, ("access-control-request-method", " ")],
                false,
            ),
            ("a cross-origin GET", "GET", &[origin], false),
            ("a cross-origin GET carrying both headers", "GET", &[origin, asked], false),
        ];
        for (case, method, headers, expected) in rows {
            let read = preflight_of(&request(method, headers)).is_some();
            assert_eq!(
                read, *expected,
                "case {case:?}: expected a preflight == {expected}, got {read}"
            );
        }
    }

    /// RULE: a collection admits an entry it holds exactly, and every value when it holds
    /// the wildcard — which it then answers AS the wildcard — while a collection left out or
    /// left empty admits nothing.
    #[test]
    fn a_collection_admits_its_own_entries_and_the_wildcard_admits_every_value() {
        let listed = ["https://first.example".to_string(), "https://second.example".to_string()];
        let wildcard = [WILDCARD.to_string()];
        let empty: [String; 0] = [];
        // (case, the collection, the value, what the header carries)
        let rows: &[AdmittedRow<'_>] = &[
            ("an entry the collection holds", Some(&listed), "https://first.example", Some("https://first.example")),
            ("another entry of the same collection", Some(&listed), "https://second.example", Some("https://second.example")),
            ("a value the collection does not hold", Some(&listed), "https://third.example", None),
            ("a value differing only in case", Some(&listed), "https://FIRST.example", None),
            ("any value, under the wildcard", Some(&wildcard), "https://third.example", Some(WILDCARD)),
            ("the wildcard itself", Some(&wildcard), WILDCARD, Some(WILDCARD)),
            ("an empty collection", Some(&empty), "https://first.example", None),
            ("a collection the configuration left out", None, "https://first.example", None),
        ];
        for (case, allowed, value, expected) in rows {
            let stated = admitted(*allowed, value);
            assert_eq!(
                stated.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a preflight to a CORS-configured URL is answered 200 whatever it asks: the answer
    /// states the permission the configuration grants what was asked — the admitted origin,
    /// beside the `Vary: Origin` it was computed from — and states nothing at all where the
    /// configuration does not admit the origin, the asked method or one of the asked headers.
    /// Nothing is refused here: a browser handed no permission is what refuses the request it
    /// asked about.
    ///
    /// The rows span all three collections, the wildcard in each, each collection left out, the
    /// count of asked headers and the case they are asked in.
    #[test]
    fn a_preflight_is_answered_with_the_permission_the_configuration_grants() {
        let origins: &[&str] = &["https://allowed.example"];
        let methods: &[&str] = &["GET", "POST"];
        let headers: &[&str] = &["x-asked", "x-also"];
        let admitted_origin = Some("https://allowed.example");
        // (case, the configuration, the origin, the asked method, the asked headers, the
        // permission the answer states)
        let rows: &[AnsweredPreflightRow<'_>] = &[
            ("every part admitted", cors(Some(origins), Some(methods)), "https://allowed.example", "GET", None, admitted_origin),
            ("another admitted method", cors(Some(origins), Some(methods)), "https://allowed.example", "POST", None, admitted_origin),
            ("a method the configuration does not list", cors(Some(origins), Some(methods)), "https://allowed.example", "DELETE", None, None),
            ("an origin the configuration does not list", cors(Some(origins), Some(methods)), "https://other.example", "GET", None, None),
            ("every origin, under the wildcard", cors(Some(&[WILDCARD]), Some(methods)), "https://other.example", "GET", None, Some(WILDCARD)),
            ("every method, under the wildcard", cors(Some(origins), Some(&[WILDCARD])), "https://allowed.example", "DELETE", None, admitted_origin),
            ("no origin listed at all", cors(None, Some(methods)), "https://allowed.example", "GET", None, None),
            ("no method listed at all", cors(Some(origins), None), "https://allowed.example", "GET", None, None),
            ("a header the configuration lists", cors_allowing(Some(origins), Some(methods), Some(headers)), "https://allowed.example", "GET", Some("x-asked"), admitted_origin),
            ("that header asked in another case, which is the same field", cors_allowing(Some(origins), Some(methods), Some(headers)), "https://allowed.example", "GET", Some("X-Asked"), admitted_origin),
            ("every asked header listed", cors_allowing(Some(origins), Some(methods), Some(headers)), "https://allowed.example", "GET", Some("x-asked, x-also"), admitted_origin),
            ("one asked header the configuration does not list", cors_allowing(Some(origins), Some(methods), Some(headers)), "https://allowed.example", "GET", Some("x-asked, x-absent"), None),
            ("a header asked where none is listed at all", cors(Some(origins), Some(methods)), "https://allowed.example", "GET", Some("x-asked"), None),
            ("every header, under the wildcard", cors_allowing(Some(origins), Some(methods), Some(&[WILDCARD])), "https://allowed.example", "GET", Some("x-anything"), admitted_origin),
        ];
        for (case, configured, origin, method, asked_headers, expected) in rows {
            let answered = answered_preflight(
                configured,
                &Preflight {
                    origin,
                    method,
                    headers: *asked_headers,
                },
            );
            let status = answered.status().as_u16();
            assert_eq!(
                status, PREFLIGHT_STATUS,
                "case {case:?}: expected HTTP {PREFLIGHT_STATUS}, got {status}"
            );
            let stated = answered.headers().get(ALLOW_ORIGIN_HEADER);
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected {ALLOW_ORIGIN_HEADER} {expected:?}, got {stated:?}"
            );
            let varies = answered.headers().get(VARY_HEADER);
            let expected_vary = expected.map(|_| ORIGIN_HEADER_NAME);
            assert_eq!(
                varies, expected_vary,
                "case {case:?}: expected the answer to vary on {expected_vary:?}, got {varies:?}"
            );
            let methods_stated = answered.headers().get(ALLOW_METHODS_HEADER).is_some();
            assert_eq!(
                methods_stated,
                expected.is_some() && configured.allow_methods.is_some(),
                "case {case:?}: an answer that grants no permission states no method either, \
                 got {methods_stated}"
            );
        }
    }

    /// RULE: what the endpoint ADDS to the answer of an actual request is the admitted
    /// origin, the exposed headers and the credentials permission — and nothing at all for a
    /// request carrying no origin or one the configuration does not admit. The rows span the
    /// origin, the collections the decoration reads, and the ones it does not.
    #[test]
    fn an_actual_requests_answer_states_the_permission_for_an_admitted_origin() {
        let configured = Cors {
            allow_origins: Some(vec!["https://allowed.example".to_string()]),
            allow_methods: Some(vec!["GET".to_string()]),
            allow_headers: Some(vec!["x-asked".to_string()]),
            expose_headers: Some(vec!["x-made".to_string(), "x-also".to_string()]),
            allow_credentials: Some(true),
            max_age: Some(600),
        };
        // (case, the request's headers, what the answer states)
        let rows: &[DecorationRow<'_>] = &[
            (
                "an admitted origin",
                &[("origin", "https://allowed.example")],
                &[
                    ("access-control-allow-origin", "https://allowed.example"),
                    ("access-control-expose-headers", "x-made,x-also"),
                    ("access-control-allow-credentials", "true"),
                ],
            ),
            (
                "an origin the configuration does not admit",
                &[("origin", "https://other.example")],
                &[],
            ),
            ("no origin at all", &[], &[]),
            ("an empty origin", &[("origin", "")], &[]),
        ];
        for (case, headers, expected) in rows {
            let stated = decoration(&configured, &request("GET", headers));
            let stated: Vec<(&str, &str)> = stated
                .iter()
                .map(|(name, value)| (*name, value.as_str()))
                .collect();
            assert_eq!(
                stated.as_slice(),
                *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
