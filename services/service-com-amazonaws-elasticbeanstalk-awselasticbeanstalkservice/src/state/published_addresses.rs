// SPDX-License-Identifier: CC0-1.0

//! The addresses an environment PUBLISHES, and the reading of a host built from
//! one of them.
//!
//! `EnvironmentDescription$CNAME` is "the URL to the CNAME for this environment"
//! and `EndpointURL` is "for load-balanced, autoscaling environments, the URL to
//! the LoadBalancer. For single-instance environments, the IP address of the
//! instance" (`smithy_query(query="operation", operation="DescribeEnvironments")`).
//! Both are what a client READS and then DIALS to reach the application an
//! environment runs: following one of them is the only published way to that
//! application, so each is published as an address THIS EMULATOR ANSWERS AT — the
//! `host:port` of the socket the environment plane is served on
//! ([`super::environment_plane_endpoint`]), followed by the plane path that says
//! WHICH environment the traffic is for:
//!
//! * the CNAME is the address of the NAME the environment's CNAME PREFIX holds
//!   ([`published_environment_address`], the plane path naming the Region and that
//!   prefix — [`super::environment_plane_path`]), so a `SwapEnvironmentCNAMEs`
//!   that moves the names makes the other environment's application answer there,
//!   which is what a CNAME cut-over is;
//! * the `EndpointURL` is the ENVIRONMENT's OWN address
//!   ([`Environment::endpoint_url`], the plane path keyed by its `EnvironmentId` —
//!   [`super::environment_own_plane_path`]), which no swap moves: each
//!   environment's own address goes on reaching its own application.
//!
//! The NAME a CNAME prefix forms in Elastic Beanstalk's own zone
//! ([`environment_cname`]) is a different question from the address its traffic is
//! answered at. It is what this service RESERVES for a prefix and REPORTS as
//! reserved ([`fully_qualified_cname`],
//! `CheckDNSAvailability$FullyQualifiedCNAME`), what each environment HOLDS
//! ([`Environment::cname`]) and what a refusal of a prefix in use names; and the
//! plane also serves a request that STATES such a name as its `Host`, for a client
//! that resolved one to this emulator itself ([`published_host`] — the name a
//! CNAME prefix carries, the host of a load balancer, or an instance's own
//! address). What it is NOT is an address a client of this emulator can reach:
//! nothing on the machine this emulator runs on resolves that name, so publishing
//! it in the member a client dials hands that client an address that reaches
//! nothing, and the deployed application cannot be exercised at all.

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
/// of those addresses ([`published_environment_address`]).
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

/// The ADDRESS this emulator answers the traffic of the CNAME prefix
/// `cname_prefix` in `region` at: the `host:port` the environment plane is served
/// on, then the plane path that names the Region and that prefix
/// ([`super::environment_plane_path`]).
///
/// What an environment PUBLISHES as its `CNAME` ([`Environment::published_cname`]):
/// an address a client can dial, which is the only kind of value a client of this
/// emulator can be handed for the name an environment answers at (see the module
/// docs). The prefix is folded into ONE path segment
/// ([`addressing::dns_label`]) and the Region through the same label grammar the
/// stored names are read by ([`published_region`]), so the address reads back as
/// that prefix in that Region ([`super::environment_address_parts`]) — the one
/// reading the plane serves a request to it by — and a caller-supplied prefix
/// cannot add a segment, a port or an authority of its own choosing to it.
pub fn published_environment_address(
    plane_authority: &str,
    region: &str,
    cname_prefix: &str,
) -> String {
    format!(
        "{plane_authority}{}",
        environment_plane_path(
            published_region(region),
            &addressing::dns_label(cname_prefix)
        )
    )
}

/// The DNS zone an Elastic Beanstalk CNAME prefix forms its fully qualified NAME
/// in: `<prefix>.<region>.elasticbeanstalk.com`.
///
/// The ONE zone this service's own names sit in: the name
/// `CheckDNSAvailability` reports a prefix would reserve
/// ([`fully_qualified_cname`]) and the name the environment that took that prefix
/// publishes ([`environment_cname`]) are both in it, so a client that read the
/// first and then the second is not told the prefix reserves a name in one zone
/// and published in another.
pub const CNAME_ZONE: &str = "elasticbeanstalk.com";

/// The label an environment's own generated sub-domain carries, ahead of the
/// server-assigned body that distinguishes it: `eba-<body>`, the sub-domain
/// Elastic Beanstalk publishes an environment's CNAME under, between its CNAME
/// prefix and its Region ([`environment_cname`]).
pub const ENVIRONMENT_SUB_DOMAIN_PREFIX: &str = "eba-";

