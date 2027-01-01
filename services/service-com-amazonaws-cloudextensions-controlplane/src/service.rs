// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-cloudextensions-controlplane` service: how it claims requests and how it words the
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
//!   correctly, or serve one through a front that answers ahead of the generated walk.
//!   THIS SERVICE USES IT: an operation whose input reaches a union is served through
//!   [`union_arity`], which refuses a request that does not set exactly one member of that
//!   input member — a decision the request READ makes, which no handler can reach.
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
//! member of this model targets a timestamp shape declaring `@timestampFormat("date-time")`,
//! so each instant it reports is an RFC 3339 string rather than the protocol's default
//! epoch-seconds number.

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service,
};
use std::collections::HashMap;
use std::sync::Arc;

mod constraint_report;

/// How a request that does not set exactly one member of a union-typed input member is
/// answered: this service's own modelled `ValidationException` where it set two, and the
/// member read as unstated where it set none. See that module's own docs.
mod union_arity;

/// How a union-typed member a request carries with NO member set is taken off the request, so
/// the operation reads it as a member the request does not state. See that module's own docs.
mod unstated_unions;

/// The `com-amazonaws-cloudextensions-controlplane` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// This service's wire protocol, built ONCE here because
    /// [`Service::override_protocol`] hands back a borrow of it.
    protocol: ::service_common::date_time_json::DateTimeRestJson,
    /// The fronts that answer ahead of the generated walk, keyed by the operation each
    /// stands in front of: the union-arity refusal ([`union_arity`]). Held on the service
    /// because [`Service::override_operation`] hands back a borrow of `self`.
    request_fronts: HashMap<&'static str, Box<dyn ErasedOperation>>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // The one engine every crate that mounts this service names, spelled once so the
        // operation list below reads as it did when this constructor was generic.
        type Eng = ::engine::InMemoryEngine;
        let entry = crate::ServiceDefinition::new(engine);
        // Every operation whose input reaches a UNION: `Authentication` is the only one this
        // model declares, and these four are the inputs that reach it — a profile's
        // `extensionDefaults.interfaceDefaults.http.authentication` on the two profile
        // writes, and an entry's `interfaces.<id>.http.authentication` on the two entry
        // writes. An operation whose input reaches none would pay for a second reading of
        // every request and find nothing, which is why the front is wired only to these.
        let request_fronts = HashMap::from([
            union_arity::UnionArity::<crate::ops::create_profile::CreateProfile<Eng>>::serving(
                &entry,
            ),
            union_arity::UnionArity::<crate::ops::update_profile::UpdateProfile<Eng>>::serving(
                &entry,
            ),
            union_arity::UnionArity::<
                crate::ops::create_profile_entry::CreateProfileEntry<Eng>,
            >::serving(&entry),
            union_arity::UnionArity::<
                crate::ops::update_profile_entry::UpdateProfileEntry<Eng>,
            >::serving(&entry),
        ]);
        Self {
            entry,
            protocol: ::service_common::date_time_json::DateTimeRestJson::new(),
            request_fronts,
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
        // An operation whose input reaches a union is served through its `UnionArity` front,
        // so a request that sets that member other than exactly once is refused in this
        // service's own modelled `ValidationException` — carrying the `reason` and the
        // `errors` a caller is told to read — instead of in the generated reader's internal
        // phrasing, which no handler can replace because the arity is decided while the
        // request is read. Every other request, and every request the front finds nothing to
        // state, resolves through the generated routing table unchanged.
        let routing_key = self.entry.protocol().routing_key(req).ok()?;
        self.request_fronts
            .get(routing_key)
            .map(::std::convert::AsRef::as_ref)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // The one class this service words itself is a constraint a value inside a
        // COLLECTION broke: the walk reports it at the offending entry with the single
        // bound that failed, where this service reports it at the collection member, quoting
        // the entries it carried and naming the element shape's whole declared requirement
        // set (see [`constraint_report`]). Both the code and the message come back together,
        // as they must: a client branches on the code.
        //
        // A constraint on a member the request NAMES does not reach here at all — those
        // members carry `skip_validation`, and each operation states the modelled
        // `ValidationException` for them itself, with the `reason` and the `errors` a caller
        // is told to read (`crate::state::input_fields`).
        constraint_report::reworded(refusal)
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
        // Every timestamp member of this model — a profile's and a profile entry's
        // `createdAt` and `updatedAt`, an extension release's `releasedAt` — targets the one
        // timestamp shape this model declares, which carries the `date-time` form, so every
        // instant this service reports is an RFC 3339 string rather than the protocol's
        // default epoch-seconds number. The codec that applies it is otherwise the model's
        // own `restJson1`.
        Some(&self.protocol)
    }
}
