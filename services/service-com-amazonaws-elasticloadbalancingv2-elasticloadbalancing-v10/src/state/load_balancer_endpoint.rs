// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS a load balancer is reached at, and the socket that answers there.
//!
//! `LoadBalancer$DNSName` is "the public DNS name of the load balancer", and it is the
//! address a CLIENT is handed: a client takes that value and sends its traffic to it.
//!
//! RULE: `LoadBalancer$DNSName` carries the one value a client of THAT load balancer can reach
//! it by, and WHO its clients are is what `Scheme` settles — "the nodes of an Internet-facing
//! load balancer have public IP addresses", while "the nodes of an internal load balancer have
//! only private IP addresses", so "internal load balancers can route requests only from clients
//! with access to the VPC for the load balancer":
//!
//! * every client of an INTERNAL load balancer is one inside the emulated network — a function,
//!   an instance, a task, a CloudFront VPC origin, the resolvers of this emulator — and every
//!   one of them resolves the names this emulator publishes ([`super::published_names`]), so
//!   what it publishes is the NAME Elastic Load Balancing's own form gives it
//!   ([`super::load_balancer_dns_name`]): the value the member documents, carried with no port,
//!   which is what a `Host` field, a Route 53 alias target and a name built on top of it
//!   (`dualstack.<DNSName>`, the zonal `<az>.<DNSName>`) can be written from at all;
//! * a load balancer whose clients sit OUTSIDE this process — an internet-facing one — is
//!   published the `host:port` of a socket of its own, opened through the core
//!   (`engine.listeners().tcp_plaintext(..)`, which owns the socket, the bind interface and the
//!   port range) and reported as [`LoadBalancerEndpoint::authority`], the workspace's one
//!   reading of the address a service publishes for a plane it serves on a core listener of its
//!   own ([`::service_common::data_plane_addressing::published_listener_authority`]). Such a
//!   client takes the value and OPENS A CONNECTION to it, and nothing on the machine it runs on
//!   resolves a name this emulator minted, so the value it is handed names an interface THIS
//!   EMULATOR is reached at — the loopback interface the core binds on by any of its spellings,
//!   or the address an operator bound it on
//!   ([`::service_common::data_plane_addressing::authority_names_a_bound_socket`], the reading a
//!   customer of this emulator holds such a value to). The port travels in that value because
//!   the core assigns the port of every socket it opens and cannot take the port a listener's
//!   scheme implies, so the socket's own port is what distinguishes one load balancer's address
//!   from another's; one host of this emulator's own with no port would be the published address
//!   of EVERY load balancer at once.
//!
//! EVERY load balancer gets the socket, whatever its scheme, and the NAME is kept beside the
//! published value either way ([`super::LoadBalancerRecord::published_host`]): the name is what
//! every resolver of this emulator answers with this load balancer's nodes
//! ([`super::published_names`]) and what a request carrying it as its host is answered by
//! ([`crate::service::data_plane`]). What a client of this emulator DIALS is the value the
//! control plane published, so that value is the one recorded as an address this emulator serves
//! — the socket's own `host:port`, and the NAME as well for a load balancer that publishes it
//! ([`LoadBalancerEndpoint::answering_as`]).
//!
//! A load balancer of an engine that vends no listener at all has no socket to publish, and then
//! the name this service minted is published whatever the scheme ([`super::load_balancer_dns_name`],
//! over the zone this emulator may announce a name of its own in — [`announced_zone`]): a value of
//! the modelled shape, naming the load balancer and nothing of AWS's own zone, for an emulator
//! that can hand out no dialable address of any kind.
//!
//! That address is served at BOTH ends: the connections the core accepts on the socket, and
//! the connections a client INSIDE this emulator opens to the same `host:port`
//! ([`::service_common::dialable_data_planes`]) — a function, an instance or a task of the
//! emulated network. One handler serves both, so a load balancer answers the same request
//! however the connection reached it; and because such a client STATES the address it opens
//! the connection from, that is the address the load balancer HAS for it — what a
//! `source-ip` condition is evaluated against, what an `append` of `X-Forwarded-For` adds,
//! and the `client:port` of its own access-log record.
//!
//! Only a load balancer whose listeners carry the traffic a client sends gets one. Those
//! listeners are the Application family's, which answer the client's own request, and the
//! Network family's, which hand the connection they accept to what their target group
//! selects; BOTH SCHEMES get one, because a client inside the emulated network reaches an
//! internal load balancer at this emulator's own address as surely as a client outside reaches
//! an internet-facing one. A Gateway Load Balancer is no exception: its listeners are reached
//! at an address of this emulator's own too; only a load balancer of an engine that vends no
//! listeners at all is served nowhere, having no socket to name.
//!
//! The socket is the ADDRESS, not the data plane: everything a request is answered BY — the
//! listener it reached, the rules, the web ACL in front of the load balancer and the target
//! it forwards to — stays in [`crate::service::data_plane`], which serves the same request
//! however it was addressed. What the socket itself owns is the TRANSPORT: which listener a
//! connection reached, and the TLS termination an HTTPS or TLS listener performs under the
//! certificate ACM holds for it ([`crate::service::listener_socket`]).
//!
//! The socket's life is the load balancer's: the handle is held on the store under the load
//! balancer's ARN, and dropping it (the delete) closes the port and severs every connection
//! in flight on it.
//!
//! A client INSIDE this emulator that dials the published address reaches the plane through
//! the register of dialable addresses, which resolves every spelling of the interface the core
//! bound on the port a plane was opened at
//! ([`::service_common::dialable_data_planes::DialablePlanes::dialable`]), so the address
//! recorded there is the socket's own and the published value names it.
//!
//! WHICH KINDS of connection that address accepts is the load balancer's own LISTENERS to say,
//! and it is stated beside the address ([`ListenerKinds`]): a connection in the clear reaches a
//! listener that terminates no TLS and an encrypted one reaches a listener that does, so a kind
//! this load balancer holds no listener for is a connection nothing accepts there. A client of
//! this emulator that knows the kind it is about to open — an origin fetch addressed `http://`
//! or `https://` — reads that statement and is told the connection cannot be made, instead of
//! being answered by a listener it never reached.

