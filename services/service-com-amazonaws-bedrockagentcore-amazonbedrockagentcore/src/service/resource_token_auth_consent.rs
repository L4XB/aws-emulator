// SPDX-License-Identifier: CC0-1.0

//! The ROUTE that answers at the address a user authorizes an OAuth2 resource-token flow at.
//!
//! `GetResourceOauth2Token` answers an `authorizationUrl` for a USER to open, and this
//! emulator publishes that address on its OWN endpoint
//! ([`crate::state::resource_oauth2_authorization_url`]) because the provider's authorization
//! server is not reachable from here. This module is the other half of that address:
//!
//! * a `GET` (or the `HEAD` that asks only what is there) renders the consent page of the
//!   session the address names ([`crate::state::resource_token_auth_consent_page`]), out of the
//!   stored session alone, and records nothing — opening a page is a READ, so two users opening
//!   one are answered alike;
//! * a `POST` of one of the two addresses that page states records the user's own DECISION: an
//!   authorization is written on the session
//!   ([`crate::state::ResourceTokenAuthSessions::user_authorized`]), which is what makes it
//!   confirmable, and a declined one is written nowhere, so the session stays unconfirmable.
//!
//! An address no live session of this account stands behind — one this plane never handed out,
//! one whose window the clock has closed — is answered with a page naming no stored session at
//! all, so a fetch neither reports anything of a session it did not address nor enumerates what
//! this account holds.
//!
//! The model binds no operation to that path — a user's consent is not an API call, it is the
//! step the API points at — so the route is claimed through
//! [`smithy_server_runtime::Service::override_operation`] rather than through the generated
//! routing table, and `can_handle` claims the path beside this service's modelled ones.
//!
//! ## How this surface authenticates its caller
//!
//! Through the emulator's own front door, like every other surface this service serves. The
//! router resolves the operation and then verifies the request against the schemes that
//! operation declares BEFORE running it, so this path is checked exactly as a request to a
//! modelled operation is. [`ResourceTokenAuthConsent::auth_schemes`] names this service's own
//! SigV4 scheme, because the routing key of such a request names no modelled operation to read
//! the schemes from.
//!
//! The ADDRESS itself carries no credential: AWS hands out an address addressed by the pushed
//! authorization request and by nothing else, so this emulator hands out the same and the
//! request sent to it carries the sender's own credential — which is also what stands in for
//! the user authentication the vendor's authorization server performs, since no identity
//! provider of a vendor is reachable from here. WHICH session an address may then reach is
//! decided by the registry that handed it out, against the `request_uri` the address carries,
//! and nothing of a session a request did not address is reported.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;
use smithy_server_runtime::{http, BoxFuture, ErasedOperation, OperationContext, Service};

use crate::state::ResourceTokenAuthDecision;

/// The scheme a request to this surface is verified under: this service's own, as the model
/// declares it for every operation of it, named here because the routing key of such a request
/// names no modelled operation to read it from.
const CONSENT_AUTH_SCHEMES: &[&str] = &["aws.auth#sigv4"];

/// The status a request to this plane is answered under: the page of a session this emulator
/// holds (and the answer to a decision taken on one), a page naming no session for every other
/// address of that shape, and a page naming no decision for a `POST` that records none.
const PAGE_FOUND: u16 = 200;
/// See [`PAGE_FOUND`].
const PAGE_NO_SESSION: u16 = 404;
/// See [`PAGE_FOUND`].
const PAGE_NO_DECISION: u16 = 400;

/// Whether `parts` addresses this consent plane: one of the three methods it serves, on exactly
/// the path the addresses of this plane live at, for a request whose resolved routing key names
/// THIS endpoint (`route_keys`) or that resolves no key at all.
///
/// Used by `can_handle`, so a request to that path reaches this service — and is refused by the
/// router's authentication when it carries no credential — rather than being answered as an
/// unknown service for a URL this service published. A request whose key names ANOTHER endpoint
/// is left to that endpoint, so claiming this path cannot make two services claim one request.
pub fn claimed(parts: &http::request::Parts, route_keys: &[&str]) -> bool {
    if !serves_method(parts.method.as_str())
        || !crate::state::addresses_resource_token_auth_consent(&parts.uri.to_string())
    {
        return false;
    }
    smithy_server_runtime::resolve_route_key(parts).is_none()
        || service_common::routes_to_any(parts, route_keys)
}

/// Whether `method` is one this plane serves: the two a page is opened with, and the one a
/// decision is recorded with.
fn serves_method(method: &str) -> bool {
    matches!(method, "GET" | "HEAD" | "POST")
}

