// SPDX-License-Identifier: CC0-1.0

//! WHICH service answers at an ADDRESS this emulator published for a resource's own data
//! plane, so an in-process client handed that address can be routed to it.
//!
//! A resource whose data plane speaks its own protocol is published on a listener the CORE
//! opened for it (`engine.listeners()`), and what the owning service reports for a client to
//! dial is that listener's `host:port`
//! ([`crate::data_plane_addressing::listener_authority`]) — an address on the machine this
//! emulator runs on. A client that resolves AWS's own hostnames can read the service off the
//! HOST of an endpoint (`s3.us-west-2.amazonaws.com` names `s3`); nobody can read it off an
//! address, and [`crate::data_plane_addressing::names_a_service`] answers `false` for every
//! one of them. So the service that OPENED the listener records it here, under the authority
//! it published, and whatever has to route a request to an address a caller was handed reads
//! it back.
//!
//! Two kinds of reader. The first is a RUNNING Lambda function's own HTTP request: a handler
//! reads a resource's endpoint out of the control plane (a collection's `collectionEndpoint`,
//! a cluster's `Endpoint`) and dials it, and the host half of that seam has to know which
//! service's credential scope to sign the in-process request with — which is exactly what
//! this records. The second is a DATA PLANE deciding whether a request addressed at such an
//! address is its OWN: a plane that reads its resource out of the request's PATH, on a host
//! that names no service, asks here first, because an address another service published for
//! one of its resources is that service's to answer whatever the path spells. That reading is
//! reached from the owning service's `Service::can_handle`, so one request still has one
//! claimant.
//!
//! Engine-scoped, like every other store two services on either side of a hand-off share:
//! the records live in the SAME shared engine as the services' own, so a listener one
//! service opened is the one another resolves, and two engines in one process share nothing.
//! An engine this emulator did not build vends no store, and then an address simply resolves
//! to nothing — the position every reader was in before a service recorded one.
//!
//! LOCK ORDER: these records are taken LAST. A publisher holds its own service's store while
//! it records an address ([`PublishedPlanes::publish`] from a create, and
//! [`PublishedPlanes::withdraw`] from the drop of the handle that kept the port open), and
//! nothing here takes any other lock, so this store is never held while another is taken.

use std::collections::BTreeMap;

/// The addresses this emulator has published for resource data planes, and which service
/// answers at each.
///
/// Held once per engine. The key is the `host:port` authority a client dials, lower-cased so
/// a client that wrote an IPv6 literal or a name in another case resolves the same record;
/// the value is what answers there ([`Answering`]).
#[derive(Debug, Default)]
pub struct PublishedDataPlanes {
    answering: BTreeMap<String, Answering>,
}

/// What answers at ONE published address.
#[derive(Debug, Clone)]
struct Answering {
    /// The SigV4 signing name of the service that opened the listener, which is the
    /// credential scope a request to it is signed with and the key this emulator's front door
    /// routes one by.
    signing_name: String,
    /// WHICH KIND of plane of that service answers there, for a signing name that covers more
    /// than one kind — a Lambda function URL and a Lambda web function endpoint are both
    /// signed as `lambda`, and a reader deciding what may front one has to tell them apart.
    /// `None` for a service whose addresses need no such distinction, which is every
    /// publisher that records the signing name alone.
    plane_kind: Option<String>,
}

/// The plane kind a LAMBDA WEB FUNCTION endpoint's address is published under: the kind of
/// `lambda` plane that is a web function endpoint, as distinct from a function URL.
///
/// Named here, beside the register, because the service that publishes such an address and the
/// services that resolve it are different crates and have to agree on one spelling. The
/// spelling is the service's own name as a host label wears it.
pub const LAMBDA_WEB_ENDPOINT_PLANE: &str = "lambda-web";

/// A handle on one engine's [`PublishedDataPlanes`].
///
/// Clone-cheap (an `Arc` inside) and `'static`, so a service can keep one beside the
/// listener handle it opened and a seam that outlives the request that built it — a running
/// function's own — can hold one too.
#[derive(Clone)]
pub struct PublishedPlanes(::engine::ServiceState<PublishedDataPlanes>);

