// SPDX-License-Identifier: CC0-1.0

//! The ORDERED guard every `@connections` operation walks before it reads the connection
//! store, held here once.
//!
//! RULE: all three modelled operations take the same decisions in the same order, and the
//! order is a property of the surface rather than of any one of them —
//!
//! 1. the registry this service answers from has to be there at all
//!    ([`crate::state::service_state`]); without it there is no state to compute any
//!    response from ([`crate::state::registry_unavailable`]);
//! 2. the `ConnectionId`'s own SHAPE is judged ([`crate::state::is_well_formed_connection_id`]):
//!    a value API Gateway's connection-id encoding could never have produced names no
//!    connection anywhere, so it is refused from the VALUE alone as the malformed request it
//!    is ([`crate::state::invalid_connection_id`]) — which the endpoint reads off the path it
//!    was addressed with before it asks IAM anything, and which a caller must not be told as
//!    a `GoneException`, since it prunes its own record of a connection on that one;
//! 3. IAM decides whether the caller may MANAGE the connections of the stage it addressed
//!    ([`super::manage_connections_authorization::denial`]), and that decision is taken
//!    BEFORE the connection store is consulted: a caller holding no
//!    `execute-api:ManageConnections` grant learns nothing about which connections exist;
//! 4. WHICH api's connections the request addresses is decided by the endpoint it reached
//!    ([`crate::state::addressed_at`]), which is the scope every store reading below it is
//!    taken in.
//!
//! What differs between the three operations is only what they do with the handle and the
//! scope this hands back — report the record, deliver to it, or remove it — so the sequence
//! itself lives in [`admit`] and nowhere else: a change to the order is one edit that moves
//! all three operations together, rather than three preambles that can drift until the
//! documented single decision point is true of only some of them.

/// A request the guard admitted to the connection store: the state handle to read it through,
/// and the endpoint scope that reading is taken in.
pub(crate) struct Admitted {
    /// This service's store in the shared engine.
    pub(crate) state: ::engine::ServiceState<
        crate::state::ComAmazonawsApigatewaymanagementapiApigatewaymanagementapiState,
    >,
    /// The endpoint the request was addressed at, when it named one: the scope a connection
    /// is looked up in (`None` addresses the registry as a whole).
    pub(crate) addressed_at: Option<String>,
}

/// Walk this module's four steps for one `@connections` request, in that order, and hand back
/// what it takes to read the connection store — or the refusal the first step that refuses it
/// answers.
///
/// `operation` is the calling operation's own `NAME`, which the registry-unavailable answer
/// names, and `connection_id` the `ConnectionId` the request bound on its path. The error is
/// the caller's own error channel: every refusal here is one of the three the scaffolded
/// channel words (501 for a missing registry, 400 for a malformed id, 403 for an
/// unauthorized caller), so no modelled variant of any one operation is named.
pub(crate) fn admit<Eng, E>(
    engine: &Eng,
    operation: &str,
    connection_id: &str,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Result<Admitted, crate::scaffolded::Scaffolded<E>>
where
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
{
    let Some(state) = crate::state::service_state(engine) else {
        return Err(crate::state::registry_unavailable(operation));
    };
    if !crate::state::is_well_formed_connection_id(connection_id) {
        return Err(crate::state::invalid_connection_id(connection_id));
    }
    if let Some(denied) = super::manage_connections_authorization::denial(engine, ctx) {
        return Err(crate::scaffolded::Scaffolded::access_denied(denied));
    }
    Ok(Admitted {
        state,
        addressed_at: crate::state::addressed_at(ctx.parts()),
    })
}
