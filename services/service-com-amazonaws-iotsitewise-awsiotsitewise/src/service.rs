// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-iotsitewise-awsiotsitewise` service: how it claims requests and how it words the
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
//!   correctly. THIS service uses it for two things. `InvokeAssistant` answers a
//!   `vnd.amazon.eventstream` body, which the generated shim of a `@streaming`-output
//!   operation declines rather than serializes, so this seam routes it to the
//!   hand-authored handler in [`crate::ops::invoke_assistant`]. And the operations this
//!   service's data endpoint publishes no route for are answered that endpoint's own
//!   unknown-operation answer from the request line alone, ahead of the generated routing
//!   table — the rule and the census live in [`unserved_operations`]. Every other request
//!   resolves through that table.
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
//!
//! A sixth seam, `override_protocol`, is one this service DOES take: the codec every
//! modelled response is rendered through omits a string member whose stored value is
//! unset instead of reporting it as the empty string — see [`unset_string_members`]
//! for which members of this model that covers and where the rule itself lives. That
//! same seam records what the input shape each request is read against declares, which
//! is what lets the refusal below state a requirement the framework's own walk cannot
//! apply and the constraint set a clause at a collection member lists ([`input_shape`]).
//!
//! The WORDS of a constraint refusal are [`validation`]'s, this service's one home
//! for them — stated in the dialect of the ENDPOINT hosting the operation the
//! request named, which is [`endpoints`]'s reading of the model.
//!
//! WHETHER the principal that signed a data-plane request may perform the action it asks
//! for on the data stream it addressed is [`identity_authorization`]'s, this service's one
//! home for that decision, so the readers and the writer of one data stream cannot judge
//! one policy document two ways.
//!
//! THAT a call was served at all is [`management_events`]'s: the entry below routes through
//! that module's audited table, so every request resolving a modelled operation is recorded in
//! the account's event history and published from that record onto the default event bus.

pub mod endpoints;
pub mod identity_authorization;
mod input_shape;
/// This front door's AUDIT leg, in `service/management_events.rs`: every call this service
/// serves — served and refused alike — is a management event of IoT SiteWise, recorded in the
/// account's event history where CloudTrail's `LookupEvents` reads it and published from that
/// record onto the account's default event bus. It is wired in where the entry is built below,
/// so every request that resolves a modelled operation is served through it.
pub mod management_events;
pub mod unserved_operations;
mod unapplied_patterns;
mod unset_string_members;
pub mod validation;

/// The declaration of this service's HAND-AUTHORED type modules, which the `@generated`
/// `ops/types/mod.rs` cannot carry because a model update rewrites it. Declared here
/// because this file is emitted once and never regenerated.
#[path = "ops/types_local/mod.rs"]
pub mod types_local;

