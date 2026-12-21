// SPDX-License-Identifier: CC0-1.0

//! The unit tests of the environment's name service: which addresses a name resolves to, and
//! which names resolve to nothing at all.

use ::std::net::IpAddr;

use super::super::vpc_network::tests::two_subnet_attachment;
use super::{addresses_of, resolution_of};
use ::service_common::authoritative_dns::{AuthoritativeDns, AuthoritativeDnsPlane, Querier, DNS_PORT};
use ::service_common::vpc_dns_firewall::{FirewallDecision, VpcQueryFilter, VpcQueryFilters};

/// The addresses `rendered` spells, as the rows below state what a name must resolve to.
fn parsed(rendered: &[&str]) -> Vec<IpAddr> {
    rendered
        .iter()
        .map(|address| address.parse::<IpAddr>().expect("a test address"))
        .collect()
}

/// RULE: a name resolves to the addresses the zones this resolver can name an address in hold
/// for it — this machine's own names, the private zone of the VPC the function is attached to,
/// and the public names the DNS standards fix — and a name none of them holds an address under
/// resolves to nothing at all.
///
/// The rows span what the rule generalises over: the FORM the value takes (an IPv4 literal, an
/// IPv6 literal, a bracketed one, a name spelled with the root and in capitals), the ZONE the
/// name belongs to (this machine, the `localhost` domain, the VPC's internal zone, a
/// documentation domain), and the ways a name comes to resolve to nothing (a host of the
/// internal zone outside the VPC, a label a documentation domain publishes nothing for, a name
/// under each TLD reserved to resolve nowhere, a public name no zone here holds, and no name
/// at all).
#[test]
fn a_name_resolves_to_what_the_zones_this_resolver_holds_name() {
    let engine = ::engine::InMemoryEngine::new();
    let attachment = two_subnet_attachment(&engine);
    // The documentation names all answer the same pair: the documentation address of each
    // family ([`super::DOCUMENTATION_ADDRESS`], [`super::DOCUMENTATION_ADDRESS_V6`]).
    let documented: &[&str] = &["192.0.2.1", "2001:db8::1"];
    let rows: &[(&str, &str, &[&str])] = &[
        ("an IPv4 address", "198.51.100.7", &["198.51.100.7"]),
        ("an IPv6 address", "2001:db8::5", &["2001:db8::5"]),
        ("a bracketed IPv6 address", "[2001:db8::5]", &["2001:db8::5"]),
        // A value spelling the brackets or the root twice is malformed, and is not read as the
        // well-formed name it resembles.
        ("a doubly bracketed address", "[[2001:db8::5]]", &[]),
        ("a name spelling the root twice", "example.com..", &[]),
        ("a loopback address", "127.0.0.3", &["127.0.0.3"]),
        ("this machine's own name", "localhost", &["127.0.0.1"]),
        ("the same name in capitals", "LOCALHOST", &["127.0.0.1"]),
        // RFC 6761 §6.3: any name falling within `.localhost` resolves to loopback.
        ("a name under the localhost domain", "db.localhost", &["127.0.0.1"]),
        (
            "the Amazon-provided hostname of an address in the function's own subnet",
            "ip-10-7-1-37.us-west-2.compute.internal",
            &["10.7.1.37"],
        ),
        (
            "the hostname of an address elsewhere in the VPC",
            "ip-10-7-200-1.us-west-2.compute.internal",
            &["10.7.200.1"],
        ),
        (
            "the same hostname spelled with the root and in capitals",
            "IP-10-7-1-37.US-WEST-2.COMPUTE.INTERNAL.",
            &["10.7.1.37"],
        ),
        (
            "the hostname of an address outside the VPC",
            "ip-10-9-0-1.us-west-2.compute.internal",
            &[],
        ),
        (
            "a name of the internal zone of no hostname form",
            "database.us-west-2.compute.internal",
            &[],
        ),
        ("a documentation domain", "example.com", documented),
        ("another documentation domain", "example.net", documented),
        ("the third documentation domain", "example.org", documented),
        (
            "the host label a documentation domain publishes",
            "www.example.org",
            documented,
        ),
        (
            "a documentation domain spelled with the root and in capitals",
            "EXAMPLE.COM.",
            documented,
        ),
        (
            "a label a documentation domain publishes nothing for",
            "broker.example.com",
            &[],
        ),
        // RFC 2606 §2 reserves these TLDs, which are delegated in no root zone.
        ("a name under the reserved invalid TLD", "nothing-here.invalid", &[]),
        ("a name under the reserved test TLD", "db.test", &[]),
        ("a name under the reserved example TLD", "host.example", &[]),
        ("a public name no zone here holds", "aws.amazon.com", &[]),
        (
            "a host of AWS's own naming for a data plane",
            "cluster-x.cluster-abc.us-east-1.docdb.amazonaws.com",
            &[],
        ),
        ("no name at all", "", &[]),
        ("a name of nothing but space", "   ", &[]),
    ];
    for (case, host, expected) in rows {
        let resolved = addresses_of(Some(&attachment), None, host);
        let expected = parsed(expected);
        assert_eq!(
            resolved, expected,
            "case {case:?}: expected {host:?} to resolve to {expected:?}, got {resolved:?}"
        );
    }
}

