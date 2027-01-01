// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-billing-awsbilling` service: how it claims requests and how it words the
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

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use service_common::validation_message::hashed_enum_order;
use smithy_server_runtime::{
    http, BoxFuture, DeserializableStruct, ErasedOperation, Operation, OperationContext,
    PreDispatchProtocol, Refusal, Refused, ServerHttpProtocol, Service, Violation, ViolationKind,
};
use std::borrow::Cow;
use std::sync::Arc;

use crate::ops::types::{ValidationException, ValidationExceptionField};

/// Which member a constraint broken by one ELEMENT of a collection is stated at,
/// and what that clause's requirement reads as.
mod element_constraint_sets;

/// Every `@required` member a request leaves unstated, which the codec's reader
/// reports one at a time.
mod absent_members;

/// The error code this service answers an input-constraint violation with: the
/// modeled `ValidationException` (`@httpError 400`), which every operation of
/// this service declares. Restated here because `override_refusal` replaces the
/// code and the message together.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The status the modeled `ValidationException` carries (`@httpError 400`).
const VALIDATION_STATUS: u16 = 400;

/// The content-type the model's protocol fixes: what the request-validation
/// layer in front of every operation announces, and what the tagging plane
/// announces on a refusal (see [`TAGGING_PLANE`]).
const MODELED_CONTENT_TYPE: &str = "application/x-amz-json-1.0";

/// The lowest status a REFUSAL carries: every modeled error of this service is
/// a client error (400 and up) or a server one, and every success is below it.
const FIRST_REFUSAL_STATUS: u16 = VALIDATION_STATUS;

/// How a request REFUSED before the operation ran is rendered: the JSON
/// envelope, at the protocol version the model declares.
///
/// A refusal is answered by the request-validation layer in front of the
/// operation rather than by the endpoint that serves it, and the recorded wire
/// shows the two announcing different versions: a refusal keeps
/// `application/x-amz-json-1.0`, while a request this service SERVED is
/// answered in the codec [`Service::override_protocol`] selects.
const PRE_DISPATCH: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: MODELED_CONTENT_TYPE,
    errortype_header: false,
};

/// What the envelope opens with when ONE member of the request was refused.
const ONE_VIOLATION: &str = "1 validation error detected: ";

/// The operations of this service's TAGGING plane, whose refusals announce the
/// version the model declares rather than the one
/// [`Service::override_protocol`] selects.
///
/// The recorded wire of this service is served by two components announcing
/// different awsJson versions: the request-validation and tagging front door,
/// which answers `application/x-amz-json-1.0` (it is also the component that
/// names its error shapes in its own `…common.exceptions` namespace), and the
/// billing endpoint behind it, which answers `application/x-amz-json-1.1` on a
/// request it serves AND on the modeled errors it decides itself — the
/// not-found of an addressed contract, say. So which version an answer
/// announces follows which component answered, and for these three operations
/// every refusal is the front door's. Both versions carry one codec, so the
/// body bytes are identical either way and the announced version is all this
/// changes.
const TAGGING_PLANE: &[&str] = &["ListTagsForResource", "TagResource", "UntagResource"];

/// The status the modeled `ResourceNotFoundException` carries (`@httpError`
/// 404) — the one the billing endpoint answers an ARN it cannot resolve with.
///
/// The tagging plane has exactly ONE refusal that carries it: the ARN naming no
/// stored resource, taken by [`crate::state::TaggingRefusal::Absent`] and lifted
/// by each of the three operations into the `ResourceNotFoundException` its own
/// model declares. Every other refusal of the plane is decided as a 400 or a 403
/// before or after that one, which is what lets the status be restated from the
/// answer: `tests/all/unstated_required_members.rs` drives every refusal class
/// of all three operations and pins that the plane answers no other 404.
const NOT_FOUND_STATUS: u16 = 404;