/// How many characters the body of that sub-domain label carries.
pub const ENVIRONMENT_SUB_DOMAIN_BODY_LENGTH: usize = 8;

/// The SUB-DOMAIN label the environments of this account publish their CNAMEs
/// under in `region`: `eba-<body>`, one label of the name
/// ([`environment_cname`]).
///
/// Server-assigned and OPAQUE — nothing of the request is in it and nothing may
/// authenticate on it — and the ACCOUNT's in its Region rather than one
/// environment's: every environment an account launches in a Region publishes its
/// name under the one sub-domain that account holds there, so two environments of
/// one account differ in their CNAME PREFIX and in nothing else, and the same
/// prefix in two Regions forms two names.
///
/// Derived from the account and the Region, so the label is the same on every read
/// and for every environment of that pair, and mixed from the digest the workspace
/// mints a server-assigned id with (`::service_common::minted_base36`), lower-cased
/// because a DNS name is written in lower case.
pub fn environment_sub_domain(region: &str) -> String {
    format!(
        "{ENVIRONMENT_SUB_DOMAIN_PREFIX}{}",
        ::service_common::minted_base36(
            &format!(
                "{}:{}",
                ::engine::emulator_account_id(),
                published_region(region)
            ),
            ENVIRONMENT_SUB_DOMAIN_BODY_LENGTH
        )
        .to_ascii_lowercase()
    )
}

/// The fully qualified DNS NAME the CNAME prefix `cname_prefix` forms in `region` —
/// what `CheckDNSAvailability$FullyQualifiedCNAME` reports, "the fully qualified
/// CNAME to reserve when CreateEnvironment is called with the provided prefix".
///
/// The name the environment that reserves that prefix PUBLISHES, which is what the
/// member is about: a caller reads `Available` beside it, creates an environment
/// under that prefix and then finds that environment reporting this very name as
/// its `CNAME`. So it is [`environment_cname`] over this account's sub-domain in
/// that Region and NOT a second composition of the name — the two reads of one
/// prefix cannot contradict each other about the name it carries, whichever of
/// them a client asks first, and a client that recovers a prefix from a published
/// name and asks about it is told about the name it already holds.
///
/// The same prefix in two Regions is two names, which is why the Region is part of
/// the name and `CheckDNSAvailability` reports on the two separately.
pub fn fully_qualified_cname(region: &str, cname_prefix: &str) -> String {
    environment_cname(region, cname_prefix, &environment_sub_domain(region))
}

