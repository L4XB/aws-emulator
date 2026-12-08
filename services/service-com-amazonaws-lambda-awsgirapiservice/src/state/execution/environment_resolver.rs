// SPDX-License-Identifier: CC0-1.0

//! The NAME SERVER of the EXECUTION ENVIRONMENT: the resolver a run reads out of the
//! environment's own resolver configuration, and what that server answers one DNS message
//! with.
//!
//! A program does not always resolve names through the calls its language supplies
//! ([`super::guest_resolver`], which answers `socket.getaddrinfo` and its siblings). A client
//! that has to ask a particular question — a record of a type no name-resolution call reports,
//! or one it wants the server's own response code for — reads the NAMESERVER out of the
//! resolver configuration every POSIX environment publishes at [`RESOLV_CONF_PATH`] and
//! exchanges a DNS message with it itself, over a datagram or over a connection. That is the
//! only conforming way to ask such a question, so an execution environment that publishes no
//! resolver configuration has no answer for a program that reads one: the file is as much part
//! of the environment as the mounts beside it.
//!
//! So this module is the two halves of that one fact:
//!
//! * the ADDRESS the environment publishes, and the file it publishes it in
//!   ([`RESOLVER_ADDRESS`], [`resolv_conf`]) — this machine's own loopback address, which is
//!   where everything this emulator serves is reached and where this resolver is served in
//!   process. It is published because it is the address a run really reaches: an execution
//!   environment whose resolver runs on the machine itself publishes exactly that, and a file
//!   naming an address nothing answers at would be a nameserver no program could use;
//! * WHAT answers there ([`reply`], [`carry_connection`]): the same reading of a name as every
//!   lookup that run makes ([`super::guest_resolver::resolution_of`]), so a name resolved
//!   through a DNS exchange and the same name resolved through `socket.getaddrinfo` cannot
//!   disagree — the private zone of the VPC the function is ATTACHED to among its sources, which
//!   is what makes the file usable by a function inside a VPC as well. The VPC's OWN
//!   Amazon-provided resolver keeps answering at its own two addresses, with the whole of what a
//!   VPC's DNS does ([`super::vpc_network::VpcAttachment`]); this one is the environment's stub,
//!   and it forwards to that resolver through the reading above.
//!
//! What it answers is read off that one reading and nothing else: a name it holds addresses
//! under is answered with them (the alias chain the lookup passed through carried as the
//! `CNAME` records it is), and a name it holds none under does not exist as far as this
//! resolver is concerned, which is the `NXDOMAIN` a client branches on. Nothing is invented
//! for a name: a resolver that answered an address it did not have would report a resolution
//! that never happened.
//!
//! # The zone this emulator's own names lie in
//!
//! A client handed a name a service of this emulator PUBLISHED — the host a custom domain
//! name's regional endpoint is reached at, a load balancer's own name — does more than resolve
//! it: before it points a record of its own at that name it asks WHICH SERVERS hold the zone
//! the name lies in, because that is the server its own record has to be answerable from.
//! Every such name this emulator announces lies in the zone RFC 6761 reserves for the loopback
//! interface the core binds its listeners on
//! (`service_common::data_plane_addressing::announced_zone_of_authority`), and that zone is
//! THIS MACHINE's: "the domain name 'localhost.' and any names falling within '.localhost.'
//! … resolve to loopback addresses" (RFC 6761 §6.3), so no server anywhere else answers for it
//! and this resolver is the one that does. A question about the zone itself is therefore
//! answered out of that fact ([`announced_zone_authority`]): its `NS` names this server, with
//! the address it answers at beside it, its `SOA` states this server's authority, and every
//! answer about a name in it carries that authority. A name in any other zone is not this
//! machine's to speak for, and a question about it is answered exactly as before.
//!
//! The messages themselves are read and written by the maintained `simple-dns` crate and the
//! tree's one reading of a record's wire form (`service_common::dns_record_wire`), so what
//! travels between a run and this server is a real DNS exchange rather than a shape of this
//! module's own.

use ::std::net::{IpAddr, Ipv4Addr};

use ::service_common::authoritative_dns::AuthoritativeDnsPlane;
use ::service_common::data_plane_addressing::LOOPBACK_ZONE;
use ::service_common::dns_record_wire::{
    resource_record, write_response_code, RESPONSE_NAME_ERROR, RESPONSE_NO_ERROR,
};
use ::simple_dns::{Packet, PacketFlag, Question, ResourceRecord, QTYPE, TYPE};

