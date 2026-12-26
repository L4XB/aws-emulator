// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-arczonalshift-percdataplane` service: how it claims requests and how it words the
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
//! Six opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — EDITED HERE. A request refused for violating a modelled
//!   constraint is stated the way ARC states it: the framework's own envelope, clause and
//!   requirement, with the clause's subject decided by where in the input shape the
//!   refused member sits, a `@pattern` reported without the anchors a model writes to
//!   demand a whole-string match, and an enumerated member's admissible set stated as the
//!   set the service advertises. See "How this service words a refusal" below.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//! - `override_protocol` — EDITED HERE. The codec every request is served in: the model's
//!   own `restJson1`, with the two corrections this service's wire carries over the
//!   framework's rendering of a failure a handler raised — the error body of the ONE class
//!   ARC answers from the layer in front of its operations, the access denial
//!   ([`service_common::rest_json_error_body`], narrowed to that class), and the qualified
//!   form a failure names its error shape in, in `x-amzn-errortype`. See "How this service
//!   answers an access denial" and [`served_protocol`] below.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! # How this service answers an access denial
//!
//! ARC decides the caller's authorization on a call's target in the layer in front of the
//! operation and answers the denial from THERE: the recorded 403s name the error class in
//! `x-amzn-errortype` as a shape of that framework rather than as a shape of this service's
//! own model, and the JSON document they carry is that layer's — the denial text alone,
//! under the member name the overlay model declares (`Message`, see
//! `smithy-model/LOCAL-ADDITIONS.md`), with NO `__type` discriminator for the class. A
//! denial that states no reason therefore answers the empty JSON document.
//!
//! Both halves are taken rather than written: the member name from the overlay model
//! (`crate::ops::types::AccessDeniedException`), and the document — the error shape's own
//! modelled members and nothing else — from the one codec of that class in the tree
//! ([`service_common::rest_json_error_body::ServedErrorBodyRestJson`]), held in a field
//! because the seam hands back a borrow. It is narrowed to one error class by shape name,
//! so the rule holds for every operation of this service that declares the class, however
//! the denial was reached, and is keyed on no operation, route or request. See
//! [`denial_envelope`] for the whole of it.
//!
//! # How a failure names its error shape
//!
//! A `restJson1` client resolves a failure's error shape from the `x-amzn-errortype` header,
//! and this service's wire names it there in the QUALIFIED form: the shape name, then the
//! locator of the namespace that DECLARES the shape — its own model's shapes under the
//! namespace its wire declares them in, the class the layer in front of its operations
//! answers under that layer's. See [`error_type_locator`] for which namespace covers which
//! shape, and [`served_protocol`] for the codec that completes it along with the denial
//! document above.
//!
//! # How this service words a refusal
//!
//! The envelope, the clause and the requirement are the framework's — `N validation
//! error(s) detected: <subject> at '<member path>' failed to satisfy constraint:
//! <requirement>`, rendered by
//! [`aws_smithy_schema_server::constraints::Violation::message`] — so a constraint class
//! the framework gains later cannot arrive with a sentence of this service's own.
//!
//! Three parts of the clause are ARC's, and each is a rule rather than one recorded string:
//!
//! * the SUBJECT is the member's POSITION ALONE — `Value at '<member path>'` — everywhere
//!   but one place: a value is quoted back only where the member is reached THROUGH
//!   ANOTHER SHAPE and the value is a token of an enumerated set ([`quotes_the_value`]),
//!   which is what names the one element of a collection that was refused. A free-form
//!   value a caller composed is never stated, whatever refused it; an absent `@required`
//!   member has no value at all and keeps the framework's `Value null at '<member>'`; and
//!   a value too long for the clause to state IN FULL is left out of it entirely
//!   ([`states_the_whole_value`]) rather than cut down to a prefix and a byte count, which
//!   is text no caller sent;
//!
//! * a `@pattern` is reported as the expression a value must satisfy, WITHOUT the
//!   `^`/`$` anchors the model writes to make the match total ([`unanchored`]): that
//!   anchoring is how Smithy turns a find into a whole-string match, not part of the
//!   expression a client shows a user or matches on;
//! * an enumerated member's admissible set is the set the SERVICE names, which the
//!   public model reproduces for all but two of this service's enums
//!   ([`NAMED_BY_THE_SERVICE`]): ARC names the zonal-shift statuses in an order of its
//!   own, and its alarm-source enumeration carries a source the public model does not
//!   publish, and the refusal states each as the service has it — so a client that reads
//!   the admissible values out of the message sees what the service accepts there rather
//!   than a narrower or differently ordered set.
//!
//! The three are properties of a SHAPE — the shape a member sits in, or the shape it
//! targets — so they hold for every member that reaches it and every operation that takes
//! one; the one thing a REQUEST decides is whether its value was short enough for the
//! clause to state, which is the size rule above and not a case keyed to any member.
//! Every other enum's set is the
//! framework's: the model's values in the model's declaration order.
//!
//! The `@pattern` rule above is the SAME rule ~24 other service crates in this tree carry
//! inlined (`grep -rln 'fn unanchored' services/*/src`), and
//! `services/common/src/validation.rs` ("Still to migrate here") is where it belongs.
//! Migrating all of them is one change of its own rather than a side effect of this
//! service's issue, so it is inlined here with this note, exactly as that module asks.

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, ServerHttpProtocol, Service, Violation, ViolationKind,
};
use std::sync::Arc;

