// SPDX-License-Identifier: CC0-1.0

//! The SOCKETS an environment's addresses are served on: the ports a client dials
//! to reach the application an environment runs.
//!
//! `EnvironmentDescription$CNAME` is "the URL to the CNAME for this environment",
//! and a client reads that value and sends its traffic to it — in the CLEAR,
//! because an Elastic Beanstalk environment answers HTTP and nothing in the
//! published value says otherwise. The one endpoint this emulator serves its API
//! on speaks TLS, so it is no endpoint an `http://` client can dial: a client
//! pointed at it would be handed a TLS record where it expected a status line.
//!
//! So the environment plane gets SOCKETS of the EMULATOR's own, opened through
//! the core (`engine.listeners()`, which owns the socket, the bind interface and
//! the port range): one for the NAME an environment carries, whose `host:port` is
//! what it publishes as its `CNAME` ([`open_environment_name_address`]), and one
//! for the environment ITSELF ([`open_environment_address`]), which a client
//! holding only this emulator's authority reaches it at. One socket per thing is
//! what makes a bare authority enough — the PORT says what the request is for —
//! and a name's socket belongs to the NAME, so a `SwapEnvironmentCNAMEs` leaves
//! every client dialling the name it dialled before, served by the environment
//! that carries it now. What an environment publishes as its `EndpointURL` is the
//! HOST of what answers its traffic ([`super::Environment::endpoint_url`]), which
//! every socket of this plane serves for a client that resolved it here.
//!
//! Beside them, ONE socket serves every environment of an engine
//! ([`environment_plane_authority`]) for a client that states a published NAME
//! itself: such a request is read by the host it states ([`super::published_host`])
//! or by the plane path under that socket's own `host:port`
//! ([`super::environment_plane_path`] for the name an environment carries,
//! [`super::environment_own_plane_path`] for the environment itself). It is opened
//! when the first launch needs it and held on the store for the life of the
//! engine; dropping it closes the port, and so does dropping an environment's own
//! record of one when the clock has terminated it.
//!
//! A socket is the ADDRESS, not the data plane: everything a request is
//! answered BY — which environment carries the address, what its deployed
//! application answers — stays in [`crate::service::environment_plane`], which
//! serves the same request however it was addressed. What a socket owns is the
//! TRANSPORT: it speaks HTTP/1.1 on the connection the core handed it and hands
//! each request to this service's own front door, over the in-process callback.

use super::*;

use ::std::future::Future;
use ::std::pin::Pin;

use ::bytes::Bytes;
use ::emulator_server::{listener_caps, ListenerConn, NativeHandler};
use ::http_body_util::{BodyExt as _, Full, Limited};
use ::smithy_server_runtime::EmbeddedEmulator;
use aws_smithy_runtime_api::client::http::HttpConnector as _;
use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_types::body::SdkBody;

/// The host the forwarded leg addresses this service's own front door at, so the
/// request it hands over is routed to this service exactly as a client's own API
/// call to it is.
const SERVICE_ENDPOINT: &str = "elasticbeanstalk.amazonaws.com";

/// How long one request on this socket may take before the connection answers
/// the status a proxy answers for an upstream that did not finish.
///
/// An EMULATOR bound: the request is served in this process, so this only bounds
/// a request whose serving does not return. Wide enough for the RUN that serves
/// it and for the wait for a run slot before it, so a request is answered by the
/// application, or by the status the plane renders for one that produced nothing,
/// rather than being cut off between the two
/// ([`crate::state::deployed_application`] states both spans).
const REQUEST_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(90);

/// What this socket answers a request its own machinery could not serve: the
/// status a proxy answers when it produced the answer itself instead of the
/// application behind the address.
const BAD_GATEWAY: u16 = 502;

/// And the status it answers a request that did not finish inside
/// [`REQUEST_DEADLINE`].
const GATEWAY_TIMEOUT: u16 = 504;

/// What it answers a request that addresses no environment plane: this socket
/// serves environment traffic and nothing else.
const NOT_SERVED_STATUS: u16 = 404;

