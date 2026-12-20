// SPDX-License-Identifier: CC0-1.0

//! The SOCKET a custom domain name is reached on, and which api stage a request made there
//! is served by.
//!
//! `CreateDomainName` mints an address a client DIALS: "the domain name associated with the
//! regional endpoint for this custom domain name" (`DomainNameConfiguration$
//! ApiGatewayDomainName`) is the value a caller points its own DNS record at, and what a
//! client then sends a request to. An `ApiMapping` of that domain name says what answers
//! there — "the API mapping key" and the `{ApiId, Stage}` it binds — so a request to the
//! domain, optionally under a mapping key, is served exactly as the api's own `execute-api`
//! endpoint serves it.
//!
//! A name under API Gateway's own zone resolves to nothing on the machine this emulator runs
//! on, so each domain name is given a socket of the EMULATOR's own
//! ([`crate::state::domain_name_transport`]) and publishes the `host:port` that socket
//! answers on. This module is the handler the core hands each connection accepted there:
//!
//! 1. encryption is negotiated in band, because the address is published for `https` callers
//!    and the handshake's first bytes have to be read by this socket to tell a TLS client
//!    from a plaintext one ([`::service_common::in_band_tls`] states that reading);
//!
//!    a TLS connection is terminated HERE, under the certificate Certificate Manager holds
//!    for the `CertificateArn` the addressed endpoint names: "an AWS-managed certificate that
//!    will be used by the edge-optimized endpoint for this domain name. AWS Certificate
//!    Manager is the only supported source" (`DomainNameConfiguration$CertificateArn`), so
//!    the certificate a client of the custom domain is presented is that one and no other.
//!    The core's own TLS server presents the EMULATOR's certificate and takes no other
//!    ([`::emulator_server::TlsUpgrader`]), so it serves only the connections this address
//!    has no certificate of the account's for — a certificate ACM issued rather than one a
//!    caller imported key material for, and one whose material the directory no longer
//!    holds. Nothing is invented for those.
//!
//!    The material is read from the ONE shared directory the certificate's owner writes
//!    ([`::service_common::acm_certificate_key_material`]) and never leaves this process: it
//!    is held in memory, used to answer a handshake, and named in no log. It is read PER
//!    CONNECTION, off the record this socket serves, so a `CertificateArn` an
//!    `UpdateDomainName` swapped is presented on the next handshake; and WHICH certificate is
//!    presented follows the name the `ClientHello` asks for (RFC 6066 §3), through the one
//!    selection every presenting service of this tree shares
//!    ([`::service_common::acm_certificate_termination`]);
//!
//!    and a record that carries `MutualTlsAuthentication` ASKS the client for a certificate
//!    while it is at it — see the contract below;
//! 2. the request is read, bounded and handed on by the one HTTP endpoint both core-owned
//!    sockets of this service share ([`super::websocket::endpoint_http`]);
//! 3. before it is handed on, it is RE-ADDRESSED: an invoke is addressed at this emulator's own
//!    front door with THIS RECORD'S NAME carried in the reserved path namespace and the path
//!    and query the client sent left exactly as they arrived ([`addressed_target`]) — the same
//!    addressing a client that resolves no such name writes for itself. The record's own
//!    statement of what answers under it — the routing rule whose conditions the request meets,
//!    or the api mapping whose base path its path begins with, as the record's `RoutingMode`
//!    admits ([`super::domain_name_routing`]) — decides the api and stage, which is what makes
//!    the answer the stage's own, with its routes, authorizers, throttles, CORS configuration
//!    and integrations all applied by [`super::invoke`]. A request the record answers nothing
//!    for reaches no api at all and is refused `403`, the status API Gateway's front door turns
//!    such a request away with.
//!
//! The record's statements are read PER REQUEST, so a rule or a mapping created or deleted
//! after the connection was opened decides the next request on it; and the domain name is read
//! by the KEY its record is stored under, which never changes, so the socket always serves the
//! record a client dialled the address of.
//!
//! # The mutual-TLS contract
//!
//! `DomainName$MutualTlsAuthentication` is "the mutual TLS authentication configuration for a
//! custom domain name. If specified, API Gateway performs two-way authentication between the
//! client and the server. Clients must present a trusted certificate to access your API." The
//! three outcomes that follows from are served here, per connection:
//!
//! * a client that presents NO certificate is refused at the TLS LAYER — the client
//!   certificate is mandatory, so the handshake ends in a `certificate_required` alert and no
//!   HTTP response is ever written; a client that sent its request in the clear presents none
//!   either, and is refused the way the untrusted certificate below is;
//! * a client whose certificate the truststore does not TRUST completes the handshake and is
//!   refused in HTTP — `403` with the body every refusal of this service's data planes carries
//!   — because the trust decision is about the certificate, not about the transport;
//! * a client whose certificate chains to a CA of the truststore is served the stage the
//!   record's own statement names, and the LEAF it presented is stated to that stage, which
//!   reports it to the call as the `clientCert` of its request context
//!   ([`super::invoke::client_certificate`]) — the certificate is a fact of this handshake, and
//!   this socket is the only thing in the process that sees it.
//!
//! The truststore is the Amazon S3 object `MutualTlsAuthentication$TruststoreUri` addresses, at
//! the `TruststoreVersion` the record names, read PER CONNECTION through the emulator's own
//! object store ([`::service_common::s3_object_read`]) so a truststore a caller re-staged takes
//! effect on the next connection. The CA certificates in it are the trust anchors a presented
//! chain is validated against, by the TLS library's own path validation — so trust is a
//! property of the certificate the client presented, never of anything this emulator stored.

use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use ::emulator_server::{ListenerConn, NativeHandler, TlsUpgrader};
use ::service_common::acm_certificate_key_material::{
    CertificateKeyMaterial, CertificateKeyMaterialDirectory,
};
use ::service_common::in_band_tls::{Prefixed, TLS_RECORD_FIRST_BYTE};
use ::smithy_server_runtime::EmbeddedEmulator;
use ::tokio::io::AsyncReadExt as _;

// The two `rustls` modules whose names warn that implementing their traits REPLACES a
// verification the library would otherwise do, imported under names that say which side of
// the handshake each belongs to. What is implemented from them here decides that a CLIENT
// certificate was PRESENTED at all; whether it is TRUSTED is decided after the handshake,
// against the record's own truststore ([`trust_verdict`]). No verification of a peer is
// turned off, and nothing here verifies a SERVER certificate, because this code is the
// server.
use ::rustls::client::{danger as handshake_signatures};
use ::rustls::server::{danger as client_certificates};

use super::invoke::client_certificate;
use super::websocket::endpoint_http::{Addressed, Readdress};
use crate::state::ComAmazonawsApigatewayv2Apigatewayv2State as ServiceStore;

// WHICH statement of the record answers a request — a routing rule of it or one of its api
// mappings, as its `RoutingMode` admits. A child of THIS module because the api-mapping half
// of that reading ([`matching_mapping`]) lives here and both front doors of a custom domain
// name already ask it here; its file sits beside this one rather than in a directory of its
// own, which is what the path says.
#[path = "domain_name_routing.rs"]
pub(in crate::service) mod routing;

/// The status API Gateway's front door turns a request away with when it reaches no api of
/// the account — here, a path no api mapping of the domain name answers to — and the sentence
/// it carries, which is the one every refusal of this service's data planes carries
/// (`super::data_plane::FORBIDDEN_MESSAGE`).
const FORBIDDEN: u16 = super::data_plane::FORBIDDEN_STATUS;
const FORBIDDEN_MESSAGE: &str = super::data_plane::FORBIDDEN_MESSAGE;

/// The status a request whose `Host` is not the name this address was published for is
/// answered with — the status for a request that reached a server unwilling to answer for the
/// authority it named (RFC 9110 §15.5.22) — and the sentence beside it.
const MISDIRECTED_REQUEST: u16 = 421;
const NOT_THIS_DOMAIN_NAME: &str = "Misdirected Request";

