// SPDX-License-Identifier: CC0-1.0

//! The SOCKET a REGIONAL custom domain name is reached on: the address the record
//! publishes as its `regionalDomainName`, the TLS termination it performs there, the mutual
//! TLS it enforces, and the hand-off of every request it accepts to the stage a base path
//! mapping routes to ([`super::invoke`]).
//!
//! `DomainName$regionalDomainName` is "the domain name associated with the regional
//! endpoint for this custom domain name… returned by API Gateway when you create a regional
//! endpoint" — the address a CLIENT then points DNS at and dials — so it has to be an
//! address something answers on. A name under API Gateway's own zone resolves to nothing on
//! the machine this emulator runs on, so a record that published one published an address no
//! client could reach. Each regional record therefore gets a listener of the EMULATOR's own
//! ([`crate::state::open_custom_domain_endpoint`]) and publishes the `host:port` it answers
//! at.
//!
//! # What this address serves, and under which certificate
//!
//! The first byte of a connection says what the client opened with: a TLS record (the
//! `handshake` content type, [`::service_common::in_band_tls::TLS_RECORD_FIRST_BYTE`]) or a
//! request in the clear — so ONE address serves both the `https://` a client of a custom
//! domain dials and a request sent in the clear by a client that cannot verify a
//! self-signed certificate. A request in the clear presents no certificate at all, so a
//! record that enforces mutual TLS refuses it the way it refuses an untrusted certificate:
//! that half of the address is served only for a record that enforces none.
//!
//! A TLS connection is terminated HERE rather than by the core's own TLS server for the two
//! things the core's server cannot do: present the certificate Certificate Manager holds for
//! the domain's `regionalCertificateArn` (its own server certificate is the emulator's, and
//! it takes no other — [`::emulator_server::TlsUpgrader`]), and ASK the client for a
//! certificate, which is the whole of the `mutualTlsAuthentication` contract. The key
//! material is read from the ONE shared directory the certificate's owner writes
//! ([`::service_common::acm_certificate_key_material`]) and never leaves this process: it is
//! held in memory, used to answer a handshake, and named in no log.
//!
//! WHICH certificate is presented follows the name the `ClientHello` asks for (SNI), so the
//! material covering the custom domain is the one presented and a client that asks for no
//! name is presented the first certificate the record names — through the one selection every
//! presenting service of this tree shares
//! ([`::service_common::acm_certificate_termination`]).
//!
//! Two connections are handed to the core's own TLS server instead, under the emulator's own
//! certificate: one to a domain name that enforces no mutual TLS, admits every TLS version
//! this emulator negotiates and whose certificate this
//! emulator holds no key material for (a certificate Certificate Manager ISSUED rather than
//! one a caller imported into it, so no private key for it exists anywhere here), and one
//! that arrives before this emulator has a TLS server prepared. Nothing is invented for
//! them.
//!
//! A domain name whose own configuration only THIS socket can serve, and for whose
//! certificate no material is held, is terminated here under a certificate minted for that
//! domain name — one key pair and one
//! self-signed leaf per socket, so every handshake on the address presents the same
//! certificate. It is not presented as Certificate Manager's: it exists because the record's
//! own contract is unobservable without a server certificate. Two configurations are of that
//! kind — a record that enforces MUTUAL TLS, because a handshake needs a server certificate
//! before a client certificate can be asked for at all, and a record whose `securityPolicy`
//! refuses a TLS version the core's own server negotiates, because that server takes no
//! version bound ([`negotiated_versions`]).
//!
//! # The TLS version contract
//!
//! `securityPolicy` is "the Transport Layer Security (TLS) version + cipher suite for this
//! DomainName", and every value of the modelled enum NAMES the versions it admits, so the
//! lowest version a policy's name states is the floor a handshake on this address is held to
//! ([`negotiated_versions`]). A `ClientHello` offering no version the policy admits is
//! refused at the handshake, with no HTTP response ever written — which is what a TLS version
//! floor does.
//!
//! # The mutual-TLS contract
//!
//! `mutualTlsAuthentication` is "the mutual TLS authentication configuration for a custom
//! domain name. If specified, API Gateway performs two-way authentication between the client
//! and the server. Clients must present a trusted certificate to access your API." The three
//! outcomes that follows from are served here:
//!
//! * a client that presents NO certificate over TLS is refused at the TLS layer — the client
//!   certificate is mandatory, so the handshake ends in a `certificate_required` alert and no
//!   HTTP response is ever written, and a client that sends its request in the clear, which
//!   presents none either, is refused as the untrusted certificate below is;
//! * a client whose certificate the truststore does not trust completes the handshake and is
//!   refused the HTTP way, `403` with the `Forbidden` body API Gateway words such a refusal
//!   with: the trust decision is about the certificate, not about the transport, which is
//!   why AWS answers it in HTTP at all;
//! * a client whose certificate chains to a CA in the truststore is served the stage its
//!   base path mapping names, and the LEAF it presented is stated to that stage, which reports
//!   it to the call as `$context.identity.clientCert`
//!   ([`super::invoke::client_certificate`]) — the certificate is a fact of this handshake,
//!   and this socket is the only thing in the process that sees it.
//!
//! The truststore is the S3 object `truststoreUri` addresses, at the `truststoreVersion` the
//! record names, read per connection through the emulator's own Amazon S3
//! ([`::service_common::s3_object_read`]) so a truststore a caller re-staged takes effect on
//! the next connection. The CA certificates in it are the trust anchors a presented chain is
//! validated against, by the TLS library's own path validation — so trust is a property of
//! the certificate the client presented, never of anything this emulator stored.
//!
//! One of those outcomes ALWAYS happens: a connection this address accepted is admitted or
//! ended at the TLS layer, and never left waiting. ONE deadline is taken when the connection is
//! accepted ([`HANDSHAKE_DEADLINE`]) and everything between it and the end of the handshake —
//! reading the byte that says what the client opened with, reading the truststore the record
//! names, and the handshake itself — reads the time left of that one deadline, so the bound the
//! address states is the bound a client gets. A truststore that did not arrive inside it is a
//! truststore nothing could be read from: no client certificate is trusted, which is a verdict.
//! A step awaited without a bound would leave an accepted connection with no handshake, no
//! answer and no close — the one thing a client can neither use nor diagnose, because nothing
//! in it distinguishes "not ready yet" from "refused".
//!
//! # What answers the request
//!
//! Nothing about the ANSWER is decided here: the api and the stage are the ones the base
//! path mapping names, and every method, authorizer and integration of that stage stays in
//! [`super::invoke`], which serves the same request however it was addressed. A request this
//! socket accepts is handed to that plane over the in-process transport this emulator reaches
//! itself on, AS THE CLIENT SENT IT — the same verb, path, query, headers and body.
//!
//! Nothing of it is re-addressed, because that is what a SigV4 signature covers: the verb,
//! the path, the query, the headers the request's own `SignedHeaders` element declares and
//! the payload. A leg that re-addressed the request to the api's own endpoint would present
//! the stage a request no client ever signed, so every correctly signed caller of an
//! `AWS_IAM` method would be refused a signature it computed correctly. WHICH api and stage
//! the path reaches is read from this record's own base path mappings where the request is
//! served ([`super::invoke::custom_domain_arrival`]) — the one reading this socket asks
//! before it relays anything, so a path no mapping of the record answers, and a host this
//! domain name is not reached at, are refused here instead.
//!
//! Every status, header and byte is computed from what a create or an update persisted, and
//! this module writes NOTHING: serving traffic moves no status, consumes no quota and bumps
//! no counter.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ::bytes::Bytes;
use ::emulator_server::{listener_caps, ListenerConn, NativeHandler, TlsUpgrader};
use ::http_body_util::{BodyExt as _, Full, Limited};
use ::service_common::acm_certificate_key_material::{
    CertificateKeyMaterial, CertificateKeyMaterialDirectory,
};
use ::service_common::in_band_tls::{Prefixed, TLS_RECORD_FIRST_BYTE};
use ::smithy_server_runtime::EmbeddedEmulator;
use ::tokio::io::AsyncReadExt as _;
use ::tokio::sync::{OwnedSemaphorePermit, Semaphore};
use aws_smithy_runtime_api::client::http::HttpConnector;
use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_types::body::SdkBody;

