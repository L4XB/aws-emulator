// SPDX-License-Identifier: CC0-1.0

//! The HOST a broker publishes a TLS endpoint under: a host the CERTIFICATE that endpoint
//! presents names.
//!
//! RULE: an endpoint published for a data plane served over TLS is dialled AND verified as
//! given, so the host it names has to be one the certificate presented there carries as a
//! subjectAltName — otherwise a client that checks the server's identity against the very host
//! the control plane told it to dial rejects the connection, which is the one thing a published
//! TLS endpoint must never be. Amazon MQ serves this by issuing each broker a certificate for
//! the broker's own endpoint host; the sockets this emulator opens all present the ONE
//! certificate the core made for this process, so the host a broker publishes is read off THAT
//! certificate.
//!
//! WHICH host is announced at all is not this module's question: it is the workspace's one
//! reading of the host a dialable plane is announced under
//! (`::service_common::data_plane_addressing::announced_dialable_authority`) — the name RFC 6761
//! reserves for the loopback interface for a socket bound there, and the address as REACHED for
//! a socket bound on an address an operator chose, because a client off this machine that
//! resolved a loopback name would reach its own machine instead. What this module adds is the
//! one condition a TLS endpoint puts on that announcement: the name is published only where the
//! certificate really carries it, and the address the socket is bound on is published where it
//! does not.
//!
//! The names are read from the certificate itself ([`::emulator_server::TlsCertificateAuthority`],
//! the one every listener of this process presents) rather than assumed, so a broker publishes
//! whatever name that certificate really carries and a certificate carrying none leaves the
//! endpoint published at the socket's own address — which is still an address the socket
//! answers at, and all a client that verifies nothing needs.

use ::std::sync::OnceLock;

use ::x509_cert::der::Decode as _;
use ::x509_cert::ext::pkix::name::GeneralName;
use ::x509_cert::ext::pkix::SubjectAltName;

/// The object identifier of the `subjectAltName` extension, RFC 5280 section 4.2.1.6.
const SUBJECT_ALT_NAME_OID: &str = "2.5.29.17";

/// The host a plane served on the socket bound at `bind_host` publishes.
///
/// Two readings, in this order:
///
/// * the workspace's own reading of the host a DIALABLE plane is announced under
///   (`::service_common::data_plane_addressing::announced_dialable_authority`): a socket bound on
///   the LOOPBACK interface is announced under the name RFC 6761 reserves for that interface,
///   which every resolver answers with it and a client can carry in a TLS `server_name`, while a
///   socket bound on an address an OPERATOR chose is announced as reached — folding that one to a
///   loopback name would send a client off this machine to its own machine instead;
/// * and then this module's refinement: the announced NAME is published only where the
///   certificate the socket presents really carries it, because a published TLS endpoint is
///   verified as well as dialled. Where it does not, the address the socket is bound on is
///   published, which is still an address that socket answers at.
///
/// `bind_host` is the core's own reading of where the listener is dialable
/// (`::service_common::data_plane_addressing::listener_authority`), so the answer is always a host
/// this process answers on.
pub fn tls_identified_host(bind_host: &str) -> String {
    let announced =
        ::service_common::data_plane_addressing::announced_dialable_authority(bind_host);
    let announced = ::service_common::data_plane_addressing::host_only(&announced);
    match certificate_names(announced) {
        true => announced.to_string(),
        false => bind_host.to_string(),
    }
}

/// Whether the certificate every listener of this process presents carries `host` as a
/// subjectAltName dNSName, which is what a client matching the host it dialled against that
/// certificate looks for (RFC 6125 section 6.4, case-insensitive).
fn certificate_names(host: &str) -> bool {
    static CARRIED: OnceLock<Vec<String>> = OnceLock::new();
    let carried = CARRIED.get_or_init(|| {
        certificate_dns_names()
            .into_iter()
            .map(|name| name.to_ascii_lowercase())
            .collect()
    });
    carried.contains(&host.to_ascii_lowercase())
}

/// The subjectAltName dNSName entries of the certificate every listener of this process
/// presents; none for a certificate this process could not read its own names off.
fn certificate_dns_names() -> Vec<String> {
    let der = ::emulator_server::TlsCertificateAuthority::for_this_process().der();
    dns_names_of(der.as_ref())
}

