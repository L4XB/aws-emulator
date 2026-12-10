// SPDX-License-Identifier: CC0-1.0

//! What a WEBSOCKET api's own socket answers an opening handshake addressed by a `Host` it does
//! not serve, read off the wire so the STATUS and the BODY a client gets are both asserted.
//!
//! The rule these rows assert:
//!
//! > An RFC 6455 upgrade is a call to a stage of an api, so a handshake naming a host this
//! > endpoint does not serve is refused the way the `execute-api` endpoint refuses a call it
//! > serves nothing for: `403` with the body `{"message":"Forbidden"}` — the gateway's own
//! > envelope, with no status of the transport guard's own choosing, because a client branching
//! > on the handshake status has only API Gateway's vocabulary to branch on and an operator
//! > matching the refusal has only that sentence to match. The body is that SENTENCE ALONE: the
//! > connection id and request id every other answer of this plane names the call by belong to
//! > a call this handshake never opened, because its address was refused before any record of
//! > the api was read. The guard itself is the reading a
//! > core HTTP listener makes for every request on one of its own ports (a page that resolved a
//! > name of its own to this address is addressing the socket by a name no bind of this
//! > emulator answers); on a WILDCARD bind the operator exposed the port deliberately and no
//! > single address names it, so there every `Host` is served.
//!
//! The rows span what the rule generalises over: WHICH unserved host the handshake names — a
//! name resolved to this address, that name with a port, a routable address this process is not
//! bound on, and the IPv6 form of one — beside the api's OWN announced authority, which the same
//! socket completes.
//!
//! WHICH status the other refusal classes earn is `websocket_transport_data_plane.rs`'s, and
//! the FRAMING of a refusal (that its body is declared and therefore readable) is
//! `websocket_refused_handshake_framing.rs`'s; what is added here is the answer this endpoint
//! owes a host it does not publish.

use serde_json::{json, Value};

use crate::api_lifecycle::emulator;
use crate::websocket_connect_identity_source_socket_answer::{
    answered_at, Answered, SWITCHING_PROTOCOLS,
};
use crate::websocket_transport_data_plane::{
    create_api, create_integration, create_route, create_stage, dial_loopback,
};

/// The stage the api is deployed to, and the route it holds: a non-special route key over a
/// MOCK integration, with no `$connect` route beside it — so a handshake this endpoint serves
/// completes at once and nothing of the api's own configuration can refuse it.
const STAGE: &str = "live";
const ROUTE_KEY: &str = "whoami";

/// The refusal an `execute-api` endpoint answers a call it serves nothing for.
const FORBIDDEN: u16 = 403;
const FORBIDDEN_MESSAGE: &str = "Forbidden";

/// Offer one handshake dialled at `dialled` but ADDRESSED by `host`, and read the answer off
/// the wire.
async fn answered(case: &str, dialled: &str, host: &str, path: &str) -> Answered {
    let stream = dial_loopback(case, dialled).await.unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the announced socket {dialled:?} must accept a connection, got \
             {error}"
        )
    });
    answered_at(case, stream, host, path, &[]).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_handshake_under_a_host_this_endpoint_does_not_serve_is_refused_forbidden() {
    let case = "a deployed WEBSOCKET stage addressed by a host of the client's own choosing";
    let emulator = emulator();
    let api = create_api(&emulator, case, "cross-host-refusal").await;
    let integration = create_integration(
        &emulator,
        case,
        &api.api_id,
        json!({ "integrationType": "MOCK" }),
    )
    .await;
    create_route(&emulator, case, &api.api_id, ROUTE_KEY, &integration, false).await;
    create_stage(&emulator, case, &api.api_id, STAGE, true).await;
    let path = format!("/{STAGE}");

    // What the bind this process runs under says about the reading: the same question the guard
    // asks, so the rows state the answer that bind owes rather than one spelled out here.
    let confined = ::emulator_server::bind_address_from_env()
        .is_ok_and(|bound: std::net::IpAddr| !bound.is_unspecified());

    // The announced authority is served either way, which is what shows the rows below turn on
    // the `Host` and on nothing else.
    let served = "the same handshake addressed by the announced authority";
    let answer = answered(served, &api.authority, &api.authority, &path).await;
    assert_eq!(
        answer.status, SWITCHING_PROTOCOLS,
        "case {served:?}: the announced authority must be served, got {} with head {:?} and \
         body {:?}",
        answer.status, answer.head, answer.body
    );

    // The hosts this endpoint publishes none of: a name a page resolved to this address, that
    // name carrying a port, a routable address this process is not bound on, and the IPv6 form
    // of one.
    let unserved = [
        "a name resolved to this address",
        "that name with the socket's port",
        "a routable address this process is not bound on",
        "the IPv6 form of such an address",
    ];
    let port = api
        .authority
        .rsplit_once(':')
        .map(|(_host, port)| port.to_string())
        .unwrap_or_default();
    let named = [
        "rebound.example.com".to_string(),
        format!("rebound.example.com:{port}"),
        "203.0.113.10".to_string(),
        "[2001:db8::10]".to_string(),
    ];
    for (case, host) in unserved.iter().zip(named.iter()) {
        let answer = answered(case, &api.authority, host, &path).await;
        if !confined {
            // A wildcard bind serves every host, so the row states what that bind owes: the
            // handshake is completed rather than refused.
            assert_eq!(
                answer.status, SWITCHING_PROTOCOLS,
                "case {case:?}: a wildcard bind serves every host, got {} with body {:?}",
                answer.status, answer.body
            );
            continue;
        }
        assert_eq!(
            answer.status, FORBIDDEN,
            "case {case:?}: a handshake under a host this endpoint does not serve must be \
             refused {FORBIDDEN}, got {} with head {:?} and body {:?}",
            answer.status, answer.head, answer.body
        );
        let read: Value = serde_json::from_str(&answer.body).unwrap_or(Value::Null);
        assert_eq!(
            read,
            json!({ "message": FORBIDDEN_MESSAGE }),
            "case {case:?}: expected the gateway's own sentence and nothing else — a handshake \
             refused at its address opened no connection to name — got {:?}",
            answer.body
        );
    }
}
