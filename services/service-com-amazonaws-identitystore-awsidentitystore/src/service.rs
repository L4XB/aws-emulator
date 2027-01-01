// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-identitystore-awsidentitystore` service: how it claims requests and how it words the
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
//!   correctly, or serve the one the table names through a wrapper. This service
//!   serves every modelled request through [`request_id`], so the answer to a request
//!   refused BEFORE any handler ran still names the request it failed; the operation run
//!   is the one the generated routing table names, and a request the table cannot serve
//!   is left to the routing failure below.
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

use service_common::query_error_envelope::modeled_operation;
use smithy_server_runtime::{http, ErasedOperation, Refusal, Refused, Service};
use std::sync::Arc;
/// How this service words a request the boundary validator refused. A submodule rather
/// than a block in this file: it is the longest of the seams and it is driven by the
/// MODEL (the constraint a value failed, the shapes a member targets), while everything
/// else here is routing.
pub mod validation;

/// The `RequestId` an exception body states, for the refusals no handler words: the ones
/// the boundary validator raises before any handler runs. A submodule for the same reason
/// [`validation`] is one — it is about the exception ENVELOPE rather than about routing.
pub mod request_id;

/// The request a refusal is about, carried to the one layer that words it: a clause about
/// a COLLECTION member quotes the collection the caller sent, which the refusal the
/// framework hands over does not carry. A submodule because it is about the request's
/// VALUES rather than about routing or wording.
pub mod refused_request;

/// WHICH member of an exception body a refusal's text is stated in — the framework's own
/// for a refusal the framework raised, the modelled one for a refusal this service's checks
/// raised. A submodule for the same reason [`validation`] is one: it is about the exception
/// ENVELOPE rather than about routing.
pub mod stated_message;

/// The wire error code every refused REQUEST of this service carries: the model's own
/// `ValidationException`, whose `@httpError` is the 400 the protocol renders it at. Named
/// once because two layers answer it — the framework's refusals, reworded by
/// `override_refusal`, and the checks this service applies before them
/// ([`ServedRequest`]).
const VALIDATION_ERROR_CODE: &str = "ValidationException";

/// The wire error codes of the error classes this service answers with a status its model's
/// `@httpError` does not state. The codes themselves are unchanged on the wire: it is the
/// STATUS beside each that this service decides here.
const RESTATED_STATUS_ERROR_CODES: [&str; 2] = ["ResourceNotFoundException", "ConflictException"];

/// The HTTP status this service answers those classes with.
///
/// This service's wire reports a resource it does not hold, and a request whose
/// precondition or uniqueness claim it cannot meet, as a 4xx CLIENT fault at the status its
/// other client faults use — not at the separate 404 and 409 its published model's
/// `@httpError` declares for those shapes. A caller still branches on the error code, which
/// is what names the failure.
const CLIENT_FAULT_STATUS: u16 = 400;

/// The HTTP status this service answers a modelled error with: the status the model
/// declares for that error shape, except for the classes whose status this service restates
/// ([`RESTATED_STATUS_ERROR_CODES`]), which it serves at [`CLIENT_FAULT_STATUS`].
///
/// Keyed on the WIRE ERROR CODE, so it holds for every operation that raises the class
/// and for every resource kind it names — there is one status per error class, decided
/// once, rather than one per handler. `modeled` is what the error shape's own
/// `@httpError` states, and every other class keeps it.
pub fn error_status(error_code: &str, modeled: u16) -> u16 {
    if RESTATED_STATUS_ERROR_CODES.contains(&error_code) {
        CLIENT_FAULT_STATUS
    } else {
        modeled
    }
}

/// The `com-amazonaws-identitystore-awsidentitystore` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The wrapper every modelled request is served through, so every exception this
    /// service answers names the request it failed — see [`request_id`] — and so the
    /// refusal renderer can quote a collection member the request carried — see
    /// [`refused_request`]. Built once here rather than per request, because
    /// `override_operation` hands back a borrow of it.
    exceptions: ServedRequest,
}

/// The one operation every modelled request of this service is served through: the
/// framework's own sequence for the operation the routing table names, with the two things
/// this service does around it — the CHECKS it applies itself, before that sequence's walk
/// ([`crate::state::applied_violations`]), and the request id every exception names its
/// request by ([`request_id`]). The request's own values stay reachable throughout, so a
/// refusal can quote the collection member it is about ([`refused_request`]).
///
/// It holds no operation of its own and makes no routing decision: the operation it serves
/// is the one the generated table named, and a request this service's own checks accept is
/// served by that sequence unchanged.
pub struct ServedRequest {
    reported: request_id::ExceptionsNamingTheirRequest,
}