use super::vpc_network::VpcAttachment;

/// Where a POSIX environment publishes its resolver configuration, which is the file a program
/// reads its nameserver out of — the whole path, which is the path the environment's filesystem
/// holds the file at ([`super::bootstrap`] publishes it there).
pub const RESOLV_CONF_PATH: &str = "/etc/resolv.conf";

/// The address the environment publishes as its nameserver: this machine's own loopback
/// address, where this resolver is served in process beside every other plane of this
/// emulator.
pub const RESOLVER_ADDRESS: Ipv4Addr = Ipv4Addr::LOCALHOST;

/// The port it answers at, which is the port DNS is served at (`domain`, 53).
pub const RESOLVER_PORT: u16 = super::vpc_network::RESOLVER_PORT;

/// How long an answer of this resolver may be held: the TTL every record it answers with
/// carries.
///
/// CHOSEN rather than taken from a published figure, and the same span the resolver of a VPC
/// answers with: one minute is short enough that a run holds no answer past the resource it
/// names.
const ANSWER_TTL_SECONDS: i64 = 60;

/// How many questions of ONE message this resolver answers, for the reason the resolver of a
/// VPC bounds its own: a message is bounded only by what it can carry, so this is the bound on
/// how many lookups one message may ask for. Well above the one question a client asks.
const MAX_QUESTIONS_PER_MESSAGE: usize = 16;

/// The LABEL this server is published under inside the zone a question about it names: the
/// name its own `NS` and `SOA` records carry, under the zone itself —
/// `ns.<zone>` — which resolves to the address this resolver answers at, because it is a name
/// in that same zone ([`RESOLVER_ADDRESS`]).
const NAME_SERVER_LABEL: &str = "ns";

/// The mailbox this server's `SOA` names as responsible for the zone, under the zone itself:
/// `hostmaster.<zone>`, the mailbox a zone's authority is conventionally written with (RFC 1033
/// names `hostmaster` as the address a zone's administration is reached at).
const HOSTMASTER_LABEL: &str = "hostmaster";

/// The fields of this server's `SOA` after the two names it carries: the serial, and the
/// refresh, retry, expire and minimum spans in seconds (RFC 1035 §3.3.13).
///
/// The zone is served out of this process rather than transferred to a secondary, so nothing
/// reads the refresh and retry spans to decide when to ask again; they are written at the
/// values Route 53 writes a zone's own `SOA` with, so a client that reads the record finds the
/// fields a zone's authority carries. The serial is `1`: the zone has one version, which is
/// whatever this process answers now.
const AUTHORITY_FIELDS: &str = "1 7200 900 1209600 86400";

/// The resolver configuration this environment publishes: the nameserver a program reads out
/// of it.
///
/// One `nameserver` line, which is what names the server a stub resolver asks (`resolv.conf`'s
/// own `nameserver` directive). Nothing else is stated: a search list and the options beside it
/// belong to a network whose domain this environment has none of.
#[must_use]
pub fn resolv_conf() -> String {
    format!("nameserver {RESOLVER_ADDRESS}\n")
}

/// Whether `server`:`port` is where the environment's own resolver answers.
#[must_use]
pub fn answers_at(server: IpAddr, port: u16) -> bool {
    server == IpAddr::V4(RESOLVER_ADDRESS) && port == RESOLVER_PORT
}

