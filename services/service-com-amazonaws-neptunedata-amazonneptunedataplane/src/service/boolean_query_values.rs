// SPDX-License-Identifier: CC0-1.0

//! How this plane refuses a BOOLEAN query parameter whose text spells no boolean.
//!
//! # The rule
//!
//! Several operations of this data plane bind a `Boolean` member to the query string
//! (`@httpQuery`), and the wire spells such a value as one of two words. Text that spells
//! neither is no boolean, so the member cannot be read at all and the request is refused —
//! with one of the operation's OWN modelled exception classes, `InvalidParameterException`
//! ("raised when a parameter value is not valid", HTTP 400), whose message states what the
//! member requires and names the member it was required for, by the `@httpQuery` name the
//! request carries it under ([`crate::state::boolean_value_required`]). The supplied text
//! is not part of that message class.
//!
//! Which values ARE read stays exactly what the wire admits — the two words, as sent — so
//! this module changes no request's outcome from refused to served or back: it changes only
//! the error class and the wording of a refusal that happens either way. A member the
//! request does not bind is not refused; a member bound more than once is judged on the
//! occurrence the binding downstream reads; and an operation binding more than one boolean
//! is judged in the order the model declares them.
//!
//! Nothing else about the request is touched: every other query parameter, header and body
//! byte is passed on byte for byte, and an operation that binds no boolean to the query
//! string is served exactly as before. The refusal itself is answered in the modelled shape
//! by the one function every wrapper of this service renders a modelled refusal with
//! ([`super::modelled_refusal::modelled_refusal_response`]).
//!
//! # The gap this closes
//!
//! A query value is read by the framework's centralized deserialize step, which refuses a
//! boolean it cannot read with its own parse diagnostic under the framework's
//! `ValidationException` — a shape this service's model does not declare for any operation,
//! so an SDK's error-shape dispatch cannot match it and the message names no member. A
//! wrapper, unlike the `Service::override_refusal` seam, is handed the request AND the
//! operation: it can judge the value before the walk reads it and answer the refusal in the
//! modelled shape, serialized by this service's own protocol.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::{Schema, ShapeType};
use ::service_common::response_media_type::ResponseMediaTypeOperation;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use crate::ops::types::{InvalidParameterException, SCHEMA_INVALID_PARAMETER_EXCEPTION};

/// The HTTP status the modelled `InvalidParameterException` is answered with
/// (`@error client`, `@httpError 400`) — restated here because serializing a modelled error
/// takes its status as an argument.
const INVALID_PARAMETER_STATUS: u16 = 400;

/// The two words this wire spells a boolean with: the values the framework's own
/// `@httpQuery` binding reads a `Boolean` member from, so the set of values a request is
/// served for is unchanged by this module.
const BOOLEAN_SPELLINGS: [&str; 2] = ["true", "false"];

/// Every operation of this plane whose input carries a `Boolean` member at all, each by the
/// name the protocol resolves as its routing key, paired with the MODEL's own schema for
/// that input.
///
/// Only the pairing is stated here: WHICH of those members are booleans bound to the QUERY
/// STRING is read off the schema ([`boolean_query_members`]), so a member's wire name, its
/// shape and its binding all come from the model and none of the three is written out
/// here — and an input whose booleans are bound to the request BODY instead
/// (`CreateMLEndpoint` `update`, the Gremlin profile request, the loader-job and Neptune-ML
/// start requests) yields no member to judge and is served exactly as before, that body
/// being a different wire with a different refusal.
///
/// The set is the generated inputs that declare a boolean member (`Option<bool>` in
/// `crate::ops::types`), which is the whole candidate set for the rule; every operation of
/// it that does bind one to the query string models `InvalidParameterException`, the class
/// the refusal is stated in.
const BOOLEAN_CARRYING_INPUTS: &[(&str, &Schema)] = &[
    (
        "CancelMLDataProcessingJob",
        crate::ops::types::CANCEL_ML_DATA_PROCESSING_JOB_INPUT_SCHEMA,
    ),
    (
        "CancelMLModelTrainingJob",
        crate::ops::types::CANCEL_ML_MODEL_TRAINING_JOB_INPUT_SCHEMA,
    ),
    (
        "CancelMLModelTransformJob",
        crate::ops::types::CANCEL_ML_MODEL_TRANSFORM_JOB_INPUT_SCHEMA,
    ),
    (
        "CancelOpenCypherQuery",
        crate::ops::types::CANCEL_OPEN_CYPHER_QUERY_INPUT_SCHEMA,
    ),
    (
        "CreateMLEndpoint",
        crate::ops::types::CREATE_ML_ENDPOINT_INPUT_SCHEMA,
    ),
    (
        "DeleteMLEndpoint",
        crate::ops::types::DELETE_ML_ENDPOINT_INPUT_SCHEMA,
    ),
    (
        "ExecuteGremlinProfileQuery",
        crate::ops::types::EXECUTE_GREMLIN_PROFILE_QUERY_INPUT_SCHEMA,
    ),
    (
        "GetLoaderJobStatus",
        crate::ops::types::GET_LOADER_JOB_STATUS_INPUT_SCHEMA,
    ),
    (
        "ListGremlinQueries",
        crate::ops::types::LIST_GREMLIN_QUERIES_INPUT_SCHEMA,
    ),
    (
        "ListLoaderJobs",
        crate::ops::types::LIST_LOADER_JOBS_INPUT_SCHEMA,
    ),
    (
        "ListOpenCypherQueries",
        crate::ops::types::LIST_OPEN_CYPHER_QUERIES_INPUT_SCHEMA,
    ),
    (
        "StartLoaderJob",
        crate::ops::types::START_LOADER_JOB_INPUT_SCHEMA,
    ),
    (
        "StartMLModelTrainingJob",
        crate::ops::types::START_ML_MODEL_TRAINING_JOB_INPUT_SCHEMA,
    ),
];

