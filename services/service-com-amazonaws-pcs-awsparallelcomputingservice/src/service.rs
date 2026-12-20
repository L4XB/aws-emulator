// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-pcs-awsparallelcomputingservice` service: how it claims requests and how it words the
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
//! - `override_protocol` — the codec the modeled sequence reads and answers in. This
//!   service serves the model's own `awsJson1_0` with the instant form its timestamp
//!   members declare, the REFUSAL envelope it answers — one status for the whole
//!   client-error class, and a refusal of the caller stating its sentence in the member
//!   that layer reports it in — and the member set the answer to a cluster UPDATE carries.
//!   See [`wire`] and [`cluster_update_projection`].
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! # How this service refuses a request on its input constraints
//!
//! `override_refusal` words such a refusal ([`validation_refusal`]) but can return only an
//! error code and a message, where this service's `ValidationException` declares a `reason`
//! the model marks `@required` and a `fieldList` beside it. So `override_operation` serves
//! every routable request through [`modelled_refusal::ModelledRefusal`], which answers that
//! refusal with every member the model declares.

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service,
};
use std::sync::Arc;

/// How this service's `awsJson1_0` responses carry an INSTANT and a REFUSAL — the form a
/// date-time member takes, the status every client error is answered with, and the member an
/// authorization refusal states its sentence in.
///
/// Public: its client-error status is read by this crate's suites rather than restated.
pub mod wire;

/// WHICH members the answer to a cluster UPDATE reports — the cluster's identity, status and
/// configuration, and not the two instants its lifecycle is reported at, which the cluster
/// reads report. Applied by [`wire`], the one seam this service renders a success body
/// through.
mod cluster_update_projection;

/// How this service words the framework's BOUNDARY refusal of a request whose values break
/// the constraints its model declares — the envelope it states them in, and the clause whose
/// value it withholds.
mod validation_refusal;

/// How a refusal the framework rendered reaches the caller as the WHOLE modelled
/// `ValidationException` — its `@required` reason and its field list beside the sentence
/// `override_refusal` can return.
mod modelled_refusal;

/// The `com-amazonaws-pcs-awsparallelcomputingservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// This service's wire protocol, built ONCE here because `override_protocol` hands
    /// out a borrow of it rather than a new one per request.
    protocol: wire::PcsJsonProtocol,
    /// The wrapper every routable request is served through, so a refusal the framework
    /// rendered carries the modelled members of this service's `ValidationException`. Held
    /// in a field, built once, because `override_operation` hands back a reference to it.
    modelled_refusal: ::service_common::restated_refusal::CompletedRefusalOperation,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
            protocol: wire::PcsJsonProtocol::new(),
            modelled_refusal: modelled_refusal::completing_the_refusal(),
        }
    }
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
        // Every request the generated routing table can serve is served through the
        // framework exactly as that table would, and then answers a `ValidationException`
        // the framework rendered for it as the whole modelled shape (see
        // [`modelled_refusal`]). The routing stays the model's: a request the table cannot
        // serve is declined here, so the router answers it as the unroutable request it is.
        ::service_common::restated_refusal::routes(&self.entry, req)
            .then_some(&self.modelled_refusal as _)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it. What this service words differently is the ENVELOPE the clauses are
        // joined in and the VALUE half of a clause about a value's SIZE or MAGNITUDE — both
        // exactly as the refusals its handlers word state them
        // (`crate::state::constraint_violations`). Everything else — the member paths, every
        // requirement and the error code — stays the framework's, so the two cannot drift.
        // See [`validation_refusal`].
        //
        // That module states the WHOLE modelled shape, of which only the code and the
        // message fit through this seam, so it records the refusal for the request being
        // served and [`modelled_refusal::ModelledRefusal`] answers it with every member the
        // model declares: `reason` is `@required`, so a body without it is not the error the
        // model declares.
        validation_refusal::constraint_refusal(refusal)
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

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // The model-derived protocol is `awsJson1_0`, and so is this one: it delegates
        // routing and request deserialization to the framework's own `awsJson1_0`, and
        // differs in the form a `date-time` member's instant takes on the wire and in the
        // REFUSAL envelope — the status a client error is answered with, and the member a
        // refusal of the CALLER carries its sentence in. See [`wire`] for all three rules.
        Some(&self.protocol)
    }
}
