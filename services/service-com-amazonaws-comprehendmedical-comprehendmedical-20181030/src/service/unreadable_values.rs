// SPDX-License-Identifier: CC0-1.0

//! This service's request-DESERIALIZATION layer: how a body value the modelled member it is
//! bound to cannot be READ from is refused.
//!
//! # The rule
//!
//! Two refusals happen before a handler runs, and they are NOT the same error class:
//!
//! * a value whose JSON class the modelled type of its member admits no reading of — a number
//!   where the model declares a string, a quoted literal where it declares an integer, a list
//!   where it declares a structure — never becomes a value at all. Nothing was converted, and
//!   no rule the model declares was even reached, so the request is refused by the PROTOCOL's
//!   own deserialization error ([`SERIALIZATION_EXCEPTION`], HTTP
//!   [`SERIALIZATION_EXCEPTION_STATUS`]), whose sentence states the two facts the caller has
//!   to reconcile: the CLASS of JSON value it sent and the modelled type that value could not
//!   become;
//! * a value that WAS read and then broke a rule the model declares (an absent `@required`
//!   member, a `@length`, `@range`, `@pattern` or enum break) is a CONSTRAINT refusal, which
//!   this service words itself in [`super::validation`] and answers under the class of the
//!   layer that weighed it.
//!
//! # Why it is stated here
//!
//! The framework renders BOTH as a constraint refusal carrying the codec's own parser prose,
//! so a client branching on the error class to decide whether to fix its serializer or fix a
//! value takes the wrong branch, and a body that is not decodable is reported as a per-member
//! validation problem with no member to point at. The codec is in the agent-immutable
//! `vendor/` tree, so the separation is made at the one seam this service has before the walk
//! begins — the operation `Service::override_operation` hands back, exactly as
//! [`super::text_encoding`] answers its own class there.
//!
//! Nothing about the model is written down here: which members a body may carry, under which
//! wire name each one arrives and what each is modelled as are read off the operation's own
//! input schema ([`super::INPUT_SHAPES`]), and WHETHER a value can be read into the member it
//! is bound to, the NAME its class is stated under and the SENTENCE itself are the workspace's
//! one statement of those questions (`service_common::json_wire_values`), so this layer cannot
//! disagree with the request layers of the other services that answer them. Only the error
//! class and the member its sentence travels in are this service's.
//!
//! Two deliberate SCOPE boundaries:
//!
//! * only the body's own TOP level is read, as a member `Schema` in this framework carries its
//!   target's KIND but not its target's schema, so a value nested inside a list, a map or a
//!   structure is left exactly as the codec reads it today;
//! * only a body this protocol carries as JSON is read at all. A request served in this
//!   service's other declared protocol carries its members in another encoding, which this
//!   layer parses as nothing and therefore decides nothing about.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::serde_json::Value;
use ::service_common::json_wire_values::{
    coercion_message, json_value_class, member_by_wire_name, reads_as,
};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};

/// The wire error code (`__type`) a request carrying a value nothing could be read from is
/// refused under.
///
/// The PROTOCOL's own error rather than one of this service's modelled shapes: the request
/// never became an input and no operation ran to answer with an error of its own. A client
/// reads it to learn that what it has to fix is the request's FORM rather than one of its
/// values.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The status such a refusal carries: the caller sent something that cannot be read, so it is
/// a client fault — the same 400 every refusal of this service's input carries.
const SERIALIZATION_EXCEPTION_STATUS: u16 = 400;

/// How this model names the INPUT shape of an operation: the operation's own name with this
/// suffix, which is what [`input_schema`] resolves a routing key through
/// (`smithy_query(query="digest",model_path="services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/smithy-model/com-amazonaws-comprehendmedical-comprehendmedical-20181030.json")`
/// names every operation's input shape this way).
const INPUT_SHAPE_SUFFIX: &str = "Request";

/// Whether this layer refuses `req`: its body carries a value the modelled member it is bound
/// to cannot be read from.
pub(super) fn refuses(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
    sentence(definition, req).is_some()
}

/// The sentence refusing `req`, when a value its body carries at the top level cannot be read
/// into the modelled type of the member of its operation's input it is bound to.
///
/// `None` is "nothing for THIS layer to refuse", which covers several outcomes deliberately:
/// every value of the body reads; the body is not a JSON object, so no member of it can be
/// named (the framework's own rendering of a body it cannot read at all stands); or the
/// request names no operation this service serves, which is the router's routing failure to
/// answer.
///
/// The routing key is read with the protocol THIS request is served in, which is the one the
/// router routes it with — this model declares two.
fn sentence(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> Option<String> {
    let key = definition.wire_protocol(req).protocol().routing_key(req).ok()?;
    unreadable_member(input_schema(key)?, req.body().bytes().unwrap_or_default())
}

/// The input schema of the operation `operation` names, or `None` when this service serves no
/// operation by that name.
///
/// The resolution reads the shape NAME off the schema itself, so nothing here restates what
/// the model says about which shape an operation takes.
fn input_schema(operation: &str) -> Option<&'static Schema> {
    let shape = format!("{operation}{INPUT_SHAPE_SUFFIX}");
    super::INPUT_SHAPES
        .iter()
        .copied()
        .find(|input| input.shape_id().shape_name() == shape)
}

