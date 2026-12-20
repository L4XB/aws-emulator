// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a value carried on the member that IS a resource's own ARN.
//!
//! # The rule
//!
//! Several members of this model are documented as "the ARN of" something — a role, a KMS
//! key — and a refusal of one names that member, because the value is an attribute of the
//! resource being written (`Invalid LoggingRole ARN`, see [`super`]). ONE member class is
//! different: the member whose value is the resource ITSELF, which this model names `Arn`
//! and targets at its generic ARN shape (`len 20..1600`, pattern `^arn:\S+$`,
//! `smithy_query(query="shape",shape="com.amazonaws.transfer#Arn")`) — the member the tag
//! plane addresses its target by. There is no other member for such a refusal to name, and
//! the value is the whole request, so the service states the CLASS and echoes the value it
//! could not read: `Invalid ARN: <the value the request carried>`.
//!
//! What is refused is a value this service cannot read as an Amazon Resource Name at all:
//!
//! * one outside the member's declared `@pattern`, which demands the `arn:` prefix and
//!   admits no whitespace;
//! * one outside the member's declared `@length` bounds;
//! * one that is not a well-formed resource ARN — the six colon-separated fields an ARN is
//!   written with, the first literally `arn`, with a partition, a vendor and a resource
//!   (`service_common::arn::parse`, the workspace's ONE reading of a caller-supplied
//!   resource ARN).
//!
//! The first two are the model's own constraints, read off the member's schema rather than
//! written down here, and the third is what makes the value an ARN rather than merely a
//! string that starts like one. All three are the same refusal, because to a caller they are
//! one condition: the value does not name a resource.
//!
//! # Why this layer, and not the refusal seam alone
//!
//! The framework's constraint walk refuses a `@pattern`/`@length` violation BEFORE any
//! handler runs, and `Service::override_refusal` is handed the violations alone — with the
//! rejected value already ELIDED past a byte cap it stores
//! (`vendor/smithy-schema-server/src/constraints.rs`), and under the synthetic
//! `ValidationException` this model declares in no operation's error list. Neither the value
//! this refusal has to echo nor the service's own modelled error shape can be stated from
//! there. So the condition is decided where the request is still in hand — a layer handed
//! back from [`crate::service::EmulatedService::override_operation`], the same seam
//! [`super::unreadable_values`] uses — and answered as the modelled
//! `InvalidRequestException` (`@error("client")`, `@httpError(400)`), which every operation
//! carrying this member declares.
//!
//! Nothing about which operations this covers is written down: the member is found on the
//! operation's own input schema, so every operation of this model that takes the resource's
//! own ARN is held to it, and no other member is touched.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{LengthTrait, PatternTrait};
use serde_json::Value;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};

use crate::ops::types::InvalidRequestException;

/// How this model names the member whose value is the resource itself — the one the tag
/// plane addresses its target by. The member NAME, because that is what tells this member
/// apart from the members documented as the ARN of some attribute of a resource.
pub(super) const RESOURCE_ARN_MEMBER: &str = "Arn";

/// The fixed text of the refusal. The variable part is the value the request carried,
/// echoed as it was submitted.
const INVALID_ARN: &str = "Invalid ARN: ";

/// The status `InvalidRequestException` declares
/// (`smithy_query(query="shape",shape="com.amazonaws.transfer#InvalidRequestException")`).
const INVALID_REQUEST_STATUS: u16 = 400;

/// The whole refusal sentence for `value`: the fixed text and the value the request
/// carried.
///
/// The echo is held to the fleet's ceiling for a value a service's own clause quotes
/// (`service_common::validation::quoted_echo`), so one refusal can never be sized by the
/// request while every value a model of this size can declare is still echoed in full.
pub(super) fn invalid_arn(value: &str) -> String {
    format!(
        "{INVALID_ARN}{}",
        ::service_common::validation::quoted_echo(value)
    )
}

/// Whether `member` is the member whose value is the resource itself: the one this model
/// names [`RESOURCE_ARN_MEMBER`] and constrains with a pattern demanding an ARN.
fn is_resource_arn(member: &Schema) -> bool {
    member.member_name() == Some(RESOURCE_ARN_MEMBER)
        && declared_pattern(member).is_some_and(super::is_arn_pattern)
}

/// The `@pattern` the model declares on `member`, as the model wrote it.
fn declared_pattern(member: &Schema) -> Option<&'static str> {
    let declared = member.traits()?.get(&PatternTrait::TRAIT_ID)?;
    Some(declared.as_any().downcast_ref::<PatternTrait>()?.regex)
}

