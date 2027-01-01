// SPDX-License-Identifier: CC0-1.0

//! This service's request-DESERIALIZATION layer for the values the request BODY carries: how
//! a JSON value whose class the modelled type of the member it is bound to cannot be read
//! from is refused.
//!
//! # The rule
//!
//! It is the same rule [`crate::service::uri_value_coercion`] states for a value bound into
//! the request URI, applied to the other half of the request. A value the codec cannot read
//! into its member never becomes a value at all — a JSON string where the model declares an
//! integer, a flag where it declares a string, an object where it declares a list — so it
//! fails in the protocol's deserializer, ahead of the operation, and what answers is not an
//! error shape of this model: the request never became a modelled input. It is answered as
//! the protocol's own failure, in the one envelope both layers share
//! ([`crate::service::uri_value_coercion::serialization_exception`]), stating the two facts
//! a caller has to reconcile: the CLASS of value it sent and the modelled type that class
//! could not become (`STRING_VALUE can not be converted to an Integer`).
//!
//! The sentence names the class and never the value, which is both what the service says and
//! what keeps a caller from drawing a response as long as the value it sent; the two halves
//! of it are the tree's own (`service_common::json_wire_values`), so this service words an
//! unreadable value exactly as every other one does.
//!
//! A value that WAS read and then broke a rule the model declares (an absent `@required`
//! member, a `@length` / `@range` / `@pattern` / enum violation) is a constraint refusal,
//! which this service states as the validation envelope over the clause the model's own
//! constraint produced (see [`crate::service::validation`]). The framework renders BOTH as
//! `400 ValidationException` with a lowercase `message`, so the separation is made here, at
//! the one seam this service has in front of dispatch — the wrapper every modelled operation
//! is already served behind ([`crate::service::StatedPerOperation`]).
//!
//! # Which members this layer answers for, and how it decides
//!
//! Nothing about the surface is written down here: the members are read off the operation's
//! own input schema, which the wrapper hands over as that operation's `O::INPUT_SCHEMA`, so
//! this module needs no list of the service's operations and cannot drift from one. A JSON
//! key naming no member of that input is ignored, exactly as the codec ignores it, and a
//! member the model binds to the URI, the query string or a header carries no value in the
//! body at all.
//!
//! Whether a value READS into a member is the tree's one answer to that question
//! (`service_common::json_wire_values::reads_as`), so this layer and every other one agree
//! about which values the codec takes: `null` is absence rather than a type error (an absent
//! member the model requires is the constraint layer's refusal), a whole number inside an
//! integral member's width reads however its text spelled it, and a `document` member reads
//! every value there is.
//!
//! A member schema carries its member's name and type rather than the members of the shape it
//! TARGETS, so a structure the body NESTS is reached once the shape itself is named, which is
//! what [`NESTED_BODY_SHAPES`] does — the same boundary [`crate::service::validation`] draws
//! for the pattern walk, and for the same reason. A value nested inside a structure this
//! module does not name, and one inside a list or a map, keeps the framework's own envelope.
//!
//! An operation whose input binds a member to the RAW body (`@httpPayload`) is left alone:
//! the body is then that member's own value rather than a document of members, so nothing
//! here could name which member a value belongs to. `Invoke`, `InvokeAsync` and
//! `InvokeWithResponseStream` are this service's such operations.
//!
//! The body this reads is already bounded when it gets here: the wrapper answers a request
//! past the quota published for its operation on its SIZE first
//! ([`crate::service::request_quota`]), and the JSON reader holds the document it builds to
//! its own nesting limit, so neither the parse nor the walk below is sized by anything a
//! caller can choose without bound.

use aws_smithy_schema::{Schema, ShapeType};
use serde_json::{Map, Value};

use ::service_common::json_wire_values::{
    coercion_message, expected_form_message, json_form_read_from, json_value_class, reads_as,
};

