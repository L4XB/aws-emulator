// SPDX-License-Identifier: CC0-1.0

//! WHERE a cluster's connection endpoints are ANNOUNCED — the value `CreateCluster`
//! publishes and every read of that cluster reports, and the VPC connection endpoint
//! `GetVpcEndpointServiceName` reports beside the endpoint service's name.
//!
//! `Endpoint` is "The connection endpoint for the created cluster"
//! (`smithy_query(query="operation", operation="CreateCluster")`) and `ClusterVpcEndpoint`
//! is "The VPC connection endpoint for the cluster": neither is a label a client only reads,
//! but a host it then DIALS to reach that cluster's data plane, and an auth token it presigns
//! against. So neither may name anything this process is not reached at — a name in a zone
//! Amazon Web Services publishes its own endpoints in
//! ([`addressing::AWS_ENDPOINT_DNS_SUFFIXES`]) resolves nowhere near this process or, worse, at
//! genuine infrastructure, so a client handed one leaves the emulated environment carrying the
//! credentials it holds and reaches no cluster at all.
//!
//! The two members answer two different questions, and ONE address answers both here:
//!
//! * the cluster's own `endpoint` is the host of the one endpoint this process answers its
//!   whole surface at ([`addressing::announced_dns_host`], [`cluster_endpoint`]) — the member
//!   carries no port, so a client completes it with the database's own, and the address it
//!   dials has to be one this process is reached at;
//! * the cluster's VPC CONNECTION endpoint is the private name a client inside a VPC resolves
//!   and then dials for that cluster ([`cluster_vpc_endpoint`]), which Amazon Web Services
//!   publishes as `{identifier}.dsql-{endpoint-service-suffix}.{region}.on.aws`, a name of its
//!   OWN zone that its own resolvers answer. This process owns no zone and answers no
//!   resolution: a name it composes is asked of the network, which holds no record of it, so a
//!   per-cluster label prepended to ANY zone — the one RFC 6761 reserves for the loopback
//!   interface included, under which only `localhost` itself is resolved — names a host
//!   nothing leads back here, and a client that keys its connection configuration by it,
//!   presigns an auth token against it and dials it reaches nothing at all. So this member
//!   carries the host this deployment IS reached at, the same one the cluster's `endpoint`
//!   carries, and the two members of the reply agree about where to connect.
//!
//! WHICH cluster a connection then reaches is the PORT's to answer, not the host's: the core
//! binds one listener per cluster and assigns each its own port
//! ([`crate::state::cluster_data_plane`]), and that cluster's plane is recorded as answering at
//! the announced host on exactly that port (over `service_common::dialable_data_planes`), so a
//! client of this emulator that takes the published host and the cluster's port reaches the
//! cluster the control plane published them for and no other.
//!
//! Neither value carries a scheme, a path or a PORT, which is all `Endpoint`'s and
//! `ClusterVpcEndpoint`'s `^[a-zA-Z0-9.-]+$` admit ([`is_endpoint_host`]) — so a client dials
//! either on the database's own port, exactly as it does the name Amazon Web Services
//! publishes. WHICH port the core assigned a cluster's listener is read off the plane the
//! store holds beside the cluster record
//! ([`crate::state::ClusterDataPlane::served_endpoint`]), since no member of either reply can
//! carry one.
//!
//! What neither host carries is the endpoint service's NAME: which endpoint service fronts a
//! cluster is `com.amazonaws.{region}.dsql-{suffix}` and not a host at all
//! ([`crate::state::vpc_endpoint_service_name`]), read off the suffix stored with the cluster,
//! so two reads of one cluster name one endpoint service.
//!
//! Nothing of a REQUEST moves either answer: where this emulator is served is a property of
//! the PROCESS, and which cluster a reply is about is read off the STORE — so the address the
//! create publishes and the address every later read reports cannot drift from one another.

use ::service_common::data_plane_addressing as addressing;