/// The `@httpQuery` names of the `Boolean` members of the operation `routing_key` names, in
/// the order the model declares them — or `None` when that operation binds no boolean to the
/// query string, in which case there is nothing for this module to judge and the request is
/// served as it always was.
///
/// Read off the model's input schema: a member is judged here exactly when its shape is
/// `Boolean` and it carries an `@httpQuery` binding, which is the pair that makes the
/// framework's query binding read it as a boolean.
pub fn boolean_query_members(routing_key: &str) -> Option<Vec<&'static str>> {
    let input = BOOLEAN_CARRYING_INPUTS
        .iter()
        .find(|(operation, _)| *operation == routing_key)
        .map(|(_, input)| *input)?;
    let members: Vec<&'static str> = input
        .members()
        .iter()
        .filter(|member| member.shape_type() == ShapeType::Boolean)
        .filter_map(|member| member.http_query().map(|query| query.value()))
        .collect();
    (!members.is_empty()).then_some(members)
}

/// One operation that binds a boolean to the query string, served with a value spelling no
/// boolean refused in the modelled shape.
pub struct BooleanQueryValues {
    /// The service-wide JSON announcement. It serves the modelled operation the routing key
    /// names — the refusal the framework renders inside that walk included — and announces
    /// this service's media type on what it answered.
    announced: ResponseMediaTypeOperation,
}

impl BooleanQueryValues {
    /// Judge the boolean parameters, then serve the walk through `announced`.
    pub const fn new(announced: ResponseMediaTypeOperation) -> Self {
        Self { announced }
    }
}

impl ErasedOperation for BooleanQueryValues {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let definition = svc.definition();
            // The operation this request resolves to decides WHICH parameters are booleans,
            // so the members are read off the model's routing key rather than off the path.
            let members = definition
                .protocol()
                .routing_key(req)
                .ok()
                .and_then(boolean_query_members)
                .unwrap_or_default();
            match unspelled_boolean(req, &members) {
                None => self.announced.run(svc, req, ctx).await,
                // Refused here rather than by the walk, so the caller gets one of the
                // operation's own modelled error classes; the answer is announced like
                // every other response of this service.
                Some(member) => self.announced.announce(
                    super::modelled_refusal::modelled_refusal_response(
                        svc,
                        req,
                        &crate::state::boolean_value_required(member),
                        &SCHEMA_INVALID_PARAMETER_EXCEPTION,
                        InvalidParameterException::shape_name(),
                        INVALID_PARAMETER_STATUS,
                    ),
                ),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // Not an operation of its own: the request is signed as the MODEL says for the
        // operation this wrapper stands in front of, so this wrapper cannot weaken it.
        self.announced.auth_schemes()
    }
}

/// The first of `members`, in the order the model declares them, that the query string of
/// `req` binds to text spelling no boolean — or `None` when every one it binds spells one.
///
/// What a pair BINDS to a member is read by the one rule the services share
/// ([`::service_common::bound_query_parameter`]): names and values decoded as
/// `application/x-www-form-urlencoded` components and the first pair binding a member
/// winning, which is how the framework's own query binding reads one — so the verdict here
/// and the value the walk would read cannot disagree. A member no pair binds is not judged.
/// The name handed back is the MODELLED one, so the refusal names the member as the model
/// spells it.
fn unspelled_boolean(req: &RtRequest, members: &[&'static str]) -> Option<&'static str> {
    let (_, query) = req.uri().split_once('?')?;
    members.iter().copied().find(|member| {
        ::service_common::bound_query_parameter(query, member)
            .is_some_and(|value| !BOOLEAN_SPELLINGS.contains(&value.as_str()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The members judged for each operation are the ones the MODEL binds: read off the
    /// generated input schemas, not written out here, so a member renamed or retyped in the
    /// model is followed rather than drifted from. The expectations are the model's own wire
    /// names (`smithy_query(query="operation", operation="…")`).
    #[test]
    fn the_members_judged_are_the_booleans_the_model_binds_to_the_query_string() {
        for (case, operation, expected) in [
            (
                "the Gremlin query list",
                "ListGremlinQueries",
                Some(vec!["includeWaiting"]),
            ),
            (
                "the openCypher query list",
                "ListOpenCypherQueries",
                Some(vec!["includeWaiting"]),
            ),
            (
                "the loader job list, whose other query member is an integer",
                "ListLoaderJobs",
                Some(vec!["includeQueuedLoads"]),
            ),
            (
                "a loader job status, which binds two booleans beside a label and two \
                 integers",
                "GetLoaderJobStatus",
                Some(vec!["details", "errors"]),
            ),
            (
                "an ML endpoint deletion, whose other query member is a string",
                "DeleteMLEndpoint",
                Some(vec!["clean"]),
            ),
            (
                "an ML data-processing job cancellation",
                "CancelMLDataProcessingJob",
                Some(vec!["clean"]),
            ),
            (
                "an openCypher query cancellation, whose boolean is its only query member",
                "CancelOpenCypherQuery",
                Some(vec!["silent"]),
            ),
            (
                "an operation whose boolean is in the body",
                "CreateMLEndpoint",
                None,
            ),
            (
                "a query request whose two booleans are in the body",
                "ExecuteGremlinProfileQuery",
                None,
            ),
            (
                "a start request whose booleans are in the body",
                "StartLoaderJob",
                None,
            ),
            (
                "an operation with no boolean at all",
                "GetEngineStatus",
                None,
            ),
        ] {
            let found = boolean_query_members(operation);
            assert_eq!(
                found, expected,
                "case {case:?}: expected {expected:?} for {operation}, got {found:?}"
            );
        }
    }
}