/// The dNSName entries `der` carries in its subjectAltName extension (RFC 5280 section
/// 4.2.1.6), in the order the certificate lists them; none for a certificate that carries no
/// such extension or that does not parse at all.
fn dns_names_of(der: &[u8]) -> Vec<String> {
    let Ok(certificate) = ::x509_cert::Certificate::from_der(der) else {
        return Vec::new();
    };
    let Some(carried) = certificate
        .tbs_certificate
        .extensions
        .iter()
        .flatten()
        .find(|extension| extension.extn_id.to_string() == SUBJECT_ALT_NAME_OID)
    else {
        return Vec::new();
    };
    let Ok(names) = SubjectAltName::from_der(carried.extn_value.as_bytes()) else {
        return Vec::new();
    };
    names
        .0
        .iter()
        .filter_map(|name| match name {
            GeneralName::DnsName(dns) => Some(dns.to_string()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the host a broker publishes a TLS endpoint under is the host the workspace
    /// announces that socket under, and that name is taken only where the certificate presented
    /// there carries it — so a socket bound on the LOOPBACK interface publishes the name every
    /// resolver answers with it and the certificate names, and a socket bound on an address an
    /// OPERATOR chose publishes that address, which is the one spelling of it a client off this
    /// machine can reach.
    #[test]
    fn the_published_host_is_the_announced_one_the_certificate_names() {
        let carried = certificate_dns_names();
        // (case, the host the core bound, the host published — `None` where what is asserted is
        // that it is a name the certificate carries for that interface rather than one literal)
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("an IPv4 loopback bind", "127.0.0.1", None),
            ("another address of the loopback block", "127.0.0.2", None),
            ("an IPv6 loopback bind", "[::1]", None),
            // An address an operator chose: folding it to a name of the loopback interface
            // would send a client off this machine to its own machine instead.
            ("an operator's routable bind", "192.168.1.5", Some("192.168.1.5")),
            ("another routable bind", "10.0.1.7", Some("10.0.1.7")),
            // A name an operator serves this emulator under is already a name, and the
            // certificate carries none of it, so it stands as it is.
            (
                "a name an operator serves this emulator under",
                "emulator.example",
                Some("emulator.example"),
            ),
            ("no address at all", "", Some("")),
        ];
        for (case, bind_host, expected) in rows {
            let published = tls_identified_host(bind_host);
            match expected {
                Some(expected) => assert_eq!(
                    &published, expected,
                    "case {case:?}: expected the bind host {expected:?} to be published as it \
                     stands, got {published:?}"
                ),
                None => {
                    assert!(
                        carried.contains(&published)
                            || &published == bind_host,
                        "case {case:?}: expected a host the certificate names (one of \
                         {carried:?}) or the bound address {bind_host:?}, got {published:?}"
                    );
                    assert!(
                        ::service_common::data_plane_addressing::names_the_loopback_interface(
                            &published
                        ),
                        "case {case:?}: expected a host naming the interface the socket is bound \
                         on, got {published:?}"
                    );
                }
            }
        }
    }

    /// RULE (the half the certificate decides): a host is published as a NAME only where the
    /// certificate presented there carries it, which is what a client matching the host it
    /// dialled against that certificate looks for.
    #[test]
    fn only_a_name_the_certificate_carries_is_published() {
        for name in certificate_dns_names() {
            assert!(
                certificate_names(&name) && certificate_names(&name.to_ascii_uppercase()),
                "expected the certificate's own name {name:?} to be read as carried, in either \
                 case"
            );
        }
        for absent in ["broker.example", "b-0123.mq.us-west-2.amazonaws.com", ""] {
            assert!(
                !certificate_names(absent),
                "expected {absent:?} not to be read as a name the certificate carries"
            );
        }
    }

    /// A certificate this reading cannot parse, and one carrying no subjectAltName at all,
    /// yield no names rather than a host nothing answers at.
    #[test]
    fn a_certificate_without_readable_names_yields_none() {
        for (case, der) in [
            ("no certificate at all", Vec::new()),
            ("bytes that are no certificate", b"not a certificate".to_vec()),
        ] {
            let names = dns_names_of(&der);
            assert!(
                names.is_empty(),
                "case {case:?}: expected no names, got {names:?}"
            );
        }
    }
}
