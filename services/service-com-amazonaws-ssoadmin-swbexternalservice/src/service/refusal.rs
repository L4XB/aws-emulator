// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a request its modelled constraints refuse, and the body member
//! it reports the detail text of any failure in.
//!
//! Two facts about IAM Identity Center's wire behaviour live here, both of them about an
//! error body and neither recorded in a model.
//!
//! # 1. The member the detail text is in is `Message`
//!
//! Every error shape this service's model declares spells its detail member `Message`,
//! with no `@jsonName`
//! (`smithy_query(query="shape",shape="ValidationException,AccessDeniedException,ConflictException,InternalServerException,ResourceNotFoundException,ServiceQuotaExceededException,ThrottlingException",model_path="services/service-com-amazonaws-ssoadmin-swbexternalservice/smithy-model/com-amazonaws-ssoadmin-swbexternalservice.json")`),
//! and this is an `awsJson1_1` service, so a member's wire name IS its Smithy member name:
//! a modelled failure a handler returns renders as `{"__type":…,"Message":…}`. The error
//! bodies the FRAMEWORK renders rather than a handler — the boundary refusal raised for a
//! value outside a member's declared constraint, and the scaffold's 501 — are built from
//! synthetic shapes in the `smithy.framework` namespace that spell that member `message`,
//! so the one member an IAM Identity Center client reads the detail text out of is absent
//! from exactly the responses that have the most to say. [`with_detail_member`] renames
//! it, so the text is readable wherever it was produced; everything else about the
//! response — the status, the `__type`, every other member and header, and the whole
//! success path — is left exactly as the renderer wrote it.
//!
//! # 2. How a constraint refusal is worded
//!
//! The framework hands a service the refusal STRUCTURALLY — `Refusal::Invalid` holding one
//! [`Violation`] per constraint the request broke — and lets the service choose the words,
//! because no model records them. IAM Identity Center states one clause per violation:
//!
//! ```text
//! Value of input '<member path>' failed to satisfy constraint: <requirement>
//! ```
//!
//! with no `N validation error(s) detected:` envelope around it, several clauses joined by
//! `"; "`, and a `@pattern` requirement quoted as the service publishes the expression —
//! without the `^…$` pair the model wraps it in to mean "the whole value"
//! ([`unanchored`]). The member half is the framework's own
//! lowerCamel member path and the requirement half is the framework's own requirement
//! sentence, so only what this service words differently is worded here. The clause form
//! does not quote the rejected VALUE back at the caller — it names the member and the
//! constraint it broke, which is what the recorded refusals carry.
//!
//! A constraint broken by one ELEMENT of a LIST is the one violation this service does not
//! report where the framework found it: the clause names the member the LIST sat at, with no
//! position in the path, and requires the element shape's WHOLE declared constraint set
//! nested inside `Member must satisfy constraint: [ … ]` — so one offending collection is ONE
//! clause about one member, however many of its elements, or of one element's constraints,
//! broke. Which members those are, and what their elements require, is read off the model in
//! [`element_sets`].
//!
//! Several clauses are ordered by the MEMBER of the input they name, in the order a TABLE
//! keyed on those members is walked ([`crate::service::submitted_members`]) — by ascending
//! bucket of the member's own string hash — and a member that broke several constraints at once
//! states its `@pattern` clause before the rest. The framework's walk reports violations in the
//! order it reached them, which is the input shape's member order, so the violations are placed
//! in the table's order first and the clauses of ONE member are then grouped by the fleet's
//! reading of that second order
//! (`service_common::validation_message::in_pattern_first_order`) rather than by one written
//! again here.
//!
//! A request carrying a value past a member's maximum length states that length
//! alone: no `@pattern` clause is stated beside a maximum-length one, for that member or
//! for any other, because such a request's expressions are not evaluated at all. A value
//! short of a member's MINIMUM length is still matched against the pattern, so it states
//! both clauses. A collection whose ELEMENT broke a constraint stands outside that
//! selection either way: its clause states the element shape's whole set, expressions
//! included, so such a violation neither suppresses another clause nor is suppressed by
//! one. Recorded behaviour of the live service, which no model records, and stated once,
//! here, for every operation of this service, because it is a property of how the validator
//! accumulates and reports failures rather than of one operation.
//!
//! Two earlier readings of this module ordered the clauses by the MODEL instead: first in the
//! reverse of the input shape's declaration order, then in that order itself. Each was read off
//! recorded refusals that happened to agree with it — a refusal naming two malformed ARNs
//! resource-ARN-first, then refusals of five more operations naming their members as the model
//! declares them. Recorded refusals of this service now show both, and also show a refusal
//! naming a nested collection before a top-level member, so no order over the model's
//! declaration explains them and neither does the order the REQUEST wrote its members in (the
//! two refusals that disagree with the declaration wrote their members in exactly that order).
//! What holds over all of them is the table above.
//!
//! The accepted values inside an enum clause are published as a SET, in the order the
//! admissible values sit in a table keyed on each value's own text rather than in the order the
//! model declares them or in ascending order — the fleet's reading of that order
//! (`service_common::validation_message::in_hashed_enum_order`), which is the one reading the
//! recorded sets of this service agree on: two of them are stated as declared
//! (`ApplicationVisibility`, `ApplicationStatus`; `ProvisionTargetType`) and one is not
//! (`ProvisioningStatus`, declared provisioned-first and stated not-provisioned-first), while
//! ascending order states that last one alone correctly. So both orders one of these messages
//! publishes — the members it names and the values it admits — are a table's rather than a
//! model's or a sort's.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use aws_smithy_types::body::SdkBody;
use serde_json::Value;
use crate::service::submitted_members::in_member_table_order;
use service_common::validation_message::{
    in_hashed_enum_order, in_pattern_first_order, requirement,
};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, Refusal, Refused, Service,
};
use std::collections::BTreeSet;

mod element_sets;

/// The error code this service answers a constraint refusal with: its own modelled
/// `ValidationException`, which the model declares with `@httpError 400`. Restated here
/// because `override_refusal` replaces the code and the message together, and it is also
/// the code the framework's own default picks on the awsJson protocols — so a client
/// branches on the same code however the refusal was worded.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The body member this service reports an exception's detail text in.
pub const DETAIL_MEMBER: &str = "Message";

/// The body member the framework's own renderers write that text in: the member name of
/// the synthetic `smithy.framework#ValidationException` / `NotImplemented` shapes.
const RENDERED_DETAIL_MEMBER: &str = "message";

/// The fixed text the framework puts between a clause's member half and the requirement
/// it failed, in [`Violation::message`].
const CONSTRAINT_MARKER: &str = " failed to satisfy constraint: ";