/// The structures a request BODY of this service carries BELOW an input's own members, each
/// named by the key that member is carried under.
///
/// Every structure the FUNCTION writes, the LAYER publish and the FUNCTION-URL writes of this
/// model nest directly, read off those inputs' own signatures
/// (`smithy_query(query="operation", operation="CreateFunction,UpdateFunctionConfiguration,\
/// UpdateFunctionCode")` and the same for `PublishLayerVersion`, `CreateFunctionUrlConfig` and
/// `CreateCodeSigningConfig`). Each of them declares scalar and collection members only, so
/// naming the structure reaches every value a request can carry inside it.
///
/// The structures an EVENT SOURCE MAPPING and a CAPACITY PROVIDER nest are deliberately
/// absent: a key is matched by NAME, and those surfaces declare members of their own under
/// names this surface also uses (a capacity provider's `VpcConfig` targets a different shape
/// from a function's), so naming them here would read one shape's members out of another's
/// object. A value nested inside a structure this list does not name keeps the framework's own
/// envelope, which refuses it at the same status under a different error class.
const NESTED_BODY_SHAPES: &[(&str, &Schema)] = {
    use crate::ops::types;

    &[
        ("Code", types::FUNCTION_CODE_SCHEMA),
        ("Content", types::LAYER_VERSION_CONTENT_INPUT_SCHEMA),
        ("Cors", types::CORS_SCHEMA),
        ("AllowedPublishers", types::ALLOWED_PUBLISHERS_SCHEMA),
        ("VpcConfig", types::VPC_CONFIG_SCHEMA),
        ("Environment", types::ENVIRONMENT_SCHEMA),
        ("DeadLetterConfig", types::DEAD_LETTER_CONFIG_SCHEMA),
        ("TracingConfig", types::TRACING_CONFIG_SCHEMA),
        ("ImageConfig", types::IMAGE_CONFIG_SCHEMA),
        ("EphemeralStorage", types::EPHEMERAL_STORAGE_SCHEMA),
        ("SnapStart", types::SNAP_START_SCHEMA),
        ("LoggingConfig", types::LOGGING_CONFIG_SCHEMA),
    ]
};

/// The shape the structure carried under `wire` declares its own members in, or `None` for a
/// structure [`NESTED_BODY_SHAPES`] does not name.
fn nested_shape(wire: &str) -> Option<&'static Schema> {
    NESTED_BODY_SHAPES
        .iter()
        .find(|(named, _)| *named == wire)
        .map(|(_, shape)| *shape)
}

/// The sentence this layer refuses a request whose `body` carries an unreadable value with,
/// for the operation whose input `input_schema` describes, or `None` when every value that
/// body binds reads — the overwhelmingly common case.
///
/// `None` is "nothing for THIS layer to refuse", which covers several outcomes deliberately:
/// every bound value reads; the body is not a JSON object, so no member of it can be named
/// (the framework's own rendering of a body it cannot parse stands); or the operation's body
/// is one member's raw value rather than a document of members.
#[must_use]
pub fn refusal_for(input_schema: &'static Schema, body: &[u8]) -> Option<String> {
    if input_schema
        .members()
        .iter()
        .any(|member| member.http_payload().is_some())
    {
        return None;
    }
    let Ok(Value::Object(carried)) = ::serde_json::from_slice::<Value>(body) else {
        return None;
    };
    unreadable_member(input_schema, &carried)
}

/// The first member of `shape` whose value in `carried` that member cannot be read from, as
/// the sentence refusing it.
///
/// The members are walked in the SHAPE's own order rather than the object's, so the member
/// reported is the one the codec would have failed on first whatever order a client wrote its
/// keys in. A structure member whose value DOES read is walked into, so a value nested inside
/// it is refused exactly as one at the top of the body is; the recursion is bounded by the
/// depth of the document, which the JSON reader holds to its own limit before this runs.
fn unreadable_member(shape: &'static Schema, carried: &Map<String, Value>) -> Option<String> {
    for member in shape.members() {
        if bound_to_the_request(member) {
            continue;
        }
        let Some(wire) = wire_name(member) else {
            continue;
        };
        let Some(held) = carried.get(wire) else {
            continue;
        };
        if let Some(sentence) = unreadable_sentence(member.shape_type(), held) {
            return Some(sentence);
        }
        if let (Value::Object(nested), Some(declared)) = (held, nested_shape(wire)) {
            if let Some(sentence) = unreadable_member(declared, nested) {
                return Some(sentence);
            }
        }
    }
    None
}

