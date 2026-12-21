// SPDX-License-Identifier: CC0-1.0

//! How this service states the framework's boundary refusal of a request.
//!
//! The words are NOT written here. `service_common::validation_message` is the
//! cross-service home for them — the envelope, the member paths and the requirements —
//! and this module only makes the choices that belong to a service: WHICH of those
//! renderings this service's recordings show, for which refusals, and which value sets it
//! publishes an order of.
//!
//! THE RULE this service states: a refusal of a value outside a modelled `@pattern`, a
//! modelled `@range` bound, a modelled `@length` bound or an enumerated type's value set,
//! and a refusal of a `@required` member the request did not carry, name the MEMBER PATH
//! and the REQUIREMENT only — never a value — with a `@pattern` requirement quoted WITHOUT
//! the anchors a whole-value expression wraps it in, and an enumerated type's value set
//! stated in the order the front door in front of this service enumerates that set in
//! ([`as_this_service_states_it`]). An absent member carries no value for a message to
//! state, and this service's recordings state none. A `@length` bound is stated that way
//! whatever shape broke it: a COLLECTION has no scalar rendering to quote, and a STRING's
//! own characters are withheld too — which is what this service's recorded refusals of a
//! name below its minimum and of an identifier past its maximum state. The code stays the
//! modelled `ValidationException` (HTTP 400) — what the framework would have answered — so
//! only the wording changes.
//!
//! A refusal of any other class keeps the framework's own wording, value and all: this
//! service has no recorded wording to replace it with, and a sentence invented here would
//! be worse than the framework's consistent default.
//!
//! A constraint broken by the ELEMENTS of a collection is stated at the COLLECTION member —
//! no element position and no `member` step — with the element shape's WHOLE declared
//! constraint set nested inside it ([`crate::service::element_constraint_sets`]), so one
//! offending collection is ONE validation error naming what every element of that member has
//! to satisfy, however many of its elements broke however many of those constraints.
//!
//! Some surfaces of this service word a refusal their own way rather than in that envelope:
//!
//! * the PAYMENTS plane states one sentence naming the parameter as the request carries it
//!   — a header-bound member by its HEADER — and the requirement in prose
//!   ([`payments_refusal`]), with no clause count around it;
//! * a member of the list in [`MISSING_FIELD_MEMBERS`] is reported as a missing FIELD naming
//!   that member alone ([`missing_required_field`]): "you did not send this field" and "the
//!   value you sent broke a constraint" are two refusals, and this service words them as two;
//! * the IDENTITY plane states one sentence for a `@required` member the request did not
//!   carry: the member and the requirement in prose and nothing else
//!   ([`identity_absent_member_refusal`]), and one for each of the parameters LISTED in
//!   [`EMPTY_IS_NOT_PROVIDED`] that a request carried EMPTY, which it reports as a parameter
//!   that was not provided ([`identity_empty_parameter_refusal`]) rather than as a value
//!   below a length bound. That second sentence is the listed parameters' own, not every
//!   empty value of the surface: a member of it the recordings show refused another way
//!   keeps the envelope, which is what the suite pins for the empty values beside them.
//!
//! The envelope above is what the OTHER surfaces of this service state an absent member in,
//! so which sentence an absent or empty member earns is read off the member it is about.
//!
//! Nothing here is keyed to an operation or to a submitted value, so the rules hold for
//! every constrained member of every operation of this service — whatever binding carried
//! the value and at whatever depth — rather than for the members one report happened to
//! cite. [`stated_envelope`] is the same wording over violations a HANDLER collected, for
//! the constraints no walk ahead of a handler reports (a member inside a map entry's
//! value), so the two refusal paths of this service cannot word one constraint two ways.
//! [`member_length_minimum_refusal`] is that same wording for the one bound no walk ahead of
//! a handler can report at all: a member whose OWN `@length` is narrower than its target
//! shape's.

use service_common::validation::unanchored;
use service_common::validation_message::{self, in_hashed_enum_order};
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// `ValidationExceptionReason`'s value for a member whose value broke what its shape
/// declares — the reason a modelled `ValidationException` this service raises for an input
/// constraint carries (source: smithy_query query="shape"
/// shape="ValidationExceptionReason", values CannotParse | FieldValidationFailed |
/// IdempotentParameterMismatchException | EventInOtherSession | ResourceConflict).
pub(crate) const FIELD_VALIDATION_FAILED: &str = "FieldValidationFailed";

/// The modelled error this service answers an input-constraint refusal with on its
/// `restJson1` envelope — `ValidationException` (HTTP 400), which every operation of the
/// payments surface declares (source: `smithy_query(query="operation",
/// operation="ListPaymentSessions")`). Stated beside the one sentence this module words
/// itself, so a chosen message always travels with the code a client branches on; every
/// other rendering here takes the code from the shared entry point.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The member of this service's PAYMENTS surface that addresses the payment manager a call
/// is made against — `@required` on every operation of that surface, and the first thing
/// that surface checks, which is why its refusal names it and nothing else.
const PAYMENT_MANAGER_MEMBER: &str = "paymentManagerArn";

