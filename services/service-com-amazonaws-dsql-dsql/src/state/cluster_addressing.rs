// SPDX-License-Identifier: CC0-1.0

//! WHERE a cluster's connection endpoints are ANNOUNCED — the value `CreateCluster`
//! publishes and every read of that cluster reports, and the VPC connection endpoint
//! `GetVpcEndpointServiceName` reports beside the endpoint service's name.
//!
//! `Endpoint` is "The connection endpoint for the created cluster"
//! (`smithy_query(query="operation", operation="CreateCluster")`) and `ClusterVpcEndpoint`
//! is "The VPC connection endpoint for the cluster": neither is a label a client only reads,
//! but a host it then DIALS to reach that cluster's data plane. So neither may name anything
//! outside this emulator — a name in a zone Amazon Web Services publishes its own endpoints
//! in ([`addressing::AWS_ENDPOINT_DNS_SUFFIXES`]) resolves nowhere near this process or,
//! worse, at genuine infrastructure, so a client handed one leaves the emulated environment
//! carrying the credentials it holds and reaches no cluster at all.
//!
//! What the two members differ in is WHOSE name they are. The cluster's own `endpoint` is the
//! address this process answers its data plane on, so it is the host of the one endpoint it
//! serves its whole surface at ([`addressing::served_endpoint_authority`]) and nothing built
//! around the cluster. A cluster's VPC CONNECTION endpoint is the private access path to that
//! ONE cluster, and Amazon Web Services gives each of them a DNS name of its own: the
//! cluster's identifier as the leading label, then the `dsql-` label carrying the very
//! endpoint-service suffix the same reply's `serviceName` carries, then the cluster's Region.
//! So that is what [`cluster_vpc_endpoint`] renders — one name per cluster, derived from the
//! stored cluster and from nothing of the call, so two reads of one cluster agree and no two
//! clusters are reported under one host.
//!
//! The ZONE such a name is composed in is this emulator's to choose, and it is the one it may
//! announce a name of its own in ([`announced_zone`]): the name an operator serves this
//! emulator under, or — for a process reached at an address literal, at a host of Amazon Web
//! Services' own, or at no endpoint at all — the zone RFC 6761 reserves for the loopback
//! interface ([`addressing::LOOPBACK_ZONE`]), which "any names falling within '.localhost.'"
//! belong to as well. That is the interface the core binds every listener it opens on, the
//! cluster's own PostgreSQL listener included, so the name resolves to the interface this
//! emulator is answering that cluster on ([`addressing::names_the_loopback_interface`]) rather
//! than to anything of Amazon Web Services'.
//!
//! The member is a HOSTNAME and nothing else — no scheme, no path and no port, which is also
//! all `Endpoint`'s and `ClusterVpcEndpoint`'s `^[a-zA-Z0-9.-]+$` admit
//! ([`is_endpoint_host`]) — so a client dials it on the database's own port, exactly as it
//! does the name Amazon Web Services publishes. WHICH port the core assigned a cluster's
//! listener is read off the plane the store holds beside the cluster record
//! ([`crate::state::ClusterDataPlane::served_endpoint`]), since no member of this reply can
//! carry one.
//!
//! What neither host carries is the endpoint service's NAME: which endpoint service fronts a
//! cluster is `com.amazonaws.{region}.dsql-{suffix}` and not a host at all
//! ([`crate::state::vpc_endpoint_service_name`]), and the two readings share the cluster's one
//! stored suffix so the two members of one reply name one endpoint service.
//!
//! Nothing of a REQUEST moves either answer: where this emulator is served is a property of
//! the PROCESS and not of the host a request happened to carry, and the cluster's identifier,
//! suffix and Region are read off the stored cluster — so the address the create publishes and
//! the name every later read reports cannot drift from one another.

use ::service_common::data_plane_addressing as addressing;