/// The headers of the client's own request that are NOT forwarded.
///
/// A connection's own framing belongs to the connection the client opened, not to
/// the request the front door is handed. And a CREDENTIAL a client presented on
/// this socket is never replayed: this port serves one plane, which authenticates
/// nobody, so a SigV4 `Authorization` header or any other signing header it
/// carries is dropped rather than forwarded into a request the front door would
/// then route by that credential's own scope.
const HEADERS_NOT_FORWARDED: &[&str] = &[
    "connection",
    "keep-alive",
    "transfer-encoding",
    "authorization",
    "cookie",
];

/// The prefix of every signing header a request may carry, which is dropped with
/// the credential itself for the same reason.
const SIGNING_HEADER_PREFIX: &str = "x-amz-";

/// The socket every environment's address is served on, and the handle that keeps
/// it open.
///
/// Also the record of a socket opened for ONE environment's own published address
/// ([`open_environment_address`]), which is the same thing at one environment's
/// scale: a port of this emulator's own that answers that environment's traffic.
///
/// Dropping it closes the port, so the record is held for as long as the engine
/// holds environments.
pub struct EnvironmentPlaneEndpoint {
    /// The `host:port` a client dials, which is what every environment's
    /// published address starts with.
    authority: String,
    /// The listener itself. Never read: it is held because dropping it closes
    /// the port.
    _listener: ::emulator_server::ResourceListener,
}

impl ::std::fmt::Debug for EnvironmentPlaneEndpoint {
    /// Everything about this record that is not a live socket: the address it
    /// answers on. `ResourceListener` is not `Debug`.
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.debug_struct("EnvironmentPlaneEndpoint")
            .field("authority", &self.authority)
            .finish_non_exhaustive()
    }
}

impl EnvironmentPlaneEndpoint {
    /// The `host:port` a client reaches an environment's address at.
    pub fn authority(&self) -> &str {
        &self.authority
    }
}

/// The `host:port` every environment address of this engine starts with, opening
/// the socket that answers there if this is the first address needed.
///
/// Answers the address the emulator's own API endpoint is reached at when this
/// engine vends no listener at all (an emulator driven in process by a host that
/// hands requests no IO driver): the path addressing is the same either way, so
/// such a client still reaches the plane on the endpoint it is already talking
/// to.
pub async fn environment_plane_authority<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
) -> String {
    if let Some(state) = service_state(engine) {
        if let Some(open) = state
            .lock()
            .environment_plane
            .as_ref()
            .map(|endpoint| endpoint.authority().to_string())
        {
            return open;
        }
    }
    let endpoint = open_environment_plane(engine, ctx.callback().clone()).await;
    let Some(endpoint) = endpoint else {
        // No socket of this plane's own, so the address every environment of this
        // store publishes is the one this emulator's own endpoint is reached at —
        // the plane path is the same addressing on the front door. It is RECORDED,
        // because the calls that publish it afterwards read the store rather than
        // a request's own endpoint, and it is recorded only where this emulator is
        // SERVED on an endpoint at all
        // ([`::service_common::data_plane_addressing::served_endpoint_authority`],
        // which answers nothing for an emulator served on no port): a host nothing
        // is served at is no address to hand a client.
        let base = ctx.endpoint();
        if let (Some(state), Some(served)) = (
            service_state(engine),
            ::service_common::data_plane_addressing::served_endpoint_authority(base.as_str()),
        ) {
            state.lock().served_plane_authority = served;
        }
        return ::service_common::data_plane_addressing::emulator_endpoint_authority(ctx);
    };
    let Some(state) = service_state(engine) else {
        return endpoint.authority().to_string();
    };
    let mut store = state.lock();
    // Another request may have opened one while this socket was being bound: the
    // first one open is the one every address names, and the other is dropped
    // with its port.
    let held = store
        .environment_plane
        .get_or_insert(endpoint)
        .authority()
        .to_string();
    held
}

