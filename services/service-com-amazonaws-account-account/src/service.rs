// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-account-account` service: how it claims requests and how it words the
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
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    Refused, ServerHttpProtocol, Service, Violation, ViolationKind,
};
use std::sync::Arc;

/// The refusal this service answers when the member naming what a call acts on
/// carries a value that names no such target at all — an authorization refusal,
/// decided before the request is admitted.
mod target_authorization;

/// The error code Account answers an input-constraint violation with: the modeled
/// `ValidationException`, which this service declares as a common error with
/// `@error("client")` and `@httpError(400)` (the framework's own default code for a
/// refusal, restated here because `override_refusal` replaces code and message
/// together).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One `@pattern` violation as Account states it: the violated ECMA-262 expression
/// and the input string that did not match it, and nothing else — no member name,
/// no path, no count. Account validates a request against the JSON-Schema form of
/// its model, so a refusal reports the regex and the subject, not the Coral-style
/// `Value '<v>' at '<member>' failed to satisfy constraint: ...` clause the
/// framework words by default.
///
/// The expression is the `@pattern` verbatim, anchors included, because that is the
/// expression the value was tested against. `None` for anything that is not a
/// pattern violation, which lets [`refusal_clause`] try the other clauses this
/// service words.
fn pattern_clause(violation: &Violation) -> Option<String> {
    let ViolationKind::Pattern(regex) = &violation.kind else {
        return None;
    };
    // A pattern violation always carries the value it tested; a violation without
    // one (an absent member) is not a pattern violation at all.
    let value = violation.value.as_deref()?;
    Some(service_common::validation_message::pattern_mismatch(
        regex, value,
    ))
}

/// One ABSENT `@required` member as Account states it: that the object did not carry
/// every property its schema requires, and which property it left out — again in the
/// JSON-Schema voice, naming no member path and no count.
///
/// The property is named the way the request would have had to spell it, which is the
/// name the model DECLARES for that member: every member of this service's model is
/// declared in Pascal case and carries no `jsonName`
/// (`smithy_query(query="operation", operation="…")` over this service's operations
/// and `smithy_query(query="shape", shape="ContactInformation")` for the nested ones),
/// while the framework reports a member at a dotted lowerCamel PATH
/// (`aws_smithy_schema_server::constraints::path` lowercases the first character of
/// each member name). The declared name is therefore the LAST segment of that path
/// with its first character restored to upper case — the one segment that names the
/// absent property itself rather than the objects it sits in.
///
/// `None` for anything that is not an absent required member, which lets
/// [`refusal_clause`] try the other clauses this service words.
///
/// The finding states a LIST of properties because that is the form it has, but the
/// list holds one name: absence is found while READING the request, and that read
/// stops at the first property it misses, so one refusal carries one absent member
/// however many the body left out.
fn missing_property_clause(violation: &Violation) -> Option<String> {
    if !matches!(violation.kind, ViolationKind::MissingRequiredMember) {
        return None;
    }
    let declared = declared_property_name(violation.path.as_str())?;
    Some(service_common::validation_message::missing_required_properties(&[declared]))
}

/// The name the model declares for the member a violation path ends at: its last
/// segment with the first character upper-cased again. `None` for a path with no
/// segment to name (an empty path), since there is then no property to report.
fn declared_property_name(path: &str) -> Option<String> {
    let segment = path.split('.').next_back()?;
    let mut characters = segment.chars();
    let first = characters.next()?;
    Some(first.to_uppercase().chain(characters).collect())
}

/// One `@range` violation as Account states it: that the number is outside the bound
/// its schema declares, which bound that is, and the number the request carried.
///
/// Two templates, because being above the maximum and being below the minimum are two
/// findings: the maximum is reported as `numeric instance is greater than the required
/// maximum (…)` and the minimum as `numeric instance is lower than the required
/// minimum (…)`. The bound is the one the model declares and the found number is the
/// one the request sent, so the whole clause is derived from the model and the request.
///
/// `None` for anything that is not a `@range` violation, and for one whose value the
/// refusal does not carry: the number found is half of the finding, so there is no
/// stating it without the value.
fn range_clause(violation: &Violation) -> Option<String> {
    let found = violation.value.as_deref()?;
    match &violation.kind {
        ViolationKind::MaxValue(max) => Some(
            service_common::validation_message::numeric_above_maximum(found, max),
        ),
        ViolationKind::MinValue(min) => Some(
            service_common::validation_message::numeric_below_minimum(found, min),
        ),
        _ => None,
    }
}