/// The DNS name a cluster's own data-plane endpoint is announced at, for the emulator serving
/// `ctx`: the host of the one endpoint this process answers on, with no port and no path
/// ([`announced_host`]).
///
/// The reading for the address of the cluster's own DATA PLANE — `CreateCluster`'s and
/// `GetCluster`'s `endpoint`, the host a client opens a database session on — so the address
/// the create publishes cannot drift onto one this process does not answer on. A cluster's
/// VPC connection endpoint is the cluster's OWN name and is composed there instead
/// ([`cluster_vpc_endpoint`]).
///
/// What it is read from is the tree's one statement of where this emulator answers
/// ([`::smithy_server_runtime::OperationContext::endpoint`], "the base URL a later request
/// addresses… Callers send normally signed requests to it"), so this service states no
/// second rule for it.
#[must_use]
pub fn cluster_endpoint(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    announced_host(ctx.endpoint().as_str())
}

/// The host a cluster is announced at for an emulator whose own endpoint is `served_base`:
/// the authority that base names ([`addressing::served_endpoint_authority`]) without its
/// port ([`addressing::host_only`]), because the member carries a name a client dials on the
/// database's own port rather than an address carrying one.
///
/// An emulator that is served on no endpoint at all (one embedded in another process, whose
/// base names a host RFC 6761 reserves against resolution), and one reached at an address no
/// client can dial a cluster at ([`is_dialable_host`] — a bracketed IPv6 literal, which no
/// hostname member can carry, or a wildcard address naming no one interface), announce the
/// loopback zone instead ([`addressing::LOOPBACK_ZONE`]) — the interface the core binds its
/// listeners on, and the only name left that leads back here.
#[must_use]
pub fn announced_host(served_base: &str) -> String {
    let served = addressing::served_endpoint_authority(served_base).unwrap_or_default();
    let host = addressing::host_only(&served);
    if is_dialable_host(host) {
        return host.to_string();
    }
    addressing::LOOPBACK_ZONE.to_string()
}

/// Whether `value` is a host `Endpoint`'s `^[a-zA-Z0-9.-]+$` admits
/// (`smithy_query(query="shape", shape="Endpoint")`), which `ClusterVpcEndpoint` — the member
/// `GetVpcEndpointServiceName` reports a cluster's VPC connection endpoint in — declares too.
#[must_use]
pub fn is_endpoint_host(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-'))
}

/// The DNS ZONE this emulator may announce a name of its OWN in, read off the endpoint it is
/// served at ([`addressing::announced_zone_of_authority`]): the name an operator serves it
/// under, or the zone RFC 6761 reserves for the loopback interface
/// ([`addressing::LOOPBACK_ZONE`]) for a process reached at an address literal, at a host
/// Amazon Web Services publishes its own endpoints at, or at no endpoint at all.
///
/// The one reading of it for this service, so every name it composes for a cluster sits in
/// one zone.
#[must_use]
pub fn announced_zone(served_base: &str) -> String {
    let served = addressing::served_endpoint_authority(served_base).unwrap_or_default();
    addressing::announced_zone_of_authority(&served)
}

/// The VPC CONNECTION endpoint of the cluster `identifier`, for the emulator serving `ctx`
/// ([`vpc_endpoint_host`]): `region` is the cluster's own Region and `endpoint_service_suffix`
/// the suffix it was minted with ([`crate::state::Cluster::vpc_endpoint_service_suffix`]),
/// which is the same one [`crate::state::vpc_endpoint_service_name`] names its endpoint
/// service by.
#[must_use]
pub fn cluster_vpc_endpoint(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    identifier: &str,
    region: &str,
    endpoint_service_suffix: &str,
) -> String {
    vpc_endpoint_host(
        ctx.endpoint().as_str(),
        identifier,
        region,
        endpoint_service_suffix,
    )
}