/// How long the whole PRE-REQUEST phase on this address may take — the first byte a client
/// sends, and the TLS handshake that byte begins — matching the deadline the core puts on a
/// handshake its own TLS server runs: a client that completes TCP and then sends nothing, or
/// stalls part way through the handshake, cannot hold the connection permit the core issued
/// for it.
///
/// `pub(in crate::service)` because the READ of the request head that follows it is bounded by
/// the same span, stated once here: that reading is shared with the api's own socket
/// (`super::websocket::transport::HEAD_DEADLINE`), so one slow client costs the same wherever
/// it dials.
pub(in crate::service) const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(10);

/// How many DISTINCT certificates ONE connection loads key material for.
///
/// A connection presents one certificate, chosen by the name the `ClientHello` asked for, so
/// what this bounds is the SELECTION the choice is made over: the loading a single connection
/// costs is capped by a constant rather than by how many configuration entries a caller sent.
/// It is the shared ceiling on how many certificates ONE resource can reference at all
/// ([`::service_common::acm_certificate_associations::MAX_CERTIFICATES_PER_RESOURCE`], the
/// ceiling this service already resolves a request's certificates under), so no certificate a
/// domain name can actually hold is left out of the selection.
const MAX_CERTIFICATES_PRESENTED: usize =
    ::service_common::acm_certificate_associations::MAX_CERTIFICATES_PER_RESOURCE;

/// Open the socket `domain_name` is reached on, answering the socket itself and the
/// `host:port` it landed on — the address that record publishes as its `ApiGatewayDomainName`.
///
/// The core owns the socket, the interface, the port and the connection caps; this hands it
/// the handler and answers the HANDLE, which the caller remembers on this service's own store
/// once the record is written ([`crate::state::domain_name_transport`]) — so a create that is
/// refused after this point leaves nothing listening and displaces no socket another domain
/// name holds. Dropping the handle closes the port. `Err` when this service was mounted on an
/// engine with no listener surface, or when the core could not bind: the caller then publishes
/// the address of this emulator's own front door, which answers the record for a client that
/// states its name there (`crate::state::api_gateway_domain_address`), there being no address of
/// its own to hand out.
///
/// `callback` is the in-process transport a request accepted there is served over — the handle
/// the operation that mints the domain name is given (`OperationContext::callback`), kept for
/// the socket's whole life because a request arriving on it is served by this emulator's own
/// front door — and `identity` this service's own vended identity, which a credential presented
/// to the socket is verified under: both are what the WEBSOCKET plane behind this address needs
/// to serve a connection that has no request context of its own
/// ([`super::websocket::transport::WebSocketPlane`]).
pub async fn open_for_domain_name<Eng: Send + Sync + 'static>(
    engine: &::std::sync::Arc<Eng>,
    callback: EmbeddedEmulator,
    identity: ::smithy_server_runtime::ServiceIdentity,
    domain_name: &str,
) -> Result<Opened, String> {
    let shared = (&**engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .ok_or_else(|| "this emulator's engine has no listener surface".to_string())?;
    let state = crate::state::service_state(&**engine)
        .ok_or_else(|| "this emulator's engine does not carry this service's store".to_string())?;
    let listeners = shared.listeners();
    let handler = DomainNameSocket {
        state: state.clone(),
        domain_name: domain_name.to_string(),
        callback: callback.clone(),
        // The WEBSOCKET data plane, for a client that DIALS a WebSocket api of this account
        // through this record: an opening handshake accepted here is served by that plane, on
        // the api stage the record's own statement names
        // ([`super::websocket::transport::WebSocketPlane`]). An emulator carrying no connection
        // registry leaves this `None`, and a handshake is then served as the ordinary HTTP
        // request it is, which is what an address that can switch no protocol answers.
        plane: match super::websocket::transport::WebSocketPlane::of(engine, callback, identity) {
            Ok(plane) => Some(plane),
            Err(reason) => {
                ::tracing::warn!(
                    %domain_name,
                    %reason,
                    "this custom domain name's address completes no WebSocket handshake"
                );
                None
            }
        },
        // The shared directory the key material of the certificate this domain name PRESENTS
        // lives in: that certificate is Certificate Manager's resource, in that service's
        // store, which this one cannot see.
        key_material: crate::state::domain_name_transport::certificate_key_material_directory(
            &**engine,
        ),
        // The core's own TLS server, for a client that dialled `https` where this address has
        // no certificate of the account's to present. A core that cannot prepare it leaves
        // this `None`, and such a client is then refused at the first byte rather than being
        // answered in the clear.
        upgrader: listeners.tls_upgrader().ok(),
    };
    // Opened on a task of its OWN, so a runtime that cannot bind a socket at all — one built
    // with no IO driver, which is what a host that drives this emulator in process may hand a
    // request — leaves this create without an address of its own instead of taking the request
    // down with it.
    let opened = ::tokio::spawn(async move { listeners.tcp_plaintext(handler).await }).await;
    let listener = match opened {
        Ok(Ok(listener)) => Arc::new(listener),
        Ok(Err(error)) => {
            return Err(format!(
                "the custom domain name's socket could not be opened: {error}"
            ))
        }
        Err(error) => {
            return Err(format!(
                "the custom domain name's socket could not be opened on this runtime: {error}"
            ))
        }
    };
    let authority = crate::state::domain_name_transport::authority_of(&listener);
    ::tracing::info!(
        %domain_name,
        %authority,
        "opened the socket a custom domain name is reached on"
    );
    Ok(Opened {
        authority,
        listener,
    })
}

/// The socket one custom domain name is reached on, before the record that owns it is written:
/// the address it landed on, and the handle whose life is that record's.
pub struct Opened {
    /// The `host:port` a client dials, which is what the record publishes.
    pub authority: String,
    /// The listener itself. Dropping it closes the port, which is what a create refused after
    /// the socket was opened does.
    pub listener: Arc<::emulator_server::ResourceListener>,
}

/// The handler the core hands each connection accepted on ONE custom domain name's socket.
///
/// It carries the shared store (so every request reads the records the control plane writes),
/// the key the domain name is stored under, and the in-process transport the request is served
/// over.
struct DomainNameSocket {
    state: ::engine::ServiceState<ServiceStore>,
    domain_name: String,
    callback: EmbeddedEmulator,
    /// The WEBSOCKET data plane an opening handshake accepted here is served by, and `None` on
    /// an emulator that carries nothing to serve one from; see [`open_for_domain_name`].
    plane: Option<super::websocket::transport::WebSocketPlane>,
    /// The shared directory the serving material of an imported Certificate Manager
    /// certificate lives in, and `None` on an engine that carries none.
    key_material: Option<::engine::ServiceState<CertificateKeyMaterialDirectory>>,
    upgrader: Option<TlsUpgrader>,
}

impl NativeHandler for DomainNameSocket {
    fn serve(&self, conn: ListenerConn) -> Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        // Owned clones before the future: the core's handler contract hands back a `'static`
        // future, so nothing may borrow `&self` across it.
        let state = self.state.clone();
        let domain_name = self.domain_name.clone();
        let callback = self.callback.clone();
        let upgrader = self.upgrader.clone();
        let key_material = self.key_material.clone();
        let plane = self.plane.clone();
        Box::pin(async move {
            let Some(Accepted {
                mut conn,
                verdict,
                presented,
            }) = accepted(
                conn,
                &state,
                &domain_name,
                &callback,
                key_material.as_ref(),
                upgrader,
            )
            .await
            else {
                return;
            };
            // A client whose certificate the record's truststore does NOT trust reaches no api
            // of the account — "clients must present a trusted certificate to access your API"
            // (`DomainName$MutualTlsAuthentication`) — so every request on such a connection is
            // answered the refusal this front door turns a request away with, in HTTP: the
            // handshake completed, and the trust decision is about the certificate rather than
            // about the transport. A client that presented NO certificate never reaches here at
            // all: its handshake is refused at the TLS layer ([`accepted`]), with no HTTP
            // response ever written.
            if verdict == ClientVerdict::Untrusted {
                let refused: Readdress = Arc::new(|_parts: &::http::request::Parts| {
                    Addressed::Refused(FORBIDDEN, FORBIDDEN_MESSAGE)
                });
                super::websocket::endpoint_http::serve_readdressed(
                    callback,
                    conn,
                    Some(refused),
                    super::websocket::endpoint_http::Arrival::ApiDataPlane,
                    None,
                )
                .await;
                return;
            }
            // WHICH of this address's two halves serves the connection, which only the request
            // head says: an RFC 6455 OPENING HANDSHAKE switches the connection to another
            // protocol and then carries frames both ways, and a request re-addressed at this
            // emulator's own front door can do neither — that door serves one buffered request
            // per call. So the head is read here, by the same reading the api's own socket makes
            // of it, and a handshake the record answers for is handed to the WebSocket plane
            // with every byte read replayed to it ([`websocket_stage`]); every other connection
            // is served exactly as before, its bytes replayed to the HTTP endpoint, which reads
            // the request the client sent.
            let (head, offer) =
                super::websocket::transport::head_offered(&mut conn).await;
            let upgraded = offer
                .as_ref()
                .filter(|offer| offer.is_opening_handshake())
                .and_then(|offer| websocket_stage(&state, &domain_name, offer));
            if let (Some((api_id, stage_name)), Some(plane), Some(offer)) = (upgraded, plane, offer)
            {
                plane
                    .serve(
                        super::websocket::transport::Front::CustomDomainName(domain_name),
                        super::websocket::transport::Handshaking {
                            api_id,
                            stage_name,
                            offer,
                            head,
                        },
                        conn,
                    )
                    .await;
                return;
            }
            let conn: ListenerConn = Box::new(Prefixed::new(head, conn));
            let readdress: Readdress = Arc::new(move |parts: &::http::request::Parts| {
                invoke_target(&state, &domain_name, parts)
            });
            // The CERTIFICATE this connection's handshake presented, stated to the plane that
            // serves the request as the token it is held under: the call reports it as the
            // `clientCert` of its own request context ([`client_certificate`]). The HOLD lives
            // as long as this connection does — it is dropped with this future — so the token
            // resolves to nothing once the connection is gone.
            let stated = presented
                .as_ref()
                .map(|presenting| presenting.token().to_string());
            super::websocket::endpoint_http::serve_readdressed(
                callback,
                conn,
                Some(readdress),
                // Every request this address serves is an invoke of an api of this account:
                // the api mapping the request's base path matches names the api and the stage
                // ([`invoke_target`]) and a path no mapping answers is refused above, so a
                // request a browser sent from another site is served here and recorded as
                // having been, and the api's own `CorsConfiguration` decides the decoration of
                // the answer.
                super::websocket::endpoint_http::Arrival::ApiDataPlane,
                stated,
            )
            .await;
            drop(presented);
        })
    }
}