/// Open the socket the environment plane is served on, or `None` when this engine
/// vends no listeners.
///
/// `callback` is the handle into the emulator this request is running within
/// (`ctx.callback()`), which is how a request the socket accepts reaches the
/// plane: the socket is not a second emulator, it is a second ADDRESS of this
/// one. The STORE travels with it for the same reason the front door's claim
/// reads one: which addresses this socket serves is a question about the
/// environments this service HOLDS, never about the shape of a host a client
/// wrote.
async fn open_environment_plane<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: EmbeddedEmulator,
) -> Option<EnvironmentPlaneEndpoint> {
    let shared = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    let listeners = shared.listeners();
    let handler = EnvironmentPlaneSocket {
        callback,
        store: shared.state::<ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState>(),
        plane_path: None,
    };
    // Opened on a task of its OWN, so a runtime that cannot bind a socket at all
    // — one built with no IO driver, which is what a host that drives this
    // emulator in process may hand a request — leaves the create without a socket
    // instead of taking the request down with it.
    let opened = ::tokio::spawn(async move { listeners.tcp_plaintext(handler).await.ok() }).await;
    let listener = opened.ok().flatten()?;
    Some(EnvironmentPlaneEndpoint {
        authority: ::service_common::data_plane_addressing::listener_authority(&listener),
        _listener: listener,
    })
}

/// Serves the environment plane's socket: it speaks HTTP/1.1 on every connection
/// the core hands it and gives each request to this service's own front door.
///
/// Cheap to clone — its fields are handles — which is what the core's `'static`
/// per-connection handler contract asks for.
#[derive(Clone)]
struct EnvironmentPlaneSocket {
    /// The handle into the emulator this socket belongs to.
    callback: EmbeddedEmulator,
    /// This service's own store, the SAME one its handlers read: what decides
    /// whether an address a request named is one of this service's environments
    /// ([`serves_the_name`]).
    store: ::engine::ServiceState<ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState>,
    /// The plane PATH every request this socket accepts is served under, for a
    /// socket opened for ONE environment's own published address
    /// ([`open_environment_address`]): the port itself says which environment
    /// answers, so a client needs to state nothing about it — no host of this
    /// service's own and no path.
    ///
    /// `None` for the socket the whole plane is served on, where WHICH
    /// environment answers is in the host the client stated or the path it
    /// addressed.
    plane_path: Option<::std::sync::Arc<str>>,
}

impl NativeHandler for EnvironmentPlaneSocket {
    /// One call per accepted connection.
    fn serve(&self, conn: ListenerConn) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let socket = self.clone();
        Box::pin(async move { socket.serve_connection(conn).await })
    }
}

impl EnvironmentPlaneSocket {
    /// Speak HTTP/1.1 on one accepted connection until the client closes it.
    async fn serve_connection(&self, conn: ListenerConn) {
        let io = ::hyper_util::rt::TokioIo::new(conn);
        let callback = self.callback.clone();
        let store = self.store.clone();
        let plane_path = self.plane_path.clone();
        let service = ::hyper::service::service_fn(move |request: ::http::Request<_>| {
            let callback = callback.clone();
            let store = store.clone();
            let plane_path = plane_path.clone();
            async move {
                // A panic anywhere behind this address is CONTAINED here and
                // answered as the protocol-shaped internal failure, exactly as
                // the endpoint a control call arrives on answers it: one client
                // cannot take the connection, the listener or the process down
                // with it.
                let facts = ::emulator_server::RequestFacts::from_request(&request);
                Ok::<_, ::std::convert::Infallible>(
                    ::emulator_server::contain_panics(
                        facts,
                        answer(callback, store, plane_path, request),
                    )
                    .await,
                )
            }
        });
        if let Err(error) = ::hyper::server::conn::http1::Builder::new()
            .timer(::hyper_util::rt::TokioTimer::new())
            .header_read_timeout(REQUEST_DEADLINE)
            .serve_connection(io, service)
            .await
        {
            // A connection the client dropped, or a request this emulator could
            // not frame, ends here and takes nothing else with it.
            ::tracing::debug!(
                %error,
                "a connection to an environment's own address ended before its response"
            );
        }
    }
}