/// The VPC CONNECTION endpoint of ONE cluster: that cluster's identifier as the leading DNS
/// label, the `dsql-` label carrying its own endpoint-service suffix, its Region, and the zone
/// an emulator served at `served_base` may announce a name of its own in
/// ([`announced_zone`]) — `{identifier}.dsql-{suffix}.{region}.{zone}`.
///
/// `ClusterVpcEndpoint` is "The VPC connection endpoint for the cluster"
/// (`smithy_query(query="doc", shape="GetVpcEndpointServiceNameOutput",
/// member="clusterVpcEndpoint")`): the name a client in the VPC dials to reach THAT cluster,
/// so it has to name the cluster it is the connection endpoint FOR — a client keys its
/// connection configuration by it and presigns its auth tokens against it, and two clusters
/// reported under one host are two clusters a client cannot tell apart. So every label of it
/// is read off the stored cluster, and nothing of it off the call.
///
/// It still leads back HERE: the zone is never one Amazon Web Services publishes its own
/// endpoints in, and the loopback zone it falls back to is the interface the core binds a
/// cluster's own PostgreSQL listener on — which is where this emulator is answering that
/// cluster, on the port the plane beside the cluster record reports.
///
/// Every label a value reaches this name through is folded to one a DNS label admits
/// ([`addressing::dns_label`]), so a Region a request named cannot move the authority the
/// member reports; a cluster holding no endpoint-service suffix is named under the bare `dsql`
/// label, which is the same name family with nothing to qualify it.
#[must_use]
pub fn vpc_endpoint_host(
    served_base: &str,
    identifier: &str,
    region: &str,
    endpoint_service_suffix: &str,
) -> String {
    let suffix = addressing::dns_label(endpoint_service_suffix);
    let service_label = match suffix.is_empty() {
        true => SERVICE_LABEL.to_string(),
        false => format!("{SERVICE_LABEL}-{suffix}"),
    };
    let labels = [
        addressing::dns_label(identifier),
        service_label,
        addressing::dns_label(region),
        announced_zone(served_base),
    ];
    labels
        .into_iter()
        .filter(|label| !label.is_empty())
        .collect::<Vec<String>>()
        .join(".")
}

/// The label that names this service inside a cluster's own DNS name, which is the service's
/// endpoint prefix and the label `ServiceName`'s `^com\.amazonaws\.[a-z0-9-]+\.dsql[a-z0-9-]*$`
/// carries the per-cluster endpoint-service suffix after.
const SERVICE_LABEL: &str = "dsql";

