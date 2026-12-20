// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-bcmdashboards-awsbcmdashboardsservice` service: how it claims requests and how it words the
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
//!   generated routing table.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …).
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering.
//! - `override_protocol` — the codec this service's own responses are serialized in.
//!   The default returns `None`, keeping the model-derived protocol.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! ONE seam is taken here.
//!
//! - `override_refusal`: a boundary refusal of a
//!   `@pattern`-constrained member quotes the expression the service publishes rather than
//!   the anchored spelling the model wraps it in, and a refusal of a NUMBER outside its
//!   member's declared `@range` states the member and the bound without the number. Routing,
//!   status, codes, the envelope, the member paths and every other requirement stay with the
//!   framework. That choice lives in [`validation`].
//!
//! The media type this service's responses announce is NOT one value. Its own front door
//! answers under `application/x-amz-json-1.1` — a success, and an error a handler raises
//! about stored state — while a refusal that reports the REQUEST itself as invalid is the
//! request validator's and keeps the `application/x-amz-json-1.0` the model's protocol trait
//! implies, as do the resource-tagging operations throughout and every response rendered in
//! front of the service entirely (an unroutable request, a transport-level failure, the
//! authentication refusal). The pair, and which operations the front door fronts, are named
//! once in [`response_media_type`] and the mechanism lives in
//! [`service_common::response_media_type`]; the one seam below takes it.
//! `tests/all/response_media_type.rs` pins both announcers across the layers that answer and
//! `tests/all/shared_media_type_rule.rs` across the media type the REQUEST announced.
//!
//! One step that is NOT a seam lives here too: [`authorization`], the IAM decision every
//! operation whose model declares `AccessDeniedException` takes before it reads or writes
//! anything — the step AWS takes at the IAM layer, ahead of the service looking at the
//! request's own input.

pub mod authorization;
pub mod response_media_type;
pub mod validation;

use response_media_type::{fronted_by_the_front_door, RESPONSE_MEDIA_TYPE};
use service_common::response_media_type::{
    not_an_input_validation_refusal, ResponseMediaTypeOperation,
};
use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The `com-amazonaws-bcmdashboards-awsbcmdashboardsservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The wrapper every routable request is served through: the model's own codec keeps
    /// stamping the protocol-implied media type, and the responses this service's own front
    /// door produced are announced across the pair [`response_media_type`] states — which is
    /// every response of the walk but the request validator's own refusal
    /// ([`not_an_input_validation_refusal`]). Held in a field, built once, because
    /// [`Service::override_operation`] hands back a borrow of it.
    media_type: ResponseMediaTypeOperation,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
            media_type: ResponseMediaTypeOperation::announcing(
                RESPONSE_MEDIA_TYPE,
                not_an_input_validation_refusal,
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
    fn definition(&self) -> &dyn ErasedServiceDefinition {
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

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service state it its own way. What this service states, and all it states, is
        // in [`validation`]: the `ValidationException` envelope the framework already
        // renders, with a `@pattern` requirement quoted as the expression a value has to
        // satisfy and a declared `@range` stated without the number it refused. The code,
        // the envelope, the member paths and every other requirement stay the framework's,
        // and the sentences stay in `service-common`.
        validation::refused(refusal)
    }

    fn override_operation(
        &self,
        req: &::aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Every request the generated routing table can serve for an operation this
        // service's own FRONT DOOR fronts is served through a wrapper that delegates to that
        // same table entry and then announces what it answered the way that door announces
        // it: the responses the door produced are re-announced and the request validator's
        // own refusal is handed back exactly as the framework rendered it (see
        // [`response_media_type`]). A request for the resource-tagging family is declined
        // here, so it answers under the protocol-implied media type throughout, as is the
        // routing of a key naming no modelled operation — the framework then answers it as
        // the unroutable request it is, under the value its own renderer stamps.
        if !service_common::response_media_type::routes(&self.entry, req) {
            return None;
        }
        self.entry
            .protocol()
            .routing_key(req)
            .ok()
            .filter(|key| fronted_by_the_front_door(key))
            .map(|_| &self.media_type as &dyn ErasedOperation)
    }
}