/// Announce the model's protocol version on a refusal the front door answers,
/// and state that component's own status for the one refusal it carries from
/// the endpoint behind it: see [`TAGGING_PLANE`] for which operations those are.
///
/// The front door words every refusal of the tagging plane itself, out of its
/// own `…common.exceptions` namespace, and the recorded wire shows it answering
/// an ARN that resolves to nothing as HTTP 400 while carrying the endpoint's own
/// `ResourceNotFoundException` body — the status an awsJson client error whose
/// error shape binds none takes. So the plane's not-found ([`NOT_FOUND_STATUS`],
/// whose one source that comment names) is answered at the front door's status
/// rather than at the 404 the billing endpoint's own shape binds; every other
/// refusal of the plane already carries the status its own shape declares (the
/// 403 of the account boundary, the 400 of a member outside a modelled
/// constraint) and is untouched.
fn announced_by_the_answering_component(operation: &str, mut response: RtResponse) -> RtResponse {
    if response.status().as_u16() < FIRST_REFUSAL_STATUS || !TAGGING_PLANE.contains(&operation) {
        return response;
    }
    response
        .headers_mut()
        .insert("content-type", MODELED_CONTENT_TYPE);
    if response.status().as_u16() == NOT_FOUND_STATUS {
        // The status the component that fronts this plane answers a client
        // refusal with: the modeled `ValidationException`'s, which every
        // protocol of the awsJson family gives a client error whose error shape
        // binds none. A modelled constant, so the conversion cannot fail and a
        // future edit that made it fail says so rather than quietly leaving the
        // endpoint's own status in place.
        *response.status_mut() =
            ::aws_smithy_runtime_api::http::StatusCode::try_from(VALIDATION_STATUS)
                .expect("the modeled ValidationException status is an HTTP status");
    }
    response
}

/// One violation as THIS service states it: the member a clause names, the
/// requirement that member had to satisfy, and whether the member was absent
/// from the request altogether.
///
/// A violation the framework reports at one scalar ELEMENT of a collection is
/// restated at the collection member with the element shape's whole constraint
/// set ([`element_constraint_sets::stated_element_set`]), so the clause in the
/// message and the `fieldList` entry beside it are both built from this rather
/// than from the violation: the two cannot then name different members or state
/// different requirements for one violation.
struct Stated {
    /// The member the clause names — a request member path, never a position
    /// inside a collection.
    name: String,
    /// What that member had to satisfy.
    requirement: String,
    /// The member was absent from the request, so there is no submitted value
    /// for the clause to stand in for.
    absent: bool,
    /// The value that was rejected, for a clause an operation words WITH it
    /// ([`pattern_violation`]); `None` for every violation the boundary walk
    /// reports, whose clause names the member and the constraint alone.
    value: Option<String>,
}

impl Stated {
    /// The clause the message envelope carries: the member path, the violated
    /// constraint, and the value that was rejected only for a clause a HANDLER
    /// words with it.
    ///
    /// An absent member has no submitted value at all, so it is reported as the
    /// null it was: that is a fact of the request's shape, not a rendering of a
    /// value the caller sent. Every violation the boundary walk reports names
    /// the member only — several of this service's constrained members are
    /// `@sensitive` (`BillingViewName`, `BillingViewDescription`), and none of
    /// them belongs in a 400 body; a clause an operation words for a member of
    /// its own states the value where that operation's own refusal reads that
    /// way (see [`pattern_violation`]).
    fn clause(&self) -> String {
        let subject = match (self.absent, &self.value) {
            (true, _) => Cow::Borrowed("Value null"),
            (false, Some(value)) => Cow::Owned(format!("Value '{value}'")),
            (false, None) => Cow::Borrowed("Value"),
        };
        format!(
            "{subject} at '{}' failed to satisfy constraint: {}",
            self.name, self.requirement
        )
    }

    /// The `ValidationException$fieldList` entry: the member that was rejected,
    /// and why.
    ///
    /// The entry's `message` states the value's PLACE rather than the value —
    /// this service's `fieldList` echoes no submitted input, so the place
    /// carries [`crate::state::REDACTED_VALUE`] — and the member it belongs to
    /// is the entry's own `name`, which is why the sentence does not repeat the
    /// member path the way the envelope's clause does.
    fn field(&self) -> ValidationExceptionField {
        let subject = match self.absent {
            // An absent member has no submitted value to stand in for.
            true => "null",
            false => crate::state::REDACTED_VALUE,
        };
        ValidationExceptionField {
            name: self.name.clone(),
            message: format!(
                "Value {subject} failed to satisfy constraint: {}",
                self.requirement
            ),
        }
    }
}

