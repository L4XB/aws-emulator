// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-health-awshealth-20160804` service: how it claims requests and how it words the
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
//!   correctly. THIS SERVICE USES IT as the account-level Amazon Web Services Support
//!   subscription gate: an account whose plan does not qualify is refused there, ahead
//!   of every operation's state access — but NOT ahead of the rules the model declares
//!   about the request's own input, which that gate answers first (see
//!   [`constraint_precedence`]).
//! - `override_refusal` — EDITED HERE. A request refused for breaking a rule the model
//!   declares about its input is stated the way AWS states it, through the shared
//!   renderer every service on a JSON protocol words such a refusal with. Both refusal
//!   paths — the centralized walk and the subscription gate below — come through it.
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

mod constraint_precedence;

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use aws_smithy_schema::{Schema, ShapeId, ShapeType};
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, OperationContext, Refusal, Refused, ServerHttpProtocol,
    Service, Violation,
};
use std::sync::Arc;

/// The wire error code every Health API operation answers when the calling account
/// holds no qualifying Amazon Web Services Support plan.
///
/// The shape is NOT in this service's model (`smithy_query(shape=
/// "SubscriptionRequiredException")` finds nothing, and no operation lists it), so its
/// wire form is recorded behaviour: HTTP 400 with the awsJson1_1 body's `__type`
/// naming it. A client branches on that pair, so they are the requirement here; the
/// service documentation names the code too ("you receive a
/// `SubscriptionRequiredException` error").
const SUBSCRIPTION_REQUIRED_CODE: &str = "SubscriptionRequiredException";

/// The status that refusal carries. 400, not 403: it is the status the service is
/// recorded answering, and it is terminal, so an SDK does not retry a call that cannot
/// succeed until the account's plan changes.
const SUBSCRIPTION_REQUIRED_STATUS: u16 = 400;

/// The sentence that refusal carries, built from the documented requirement
/// (`smithy_query(query="doc",shape="AWSHealth_20160804")`: "You must have a Business,
/// Enterprise On-Ramp, or Enterprise Support plan from Amazon Web Services Support to
/// use the Health API"). The documentation fixes no wording for the refusal itself, so
/// this text is an EXAMPLE of the message rather than part of the contract — the
/// status and the code above are what a client reads.
const SUBSCRIPTION_REQUIRED_MESSAGE: &str =
    "You must have a Business, Enterprise On-Ramp, or Enterprise Support plan from \
     Amazon Web Services Support to use the Health API.";

/// The `message` member of the synthetic `SubscriptionRequiredException` error shape.
static SUBSCRIPTION_REQUIRED_MESSAGE_MEMBER: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#SubscriptionRequiredException$message",
        "smithy.framework",
        "message",
    ),
    ShapeType::String,
    "message",
    0,
);

/// Schema for the synthetic `SubscriptionRequiredException` error shape.
///
/// Deliberately in the `smithy.framework` namespace, for the same reason
/// `crate::scaffolded`'s synthetic shapes are: the shape is absent from this service's
/// model, so it must not collide with a modeled one. The wire `__type` is
/// [`SUBSCRIPTION_REQUIRED_CODE`], which the protocol writes from the error code it is
/// handed, not from this schema's id.
static SUBSCRIPTION_REQUIRED_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#SubscriptionRequiredException",
        "smithy.framework",
        "SubscriptionRequiredException",
    ),
    ShapeType::Structure,
    &[&SUBSCRIPTION_REQUIRED_MESSAGE_MEMBER],
);

/// The payload of that refusal: the one `message` member the recorded body carries.
#[derive(Debug, Clone)]
struct SubscriptionRequiredException {
    message: &'static str,
}

impl SerializableStruct for SubscriptionRequiredException {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&SUBSCRIPTION_REQUIRED_MESSAGE_MEMBER, self.message)?;
        Ok(())
    }
}