/// Answer one request this socket accepted, from this service's own front door.
///
/// `plane_path` is the socket's own ([`EnvironmentPlaneSocket::plane_path`]): the
/// plane path a socket opened for ONE environment serves every request under, and
/// `None` for the shared plane socket, which reads the addressing off the request.
async fn answer(
    callback: EmbeddedEmulator,
    store: ::engine::ServiceState<ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState>,
    plane_path: Option<::std::sync::Arc<str>>,
    request: ::http::Request<::hyper::body::Incoming>,
) -> ::http::Response<Full<Bytes>> {
    let (parts, body) = request.into_parts();
    let ceiling = usize::try_from(listener_caps::MAX_BYTES_PER_CONN).unwrap_or(usize::MAX);
    let limited = Limited::new(body, ceiling);
    let served = ::tokio::time::timeout(REQUEST_DEADLINE, async move {
        let Ok(collected) = limited.collect().await else {
            return rendered(BAD_GATEWAY);
        };
        let body = collected.to_bytes();
        let forwarded = match plane_path.as_deref() {
            Some(plane_path) => forwarded_under(parts, body, plane_path),
            None => forwarded(parts, body, &store),
        };
        let Some(forwarded) = forwarded else {
            // A request this socket does not serve: one that addresses no
            // environment plane at all, or one that does not render as a request.
            return rendered(NOT_SERVED_STATUS);
        };
        match callback.http_connector().call(forwarded).await {
            Ok(response) => {
                let status = response.status().as_u16();
                let mut answer = ::http::Response::builder().status(status);
                for (name, value) in response.headers().iter() {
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
            // The plane is this same process, so this is no answer about an
            // environment: it is reported the way the plane reports an answer it
            // could not produce.
            Err(_) => rendered(BAD_GATEWAY),
        }
    })
    .await;
    served.unwrap_or_else(|_| rendered(GATEWAY_TIMEOUT))
}

/// The request this service's front door is handed for one client request that
/// arrived on a socket opened for ONE environment: the same method, query and
/// body, with the client's own path taken as the APPLICATION's path under the
/// plane path `plane_path` this socket serves.
///
/// WHICH environment answers is the SOCKET's, not the request's: a client handed
/// such an address dials it and asks for the application's own paths under it,
/// stating nothing about this service — no host of this service's own, no plane
/// path and no environment id. So the socket states the addressing, and the plane
/// serves the request exactly as it serves a client that addressed that path on
/// this emulator's own endpoint ([`crate::service::environment_plane`]).
fn forwarded_under(
    parts: ::http::request::Parts,
    body: Bytes,
    plane_path: &str,
) -> Option<RtRequest> {
    let path = parts.uri.path();
    let query = parts
        .uri
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    // The application's path follows the plane path, which carries no trailing
    // separator of its own: a request for the root of the address asks for `/`
    // under it.
    let path = match path.starts_with('/') {
        true => format!("{plane_path}{path}"),
        false => format!("{plane_path}/{path}"),
    };
    let uri = format!("https://{SERVICE_ENDPOINT}{path}{query}");
    relayed(parts, body, SERVICE_ENDPOINT, &uri)
}

/// Open a socket of this emulator's own for the environment `environment_id` of
/// `region`, and answer the `host:port` it is reached at — where a client holding
/// only this emulator's authority reaches that environment's own traffic.
///
/// One socket per environment is what makes a bare authority enough: the PORT says
/// which environment a request is for, so the client states nothing else. What the
/// environment PUBLISHES as its `EndpointURL` is the HOST of what answers that
/// traffic ([`super::Environment::endpoint_url`]), and a request stating that host
/// is served here too ([`serves_the_name`]).
///
/// `None` when this engine vends no listeners (an emulator driven in process by a
/// host that hands requests no IO driver), where the environment is reached by the
/// plane path under the endpoint this emulator is served on.
pub async fn open_environment_address<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    environment_id: &str,
) -> Option<String> {
    let opened = open_plane_socket(
        engine,
        ctx,
        &super::environment_own_plane_path(region, environment_id),
    )
    .await?;
    let authority = opened.authority().to_string();
    let state = service_state(engine)?;
    let mut store = state.lock();
    store
        .environment_addresses
        .insert(environment_id.to_string(), opened);
    // The record carries what it is REACHED at, so the address is read off the
    // environment like every published value and no reporting call has to reach a
    // socket to answer with one.
    if let Some(environment) = store.environments.get_mut(environment_id) {
        environment.endpoint_authority = Some(authority.clone());
    }
    Some(authority)
}

/// Open a socket of this emulator's own for the NAME the CNAME prefix
/// `cname_prefix` forms in `region`, and answer the `host:port` it is reached at —
/// the address the environment carrying that name PUBLISHES as its `CNAME`
/// ([`super::Environment::published_cname`]).
///
/// Keyed by the NAME and not by the environment, because a name is answered by
/// whichever environment CARRIES it now: a `SwapEnvironmentCNAMEs` moves the names
/// and moves no socket, so a client that dialled one name goes on reaching that
/// name — served, after the swap, by the other environment's application, which is
/// what a CNAME cut-over is. The socket serves every request it accepts under the
/// plane path of that name ([`super::environment_plane_path`]), which is resolved
/// per request, so WHICH environment answers is read at the moment the request
/// arrives rather than fixed when the socket was opened.
///
/// `environment_id` is the environment this launch took the prefix for, whose
/// record is handed the address.
///
/// `None` when this engine vends no listeners, where the environment publishes
/// the name itself instead.
pub async fn open_environment_name_address<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    cname_prefix: &str,
    environment_id: &str,
) -> Option<String> {
    let opened = open_plane_socket(
        engine,
        ctx,
        &super::environment_plane_path(region, cname_prefix),
    )
    .await?;
    let authority = opened.authority().to_string();
    let state = service_state(engine)?;
    let mut store = state.lock();
    store
        .cname_addresses
        .insert((region.to_string(), cname_prefix.to_string()), opened);
    if let Some(environment) = store.environments.get_mut(environment_id) {
        environment.cname_authority = Some(authority.clone());
    }
    Some(authority)
}