/// The requirements of that member which the payments surface states its own sentence for:
/// the member being there at all, and the ARN shape its value has to have (the `@pattern`
/// and the `@length` bounds around it).
fn is_a_payment_manager_requirement(violation: &Violation) -> bool {
    violation.path == PAYMENT_MANAGER_MEMBER
        && matches!(
            violation.kind,
            ViolationKind::MissingRequiredMember
                | ViolationKind::Pattern(_)
                | ViolationKind::MinLength(_)
                | ViolationKind::MaxLength(_)
        )
}

/// How the PAYMENTS surface of this service refuses a call whose payment-manager member is
/// absent or not the ARN it has to be: one fixed sentence naming that member, with no
/// requirement spelled out and no envelope counting clauses around it.
///
/// The expression itself is deliberately NOT quoted: the remedy is to address an existing
/// payment manager by its ARN, not to satisfy a regular expression, and the modelled pattern
/// is a detail of the service rather than something a caller is told back.
fn payment_manager_mismatch(member: &str) -> String {
    format!("{member} is missing or does not match the required pattern")
}

/// [`payment_manager_mismatch`] as the answer to a refusal that holds such a violation, and
/// `None` for a refusal that holds none.
///
/// Stated whenever the payment-manager member is among the violations, whichever other
/// member of the same request is also at fault: that member is what the call is addressed
/// to, so the surface reports it rather than the first thing a walk happened to find.
fn payment_manager_refusal(violations: &[Violation]) -> Option<Refused> {
    let offending = violations
        .iter()
        .find(|violation| is_a_payment_manager_requirement(violation))?;
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_owned(),
        message: payment_manager_mismatch(&offending.path),
    })
}

/// One more parameter of that same PAYMENTS surface, as its own refusal sentence names it.
///
/// The surface is inferred from the parameter rather than read off the request, because the
/// refusal seam is handed violations and nothing else: `Service::override_refusal` sees no
/// operation and no route (`vendor/smithy-server-runtime`'s `Refusal`), so the member path
/// and the bound the model declares for it are the whole of what there is to key on. Keying a
/// surface off a resolved OPERATION would need that seam to carry one, which is the
/// framework's to give and not this crate's; until it does, a member of another operation
/// sharing BOTH the name and the number below would be worded this way too, which the suite
/// at the end of this file pins the edges of.
struct PaymentParameter {
    /// The member path the framework's validating walk reports a violation of it at, matched
    /// WHOLE: a member of the same name nested under another member is a different parameter.
    member: &'static str,
    /// The name the sentence calls it by: a member the request carries in a HEADER is named
    /// by that header, because the header is what a caller has to change.
    stated: &'static str,
    /// The `@length` maximum the payments surface declares for it. It is both the number the
    /// sentence states and what tells this surface's parameter from another operation's
    /// member of the same NAME: a member of that name refused against another bound is not
    /// this one.
    max_length: i64,
}

/// The parameters of the payments surface whose refusal names a HEADER, with the bound each
/// one admits (source: `smithy_query(query="operation", operation="ListPaymentSessions")`,
/// members `userId` -> `@httpHeader("X-Amzn-Bedrock-AgentCore-Payments-User-Id")`, length
/// max 120, and `agentName` -> `@httpHeader("X-Amzn-Bedrock-AgentCore-Payments-Agent-Name")`,
/// length max 256; every operation of that surface binds the same two).
const PAYMENT_PARAMETERS: [PaymentParameter; 2] = [
    PaymentParameter {
        member: "userId",
        stated: "X-Amzn-Bedrock-AgentCore-Payments-User-Id",
        max_length: 120,
    },
    PaymentParameter {
        member: "agentName",
        stated: "X-Amzn-Bedrock-AgentCore-Payments-Agent-Name",
        max_length: 256,
    },
];

/// How that surface words the refusal of a parameter carrying more characters than it
/// admits: the parameter as the request carries it, and how many characters it may have.
/// The value is not echoed — what the caller has to fix is its length.
fn payment_value_too_long(stated: &str, max: i64) -> String {
    format!("{stated} must not exceed {max} characters.")
}

/// How the PAYMENTS surface of this service states a refusal of its own input, or `None`
/// for a refusal that holds nothing of that surface.
///
/// That surface does not answer the `N validation error(s) detected` envelope at all: it
/// states one sentence naming the parameter as the request carries it and the requirement in
/// prose. The payment manager the call is addressed to is reported first, because it is what
/// the call is addressed to.
fn payments_refusal(violations: &[Violation]) -> Option<Refused> {
    if let Some(stated) = payment_manager_refusal(violations) {
        return Some(stated);
    }
    let (parameter, max) = violations.iter().find_map(|violation| {
        let ViolationKind::MaxLength(max) = violation.kind else {
            return None;
        };
        PAYMENT_PARAMETERS
            .iter()
            .find(|parameter| parameter.member == violation.path && parameter.max_length == max)
            .map(|parameter| (parameter, max))
    })?;
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_owned(),
        message: payment_value_too_long(parameter.stated, max),
    })
}

