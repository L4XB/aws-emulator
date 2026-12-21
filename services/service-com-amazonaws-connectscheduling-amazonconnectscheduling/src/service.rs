// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-connectscheduling-amazonconnectscheduling` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

use smithy_server_runtime::{
    http, ErasedOperation, Operation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

/// Whether the caller may use the Amazon Connect instance a request names: the decision
/// every modelled operation of this service is served behind ([`authorization::Gated`],
/// wired in [`Service::override_operation`]), taken before the operation reads or writes
/// anything.
pub mod authorization;

/// How this service states a request the model's own constraints refuse: the modelled
/// `ValidationException`, with the `Reason` and the `FieldList` the model declares. Reached
/// from the gate above, which decides it ahead of the instance.
pub mod validation;

/// The order this service states an enum's value set in when it refuses a value outside it:
/// the one fact about such a refusal that the model does not carry.
mod enum_value_sets;

/// The `com-amazonaws-connectscheduling-amazonconnectscheduling` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// Every modelled operation behind the instance-authorization gate.
    gated: OperationRoutingTable,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            gated: gated_table::<Eng>(&engine),
        }
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

/// Every modelled operation this service publishes (`smithy_query(query="digest")`, all six
/// of them) behind [`authorization::Gated`].
///
/// Whether the caller may use the instance a request names is a property of the request and
/// of the account's instance registry rather than of what a handler goes on to do, so it is
/// taken here for all of them at once: no handler can forget it and none of them takes it
/// twice. Each wrapper serves the operation the generated table already holds, so no
/// operation is constructed a second time.
fn gated_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    macro_rules! gated {
        ($($module:ident :: $operation:ident),+ $(,)?) => {
            $(
                table.add_operation(
                    <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                    Box::new(authorization::Gated::<
                        crate::ops::$module::$operation<Eng>,
                        Eng,
                    >::new(Arc::clone(engine)))
                        as Box<dyn ErasedOperation>,
                );
            )+
        };
    }
    gated!(
        approve_time_off::ApproveTimeOff,
        cancel_time_off::CancelTimeOff,
        create_time_off::CreateTimeOff,
        get_time_off::GetTimeOff,
        put_time_off_balance::PutTimeOffBalance,
        reject_time_off::RejectTimeOff,
    );
    table
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // This service signs as `connect` — a signing name it SHARES with Amazon Connect
        // (`services/service-com-amazonaws-connect-amazonconnectservice`) and with Amazon
        // Connect Contact Lens, whose endpoints are `connect` and `contact-lens` while this
        // one's is its own. The router's routing key comes from the SigV4 credential scope
        // first, so all three resolve to `connect` and matching on the signing name ALONE
        // makes this service claim every request of the others — which the router answers
        // `500 AmbiguousService` for any such request its sibling's routing table cannot
        // name, replacing that sibling's own answer with a fault of the emulator.
        //
        // So the claim is narrowed the way every service sharing a signing name narrows it,
        // through the one rule the shared crate owns: the signing name must match AND the
        // request must address this service's own modelled URI path space. This model declares
        // one REST protocol and no RPC one, so it is discriminated by that path space alone.
        service_common::claims_request(
            parts,
            self.entry.identity().signing_name(),
            crate::ROUTE_PATH_SEGMENTS,
            None,
        )
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // NOT a re-route: the key is the one the generated table's own protocol resolves, and
        // the operation it names is the one served — behind [`authorization::Gated`], so
        // whether the caller may use the Amazon Connect instance the request names is decided
        // before the operation reads or writes anything, and a request that may not use it
        // reaches no handler at all. Every operation this service publishes is in that table;
        // a key the model does not name resolves to `None` here, so the router's
        // routing-error path is untouched.
        self.entry
            .protocol()
            .routing_key(req)
            .ok()
            .and_then(|key| self.gated.get(key))
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. Returning `None` keeps the framework's default
        // wording. To state a refusal the way the emulated service states it,
        // replace this body with a `match refusal { .. }` that returns
        // `Some(Refused { code, message })` for the cases you reword and `None`
        // for the rest. Replace BOTH the code and the message: a client branches
        // on the code, so a message without its matching code is worse than
        // leaving both alone.
        let _ = refusal;
        None
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}