// The two `rustls` modules whose names warn that implementing their traits REPLACES a
// verification the library would otherwise do, imported under names that say which side of
// the handshake each belongs to. What is implemented from them here verifies a CLIENT
// certificate's presence and then its chain against the record's truststore
// ([`trust_verdict`]); no verification of a peer is turned off, and nothing here verifies a
// SERVER certificate at all, because this code IS the server.
use ::rustls::client::{danger as handshake_signatures};
use ::rustls::server::{danger as client_certificates};

use crate::state::ComAmazonawsApigatewayBackplanecontrolserviceState as ApiGatewayState;

/// Which api, stage and resource path a request addressed to this domain name reaches, and
/// which hosts address the record at all — the one reading this socket and the data plane
/// that serves the relayed request share.
use super::invoke::custom_domain_arrival;

/// The statement this socket makes to the data plane about the CLIENT CERTIFICATE the
/// handshake it ran presented — the one reading of that hop, so the end that STATES it and
/// the end that reports it as `$context.identity.clientCert` cannot drift.
use super::invoke::client_certificate;

/// WHERE the mutual-TLS truststore of a record is, and how many of its bytes are read: the
/// one reading of `mutualTlsAuthentication`'s own address that the control plane processing
/// the truststore and this socket enforcing it share.
use crate::state::mutual_tls_truststore::{
    truststore_location, TruststoreLocation, MAX_TRUSTSTORE_BYTES,
};

/// How many request BODIES this socket reads at once across every custom domain name's
/// address: the core's own HTTP in-flight cap, one permit per request, taken before a byte of
/// a body is read and released when the answer is written.
///
/// ONE semaphore for the whole service, because a caller chooses how many custom domain names
/// exist and each one would otherwise raise the peak again.
fn in_flight() -> Arc<Semaphore> {
    static IN_FLIGHT: OnceLock<Arc<Semaphore>> = OnceLock::new();
    Arc::clone(IN_FLIGHT.get_or_init(|| Arc::new(Semaphore::new(listener_caps::MAX_HTTP_INFLIGHT))))
}

/// The headers neither leg of this hop copies.
///
/// The two framing headers, which describe a body this hop re-frames itself — the request's
/// on the way in and the answer's on the way out. Every other header the client sent is
/// relayed, `Host` included: the host a request stated is what the plane resolves the custom
/// domain name from, and it is one of the headers a signature covers.
const HEADERS_NOT_FORWARDED: [&str; 2] = ["content-length", "transfer-encoding"];

/// How long one request may take, from its first header byte to the answer: the core's own
/// HTTP request deadline, so this address bounds a request exactly as the core's HTTP
/// listeners do.
fn request_deadline() -> Duration {
    Duration::from_secs(listener_caps::HTTP_REQUEST_DEADLINE_SECS)
}

/// How long a TLS handshake on this address may take, matching the deadline the core puts on
/// a handshake its own TLS server runs: a client that completes TCP and then stalls the
/// handshake cannot hold the connection permit the core issued for it.
///
/// It bounds the WHOLE of what stands between an accepted connection and the end of that
/// handshake: one deadline is taken when the connection is accepted and every step reads the
/// time left of it — the first byte, the read of the record's truststore, and the handshake
/// itself — because a mutual-TLS address has exactly two outcomes and one of them always
/// happens. A step awaited without a bound, or one given a fresh bound of its own, would leave
/// an accepted connection waiting past the deadline the address states (see this module's own
/// documentation).
const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(10);

/// How many bytes of one request this address reads: the core's per-connection ceiling.
fn body_ceiling() -> usize {
    usize::try_from(listener_caps::MAX_BYTES_PER_CONN).unwrap_or(usize::MAX)
}