/// The key `member` is carried under in the body: its `@jsonName` when the model gives one,
/// else its Smithy member name — the same lookup the JSON codec performs
/// (`service_common::json_wire_values::member_by_wire_name`, asked of the member rather than
/// of the key, so the two readings cannot disagree).
fn wire_name(member: &'static Schema) -> Option<&'static str> {
    member
        .json_name()
        .map(::aws_smithy_schema::traits::JsonNameTrait::value)
        .or_else(|| member.member_name())
}

/// The sentence refusing a value of `held`'s class bound to a member the model types as
/// `target`, or `None` when that class reads into that type.
///
/// The two sentences this front end's codec states, picked by the member's modelled KIND: an
/// AGGREGATE member is FRAMED rather than coerced, so its refusal names the JSON form that
/// member is read from and says the member may be `null` instead; a SCALAR member is
/// COERCED, so its refusal names the class of value the caller sent and the modelled type
/// that value could not become. Neither sentence is spelled here — both are the tree's
/// (`service_common::json_wire_values`) — and neither reports the value itself back.
fn unreadable_sentence(target: ShapeType, held: &Value) -> Option<String> {
    if reads_as(target, held) {
        return None;
    }
    Some(match aggregate_form(target) {
        Some(form) => expected_form_message(form),
        None => coercion_message(json_value_class(held), target),
    })
}

/// The JSON form an AGGREGATE member is read from — a list, a map, or the object a structure
/// and a union both travel as — and `None` for every scalar member, whose refusal states the
/// coercion instead.
fn aggregate_form(target: ShapeType) -> Option<&'static str> {
    matches!(
        target,
        ShapeType::List | ShapeType::Map | ShapeType::Structure | ShapeType::Union
    )
    .then(|| json_form_read_from(target))
    .flatten()
}