/// RULE: the private zone is the zone of the VPC the function is ATTACHED to, so a function
/// attached to none resolves no name of it — while every other zone this resolver holds
/// answers the same for both.
#[test]
fn a_function_attached_to_no_vpc_resolves_no_name_of_a_private_zone() {
    let engine = ::engine::InMemoryEngine::new();
    let attachment = two_subnet_attachment(&engine);
    // (case, the name, whether a function ATTACHED to the VPC resolves it)
    let rows: &[(&str, &str, bool)] = &[
        (
            "the hostname of an address in the VPC",
            "ip-10-7-1-37.us-west-2.compute.internal",
            true,
        ),
        ("this machine's own name", "localhost", true),
        ("a documentation domain", "example.com", true),
        ("a name nothing holds", "nothing-here.invalid", false),
    ];
    for (case, host, attached_resolves) in rows {
        let inside = addresses_of(Some(&attachment), None, host);
        assert_eq!(
            !inside.is_empty(),
            *attached_resolves,
            "case {case:?}: expected the attached function's answer for {host:?} to be \
             {attached_resolves}, got {inside:?}"
        );
        let outside = addresses_of(None, None, host);
        let expected: Vec<IpAddr> = if host.ends_with(".internal") {
            Vec::new()
        } else {
            inside.clone()
        };
        assert_eq!(
            outside, expected,
            "case {case:?}: expected a function attached to no VPC to resolve {host:?} to \
             {expected:?}, got {outside:?}"
        );
    }
}

/// A filter that answers each name of `substituted` with a record of its own standing for the
/// name beside it, for the rows below: the stand-in for the service that owns DNS Firewall,
/// which records its own filter in this register when it is mounted on the engine.
///
/// A table rather than one name, because what the rows are about is a CHAIN: the name a record
/// substitutes may itself be one the firewall answers with another record.
struct SubstitutedNames {
    /// Each name the filter answers, and the name its record stands for.
    substituted: Vec<(&'static str, &'static str)>,
}

impl VpcQueryFilter for SubstitutedNames {
    fn decisions(
        &self,
        _vpc_id: &str,
        asked: &[(String, Option<u16>)],
    ) -> Vec<Option<FirewallDecision>> {
        asked
            .iter()
            .map(|(name, _qtype)| {
                let asked = name.trim_end_matches('.').to_ascii_lowercase();
                self.substituted
                    .iter()
                    .find(|(held, _)| *held == asked)
                    .map(|(_, stands_for)| FirewallDecision::BlockOverride {
                        domain: (*stands_for).to_string(),
                        dns_type: "CNAME".to_string(),
                        ttl: 30,
                    })
            })
            .collect()
    }
}