/// The whole `ValidationException` message for the violations a HANDLER's own
/// constraint walk found, worded exactly as [`refusal_message`] words the
/// boundary's.
///
/// A handler needs this where it applies a constraint the model declares on a
/// SIBLING member (an email-address expression, say, which this model declares
/// on one of its two address members): the refusal it words then reads like the
/// boundary's refusal of that member, because it IS the same sentence about the
/// same expression, down to how the subject is echoed. `None` means there is
/// nothing to refuse — no violation — or that the violation is of a class this
/// service has no wording for, which is the same answer [`override_refusal`]
/// gives for it.
pub(crate) fn constraint_refusal_message(violations: &[Violation]) -> Option<String> {
    refusal_message(violations)
}

/// How one of the two `@length` findings is worded: the subject, the length it
/// was measured at and the bound it missed.
type LengthFinding = fn(&str, usize, i64) -> String;

/// One `@length` violation as Account states it: the subject, its own length and
/// the bound the constraint admits — `string "<value>" is too long (length:
/// <len>, maximum allowed: <max>)` past the maximum and `string "<value>" is too
/// short (length: <len>, required minimum: <min>)` below the minimum — in the
/// same JSON-Schema voice as [`pattern_clause`], naming neither the member nor
/// its path. Every element of it is derived from the request and the modelled
/// bound, so the clause is a rule and not a recorded constant.
///
/// Two templates, because being below the minimum and being above the maximum
/// are two findings; the bound each states is the one the model declares for
/// that member, exactly as [`range_clause`] states a `@range` bound.
///
/// `length` is the length the `@length` trait itself counts, which for a string
/// is its CHARACTER count, not its byte count.
///
/// The clause says `string` because every `@length`-constrained INPUT member
/// this service models targets a string shape (`AccountName`, `Name`, `Title`,
/// `EmailAddress`, `PhoneNumber`, `PrimaryEmailAddress`, `NextToken` and the
/// `ContactInformation` members, per
/// `smithy_query(query="operation", operation="…")` over this service's
/// operations; its one input list, `RegionOptStatusContains`, carries no
/// `@length`). Should a non-string bound ever appear, it reaches this seam
/// indistinguishable from a string one, so the wording is kept to what the model
/// actually holds.
///
/// `None` for anything that is not a `@length` violation, and `None` for an
/// echo that is an ELISION of the submitted value rather than the value itself
/// — a prefix plus the marker naming its byte count, which
/// `service_common::validation::named_byte_count` reads — because then neither
/// the subject nor its length is the caller's.
fn length_clause(violation: &Violation) -> Option<String> {
    // The sentence the broken bound is stated with, and the bound itself: the
    // framework records whichever bound the value missed, and `@length` reports
    // at most one of them for a value.
    let (state, bound): (LengthFinding, i64) = match &violation.kind {
        ViolationKind::MinLength(min) => {
            (service_common::validation_message::string_too_short, *min)
        }
        ViolationKind::MaxLength(max) => {
            (service_common::validation_message::string_too_long, *max)
        }
        _ => return None,
    };
    let value = violation.value.as_deref()?;
    if service_common::validation::named_byte_count(value).is_some() {
        return None;
    }
    Some(state(value, value.chars().count(), bound))
}

/// Where the finding for one violated constraint sits among the findings of ONE
/// request: Account's validator holds them by the JSON-Schema keyword each finding
/// states — the keywords of the schema the request was read against — and states
/// the keyword groups in the order below, `enum`, `maxLength`, `minLength`,
/// `maximum`, `minimum`, `pattern`, then `required`.
///
/// An explicit position rather than the spelling of the keyword, so adding or
/// renaming one cannot silently reorder a message.
///
/// The positions of every keyword but `enum` are read off refusals stating two
/// findings at once. No refusal states an enumerated-type finding BESIDE another
/// keyword's — a value outside an enumerated type is refused on its own in every
/// recording of this service — so `enum` is given the position that leaves the
/// order of the others exactly as they were observed.
///
/// Last for a violation class this service words no finding for; such a refusal
/// declines whole ([`refusal_message`]), so the position it would be stated at is
/// never read.
fn finding_position(kind: &ViolationKind) -> u8 {
    match kind {
        ViolationKind::EnumValue(_) => 0,
        ViolationKind::MaxLength(_) => 1,
        ViolationKind::MinLength(_) => 2,
        ViolationKind::MaxValue(_) => 3,
        ViolationKind::MinValue(_) => 4,
        ViolationKind::Pattern(_) => 5,
        ViolationKind::MissingRequiredMember => 6,
        _ => u8::MAX,
    }
}