/// The first member of `body` whose JSON class the modelled type of the member of `input` it
/// is bound to admits no reading of, as the sentence refusing it.
///
/// Reads the shape, not the request: a member's wire name and its modelled target type both
/// come off `input`. A key naming no member is ignored, exactly as the codec ignores it, and
/// an explicit `null` is ABSENCE — which an absent `@required` member is the constraint
/// layer's refusal for, not this one's. One unreadable member is named, the first the body
/// states, since the refusal is the protocol's single marshalling failure rather than a list
/// of breaks.
fn unreadable_member(input: &Schema, body: &[u8]) -> Option<String> {
    let Ok(Value::Object(members)) = ::serde_json::from_slice::<Value>(body) else {
        return None;
    };
    members
        .iter()
        .filter_map(|(key, held)| Some((member_by_wire_name(input, key)?, held)))
        .find_map(|(member, held)| {
            (!reads_as(member.shape_type(), held))
                .then(|| coercion_message(json_value_class(held), member.shape_type()))
        })
}

/// The `Message` member of this layer's own error shape.
///
/// Spelled `Message`: a protocol-level refusal carries its sentence under that capitalised
/// key, as this service's modelled errors do — unlike the framework's own pre-handler refusal
/// renderer, whose member is the lowercase `message`. A client reading a deserialization
/// refusal finds the sentence under no other name.
static SERIALIZATION_MESSAGE: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#SerializationException$Message",
        "smithy.framework",
        "Message",
    ),
    ShapeType::String,
    "Message",
    0,
)
.with_json_name("Message");

/// The schema of this layer's own error shape.
///
/// In the `smithy.framework` namespace for the same reason as the scaffold's synthetic shapes
/// ([`crate::scaffolded`]): this shape is in no service's model, so it must not collide with a
/// modelled one. The wire `__type` is the code handed to the protocol's own error serializer,
/// not this id.
static SERIALIZATION_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#SerializationException",
        "smithy.framework",
        "SerializationException",
    ),
    ShapeType::Structure,
    &[&SERIALIZATION_MESSAGE],
);

/// The body of a deserialization refusal: the one sentence it states.
#[derive(Debug, Clone)]
struct Unreadable {
    /// The sentence — `service_common::json_wire_values::coercion_message`.
    message: String,
}

impl SerializableStruct for Unreadable {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&SERIALIZATION_MESSAGE, self.message.as_str())?;
        Ok(())
    }
}

/// The operation this service serves for a request carrying a value it cannot read into the
/// modelled member that value is bound to.
///
/// An [`ErasedOperation`] rather than a response built in `Service::override_operation`,
/// because that seam hands the router a BORROWED operation. It holds no state: the refusal is
/// re-derived from the same request the router passes back into [`ErasedOperation::run`], so
/// one value serves every such request.
pub(super) struct UnreadableValues;

/// The one value of [`UnreadableValues`] this service hands back.
pub(super) static UNREADABLE_VALUES: UnreadableValues = UnreadableValues;

