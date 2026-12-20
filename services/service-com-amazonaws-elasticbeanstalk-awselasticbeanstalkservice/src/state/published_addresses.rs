// SPDX-License-Identifier: CC0-1.0

//! The addresses an environment PUBLISHES, and the reading of a host built from
//! one of them.
//!
//! `EnvironmentDescription$CNAME` is "the URL to the CNAME for this environment"
//! and `EndpointURL` is "for load-balanced, autoscaling environments, the URL to
//! the LoadBalancer. For single-instance environments, the IP address of the
//! instance" (`smithy_query(query="operation", operation="DescribeEnvironments")`).
//!
//! The `EndpointURL` is a bare HOST, carrying no port: the host of the load
//! balancer in front of the environment ([`load_balancer_host`]), or the address of
//! the instance running its application where it has none ([`instance_address`]) —
//! what the member is documented to name, read off the environment's own inventory
//! ([`Environment::endpoint_url`]). A client concatenates a scheme and that value
//! into a request URL, resolves it, writes it into a `Host` header or points a
//! health check at it, so an authority carrying a port of its own breaks every one
//! of those readings — the port such a client appends or assumes is the protocol's.
//!
//! The `CNAME` is the `host:port` THIS EMULATOR answers the name an environment
//! carries at ([`super::open_environment_name_address`]): one socket per name, so
//! the address alone says which name a request is for and the client states nothing
//! else; where this engine vends no listener at all it falls back to the address
//! composed over that name ([`published_cname_address`]), an address of this machine
//! either way, which the plane resolves for a request stating it.
//!
//! ONE value per thing published, minted in ONE place, because the same value is
//! reported by more than one path: what the environment holding a prefix publishes
//! and what a second launch on that prefix is refused for are two reads of one
//! reservation, and a second composition of either would hand one client two
//! strings for one thing. Beside the addresses above, the NAMES are:
//!
//! * the NAME a CNAME PREFIX forms in a Region ([`fully_qualified_cname`]): that
//!   prefix as the leading label, the Region, and Elastic Beanstalk's own zone —
//!   what `CheckDNSAvailability` reports for a FREE prefix, which is the name that
//!   prefix would reserve and not an address anything answers at yet;
//! * the name an environment CARRIES for the prefix it took
//!   ([`published_environment_cname`], [`Environment::cname`]): that same name with
//!   a label of the environment's own under the Region, which reads back as that
//!   prefix in that Region — what a launch refused for a held prefix is quoted, and
//!   what a `SwapEnvironmentCNAMEs` moves between two environments, together with
//!   the address that name is answered at, which is what a CNAME cut-over is;
//! * what ANSWERS an environment's OWN traffic, which its inventory holds and the
//!   `EndpointURL` publishes ([`Environment::endpoint_url`]): the load balancer in
//!   front of it ([`load_balancer_host`] names it in Elastic Load Balancing's own
//!   zone), or the instance running its application where it has none
//!   ([`instance_address`]). No swap moves it: the NAMES trade places and what
//!   answers behind each stays where it is.
//!
//! A client that dials one of those addresses, or states one of those names as the
//! `Host` of a request to this emulator, is served the environment it belongs to:
//! the plane reads a request by the host it states ([`published_host`]), whichever
//! socket it arrived on, and serves the paths an environment is reachable under
//! beside them
//! ([`super::environment_plane_path`], [`super::environment_own_plane_path`]), so
//! a client holding only this emulator's own authority reaches the same
//! environment there. The NAME a prefix forms is served the same way, for a client
//! that points it at this emulator itself.

use super::*;

use ::service_common::data_plane_addressing as addressing;

/// The DNS label naming the load-balancing service in the host a load balancer is
/// published under, as Amazon Web Services publishes one
/// (`<load balancer>.<region>.elb.<domain>`).
pub const LOAD_BALANCER_SEGMENT: &str = "elb";

/// WHERE this emulator answers an environment's traffic: the `host:port` the
/// environment plane is served on.
///
/// Resolved once per launching call ([`published_addressing`]), which is what OPENS
/// that socket, so the address an environment publishes is answerable from the
/// moment the launch that took it returns — and it is the leading half of every one
/// of those addresses ([`fully_qualified_cname`]).
#[derive(Debug, Clone)]
pub struct PublishedAddressing {
    /// The `host:port` the environment plane answers at
    /// ([`super::environment_plane_authority`]).
    pub plane_authority: String,
}

/// Open the socket the environment plane is served on, if this is the first call
/// that needed it, and answer where it is served
/// ([`super::environment_plane_authority`]).
pub async fn published_addressing<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
) -> PublishedAddressing {
    PublishedAddressing {
        plane_authority: environment_plane_authority(engine, ctx).await,
    }
}

impl ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState {
    /// The `host:port` this emulator answers every environment's published
    /// address at ([`super::environment_plane_authority`]), which is what the
    /// published members are composed over.
    ///
    /// The socket this plane is served on where one is open, and otherwise the
    /// address this emulator's own endpoint is reached at — the plane path is the
    /// same addressing on the front door, so a client handed that reaches the
    /// environment there too ([`Self::served_plane_authority`], recorded by the
    /// launch that needed an address).
    ///
    /// EMPTY only where this emulator answers at no address of its own at all: an
    /// engine that vends no listener, driven in process by a host that serves it on
    /// no endpoint. An environment then publishes the NAME it holds, since there is
    /// no address to hand a client.
    pub fn plane_authority(&self) -> &str {
        match &self.environment_plane {
            Some(endpoint) => endpoint.authority(),
            None => &self.served_plane_authority,
        }
    }
}

/// The ONE fully qualified CNAME the prefix `cname_prefix` names in `region`: the
/// DNS NAME that prefix forms — the prefix as the leading label, the Region, and
/// this service's own zone ([`CNAME_ZONE`]).
///
/// THE SINGLE MINT of that value. One prefix in one Region names one CNAME, so
/// every path that reports a CNAME for a prefix reports exactly what this returns:
///
/// * `CheckDNSAvailability$FullyQualifiedCNAME`, "the fully qualified CNAME to
///   reserve when `CreateEnvironment` is called with the provided prefix" — read
///   off this mint before the prefix is taken and after it is free again;
/// * the name quoted when a launch is refused for a prefix another environment
///   holds, which is read off that environment's own record
///   ([`super::stated_cname_prefix_refusal`]).
///
/// A NAME and nothing else: no scheme, no port and no path, because what a client
/// is handed for a CNAME goes into a DNS record, a certificate name, a `Host`
/// header or a health check, and the PREFIX is recovered from its leading label.
/// WHERE this emulator answers the traffic sent to it is the listener's question
/// (see the module docs), so a client that points this name at this emulator is
/// served the environment carrying it, by the host it states ([`published_host`]).
///
/// The prefix is folded into ONE DNS label ([`addressing::dns_label`]) and the
/// Region read through the same label grammar the stored names are
/// ([`published_region`]), so the value reads back as that prefix in that Region
/// ([`super::environment_address_parts`]) — the one reading the plane serves a
/// request to it by — and a caller-supplied prefix cannot add a label, a port or
/// an authority of its own choosing to it.
pub fn fully_qualified_cname(region: &str, cname_prefix: &str) -> String {
    format!(
        "{}.{}.{CNAME_ZONE}",
        addressing::dns_label(cname_prefix),
        published_region(region)
    )
}

/// The DNS zone an Elastic Beanstalk CNAME prefix forms its fully qualified NAME
/// in: `<prefix>.<region>.elasticbeanstalk.com`.
///
/// The ONE zone this service's own names sit in: the name an environment's record
/// carries for the prefix it took ([`published_environment_cname`]) leads with
/// that prefix in that zone, and a client that resolves such a name HERE is served
/// that environment ([`published_host`] reads it back). What this service REPORTS
/// for a prefix is the address it answers that name's traffic at
/// ([`fully_qualified_cname`]), since a client of this emulator resolves no name
/// in a zone Amazon Web Services serves.
pub const CNAME_ZONE: &str = "elasticbeanstalk.com";

/// The leading text of the LABEL an environment's published name carries under
/// its Region, as Elastic Beanstalk forms one: `eba-` followed by
/// [`PUBLISHED_NAME_LABEL_LENGTH`] characters
/// (`<prefix>.eba-xxxxxxxx.<region>.elasticbeanstalk.com`).
///
/// RECORDED BEHAVIOUR, not modelled: `DNSCname` is a plain string, and the label
/// an environment's name carries under the Region is the form the recorded
/// `EnvironmentDescription$CNAME` answers of this project's corpus are in.
pub const PUBLISHED_NAME_LABEL_PREFIX: &str = "eba-";