/// The WEBSOCKET api stage the record `domain_name` serves the opening handshake `offer` with,
/// or `None` when this address answers it with no WebSocket connection at all.
///
/// A WebSocket api behind a custom domain name is DIALLED at that record's address — the client
/// is handed `wss://{domain}/{base-path}` rather than the api's own `ApiEndpoint` — so what
/// names the api and the stage is the record's own statement ([`routing::target`], the one
/// reading every front door of a custom domain name shares), not the path's first segment: the
/// handshake's path is the base path the statement matched, and a WEBSOCKET api routes by its
/// `RouteSelectionExpression` rather than by path, so nothing under that base path names a
/// stage.
///
/// `None` for every case this address completes no handshake for, each of which is then served
/// as the ordinary HTTP request it is — and so answered by the reading that already decides it
/// ([`invoke_target`]), rather than by a second refusal written here:
///
/// * a `Host` this socket does not answer for ([`stands_for_host`]), which the HTTP half
///   answers [`MISDIRECTED_REQUEST`];
/// * a record this store no longer holds, and a path no statement of it answers, which that
///   half answers [`FORBIDDEN`];
/// * a statement naming an api the account no longer holds, and one naming an HTTP api — an
///   upgrade request to an HTTP api's stage is an ordinary request to that api's routes, which
///   is that api's own data plane ([`super::invoke`]) and no handshake.
fn websocket_stage(
    state: &::engine::ServiceState<ServiceStore>,
    domain_name: &str,
    offer: &super::websocket::transport::Offer,
) -> Option<(String, String)> {
    let authority = offer.header(::http::header::HOST.as_str())?;
    let host = ::service_common::data_plane_addressing::host_only(&authority);
    if !stands_for_host(domain_name, host) {
        return None;
    }
    let store = state.lock();
    let record = store.domain_names.get(domain_name)?;
    let served = routing::target(record, offer.path(), offer.fields())?;
    let api = store.apis.get(served.api_id)?;
    (api.protocol_type == crate::state::WEBSOCKET_PROTOCOL_TYPE)
        .then(|| (served.api_id.to_string(), served.stage.to_string()))
}

/// What the mutual-TLS configuration of a custom domain name made of the client on ONE
/// connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientVerdict {
    /// The record enforces no mutual TLS, so no client certificate was asked for.
    NotEnforced,
    /// The client presented a certificate that chains to a CA of the record's truststore.
    Trusted,
    /// The client presented NO certificate the record's truststore trusts: one the truststore
    /// does not trust, none at all on a connection in the clear, and every certificate where
    /// no CA could be read out of the truststore at all.
    Untrusted,
}

/// What ACCEPTING one connection on this address settled: the stream the request is read
/// from, what the record's mutual TLS made of the client, and the certificate the handshake
/// observed.
struct Accepted {
    /// The stream this connection's requests are read from — the TLS stream for a connection
    /// terminated here, and the client's own bytes for one sent in the clear.
    conn: ListenerConn,
    /// What the record's mutual TLS made of the client ([`ClientVerdict`]).
    verdict: ClientVerdict,
    /// The CLIENT CERTIFICATE this handshake presented, HELD for as long as the connection
    /// lasts and stated on every request it carries by the token it is held under
    /// ([`client_certificate::presenting`]): the leaf a mutual-TLS record asked for and its
    /// truststore trusted, and `None` for every connection that presented none. Observed
    /// ONCE, where the handshake ran; dropping it withdraws the certificate.
    presented: Option<client_certificate::Presenting>,
}