/// The reply this resolver answers `query` with, and `None` when it answers nothing at all: a
/// message that carries no readable DNS query, and one asking more questions than
/// [`MAX_QUESTIONS_PER_MESSAGE`], are dropped the way a server drops them.
///
/// `inside` is the VPC the function is attached to and `served` the register of the name servers
/// this emulator answers for — the two sources beside this machine's own names that the reading
/// below resolves a name out of.
#[must_use]
pub fn reply(
    inside: Option<&VpcAttachment>,
    served: Option<&AuthoritativeDnsPlane>,
    query: &[u8],
) -> Option<Vec<u8>> {
    let asked = Packet::parse(query).ok()?;
    if asked.questions.len() > MAX_QUESTIONS_PER_MESSAGE {
        return None;
    }
    let mut reply = Packet::new_reply(asked.id());
    if asked.has_flags(PacketFlag::RECURSION_DESIRED) {
        reply.set_flags(PacketFlag::RECURSION_DESIRED);
    }
    // It is a RESOLVER and not a zone's own server: it answers out of what it can establish
    // about a name, so it holds no authority and it recurses for what it is asked.
    reply.set_flags(PacketFlag::RECURSION_AVAILABLE);
    let mut code = RESPONSE_NO_ERROR;
    for question in &asked.questions {
        reply.questions.push(question.clone());
        let answered = answered(inside, served, question);
        if answered.code != RESPONSE_NO_ERROR {
            code = answered.code;
        }
        // The authority of this machine's own zone, where the question was about a name in it:
        // no other server answers for that zone, so an answer out of it is authoritative.
        if answered.authoritative {
            reply.set_flags(PacketFlag::AUTHORITATIVE_ANSWER);
        }
        for record in answered.records {
            reply.answers.push(record);
        }
        // The AUTHORITY a zone of this emulator states for a name it holds nothing under,
        // carried through as the server that established the absence stated it, so a client can
        // cache it (RFC 2308 §3).
        for record in answered.authority {
            reply.name_servers.push(record);
        }
        for record in answered.additional {
            reply.additional_records.push(record);
        }
    }
    let mut bytes = reply.build_bytes_vec().ok()?;
    // The RESPONSE CODE is written over the header the crate just built, through the tree's one
    // write of it (`service_common::dns_record_wire::write_response_code`).
    write_response_code(&mut bytes, code).then_some(bytes)
}

/// Answer DNS on `wire` for as long as the client holds it open: the queries a run carries to
/// this resolver on a CONNECTION it opened instead of in a datagram.
///
/// "Messages sent over TCP connections use server port 53 (decimal). The message is prefixed
/// with a two byte length field which gives the message length" (RFC 1035 §4.2.2), one message
/// after another on the one connection — the same framing the name servers of this emulator's
/// own zones are asked over (`service_common::authoritative_dns`), because the transport
/// decides the framing and nothing else: each message is answered by the same reading a
/// datagram's is ([`reply`]).
pub async fn carry_connection<S>(
    inside: Option<&VpcAttachment>,
    served: Option<&AuthoritativeDnsPlane>,
    wire: &mut S,
) where
    S: ::tokio::io::AsyncRead + ::tokio::io::AsyncWrite + Unpin + ?Sized,
{
    use ::tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    loop {
        let mut prefix = [0_u8; 2];
        if wire.read_exact(&mut prefix).await.is_err() {
            return;
        }
        let mut query = vec![0_u8; usize::from(u16::from_be_bytes(prefix))];
        if !query.is_empty() && wire.read_exact(&mut query).await.is_err() {
            return;
        }
        let Some(answer) = reply(inside, served, &query) else {
            return;
        };
        let Ok(length) = u16::try_from(answer.len()) else {
            return;
        };
        if wire.write_all(&length.to_be_bytes()).await.is_err()
            || wire.write_all(&answer).await.is_err()
            || wire.flush().await.is_err()
        {
            return;
        }
    }
}

/// What ONE question of a message came to: the records of the answer section, of the AUTHORITY
/// section and of the additional section, the response code the client is answered with, and
/// whether the answer comes out of a zone this server holds the authority of.
struct Answered {
    /// The answer section, in the order it was read.
    records: Vec<ResourceRecord<'static>>,
    /// The authority section: the `SOA` of the zone that established the name does not exist,
    /// for a negative answer a zone of this emulator stated, and empty otherwise.
    authority: Vec<ResourceRecord<'static>>,
    /// The additional section: the GLUE an answer carries beside it — the address of a name
    /// server the answer named — and empty for every answer that names none.
    additional: Vec<ResourceRecord<'static>>,
    /// The response code the client is answered with.
    code: u8,
    /// Whether this server holds the authority the answer was read out of, which is so for
    /// this machine's own zone and for nothing else.
    authoritative: bool,
}