use std::sync::{Arc, OnceLock};

use ::smithy_server_runtime::{EmbeddedEmulator, OperationContext};

/// The DNS ZONE this emulator may announce a name of its own in, for the emulator serving
/// `ctx` — the zone the name a load balancer publishes is written over
/// ([`super::load_balancer_dns_name`]).
///
/// The workspace's one reading of that question
/// ([`::service_common::data_plane_addressing::announced_zone_of_authority`]), applied to the
/// address this emulator is SERVED at ([`OperationContext::endpoint`], "the base URL a later
/// request addresses"): the loopback zone — which a resolver answers with the interface the
/// core binds its listeners on — for an emulator served at an address, the served name itself
/// for one an operator serves under a name of its own, and never a zone AWS publishes its own
/// endpoints in.
///
/// Read off the SERVED base and not off the host a request STATED, because the zone a name of
/// this emulator's own sits in is the operator's: a caller-written host would otherwise put
/// the name this service publishes in a zone that caller chose, and a client that resolved it
/// would leave this emulator for whatever answers there.
///
/// An emulator served on no endpoint of its own has no address to read a zone off, and binds
/// every listener it opens on the loopback interface, so the zone a resolver answers with that
/// interface is the one such a load balancer's name sits in
/// ([`::service_common::data_plane_addressing::LOOPBACK_ZONE`]).
#[must_use]
pub fn announced_zone(ctx: &OperationContext<'_>) -> String {
    use ::service_common::data_plane_addressing as addressing;

    match addressing::served_endpoint_authority(ctx.endpoint().as_str()) {
        Some(authority) => addressing::announced_zone_of_authority(&authority),
        None => addressing::LOOPBACK_ZONE.to_string(),
    }
}