/// One enumerated-type violation as Account states it: the value the request
/// carried and every value the type admits, in the order the MODEL declares
/// them — in the same JSON-Schema voice as [`pattern_clause`] and
/// [`length_clause`], naming neither the member nor its path, and so naming
/// neither the position of an offending list ELEMENT nor the collection step
/// that reaches it.
///
/// The value set is the one the violation carries, which the validating walk
/// read off that member's own schema, so the finding lists the type as its
/// definition reads and no table here can drift from the model.
///
/// `None` for anything that is not an enumerated-type violation, and for one
/// whose value the refusal does not carry: the value found is half of the
/// finding, so there is no stating it without the value.
fn enum_clause(violation: &Violation) -> Option<String> {
    let ViolationKind::EnumValue(admitted) = &violation.kind else {
        return None;
    };
    let value = violation.value.as_deref()?;
    Some(service_common::validation_message::enum_value_not_found(
        value, admitted,
    ))
}

/// The reason Account states for ONE violation, or `None` for a violation class
/// this service has no wording for.
fn refusal_clause(violation: &Violation) -> Option<String> {
    pattern_clause(violation)
        .or_else(|| length_clause(violation))
        .or_else(|| missing_property_clause(violation))
        .or_else(|| range_clause(violation))
        .or_else(|| enum_clause(violation))
}

/// The `ValidationException` message for a refusal every one of whose violations
/// Account words itself: the bracketed list of the findings, one per violated
/// constraint.
///
/// The brackets are the list itself — a single violation reads
/// `[ECMA 262 regex "..." does not match input string "..."]` — so a request that
/// violates two constraints states both reasons inside the one pair of brackets.
///
/// The findings are stated in the order Account's validator holds them, which is
/// NOT the order the validating walk found them in: they are grouped by the
/// schema keyword each states ([`finding_position`]) rather than by the member
/// they came from, and within one keyword they are ordered by the finding itself.
/// So a request whose one member is both too short and outside its expression, and
/// whose other member is outside its own expression, states the length finding
/// first and then BOTH expression findings — the two members' expression findings
/// together, not each member's findings together. The GROUPING is what a refusal
/// stating a length finding between two members' expression findings shows; the
/// order WITHIN one keyword is read off the same refusal, where the two expression
/// findings are stated in the order their expressions sort in rather than the order
/// their members are declared in.
///
/// `None` declines the refusal: either it holds no violation at all, or at least
/// one of them is of a class this service has no wording for (see
/// [`refusal_clause`]), and a message half in one service's voice and half in
/// another's is worse than the framework's consistent default.
fn refusal_message(violations: &[Violation]) -> Option<String> {
    if violations.is_empty() {
        return None;
    }
    let mut held: Vec<(u8, String)> = violations
        .iter()
        .map(|violation| {
            refusal_clause(violation).map(|clause| (finding_position(&violation.kind), clause))
        })
        .collect::<Option<Vec<_>>>()?;
    held.sort();
    let clauses: Vec<String> = held.into_iter().map(|(_, clause)| clause).collect();
    Some(service_common::validation_message::bracketed_findings(
        &clauses,
    ))
}

