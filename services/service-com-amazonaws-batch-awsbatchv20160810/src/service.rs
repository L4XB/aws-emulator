// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-batch-awsbatchv20160810` service: how it claims requests and how it words the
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
//! A sixth seam, `override_protocol`, chooses the protocol every modelled answer is
//! serialized in. This service takes it for one framing rule only — an answer that carries
//! NO CONTENT carries no body — which lives in [`no_content`].
//!
//! ## The decision taken in front of every handler
//!
//! AWS decides at the IAM layer whether the caller may perform the action a request names,
//! ahead of the service resolving anything the request named. That decision lives in
//! [`authorization`] and is taken by the operation wrapper `override_operation` hands back
//! ([`request_id_header::RequestIdHeaderOperation`]), so a caller whose policies do not allow
//! the action is refused before any handler reads or writes anything.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! ## Naming the request a response answers
//!
//! Every response AWS sends names the request it answered, in the header this protocol
//! reports that id in (`x-amzn-RequestId`), on a success exactly as on a failure. This file
//! wires that report at the layers a response of this service is rendered by:
//! [`request_id_header::RequestIdHeaderOperation`] for everything an operation answers —
//! which reports the id a Batch refusal STATES in its message rather than a second one —
//! and `override_routing_error` below for the answer to a request that named no modelled
//! operation. See [`request_id_header`] for the rule and for the shared module that owns it
//! for every emulated service.

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service, Violation, ViolationKind,
};
use std::sync::Arc;

pub mod authorization;
pub mod frontend_values;
pub mod no_content;
pub mod request_id_header;
pub mod served_request;

use request_id_header::RequestIdHeaderOperation;

// The code a refusal the TAGGING ENDPOINT raises carries is that layer's own, not Batch's:
// one definition, in `crate::scaffolded`, which the handlers on that endpoint answer through
// as well, so the boundary and the handlers cannot drift to two codes for one layer.
use crate::scaffolded::FRONTEND_REFUSAL_CODE;

/// The error code AWS answers every OTHER refusal of a Batch request with.
///
/// This service's model declares exactly two errors on every operation —
/// `ClientException` (HTTP 400) and `ServerException` (HTTP 500) — so a client-side
/// refusal is a `ClientException`, whoever found it. The framework's synthetic
/// `ValidationException` is not in Batch's error set at all, so an SDK branching on the
/// code cannot match it.
const REFUSAL_CODE: &str = "ClientException";

/// The input member Batch's tag map arrives on, on every operation that takes one
/// (`TagResource$tags`, `CreateJobQueue$tags`, `RegisterJobDefinition$tags`, …).
const TAGS_MEMBER: &str = "tags";

/// The operations the TAGGING ENDPOINT serves — every operation this model binds to
/// `/v1/tags/{resourceArn}` (`smithy_query(query="operation",
/// operation="TagResource,UntagResource,ListTagsForResource")`).
///
/// That endpoint is a layer in FRONT of Batch's own control plane, and the two classify what
/// each OWNS: a refusal that layer raises about the call it serves answers its own
/// [`FRONTEND_REFUSAL_CODE`], while an operation of Batch's own plane — where `tags` is an
/// optional member beside the resource being created — answers the `ClientException` its model
/// declares. `TagResource` is the one operation of this set whose `tags` member is
/// `@required`, which is why an empty map means something different on each side. How many
/// user tags a resource ends up holding is ONE rule with one sentence on both sides, answered
/// under each side's own code ([`tag_map_refusal`]).
pub(crate) const TAGGING_ENDPOINT_OPERATIONS: [&str; 3] =
    ["TagResource", "UntagResource", "ListTagsForResource"];