/// The NAME an ENVIRONMENT publishes as its `CNAME`, "the URL to the CNAME for
/// this environment": the CNAME PREFIX it holds, the sub-domain its account
/// publishes in that Region ([`environment_sub_domain`]), its Region, and the zone
/// this service's names sit in ([`CNAME_ZONE`]) —
/// `<prefix>.<sub-domain>.<region>.<zone>`.
///
/// A fully qualified DNS name and nothing else: no scheme, no port and no path,
/// because a name is what a client RESOLVES, writes into a DNS record or a
/// certificate, and states as a request's `Host` — none of which a port or a path
/// can appear in. WHERE this emulator answers the traffic sent to it is the
/// socket the plane is served on, which is not part of the name (see the module
/// docs).
///
/// The PREFIX is the first label, which is the documented route back to it: a
/// client splits the first dot-label off the published name and hands it to
/// `CheckDNSAvailability`, and the name reads back as that prefix in that Region
/// ([`super::environment_address_parts`],
/// [`super::environment_serving_cname_prefix`]). It is folded into one DNS label
/// ([`addressing::dns_label`]) first, since a `.`, a `:` or a `/` in it would add
/// a label, a port or a path to the name — a caller-supplied prefix, or an
/// `EnvironmentName` the generated prefix is derived from, cannot make the
/// published name name a host of the caller's choosing. DNS compares labels
/// case-insensitively and this store does too, so the folded label still names the
/// prefix the environment holds and `CheckDNSAvailability` still reports it taken.
///
/// A `SwapEnvironmentCNAMEs` exchanges these whole names between two
/// environments: what moves is the name, and a request to it is served by the
/// environment carrying that name now.
pub fn environment_cname(region: &str, cname_prefix: &str, sub_domain: &str) -> String {
    format!(
        "{}.{sub_domain}.{}.{CNAME_ZONE}",
        addressing::dns_label(cname_prefix),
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
/// What a load-balanced environment publishes as its `EndpointURL` — "the URL to
/// the LoadBalancer" ([`Environment::endpoint_url`]) — and the form
/// [`published_host`] reads a load balancer's host back in, so a request stating
/// one is served the environment that load balancer fronts: the load balancer's
/// own name as one DNS label ([`addressing::dns_label`]), then the Region and the
/// load-balancing service's label under `zone`.
pub fn load_balancer_host(zone: &str, region: &str, load_balancer_name: &str) -> String {
    format!(
        "{}.{}.{LOAD_BALANCER_SEGMENT}.{zone}",
        addressing::dns_label(load_balancer_name),
        published_region(region)
    )
}

/// The IP ADDRESS of the Amazon EC2 instance `instance_id` — what a
/// single-instance environment publishes as its `EndpointURL`, "the IP address of
/// the instance" ([`Environment::endpoint_url`]).
///
/// An address of the machine THIS EMULATOR RUNS ON, because the instance whose
/// address this is runs the environment's application inside this process: it is
/// drawn from the loopback range (`127.0.0.0/8`, the interface the core binds its
/// listeners on), never from a range Amazon Web Services or anybody else answers
/// on. No octet is zero, so the address is a host address of that range and never
/// the one a client reaches this emulator's own endpoint at.
///
/// Derived from the instance's own id, so the instance keeps one address however
/// often it is read and two instances have two — which is what lets a request
/// stating one be served the environment running it ([`published_host`],
/// [`environment_at_instance_address`]). A replacement of the instances gives each
/// new instance its own id and so its own address, exactly as a replaced instance
/// comes up on a new one.
pub fn instance_address(instance_id: &str) -> String {
    use ::sha2::{Digest as _, Sha256};

    let digest = Sha256::digest(instance_id.as_bytes());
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
    /// ([`fully_qualified_cname`], [`environment_cname`]).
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
    /// The ADDRESS of an environment's own instance ([`instance_address`]), which
    /// is an address literal and so names neither a Region nor a service.
    Instance { address: &'r str },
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
/// Anchored that way because an environment's own `CNAME` carries one label the
/// name that prefix reserves does not — the sub-domain its account publishes in
/// that Region ([`environment_cname`]) — and both names name the same prefix in
/// the same Region, so both read back the same and the plane serves either.
/// Nothing else may sit between the two: a host carrying more labels than that
/// names no published address of this service.
///
/// Any userinfo, the port and a trailing root dot are not part of the name and are
/// dropped first, and the service label is compared ignoring case, the way DNS
/// compares names. The DOMAIN behind that label is not compared at all: what
/// identifies the environment is the leading labels, so a client that pointed a
/// name of its own at this emulator is served the same request.
///
/// A host that is an ADDRESS LITERAL rather than a name names an INSTANCE: the
/// address an environment publishes for its own instance is such a literal, and a
/// literal has neither a service label nor a Region to read.
pub fn published_host(host: &str) -> Option<PublishedHost<'_>> {
    let named = addressing::host_only(host).trim_end_matches('.');
    if named.parse::<::std::net::IpAddr>().is_ok() {
        return Some(PublishedHost::Instance { address: named });
    }
    let labels: Vec<&str> = named.split('.').collect();
    if labels.iter().any(|label| label.is_empty()) {
        return None;
    }
    // The service's label sits at least two labels in (the resource and its
    // Region) and at least one label out (the domain), and the environment's own
    // sub-domain is the ONE optional label between the resource and the Region.
    let (kind, region) = [3usize, 2]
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
    /// `EnvironmentDescription$CNAME` — "the URL to the CNAME for this
    /// environment": the address this emulator answers the NAME this environment
    /// holds at ([`published_environment_address`]).
    ///
    /// The name itself is what the environment HOLDS ([`Self::cname`], minted by
    /// the launch that took its prefix and moved by a `SwapEnvironmentCNAMEs`), and
    /// the ADDRESS is published for it, because a client reads this member and
    /// DIALS it: the prefix the name carries, in its Region, is what the address
    /// names, so the address moves with the name a swap moved and a request to it
    /// is served by whichever environment carries that prefix now.
    ///
    /// `plane_authority` is where this emulator answers that traffic
    /// ([`ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::plane_authority`]).
    /// An emulator serving the plane on no socket at all publishes the NAME, since
    /// it has no address of its own to hand out; so does a record whose held name
    /// reads back as no prefix of this service. `None` only for a record no launch
    /// resolved a name for.
    pub fn published_cname(&self, plane_authority: &str) -> Option<String> {
        if self.cname.is_empty() {
            return None;
        }
        if plane_authority.is_empty() {
            return Some(self.cname.clone());
        }
        match environment_address_parts(&self.cname) {
            Some((region, cname_prefix)) => Some(published_environment_address(
                plane_authority,
                region,
                cname_prefix,
            )),
            None => Some(self.cname.clone()),
        }
    }

    /// `EnvironmentDescription$EndpointURL` — "for load-balanced, autoscaling
    /// environments, the URL to the LoadBalancer. For single-instance
    /// environments, the IP address of the instance".
    ///
    /// The address of WHAT ANSWERS this environment's traffic, which is this
    /// emulator: the `host:port` the plane is served on, then the plane path keyed
    /// by this environment's own `EnvironmentId`
    /// ([`super::environment_own_plane_path`]). A client reads this member and
    /// dials it, so what it carries is an address that reaches the application —
    /// the load balancer in front of an environment and the instance running one
    /// are this emulator's own process either way, and the host Amazon Web Services
    /// would name for them ([`load_balancer_host`], [`instance_address`]) resolves
    /// nowhere near it.
    ///
    /// The environment's OWN address, so no `SwapEnvironmentCNAMEs` moves it: the
    /// NAMES trade places and what answers behind each stays where it is, which is
    /// what distinguishes a CNAME cut-over from a redeploy. `None` for an
    /// environment that holds no resources at all — one the clock has terminated
    /// ("Terminated: Environment is not running"), which has neither a load
    /// balancer nor an instance left to answer at it.
    ///
    /// An emulator serving the plane on no socket at all ([`Self::published_cname`]
    /// states that case) publishes what the inventory the environment is made of
    /// names instead ([`EnvironmentResources`], which
    /// `DescribeEnvironmentResources` reports): the host of its load balancer where
    /// it has one — which follows the tier and the `EnvironmentType` option it was
    /// launched or reconfigured with — and otherwise the address of the instance
    /// running its application, exactly the two cases the member documents.
    pub fn endpoint_url(&self, plane_authority: &str) -> Option<String> {
        let resources = self.resources.as_ref()?;
        if !plane_authority.is_empty() {
            return Some(format!(
                "{plane_authority}{}",
                environment_own_plane_path(
                    published_region(&self.region),
                    &self.environment_id
                )
            ));
        }
        if let Some(load_balancer) = resources.load_balancer.as_deref() {
            return Some(load_balancer_host(
                LOAD_BALANCER_ZONE,
                &self.region,
                load_balancer,
            ));
        }
        resources.instances.first().map(|instance| instance_address(instance))
    }
}

/// The live environment in `store` whose own instance answers at the address
/// `address` — the one a request stating an environment's published `EndpointURL`
/// is served by, where that environment has no load balancer in front of it
/// ([`instance_address`]).
///
/// The environment's own address, not a name: a `SwapEnvironmentCNAMEs` moves the
/// NAMES and moves neither environment, so an instance goes on answering for the
/// environment running it — the same question [`super::environment_behind_load_balancer`]
/// answers for a load balancer's host. Compared against the address the
/// environment's own stored inventory mints, so nothing but an instance this
/// service provisioned answers here, and an address literal names no Region, so
/// every live environment of the store is asked.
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
                        && resources
                            .instances
                            .iter()
                            .any(|instance| instance_address(instance) == address)
                })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the value an environment PUBLISHES for a client to reach the name its
    /// CNAME prefix holds is the address this emulator answers that traffic at —
    /// the `host:port` the plane is served on, then the plane path naming the
    /// Region and that prefix — and it reads back as that prefix in that Region.
    #[test]
    fn a_published_address_is_the_one_this_emulator_answers_at() {
        // One authority stands for the socket the core assigned: what the rows
        // span is what the composition generalises over — the Region, the length
        // and case of the prefix, a Region no Region label admits, and a prefix
        // carrying the delimiters an authority or a path is written with.
        let authority = "127.0.0.1:34567";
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
            let published = published_environment_address(authority, region, prefix);
            let label = addressing::dns_label(prefix);
            assert_eq!(
                published,
                format!(
                    "{authority}{}",
                    environment_plane_path(published_region(region), &label)
                ),
                "case {case:?}: expected the socket's own address and the plane path of this \
                 prefix in this Region, got {published:?}"
            );
            // The address a client dials is this emulator's own: the authority it
            // names is the one the plane answers on, whatever a request's values
            // carried — a prefix cannot move the port or the host.
            assert!(
                published.starts_with(&format!("{authority}/")),
                "case {case:?}: expected the address this emulator answers on, got {published:?}"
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

    /// RULE: the name a CNAME prefix RESERVES — what `CheckDNSAvailability`
    /// reports and the environment that takes the prefix then holds — is a fully
    /// qualified DNS name: the prefix, its account's generated sub-domain, its
    /// Region and the zone this service's names sit in, carrying no scheme, no
    /// port and no path, and it reads back as that prefix in that Region.
    #[test]
    fn a_reserved_cname_is_the_dns_name_the_prefix_forms() {
        // The rows span what the minting generalises over: the Region, the length
        // and case of the prefix, a Region no Region label admits, and a prefix
        // carrying the delimiters a name cannot hold.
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
            // A prefix carrying the delimiters that would add a label, a port or
            // a path to the name this value IS.
            (
                "a prefix carrying an authority delimiter",
                "us-west-2",
                "evil.example:8080/x",
            ),
        ];
        for (case, region, prefix) in rows {
            // The name the prefix forms in Elastic Beanstalk's own zone, which the
            // service REPORTS a prefix would reserve.
            let reported = fully_qualified_cname(region, prefix);
            assert!(
                reported.ends_with(&format!(".{CNAME_ZONE}")),
                "case {case:?}: expected the reported name in the service's own zone, got \
                 {reported:?}"
            );
            // And the name the ENVIRONMENT taking that prefix publishes, which
            // carries the sub-domain its account publishes in that Region between
            // the prefix and the Region: the SAME name, so the two reads of one
            // prefix cannot contradict each other.
            let sub_domain = environment_sub_domain(region);
            let cname = environment_cname(region, prefix, &sub_domain);
            let label = addressing::dns_label(prefix);
            assert_eq!(
                reported, cname,
                "case {case:?}: expected the reported name to be the one the environment taking \
                 the prefix publishes, got {reported:?} and {cname:?}"
            );
            assert_eq!(
                cname,
                format!(
                    "{label}.{sub_domain}.{}.{CNAME_ZONE}",
                    published_region(region)
                ),
                "case {case:?}: expected the prefix, the sub-domain, the Region and the zone"
            );
            // A name and nothing else: no delimiter a request's value carried
            // reaches it, so a prefix cannot add a label, a port or a path.
            assert!(
                !cname.contains(':') && !cname.contains('/'),
                "case {case:?}: a published name carries no port and no path, got {cname:?}"
            );
            assert_eq!(
                cname.split('.').count(),
                4 + CNAME_ZONE.split('.').count() - 1,
                "case {case:?}: expected the prefix, the sub-domain, the Region and the zone's \
                 own labels, got {cname:?}"
            );
            // Which is the one reading the store answers a request to that name
            // by, and the documented route back to the prefix.
            assert_eq!(
                environment_address_parts(&cname),
                Some((published_region(region), label.as_str())),
                "case {case:?}: expected the Region and the prefix to read back, got {cname:?}"
            );
        }
    }

    /// RULE: the sub-domain label an environment publishes its name under is the
    /// ACCOUNT's in that Region — one label of the form `eba-<body>`, the same on
    /// every read and for every environment of that pair, and another Region's is
    /// its own.
    #[test]
    fn an_environments_sub_domain_is_its_accounts_one_label() {
        let regions = ["us-west-2", "eu-central-1", "ap-southeast-2"];
        let mut minted: Vec<String> = Vec::new();
        for region in regions {
            let label = environment_sub_domain(region);
            assert_eq!(
                label,
                environment_sub_domain(region),
                "case {region:?}: expected one sub-domain however often it is read"
            );
            assert_eq!(
                label,
                addressing::dns_label(&label),
                "case {region:?}: expected one DNS label, got {label:?}"
            );
            assert_eq!(
                label.len(),
                ENVIRONMENT_SUB_DOMAIN_PREFIX.len() + ENVIRONMENT_SUB_DOMAIN_BODY_LENGTH,
                "case {region:?}: expected the published form `eba-<body>`, got {label:?}"
            );
            assert!(
                label.starts_with(ENVIRONMENT_SUB_DOMAIN_PREFIX),
                "case {region:?}: expected the published form `eba-<body>`, got {label:?}"
            );
            minted.push(label);
        }
        let distinct: ::std::collections::BTreeSet<&String> = minted.iter().collect();
        assert_eq!(
            distinct.len(),
            minted.len(),
            "expected one sub-domain per Region of the account, got {minted:?}"
        );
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
                Some(PublishedHost::Instance {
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
            // its Region.
            (
                "a name carrying more than one sub-domain",
                "published-name.eba-abcdef12.extra.us-west-2.elasticbeanstalk.com",
            ),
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
    /// trailing root dot or the case a client wrote the service label in.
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
}
