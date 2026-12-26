// SPDX-License-Identifier: CC0-1.0

//! WHICH service's resource answers at the ADDRESS an `AliasTarget` names.
//!
//! An alias target names the resource it routes to by the hosted zone that
//! resource lives in and its own name inside that zone, and a resource of THIS
//! emulator is published as the address a client dials: the `host:port` the
//! service that opened the listener reported, or a NAME that service announces
//! that address under, which is what a record set aliasing it carries. Nobody can
//! read a service off either of them, so the service that OPENED the listener is
//! read back from the engine-wide registers it recorded itself in — the register
//! a service that serves its own plane in process writes
//! ([`::service_common::dialable_data_planes`]) and the one a service that only
//! announces which service answers there writes
//! ([`::service_common::published_data_planes`]). Both are held in the SAME
//! shared engine this service's own store lives in, so an address a create
//! published is the address an alias is judged against, and an address whose
//! listener has closed resolves to nothing again.
//!
//! That answer is what [`super::alias_target_zones`] holds the target against:
//! the published target zones are one id per service, so an address lies within
//! the zone it was declared under exactly when the service answering there is
//! that zone's own.
//!
//! The same answer says WHICH ADDRESSES the resource an alias target names is
//! reached at, which is what a query for the alias is answered with
//! ([`crate::ops::test_dns_answer`]): a target this emulator serves a plane at
//! is an endpoint whose address is known here, and one it serves nothing at
//! carries no more than the address the caller wrote.
//!
//! A target that names a RESOURCE of another service by the name that service's
//! own control plane published — a load balancer's `DNSName` — is answered out of
//! a third register, the one the owning service records what its published names
//! stand for in ([`::service_common::published_resource_names`], read through
//! [`ServedPlanes::published_addresses`] and [`ServedPlanes::published_health`]):
//! the addresses are the ones the resource's own nodes hold, and the condition
//! that resource is in is that service's to state, so neither is copied here.
//!
//! Both registers are taken LAST by their own lock order and take no lock of
//! their own, so a reading here is safe with this service's store held — which
//! is where the answer path reads it — as well as with no store locked at all,
//! which is how the write path reads it. The register of published NAMES takes
//! the owning service's own store to answer, and that service takes nothing of
//! this one's: the order is this service, then the service that published the
//! name, then the inventory its addresses live in, and no path runs the other
//! way round.

/// The two registers, as a handle something that is NOT generic over the engine
/// holds: the answer path reads them for every alias it resolves
/// ([`crate::ops::test_dns_answer`]), and it is handed a handle rather than the
/// engine because the reading is the same for a query the checking tool
/// simulates and one a resolver asks over the wire.
///
/// Clone-cheap (each register is an `Arc` inside) and `'static`, so a component
/// that outlives the request that built it — the name servers of this service —
/// keeps one beside the store it answers out of. An engine that vends neither
/// register holds nothing, and then no address is one this emulator serves, which
/// is the position every address was in before a service published one.
#[derive(Debug, Clone, Default)]
pub struct ServedPlanes {
    /// The planes an in-process client may open a connection to.
    dialable: Option<::service_common::dialable_data_planes::DialablePlanes>,
    /// The addresses a service announced that it answers HTTP at.
    published: Option<::service_common::published_data_planes::PublishedPlanes>,
    /// The NAMES services publish for their own resources, and the addresses each one stands
    /// for: a load balancer's `DNSName` and the names beside it, answered out of the owning
    /// service's own live records ([`::service_common::published_resource_names`]). An alias
    /// target names such a resource by exactly that name, so this is where the addresses a
    /// query for the alias is answered with come from — and where the condition the resource
    /// is in is read, for an alias that evaluates its target's health.
    published_names:
        Option<::service_common::published_resource_names::PublishedResourceNameRegister>,
}