impl ErasedOperation for UnreadableValues {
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
        // routing table would serve it rather than refused in words nothing decided.
        let Some(message) = sentence(definition, req) else {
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
        let refused = definition
            .wire_protocol(req)
            .protocol()
            .serialize_error(
                &Unreadable {
                    message: message.clone(),
                },
                &SERIALIZATION_SCHEMA,
                SERIALIZATION_EXCEPTION,
                SERIALIZATION_EXCEPTION_STATUS,
            )
            // The protocol writes one string member into its own envelope, so this cannot
            // fail; a codec that somehow could not is answered in the envelope the framework
            // renders a malformed request in, at the same status.
            .unwrap_or_else(|_| {
                definition.framework_error_response(
                    ::aws_smithy_schema_server::ProtocolError::Malformed(message),
                    req,
                )
            });
        Box::pin(std::future::ready(refused))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so a request this
        // layer refuses is still authenticated exactly as the operation it addressed is: a
        // value that cannot be read is no reason to answer an unsigned caller.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a routing key resolves to the input shape this model gives that operation, and a
    /// name no operation of this service carries resolves to nothing.
    ///
    /// The rows span this service's operation families — synchronous inference, ontology
    /// linking, a job submission, a read, a listing and a stop.
    #[test]
    fn every_routing_key_resolves_to_its_modelled_input() {
        for operation in [
            "DetectEntitiesV2",
            "DetectPHI",
            "InferRxNorm",
            "InferSNOMEDCT",
            "StartPHIDetectionJob",
            "DescribeEntitiesDetectionV2Job",
            "ListRxNormInferenceJobs",
            "StopICD10CMInferenceJob",
        ] {
            let resolved = input_schema(operation).map(|input| input.shape_id().shape_name());
            assert_eq!(
                resolved,
                Some(format!("{operation}{INPUT_SHAPE_SUFFIX}")).as_deref(),
                "case {operation:?}: expected the modelled input shape, got {resolved:?}"
            );
        }
        for unknown in ["InferRxNormRequest", "NoSuchOperation", ""] {
            assert!(
                input_schema(unknown).is_none(),
                "case {unknown:?}: expected no input shape, got one"
            );
        }
    }

    /// RULE: the member a refusal is about is the FIRST one of the body whose JSON class the
    /// modelled member it is bound to cannot be read from; a value that reads, a key the input
    /// declares no member for, a `null` and a body that is no JSON object each state nothing.
    ///
    /// The rows differ along the CLASS of value sent and the modelled TYPE of the member it is
    /// bound to, over several inputs of this service — including members the issue's own
    /// fixture does not reach.
    #[test]
    fn the_refusal_names_the_class_and_the_modelled_target() {
        // (case, the input schema, the body, the sentence the refusal states)
        let rows: &[(&str, &Schema, &str, Option<&str>)] = &[
            (
                "a number bound to the document member",
                crate::ops::types::INFER_RX_NORM_INPUT_SCHEMA,
                r#"{"Text":12345}"#,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a flag bound to the document member",
                crate::ops::types::INFER_RX_NORM_INPUT_SCHEMA,
                r#"{"Text":true}"#,
                Some("BOOLEAN_VALUE can not be converted to a String"),
            ),
            (
                "an object bound to the document member of another operation",
                crate::ops::types::DETECT_ENTITIES_V2_INPUT_SCHEMA,
                r#"{"Text":{"body":"Patient reports a headache."}}"#,
                Some("OBJECT_VALUE can not be converted to a String"),
            ),
            (
                "a list bound to the document member of a third operation",
                crate::ops::types::DETECT_PHI_INPUT_SCHEMA,
                r#"{"Text":["Patient Jane Doe."]}"#,
                Some("ARRAY_VALUE can not be converted to a String"),
            ),
            (
                "a document that reads",
                crate::ops::types::INFER_RX_NORM_INPUT_SCHEMA,
                r#"{"Text":"Patient takes metformin."}"#,
                None,
            ),
            (
                "a document outside the modelled length is the constraint layer's to answer",
                crate::ops::types::INFER_RX_NORM_INPUT_SCHEMA,
                r#"{"Text":""}"#,
                None,
            ),
            (
                "an explicit null is absence, not a value of the wrong class",
                crate::ops::types::INFER_RX_NORM_INPUT_SCHEMA,
                r#"{"Text":null}"#,
                None,
            ),
            (
                "a quoted literal bound to a page-size member",
                crate::ops::types::LIST_RX_NORM_INFERENCE_JOBS_INPUT_SCHEMA,
                r#"{"MaxResults":"20"}"#,
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            (
                "a fraction bound to a page-size member",
                crate::ops::types::LIST_PHI_DETECTION_JOBS_INPUT_SCHEMA,
                r#"{"MaxResults":10.5}"#,
                Some("NUMBER_VALUE can not be converted to an Integer"),
            ),
            (
                "a whole number past the page-size member's width",
                crate::ops::types::LIST_PHI_DETECTION_JOBS_INPUT_SCHEMA,
                r#"{"MaxResults":2147483648}"#,
                Some("NUMBER_VALUE can not be converted to an Integer"),
            ),
            (
                "a page size that reads",
                crate::ops::types::LIST_PHI_DETECTION_JOBS_INPUT_SCHEMA,
                r#"{"MaxResults":10}"#,
                None,
            ),
            (
                "a number bound to a job-id member",
                crate::ops::types::DESCRIBE_PHI_DETECTION_JOB_INPUT_SCHEMA,
                r#"{"JobId":7}"#,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a quoted literal bound to a filter member",
                crate::ops::types::LIST_ENTITIES_DETECTION_V2_JOBS_INPUT_SCHEMA,
                r#"{"Filter":"JobName=analysis"}"#,
                Some("STRING_VALUE can not be converted to a Structure"),
            ),
            (
                "a list bound to an input-configuration member",
                crate::ops::types::START_PHI_DETECTION_JOB_INPUT_SCHEMA,
                r#"{"InputDataConfig":[]}"#,
                Some("ARRAY_VALUE can not be converted to a Structure"),
            ),
            (
                "a key the input declares no member for",
                crate::ops::types::INFER_RX_NORM_INPUT_SCHEMA,
                r#"{"NotAModelledMember":7}"#,
                None,
            ),
            (
                "a body that is no JSON object names no member",
                crate::ops::types::INFER_RX_NORM_INPUT_SCHEMA,
                "[10]",
                None,
            ),
            (
                "an absent body",
                crate::ops::types::INFER_RX_NORM_INPUT_SCHEMA,
                "",
                None,
            ),
        ];
        for (case, input, body, expected) in rows {
            let stated = unreadable_member(input, body.as_bytes());
            assert_eq!(
                stated.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