/// How many characters that label carries after [`PUBLISHED_NAME_LABEL_PREFIX`].
/// Same source.
pub const PUBLISHED_NAME_LABEL_LENGTH: usize = 8;

/// The LABEL the environment `environment_id` publishes its name under: the form
/// above, over the leading characters of that environment's own id.
///
/// Derived from the id, so the label is stable however often the name is read,
/// differs between environments, and names no value a request supplied. The id's
/// own body is lower-case alphanumerics ([`new_environment_id`]), which is what a
/// DNS label can carry; a shorter id (one no mint of this service produces) is
/// taken as far as it goes.
pub fn published_name_label(environment_id: &str) -> String {
    let body: String = addressing::dns_label(environment_id)
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .take(PUBLISHED_NAME_LABEL_LENGTH)
        .collect();
    format!("{PUBLISHED_NAME_LABEL_PREFIX}{body}")
}

/// The DNS NAME the environment `environment_id` PUBLISHES for the CNAME prefix
/// `cname_prefix` it took in `region` — what `EnvironmentDescription$CNAME`
/// carries ([`Environment::published_cname`]).
///
/// The name the prefix forms ([`fully_qualified_cname`]) with a label of the
/// environment's OWN between that prefix and the Region
/// ([`published_name_label`]): `<prefix>.eba-xxxxxxxx.<region>.<zone>`. Elastic
/// Beanstalk gives each environment's name a label of its own under the Region, so
/// the name an environment answers at is distinct from the bare name a prefix
/// reserves even where two environments take one prefix in turn.
///
/// The PREFIX is still the first label — the documented route back to it, which a
/// client recovers as the leading label and hands to `CheckDNSAvailability` or
/// `SwapEnvironmentCNAMEs` — and the Region is still the label before the zone, so
/// the name reads back as that prefix in that Region
/// ([`super::environment_address_parts`]). The prefix is folded into one DNS label
/// ([`addressing::dns_label`]), since a `.`, a `:` or a `/` in it would add a
/// label, a port or a path to the name.
///
/// A NAME and nothing else: no scheme, no port and no path. WHERE this emulator
/// answers the traffic sent to it is the listener's question (see the module docs).
pub fn published_environment_cname(
    region: &str,
    cname_prefix: &str,
    environment_id: &str,
) -> String {
    format!(
        "{}.{}.{}.{CNAME_ZONE}",
        addressing::dns_label(cname_prefix),
        published_name_label(environment_id),
        published_region(region)
    )
}

/// The DNS zone Amazon Web Services publishes a load balancer's own host under,
/// behind the load-balancing service's label: `<load balancer>.<region>.elb.<zone>`
/// ([`load_balancer_host`]).
pub const LOAD_BALANCER_ZONE: &str = "amazonaws.com";

/// The DNS name of the load balancer `load_balancer_name` of an environment in
/// `region`, as Amazon Web Services publishes one
/// (`<load balancer>.<region>.elb.<domain>`).
///
/// The form [`published_host`] reads a load balancer's host back in, so a request
/// stating one is served the environment that load balancer fronts: the load
/// balancer's own name as one DNS label ([`addressing::dns_label`]), then the
/// Region and the load-balancing service's label under `zone`.
///
/// What a LOAD-BALANCED environment PUBLISHES as its `EndpointURL`, "the URL to
/// the LoadBalancer" ([`Environment::endpoint_url`]): the host the load balancer
/// in front of it is named by, carrying no port, which a client resolves and then
/// dials. Beside it, [`published_load_balancer_address`] is the ADDRESS this
/// emulator also answers that load balancer at, for a client that resolves this
/// host to a literal of its own.
pub fn load_balancer_host(zone: &str, region: &str, load_balancer_name: &str) -> String {
    format!(
        "{}.{}.{LOAD_BALANCER_SEGMENT}.{zone}",
        addressing::dns_label(load_balancer_name),
        published_region(region)
    )
}

/// The ADDRESS this emulator also answers the load balancer `load_balancer_name`
/// of an environment in `region` at, beside the HOST that load balancer is
/// published under ([`load_balancer_host`], what the `EndpointURL` carries).
///
/// The load balancer runs in THIS PROCESS, in front of the instances this emulator
/// runs the environment's application on, so the address it answers at is an
/// address of this machine ([`emulator_loopback_address`]) and not the host
/// Elastic Load Balancing's own zone would give it ([`load_balancer_host`], which
/// nothing here is reached at).
///
/// Derived from the load balancer inside its Region, so it keeps one address
/// however often it is read, two load balancers have two, and a request stating it
/// is served the environment that load balancer fronts
/// ([`environment_at_load_balancer_address`]). No `SwapEnvironmentCNAMEs` moves
/// it: the NAMES trade places and what answers behind each stays where it is.
pub fn published_load_balancer_address(region: &str, load_balancer_name: &str) -> String {
    emulator_loopback_address(
        LOAD_BALANCER_ADDRESS_KIND,
        &format!(
            "{}/{}",
            published_region(region),
            addressing::dns_label(load_balancer_name)
        ),
    )
}

/// The IP ADDRESS of the Amazon EC2 instance `instance_id` — what a
/// single-instance environment publishes as its `EndpointURL`, "the IP address of
/// the instance" ([`Environment::endpoint_url`]).
///
/// An address of the machine THIS EMULATOR RUNS ON, because the instance whose
/// address this is runs the environment's application inside this process
/// ([`emulator_loopback_address`]).
///
/// Derived from the instance's own id, so the instance keeps one address however
/// often it is read and two instances have two — which is what lets a request
/// stating one be served the environment running it ([`published_host`],
/// [`environment_at_instance_address`]). A replacement of the instances gives each
/// new instance its own id and so its own address, exactly as a replaced instance
/// comes up on a new one.
pub fn instance_address(instance_id: &str) -> String {
    emulator_loopback_address(INSTANCE_ADDRESS_KIND, instance_id)
}

/// The ADDRESS this emulator answers the published NAME of the CNAME prefix
/// `cname_prefix` of `region` at — what `EnvironmentDescription$CNAME` carries
/// for the environment CARRYING that name ([`Environment::published_cname`]).
///
/// `CNAME` is "the URL to the CNAME for this environment": the one address a
/// client has for reaching the application an environment runs, which it dials,
/// writes into a `Host` header or probes. So the value has to name a host THIS
/// EMULATOR answers on — it answers an environment's traffic on its own machine
/// ([`emulator_loopback_address`]), and the name Elastic Beanstalk's own zone
/// gives a prefix ([`fully_qualified_cname`]) names a host of Amazon Web
/// Services's that nothing here is reached at, so a client handed one leaves this
/// emulator and reaches no environment at all.
///
/// Derived from the NAME, not from the environment: the prefix inside its Region
/// is what identifies a name ([`fully_qualified_cname`]), so one name has one
/// address however often it is read, two names have two, and a
/// `SwapEnvironmentCNAMEs` — which moves the names between two environments and
/// moves neither environment — carries this address across with the name it
/// belongs to, which is what makes a CNAME cut-over observable in the traffic. A
/// request stating it is served the environment carrying that name
/// ([`environment_serving_published_cname`]), exactly as one stating the name
/// itself is.
///
/// The prefix is folded into the one DNS label the stored names carry it as
/// ([`addressing::dns_label`]) and the Region read through the same label grammar
/// ([`published_region`]), so the name and the address this emulator answers it at
/// are about one prefix in one Region.
pub fn published_cname_address(region: &str, cname_prefix: &str) -> String {
    emulator_loopback_address(
        PUBLISHED_NAME_ADDRESS_KIND,
        &format!(
            "{}/{}",
            published_region(region),
            addressing::dns_label(cname_prefix)
        ),
    )
}

/// What an address derived below is the address OF, so that two things this
/// service publishes an address for are never handed one address: an environment's
/// own instance ([`instance_address`]), the published name of a CNAME prefix
/// ([`published_cname_address`]), and the load balancer in front of an environment
/// ([`published_load_balancer_address`]).
const INSTANCE_ADDRESS_KIND: &str = "instance";
/// See [`INSTANCE_ADDRESS_KIND`].
const PUBLISHED_NAME_ADDRESS_KIND: &str = "published-name";
/// See [`INSTANCE_ADDRESS_KIND`].
const LOAD_BALANCER_ADDRESS_KIND: &str = "load-balancer";