/// What ONE question comes to ([`Answered`]).
///
/// A question about the ZONE THIS MACHINE holds — the loopback zone this emulator announces
/// its own names in — is answered out of that authority first
/// ([`announced_zone_authority`]): nothing else answers for that zone, so a client that asks
/// which servers hold it, or asks for its authority, is answered this server.
///
/// Everything else is a name RESOLVED once, by the reading every lookup of this environment is
/// answered out of ([`super::guest_resolver::resolution_of`], asked with the same sources a
/// lookup of the run is asked with). What that reading holds decides the rest:
///
/// * no address at all: the name does not exist as far as this resolver can establish, which
///   is `NXDOMAIN` — carrying, where a zone of this emulator ESTABLISHED that absence, that
///   zone's own `SOA` in the authority section ([`authority_of`]);
/// * addresses: the alias chain the lookup passed through, as the `CNAME` records it is, and
///   then the addresses of the family the question asked about. A question about another type
///   of a name that DOES resolve is answered with no record of it and no error, which is what a
///   name holding no record of the asked type answers.
fn answered(
    inside: Option<&VpcAttachment>,
    served: Option<&AuthoritativeDnsPlane>,
    question: &Question<'_>,
) -> Answered {
    let asked = question.qname.to_string();
    if let Some(answered) = announced_zone_authority(&asked, question.qtype) {
        return answered;
    }
    let resolved = super::guest_resolver::resolution_of(inside, served, &asked);
    if resolved.addresses.is_empty() {
        return Answered {
            records: Vec::new(),
            // A name a zone of this emulator ESTABLISHES the absence of is answered with that
            // zone's own `SOA`, which is the record a resolver reads the negative-caching TTL
            // off (`service_common::published_resource_names`, the register of the names
            // services publish for their own resources).
            authority: authority_of(served, &asked),
            additional: Vec::new(),
            code: RESPONSE_NAME_ERROR,
            authoritative: false,
        };
    }
    let mut records: Vec<ResourceRecord<'static>> = Vec::new();
    // The chain is reported the way a server reports one: each name the lookup passed through
    // carries a `CNAME` to the name it stands for, and the addresses are held under the name
    // the chain ended at.
    let chain: Vec<&str> = resolved
        .aliases
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(resolved.canonical.as_str()))
        .collect();
    for pair in chain.windows(2) {
        if let Some(record) = resource_record(pair[0], "CNAME", ANSWER_TTL_SECONDS, pair[1]) {
            records.push(record);
        }
    }
    for address in &resolved.addresses {
        let kind = if address.is_ipv4() { "A" } else { "AAAA" };
        if !asked_about(question.qtype, kind) {
            continue;
        }
        if let Some(record) = resource_record(
            &resolved.canonical,
            kind,
            ANSWER_TTL_SECONDS,
            &address.to_string(),
        ) {
            records.push(record);
        }
    }
    Answered {
        records,
        authority: Vec::new(),
        additional: Vec::new(),
        code: RESPONSE_NO_ERROR,
        // A name of the zone THIS MACHINE holds is answered out of the authority this server
        // holds for it: no other server answers for that zone, so the answer is this
        // server's own rather than one it established from somewhere else.
        authoritative: within_the_announced_zone(&asked),
    }
}

/// The AUTHORITY section a negative answer for `asked` carries: the `SOA` of the zone that
/// states the name does not exist, where a service of this emulator publishes names in such a
/// zone ([`AuthoritativeDnsPlane::published_name_authority`]), and empty otherwise — a name this
/// resolver simply could not establish anything about has no authority to cite.
fn authority_of(
    served: Option<&AuthoritativeDnsPlane>,
    asked: &str,
) -> Vec<ResourceRecord<'static>> {
    let Some(authority) = served.and_then(|served| served.published_name_authority(asked)) else {
        return Vec::new();
    };
    resource_record(
        &authority.zone,
        "SOA",
        authority.ttl,
        &authority.start_of_authority,
    )
    .into_iter()
    .collect()
}

/// Whether `name` lies in the zone this emulator announces its OWN names in: the loopback zone
/// RFC 6761 reserves for the interface the core binds its listeners on
/// (`service_common::data_plane_addressing::LOOPBACK_ZONE`), which is the zone apex itself and
/// every name under it.
///
/// A DNS name is compared without regard to case (RFC 4343), and the trailing dot that spells
/// the root explicitly is no part of the comparison.
fn within_the_announced_zone(name: &str) -> bool {
    let named = name.trim().trim_end_matches('.').to_ascii_lowercase();
    named == LOOPBACK_ZONE || named.ends_with(&format!(".{LOOPBACK_ZONE}"))
}

