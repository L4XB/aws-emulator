// SPDX-License-Identifier: CC0-1.0

//! The DNS names a SERVICE publishes for its own resources, as the components that RESOLVE a
//! name inside this emulator reach them.
//!
//! A control plane that hands a client a DNS NAME to reach a resource by — a load balancer's
//! `DNSName` and the per-Availability-Zone name beside it — has published a name somebody then
//! has to answer. Which names those are, and which addresses each one stands for, are the
//! OWNING service's facts and nobody else's: the resource is that service's record, and the
//! addresses are the ones its nodes hold on the interfaces Amazon EC2 created for them.
//!
//! This register is how a component that RESOLVES a name asks for them: the owning service
//! records itself when it is mounted on the engine, and whatever answers a lookup — the name
//! service of an execution environment, the resolver a program there reads its nameserver out
//! of — reads the answer out of the register at the instant the question is asked, off that
//! service's own live store. Nothing is duplicated and nothing goes stale: a resource that has
//! moved zone, grown a node or been deleted is answered out of what the service holds now.
//!
//! It is the public counterpart of [`crate::vpc_resource_names`], which answers the names a
//! service's resources carry INSIDE one VPC: a name published for a client anywhere is not
//! asked in any VPC in particular, so nothing here is keyed on one. What a service answers is
//! one of three things, which is what a resolver needs to tell apart:
//!
//! * the ADDRESSES of a name it publishes, which the resolver answers with;
//! * that the name sits under a zone of its own which publishes NOTHING under it
//!   ([`PublishedNameAnswer::Nonexistent`]) — the zonal name of a zone the resource has no node
//!   in — which is the name that does not exist a resolver answers `NXDOMAIN` for, carrying the
//!   zone's own `SOA` in the authority section (RFC 2308 §3);
//! * nothing at all (`None`), for a name no zone of that service covers, which this register
//!   decides nothing about: the resolver that asked goes on with its own reading of the name.
//!
//! Beside the addresses, a service may state whether the resource a published name names is
//! SERVING right now ([`PublishedResourceNames::published_name_health`]): a load balancer behind
//! which nothing healthy is registered still resolves to its nodes' addresses, and only the
//! owning service can say that nothing there answers. Whatever has to CHOOSE between that
//! resource and another one — a DNS record set that routes by the health of what it points at —
//! asks for that assessment; a service that states none is one nothing may be concluded from.
//!
//! Two things this register never does. It resolves nothing ITSELF — it only hands over what
//! the owning service answered — so a name no service published reaches no resolver outside
//! this process; and a name a service does publish is answered with the addresses that
//! service's own records hold, never with an address invented for it. A name the register has
//! nothing for is left to the resolver that asked, which goes on with its own reading of it.
//!
//! Engine-scoped, like every other store two services on either side of a hand-off share: the
//! records live in the SAME shared engine as the services' own, so the names one service
//! registered are the ones another resolves, and two engines in one process share nothing. An
//! engine with no service registered answers no published name anywhere, which is the position
//! every lookup was in before one existed.
//!
//! LOCK ORDER: this record is taken LAST and released before a registered service is asked. The
//! service itself takes its own store, and nothing here holds any other lock while it asks, so
//! no resolution path holds a store guard across one of these readings.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::Arc;

/// What one service answers for a published name asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishedNameAnswer {
    /// The service publishes the name, and these are the addresses it resolves to — one per
    /// node the name names, IPv4 first, as a resolver that prefers it answers.
    Addresses(Vec<IpAddr>),
    /// The name sits under a zone of that service which publishes nothing under it, which is a
    /// name established NOT to exist rather than one nobody could answer for — beside the
    /// AUTHORITY that establishes it.
    Nonexistent(ZoneAuthority),
}