/// Whether the model binds `member` to the request itself rather than to the body, so the
/// body carries no value for it — a path label, a query parameter, a header.
fn bound_to_the_request(member: &Schema) -> bool {
    member.http_label().is_some()
        || member.http_query().is_some()
        || member.http_query_params().is_some()
        || member.http_header().is_some()
        || member.http_prefix_headers().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::service_common::json_wire_values::member_by_wire_name;
    use serde_json::json;

    /// The member lookup agrees with the one the shared reading performs from the other
    /// direction, for every member of an operation's input: a key this layer reads a member
    /// under is the key that reading finds the same member by.
    #[test]
    fn the_key_a_member_is_read_under_is_the_key_the_codec_looks_it_up_by() {
        let input = crate::ops::types::UPDATE_FUNCTION_CONFIGURATION_INPUT_SCHEMA;
        for member in input.members() {
            let Some(wire) = wire_name(member) else {
                continue;
            };
            let found = member_by_wire_name(input, wire).and_then(Schema::member_name);
            assert_eq!(
                found,
                member.member_name(),
                "member {:?}: expected the key {wire:?} to name it, got {found:?}",
                member.member_name()
            );
        }
    }

    /// RULE: a body value whose class the member's modelled type cannot be read from is
    /// refused, naming the class and the type; one the type admits is not.
    ///
    /// The rows span what the rule generalises over: the CLASS of value sent (string,
    /// boolean, fraction, array, object, null), the modelled type it is bound to (an integer
    /// and a string on `UpdateFunctionConfiguration`, a list and a structure there too), the
    /// numeric width, the DEPTH the value sits at, and a key naming no member at all.
    #[test]
    fn a_body_value_is_refused_exactly_where_its_member_cannot_be_read_from_it() {
        let input = crate::ops::types::UPDATE_FUNCTION_CONFIGURATION_INPUT_SCHEMA;
        // (case, the body the request carries, the sentence it is refused with)
        let rows: &[(&str, Value, Option<&str>)] = &[
            ("an integer sent as an integer", json!({ "Timeout": 30 }), None),
            (
                "an integer sent as a JSON string",
                json!({ "Timeout": "30" }),
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            (
                "another integer member sent as a JSON string",
                json!({ "MemorySize": "512" }),
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            (
                "an integer sent as a flag",
                json!({ "Timeout": true }),
                Some("BOOLEAN_VALUE can not be converted to an Integer"),
            ),
            (
                "an integer sent as a list",
                json!({ "Timeout": [30] }),
                Some("ARRAY_VALUE can not be converted to an Integer"),
            ),
            (
                "an integer sent as an object",
                json!({ "Timeout": { "Seconds": 30 } }),
                Some("OBJECT_VALUE can not be converted to an Integer"),
            ),
            (
                "an integer sent as a fraction",
                json!({ "Timeout": 30.5 }),
                Some("NUMBER_VALUE can not be converted to an Integer"),
            ),
            (
                // A whole number reads into an integral member however its text spelled it.
                "an integer written as a whole float",
                json!({ "Timeout": 30.0 }),
                None,
            ),
            (
                "an integer past the modelled width",
                json!({ "Timeout": 2_147_483_648_i64 }),
                Some("NUMBER_VALUE can not be converted to an Integer"),
            ),
            (
                // `null` is ABSENCE, which the constraint layer answers for, not this one.
                "an integer sent as null",
                json!({ "Timeout": Value::Null }),
                None,
            ),
            (
                "a string member sent as a number",
                json!({ "Role": 7 }),
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            ("a string member sent as a string", json!({ "Role": "arn" }), None),
            (
                "a structure member sent as a list",
                json!({ "Environment": [] }),
                Some("Expected structure or null"),
            ),
            (
                "a structure member sent as a structure",
                json!({ "Environment": { "Variables": { "A": "b" } } }),
                None,
            ),
            (
                // A structure the body nests is walked into: an integer member of it is read
                // exactly as one at the top of the body is.
                "a nested integer member sent as a JSON string",
                json!({ "EphemeralStorage": { "Size": "512" } }),
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            (
                "the same nested member sent as an integer",
                json!({ "EphemeralStorage": { "Size": 512 } }),
                None,
            ),
            (
                "a nested map member sent as a string",
                json!({ "Environment": { "Variables": "A=b" } }),
                Some("Expected map or null"),
            ),
            (
                "a nested list member sent as a number",
                json!({ "VpcConfig": { "SubnetIds": 7 } }),
                Some("Expected list or null"),
            ),
            (
                "a nested boolean member sent as a JSON string",
                json!({ "VpcConfig": { "Ipv6AllowedForDualStack": "true" } }),
                Some("STRING_VALUE can not be converted to a Boolean"),
            ),
            (
                "a list member sent as a string",
                json!({ "Layers": "one" }),
                Some("Expected list or null"),
            ),
            ("a list member sent as a list", json!({ "Layers": ["one"] }), None),
            ("a key naming no member", json!({ "NotAMember": ["x"] }), None),
            ("an empty body", json!({}), None),
        ];
        for (case, body, expected) in rows {
            let stated = refusal_for(input, body.to_string().as_bytes());
            assert_eq!(
                stated.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a body that is not a document of members is left to the framework — a body that
    /// is not JSON at all, and one of an operation whose body IS one member's raw value.
    #[test]
    fn a_body_that_names_no_member_is_left_to_the_framework() {
        let input = crate::ops::types::UPDATE_FUNCTION_CONFIGURATION_INPUT_SCHEMA;
        // (case, the bytes the request carries)
        let rows: &[(&str, &[u8])] = &[
            ("bytes that are not JSON", b"not json at all"),
            ("a JSON array", b"[1, 2]"),
            ("a bare JSON number", b"7"),
            ("no body at all", b""),
        ];
        for (case, body) in rows {
            let stated = refusal_for(input, body);
            assert_eq!(
                stated, None,
                "case {case:?}: expected the framework to answer it, got {stated:?}"
            );
        }
        // An operation whose body is a member's own value: `Invoke` binds `Payload` to the
        // raw body, so a body of any shape names no member here.
        let invoke = crate::ops::types::INVOKE_INPUT_SCHEMA;
        let stated = refusal_for(invoke, br#"{"Timeout": "30"}"#);
        assert_eq!(
            stated, None,
            "an operation whose body carries a payload must be left alone, got {stated:?}"
        );
    }
}