impl ServedPlanes {
    /// The registers of the SAME shared engine this service's own store lives
    /// in, so an address a create published is the address an alias is resolved
    /// against.
    #[must_use]
    pub fn of<Eng: Send + Sync + 'static>(engine: &Eng) -> Self {
        Self {
            dialable: ::service_common::dialable_data_planes::DialablePlanes::of(engine),
            published: ::service_common::published_data_planes::PublishedPlanes::of(engine),
            published_names:
                ::service_common::published_resource_names::PublishedResourceNameRegister::of(
                    engine,
                ),
        }
    }

    /// The signing name of the service answering at the address `target` names,
    /// or `None` when `target` names no address at all or names one this
    /// emulator has published nothing at.
    ///
    /// `target` is an `AliasTarget$DNSName` in presentation form, so it is read
    /// through the same reading of an address every other alias target is
    /// ([`super::dns_name_address`]), and the authority is split into host and
    /// port by the one shared reading of how a client addresses a data plane
    /// (`::service_common::data_plane_addressing`) — the port being part of what
    /// picks one listener out of the addresses this machine serves.
    #[must_use]
    pub fn served_by(&self, target: &str) -> Option<String> {
        let authority = target_authority(target)?;
        let host = ::service_common::data_plane_addressing::host_only(&authority).to_string();
        let port = ::service_common::data_plane_addressing::addressed_port(Some(&authority))
            .and_then(|port| u16::try_from(port).ok());
        if let Some(planes) = self.dialable.as_ref() {
            // A client that dialled one spelling of this machine's loopback
            // interface reaches a listener opened on another, which is the
            // register's own reading of an address: the alias is judged by the
            // same one.
            let served = match port {
                Some(port) => planes.dialable(&host, port).map(|dialed| dialed.served_by),
                None => planes.served_by(&authority),
            };
            if served.is_some() {
                return served;
            }
        }
        self.published
            .as_ref()
            .and_then(|planes| planes.answering_service(&authority))
    }

    /// Whether a data plane of THIS emulator answers at the address `target`
    /// names — which is what makes the target an endpoint whose addresses are
    /// known here, rather than an address the caller merely carried.
    #[must_use]
    pub fn serves(&self, target: &str) -> bool {
        self.served_by(target).is_some()
    }

    /// The ONE address this emulator published on the interface `host` names, and `None` where
    /// it published none there or published more than one.
    ///
    /// A resource of this emulator is published as the `host:port` a client dials, and the port
    /// is part of it: the core cannot bind the port a scheme is served on — one port serves one
    /// listener — so each plane answers at a port of its own. A client handed only the HOST of
    /// such an endpoint (a member that carries no port, a hostname read out of a published URL)
    /// therefore holds half the address, and the half it holds names a plane only where ONE
    /// stands on that interface. Where two or more do, the host names no one of them, and this
    /// answers `None` rather than picking: nothing of this emulator is the endpoint such a
    /// caller named.
    ///
    /// Both registers are asked ([`::service_common::dialable_data_planes`] and
    /// [`::service_common::published_data_planes`], each by the same reading of one interface's
    /// spellings), and an address held in both is one address.
    #[must_use]
    pub fn sole_plane_on_interface(&self, host: &str) -> Option<String> {
        let mut found: Vec<String> = self
            .dialable
            .as_ref()
            .map(|planes| planes.authorities_on_interface(host))
            .unwrap_or_default();
        found.extend(
            self.published
                .as_ref()
                .map(|planes| planes.authorities_on_interface(host))
                .unwrap_or_default(),
        );
        found.sort_unstable();
        found.dedup();
        match found.as_slice() {
            [sole] => Some(sole.clone()),
            _ => None,
        }
    }

    /// The ADDRESS the endpoint `target` names is reached at, for a target this emulator
    /// serves a plane at — and `None` for every other target, whose addresses nothing here
    /// knows.
    ///
    /// A service of this emulator publishes a resource's endpoint EITHER as the `host:port`
    /// a client dials or as a NAME it announces that address under, and such a name sits in
    /// the zone RFC 6761 reserves for the loopback interface the core binds its listeners on
    /// (`service_common::data_plane_addressing::names_the_loopback_interface`) — so the
    /// address behind the name is that interface. Read only where a plane really answers
    /// there, so a name nothing of this emulator stands behind resolves to no address at all.
    #[must_use]
    pub fn served_address(&self, target: &str) -> Option<::std::net::IpAddr> {
        if !self.serves(target) {
            return None;
        }
        if let Some(address) = super::dns_name_address(target) {
            return Some(address);
        }
        let authority = super::dns_name_text(target);
        let host = ::service_common::data_plane_addressing::host_only(&authority);
        ::service_common::data_plane_addressing::names_the_loopback_interface(host)
            .then_some(::std::net::IpAddr::V4(::std::net::Ipv4Addr::LOCALHOST))
    }

    /// The addresses the resource the NAME `target` names is reached at, as the service that
    /// published that name answers it — and EMPTY for every name no service of this emulator
    /// publishes.
    ///
    /// An `AliasTarget` names "the Amazon Web Services resource … that you want to route
    /// traffic to" by the name that resource's own control plane published, so the addresses a
    /// query for the alias is answered with are the addresses of THAT resource: the ones the
    /// owning service reports its nodes hold, read off its own live records at the instant the
    /// query is answered ([`::service_common::published_resource_names`]) rather than copied
    /// here. A resource whose nodes have moved, grown or gone is answered out of what that
    /// service holds now.
    ///
    /// The name is read in presentation form through the same label parse every other alias
    /// target is identified by, and the register compares it without its trailing dot and
    /// without regard to case.
    #[must_use]
    pub fn published_addresses(&self, target: &str) -> Vec<::std::net::IpAddr> {
        let name = super::dns_name_text(target);
        if name.is_empty() {
            return Vec::new();
        }
        self.published_names
            .as_ref()
            .map(|register| register.addresses_of(&name))
            .unwrap_or_default()
    }

    /// Whether the resource the name `target` names is SERVING right now, as the service that
    /// published that name assesses it — and `None` for a name no service of this emulator
    /// publishes, and for a resource whose condition its own service assesses nothing about.
    ///
    /// This is the health an alias record set INHERITS: "when `EvaluateTargetHealth` is `true`,
    /// an alias resource record set inherits the health of the referenced Amazon Web Services
    /// resource, such as an ELB load balancer" (`AliasTarget$EvaluateTargetHealth`), and
    /// whether that resource is healthy — "either no Amazon EC2 instances are healthy or the
    /// load balancer itself is unhealthy" — is the owning service's own fact, read off its live
    /// records the same way the addresses are ([`Self::published_addresses`]).
    #[must_use]
    pub fn published_health(&self, target: &str) -> Option<bool> {
        let name = super::dns_name_text(target);
        if name.is_empty() {
            return None;
        }
        self.published_names
            .as_ref()
            .and_then(|register| register.health_of(&name))
    }
}