/// The DNS name a cluster's own data-plane endpoint is announced at, for the emulator serving
/// `ctx`: the host of the one endpoint this process answers on, with no port and no path
/// ([`announced_host`]).
///
/// The reading for the address of the cluster's own DATA PLANE — `CreateCluster`'s and
/// `GetCluster`'s `endpoint`, the host a client opens a database session on — so the address
/// the create publishes cannot drift onto one this process does not answer on. The cluster's
/// VPC CONNECTION endpoint is answered from this same reading ([`cluster_vpc_endpoint`]).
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
/// the host of the endpoint this process answers on, with no port, because the member carries
/// a name a client dials on the database's own port rather than an address carrying one.
///
/// The workspace's one reading of that question
/// ([`addressing::announced_dns_host`]): an emulator that is served on no endpoint at all (one
/// embedded in another process, whose base names a host RFC 6761 reserves against resolution),
/// and one reached at an address no client can dial a cluster at (a bracketed IPv6 literal,
/// which no hostname member can carry, or a wildcard address naming no one interface), announce
/// the loopback zone instead ([`addressing::LOOPBACK_ZONE`]) — the interface the core binds its
/// listeners on, and the only name left that leads back here.
#[must_use]
pub fn announced_host(served_base: &str) -> String {
    addressing::announced_dns_host(served_base)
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

/// The VPC CONNECTION endpoint a cluster is announced at, for the emulator serving `ctx`: the
/// host of the one endpoint this process answers on ([`announced_host`]), which is the same
/// host the cluster's own `endpoint` carries ([`cluster_endpoint`]).
///
/// `ClusterVpcEndpoint` is "The VPC connection endpoint for the cluster"
/// (`smithy_query(query="doc", shape="GetVpcEndpointServiceNameOutput",
/// member="clusterVpcEndpoint")`): the private name a client in a VPC resolves and then DIALS
/// to reach that cluster, which Amazon Web Services answers in a zone of its own. This
/// deployment has no zone and answers no resolution, so the value it publishes has to be a host
/// it is itself reached at; a per-cluster label prepended to a zone nothing here answers for —
/// however faithfully shaped — names a host that resolves nowhere near this process, and the
/// client that resolves it, presigns an auth token against it and dials it reaches no cluster.
///
/// WHICH cluster a connection reaches is answered by the PORT the core assigned that cluster's
/// own listener ([`crate::state::ClusterDataPlane::served_endpoint`]), which is where the
/// cluster's plane is recorded as answering under this host — no member of this reply can carry
/// a port, so a client reads it from the cluster's plane rather than from the name.
#[must_use]
pub fn cluster_vpc_endpoint(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    cluster_endpoint(ctx)
}

/// Whether `host` is an address this emulator can ANNOUNCE for a client to dial: a host
/// `ClusterVpcEndpoint`'s and `Endpoint`'s pattern admits ([`is_endpoint_host`]), naming
/// neither an endpoint of Amazon Web Services' own nor every interface at once.
///
/// The workspace's one reading of that question
/// ([`addressing::is_announceable_host`]), which admits exactly the hosts those patterns do: a
/// wildcard bind (`0.0.0.0`, `::`) is the address of no single interface, so it is the one
/// address literal a listener reports that names nowhere to connect to.
#[must_use]
pub fn is_dialable_host(host: &str) -> bool {
    addressing::is_announceable_host(host)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// RULE: every address member this service publishes for a cluster — the cluster's own
    /// data-plane `endpoint` and its VPC CONNECTION endpoint alike — is a host this
    /// deployment is REACHED at, never a name composed in a zone nothing here answers for.
    ///
    /// The rows span the forms the base this emulator is served at takes, which is the one
    /// thing either answer is read from: an address literal, the loopback name, a name an
    /// operator serves it under, a routable address, a wildcard bind, a bracketed IPv6
    /// literal, no endpoint at all, and a base in a zone Amazon Web Services serves.
    #[test]
    fn a_clusters_vpc_endpoint_is_a_host_this_emulator_is_reached_at() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the base this emulator is served at, the host it announces a cluster at)
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", "127.0.0.1"),
            ("the loopback name", "https://localhost:39355", "localhost"),
            (
                "a name an operator serves it under",
                "https://emulator.test:39355",
                "emulator.test",
            ),
            (
                "a routable address",
                "https://198.51.100.7:8443",
                "198.51.100.7",
            ),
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
                "case {case:?}: {announced:?} must satisfy ClusterVpcEndpoint's pattern"
            );
            assert!(
                is_dialable_host(&announced),
                "case {case:?}: {announced:?} must be an address a client can dial"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&announced),
                "case {case:?}: {announced:?} must name no endpoint of Amazon Web Services' own"
            );
            // The published host is the endpoint's own host and carries no label of its
            // own in front of it: a subdomain of it is a name nothing here answers for.
            let served = addressing::host_only(addressing::url_authority(base));
            assert!(
                announced == served || announced == loopback,
                "case {case:?}: the published host must be the host this emulator is served \
                 at ({served:?}) or the interface its listeners are bound on, got {announced:?}"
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