/// Written by hand rather than derived: the state handle inside carries no `Debug`, and what
/// is diagnosable about this handle is how many addresses it holds — never a caller's
/// address list in a log line.
impl std::fmt::Debug for PublishedPlanes {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PublishedPlanes")
            .field("published", &self.0.lock().answering.len())
            .finish()
    }
}

impl PublishedPlanes {
    /// The records of the SAME shared engine the services' own stores live in, or `None` for
    /// an engine that vends none.
    #[must_use]
    pub fn of<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        (engine as &dyn ::std::any::Any)
            .downcast_ref::<::engine::InMemoryEngine>()
            .map(|engine| Self(engine.state::<PublishedDataPlanes>()))
    }

    /// Record that `signing_name`'s service answers at `authority` — the `host:port` of a
    /// listener it has just opened for one of its resources.
    ///
    /// Call it with the address the CORE reports for the listener
    /// ([`crate::data_plane_addressing::listener_authority`]), so what is recorded is the
    /// address a client dials. Recording the same authority again replaces the record, which
    /// is what a port the operating system has handed out a second time needs.
    pub fn publish(&self, authority: &str, signing_name: &str) {
        self.record(authority, signing_name, None);
    }

    /// Record that `signing_name`'s service answers at `authority` with a plane of the kind
    /// `plane_kind` — the same write [`PublishedPlanes::publish`] makes, for a service whose
    /// signing name covers more than one kind of plane (see [`Answering::plane_kind`]).
    pub fn publish_plane_kind(&self, authority: &str, signing_name: &str, plane_kind: &str) {
        self.record(authority, signing_name, Some(plane_kind));
    }

    /// The one write both publishing calls make.
    fn record(&self, authority: &str, signing_name: &str, plane_kind: Option<&str>) {
        self.0.lock().answering.insert(
            key(authority),
            Answering {
                signing_name: signing_name.to_string(),
                plane_kind: plane_kind.map(ToString::to_string),
            },
        );
    }

    /// Forget `authority`: the listener behind it is closed, so nothing answers there any
    /// more and a client dialling it must not be routed as though something did.
    pub fn withdraw(&self, authority: &str) {
        self.0.lock().answering.remove(&key(authority));
    }

    /// The signing name of the service answering at `authority`, or `None` for an address
    /// this emulator has published nothing at.
    #[must_use]
    pub fn answering_service(&self, authority: &str) -> Option<String> {
        self.0
            .lock()
            .answering
            .get(&key(authority))
            .map(|answering| answering.signing_name.clone())
    }

    /// WHICH KIND of its service's plane answers at `authority`, for an address published with
    /// one ([`PublishedPlanes::publish_plane_kind`]) — and `None` for an address published
    /// without one, or published by nothing at all, so a reader that cannot place the kind
    /// reads no kind rather than guessing at one.
    #[must_use]
    pub fn answering_plane_kind(&self, authority: &str) -> Option<String> {
        self.0
            .lock()
            .answering
            .get(&key(authority))
            .and_then(|answering| answering.plane_kind.clone())
    }

    /// Every address published on the INTERFACE `host` names, in the order the register holds
    /// them.
    ///
    /// The register is keyed by `host:port`, because one address per listener is its point, so
    /// a reader holding only a HOST — a client handed an endpoint's hostname, which is all a
    /// member carrying no port can give it — cannot ask it anything. This is that question:
    /// which addresses of this emulator stand on the interface that host names.
    ///
    /// A spelling of the LOOPBACK interface matches every other spelling of it
    /// ([`crate::data_plane_addressing::names_the_loopback_interface`], the tree's one reading
    /// of that interface), because the listener was opened on one of them and all of them name
    /// it — the same reading [`crate::dialable_data_planes::DialablePlanes::dialable`] makes of
    /// an address a client dialled. Every other host matches only itself, without regard to
    /// case (RFC 4343), so an address on another interface answers for nobody here.
    #[must_use]
    pub fn authorities_on_interface(&self, host: &str) -> Vec<String> {
        let held = self.0.lock();
        held.answering
            .keys()
            .filter(|authority| on_the_same_interface(authority, host))
            .cloned()
            .collect()
    }
}