/// Every violation of `violations` as this service states it, or `None` for a
/// violation class it has no wording for — which lets the callers below decline
/// the whole refusal and keep the framework's wording rather than invent a
/// sentence for it ([`ViolationKind`] is `#[non_exhaustive]`, so a class can be
/// added upstream).
///
/// A violation the walk reported at one scalar ELEMENT of a collection is
/// restated at the collection member, and two statements that come out naming
/// one member and stating one requirement are kept ONCE: an element breaking two
/// of its shape's constraints, and two offending elements of one collection, are
/// one validation error about one member the model declares.
fn stated_violations(violations: &[Violation]) -> Option<Vec<Stated>> {
    let mut stated: Vec<Stated> = Vec::new();
    for violation in violations {
        // Asked of every violation, grouped or not: a class this service has no
        // wording for declines the whole refusal, and an element's grouped
        // clause must not state a declared set in place of a requirement this
        // service could not word.
        let own = constraint_requirement(violation)?;
        let entry = match element_constraint_sets::stated_element_set(&violation.path) {
            // A violation reported at one ELEMENT of a collection is stated at
            // the collection member, whose value is the collection rather than
            // the element the walk rejected, so no element's value is quoted.
            Some((name, requirement)) => Stated {
                name,
                requirement,
                absent: false,
                value: None,
            },
            None => Stated {
                name: violation.path.clone(),
                requirement: own,
                absent: matches!(violation.kind, ViolationKind::MissingRequiredMember),
                value: None,
            },
        };
        if !stated
            .iter()
            .any(|held| held.name == entry.name && held.requirement == entry.requirement)
        {
            stated.push(entry);
        }
    }
    (!stated.is_empty()).then_some(stated)
}

/// An enumerated type's admissible values in the order this service lists them,
/// which is the order the table holding them is walked rather than the order the
/// model declares them in ([`hashed_enum_order`]).
///
/// Applied once per clause, wherever a refusal carries a value set — the
/// requirement a reported member earns ([`constraint_requirement`]) and the sets
/// nested inside a collection's grouped clause
/// ([`element_constraint_sets`]) — so one enumerated type is listed alike
/// whichever clause carries it.
fn stated_enum_values(declared: &[String]) -> Vec<String> {
    hashed_enum_order(declared)
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// The requirement one violation states — the half of a clause that describes
/// the rule, with nothing of the member or the value in it.
///
/// Reached through [`stated_violations`] alone, so the message envelope and the
/// `ValidationExceptionField` entry beside it cannot describe one violation two
/// ways in one response.
fn constraint_requirement(violation: &Violation) -> Option<String> {
    let requirement = match &violation.kind {
        ViolationKind::MissingRequiredMember => "Member must not be null".to_string(),
        ViolationKind::MinLength(min) => {
            format!("Member must have length greater than or equal to {min}")
        }
        ViolationKind::MaxLength(max) => {
            format!("Member must have length less than or equal to {max}")
        }
        ViolationKind::MinValue(min) => {
            format!("Member must have value greater than or equal to {min}")
        }
        ViolationKind::MaxValue(max) => {
            format!("Member must have value less than or equal to {max}")
        }
        // The requirement reported is the expression itself, without the `^` /
        // `$` the model spells it with: the service states the pattern a value
        // must satisfy, not the anchoring the model uses to make the match
        // total, so a client that re-validates locally with the pattern it read
        // out of the message uses the one AWS documents.
        ViolationKind::Pattern(pattern) => pattern_requirement(pattern),
        ViolationKind::EnumValue(allowed) => {
            format!(
                "Member must satisfy enum value set: [{}]",
                stated_enum_values(allowed).join(", ")
            )
        }
        ViolationKind::UniqueItems => "Member must have unique values".to_string(),
        _ => return None,
    };
    Some(requirement)
}

/// A `@pattern` expression without the anchors a model may spell it with. A `$`
/// escaped by a backslash is a literal dollar sign inside the expression, not
/// the end anchor, so it stays.
fn unanchored(pattern: &str) -> &str {
    let body = pattern.strip_prefix('^').unwrap_or(pattern);
    match body.strip_suffix('$') {
        Some(trimmed) => {
            let backslashes = trimmed.len() - trimmed.trim_end_matches('\\').len();
            if backslashes % 2 == 0 {
                trimmed
            } else {
                body
            }
        }
        None => body,
    }
}

/// What a clause states for a member held to a modelled `@pattern`, as the
/// request-validation front door quotes it: the model's own expression, without
/// the anchors the model binds it with.
///
/// One place, so an expression the FRONT DOOR quotes reads alike whichever
/// member and whichever operation it refused.
fn pattern_requirement(pattern: &str) -> String {
    format!(
        "Member must satisfy regular expression pattern: {}",
        stated_pattern(unanchored(pattern))
    )
}

/// What a clause states for the same constraint when the ENDPOINT words it for a
/// member of its own ([`pattern_violations`]): the expression that endpoint
/// PUBLISHES for the member, where the recorded wire shows it differing from the
/// model's text, and otherwise the model's own.
///
/// The two components that answer this service's refusals quote an expression
/// differently, and the recorded wire shows both: the front door in front of an
/// operation quotes the expression the model declares, while the endpoint
/// behind it states the one it enforces, in the dialect it publishes. A client
/// re-validating locally reads whichever clause it was given, so each is quoted
/// as its own component states it.
fn published_pattern_requirement(pattern: &str) -> String {
    let published = match PUBLISHED_EXPRESSIONS
        .iter()
        .find(|(declared, _)| *declared == pattern)
    {
        Some((_, published)) => Cow::Borrowed(*published),
        None => stated_pattern(unanchored(pattern)),
    };
    format!("Member must satisfy regular expression pattern: {published}")
}

/// The expressions the endpoint publishes in a spelling of its own, each beside
/// the text the model snapshot declares it with.
///
/// `com.amazonaws.billing#CurrencyAmount` — the decimal every monetary member of
/// this service is modelled with (`Amount$currencyAmount`) — is the one such
/// member: the recorded refusal of a distributed amount states the decimal form
/// in the escape dialect (`\d`, `\.`), states the sign it admits, and makes the
/// fraction the optional part it is, where the model snapshot spells the same
/// rule as `^[0-9]+(.[0-9]+)$`. A member whose published expression is the
/// model's own text is not listed; it is quoted from the model.
const PUBLISHED_EXPRESSIONS: &[(&str, &str)] = &[("^[0-9]+(.[0-9]+)$", r"-?\d+(\.\d+)?")];

/// An expression as a clause QUOTES it: as the model SPELLS it, which for an
/// expression carrying a character a source string cannot hold literally is the
/// escape sequence the model writes it with.
///
/// A model declares an expression as source TEXT, and a control character inside
/// one travels there as an escape (`\n`, `\t`) rather than as the character
/// itself. A clause states that spelling: a raw newline or tab interpolated into
/// a message would break the sentence into lines a client cannot read back as one
/// expression, and the escapes are what the published expression looks like. An
/// expression needing none is quoted exactly as the model declares it, so the
/// expressions this service's other members carry — whose backslashes are regex
/// escapes of their own — are untouched.
fn stated_pattern(pattern: &str) -> Cow<'_, str> {
    if !pattern.contains(char::is_control) {
        return Cow::Borrowed(pattern);
    }
    let mut spelled = String::with_capacity(pattern.len());
    for character in pattern.chars() {
        match character {
            '\n' => spelled.push_str("\\n"),
            '\t' => spelled.push_str("\\t"),
            '\r' => spelled.push_str("\\r"),
            '"' => spelled.push_str("\\\""),
            '\\' => spelled.push_str("\\\\"),
            other => spelled.push(other),
        }
    }
    Cow::Owned(spelled)
}