/// The operations of Batch's OWN plane whose `tags` member the tagging layer judges as well:
/// the CONSUMABLE RESOURCE plane's create.
///
/// How many user tags a resource ends up holding is one rule, but which LAYER weighs the map
/// a create carried differs by plane, and the wire is what says which: a
/// `CreateConsumableResource` carrying 51 tags answers the tagging layer's own code over its
/// fixed sentence about the RESULTANT set ([`crate::state::tag_set_limit_message`]), bare,
/// while a `CreateComputeEnvironment` carrying 51 answers the `ClientException` Batch's own
/// frontend declares, with the count rule inside that frontend's envelope
/// ([`crate::state::tag_count_message`]). Nothing in the model separates them — every `tags`
/// member of this service targets `TagrisTagsMap` with the same declared length
/// (`smithy_query(query="operation", operation="CreateConsumableResource,\
/// CreateComputeEnvironment")`) — so the plane whose create the tag layer judges is named
/// here, beside the endpoint's own operations, and every other create keeps Batch's frontend
/// refusal.
const TAG_LAYER_JUDGED_OPERATIONS: [&str; 1] = ["CreateConsumableResource"];

/// Whether `violation` is about the tag map (the member itself, or a key or value inside
/// it), which is what sends the refusal through the tag map's own wording
/// ([`tag_map_refusal`]).
fn is_tag_violation(violation: &Violation) -> bool {
    violation.path == TAGS_MEMBER || violation.path.starts_with(&format!("{TAGS_MEMBER}."))
}

/// Whether `violation` is the tag map carrying MORE entries than its declared maximum — the
/// one rule each layer states in a fixed sentence of its own
/// ([`crate::state::tag_count_message`], [`crate::state::tag_set_limit_message`]) rather than
/// as a constraint clause.
///
/// It is the MEMBER's own length that fires this, so a key or a value inside the map is not
/// one of these: those are bounds of the key and value shapes, which the layer reports as
/// the framework words them.
fn is_tag_count_violation(violation: &Violation) -> bool {
    violation.path == TAGS_MEMBER && matches!(violation.kind, ViolationKind::MaxLength(_))
}

/// Whether the tag map of the request being served is judged by the TAGGING LAYER rather than
/// by Batch's own frontend: a call to the tagging endpoint itself
/// ([`TAGGING_ENDPOINT_OPERATIONS`]), or a create of the plane whose map that layer judges
/// too ([`TAG_LAYER_JUDGED_OPERATIONS`]). That is what decides who a refusal of the map
/// belongs to.
///
/// A refusal raised outside a served request names no operation, so it keeps the tagging
/// layer's classification — the layer in front answers whatever it is handed.
fn tag_map_judged_by_the_tag_layer() -> bool {
    served_request::with_served_request(|served| {
        let operation = served.operation.as_str();
        TAGGING_ENDPOINT_OPERATIONS.contains(&operation)
            || TAG_LAYER_JUDGED_OPERATIONS.contains(&operation)
    })
    .unwrap_or(true)
}

/// How a refusal of the TAG MAP is answered.
///
/// Each LAYER answers the ceiling in its own error and its own words. The tagging endpoint bound
/// to `/v1/tags/{resourceArn}` is a layer in front of Batch's own control plane: it owns the
/// RESULTANT tag set of the resource, and refuses one past the ceiling under its own code
/// ([`FRONTEND_REFUSAL_CODE`], HTTP 400) with its one fixed sentence about that set
/// ([`crate::state::tag_set_limit_message`]) — bare, with nothing of the request and no
/// envelope. It judges the map a create of the consumable-resource plane carried as well
/// ([`TAG_LAYER_JUDGED_OPERATIONS`]). An operation of Batch's OWN frontend — where `tags` is an
/// optional member beside the resource being created — validates the map THE REQUEST CARRIED
/// itself, and so answers the `ClientException` (HTTP 400) its model declares, stating the
/// count rule ([`crate::state::tag_count_message`]) inside that frontend's envelope
/// ([`crate::state::client_exception_message`]). Recorded evidence:
/// `CreateComputeEnvironment` carrying 51 tags answers `ClientException` with
/// `Error executing request, Exception : Number of tags exceeds 50., RequestId: <id>`, where
/// `CreateConsumableResource` carrying 51 and the tagging endpoint's own write of a map past
/// the ceiling both answer [`FRONTEND_REFUSAL_CODE`] with the resultant-set sentence. An SDK
/// built from this model could not match the tag layer's shape on a create at all: that
/// operation's error set does not declare it.
///
/// Every other bound of the map is a bound of the KEY or the VALUE shape inside it, and keeps
/// the clause the framework built from the request — it names the member and the bound it
/// failed, which is what the caller has to fix — classified by the layer that was called.
fn tag_map_refusal(violations: &[Violation]) -> Refused {
    let on_the_tagging_endpoint = tag_map_judged_by_the_tag_layer();
    let code = if on_the_tagging_endpoint {
        FRONTEND_REFUSAL_CODE
    } else {
        REFUSAL_CODE
    };
    let message = if !violations.iter().any(is_tag_count_violation) {
        constraint_message(violations)
    } else if on_the_tagging_endpoint {
        crate::state::tag_set_limit_message()
    } else {
        crate::state::client_exception_message(
            &crate::state::tag_count_message(),
            &crate::state::new_request_id(),
        )
    };
    Refused {
        code: code.to_string(),
        message,
    }
}

