// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-omics-omics` service: how it claims requests and how it words the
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
//!
//! A sixth seam, `override_protocol`, is the one this service DOES take: every timestamp
//! member of this model declares `@timestampFormat("date-time")`, so each instant it
//! reports is an RFC 3339 string rather than the protocol's default epoch-seconds number;
//! and no answer of this API carries an empty JSON array, which is the one presence rule
//! [`collection_members`] states.
//!
//! `override_refusal` is taken too, and its whole body is [`validation`]: the two renderings
//! this service's constraint-violation messages differ from the framework's by are stated
//! there, for a constraint CLASS rather than for an operation or a member.
//!
//! One class of modelled constraint reaches no seam at all, because the centralized walk reads
//! a member schema's traits and a UNION member's schema carries none: those constraints live
//! in [`union_member_constraints`], enforced by the handler of the operation carrying the
//! union ahead of every lookup it makes, and worded by [`validation`] like every other.
//!
//! `override_operation` is taken for the two reasons stated in [`data_plane`]: a boundary
//! refusal is worded by the PLANE that serves the operation ([`planes`]), which the member
//! path a refusal carries cannot tell apart, and the reads whose body is a stored file's
//! bytes are labelled with the media type this API's storage endpoint announces rather than
//! with the one the payload's blob implies ([`payload_media_type`]). It is NOT a re-route —
//! the operation served is the one the generated routing table names.
//!
//! It is taken for one request the routing table names NO operation for as well: a fetch of
//! the README address a workflow read reports for a README export, which this emulator serves
//! itself because a URL it announces has to be one a caller can reach
//! ([`workflow_readmes`]).
//!
//! And it carries one STAGE ahead of the served operation: the service role a request hands
//! this API is authorized before the application reads the call, so a role the authorization
//! layer cannot resolve is refused by that layer instead of by the modelled constraint on the
//! member ([`passed_role`]).

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The layer every modelled operation is served through, which puts it in scope.
mod data_plane;

/// How this API states a collection member that holds nothing, over the shared date-time
/// codec: the protocol `override_protocol` hands back. Public because the member ids it keys
/// on are a transcription of this model, which `tests/all/collection_member_presence.rs`
/// re-derives from the shipped model file.
pub mod collection_members;

/// Which of this API's planes serves the request, and how that plane words a refusal.
mod planes;

/// The media type a read answering with a stored file's bytes labels that body with.
mod payload_media_type;

/// The service role a request hands this API, authorized ahead of the request's members.
mod passed_role;

/// How a request the framework refused before any handler ran is worded.
mod validation;

/// The modelled constraints of a request's UNION members, which the centralized walk does not
/// reach. `pub(crate)` because the handler of an operation taking such a union enforces them
/// ahead of every lookup it makes, which is the earliest seam this crate owns.
pub(crate) mod union_member_constraints;

/// Serves the README content behind the address a workflow read reports for a README export.
mod workflow_readmes;

/// Where this crate's HAND-AUTHORED type modules are declared, because the `mod` line of one
/// cannot live in the `@generated` `src/ops/types/mod.rs`; see `src/ops/types_local/mod.rs`.
#[path = "ops/types_local/mod.rs"]
pub mod types_local;

/// The `com-amazonaws-omics-omics` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// This service's wire protocol, built ONCE here because
    /// [`Service::override_protocol`] hands back a borrow of it.
    protocol: collection_members::CollectionMembersRestJson,
    /// Serves the README addresses `GetWorkflow` and `GetWorkflowVersion` report for a README
    /// export, from the SAME shared engine the generated entry threads into every operation —
    /// not a second copy of the store (see [`workflow_readmes`]).
    readmes: workflow_readmes::WorkflowReadmes<Eng>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            protocol: collection_members::CollectionMembersRestJson::new(),
            readmes: workflow_readmes::WorkflowReadmes::new(engine),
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
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // read with the protocol THIS REQUEST is served in — the same resolution the layer's
        // own run performs — so the request this claims and the operation it delegates to
        // cannot drift apart. The operation it names is the one served: the layer runs that
        // very walk with the served operation in scope, so this service's refusal wording
        // can be the serving PLANE's own ([`planes`]), and owns ONE response header, the
        // media type a stored file's bytes are labelled with (see [`data_plane`]). Every
        // modelled operation is served through it, because every plane of this API words a
        // refusal its own way; a request the routing table names no operation for is not
        // claimed here and is answered exactly as before.
        // A fetch of a README address this service announced names no modelled operation at
        // all, so there is no routing key to resolve for it: the plane that serves the
        // content is named here, and it declares the signature scheme the front door holds
        // that fetch to ([`workflow_readmes`]). Every method addressed to one reaches that
        // plane, which decides the method itself — a read is served and anything else is
        // refused as a method — rather than falling through to the router's answer for an
        // unrouted request.
        if workflow_readmes::addresses_readme_content(req) {
            return Some(&self.readmes as &dyn ErasedOperation);
        }
        let definition = self.definition();
        let key = definition.wire_protocol(req).protocol().routing_key(req).ok()?;
        definition.routing_table().get(key)?;
        // Ahead of the served operation stands the stage that decides the SERVICE ROLE the
        // request hands this API ([`passed_role`]): the layer in front of the application
        // authorizes that role before anything behind it reads the call, so a role it
        // cannot resolve is refused here rather than by the modelled constraint on the
        // member, which the walk behind this seam would reach first.
        if passed_role::names_a_role_that_authorizes_nobody(req) {
            return Some(&passed_role::UNAUTHORIZED_ROLE as &dyn ErasedOperation);
        }
        Some(&data_plane::SERVED_OPERATION_LAYER as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. The whole choice lives in `validation`, which keeps the
        // modelled `ValidationException` code the message travels with and restates only
        // the renderings this service's own refusals differ from the framework's by.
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

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // Every timestamp member of this model declares
        // `@timestampFormat("date-time")` — a sequence store's `creationTime` and
        // `updateTime`, an upload's `creationTime`, a run's `startTime` and `stopTime`,
        // a job's `completionTime` — so every instant this service reports is an RFC
        // 3339 string rather than the protocol's default epoch-seconds number, and a
        // date-time string a request carries for one of them is read back the same way.
        // `tests/all/response_member_wire_form.rs` reads that claim off the shipped model, so a
        // member that later declared another format would fail there rather than go out
        // in the wrong form. The codec is otherwise the model's own `restJson1`, with the one
        // presence rule this API's wire follows for a collection member that holds nothing
        // ([`collection_members`]).
        Some(&self.protocol)
    }
}