/// What this service's error body carries for the one class ARC answers from the layer in
/// front of its operations — the access denial.
mod denial_envelope;

/// Which namespace qualifies the error shape a failure of this service names in the
/// `x-amzn-errortype` response header.
mod error_type_locator;

/// The codec every request of this service is served in, composing the two corrections
/// above.
mod served_protocol;

use served_protocol::ZonalShiftRestJson;

/// The wire error code for a request this service refuses as invalid: the shape
/// `com.amazonaws.arczonalshift#ValidationException`, which every operation of this
/// service declares and whose `@httpError` is 400.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A `@pattern` expression without the anchors a model may spell it with.
///
/// Only a `^…$` PAIR bracketing the whole expression is dropped: `^` alone, or `$`
/// alone, is an expression anchored at one end — a different language, not an anchored
/// spelling of this one — and an anchor left INSIDE after the pair is removed means the
/// pair bracketed one branch of an alternation (`^a$|^b$`) rather than the whole
/// expression, so such a pattern is reported exactly as the model spells it. A `$`
/// escaped by a backslash is a literal dollar sign, not the end anchor, so it stays.
fn unanchored(pattern: &str) -> &str {
    let Some(body) = pattern.strip_prefix('^') else {
        return pattern;
    };
    let Some(body) = without_end_anchor(body) else {
        return pattern;
    };
    if body.contains('^') || body.contains('$') {
        return pattern;
    }
    body
}

/// `pattern` without its end anchor, or `None` when it carries none. A trailing `$`
/// preceded by an ODD number of backslashes is escaped — a literal dollar sign inside
/// the expression — so it is not an anchor.
fn without_end_anchor(pattern: &str) -> Option<&str> {
    let body = pattern.strip_suffix('$')?;
    let escapes = body.len() - body.trim_end_matches('\\').len();
    (escapes % 2 == 0).then_some(body)
}

/// The enumeration ARC NAMES differently from the enum its public model publishes, as
/// (what the model declares, what the service names) pairs.
///
/// The declared set is what identifies the shape here: the walk hands this seam an enum
/// violation's value SET, not the shape that declared it, and no other enum of this
/// service declares the set below
/// (`smithy_query(query="shape", shape="ZonalShiftStatus,AutoshiftExecutionStatus,\
/// ZonalAutoshiftStatus,AutoshiftObserverNotificationStatus,ControlConditionType,\
/// AppliedStatus,AutoshiftAppliedStatus,ShiftType,PracticeRunOutcome,\
/// ConflictExceptionReason,ValidationExceptionReason")`). The pair is a property of the
/// SERVICE's own enumeration rather than of one request, so it is the same for every
/// member that reaches the shape and for every operation that takes one: ARC names the
/// zonal-shift status expired-first, not in the order the model declares, and a refusal
/// about any member of that shape (`ListZonalShifts.status` and the status of a shift a
/// read reports) names it that way.
///
/// The other enumeration the service names its own way — the practice-run control
/// condition's `type`, whose set carries an alarm source the public model does not publish
/// — is not restated here: the service ADMITS that token, so the set is declared where the
/// shape is (`crate::ops::types::control_condition_types`) and the walk refuses a value
/// against the admitted set already.
const NAMED_BY_THE_SERVICE: [(&[&str], &[&str]); 1] = [(
    &["ACTIVE", "EXPIRED", "CANCELED"],
    &["EXPIRED", "ACTIVE", "CANCELED"],
)];