/// The clause the framework builds from `violations`: the member each one names and the
/// constraint it failed.
fn constraint_message(violations: &[Violation]) -> String {
    aws_smithy_schema_server::envelope(violations).unwrap_or_else(|| "invalid request".to_string())
}

/// The message Batch answers a refusal found INSIDE a member the request may not carry at all
/// with, and `None` for a violation on no such member.
///
/// The member's PRESENCE is what the service refuses, so the sentence that names it
/// ([`crate::state::inapplicable_member_detail`]) is answered ahead of — and instead of — the
/// sentence the value's own constraint would earn: a caller is told to remove the member,
/// not to pick another value for it. Enveloped, as every input-validation refusal Batch's
/// frontend raises is.
fn inapplicable_member_message(violation: &Violation) -> Option<String> {
    let detail = crate::state::inapplicable_member_detail(&violation.path)?;
    Some(crate::state::client_exception_message(
        detail,
        &crate::state::new_request_id(),
    ))
}

/// The message Batch answers a value outside the published RANGE of a member it states a rule
/// of its own for with, and `None` for a violation of any other class or of a member it
/// publishes no sentence for.
///
/// Worded BARE, without the frontend envelope: the one range refusal recorded for this service
/// carries the sentence alone ([`crate::state::bounded_value_message`]).
fn bounded_value_message(violation: &Violation) -> Option<String> {
    if !matches!(
        violation.kind,
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
    ) {
        return None;
    }
    crate::state::bounded_value_message(&violation.path)
}

/// The message Batch answers an ENUM-MEMBERSHIP refusal with, and `None` for a violation
/// of any other class.
///
/// A value outside the closed set a member's enum declares is a rule AWS Batch states
/// ITSELF: the sentence the validator of THAT member words it with
/// ([`crate::state::enum_value_refusal`]) — which names the member as the API spells it
/// and, for most of them, echoes the value it rejected — inside Batch's frontend envelope
/// where that validator's refusal is recorded wrapped, and alone where it is recorded bare.
/// Every enum member of this service is
/// a plain `String` in the generated input types, so the boundary validator is what finds
/// the value — but the words are the service's, which is why they are chosen here instead of
/// left to the framework's generic constraint rendering.
///
/// Two of those sentences are facts about the CALL rather than about the constraint: the
/// `state` member is worded differently per resource, and a device permission is named
/// beside the device that carried it, which is a sibling member of the refused one. The
/// framework hands this seam neither the operation nor the request, so both are read out of
/// the scope the operation wrapper opens ([`served_request`]); outside a served request the
/// wording that needs neither is the one that can be stated.
fn enum_membership_message(violation: &Violation) -> Option<String> {
    let ViolationKind::EnumValue(allowed) = &violation.kind else {
        return None;
    };
    let refused = crate::state::RefusedEnumValue::new(
        &violation.path,
        violation.value.as_deref(),
        allowed,
    );
    let refusal = served_request::with_served_request(|served| {
        crate::state::enum_value_refusal(
            &refused
                .in_request(&served.operation, &served.body)
                .on_job_queue(served.queue_runs_service_environments),
        )
    })
    .unwrap_or_else(|| crate::state::enum_value_refusal(&refused));
    if !refusal.enveloped {
        return Some(refusal.detail);
    }
    Some(crate::state::client_exception_message(
        &refusal.detail,
        &crate::state::new_request_id(),
    ))
}

