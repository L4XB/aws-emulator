// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-route53globalresolver-ec2dnsglobalresolvercustomerapi` service: how it claims requests and how it words the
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
//!   correctly, or answer one before the modelled walk runs. This service uses it for
//!   the authorization it takes on a caller-supplied resource ARN ahead of that walk
//!   (`resource_arn_authorization`), and for the listings whose input the framework's
//!   HTTP binding cannot read (`query_bound_listing`); every other request
//!   resolves through the generated routing table.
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

use smithy_server_runtime::{http, ErasedOperation, Refusal, Refused, Service};
use std::sync::Arc;

/// The authorization this service takes on a caller-supplied resource ARN ahead of the
/// modelled constraints on the member that carried it: a value that names no resource is an
/// authorization failure, not a validation one.
mod resource_arn_authorization;

/// The Region a request's SigV4 credential scope names, and the refusal of a scope naming
/// another one than this single-Region endpoint serves — see that module.
mod credential_scope_region;

/// `ListCoreNetworkEndpoints`'s own query-string binding, which the framework's
/// `@httpQueryParams` binding cannot do — see that module.
mod core_network_endpoint_listing;

/// `ListAccessSources`'s own query-string binding, for the same reason.
mod access_source_listing;

/// The gate both of those listings are served through, and the reading of the members they
/// bind from the query string. Reached from `crate::ops` too: the per-operation half of the
/// binding lives in the operation's own file.
pub(crate) mod query_bound_listing;

/// The layer every other operation is served behind, so a request refused before its handler
/// runs is refused at the right stage — see that module.
mod refused_requests;

/// How this service WORDS such a refusal, whichever of its two seams answered it — see that
/// module.
mod stated_refusal;

/// How a body value the modelled member it is bound to cannot be READ from is refused, which is
/// a different error class from a value that was read and then broke a rule — see that module.
mod unreadable_values;

/// The error code this service answers a request refused for a modelled input
/// constraint with: the `ValidationException` (`@httpError 400`) every operation of
/// this service declares, which is also the code the framework's own default picks
/// there. Restated here because a reworded refusal replaces the code and the message
/// together.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `com-amazonaws-route53globalresolver-ec2dnsglobalresolvercustomerapi` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The 403 answer for a request whose credential scope names another Region than this
    /// endpoint serves. Held here for the reason below; it carries no state either, because
    /// the refusal states nothing of the request.
    deny_misregioned_credential: credential_scope_region::DenyMisregionedCredential,
    /// The 403 answer for a call that names its resource by a value that is not an ARN. Held
    /// here so [`Service::override_operation`] can hand out a reference to it; it carries no
    /// state, because the denial is built from the request alone.
    deny_unnamed_resource: resource_arn_authorization::DenyUnnamedResource,
    /// `ListCoreNetworkEndpoints` served off its own query-string binding, for the reason
    /// [`query_bound_listing`] states. Held here for the same reason as above:
    /// [`Service::override_operation`] hands back a borrow.
    list_core_network_endpoints:
        core_network_endpoint_listing::ListCoreNetworkEndpointsFromQuery<Eng>,
    /// `ListAccessSources` served off its own query-string binding, held for the same reason.
    list_access_sources: access_source_listing::ListAccessSourcesFromQuery<Eng>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            deny_misregioned_credential: credential_scope_region::DenyMisregionedCredential,
            deny_unnamed_resource: resource_arn_authorization::DenyUnnamedResource,
            list_core_network_endpoints: core_network_endpoint_listing::serving(Arc::clone(
                &engine,
            )),
            list_access_sources: access_source_listing::serving(engine),
        }
    }

    /// Does `req` address a resource this service cannot authorize the caller against — a
    /// `resourceArn` that is not an ARN at all?
    ///
    /// The read itself is [`resource_arn_authorization::unauthorized_resource`], the one the
    /// refusal is built from too, so the gate and the message it answers with cannot disagree
    /// about which request is refused.
    fn names_no_resource_to_authorize(&self, req: &aws_smithy_runtime_api::http::Request) -> bool {
        let protocol = self.entry.wire_protocol(req);
        resource_arn_authorization::unauthorized_resource(protocol.protocol(), req).is_some()
    }
}

impl Service for EmulatedService<::engine::InMemoryEngine> {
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
        // A credential scope addresses ONE endpoint, and this service's is served from a single
        // Region: a request scoped to another one is a signature for a different endpoint, which
        // is refused ahead of everything else — authentication precedes authorization, which
        // precedes validation ([`credential_scope_region`]).
        if credential_scope_region::scoped_to_another_region(req) {
            return Some(&self.deny_misregioned_credential);
        }
        // Authorization comes before request validation: an operation whose only addressed
        // resource is the ARN the caller supplies is authorized against that value as
        // supplied, so one that is not an ARN names no resource a policy statement could
        // have granted and is refused `AccessDeniedException` (403) here rather than falling
        // to the modelled `@pattern` rejection (400) the framework's pre-handler walk would
        // answer with. See [`resource_arn_authorization`]. Every other request resolves
        // through the generated routing table — bar the listings whose input the framework
        // cannot bind at all, which are served off their own bindings
        // ([`query_bound_listing`]).
        if self.names_no_resource_to_authorize(req) {
            return Some(&self.deny_unnamed_resource);
        }
        let key = self.entry.protocol().routing_key(req).ok()?;
        if key
            == core_network_endpoint_listing::ListCoreNetworkEndpointsFromQuery::<
                ::engine::InMemoryEngine,
            >::routing_key()
        {
            return Some(&self.list_core_network_endpoints as &dyn ErasedOperation);
        }
        (key
            == access_source_listing::ListAccessSourcesFromQuery::<::engine::InMemoryEngine>::routing_key())
            .then_some(&self.list_access_sources as &dyn ErasedOperation)
            .or_else(|| {
                // Every other modelled operation is served behind the layer that still holds
                // the request, so a refusal taken before its handler runs is taken at the
                // right stage and in this service's own words ([`refused_requests`]). The key
                // is the generated table's own, so a request this resolves is the request that
                // table would have resolved, and a key the model does not name resolves to
                // `None` here exactly as it does there.
                refused_requests::serves(key)
                    .then_some(&refused_requests::REFUSED_REQUESTS as &dyn ErasedOperation)
            })
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // The words are [`stated_refusal`]'s. The layer that serves every modelled operation
        // ([`refused_requests`]) words its refusals through the same module — it re-reads the
        // request, so a clause stated at a collection member can quote the collection the
        // caller sent — so a refusal reads the same whichever of the two answered it, and the
        // one thing only the request can supply is left out here rather than guessed. The code
        // travels with the message: it stays the modelled `ValidationException` (HTTP 400),
        // which is what the framework answers too. An authentication refusal is not an
        // input-constraint failure, so it keeps the framework's 403 code and wording.
        stated_refusal::stated_without_the_request(refusal)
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