/// The whole modeled `ValidationException` (HTTP 400) for a value outside the
/// `@pattern` its member declares, for an OPERATION that applies that expression
/// itself.
///
/// Smithy `@pattern` semantics are a FIND — the expression has to match
/// somewhere in the value — so the walk in front of an operation admits every
/// value for an expression that can match no characters at all, while this
/// service holds the member's value to the expression end to end. An operation
/// whose member carries such an expression applies it in its own handler and
/// refuses with this: the same envelope, clause and `fieldList` entry every
/// other constraint of this service is refused with, so one defect is never
/// reported in two dialects.
///
/// The clause STATES the value it rejected, which is what the refusals an
/// operation words for its own member read like: the member is not `@sensitive`,
/// and the character a caller has to change is in the value rather than in
/// anything else the clause names. The `fieldList` entry beside it keeps this
/// service's one form ([`Stated::field`]).
pub(crate) fn pattern_violation(member: &str, value: &str, pattern: &str) -> ValidationException {
    let stated = stated_pattern_refusal(member, value, pattern);
    ValidationException {
        // One member was refused, so the envelope counts one violation.
        message: format!("{ONE_VIOLATION}{}", stated.clause()),
        reason: crate::state::VALIDATION_REASON_FIELD.to_string(),
        field_list: Some(vec![stated.field()]),
    }
}

/// One member an operation held to its own expression, as this service states
/// it: the ONE place the two forms below build a clause from, so a refusal of
/// one member and a refusal of several cannot state one differently.
fn stated_pattern_refusal(member: &str, value: &str, pattern: &str) -> Stated {
    Stated {
        name: member.to_string(),
        requirement: published_pattern_requirement(pattern),
        absent: false,
        value: Some(value.to_string()),
    }
}