/// The connection with encryption negotiated and the record's mutual TLS applied: terminated
/// HERE under the certificate the record's addressed endpoint names, handed to the core's own
/// TLS server when this address holds no material for any certificate the record names, and
/// read as it stands when the client sent its request in the clear.
///
/// `None` when there is nothing to serve on the connection: a client that sent nothing, a TLS
/// handshake that was not completed — which is what a client presenting NO certificate to a
/// record that requires one gets, with no HTTP response ever written — and a TLS connection on
/// an emulator with no certificate to present and no TLS server of its own prepared.
///
/// The protocol versions are the library's defaults, TLS 1.2 and TLS 1.3. `SecurityPolicy` is
/// a MINIMUM — the service serves a domain name under
/// [`crate::state::ENFORCED_SECURITY_POLICY`] only, and every version negotiated here is at
/// or above it — so no record's policy admits a version this address would refuse.
async fn accepted(
    mut conn: ListenerConn,
    state: &::engine::ServiceState<ServiceStore>,
    domain_name: &str,
    callback: &EmbeddedEmulator,
    key_material: Option<&::engine::ServiceState<CertificateKeyMaterialDirectory>>,
    upgrader: Option<TlsUpgrader>,
) -> Option<Accepted> {
    // ONE deadline over the whole pre-request phase, taken before the first read: a client
    // that completes TCP and then sends nothing — or stalls part way through the handshake —
    // cannot hold the connection permit the core issued for it for longer than this. The
    // discriminator read is inside it, because an accepted connection that never sends a byte
    // is exactly the stall this bound exists for, and the key loading the certificate
    // selection needs is too (how many certificates it loads at all is capped by
    // [`MAX_CERTIFICATES_PRESENTED`]).
    let deadline = ::tokio::time::Instant::now() + HANDSHAKE_DEADLINE;
    let mut first = [0u8; 1];
    match ::tokio::time::timeout_at(deadline, conn.read(&mut first)).await {
        Ok(Ok(1)) => {}
        _ => return None,
    }
    let prefixed: ListenerConn = Box::new(Prefixed::new(first.to_vec(), conn));
    // WHERE the record's mutual-TLS truststore is, read off the record itself: a client
    // certificate is asked for exactly when the record names one, and what the certificate is
    // validated against is the object that address holds.
    let truststore = mutual_tls_truststore(state, domain_name);
    if first[0] != TLS_RECORD_FIRST_BYTE {
        // A request in the clear presents no certificate at all, so a record that enforces
        // mutual TLS has none of its truststore's to trust: such a connection reaches no api
        // of the account. Only a record that enforces none is served the other half of this
        // address.
        let verdict = match truststore.is_some() {
            true => ClientVerdict::Untrusted,
            false => ClientVerdict::NotEnforced,
        };
        return Some(Accepted {
            conn: prefixed,
            verdict,
            presented: None,
        });
    }
    // The TRUST ANCHORS of that truststore, read before the handshake, through the emulator's
    // own object store — so a truststore a caller re-staged takes effect on the next
    // connection, and nothing of this service's store is held while the object is read.
    let anchors = match truststore.as_ref() {
        Some(truststore) => Some(trust_anchors(callback, truststore).await),
        None => None,
    };
    let mutual_tls = anchors.is_some();
    let certificates = presented_certificates(state, domain_name, key_material);
    let Some(config) = ::service_common::acm_certificate_termination::server_config(
        &certificates,
        &[],
        client_certificate_verifier(mutual_tls),
    ) else {
        // No certificate of the account's to present: the connection is served by the core's
        // own TLS server, under the emulator's own certificate. Nothing is invented for it.
        let upgrader = upgrader?;
        // ALPN `None`: a client of this address offers `http/1.1` or nothing, and what follows
        // is HTTP/1.1 either way. Under the SAME deadline, so a handshake the core's server
        // drives is bounded exactly like one this address drives itself.
        return match ::tokio::time::timeout_at(deadline, upgrader.accept(prefixed, None)).await {
            Ok(Ok((upgraded, _negotiated))) => Some(Accepted {
                conn: upgraded,
                // That server asks for no client certificate, so this connection presented
                // none: a record that enforces mutual TLS has nothing of its truststore's to
                // trust on it.
                verdict: match mutual_tls {
                    true => ClientVerdict::Untrusted,
                    false => ClientVerdict::NotEnforced,
                },
                presented: None,
            }),
            Ok(Err(error)) => {
                ::tracing::debug!(
                    %error,
                    "a TLS handshake on a custom domain name's own address was not completed \
                     by the core's TLS server"
                );
                None
            }
            Err(_timed_out) => None,
        };
    };
    let acceptor = ::tokio_rustls::TlsAcceptor::from(config);
    let stream = match ::tokio::time::timeout_at(deadline, acceptor.accept(prefixed)).await {
        Ok(Ok(stream)) => stream,
        Ok(Err(error)) => {
            // A client that presented no certificate where one is required ends HERE, with no
            // HTTP response ever written — which is what a mutual-TLS front door answers such
            // a client.
            ::tracing::debug!(
                %error,
                "a TLS handshake on a custom domain name's own address was not completed"
            );
            return None;
        }
        Err(_timed_out) => return None,
    };
    let (verdict, presented) = match anchors {
        None => (ClientVerdict::NotEnforced, None),
        Some(anchors) => {
            let chain: Vec<::rustls::pki_types::CertificateDer<'static>> = stream
                .get_ref()
                .1
                .peer_certificates()
                .map(|presented| {
                    presented
                        .iter()
                        .map(|der| der.clone().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            let verdict = trust_verdict(&anchors, &chain);
            // The LEAF of the chain the client presented, held for this connection and stated
            // to the plane that serves its requests ([`client_certificate`]) — only where the
            // truststore TRUSTED it, because a client it did not trust reaches no api of the
            // account at all.
            let held = (verdict == ClientVerdict::Trusted)
                .then(|| chain.first())
                .flatten()
                .map(|leaf| client_certificate::presenting(leaf.as_ref()));
            (verdict, held)
        }
    };
    Some(Accepted {
        conn: Box::new(stream) as ListenerConn,
        verdict,
        presented,
    })
}

/// WHERE the mutual-TLS truststore of the record `domain_name` is, for a record that enforces
/// mutual TLS, or `None` for one that enforces none and for a record this store no longer
/// holds.
///
/// The address is the `s3://bucket/key` of `MutualTlsAuthentication$TruststoreUri` — read
/// through the one reading of that form this tree has
/// ([`::service_common::s3_uri::object_address`]), the same one the control plane processes
/// the truststore with — at the `TruststoreVersion` the record names, in the Region the record
/// was created in, which is the Region its object store holds the object in.
///
/// Read under the store's lock, which is released before anything else happens: a handshake, a
/// truststore read and a forwarded request never hold this service's store.
fn mutual_tls_truststore(
    state: &::engine::ServiceState<ServiceStore>,
    domain_name: &str,
) -> Option<Truststore> {
    let store = state.lock();
    let record = store.domain_names.get(domain_name)?;
    let configuration = &record.mutual_tls_authentication.as_ref()?.configuration;
    let uri = configuration.truststore_uri.as_deref()?.trim();
    let (bucket, key) = ::service_common::s3_uri::object_address(uri)?;
    Some(Truststore {
        bucket,
        key,
        version: configuration.truststore_version.clone(),
        region: record.region.clone(),
    })
}

/// The address of one record's mutual-TLS truststore object; see [`mutual_tls_truststore`].
struct Truststore {
    bucket: String,
    key: String,
    version: Option<String>,
    region: String,
}

/// The CA certificates of the record's truststore: the PEM certificate blocks of the object
/// `truststore` addresses, read at the version the record names and at the object's current
/// version when it names none, through the emulator's own Amazon S3.
///
/// EMPTY for a truststore nothing could be read from — an object the store holds nothing for
/// at that address or under that version, one no read is permitted of, one larger than this
/// service reads ([`crate::state::mutual_tls_truststore::MAX_TRUSTSTORE_BYTES`], the one
/// ceiling the control plane processes a truststore under) and one holding no certificate — in
/// which case no client certificate chains to a trusted CA and every client is refused. The
/// object's own bytes are never logged, and the read is a READ: it changes nothing a later
/// caller sees.
async fn trust_anchors(
    callback: &EmbeddedEmulator,
    truststore: &Truststore,
) -> Vec<::rustls::pki_types::CertificateDer<'static>> {
    let read = ::service_common::s3_object_read::read_object(
        callback,
        &truststore.region,
        &truststore.bucket,
        &truststore.key,
        truststore.version.as_deref(),
        crate::state::mutual_tls_truststore::MAX_TRUSTSTORE_BYTES,
    )
    .await;
    match read {
        ::service_common::s3_object_read::ObjectRead::Served(body) => {
            let mut reader = ::std::io::BufReader::new(body.as_slice());
            ::rustls_pemfile::certs(&mut reader)
                .filter_map(Result::ok)
                .collect()
        }
        unreadable => {
            ::tracing::debug!(
                outcome = ?unreadable,
                versioned = truststore.version.is_some(),
                "a custom domain name's mutual-TLS truststore could not be read, so no client \
                 certificate is trusted"
            );
            Vec::new()
        }
    }
}

/// What the truststore `anchors` make of the chain `presented`: `Trusted` when the leaf chains
/// to one of the anchors by the TLS library's own path validation, and `Untrusted` otherwise —
/// which is every chain when the truststore yielded no anchor at all.
///
/// Trust is therefore a property of the certificate the client presented, never of anything
/// this emulator stored.
fn trust_verdict(
    anchors: &[::rustls::pki_types::CertificateDer<'static>],
    presented: &[::rustls::pki_types::CertificateDer<'static>],
) -> ClientVerdict {
    let Some((leaf, intermediates)) = presented.split_first() else {
        return ClientVerdict::Untrusted;
    };
    let mut roots = ::rustls::RootCertStore::empty();
    for anchor in anchors {
        let _ = roots.add(anchor.clone());
    }
    let built = ::rustls::server::WebPkiClientVerifier::builder_with_provider(
        Arc::new(roots),
        ::service_common::acm_certificate_termination::provider(),
    )
    .build();
    let Ok(verifier) = built else {
        return ClientVerdict::Untrusted;
    };
    match verifier.verify_client_cert(leaf, intermediates, ::rustls::pki_types::UnixTime::now()) {
        Ok(_verified) => ClientVerdict::Trusted,
        Err(error) => {
            ::tracing::debug!(
                %error,
                "a client certificate presented to a custom domain name does not chain to its \
                 truststore"
            );
            ClientVerdict::Untrusted
        }
    }
}

/// The client-certificate verifier this address answers a handshake with: one for a record
/// that enforces mutual TLS, and `None` — asking for no client certificate — for a record that
/// enforces none.
fn client_certificate_verifier(
    mutual_tls: bool,
) -> Option<Arc<dyn client_certificates::ClientCertVerifier>> {
    mutual_tls.then(|| {
        Arc::new(RequiresAClientCertificate(
            ::service_common::acm_certificate_termination::provider(),
        )) as Arc<dyn client_certificates::ClientCertVerifier>
    })
}

/// The client-certificate verifier of a mutual-TLS address: a certificate is MANDATORY, and
/// any certificate completes the handshake.
///
/// That split is the contract this front door serves: a client presenting NO certificate is
/// refused at the TLS layer with no HTTP response, while one presenting a certificate the
/// truststore does not trust is answered `403` — an HTTP answer, so its handshake completed.
/// The trust decision therefore happens after the handshake, against the truststore's own
/// anchors ([`trust_verdict`]), and this verifier decides only that a certificate was
/// presented at all.
#[derive(Debug)]
struct RequiresAClientCertificate(Arc<::rustls::crypto::CryptoProvider>);

impl client_certificates::ClientCertVerifier for RequiresAClientCertificate {
    fn offer_client_auth(&self) -> bool {
        true
    }

    fn client_auth_mandatory(&self) -> bool {
        true
    }

    /// No CA names are advertised: this service's model carries no member saying a truststore's
    /// CA names are advertised, so a client chooses which certificate to present on its own.
    fn root_hint_subjects(&self) -> &[::rustls::DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _end_entity: &::rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[::rustls::pki_types::CertificateDer<'_>],
        _now: ::rustls::pki_types::UnixTime,
    ) -> Result<client_certificates::ClientCertVerified, ::rustls::Error> {
        Ok(client_certificates::ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &::rustls::pki_types::CertificateDer<'_>,
        dss: &::rustls::DigitallySignedStruct,
    ) -> Result<handshake_signatures::HandshakeSignatureValid, ::rustls::Error> {
        ::rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &::rustls::pki_types::CertificateDer<'_>,
        dss: &::rustls::DigitallySignedStruct,
    ) -> Result<handshake_signatures::HandshakeSignatureValid, ::rustls::Error> {
        ::rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<::rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// The serving material of each certificate the record `domain_name` names, in the order its
/// `DomainNameConfigurations` name them, each certificate only once and at most
/// [`MAX_CERTIFICATES_PRESENTED`] of them, skipping every certificate this emulator holds no
/// material for.
///
/// Empty for a record this store no longer holds, for one whose endpoints name no certificate,
/// and for certificates Certificate Manager ISSUED rather than ones a caller imported key
/// material for — no private key for those exists anywhere here.
///
/// The work ONE connection costs is therefore capped by a constant rather than by how many
/// configuration entries the caller sent: a list naming the same certificate many times loads
/// it once, and a longer list than a domain name can reference at all is cut to the ceiling.
///
/// LOCK ORDER: this service's own store first and the shared directory second, which is the
/// order that directory documents; neither is held while the handshake runs.
fn presented_certificates(
    state: &::engine::ServiceState<ServiceStore>,
    domain_name: &str,
    key_material: Option<&::engine::ServiceState<CertificateKeyMaterialDirectory>>,
) -> Vec<Arc<CertificateKeyMaterial>> {
    let certificate_arns: Vec<String> = {
        let store = state.lock();
        let Some(record) = store.domain_names.get(domain_name) else {
            return Vec::new();
        };
        let mut seen: ::std::collections::BTreeSet<&str> = ::std::collections::BTreeSet::new();
        record
            .configurations
            .iter()
            .filter_map(|endpoint| endpoint.certificate_arn.as_deref())
            .filter(|arn| seen.insert(arn))
            .take(MAX_CERTIFICATES_PRESENTED)
            .map(str::to_string)
            .collect()
    };
    let Some(directory) = key_material else {
        return Vec::new();
    };
    let directory = directory.lock();
    certificate_arns
        .iter()
        .filter_map(|arn| directory.material(arn))
        .collect()
}

/// Where a request `parts` addresses goes on the custom domain name `domain_name`: the stage
/// its api mapping names, addressed at this emulator's own front door, with the query string
/// the client sent carried on unchanged.
///
/// Two things are refused here, and nothing else is:
///
/// * a `Host` this socket does not stand for ([`addressed_to_this_domain_name`]). The address
///   is published for ONE domain name, and what a client sends as `Host` is the name it
///   resolved — so the name this socket serves, and the loopback address the socket itself
///   landed on, are the two fields it answers for;
/// * a request no statement of the record answers ([`addressed_target`]), which reaches no
///   api of the account.
fn invoke_target(
    state: &::engine::ServiceState<ServiceStore>,
    domain_name: &str,
    parts: &::http::request::Parts,
) -> Addressed {
    if !addressed_to_this_domain_name(domain_name, parts) {
        return Addressed::Refused(MISDIRECTED_REQUEST, NOT_THIS_DOMAIN_NAME);
    }
    let store = state.lock();
    let Some(record) = store.domain_names.get(domain_name) else {
        return Addressed::Refused(FORBIDDEN, FORBIDDEN_MESSAGE);
    };
    addressed_target(
        record,
        &parts.uri,
        &parts.headers,
        // Which PLANE of this service the selected statement's api belongs to, read off the
        // same store the record came from: an HTTP api's routes are served by
        // [`super::invoke`], and a WEBSOCKET api's handshake by its own transport
        // ([`super::websocket`]).
        &|api_id: &str| {
            store
                .apis
                .get(api_id)
                .is_some_and(|api| api.protocol_type == crate::state::HTTP_PROTOCOL_TYPE)
        },
    )
}

/// Whether the `Host` of `parts` names what this socket stands for: the domain name it was
/// opened for (a wildcard record standing for one label under its own suffix included, as
/// `DomainName$DomainName` admits one), or the loopback address the socket landed on — which
/// is what a client that was handed the published `host:port` sends.
///
/// This is the socket's OWN reading of the field the core's HTTP listeners run an allowlist of
/// the emulator's own addresses over: a custom domain name exists to be addressed by a name of
/// the CUSTOMER's choosing, which no allowlist of this emulator's addresses can hold, so the
/// name this address was published for is what the field is checked against instead.
///
/// A DNS name is compared case-insensitively (RFC 4343) and without the port, which names the
/// address rather than the name.
fn addressed_to_this_domain_name(domain_name: &str, parts: &::http::request::Parts) -> bool {
    let host = parts
        .headers
        .get(::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .or_else(|| parts.uri.host())
        .map(::service_common::data_plane_addressing::host_only)
        .unwrap_or_default();
    stands_for_host(domain_name, host)
}

/// Whether the socket opened for the record `domain_name` ANSWERS FOR the authority `host`: the
/// name it was opened for (a wildcard record standing for one label under its own suffix
/// included, as `DomainName$DomainName` admits one), or the loopback address the socket landed
/// on — which is what a client that was handed the published `host:port` sends.
///
/// `host` is a host with no userinfo or port, and an EMPTY one names no address at all: a
/// request that states no authority states none of this record's.
///
/// `pub(in crate::service)` because BOTH halves of this socket make the reading — the HTTP half
/// through [`addressed_to_this_domain_name`], and the opening handshake through the plane that
/// completes it (`super::websocket::transport::Front`), which is given neither of the core's own
/// request-level readings because the socket is a native listener.
pub(in crate::service) fn stands_for_host(domain_name: &str, host: &str) -> bool {
    if host.is_empty() {
        return false;
    }
    ::emulator_server::is_loopback_host(host) || host_names_domain_name(domain_name, host)
}

/// Whether `host` is the name the record `domain_name` stands for: the name itself, compared
/// case-insensitively as a DNS name is (RFC 4343), or ONE label under the suffix of a wildcard
/// record — `*.example.com` is the name `shop.example.com` resolves, and `a.b.example.com` is
/// not under it (`DomainName$DomainName` admits a wildcard name).
///
/// `pub(super)` because both front doors of a custom domain name ask it: this socket, of the
/// one record its address was published for, and the data plane that looks a record up by the
/// host a request addressed ([`super::invoke::custom_domain_arrival`]). `host` is a host with
/// no userinfo or port.
pub(super) fn host_names_domain_name(domain_name: &str, host: &str) -> bool {
    let host = host.trim_end_matches('.');
    if host.eq_ignore_ascii_case(domain_name) {
        return true;
    }
    // A wildcard domain name stands for ONE label under its own suffix: `*.example.com` is the
    // name `shop.example.com` resolves, and `a.b.example.com` is not under it.
    let Some(suffix) = domain_name.strip_prefix(WILDCARD_LABEL) else {
        return false;
    };
    if suffix.is_empty() {
        return false;
    }
    let under = host.to_ascii_lowercase();
    let suffix = suffix.to_ascii_lowercase();
    under
        .strip_suffix(&suffix)
        .and_then(|label| label.strip_suffix('.'))
        .is_some_and(|label| !label.is_empty() && !label.contains('.'))
}

/// The leading label a wildcard custom domain name stands for every single label with.
const WILDCARD_LABEL: &str = "*.";

/// The record of `records` that `host` names, MOST SPECIFIC first, or `None` for a host no
/// record of the account stands for.
///
/// An account may hold both a record NAMED the host and a wildcard record that also stands for
/// it (`DomainName$DomainName` admits a wildcard name), and the name itself is what a client
/// resolving that host reaches: a wildcard record stands for the labels nothing else is named
/// for. Without that order the record a request reaches would follow the order the store keys
/// its records in, which is no statement about addressing at all.
///
/// WHICH host stands for a record at all is [`host_names_domain_name`], the one reading every
/// front door of a custom domain name makes; this is the one statement of which RECORD a host
/// reaches when more than one stands for it, shared by the data plane's own arrival
/// ([`super::invoke::custom_domain_arrival`]) and by the `@connections` endpoint reading
/// ([`super::connections_endpoint`]). `host` is a host with no userinfo or port.
pub(in crate::service) fn record_named_by_host<'s>(
    records: &'s ::std::collections::BTreeMap<String, crate::state::DomainName>,
    host: &str,
) -> Option<&'s crate::state::DomainName> {
    // A DNS name is compared case-insensitively (RFC 4343) and without the root's trailing dot,
    // exactly as the shared reading above compares one.
    let named = host.trim_end_matches('.');
    // ONE pass over the records the control plane wrote: the record NAMED the host answers as
    // soon as it is seen, and the first record that merely STANDS FOR the host is held in case
    // none is named it.
    let mut covering = None;
    for record in records.values() {
        if record.domain_name.eq_ignore_ascii_case(named) {
            return Some(record);
        }
        if covering.is_none() && host_names_domain_name(&record.domain_name, host) {
            covering = Some(record);
        }
    }
    covering
}

/// Where a request addressed at `target` goes on the record `record`: the PURE reading the
/// socket's decision above is made of, so what a request is re-addressed at is decided in one
/// place.
///
/// An INVOKE OF AN HTTP API this record answers is re-addressed at this emulator's own front
/// door with the record's own NAME carried in the reserved path namespace and the path and
/// query the client sent left exactly as they arrived ([`readdressed_at_the_carried_name`]):
/// that is the SAME addressing a client that resolves no such name writes to this emulator's
/// endpoint ([`super::invoke::custom_domain_arrival`]), so one reading of the record resolves
/// every front door of a custom domain name, and the path the client wrote reaches the api with
/// nothing consumed out of it — which is what the integration's event reports as the request's
/// path ([`super::invoke::reported_path`]).
///
/// TWO kinds of request are placed at the API ENDPOINT the selected statement names instead,
/// because neither is an invoke of an HTTP api's route and the plane that answers each reads
/// that addressing rather than the carried name:
///
/// * the `@connections` space, whose operations are ApiGatewayManagementApi's, published on the
///   COMPLETE path to a deployed stage ("the stage name is typically appended to this URI to
///   form a complete path to a deployed API stage", `Api$ApiEndpoint`) — the addressing that
///   service resolves a stage from (`super::connections_endpoint`);
/// * a statement naming an api of ANOTHER plane of this service — a WEBSOCKET api, whose
///   handshake its own transport serves ([`super::websocket`], which resolves a stage path and
///   knows nothing of a carried name) — and a statement naming an api the account no longer
///   holds, which resolves to nothing wherever it is placed. `api_serves_http` is what says
///   which of the two an api id names.
///
/// `Refused` for a request no statement of the record answers, and for one whose target does
/// not render as a request UNDER the endpoint it is placed at — the one thing a path the CLIENT
/// chose must not be able to leave.
///
/// WHICH statement answers — a routing rule of the record or one of its api mappings, as its
/// `RoutingMode` admits — is the one reading both front doors of a custom domain name share
/// ([`routing::target`]), and a rule's conditions are read from the
/// request's own headers as well as its path, so `headers` are the ones the client sent. For an
/// invoke it is read HERE to decide whether this address answers the request at all; which api
/// and stage it names is read again, off the same records, by the plane that serves it.
fn addressed_target(
    record: &crate::state::DomainName,
    target: &::http::Uri,
    headers: &dyn routing::MatchedHeaders,
    api_serves_http: &dyn Fn(&str) -> bool,
) -> Addressed {
    let Some(served) = routing::target(record, target.path(), headers) else {
        return Addressed::Refused(FORBIDDEN, FORBIDDEN_MESSAGE);
    };
    let query = target
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    let http_invoke = api_serves_http(served.api_id)
        && !super::data_plane::addresses_connections_under_a_base_path(target.path());
    if !http_invoke {
        // The path WITHIN the api that the statement selects — the stage it names, then what
        // the client carried under the base path — read through the ONE statement of that
        // composition both front doors of a custom domain name share
        // ([`super::invoke::custom_domain_arrival::invoke_path`]).
        let within_api =
            super::invoke::custom_domain_arrival::invoke_path(served.stage, served.under);
        return super::data_plane::readdressed_within(
            super::data_plane::Readdressing {
                label: crate::state::EXECUTE_API_LABEL,
                resource_id: served.api_id,
                within: &within_api,
                query: &query,
            },
            (FORBIDDEN, FORBIDDEN_MESSAGE),
        );
    }
    readdressed_at_the_carried_name(&record.domain_name, target.path(), &query)
}

/// The request re-addressed at this emulator's own front door under the custom domain name
/// `name` CARRIED IN THE PATH — `/{namespace}/{name}{path}` — with the `path` and `query` the
/// client sent carried under it unchanged.
///
/// The namespace is the one every data plane of this tree is addressed through
/// ([`crate::state::LOCAL_ENDPOINT_PREFIX`]), and the segment behind it names the RECORD, which
/// is how the plane that serves the request resolves it
/// ([`super::invoke::custom_domain_arrival`]). Carrying the name there rather than in the
/// authority is what keeps the client's own path the record's: a path that would otherwise name
/// a plane of this emulator — its control-plane route space, or the namespace itself — is read
/// under the record that answers for it, exactly as the same path is on the address this socket
/// stands for.
///
/// It READS BACK off the rendered target, exactly as the re-addressing under an api's own
/// reserved endpoint does (`super::data_plane::readdressed_within`, whose three guards this
/// shares): the rendered path has to be the endpoint itself or a path under its own `/`, which
/// is the assertion that nothing the client carried moved the request to another record,
/// another plane of this process or another service.
fn readdressed_at_the_carried_name(name: &str, path: &str, query: &str) -> Addressed {
    super::data_plane::readdressed_at_carried_host(
        super::data_plane::CarriedHost {
            host: name,
            within: path,
            query,
        },
        (FORBIDDEN, FORBIDDEN_MESSAGE),
    )
}

/// The api mapping of `record` that answers `path`, and the path left UNDER its base path.
///
/// "After the custom domain name is created, you can map an API to it" and the mapping key is
/// the base path a request carries after the host, so the LONGEST key the request's path BEGINS
/// WITH is the mapping that serves it, and the mapping carrying NO key
/// (`ApiMapping::base_path`, the empty path) answers every path no other mapping claims.
///
/// The key is matched as the TEXT it is and REMOVED from the path the api is then given — "if
/// you specify a path for an API mapping, clients must include that path in their requests", and
/// the api is given the request without it — so a request that CONTINUES the key's last segment
/// (`/orders/v1x/items` under the key `orders/v1`) is a request that mapping answers, with the
/// continuation carried into the path the api matches a route against (`/x/items`). That the
/// remainder then matches no route of the mapped stage is the api's answer to make
/// (`404 {"message":"Not Found"}`) and not this selection's: only a path no key of the record
/// begins reaches no api at all (`403 {"message":"Forbidden"}`). Recorded behaviour: the model
/// states the key (`ApiMapping$ApiMappingKey`) and nothing of how a path is matched against it.
///
/// A path carrying a DOT SEGMENT (`.` or `..`) answers to no mapping: such a segment is a
/// relative reference, and a remainder that could climb back out of the base path would select
/// an api the mapping does not name. The reading is the tree's one
/// (`service_common::data_plane_addressing::carries_a_dot_segment`), which resolves the
/// escapes before it splits the path, so a separator hidden in an escape is seen too.
///
/// `pub(super)` because BOTH front doors of a custom domain name read its mappings: this
/// socket, which re-addresses the request it accepted, and the data plane that resolves a
/// request addressed to the domain NAME at this emulator's own endpoint
/// ([`super::invoke::custom_domain_arrival`]). One reading, so the two cannot disagree about
/// which mapping answers a path.
pub(super) fn matching_mapping<'r, 'p>(
    record: &'r crate::state::DomainName,
    path: &'p str,
) -> Option<(&'r crate::state::ApiMapping, &'p str)> {
    if ::service_common::data_plane_addressing::carries_a_dot_segment(path) {
        return None;
    }
    let requested = path.trim_start_matches('/');
    let mut best: Option<(&crate::state::ApiMapping, &str)> = None;
    for mapping in record.api_mappings.values() {
        let base = mapping.base_path().trim_matches('/');
        if base.is_empty() {
            continue;
        }
        let Some(under) = requested.strip_prefix(base) else {
            continue;
        };
        // What the api is given is what follows the key's own text: the separator that ends the
        // key where the path carries one, and the continuation of the key's last segment where
        // it does not — the path IS the key when nothing follows it at all.
        let remainder = under.strip_prefix('/').unwrap_or(under);
        if best.is_none_or(|(held, _)| held.base_path().trim_matches('/').len() < base.len()) {
            best = Some((mapping, remainder));
        }
    }
    best.or_else(|| {
        record
            .api_mappings
            .values()
            .find(|mapping| mapping.base_path().trim_matches('/').is_empty())
            .map(|mapping| (mapping, requested))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One mapping of a domain name, as the store holds one.
    fn mapping(key: Option<&str>, api_id: &str, stage: &str) -> crate::state::ApiMapping {
        crate::state::ApiMapping {
            api_mapping_id: format!("map-{}", key.unwrap_or("root")),
            api_id: api_id.to_string(),
            api_mapping_key: key.map(str::to_string),
            stage: stage.to_string(),
        }
    }

    /// A domain name holding `mappings`.
    fn domain(mappings: Vec<crate::state::ApiMapping>) -> crate::state::DomainName {
        crate::state::DomainName {
            domain_name_arn: "arn:aws:apigateway:us-east-1::/domainnames/api.example.com"
                .to_string(),
            api_gateway_domain_name: "d-abcdefghij.execute-api.us-east-1.localhost".to_string(),
            region: "us-east-1".to_string(),
            domain_name_id: "abcdefghij".to_string(),
            domain_name: "api.example.com".to_string(),
            configurations: Vec::new(),
            mutual_tls_authentication: None,
            routing_mode: crate::state::DEFAULT_ROUTING_MODE.to_string(),
            tags: Default::default(),
            migration_due_at: None,
            api_mappings: mappings
                .into_iter()
                .map(|mapping| (mapping.api_mapping_id.clone(), mapping))
                .collect(),
            api_mapping_id_seed: 0,
            routing_rules: Default::default(),
            routing_rule_id_seed: 0,
        }
    }

    /// Every api of the rows below is an HTTP api, which is the plane the carried name is read
    /// by: `addressed_target` asks this for the api the selected statement names.
    fn serves_http(_api_id: &str) -> bool {
        true
    }

    #[test]
    fn a_request_the_record_answers_is_readdressed_under_its_name_with_the_clients_own_path() {
        let record = domain(vec![
            mapping(None, "rootapi0000", "prod"),
            mapping(Some("shop"), "shopapi0000", "live"),
            mapping(Some("shop/eu"), "euapi000000", "$default"),
        ]);
        // The rows span what the rule generalises over: the root mapping, a one-segment key,
        // a two-segment key that is longer than another that also matches, the key itself
        // with nothing under it, a segment that merely starts with a key, a query string, a
        // path that would name a PLANE of this emulator on any other host, and a path with a
        // dot segment in it — plainly and hidden in an escape. Every served row is re-addressed
        // under the record's own name carrying the CLIENT's path, whichever statement of the
        // record answered it.
        let cases: [(&str, &str, bool); 11] = [
            ("the root mapping", "/items", true),
            ("a one-segment key", "/shop/items", true),
            ("the longer of two matching keys", "/shop/eu/items", true),
            ("the key with nothing under it", "/shop", true),
            ("a segment that merely starts with a key", "/shopping/items", true),
            ("the domain root itself", "/", true),
            ("a query string under a key", "/shop/items?colour=red", true),
            // A mapping key or a path of the CLIENT's that spells this service's own
            // control-plane route space, or the namespace the name is carried in, is a path of
            // the record all the same: carrying the name ahead of it is what keeps it so.
            ("a path in this service's control-plane space", "/v2/apis", true),
            ("a path in the carried namespace", "/_aws/execute-api/other", true),
            ("a path carrying a dot segment", "/shop/../items", false),
            (
                // The shared reading resolves the escapes before it splits the path, so a
                // separator hidden in one is seen too.
                "a dot segment hidden in an escape",
                "/shop/%2e%2e%2fitems",
                false,
            ),
        ];
        for (case, target, served) in cases {
            let uri = ::http::Uri::try_from(target).expect("the row's target is a URI");
            let addressed =
                addressed_target(&record, &uri, &::http::HeaderMap::new(), &serves_http);
            let expected = if served {
                Addressed::At {
                    uri: format!(
                        "https://{}/{}/{}{target}",
                        super::super::data_plane::SERVICE_ENDPOINT_HOST,
                        crate::state::LOCAL_ENDPOINT_PREFIX,
                        record.domain_name,
                    ),
                    host: super::super::data_plane::SERVICE_ENDPOINT_HOST.to_string(),
                }
            } else {
                Addressed::Refused(FORBIDDEN, FORBIDDEN_MESSAGE)
            };
            assert_eq!(
                addressed, expected,
                "case {case:?}: expected {expected:?}, got {addressed:?}"
            );
        }
    }

    /// RULE: a request that is not an invoke of an HTTP api's route is placed at the API
    /// ENDPOINT the selected statement names — the complete path to the deployed stage — because
    /// that is the addressing the plane answering it reads: the `@connections` space, which is
    /// ApiGatewayManagementApi's, and a statement naming an api of another plane of this service
    /// (a WEBSOCKET api, or one the account no longer holds).
    #[test]
    fn a_request_no_http_route_answers_is_readdressed_at_the_api_endpoint_the_statement_names() {
        let record = domain(vec![
            mapping(None, "rootapi0000", "prod"),
            mapping(Some("shop"), "shopapi0000", "live"),
        ]);
        // The rows span the two kinds: a `@connections` call under the root mapping and under a
        // mapping key, each on an HTTP api, and an ordinary path whose statement names an api
        // this plane does not serve.
        let cases: [(&str, &str, bool, &str); 3] = [
            (
                "a connection id under the root mapping",
                "/@connections/abc",
                true,
                "rootapi0000/prod/@connections/abc",
            ),
            (
                "a connection id under a mapping key",
                "/shop/@connections/abc",
                true,
                "shopapi0000/live/@connections/abc",
            ),
            (
                "a statement naming an api of another plane",
                "/shop/items",
                false,
                "shopapi0000/live/items",
            ),
        ];
        for (case, target, http, under) in cases {
            let uri = ::http::Uri::try_from(target).expect("the row's target is a URI");
            let addressed = addressed_target(&record, &uri, &::http::HeaderMap::new(), &|_| http);
            let expected = Addressed::At {
                uri: format!(
                    "https://{}/{}/{}/{under}",
                    super::super::data_plane::SERVICE_ENDPOINT_HOST,
                    crate::state::LOCAL_ENDPOINT_PREFIX,
                    crate::state::EXECUTE_API_LABEL,
                ),
                host: super::super::data_plane::SERVICE_ENDPOINT_HOST.to_string(),
            };
            assert_eq!(
                addressed, expected,
                "case {case:?}: expected {expected:?}, got {addressed:?}"
            );
        }
    }

    /// RULE: the name a request is carried under is the record's own, whatever host the client
    /// stated — the socket stands for ONE record, and the name it stands for is the one the
    /// plane that serves the request resolves the record by.
    #[test]
    fn the_name_a_request_is_carried_under_is_the_records_own() {
        // The rows span the names a record can carry, the second of which no client can state
        // as the authority of a request at all: a wildcard record stands for a single label
        // under its suffix, and the name itself is what resolves the record.
        for (case, name) in [
            ("a name of its own", "api.example.com"),
            ("a wildcard record", "*.example.com"),
        ] {
            let mut record = domain(vec![mapping(None, "rootapi0000", "prod")]);
            record.domain_name = name.to_string();
            // Under both fields a client of the published address sends: the name a caller
            // pointed at the address, and the loopback address the socket landed on.
            for stated in [name, "127.0.0.1:34567"] {
                let mut headers = ::http::HeaderMap::new();
                headers.insert(
                    ::http::header::HOST,
                    ::http::HeaderValue::from_str(stated)
                        .expect("the row's host is a field value"),
                );
                let uri = ::http::Uri::try_from("/items").expect("the row's target is a URI");
                let addressed = addressed_target(&record, &uri, &headers, &serves_http);
                assert_eq!(
                    addressed,
                    Addressed::At {
                        uri: format!(
                            "https://{}/{}/{name}/items",
                            super::super::data_plane::SERVICE_ENDPOINT_HOST,
                            crate::state::LOCAL_ENDPOINT_PREFIX,
                        ),
                        host: super::super::data_plane::SERVICE_ENDPOINT_HOST.to_string(),
                    },
                    "case {case:?} under Host {stated:?}: expected the request carried under \
                     {name:?}, got {addressed:?}"
                );
            }
        }
    }

    /// RULE: a host more than one record of the account stands for reaches the record NAMED it,
    /// not a wildcard record that also covers it.
    #[test]
    fn the_record_a_host_names_is_the_most_specific_one() {
        let mut records = ::std::collections::BTreeMap::new();
        for name in ["*.example.com", "shop.example.com"] {
            let mut record = domain(vec![mapping(None, "rootapi0000", "prod")]);
            record.domain_name = name.to_string();
            records.insert(name.to_string(), record);
        }
        // The rows span what the reading generalises over: the host a record is NAMED (which
        // the wildcard record beside it also stands for), another case of that name, that name
        // with the root's trailing dot, a label only the wildcard stands for, the wildcard's own
        // suffix, and two labels under it.
        let cases: [(&str, &str, Option<&str>); 6] = [
            (
                "the host a record is named",
                "shop.example.com",
                Some("shop.example.com"),
            ),
            (
                "another case of that name",
                "SHOP.Example.COM",
                Some("shop.example.com"),
            ),
            (
                "that name with the root's trailing dot",
                "shop.example.com.",
                Some("shop.example.com"),
            ),
            (
                "a label only the wildcard stands for",
                "eu.example.com",
                Some("*.example.com"),
            ),
            ("the wildcard's own suffix", "example.com", None),
            ("two labels under the wildcard", "a.b.example.com", None),
        ];
        for (case, host, expected) in cases {
            let found =
                record_named_by_host(&records, host).map(|record| record.domain_name.as_str());
            assert_eq!(
                found, expected,
                "case {case:?}: expected the host {host:?} to name {expected:?}, got {found:?}"
            );
        }
    }

    #[test]
    fn a_domain_name_with_no_mapping_serves_nothing() {
        let record = domain(Vec::new());
        for (case, path) in [("the domain root", "/"), ("a path under it", "/items")] {
            let target = ::http::Uri::try_from(path).expect("the row's target is a URI");
            let addressed =
                addressed_target(&record, &target, &::http::HeaderMap::new(), &serves_http);
            assert_eq!(
                addressed,
                Addressed::Refused(FORBIDDEN, FORBIDDEN_MESSAGE),
                "case {case:?}: a domain name with no mapping reaches no api, got {addressed:?}"
            );
        }
    }

    #[test]
    fn only_the_name_this_address_was_published_for_is_answered_for() {
        // The rows span the fields a client sends: the domain name itself, its spelling in
        // another case and with a port, the loopback address the socket landed on, a name of
        // another domain name, and the two forms a wildcard record stands for.
        let cases: [(&str, &str, &str, bool); 9] = [
            ("the domain name itself", "api.example.com", "api.example.com", true),
            ("another case of it", "api.example.com", "API.Example.COM", true),
            ("it with a port", "api.example.com", "api.example.com:8443", true),
            ("the address the socket landed on", "api.example.com", "127.0.0.1:34567", true),
            ("another domain name", "api.example.com", "other.example.com", false),
            ("a name that merely ends with it", "api.example.com", "evilapi.example.com", false),
            ("one label under a wildcard record", "*.example.com", "shop.example.com", true),
            ("two labels under it", "*.example.com", "a.shop.example.com", false),
            ("the wildcard's own suffix", "*.example.com", "example.com", false),
        ];
        for (case, domain_name, host, expected) in cases {
            let parts = ::http::Request::builder()
                .uri("/items")
                .header(::http::header::HOST, host)
                .body(())
                .expect("the row's request builds")
                .into_parts()
                .0;
            let actual = addressed_to_this_domain_name(domain_name, &parts);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {domain_name:?} to answer for {host:?}: {expected}, \
                 got {actual}"
            );
        }
        // And a request naming no host at all names no domain name either.
        let parts = ::http::Request::builder()
            .uri("/items")
            .body(())
            .expect("the request builds")
            .into_parts()
            .0;
        assert!(
            !addressed_to_this_domain_name("api.example.com", &parts),
            "case {:?}: a request naming no host names no domain name",
            "no host at all"
        );
    }
}