/// The AUTHORITY a zone states for a name it publishes nothing under: the `SOA` record a
/// negative answer carries in its authority section, which is what a resolver reads the
/// negative-caching TTL off (RFC 2308 §3).
///
/// Stated by the service that OWNS the zone, because the authority of a zone is that service's
/// fact; whatever answers the query writes the record it states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneAuthority {
    /// The zone's own name, which is the OWNER of that `SOA` record.
    pub zone: String,
    /// The record's data, in the one form an `SOA` value is written in: "<primary name server>
    /// <responsible mailbox> <serial> <refresh> <retry> <expire> <minimum>" (RFC 1035 §3.3.13).
    pub start_of_authority: String,
    /// The time to live the record carries.
    pub ttl: i64,
}

/// The published names ONE service answers for.
///
/// Implemented over the OWNING service's own store and asked on every question, so what a name
/// stands for is read off that service's live records rather than off a copy of them.
pub trait PublishedResourceNames: Send + Sync + 'static {
    /// What this service answers for `name`, or `None` for a name no zone of its own covers —
    /// which is a name it says nothing about.
    ///
    /// `name` may be spelled with the trailing dot of a fully qualified name and in any case.
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer>;

    /// Whether the resource `name` names is one that is SERVING right now, as the service that
    /// owns it decides — `None` for a name it publishes nothing for, and for a resource whose
    /// condition it assesses nothing about.
    ///
    /// A resource whose addresses a name resolves to may be in no condition to answer at them —
    /// a load balancer behind which nothing healthy is registered — and only the owning service
    /// knows: the resource is its record, and the assessment is made over the same live store the
    /// addresses are read off. Whatever ROUTES to a published name asks this where it has to
    /// decide between that resource and another one.
    ///
    /// The default is `None`: a service whose resources are either there or not publishes no such
    /// assessment, and nothing routing by it may conclude anything from the silence.
    fn published_name_health(&self, name: &str) -> Option<bool> {
        let _ = name;
        None
    }
}

/// One engine's registered services.
#[derive(Default)]
struct RegisteredNames {
    /// The services that answer published names, by signing name — one entry per service, so
    /// mounting one again replaces its own reading and leaves the others where they are.
    answering: BTreeMap<String, Arc<dyn PublishedResourceNames>>,
}

/// Written by hand rather than derived: a registered service carries no `Debug`, and what is
/// diagnosable about this record is which services are in it.
impl std::fmt::Debug for RegisteredNames {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RegisteredNames")
            .field(
                "answering",
                &self.answering.keys().cloned().collect::<Vec<String>>(),
            )
            .finish()
    }
}

/// A handle on one engine's register of published resource names.
///
/// Clone-cheap (an `Arc` inside) and `'static`, so a seam that outlives the request that built
/// it — a running function's own — can hold one.
#[derive(Clone)]
pub struct PublishedResourceNameRegister(::engine::ServiceState<RegisteredNames>);

/// Written by hand rather than derived, for the reason [`RegisteredNames`]' own is.
impl std::fmt::Debug for PublishedResourceNameRegister {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PublishedResourceNameRegister")
            .field("services", &self.0.lock().answering.len())
            .finish()
    }
}