/// The `com-amazonaws-account-account` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same modelled operations the generated table holds, each wrapped in
    /// [`StatedPerOperation`] so a refused request is worded the way this service words
    /// it — including the input string a clause quotes, which only a reading of the
    /// REQUEST can state. Keyed by the routing key the protocol resolves (the key the
    /// generated table uses) and built from the SAME shared engine, so a wrapped
    /// operation reads and writes the one store.
    stated: OperationRoutingTable,
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each wrapped in
/// [`StatedPerOperation`] and keyed by its operation shape name — the routing key
/// `ServerProtocol::routing_key` resolves and the generated table is keyed by.
macro_rules! wrap_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(StatedPerOperation::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        let mut stated = OperationRoutingTable::new();
        // EVERY modelled operation (one per file in `src/ops/`), because the rule is the
        // SERVICE's and not one operation's: an operation whose input declares no
        // constraint simply never has a violation to state, which the wrapper reads off
        // that operation's own input schema.
        wrap_operations!(
            stated,
            engine,
            accept_primary_email_update::AcceptPrimaryEmailUpdate,
            delete_alternate_contact::DeleteAlternateContact,
            delete_mpa_configuration::DeleteMpaConfiguration,
            disable_region::DisableRegion,
            enable_region::EnableRegion,
            get_account_information::GetAccountInformation,
            get_alternate_contact::GetAlternateContact,
            get_contact_information::GetContactInformation,
            get_gov_cloud_account_information::GetGovCloudAccountInformation,
            get_mpa_configuration::GetMpaConfiguration,
            get_primary_email::GetPrimaryEmail,
            get_primary_email_update_status::GetPrimaryEmailUpdateStatus,
            get_region_opt_status::GetRegionOptStatus,
            list_regions::ListRegions,
            put_account_name::PutAccountName,
            put_alternate_contact::PutAlternateContact,
            put_contact_information::PutContactInformation,
            put_mpa_configuration::PutMpaConfiguration,
            send_phone_number_verification::SendPhoneNumberVerification,
            start_primary_email_update::StartPrimaryEmailUpdate,
            verify_phone_number::VerifyPhoneNumber,
        );
        Self {
            entry: crate::ServiceDefinition::new(engine),
            stated,
        }
    }
}

/// The COLLECTING half of one operation's refusal, held as the one function pointer
/// that is per operation: the shared walk over that operation's own input reader and
/// schema (`service_common::validation::refusing_violations_with_echoes`), which
/// reads the request once and pairs every violation with how a clause can state the
/// value it is about.
type CollectRefusing =
    fn(
        &dyn ServerHttpProtocol,
        &RtRequest,
    ) -> Vec<(Violation, service_common::validation::SubmittedEcho)>;

/// One modelled operation, served so that a refused request is stated the way Account
/// states it — the violated expression or bound and THE INPUT STRING that broke it.
///
/// NOT generic over the operation: the deciding below is the SERVICE's, identical for
/// every operation it serves, so it is one compiled body holding the one thing that is
/// per operation — that operation's collecting walk, as a function pointer — rather
/// than a copy per operation. The shared wrapper
/// `service_common::quoted_refusals::QuotedRefusals` holds its modes as values for the
/// same reason: a binary that links every service of this workspace carries one copy of
/// each generic body per operation of every service.
///
/// Nothing else is re-implemented. A request this wrapper does not refuse is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle ->
/// serialize, telemetry and every modelled error. The violations come from the framework's
/// own machinery, so this cannot refuse a request the framework's own walk would accept,
/// nor accept one it would refuse.
///
/// Why the wrapper exists at all, rather than `override_refusal` alone: Account's clause
/// QUOTES the value that broke the constraint, and the validating walk drops the value of
/// a member the model marks `@sensitive` (an email address is one) as it records the
/// violation. `override_refusal` is handed the violations alone, so by then the input
/// string is gone; the shared collecting walk here re-reads the request and restores it
/// ([`quoting_the_submitted_value`]). A refusal
/// that still reaches `override_refusal` — one raised for an operation this table does not
/// hold — is worded by the SAME clause builders, so the two paths cannot differ.
struct StatedPerOperation {
    operation: Box<dyn ErasedOperation>,
    collect: CollectRefusing,
    /// The operation's own name ([`Operation::NAME`], the key the generated
    /// routing table uses), which the authorization refusal below names as the
    /// action the request asked for.
    name: &'static str,
}

impl StatedPerOperation {
    /// Wrap one operation, already constructed from the shared engine, beside the
    /// collecting walk of its own input.
    fn new<O: Operation + ErasedOperation + 'static>(operation: O) -> Self {
        Self {
            operation: Box::new(operation),
            collect: service_common::validation::refusing_violations_with_echoes::<O>,
            name: O::NAME,
        }
    }
}

