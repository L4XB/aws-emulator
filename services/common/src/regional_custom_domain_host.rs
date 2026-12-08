// SPDX-License-Identifier: CC0-1.0

//! The HOST a REGIONAL custom domain name publishes for the endpoint that serves it — API
//! Gateway's `DomainName$regionalDomainName` and API Gateway V2's
//! `DomainNameConfiguration$ApiGatewayDomainName` — composed once for both API Gateway
//! surfaces.
//!
//! RULE: the member is a DNS HOST NAME, not an address. "You set up this association by
//! adding a DNS record that points the custom domain name to this regional domain name"
//! (`DomainName$regionalDomainName`), and the record a caller then writes is a `CNAME` or a
//! Route 53 ALIAS — whose target may carry neither a port nor an address literal. So what is
//! published is a NAME, it lies in a zone this emulator answers for, and it resolves to the
//! address this emulator is reached at.
//!
//! The labels in FRONT of that zone are the ones AWS gives the endpoint — the record's own
//! endpoint id, `execute-api` and the Region — so the value a client reads has the shape it
//! has on AWS, with the id and the Region the record's own. The ZONE is this emulator's own,
//! read through the tree's one reading of which zone it may announce a name of its own in
//! ([`crate::data_plane_addressing::announced_zone_of_authority`]): the name of the host this
//! emulator was reached at, or the zone RFC 6761 reserves for the loopback interface the core
//! binds its listeners on, and never the zone AWS publishes its OWN endpoints in — a name
//! under that one resolves nowhere near this process or, worse, at genuine API Gateway
//! infrastructure, so a client handed it leaves the emulated environment carrying the
//! credentials it holds.
//!
//! The PORT is no part of the value. The socket a regional custom domain name is served on is
//! opened by the core, which assigns its port; that `host:port` stays what the owning service
//! SERVES the record at and is not what the record publishes, because a member the model
//! declares to be a domain name cannot carry a port and still be the target of the DNS record
//! its own documentation tells a caller to write.

use crate::data_plane_addressing as addressing;

/// The label API Gateway's endpoint names carry in front of the Region: the service's own
/// endpoint prefix, which is the label every `execute-api` host of either surface is written
/// under (`Api$ApiEndpoint`, `{api-id}.execute-api.{region}.amazonaws.com`).
pub const EXECUTE_API_LABEL: &str = "execute-api";

/// The DNS ZONE this emulator may announce a name of its own in, for the request in `ctx`.
///
/// The tree's one reading of that question
/// ([`addressing::announced_zone_of_authority`]), applied to the address the request reached
/// this emulator at: the name of that host where it is a name, and the loopback zone — which
/// a resolver answers with the interface the core binds its listeners on — where the request
/// reached an address. An emulator reached on no endpoint of its own has no address to read a
/// zone off and binds every listener it opens on the loopback interface, so that zone is the
/// one such a record's name sits in ([`addressing::LOOPBACK_ZONE`]).
#[must_use]
pub fn announced_zone(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    let base = ctx.endpoint();
    let reached = addressing::reached_emulator_endpoint_of_parts(ctx.parts())
        .or_else(|| addressing::served_endpoint_authority(base.as_str()));
    match reached {
        Some(authority) => addressing::announced_zone_of_authority(&authority),
        None => addressing::LOOPBACK_ZONE.to_string(),
    }
}

/// The host a regional custom domain name publishes: the endpoint's own id, the
/// [`EXECUTE_API_LABEL`] and `region`, written over `zone` ([`announced_zone`]).
///
/// `endpoint_id` is the id the owning service MINTED for the record's endpoint and stored, so
/// the name is assigned once and every later read of that record reports the same one. It is
/// folded to a single DNS label ([`addressing::dns_label`]) because it becomes one.
#[must_use]
pub fn regional_endpoint_host(endpoint_id: &str, region: &str, zone: &str) -> String {
    let label = addressing::dns_label(endpoint_id);
    let region = addressing::dns_label(region);
    format!("d-{label}.{EXECUTE_API_LABEL}.{region}.{zone}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the published host carries the endpoint's own labels over the zone this emulator
    /// announces in, and no port.
    ///
    /// The rows span what the composition generalises over: the zone the emulator announces in
    /// (the loopback zone of an emulator reached at an address, the name of an emulator reached
    /// at one), the Region, and an endpoint id carrying characters no DNS label does.
    #[test]
    fn the_published_host_is_a_name_in_the_zone_this_emulator_announces_in() {
        // (case, the endpoint id, the Region, the zone, the host)
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "an emulator reached at an address",
                "a1b2c3d4e5",
                "us-west-2",
                "localhost",
                "d-a1b2c3d4e5.execute-api.us-west-2.localhost",
            ),
            (
                "another Region",
                "zz9plural",
                "eu-central-1",
                "localhost",
                "d-zz9plural.execute-api.eu-central-1.localhost",
            ),
            (
                "an emulator reached at a name of its own",
                "a1b2c3d4e5",
                "us-east-1",
                "emulator.example.test",
                "d-a1b2c3d4e5.execute-api.us-east-1.emulator.example.test",
            ),
            (
                "an id carrying a character no DNS label does",
                "a1/b2:c3",
                "us-east-2",
                "localhost",
                "d-a1-b2-c3.execute-api.us-east-2.localhost",
            ),
        ];
        for (case, endpoint_id, region, zone, expected) in rows {
            let host = regional_endpoint_host(endpoint_id, region, zone);
            assert_eq!(
                host, *expected,
                "case {case:?}: expected {expected:?}, got {host:?}"
            );
            assert!(
                !host.contains(':'),
                "case {case:?}: a published domain name carries no port, got {host:?}"
            );
            assert!(
                host.parse::<::std::net::IpAddr>().is_err(),
                "case {case:?}: a published domain name is no address literal, got {host:?}"
            );
        }
    }
}
