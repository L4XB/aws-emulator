// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS a messaging session is opened on, composed here and nowhere else.
//!
//! `MessagingSessionEndpoint` is "the websocket endpoint used to connect to Amazon Chime SDK
//! messaging" and its `Url` is "the endpoint to which you establish a websocket connection"
//! (`smithy_query(query="shape", shape="MessagingSessionEndpoint")`), so the value is an
//! address a client then DIALS rather than a label it stores.
//!
//! RULE: the value is a bare HOST AUTHORITY — the `host[:port]` of the endpoint this emulator
//! answers the request on, carrying NO scheme and NO path. The client composes the session URI
//! itself, prefixing the websocket scheme and appending the session path and its query to this
//! value, so a published value that already carries either is composed into a URI that carries
//! it twice: `wss://wss://<host>/connect/connect?…` parses as no URI and can be dialled by
//! nothing.
//!
//! WHICH authority that is, is the tree's one reading of the address this emulator ANNOUNCES at
//! its front door
//! ([`::service_common::data_plane_addressing::announced_emulator_authority`]) — the endpoint
//! the request reached this process at, what a forwarding front end states the client dialled,
//! the front-door port a caller reached one of AWS's own hosts at, and failing all of those the
//! address this process is SERVED at. The reading for an address composed FOR the request being
//! served rather than stored and handed to later callers, which is exactly what a discovery
//! operation publishes.
//!
//! Nothing here ever CONNECTS: this module formats no string of its own and holds no client,
//! socket or resolver. Nothing about the address is stored either — it is composed per request,
//! so no caller can change it and every caller that reaches this process at one address is told
//! that address.

/// The address `GetMessagingSessionEndpoint` publishes to the request in `ctx`: the
/// `host[:port]` this emulator answers that request on, by the reading this module's header
/// states.
///
/// The WHOLE published value — a client appends nothing of this emulator's to it and is handed
/// no scheme of ours to strip.
#[must_use]
pub fn messaging_session_endpoint_authority(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> String {
    ::service_common::data_plane_addressing::announced_emulator_authority(
        ctx.parts(),
        ctx.endpoint().as_str(),
    )
}