/// An ADDRESS of the machine THIS EMULATOR RUNS ON for the `kind` of thing `key`
/// identifies: drawn from the loopback range (`127.0.0.0/8`, the interface the
/// core binds its listeners on), never from a range Amazon Web Services or anybody
/// else answers on. No octet is zero, so the address is a host address of that
/// range and never the one a client reaches this emulator's own endpoint at.
///
/// Derived from `key`, so the thing it belongs to keeps one address however often
/// it is read and two things have two — which is what lets a request stating one
/// be served the environment it belongs to ([`published_host`], whose reading of
/// an address literal the store then resolves). `kind` separates the derivations,
/// so an instance and a published name cannot collide on one address.
fn emulator_loopback_address(kind: &str, key: &str) -> String {
    use ::sha2::{Digest as _, Sha256};

    let digest = Sha256::digest(format!("{kind}:{key}").as_bytes());
    // A host octet of the range: 1..=254, so no octet is the network's or the
    // broadcast's and none of them is zero.
    let octet = |at: usize| 1 + u32::from(digest[at]) % 254;
    format!("127.{}.{}.{}", octet(0), octet(1), octet(2))
}

/// The Region as a published name carries it: the label the Region grammar admits,
/// and this service's default Region for a value that is no Region label at all —
/// the same reading the stored names are compared by
/// ([`super::environment_serving_cname_prefix`]), so a request's Region and a
/// stored name cannot disagree about which Region the name sits in.
fn published_region(region: &str) -> &str {
    ::service_common::arn::region_label(region).unwrap_or(DEFAULT_REGION)
}

/// What a published HOST names: one of the addresses an environment publishes,
/// taken apart into the parts that identify it.
///
/// They are different questions. A NAME is answered by whichever environment
/// CARRIES it now — the point of `SwapEnvironmentCNAMEs`, where the names move and
/// the environments do not — a load balancer's host by the environment that load
/// balancer fronts, and an instance's address by the environment running that
/// instance; neither of the last two is moved by a swap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishedHost<'r> {
    /// The name the CNAME prefix `cname_prefix` forms in `region`
    /// ([`fully_qualified_cname`]).
    Name {
        region: &'r str,
        cname_prefix: &'r str,
    },
    /// The host of the load balancer `load_balancer` of an environment in `region`
    /// ([`load_balancer_host`]).
    LoadBalancer {
        region: &'r str,
        load_balancer: &'r str,
    },
    /// An ADDRESS LITERAL this emulator answers one environment's traffic at,
    /// which names neither a Region nor a service: the ADDRESS this emulator
    /// answers a published NAME at ([`published_cname_address`]), or the address of
    /// an environment's own instance ([`instance_address`]). WHICH of the two a
    /// literal is is the STORE's to say ([`environment_serving_published_cname`],
    /// [`environment_at_instance_address`]), since the value itself carries no
    /// label to read it off.
    Address { address: &'r str },
}

/// What the host `host` names, or `None` for a host that is no published address
/// of this service.
///
/// The reading of the names above, anchored at the END: the label of the SERVICE
/// the name belongs to — this service's own for a CNAME, the load-balancing
/// service's for a load balancer — with the domain the name sits in behind it
/// (which carries at least one label of its own, since a name is a name only with
/// a domain under it), the Region in front of it, and the resource the name is
/// ABOUT as the leading label: the CNAME prefix, or the load balancer.
///
/// Anchored that way because the DOMAIN a client wrote is not this service's to
/// fix: what identifies the environment is the leading labels — the resource and
/// its Region — so a client that pointed a name of its own at this emulator is
/// served the same request. At most ONE label of the NAME's own may sit between
/// those two, which is the label an environment's published name carries under the
/// Region ([`published_environment_cname`]); a host carrying more labels than that
/// between them names no published address of this service.
///
/// Any userinfo, the port and a trailing root dot are not part of the name and are
/// dropped first, and the service label is compared ignoring case, the way DNS
/// compares names.
///
/// A host that is an ADDRESS LITERAL rather than a name names an INSTANCE: the
/// address an environment publishes for its own instance is such a literal, and a
/// literal has neither a service label nor a Region to read.
pub fn published_host(host: &str) -> Option<PublishedHost<'_>> {
    let named = addressing::host_only(host).trim_end_matches('.');
    if named.parse::<::std::net::IpAddr>().is_ok() {
        return Some(PublishedHost::Address { address: named });
    }
    let labels: Vec<&str> = named.split('.').collect();
    if labels.iter().any(|label| label.is_empty()) {
        return None;
    }
    // The service's label sits two labels in — the resource and its Region — or
    // three, where the name carries the one label of its own an environment's
    // published name does; and at least one label out, the domain the name sits in.
    let (kind, region) = [2usize, 3]
        .into_iter()
        .filter(|at| at + 1 < labels.len())
        .find_map(|at| {
            let kind = labels.get(at).copied().and_then(kind_of)?;
            let region = labels.get(at - 1).copied()?;
            Some((kind, region))
        })?;
    let resource = labels.first().copied()?;
    Some(match kind {
        PublishedService::Environment => PublishedHost::Name {
            region,
            cname_prefix: resource,
        },
        PublishedService::LoadBalancer => PublishedHost::LoadBalancer {
            region,
            load_balancer: resource,
        },
    })
}

/// WHICH service a label in a published host names, and `None` for a label that
/// names neither.
fn kind_of(label: &str) -> Option<PublishedService> {
    if label.eq_ignore_ascii_case(DATA_PLANE_SEGMENT) {
        return Some(PublishedService::Environment);
    }
    label
        .eq_ignore_ascii_case(LOAD_BALANCER_SEGMENT)
        .then_some(PublishedService::LoadBalancer)
}

/// The service a published host's own label names ([`kind_of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PublishedService {
    /// This service, which assigns an environment its CNAME.
    Environment,
    /// Elastic Load Balancing, which names the load balancer in front of one.
    LoadBalancer,
}

impl Environment {
    /// Whether this environment has an ENDPOINT to publish at all — whether the
    /// `EndpointURL` below is reported for it or left out.
    ///
    /// It is PROVISIONED: the `EndpointURL` is answered by the load balancer or
    /// the instance behind the environment's name. An environment whose INITIAL
    /// deployment has not finished — the one status the model documents as
    /// "Launching: Environment is in the process of initial deployment"
    /// ([`super::STATUS_LAUNCHING`]) — has nothing provisioned to answer at yet, so
    /// it publishes none: a client reads the presence of that address as the
    /// environment having a reachable endpoint, and the answer to "where do I send
    /// traffic?" is not a value for an environment that is still coming up. Every
    /// later status (running, updating, shutting down or shut down) is past that
    /// deployment, so the address the launch provisioned is reported from then on.
    ///
    /// The NAME the environment carries ([`Self::cname`]) and the prefix it
    /// reserves are the LAUNCH's, taken the moment it is accepted — that is what
    /// makes the prefix unavailable to every later launch
    /// ([`super::environment_holding_cname_prefix`]) and what a
    /// `SwapEnvironmentCNAMEs` moves — so this decides only what is PUBLISHED,
    /// never what is held.
    pub fn publishes_an_endpoint(&self) -> bool {
        self.status != STATUS_LAUNCHING
    }

    /// `EnvironmentDescription$CNAME` — "the URL to the CNAME for this
    /// environment": WHERE the traffic for the name this environment CARRIES is
    /// answered.
    ///
    /// A client READS this value and then DIALS it — it is the one published way
    /// to an environment's application — so against this emulator it is an address
    /// of THIS MACHINE's: the `host:port` of the socket opened for the name this
    /// environment carries ([`Self::cname_authority`],
    /// [`super::open_environment_name_address`]), which a client reaches with
    /// nothing else in hand. A value in Amazon Web Services' own namespace resolves
    /// nowhere near this process, so handing one back announces an address other
    /// than the one the environment is reached on and nothing a client does with it
    /// reaches the application.
    ///
    /// The address belongs to the NAME and not to the environment: a
    /// `SwapEnvironmentCNAMEs` hands each environment the other's name and with it
    /// that name's address, so a client holding either one goes on reaching the
    /// name it dialled — served, after the swap, by the other environment's
    /// application, which is the whole point of the operation.
    ///
    /// Where this engine vends no listener at all and no socket of the name's own
    /// could be opened, the value falls back to the address this emulator answers
    /// that name at by composition ([`Self::published_cname_address`]): still an
    /// address of this machine, derived from the prefix inside its Region, which
    /// the plane resolves for a request stating it
    /// ([`environment_serving_published_cname`]).
    ///
    /// WHEN it is reported follows from whether the CALLER STATED the prefix
    /// ([`Self::cname_prefix_stated`]): "if specified, the environment attempts to
    /// use this value as the prefix for the CNAME in your Elastic Beanstalk
    /// environment URL. If not specified, the CNAME is generated automatically by
    /// appending a random alphanumeric string to the environment name"
    /// (`CreateEnvironmentMessage$CNAMEPrefix`). A launch that STATED its prefix
    /// therefore knows the CNAME it will answer at from the moment the call is
    /// accepted — taking that prefix is what makes it unavailable to every later
    /// launch — so that call's own response carries it; a launch that stated none
    /// has its name GENERATED by the provisioning, so nothing is reported for it
    /// until that initial deployment has finished
    /// ([`Self::publishes_an_endpoint`]).
    ///
    /// `None` for a record no launch resolved a name for.
    pub fn published_cname(&self) -> Option<String> {
        if !self.publishes_an_endpoint() && !self.cname_prefix_stated {
            return None;
        }
        if let Some(authority) = self.cname_authority.as_deref() {
            return Some(authority.to_string());
        }
        self.published_cname_address()
    }

