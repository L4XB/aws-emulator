// SPDX-License-Identifier: CC0-1.0

//! How this service refuses an experiment-template write whose `actionId` names no action FIS
//! publishes.
//!
//! # The rule
//!
//! `actions.<name>.actionId` is "the ID of the action", one of the actions FIS publishes, and
//! FIS RESOLVES it against that catalog: an id the catalog holds no action for is a reference
//! to a resource that is not there, so the request is refused `ResourceNotFoundException`
//! (HTTP 404) naming the entry of the request's `actions` map it was carried in
//! ([`crate::state::invalid_action_reference`]) — not as a malformed value.
//!
//! That resolution comes FIRST, ahead of the member's own modelled constraints: a value
//! carrying whitespace, or one past the member's length ceiling, is still resolved against the
//! catalog, and since every published id is within those constraints such a value resolves to
//! nothing and earns the not-found verdict rather than a constraint report. The error CLASS is
//! what a client branches on, so a caller catching "this action does not exist" must not be
//! told instead that its syntax is wrong.
//!
//! # Why this layer, and not the refusal seam alone
//!
//! A value the member's constraints ADMIT reaches the handler, which resolves it against the
//! same catalog through the one admissibility sequence a template is judged by
//! ([`crate::state::template_refusal`]) — so nothing is needed here for it. A value those
//! constraints REJECT never reaches a handler at all: the framework's validating walk refuses
//! it first, and the seam that words such a refusal
//! ([`crate::service::EmulatedService::override_refusal`]) can choose only the code and the
//! sentence — `smithy_server_runtime::Refused` carries no status and no error shape, and
//! `pre_dispatch::protocol_error_response_with` keeps both with the protocol, so a 404 cannot
//! be stated from there. Until that seam can state the shape and the status a service refuses
//! with (the change every service answering a non-400 modelled error before dispatch would
//! share), this layer is the only place the class can be chosen: it is handed back from
//! [`crate::service::EmulatedService::override_operation`], which sees the request before that
//! walk begins and answers it as an operation, with this service's own modelled error and the
//! status that error declares.
//!
//! Only the positions the model declares an `actionId` at are read, and only on the two
//! operations that carry an action map: everything else is handed straight to the operation the
//! routing table names.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use serde_json::Value;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};

/// The operations that carry a map of actions whose ids FIS resolves: the two that build or
/// change an experiment template, keyed by the routing key the model names each by.
const TEMPLATE_WRITES: [&str; 2] = ["CreateExperimentTemplate", "UpdateExperimentTemplate"];

/// The member of such a request the action map is carried in.
const ACTIONS: &str = "actions";

/// The member of one action entry that names the action.
const ACTION_ID: &str = "actionId";

/// The error code `ResourceNotFoundException` is announced on the wire under — the shape's own
/// name, as every other modelled error of this service is announced.
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The status `ResourceNotFoundException` declares
/// (`smithy_query(query="operation", operation="CreateExperimentTemplate", model_path="services/service-com-amazonaws-fis-faultinjectionsimulator/smithy-model/com-amazonaws-fis-faultinjectionsimulator.json")`).
const RESOURCE_NOT_FOUND_STATUS: u16 = 404;

/// The most characters an `actionId` may carry: `ActionId` is `@length(min: 0, max: 128)` with
/// `pattern ^[\S]+$`
/// (`smithy_query(query="shape", shape="ActionId", model_path="services/service-com-amazonaws-fis-faultinjectionsimulator/smithy-model/com-amazonaws-fis-faultinjectionsimulator.json")`).
const ACTION_ID_MAX_LENGTH: usize = 128;

/// Whether `value` is outside the modelled constraints of the member that carries it — the
/// values the framework's validating walk refuses before any handler runs.
///
/// Those are the values this layer has to answer for: everything the constraints admit reaches
/// the handler, which resolves it against the same catalog.
fn outside_the_modelled_constraints(value: &str) -> bool {
    value.is_empty()
        || value.chars().any(char::is_whitespace)
        || value.chars().count() > ACTION_ID_MAX_LENGTH
}