/// Serves ONE regional custom domain name's socket: it terminates TLS under the certificate
/// the record names, enforces the record's mutual-TLS truststore, and hands every request it
/// accepts to the stage the record's base path mappings name.
///
/// Cheap to clone — every field is a handle — which is what the core's `'static`
/// per-connection handler contract asks for.
#[derive(Clone)]
pub struct CustomDomainSocket {
    /// The key the custom domain name this socket serves is stored under
    /// ([`crate::state::domain_name_key`]). A record this store no longer holds, or one an
    /// update moved to another endpoint type, is served nothing.
    domain_key: String,
    /// The ONE shared store the control plane writes, so a connection is served from exactly
    /// the record a create or an update persisted.
    state: ::engine::ServiceState<ApiGatewayState>,
    /// The shared directory the key material of an imported Certificate Manager certificate
    /// lives in, and `None` on an engine that carries none.
    key_material: Option<::engine::ServiceState<CertificateKeyMaterialDirectory>>,
    /// The handle into the emulator this socket belongs to: how a request it accepts reaches
    /// the data plane, and how the truststore object is read. The socket is not a second
    /// emulator, it is a second ADDRESS of this one.
    callback: EmbeddedEmulator,
    /// The Region the record was created in, which is the Region the truststore object is
    /// read from.
    region: String,
    /// The core's own TLS server, for a TLS connection this socket presents no certificate of
    /// the account's on. `None` when this emulator has none prepared, in which case such a
    /// connection is closed rather than served in the clear.
    upgrader: Option<TlsUpgrader>,
    /// The certificate this socket terminates a mutual-TLS connection under when Certificate
    /// Manager holds no key material for the one the record names; minted once, on the first
    /// such connection, so every handshake on this address presents the same certificate.
    minted: Arc<OnceLock<Option<Arc<CertificateKeyMaterial>>>>,
}

impl CustomDomainSocket {
    /// The socket handler for one custom domain name, over the shared engine's own stores.
    pub fn new(
        domain_key: String,
        state: ::engine::ServiceState<ApiGatewayState>,
        key_material: Option<::engine::ServiceState<CertificateKeyMaterialDirectory>>,
        callback: EmbeddedEmulator,
        region: String,
        upgrader: Option<TlsUpgrader>,
    ) -> Self {
        Self {
            domain_key,
            state,
            key_material,
            callback,
            region,
            upgrader,
            minted: Arc::new(OnceLock::new()),
        }
    }
}

impl NativeHandler for CustomDomainSocket {
    /// One call per accepted connection. The handles are cloned into the connection's own
    /// future, which is what the core's `'static` handler contract asks for.
    fn serve(&self, conn: ListenerConn) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let socket = self.clone();
        Box::pin(async move { socket.serve_connection(conn).await })
    }
}

/// What the mutual-TLS configuration of a custom domain name made of the client on one
/// connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientVerdict {
    /// The record enforces no mutual TLS, so no client certificate was asked for.
    NotEnforced,
    /// The client presented a certificate that chains to a CA of the record's truststore.
    Trusted,
    /// The client presented NO certificate the record's truststore trusts: one the truststore
    /// does not trust, none at all on a connection in the clear, and every certificate where
    /// no CA could be read out of the truststore.
    Untrusted,
}

/// What this socket serves a connection with: the record's own configuration, read once per
/// connection under the one store the control plane writes.
struct ConnectionPlan {
    /// The custom domain name itself, which is the name a certificate is selected for when
    /// the client asks for none.
    domain_name: String,
    /// The certificates the record names, in the order a selection considers them: its
    /// regional certificate first, then the certificate member an edge-optimized or private
    /// endpoint would be served under, which a migrated record may still carry.
    certificate_arns: Vec<String>,
    /// Where the mutual-TLS truststore is, for a record that enforces mutual TLS: the
    /// `s3://bucket/key` of `truststoreUri` and the `truststoreVersion` beside it.
    truststore: Option<TruststoreLocation>,
    /// The TLS versions this address may complete a handshake under, as the record's
    /// `securityPolicy` names them ([`negotiated_versions`]).
    versions: Vec<&'static ::rustls::SupportedProtocolVersion>,
}

/// What ACCEPTING one connection on this address settled: the stream the requests are read
/// from, what the record's mutual TLS made of the client, and what the handshake observed
/// about the certificate the client presented.
struct Accepted {
    /// The stream this connection's requests are read from — the TLS stream for a connection
    /// that was terminated here, and the client's own bytes for one sent in the clear.
    conn: ListenerConn,
    /// What the record's mutual TLS made of the client ([`ClientVerdict`]).
    verdict: ClientVerdict,
    /// The CLIENT CERTIFICATE this handshake presented, HELD for as long as the connection
    /// lasts and stated on every request it makes by the token it is held under
    /// ([`client_certificate::presenting`]): the leaf a mutual-TLS record asked for and its
    /// truststore trusted, and `None` for every connection that presented none. Observed ONCE,
    /// where the handshake ran; dropping it withdraws the certificate, so the connection's
    /// token resolves to nothing once the connection is gone.
    presented: Option<Arc<client_certificate::Presenting>>,
}

impl CustomDomainSocket {
    /// Serve one accepted connection: negotiate what the client opened with, then speak
    /// HTTP/1.1 on it until the client closes it.
    async fn serve_connection(&self, conn: ListenerConn) {
        let Some(plan) = self.plan() else {
            return;
        };
        let Some(Accepted {
            conn,
            verdict,
            presented,
        }) = self.accepted(conn, &plan).await
        else {
            return;
        };
        let io = ::hyper_util::rt::TokioIo::new(conn);
        let callback = self.callback.clone();
        let state = self.state.clone();
        let domain_key = self.domain_key.clone();
        let service = ::hyper::service::service_fn(move |request: ::http::Request<_>| {
            let callback = callback.clone();
            let state = state.clone();
            let domain_key = domain_key.clone();
            let presented = presented.clone();
            async move {
                // A panic anywhere behind this address — in the dispatch machinery or in the
                // plane the forwarded leg reaches — is CONTAINED here and answered as the
                // protocol-shaped internal failure, exactly as the endpoint a control call
                // arrives on answers the same request: one client cannot take the
                // connection, the listener or the process down with it.
                let facts = ::emulator_server::RequestFacts::from_request(&request);
                Ok::<_, ::std::convert::Infallible>(
                    ::emulator_server::contain_panics(
                        facts,
                        answer(callback, state, domain_key, verdict, presented, request),
                    )
                    .await,
                )
            }
        });
        if let Err(error) = ::hyper::server::conn::http1::Builder::new()
            .timer(::hyper_util::rt::TokioTimer::new())
            .header_read_timeout(request_deadline())
            .serve_connection(io, service)
            .await
        {
            // A connection the client dropped, or a request this emulator could not frame,
            // ends here and takes nothing else with it: the next connection is served
            // normally.
            ::tracing::debug!(
                %error,
                "a connection to a custom domain name's own address ended before its response"
            );
        }
    }