/// One load balancer's own address: where it answers, and the handle that keeps it open.
///
/// Dropping it closes the port, so the record is held for exactly as long as the load
/// balancer it belongs to.
pub struct LoadBalancerEndpoint {
    /// The `host:port` of the socket this load balancer is served on, in the spelling the caller
    /// that is handed it can address — the value it publishes as its `DNSName`.
    authority: String,
    /// The `host:port` the CORE says that socket is dialable at: the address it BOUND, which is
    /// what the name kept beside the published value resolves to.
    dialable_authority: String,
    /// The load balancer this socket serves, published to the handler once the create that
    /// opened the socket has minted the ARN. A connection that arrives before then is
    /// served no load balancer.
    load_balancer: Arc<OnceLock<String>>,
    /// The listener itself: what keeps the port open — dropping
    /// it closes the port and severs every connection in flight on it. Never read.
    _listener: ::emulator_server::ResourceListener,
    /// The record that says this emulator SERVES the socket's own `host:port`, for a client of
    /// its own ([`::service_common::dialable_data_planes`]). Never read: it is held because
    /// dropping it withdraws the address, exactly as dropping the listener closes the port.
    _dialable: Option<::service_common::dialable_data_planes::OpenedPlanes>,
    /// The register this plane is recorded in, and the plane itself, so the NAME the create
    /// mints for the load balancer can be recorded as a further address it answers at once that
    /// name exists ([`Self::answering_as`]). `None` on an engine that vends no register.
    planes: Option<::service_common::dialable_data_planes::DialablePlanes>,
    /// What a connection to this load balancer is served by, kept so the same plane can be
    /// recorded at the name the create mints as well as at the socket's own address.
    plane: Arc<dyn ::service_common::dialable_data_planes::DialablePlane>,
    /// The record of the NAME this load balancer is reached by, written once the create has
    /// minted it ([`Self::answering_as`]). Never read: it is held for the same reason
    /// [`Self::_dialable`] is — dropping it withdraws the name.
    named: OnceLock<::service_common::dialable_data_planes::OpenedPlanes>,
}

impl std::fmt::Debug for LoadBalancerEndpoint {
    /// Everything about this record that is not a live socket: the address it answers on
    /// and the load balancer it serves. `ResourceListener` is not `Debug`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadBalancerEndpoint")
            .field("authority", &self.authority)
            .field("dialable_authority", &self.dialable_authority)
            .field("load_balancer", &self.load_balancer.get())
            .finish()
    }
}

impl LoadBalancerEndpoint {
    /// The `host:port` this emulator SERVES the load balancer at, in the spelling the caller
    /// that is handed it can address: the address the core says the socket is dialable at
    /// where its bind names one, and the address the provisioning caller reached this
    /// emulator at where the bind took every address of the machine and names none — always
    /// on that socket's own port. That is what the load balancer PUBLISHES as its `DNSName`
    /// (see the module docs).
    pub fn authority(&self) -> &str {
        &self.authority
    }

    /// The `host:port` the CORE says this socket is dialable at — the address it BOUND, which is
    /// the same value as [`Self::authority`] under every bind that names one address and loopback
    /// under the bind that names none.
    ///
    /// It is what a NAME of this emulator's own resolves to, which is a different question from
    /// what a caller handed the published value dials: a resolver answers an address this machine
    /// is reached at, never a host some caller stated.
    pub fn dialable_authority(&self) -> &str {
        &self.dialable_authority
    }

    /// Bind this socket to the load balancer it was opened for, once the create that opened
    /// it has minted the ARN. Called once; a second call changes nothing.
    pub fn serves(&self, load_balancer_arn: &str) {
        let _ = self.load_balancer.set(load_balancer_arn.to_string());
    }