/// The admissible set a refusal states for an enumerated member whose model-declared set
/// is `declared`: the set ARC names for it, which for every enum but the one in
/// [`NAMED_BY_THE_SERVICE`] is the model's own set in its declaration order.
fn advertised(declared: &[String]) -> Vec<String> {
    for (model_names, service_names) in NAMED_BY_THE_SERVICE {
        if declared
            .iter()
            .map(String::as_str)
            .eq(model_names.iter().copied())
        {
            return service_names.iter().map(|value| value.to_string()).collect();
        }
    }
    declared.to_vec()
}

/// Whether a clause about this violation states the value the request carried.
///
/// ARC states two subjects, and which one it states follows from WHAT the refused value is
/// — both halves being properties of the input's SHAPES rather than of one request, so the
/// answer is the same for every request that reaches that member and every operation that
/// takes one. A value is quoted back only where BOTH hold:
///
/// * the member is reached THROUGH ANOTHER SHAPE — an element of a collection, or a member
///   of a structure inside the input — which is what makes the value name the one element
///   among several that was refused. A member of the operation's OWN input shape, bound to
///   a URI label, to a query parameter or read from the top level of the body, is stated by
///   POSITION ALONE whatever it held (`zonalShiftId` and `expiresIn` against their
///   `@pattern`, `status` against an enum's value set, `maxResults` against its `@range`).
///   The dotted path the constraint walk reports is what separates the two: a member of
///   the input shape is a single segment, and a member reached through a collection or a
///   nested structure names every step taken to it (`outcomeAlarms.<index>.member.type`);
/// * the value is a token of an ENUMERATED set — one of the values the service publishes
///   for that member — rather than text or a number the caller composed. ARC refuses a
///   control condition's `type` with the token the request wrote there; the free-form
///   `alarmIdentifier` beside it, refused for its LENGTH at either end of the bound, is
///   stated by position alone, and so is every other value a caller writes out.
fn quotes_the_value(violation: &Violation) -> bool {
    violation.path.contains('.') && matches!(violation.kind, ViolationKind::EnumValue(_))
}

/// Whether a clause about a member that holds `value` would state the value the REQUEST
/// sent, rather than a shortened rendering of it.
///
/// ARC states the value it refused or it states none: a value too long to appear in the
/// clause is left out of it altogether — `Value at '<path>'` — and never cut down to a
/// prefix and a byte count, which is text no caller sent and no AWS message carries. Which
/// of the two the walk handed over is read by the workspace's one reader of that question
/// ([`::service_common::validation::named_byte_count`], which answers the elision's own
/// byte count), so this service cannot drift from the ceiling the walk elides at.
fn states_the_whole_value(value: &str) -> bool {
    ::service_common::validation::named_byte_count(value).is_none()
}

/// The same violation with its subject decided by the refused member's position, a
/// `@pattern` reported unanchored and an enum's admissible set stated as the set the
/// service names; every other class is untouched, so the requirement each one words stays
/// the framework's.
fn as_stated(violation: &Violation) -> Violation {
    let kind = match &violation.kind {
        ViolationKind::Pattern(pattern) => ViolationKind::Pattern(unanchored(pattern).to_string()),
        ViolationKind::EnumValue(declared) => ViolationKind::EnumValue(advertised(declared)),
        other => other.clone(),
    };
    Violation {
        path: violation.path.clone(),
        kind,
        value: violation.value.clone(),
        // `Value at '<member>'` — the subject that names the position and nothing the
        // member held — is the form the framework renders for a value it is told not to
        // echo, so a violation ARC states by position alone is restated as one, whether it
        // is one ARC states by position (its member's own) or one whose value the clause
        // could not state in full ([`states_the_whole_value`]). A member the request
        // OMITTED carries no value at all and keeps `Value null at …`, which is the absence
        // rather than a withheld value.
        sensitive: violation.sensitive
            || violation.value.as_deref().is_some_and(|value| {
                !quotes_the_value(violation) || !states_the_whole_value(value)
            }),
    }
}