    /// The ADDRESS this emulator answers the name this environment CARRIES at,
    /// composed over that name — what it publishes where no socket of its own was
    /// opened for the name ([`Self::cname_authority`]), and the one a request
    /// stating that address is resolved by
    /// ([`environment_serving_published_cname`]).
    ///
    /// Read off the name on the record, which reads back as the prefix it carries
    /// in its Region ([`super::environment_address_parts`]): that prefix in that
    /// Region is what the address belongs to ([`published_cname_address`]), so a
    /// swap of the names moves the address with them. `None` for a record no launch
    /// resolved a name for.
    pub fn published_cname_address(&self) -> Option<String> {
        let (region, cname_prefix) = environment_address_parts(&self.cname)?;
        Some(published_cname_address(region, cname_prefix))
    }

    /// `EnvironmentDescription$EndpointURL` — "for load-balanced, autoscaling
    /// environments, the URL to the LoadBalancer. For single-instance
    /// environments, the IP address of the instance".
    ///
    /// WHAT ANSWERS this environment's own traffic, named as the model splits the
    /// member and read off this environment's own stored inventory: the HOST of
    /// the load balancer in front of it ([`load_balancer_host`]) for an environment
    /// that has one, and the ADDRESS of the instance running its application
    /// ([`instance_address`]) for one that has none — so the value names a resource
    /// this service really provisioned.
    ///
    /// A bare HOST and nothing else: no scheme, no PORT and no path. A client
    /// concatenates a scheme and this value into a request URL, resolves it, writes
    /// it into a `Host` header or points a health check at it, and an authority
    /// carrying a port of its own breaks every one of those — the port such a
    /// client then appends or assumes is the protocol's, not this member's.
    ///
    /// WHERE this emulator answers the traffic sent to that host is the listener's
    /// question (see the module docs): a request stating either host — on any socket
    /// of this plane, including the one opened for this environment itself
    /// ([`Environment::endpoint_authority`], [`super::open_environment_address`]) —
    /// is served this environment ([`super::environment_behind_load_balancer`] for
    /// the load balancer, [`environment_at_instance_address`] for the instance), and
    /// a client holding only this emulator's own authority reaches it by this
    /// environment's plane path ([`super::environment_own_plane_path`]).
    ///
    /// It is the environment's OWN either way: no `SwapEnvironmentCNAMEs` moves it,
    /// because the NAMES trade places and what answers behind each stays where it
    /// is, which is what distinguishes a CNAME cut-over from a redeploy
    /// ([`super::environment_at_own_address`] serves it).
    ///
    /// `None` for an environment that holds no resources at all — one the clock has
    /// terminated ("Terminated: Environment is not running"), which has neither a
    /// load balancer nor an instance left to answer at it — and for one whose
    /// initial deployment has not finished, which has nothing answering for it
    /// yet ([`Self::publishes_an_endpoint`]).
    pub fn endpoint_url(&self) -> Option<String> {
        if !self.publishes_an_endpoint() {
            return None;
        }
        let resources = self.resources.as_ref()?;
        match resources.load_balancer.as_deref() {
            Some(load_balancer) => Some(load_balancer_host(
                LOAD_BALANCER_ZONE,
                &self.region,
                load_balancer,
            )),
            None => resources
                .instances
                .first()
                .map(|instance| instance_address(instance)),
        }
    }
}

/// The live environment in `store` whose LOAD BALANCER answers at the address
/// `address` — the one a request stating the address this emulator answers a
/// load-balanced environment's own traffic at is served by.
///
/// The environment's own address, not a name: a `SwapEnvironmentCNAMEs` moves the
/// NAMES and moves neither environment, so a load balancer goes on answering for
/// the environment it fronts — the same question
/// [`super::environment_behind_load_balancer`] answers for a request naming that
/// load balancer's published HOST, which is what the `EndpointURL` carries
/// ([`Environment::endpoint_url`]). Asked by an ADDRESS instead: the `host:port` of
/// the socket opened for the environment where there is one
/// ([`Environment::endpoint_authority`]), and the address its own stored inventory
/// mints for the load balancer ([`published_load_balancer_address`]) — so a client
/// that reached either is served the environment it belongs to. Nothing but a load
/// balancer this service provisioned answers here, and an address literal names no
/// Region, so every live environment of the store is asked.
pub fn environment_at_load_balancer_address<'store>(
    store: &'store ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
    address: &str,
) -> Option<&'store Environment> {
    store.environments.values().find(|environment| {
        !environment.is_terminated()
            && environment
                .resources
                .as_ref()
                .and_then(|resources| resources.load_balancer.as_deref())
                .is_some_and(|load_balancer| {
                    environment.endpoint_authority.as_deref() == Some(address)
                        || published_load_balancer_address(&environment.region, load_balancer)
                            == address
                })
    })
}

/// The live environment in `store` CARRYING the name this emulator answers at the
/// address `address` — the one a request stating an environment's published
/// `CNAME` is served by ([`Environment::published_cname`]).
///
/// A NAME, not an environment's own address: the address belongs to the prefix
/// inside its Region ([`published_cname_address`]), so a `SwapEnvironmentCNAMEs`
/// hands it over with the name and the environment that answers here changes with
/// it — the same question [`super::environment_serving_cname_prefix`] answers for a
/// request stating the name itself, asked by the address this emulator answers
/// that name at.
///
/// Compared against what each live environment PUBLISHES for the name it carries
/// ([`Environment::published_cname`]) — the `host:port` of the socket opened for
/// that name where there is one ([`Environment::cname_authority`]), and the address
/// composed over the name where there is not
/// ([`Environment::published_cname_address`]) — so the address a client was handed
/// is the address it is served at, whichever of the two the record publishes. Both
/// belong to the NAME, so a `SwapEnvironmentCNAMEs` carries each across with the
/// name it hands over and the environment answering here changes with it. Nothing
/// but an address this service really published answers here, and an address
/// literal names no Region, so every live environment of the store is asked.
pub fn environment_serving_published_cname<'store>(
    store: &'store ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
    address: &str,
) -> Option<&'store Environment> {
    store.environments.values().find(|environment| {
        !environment.is_terminated()
            && (environment.cname_authority.as_deref() == Some(address)
                || environment
                    .published_cname_address()
                    .is_some_and(|published| published == address))
    })
}

/// The live environment in `store` whose own instance answers at the address
/// `address` — the one a request stating an environment's published `EndpointURL`
/// is served by, where that environment has no load balancer in front of it
/// ([`instance_address`]).
///
/// The environment's own address, not a name: a `SwapEnvironmentCNAMEs` moves the
/// NAMES and moves neither environment, so an instance goes on answering for the
/// environment running it — the same question [`super::environment_behind_load_balancer`]
/// answers for a load balancer's host. Compared against the address of an instance
/// its own stored inventory holds ([`instance_address`], what such an environment
/// PUBLISHES as its `EndpointURL`) and the `host:port` of the socket opened for the
/// environment where there is one ([`Environment::endpoint_authority`]) — so the
/// address a client was handed is the address it is served at. Nothing but an
/// instance this service provisioned answers here, and an address literal names no
/// Region, so every live environment of the store is asked.
pub fn environment_at_instance_address<'store>(
    store: &'store ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
    address: &str,
) -> Option<&'store Environment> {
    store.environments.values().find(|environment| {
        !environment.is_terminated()
            && environment
                .resources
                .as_ref()
                .is_some_and(|resources| {
                    resources.load_balancer.is_none()
                        && (environment.endpoint_authority.as_deref() == Some(address)
                            || resources
                                .instances
                                .iter()
                                .any(|instance| instance_address(instance) == address))
                })
    })
}