/// Serves the user authorization of one resource-token flow.
///
/// Owns the shared engine, as an operation does, because the session it reads and the
/// authorization it records are the ones the modelled operations of the flow read: nothing is
/// copied aside, so a consent and the confirmation that proves it cannot disagree about whether
/// the user authorized.
pub struct ResourceTokenAuthConsent<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> ResourceTokenAuthConsent<Eng> {
    /// Build the route from the shared engine, as this service's operations are built.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// Whether `req` addresses this plane, and so a request this route serves rather than one
    /// the routing table resolves.
    pub fn serves(req: &RtRequest) -> bool {
        serves_method(req.method())
            && crate::state::addresses_resource_token_auth_consent(req.uri())
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for ResourceTokenAuthConsent<Eng> {
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // Naming this service's own scheme is what makes the router verify the request — the
        // signature in the query of the address this service handed out — before this route
        // runs. NEVER an empty list: that would let anyone who can reach the emulator
        // authorize a flow.
        Some(CONSENT_AUTH_SCHEMES)
    }

    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let answer = match req.method() {
            // Opening the page is a READ of the session the address names.
            "GET" => self.page(req, ctx, true),
            "HEAD" => self.page(req, ctx, false),
            // The user's own decision, which is the one write of this plane.
            "POST" => self.decision(req),
            // Unreachable through an `override_operation` that hands this route only the
            // requests it claims; answered as the framework answers a request that named no
            // operation rather than guessed at.
            _ => None,
        };
        let answer = answer.unwrap_or_else(|| svc.definition().routing_error_response(req));
        Box::pin(async move { answer })
    }
}

impl<Eng: Send + Sync + 'static> ResourceTokenAuthConsent<Eng> {
    /// The consent page of the session `req` addresses, with the body omitted for the `HEAD`
    /// that asks only what is there (`body_wanted` false).
    ///
    /// A READ: the page states what the session already is, so opening it authorizes nothing
    /// and two users opening it are answered alike. The two addresses a decision is recorded at
    /// are signed for THIS session, so the page hands out no address of another.
    fn page(
        &self,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
        body_wanted: bool,
    ) -> Option<RtResponse> {
        let now = ::std::time::SystemTime::now();
        let session_uri = crate::state::resource_token_auth_consent_session(req.uri());
        let held = session_uri.as_deref().and_then(|session_uri| {
            let state = crate::state::service_state(&*self.engine)?;
            let store = state.lock();
            store
                .resource_token_auth_sessions
                .issued(session_uri, now)
                .cloned()
        });
        let (status, document) = match (&session_uri, &held) {
            (Some(session_uri), Some(session)) => {
                let endpoint = ctx.endpoint();
                let address = |decision| {
                    crate::state::resource_token_auth_decision_address(
                        endpoint.as_str(),
                        session_uri,
                        decision,
                    )
                };
                (
                    PAGE_FOUND,
                    crate::state::resource_token_auth_consent_page(
                        session,
                        &address(ResourceTokenAuthDecision::Allow),
                        &address(ResourceTokenAuthDecision::Deny),
                    ),
                )
            }
            _ => (
                PAGE_NO_SESSION,
                crate::state::resource_token_auth_no_session_page(),
            ),
        };
        served_page(status, &document, body_wanted)
    }

    /// Record the DECISION `req` carries on the session it addresses.
    ///
    /// The decision travels in the signed address the page handed out, so what is recorded is
    /// the address the user posted and never anything a request body claims: an authorization
    /// is written on the session, and a declined one is written nowhere at all — the session
    /// stays as unconfirmable as it was.
    fn decision(&self, req: &RtRequest) -> Option<RtResponse> {
        let now = ::std::time::SystemTime::now();
        let Some(decision) = crate::state::resource_token_auth_consent_decision(req.uri()) else {
            return served_page(
                PAGE_NO_DECISION,
                &crate::state::resource_token_auth_no_decision_page(),
                true,
            );
        };
        let session_uri = crate::state::resource_token_auth_consent_session(req.uri());
        let held = session_uri.as_deref().and_then(|session_uri| {
            let state = crate::state::service_state(&*self.engine)?;
            let mut store = state.lock();
            match decision {
                // The one write: the user authorized this flow, which is what makes the
                // session confirmable.
                ResourceTokenAuthDecision::Allow => {
                    store.resource_token_auth_sessions.user_authorized(session_uri, now)
                }
                // Nothing is recorded for a user who authorized nothing, so the session is
                // read as it stands.
                ResourceTokenAuthDecision::Deny => store
                    .resource_token_auth_sessions
                    .issued(session_uri, now)
                    .cloned(),
            }
        });
        let (status, document) = match held {
            Some(session) => (
                PAGE_FOUND,
                crate::state::resource_token_auth_decision_page(&session, decision),
            ),
            None => (
                PAGE_NO_SESSION,
                crate::state::resource_token_auth_no_session_page(),
            ),
        };
        served_page(status, &document, true)
    }
}

/// One answer of this plane: `document` as the plain-text page it is, under `status`, with the
/// body omitted for a `HEAD` (`body_wanted` false) while still reporting the page's own size.
///
/// `None` only when `status` is not a status code at all, which none of this plane's three is.
fn served_page(status: u16, document: &str, body_wanted: bool) -> Option<RtResponse> {
    let body = if body_wanted {
        document.as_bytes().to_vec()
    } else {
        Vec::new()
    };
    let mut response = RtResponse::new(StatusCode::try_from(status).ok()?, SdkBody::from(body));
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        crate::state::RESOURCE_TOKEN_AUTH_CONSENT_MEDIA_TYPE,
    );
    // The size of the page itself, which is what a `HEAD` of it reports with no body.
    headers.insert("content-length", document.len().to_string());
    // The page is served from this emulator's own origin, so the type it announces is the only
    // type it may be treated as.
    headers.insert("x-content-type-options", "nosniff");
    Some(response)
}