/// Whether `authority` stands on the interface `host` names — the one reading both registers
/// answer [`PublishedPlanes::authorities_on_interface`] by.
#[must_use]
pub(crate) fn on_the_same_interface(authority: &str, host: &str) -> bool {
    use crate::data_plane_addressing::{host_only, names_the_loopback_interface};

    let held = host_only(authority).trim_matches(['[', ']'].as_slice());
    let asked = host_only(host).trim_matches(['[', ']'].as_slice());
    if names_the_loopback_interface(asked) {
        return names_the_loopback_interface(held);
    }
    held.eq_ignore_ascii_case(asked)
}

/// Whether the address a request was SENT TO is one this emulator published for the data plane
/// of a service OTHER than `own_signing_name` — which makes the request that service's to
/// answer, whatever the request's method, path or headers spell.
///
/// The reading the module docs name as the second kind of reader, written once here: a claim
/// drawn over an address of this emulator rather than over a service NAME cannot tell, from the
/// request alone, that the address belongs to another service's resource — nobody can read a
/// service off a `host:port`
/// ([`crate::data_plane_addressing::names_a_service`] answers `false` for every one of them) —
/// so it asks this register, and a claim that did not would make one request have two
/// claimants. The router keeps no claimant then and answers a routing failure in place of the
/// answer the addressed plane owed, which is the whole cost of not asking.
///
/// The service's OWN published addresses are not another's: a request sent to one of them is
/// that service's, exactly as a request to its own endpoint host is.
///
/// `parts` is what `Service::can_handle` is handed, and the address read off it is the one
/// RFC 9112 points at ([`crate::data_plane_addressing::addressed_authority_of`]), so the
/// address this resolves is the address the request was sent to rather than the host a relay's
/// own client stated. A request naming no host at all addressed nothing and is left alone.
#[must_use]
pub fn answered_by_another_service<Eng: Send + Sync + 'static>(
    engine: &Eng,
    parts: &::http::request::Parts,
    own_signing_name: &str,
) -> bool {
    let addressed = crate::data_plane_addressing::addressed_authority_of(
        parts.uri.authority().map(::http::uri::Authority::as_str),
        parts
            .headers
            .get(::http::header::HOST)
            .and_then(|value| value.to_str().ok()),
    );
    address_answers_another_service(engine, addressed, own_signing_name)
}

/// [`answered_by_another_service`] over the address a request was SENT TO, already read: the
/// same rule, for a seam holding a shape the register's `Parts` reading cannot be made over
/// (the runtime-API request the serving seams are handed).
///
/// `addressed` is that address ([`crate::data_plane_addressing::addressed_authority`]), and
/// `None` — a request naming no host at all — addressed nothing and is left alone.
#[must_use]
pub fn address_answers_another_service<Eng: Send + Sync + 'static>(
    engine: &Eng,
    addressed: Option<&str>,
    own_signing_name: &str,
) -> bool {
    let Some(addressed) = addressed else {
        return false;
    };
    PublishedPlanes::of(engine)
        .and_then(|published| published.answering_service(addressed))
        .is_some_and(|answering| answering != own_signing_name)
}

impl PublishedPlanes {
    /// Record that `signing_name`'s service answers at `authority` for as long as the answer
    /// is HELD: the record is withdrawn when it drops, so a resource whose plane has been
    /// closed leaves no address recorded as answering.
    ///
    /// The same write [`PublishedPlanes::publish`] makes, for the publisher that holds its
    /// resource's plane on a handle rather than withdrawing the address from a delete path of
    /// its own — the position a service is in when the announced address lives exactly as
    /// long as the listener handle beside it.
    #[must_use]
    pub fn announcing(&self, authority: &str, signing_name: &str) -> AnnouncedPlane {
        self.publish(authority, signing_name);
        AnnouncedPlane {
            planes: self.clone(),
            authority: authority.to_string(),
        }
    }