/// The `@length` bounds the model declares on `member`.
fn declared_length(member: &Schema) -> Option<&LengthTrait> {
    let declared = member.traits()?.get(&LengthTrait::TRAIT_ID)?;
    declared.as_any().downcast_ref::<LengthTrait>()
}

/// Whether `value` is one this service can read as the resource ARN `member` holds.
///
/// Every condition is the model's or the workspace's: the member's own declared bounds and
/// expression, evaluated as every request of this tree is held to them
/// (`@length` on a string counts CHARACTERS, a `@pattern` is a find —
/// `service_common::unapplied_patterns::modelled_pattern_admits`), and the one parse of a
/// caller-supplied resource ARN.
fn reads_as_a_resource_arn(member: &Schema, value: &str) -> bool {
    let within_length = declared_length(member).is_none_or(|length| {
        let characters = value.chars().count() as i64;
        length.min.is_none_or(|min| characters >= min)
            && length.max.is_none_or(|max| characters <= max)
    });
    within_length
        && declared_pattern(member).is_none_or(|pattern| {
            ::service_common::unapplied_patterns::modelled_pattern_admits(pattern, value)
        })
        && ::service_common::arn::parse(value).is_some()
}

/// Whether this layer refuses `req`: its body carries a resource ARN this service cannot
/// read as one.
pub(super) fn refuses(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
    sentence(definition, req).is_some()
}