/// What this service puts between the clauses of one refusal.
const CLAUSE_JOINER: &str = "; ";

/// State `refusal` the way IAM Identity Center states it, or `None` to keep the
/// framework's own wording.
///
/// This is the whole `Service::override_refusal` body: a constraint refusal (a value
/// outside a declared constraint, or a `@required` member absent — both arrive as
/// `Refusal::Invalid`) is reworded for every constraint class and every operation, because
/// the wording is a property of the service's validator and not of one member. Anything
/// that is not a constraint refusal — an unauthenticated caller, which the framework
/// answers 403 — keeps the framework's own code and wording, and so does a refusal with
/// nothing to state.
pub fn refused(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // The order this service states them in — the members in the order the table a validator
    // holds its findings in is walked ([`in_member_table_order`]), a member's `@pattern` clause
    // before its others — over the violations this service states at all
    // ([`pattern_checked_violations`]).
    let pattern_checked = in_member_table_order(&pattern_checked_violations(violations));
    let mut clauses: Vec<String> = Vec::new();
    // One offending COLLECTION is ONE validation error: every element of it, and every
    // constraint one element broke, earns the same clause about the member it sat at
    // ([`element_sets`]), so that clause is stated once. Kept by the MEMBER it is about
    // rather than by the rendered clause, so two violations of two different members can
    // never collapse into one however their paths are spelled.
    let mut stated_collections: BTreeSet<&str> = BTreeSet::new();
    for violation in in_pattern_first_order(&pattern_checked) {
        match element_sets::stated_at(&violation.path) {
            Some((collection, set)) => {
                if stated_collections.insert(collection) {
                    clauses.push(stated_clause(collection, &set));
                }
            }
            None => clauses.push(stated_clause(&violation.path, &requirement_of(violation))),
        }
    }
    if clauses.is_empty() {
        return None;
    }
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_owned(),
        message: clauses.join(CLAUSE_JOINER),
    })
}

/// Whether `violation` is a `@pattern` failure.
fn is_pattern(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::Pattern(_))
}

/// The violations this service STATES, out of the ones the walk found: a request carrying
/// a value past its member's maximum length is stated on LENGTH alone — no `@pattern`
/// clause is stated beside a maximum-length one, for that member or for any other, because
/// the expressions are not evaluated for such a request.
///
/// A value short of its MINIMUM length is pattern-checked as usual, so both clauses are
/// stated for it. Recorded behaviour of the live service, which no model records, and a
/// property of its validator rather than of one operation — which is why it is stated once,
/// here, for every operation of this service.
///
/// A violation stated at a COLLECTION member rather than at its own path ([`element_sets`])
/// is outside this selection in both directions: that clause states the element shape's
/// whole declared set, expressions included, so it neither suppresses another member's
/// `@pattern` clause nor loses its own to one. The ORDER the survivors are stated in is the
/// fleet's ([`in_pattern_first_order`]), not this service's.
fn pattern_checked_violations(violations: &[Violation]) -> Vec<Violation> {
    let at_own_path = |violation: &Violation| element_sets::stated_at(&violation.path).is_none();
    let over_long = violations
        .iter()
        .any(|v| matches!(v.kind, ViolationKind::MaxLength(_)) && at_own_path(v));
    violations
        .iter()
        .filter(|v| !(over_long && is_pattern(v) && at_own_path(v)))
        .cloned()
        .collect()
}

/// One clause: the member half this service names, and the requirement that member's value
/// had to satisfy.
fn stated_clause(member: &str, requirement: &str) -> String {
    format!(
        "Value of input '{}'{CONSTRAINT_MARKER}{requirement}",
        stated_path(member)
    )
}

/// One violation as this service states it.
///
/// A constraint one ELEMENT of a list broke is stated at the member the LIST sat at, over the
/// element shape's whole declared set ([`element_sets`]); every other violation is stated at
/// its own path, over the one constraint it broke.
fn clause(violation: &Violation) -> String {
    match element_sets::stated_at(&violation.path) {
        Some((collection, set)) => stated_clause(collection, &set),
        None => stated_clause(&violation.path, &requirement_of(violation)),
    }
}

/// The clause this service states for a value past the maximum of a `@range`, for a
/// handler to refuse with.
///
/// The validating walk checks the constraints the SCHEMA carries — the ones the member's
/// TARGET shape declares — so an operation whose member narrows that range is the one
/// place the narrower bound can be checked. Worded through [`clause`] rather than spelled
/// out, so such a refusal is indistinguishable from the one the walk states for the same
/// member and the same constraint class.
pub fn value_above_maximum(member_path: &str, maximum: i32) -> String {
    clause(&Violation {
        path: member_path.to_string(),
        kind: ViolationKind::MaxValue(maximum.to_string()),
        value: None,
        sensitive: false,
    })
}

/// The clause this service states for a value its member's `@pattern` does not admit, for a
/// handler to refuse with.
///
/// The validating walk compiles every expression with one engine and treats an expression
/// that engine cannot compile as SATISFIED, so a member whose expression it cannot read is
/// the one place the declared requirement can be checked at all
/// ([`crate::service::declared_patterns`]). Worded through [`clause`] rather than spelled
/// out, so such a refusal is indistinguishable from the one the walk states for the same
/// member and the same constraint class — the expression included, quoted as this service
/// publishes it.
pub fn value_outside_declared_pattern(member_path: &str, pattern: &str) -> String {
    clause(&Violation {
        path: member_path.to_string(),
        kind: ViolationKind::Pattern(pattern.to_owned()),
        value: None,
        sensitive: false,
    })
}

/// The member path as the clause names it: the framework's own path, with the three
/// sequences the message format itself uses taken out of it.
///
/// A path segment is usually a MODEL name (lowerCamel) or a list position, neither of
/// which can carry them — but the segment of a map entry is the KEY AS SENT, so a caller
/// chooses that text. Left verbatim, a key spelling the clause separator or the quote
/// would render one violation as what a client parses as several, naming members the
/// request never carried. Removing those sequences keeps the clause a faithful report of
/// one violation; every path this model's own members produce is unchanged by it.
fn stated_path(path: &str) -> String {
    path.replace(CONSTRAINT_MARKER, " ")
        .replace(CLAUSE_JOINER, " ")
        .replace('\'', "")
}