/// The `@required` members of this service's IDENTITY surface, whose own refusal sentence
/// names a member the request did not carry at all.
///
/// Every one of them is a top-level `@required` member of an operation under `/identities`
/// (source: `smithy_query(query="operation", operation="GetWorkloadAccessToken,\
/// GetWorkloadAccessTokenForJWT,GetWorkloadAccessTokenForUserId,GetResourceApiKey,\
/// GetResourcePaymentToken,GetResourceOauth2Token")`), and no other operation of this
/// service declares a `@required` INPUT member of any of these names, so the member path is
/// what tells that surface's absent member from another surface's — which is all there is
/// to key on, for the reason [`PaymentParameter`] gives: the refusal seam sees no operation
/// and no route.
///
/// `userId` is the one name another surface also carries: the PAYMENTS operations bind one
/// to a header ([`PAYMENT_PARAMETERS`]), and it is NOT `@required` there (source:
/// `smithy_query(query="operation", operation="ListPaymentSessions,GetPaymentSession")`), so
/// no request of that surface can be refused for an absent member at that path and the two
/// surfaces cannot word one path two ways.
const IDENTITY_REQUIRED_MEMBERS: [&str; 8] = [
    "workloadName",
    "userToken",
    "userId",
    "workloadIdentityToken",
    "resourceCredentialProviderName",
    "paymentTokenRequest",
    "scopes",
    "oauth2Flow",
];

/// How the IDENTITY surface of this service words a member the request did not carry: the
/// member as the model spells it, and the requirement in prose, with no envelope counting
/// clauses around it and no constraint sentence.
fn member_must_not_be_null(member: &str) -> String {
    format!("{member} must not be null")
}

/// A parameter of that same surface which the request carrying it EMPTY is refused for as a
/// parameter that was not PROVIDED, rather than as a value below the `@length` minimum its
/// shape declares.
struct IdentityParameter {
    /// The member path the framework's validating walk reports the violation at, matched
    /// WHOLE: a member of the same name nested under another member is a different
    /// parameter.
    member: &'static str,
    /// The name that sentence calls it by: the parameter as the API spells it, which is
    /// UpperCamel rather than the lowerCamel a member path is spelled in.
    stated: &'static str,
}

/// The parameters of the identity surface whose refusal reads that way, with the name each
/// is stated by (source: `smithy_query(query="operation",
/// operation="GetWorkloadAccessTokenForJWT")`, member `userToken` -> `UserTokenType`, which
/// is `@required` with `@length` min 1, so a broken minimum there is an EMPTY value and
/// nothing else).
///
/// Only the parameters whose recordings show that sentence are listed: the sibling
/// credential-provider name of the resource operations is refused its own way, which is not
/// this sentence, so it stays out of this table and keeps the envelope.
const EMPTY_IS_NOT_PROVIDED: [IdentityParameter; 1] = [IdentityParameter {
    member: "userToken",
    stated: "UserToken",
}];

/// How that surface words such a parameter: fixed text around the parameter's own name.
fn missing_required_parameter(stated: &str) -> String {
    format!("Missing required {stated} parameter")
}

/// [`missing_required_parameter`] as the answer to a refusal holding an empty value of one of
/// those parameters, and `None` for a refusal holding none.
fn identity_empty_parameter_refusal(violations: &[Violation]) -> Option<Refused> {
    let parameter = violations.iter().find_map(|violation| {
        if !matches!(violation.kind, ViolationKind::MinLength(1)) {
            return None;
        }
        EMPTY_IS_NOT_PROVIDED
            .iter()
            .find(|parameter| parameter.member == violation.path)
    })?;
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_owned(),
        message: missing_required_parameter(parameter.stated),
    })
}

/// [`member_must_not_be_null`] as the answer to a refusal holding an absent `@required`
/// member of that surface, and `None` for a refusal holding none.
///
/// The FIRST such member in the order the framework's walk reported them is the one named,
/// which is the order the model declares the operation's members in: one sentence names one
/// member, so a request that carried none of several names the first it was asked for.
fn identity_absent_member_refusal(violations: &[Violation]) -> Option<Refused> {
    let offending = violations.iter().find(|violation| {
        matches!(violation.kind, ViolationKind::MissingRequiredMember)
            && IDENTITY_REQUIRED_MEMBERS.contains(&violation.path.as_str())
    })?;
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_owned(),
        message: member_must_not_be_null(&offending.path),
    })
}

/// The members of this service whose ABSENCE is reported as a missing FIELD, naming the
/// member and no requirement at all ([`missing_required_field`]).
///
/// Which of the two sentences an absent `@required` member earns is a fact about the surface
/// that reads it rather than one the model states: this service's recordings show the
/// memory-record RETRIEVAL surface reporting the search criteria a request did not carry as a
/// missing FIELD, while its tools surface states the envelope clause for a session read
/// carrying no `sessionId`. The SURFACE is not what this seam can key on — `override_refusal`
/// is handed violations and nothing else, with no operation and no route
/// (`vendor/smithy-server-runtime`'s `Refusal`), exactly as the payments parameters above are
/// keyed — so the member path is what carries the distinction, matched WHOLE: the same member
/// absent from any operation of this service is worded alike, and a member of that name
/// nested under another member is a different parameter. One member per surface is all there
/// is to list for the retrieval path: its other `@required` members are an `@httpLabel`
/// (`memoryId`, which a routed request always carries) and a `@default`ed `maxResults`, so
/// neither can be reported absent at all.
const MISSING_FIELD_MEMBERS: [&str; 1] = ["searchCriteria"];

/// How a surface that reports an absent member as a missing FIELD words it: fixed text and
/// the member the request did not carry, with no requirement spelled out and no envelope
/// counting clauses around it.
fn missing_required_field(member: &str) -> String {
    format!("Missing required field: {member}")
}

