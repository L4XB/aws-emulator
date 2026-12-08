// SPDX-License-Identifier: CC0-1.0

//! WHERE a listener the core opened for a resource of this service is PUBLISHED.
//!
//! An endpoint member the control plane publishes is an ADDRESS a client resolves and then
//! dials, so it has to be BOTH an address that socket accepts a connection at AND an address
//! the caller that was handed it can route to. Which of the two readings of this machine says
//! so depends on the bind the core made, and that composition is the workspace's one reading of
//! the question ([`::service_common::data_plane_addressing::published_listener_authority`]):
//!
//! * a socket bound on ONE address accepts a connection at that address alone, so that address
//!   is what is published, whatever address the caller reached this emulator at;
//! * a bind that took EVERY address of the machine (`0.0.0.0`, `::`, which a container
//!   deployment sets) accepts a connection at each of them and names none, so the one of them
//!   to publish is the address the CALLER reached this emulator at — the core reads such a bind
//!   as loopback, which is the caller's OWN loopback, reaching nothing of this emulator, for a
//!   caller that reached it from anywhere else.
//!
//! The PORT is the listener's either way: a resource's engine answers on a socket of its own
//! and never on the port the control plane was reached at.
//!
//! Never the address the socket was BOUND on (`ResourceListener::host`): a wildcard bind names
//! no single host a client can open a connection to. The register an IN-PROCESS client of this
//! emulator dials through records the dialable reading as well
//! ([`super::dialable_plane_also_at`]), and the published authority beside it, so the address a
//! client is handed is answered at either end of the endpoint.
//!
//! The ONE place this service turns a listener into a published address, so an endpoint member
//! and the address the endpoint is reached at cannot drift apart: a resource's own engine
//! endpoint ([`super::open_engine_endpoint`], whose host every DB instance, DB cluster and
//! cluster-member envelope publishes) and a DB proxy's ([`super::proxy_endpoint`]) read it
//! alike. It is the same reading the resources whose data plane this emulator serves as an AWS
//! API already follow ([`crate::state::api_plane_endpoint`], which publishes the host and port
//! the caller reached this process at).

use super::ServedEndpoint;

/// The address the request being served REACHED this emulator at, where it reached one — what
/// a create carries to [`published_listener_address`] for the bind form that names no single
/// address.
///
/// `None` for a caller that reached this emulator at no address of its own: an in-process call
/// that dialled nothing, and a request addressed to a host of AWS's own.
#[must_use]
pub(crate) fn reached_publishing_address(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Option<String> {
    ::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts(ctx.parts())
}

/// The address a control plane publishes for `listener` to the caller that reached this
/// emulator at `reached`: see the module docs.
pub(crate) fn published_listener_address(
    listener: &::emulator_server::ResourceListener,
    reached: Option<&str>,
) -> ServedEndpoint {
    published_address_of(
        &::service_common::data_plane_addressing::published_listener_authority_reached_at(
            listener, reached,
        ),
        listener.port(),
    )
}

/// [`published_listener_address`] read off the `authority` a listener is PUBLISHED at: its
/// HOST, which is the member a control plane publishes, and the port that authority carries —
/// `assigned_port`, the port the core assigned the listener, for an authority carrying none.
///
/// Split from the listener so the reading is stated once and can be read on its own.
fn published_address_of(authority: &str, assigned_port: u16) -> ServedEndpoint {
    ServedEndpoint {
        host: ::service_common::data_plane_addressing::host_only(authority).to_string(),
        port: ::service_common::data_plane_addressing::addressed_port(Some(authority))
            .unwrap_or_else(|| i32::from(assigned_port)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the address this service publishes for a listener is read off the authority that
    /// listener is PUBLISHED at — its host, and the port that authority carries — so the
    /// published pair is the pair the caller that was handed it opens a connection to and never
    /// an interface no connection of that caller's would be accepted at.
    #[test]
    fn a_published_address_is_the_host_and_port_of_the_published_authority() {
        // The rows span the forms the published authority takes: the loopback address the core
        // binds by default, the loopback it reports a bind that took every address of the
        // interface as, the address a caller that reached this emulator elsewhere is published
        // such a bind at, an IPv6 literal (which keeps the brackets its own colons live in), an
        // address the operator exposed the port on, the reserved loopback NAME, and an
        // authority carrying no port at all, where the port the core assigned is the pair's.
        let rows: &[(&str, &str, u16, &str, i32)] = &[
            ("the interface the core binds by default", "127.0.0.1:38189", 38189, "127.0.0.1", 38189),
            ("the loopback a wildcard bind is dialable at", "127.0.0.1:44367", 44367, "127.0.0.1", 44367),
            ("the address a caller reached a wildcard bind at", "10.4.1.9:44367", 44367, "10.4.1.9", 44367),
            ("a name a caller reached a wildcard bind by", "emulator.internal:44367", 44367, "emulator.internal", 44367),
            ("an IPv6 loopback", "[::1]:38190", 38190, "[::1]", 38190),
            ("another port of that same address", "[::1]:3306", 3306, "[::1]", 3306),
            ("an address the port was exposed on", "10.4.1.9:5432", 5432, "10.4.1.9", 5432),
            ("the reserved loopback name", "localhost:37833", 37833, "localhost", 37833),
            ("an authority carrying no port", "127.0.0.1", 40000, "127.0.0.1", 40000),
        ];
        for (case, authority, assigned_port, host, port) in rows {
            let published = published_address_of(authority, *assigned_port);
            assert_eq!(
                (published.host.as_str(), published.port),
                (*host, *port),
                "case {case:?}: expected the address {host}:{port} read off {authority:?}, got \
                 {published:?}"
            );
            assert!(
                !published.host.contains(':') || published.host.contains("::"),
                "case {case:?}: a published host carries no port of its own, got {:?}",
                published.host
            );
        }
    }
}