    /// The same held record [`PublishedPlanes::announcing`] takes, naming WHICH KIND of the
    /// service's planes answers there ([`PublishedPlanes::publish_plane_kind`]).
    #[must_use]
    pub fn announcing_plane_kind(
        &self,
        authority: &str,
        signing_name: &str,
        plane_kind: &str,
    ) -> AnnouncedPlane {
        self.publish_plane_kind(authority, signing_name, plane_kind);
        AnnouncedPlane {
            planes: self.clone(),
            authority: authority.to_string(),
        }
    }
}

/// The record of ONE announced address, held for as long as something answers there.
///
/// Dropping it withdraws the address ([`PublishedPlanes::withdraw`]), exactly as dropping a
/// listener handle closes the port, so nothing is routed to a plane that is gone.
#[derive(Debug)]
pub struct AnnouncedPlane {
    /// Where the record lives.
    planes: PublishedPlanes,
    /// The address this record announced, as it was announced.
    authority: String,
}

impl Drop for AnnouncedPlane {
    fn drop(&mut self) {
        self.planes.withdraw(&self.authority);
    }
}

/// One authority as it is keyed: as the client addressed it, lower-cased — a `host:port`,
/// where the port is part of the key because one address per listener is the point.
fn key(authority: &str) -> String {
    authority.trim().to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an address resolves to the service that PUBLISHED it, until that service
    /// withdraws it; an address nothing published resolves to nothing.
    ///
    /// The rows span what the reading generalises over: the address shapes a core listener
    /// is published at (an IPv4 literal with a port, a bracketed IPv6 one, a name), the case
    /// a client writes an address in, two listeners of two services on one engine, and the
    /// addresses that resolve to nothing (another port of the same host, a host nothing was
    /// published at).
    #[test]
    fn an_address_resolves_to_the_service_that_published_it() {
        let engine = ::engine::InMemoryEngine::new();
        let planes = PublishedPlanes::of(&engine).expect("the engine vends the records");
        let published: &[(&str, &str)] = &[
            ("127.0.0.1:37333", "aoss"),
            ("[::1]:40127", "rds"),
            ("localhost:8443", "execute-api"),
        ];
        for (authority, signing_name) in published {
            planes.publish(authority, signing_name);
        }
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("the collection's own listener", "127.0.0.1:37333", Some("aoss")),
            ("an IPv6 listener", "[::1]:40127", Some("rds")),
            ("a listener on a name", "localhost:8443", Some("execute-api")),
            ("the same address in another case", "LOCALHOST:8443", Some("execute-api")),
            ("another port of the same host", "127.0.0.1:37334", None),
            ("a host nothing was published at", "10.0.0.1:443", None),
        ];
        for (case, authority, expected) in rows {
            let answered = planes.answering_service(authority);
            assert_eq!(
                answered.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }

        // A handle built again over the same engine reads the same records, which is what
        // lets the service that published an address and the seam that resolves it be in
        // two different crates.
        let read_again = PublishedPlanes::of(&engine).expect("the engine vends the records");
        assert_eq!(
            read_again.answering_service("127.0.0.1:37333").as_deref(),
            Some("aoss"),
            "case \"a second handle on the same engine\": expected the published record"
        );

        // Withdrawn with the listener: the address resolves to nothing again.
        read_again.withdraw("127.0.0.1:37333");
        let answered = planes.answering_service("127.0.0.1:37333");
        assert_eq!(
            answered, None,
            "case \"an address whose listener is closed\": expected nothing, got {answered:?}"
        );
    }

    /// RULE: an address published with a PLANE KIND resolves to that kind as well as to its
    /// service, and an address published without one resolves to no kind at all — so a reader
    /// telling two kinds of one service's planes apart reads a kind only where one was
    /// recorded.
    ///
    /// The rows span what the reading generalises over: an address published with a kind, one
    /// published by the same service without a kind, the case a client writes an address in,
    /// an address republished from one form to the other (both directions), and an address
    /// nothing published.
    #[test]
    fn a_published_address_resolves_to_the_kind_of_plane_it_was_published_as() {
        let engine = ::engine::InMemoryEngine::new();
        let planes = PublishedPlanes::of(&engine).expect("the engine vends the records");
        planes.publish_plane_kind("endpoint-a.localhost:38001", "lambda", LAMBDA_WEB_ENDPOINT_PLANE);
        planes.publish("127.0.0.1:38002", "lambda");
        let rows: &[(&str, &str, Option<&str>, Option<&str>)] = &[
            (
                "an address published as a web function endpoint",
                "endpoint-a.localhost:38001",
                Some("lambda"),
                Some(LAMBDA_WEB_ENDPOINT_PLANE),
            ),
            (
                "the same address in another case",
                "ENDPOINT-A.LOCALHOST:38001",
                Some("lambda"),
                Some(LAMBDA_WEB_ENDPOINT_PLANE),
            ),
            (
                "an address of the same service published with no kind",
                "127.0.0.1:38002",
                Some("lambda"),
                None,
            ),
            ("an address nothing published", "127.0.0.1:38003", None, None),
        ];
        for (case, authority, service, kind) in rows {
            let answered = planes.answering_service(authority);
            assert_eq!(
                answered.as_deref(),
                *service,
                "case {case:?}: expected {service:?}, got {answered:?}"
            );
            let answered = planes.answering_plane_kind(authority);
            assert_eq!(
                answered.as_deref(),
                *kind,
                "case {case:?}: expected the plane kind {kind:?}, got {answered:?}"
            );
        }

        // Republished the other way round, in both directions: the LAST record is what answers,
        // so a port the operating system handed to another plane carries that plane's kind and
        // no leftover of the one before it.
        planes.publish("endpoint-a.localhost:38001", "lambda");
        let answered = planes.answering_plane_kind("endpoint-a.localhost:38001");
        assert_eq!(
            answered, None,
            "case \"an address republished with no kind\": expected no kind, got {answered:?}"
        );
        planes.publish_plane_kind("127.0.0.1:38002", "lambda", LAMBDA_WEB_ENDPOINT_PLANE);
        let answered = planes.answering_plane_kind("127.0.0.1:38002");
        assert_eq!(
            answered.as_deref(),
            Some(LAMBDA_WEB_ENDPOINT_PLANE),
            "case \"an address republished with a kind\": expected the kind, got {answered:?}"
        );

        // Held as an announced record, the kind lives exactly as long as the record does.
        let held = planes.announcing_plane_kind(
            "127.0.0.1:38004",
            "lambda",
            LAMBDA_WEB_ENDPOINT_PLANE,
        );
        assert_eq!(
            planes.answering_plane_kind("127.0.0.1:38004").as_deref(),
            Some(LAMBDA_WEB_ENDPOINT_PLANE),
            "case \"an announced endpoint plane\": expected the kind while the record is held"
        );
        drop(held);
        let answered = planes.answering_plane_kind("127.0.0.1:38004");
        assert_eq!(
            answered, None,
            "case \"a withdrawn endpoint plane\": expected no kind, got {answered:?}"
        );
    }

    /// An engine this emulator did not build vends no records, so an address resolves to
    /// nothing rather than taking the caller down.
    #[test]
    fn an_engine_that_vends_no_records_publishes_nothing() {
        struct Elsewhere;
        assert!(
            PublishedPlanes::of(&Elsewhere).is_none(),
            "expected no records for an engine of another kind"
        );
    }

    /// RULE: a request SENT TO an address this emulator published for another service's data
    /// plane is that service's — so a claim drawn over an address of this emulator reads
    /// `true` here and declines — while a request sent to the asking service's OWN published
    /// address, to an address nothing published, or to no address at all is not another
    /// service's.
    ///
    /// The rows span what the reading generalises over: which service published the address,
    /// the address forms a core listener is published at (an IPv4 literal with a port, a
    /// bracketed IPv6 one, a name), the case and the trailing form a client writes it in, where
    /// the request states it (the `Host` header, an absolute-form target, and both at once,
    /// where RFC 9112 points at the target), another port of a published host, and a request
    /// naming no host at all.
    #[test]
    fn a_request_sent_to_another_services_published_address_is_that_services() {
        let engine = ::engine::InMemoryEngine::new();
        let planes = PublishedPlanes::of(&engine).expect("the engine vends the records");
        planes.publish("127.0.0.1:37333", "apigateway");
        planes.publish("[::1]:40127", "rds");
        planes.publish("plane.localhost:8443", "lambda");
        planes.publish("127.0.0.1:37999", "ec2");

        // (case, the request target, the `Host` it carries, whether the address is another
        // service's as far as a claim signing as `ec2` is concerned)
        let rows: &[(&str, &str, Option<&str>, bool)] = &[
            (
                "an address another service published, named in the Host",
                "/",
                Some("127.0.0.1:37333"),
                true,
            ),
            (
                "the same address in another case",
                "/",
                Some("PLANE.LOCALHOST:8443"),
                true,
            ),
            (
                "a bracketed IPv6 listener of another service",
                "/anything",
                Some("[::1]:40127"),
                true,
            ),
            (
                "an absolute-form target naming another service's address",
                "https://127.0.0.1:37333/",
                None,
                true,
            ),
            (
                "an absolute-form target the Host disagrees with",
                "https://127.0.0.1:37333/",
                Some("127.0.0.1:9297"),
                true,
            ),
            (
                "this service's own published address",
                "/",
                Some("127.0.0.1:37999"),
                false,
            ),
            (
                "another port of a published host",
                "/",
                Some("127.0.0.1:37334"),
                false,
            ),
            ("an address nothing published", "/", Some("127.0.0.1:9297"), false),
            ("a request naming no host at all", "/", None, false),
        ];
        for (case, target, host, expected) in rows {
            let mut builder = ::http::Request::builder().method("GET").uri(*target);
            if let Some(host) = host {
                builder = builder.header(::http::header::HOST, *host);
            }
            let (parts, ()) = builder.body(()).expect("a well-formed request").into_parts();
            let answered = answered_by_another_service(&engine, &parts, "ec2");
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// RULE: an address announced on a HELD record answers for as long as that record is held,
    /// and is withdrawn when it drops — the same reading [`PublishedPlanes::publish`] makes,
    /// for a publisher whose plane lives exactly as long as a handle it keeps.
    ///
    /// The rows span what the reading generalises over: the address forms a service announces
    /// (a name a resource is published under, a `host:port`), two records held at once, and a
    /// record announced again over one that was already there.
    #[test]
    fn an_announced_address_answers_until_the_record_that_holds_it_drops() {
        let engine = ::engine::InMemoryEngine::new();
        let planes = PublishedPlanes::of(&engine).expect("the engine vends the records");
        let rows: &[(&str, &str, &str)] = &[
            (
                "a name a resource is published under",
                "d-a1b2c3d4e5.execute-api.us-west-2.localhost",
                "execute-api",
            ),
            ("a listener's own address", "127.0.0.1:41887", "rds"),
        ];
        let held: Vec<AnnouncedPlane> = rows
            .iter()
            .map(|(_case, authority, signing_name)| planes.announcing(authority, signing_name))
            .collect();
        for (case, authority, signing_name) in rows {
            let answered = planes.answering_service(authority);
            assert_eq!(
                answered.as_deref(),
                Some(*signing_name),
                "case {case:?}: expected {signing_name:?} while the record is held, got \
                 {answered:?}"
            );
        }

        // Announcing the same address again answers for it the same way, and the record that
        // replaced the first one is the one holding it.
        let (_case, authority, signing_name) = rows[0];
        let again = planes.announcing(authority, signing_name);
        assert_eq!(
            planes.answering_service(authority).as_deref(),
            Some(signing_name),
            "case \"an address announced again\": expected it to keep answering"
        );
        drop(again);
        assert_eq!(
            planes.answering_service(authority),
            None,
            "case \"an address announced again\": expected the last record to withdraw it"
        );

        drop(held);
        for (case, authority, _signing_name) in rows {
            let answered = planes.answering_service(authority);
            assert_eq!(
                answered, None,
                "case {case:?}: expected nothing to answer once the record dropped, got \
                 {answered:?}"
            );
        }
    }
}