/// [`missing_required_field`] as the answer to a refusal that holds such an absent member,
/// and `None` for a refusal that holds none.
fn missing_field_refusal(violations: &[Violation]) -> Option<Refused> {
    let absent = violations.iter().find(|violation| {
        matches!(violation.kind, ViolationKind::MissingRequiredMember)
            && MISSING_FIELD_MEMBERS.contains(&violation.path.as_str())
    })?;
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_owned(),
        message: missing_required_field(&absent.path),
    })
}

/// Whether `violation` is one of the classes this service states WITHOUT a value: a
/// `@pattern` miss, a violated numeric `@range` bound, a broken `@length` bound, a value
/// outside an enumerated type's set, or a `@required` member the request did not carry at
/// all. Such a refusal names the member path and the requirement only.
///
/// An absent member is here because there IS no value to state for it — the member carries
/// none — and this service's recordings state none: a read refused for a `sessionId` the
/// request never sent names the member and the requirement alone. The members whose absence
/// is reported as a missing FIELD instead never reach this rendering
/// ([`MISSING_FIELD_MEMBERS`]), and neither does an absent member of the identity surface
/// ([`IDENTITY_REQUIRED_MEMBERS`]).
///
/// A `@length` bound is here for EITHER shape it reaches: a list or a map has no scalar
/// rendering, so the walk's own `<n> items` / `<n> entries` summary is nothing a caller
/// sent, and a string's characters are withheld because that is what this service's
/// recorded refusals of one state — the remedy is a value of the length the member admits,
/// and the request already knows what it sent.
fn withholds_value(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MinValue(_)
            | ViolationKind::MaxValue(_)
            | ViolationKind::MinLength(_)
            | ViolationKind::MaxLength(_)
            | ViolationKind::Pattern(_)
            | ViolationKind::EnumValue(_)
            | ViolationKind::MissingRequiredMember
    )
}

/// One violation as THIS SERVICE states it: an enumerated type's value set listed in the
/// order the front door in front of it enumerates the set in — ascending bucket of each
/// value's own string hash, the order of a hash table keyed on the values themselves
/// (`service_common::validation_message::in_hashed_enum_order`), which is neither the
/// model's declaration order nor a sorted one. Every other violation comes back unchanged.
///
/// Computed from the declared values, so it belongs to the enumerated TYPE: one type is
/// listed alike in every operation, in whatever binding carried the value and at any depth,
/// and a type the model gains needs nothing added here.
fn as_this_service_states_it(violation: &Violation) -> Violation {
    in_hashed_enum_order(violation)
}

/// How this service states `refusal`, or `None` to keep the framework's own wording.
///
/// `None` covers what this service does not reword — an authentication refusal is not an
/// input-constraint failure, and a refusal holding only constraint classes it has no
/// recorded wording for keeps the framework's sentence, value and all.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    if let Some(stated) = payments_refusal(violations) {
        return Some(stated);
    }
    // A member whose absence this service reports as a missing FIELD is stated that way
    // whatever else the same request broke: the field was not carried at all, so there is
    // nothing of it to judge against a constraint. The identity surface's own two sentences
    // are asked next, for the same reason.
    if let Some(stated) = missing_field_refusal(violations) {
        return Some(stated);
    }
    if let Some(stated) = identity_absent_member_refusal(violations) {
        return Some(stated);
    }
    if let Some(stated) = identity_empty_parameter_refusal(violations) {
        return Some(stated);
    }
    if !violations.iter().any(withholds_value) {
        return None;
    }
    let stated: Vec<Violation> = violations.iter().map(as_this_service_states_it).collect();
    // A constraint broken by a collection's ELEMENTS is stated at the collection member with
    // the element shape's whole declared set nested inside it
    // ([`crate::service::element_constraint_sets`]); every other clause keeps the member path
    // the walk reported and drops its value half for the classes above. The two rules compose:
    // a grouped clause states no value either way.
    validation_message::aws_validation_refusal_over_collections_stating_quoting_withholding_violations(
        &Refusal::Invalid(stated),
        unanchored,
        |_| None,
        withholds_value,
        crate::service::element_constraint_sets::element_set,
        |_| None,
    )
}

/// The same refusal the boundary states, over violations a HANDLER collected rather than
/// ones the framework's walk reported.
///
/// For the constraints that walk cannot report — a map KEY, and a leaf inside a map
/// entry's value — which a handler therefore applies itself against the model's own
/// constraints. The clauses, the envelope and the two renderings above are the shared
/// ones, so a constraint a handler enforces is worded exactly as the same constraint
/// reported one level up. Empty only for no violation at all.
///
/// Bounded by the same ceiling the framework's own walk collects under, so the number of
/// clauses one message carries is a constant of the tree rather than something a request
/// chooses.
pub(crate) fn stated_envelope(violations: &[Violation]) -> String {
    let bounded: Vec<Violation> = violations
        .iter()
        .take(service_common::validation::MAX_VIOLATIONS)
        .cloned()
        .collect();
    refused(&Refusal::Invalid(bounded.clone()))
        .map(|stated| stated.message)
        .or_else(|| {
            let clauses: Vec<String> = bounded
                .iter()
                .map(|violation| violation.message())
                .collect();
            validation_message::envelope_over(&clauses)
        })
        .unwrap_or_default()
}