/// The `com-amazonaws-batch-awsbatchv20160810` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// Serves every routable request behind IAM's decision about the action it names (see
    /// [`authorization`]) and then reports the request that answer belongs to; see
    /// [`request_id_header`]. Held, not built per request: `override_operation` hands back a
    /// borrow of it.
    request_id_header: RequestIdHeaderOperation<Eng>,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            request_id_header: RequestIdHeaderOperation::new(engine),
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

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // Every response a modelled operation of this service produces is serialized by the
        // protocol returned here: the model's own `restJson1`, with the one framing
        // correction [`no_content`] states — an answer at the no-content status carries no
        // body, where the serializer renders the empty JSON object for an output structure
        // that declares no member. The tag mutations are the operations that answer at that
        // status; every other answer of this service passes through untouched.
        Some(self)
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
        // header wrapper, which takes IAM's decision about the action the request names
        // ([`authorization`]), delegates to that same table entry and then reports the
        // request that answer belongs to in the header AWS carries it in (see
        // [`request_id_header`]). The routing stays the model's: a request whose target
        // names no modelled operation is declined here, so the framework answers it as
        // the unroutable request it is (and `override_routing_error` below names the
        // request on that answer).
        let routes = self
            .entry
            .protocol()
            .routing_key(req)
            .ok()
            .and_then(|key| self.entry.routing_table().get(key))
            .is_some();
        routes.then_some(&self.request_id_header as _)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) so this service can
        // answer with a code a Batch client actually branches on. The framework's
        // synthetic `ValidationException` is in no Batch operation's error set, so BOTH
        // the code and the message are replaced here:
        //
        // * a refusal of the tag map is classified by the layer that was CALLED — the tag
        //   frontend's own HTTP 400 `BadRequestException` on the tagging endpoint, and the
        //   `ClientException` an operation of Batch's own plane declares — and worded by the
        //   condition ([`tag_map_refusal`]);
        // * every other refusal is the `ClientException` (HTTP 400) the model declares.
        //
        // The MESSAGE is the service's own wherever Batch states the rule itself: a value
        // inside a member the request may not carry at all is answered by the sentence
        // naming that member ([`inapplicable_member_message`]), a member outside the closed
        // set its enum declares with that member's own refusal sentence — inside Batch's
        // frontend envelope where the validator that raised it is recorded wrapping it
        // ([`enum_membership_message`]) — and a value outside a published
        // range with that member's own sentence ([`bounded_value_message`]) — because the
        // framework's generic constraint rendering is not what this API emits: it names a
        // dotted member path and states one clause for every member, where Batch names the
        // member as its API spells it and answers one sentence. Every other class keeps the
        // message the framework built from the request: it names the member and the
        // constraint it failed, which is what the caller has to fix. Authentication refusals
        // keep the framework's wording (403 is not a Batch error shape at all).
        match refusal {
            Refusal::Invalid(violations) => {
                if violations.iter().any(is_tag_violation) {
                    return Some(tag_map_refusal(violations));
                }
                // Only the FIRST violation is considered by each of the three wordings
                // below, so the order the validating walk found the rules in is the order
                // they are reported in: a request that also breaks a rule the walk reports
                // earlier is still refused with that one. The INAPPLICABLE member comes
                // first: a member that may not be there at all is refused for being there,
                // whatever the value inside it broke.
                let first = violations.first();
                let stated = first
                    .and_then(inapplicable_member_message)
                    .or_else(|| first.and_then(enum_membership_message))
                    .or_else(|| first.and_then(bounded_value_message));
                Some(Refused {
                    code: REFUSAL_CODE.to_string(),
                    message: stated.unwrap_or_else(|| constraint_message(violations)),
                })
            }
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. The ENVELOPE stays the framework's
        // protocol-correct default (restJson1 -> 501); what is added is the one header
        // every response of this service names its request in, because an answer no
        // operation produced is still an answer a client correlates on (see
        // [`request_id_header`]).
        Some(request_id_header::with_request_id_header(
            self.entry.routing_error_response(req),
        ))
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