/// What a question about the ZONE a name of this machine lies in is answered with, and `None`
/// for every question this server answers by RESOLVING the name instead.
///
/// Two questions are about the zone rather than about the name:
///
/// * `NS`, which asks which servers hold the zone the name lies in. A client that was handed a
///   name this emulator published asks it before pointing a record of its own at that name,
///   because the servers it comes back with are the ones its own record has to be answerable
///   from. Every name this emulator announces lies in the zone reserved for this machine, which
///   no server elsewhere answers for, so the answer is THIS server: an `NS` record naming it,
///   with the address it answers at carried in the additional section as the glue a client
///   would otherwise have to look up (RFC 1035 §4.1 names that section's purpose);
/// * `SOA`, which asks for the authority of that zone, and is answered with this server's: the
///   server itself, the mailbox responsible for it and the spans a zone's authority carries
///   ([`AUTHORITY_FIELDS`]).
///
/// A name in any OTHER zone is not this machine's to speak for, whatever this resolver can
/// establish about the name itself, so no authority is claimed for one.
fn announced_zone_authority(asked: &str, qtype: QTYPE) -> Option<Answered> {
    if !within_the_announced_zone(asked) {
        return None;
    }
    let zone = asked.trim().trim_end_matches('.').to_ascii_lowercase();
    let server = format!("{NAME_SERVER_LABEL}.{zone}");
    let records = match qtype {
        QTYPE::TYPE(TYPE::NS) => vec![resource_record(&zone, "NS", ANSWER_TTL_SECONDS, &server)?],
        QTYPE::TYPE(TYPE::SOA) => vec![resource_record(
            &zone,
            "SOA",
            ANSWER_TTL_SECONDS,
            &format!("{server} {HOSTMASTER_LABEL}.{zone} {AUTHORITY_FIELDS}"),
        )?],
        _other => return None,
    };
    Some(Answered {
        records,
        authority: Vec::new(),
        // The address the server just named answers at, so a client that has to reach it does
        // not have to resolve the name it was given first.
        additional: resource_record(
            &server,
            "A",
            ANSWER_TTL_SECONDS,
            &RESOLVER_ADDRESS.to_string(),
        )
        .into_iter()
        .collect(),
        code: RESPONSE_NO_ERROR,
        authoritative: true,
    })
}

/// Whether a question of type `qtype` is asking about records of type `kind`: that type itself,
/// or every type a name has (`QTYPE::ANY`).
fn asked_about(qtype: QTYPE, kind: &str) -> bool {
    match qtype {
        QTYPE::ANY => true,
        QTYPE::TYPE(TYPE::A) => kind == "A",
        QTYPE::TYPE(TYPE::AAAA) => kind == "AAAA",
        _other => false,
    }
}

#[cfg(test)]
mod tests {
    use ::simple_dns::{Name, QCLASS, RCODE};

    use super::*;

    /// One query for `name` of type `qtype`, as a client builds one.
    fn query(name: &str, qtype: QTYPE) -> Vec<u8> {
        let mut packet = Packet::new_query(7);
        packet.set_flags(PacketFlag::RECURSION_DESIRED);
        packet.questions.push(Question::new(
            Name::new(name).expect("the name is a name").into_owned(),
            qtype,
            QCLASS::CLASS(::simple_dns::CLASS::IN),
            false,
        ));
        packet.build_bytes_vec().expect("the query is built")
    }

    /// RULE: the configuration publishes the address the resolver answers at, so a program
    /// that reads the file reaches the server.
    #[test]
    fn the_configuration_names_the_address_the_resolver_answers_at() {
        let published = resolv_conf();
        let named = published
            .lines()
            .find_map(|line| line.strip_prefix("nameserver "))
            .map(str::trim)
            .unwrap_or_default();
        let address: IpAddr = named
            .parse()
            .unwrap_or_else(|error| panic!("case the published nameserver {named:?}: {error}"));
        assert!(
            answers_at(address, RESOLVER_PORT),
            "case the published nameserver: expected the resolver to answer at {address}:\
             {RESOLVER_PORT}, got {published:?}"
        );
        assert!(
            !answers_at(address, RESOLVER_PORT + 1),
            "case another port of that address: expected nothing to answer there"
        );
    }