/// [`pattern_violation`] over every member of one submission an operation held
/// to its own expression — the member path, the value it rejected and the
/// expression that member is modelled with — so a submission that gets two of
/// them wrong is answered as the two validation errors it is, in one envelope.
///
/// `None` for a submission with nothing wrong, which is what an operation asks
/// of a request before it decides anything about the resources the request
/// names.
pub(crate) fn pattern_violations(
    refused: &[(String, String, &str)],
) -> Option<ValidationException> {
    let stated: Vec<Stated> = refused
        .iter()
        .map(|(member, value, pattern)| stated_pattern_refusal(member, value, pattern))
        .collect();
    Some(ValidationException {
        message: envelope(&stated)?,
        reason: crate::state::VALIDATION_REASON_FIELD.to_string(),
        field_list: Some(stated.iter().map(Stated::field).collect()),
    })
}

/// The `ValidationException` message for a refusal: the AWS envelope
/// (`N validation error(s) detected: `) over one clause per STATED violation —
/// so the count it opens with is the number of members the request got wrong,
/// not the number of constraint predicates the walk happened to trip.
///
/// `None` declines the whole refusal — see [`stated_violations`].
fn constraint_envelope(violations: &[Violation]) -> Option<String> {
    envelope(&stated_violations(violations)?)
}

/// The AWS envelope over clauses already stated: `1 validation error detected: `
/// for one, `N validation errors detected: ` over `; `-joined clauses for more.
fn envelope(stated: &[Stated]) -> Option<String> {
    let clauses: Vec<String> = stated.iter().map(Stated::clause).collect();
    match clauses.len() {
        0 => None,
        1 => Some(format!("{ONE_VIOLATION}{}", clauses[0])),
        n => Some(format!(
            "{n} validation errors detected: {}",
            clauses.join("; ")
        )),
    }
}

/// The whole modeled `ValidationException` this service refuses `violations`
/// with: the message envelope, the `reason` the model requires, and one
/// `fieldList` entry per member the message states a clause for — the entry's
/// `name` being the very member that clause names.
///
/// `None` declines the refusal — see [`stated_violations`] — leaving the
/// framework's own rendering in place rather than answering a half-filled error.
pub(crate) fn constraint_exception(violations: &[Violation]) -> Option<ValidationException> {
    let stated = stated_violations(violations)?;
    let field_list: Vec<ValidationExceptionField> = stated.iter().map(Stated::field).collect();
    Some(ValidationException {
        message: envelope(&stated)?,
        // Every violation here is about a request MEMBER, which is what this
        // `ValidationExceptionReason` value names.
        reason: crate::state::VALIDATION_REASON_FIELD.to_string(),
        field_list: Some(field_list),
    })
}

/// The codec a request is READ in: the author's
/// [`Service::override_protocol`] when it returns one, else the model-derived
/// protocol — the same selection the framework's own dispatch makes, so a
/// refusal written here reads exactly the bytes the operation would have.
fn read_protocol(svc: &dyn Service) -> &dyn ServerHttpProtocol {
    svc.override_protocol()
        .unwrap_or_else(|| svc.definition().protocol())
}

/// The codec a request REFUSED before the operation ran is answered in: the
/// model-derived one, for the reason [`PRE_DISPATCH`] gives — the refusal comes
/// from the validation layer in front of the operation, not from the endpoint
/// behind it, and the recorded wire shows the two announcing different versions.
fn refusal_protocol(svc: &dyn Service) -> &dyn ServerHttpProtocol {
    svc.definition().protocol()
}

/// One rule about a request's own SHAPE, as the operation that enforces it
/// states it: the whole modeled `ValidationException` for an input the rule
/// refuses, or `None` for one it admits.
type ShapeRule<Input> = fn(&Input) -> Option<ValidationException>;