    /// What the record this socket serves holds now, or `None` when there is nothing to
    /// serve on the connection: a domain name this store no longer holds, and one an update
    /// moved to an endpoint type that is not reached at this address.
    ///
    /// Read under the store's lock, which is released before anything else happens: a
    /// handshake, a truststore read and a forwarded request never hold this service's store.
    fn plan(&self) -> Option<ConnectionPlan> {
        let store = self.state.lock();
        let record = store.domain_names.get(&self.domain_key)?;
        if !crate::state::is_regional_domain_name(record) {
            return None;
        }
        let certificate_arns = record
            .regional_certificate_arn
            .iter()
            .chain(record.certificate_arn.iter())
            .cloned()
            .collect();
        Some(ConnectionPlan {
            domain_name: record.domain_name.clone(),
            certificate_arns,
            truststore: truststore_location(record),
            // `DomainName$securityPolicy` is "the Transport Layer Security (TLS) version +
            // cipher suite for this DomainName", so WHICH versions a handshake here may
            // complete under is the record's to say.
            versions: negotiated_versions(record.security_policy.as_deref()),
        })
    }

    /// Read what the client opened the connection with and hand back the stream the request
    /// is read from, together with what the record's mutual TLS made of the client.
    ///
    /// `None` when there is nothing to serve on the connection: a client that sent nothing, a
    /// TLS handshake this emulator could not complete — which is what a client presenting no
    /// certificate to a domain name that requires one gets — and a TLS connection on an
    /// emulator with no TLS server of its own prepared.
    async fn accepted(
        &self,
        mut conn: ListenerConn,
        plan: &ConnectionPlan,
    ) -> Option<Accepted> {
        // WHAT the client opened with, under the one deadline the whole acceptance is given:
        // a client that completes TCP and then sends nothing at all would otherwise hold the
        // connection permit the core issued for it for as long as it keeps the socket open,
        // and no later bound of this address — the handshake deadline, the header-read
        // timeout, the request deadline — is reached before the first byte arrives.
        let deadline = ::tokio::time::Instant::now() + HANDSHAKE_DEADLINE;
        let mut first = [0u8; 1];
        match ::tokio::time::timeout_at(deadline, conn.read(&mut first)).await {
            Ok(Ok(1)) => {}
            _ => return None,
        }
        let prefixed: ListenerConn = Box::new(Prefixed::new(first.to_vec(), conn));
        if first[0] != TLS_RECORD_FIRST_BYTE {
            // A request in the clear presents no certificate at all, so a record that
            // enforces mutual TLS has none of its truststore's to trust: such a connection
            // reaches no api of the account. Only a record that enforces none is served the
            // other half of the address.
            let verdict = match plan.truststore.is_some() {
                true => ClientVerdict::Untrusted,
                false => ClientVerdict::NotEnforced,
            };
            return Some(Accepted {
                conn: prefixed,
                verdict,
                // A request in the clear presented no certificate, so the call it carries
                // reports none.
                presented: None,
            });
        }
        // The trust anchors of the record's truststore, read before the handshake: a client
        // certificate is asked for exactly when the record enforces mutual TLS, and what it
        // is validated against is this.
        //
        // Read within the time LEFT of this connection's one deadline, because this read
        // stands between an accepted connection and the handshake that settles it
        // ([`anchors_within`]).
        let anchors = match plan.truststore.as_ref() {
            Some(location) => Some(anchors_within(deadline, self.trust_anchors(location)).await),
            None => None,
        };
        let certificates = self.material_of(plan, anchors.is_some());
        let Some(config) = tls_server_config(&certificates, anchors.is_some(), &plan.versions)
        else {
            // No certificate to present: the connection is served by the core's own TLS
            // server, under the emulator's own certificate. Such a connection asks for no
            // client certificate — so a record that ENFORCES mutual TLS has none of its
            // truststore's to trust on it, exactly as it has none on a request sent in the
            // clear, and the connection reaches no api of the account. (A record that
            // enforces it is normally presented the certificate this socket minted for it
            // instead, which is what lets a client certificate be asked for at all; this is
            // the path left when no material could be prepared for it either.)
            let verdict = match anchors.is_some() {
                true => ClientVerdict::Untrusted,
                false => ClientVerdict::NotEnforced,
            };
            let upgrader = self.upgrader.clone()?;
            return match upgrader.accept(prefixed, None).await {
                Ok((upgraded, _negotiated)) => Some(Accepted {
                    conn: upgraded,
                    verdict,
                    // The core's TLS server asks for no client certificate, so such a
                    // connection presented none.
                    presented: None,
                }),
                Err(error) => {
                    ::tracing::debug!(
                        %error,
                        "a TLS handshake on a custom domain name's own address was not \
                         completed by the core's TLS server"
                    );
                    None
                }
            };
        };
        let acceptor = ::tokio_rustls::TlsAcceptor::from(config);
        let stream = match ::tokio::time::timeout_at(deadline, acceptor.accept(prefixed)).await {
            Ok(Ok(stream)) => stream,
            Ok(Err(error)) => {
                // A client that presented no certificate where one is required ends here,
                // with no HTTP response ever written — which is what a mutual-TLS front door
                // answers such a client.
                ::tracing::debug!(
                    %error,
                    "a TLS handshake on a custom domain name's own address was not completed"
                );
                return None;
            }
            Err(_) => return None,
        };
        let (verdict, presented) = match anchors {
            None => (ClientVerdict::NotEnforced, None),
            Some(anchors) => {
                let presented: Vec<::rustls::pki_types::CertificateDer<'static>> = stream
                    .get_ref()
                    .1
                    .peer_certificates()
                    .map(|chain| chain.iter().map(|der| der.clone().into_owned()).collect())
                    .unwrap_or_default();
                let verdict = trust_verdict(&anchors, &presented);
                // The LEAF of the chain the client presented, stated to the data plane for the
                // call's own `$context.identity.clientCert` ([`client_certificate`]) — only
                // where the truststore TRUSTED it, because a client it did not trust reaches
                // no api of the account at all.
                let stated = (verdict == ClientVerdict::Trusted)
                    .then(|| presented.first())
                    .flatten()
                    .map(|leaf| Arc::new(client_certificate::presenting(leaf.as_ref())));
                (verdict, stated)
            }
        };
        Some(Accepted {
            conn: Box::new(stream) as ListenerConn,
            verdict,
            presented,
        })
    }