/// RULE: an ALIAS is followed — a name whose answer stands for another name resolves to the
/// addresses of the name the chain ends at, and a lookup asking for the whole answer reports
/// that name as the canonical one with the names it passed through as the aliases.
///
/// The rows span what the rule generalises over: how many names the chain passes through (none,
/// one, two), where it ends (a name an address is held under, a name nothing holds), and the
/// chain that never ends — a pair of names standing for each other, which resolves to nothing
/// rather than being followed for ever.
#[test]
fn an_alias_resolves_to_the_name_it_stands_for() {
    // (case, the names the firewall substitutes, the name asked about, the canonical name, the
    // aliases, whether an address is held under the canonical name)
    type Row = (
        &'static str,
        &'static [(&'static str, &'static str)],
        &'static str,
        &'static str,
        &'static [&'static str],
        bool,
    );
    let rows: &[Row] = &[
        (
            "a name no record stands in for",
            &[],
            "example.net",
            "example.net",
            &[],
            true,
        ),
        (
            "a name one record stands in for",
            &[("blocked.example.com", "example.net")],
            "blocked.example.com",
            "example.net",
            &["blocked.example.com"],
            true,
        ),
        (
            "the same name spelled with the root and in capitals",
            &[("blocked.example.com", "example.net")],
            "BLOCKED.EXAMPLE.COM.",
            "example.net",
            &["blocked.example.com"],
            true,
        ),
        (
            "a chain of two records",
            &[
                ("first.example.com", "second.example.com"),
                ("second.example.com", "example.net"),
            ],
            "first.example.com",
            "example.net",
            &["first.example.com", "second.example.com"],
            true,
        ),
        (
            "a chain ending at a name nothing holds an address under",
            &[("dangling.example.com", "nowhere.invalid")],
            "dangling.example.com",
            "",
            &[],
            false,
        ),
        (
            "a chain that never ends",
            &[
                ("loop-a.example.com", "loop-b.example.com"),
                ("loop-b.example.com", "loop-a.example.com"),
            ],
            "loop-a.example.com",
            "",
            &[],
            false,
        ),
    ];
    for (case, substituted, host, canonical, aliases, holds_address) in rows {
        let engine = ::engine::InMemoryEngine::new();
        if !substituted.is_empty() {
            VpcQueryFilters::of(&engine)
                .expect("the engine vends the register")
                .registering(::std::sync::Arc::new(SubstitutedNames {
                    substituted: substituted.to_vec(),
                }));
        }
        // The attachment is read AFTER the filter is recorded, as an invocation's seam is.
        let attachment = two_subnet_attachment(&engine);
        let resolved = resolution_of(Some(&attachment), None, host);
        assert_eq!(
            resolved.canonical, *canonical,
            "case {case:?}: expected {host:?} to resolve to the canonical name {canonical:?}, \
             got {resolved:?}"
        );
        assert_eq!(
            resolved.aliases, *aliases,
            "case {case:?}: expected the aliases {aliases:?} for {host:?}, got {resolved:?}"
        );
        assert_eq!(
            !resolved.addresses.is_empty(),
            *holds_address,
            "case {case:?}: expected an address for {host:?} to be {holds_address}, got \
             {resolved:?}"
        );
        // The two readings of one answer agree: the addresses a lookup that asks for them alone
        // is given are this resolution's own.
        let addresses = addresses_of(Some(&attachment), None, host);
        assert_eq!(
            addresses, resolved.addresses,
            "case {case:?}: expected both readings of {host:?} to hold the same addresses, got \
             {addresses:?} and {resolved:?}"
        );
    }
}

/// A plane publishing name servers under the names of `published`, each answering at `address`,
/// for the rows below: the stand-in for the service that owns hosted zones, which records its
/// own authoritative DNS in this register when it is mounted on the engine.
struct PublishedNameServers {
    /// The names this plane publishes a name server under.
    published: Vec<&'static str>,
    /// The address every one of them answers DNS at.
    address: IpAddr,
}

impl AuthoritativeDns for PublishedNameServers {
    fn name_server_addresses(&self, name: &str) -> Vec<IpAddr> {
        let asked = name.trim().trim_end_matches('.').to_ascii_lowercase();
        if self.published.iter().any(|published| *published == asked) {
            return vec![self.address];
        }
        Vec::new()
    }

    fn answers_at(&self, server: IpAddr, port: u16) -> bool {
        server == self.address && port == DNS_PORT
    }

    fn reply(
        &self,
        _server: IpAddr,
        _port: u16,
        _query: &[u8],
        _from: &Querier,
    ) -> Option<Vec<u8>> {
        None
    }
}