/// The live environment in `store` that answers for the published host `host`, and
/// `None` for a host that is no published host of this service or that no live
/// environment of this store answers for.
///
/// THE ONE READING of "which environment is a request stating this host served
/// by", asked wherever that question comes up: the front door's claim and the
/// serving beside it (`crate::service::environment_plane`), and the socket an
/// environment's address is served on, which hands over only a request naming an
/// environment this service HOLDS. One reading, so the claim, the relay and the
/// answer cannot disagree about who answers where.
///
/// What the host NAMES decides it ([`environment_at_published_host`]), read off
/// the host's own labels ([`published_host`]).
pub fn environment_answering_published_host<'store>(
    store: &'store ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
    host: &str,
) -> Option<&'store Environment> {
    environment_at_published_host(store, published_host(host)?)
}

/// The live environment in `store` that answers for what a published host NAMES
/// ([`PublishedHost`]).
///
/// The three readings are three questions. A NAME is answered by whichever
/// environment CARRIES it now — the point of `SwapEnvironmentCNAMEs`, where the
/// names move and the environments do not
/// ([`super::environment_serving_cname_prefix`]); a load balancer's host by the
/// environment it fronts ([`super::environment_behind_load_balancer`]); and an
/// address LITERAL by the environment this emulator answers that address for,
/// which the store alone can say, since the value carries no label to read it off
/// — the published NAME's address first ([`environment_serving_published_cname`]),
/// because a swap moves it with the name, then the load balancer in front of an
/// environment ([`environment_at_load_balancer_address`]) and the instance running
/// one ([`environment_at_instance_address`]), neither of which a swap moves.
pub fn environment_at_published_host<'store>(
    store: &'store ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
    host: PublishedHost<'_>,
) -> Option<&'store Environment> {
    match host {
        PublishedHost::Name {
            region,
            cname_prefix,
        } => environment_serving_cname_prefix(store, region, cname_prefix),
        PublishedHost::LoadBalancer {
            region,
            load_balancer,
        } => environment_behind_load_balancer(store, region, load_balancer),
        PublishedHost::Address { address } => environment_serving_published_cname(store, address)
            .or_else(|| environment_at_load_balancer_address(store, address))
            .or_else(|| environment_at_instance_address(store, address)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the ONE value this service reports for the CNAME a prefix names in a
    /// Region is the DNS name that prefix forms — the prefix as the leading label,
    /// the Region, this service's zone — carrying no port and no path, and it reads
    /// back as that prefix in that Region.
    #[test]
    fn a_prefix_names_the_dns_name_it_forms() {
        // What the rows span is what the composition generalises over — the Region,
        // the length and case of the prefix, a Region no Region label admits, and a
        // prefix carrying the delimiters an authority or a path is written with.
        let rows: &[(&str, &str, &str)] = &[
            ("a name", "us-west-2", "published-name"),
            ("another region", "eu-central-1", "published-name"),
            (
                "a region whose name has three parts",
                "ap-southeast-2",
                "published-name",
            ),
            ("the shortest prefix", "us-west-2", "abcd"),
            ("the longest prefix", "us-west-2", &"q".repeat(63)),
            ("a mixed-case prefix", "us-west-2", "Published-NAME"),
            (
                "a region that is no region label",
                "us-west-2/../another",
                "published-name",
            ),
            (
                "a prefix carrying an authority delimiter",
                "us-west-2",
                "evil.example:8080/x",
            ),
        ];
        for (case, region, prefix) in rows {
            let published = fully_qualified_cname(region, prefix);
            let label = addressing::dns_label(prefix);
            assert_eq!(
                published,
                format!("{label}.{}.{CNAME_ZONE}", published_region(region)),
                "case {case:?}: expected the name this prefix forms in this Region, got \
                 {published:?}"
            );
            // A NAME: a client writes it into a DNS record or a `Host` header, so
            // no port and no path of this emulator's own is part of it, whatever a
            // request's values carried.
            assert!(
                !published.contains(':') && !published.contains('/'),
                "case {case:?}: a name carries no port and no path, got {published:?}"
            );
            assert_eq!(
                published.split('.').next(),
                Some(label.as_str()),
                "case {case:?}: expected the prefix as the leading label, got {published:?}"
            );
            // And it reads back as that prefix in that Region, which is the one
            // reading the plane serves a request to it by.
            assert_eq!(
                environment_address_parts(&published),
                Some((published_region(region), label.as_str())),
                "case {case:?}: expected the Region and the prefix to read back, got \
                 {published:?}"
            );
        }
    }

    /// RULE: the CNAME an environment publishes is the ADDRESS this emulator
    /// answers the name it carries at — an address of this machine, derived from
    /// the CNAME prefix it holds inside the Region it was launched in, so one name
    /// has one address and the name itself still reads back as that prefix in that
    /// Region. A launch that STATED its prefix publishes that address from the
    /// accepted call onwards; one that stated none has its name generated by the
    /// provisioning and publishes nothing until the initial deployment has
    /// finished.
    #[test]
    fn an_environment_publishes_the_address_its_name_is_answered_at() {
        // The rows span what the mint generalises over: the Region, the length and
        // case of the prefix, and a prefix carrying the delimiters a name cannot
        // hold.
        let rows: &[(&str, &str, &str)] = &[
            ("a name", "us-west-2", "published-name"),
            ("another region", "eu-central-1", "published-name"),
            (
                "a region whose name has three parts",
                "ap-southeast-2",
                "published-name",
            ),
            ("the shortest prefix", "us-west-2", "abcd"),
            ("the longest prefix", "us-west-2", &"q".repeat(63)),
            ("a mixed-case prefix", "us-west-2", "Published-NAME"),
            (
                "a prefix carrying an authority delimiter",
                "us-west-2",
                "evil.example:8080/x",
            ),
        ];
        let mut minted: Vec<(String, String)> = Vec::new();
        for (case, region, prefix) in rows {
            let bare = fully_qualified_cname(region, prefix);
            let answered_at = published_cname_address(region, prefix);
            // A launch that STATED this prefix: the address is the environment's
            // from the accepted call onwards, in every status.
            let mut stated = launched_for(region, prefix, true);
            for status in [STATUS_LAUNCHING, STATUS_READY] {
                stated.status = status.to_string();
                let published = stated.published_cname();
                assert_eq!(
                    published.as_deref(),
                    Some(answered_at.as_str()),
                    "case {case:?}: a stated prefix publishes the address its name is answered at \
                     in {status}, got {published:?}"
                );
            }
            // A launch that stated NONE has its name generated by the
            // provisioning, so nothing is published until that has finished — and
            // then it is the address the name that record carries is answered at.
            let mut generated = launched_for(region, prefix, false);
            assert_eq!(
                generated.published_cname(),
                None,
                "case {case:?}: a generated prefix publishes nothing while launching"
            );
            generated.status = STATUS_READY.to_string();
            let published = generated.published_cname().unwrap_or_else(|| {
                panic!("case {case:?}: a provisioned environment publishes an address")
            });
            assert_eq!(
                published, answered_at,
                "case {case:?}: the provisioned environment publishes the address its name is \
                 answered at, got {published:?}"
            );
            // The published value is an address of THIS MACHINE, carrying no port
            // and no path, which this service's plane reads back.
            let parsed: ::std::net::IpAddr = published.parse().unwrap_or_else(|_| {
                panic!("case {case:?}: expected an address of this machine, got {published:?}")
            });
            assert!(
                parsed.is_loopback(),
                "case {case:?}: expected an address of this machine, got {published:?}"
            );
            assert!(
                !published.contains(':') && !published.contains('/'),
                "case {case:?}: a published address carries no port and no path, got \
                 {published:?}"
            );
            assert_eq!(
                published_host(&published),
                Some(PublishedHost::Address {
                    address: published.as_str()
                }),
                "case {case:?}: expected {published:?} to read back as an address this plane \
                 serves"
            );
            // And the NAME the record carries still reads back as that prefix in
            // that Region — the identity the address belongs to, which a client
            // feeds into `CheckDNSAvailability` or `SwapEnvironmentCNAMEs`, and the
            // name this emulator serves a request stating it for.
            for (what, value) in [("the carried name", &generated.cname), ("the bare name", &bare)] {
                assert!(
                    !value.contains(':') && !value.contains('/'),
                    "case {case:?}: {what} carries no port and no path, got {value:?}"
                );
                assert_eq!(
                    environment_address_parts(value),
                    Some((
                        published_region(region),
                        addressing::dns_label(prefix).as_str()
                    )),
                    "case {case:?}: expected {what} to read back as the Region and the prefix, \
                     got {value:?}"
                );
            }
            minted.push((
                format!(
                    "{}/{}",
                    published_region(region),
                    addressing::dns_label(prefix)
                ),
                published,
            ));
        }
        // One name in one Region is one address, and two names are two: the rows
        // above differ in the prefix or the Region, and two rows naming one prefix
        // in one Region (the mixed-case one, which folds to the same label) are
        // handed that one address while every other pair is handed two.
        for (left_name, left) in &minted {
            for (right_name, right) in &minted {
                assert_eq!(
                    left == right,
                    left_name == right_name,
                    "case {left_name:?} beside {right_name:?}: one name in one Region is one \
                     address and two are two, got {left:?} beside {right:?}"
                );
            }
        }
    }

    /// One inventory the published endpoint is read off, and the socket the launch
    /// opened for the environment itself where it opened one.
    struct EndpointRow {
        case: &'static str,
        /// The load balancer in front of the environment, or `None` for one with
        /// none.
        load_balancer: Option<&'static str>,
        /// The instances running its application.
        instances: &'static [&'static str],
        /// The `host:port` of the socket this emulator answers the environment on
        /// ([`Environment::endpoint_authority`]), which the published value is NOT.
        socket: Option<&'static str>,
    }

    /// RULE: `EnvironmentDescription$EndpointURL` is the HOST of WHAT ANSWERS the
    /// environment's own traffic — "for load-balanced, autoscaling environments,
    /// the URL to the LoadBalancer. For single-instance environments, the IP
    /// address of the instance" — read off the environment's own inventory and
    /// carrying no scheme, no PORT and no path, whatever socket this emulator
    /// answers that environment on; an environment with neither provisioned
    /// publishes none.
    #[test]
    fn an_endpoint_names_what_answers_the_environments_traffic() {
        // The rows span the two halves the member is documented in, whether the
        // launch opened a socket of this environment's own, and the inventory that
        // answers at neither half: nothing provisioned at all.
        let rows: &[EndpointRow] = &[
            EndpointRow {
                case: "a load-balanced environment",
                load_balancer: Some("awseb-e-abcdef-stack-AWSEBLoadBalancer-XYZ"),
                instances: &["i-0123456789abcdef0", "i-0123456789abcdef1"],
                socket: None,
            },
            EndpointRow {
                case: "a load-balanced environment with a socket of its own",
                load_balancer: Some("awseb-e-abcdef-stack-AWSEBLoadBalancer-XYZ"),
                instances: &["i-0123456789abcdef0"],
                socket: Some("127.0.0.1:36101"),
            },
            EndpointRow {
                case: "a single-instance environment",
                load_balancer: None,
                instances: &["i-0123456789abcdef0"],
                socket: None,
            },
            EndpointRow {
                case: "a single-instance environment with a socket of its own",
                load_balancer: None,
                instances: &["i-0123456789abcdef0"],
                socket: Some("127.0.0.1:36102"),
            },
            EndpointRow {
                case: "an environment with nothing provisioned",
                load_balancer: None,
                instances: &[],
                socket: None,
            },
        ];
        for EndpointRow {
            case,
            load_balancer,
            instances,
            socket,
        } in rows
        {
            let mut environment = launched_for("us-west-2", "published-name", true);
            environment.status = STATUS_READY.to_string();
            environment.endpoint_authority = socket.map(str::to_string);
            environment.resources = Some(EnvironmentResources {
                auto_scaling_group: "awseb-e-abcdef-stack-AWSEBAutoScalingGroup".to_string(),
                launch_template_id: "lt-abcdef1234567890".to_string(),
                instances: instances.iter().map(|id| (*id).to_string()).collect(),
                triggers: Vec::new(),
                load_balancer: load_balancer.map(str::to_string),
                queues: Vec::new(),
            });
            let published = environment.endpoint_url();
            let expected = match (load_balancer, instances.first()) {
                // "The URL to the LoadBalancer": the host that load balancer is
                // published under, as Amazon Web Services names one.
                (Some(name), _) => Some(load_balancer_host(LOAD_BALANCER_ZONE, "us-west-2", name)),
                // "The IP address of the instance", which is an address of the
                // machine this emulator runs that instance on.
                (None, Some(instance)) => Some(instance_address(instance)),
                (None, None) => None,
            };
            assert_eq!(
                published, expected,
                "case {case:?}: expected the host of what answers this environment's traffic"
            );
            let Some(published) = published else {
                continue;
            };
            assert!(
                !published.contains(':')
                    && !published.contains('/')
                    && !published.contains("://"),
                "case {case:?}: an endpoint is a bare host, so it carries no scheme, no port and \
                 no path, got {published:?}"
            );
            // The socket this emulator answers the environment on is not the value:
            // a client concatenates a scheme and this host, resolves it or writes
            // it into a `Host` header, and an authority with a port breaks all
            // three.
            assert_ne!(
                Some(published.as_str()),
                *socket,
                "case {case:?}: the published endpoint is not the authority of the socket this \
                 emulator answers the environment on, got {published:?}"
            );
            match load_balancer {
                // The load balancer's host reads back as that load balancer in
                // that Region, which is how a request stating it is served this
                // environment ([`super::environment_behind_load_balancer`]).
                Some(name) => assert_eq!(
                    published_host(&published),
                    Some(PublishedHost::LoadBalancer {
                        region: "us-west-2",
                        load_balancer: &addressing::dns_label(name),
                    }),
                    "case {case:?}: expected {published:?} to read back as this load balancer"
                ),
                // And the instance's address as that address, which this store
                // resolves to the environment running it
                // ([`environment_at_instance_address`]).
                None => {
                    let parsed: ::std::net::IpAddr = published.parse().unwrap_or_else(|_| {
                        panic!("case {case:?}: expected the instance's IP address, got {published:?}")
                    });
                    assert!(
                        parsed.is_loopback(),
                        "case {case:?}: expected an address of the machine this emulator runs the \
                         instance on, got {published:?}"
                    );
                    assert_eq!(
                        published_host(&published),
                        Some(PublishedHost::Address {
                            address: published.as_str(),
                        }),
                        "case {case:?}: expected {published:?} to read back as that address"
                    );
                }
            }
            // The published host differs from the one the NAME this environment
            // carries is answered at: a swap moves the name and leaves what answers
            // behind it where it is, so the two can never be one value.
            assert_ne!(
                Some(&published),
                environment.published_cname_address().as_ref(),
                "case {case:?}: the environment's own address is not the address its name is \
                 answered at"
            );
            assert_ne!(
                Some(&published),
                environment.published_cname().as_ref(),
                "case {case:?}: the environment's own address is not the name it carries"
            );
        }
    }

    /// An environment freshly launched on the CNAME prefix `cname_prefix` in
    /// `region`, which is the record the published value is read off. `stated` is
    /// whether the launch's caller named that prefix.
    fn launched_for(region: &str, cname_prefix: &str, stated: bool) -> Environment {
        Environment::launching(EnvironmentLaunch {
            environment_id: "e-abcdef1234".to_string(),
            environment_name: "published-value".to_string(),
            sequence: 1,
            region,
            cname_prefix: cname_prefix.to_string(),
            cname_prefix_stated: stated,
            application_name: "published-value-app",
            version_label: None,
            solution_stack_name: None,
            platform_arn: None,
            template_name: None,
            description: None,
            tier: None,
            option_settings: Vec::new(),
            operations_role: None,
            tags: Vec::new(),
            environment_links: Vec::new(),
            request_id: "published-value-request",
        })
    }

    /// RULE: the address an environment publishes for its own INSTANCE is an
    /// address of the machine this emulator runs on — a host address of the
    /// loopback range — one per instance, and it reads back as that instance's
    /// address rather than as a name.
    #[test]
    fn an_instances_address_is_one_of_this_machines() {
        let instances = ["i-0123456789abcdef0", "i-00000000000000001", "i-abcdef"];
        let mut minted: Vec<String> = Vec::new();
        for instance in instances {
            let address = instance_address(instance);
            assert_eq!(
                address,
                instance_address(instance),
                "case {instance:?}: expected one address however often it is read"
            );
            let parsed: ::std::net::IpAddr = address.parse().unwrap_or_else(|_| {
                panic!("case {instance:?}: expected an IP address, got {address:?}")
            });
            assert!(
                parsed.is_loopback(),
                "case {instance:?}: expected an address of this machine, got {address:?}"
            );
            assert!(
                !address.contains(':') && !address.contains('/'),
                "case {instance:?}: an address carries no port and no path, got {address:?}"
            );
            assert_eq!(
                published_host(&address),
                Some(PublishedHost::Address {
                    address: address.as_str()
                }),
                "case {instance:?}: expected {address:?} to read back as that instance's address"
            );
            minted.push(address);
        }
        let distinct: ::std::collections::BTreeSet<&String> = minted.iter().collect();
        assert_eq!(
            distinct.len(),
            minted.len(),
            "expected one address per instance, got {minted:?}"
        );
    }

    /// RULE: the plane PATH that addresses an environment ITSELF is keyed by its
    /// `EnvironmentId`, so it is never read as the published name of a prefix —
    /// which is what keeps a request to it reaching its own environment when a
    /// swap moves the names.
    #[test]
    fn an_environments_own_address_is_keyed_by_its_id() {
        let rows: &[(&str, &str, &str)] = &[
            ("an environment of this Region", "us-west-2", "e-abcdef1234"),
            ("an environment of another Region", "eu-central-1", "e-0000000001"),
        ];
        for (case, region, environment_id) in rows {
            let own = environment_own_plane_path(region, environment_id);
            assert_eq!(
                addressed_environment_path(&own),
                Some((
                    AddressedEnvironment::OwnAddress {
                        region,
                        environment_id,
                    },
                    "/"
                )),
                "case {case:?}: expected {own:?} to address the environment itself"
            );
            assert_eq!(
                environment_address_parts(&format!("127.0.0.1:34567{own}")),
                None,
                "case {case:?}: expected an own address to name no CNAME prefix, got {own:?}"
            );
        }
    }

    /// RULE: the host of an environment's LOAD BALANCER, as Amazon Web Services
    /// publishes one, reads back as that load balancer in that Region — which is
    /// what a load-balanced environment publishes as its `EndpointURL`
    /// ([`Environment::endpoint_url`]) and how a request stating it is served the
    /// environment it fronts ([`super::environment_behind_load_balancer`]).
    #[test]
    fn a_load_balancers_host_reads_back_as_that_load_balancer() {
        // The rows span what the form generalises over: the zone the name sits in,
        // the Region, and the case and delimiters of the load balancer's own name.
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "a load balancer of this Region",
                LOAD_BALANCER_ZONE,
                "us-west-2",
                "awseb-e-abcdef-stack-AWSEBLoadBalancer-XYZ",
                "awseb-e-abcdef-stack-awsebloadbalancer-xyz",
            ),
            (
                "a load balancer of another Region",
                "emulator.test",
                "eu-central-1",
                "AWSEBLoadBalancer-Xyz",
                "awsebloadbalancer-xyz",
            ),
            (
                "a name carrying the delimiters of an authority",
                "localhost",
                "us-west-2",
                "evil.example:8080/x",
                &::service_common::data_plane_addressing::dns_label("evil.example:8080/x"),
            ),
        ];
        for (case, zone, region, load_balancer_name, label) in rows {
            let host = load_balancer_host(zone, region, load_balancer_name);
            assert!(
                host.ends_with(&format!(".{LOAD_BALANCER_SEGMENT}.{zone}")),
                "case {case:?}: expected the load-balancing service's label in {zone:?}, got \
                 {host:?}"
            );
            assert_eq!(
                published_host(&host),
                Some(PublishedHost::LoadBalancer {
                    region: published_region(region),
                    load_balancer: label,
                }),
                "case {case:?}: expected {host:?} to read back as that load balancer"
            );
        }
    }

    /// RULE: a host that is no published address of this service reads back as
    /// none — whatever it is shaped like.
    #[test]
    fn a_host_that_names_no_published_address_reads_back_as_none() {
        // The rows span the ways a host misses the form: another service's label,
        // too few labels, an empty label, and the emulator's own endpoint by name.
        let rows: &[(&str, &str)] = &[
            ("another service's name", "queue.us-west-2.sqs.localhost"),
            ("no domain under the name", "published-name.us-west-2.elasticbeanstalk"),
            ("no service label", "published-name.us-west-2"),
            ("an empty leading label", ".us-west-2.elasticbeanstalk.localhost"),
            ("the emulator's own endpoint", "localhost"),
            ("nothing at all", ""),
            // This service's own API endpoint, which is no environment's address:
            // its leading label is the service's own.
            (
                "the service's regional endpoint",
                "elasticbeanstalk.us-west-2.amazonaws.com",
            ),
            // More labels than a published name carries between its prefix and
            // its Region: an environment's name carries ONE label of its own
            // there ([`published_environment_cname`]), never two.
            (
                "a name carrying two sub-domains of its own",
                "published-name.eba-abcdef12.e-abcdef1234.us-west-2.elasticbeanstalk.com",            ),
        ];
        for (case, host) in rows {
            let read = published_host(host);
            assert!(
                read.is_none(),
                "case {case:?}: expected {host:?} to name no published address, got {read:?}"
            );
        }
    }

    /// RULE: the port a client dialled is not part of the name, and neither is a
    /// trailing root dot or the case a client wrote the service label in; and an
    /// environment's published name — which carries a label of its own between the
    /// prefix and the Region — reads back as the same prefix in the same Region as
    /// the bare name that prefix reserves.
    #[test]
    fn a_published_host_is_read_the_way_dns_compares_names() {
        let expected = PublishedHost::Name {
            region: "us-west-2",
            cname_prefix: "published-name",
        };
        for host in [
            "published-name.us-west-2.elasticbeanstalk.com",
            "published-name.us-west-2.elasticbeanstalk.com:8080",
            "published-name.us-west-2.elasticbeanstalk.com.",
            "published-name.us-west-2.ElasticBeanstalk.com",
            "published-name.us-west-2.elasticbeanstalk.localhost",
            // The name an environment PUBLISHES for that prefix, with the label
            // the environment itself is named by under the Region.
            "published-name.eba-abcdef12.us-west-2.elasticbeanstalk.com",
            "published-name.eba-abcdef12.us-west-2.elasticbeanstalk.com:8080",
        ] {
            assert_eq!(
                published_host(host),
                Some(expected),
                "case {host:?}: expected the same published name"
            );
        }
    }

    /// RULE: the name an environment PUBLISHES for the prefix it took is that
    /// prefix as its first label, the environment's own label, the Region and this
    /// service's zone — carrying no port and no path — and it reads back as that
    /// prefix in that Region, which is the reading a request to it is served by.
    #[test]
    fn a_published_environment_name_leads_with_the_prefix_it_took() {
        // The rows span what the composition generalises over: the Region, the
        // length and the case of the prefix, and a prefix carrying the delimiters
        // a name cannot hold.
        let rows: &[(&str, &str, &str, &str)] = &[
            ("a name", "us-west-2", "published-name", "e-abcdef1234"),            (
                "another region",
                "eu-central-1",
                "published-name",
                "e-0000000001",
            ),
            ("the shortest prefix", "us-west-2", "abcd", "e-abcdef1234"),
            (
                "the longest prefix",
                "us-west-2",
                &"q".repeat(63),
                "e-abcdef1234",
            ),
            (
                "a mixed-case prefix",
                "us-west-2",
                "Published-NAME",
                "e-abcdef1234",
            ),
            (
                "a prefix carrying an authority delimiter",
                "us-west-2",
                "evil.example:8080/x",
                "e-abcdef1234",
            ),
        ];
        for (case, region, prefix, environment_id) in rows {
            let published = published_environment_cname(region, prefix, environment_id);
            let label = addressing::dns_label(prefix);
            let own = published_name_label(environment_id);
            assert_eq!(
                published,
                format!("{label}.{own}.{}.{CNAME_ZONE}", published_region(region)),
                "case {case:?}: expected the prefix, this environment's label, the Region and \
                 the zone, got {published:?}"
            );
            assert!(
                own.starts_with(PUBLISHED_NAME_LABEL_PREFIX)
                    && own.len()
                        == PUBLISHED_NAME_LABEL_PREFIX.len() + PUBLISHED_NAME_LABEL_LENGTH,
                "case {case:?}: expected the label Elastic Beanstalk forms, got {own:?}"
            );
            assert!(
                !published.contains(':') && !published.contains('/'),
                "case {case:?}: a name carries no port and no path, got {published:?}"
            );
            assert_eq!(
                published.split('.').next(),
                Some(label.as_str()),
                "case {case:?}: expected the prefix as the first label, got {published:?}"
            );
            assert_eq!(
                environment_address_parts(&published),
                Some((published_region(region), label.as_str())),
                "case {case:?}: expected the Region and the prefix to read back, got \
                 {published:?}"
            );
        }
    }

    /// RULE: every value an environment PUBLISHES is one THIS STORE answers for
    /// exactly that environment — the `CNAME` for the environment carrying the
    /// name the address belongs to ([`environment_serving_published_cname`]), the
    /// `EndpointURL` for the environment whose load balancer or instance that host
    /// names ([`super::environment_behind_load_balancer`],
    /// [`environment_at_instance_address`]) — whether or not the launch opened a
    /// socket of its own for either. A store that published neither answers at
    /// neither, and so does an environment the clock has terminated.
    #[test]
    fn a_published_address_is_answered_for_the_environment_that_published_it() {
        // The rows span what the rule generalises over: which half of the
        // documented `EndpointURL` the environment's inventory puts in front of it
        // (a load balancer, or a single instance with none), and whether the
        // launch opened sockets of its own for the pair — the two forms either
        // member is published in.
        let rows: &[(&str, bool, bool)] = &[
            ("load-balanced, sockets of its own", true, true),
            ("load-balanced, no listener vended", true, false),
            ("single-instance, sockets of its own", false, true),
            ("single-instance, no listener vended", false, false),
        ];
        for (case, load_balanced, sockets) in rows {
            let mut published = publishing_store(
                "published-name",
                "e-abcdef1234",
                "i-0123456789abcdef0",
                *load_balanced,
                sockets.then_some(("127.0.0.1:34567", "127.0.0.1:34568")),
            );
            let cname = published.cname.clone();
            let endpoint = published.endpoint.clone();
            let environment_id = published.environment_id.clone();
            let (cname, endpoint) = (cname.as_str(), endpoint.as_str());
            let environment_id = environment_id.as_str();
            // The two members are about two things, so they are two values: the
            // address the NAME is answered at, and the address of what answers
            // behind the environment itself.
            assert_ne!(
                cname, endpoint,
                "case {case:?}: the address of the name and the address of what answers behind \
                 the environment are two values"
            );

            // The CNAME is answered for the environment CARRYING that name …
            let carrying = environment_serving_published_cname(&published.store, cname);
            assert_eq!(
                carrying.map(|environment| environment.environment_id.as_str()),
                Some(environment_id),
                "case {case:?}: the published CNAME {cname:?} must be answered for the \
                 environment that published it, got {carrying:?}"
            );
            // … and it is the NAME's address and not the environment's own, which
            // is what lets a swap move one and leave the other.
            for (reading, resolved) in [
                (
                    "the load balancer in front of an environment",
                    environment_at_load_balancer_address(&published.store, cname),
                ),
                (
                    "the instance running an environment",
                    environment_at_instance_address(&published.store, cname),
                ),
            ] {
                assert!(
                    resolved.is_none(),
                    "case {case:?}: the published CNAME {cname:?} is the address of the name, not \
                     of {reading}, got {resolved:?}"
                );
            }

            // The EndpointURL is answered for the environment ITSELF, read as the
            // plane reads the host a request states.
            let answering = environment_answering_host(&published.store, endpoint);
            assert_eq!(
                answering.map(|environment| environment.environment_id.as_str()),
                Some(environment_id),
                "case {case:?}: the published EndpointURL {endpoint:?} must be answered for the \
                 environment that published it, got {answering:?}"
            );
            // The other half of the member answers for nobody: an environment
            // behind a load balancer is not reached as a bare instance, and one
            // with no load balancer is not reached as a load-balanced one.
            let not_answering = match *load_balanced {
                true => environment_at_instance_address(&published.store, endpoint),
                false => environment_at_load_balancer_address(&published.store, endpoint),
            };
            assert!(
                not_answering.is_none(),
                "case {case:?}: the published EndpointURL {endpoint:?} is answered by what this \
                 environment is made of, got {not_answering:?}"
            );
            let as_a_name = environment_serving_published_cname(&published.store, endpoint);
            assert!(
                as_a_name.is_none(),
                "case {case:?}: the published EndpointURL {endpoint:?} is the environment's own \
                 address, not the address of a name, got {as_a_name:?}"
            );

            // INDEPENDENCE of the store that answers: another store, holding
            // another launch, answers at neither of these addresses — a client is
            // served the environment of the store that handed it the value.
            let other = publishing_store(
                "another-name",
                "e-0000000002",
                "i-0123456789abcdef1",
                *load_balanced,
                sockets.then_some(("127.0.0.1:45678", "127.0.0.1:45679")),
            );
            assert_answered_by_nobody(case, "another store", &other.store, cname, endpoint);

            // And an environment the clock has terminated answers at neither: it
            // reserves no name and has nothing provisioned left to reach.
            if let Some(environment) = published.store.environments.get_mut(environment_id) {
                environment.status = STATUS_TERMINATED.to_string();
            }
            assert_answered_by_nobody(
                case,
                "a terminated environment",
                &published.store,
                cname,
                endpoint,
            );
        }
    }

    /// The live environment of `store` a request stating the published host `host`
    /// is served, through the ONE reading every path asks
    /// ([`environment_answering_published_host`]).
    fn environment_answering_host<'store>(
        store: &'store ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
        host: &str,
    ) -> Option<&'store Environment> {
        environment_answering_published_host(store, host)
    }

    /// A store holding ONE launched environment, with the pair that environment
    /// publishes read off it.
    struct PublishingStore {
        store: ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
        environment_id: String,
        /// `EnvironmentDescription$CNAME` ([`Environment::published_cname`]).
        cname: String,
        /// `EnvironmentDescription$EndpointURL` ([`Environment::endpoint_url`]).
        endpoint: String,
    }

    /// The store above: one environment of [`PUBLISHING_REGION`] that finished
    /// launching on `cname_prefix` as `environment_id`, with `instance` running
    /// its application and a load balancer in front of it where `load_balanced`.
    ///
    /// `sockets` are the `host:port` of the socket opened for the NAME it carries
    /// and of the one opened for the environment ITSELF
    /// ([`super::open_environment_name_address`],
    /// [`super::open_environment_address`]), and `None` stands for an engine that
    /// vends no listener to open either on. The `CNAME` is the name's socket where
    /// there is one; the `EndpointURL` is the host of what answers the
    /// environment's traffic either way.
    fn publishing_store(
        cname_prefix: &str,
        environment_id: &str,
        instance: &str,
        load_balanced: bool,
        sockets: Option<(&str, &str)>,
    ) -> PublishingStore {
        let mut environment = launched_for(PUBLISHING_REGION, cname_prefix, true);
        environment.environment_id = environment_id.to_string();
        // The name a launch records carries a label of the environment's own
        // ([`published_environment_cname`]), so the record is the one this
        // environment would hold.
        environment.cname = published_environment_cname(PUBLISHING_REGION, cname_prefix, environment_id);
        // Past the initial deployment, which is what provisions what the
        // `EndpointURL` names ([`Environment::publishes_an_endpoint`]).
        environment.status = STATUS_READY.to_string();
        environment.resources = Some(EnvironmentResources {
            auto_scaling_group: format!("awseb-{environment_id}-stack-AWSEBAutoScalingGroup"),
            launch_template_id: "lt-abcdef1234567890".to_string(),
            instances: vec![instance.to_string()],
            triggers: Vec::new(),
            load_balancer: load_balanced
                .then(|| format!("awseb-{environment_id}-stack-AWSEBLoadBalancer")),
            queues: Vec::new(),
        });
        if let Some((cname_authority, endpoint_authority)) = sockets {
            environment.cname_authority = Some(cname_authority.to_string());
            environment.endpoint_authority = Some(endpoint_authority.to_string());
        }
        let cname = environment
            .published_cname()
            .unwrap_or_else(|| panic!("a launched environment publishes a CNAME"));
        let endpoint = environment
            .endpoint_url()
            .unwrap_or_else(|| panic!("a provisioned environment publishes an endpoint"));
        let mut store = ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::default();
        store
            .environments
            .insert(environment.environment_id.clone(), environment);
        PublishingStore {
            store,
            environment_id: environment_id.to_string(),
            cname,
            endpoint,
        }
    }

    /// The Region the launches above are made in.
    const PUBLISHING_REGION: &str = "us-west-2";

    /// Assert that `store` answers at neither `cname` nor `endpoint`, through
    /// every reading a request stating one is resolved by. `what` names the store.
    fn assert_answered_by_nobody(
        case: &str,
        what: &str,
        store: &ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
        cname: &str,
        endpoint: &str,
    ) {
        for (member, value) in [("CNAME", cname), ("EndpointURL", endpoint)] {
            for (reading, resolved) in [
                (
                    "the host it states",
                    environment_answering_host(store, value),
                ),
                (
                    "the name it names",
                    environment_serving_published_cname(store, value),
                ),
                (
                    "the load balancer in front of an environment",
                    environment_at_load_balancer_address(store, value),
                ),
                (
                    "the instance running an environment",
                    environment_at_instance_address(store, value),
                ),
            ] {
                assert!(
                    resolved.is_none(),
                    "case {case:?}: {what} answers for nobody at the published {member} \
                     {value:?}, read as {reading}, got {resolved:?}"
                );
            }
        }
    }
}
