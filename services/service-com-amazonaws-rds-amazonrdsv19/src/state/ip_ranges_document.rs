// SPDX-License-Identifier: CC0-1.0

//! The published IP-RANGE document, `ip-ranges.json`: which address ranges each Region's
//! services answer on.
//!
//! It is not an API operation and no model covers it — it is a static HTTPS document, fetched
//! with a plain `GET` and no credential — but a client reads it for a reason this emulator has
//! to answer: "we recommend that you download ip-ranges.json, which includes IP address ranges
//! for all Amazon Web Services services" is the step a caller takes before it writes a
//! security-group rule or an egress allow-list that lets it REACH those services. A client
//! that cannot fetch it has nothing to build that rule from, and one that fetched AWS's own
//! copy would build a rule naming addresses nothing in this emulator answers on.
//!
//! So the ranges this document publishes are the ones THIS emulator's endpoints answer on
//! ([`served_prefixes`]), read off the interface its listeners are bound on
//! (`emulator_server::bind_address_from_env`) rather than written out: an allow-list built from
//! this document admits exactly the traffic that reaches the services it labels. Each prefix is
//! published once per Region of the Region catalog this emulator serves
//! (`emulator_telemetry::policy::KNOWN_REGIONS`) and under each service code that answers at it
//! ([`SERVICE_CODES`]), which is how AWS publishes one prefix under `AMAZON` and under the
//! service's own code at the same time.
//!
//! The document is PUBLISHED once: `syncToken` is "the publication time, in Unix epoch time
//! format" and `createDate` is the same instant written out, so two fetches of it answer the
//! same bytes — a client comparing the token across fetches is told the document has not been
//! republished, which is what the token is for. The instant is this process's own first
//! publication of it ([`published_at`]).

use ::std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use ::std::sync::OnceLock;
use ::std::time::SystemTime;

/// The path the document is published at, under the host that serves it.
pub const IP_RANGES_PATH: &str = "/ip-ranges.json";

/// The host AWS publishes it at.
pub const IP_RANGES_HOST: &str = "ip-ranges.amazonaws.com";

/// The service codes each published prefix is labelled with.
///
/// `AMAZON` is the set every AWS address belongs to — the document publishes each prefix under
/// it beside the code of the service that answers there — and `RDS` is the code a client
/// building a rule for a database endpoint filters on. One prefix therefore appears under both,
/// exactly as a prefix of AWS's own document does.
const SERVICE_CODES: [&str; 2] = ["AMAZON", "RDS"];

/// How `createDate` is written: `YYYY-MM-DD-HH-MM-SS`, the form the document publishes it in.
const CREATE_DATE_FORMAT: &str = "%Y-%m-%d-%H-%M-%S";

/// The instant this process published the document, set on the first fetch and never again.
static PUBLISHED_AT: OnceLock<SystemTime> = OnceLock::new();

/// That instant, as the seconds since the Unix epoch `syncToken` carries.
fn published_at() -> u64 {
    PUBLISHED_AT
        .get_or_init(SystemTime::now)
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since_epoch| since_epoch.as_secs())
}

/// The document as the bytes a fetch answers with: the envelope `syncToken`, `createDate`,
/// `prefixes` and `ipv6_prefixes`, each entry carrying its own Region, service code and network
/// border group.
pub fn ip_ranges_document() -> String {
    let published = published_at();
    let created = ::chrono::DateTime::<::chrono::Utc>::from(
        SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(published),
    )
    .format(CREATE_DATE_FORMAT)
    .to_string();
    let (v4, v6) = served_prefixes();
    let mut prefixes = Vec::new();
    let mut ipv6_prefixes = Vec::new();
    for region in ::emulator_telemetry::policy::KNOWN_REGIONS {
        for service in SERVICE_CODES {
            prefixes.push(::serde_json::json!({
                "ip_prefix": v4,
                "region": region,
                "service": service,
                // "The name of the network border group", which for a Region's own addresses
                // is that Region.
                "network_border_group": region,
            }));
            ipv6_prefixes.push(::serde_json::json!({
                "ipv6_prefix": v6,
                "region": region,
                "service": service,
                "network_border_group": region,
            }));
        }
    }
    ::serde_json::json!({
        "syncToken": published.to_string(),
        "createDate": created,
        "prefixes": prefixes,
        "ipv6_prefixes": ipv6_prefixes,
    })
    .to_string()
}