/// The sentence refusing `req`, when the resource ARN its body carries is not one.
///
/// `None` is "nothing for THIS layer to refuse": the ARN reads as one; the operation takes
/// no such member; the body carries no value for it, or carries one that is not a JSON
/// string (an absent `@required` member and a value the member cannot be read from are
/// other layers' refusals); or the request names no operation this service serves.
fn sentence(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> Option<String> {
    let key = definition
        .wire_protocol(req)
        .protocol()
        .routing_key(req)
        .ok()?;
    let input = super::unreadable_values::input_schema(key)?;
    let member = input.members().iter().copied().find(|member| {
        is_resource_arn(member)
    })?;
    let Ok(Value::Object(members)) = serde_json::from_slice::<Value>(req.body().bytes()?) else {
        return None;
    };
    let carried = members.get(wire_name(member))?.as_str()?;
    (!reads_as_a_resource_arn(member, carried)).then(|| invalid_arn(carried))
}

/// The name an awsJson body carries `member` under: its `@jsonName` where the model declares
/// one, else the member name itself.
fn wire_name(member: &'static Schema) -> &'static str {
    member
        .json_name()
        .map_or_else(|| member.member_name().unwrap_or_default(), |json| json.value())
}

/// The operation this service serves for a request whose resource ARN it cannot read.
///
/// An [`ErasedOperation`] rather than a response built in `Service::override_operation`,
/// because that seam hands the router a BORROWED operation. It holds no state: the refusal
/// is re-derived from the same request the router passes back into [`ErasedOperation::run`],
/// so one value serves every such request.
pub(super) struct InvalidResourceArn;

/// The one value of [`InvalidResourceArn`] this service hands back.
pub(super) static INVALID_RESOURCE_ARN: InvalidResourceArn = InvalidResourceArn;

impl ErasedOperation for InvalidResourceArn {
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
                &InvalidRequestException {
                    message: message.clone(),
                },
                &crate::ops::types::SCHEMA_INVALID_REQUEST_EXCEPTION,
                super::INVALID_REQUEST_EXCEPTION,
                INVALID_REQUEST_STATUS,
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
        // `None` is "defer to the modelled operation the routing key names", so a request
        // this layer refuses is still authenticated exactly as the operation it addressed
        // is: a malformed ARN is no reason to answer an unsigned caller.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The resource-ARN member of one operation's input, for the rows below.
    fn resource_arn_member(input: &'static Schema) -> Option<&'static Schema> {
        input.members().iter().copied().find(|member| is_resource_arn(member))
    }

    /// RULE: the member this rule covers is found on the operation's own input schema, so
    /// every operation of this model taking the resource's own ARN is held to it and no
    /// other member is — not a member documented as the ARN of a role or a key, and not an
    /// element of a collection of ARNs.
    #[test]
    fn only_the_resource_arn_member_is_covered() {
        // (case, the input schema, whether it carries the resource's own ARN)
        let rows: &[(&str, &Schema, bool)] = &[
            (
                "the tag listing",
                crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
                true,
            ),
            (
                "the tag write",
                crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
                true,
            ),
            (
                "the tag detach",
                crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
                true,
            ),
            (
                "a create whose Role is the ARN of a role",
                crate::ops::types::CREATE_USER_INPUT_SCHEMA,
                false,
            ),
            (
                "an update whose LoggingRole is the ARN of a role and whose \
                 StructuredLogDestinations is a collection of ARNs",
                crate::ops::types::UPDATE_SERVER_INPUT_SCHEMA,
                false,
            ),
            (
                "an import whose KmsKey is the ARN of a key",
                crate::ops::types::IMPORT_HOST_KEY_INPUT_SCHEMA,
                false,
            ),
            (
                "an operation taking no ARN at all",
                crate::ops::types::DESCRIBE_SERVER_INPUT_SCHEMA,
                false,
            ),
        ];
        for (case, input, covered) in rows {
            let found = resource_arn_member(input).is_some();
            assert_eq!(
                found, *covered,
                "case {case:?}: expected the resource ARN member to be found = {covered}, got \
                 {found}"
            );
        }
    }

    /// RULE: a value is read as the resource's ARN only when it satisfies the member's own
    /// declared bounds and expression AND is a well-formed resource ARN; everything else is
    /// refused, whichever of the three it broke.
    ///
    /// The rows differ along HOW a value fails: the `arn:` prefix (absent, another scheme,
    /// the wrong case — the scheme is case-sensitive), the field count, an empty field the
    /// form requires, whitespace the expression forbids, and each side of each declared
    /// length bound.
    #[test]
    fn a_value_reads_as_a_resource_arn_only_when_it_is_one() {
        let member = resource_arn_member(crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA)
            .expect("the tag listing takes the resource's own ARN");
        let length = declared_length(member).expect("the member declares @length");
        let (min, max) = (
            length.min.expect("a declared minimum") as usize,
            length.max.expect("a declared maximum") as usize,
        );
        // A well-formed ARN padded to exactly `characters` characters: the shortest ARN
        // form there is (partition-global and account-less) with a padded resource field.
        let sized = |characters: usize| {
            let shortest = "arn:aws:s3:::";
            format!(
                "{shortest}{}",
                "b".repeat(characters.saturating_sub(shortest.len()))
            )
        };
        // (case, the value, whether it reads as the resource's ARN)
        let rows: Vec<(&str, String, bool)> = vec![
            (
                "a well-formed ARN of this service",
                "arn:aws:transfer:us-east-1:000000000000:server/s-0123456789abcdef0".to_string(),
                true,
            ),
            (
                "a well-formed ARN of another service",
                "arn:aws:s3:::tag-plane-bucket".to_string(),
                true,
            ),
            (
                "a resource reference with no scheme at all",
                "transfer:server/s-0123456789abcdef0".to_string(),
                false,
            ),
            (
                "another scheme",
                "urn:aws:transfer::profile/p-0123456789abcdef0".to_string(),
                false,
            ),
            (
                "the scheme in upper case, which the expression is case-sensitive about",
                "ARN:aws:transfer::profile/p-0123456789abcdef0".to_string(),
                false,
            ),
            (
                "too few fields to be read as an ARN",
                format!("arn:aws:transfer:{}", "x".repeat(32)),
                false,
            ),
            (
                "an empty partition",
                "arn::transfer:us-east-1:000000000000:server/s-0123456789abcdef0".to_string(),
                false,
            ),
            (
                "an empty vendor",
                "arn:aws::us-east-1:000000000000:server/s-0123456789abcdef0".to_string(),
                false,
            ),
            (
                "an empty resource",
                "arn:aws:transfer:us-east-1:000000000000:".to_string(),
                false,
            ),
            (
                "whitespace, which the expression forbids",
                "arn:aws:transfer:us-east-1:000000000000:server/s 0123456789abcdef".to_string(),
                false,
            ),
            ("the declared minimum", sized(min), true),
            (
                "one character under the declared minimum",
                sized(min - 1),
                false,
            ),
            ("the declared maximum", sized(max), true),
            ("one character over the declared maximum", sized(max + 1), false),
        ];
        for (case, value, expected) in rows {
            let reads = reads_as_a_resource_arn(member, &value);
            assert_eq!(
                reads, expected,
                "case {case:?}: expected reads = {expected}, got {reads} for a value of {} \
                 characters",
                value.chars().count()
            );
        }
    }

    /// RULE: the refusal states the fixed text and the value the request carried, verbatim.
    #[test]
    fn the_refusal_echoes_the_value_the_request_carried() {
        for value in [
            "transfer:server/s-0123456789abcdef0",
            "urn:aws:transfer::profile/p-0123456789abcdef0",
            "ARN:aws:transfer::profile/p-0123456789abcdef0",
        ] {
            let stated = invalid_arn(value);
            assert_eq!(
                stated,
                format!("Invalid ARN: {value}"),
                "case {value:?}: expected the fixed text and the value, got {stated:?}"
            );
        }
    }
}