/// Open ONE socket of this emulator's own that serves every request it accepts
/// under the plane path `plane_path`, and answer the record that holds it open.
///
/// The transport is the plane's own ([`EnvironmentPlaneSocket`]); what this socket
/// adds is that the ADDRESS says what the request is for, so a client dials it and
/// asks the application for a path under it and states nothing of this service.
///
/// `None` when this engine vends no listeners at all.
async fn open_plane_socket<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    plane_path: &str,
) -> Option<EnvironmentPlaneEndpoint> {
    let shared = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    let listeners = shared.listeners();
    let handler = EnvironmentPlaneSocket {
        callback: ctx.callback().clone(),
        store: shared.state::<ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState>(),
        plane_path: Some(::std::sync::Arc::from(plane_path)),
    };
    // Opened on a task of its OWN, for the reason [`open_environment_plane`]
    // states: a runtime that cannot bind a socket at all leaves the launch
    // without one instead of taking the request down with it.
    let opened = ::tokio::spawn(async move { listeners.tcp_plaintext(handler).await.ok() }).await;
    let listener = opened.ok().flatten()?;
    Some(EnvironmentPlaneEndpoint {
        authority: ::service_common::data_plane_addressing::listener_authority(&listener),
        _listener: listener,
    })
}

/// The request this service's front door is handed for one client request: the
/// same method, path, query and body, addressed to the AUTHORITY the client
/// addressed where a live environment of THIS STORE answers at that authority,
/// and to this service's own endpoint otherwise — so the plane reads back the very
/// addressing the client used, and a host a client invented cannot pick which
/// service the forwarded request reaches.
///
/// The authority matters because the two addressings an environment publishes are
/// different questions ([`crate::service::environment_plane`]): a NAME is answered
/// by whatever carries it now, and an environment's own address by that
/// environment. Rewriting a name-addressed request into the path form would
/// collapse the two, and a client dialling a name a `SwapEnvironmentCNAMEs` had
/// moved would be served the application of the environment that minted it.
///
/// Only a request addressing the PLANE is handed over: a name a live environment
/// answers at ([`serves_the_name`], the store the front door's own claim reads),
/// or the plane PATH
/// ([`crate::service::environment_plane::addresses_environment_plane`]). This
/// socket serves environment traffic and nothing else, so a request that names no
/// environment of this service is answered here rather than resolved as some
/// other route. The client's credential and signing headers do not travel with it
/// (see [`HEADERS_NOT_FORWARDED`]), and neither does its own `Host`: the
/// authority above is what the forwarded request carries.
///
/// `None` when the client's own request does not address this plane, or does not
/// render as a request at all.
fn forwarded(
    parts: ::http::request::Parts,
    body: Bytes,
    store: &::engine::ServiceState<ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState>,
) -> Option<RtRequest> {
    let path = parts.uri.path();
    let query = parts
        .uri
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    let stated_host = parts
        .headers
        .get(::http::header::HOST)
        .and_then(|value| value.to_str().ok());
    // The authority the forwarded request is addressed to: the name the client
    // stated when a live environment of this store ANSWERS at that name — which
    // is what says WHICH environment the request is for, and the whole of the
    // addressing for a request carrying no plane path — and this service's own
    // endpoint for every other request, whose plane path is what names its
    // environment.
    let addressed_to = stated_host.filter(|host| serves_the_name(store, host));
    if addressed_to.is_none()
        && !crate::service::environment_plane::addresses_environment_plane(path, None)
    {
        return None;
    }
    let addressed_to = addressed_to.unwrap_or(SERVICE_ENDPOINT).to_string();
    let uri = format!("https://{addressed_to}{path}{query}");
    relayed(parts, body, &addressed_to, &uri)
}