    /// Record the NAME `published` as a further address this load balancer's plane answers at,
    /// once the create that opened the socket has minted it.
    ///
    /// A client of this emulator dials exactly the value the control plane PUBLISHED, so a load
    /// balancer whose published value is its NAME is reached at that name — on the implicit port
    /// of each scheme an HTTP client opens
    /// ([`::service_common::data_plane_addressing::IMPLICIT_HTTP_PORT`] and
    /// [`::service_common::data_plane_addressing::IMPLICIT_HTTPS_PORT`]), since a name carries no
    /// port and the core cannot take the port a listener's scheme implies. WHICH of them is
    /// actually accepted stays the load balancer's own listeners' to say ([`ListenerKinds`]), so
    /// a scheme it holds no listener for is still a connection nothing accepts there.
    ///
    /// Called once, with the name beside the socket's own address rather than instead of it;
    /// a second call changes nothing, and an engine vending no register records nothing.
    pub fn answering_as(&self, published: &str) {
        let Some(planes) = self.planes.as_ref() else {
            return;
        };
        if published.is_empty() {
            return;
        }
        let dialed_as: Vec<String> = [
            ::service_common::data_plane_addressing::IMPLICIT_HTTP_PORT,
            ::service_common::data_plane_addressing::IMPLICIT_HTTPS_PORT,
        ]
        .into_iter()
        .map(|port| ::service_common::data_plane_addressing::host_port_authority(published, port))
        .collect();
        let _ = self.named.set(planes.opening(
            dialed_as,
            super::SERVICE_NAMESPACE,
            &self.plane,
        ));
    }
}

/// Which kinds of connection ONE load balancer's published address accepts, read from this
/// service's own records on every question.
///
/// `LoadBalancer$DNSName` is the address a client dials, and what answers there are the load
/// balancer's LISTENERS: a connection in the clear reaches a listener that terminates no TLS
/// and an encrypted one reaches a listener that does
/// ([`crate::service::listener_socket::listener_reached`], the one reading of that question).
/// A kind the load balancer holds no listener for is a connection nothing accepts at that
/// address, so a client of this emulator that knows which kind it is about to open is told so
/// rather than being answered by a listener it never reached
/// ([`::service_common::dialable_data_planes::AcceptsConnections`]).
struct ListenerKinds {
    /// The load balancer this socket serves, published once the create that opened it has
    /// minted the ARN. Before then the address accepts nothing: there is no load balancer to
    /// read listeners off.
    load_balancer: Arc<OnceLock<String>>,
    /// The ONE shared store the control plane writes, so the answer is the listener
    /// configuration a create, a modify or a delete has just persisted.
    state: ::engine::ServiceState<super::ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State>,
}

impl ::service_common::dialable_data_planes::AcceptsConnections for ListenerKinds {
    fn accepts_connection(&self, encrypted: bool) -> bool {
        let Some(load_balancer_arn) = self.load_balancer.get() else {
            return false;
        };
        let store = self.state.lock();
        let Some(record) = store.load_balancers.get(load_balancer_arn) else {
            return false;
        };
        crate::service::listener_socket::listener_reached(&store, record, encrypted).is_some()
    }
}