/// The refusal `req` earns here: the name of the FIRST entry of its action map, in name order,
/// whose `actionId` the framework would refuse for the member's own constraints and which the
/// published catalog holds no action for.
///
/// `None` is "nothing for THIS layer to refuse": the request addresses another operation, its
/// body is not a JSON object or carries no action map, every `actionId` it carries is one the
/// member's constraints admit (the handler resolves those), or one outside them names a
/// published action after all — which no id can, and which is checked rather than assumed.
fn refused_action(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> Option<String> {
    let key = definition
        .wire_protocol(req)
        .protocol()
        .routing_key(req)
        .ok()?;
    if !TEMPLATE_WRITES.contains(&key) {
        return None;
    }
    let Ok(Value::Object(members)) = serde_json::from_slice::<Value>(req.body().bytes()?) else {
        return None;
    };
    let actions = members.get(ACTIONS)?.as_object()?;
    // The map's entries are judged in NAME order, so one request always earns the same
    // refusal however the body happened to be written.
    let mut names: Vec<&String> = actions.keys().collect();
    names.sort();
    names
        .into_iter()
        .find(|name| {
            actions
                .get(*name)
                .and_then(|action| action.get(ACTION_ID))
                .and_then(Value::as_str)
                .is_some_and(|action_id| {
                    outside_the_modelled_constraints(action_id)
                        && crate::state::action_catalog_entry(action_id).is_none()
                })
        })
        .cloned()
}

/// Whether this layer refuses `req`: an `actionId` its action map carries resolves to no
/// published action.
pub(super) fn refuses(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
    refused_action(definition, req).is_some()
}

/// The operation this service serves such a request.
///
/// An [`ErasedOperation`] rather than a response built in `Service::override_operation`,
/// because that seam hands the router a BORROWED operation. It holds no state: the refusal is
/// re-derived from the same request the router passes back into [`ErasedOperation::run`], so
/// one value serves every such request.
pub(super) struct UnresolvedActionReference;

/// The one value of [`UnresolvedActionReference`] this service hands back.
pub(super) static UNRESOLVED_ACTION_REFERENCE: UnresolvedActionReference = UnresolvedActionReference;

impl ErasedOperation for UnresolvedActionReference {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let definition = svc.definition();
        // The same decision `Service::override_operation` made, re-derived from the same
        // request: this operation is reached only when it answered `Some`, so the refusal is
        // found again. Were it somehow not, the request is served exactly as the generated
        // routing table would serve it rather than refused over an action nothing decided.
        let Some(name) = refused_action(definition, req) else {
            return match definition
                .wire_protocol(req)
                .protocol()
                .routing_key(req)
                .ok()
                .and_then(|key| definition.routing_table().get(key))
            {
                Some(op) => op.run(svc, req, ctx),
                None => Box::pin(std::future::ready(definition.routing_error_response(req))),
            };
        };
        let refusal = crate::state::invalid_action_reference(&name);
        let message = refusal.message.clone().unwrap_or_default();
        let answer = definition
            .wire_protocol(req)
            .protocol()
            .serialize_error(
                &refusal,
                &crate::ops::types::SCHEMA_RESOURCE_NOT_FOUND_EXCEPTION,
                RESOURCE_NOT_FOUND_EXCEPTION,
                RESOURCE_NOT_FOUND_STATUS,
            )
            // The protocol writes one string member into its own envelope, so this cannot
            // fail; a codec that somehow could not is answered in the envelope the framework
            // renders a malformed request in.
            .unwrap_or_else(|_| {
                definition.framework_error_response(
                    ::aws_smithy_schema_server::ProtocolError::Malformed(message),
                    req,
                )
            });
        Box::pin(std::future::ready(answer))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so a request this
        // layer refuses is still authenticated exactly as the operation it addressed is: an
        // action id that resolves to nothing is no reason to answer an unsigned caller.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the values this layer answers for are exactly those the member's own modelled
    /// constraints reject — everything they admit reaches the handler, which resolves it.
    ///
    /// The rows differ along WHICH constraint a value breaks: the expression (whitespace,
    /// wherever it sits), the length ceiling on each side, and the empty value.
    #[test]
    fn the_values_this_layer_answers_for_are_the_ones_the_boundary_refuses() {
        // (case, the value, whether the modelled constraints reject it)
        let rows: Vec<(&str, String, bool)> = vec![
            ("a published id", "aws:fis:wait".to_string(), false),
            (
                "an id the catalog does not hold, which the handler resolves",
                "aws:fis:nap".to_string(),
                false,
            ),
            ("whitespace inside", "aws:fis: wait".to_string(), true),
            ("a leading space", " aws:fis:wait".to_string(), true),
            ("a trailing space", "aws:fis:wait ".to_string(), true),
            (
                "at the published ceiling",
                "a".repeat(ACTION_ID_MAX_LENGTH),
                false,
            ),
            (
                "one character past it",
                "a".repeat(ACTION_ID_MAX_LENGTH + 1),
                true,
            ),
            ("empty", String::new(), true),
        ];
        for (case, value, expected) in rows {
            let outside = outside_the_modelled_constraints(&value);
            assert_eq!(
                outside, expected,
                "case {case:?}: expected outside = {expected}, got {outside}"
            );
        }
    }

    /// RULE: no id the published catalog holds is outside those constraints, which is what
    /// makes the not-found verdict the right answer for every value this layer sees.
    #[test]
    fn every_published_action_id_is_within_the_members_constraints() {
        for entry in crate::state::ACTION_CATALOG {
            assert!(
                !outside_the_modelled_constraints(entry.id),
                "case {:?}: a published action id must be within the member's own constraints",
                entry.id
            );
        }
    }
}
