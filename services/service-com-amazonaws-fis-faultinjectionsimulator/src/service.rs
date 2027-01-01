// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-fis-faultinjectionsimulator` service: how it claims requests and how it words the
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

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service,
};
use std::sync::Arc;

/// How this service refuses an experiment-template write whose `actionId` names no action FIS
/// publishes ([`template_action_reference`]).
mod template_action_reference;
/// How this service words the refusal of a value an experiment-template write carries that a
/// modelled constraint rejected ([`template_input_wording`]).
mod template_input_wording;

/// The error code FIS answers a refused request with: its model declares
/// `ValidationException` on every operation that takes caller input, and that is the code
/// a client branches on.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `com-amazonaws-fis-faultinjectionsimulator` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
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
        // Return `Some(op)` to serve a request the model's routing key cannot name
        // correctly; `None` (the default) lets the generated routing table resolve
        // it. `req` is the whole request, so a decision that depends on the body —
        // the `Action` form field on a query protocol, say — is reachable here.
        //
        // ONE request is served from here: an experiment-template write whose `actionId` is
        // a value the member's own modelled constraints reject. FIS resolves that id against
        // its published action catalog BEFORE those constraints are reported, and answers the
        // 404 of a reference that resolves to nothing — a status the refusal seam below
        // cannot state, because the status and the envelope stay with the protocol. See
        // [`template_action_reference`].
        template_action_reference::refuses(self.definition(), req)
            .then_some(&template_action_reference::UNRESOLVED_ACTION_REFERENCE as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it.
        //
        // Five classes FIS words itself:
        //
        // * a value an EXPERIMENT TEMPLATE write carries at a position FIS words after the
        //   element of the template it belongs to — the action whose description is too long,
        //   the member of the report configuration whose value it cannot use — which is
        //   stated before the per-member length class below, because it is the sentence FIS
        //   words that element with; see [`template_input_wording`];
        // * a `resourceType`, wherever it is carried, which FIS does not report as a broken
        //   constraint at all: it RESOLVES the value against its published catalog, so a
        //   value no entry can match is refused as the type that was not found — see
        //   [`crate::state::target_resource_type_not_found`]. Stated before the length class
        //   too, for the same reason;
        // * a value longer than its member's `@length` maximum, stated as
        //   "Maximum length exceeded: <member>" — see [`max_length_message`];
        // * a `maxResults` outside the `@range` its member declares, stated as the member
        //   and BOTH bounds — see [`crate::state::max_results_out_of_range`];
        // * a safety-lever state naming a status the input enum does not admit, stated as
        //   "Invalid status: <value>" — see
        //   [`crate::state::invalid_safety_lever_status_message`].
        //
        // Every other refusal class keeps the framework's wording, because FIS publishes
        // no rule for how it words those.
        let Refusal::Invalid(violations) = refusal else {
            return None;
        };
        // The FIRST violation among them that FIS words itself, wherever it is reported: a
        // refusal that carries one behind another class is still that refusal to the
        // caller. The element-scoped sentences come first, because a position FIS words
        // after the element it belongs to is worded that way whichever constraint the value
        // broke; length follows, because it is the one rule that holds of every member
        // rather than of one.
        let message = violations
            .iter()
            .find_map(template_input_wording::template_element_message)
            .or_else(|| violations.iter().find_map(unmatchable_resource_type))
            .or_else(|| {
                violations.iter().find_map(|violation| {
                    matches!(
                        violation.kind,
                        smithy_server_runtime::ViolationKind::MaxLength(_)
                    )
                    .then(|| max_length_message(&violation.path))
                })
            })
            .or_else(|| violations.iter().find_map(max_results_out_of_range))
            .or_else(|| violations.iter().find_map(invalid_safety_lever_status))?;
        Some(Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message,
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

/// The dotted path of the member whose status a safety-lever state names
/// (`UpdateSafetyLeverStateRequest.state.status`, targeting `SafetyLeverStatusInput`).
///
/// SOURCE: the model's `com.amazonaws.fis#UpdateSafetyLeverStateRequest`, whose `state`
/// member targets `UpdateSafetyLeverStateInput` and its `status`.
const SAFETY_LEVER_STATUS_PATH: &str = "state.status";

/// The member every paginated list of this service sizes its page with
/// (`@range(min: 1, max: 100)` on each list's own `maxResults` target).
const MAX_RESULTS_PATH: &str = "maxResults";

/// The member this service names a target resource type with, wherever it is carried: the
/// one `GetTargetResourceType` resolves (`GetTargetResourceTypeRequest.resourceType`,
/// targeting `TargetResourceTypeId`: `@length(min: 0, max: 128)`, `pattern ^[\S]+$`) and the
/// one each entry of a template's `targets` map declares, which the validating walk reports
/// at a path with that map in front of it. Both are resolved against the one published
/// catalog, so both are refused alike — and they are the ONLY two positions the model declares
/// such a member at, so they are named rather than matched by member name alone.
const RESOURCE_TYPE_MEMBER: &str = "resourceType";

/// The member a template carries its targets in, with the `.` that opens the path of one entry
/// of that map; the other position [`RESOURCE_TYPE_MEMBER`] is resolved at.
const TARGETS_PREFIX: &str = "targets.";

/// `Some(message)` when `violation` is a `maxResults` outside the `@range` its member
/// declares, worded as FIS words it ([`crate::state::max_results_out_of_range`]); `None`
/// for every other violation.
///
/// FIS states both published bounds whichever one the value crossed, and echoes no value,
/// so the two range violations draw the one sentence.
fn max_results_out_of_range(violation: &smithy_server_runtime::Violation) -> Option<String> {
    (violation.path == MAX_RESULTS_PATH
        && matches!(
            violation.kind,
            smithy_server_runtime::ViolationKind::MinValue(_)
                | smithy_server_runtime::ViolationKind::MaxValue(_)
        ))
    .then(crate::state::max_results_out_of_range)
}

/// `Some(message)` when `violation` is a value carried at a member this service RESOLVES
/// against its published target-resource-type catalog; `None` for every other violation.
///
/// FIS judges such a member against that catalog rather than reporting the constraint the
/// value broke: no id the catalog holds is outside the member's own `@length` or `@pattern`,
/// so a value outside them matches no catalogued entry either and the caller is told the type
/// was not found ([`crate::state::target_resource_type_not_found`]) — the same refusal, in the
/// same words, as any other id the catalog holds no entry for, whether the lookup was asked
/// for by `GetTargetResourceType` or by a target of a template being written.
fn unmatchable_resource_type(violation: &smithy_server_runtime::Violation) -> Option<String> {
    let path = violation.path.as_str();
    let resolved = path == RESOURCE_TYPE_MEMBER
        || template_input_wording::map_entry_member(path, TARGETS_PREFIX, RESOURCE_TYPE_MEMBER)
            .is_some();
    if !resolved {
        return None;
    }
    // The value the request carried is what the lookup was made with, so a violation that
    // carries none — an absent member — is no lookup miss and keeps its own wording.
    let resource_type = violation.value.as_deref()?;
    crate::state::target_resource_type_not_found(resource_type).message
}

/// `Some(message)` when `violation` is a safety-lever state naming a status outside the
/// values `SafetyLeverStatusInput` admits, worded as FIS words it
/// ([`crate::state::invalid_safety_lever_status_message`]); `None` for every other
/// violation.
///
/// The boundary validator checks enum membership before a handler runs, so this is where
/// that refusal is reworded; the handler that persists the status words the same rejection
/// through the same function.
fn invalid_safety_lever_status(violation: &smithy_server_runtime::Violation) -> Option<String> {
    if violation.path != SAFETY_LEVER_STATUS_PATH
        || !matches!(
            violation.kind,
            smithy_server_runtime::ViolationKind::EnumValue(_)
        )
    {
        return None;
    }
    Some(crate::state::invalid_safety_lever_status_message(
        violation.value.as_deref().unwrap_or_default(),
    ))
}

/// How this service words the refusal of a value longer than its member's `@length`
/// maximum: a message built from the request, naming the member that was too long
/// ([`member_of`] `path`) and nothing else — the rejected value is NOT echoed back.
///
/// The ONE place that sentence is written, so a value past a modelled `@length` maximum is
/// refused the same way wherever the bound was applied. A refusal the boundary validator
/// raised reaches it through [`EmulatedService::override_refusal`]; the modelled leaves
/// that validator does not judge — a map's KEY, whose bounds are applied in
/// [`crate::state::map_key_refusal`], and the path identifier an operation RESOLVES, whose
/// bound is applied in [`crate::state::resource_id_labels`] — reach it from the handler,
/// with the dotted path of the member they belong to.
pub(crate) fn max_length_message(path: &str) -> String {
    format!("Maximum length exceeded: {}", member_of(path))
}

/// The member a violation's dotted path names.
///
/// A path is the dotted position of the offending value — `id`, or
/// `targets.web.member.resourceType` for one nested inside a collection. FIS's message
/// names the MEMBER, so the trailing segments that describe the step into a collection
/// (the literal `member`, and a list element's 1-based index) are dropped and the last
/// named member is what is left.
fn member_of(path: &str) -> &str {
    path.split('.')
        .rfind(|segment| *segment != "member" && !segment.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or(path)
}