/// Open the socket one load balancer is served on, and report the address it answers at —
/// or `None` when this engine vends no listeners, in which case the caller publishes the
/// load balancer's name with no port beside it.
///
/// `callback` is the handle into the emulator this request is running within
/// (`ctx.callback()`), which is how a request the socket accepts reaches the data plane: the
/// socket is not a second emulator, it is a second ADDRESS of this one.
pub async fn open_load_balancer_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: EmbeddedEmulator,
    reached: Option<&str>,
) -> Option<LoadBalancerEndpoint> {
    let shared = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    let load_balancer: Arc<OnceLock<String>> = Arc::new(OnceLock::new());
    let listeners = shared.listeners();
    let handler = Arc::new(crate::service::listener_socket::ListenerSocket::new(
        Arc::clone(&load_balancer),
        shared.state::<super::ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State>(),
        super::certificate_key_material_directory(engine),
        callback,
        // The metric store the series this load balancer publishes live in, so a status this
        // socket answers of the LOAD BALANCER's own — a framing it refuses, a target it will
        // not forward — is counted where every other answer of its own is
        // ([`crate::service::listener_socket`]). `None` on an engine holding no metric store,
        // where a datapoint has no home.
        ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::service_state(
            engine,
        ),
        // The core's own TLS server, for a TLS connection whose listener names no
        // certificate this emulator holds key material for. The account's own certificates
        // are served by the handler itself, which is the only way the certificate ACM holds
        // can be the one presented.
        listeners.tls_upgrader().ok(),
    ));
    // The SAME handler serves both ends of the address: the connections the core accepts on
    // the socket, and the ones a client INSIDE this emulator opens to it below.
    let served = Arc::clone(&handler);
    // Opened on a task of its OWN, so a runtime that cannot bind a socket at all — one
    // built with no IO driver, which is what a host that drives this emulator in process
    // may hand a request — leaves this create without an address of its own instead of
    // taking the request down with it: the join answers `Err`, this answers `None`, and the
    // caller publishes the load balancer's name with no port beside it.
    let opened = ::tokio::spawn(async move {
        listeners
            .tcp_plaintext(::service_common::dialable_data_planes::SharedHandler(handler))
            .await
            .ok()
    })
    .await;
    let listener = opened.ok().flatten()?;
    // The address a client that is HANDED the published value dials. A socket bound on one
    // address answers there alone, so that address is published; a bind that took every
    // address of the machine answers at each of them and names none, and the loopback address
    // the core reads such a bind as is the CALLER'S OWN loopback for a caller that reached
    // this emulator anywhere else — so the address that caller reached this emulator at, on
    // this socket's own port, is what it is handed. The composition is the workspace's one
    // reading of that question
    // ([`::service_common::data_plane_addressing::published_listener_authority_reached_at`]).
    let authority = ::service_common::data_plane_addressing::published_listener_authority_reached_at(
        &listener, reached,
    );
    // The address the CORE says the socket is dialable at, which is the same value under
    // every bind that names one address and loopback under the bind that names none.
    let dialable_authority = ::service_common::data_plane_addressing::listener_authority(&listener);
    // The address is recorded as one this emulator SERVES, so a client of the emulator's
    // own — the one an INTERNAL load balancer exists for, a function or an instance inside
    // the emulated network — reaches this load balancer's listeners by the very value the
    // control plane published, instead of being answered as a client of an address nothing
    // listens at. Such a client STATES the address it opens the connection from, which is
    // what the load balancer then has for it: the address a `source-ip` condition is
    // evaluated against and the `client:port` of its access-log record
    // ([`crate::service::listener_socket`]). The plane reads byte 0 itself, exactly as it
    // does on the socket, so the record carries no TLS upgrader of its own.
    let planes = ::service_common::dialable_data_planes::DialablePlanes::of(engine);
    // Which kinds of connection that address accepts is the load balancer's own listeners to
    // say ([`ListenerKinds`]), so a client that dials a kind this load balancer has no
    // listener for is answered as one dialling a port nothing listens on — rather than by
    // whichever listener it does have.
    let accepts = Arc::new(ListenerKinds {
        load_balancer: Arc::clone(&load_balancer),
        state: shared.state::<super::ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State>(),
    });
    let plane = ::service_common::dialable_data_planes::served_in_process_accepting(
        served, None, accepts,
    );
    // BOTH spellings are recorded: the value the control plane published — the one a client
    // that was handed it dials — and the address the core says the socket answers at, which
    // differ only under a bind that names no address. `opening` keys by authority, so the two
    // collapse to one entry wherever they agree.
    let dialed_as: Vec<String> = vec![authority.clone(), dialable_authority.clone()];
    let dialable = planes
        .as_ref()
        .map(|planes| planes.opening(dialed_as, super::SERVICE_NAMESPACE, &plane));
    Some(LoadBalancerEndpoint {
        authority,
        dialable_authority,
        load_balancer,
        _listener: listener,
        _dialable: dialable,
        planes,
        plane,
        named: OnceLock::new(),
    })
}

/// The SHARED certificate key-material directory in the shared engine: call it with a
/// handler's `&*self.engine`.
///
/// What an HTTPS or TLS listener PRESENTS is the certificate Certificate Manager holds for
/// its `Certificates[].CertificateArn` — that service's resource, in that service's store,
/// which this one cannot see. The material a handshake needs (the leaf, its chain and the
/// private key that matches it) is held in ONE directory under one shared type
/// ([`::service_common::acm_certificate_key_material::CertificateKeyMaterialDirectory`]),
/// written by the service that holds the certificate and read here. The engine keys state
/// by TYPE, so a copy of its own in this service's state would be invisible to the writer.
///
/// `None` on an engine carrying no directory: a TLS connection is then served by the core's
/// own TLS server, under the emulator's own certificate, rather than refused.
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
