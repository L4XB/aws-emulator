// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-datasync-fmrsservice` service: how it claims requests and how it words the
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

pub mod management_events;
pub mod refusal;

use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service,
};
use std::sync::Arc;

use management_events::AuditedDefinition;

/// The `com-amazonaws-datasync-fmrsservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, routing through the AUDITED table every request this service
    /// serves is resolved through ([`management_events`]); identity, the protocol and every
    /// framework-level error renderer are the generated entry's untouched.
    entry: AuditedDefinition<crate::ServiceDefinition<Eng>>,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        // EVERY modelled operation is wrapped, rather than the few whose refusals a
        // report happens to name: how this service words a refused request is a fact
        // about the service, so an operation left out would word one refusal class two
        // ways depending on which operation was called. Every one of them is also RECORDED
        // as a management event of the account ([`management_events::audited_table`]), which
        // is a property of serving a control-plane call and not of any one operation, with
        // the audited call INSIDE the refusal wording so a record reports the operation's
        // own input and outcome.
        //
        // The audited table is what the ENTRY answers with, so every layer that resolves an
        // operation for a request — the router itself included — reaches it: no request can
        // be served by a path that words a refusal some other way, and none by a path that
        // records nothing.
        let audited = management_events::audited_table(&engine);
        Self {
            entry: AuditedDefinition::new(
                crate::ServiceDefinition::new(Arc::clone(&engine)),
                audited,
            ),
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

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Nothing to override: the table this service's ENTRY answers with is already the
        // one whose rows record each call as a management event of the account and word a
        // refused request the way this service words one
        // ([`management_events::audited_table`]). So the router's own resolution through
        // `definition().routing_table()` reaches those very rows, and a request this service
        // claims but whose key that table does not hold still reaches the framework's
        // routing-error path exactly as before.
        let _ = req;
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it. Every request to a modelled operation of this service is served
        // through [`refusal::StatingItsOwnRefusals`], which has the request and therefore
        // states the two halves this seam cannot; what is left for this seam is the one
        // restatement that needs neither — an enumerated type's admissible values, which
        // this service lists in the order the table holding them is walked rather than in
        // the order the model declares them.
        //
        // The code stays `ValidationException` (HTTP 400), which is what the framework
        // would have answered; this seam replaces the code and the message together, so
        // the refusal is restated rather than reclassified. An authentication refusal is
        // the framework's 403 to word, not this service's.
        refusal::stated_violations(refusal)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is megabytes of JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-datasync-fmrsservice.json"
    );

    /// RULE applied to the whole surface: every operation the generated table serves is served
    /// through the AUDITED table ([`management_events::audited_table`]), under the same key
    /// that table is keyed by — so every call this service serves is recorded as a management
    /// event of it and worded by [`refusal::StatingItsOwnRefusals`].
    ///
    /// It is the audited table that this service's ENTRY answers with, so a row missing from
    /// it is not merely unrecorded: nothing resolves that key at all and the request reaches
    /// the framework's routing-error path instead of the handler the model generated. The
    /// names therefore come from the MODEL rather than from a second hand-written list, so an
    /// operation added to the model and not to that table fails here instead of silently
    /// becoming unroutable.
    #[test]
    fn every_served_operation_is_served_audited_with_this_services_refusal_wording() {
        let model = ::std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert!(
            !operations.is_empty(),
            "case \"the model's surface\": a service model declares operations"
        );

        // The GENERATED table, read off a definition of its own: what this service's own
        // entry answers with is the audited table, so the operations the model generated a
        // handler for are counted here instead.
        let generated = crate::ServiceDefinition::new(Arc::new(::engine::InMemoryEngine::new()));
        let service = EmulatedService::new(Arc::new(::engine::InMemoryEngine::new()));
        let mut served = 0_usize;
        for operation in operations {
            if generated.routing_table().get(operation).is_none() {
                // An operation the model binds and this crate generated no handler for is
                // served by nothing, so there is nothing to wrap.
                continue;
            }
            served += 1;
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation:?}: every operation the generated table serves is served \
                 audited behind StatingItsOwnRefusals; this one is missing from the audited \
                 table, so nothing resolves its key — its calls would reach the routing-error \
                 path instead of its handler, and would be recorded nowhere"
            );
        }
        assert!(
            served >= 20,
            "case \"the served surface\": expected every generated operation to be checked, \
             got {served}"
        );
    }
}