/// `pattern` as the service publishes the expression: without the anchors bracketing it —
/// a leading `^` and a trailing `$` the expression itself has not escaped.
///
/// A Smithy `@pattern` is an unanchored regular-expression SEARCH, so a model that wants
/// the whole value to match writes the anchors in; they say "all of it" and are not part of
/// the expression a caller has to satisfy, which is why the published expression does not
/// carry them. The CHECK always runs the model's pattern as written: only this RENDERING
/// drops the pair, and only when the expression carries BOTH — one anchor alone is a
/// different expression, and so is one whose own branches carry them (`(^a$)|(^b$)`). A `$`
/// that is ESCAPED is a literal dollar, so nothing is dropped.
///
/// The rule is stated for the fleet, with the same semantics and its own table of forms, in
/// `service_common::validation::unanchored`, and that is where it belongs; it is restated
/// here — as the `evs`, `codeguruprofiler` and `fsx` service crates restate it in theirs —
/// so this crate adds no dependency EDGE, which is recorded in `Cargo.lock`: the one file
/// every landing fix also writes, and which the squash merge refuses when both sides have
/// touched it.
fn unanchored(pattern: &str) -> &str {
    let Some(body) = pattern.strip_prefix('^') else {
        return pattern;
    };
    match body.strip_suffix('$') {
        // An ODD number of trailing backslashes escapes the `$`, making it a literal
        // dollar the value must carry rather than an anchor.
        Some(inner) if trailing_backslashes(inner).is_multiple_of(2) => inner,
        _ => pattern,
    }
}

/// How many `\` characters `text` ends with.
fn trailing_backslashes(text: &str) -> usize {
    text.chars().rev().take_while(|c| *c == '\\').count()
}

/// The requirement sentence a `@pattern` earns: the framework's own wording (through the
/// shared home, which takes it out of the framework's own clause rather than re-spelling it)
/// over the expression as this service publishes it ([`unanchored`]).
///
/// The ONE place this service decides that rendering, so the requirement stated for a refused
/// member and the same requirement nested in a collection's constraint set ([`element_sets`])
/// cannot be worded differently.
fn pattern_requirement(pattern: &str) -> String {
    requirement(ViolationKind::Pattern(unanchored(pattern).to_owned()))
}

/// The requirement half of a clause: what the value had to satisfy.
///
/// Every constraint keeps the framework's own requirement wording, so a constraint class
/// it learns to check is reported rather than dropped. It is read off the clause the
/// framework builds for this SAME violation with no value attached, at the LAST marker in
/// it: both halves of that clause can carry text the CALLER chose — the rejected value,
/// and, for a map entry whose path segment is the key as sent, the member path — while a
/// requirement never contains the marker, so the last occurrence is the real separator.
///
/// A `@pattern` is the one requirement reworded: the anchors are the model's way of saying
/// "the whole value", not part of the expression the service publishes.
fn requirement_of(violation: &Violation) -> String {
    if let ViolationKind::Pattern(pattern) = &violation.kind {
        return pattern_requirement(pattern);
    }
    // The accepted values of an enum are published as a SET, which this service lists in the
    // order they sit in a table keyed on each value's own text rather than in the order the
    // model declares them — the fleet's one reading of that order, taken from where it lives.
    let valueless = Violation {
        value: None,
        ..in_hashed_enum_order(violation)
    };
    let rendered = valueless.message();
    match rendered.rsplit_once(CONSTRAINT_MARKER) {
        Some((_member_half, requirement)) => requirement.to_string(),
        // A wording with no requirement half: keep what the framework rendered.
        None => rendered,
    }
}

/// The error body with its detail member renamed to [`DETAIL_MEMBER`], or `None` when
/// there is nothing to rename: the body is not a JSON object, or it carries no rendered
/// detail member.
///
/// Idempotent, and non-destructive: a body that already carries a `Message` member keeps
/// that value, so a modelled member of the error shape always wins over the renamed one.
fn with_detail_member(body: &[u8]) -> Option<Vec<u8>> {
    let mut document: Value = serde_json::from_slice(body).ok()?;
    let object = document.as_object_mut()?;
    let detail = object.remove(RENDERED_DETAIL_MEMBER)?;
    object.entry(DETAIL_MEMBER).or_insert(detail);
    serde_json::to_vec(&document).ok()
}

/// The response as this service answers it: an error body whose detail text is in its
/// `Message` member.
///
/// A response that is not a failure, or whose body is not an error body carrying a
/// rendered detail member (see [`with_detail_member`]), is returned untouched — status,
/// headers and every byte of the body exactly as the renderer wrote them.
fn with_service_detail_member(mut resp: RtResponse) -> RtResponse {
    if resp.status().as_u16() < 400 {
        return resp;
    }
    let rewritten = {
        // An error body is built in memory by its renderer, so the bytes are readable
        // here; a streamed body is not an error body and is left alone.
        let Some(bytes) = resp.body().bytes() else {
            return resp;
        };
        match with_detail_member(bytes) {
            Some(rewritten) => rewritten,
            None => return resp,
        }
    };
    // Only a renderer that advertised a length needs it corrected; the framework's error
    // renderers set `content-type` alone and leave framing to the transport.
    if resp.headers().get("content-length").is_some() {
        let length = rewritten.len().to_string();
        // A decimal length is always a valid header value, so this cannot fail today; if
        // it ever did, the header is REMOVED rather than left describing the body before
        // the rename, so the two can never disagree (framing then falls to the transport,
        // which is what the framework's own error renderers already leave it to).
        if resp
            .headers_mut()
            .try_insert("content-length", length)
            .is_err()
        {
            resp.headers_mut().remove("content-length");
        }
    }
    *resp.body_mut() = SdkBody::from(rewritten);
    resp
}

/// The operation the generated routing table names for this request.
fn modeled_operation<'s>(
    svc: &'s dyn Service,
    req: &'s RtRequest,
) -> Option<&'s dyn ErasedOperation> {
    let key = svc.definition().protocol().routing_key(req).ok()?;
    svc.definition().routing_table().get(key)
}

/// Whether the generated routing table can serve this request — the condition under which
/// this service claims it for [`DetailMemberOperation`].
pub fn routes<Eng: Send + Sync + 'static>(
    entry: &crate::ServiceDefinition<Eng>,
    req: &RtRequest,
) -> bool {
    entry
        .protocol()
        .routing_key(req)
        .ok()
        .and_then(|key| entry.routing_table().get(key))
        .is_some()
}

/// Serves a modelled operation through the framework exactly as the routing table would,
/// then reports the detail text of whatever it answered in this service's `Message`
/// member.
///
/// It stores no operation of its own: the one it delegates to is the one the service's
/// routing table names for the request, resolved from the `svc` the framework passes into
/// [`ErasedOperation::run`]. So the framework owns the whole request walk and every status,
/// code and text it answers with; this wrapper owns only which member that text is in.
pub struct DetailMemberOperation;