    /// RULE: a name this environment resolves is answered with its addresses, and a name it
    /// resolves to nothing does not exist.
    #[test]
    fn a_name_is_answered_out_of_the_environments_own_reading_of_it() {
        // (case, the name asked about, the type asked about, the response code, the addresses
        // the answer carries). `localhost` is a name every environment's resolver holds the
        // loopback address under (RFC 6761 §6.3), and the names under it are the same name;
        // a name no zone this environment can read names an address under is answered as one
        // that does not exist.
        let rows: &[(&str, &str, QTYPE, RCODE, &[&str])] = &[
            (
                "a name of this machine",
                "localhost",
                QTYPE::TYPE(TYPE::A),
                RCODE::NoError,
                &["127.0.0.1"],
            ),
            (
                "a name under that domain",
                "db.localhost",
                QTYPE::TYPE(TYPE::A),
                RCODE::NoError,
                &["127.0.0.1"],
            ),
            (
                "every type of the same name",
                "localhost",
                QTYPE::ANY,
                RCODE::NoError,
                &["127.0.0.1"],
            ),
            (
                "a type that name holds no record of",
                "localhost",
                QTYPE::TYPE(TYPE::MX),
                RCODE::NoError,
                &[],
            ),
            (
                "a name this environment resolves to nothing",
                "nothing.example.invalid",
                QTYPE::TYPE(TYPE::A),
                RCODE::NameError,
                &[],
            ),
        ];
        for (case, name, qtype, code, expected) in rows {
            let answered = reply(None, None, &query(name, *qtype))
                .unwrap_or_else(|| panic!("case {case:?}: the query is answered"));
            let parsed = Packet::parse(&answered)
                .unwrap_or_else(|error| panic!("case {case:?}: the reply parses: {error}"));
            assert!(
                parsed.has_flags(PacketFlag::RESPONSE),
                "case {case:?}: expected a response, got {parsed:?}"
            );
            assert_eq!(
                parsed.rcode(),
                *code,
                "case {case:?}: expected {code:?}, got {:?}",
                parsed.rcode()
            );
            let carried: Vec<String> = parsed
                .answers
                .iter()
                .filter_map(|record| match &record.rdata {
                    ::simple_dns::rdata::RData::A(a) => {
                        Some(Ipv4Addr::from(a.address).to_string())
                    }
                    ::simple_dns::rdata::RData::AAAA(aaaa) => {
                        Some(::std::net::Ipv6Addr::from(aaaa.address).to_string())
                    }
                    _other => None,
                })
                .collect();
            assert_eq!(
                carried,
                expected.iter().map(|held| (*held).to_string()).collect::<Vec<String>>(),
                "case {case:?}: expected the addresses {expected:?}, got {carried:?}"
            );
        }
    }

    /// RULE: a message that carries no readable query, and one asking more questions than the
    /// server answers, are dropped rather than answered.
    #[test]
    fn a_message_that_is_no_query_is_dropped() {
        assert_eq!(
            reply(None, None, b"not a dns message at all"),
            None,
            "case a message that is no DNS message: expected nothing back"
        );
        let mut packet = Packet::new_query(11);
        for index in 0..=MAX_QUESTIONS_PER_MESSAGE {
            let name = format!("name-{index}.localhost");
            packet.questions.push(Question::new(
                Name::new(&name).expect("the name is a name").into_owned(),
                QTYPE::TYPE(TYPE::A),
                QCLASS::CLASS(::simple_dns::CLASS::IN),
                false,
            ));
        }
        let asked = packet.build_bytes_vec().expect("the query is built");
        assert_eq!(
            reply(None, None, &asked),
            None,
            "case a message asking more questions than the server answers: expected nothing back"
        );
    }

    /// RULE: a query carried on a CONNECTION is answered out of the same reading a datagram's
    /// is, framed by the two-byte length prefix, one message after another.
    #[tokio::test]
    async fn a_connection_carries_each_query_framed_by_its_length() {
        use ::tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let (mut client, mut served) = ::tokio::io::duplex(4096);
        let serving = ::tokio::spawn(async move {
            carry_connection(None, None, &mut served).await;
        });
        let asked = query("localhost", QTYPE::TYPE(TYPE::A));
        let length = u16::try_from(asked.len()).expect("a short query");
        for _one in 0..2 {
            client
                .write_all(&length.to_be_bytes())
                .await
                .expect("the prefix is written");
            client.write_all(&asked).await.expect("the query is written");
        }
        let mut answered: Vec<Vec<u8>> = Vec::new();
        for _one in 0..2 {
            let mut prefix = [0_u8; 2];
            client
                .read_exact(&mut prefix)
                .await
                .expect("the reply's length prefix is read");
            let mut message = vec![0_u8; usize::from(u16::from_be_bytes(prefix))];
            client
                .read_exact(&mut message)
                .await
                .expect("the reply is read");
            answered.push(message);
        }
        drop(client);
        let _ = serving.await;
        for (index, message) in answered.iter().enumerate() {
            let parsed = Packet::parse(message)
                .unwrap_or_else(|error| panic!("case reply {index}: the reply parses: {error}"));
            assert_eq!(
                parsed.rcode(),
                RCODE::NoError,
                "case reply {index}: expected the name to be answered, got {:?}",
                parsed.rcode()
            );
        }
    }
}