/// The two prefixes this emulator's endpoints answer on, as `(IPv4, IPv6)` CIDR blocks.
///
/// Read off the interface the listeners are BOUND on: a bind naming one address publishes that
/// address's own single-host block, which is the whole of what answers there. A wildcard bind,
/// a bind this process cannot read, and the family the bind does not name are closed by the
/// loopback host of that family — every caller of such a process still reaches it there — so
/// each family publishes a block that parses in its own family and nothing is invented.
fn served_prefixes() -> (String, String) {
    let bound = ::emulator_server::bind_address_from_env().ok();
    let v4 = match bound {
        Some(IpAddr::V4(address)) if !address.is_unspecified() => address,
        _ => Ipv4Addr::LOCALHOST,
    };
    let v6 = match bound {
        Some(IpAddr::V6(address)) if !address.is_unspecified() => address,
        _ => Ipv6Addr::LOCALHOST,
    };
    (format!("{v4}/32"), format!("{v6}/128"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the document carries the published envelope, and every entry of both prefix lists
    /// carries a CIDR of its own address family beside its Region, an upper-case service code
    /// and its network border group.
    #[test]
    fn every_published_prefix_parses_in_its_own_family() {
        let document: ::serde_json::Value = ::serde_json::from_str(&ip_ranges_document())
            .expect("the published document is JSON");
        let token = document["syncToken"].as_str().expect("a syncToken");
        assert!(
            token.chars().all(|character| character.is_ascii_digit()) && !token.is_empty(),
            "the syncToken is the publication time in epoch seconds, got {token:?}"
        );
        let created = document["createDate"].as_str().expect("a createDate");
        assert_eq!(
            created.len(),
            "YYYY-MM-DD-HH-MM-SS".len(),
            "createDate is written YYYY-MM-DD-HH-MM-SS, got {created:?}"
        );

        // (case, the member the entry's CIDR is under, whether it is IPv6)
        let lists = [
            ("prefixes", "ip_prefix", false),
            ("ipv6_prefixes", "ipv6_prefix", true),
        ];
        for (list, member, expects_v6) in lists {
            let entries = document[list].as_array().expect("a prefix list");
            assert!(
                !entries.is_empty(),
                "case {list:?}: the document publishes at least one prefix"
            );
            for entry in entries {
                let prefix = entry[member].as_str().unwrap_or_else(|| {
                    panic!("case {list:?}: an entry carries {member}, got {entry}")
                });
                let (address, bits) = prefix
                    .split_once('/')
                    .unwrap_or_else(|| panic!("case {list:?}: {prefix:?} is a CIDR block"));
                let parsed: IpAddr = address
                    .parse()
                    .unwrap_or_else(|_| panic!("case {list:?}: {address:?} is an address"));
                assert_eq!(
                    parsed.is_ipv6(),
                    expects_v6,
                    "case {list:?}: {prefix:?} is in the list of its own address family"
                );
                assert!(
                    bits.parse::<u8>().is_ok_and(|bits| bits
                        <= if expects_v6 { 128 } else { 32 }),
                    "case {list:?}: {prefix:?} carries a prefix length of its family"
                );
                let service = entry["service"].as_str().unwrap_or_else(|| {
                    panic!("case {list:?}: an entry carries a service, got {entry}")
                });
                assert_eq!(
                    service,
                    service.to_ascii_uppercase(),
                    "case {list:?}: the service code is upper case, got {service:?}"
                );
                let region = entry["region"].as_str().unwrap_or_else(|| {
                    panic!("case {list:?}: an entry carries a region, got {entry}")
                });
                assert_eq!(
                    entry["network_border_group"].as_str(),
                    Some(region),
                    "case {list:?}: a Region's own addresses are in that Region's border \
                     group, got {entry}"
                );
            }
        }
    }

    /// RULE: the document is PUBLISHED once — two fetches answer the same bytes, so a client
    /// comparing `syncToken` is told it has not been republished.
    #[test]
    fn two_fetches_answer_the_same_document() {
        let first = ip_ranges_document();
        let second = ip_ranges_document();
        assert_eq!(
            first, second,
            "the published document does not change between fetches"
        );
    }
}