    /// The CA certificates of the record's truststore: the PEM certificate blocks of the
    /// object `location` addresses, read at the version the record names
    /// (`mutualTlsAuthentication.truststoreVersion`) and at the object's current version when
    /// it names none, through the emulator's own Amazon S3.
    ///
    /// Empty for a truststore nothing could be read from — an object the store holds nothing
    /// for at that address or under that version, one no read is permitted of, one larger than
    /// this socket reads, and one holding no certificate — in which case no client certificate
    /// chains to a trusted CA and every client is refused. The object's own bytes are never
    /// logged. The read is a READ: it changes nothing a later caller sees.
    async fn trust_anchors(
        &self,
        location: &TruststoreLocation,
    ) -> Vec<::rustls::pki_types::CertificateDer<'static>> {
        let read = ::service_common::s3_object_read::read_object(
            &self.callback,
            &self.region,
            &location.bucket,
            &location.key,
            location.version.as_deref(),
            MAX_TRUSTSTORE_BYTES,
        )
        .await;
        match read {
            ::service_common::s3_object_read::ObjectRead::Served(body) => certificates_in(&body),
            _unreadable => {
                ::tracing::debug!(
                    versioned = location.version.is_some(),
                    "a custom domain name's mutual-TLS truststore could not be read, so no \
                     client certificate is trusted"
                );
                Vec::new()
            }
        }
    }

    /// The key material of each certificate the record names, in the order it names them,
    /// skipping every certificate no material is held for.
    ///
    /// When nothing is held for any of them, the certificate this socket minted for the
    /// domain name is the one presented — for a record whose own configuration this socket
    /// alone can serve:
    ///
    /// * one that enforces MUTUAL TLS, because a handshake needs a server certificate before
    ///   a client certificate can be asked for at all (see this module's own documentation);
    /// * one whose `securityPolicy` REFUSES a version the core's TLS server negotiates
    ///   ([`negotiated_versions`]), because that server takes no version bound: a handshake
    ///   it completed would complete under a version the record does not admit.
    ///
    /// Every other record with no material is left to the core's own TLS server, under the
    /// emulator's own certificate.
    fn material_of(
        &self,
        plan: &ConnectionPlan,
        mutual_tls: bool,
    ) -> Vec<Arc<CertificateKeyMaterial>> {
        let held: Vec<Arc<CertificateKeyMaterial>> = match self.key_material.as_ref() {
            None => Vec::new(),
            Some(directory) => {
                let directory = directory.lock();
                plan.certificate_arns
                    .iter()
                    .filter_map(|arn| directory.material(arn))
                    .collect()
            }
        };
        if !held.is_empty() || !(mutual_tls || bounds_the_tls_version(&plan.versions)) {
            return held;
        }
        self.minted
            .get_or_init(|| minted_material(&plan.domain_name))
            .clone()
            .into_iter()
            .collect()
    }
}

/// What the truststore `read` yields, within the time LEFT of this connection's acceptance
/// `deadline` — and NO trust anchor at all when it did not answer inside it.
///
/// The bound on the work that stands between an accepted connection and the handshake that
/// settles it. A truststore that did not arrive is a truststore nothing could be read from,
/// which is a VERDICT — no client certificate chains to a trusted CA, so the client is refused
/// ([`CustomDomainSocket::trust_anchors`] states the same reading for an object the store does
/// not serve) — where waiting on it would leave the connection with no handshake, no answer
/// and no close, the one outcome this address must never produce (see this module's own
/// documentation).
///
/// The bound is attached in [`CustomDomainSocket::accepted`], which is where the read stands:
/// nothing in this process can make the emulator's own object store stop answering, so that
/// attachment is covered by the shape of the call rather than by a case of its own, and the
/// rule itself is driven here.
async fn anchors_within(
    deadline: ::tokio::time::Instant,
    read: impl ::std::future::Future<Output = Vec<::rustls::pki_types::CertificateDer<'static>>>,
) -> Vec<::rustls::pki_types::CertificateDer<'static>> {
    match ::tokio::time::timeout_at(deadline, read).await {
        Ok(anchors) => anchors,
        Err(_elapsed) => {
            ::tracing::debug!(
                "a custom domain name's mutual-TLS truststore was not read within the handshake \
                 deadline, so no client certificate is trusted"
            );
            Vec::new()
        }
    }
}

/// Every PEM certificate block of `body`, as the DER a handshake validates against.
///
/// The PEM framing is read by `rustls-pemfile`, the reader this tree reads a certificate
/// bundle's blocks with, so a block that is not a certificate is no trust anchor.
fn certificates_in(body: &[u8]) -> Vec<::rustls::pki_types::CertificateDer<'static>> {
    let mut reader = ::std::io::BufReader::new(body);
    ::rustls_pemfile::certs(&mut reader)
        .filter_map(Result::ok)
        .collect()
}

