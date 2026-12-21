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
//! TWO seams are taken here.
//!
//! - `override_refusal`: a boundary refusal of a
//!   `@pattern`-constrained member quotes the expression the service publishes rather than
//!   the anchored spelling the model wraps it in, and a refusal of a NUMBER outside its
//!   member's declared `@range` states the member and the bound without the number. Routing,
//!   status, codes, the envelope, the member paths and every other requirement stay with the
//!   framework. That choice lives in [`validation`].
//!
//! A SECOND seam is taken for the media type this service's responses announce, which is not
//! one value: the recorded wire shows `application/x-amz-json-1.1` on what this service's
//! FRONT DOOR answers — every success and every error a handler raises about stored state —
//! while the `application/x-amz-json-1.0` its `aws.protocols#awsJson1_0` model implies stays on
//! what the other announcers answer: the request validator's refusal, everything the
//! resource-TAGGING tier answers, an unroutable request, a transport-level failure and the
//! authentication refusal. So `override_operation` serves the front door's requests through the
//! shared re-announcing wrapper, which replaces the media type on the responses that door
//! produced and hands every other one back exactly as its producer wrote it. The pair is named
//! once in [`response_media_type`], and `tests/all/response_media_type.rs` pins both values
//! across the layers that answer while `tests/all/shared_media_type_rule.rs` pins them across
//! the media type the REQUEST announced.
//!
//! One step that is NOT a seam lives here too: [`authorization`], the IAM decision every
//! operation whose model declares `AccessDeniedException` takes before it reads or writes
//! anything — the step AWS takes at the IAM layer, ahead of the service looking at the
//! request's own input.

pub mod authorization;
pub mod response_media_type;
pub mod validation;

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
    /// The wrapper every routable request is served through, so the responses this service's
    /// front door produced announce the media type that door announces (see the module
    /// header). Held in a field, built once, because [`Service::override_operation`] hands
    /// back a borrow of it.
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
                response_media_type::RESPONSE_MEDIA_TYPE,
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

/// The operations of this service's resource-TAGGING tier, read off each operation's own
/// `Operation::NAME` so the routing keys come from the model rather than being spelled here.
///
/// That tier is a second ANNOUNCER: its recorded answers carry the media type the model's
/// protocol trait implies, not the one the dashboard front door announces — the same split the
/// other AWS billing front doors show, where tagging is served by the tagging front end rather
/// than by the backend that answers for a resource. Its refusals name the same modelled
/// `ResourceNotFoundException` the front door's do, so which tier answered cannot be read off
/// the response; it is read off the OPERATION the request names.
fn answered_by_the_tagging_tier<Eng: Send + Sync + 'static>(key: &str) -> bool {
    use smithy_server_runtime::Operation as _;
    [
        crate::ops::list_tags_for_resource::ListTagsForResource::<Eng>::NAME,
        crate::ops::tag_resource::TagResource::<Eng>::NAME,
        crate::ops::untag_resource::UntagResource::<Eng>::NAME,
    ]
    .contains(&key)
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

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Every request the generated routing table can serve is served through the shared
        // re-announcing wrapper, which delegates to that same table entry — so the routing,
        // the walk and every status, code and body byte stay the framework's — and then
        // announces the media type this service's front door announces on the responses that
        // door produced, leaving a refusal that reports the REQUEST as invalid under the
        // media type its own producer stamped (see the module header). A request whose
        // routing key names no modelled operation is declined here, so the framework answers
        // it as the unroutable request it is.
        //
        // A request for the TAGGING tier is declined too: that tier announces the
        // protocol-implied media type on everything it answers
        // ([`answered_by_the_tagging_tier`]), which is what the generated table already
        // stamps, so it is served by that table untouched.
        if !service_common::response_media_type::routes(&self.entry, req) {
            return None;
        }
        let tagging = self
            .entry
            .protocol()
            .routing_key(req)
            .is_ok_and(|key| answered_by_the_tagging_tier::<Eng>(key));
        (!tagging).then_some(&self.media_type as &dyn ErasedOperation)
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
