// SPDX-License-Identifier: CC0-1.0

//! How this service states a request whose JSON BODY was refused before any handler ran.
//!
//! # The rule
//!
//! A request value is refused by the layer that READ it, and a value the request carries in
//! its BODY is read by the layers in FRONT of this service's handlers — which is why one
//! refused body is not worded one way. Three layers read a body here, and each states what
//! it found in its own voice:
//!
//! 1. A member the model types as a UNION is a CHOICE of alternatives, so a body whose
//!    selected alternative breaks that alternative's own rules satisfies NONE of them: the
//!    report is the choice's own verdict — how many of the published alternatives the
//!    instance matched — and says nothing about the member inside it, which is why a
//!    member-level constraint of a union never reaches a response. This holds at whatever
//!    depth the union sits ([`REQUEST_UNIONS`]).
//! 2. A member the service's published request schema states no rule for is judged by the
//!    service's own FIELD-FORMAT check, which refuses the body AS A WHOLE
//!    ([`FIELD_FORMAT_MESSAGE`]): wholly fixed text, naming no member, no bound and no
//!    value, because the verdict is about the body and not about one of its fields. Which
//!    members those are is [`FIELD_FORMAT_MEMBERS`] — the ones naming another resource this
//!    service has to resolve.
//! 3. Every other body value is judged by the request-SCHEMA validator, and reported as that
//!    validator's own bracketed findings ([`super::schema_findings`]), one per rule the
//!    request broke.
//!
//! Each finding quotes the value as the REQUEST carried it, whole: this layer is handed the
//! body beside the violations (`service_common::front_door`), where the framework's own walk
//! holds a rendering of its own — a bounded prefix and the byte count — that AWS never emits,
//! and a caller that reads a length out of a refusal has to read the length of what it sent.
//!
//! # What this does NOT word
//!
//! A value the request carries on its REQUEST LINE (an `@httpQuery` parameter, an
//! `@httpLabel` path segment) is in NO body, so none of the three layers above saw it: the
//! SERVICE itself judges it, and states it in the counted envelope AWS words such a refusal
//! in ([`super::request_line_refusal`]).
//!
//! A refusal a HANDLER words — an ARN naming nothing stored, a name a live resource already
//! holds, a `clientToken` offered for a second, different create — is no schema finding
//! either: the request satisfied every rule the schema declares and was refused on this
//! service's own state.
//!
//! ALL OR NOTHING. A refusal carrying one violation the schema validator states no finding
//! for keeps the framework's whole envelope rather than reading half in one voice and half in
//! the other, which is why [`reported`] answers `None` for it and the request is left to the
//! layers behind the door.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::{Schema, ShapeType};
use ::aws_smithy_schema_server::constraints::path;
use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{Refused, Violation};

/// The whole sentence the service's own field-format check refuses a body with.
///
/// Wholly fixed text: it names no field, no bound, no limit and no value, so a caller reads
/// which API reference to check and nothing about the request it sent. RECORDED behaviour —
/// the model declares the constraints those members carry but no message for breaking one —
/// from the refusals of a `kmsKeyId` outside its `@length` (both ends of it) and of a user
/// journey an associated system names.
const FIELD_FORMAT_MESSAGE: &str = "The request body has one or more fields that are not \
                                    valid. Check the field formats in the API reference.";

/// The body members this service's own field-format check judges, rather than its published
/// request schema — named as the MODEL names them, at whatever depth a request carries them.
///
/// Each one NAMES ANOTHER RESOURCE the service has to resolve rather than carrying a
/// resource's own data: the KMS key a policy or a service is encrypted with
/// (`CreatePolicy$kmsKeyId`, `CreateService$kmsKeyId` and every other member targeting
/// `KmsKeyId`) and the user journeys an associated system is associated through
/// (`AssociatedSystem$userJourneyIds`, whose elements target `UserJourneyId`). A member
/// carrying the resource's own data — a name, a description, an assertion's text, an
/// availability target — is published in the request schema and reported by its validator
/// instead ([`super::schema_findings`]).
///
/// Matched by PATH SEGMENT, because a member of this set is reached at several depths
/// (`associatedSystems.1.member.userJourneyIds.1.member`) and on several operations: the
/// verdict belongs to the member, not to the operation that carried it or the depth it sat
/// at.
const FIELD_FORMAT_MEMBERS: &[&str] = &["kmsKeyId", "userJourneyIds"];