/// One operation, served with its modelled input constraints enforced by THIS
/// service rather than by the framework's pre-handler validator.
///
/// The framework refuses a request whose member falls outside a modelled
/// constraint before the handler runs, and renders that refusal as a code and a
/// message — the only two things [`Refused`] carries. This service's
/// `ValidationException` declares more than that: `reason` (which the model
/// makes `@required`) and a `fieldList` naming the member that was rejected, the
/// same members its handler-written refusals already fill. A client that
/// branches on `reason`, or that shows `fieldList[].name` to say WHICH member
/// was wrong, needs them on every refusal, not only on the ones a handler words.
///
/// So the wrapped operation is reached through here: the request is read and
/// checked against the operation's own modelled input schema first, and a
/// violation is answered as the complete modeled error ([`stated_violations`]
/// decides which member each violation is stated at and what it states). A
/// request that violates nothing is handed to the operation untouched, and a
/// failure this service has no wording for is left to the framework.
///
/// Two things about the READING of the request are settled here as well, so the
/// refusal states what the request actually left out: a member the body states
/// as `null` is a member it does not state, so it is read away before anything
/// judges it (`::service_common::stated_nulls`), and every member the shape
/// requires and the request does not state is collected before the refusal is
/// worded ([`absent_members`]) rather than only the first one the reader trips
/// over.
pub struct ConstraintRefusals<O: Operation> {
    inner: O,
    /// The rule about the request's own SHAPE that this operation enforces
    /// beyond the modelled constraints, or `None` for an operation that has
    /// none.
    ///
    /// Some of what a service decides about a request alone is not expressible
    /// as a modelled constraint the walk can reach — a list the model admits
    /// empty that the operation cannot act on, or a bound the model states at a
    /// member of a UNION, whose schema codegen emits without the constraints of
    /// the shape it targets. Such a rule is still a statement about the request
    /// and nothing else, so it is decided HERE, beside the modelled ones and
    /// ahead of every gate that asks something about the caller or the store,
    /// and answered in the same envelope: one refusal class, one rendering. The
    /// operation's handler applies the very same predicate where it can, so the
    /// rule holds for a caller that reaches the handler by any other path.
    shape_rule: Option<ShapeRule<O::Input>>,
}

impl<O: Operation> ConstraintRefusals<O> {
    /// Wrap `inner`, which stays the operation that answers every request this
    /// does not refuse.
    pub fn new(inner: O) -> Self {
        Self {
            inner,
            shape_rule: None,
        }
    }

    /// [`Self::new`], for an operation that enforces a rule about the request's
    /// own shape the model cannot state — see [`Self::shape_rule`].
    pub fn with_shape_rule(inner: O, shape_rule: ShapeRule<O::Input>) -> Self {
        Self {
            inner,
            shape_rule: Some(shape_rule),
        }
    }

    /// The input as `O` will see it, or the protocol-level failure that stopped
    /// it being read at all.
    fn read_input(
        protocol: &dyn ServerHttpProtocol,
        req: &RtRequest,
    ) -> Result<O::Input, ProtocolError> {
        let mut deserializer = protocol.deserialize_input(req, O::INPUT_SCHEMA)?;
        O::Input::deserialize(&mut *deserializer).map_err(ProtocolError::Serde)
    }

    /// This service's refusal of `req`, or `None` when the request violates no
    /// modelled constraint and no shape rule of this operation (or fails in a
    /// way this service has no wording for, which the framework renders
    /// instead).
    ///
    /// ASYNC because of the members a stopped read hides: see the walk below.
    async fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        let (violations, input) = match Self::read_input(read_protocol(svc), req) {
            Ok(input) => (
                aws_smithy_schema_server::validate(&input, O::INPUT_SCHEMA),
                Some(input),
            ),
            // A member the shape requires but the request omits is found while
            // READING the request, not while walking it; `refusal_of` is what
            // describes that structurally, and to a caller it is the same class
            // of refusal as a bad value. The read stops at the FIRST such
            // member, while one request leaving several unstated is one request
            // with several defects, so the members behind that one are asked of
            // the tree's own re-reading walk — which drives this operation's own
            // generated deserializer and is bounded in passes and in positions —
            // and the clauses are stated in the order this service states them
            // ([`absent_members`]). Any other read failure has no structured
            // form, so it is left to the framework.
            Err(error) => match smithy_server_runtime::refusal_of(&error) {
                Some(Refusal::Invalid(violations)) => {
                    (self.every_absence(svc, req, violations).await, None)
                }
                _ => return None,
            },
        };
        let exception = if violations.is_empty() {
            // Nothing the model states is broken, so what is left to ask of the
            // request alone is this operation's own shape rule.
            self.shape_rule?(input.as_ref()?)?
        } else {
            constraint_exception(&violations)?
        };
        refusal_protocol(svc)
            .serialize_error(
                &exception,
                &crate::ops::types::SCHEMA_VALIDATION_EXCEPTION,
                VALIDATION_EXCEPTION,
                VALIDATION_STATUS,
            )
            .ok()
    }

    /// `violations` with every member the request left unstated behind the one
    /// the read stopped at, stated as this service states them.
    ///
    /// Asked only where it could add anything, which is the shared walk's own
    /// guard ([`absent_members::worth_walking`]), so a request that broke some
    /// other rule is never read a second time.
    async fn every_absence(
        &self,
        svc: &dyn Service,
        req: &RtRequest,
        violations: Vec<Violation>,
    ) -> Vec<Violation> {
        if !absent_members::worth_walking(&violations) {
            return violations;
        }
        let unstated =
            ::service_common::unstated_members::unstated_members::<O>(read_protocol(svc), req)
                .await;
        absent_members::stated_in_path_order(violations, &unstated.omitted)
    }
}