impl ErasedOperation for ServedRequest {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> smithy_server_runtime::BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        Box::pin(refused_request::serving(
            refused_request::RequestValues::of(req),
            async move {
                // The constraints this service applies ITSELF: the ones the framework's
                // walk cannot see, because the model's trait is wider than the expression
                // this API applies or because no walk visits that part of a request at
                // all. They are asked FIRST, so a request outside them is refused before
                // anything is resolved — and worded by the one renderer that words every
                // refusal of this service, reached through the same seam the framework
                // reaches it through, so the two cannot drift.
                let violations = refused_request::served_request(crate::state::applied_violations)
                    .unwrap_or_default();
                if let Some(message) = validation::applied_message(&violations) {
                    let answer = svc.definition().refusal_response(
                        ::aws_smithy_schema_server::ProtocolError::Invalid(violations),
                        Some(Refused {
                            code: VALIDATION_ERROR_CODE.to_string(),
                            message,
                        }),
                        req,
                    );
                    // The refusal is THIS service's, so its text is stated where this
                    // service's own exceptions state it — the modelled member — rather than
                    // in the member the framework's renderer, which answered it, writes
                    // ([`stated_message`]).
                    return request_id::reported(stated_message::with_modelled_message_member(
                        answer,
                    ));
                }
                // The constraints of the members the framework's walk is NOT driven over,
                // because the set this API applies to them is wider than the modelled one
                // ([`crate::state::unwalked_violations`]). This refusal is the WALK's — the
                // same clause, the same expression and the same message member — so it is
                // answered through the framework's renderer and left in that renderer's
                // member, unlike the checks above.
                let unwalked = refused_request::served_request(crate::state::unwalked_violations)
                    .unwrap_or_default();
                if let Some(message) = validation::message(&unwalked) {
                    return request_id::reported(svc.definition().refusal_response(
                        ::aws_smithy_schema_server::ProtocolError::Invalid(unwalked),
                        Some(Refused {
                            code: VALIDATION_ERROR_CODE.to_string(),
                            message,
                        }),
                        req,
                    ));
                }
                self.reported.run(svc, req, ctx).await
            },
        ))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The modelled operation this is served through is what decides, so serving it
        // through this wrapper cannot weaken its schemes.
        self.reported.auth_schemes()
    }
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
            exceptions: ServedRequest {
                reported: request_id::exceptions_naming_their_request(),
            },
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
        // Serve the operation the generated routing table names for this request, through
        // the one wrapper that names the request every exception of this service reports
        // ([`request_id`]). The wrapper holds no operation of its own and makes no routing
        // decision: the operation it delegates to is the one the table named here, so the
        // framework still owns the whole deserialize -> validate -> handle -> serialize
        // sequence and every status, code and message it answers with.
        //
        // A request the table cannot serve is NOT claimed, so it stays the routing failure
        // `override_routing_error` below renders rather than being answered by a wrapper
        // with no operation behind it.
        modeled_operation(self, req)?;
        Some(&self.exceptions)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it.
        //
        // This service states a constraint violation in the AWS validation envelope
        // with its own three rules — the reported `@pattern` is the expression the
        // service applies rather than the model's trait text, a `@sensitive` member's
        // value is not echoed, and violations on the elements of a list member are
        // reported once at that member with its element shape's whole constraint set.
        // All three live in [`validation`].
        //
        // The STATUS and the CODE are already what the model declares for this
        // refusal (`ValidationException`, `@httpError(400)`); only the MESSAGE
        // differs. The code is restated unchanged alongside it, because `Refused`
        // carries both and a message without its matching code is worse than leaving
        // both alone.
        //
        // An authentication refusal is left to the framework: it is not a
        // modelled-input failure and this service does not restate it.
        //
        // `Refused` carries a code and a message and no third member, so the modelled
        // `RequestId` of the exception this renders cannot be stated here; it is stated on
        // the way out, by the wrapper every modelled request is served through
        // ([`request_id`]).
        let Refusal::Invalid(violations) = refusal else {
            return None;
        };
        Some(Refused {
            code: VALIDATION_ERROR_CODE.to_string(),
            message: validation::message(violations)?,
        })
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