/// One violation's clause as ARC states it: the framework's own clause — which states the
/// position alone or quotes the submitted value back between `Value ` and ` at ` as
/// [`quotes_the_value`] decides, and states `Value null` for a member the request left out
/// — over the violation this service restates ([`as_stated`]).
fn clause(violation: &Violation) -> String {
    as_stated(violation).message()
}

/// `violations` as this service states them, or `None` when there is nothing to state.
///
/// The envelope is the framework's own
/// ([`aws_smithy_schema_server::constraints::envelope`]): the violation count, then the
/// clauses joined by `"; "`. It is rebuilt here rather than post-processed because the
/// CLAUSES are this service's, and because rewriting a whole rendered envelope once per
/// violation would cost the product of the two — both of which a request controls
/// through the number of members it puts outside their constraints. Each clause is
/// touched exactly once, so the wording is linear in what the walk collected (which the
/// framework caps at 100 violations and 256 echoed characters each).
fn stated(violations: &[Violation]) -> Option<String> {
    match violations {
        [] => None,
        [only] => Some(format!("1 validation error detected: {}", clause(only))),
        many => Some(format!(
            "{} validation errors detected: {}",
            many.len(),
            many.iter().map(clause).collect::<Vec<_>>().join("; ")
        )),
    }
}

/// The `com-amazonaws-arczonalshift-percdataplane` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The protocol `override_protocol` serves every request in. Built once, here, because
    /// the seam hands back a reference borrowed from `&self`.
    protocol: ZonalShiftRestJson,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
            protocol: ZonalShiftRestJson::new(),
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

    fn override_protocol(&self) -> Option<&dyn ServerHttpProtocol> {
        // The model's own protocol in every respect but two, each of which is this
        // service's over the answers it WRITES: the document of a failure whose error shape
        // this service answers from the layer in front of its operations — the access
        // denial, see "How this service answers an access denial" in the module docs — and
        // the qualified form a failure names its error shape in ([`served_protocol`]). A
        // request's OPERATION is still resolved through the generated entry's own protocol,
        // so this one carries no routes.
        Some(&self.protocol)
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
        let _ = req;
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it. ARC states such a refusal in the framework's own envelope and clause
        // — with the clause's subject decided by the refused member's position, a
        // `@pattern` reported without its anchors and an enum's admissible set stated as
        // the set the service names; see "How this service words a refusal" in the module
        // docs. The code
        // stays `ValidationException`, which is both what the framework would answer and
        // the shape this service's model declares (`@httpError` 400), because a client
        // branches on the code and `Refused` replaces the code and the message together.
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: VALIDATION_EXCEPTION.to_string(),
                message: stated(violations)?,
            }),
            // Authentication is the framework's to word: the request never reached an
            // operation, so there is nothing of this service's own to say about it.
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
}

#[cfg(test)]
mod tests {
    use super::{advertised, clause, quotes_the_value, stated, unanchored};
    use smithy_server_runtime::{Violation, ViolationKind};