/// RULE: a name server a public hosted zone of this account is DELEGATED to resolves to the
/// address this emulator answers that zone's DNS at — whether or not the function is attached to
/// a VPC, since the delegation is the account's and not a VPC's — and a name no delegation of
/// this emulator publishes resolves to nothing at all.
///
/// The rows span what the rule generalises over: each of the published hosts (in different
/// top-level domains, as a delegation set's four are), the spellings of one (the root, upper
/// case), a host of the same shape that was never published, and a name of another zone.
#[test]
fn a_published_name_server_resolves_to_the_address_it_answers_at() {
    let engine = ::engine::InMemoryEngine::new();
    let address: IpAddr = "127.0.0.1".parse().expect("a test address");
    AuthoritativeDnsPlane::of(&engine)
        .expect("the engine vends the register")
        .registering(::std::sync::Arc::new(PublishedNameServers {
            published: vec!["ns-512.awsdns-00.com", "ns-7.awsdns-11.co.uk"],
            address,
        }));
    // The attachment is read AFTER the plane is recorded, as an invocation's seam is.
    let attachment = two_subnet_attachment(&engine);
    let served = AuthoritativeDnsPlane::of(&engine).expect("the engine vends the register");
    // (case, the host, the addresses it resolves to)
    let rows: &[(&str, &str, &[&str])] = &[
        ("a published name server", "ns-512.awsdns-00.com", &["127.0.0.1"]),
        (
            "another of the same delegation, under another top-level domain",
            "ns-7.awsdns-11.co.uk",
            &["127.0.0.1"],
        ),
        (
            "the same host spelled with the root and in capitals",
            "NS-7.AWSDNS-11.CO.UK.",
            &["127.0.0.1"],
        ),
        (
            "a host of the same shape no delegation here published",
            "ns-513.awsdns-00.com",
            &[],
        ),
        ("a name of another zone", "api.example.net", &[]),
    ];
    for (case, host, expected) in rows {
        let expected = parsed(expected);
        for (vantage, inside) in [
            ("attached to a VPC", Some(&attachment)),
            ("attached to no VPC", None),
        ] {
            let resolved = addresses_of(inside, Some(&served), host);
            assert_eq!(
                resolved, expected,
                "case {case:?} ({vantage}): expected {host:?} to resolve to {expected:?}, got \
                 {resolved:?}"
            );
        }
        // With no plane recorded for the engine the seam was built on, nothing of the
        // delegation resolves: the names are a service's own record, not this resolver's.
        let unpublished = addresses_of(Some(&attachment), None, host);
        assert!(
            unpublished.is_empty(),
            "case {case:?}: expected {host:?} to resolve to nothing with no plane recorded, got \
             {unpublished:?}"
        );
    }
}

/// A plane holding ONE public hosted zone of the account, which answers a query for a name in
/// that zone out of the record sets it holds: the stand-in for the service that owns hosted
/// zones, whose own name servers a resolver reaches by following the zone's delegation.
///
/// It answers the way a name server answers: the records held at the name asked about, `NXDOMAIN`
/// with the zone's own `SOA` for a name it holds nothing at, and nothing at all for a name
/// outside the zone.
struct AccountZone {
    /// The apex of the zone, which is what decides the names it is delegated.
    zone: &'static str,
    /// The record sets it holds, as `(owner, type, value)`.
    records: Vec<(&'static str, &'static str, &'static str)>,
    /// The address its name servers answer DNS at.
    address: IpAddr,
}

impl AccountZone {
    /// Whether `name` lies in this zone, which is what the zone is delegated.
    fn holds(&self, name: &str) -> bool {
        let asked = name.trim().trim_end_matches('.').to_ascii_lowercase();
        asked == self.zone || asked.ends_with(&format!(".{}", self.zone))
    }
}

impl AuthoritativeDns for AccountZone {
    fn name_server_addresses(&self, _name: &str) -> Vec<IpAddr> {
        Vec::new()
    }

    fn answers_at(&self, server: IpAddr, port: u16) -> bool {
        server == self.address && port == DNS_PORT
    }

    fn delegated_name_server_addresses(&self, name: &str) -> Vec<IpAddr> {
        match self.holds(name) {
            true => vec![self.address],
            false => Vec::new(),
        }
    }

