// SPDX-License-Identifier: CC0-1.0

//! The TRANSPORT of a custom domain name: the core-owned socket each `DomainName` of this
//! account is reached at.
//!
//! `DomainNameConfiguration$ApiGatewayDomainName` is "the domain name associated with the
//! regional endpoint for this custom domain name" — the endpoint a CLIENT reaches the custom
//! domain at, so what a record PUBLISHES is the address held here: the `host:port` of a socket of
//! this emulator's own, opened through the
//! core (`engine.listeners().tcp_plaintext(..)`, which owns the socket, the bind interface, the
//! port range and the connection caps) and read as the workspace's one reading of a listener's
//! address ([`authority_of`]). A client of this machine reads that address from the control plane
//! and connects to it.
//!
//! The NAME API Gateway gives that endpoint is composed beside it — a portless DNS name in the
//! zone this emulator may announce a name of its own in
//! ([`super::published_regional_endpoint_host`]) — for a caller that writes a record of its own
//! pointing at it.
//!
//! A record this emulator could open NO socket for publishes that name instead, and is answered at
//! this emulator's own FRONT DOOR for a client that states the record's name there
//! (`crate::service::invoke::custom_domain_arrival`). The name is announced as one this
//! emulator answers at either way, beside the socket's own `host:port`
//! ([`super::listener_registry::ListenerRegistry::announces`]), which is where a resolver of this
//! emulator reads which address the name stands for.
//!
//! The socket is the ADDRESS, not the data plane: what a request it accepts is answered BY —
//! the api and stage its api mapping names, that stage's routes, authorizers, throttles and
//! integrations — stays in [`crate::service::invoke`], which serves the same request however
//! it was addressed ([`crate::service::domain_name_socket`]).
//!
//! The socket's life is the domain name's: the handle is held on this service's own store
//! under the record's own key ([`super::listener_registry`], the one registry both kinds of
//! core-owned socket of this service are kept in), and dropping it (a delete) closes the port
//! and severs every connection in flight on it.

/// The `host:port` a core listener is addressed by — re-exported from the one registry both
/// kinds of socket of this service share, so a caller of this module reads an address the same
/// way the WEBSOCKET transport does.
pub use super::listener_registry::authority_of;

/// The listener each custom domain name of this account is reached at, keyed by the
/// `DomainName` the record is stored under.
///
/// A field of [`crate::state::ComAmazonawsApigatewayv2Apigatewayv2State`] rather than a store
/// of its own, for the reason the WebSocket transport is one
/// ([`crate::state::websocket_transport`]): the records that say which domain names exist and
/// the sockets those domain names are reached at are read under ONE lock and cannot drift
/// apart.
pub type DomainNameTransport = super::listener_registry::ListenerRegistry;

/// The record's OWN name as a host something DIALS, or `None` for a stored name that is no host
/// at all: a WILDCARD record (`*.example.com`, which `DomainName$DomainName` admits) stands for
/// one label under its suffix and is itself a name nothing resolves or addresses.
///
/// A custom domain name is the host a client reaches the record AT — a caller points a record of
/// its own at the endpoint this record publishes and then addresses the NAME — so the name is one
/// of the addresses this emulator answers that record at
/// ([`super::listener_registry::ListenerRegistry::announces`]) beside the endpoint's own name and
/// the socket's `host:port`, and this service answers a request that states it
/// (`crate::service::invoke::custom_domain_arrival`). A client running INSIDE this process has no
/// resolver to ask and reads which service answers at a host out of that register instead
/// (`::service_common::published_data_planes`), so a record whose own name is absent from it can
/// be reached at its socket's address alone and never by the name the account created — which is
/// the one address AWS's own contract hands a client.
///
/// The name is taken as the record stores it: a DNS name is compared case-insensitively
/// (RFC 4343) and the register keys an address in one case, so a record created in any case is
/// answered for in any case.
#[must_use]
pub fn dialable_record_name(domain_name: &str) -> Option<&str> {
    let name = domain_name.trim();
    (!name.is_empty() && !name.contains(WILDCARD_MARK)).then_some(name)
}

/// The character a WILDCARD custom domain name stands for a whole label with, which is what makes
/// such a stored name a host nothing dials ([`dialable_record_name`]).
const WILDCARD_MARK: char = '*';

/// The SHARED certificate key-material directory in the shared engine: call it with a
/// handler's `&*self.engine`.
///
/// What a custom domain name PRESENTS on the wire is the certificate Certificate Manager
/// holds for its endpoint's `CertificateArn` — that service's resource, in that service's
/// store, which this one cannot see. The material a handshake needs (the leaf, its chain and
/// the private key that matches it) is held in ONE directory under one shared type
/// ([`::service_common::acm_certificate_key_material::CertificateKeyMaterialDirectory`]),
/// written by the service that holds the certificate and read by the socket that terminates
/// the connection ([`crate::service::domain_name_socket`]). The engine keys state by TYPE, so
/// a copy of its own in this service's state would be invisible to the writer.
///
/// LOCK ORDER: a reader takes [`crate::state::service_state`] first and this directory
/// second, and nothing holds this one while taking another store, so the order cannot invert.
///
/// `None` on an engine carrying no directory, which presents no certificate of the account's.
pub fn certificate_key_material_directory<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<
    ::engine::ServiceState<
        ::service_common::acm_certificate_key_material::CertificateKeyMaterialDirectory,
    >,
> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::acm_certificate_key_material::CertificateKeyMaterialDirectory,
            >,
        )
}