use crate::ops::invoke_assistant::InvokeAssistant;
use service_common::event_stream::EventStreamRoute;
use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The error code IoT SiteWise answers a request that breaks one of the model's
/// own rules with.
///
/// `InvalidRequestException` is the client-input error this service declares ("The
/// request isn't valid. This can occur if your request contains malformed JSON or
/// unsupported characters.") and it is on every operation that takes input. The
/// framework's default code, `ValidationException`, names a shape
/// `com.amazonaws.iotsitewise` does not contain at all, so no generated SDK
/// exception class exists for it and a client's `except InvalidRequestException`
/// never fires.
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The `com-amazonaws-iotsitewise-awsiotsitewise` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, behind the AUDIT wrapper: identity, protocol and every
    /// framework-level error renderer are the generated ones untouched, and the routing table
    /// is the audited one, whose keys are the same modelled operation names
    /// ([`management_events`]) — so every layer that resolves an operation for a request
    /// reaches the audited operation.
    entry: management_events::AuditedDefinition<crate::ServiceDefinition<Eng>>,
    /// Serves `InvokeAssistant`, whose output is a `@streaming` event-stream union. The
    /// generated `ErasedOperation` shim of such an operation declines the request (it
    /// cannot drive `serialize_as_event_stream<P>` through an object-safe `run`), so this
    /// copy is held behind an [`EventStreamRoute`] and routed by
    /// [`Service::override_operation`]. It owns the shared engine, so the conversation it
    /// records and the datasets it reads live in the same store every other handler reads.
    invoke_assistant: EventStreamRoute<InvokeAssistant<Eng>>,
    /// This service's wire protocol, built ONCE here because
    /// [`Service::override_protocol`] hands back a borrow of it.
    protocol: unset_string_members::UnsetStringMembersRestJson,
    /// Answers every request naming an operation this service's data endpoint publishes no
    /// route for ([`unserved_operations`]). Held here because
    /// [`Service::override_operation`] hands back a borrow; it carries no state, so the one
    /// value answers for every such request.
    unserved: unserved_operations::UnpublishedOperation,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            invoke_assistant: EventStreamRoute(InvokeAssistant::new(Arc::clone(&engine))),
            // Every modelled operation this table carries is served through this service's own
            // management-event recorder (see [`management_events`]), so each call it serves is
            // recorded in the account's event history and published from that record onto the
            // default bus.
            entry: management_events::AuditedDefinition::new(
                crate::ServiceDefinition::new(Arc::clone(&engine)),
                management_events::audited_table(&engine),
            ),
            protocol: unset_string_members::UnsetStringMembersRestJson::new(),
            unserved: unserved_operations::UnpublishedOperation,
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
        // `InvokeAssistant` answers an event-stream body, which the generated shim for a
        // `@streaming`-output operation cannot serialize — it declines the request — so
        // this seam routes it to the hand-authored handler, which reads its own request
        // and refuses a constraint violation in this service's own words.
        //
        // The request is recognised by the key the model's OWN route table resolves for it
        // (`POST /assistant/invocation`), not by a path written here, so this seam cannot
        // drift from the URI the model binds. Every other request answers `None` and
        // resolves through that same table.
        let key = self.entry.protocol().routing_key(req).ok()?;
        // An operation this service's data endpoint publishes no route for is answered
        // that endpoint's unknown-operation answer here, from the routing key alone: the
        // request is never deserialized, no constraint is measured and no resource is
        // resolved, because on this service's wire nothing of that request is read.
        if unserved_operations::is_unpublished(key) {
            return Some(&self.unserved as &dyn ErasedOperation);
        }
        (key == crate::ops::invoke_assistant::INVOKE_ASSISTANT)
            .then_some(&self.invoke_assistant as &dyn ErasedOperation)
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // Every description this model declares targets one `Description` shape,
        // whose `@length` minimum of 1 means the empty string is not a value it can
        // hold — while each read declares its description `@required` even though
        // the member that writes it is optional on every create and update. So a
        // resource created without a description has none to report, and this codec
        // leaves the member out of the response instead of filling it with a string
        // the shape rejects. `ListActionsResponse$nextToken` is the same shape of
        // problem on a pagination token the model marks `@required` and documents as
        // null on the last page. The rule is stated once, over any member whose own
        // `@length` forbids the empty string, in `service_common` and taken here by
        // [`unset_string_members`]; the codec is otherwise the model's own
        // `restJson1`.
        Some(&self.protocol)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // A value outside a declared `@length`/`@range`/`@pattern`, a value outside
        // an enumerated type, or an absent required member: IoT SiteWise states all
        // of these as [`INVALID_REQUEST`], which is both a modelled shape of this
        // service and a 400, the same status the framework renders a refusal with.
        //
        // Both halves of the answer — the code and the AWS request-validation
        // report naming every member and the requirement it broke — are
        // [`validation`]'s, the one home for this service's refusal words, so no
        // operation and no seam can word the same refusal another way. An
        // authentication refusal keeps the framework's 403 wording.
        validation::refused(refusal)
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
