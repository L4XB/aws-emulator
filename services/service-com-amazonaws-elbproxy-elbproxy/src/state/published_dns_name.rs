// SPDX-License-Identifier: CC0-1.0

//! The HOST a proxy ANNOUNCES as its `dnsName`, for every reply of this service that carries
//! that member.
//!
//! `CreateProxyResponse$dnsName` is "The DNS name of the proxy", and `GetProxy`, `ListProxies`
//! and `UpdateProxyNetworkConfiguration` report the same value. It is not a label a client reads
//! back and puts away: a client hands it to ITS OWN resolver and then DIALS whatever that
//! resolver answers. So the only thing the member may carry is a host THIS emulator answers on —
//! the host of the one endpoint it serves its whole surface at, read through the tree's one
//! reading of that question ([`addressing::announced_dns_host`]).
//!
//! RULE: a member that publishes a host for a client to resolve and dial carries a host this
//! emulator is reached at, never a name composed under a label or a zone nothing here answers
//! for.
//!
//! A name MINTED for the proxy — an addressability prefix, its own `name`, the id its ARN carries
//! and its Region, over some zone — identifies the proxy and resolves NOWHERE: a resolver answers
//! the single label RFC 6761 reserves for the loopback interface rather than labels prepended to
//! it, and nothing in this process answers for a sub-name of the host it is reached at either, so
//! a client that resolved such a value reaches nothing at all. Under a zone AWS publishes its own
//! endpoints in it is worse: such a name resolves at genuine infrastructure, which sends a client
//! out of the emulated environment carrying the credentials it holds.
//!
//! ONE host therefore answers for every proxy of this emulator, where AWS publishes a name per
//! proxy. A proxy's own identity travels in the `arn`, the `name` and the `networkConfiguration`
//! beside this member, each of them per-proxy; what this member carries is an ADDRESS, and this
//! process has exactly one. The value carries no port, exactly as the name AWS publishes carries
//! none, so a client completes it with the port of the protocol it speaks.
//!
//! The host is read PER REPLY rather than frozen onto the stored proxy, so nothing persists an
//! address this emulator may no longer be reached at: the create, every read, the listing and the
//! network update all publish the address this process is served at as they answer, and a proxy
//! holds no address of its own. Nothing of a REQUEST moves the answer — it is read off the
//! endpoint this emulator is SERVED at and not off the host a request stated, so a caller-written
//! `Host` header cannot decide the address this service publishes.
//!
//! An emulator served on NO endpoint of its own has no address to publish, and the reading above
//! then answers the zone RFC 6761 reserves for the loopback interface the core binds its
//! listeners on ([`addressing::LOOPBACK_ZONE`]). That is the honest answer for an in-process
//! caller with no socket behind it: it names no host of AWS's and leads no client out of this
//! process.

use ::service_common::data_plane_addressing as addressing;
use ::smithy_server_runtime::OperationContext;

/// The host every proxy of the emulator serving `ctx` publishes as its `dnsName` (see the module
/// docs).
#[must_use]
pub fn announced_proxy_host(ctx: &OperationContext<'_>) -> String {
    announced_proxy_host_of_base(ctx.endpoint().as_str())
}

/// [`announced_proxy_host`] for an emulator whose own endpoint is `served_base` — the base URL
/// [`OperationContext::endpoint`] reports ("the base URL a later request addresses… Callers send
/// normally signed requests to it").
///
/// The workspace's one reading of the host such an emulator may announce as a name of its own
/// ([`addressing::announced_dns_host`]): the host of that base for an emulator a client can
/// resolve and dial a name at, and the zone reserved for the loopback interface the core binds
/// its listeners on for one reached at an address no client can dial a name at — every interface
/// at once, a bracketed literal, a host AWS publishes its own endpoints at, or no endpoint at
/// all.
#[must_use]
pub fn announced_proxy_host_of_base(served_base: &str) -> String {
    addressing::announced_dns_host(served_base)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the host a proxy publishes is the host this emulator is REACHED at — a host a client
    /// resolves and dials, naming no endpoint of AWS's own — and the zone reserved for the
    /// loopback interface wherever the address this process is served at names no such host.
    ///
    /// The rows span the forms the served base takes: a loopback literal with a port (the form a
    /// bind address is written in), the loopback name with another port, a dotted name an
    /// operator serves this emulator under, a single-label name with no port, a routable address
    /// (the one spelling a client off this machine reaches), a wildcard bind (the address of no
    /// single interface), a bracketed IPv6 literal (no hostname at all), a base in a zone AWS
    /// publishes its own endpoints in, and the base of an emulator served on no port at all.
    #[test]
    fn a_proxy_publishes_the_host_this_emulator_is_reached_at() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the base this emulator is served at, the host every proxy publishes)
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", "127.0.0.1"),
            ("the loopback name", "https://localhost:39355", "localhost"),
            (
                "a dotted name an operator serves it under",
                "https://emulator.test:39355",
                "emulator.test",
            ),
            ("a single-label name", "https://emulator-host", "emulator-host"),
            (
                "a routable address",
                "https://198.51.100.7:8443",
                "198.51.100.7",
            ),
            ("the IPv4 wildcard bind", "https://0.0.0.0:9297", loopback),
            ("a bracketed IPv6 literal", "https://[::1]:8443", loopback),
            (
                "a base in a zone AWS serves",
                "https://elb-proxy.us-west-2.on.aws",
                loopback,
            ),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                loopback,
            ),
        ];
        for (case, base, want) in rows {
            let published = announced_proxy_host_of_base(base);
            assert_eq!(
                published, *want,
                "case {case:?}: expected {want:?}, got {published:?}"
            );
            // A bare host a client resolves and dials: no port, no brackets, and no zone AWS
            // publishes its own endpoints in.
            assert!(
                addressing::is_announceable_host(&published),
                "case {case:?}: {published:?} must be a host a client can resolve and dial"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: {published:?} must name no endpoint of AWS's own"
            );
            assert!(
                addressing::addressed_port(Some(published.as_str())).is_none(),
                "case {case:?}: {published:?} must carry no port"
            );
        }
    }
}