/// What the truststore `anchors` make of the chain `presented`: `Trusted` when the leaf
/// chains to one of the anchors by the TLS library's own path validation, and `Untrusted`
/// otherwise — which is every chain when the truststore yielded no anchor at all.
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
    let provider = Arc::new(::rustls::crypto::aws_lc_rs::default_provider());
    let Ok(verifier) =
        ::rustls::server::WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider)
            .build()
    else {
        return ClientVerdict::Untrusted;
    };
    match verifier.verify_client_cert(
        leaf,
        intermediates,
        ::rustls::pki_types::UnixTime::now(),
    ) {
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

/// A certificate and key pair minted for `domain_name`, for the handshake a mutual-TLS
/// record needs where Certificate Manager holds no material; `None` when no key pair could
/// be generated at all, in which case the connection is served by the core's TLS server.
fn minted_material(domain_name: &str) -> Option<Arc<CertificateKeyMaterial>> {
    let minted = ::rcgen::generate_simple_self_signed(vec![domain_name.to_string()]).ok()?;
    Some(Arc::new(CertificateKeyMaterial {
        certificate_pem: minted.cert.pem(),
        certificate_chain_pem: None,
        private_key_pem: minted.key_pair.serialize_pem(),
        domain_names: vec![domain_name.to_string()],
    }))
}

/// The TLS server configuration this address answers a handshake with, or `None` when there
/// is no certificate to present — in which case the caller falls back to the core's own TLS
/// server.
///
/// The certificate is chosen per handshake by the name the `ClientHello` asks for (the one
/// selection [`::service_common::acm_certificate_termination`] states), so one address serves
/// every name the record's certificates cover. `mutual_tls` is what decides whether a CLIENT
/// certificate is asked for, and it is
/// asked for as MANDATORY: "clients must present a trusted certificate to access your API",
/// so a client that presents none is refused at the TLS layer. Whether the certificate it
/// presents is TRUSTED is decided after the handshake, against the truststore's own anchors
/// ([`trust_verdict`]), because AWS answers an untrusted certificate in HTTP.
///
/// `versions` are the protocol versions the record's own `securityPolicy` admits
/// ([`negotiated_versions`]): a `ClientHello` offering none of them is refused at the
/// handshake, which is what a security policy bounding the TLS version does.
fn tls_server_config(
    certificates: &[Arc<CertificateKeyMaterial>],
    mutual_tls: bool,
    versions: &[&'static ::rustls::SupportedProtocolVersion],
) -> Option<Arc<::rustls::ServerConfig>> {
    let client_certificates: Option<Arc<dyn client_certificates::ClientCertVerifier>> = mutual_tls
        .then(|| {
            Arc::new(RequiresAClientCertificate(
                ::service_common::acm_certificate_termination::provider(),
            )) as Arc<dyn client_certificates::ClientCertVerifier>
        });
    ::service_common::acm_certificate_termination::server_config(
        certificates,
        versions,
        client_certificates,
    )
}

/// The TLS versions a handshake on a record carrying `security_policy` may complete under.
///
/// `DomainName$securityPolicy` is "the Transport Layer Security (TLS) version + cipher suite
/// for this DomainName", and each value of the modelled `SecurityPolicy` enum
/// (`smithy_query(query="shape", shape="SecurityPolicy")`) NAMES the TLS versions it admits:
/// the legacy `TLS_1_0` and `TLS_1_2` name one version as their floor, and a
/// `SecurityPolicy_…` value names the highest version first and, where it admits an older one
/// too, that version after it — `TLS13_1_2` admits TLS 1.3 and TLS 1.2, `TLS13_1_3` admits
/// TLS 1.3 alone, `TLS12_…` admits TLS 1.2. So the LOWEST version a policy's name states is
/// the floor the handshake is held to, and this address negotiates every version it
/// implements at or above it.
///
/// TLS 1.0 and TLS 1.1 are negotiated by no connection of this emulator: the library it
/// terminates handshakes with implements TLS 1.2 and TLS 1.3 only, and every policy naming an
/// older version admits TLS 1.2 as well, so each of them still negotiates the highest version
/// it admits. An EMPTY list is never returned for a policy whose floor this emulator
/// implements; a record carrying no policy at all, or one this reading places no version for,
/// takes the library's own safe defaults.
fn negotiated_versions(
    security_policy: Option<&str>,
) -> Vec<&'static ::rustls::SupportedProtocolVersion> {
    let Some(floor) = security_policy.and_then(admitted_floor) else {
        return Vec::new();
    };
    [
        (TLS_1_2_MINOR, &::rustls::version::TLS12),
        (TLS_1_3_MINOR, &::rustls::version::TLS13),
    ]
    .into_iter()
    .filter(|(minor, _version)| *minor >= floor)
    .map(|(_minor, version)| version)
    .collect()
}

/// The minor TLS version of the two this emulator's library implements.
const TLS_1_2_MINOR: u8 = 2;
const TLS_1_3_MINOR: u8 = 3;

/// Whether `versions` REFUSE a version the library would otherwise negotiate — a policy that
/// bounds the handshake rather than one every connection already satisfies.
///
/// An empty list is the library's own defaults, which bound nothing; a list naming both
/// versions this emulator implements bounds nothing either.
fn bounds_the_tls_version(versions: &[&'static ::rustls::SupportedProtocolVersion]) -> bool {
    !versions.is_empty() && versions.len() < 2
}

/// The LOWEST TLS 1.x version `security_policy`'s own name states, or `None` for a value this
/// reading places no version for — which is a record left to the library's defaults.
///
/// The two spellings are the ones the modelled enum uses: the legacy `TLS_1_<minor>` and the
/// `SecurityPolicy_TLS1<major-minor>[_1_<minor>]_…` family, whose name writes the versions it
/// admits as its leading tokens and its vintage after them.
fn admitted_floor(security_policy: &str) -> Option<u8> {
    let mut floor: Option<u8> = None;
    let tokens: Vec<&str> = security_policy.split('_').collect();
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        // `TLS_1_<minor>`: the legacy spelling, which states its floor as three tokens.
        if token == "TLS" {
            if let Some(minor) = tokens
                .get(index + 1)
                .filter(|major| **major == "1")
                .and_then(|_major| tokens.get(index + 2))
                .and_then(|minor| minor.parse::<u8>().ok())
            {
                floor = Some(floor.map_or(minor, |held: u8| held.min(minor)));
                index += 3;
                continue;
            }
        }
        // `TLS1<minor>`: the version a `SecurityPolicy_…` value leads with.
        if let Some(minor) = token
            .strip_prefix("TLS1")
            .and_then(|minor| minor.parse::<u8>().ok())
        {
            floor = Some(floor.map_or(minor, |held: u8| held.min(minor)));
            index += 1;
            continue;
        }
        // `_1_<minor>`: the older version such a value admits BESIDE the one it leads with.
        if token == "1" {
            if let Some(minor) = tokens
                .get(index + 1)
                .and_then(|minor| minor.parse::<u8>().ok())
                .filter(|minor| *minor <= TLS_1_3_MINOR)
            {
                floor = Some(floor.map_or(minor, |held: u8| held.min(minor)));
                index += 2;
                continue;
            }
        }
        index += 1;
    }
    floor
}

/// The client-certificate verifier of a mutual-TLS address: a certificate is MANDATORY and
/// any certificate completes the handshake.
///
/// That split is the contract AWS serves: a client presenting no certificate is refused at
/// the TLS layer with no HTTP response, while one presenting a certificate the truststore
/// does not trust is answered `403` — an HTTP answer, so its handshake completed. The trust
/// decision therefore happens after the handshake, against the truststore's own anchors
/// ([`trust_verdict`]), and this verifier decides only that a certificate was presented at
/// all.
#[derive(Debug)]
struct RequiresAClientCertificate(Arc<::rustls::crypto::CryptoProvider>);

impl client_certificates::ClientCertVerifier for RequiresAClientCertificate {
    fn offer_client_auth(&self) -> bool {
        true
    }

    fn client_auth_mandatory(&self) -> bool {
        true
    }

    /// No CA names are advertised: `advertiseTrustStoreCaNames` is not a member of this
    /// service's model, so a client chooses which certificate to present on its own.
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

/// Answer one request on a custom domain name's own address.
///
/// `presented` is the CLIENT CERTIFICATE this connection's handshake presented, stated to the
/// data plane so the call reports it as `$context.identity.clientCert`
/// ([`client_certificate`]).
async fn answer(
    callback: EmbeddedEmulator,
    state: ::engine::ServiceState<ApiGatewayState>,
    domain_key: String,
    verdict: ClientVerdict,
    presented: Option<Arc<client_certificate::Presenting>>,
    request: ::http::Request<::hyper::body::Incoming>,
) -> ::http::Response<Full<Bytes>> {
    // A client whose certificate the truststore does not trust reaches no api of the
    // account: "clients must present a trusted certificate to access your API".
    if verdict == ClientVerdict::Untrusted {
        return forbidden();
    }
    let (parts, body) = request.into_parts();
    // WHETHER this request reaches an api of the account at all: the host it stated has to be
    // one this domain name is reached at, and some base path mapping of the record has to
    // answer its path — read per request, so a mapping created after the connection was
    // opened serves it. WHICH api and stage it reaches is read where it is served.
    let Some(host) = addressed(&state, &domain_key, &parts) else {
        return forbidden();
    };
    // One permit per request IN FLIGHT, taken BEFORE a byte of the body is read: what the
    // bodies being read hold at once is then the in-flight cap times the ceiling below,
    // rather than the connection cap (or the number of custom domain names) times it.
    let Ok(permit) = in_flight().try_acquire_owned() else {
        return generated(SERVICE_UNAVAILABLE, SERVER_BUSY);
    };
    let limited = Limited::new(body, body_ceiling());
    let served = ::tokio::time::timeout(request_deadline(), async move {
        // Held for the whole read and dispatch, and released with it.
        let _permit: OwnedSemaphorePermit = permit;
        let Ok(collected) = limited.collect().await else {
            return generated(PAYLOAD_TOO_LARGE, BODY_TOO_LARGE);
        };
        let Some(forwarded) = forwarded(
            parts,
            collected.to_bytes(),
            &host,
            presented.as_deref().map(client_certificate::Presenting::token),
        ) else {
            return generated(BAD_GATEWAY, NO_STAGE);
        };
        match callback.http_connector().call(forwarded).await {
            Ok(response) => {
                let status = response.status().as_u16();
                let mut answer = ::http::Response::builder().status(status);
                for (name, value) in response.headers().iter() {
                    // The answer's body is re-framed on this hop, so the two headers that
                    // DESCRIBE a framing are left to the body written below rather than
                    // copied: a copied length would describe the inner answer's body and not
                    // the one this address sends.
                    if HEADERS_NOT_FORWARDED
                        .iter()
                        .any(|framing| name.eq_ignore_ascii_case(framing))
                    {
                        continue;
                    }
                    answer = answer.header(name, value);
                }
                let body = Bytes::from(
                    response
                        .into_body()
                        .bytes()
                        .map(<[u8]>::to_vec)
                        .unwrap_or_default(),
                );
                answer
                    .body(Full::new(body.clone()))
                    .unwrap_or_else(|_| ::http::Response::new(Full::new(body)))
            }
            // The data plane is this same process, so this is no answer about an api; it is
            // reported the way this address reports an answer it could not obtain.
            Err(_) => generated(BAD_GATEWAY, NO_STAGE),
        }
    })
    .await;
    served.unwrap_or_else(|_| generated(GATEWAY_TIMEOUT, REQUEST_TIMED_OUT))
}

/// The host a request on this socket addresses, when this socket serves it at all, and
/// `None` when it reaches no api of the account: a client that addressed a host this domain
/// name is not reached at, a request no statement of the record answers, and a domain
/// name this store no longer holds.
///
/// A client states the host it addressed, and that host has to be one THIS record is reached
/// at — its own name, however cased, or the `host:port` it published
/// ([`custom_domain_arrival::addressed_record`]) — so a connection to this address cannot be
/// used to address another record, another api or another plane of this process. A client
/// that states no host at all addressed the one name this socket serves, which is the host
/// the relayed request then carries.
fn addressed(
    state: &::engine::ServiceState<ApiGatewayState>,
    domain_key: &str,
    parts: &::http::request::Parts,
) -> Option<String> {
    let store = state.lock();
    let record = store.domain_names.get(domain_key)?;
    let host = match stated_host(parts) {
        Some(stated) => {
            let addressed = custom_domain_arrival::addressed_record(&store, stated)?;
            (addressed.domain_name == record.domain_name).then(|| stated.to_string())?
        }
        None => record.domain_name.clone(),
    };
    custom_domain_arrival::reaches_a_statement(record, parts.uri.path(), &parts.headers)
        .then_some(host)
}

/// The host the request STATED, or `None` for a request carrying none.
fn stated_host(parts: &::http::request::Parts) -> Option<&str> {
    parts
        .headers
        .get(::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|host| !host.is_empty())
}

/// The request the data plane is handed for one client request: the CLIENT'S OWN request —
/// the same verb, the same path and query, the same headers and the same body — addressed to
/// the host it stated.
///
/// Nothing is re-addressed, because a SigV4 signature covers exactly those: the verb, the
/// path, the query, the headers the request's own `SignedHeaders` element declares and the
/// payload (see this module's own documentation). WHICH api and stage the path reaches is
/// read where the request is served, from this record's base path mappings
/// ([`custom_domain_arrival`]).
///
/// `host` is the host the relayed request addresses — the one the client stated, or this
/// record's own name for a client that stated none ([`addressed`]). It is a LABEL the
/// in-process transport resolves this emulator's own data plane by, never an address
/// anything dials: the leg is made over [`EmbeddedEmulator::http_connector`], which
/// dispatches the request through this same process's router.
///
/// `None` when the client's own request does not render as one, which addresses nothing.
fn forwarded(
    parts: ::http::request::Parts,
    body: Bytes,
    host: &str,
    presented: Option<&str>,
) -> Option<RtRequest> {
    let target = parts
        .uri
        .path_and_query()
        .map(::http::uri::PathAndQuery::as_str)
        .unwrap_or("/");
    let mut builder = ::http::Request::builder()
        .method(parts.method.clone())
        .uri(format!("https://{host}{target}"));
    for (name, value) in parts.headers.iter() {
        if HEADERS_NOT_FORWARDED.contains(&name.as_str()) {
            continue;
        }
        // Whatever the client wrote under the name this hop STATES the presented certificate
        // in is dropped: the only statement about this connection's client certificate is the
        // one made below, from the handshake this socket ran ([`client_certificate`]).
        if client_certificate::states_the_presented_certificate(name.as_str()) {
            continue;
        }
        builder = builder.header(name, value);
    }
    // The TOKEN the certificate this HANDSHAKE presented is held under, for a connection that
    // presented one the record's truststore trusts: the call reports that certificate as
    // `$context.identity.clientCert`, and the plane takes the header off the request before
    // anything of the api is served.
    if let Some(presented) = presented {
        builder = builder.header(
            client_certificate::PRESENTED_CLIENT_CERTIFICATE_HEADER,
            presented,
        );
    }
    // A client that stated no host is relayed under the one name this socket serves: the
    // plane resolves the custom domain name from the host, and a request carrying none would
    // reach no record at all. Its signature covers no `Host` header either, so adding one
    // changes nothing a signature was computed over.
    if stated_host(&parts).is_none() {
        builder = builder.header(::http::header::HOST, host);
    }
    let built = builder.body(SdkBody::from(body)).ok()?;
    RtRequest::try_from(built).ok()
}

/// The media type every gateway response this endpoint renders states.
const JSON_CONTENT_TYPE: &str = "application/json";

/// What this address answers a request it could not hand to the data plane at all.
const BAD_GATEWAY: u16 = 502;

/// What it answers a request that arrived while this service was already reading as many
/// request bodies as it reads at once.
const SERVICE_UNAVAILABLE: u16 = 503;

/// What it answers a request that did not finish within one request deadline.
const GATEWAY_TIMEOUT: u16 = 504;

/// What it answers a request carrying more than one connection may.
const PAYLOAD_TOO_LARGE: u16 = 413;

/// The body of an answer for a request shed at the in-flight cap.
const SERVER_BUSY: &str = "This address is serving as many requests as it can. Try again.\n";

/// The body of an answer for a request whose stage this emulator could not reach.
const NO_STAGE: &str = "This address reached no stage of this api.\n";

/// The body of an answer for a request larger than this address accepts.
const BODY_TOO_LARGE: &str = "This request is larger than this address accepts.\n";

/// The body of an answer for a request that outlasted one request deadline.
const REQUEST_TIMED_OUT: &str = "This request took longer than this address allows.\n";

/// The refusal a custom domain name's front door turns a request away with: the status, the
/// body and the exception class of the gateway response that refusal is answered through.
///
/// Rendered by the data plane's OWN renderer
/// ([`crate::service::invoke::front_door_refusal`]) rather than written out here, so a request
/// that reaches no api of the account is answered the same bytes — the document, its
/// terminator and the class in the error-type header — whether it arrived on this address or
/// on the api's own `execute-api` host.
fn forbidden() -> ::http::Response<Full<Bytes>> {
    let rendered = crate::service::invoke::front_door_refusal();
    let body = Bytes::from(rendered.body);
    let mut builder = ::http::Response::builder()
        .status(rendered.status)
        .header(::http::header::CONTENT_TYPE, JSON_CONTENT_TYPE);
    for (name, value) in &rendered.headers {
        builder = builder.header(name, value);
    }
    builder
        .body(Full::new(body.clone()))
        .unwrap_or_else(|_| ::http::Response::new(Full::new(body)))
}

/// One answer of this address's own, for a request the data plane never saw. Plain text, as
/// a front door's own generated answers are.
fn generated(status: u16, message: &str) -> ::http::Response<Full<Bytes>> {
    let body = Bytes::from(message.to_string());
    ::http::Response::builder()
        .status(status)
        .header(::http::header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Full::new(body.clone()))
        // Every argument is this function's own, so the builder cannot fail; answer a bare
        // status rather than panicking if it ever does.
        .unwrap_or_else(|_| {
            let mut response = ::http::Response::new(Full::new(body));
            *response.status_mut() = ::http::StatusCode::BAD_GATEWAY;
            response
        })
}

#[cfg(test)]
mod tests;