/// The refusal of a member whose value is outside the `@length` bound its OWN member schema
/// declares, where that bound is NARROWER than the one the member's target shape carries.
///
/// The framework's validating walk checks the TARGET shape's bound
/// (`vendor/smithy-macros`'s codegen captures a member's `@length` only where the target
/// declares none), so a value inside the shape's bound and outside the member's reaches the
/// handler, which applies the member's own bound and words the refusal here. The envelope
/// and the clause are the shared ones, so the sentence is the framework's
/// ([`service_common::validation_message::valueless_clause`],
/// [`service_common::validation_message::envelope_over`]) rather than one spelled in a
/// handler.
///
/// The clause names the MEMBER PATH and the REQUIREMENT and no value, which is what this
/// service's recording of such a refusal states: the remedy is a value of the length the
/// member admits, and the request already knows what it sent.
pub(crate) fn member_length_minimum_refusal(member: &str, minimum: i64) -> String {
    let violation = Violation {
        path: member.to_owned(),
        kind: ViolationKind::MinLength(minimum),
        value: None,
        sensitive: false,
    };
    let clause =
        validation_message::valueless_clause(&violation).unwrap_or_else(|| violation.message());
    validation_message::envelope_over(&[clause]).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` at `path`, holding `value`.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: value.map(str::to_owned),
            sensitive: false,
        }
    }

    /// The choices this module makes, stated where a wire case cannot see them: a violated
    /// numeric bound, a broken `@length` bound, a `@pattern` miss and a value outside an enum
    /// withhold the value — the pattern unanchored and the value set in the enumerated order
    /// — and a violation of any other class keeps the framework's own clause.
    #[test]
    fn a_withheld_class_states_its_requirement_only_and_no_other_class_does() {
        let role: Vec<String> = ["ASSISTANT", "USER", "TOOL", "OTHER"]
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        // (case, the violation, the clause the message must carry)
        let rows = [
            (
                "a value above its range maximum",
                violation(
                    "sessionTimeoutSeconds",
                    ViolationKind::MaxValue("28800".to_owned()),
                    Some("28801"),
                ),
                "Value at 'sessionTimeoutSeconds' failed to satisfy constraint: Member must \
                 have value less than or equal to 28800"
                    .to_string(),
            ),
            (
                "a value below its range minimum",
                violation("viewPort.width", ViolationKind::MinValue("320".to_owned()), Some("319")),
                "Value at 'viewPort.width' failed to satisfy constraint: Member must have \
                 value greater than or equal to 320"
                    .to_string(),
            ),
            (
                "a value outside a whole-value pattern",
                violation(
                    "eventId",
                    ViolationKind::Pattern("^[0-9]+#[a-fA-F0-9]+$".to_owned()),
                    Some("not-an-event-id"),
                ),
                "Value at 'eventId' failed to satisfy constraint: Member must satisfy regular \
                 expression pattern: [0-9]+#[a-fA-F0-9]+"
                    .to_string(),
            ),
            (
                "a value outside an enum, listed as the front door enumerates it",
                violation(
                    "payload.1.member.conversational.role",
                    ViolationKind::EnumValue(role),
                    Some("NOT_A_VALID_ROLE"),
                ),
                format!(
                    "Value at 'payload.1.member.conversational.role' failed to satisfy \
                     constraint: Member must satisfy enum value set: [{}]",
                    validation_message::hashed_enum_order(&[
                        "ASSISTANT", "USER", "TOOL", "OTHER"
                    ])
                    .join(", ")
                ),
            ),
            (
                "a member below its length minimum",
                violation("workloadName", ViolationKind::MinLength(3), Some("ab")),
                "Value at 'workloadName' failed to satisfy constraint: Member must have \
                 length greater than or equal to 3"
                    .to_string(),
            ),
            (
                "a member past its length maximum",
                violation("name", ViolationKind::MaxLength(100), Some("n")),
                "Value at 'name' failed to satisfy constraint: Member must have length \
                 less than or equal to 100"
                    .to_string(),
            ),
            (
                "a repeated element, another class",
                violation("registryIds", ViolationKind::UniqueItems, Some("2 items")),
                "Value '2 items' at 'registryIds' failed to satisfy constraint: Member must \
                 have unique values"
                    .to_string(),
            ),
            (
                "a required member the request did not carry",
                violation("sessionId", ViolationKind::MissingRequiredMember, None),
                "Value at 'sessionId' failed to satisfy constraint: Member must not be null"
                    .to_string(),
            ),
        ];
        for (case, offence, clause) in rows {
            let expected = format!("1 validation error detected: {clause}");
            let stated = match refused(&Refusal::Invalid(vec![offence.clone()])) {
                Some(stated) => stated.message,
                // A class this service does not reword keeps the framework's own
                // sentence, which is what the row then states.
                None => format!("1 validation error detected: {}", offence.message()),
            };
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a member whose absence this service reports as a missing FIELD is stated as
    /// that field and nothing else, while every other absent `@required` member keeps the
    /// envelope clause naming the member and the requirement.
    #[test]
    fn an_absent_field_member_is_stated_as_the_field_it_is() {
        // (case, the member path the walk reported absent, the whole message it earns)
        let rows: [(&str, &str, String); 4] = [
            (
                "the search criteria of a record retrieval",
                "searchCriteria",
                "Missing required field: searchCriteria".to_string(),
            ),
            (
                "a member of that name nested under another member",
                "payload.1.member.searchCriteria",
                "1 validation error detected: Value at 'payload.1.member.searchCriteria' failed \
                 to satisfy constraint: Member must not be null"
                    .to_string(),
            ),
            (
                "a session read that carries no session",
                "sessionId",
                "1 validation error detected: Value at 'sessionId' failed to satisfy constraint: \
                 Member must not be null"
                    .to_string(),
            ),
            (
                "a memory container nothing named",
                "memoryId",
                "1 validation error detected: Value at 'memoryId' failed to satisfy constraint: \
                 Member must not be null"
                    .to_string(),
            ),
        ];
        for (case, member, expected) in rows {
            let stated = refused(&Refusal::Invalid(vec![violation(
                member,
                ViolationKind::MissingRequiredMember,
                None,
            )]))
            .unwrap_or_else(|| panic!("case {case:?}: expected an absent member to be reworded"));
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            assert_eq!(
                stated.code, VALIDATION_EXCEPTION,
                "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
                stated.code
            );
        }

        // A member of the list that WAS carried, and broke a constraint of its own, is a
        // different refusal: the field is there, so the clause judges its value — in the
        // shared envelope, which states the member and the requirement and no value.
        let carried = refused(&Refusal::Invalid(vec![violation(
            "searchCriteria.searchQuery",
            ViolationKind::MaxLength(1024),
            Some("a query"),
        )]))
        .unwrap_or_else(|| {
            panic!("case \"a carried member breaking its own bound\": expected the envelope")
        });
        let expected = "1 validation error detected: Value at 'searchCriteria.searchQuery' failed \
                        to satisfy constraint: Member must have length less than or equal to 1024";
        assert_eq!(
            carried.message, expected,
            "case \"a carried member breaking its own bound\": expected {expected:?}, got {:?}",
            carried.message
        );
    }

    /// Nothing but a constraint refusal of one of the withheld classes is reworded.
    #[test]
    fn nothing_but_a_withheld_class_refusal_is_reworded() {
        for (case, refusal) in [
            ("an unauthenticated caller", Refusal::Unauthenticated),
            ("no violations at all", Refusal::Invalid(Vec::new())),
            (
                "a repeated element of a list",
                Refusal::Invalid(vec![violation(
                    "registryIds",
                    ViolationKind::UniqueItems,
                    Some("2 items"),
                )]),
            ),
        ] {
            let stated = refused(&refusal);
            assert!(
                stated.is_none(),
                "case {case:?}: expected the framework's own wording, got {stated:?}"
            );
        }
    }

    /// The enumerated order lists exactly the values the model declares, each once: a
    /// statement advertising a value the member would refuse, or missing one it accepts,
    /// would be worse than the declaration order it replaces. Over three of this service's
    /// enumerated types, including one whose declaration the model writes in no sorted order
    /// at all.
    #[test]
    fn every_enumerated_order_lists_the_declared_values() {
        for declared in [
            crate::ops::types::ROLE_VALUES,
            crate::ops::types::RECOMMENDATION_STATUS_VALUES,
            crate::ops::types::BROWSER_SESSION_STATUS_VALUES,
        ] {
            let stated = validation_message::hashed_enum_order(declared);
            for value in &stated {
                assert!(
                    declared.contains(value),
                    "stated value {value:?} is not one the model declares ({declared:?})"
                );
            }
            let unique: std::collections::BTreeSet<&&str> = stated.iter().collect();
            assert_eq!(
                unique.len(),
                stated.len(),
                "a stated set lists no value twice, got {stated:?}"
            );
            assert_eq!(
                unique.len(),
                declared.len(),
                "a stated set lists every declared value, got {stated:?} for {declared:?}"
            );
        }
    }

    /// The PAYMENTS surface states its own sentence for the member that addresses the
    /// payment manager, whichever requirement of that member the request broke, and no other
    /// member of this service earns that sentence.
    #[test]
    fn the_payments_surface_states_its_own_sentence_for_its_manager_member() {
        let arn_pattern = "^arn:(aws|aws-[a-z0-9-]+):bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:\
                           payment-manager/[a-z0-9]*$";
        // (case, the violation, the whole message it must be refused with)
        let rows = [
            (
                "the member the request did not carry",
                violation(
                    PAYMENT_MANAGER_MEMBER,
                    ViolationKind::MissingRequiredMember,
                    None,
                ),
                "paymentManagerArn is missing or does not match the required pattern".to_string(),
            ),
            (
                "a value outside the manager ARN pattern",
                violation(
                    PAYMENT_MANAGER_MEMBER,
                    ViolationKind::Pattern(arn_pattern.to_owned()),
                    Some("not-an-arn"),
                ),
                "paymentManagerArn is missing or does not match the required pattern".to_string(),
            ),
            (
                "a value below the member's length minimum",
                violation(
                    PAYMENT_MANAGER_MEMBER,
                    ViolationKind::MinLength(66),
                    Some("arn:aws:bedrock-agentcore:"),
                ),
                "paymentManagerArn is missing or does not match the required pattern".to_string(),
            ),
        ];
        for (case, offence, expected) in rows {
            let stated = refused(&Refusal::Invalid(vec![offence]))
                .unwrap_or_else(|| panic!("case {case:?}: expected the payments sentence"));
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            assert_eq!(
                stated.code, VALIDATION_EXCEPTION,
                "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
                stated.code
            );
        }

        // Another member outside the same class of pattern keeps the envelope.
        let elsewhere = refused(&Refusal::Invalid(vec![violation(
            "nextToken",
            ViolationKind::Pattern("^\\S*$".to_owned()),
            Some("a token"),
        )]))
        .expect("a pattern refusal is reworded");
        assert!(
            elsewhere.message.starts_with("1 validation error detected: "),
            "case \"another member\": expected the envelope, got {:?}",
            elsewhere.message
        );
    }

    /// The same surface states its own sentence for a parameter carrying more characters than
    /// it admits, naming the HEADER the request carries it in and the bound it broke — and a
    /// member of the same NAME refused against another operation's bound is not that
    /// parameter, so it is stated in the shared envelope, naming the member and the bound and
    /// no value.
    #[test]
    fn the_payments_surface_names_the_header_a_long_value_arrived_in() {
        // (case, the member path, the bound it broke, the whole message it must be refused
        // with)
        let rows = [
            (
                "the payments user id, carried in its own header",
                "userId",
                120,
                Some("X-Amzn-Bedrock-AgentCore-Payments-User-Id must not exceed 120 characters."),
            ),
            (
                "the payments agent name, carried in its own header",
                "agentName",
                256,
                Some(
                    "X-Amzn-Bedrock-AgentCore-Payments-Agent-Name must not exceed 256 \
                     characters.",
                ),
            ),
            (
                "a user id of another operation, refused against another bound",
                "userId",
                128,
                None,
            ),
            (
                // The same NAME and the same bound, one member deep: the parameter is the
                // surface's own top-level member, and a member of that name inside another
                // member's value is a different parameter.
                "a member of the same name nested under another member",
                "payload.1.member.userId",
                120,
                None,
            ),
            (
                // The other parameter's name against the bound that is not its own.
                "the agent name refused against the user id's bound",
                "agentName",
                120,
                None,
            ),
        ];
        for (case, member, max, expected) in rows {
            let offence = violation(
                member,
                ViolationKind::MaxLength(max),
                Some(&"u".repeat(usize::try_from(max).unwrap_or(0) + 1)),
            );
            let stated = refused(&Refusal::Invalid(vec![offence.clone()]));
            match expected {
                Some(sentence) => {
                    let stated =
                        stated.unwrap_or_else(|| panic!("case {case:?}: expected a sentence"));
                    assert_eq!(
                        stated.message, sentence,
                        "case {case:?}: expected {sentence:?}, got {:?}",
                        stated.message
                    );
                    assert_eq!(
                        stated.code, VALIDATION_EXCEPTION,
                        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
                        stated.code
                    );
                }
                None => {
                    let stated = stated.unwrap_or_else(|| {
                        panic!("case {case:?}: expected the shared envelope")
                    });
                    let expected = format!(
                        "1 validation error detected: Value at '{member}' failed to satisfy \
                         constraint: Member must have length less than or equal to {max}"
                    );
                    assert_eq!(
                        stated.message, expected,
                        "case {case:?}: expected {expected:?}, got {:?}",
                        stated.message
                    );
                }
            }
        }
    }

    /// The IDENTITY surface states its own sentence for a `@required` member the request did
    /// not carry: the member as the model spells it and the requirement in prose, with no
    /// envelope and no constraint clause around it — and a required member of another
    /// surface keeps the envelope, which is what tells the two apart.
    #[test]
    fn the_identity_surface_names_an_absent_required_member_in_its_own_sentence() {
        for member in IDENTITY_REQUIRED_MEMBERS {
            let stated = refused(&Refusal::Invalid(vec![violation(
                member,
                ViolationKind::MissingRequiredMember,
                None,
            )]))
            .unwrap_or_else(|| panic!("case {member:?}: expected the identity sentence"));
            let expected = format!("{member} must not be null");
            assert_eq!(
                stated.message, expected,
                "case {member:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            assert_eq!(
                stated.code, VALIDATION_EXCEPTION,
                "case {member:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
                stated.code
            );
        }

        // A member of another surface, and one of an identity member's own CONSTRAINTS,
        // both stay in the shared envelope: the sentence belongs to an absent member of that
        // one surface.
        for (case, offence, expected) in [
            (
                "another surface's absent required member",
                violation("sessionId", ViolationKind::MissingRequiredMember, None),
                "1 validation error detected: Value at 'sessionId' failed to satisfy \
                 constraint: Member must not be null"
                    .to_string(),
            ),
            (
                "an identity member that was carried and broke its bound",
                violation("workloadName", ViolationKind::MinLength(3), Some("ab")),
                "1 validation error detected: Value at 'workloadName' failed to satisfy \
                 constraint: Member must have length greater than or equal to 3"
                    .to_string(),
            ),
            (
                "an identity member's name one level deep, another member",
                violation(
                    "payload.1.member.userId",
                    ViolationKind::MissingRequiredMember,
                    None,
                ),
                "1 validation error detected: Value at 'payload.1.member.userId' failed to \
                 satisfy constraint: Member must not be null"
                    .to_string(),
            ),
        ] {
            let stated = refused(&Refusal::Invalid(vec![offence]))
                .unwrap_or_else(|| panic!("case {case:?}: expected the shared envelope"));
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// A parameter of the identity surface the request carried EMPTY is reported as a
    /// parameter that was not provided, by the name that surface states it under — and a
    /// member not in that table, or the same member refused against another constraint,
    /// keeps the envelope.
    #[test]
    fn the_identity_surface_reports_an_empty_parameter_as_one_that_was_not_provided() {
        for parameter in EMPTY_IS_NOT_PROVIDED {
            let stated = refused(&Refusal::Invalid(vec![
                violation(parameter.member, ViolationKind::MinLength(1), Some("")),
                // The same empty value breaks the member's `@pattern` too, and the
                // sentence is still the one about the parameter.
                violation(
                    parameter.member,
                    ViolationKind::Pattern("^[A-Za-z0-9]+$".to_owned()),
                    Some(""),
                ),
            ]))
            .unwrap_or_else(|| panic!("case {:?}: expected the sentence", parameter.member));
            let expected = format!("Missing required {} parameter", parameter.stated);
            assert_eq!(
                stated.message, expected,
                "case {:?}: expected {expected:?}, got {:?}",
                parameter.member, stated.message
            );
            assert_eq!(
                stated.code, VALIDATION_EXCEPTION,
                "case {:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
                parameter.member, stated.code
            );
        }

        // Another member refused against the same bound, and the listed parameter refused
        // against another one, both keep the shared envelope.
        for (case, offence, expected) in [
            (
                "another member the request left empty",
                violation("nextToken", ViolationKind::MinLength(1), Some("")),
                "1 validation error detected: Value at 'nextToken' failed to satisfy \
                 constraint: Member must have length greater than or equal to 1"
                    .to_string(),
            ),
            (
                "the listed parameter past its length maximum",
                violation("userToken", ViolationKind::MaxLength(131_072), Some("a")),
                "1 validation error detected: Value at 'userToken' failed to satisfy \
                 constraint: Member must have length less than or equal to 131072"
                    .to_string(),
            ),
        ] {
            let stated = refused(&Refusal::Invalid(vec![offence]))
                .unwrap_or_else(|| panic!("case {case:?}: expected the shared envelope"));
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// A `@length` bound broken by a COLLECTION states the member and the requirement and no
    /// value: the walk's own `<n> items` / `<n> entries` summary is not something any caller
    /// sent, and a list or a map has no scalar rendering to quote.
    #[test]
    fn a_collection_length_refusal_states_no_value() {
        // (case, the summary the walk stores for the collection, the bound it broke)
        let rows = [
            (
                "a list past its maximum",
                "registryIds",
                "2 items",
                ViolationKind::MaxLength(1),
                "Member must have length less than or equal to 1",
            ),
            (
                "a list below its minimum",
                "registryIds",
                "0 items",
                ViolationKind::MinLength(1),
                "Member must have length greater than or equal to 1",
            ),
            (
                "a map past its maximum",
                "metadata",
                "9 entries",
                ViolationKind::MaxLength(8),
                "Member must have length less than or equal to 8",
            ),
        ];
        for (case, member, summary, kind, requirement) in rows {
            let stated = refused(&Refusal::Invalid(vec![violation(
                member,
                kind,
                Some(summary),
            )]))
            .unwrap_or_else(|| panic!("case {case:?}: expected a restated refusal"));
            let expected = format!(
                "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
                 {requirement}"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// The handler path words a violation exactly as the boundary path does, whichever
    /// class it carries, and says nothing for no violation at all.
    #[test]
    fn the_handler_path_and_the_boundary_path_agree() {
        for (case, offence) in [
            (
                "a withheld class",
                violation(
                    "metadata.channel.member.stringValue",
                    ViolationKind::Pattern("^[a-z]*$".to_owned()),
                    Some("web#chat"),
                ),
            ),
            (
                "a broken length bound, withheld as well",
                violation(
                    "metadata.channel.member.stringValue",
                    ViolationKind::MaxLength(256),
                    Some("web"),
                ),
            ),
            (
                "a class that keeps the framework's wording",
                violation(
                    "metadata.channel.member.stringValue",
                    ViolationKind::UniqueItems,
                    Some("2 items"),
                ),
            ),
        ] {
            let expected = match refused(&Refusal::Invalid(vec![offence.clone()])) {
                Some(stated) => stated.message,
                None => format!("1 validation error detected: {}", offence.message()),
            };
            let stated = stated_envelope(std::slice::from_ref(&offence));
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
        assert_eq!(
            stated_envelope(&[]),
            String::new(),
            "no violation is no sentence"
        );
    }

    /// The code travels with the message: a reworded refusal stays the 400
    /// `ValidationException` a client branches on.
    #[test]
    fn a_reworded_refusal_keeps_the_modelled_code() {
        let stated = refused(&Refusal::Invalid(vec![violation(
            "eventId",
            ViolationKind::Pattern("^[0-9]+$".to_owned()),
            Some("nope"),
        )]))
        .expect("a pattern refusal is reworded");
        assert_eq!(
            stated.code, "ValidationException",
            "expected the modelled code, got {:?}",
            stated.code
        );
    }
}