/// `violation` with the value half of its clause restored to the WHOLE value the
/// caller submitted — including a value the validating walk WITHHELD because the
/// member is `@sensitive`.
///
/// Account's findings quote the subject: the input string an expression did not
/// match, the string a bound found too short or too long. Every constrained
/// member of this service's model is `@sensitive`, so a finding restored only as
/// far as the framework's own echo ceiling would state a prefix plus the marker
/// naming the rest for any value past it — wire text AWS never emits, and neither
/// the submitted value nor a string whose length can be stated. The whole value
/// is what the echo holds (`refusing_violations_with_echoes` collects it under
/// `service_common::validation::MAX_RESTORED_ECHO`, the shared ceiling on what one
/// message may quote), so the clause is restored from it.
///
/// A violation the echo bounds declined to render keeps whatever the shared
/// restoration makes of it, which for a value the walk withheld is the framework's
/// own redacted clause.
fn quoting_the_submitted_value(
    violation: Violation,
    echo: &service_common::validation::SubmittedEcho,
) -> Violation {
    let service_common::validation::SubmittedEcho::Rendered(submitted) = echo else {
        return service_common::validation_message::quoting_the_whole_submitted_value(
            violation, echo,
        );
    };
    if !violation.sensitive {
        return service_common::validation_message::quoting_the_whole_submitted_value(
            violation, echo,
        );
    }
    Violation {
        value: Some(submitted.clone()),
        // The value is restored on purpose, so the clause states it: a value a
        // finding quotes is not one the walk withheld.
        sensitive: false,
        ..violation
    }
}

/// Account's wording for every modelled constraint the violations in `collected` report, or
/// `None` when they report none — or when one of them is of a class this service has no
/// wording for, which keeps the framework's whole message exactly as [`refusal_message`]
/// decides for the other path.
///
/// Over violations ALREADY collected, so nothing here names the operation they were found
/// in: the deciding is the service's and is one compiled body, while the collecting is the
/// one function pointer [`StatedPerOperation`] holds per operation. A binary that links
/// every service of this workspace carries one copy of each generic body per operation, so
/// a per-operation copy of work that does not name the operation is code it does not need.
fn stated_over(
    collected: Vec<(Violation, service_common::validation::SubmittedEcho)>,
) -> Option<(Vec<Violation>, Refused)> {
    let violations: Vec<Violation> = collected
        .into_iter()
        .map(|(violation, echo)| quoting_the_submitted_value(violation, &echo))
        .collect();
    let message = refusal_message(&violations)?;
    Some((
        violations,
        Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message,
        },
    ))
}

impl ErasedOperation for StatedPerOperation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The definition is read, used and dropped inside each statement:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            let collected = (self.collect)(svc.definition().protocol(), req);
            // The AUTHORIZATION refusal first: where the member naming what this
            // call acts on carries a value that names no such target, the
            // decision the call needs cannot be taken at all, which AWS answers
            // before it answers anything about the request's form
            // ([`target_authorization`]). Its body is the modelled
            // `AccessDeniedException` at the status that error declares, which
            // the refusal envelope below cannot carry.
            let violations: Vec<Violation> = collected
                .iter()
                .map(|(violation, _)| violation.clone())
                .collect();
            if let Some(response) = target_authorization::refused_target(
                svc.definition().protocol(),
                self.name,
                &violations,
            ) {
                return response;
            }
            let refused = stated_over(collected);
            if let Some((violations, stated)) = refused {
                return svc.definition().refusal_response(
                    ProtocolError::Invalid(violations),
                    Some(stated),
                    req,
                );
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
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
        // Return `Some(op)` to serve a request the model's routing key cannot name
        // correctly; `None` (the default) lets the generated routing table resolve
        // it. `req` is the whole request, so a decision that depends on the body —
        // the `Action` form field on a query protocol, say — is reachable here.
        //
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — wrapped in [`StatedPerOperation`]
        // so a refused request is worded the way this service words it, with the input
        // string its clause quotes. A key the model does not name resolves to `None` here
        // exactly as it does in the generated table, so the router's routing-error path is
        // unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.stated.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // Account states a violation in the JSON-Schema voice its validator
        // speaks, for every constrained member of every operation and at any
        // depth in the input — the message names no member and no path:
        //
        // - a `@pattern` violation as the violated ECMA-262 expression and the
        //   input string that failed it;
        // - a `@length` violation as the subject, its own length and the bound
        //   it missed, one template per bound;
        // - an ABSENT `@required` member as the object missing a property its
        //   schema requires, naming that property as the model declares it;
        // - a `@range` violation as the bound the number is outside of and the
        //   number the request carried, one template per bound;
        // - a value outside an enumerated type as the value the request
        //   carried and every value the type admits.
        //
        // The code stays the modeled `ValidationException` (HTTP 400), which is
        // what the framework would have answered; only the wording changes.
        //
        // Every other refusal — an authentication failure — keeps the
        // framework's wording: nothing records how this service phrases those.
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: VALIDATION_EXCEPTION.to_string(),
                message: refusal_message(violations)?,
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
}