    fn reply(
        &self,
        server: IpAddr,
        port: u16,
        query: &[u8],
        _from: &Querier,
    ) -> Option<Vec<u8>> {
        use ::service_common::dns_record_wire::{
            resource_record, write_response_code, RESPONSE_NAME_ERROR, RESPONSE_NO_ERROR,
        };

        if !self.answers_at(server, port) {
            return None;
        }
        let asked = ::simple_dns::Packet::parse(query).ok()?;
        let mut reply = ::simple_dns::Packet::new_reply(asked.id());
        let mut code = RESPONSE_NO_ERROR;
        for question in &asked.questions {
            reply.questions.push(question.clone());
            let name = question.qname.to_string();
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            if !self.holds(&name) {
                return None;
            }
            let held: Vec<&(&str, &str, &str)> = self
                .records
                .iter()
                .filter(|(owner, _kind, _value)| *owner == name)
                .collect();
            if held.is_empty() {
                code = RESPONSE_NAME_ERROR;
                if let Some(record) = resource_record(
                    self.zone,
                    "SOA",
                    900,
                    "ns.localhost. hostmaster.localhost. 1 7200 900 1209600 86400",
                ) {
                    reply.name_servers.push(record);
                }
                continue;
            }
            for (owner, kind, value) in held {
                // A question about one address family is answered with the records of that
                // family, and an ALIAS is answered whatever was asked about, as a name server
                // answers one.
                let asked_about = match *kind {
                    "A" => question.qtype == ::simple_dns::QTYPE::TYPE(::simple_dns::TYPE::A),
                    "AAAA" => {
                        question.qtype == ::simple_dns::QTYPE::TYPE(::simple_dns::TYPE::AAAA)
                    }
                    _other => true,
                };
                if !asked_about {
                    continue;
                }
                if let Some(record) = resource_record(owner, kind, 60, value) {
                    reply.answers.push(record);
                }
            }
        }
        let mut bytes = reply.build_bytes_vec().ok()?;
        write_response_code(&mut bytes, code).then_some(bytes)
    }
}

/// One row of [`a_name_under_a_zone_of_the_account_is_answered_by_recursing_for_it`]: the name
/// asked about, and what recursing for it comes to.
struct RecursedRow {
    /// What the row is, named in every assertion it makes.
    case: &'static str,
    /// The name the lookup asks about, in the spelling a caller hands it.
    host: &'static str,
    /// The canonical name the alias chain ends at, and the empty name for a name that resolves
    /// to nothing.
    canonical: &'static str,
    /// The names the lookup passed through on the way.
    aliases: &'static [&'static str],
    /// The addresses it resolves to.
    addresses: &'static [&'static str],
}