/// Whether `host` is an address this emulator can ANNOUNCE for a client to dial: a host
/// `ClusterVpcEndpoint`'s and `Endpoint`'s pattern admits ([`is_endpoint_host`]), naming
/// neither an endpoint of Amazon Web Services' own
/// ([`addressing::addresses_an_aws_endpoint`]) nor every interface at once.
///
/// A wildcard bind (`0.0.0.0`, `::`) is the address of no single interface, so it is the one
/// address literal a listener reports that names nowhere to connect to.
#[must_use]
pub fn is_dialable_host(host: &str) -> bool {
    is_endpoint_host(host)
        && !addressing::addresses_an_aws_endpoint(host)
        && !host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_unspecified())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cluster identifier of the form `ClusterId`'s `^[a-z0-9]{26}$` admits, and another, so
    /// no row below depends on one draw.
    const FIRST_CLUSTER: &str = "01m93hacn8xtx3p0wr6fwq7r0x";
    const SECOND_CLUSTER: &str = "abcdefghijklmnopqrstuvwxyz";

    /// RULE: the announced host is the host this emulator is served at, whatever form its
    /// endpoint takes — never a port, a scheme, a host no hostname member can carry, or a
    /// host Amazon Web Services publishes its own endpoints at.
    ///
    /// The rows span the forms an endpoint base takes: a loopback literal with a port, a
    /// name with another port, a name with no port, a routable address, a wildcard address
    /// (which names no one interface), a bracketed IPv6 literal (which no hostname member can
    /// carry), the base of an emulator served on no port at all, and a base in a zone Amazon
    /// Web Services serves.
    #[test]
    fn the_announced_host_is_the_host_this_emulator_is_served_at() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the base this emulator is served at, the host it announces)
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", "127.0.0.1"),
            ("a name with a port", "https://localhost:39355", "localhost"),
            ("a name with no port", "https://emulator-host", "emulator-host"),
            ("a routable address", "https://198.51.100.7:8443", "198.51.100.7"),
            ("a wildcard address", "https://0.0.0.0:9297", loopback),
            ("a bracketed IPv6 literal", "https://[::1]:8443", loopback),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                loopback,
            ),
            (
                "a base in a zone Amazon Web Services serves",
                "https://dsql.us-west-2.on.aws",
                loopback,
            ),
        ];
        for (case, base, want) in rows {
            let announced = announced_host(base);
            assert_eq!(
                announced, *want,
                "case {case:?}: expected {want:?}, got {announced:?}"
            );
            assert!(
                is_endpoint_host(&announced),
                "case {case:?}: {announced:?} must satisfy Endpoint's pattern"
            );
        }
    }

    /// RULE: `Endpoint`'s pattern admits a hostname and nothing else — not a port, not a
    /// scheme, not a path, and not the brackets an IPv6 literal is written in.
    #[test]
    fn the_endpoint_pattern_admits_a_hostname_and_nothing_else() {
        // (case, the value, whether the pattern admits it)
        let rows: &[(&str, &str, bool)] = &[
            ("a loopback literal", "127.0.0.1", true),
            ("the loopback zone", "localhost", true),
            ("a hyphenated name", "emulator-host.internal", true),
            ("a host carrying a port", "127.0.0.1:9297", false),
            ("a bracketed IPv6 literal", "[::1]", false),
            ("a URL", "https://127.0.0.1:9297", false),
            ("a host carrying userinfo", "user@127.0.0.1", false),
            ("nothing at all", "", false),
        ];
        for (case, value, want) in rows {
            let admitted = is_endpoint_host(value);
            assert_eq!(
                admitted, *want,
                "case {case:?}: expected {want:?} for {value:?}, got {admitted:?}"
            );
        }
    }

    /// RULE: a cluster's VPC connection endpoint is the cluster's OWN name — its identifier as
    /// the leading label, its endpoint-service suffix on the `dsql-` label, its Region, and
    /// the zone this emulator may announce a name of its own in.
    ///
    /// The rows span what the rule generalises over: two clusters (so the name follows the
    /// cluster), the Regions a cluster is minted in, the suffixes it can carry (a drawn one, a
    /// cluster holding none, and one spelled with characters no DNS label admits) and — in the
    /// loop below — every base this emulator can be served at.
    #[test]
    fn a_clusters_vpc_endpoint_is_the_name_of_that_cluster() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the cluster, its Region, its endpoint-service suffix, the labels it is named
        // by ahead of the zone)
        let clusters: &[(&str, &str, &str, &str, String)] = &[
            (
                "a cluster in its own Region",
                FIRST_CLUSTER,
                "us-east-1",
                "7cwu",
                format!("{FIRST_CLUSTER}.dsql-7cwu.us-east-1"),
            ),
            (
                "another cluster of the same Region",
                SECOND_CLUSTER,
                "us-east-1",
                "x1y2",
                format!("{SECOND_CLUSTER}.dsql-x1y2.us-east-1"),
            ),
            (
                "a cluster of another Region",
                FIRST_CLUSTER,
                "ap-southeast-2",
                "7cwu",
                format!("{FIRST_CLUSTER}.dsql-7cwu.ap-southeast-2"),
            ),
            (
                "a cluster holding no endpoint-service suffix",
                FIRST_CLUSTER,
                "eu-west-1",
                "",
                format!("{FIRST_CLUSTER}.dsql.eu-west-1"),
            ),
            (
                "a Region and a suffix carrying a host delimiter",
                FIRST_CLUSTER,
                "eu:west/1",
                "a:b",
                format!("{FIRST_CLUSTER}.dsql-a-b.eu-west-1"),
            ),
        ];
        // (case, the base this emulator is served at, the zone it announces its names in)
        let bases: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", loopback),
            ("the loopback name", "https://localhost:39355", loopback),
            ("a name an operator serves it under", "https://emulator.test:39355", "emulator.test"),
            ("a routable address", "https://198.51.100.7:8443", loopback),
            ("a bracketed IPv6 literal", "https://[::1]:8443", loopback),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                loopback,
            ),
            (
                "a base in a zone Amazon Web Services serves",
                "https://dsql.us-west-2.on.aws",
                loopback,
            ),
        ];
        for (base_case, base, zone) in bases {
            for (cluster_case, identifier, region, suffix, labels) in clusters {
                let case = format!("{cluster_case:?} served at {base_case:?}");
                let host = vpc_endpoint_host(base, identifier, region, suffix);
                // The cluster's own labels, in the zone this emulator announces names in.
                let want = format!("{labels}.{zone}");
                assert_eq!(host, want, "case {case}: expected {want:?}, got {host:?}");
                // The cluster is the leading label, which is what names the cluster the
                // member is the connection endpoint for.
                assert_eq!(
                    host.split('.').next(),
                    Some(*identifier),
                    "case {case}: the leading label must be the cluster {identifier:?}, got \
                     {host:?}"
                );
                assert!(
                    is_endpoint_host(&host),
                    "case {case}: {host:?} must satisfy ClusterVpcEndpoint's pattern"
                );
                assert!(
                    !addressing::addresses_an_aws_endpoint(&host),
                    "case {case}: {host:?} must name no endpoint of Amazon Web Services' own"
                );
                // And the name leads back here: a name under the zone the loopback interface
                // owns, or the one an operator serves this emulator under.
                assert!(
                    addressing::names_the_loopback_interface(&host)
                        || host.ends_with(&format!(".{zone}")),
                    "case {case}: {host:?} must be a name in the zone {zone:?} this emulator \
                     answers in"
                );
            }
        }
    }

    /// RULE (invariant): the name is read off the CLUSTER, so it does not move with the call —
    /// two readings of one cluster at one base agree, and two clusters are never announced
    /// under one host.
    #[test]
    fn two_readings_of_one_cluster_agree_and_two_clusters_differ() {
        let base = "https://127.0.0.1:9297";
        for (case, region, suffix) in [
            ("the cluster's own Region", "us-east-1", "7cwu"),
            ("another Region", "us-gov-west-1", "0q9z"),
        ] {
            let first = vpc_endpoint_host(base, FIRST_CLUSTER, region, suffix);
            let again = vpc_endpoint_host(base, FIRST_CLUSTER, region, suffix);
            let other = vpc_endpoint_host(base, SECOND_CLUSTER, region, suffix);
            assert_eq!(
                first, again,
                "case {case:?}: two readings of one cluster must agree, got {first:?} then \
                 {again:?}"
            );
            assert_ne!(
                first, other,
                "case {case:?}: two clusters must not share a host, both got {first:?}"
            );
        }
    }

    /// RULE: an address this emulator may announce for a client to dial is one the member's
    /// pattern admits, that names no endpoint of Amazon Web Services' own and that names one
    /// interface rather than every interface at once.
    #[test]
    fn only_an_address_a_client_can_dial_is_announced() {
        // (case, the value, whether it may be announced)
        let rows: &[(&str, &str, bool)] = &[
            ("a loopback literal", "127.0.0.1", true),
            ("the loopback zone", "localhost", true),
            ("a routable address", "198.51.100.7", true),
            ("the IPv4 wildcard bind", "0.0.0.0", false),
            ("the IPv6 wildcard bind", "::", false),
            ("a bracketed IPv6 literal", "[::1]", false),
            ("a host carrying a port", "127.0.0.1:9297", false),
            ("an endpoint of Amazon Web Services' own", "dsql.us-west-2.on.aws", false),
            ("nothing at all", "", false),
        ];
        for (case, value, want) in rows {
            let announceable = is_dialable_host(value);
            assert_eq!(
                announceable, *want,
                "case {case:?}: expected {want:?} for {value:?}, got {announceable:?}"
            );
        }
    }
}