    /// The anchoring a model spells a `@pattern` with is dropped only when the `^…$`
    /// pair brackets the WHOLE expression; every other form is the expression itself and
    /// is reported as the model writes it. The two anchored rows are this service's own
    /// patterns (`ZonalShiftId`, `ExpiresIn`); the rest are the forms the rule has to
    /// leave alone, which this service's model does not happen to contain.
    #[test]
    fn a_pattern_loses_only_a_whole_expression_anchor_pair() {
        let cases = [
            ("an anchored character class", "^[A-Za-z0-9-]+$", "[A-Za-z0-9-]+"),
            (
                "an anchored group sequence",
                "^([1-9][0-9]*)(m|h)$",
                "([1-9][0-9]*)(m|h)",
            ),
            ("anchored at the start only", "^arn:", "^arn:"),
            ("anchored at the end only", "[0-9]+$", "[0-9]+$"),
            ("no anchor at all", r"\d{3}", r"\d{3}"),
            ("a fully anchored alternation", "^a$|^b$", "^a$|^b$"),
            ("an escaped trailing dollar", r"^cost\$", r"^cost\$"),
            (
                "an escaped dollar before the anchor",
                r"^cost\\$",
                r"cost\\",
            ),
            ("the empty expression", "", ""),
        ];
        for (case, modelled, expected) in cases {
            let actual = unanchored(modelled);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A violation about a member of the input shape states its position alone; one about
    /// an enumerated member reached through a collection quotes that element's token; one
    /// about a free-form member reached the same way states its position alone too; one
    /// about a member the request omitted keeps the framework's `Value null at …`. The
    /// count and the joining are the framework's.
    #[test]
    fn a_clause_states_the_value_only_where_it_is_an_enumerated_token_inside_a_shape() {
        let outside_pattern = Violation {
            path: "zonalShiftId".to_string(),
            kind: ViolationKind::Pattern("^[A-Za-z0-9-]+$".to_string()),
            value: Some("bad_id_1".to_string()),
            sensitive: false,
        };
        let inside_a_collection = Violation {
            path: "outcomeAlarms.1.member.type".to_string(),
            kind: ViolationKind::EnumValue(vec![
                "CARNAVAL".to_string(),
                "CLOUDWATCH".to_string(),
            ]),
            value: Some("BOGUS_TYPE".to_string()),
            sensitive: false,
        };
        let absent = Violation {
            path: "comment".to_string(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };
        let free_form_inside_a_collection = Violation {
            path: "outcomeAlarms.1.member.alarmIdentifier".to_string(),
            kind: ViolationKind::MaxLength(1024),
            value: Some("a".repeat(260)),
            sensitive: false,
        };
        assert_eq!(
            clause(&outside_pattern),
            "Value at 'zonalShiftId' failed to satisfy constraint: Member must satisfy \
             regular expression pattern: [A-Za-z0-9-]+",
            "a member of the input shape is stated by position alone, with the pattern \
             unanchored"
        );
        assert_eq!(
            clause(&inside_a_collection),
            "Value 'BOGUS_TYPE' at 'outcomeAlarms.1.member.type' failed to satisfy \
             constraint: Member must satisfy enum value set: [CARNAVAL, CLOUDWATCH]",
            "an element's value names which element was refused"
        );
        assert_eq!(
            clause(&free_form_inside_a_collection),
            "Value at 'outcomeAlarms.1.member.alarmIdentifier' failed to satisfy constraint: \
             Member must have length less than or equal to 1024",
            "a value the caller composed is stated nowhere"
        );
        assert_eq!(
            clause(&absent),
            "Value null at 'comment' failed to satisfy constraint: Member must not be null",
            "an absent member carried no value at all"
        );
        assert_eq!(stated(&[]), None, "nothing to state");
        assert_eq!(
            stated(std::slice::from_ref(&outside_pattern)).as_deref(),
            Some(
                "1 validation error detected: Value at 'zonalShiftId' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: [A-Za-z0-9-]+"
            ),
            "one violation takes the singular envelope"
        );
        assert_eq!(
            stated(&[outside_pattern, absent]).as_deref(),
            Some(
                "2 validation errors detected: Value at 'zonalShiftId' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: \
                 [A-Za-z0-9-]+; Value null at 'comment' failed to satisfy constraint: Member \
                 must not be null"
            ),
            "several violations are counted and joined"
        );
    }

    /// The subject a clause states follows from what the refused value IS: a token of an
    /// enumerated set inside another shape is quoted back, and every other value — a
    /// member of each operation's own input shape, bound to a URI label, a query parameter
    /// or the body, and the free-form `alarmIdentifier` beside a control condition's
    /// `type` — is stated by position alone.
    #[test]
    fn the_subject_follows_what_the_refused_value_is() {
        let enumerated = || {
            ViolationKind::EnumValue(vec!["CARNAVAL".to_string(), "CLOUDWATCH".to_string()])
        };
        let cases: [(&str, &str, ViolationKind, bool); 10] = [
            ("a URI label", "zonalShiftId", ViolationKind::MinLength(6), false),
            ("a query parameter", "status", enumerated(), false),
            (
                "a paging query parameter",
                "maxResults",
                ViolationKind::MaxValue("100".to_string()),
                false,
            ),
            (
                "a top-level body member",
                "expiresIn",
                ViolationKind::Pattern("([1-9][0-9]*)(m|h)".to_string()),
                false,
            ),
            (
                "another top-level body member",
                "resourceIdentifier",
                ViolationKind::MinLength(8),
                false,
            ),
            (
                "an enumerated member of a collection element",
                "outcomeAlarms.1.member.type",
                enumerated(),
                true,
            ),
            (
                "an enumerated member of a later collection element",
                "blockingAlarms.10.member.type",
                enumerated(),
                true,
            ),
            (
                "a free-form member of a collection element, above its bound",
                "outcomeAlarms.1.member.alarmIdentifier",
                ViolationKind::MaxLength(1024),
                false,
            ),
            (
                "a free-form member of a collection element, below its bound",
                "blockingAlarms.3.member.alarmIdentifier",
                ViolationKind::MinLength(8),
                false,
            ),
            (
                "the collection member itself",
                "outcomeAlarms",
                ViolationKind::MinLength(1),
                false,
            ),
        ];
        for (case, path, kind, expected) in cases {
            let violation = Violation {
                path: path.to_string(),
                kind,
                value: Some("whatever the request held".to_string()),
                sensitive: false,
            };
            let actual = quotes_the_value(&violation);
            assert_eq!(
                actual, expected,
                "case {case:?} ({path}): expected quotes_the_value {expected}, got {actual}"
            );
        }
    }

    /// Every enum this service's model declares, as a refusal states its set: the model's
    /// values in the model's declaration order, except the zonal-shift status, which ARC
    /// names expired-first. The control-condition type is declared with the set the service
    /// ADMITS, so a refusal about it states that set unchanged. The declared rows are quoted
    /// from the model
    /// (`smithy_query(query="shape", shape="ZonalShiftStatus,AutoshiftExecutionStatus,\
    /// ZonalAutoshiftStatus,AutoshiftObserverNotificationStatus,ControlConditionType,\
    /// AppliedStatus,ShiftType,PracticeRunOutcome")`), and cover enums no refusal recorded
    /// from this service has named.
    #[test]
    fn an_enum_set_is_the_models_except_the_one_the_service_names_itself() {
        let cases: [(&str, &[&str], &[&str]); 8] = [
            (
                "ZonalShiftStatus",
                &["ACTIVE", "EXPIRED", "CANCELED"],
                &["EXPIRED", "ACTIVE", "CANCELED"],
            ),
            (
                "ControlConditionType",
                &["CARNAVAL", "CLOUDWATCH"],
                &["CARNAVAL", "CLOUDWATCH"],
            ),
            (
                "AutoshiftExecutionStatus",
                &["ACTIVE", "COMPLETED"],
                &["ACTIVE", "COMPLETED"],
            ),
            (
                "ZonalAutoshiftStatus",
                &["ENABLED", "DISABLED"],
                &["ENABLED", "DISABLED"],
            ),
            (
                "AutoshiftObserverNotificationStatus",
                &["ENABLED", "DISABLED"],
                &["ENABLED", "DISABLED"],
            ),
            (
                "AppliedStatus",
                &["APPLIED", "NOT_APPLIED"],
                &["APPLIED", "NOT_APPLIED"],
            ),
            (
                "ShiftType",
                &[
                    "ZONAL_SHIFT",
                    "PRACTICE_RUN",
                    "FIS_EXPERIMENT",
                    "ZONAL_AUTOSHIFT",
                ],
                &[
                    "ZONAL_SHIFT",
                    "PRACTICE_RUN",
                    "FIS_EXPERIMENT",
                    "ZONAL_AUTOSHIFT",
                ],
            ),
            (
                "PracticeRunOutcome",
                &[
                    "FAILED",
                    "INTERRUPTED",
                    "PENDING",
                    "SUCCEEDED",
                    "CAPACITY_CHECK_FAILED",
                ],
                &[
                    "FAILED",
                    "INTERRUPTED",
                    "PENDING",
                    "SUCCEEDED",
                    "CAPACITY_CHECK_FAILED",
                ],
            ),
        ];
        for (case, declared, expected) in cases {
            let declared: Vec<String> = declared.iter().map(|v| v.to_string()).collect();
            let actual = advertised(&declared);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