/// RULE: a name under a public hosted zone of this ACCOUNT is answered by recursing for it — the
/// zone's delegation is followed to one of its own name servers and the reply read off the wire —
/// so a name that zone holds an address at resolves to it, a name it holds an alias at resolves
/// to the addresses of the name that alias stands for, and a name it holds nothing at resolves to
/// nothing, as does a name under no zone of the account at all.
///
/// The rows span what the rule generalises over: the record the zone holds at the name (an
/// address of either family, an alias to a name of the same zone, an alias to a name of ANOTHER
/// zone the account does not hold, a chain of two aliases), the spellings a resolver may be
/// handed the name in, and the two ways a name comes to resolve to nothing.
#[test]
fn a_name_under_a_zone_of_the_account_is_answered_by_recursing_for_it() {
    let engine = ::engine::InMemoryEngine::new();
    let address: IpAddr = "127.0.0.1".parse().expect("a test address");
    AuthoritativeDnsPlane::of(&engine)
        .expect("the engine vends the register")
        .registering(::std::sync::Arc::new(AccountZone {
            zone: "account-zone.example.net",
            records: vec![
                ("site.account-zone.example.net", "A", "198.51.100.9"),
                ("v6.account-zone.example.net", "AAAA", "2001:db8::9"),
                (
                    "www.account-zone.example.net",
                    "CNAME",
                    "site.account-zone.example.net",
                ),
                (
                    "chain.account-zone.example.net",
                    "CNAME",
                    "www.account-zone.example.net",
                ),
                (
                    "away.account-zone.example.net",
                    "CNAME",
                    "elsewhere.example.org",
                ),
            ],
            address,
        }));
    // The attachment is read AFTER the plane is recorded, as an invocation's seam is.
    let attachment = two_subnet_attachment(&engine);
    let served = AuthoritativeDnsPlane::of(&engine).expect("the engine vends the register");
    let rows: &[RecursedRow] = &[
        RecursedRow {
            case: "a name the zone holds an address at",
            host: "site.account-zone.example.net",
            canonical: "site.account-zone.example.net",
            aliases: &[],
            addresses: &["198.51.100.9"],
        },
        RecursedRow {
            case: "the same name spelled with the root and in capitals",
            host: "SITE.ACCOUNT-ZONE.EXAMPLE.NET.",
            canonical: "site.account-zone.example.net",
            aliases: &[],
            addresses: &["198.51.100.9"],
        },
        RecursedRow {
            case: "a name the zone holds an IPv6 address at",
            host: "v6.account-zone.example.net",
            canonical: "v6.account-zone.example.net",
            aliases: &[],
            addresses: &["2001:db8::9"],
        },
        RecursedRow {
            case: "a name the zone holds an alias at",
            host: "www.account-zone.example.net",
            canonical: "site.account-zone.example.net",
            aliases: &["www.account-zone.example.net"],
            addresses: &["198.51.100.9"],
        },
        RecursedRow {
            case: "a name behind two aliases",
            host: "chain.account-zone.example.net",
            canonical: "site.account-zone.example.net",
            aliases: &[
                "chain.account-zone.example.net",
                "www.account-zone.example.net",
            ],
            addresses: &["198.51.100.9"],
        },
        RecursedRow {
            case: "an alias to a name under no zone of the account",
            host: "away.account-zone.example.net",
            canonical: "",
            aliases: &[],
            addresses: &[],
        },
        RecursedRow {
            case: "a name the zone holds nothing at",
            host: "absent.account-zone.example.net",
            canonical: "",
            aliases: &[],
            addresses: &[],
        },
        RecursedRow {
            case: "a name under no zone of the account",
            host: "site.another-zone.example.net",
            canonical: "",
            aliases: &[],
            addresses: &[],
        },
    ];
    for row in rows {
        let (case, host, canonical, aliases) = (row.case, row.host, row.canonical, row.aliases);
        let expected = parsed(row.addresses);
        for (vantage, inside) in [
            ("attached to a VPC", Some(&attachment)),
            ("attached to no VPC", None),
        ] {
            let resolved = resolution_of(inside, Some(&served), host);
            assert_eq!(
                resolved.addresses, expected,
                "case {case:?} ({vantage}): expected {host:?} to resolve to {expected:?}, got \
                 {resolved:?}"
            );
            assert_eq!(
                resolved.canonical, *canonical,
                "case {case:?} ({vantage}): expected the canonical name {canonical:?}, got \
                 {resolved:?}"
            );
            assert_eq!(
                resolved.aliases, *aliases,
                "case {case:?} ({vantage}): expected the aliases {aliases:?}, got {resolved:?}"
            );        }
        // The account's own zones are the OWNING service's records rather than a copy this
        // resolver holds: a lookup handed no plane, made from outside every VPC, has nothing at
        // all to read them through.
        let unpublished = addresses_of(None, None, host);
        assert!(
            unpublished.is_empty(),
            "case {case:?}: expected {host:?} to resolve to nothing with no plane recorded and no \
             VPC to ask, got {unpublished:?}"
        );
        // Inside a VPC the same lookup is answered by that VPC's OWN resolver, which recurses for
        // the name through the register of the engine the attachment was read off
        // ([`super::super::vpc_network`]) — so what makes the account's zones answer is the
        // register the owning service recorded, not the handle this lookup was handed.
        let through_the_vpc = addresses_of(Some(&attachment), None, host);
        assert_eq!(
            through_the_vpc, expected,
            "case {case:?}: expected {host:?} to resolve to {expected:?} through the VPC's own \
             resolver, got {through_the_vpc:?}"
        );
    }
}