/// The account-level Amazon Web Services Support subscription check that fronts EVERY
/// operation of this API.
///
/// It is an operation rather than a line in each handler because the check precedes the
/// request's own state access: the service documentation gates the API, not one call, so
/// a request from an account with no qualifying plan is refused before any stored event
/// is looked up. Served through [`Service::override_operation`], the one dispatch-path
/// seam that can answer a request without running the operation the routing key names.
///
/// What it does NOT precede is the model's own rules about the request: a request
/// carrying a value outside a declared bound, or missing a member its input shape
/// requires, is refused for THAT — the 400 `ValidationException` naming the member and
/// the rule — because the fault is in the request rather than in the account. Those
/// violations are collected by [`constraint_precedence`] through the framework's own
/// boundary walk, so a gated call and an ungated one are refused for the same reason in
/// the same words.
///
/// It declares no auth schemes of its own, so the modeled operation the request names
/// still decides how the request must be signed: an unsigned call is refused as
/// unauthenticated before this ever runs, exactly as the real service orders the two.
///
/// The subscription is a property of ONE account, and this emulator serves exactly one
/// — the canonical emulator account every stored Health record is built from. So the
/// plan is read from this service's single store and the decision is the same for every
/// caller: there is no second account here to hold a different plan, and nothing in the
/// request selects one.
struct SubscriptionGate {
    /// Every modelled rule a request breaks, for the operation its routing key names —
    /// [`constraint_precedence::violations`] instantiated for this service's engine.
    ///
    /// Held as a function pointer so this gate names no engine type: the operation types
    /// the walk reads a request against are generic over the engine, while the gate
    /// itself is a plain [`ErasedOperation`] the dispatch path hands a `&dyn Service`.
    violations: fn(&str, &dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>,
}

impl ErasedOperation for SubscriptionGate {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        // The context carries request metadata only; the two refusals below read the
        // request itself and the protocol it is served in.
        let _ = ctx;
        Box::pin(async move {
            // The request's OWN faults first. A value outside a declared bound, or an
            // absent required member, is answered as the refusal it is — in the envelope
            // the framework renders every such refusal in, through this service's own
            // refusal-wording seam, so this path and the centralized sequence's cannot
            // word one differently.
            let wire = svc.definition().wire_protocol(req);
            let protocol = wire.protocol();
            let routing_key = protocol.routing_key(req).unwrap_or_default();
            let violations = (self.violations)(routing_key, protocol, req);
            if !violations.is_empty() {
                let chosen = svc.override_refusal(&Refusal::Invalid(violations.clone()));
                return svc.definition().refusal_response(
                    ProtocolError::Invalid(violations),
                    chosen,
                    req,
                );
            }
            // Nothing else about the request can change the answer: the refusal is about
            // the ACCOUNT, so every operation and every well-formed input gets the same
            // one. The request is handed to the error renderer below so the refusal
            // closes the envelope of the protocol this request is served in.
            let payload = SubscriptionRequiredException {
                message: SUBSCRIPTION_REQUIRED_MESSAGE,
            };
            // Rendered through this service's own modeled protocol, so the envelope
            // (the awsJson1_1 body with `__type`, and that protocol's content type) is
            // the one every other error of this service answers in.
            svc.definition()
                .protocol()
                .serialize_error(
                    &payload,
                    &SUBSCRIPTION_REQUIRED_SCHEMA,
                    SUBSCRIPTION_REQUIRED_CODE,
                    SUBSCRIPTION_REQUIRED_STATUS,
                )
                .unwrap_or_else(|error| svc.definition().framework_error_response(error, req))
        })
    }
}

/// The `com-amazonaws-health-awshealth-20160804` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same shared engine the generated entry handed to every operation, kept here
    /// too because the subscription gate below reads this service's store before any
    /// operation runs.
    engine: Arc<Eng>,
    /// Held in a field, not built per request: [`Service::override_operation`] hands
    /// back a borrow of `self`.
    subscription_gate: SubscriptionGate,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            engine,
            subscription_gate: SubscriptionGate {
                // The one place the engine type is pinned onto the gate: the walk reads a
                // request against the input shape of an operation generic over it.
                violations: constraint_precedence::violations::<Eng>,
            },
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
        // THE SUBSCRIPTION GATE. Every operation of the Health API is served only to
        // an account whose Amazon Web Services Support plan qualifies; the check is on
        // the account, so it belongs here — ahead of any handler's filtering,
        // aggregation or pagination — rather than in each handler. It does not precede
        // the model's own rules about the request: the gate answers a request that
        // breaks one for THAT first (see `SubscriptionGate`).
        //
        // Only a request that names an operation this service BINDS is gated: one that
        // names none is answered by the routing-error path, as it is for a subscribed
        // account, so a routing mistake stays diagnosable instead of being reported as
        // a subscription problem.
        let bound = self
            .entry
            .protocol()
            .routing_key(req)
            .is_ok_and(|key| self.entry.routing_table().get(key).is_some());
        if !bound {
            return None;
        }
        // No store reachable: let the request through to its operation, which answers
        // that with its own 501 channel rather than reporting a subscription problem
        // the emulator cannot actually have checked.
        let state = crate::state::service_state(&*self.engine)?;
        let (allowed, plan) = {
            let store = state.lock();
            (store.health_api_allowed(), store.support_plan.clone())
        };
        if allowed {
            return None;
        }
        // Record the decision, so a refusal is attributable: an operator seeing every
        // call answered with `SubscriptionRequiredException` can tell this gate from a
        // routing or authentication refusal, and can see which plan was read.
        tracing::debug!(
            operation = self.entry.protocol().routing_key(req).unwrap_or("<unresolved>"),
            support_plan = plan.as_deref().unwrap_or("<none>"),
            "health: refusing the call; the account's plan does not qualify for the Health API"
        );
        Some(&self.subscription_gate as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // Both refusal paths of this service come through here — the centralized walk
        // for a subscribed account, and `SubscriptionGate` for every other one — so the
        // sentence a broken input rule is stated in is written once.
        //
        // The code and the envelope are the framework's (400 `ValidationException`, then
        // `<N> validation error(s) detected: ` over one clause per rule); what the shared
        // renderer changes are the two renderings AWS does differently from the
        // framework's default, both of them cross-service rather than this service's: a
        // `@pattern` requirement is quoted WITHOUT the whole-value anchors the model
        // wraps it in — a client that lifts the expression out of the message gets the
        // one the service advertises — and a collection that broke its `@length` is
        // stated with no value, a list having no scalar rendering to quote. The rules
        // CHECKED are untouched: only the words are.
        //
        // Anything that is not a constraint refusal (an unauthenticated caller) keeps the
        // framework's wording, which the renderer signals by answering `None`.
        service_common::validation_message::aws_validation_refusal(refusal)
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