impl<O: Operation> ErasedOperation for ConstraintRefusals<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // A member a body states as NULL is a member it does not state, and
            // the codec reads it the other way — a leaf reader takes the null
            // token for a value of the wrong type and fails the whole read, so
            // no member is built and no violation names one. The request is read
            // without those members, here and by the operation behind this, so a
            // member the model requires is refused for its ABSENCE and one it
            // does not require is simply unset, which is what a null states for
            // it (`::service_common::stated_nulls`).
            let unstated = ::service_common::stated_nulls::with_nulls_unstated(req);
            let req = unstated.as_ref().unwrap_or(req);
            match self.refusal(svc, req).await {
                Some(refused) => refused,
                None => announced_by_the_answering_component(
                    O::NAME,
                    smithy_server_runtime::run_operation_http(
                        &self.inner,
                        svc,
                        req,
                        ctx,
                        PRE_DISPATCH,
                    )
                    .await,
                ),
            }
        })
    }
}

/// One operation wired through [`ConstraintRefusals`] for the table
/// [`Service::override_operation`] consults: the operation's own wire name, so
/// the key cannot drift from the routing key the protocol resolves, and the
/// wrapped operation behind it.
///
/// The three-argument form adds that operation's own rule about the request's
/// shape — see [`ConstraintRefusals::shape_rule`].
macro_rules! constrained {
    ($engine:expr, $module:ident :: $operation:ident) => {
        (
            <crate::ops::$module::$operation<Eng> as Operation>::NAME,
            ::std::boxed::Box::new(ConstraintRefusals::new(
                crate::ops::$module::$operation::new(Arc::clone($engine)),
            )) as ::std::boxed::Box<dyn ErasedOperation>,
        )
    };
    ($engine:expr, $module:ident :: $operation:ident, $shape_rule:expr) => {
        (
            <crate::ops::$module::$operation<Eng> as Operation>::NAME,
            ::std::boxed::Box::new(ConstraintRefusals::with_shape_rule(
                crate::ops::$module::$operation::new(Arc::clone($engine)),
                $shape_rule,
            )) as ::std::boxed::Box<dyn ErasedOperation>,
        )
    };
}