impl ErasedOperation for DetailMemberOperation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            match modeled_operation(svc, req) {
                Some(op) => with_service_detail_member(op.run(svc, req, ctx).await),
                // Unreachable through `Service::override_operation`, which claims a
                // request only when the routing table holds its key; answered as the
                // framework answers an unroutable request rather than guessed at.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names" — which is
        // the operation this wrapper delegates to, so its model-declared schemes decide
        // and this wrapper cannot weaken them.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` at `path`, for the value a request sent.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: value.map(str::to_owned),
            sensitive: false,
        }
    }

    /// The instance-ARN pattern every `InstanceArn` member of this model carries
    /// (`smithy_query(query="shape",shape="InstanceArn")`).
    const INSTANCE_ARN_PATTERN: &str =
        r"^arn:aws(-[a-z]{1,5}){0,3}:sso:::instance/(sso)?ins-[a-zA-Z0-9-.]{16}$";

    /// The message `refused` states for `violations`.
    fn stated(violations: Vec<Violation>) -> Refused {
        refused(&Refusal::Invalid(violations)).expect("a constraint refusal is stated")
    }

    /// Every constraint class is stated in the one clause form, with the requirement the
    /// framework words it with — and a `@pattern` quoted without the model's anchors.
    #[test]
    fn every_constraint_class_is_stated_in_this_services_clause_form() {
        // (case, the violation, the clause it must be stated as)
        let rows: Vec<(&str, Violation, &str)> = vec![
            (
                "a pattern, quoted without the model's anchors",
                violation(
                    "instanceArn",
                    ViolationKind::Pattern(INSTANCE_ARN_PATTERN.to_owned()),
                    Some("arn:aws:sso:::instance/not-a-valid-id"),
                ),
                "Value of input 'instanceArn' failed to satisfy constraint: Member must \
                 satisfy regular expression pattern: arn:aws(-[a-z]{1,5}){0,3}:sso:::instance/\
                 (sso)?ins-[a-zA-Z0-9-.]{16}",
            ),
            (
                "an absent required member",
                violation("resourceArn", ViolationKind::MissingRequiredMember, None),
                "Value of input 'resourceArn' failed to satisfy constraint: Member must not \
                 be null",
            ),
            (
                "a minimum length",
                violation("instanceArn", ViolationKind::MinLength(10), Some("")),
                "Value of input 'instanceArn' failed to satisfy constraint: Member must have \
                 length greater than or equal to 10",
            ),
            (
                "a maximum length",
                violation(
                    "name",
                    ViolationKind::MaxLength(32),
                    Some("x".repeat(33).as_str()),
                ),
                "Value of input 'name' failed to satisfy constraint: Member must have length \
                 less than or equal to 32",
            ),
            (
                "a maximum value",
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("100".to_owned()),
                    Some("1000"),
                ),
                "Value of input 'maxResults' failed to satisfy constraint: Member must have \
                 value less than or equal to 100",
            ),
            (
                "a minimum value",
                violation(
                    "maxResults",
                    ViolationKind::MinValue("1".to_owned()),
                    Some("0"),
                ),
                "Value of input 'maxResults' failed to satisfy constraint: Member must have \
                 value greater than or equal to 1",
            ),
            (
                // The accepted values are published as a SET, in the order they sit in a
                // table keyed on each value's own text — the model declares `USER` first and
                // that is where the table holds it too.
                "an enum value set",
                violation(
                    "principalType",
                    ViolationKind::EnumValue(vec!["USER".to_owned(), "GROUP".to_owned()]),
                    Some("ROBOT"),
                ),
                "Value of input 'principalType' failed to satisfy constraint: Member must \
                 satisfy enum value set: [USER, GROUP]",
            ),
            (
                "a nested member, named by its own path",
                violation("tags.1.member.key", ViolationKind::MinLength(1), Some("")),
                "Value of input 'tags.1.member.key' failed to satisfy constraint: Member must \
                 have length greater than or equal to 1",
            ),
            (
                "a repeated element of a @uniqueItems list",
                violation("tagKeys", ViolationKind::UniqueItems, Some("2 items")),
                "Value of input 'tagKeys' failed to satisfy constraint: Member must have \
                 unique values",
            ),
            (
                // The segment of a map entry is the KEY AS SENT, so a caller chooses it:
                // a key spelling the clause separator cannot forge a second clause.
                "a map key that spells the clause separator",
                violation(
                    "tags.k' failed to satisfy constraint: Member must not be null; Value of \
                     input 'forged.member",
                    ViolationKind::MinLength(1),
                    Some(""),
                ),
                "Value of input 'tags.k Member must not be null Value of input \
                 forged.member' failed to satisfy constraint: Member must have length \
                 greater than or equal to 1",
            ),
        ];

        for (case, violation, expected) in rows {
            let stated = stated(vec![violation]);
            assert_eq!(
                stated.code, VALIDATION_EXCEPTION,
                "case {case:?}: expected the modelled ValidationException code, got {:?}",
                stated.code
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// The `TagKey` constraint set, as the model declares it on the element of `TagKeyList`
    /// (`smithy_query(query="shape",shape="TagKeyList")`), nested as a clause states it.
    const TAG_KEY_ELEMENT_SET: &str = r"Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)]";

    /// The `FirstOrThirdPartyApplicationArnType` set, off the element of `ApplicationArnList`
    /// (`smithy_query(query="shape",shape="ApplicationArnList")`).
    const APPLICATION_ARN_ELEMENT_SET: &str = r"Member must satisfy constraint: [Member must have length less than or equal to 1224, Member must have length greater than or equal to 10, Member must satisfy regular expression pattern: arn:aws(-[a-z]{1,5}){0,3}:[a-z0-9-]+:[a-z0-9-*]*:[0-9]{12}:[-a-zA-Z0-9./:_*]+]";

    /// The `VpcArn` set, off the element of `VpcArnList`
    /// (`smithy_query(query="shape",shape="VpcArnList")`).
    const VPC_ARN_ELEMENT_SET: &str = r"Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 43, Member must satisfy regular expression pattern: arn:aws(-[a-z]{1,5}){0,3}:ec2:[a-z0-9-]+:[0-9]{12}:vpc/vpc-([0-9a-f]){8}(([0-9a-f]){9})?]";

    /// The `AccessControlAttributeValueSource` set, off the element of
    /// `AccessControlAttributeValueSourceList`
    /// (`smithy_query(query="shape",shape="AccessControlAttributeValueSourceList")`). Its
    /// `@length` declares a minimum of `0`, which the set states like any other.
    const ATTRIBUTE_SOURCE_ELEMENT_SET: &str = r#"Member must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [\p{L}\p{Z}\p{N}_.:\/=+\-@\[\]\{\}\$\\"]*]"#;

    /// The `ScopeTarget` set, off the element of `ScopeTargets`
    /// (`smithy_query(query="shape",shape="ScopeTargets")`) — a member no recorded refusal
    /// of this family named.
    const SCOPE_TARGET_ELEMENT_SET: &str = r"Member must satisfy constraint: [Member must have length less than or equal to 100, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: arn:aws(-[a-z]{1,5}){0,3}:sso::(\d{12}:application/(sso)?ins-[a-zA-Z0-9-.]{16}/apl-[a-zA-Z0-9]{16}|:instance/(sso)?ins-[a-zA-Z0-9-.]{16})]";

    /// The `TokenIssuerAudience` set, off the element of `TokenIssuerAudiences`
    /// (`smithy_query(query="shape",shape="TokenIssuerAudiences")`) — an element shape that
    /// declares a `@length` and no `@pattern`, so the set states the two bounds alone.
    const TOKEN_ISSUER_AUDIENCE_ELEMENT_SET: &str = "Member must satisfy constraint: [Member \
         must have length less than or equal to 512, Member must have length greater than or \
         equal to 1]";

    /// A constraint one ELEMENT of a list broke is stated at the member the LIST sat at, over
    /// the element shape's WHOLE declared set — whatever the element's position, whichever of
    /// its constraints the walk reported, and at any depth.
    #[test]
    fn a_constraint_an_element_broke_is_stated_at_the_collection_member() {
        // (case, the violation the walk reports, the member the clause must name, the set it
        // must require)
        let rows: Vec<(&str, Violation, &str, &str)> = vec![
            (
                "a tag key outside its expression",
                violation(
                    "tagKeys.1.member",
                    ViolationKind::Pattern(
                        r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$".to_owned(),
                    ),
                    Some("bad key!"),
                ),
                "tagKeys",
                TAG_KEY_ELEMENT_SET,
            ),
            (
                // A LATER element, refused on ANOTHER constraint of the same set: the clause
                // is the same one, because it is about the member and not about the element.
                "a tag key past its maximum length, at the seventh position",
                violation(
                    "tagKeys.7.member",
                    ViolationKind::MaxLength(128),
                    Some("x".repeat(129).as_str()),
                ),
                "tagKeys",
                TAG_KEY_ELEMENT_SET,
            ),
            (
                "an excluded application ARN outside its expression",
                violation(
                    "networkConfiguration.excludeApplicationArns.1.member",
                    ViolationKind::Pattern(
                        r"^arn:aws(-[a-z]{1,5}){0,3}:[a-z0-9-]+:[a-z0-9-*]*:[0-9]{12}:[-a-zA-Z0-9./:_*]+$"
                            .to_owned(),
                    ),
                    Some("not-an-arn"),
                ),
                "networkConfiguration.excludeApplicationArns",
                APPLICATION_ARN_ELEMENT_SET,
            ),
            (
                "an excluded application ARN below its minimum length",
                violation(
                    "networkConfiguration.excludeApplicationArns.2.member",
                    ViolationKind::MinLength(10),
                    Some("arn"),
                ),
                "networkConfiguration.excludeApplicationArns",
                APPLICATION_ARN_ELEMENT_SET,
            ),
            (
                // A sibling member of the same nested structure, which no recorded refusal
                // named: the rule is the member's, not one operation's.
                "a restricted source VPC outside its expression",
                violation(
                    "networkConfiguration.restrictSourceVpcs.1.member",
                    ViolationKind::Pattern(r"^arn:aws:ec2:.*$".to_owned()),
                    Some("vpc-1"),
                ),
                "networkConfiguration.restrictSourceVpcs",
                VPC_ARN_ELEMENT_SET,
            ),
            (
                // The element of a list nested inside the element of ANOTHER list: only the
                // leaf's own position and collection step leave the path.
                "an attribute value source outside its expression",
                violation(
                    "instanceAccessControlAttributeConfiguration.accessControlAttributes.1.member.value.source.1.member",
                    ViolationKind::Pattern(r#"^[\p{L}\p{Z}\p{N}_.:\/=+\-@\[\]\{\}\$\\"]*$"#.to_owned()),
                    Some("bad source!"),
                ),
                "instanceAccessControlAttributeConfiguration.accessControlAttributes.1.member.value.source",
                ATTRIBUTE_SOURCE_ELEMENT_SET,
            ),
            (
                "an access-scope target outside its expression",
                violation(
                    "authorizedTargets.1.member",
                    ViolationKind::Pattern(r"^arn:aws:sso::.*$".to_owned()),
                    Some("not-an-arn"),
                ),
                "authorizedTargets",
                SCOPE_TARGET_ELEMENT_SET,
            ),
            (
                "an authorized audience past its maximum length",
                violation(
                    "grant.jwtBearer.authorizedTokenIssuers.1.member.authorizedAudiences.1.member",
                    ViolationKind::MaxLength(512),
                    Some("x"),
                ),
                "grant.jwtBearer.authorizedTokenIssuers.1.member.authorizedAudiences",
                TOKEN_ISSUER_AUDIENCE_ELEMENT_SET,
            ),
        ];

        for (case, violation, member, set) in rows {
            let expected = format!("Value of input '{member}' failed to satisfy constraint: {set}");
            let stated = stated(vec![violation]).message;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            let named = stated
                .trim_start_matches("Value of input '")
                .split('\'')
                .next()
                .unwrap_or_default();
            assert!(
                !named.ends_with(".member"),
                "case {case:?}: the clause must name the collection, not an element of it, \
                 got {named:?}"
            );
        }
    }

    /// One offending collection is ONE clause: two elements of it, and two constraints of one
    /// element, are stated once, while another member's clause is stated beside it.
    #[test]
    fn one_offending_collection_is_one_clause() {
        let tag_keys = |position: usize, kind: ViolationKind| {
            violation(&format!("tagKeys.{position}.member"), kind, Some("x"))
        };
        let rows: Vec<(&str, Vec<Violation>, Vec<String>)> = vec![
            (
                "two offending elements of one list",
                vec![
                    tag_keys(1, ViolationKind::MaxLength(128)),
                    tag_keys(2, ViolationKind::MaxLength(128)),
                ],
                vec![format!(
                    "Value of input 'tagKeys' failed to satisfy constraint: {TAG_KEY_ELEMENT_SET}"
                )],
            ),
            (
                "two constraints broken by one element",
                vec![
                    tag_keys(1, ViolationKind::MaxLength(128)),
                    tag_keys(
                        1,
                        ViolationKind::Pattern(r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$".to_owned()),
                    ),
                ],
                vec![format!(
                    "Value of input 'tagKeys' failed to satisfy constraint: {TAG_KEY_ELEMENT_SET}"
                )],
            ),
            (
                // The collection's clause and another member's, in the order the table holds
                // the two members.
                "an offending element beside another refused member",
                vec![
                    violation(
                        "resourceArn",
                        ViolationKind::Pattern(r"^arn:aws:sso::.*$".to_owned()),
                        Some("not-an-arn"),
                    ),
                    tag_keys(1, ViolationKind::MaxLength(128)),
                ],
                vec![
                    format!(
                        "Value of input 'tagKeys' failed to satisfy constraint: \
                         {TAG_KEY_ELEMENT_SET}"
                    ),
                    "Value of input 'resourceArn' failed to satisfy constraint: Member must \
                     satisfy regular expression pattern: arn:aws:sso::.*"
                        .to_owned(),
                ],
            ),
        ];

        for (case, walked, expected) in rows {
            let message = stated(walked).message;
            assert_eq!(
                message,
                expected.join(CLAUSE_JOINER),
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// A violation that is NOT a scalar list element's keeps its own path and the one
    /// constraint it broke: a member inside a structure element, a constraint on the
    /// collection ITSELF, and an element of a list whose element shape declares nothing.
    #[test]
    fn a_violation_that_is_not_an_elements_keeps_its_own_clause() {
        // (case, the violation, the clause it must be stated as)
        let rows: Vec<(&str, Violation, &str)> = vec![
            (
                "a member inside a structure element",
                violation("tags.1.member.key", ViolationKind::MinLength(1), Some("")),
                "Value of input 'tags.1.member.key' failed to satisfy constraint: Member must \
                 have length greater than or equal to 1",
            ),
            (
                "a constraint on the collection itself",
                violation("tagKeys", ViolationKind::MaxLength(75), Some("76 items")),
                "Value of input 'tagKeys' failed to satisfy constraint: Member must have \
                 length less than or equal to 75",
            ),
            (
                // `RedirectUris` targets `URI`, which declares no constraint of its own, so
                // there is no set to state and the element keeps its own clause.
                "an element of a list whose element shape declares nothing",
                violation(
                    "grant.authorizationCode.redirectUris.1.member",
                    ViolationKind::MissingRequiredMember,
                    None,
                ),
                "Value of input 'grant.authorizationCode.redirectUris.1.member' failed to \
                 satisfy constraint: Member must not be null",
            ),
            (
                // A member no shape of this model declares: nothing is known about its
                // elements, so nothing is stated at it.
                "an element of a collection this model does not declare",
                violation("forged.1.member", ViolationKind::MinLength(1), Some("")),
                "Value of input 'forged.1.member' failed to satisfy constraint: Member must \
                 have length greater than or equal to 1",
            ),
        ];

        for (case, violation, expected) in rows {
            let stated = stated(vec![violation]).message;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// WHICH clauses a refusal states: a member that broke several constraints at once states
    /// its `@pattern` clause before the rest, and no `@pattern` clause is stated at all beside
    /// a maximum-length one — for that member or for any other. The ORDER the members
    /// themselves come in is asserted by the table test below.
    #[test]
    fn no_pattern_clause_is_stated_beside_a_maximum_length_one() {
        // The walk reports violations in the input shape's member declaration order, a
        // member's length bound before its pattern; each row is one such sequence, with
        // the clauses the message must state, in order, as `<member>:<class>`.
        let rows: Vec<(&str, Vec<Violation>, &str)> = vec![
            (
                // One member, two constraints: the pattern is stated first, whichever
                // order the walk found them in.
                "a value shorter than its minimum AND outside its pattern",
                vec![
                    violation("instanceArn", ViolationKind::MinLength(10), Some("arn:aws:s")),
                    violation(
                        "instanceArn",
                        ViolationKind::Pattern(INSTANCE_ARN_PATTERN.to_owned()),
                        Some("arn:aws:s"),
                    ),
                ],
                "instanceArn:pattern|instanceArn:minLength",
            ),
            (
                // Past the MAXIMUM: the expressions are not evaluated for such a request,
                // so the length is the only thing stated about this member.
                "a value longer than its maximum AND outside its pattern",
                vec![
                    violation("instanceArn", ViolationKind::MaxLength(1224), Some("x")),
                    violation(
                        "instanceArn",
                        ViolationKind::Pattern(INSTANCE_ARN_PATTERN.to_owned()),
                        Some("x"),
                    ),
                ],
                "instanceArn:maxLength",
            ),
            (
                // …and not for ANOTHER member of the same request either.
                "one member past its maximum beside another outside its pattern",
                vec![
                    violation(
                        "instanceArn",
                        ViolationKind::Pattern(INSTANCE_ARN_PATTERN.to_owned()),
                        Some("not-an-arn"),
                    ),
                    violation("inlinePolicy", ViolationKind::MaxLength(32768), Some("x")),
                ],
                "inlinePolicy:maxLength",
            ),
            (
                "two members past their maximum, which keep both clauses",
                vec![
                    violation("name", ViolationKind::MaxLength(255), Some("x")),
                    violation("tags.1.member.key", ViolationKind::MaxLength(128), Some("y")),
                ],
                "name:maxLength|tags.1.member.key:maxLength",
            ),
            (
                "one member only",
                vec![violation(
                    "resourceArn",
                    ViolationKind::MissingRequiredMember,
                    None,
                )],
                "resourceArn:null",
            ),
        ];

        for (case, walked, expected) in rows {
            let message = stated(walked).message;
            let named: Vec<String> = message.split(CLAUSE_JOINER).map(clause_summary).collect();
            assert_eq!(
                named.join("|"),
                expected,
                "case {case:?}: expected the clauses to state {expected:?}, got {message:?}"
            );
        }
    }

    /// The clauses are ordered by the MEMBER of the input they name, in the order the table
    /// keyed on those members is walked: a member the table holds in a lower bucket is stated
    /// first, whatever order the walk reported the two in, and a finding about a member nested
    /// inside another — or inside an element of a collection — is stated with the member that
    /// holds it.
    #[test]
    fn several_clauses_are_ordered_by_the_member_table() {
        let malformed = |path: &str| {
            violation(
                path,
                ViolationKind::Pattern(INSTANCE_ARN_PATTERN.to_owned()),
                Some("not-an-arn"),
            )
        };
        // (case, the violations as the walk reports them — the input shape's member order —
        // and the clauses the message must state, in order, as `<member>:<class>`)
        let rows: Vec<(&str, Vec<Violation>, &str)> = vec![
            (
                // `ListTagsForResourceRequest` declares `InstanceArn` first; the table holds
                // `resourceArn` in a lower bucket, so its clause is stated first.
                "two members the table holds the other way round from the model",
                vec![malformed("instanceArn"), malformed("resourceArn")],
                "resourceArn:pattern|instanceArn:pattern",
            ),
            (
                // The SAME two members reported the other way round by the walk: the order
                // is the table's, so the message does not move.
                "the same two members reported the other way round",
                vec![malformed("resourceArn"), malformed("instanceArn")],
                "resourceArn:pattern|instanceArn:pattern",
            ),
            (
                // A finding about an element of a collection nested inside a structure is
                // held under that structure, which the table holds ahead of `instanceArn`.
                "a nested collection and a top-level member",
                vec![
                    malformed("instanceArn"),
                    violation(
                        "networkConfiguration.excludeApplicationArns.1.member",
                        ViolationKind::MinLength(10),
                        Some("x"),
                    ),
                ],
                "networkConfiguration.excludeApplicationArns:pattern|instanceArn:pattern",
            ),
            (
                // The other way round for another nested member: the table holds
                // `instanceArn` ahead of `customerManagedPolicyReference`.
                "a nested member the table holds behind a top-level one",
                vec![
                    malformed("customerManagedPolicyReference.path"),
                    malformed("instanceArn"),
                ],
                "instanceArn:pattern|customerManagedPolicyReference.path:pattern",
            ),
            (
                // A member inside the element of a list, held under the list.
                "a member inside a list element, beside another top-level member",
                vec![
                    violation("tags.1.member.key", ViolationKind::MaxLength(128), Some("y")),
                    violation("name", ViolationKind::MaxLength(255), Some("x")),
                ],
                "name:maxLength|tags.1.member.key:maxLength",
            ),
            (
                "three refused members at once",
                vec![
                    malformed("instanceArn"),
                    violation("tags.1.member.key", ViolationKind::MinLength(1), Some("")),
                    malformed("resourceArn"),
                ],
                "resourceArn:pattern|instanceArn:pattern|tags.1.member.key:minLength",
            ),
            (
                // Two findings about ONE member keep the order the walk collected them in,
                // with the expression stated first.
                "one member short of its minimum AND outside its pattern",
                vec![
                    violation("instanceArn", ViolationKind::MinLength(10), Some("")),
                    malformed("instanceArn"),
                ],
                "instanceArn:pattern|instanceArn:minLength",
            ),
            (
                // An absent `@required` member is a finding about that member like any
                // other, and is held under it.
                "an absent required member beside a refused one",
                vec![
                    violation("tags", ViolationKind::MissingRequiredMember, None),
                    malformed("resourceArn"),
                ],
                "resourceArn:pattern|tags:null",
            ),
        ];

        for (case, walked, expected) in rows {
            let message = stated(walked).message;
            let named: Vec<String> = message.split(CLAUSE_JOINER).map(clause_summary).collect();
            assert_eq!(
                named.join("|"),
                expected,
                "case {case:?}: expected the clauses to state {expected:?}, got {message:?}"
            );
        }
    }

    /// One clause as `<member>:<constraint class>`, read back off the wording.
    fn clause_summary(clause: &str) -> String {
        let member = clause
            .trim_start_matches("Value of input '")
            .split('\'')
            .next()
            .unwrap_or_default();
        let class = match clause.rsplit_once(CONSTRAINT_MARKER).map(|(_, r)| r) {
            Some(r) if r.contains("regular expression pattern") => "pattern",
            Some(r) if r.contains("length less than") => "maxLength",
            Some(r) if r.contains("length greater than") => "minLength",
            Some(r) if r.contains("value less than") => "maxValue",
            Some(r) if r.contains("value greater than") => "minValue",
            Some(r) if r.contains("enum value set") => "enum",
            Some(r) if r.contains("unique values") => "unique",
            Some(r) if r.contains("must not be null") => "null",
            _ => "?",
        };
        format!("{member}:{class}")
    }

    /// The accepted values inside an enum clause are published as a SET, in the order the
    /// admissible values sit in a table keyed on each value's own text — over every enum this
    /// model puts on an input member, whatever order it declares them in
    /// (`smithy_query(query="shape",shape="ProvisioningStatus,PrincipalType,StatusValues,ProvisionTargetType,ApplicationStatus,ApplicationVisibility",model_path="services/service-com-amazonaws-ssoadmin-swbexternalservice/smithy-model/com-amazonaws-ssoadmin-swbexternalservice.json")`).
    #[test]
    fn an_enum_value_set_is_published_in_the_value_tables_order() {
        // (case, the member, the values as the model declares them, the set as stated)
        let rows: [(&str, &str, &[&str], &str); 6] = [
            (
                // Stated the other way round from the declaration, and the one set of this
                // model that ascending order also states correctly.
                "a two-value set the model declares provisioned-first",
                "provisioningStatus",
                &[
                    "LATEST_PERMISSION_SET_PROVISIONED",
                    "LATEST_PERMISSION_SET_NOT_PROVISIONED",
                ],
                "[LATEST_PERMISSION_SET_NOT_PROVISIONED, LATEST_PERMISSION_SET_PROVISIONED]",
            ),
            (
                "the principal types",
                "principalType",
                &["USER", "GROUP"],
                "[USER, GROUP]",
            ),
            (
                "a three-value set",
                "filter.status",
                &["IN_PROGRESS", "FAILED", "SUCCEEDED"],
                "[SUCCEEDED, IN_PROGRESS, FAILED]",
            ),
            (
                "the provisioning target types",
                "targetType",
                &["AWS_ACCOUNT", "ALL_PROVISIONED_ACCOUNTS"],
                "[AWS_ACCOUNT, ALL_PROVISIONED_ACCOUNTS]",
            ),
            (
                "an application's status",
                "status",
                &["ENABLED", "DISABLED"],
                "[ENABLED, DISABLED]",
            ),
            (
                // The same two values from another member, at another depth: the order
                // belongs to the VALUES, so it is stated alike wherever they are carried.
                "an application's portal visibility",
                "portalOptions.visibility",
                &["ENABLED", "DISABLED"],
                "[ENABLED, DISABLED]",
            ),
        ];

        for (case, member, declared, expected) in rows {
            let values: Vec<String> = declared.iter().map(|v| (*v).to_owned()).collect();
            let message = stated(vec![violation(
                member,
                ViolationKind::EnumValue(values),
                Some("NOT_A_MEMBER"),
            )])
            .message;
            let set = message
                .rsplit("enum value set: ")
                .next()
                .unwrap_or_default();
            assert_eq!(
                set, expected,
                "case {case:?}: expected the set {expected:?}, got {set:?}"
            );
        }
    }

    /// How a `@pattern` is quoted, over the forms a model writes: a wrapping pair is
    /// dropped, and anything else — one anchor alone, branches carrying their own, an
    /// escaped `$` — is published exactly as the model wrote it.
    #[test]
    fn a_pattern_is_quoted_as_the_service_publishes_it() {
        // (case, the model's pattern, the expression the clause must state)
        let rows: [(&str, &str, &str); 7] = [
            (
                "a wrapping pair, as every ARN member of this model carries",
                INSTANCE_ARN_PATTERN,
                r"arn:aws(-[a-z]{1,5}){0,3}:sso:::instance/(sso)?ins-[a-zA-Z0-9-.]{16}",
            ),
            (
                // The model's own `Token` pattern, which a `NextToken` carries.
                "a wrapping pair around a character class",
                r"^[-a-zA-Z0-9+=/_]*$",
                r"[-a-zA-Z0-9+=/_]*",
            ),
            ("a leading anchor only", r"^arn:aws.*", r"^arn:aws.*"),
            ("a trailing anchor only", r"[0-9]{12}$", r"[0-9]{12}$"),
            ("no anchor at all", r"[0-9]{12}", r"[0-9]{12}"),
            (
                "branches carrying the anchors themselves",
                r"(^a$)|(^b$)",
                r"(^a$)|(^b$)",
            ),
            (
                // An escaped `$` is a literal dollar the value must carry, not an anchor.
                "an escaped trailing dollar",
                r"^[a-z]+\$",
                r"^[a-z]+\$",
            ),
        ];

        for (case, pattern, expected) in rows {
            let stated = stated(vec![violation(
                "name",
                ViolationKind::Pattern(pattern.to_owned()),
                Some("x"),
            )])
            .message;
            let reported = stated
                .rsplit("regular expression pattern: ")
                .next()
                .unwrap_or_default();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {pattern:?} to be stated as {expected:?}, got \
                 {reported:?}"
            );
        }
    }

    /// A refusal that is not a constraint violation, and one with nothing to state, keep
    /// the framework's own wording.
    #[test]
    fn a_refusal_this_service_does_not_word_keeps_the_frameworks_wording() {        assert!(
            refused(&Refusal::Unauthenticated).is_none(),
            "expected an unauthenticated caller to keep the framework's 403 wording"
        );
        assert!(
            refused(&Refusal::Invalid(Vec::new())).is_none(),
            "expected no violations to state nothing"
        );
    }

    /// Every error body this service can answer with reports its detail text in
    /// `Message` — the modelled failures a handler returns already do, and the two the
    /// framework renders itself are renamed onto it.
    #[test]
    fn every_error_body_reports_its_detail_text_in_the_message_member() {
        for (code, detail) in [
            ("ValidationException", "Value of input 'instanceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws:sso:::instance/ins-x"),
            ("AccessDeniedException", "no instance of this account carries that ARN"),
            ("ConflictException", "the instance is being deleted"),
            ("InternalServerException", "the SSO Admin state store is unavailable"),
            ("ResourceNotFoundException", "no permission set with that ARN"),
            ("ServiceQuotaExceededException", "this account already has an instance"),
            ("ThrottlingException", "slow down"),
            // The framework's own signal, rendered by the scaffold channel rather than by
            // a handler.
            ("NotImplemented", "operation ListTagsForResource is scaffolded but not implemented in this emulator"),
        ] {
            let body = format!(r#"{{"__type":"{code}","message":"{detail}"}}"#);
            let rewritten = with_detail_member(body.as_bytes())
                .unwrap_or_else(|| panic!("case {code:?}: expected a rename, got no rewrite"));
            let document: Value =
                serde_json::from_slice(&rewritten).expect("the rewritten body is JSON");
            assert_eq!(
                document.get(DETAIL_MEMBER).and_then(Value::as_str),
                Some(detail),
                "case {code:?}: expected the detail text in {DETAIL_MEMBER}, got {document}"
            );
            assert!(
                document.get(RENDERED_DETAIL_MEMBER).is_none(),
                "case {code:?}: the body must carry the text under ONE key, got {document}"
            );
            assert_eq!(
                document.get("__type").and_then(Value::as_str),
                Some(code),
                "case {code:?}: the discriminator must survive, got {document}"
            );
        }
    }

    /// Nothing to rename: a body with no rendered detail member, one that already spells
    /// it the way this service does, one that is not an object, and one that is not JSON.
    #[test]
    fn a_body_with_nothing_to_rename_is_left_alone() {
        for (case, body) in [
            ("no detail member", r#"{"__type":"ThrottlingException"}"#),
            (
                "already renamed",
                r#"{"__type":"ValidationException","Message":"stated"}"#,
            ),
            ("not an object", r#"["ValidationException"]"#),
            ("not JSON", "<Error/>"),
        ] {
            assert!(
                with_detail_member(body.as_bytes()).is_none(),
                "case {case:?}: expected no rewrite"
            );
        }
    }

    /// A body carrying BOTH spellings keeps the one the error shape modelled.
    #[test]
    fn a_modelled_message_member_wins_over_the_renamed_one() {
        let body = r#"{"__type":"ValidationException","Message":"modelled","message":"rendered"}"#;
        let rewritten = with_detail_member(body.as_bytes()).expect("a rewrite");
        let document: Value =
            serde_json::from_slice(&rewritten).expect("the rewritten body is JSON");
        assert_eq!(
            document.get(DETAIL_MEMBER).and_then(Value::as_str),
            Some("modelled"),
            "the modelled member must survive, got {document}"
        );
        assert!(
            document.get(RENDERED_DETAIL_MEMBER).is_none(),
            "the rendered member must not remain beside it, got {document}"
        );
    }

    /// A successful response is not an error body: the rename never reaches it.
    #[test]
    fn a_success_is_returned_untouched() {
        let body = r#"{"Instances":[{"Status":"ACTIVE","message":"not an error"}]}"#;
        let resp = RtResponse::new(
            aws_smithy_runtime_api::http::StatusCode::try_from(200u16).expect("200"),
            SdkBody::from(body),
        );
        let answered = with_service_detail_member(resp);
        assert_eq!(
            answered.body().bytes().expect("bytes"),
            body.as_bytes(),
            "a success body must be byte-identical"
        );
    }
}