/// The relayed request itself: `uri`, addressed to `addressed_to`, carrying the
/// client's own method, headers and body — minus the client's `Host` and its
/// credential and signing headers (see [`HEADERS_NOT_FORWARDED`]), which are the
/// connection's and the client's rather than the request's.
fn relayed(
    parts: ::http::request::Parts,
    body: Bytes,
    addressed_to: &str,
    uri: &str,
) -> Option<RtRequest> {
    let mut builder = ::http::Request::builder()
        .method(parts.method.clone())
        .uri(uri)
        .header(::http::header::HOST, addressed_to);
    for (name, value) in parts.headers.iter() {
        let name_text = name.as_str();
        if name == ::http::header::HOST
            || HEADERS_NOT_FORWARDED.contains(&name_text)
            || name_text.starts_with(SIGNING_HEADER_PREFIX)
        {
            continue;
        }
        builder = builder.header(name, value);
    }
    let built = builder.body(SdkBody::from(body)).ok()?;
    RtRequest::try_from(built).ok()
}

/// Whether a LIVE environment of `store` answers at the host `host` — the same
/// question the front door's claim asks of the store
/// (`crate::service::environment_plane`), asked here because the authority a
/// relayed request carries must name an environment this service HOLDS and not
/// merely a host shaped like one.
///
/// Either published host answers it: the NAME an environment carries, the host of
/// the load balancer in front of one, or the address of the instance running one —
/// the one reading of which environment answers for a host
/// ([`super::environment_answering_published_host`]).
///
/// A termination the clock has already completed is what makes a host stop being
/// answered, and it was due whether or not anybody dialled, so the owed
/// transitions are settled first — the one write this reading performs.
fn serves_the_name(
    store: &::engine::ServiceState<ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState>,
    host: &str,
) -> bool {
    let mut held = store.lock();
    held.materialize_due_transitions();
    super::environment_answering_published_host(&held, host).is_some()
}

/// One answer this socket renders itself, for a request it could not hand over at
/// all.
fn rendered(status: u16) -> ::http::Response<Full<Bytes>> {
    ::http::Response::builder()
        .status(status)
        .body(Full::new(Bytes::new()))
        .unwrap_or_else(|_| ::http::Response::new(Full::new(Bytes::new())))
}