/// The `com-amazonaws-billing-awsbilling` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The codec this service reads and answers in, built once here because
    /// [`Service::override_protocol`] hands back a borrow of `self`.
    protocol:
        aws_smithy_schema_server::HttpRpcServerProtocol<aws_smithy_schema_server::json::JsonCodec>,
    /// Every operation of this service, each served through
    /// [`ConstraintRefusals`] so a request member outside its modelled
    /// constraints is refused in the modeled `ValidationException` shape —
    /// `reason` and `fieldList` included — whichever operation it arrived at.
    /// Keyed by the operation's wire name; `override_operation` looks the
    /// request's routing key up here.
    constrained: Vec<(&'static str, Box<dyn ErasedOperation>)>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // The one engine every crate that mounts this service names, spelled once so the
        // operation list below reads as it did when this constructor was generic.
        type Eng = ::engine::InMemoryEngine;
        let constrained: Vec<(&'static str, Box<dyn ErasedOperation>)> = vec![
            constrained!(&engine, associate_contract::AssociateContract),
            constrained!(&engine, associate_source_views::AssociateSourceViews),
            constrained!(
                &engine,
                cancel_contractual_investment_attestation::CancelContractualInvestmentAttestation
            ),
            constrained!(&engine, create_billing_view::CreateBillingView),
            constrained!(
                &engine,
                create_contractual_investment_attestation::CreateContractualInvestmentAttestation,
                // `AttestationQuantities` is `@length(max: 50)` at a member of
                // the `AttestationValue` UNION, whose schema carries none of the
                // target shape's constraints, so the walk cannot state it.
                crate::ops::create_contractual_investment_attestation::shape_refusal
            ),
            constrained!(&engine, delete_billing_view::DeleteBillingView),
            constrained!(&engine, disassociate_contract::DisassociateContract),
            constrained!(&engine, disassociate_source_views::DisassociateSourceViews),
            constrained!(&engine, get_billing_preferences::GetBillingPreferences),
            constrained!(&engine, get_billing_view::GetBillingView),
            constrained!(&engine, get_contract_information::GetContractInformation),
            constrained!(&engine, get_credit_allocation_history::GetCreditAllocationHistory),
            constrained!(&engine, get_credits::GetCredits),
            constrained!(
                &engine,
                get_enterprise_support_charge_summary::GetEnterpriseSupportChargeSummary
            ),
            constrained!(
                &engine,
                get_enterprise_support_contract_details::GetEnterpriseSupportContractDetails
            ),
            constrained!(&engine, get_resource_policy::GetResourcePolicy),
            constrained!(&engine, list_billing_view_segments::ListBillingViewSegments),
            constrained!(&engine, list_billing_views::ListBillingViews),
            constrained!(
                &engine,
                list_business_support_account_charges::ListBusinessSupportAccountCharges
            ),
            constrained!(
                &engine,
                list_business_support_subscription_history::ListBusinessSupportSubscriptionHistory
            ),
            constrained!(&engine, list_contracts::ListContracts),
            constrained!(
                &engine,
                list_contractual_investment_attestations::ListContractualInvestmentAttestations
            ),
            constrained!(
                &engine,
                list_contractual_investment_summaries::ListContractualInvestmentSummaries
            ),
            constrained!(&engine, list_contractual_investments::ListContractualInvestments),
            constrained!(
                &engine,
                list_enterprise_support_linked_account_charges::ListEnterpriseSupportLinkedAccountCharges
            ),
            constrained!(
                &engine,
                list_source_views_for_billing_view::ListSourceViewsForBillingView
            ),
            constrained!(&engine, list_tags_for_resource::ListTagsForResource),
            constrained!(&engine, redeem_credits::RedeemCredits),
            constrained!(&engine, split_credit::SplitCredit),
            constrained!(&engine, tag_resource::TagResource),
            constrained!(&engine, transfer_credit::TransferCredit),
            constrained!(
                &engine,
                untag_resource::UntagResource,
                crate::ops::untag_resource::shape_refusal
            ),
            constrained!(&engine, update_billing_preferences::UpdateBillingPreferences),
            constrained!(&engine, update_billing_view::UpdateBillingView),
        ];
        Self {
            constrained,
            protocol: aws_smithy_schema_server::AwsJson11(),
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
        // Every operation of this service is served through
        // `ConstraintRefusals`, which refuses a request member outside its
        // modelled constraints in this service's own `ValidationException`
        // shape — `reason` (which the model makes `@required`) and `fieldList`
        // included — instead of the code-and-message-only refusal the framework
        // renders before a handler runs. The operation itself is unchanged: a
        // request that violates nothing reaches the same handler the generated
        // routing table would have run.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.constrained
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, operation)| operation.as_ref())
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // This service states a constraint violation WITHOUT the value that
        // violated it: the message names the member path and the constraint
        // only, so caller-supplied input — including the `@sensitive` members of
        // the billing-view operations — is never echoed back into a client's
        // logs. The code stays the modeled `ValidationException` (HTTP 400),
        // which is what the framework would have answered; only the wording
        // changes.
        //
        // An authentication refusal keeps the framework's wording: it is not an
        // input-constraint failure.
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: VALIDATION_EXCEPTION.to_string(),
                message: constraint_envelope(violations)?,
            }),
            _ => None,
        }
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

    fn override_protocol(&self) -> Option<&dyn ServerHttpProtocol> {
        // The model declares `awsJson1_0`, but the endpoint that serves this
        // service answers `application/x-amz-json-1.1` on a request it SERVED
        // and on the modeled errors it decides itself, and a client (or proxy)
        // that keys its JSON-RPC parsing off the response content-type reads the
        // version the response announces, not the model's. Both versions of the
        // awsJson family carry one codec — the body bytes are identical — so the
        // announced version is all this changes. The refusals the validation
        // layer renders, and every refusal of the tagging plane, keep the
        // version the model declares: see `PRE_DISPATCH` and `TAGGING_PLANE`.
        Some(&self.protocol)
    }
}