impl PublishedResourceNameRegister {
    /// The record of the SAME shared engine the services' own stores live in, or `None` for an
    /// engine that vends none.
    #[must_use]
    pub fn of<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        (engine as &dyn ::std::any::Any)
            .downcast_ref::<::engine::InMemoryEngine>()
            .map(|engine| Self(engine.state::<RegisteredNames>()))
    }

    /// Record `names` as what the service `signing_name` publishes on this engine, replacing
    /// whatever that service recorded: a service calls this when it is mounted, and mounting it
    /// again records the same reading over the same store.
    pub fn registering(&self, signing_name: &str, names: Arc<dyn PublishedResourceNames>) {
        self.0
            .lock()
            .answering
            .insert(signing_name.to_string(), names);
    }

    /// What the registered services answer for `name`: the answer of the FIRST of them whose own
    /// zones cover the name, and `None` where none does.
    ///
    /// The services are cloned out of the record first, so each one's own store is taken with
    /// this record's guard already released.
    #[must_use]
    pub fn answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let answering: Vec<Arc<dyn PublishedResourceNames>> =
            self.0.lock().answering.values().map(Arc::clone).collect();
        answering
            .into_iter()
            .find_map(|names| names.published_name_answer(name))
    }

    /// The addresses the registered services resolve `name` to, and EMPTY both for a name none
    /// of them publishes and for one they establish does not exist — neither resolves to an
    /// address ([`Self::answer`] is what tells the two apart).
    #[must_use]
    pub fn addresses_of(&self, name: &str) -> Vec<IpAddr> {
        match self.answer(name) {
            Some(PublishedNameAnswer::Addresses(addresses)) => addresses,
            Some(PublishedNameAnswer::Nonexistent(..)) | None => Vec::new(),
        }
    }

    /// The signing name of the service whose OWN ZONES cover `name` — the service that
    /// published it, or publishes the zone it sits in and nothing under this name — and `None`
    /// for a name no registered service covers at all.
    ///
    /// It is the question "WHOSE name is this", which is a different one from what the name
    /// resolves to ([`Self::addresses_of`]): a name a service publishes the zone of belongs to
    /// that service whether or not it has a resource answering at it, which is what a caller
    /// naming such a name as a RESOURCE of some service has to be held against.
    ///
    /// The services are cloned out of the record first, so each one's own store is taken with
    /// this record's guard already released.
    #[must_use]
    pub fn answering_service(&self, name: &str) -> Option<String> {
        let answering: Vec<(String, Arc<dyn PublishedResourceNames>)> = self
            .0
            .lock()
            .answering
            .iter()
            .map(|(signing_name, names)| (signing_name.clone(), Arc::clone(names)))
            .collect();
        answering.into_iter().find_map(|(signing_name, names)| {
            names
                .published_name_answer(name)
                .map(|_answer| signing_name)
        })
    }

    /// Whether the resource `name` names is SERVING right now, as the service that published the
    /// name assesses it ([`PublishedResourceNames::published_name_health`]) — `None` where no
    /// registered service assesses it, which is a name nothing may be concluded about.
    ///
    /// The services are cloned out of the record first, exactly as [`Self::answer`] does, so each
    /// one's own store is taken with this record's guard already released.
    #[must_use]
    pub fn health_of(&self, name: &str) -> Option<bool> {
        let answering: Vec<Arc<dyn PublishedResourceNames>> =
            self.0.lock().answering.values().map(Arc::clone).collect();
        answering
            .into_iter()
            .find_map(|names| names.published_name_health(name))
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    /// A service publishing ONE name at one address, as a test registers one: every other name
    /// under its zone does not exist, and a name outside the zone is none of its business.
    struct OneName {
        name: &'static str,
        zone: &'static str,
        address: IpAddr,
    }

    impl PublishedResourceNames for OneName {
        fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
            let asked = name.trim().trim_end_matches('.').to_ascii_lowercase();
            if asked == self.name {
                return Some(PublishedNameAnswer::Addresses(vec![self.address]));
            }
            asked
                .strip_suffix(self.zone)
                .and_then(|label| label.strip_suffix('.'))
                .map(|_label| {
                    PublishedNameAnswer::Nonexistent(ZoneAuthority {
                        zone: self.zone.to_string(),
                        start_of_authority: SOA.to_string(),
                        ttl: 60,
                    })
                })
        }
    }

    /// The `SOA` value the service above states for its zone.
    const SOA: &str = "localhost. hostmaster.elb.example. 1 7200 900 1209600 60";

    /// RULE: a published name resolves to the addresses the service that published it answers
    /// with, a name under that service's zone it publishes nothing under is established not to
    /// exist, a name no registered service covers is nobody's, and an engine with nothing
    /// registered publishes no name at all.
    ///
    /// The rows span what the reading generalises over: the published name, the spellings a
    /// resolver may be handed it in (fully qualified, in another case), another name under the
    /// same zone, a name outside it, and no name at all.
    #[test]
    fn a_published_name_resolves_to_what_its_own_service_answers() {
        let engine = ::engine::InMemoryEngine::new();
        let register =
            PublishedResourceNameRegister::of(&engine).expect("the engine vends the register");
        let address = IpAddr::V4(Ipv4Addr::new(10, 0, 3, 11));
        // Nothing is registered yet, which is where every engine starts.
        assert_eq!(
            register.answer("probe-lb-1.elb.example"),
            None,
            "case \"an engine with nothing registered\": expected no answer"
        );
        register.registering(
            "elasticloadbalancing",
            Arc::new(OneName {
                name: "probe-lb-1.elb.example",
                zone: "elb.example",
                address,
            }),
        );
        let absent = || {
            Some(PublishedNameAnswer::Nonexistent(ZoneAuthority {
                zone: "elb.example".to_string(),
                start_of_authority: SOA.to_string(),
                ttl: 60,
            }))
        };
        // (case, the name asked about, what the register answers)
        let rows: &[(&str, &str, Option<PublishedNameAnswer>)] = &[
            (
                "the published name",
                "probe-lb-1.elb.example",
                Some(PublishedNameAnswer::Addresses(vec![address])),
            ),
            (
                "the same name fully qualified",
                "probe-lb-1.elb.example.",
                Some(PublishedNameAnswer::Addresses(vec![address])),
            ),
            (
                "the same name in upper case",
                "PROBE-LB-1.ELB.EXAMPLE",
                Some(PublishedNameAnswer::Addresses(vec![address])),
            ),
            (
                "another name under the same zone",
                "probe-lb-2.elb.example",
                absent(),
            ),
            ("a name under no zone of the service", "db.example.com", None),
            ("no name at all", "", None),
        ];
        for (case, name, expected) in rows {
            let answered = register.answer(name);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
            let addresses = register.addresses_of(name);
            let resolves = matches!(expected, Some(PublishedNameAnswer::Addresses(_)));
            assert_eq!(
                !addresses.is_empty(),
                resolves,
                "case {case:?}: expected the name to resolve to an address {resolves}, got \
                 {addresses:?}"
            );
            // WHOSE name it is: every name a service's own zones cover is that service's,
            // whether or not it has a resource answering at it.
            let publisher = register.answering_service(name);
            let covered = expected.is_some().then(|| "elasticloadbalancing".to_string());
            assert_eq!(
                publisher, covered,
                "case {case:?}: expected the publisher {covered:?}, got {publisher:?}"
            );
        }

        // A handle built again over the same engine reads the same records, which is what lets
        // the service that publishes a name and the resolver that answers it sit in two
        // different crates.
        let read_again =
            PublishedResourceNameRegister::of(&engine).expect("the engine vends the register");
        assert_eq!(
            read_again.addresses_of("probe-lb-1.elb.example"),
            vec![address],
            "case \"a second handle on the same engine\": expected the published record"
        );
    }

    /// RULE: the register is engine-scoped, so what one engine's services publish is invisible
    /// to another engine in the same process.
    #[test]
    fn two_engines_in_one_process_share_no_published_name() {
        let engine = ::engine::InMemoryEngine::new();
        let elsewhere = ::engine::InMemoryEngine::new();
        PublishedResourceNameRegister::of(&engine)
            .expect("the engine vends the register")
            .registering(
                "elasticloadbalancing",
                Arc::new(OneName {
                    name: "probe-lb-1.elb.example",
                    zone: "elb.example",
                    address: IpAddr::V4(Ipv4Addr::new(10, 0, 3, 11)),
                }),
            );
        let other = PublishedResourceNameRegister::of(&elsewhere).expect("it vends one too");
        assert_eq!(
            other.answer("probe-lb-1.elb.example"),
            None,
            "case \"another engine\": expected a register of its own, holding nothing"
        );
    }

    /// An engine this emulator did not build vends no register, so a service mounted on one
    /// publishes nothing rather than taking the mount down.
    #[test]
    fn an_engine_that_vends_no_register_publishes_nothing() {
        struct Elsewhere;
        assert!(
            PublishedResourceNameRegister::of(&Elsewhere).is_none(),
            "expected no register for an engine of another kind"
        );
    }
}
