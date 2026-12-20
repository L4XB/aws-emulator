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
//! The media type this service's responses announce is ONE value: the
//! `application/x-amz-json-1.0` its `aws.protocols#awsJson1_0` model implies, which the
//! framework's own renderers stamp. The recorded wire of this service shows it on what its
//! handlers answer — a dashboard read and a dashboard listing alike — as on what the layers
//! in front of them answer: the request validator's refusal, an unroutable request, a
//! transport-level failure and the authentication refusal. So no seam re-announces anything;
//! the value is named once in [`response_media_type`], and
//! `tests/all/response_media_type.rs` pins it across the layers that answer
//! while `tests/all/shared_media_type_rule.rs` pins it across the media type the REQUEST
//! announced.
//!
//! One step that is NOT a seam lives here too: [`authorization`], the IAM decision every
//! operation whose model declares `AccessDeniedException` takes before it reads or writes
//! anything — the step AWS takes at the IAM layer, ahead of the service looking at the
//! request's own input.

pub mod authorization;
pub mod response_media_type;
pub mod validation;

use smithy_server_runtime::{http, ErasedServiceDefinition, Refusal, Refused, Service};
use std::sync::Arc;

/// The `com-amazonaws-bcmdashboards-awsbcmdashboardsservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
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
}