/// How many alternatives an instance matched when a value INSIDE the chosen one was refused:
/// none of them, because an alternative is matched only when the whole of it is satisfied.
const MATCHED_NO_ALTERNATIVE: usize = 0;

/// How a request body carries one of this service's unions: as the member itself, or as the
/// ELEMENTS of a member the model types as a list of that union.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Carried {
    /// The member IS the union, so the member and everything below it is the instance.
    Member,
    /// The member is a list of the union, so each ELEMENT is one instance and the member
    /// itself (its own `@length`, say) is no instance at all.
    Elements,
}

/// One union a request of this service carries: the member name it is stated under, how that
/// member carries one, and the statement of that union's own choice verdict.
type RequestUnion = (&'static str, Carried, fn(usize) -> String);

/// The unions a request of this service carries, by the member name it states them under, how
/// that member carries one, and the statement of that union's own choice verdict.
///
/// The model declares two (`smithy_query(query="operation",operation="CreateInputSource,\
/// CreateService")` with `smithy_query(query="shape",shape="ResourceConfiguration,\
/// ServiceReportConfiguration,ReportOutputConfiguration")`): the `resourceConfiguration` an
/// input source discovers from, which IS a union, and the `reportOutputs` a service's report
/// configuration lists, whose elements are the `ReportOutputConfiguration` union. A union
/// reached at any depth is stated this way, because the verdict belongs to the CHOICE and not
/// to the operation or the depth that carried it.
///
/// A union the model later adds that has no row here keeps the framework's own wording rather
/// than being reported with a count nothing supplied.
const REQUEST_UNIONS: &[RequestUnion] = &[
    (
        "resourceConfiguration",
        Carried::Member,
        crate::ops::types::exactly_one_alternative_message,
    ),
    ("reportOutputs", Carried::Elements, report_output_verdict),
];

/// How many alternatives the published schema offers for `ReportOutputConfiguration`: the one
/// member the model declares for it (`s3`), which is also the count the recorded refusal of a
/// report destination's bucket path states.
const REPORT_OUTPUT_ALTERNATIVES: usize = 1;

/// The verdict for an instance of the `ReportOutputConfiguration` union: the same sentence in
/// the same bracketed list the other union's verdict is stated in
/// (`service_common::validation_message`, the tree's one statement of both), over the
/// alternatives that union publishes.
fn report_output_verdict(matched: usize) -> String {
    ::service_common::validation_message::bracketed_findings(&[
        ::service_common::validation_message::instance_matched_not_exactly_one_schema(
            matched,
            REPORT_OUTPUT_ALTERNATIVES,
        ),
    ])
}

/// How this service's front door words a refused BODY: the verdict of whichever of the three
/// layers above read the value, or `None` to leave the whole request to the layers behind the
/// door.
///
/// The `service_common::front_door::BodyReport` of this service. The layers are asked in the
/// order they narrow: a CHOICE is about the whole instance, so it is stated before anything
/// about a value inside it; the field-format check states its verdict about the body as a
/// whole, so a body carrying one of its members is refused by it whatever else that body
/// carried; everything else is the schema validator's report.
///
/// `req` is unread: every finding this service states is built from the violations and the
/// values the door restored, and nothing about the request beside them.
pub(super) fn reported(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
    input_schema: &'static Schema,
) -> Option<Refused> {
    let _ = req;
    if refused.is_empty() {
        return None;
    }
    if let Some(verdict) = refused
        .iter()
        .find_map(|(violation, _)| choice_verdict(input_schema, &violation.path))
    {
        return Some(refusal(verdict));
    }
    if refused
        .iter()
        .any(|(violation, _)| field_format_checked(&violation.path))
    {
        return Some(refusal(FIELD_FORMAT_MESSAGE.to_string()));
    }
    Some(refusal(super::schema_findings::findings(refused)?))
}

/// One refused body, as the protocol renders a refusal: the message this layer states and the
/// client-input error code this service's model declares for every one of its operations,
/// restated beside it because a message without its matching code is worse than leaving both
/// alone.
fn refusal(message: String) -> Refused {
    Refused {
        code: super::VALIDATION_EXCEPTION_CODE.to_string(),
        message,
    }
}

/// Whether the value at `violation_path` is one the service's own field-format check judges —
/// true when any segment of the path names a member of [`FIELD_FORMAT_MEMBERS`].
fn field_format_checked(violation_path: &str) -> bool {
    violation_path
        .split('.')
        .any(|segment| FIELD_FORMAT_MEMBERS.contains(&segment))
}

/// The CHOICE verdict for a value carried at or inside a union-typed position of
/// `input_schema`, or `None` for a value that travelled through no union this service states
/// a verdict for.
///
/// A union the request carries as a top-level member is confirmed against the operation's own
/// input schema — the outermost segment of the violation's path names the member the whole
/// subtree hangs off, and a member the model does not type as a union is never stated this way
/// — while a union reached DEEPER is placed by the member name that carries it
/// ([`REQUEST_UNIONS`]), because codegen emits a member schema without its target's own
/// members, so only the outermost member's type can be read off the schema at all.
///
/// A value inside an ELEMENT of a list of unions is inside one of those unions, and so is the
/// element itself; the list member is not, so a rule about the list as a whole (its own
/// `@length`) keeps its own finding.
fn choice_verdict(input_schema: &Schema, violation_path: &str) -> Option<String> {
    let segments: Vec<&str> = violation_path.split('.').collect();
    let outermost = *segments.first()?;
    REQUEST_UNIONS
        .iter()
        .find(|(member, carried, _)| match carried {
            Carried::Member => *member == outermost && is_union_member(input_schema, outermost),
            Carried::Elements => holds_an_element_of(&segments, member),
        })
        .map(|(_, _, verdict)| verdict(MATCHED_NO_ALTERNATIVE))
}

/// Whether `input_schema` types the member named by `segment` as a union — read off the
/// operation's own input schema, so the model decides.
fn is_union_member(input_schema: &Schema, segment: &str) -> bool {
    input_schema.members().iter().copied().any(|member| {
        member
            .member_name()
            .is_some_and(|name| path::member(name) == segment)
            && member.shape_type() == ShapeType::Union
    })
}

/// Whether `segments` names a position at or inside an element of the list member `member`:
/// the member, then the element's position and the step into it — which is what the walk
/// spells for the element itself (`reportConfiguration.reportOutputs.1.member`) and for every
/// value below it (`….1.member.s3.bucketPath`). The list member on its own is no element, so
/// a rule about the list as a whole keeps its own finding.
fn holds_an_element_of(segments: &[&str], member: &str) -> bool {
    segments
        .iter()
        .position(|segment| *segment == member)
        .is_some_and(|at| segments.len() > at + 2)
}

#[cfg(test)]
mod tests {
    //! Which POSITION of a body each of the three layers judges, which no single request can
    //! show: the wording each states is driven end to end over the router in
    //! `tests/all/constraint_report_wording.rs`.

    use super::*;
    use ::smithy_server_runtime::ViolationKind;

    /// A bodiless request: this layer reads nothing of the request beside the violations and
    /// the values the door restored, so every row below is driven with the same one.
    fn request() -> RtRequest {
        RtRequest::new(::aws_smithy_types::body::SdkBody::empty())
    }

    /// A violation of `kind` at `path`, with the value the door restored for it.
    fn refused(path: &str, kind: ViolationKind, value: &str) -> (Violation, SubmittedEcho) {
        (
            Violation {
                path: path.to_string(),
                kind,
                value: Some(value.to_string()),
                sensitive: false,
            },
            SubmittedEcho::Rendered(value.to_string()),
        )
    }

    /// RULE: a member the published request schema states no rule for is judged by the
    /// service's own field-format check, at whatever depth and on whatever operation a
    /// request carries it — and a member that schema publishes is not.
    #[test]
    fn the_field_format_check_judges_the_members_naming_another_resource() {
        // (case, the violated member's path, whether the field-format check judges it)
        let rows: [(&str, &str, bool); 7] = [
            ("the key a policy is encrypted with", "kmsKeyId", true),
            (
                "a user journey an associated system names",
                "associatedSystems.1.member.userJourneyIds.1.member",
                true,
            ),
            ("a resource's own name", "name", false),
            ("a resource's own description", "description", false),
            ("an availability target", "availabilitySlo.target", false),
            (
                "the bucket path a report destination carries, which a CHOICE states instead",
                "reportConfiguration.reportOutputs.1.member.s3.bucketPath",
                false,
            ),
            (
                "a member whose name merely ends in one of them",
                "otherKmsKeyId",
                false,
            ),
        ];
        for (case, path, expected) in rows {
            let judged = field_format_checked(path);
            assert_eq!(
                judged, expected,
                "case {case:?}: expected {expected:?} for {path:?}, got {judged:?}"
            );
            let stated = reported(
                &[refused(path, ViolationKind::MinLength(1), "")],
                &request(),
                crate::ops::types::CREATE_SERVICE_INPUT_SCHEMA,
            );
            let message = stated.map(|refused| refused.message).unwrap_or_default();
            assert_eq!(
                message == FIELD_FORMAT_MESSAGE,
                expected,
                "case {case:?}: expected the field-format sentence {expected:?}, got \
                 {message:?}"
            );
        }
    }

    /// RULE: a value carried at or inside a union-typed position is reported as that union's
    /// CHOICE verdict — how many alternatives it matched, out of how many that union
    /// publishes — whether the union is the member itself or an element of a list of it, and
    /// a value at any other position of the same input is not.
    #[test]
    fn a_value_inside_a_union_is_reported_as_the_choice_verdict() {
        let configuration =
            crate::ops::types::exactly_one_alternative_message(MATCHED_NO_ALTERNATIVE);
        let report_output = report_output_verdict(MATCHED_NO_ALTERNATIVE);
        // (case, the input schema, the violated member's path, the verdict it earns)
        let rows: [(&str, &'static Schema, &str, Option<&str>); 9] = [
            (
                "a value inside the chosen alternative",
                crate::ops::types::CREATE_INPUT_SOURCE_INPUT_SCHEMA,
                "resourceConfiguration.eks.clusterArn",
                Some(configuration.as_str()),
            ),
            (
                "a value deeper inside it",
                crate::ops::types::CREATE_INPUT_SOURCE_INPUT_SCHEMA,
                "resourceConfiguration.eks.namespaces.1.member",
                Some(configuration.as_str()),
            ),
            (
                "the union member itself",
                crate::ops::types::CREATE_INPUT_SOURCE_INPUT_SCHEMA,
                "resourceConfiguration",
                Some(configuration.as_str()),
            ),
            (
                "the service the source is created for",
                crate::ops::types::CREATE_INPUT_SOURCE_INPUT_SCHEMA,
                "serviceArn",
                None,
            ),
            (
                "the idempotency token",
                crate::ops::types::CREATE_INPUT_SOURCE_INPUT_SCHEMA,
                "clientToken",
                None,
            ),
            (
                "a value inside an element of a list of unions",
                crate::ops::types::CREATE_SERVICE_INPUT_SCHEMA,
                "reportConfiguration.reportOutputs.1.member.s3.bucketPath",
                Some(report_output.as_str()),
            ),
            (
                "another value inside that same element",
                crate::ops::types::CREATE_SERVICE_INPUT_SCHEMA,
                "reportConfiguration.reportOutputs.1.member.s3.bucketOwner",
                Some(report_output.as_str()),
            ),
            (
                "the element of a list of unions itself",
                crate::ops::types::CREATE_SERVICE_INPUT_SCHEMA,
                "reportConfiguration.reportOutputs.1.member",
                Some(report_output.as_str()),
            ),
            (
                "the list of unions itself, which is no instance of one",
                crate::ops::types::CREATE_SERVICE_INPUT_SCHEMA,
                "reportConfiguration.reportOutputs",
                None,
            ),
        ];
        for (case, input_schema, path, expected) in rows {
            let stated = choice_verdict(input_schema, path);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?} for {path:?}, got {stated:?}"
            );
        }
    }
}