/// The signing name of the service answering at the address `target` names, for
/// a caller that holds the engine itself — the write path, which resolves one
/// target per change ([`ServedPlanes::served_by`] is the reading).
#[must_use]
pub fn alias_target_served_by<Eng: Send + Sync + 'static>(
    engine: &Eng,
    target: &str,
) -> Option<String> {
    ServedPlanes::of(engine).served_by(target)
}

/// The signing name of the service whose OWN PUBLISHED NAMES cover the NAME `target` spells,
/// and `None` for a name no service of this emulator publishes a zone of.
///
/// A resource of this emulator is published either as an address a client dials — which
/// [`alias_target_served_by`] reads back — or as a NAME its owning service announces for it,
/// and the names a service publishes are that service's own to answer
/// ([`::service_common::published_resource_names`], the register the resolvers of this
/// emulator ask). A target naming one of them names a resource of THAT service, which is what
/// a target zone holding one service's resources has to be held against
/// ([`super::alias_target_zones`]).
///
/// The register is asked for the name the target spells, read through the same label parse
/// every other name in this store is identified by, and it answers for every name the
/// service's own zones cover — the published name itself and any name under it, a
/// `dualstack.` target included.
#[must_use]
pub fn alias_target_named_by<Eng: Send + Sync + 'static>(
    engine: &Eng,
    target: &str,
) -> Option<String> {
    let named = super::dns_name_text(target);
    if named.is_empty() {
        return None;
    }
    ::service_common::published_resource_names::PublishedResourceNameRegister::of(engine)?
        .answering_service(&named)
}

/// The AUTHORITY an alias target spells: the `host[:port]` its labels join to, which is what
/// the registers hold a published endpoint under.
///
/// A resource of this emulator is published either as the address a client dials or as a name
/// it announces that address under, so BOTH are looked up here — the registers decide which
/// authorities anything answers at, and a target naming a host no listener was opened for
/// simply resolves to nothing, exactly as an address none was.
///
/// The name is read in presentation form through the same label parse every
/// other name in this store is identified by, so an address written literally
/// and one written with the `:` of its port as an escape code name the same
/// address the caller submitted.
fn target_authority(target: &str) -> Option<String> {
    let authority = super::dns_name_text(target);
    (!authority.is_empty()).then_some(authority)
}
