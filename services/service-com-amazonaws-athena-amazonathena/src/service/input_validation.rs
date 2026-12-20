// SPDX-License-Identifier: CC0-1.0

//! How this service answers a request the framework refused for breaking a MODELLED input
//! constraint — a `@required` member that was absent, or a value outside a declared
//! `@length`, `@range` or `@pattern`.
//!
//! # The rule
//!
//! Such a request is wrong in exactly the way this service's own
//! `InvalidRequestException` states: "something is wrong with the input to the request. For
//! example, a required parameter may be missing or out of range"
//! (`smithy_query(query="shape",shape="InvalidRequestException",model_path="services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json")`),
//! and that shape is bound to EVERY operation of this service (`smithy_query(query="digest")`
//! reports it among the service's `common_errors`), so there is no operation whose input
//! refusal is stated in another shape. It is therefore answered the way every other refusal
//! this service states is: HTTP 400, `__type` `InvalidRequestException`, the refusal CLASS as
//! a code under BOTH names the wire gives it ([`crate::scaffolded::AthenaRefusal`]), and the
//! sentence under the `Message` member the model declares. The class is the one a refusal
//! whose cause is the request itself carries, [`crate::state::ERROR_CODE_INVALID_INPUT`].
//!
//! The SENTENCE is AWS's own validation wording — `N validation error(s) detected: ` over one
//! clause per broken constraint, each naming the member and the requirement — which
//! `service_common::validation_message` renders from the violations the framework hands over,
//! so neither the envelope nor any requirement is spelled here. The renderings below are this
//! service's own, and they are all this file chooses. Each of them is a property of the
//! MEMBER's shape — of the expression or the value set the requirement is about — rather than
//! of one operation, so every member of every operation that reaches one of these shapes is
//! stated alike:
//!
//! * a clause states the member and the requirement it broke and, for the character
//!   constraints this service publishes its refusals of WITH the offending value
//!   ([`PATTERNS_QUOTING_THE_REJECTED_VALUE`]), the value the request carried — where that
//!   value is one a message can carry at all ([`statable_in_a_message`]) — quoted
//!   verbatim and held to the one ceiling a clause of this tree quotes within
//!   (`service_common::validation::quoted_echo`). Every other clause states no value at all;
//! * except for a member that was not there at all, which is stated as `Value null at
//!   '<member>'` — there is a value to state for an absent member, and it is the absence;
//! * a character constraint is quoted as the expression the service PUBLISHES for the member's
//!   shape ([`quoted_pattern`]): the expression inside its whole-value anchors, and for the
//!   ones listed in [`PATTERNS_PUBLISHED_AS_DECLARED`] the expression as written;
//! * a requirement the service applies to a member that the framework's walk never measured is
//!   stated BESIDE the modelled requirements the same member broke
//!   ([`with_published_expression_clauses`]), so a request breaking both is told both rather
//!   than only the one the walk reached;
//! * the clauses of ONE member run the member's EXPRESSION first and its bounds after
//!   (`service_common::validation_message::in_pattern_first_order`): the expression is the
//!   shape of the value and every other requirement is a bound on it;
//! * the value set of an enumerated type is listed in the order the front door's own hash
//!   table over those values is walked
//!   (`service_common::validation_message::in_hashed_enum_order`) rather than in the order the
//!   model declares them: the values are held keyed on their own text, so the set is
//!   enumerated out of that table. For `EncryptionOption`, declared `SSE_S3`, `SSE_KMS`,
//!   `CSE_KMS` (`smithy_query(query="shape",shape="EncryptionOption")`), that is `CSE_KMS`,
//!   `SSE_KMS`, `SSE_S3`. A set the service PUBLISHES in an order and a membership of its own
//!   is listed as it publishes it ([`STATED_ENUM_VALUE_SETS`]), which decides the words of the
//!   clause and never which values the member admits;
//! * a constraint one ELEMENT of a list broke is stated at the LIST MEMBER, carrying the
//!   element shape's WHOLE declared constraint set nested inside `Member must satisfy
//!   constraint: [ … ]` — never at the `<member>.<position>.member` path the walk reports it
//!   at, and never the one constraint that happened to fail. The set is a property of the
//!   MODEL rather than of one request (a refusal carries only what the value broke), so it is
//!   read off this service's own operation input schemas ([`INPUT_SCHEMAS`]), where codegen
//!   attaches a collection member's element constraints. Two offending elements of one list,
//!   and two constraints of one element, are therefore ONE validation error about one member.
//!   A constraint on the list ITSELF (its `@length`) keeps its own clause and its own path.
//!
//! One kind of broken bound is NOT stated in that envelope at all: a bound the service also
//! states as a RULE of its own is reported as that rule, in the service's own sentence for it
//! ([`own_sentence`]), which is the one place that choice is made — a clause stated that way is
//! not also stated as a numeric requirement in the envelope. A client is told what it must do
//! differently, and it is told the same thing whether the framework measured the value against
//! the model's bound or a handler measured it against the rule.
//!
//! And one bound is stated in that envelope against a DIFFERENT number from the one the
//! framework measured: where the service's own bound on a member is not the modelled one, the
//! clause names the service's ([`at_requested_capacity_bound`]), because a bound a client is
//! told to satisfy is the one the service applies.
//!
//! # Why two seams
//!
//! The framework refuses the request before any handler runs, and asks this service for the
//! words through `Service::override_refusal`. That seam chooses the error CODE and the
//! sentence and nothing else: the body it is rendered into is the framework's own synthetic
//! shape, whose single member is spelled `message`, so a body built there carries neither the
//! `Message` member this service's error shapes declare nor any code member. The renderer
//! that writes it (`vendor/smithy-server-runtime/src/pre_dispatch.rs`, one envelope for every
//! service) is agent-immutable.
//!
//! So the words are chosen at that seam ([`stated_refusal`]) and the BODY is completed at the
//! one seam that sees a whole rendered response — the operation wrapper
//! `Service::override_operation` hands back ([`REFUSAL_BODY`]), which serves the operation the
//! routing table names and so leaves the whole deserialize → validate → handle → serialize
//! walk, every status and every code to the framework. Neither the plumbing nor the renaming
//! is this service's own: they are `service_common::restated_refusal` and
//! `service_common::error_detail_member`.
//!
//! Only a body the FRAMEWORK rendered is completed. An error a handler returned is serialized
//! from [`crate::scaffolded::ATHENA_REFUSAL_SCHEMA`], so it already carries its `Message` and
//! both code members and is answered byte for byte as that renderer wrote it — as is a
//! success, a refusal of another class (the metastore's `MetadataException`, the IAM layer's
//! `AccessDeniedException`) and the scaffold's own 501. Both halves of the completion are
//! `service_common::error_detail_member`'s: the member a sentence travels in, and a member
//! only the service knows the value of.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use service_common::restated_refusal::RestatedRefusalOperation;
use smithy_server_runtime::{Refusal, Refused};

use crate::scaffolded::INVALID_REQUEST_EXCEPTION;
use crate::state::ERROR_CODE_INVALID_INPUT;

/// The body member the FRAMEWORK's own refusal renderer writes a sentence in: the member of
/// the synthetic shape it builds a pre-handler refusal from.
const RENDERED_MESSAGE_MEMBER: &str = "message";

/// The body member this service's error shapes declare their sentence in — `Message` on
/// `InvalidRequestException`, as on every error shape of this model, with no `@jsonName`, so
/// an awsJson1_1 body carries it under that Smithy name.
const MODELLED_MESSAGE_MEMBER: &str = "Message";

/// The member the model declares the refusal class under.
const ATHENA_ERROR_CODE_MEMBER: &str = "AthenaErrorCode";

/// The second name the wire gives that same class, which a client also reads it under (see
/// [`crate::scaffolded::AthenaRefusal`]).
const ERROR_CODE_MEMBER: &str = "ErrorCode";

/// The member every operation that requests provisioned capacity declares the amount under,
/// as a violation's path spells it: the lowerCamel of `TargetDpus`
/// (`aws_smithy_schema_server::constraints::path::member`), which both
/// `CreateCapacityReservation` and `UpdateCapacityReservation` target at `TargetDpusInteger`
/// and its `@range`.
const TARGET_DPUS_MEMBER: &str = "targetDpus";

/// The member every operation that PAGES declares the page size under, as a violation's path
/// spells it: the lowerCamel of `MaxResults`
/// (`aws_smithy_schema_server::constraints::path::member`). Which bound a clause about it
/// carries is what tells the pages of this service apart ([`query_results_page_sentence`]).
const MAX_RESULTS_MEMBER: &str = "maxResults";

/// The member `StartCalculationExecution` declares the code a calculation runs under, as a
/// violation's path spells it: the lowerCamel of `CodeBlock`
/// (`aws_smithy_schema_server::constraints::path::member`), the member whose `@length`
/// refusal this service publishes WITH the value that broke it
/// ([`LENGTHS_QUOTING_THE_REJECTED_VALUE`]).
const CODE_BLOCK_MEMBER: &str = "codeBlock";

/// Every operation INPUT shape of this service, as the schemas codegen derives from the
/// Smithy model.
///
/// What they are read for: a constraint one ELEMENT of a list broke is stated at the list
/// member carrying the element shape's WHOLE declared set, and that set is a property of the
/// model rather than of one request — a refusal carries only the constraints a value actually
/// broke. Codegen attaches a collection member's element constraints to that member's schema,
/// which is where the shared rendering reads them and where the walk read them to refuse the
/// request.
///
/// ALL of them, not the ones one refusal happens to name: the rule holds for every
/// constrained collection of every operation. `grep -h 'super::types::.*_INPUT_SCHEMA'
/// src/ops/*.rs` names exactly these, one per operation file; one missing from this list is
/// not a wrong clause, only a clause stating the constraint that failed at the element's own
/// path.
const INPUT_SCHEMAS: &[&::aws_smithy_schema::Schema] = {
    use crate::ops::types;

    &[
        types::BATCH_GET_NAMED_QUERY_INPUT_SCHEMA,
        types::BATCH_GET_PREPARED_STATEMENT_INPUT_SCHEMA,
        types::BATCH_GET_QUERY_EXECUTION_INPUT_SCHEMA,
        types::CANCEL_CAPACITY_RESERVATION_INPUT_SCHEMA,
        types::CREATE_CAPACITY_RESERVATION_INPUT_SCHEMA,
        types::CREATE_DATA_CATALOG_INPUT_SCHEMA,
        types::CREATE_NAMED_QUERY_INPUT_SCHEMA,
        types::CREATE_NOTEBOOK_INPUT_SCHEMA,
        types::CREATE_PREPARED_STATEMENT_INPUT_SCHEMA,
        types::CREATE_PRESIGNED_NOTEBOOK_URL_INPUT_SCHEMA,
        types::CREATE_SYSTEM_TABLE_CONFIGURATION_INPUT_SCHEMA,
        types::CREATE_WORK_GROUP_INPUT_SCHEMA,
        types::DELETE_CAPACITY_RESERVATION_INPUT_SCHEMA,
        types::DELETE_DATA_CATALOG_INPUT_SCHEMA,
        types::DELETE_NAMED_QUERY_INPUT_SCHEMA,
        types::DELETE_NOTEBOOK_INPUT_SCHEMA,
        types::DELETE_PREPARED_STATEMENT_INPUT_SCHEMA,
        types::DELETE_SYSTEM_TABLE_CONFIGURATION_INPUT_SCHEMA,
        types::DELETE_WORK_GROUP_INPUT_SCHEMA,
        types::EXPORT_NOTEBOOK_INPUT_SCHEMA,
        types::GET_CALCULATION_EXECUTION_CODE_INPUT_SCHEMA,
        types::GET_CALCULATION_EXECUTION_INPUT_SCHEMA,
        types::GET_CALCULATION_EXECUTION_STATUS_INPUT_SCHEMA,
        types::GET_CAPACITY_ASSIGNMENT_CONFIGURATION_INPUT_SCHEMA,
        types::GET_CAPACITY_RESERVATION_INPUT_SCHEMA,
        types::GET_DATABASE_INPUT_SCHEMA,
        types::GET_DATA_CATALOG_INPUT_SCHEMA,
        types::GET_NAMED_QUERY_INPUT_SCHEMA,
        types::GET_NOTEBOOK_METADATA_INPUT_SCHEMA,
        types::GET_PREPARED_STATEMENT_INPUT_SCHEMA,
        types::GET_QUERY_EXECUTION_INPUT_SCHEMA,
        types::GET_QUERY_RESULTS_INPUT_SCHEMA,
        types::GET_QUERY_RESULT_STREAM_INPUT_SCHEMA,
        types::GET_QUERY_RUNTIME_STATISTICS_INPUT_SCHEMA,
        types::GET_RESOURCE_DASHBOARD_INPUT_SCHEMA,
        types::GET_SESSION_ENDPOINT_INPUT_SCHEMA,
        types::GET_SESSION_INPUT_SCHEMA,
        types::GET_SESSION_STATUS_INPUT_SCHEMA,
        types::GET_SYSTEM_TABLE_CONFIGURATION_INPUT_SCHEMA,
        types::GET_TABLE_METADATA_INPUT_SCHEMA,
        types::GET_WORK_GROUP_INPUT_SCHEMA,
        types::IMPORT_NOTEBOOK_INPUT_SCHEMA,
        types::LIST_APPLICATION_DPU_SIZES_INPUT_SCHEMA,
        types::LIST_CALCULATION_EXECUTIONS_INPUT_SCHEMA,
        types::LIST_CAPACITY_RESERVATIONS_INPUT_SCHEMA,
        types::LIST_DATABASES_INPUT_SCHEMA,
        types::LIST_DATA_CATALOGS_INPUT_SCHEMA,
        types::LIST_ENGINE_VERSIONS_INPUT_SCHEMA,
        types::LIST_EXECUTORS_INPUT_SCHEMA,
        types::LIST_NAMED_QUERIES_INPUT_SCHEMA,
        types::LIST_NOTEBOOK_METADATA_INPUT_SCHEMA,
        types::LIST_NOTEBOOK_SESSIONS_INPUT_SCHEMA,
        types::LIST_PREPARED_STATEMENTS_INPUT_SCHEMA,
        types::LIST_QUERY_EXECUTIONS_INPUT_SCHEMA,
        types::LIST_SESSIONS_INPUT_SCHEMA,
        types::LIST_SYSTEM_TABLE_STATUSES_INPUT_SCHEMA,
        types::LIST_TABLE_METADATA_INPUT_SCHEMA,
        types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        types::LIST_WORK_GROUPS_INPUT_SCHEMA,
        types::PUT_CAPACITY_ASSIGNMENT_CONFIGURATION_INPUT_SCHEMA,
        types::START_CALCULATION_EXECUTION_INPUT_SCHEMA,
        types::START_QUERY_EXECUTION_INPUT_SCHEMA,
        types::START_SESSION_INPUT_SCHEMA,
        types::STOP_CALCULATION_EXECUTION_INPUT_SCHEMA,
        types::STOP_QUERY_EXECUTION_INPUT_SCHEMA,
        types::TAG_RESOURCE_INPUT_SCHEMA,
        types::TERMINATE_SESSION_INPUT_SCHEMA,
        types::UNTAG_RESOURCE_INPUT_SCHEMA,
        types::UPDATE_CAPACITY_RESERVATION_INPUT_SCHEMA,
        types::UPDATE_DATA_CATALOG_INPUT_SCHEMA,
        types::UPDATE_NAMED_QUERY_INPUT_SCHEMA,
        types::UPDATE_NOTEBOOK_INPUT_SCHEMA,
        types::UPDATE_NOTEBOOK_METADATA_INPUT_SCHEMA,
        types::UPDATE_PREPARED_STATEMENT_INPUT_SCHEMA,
        types::UPDATE_SYSTEM_TABLE_CONFIGURATION_INPUT_SCHEMA,
        types::UPDATE_WORK_GROUP_INPUT_SCHEMA,
    ]
};

/// The wrapper this service hands back from `Service::override_operation`: it serves the
/// operation the routing table names and then completes what that walk rendered
/// ([`with_refusal_body`]).
///
/// A `static` so the reference that seam returns outlives the call, and one value for the
/// whole process because the wrapper holds nothing per service but that one function.
pub static REFUSAL_BODY: RestatedRefusalOperation = RestatedRefusalOperation::new(stated_body);

/// How this service states a refusal the framework raised before any handler ran — the whole
/// `Service::override_refusal` body.
///
/// A constraint refusal is this service's `InvalidRequestException`, worded as AWS words a
/// validation failure, with the renderings the module header states — except where the
/// service states the broken rule in a sentence of its OWN ([`own_sentence`]), which is then
/// the sentence, since that is the rule the request broke. Anything else —
/// a caller request authentication refused — keeps the framework's own code and wording, so
/// a 403 is not restated as a bad request.
#[must_use]
pub fn stated_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        // Not a refusal about the request's VALUES: an unauthenticated caller keeps the
        // framework's own 403 code and wording.
        return None;
    };
    // What moves before the envelope is rendered: the MEMBERSHIP and order of an enumerated
    // type's value set as the service publishes them, and the BOUND of a clause the service
    // states its own bound for. Every clause, its member path and its requirement stay the
    // framework's. A clause this service states in a sentence of its OWN is not stated here at
    // all ([`own_sentence`]).
    let stated: Vec<Violation> = violations
        .iter()
        .map(service_common::validation_message::in_hashed_enum_order)
        .map(|violation| {
            service_common::validation_message::in_stated_enum_order(
                &violation,
                STATED_ENUM_VALUE_SETS,
            )
        })
        .filter(|violation| own_sentence(violation).is_none())
        .map(at_requested_capacity_bound)
        .collect();
    if stated.is_empty() {
        // Nothing is left for the envelope because every clause the framework wrote is one
        // this service states itself, so that statement is the answer: it is the rule the
        // request broke. A refusal carrying no clause at all states nothing here and keeps the
        // framework's own code and wording.
        return violations
            .iter()
            .find_map(own_sentence)
            .map(|message| Refused {
                code: INVALID_REQUEST_EXCEPTION.to_string(),
                message,
            });
    }
    // Every requirement the request broke, in the order this service states them: the ones
    // the service applies itself beside the ones the walk measured
    // ([`with_published_expression_clauses`]), and a member's expression ahead of its bounds.
    let stated = with_published_expression_clauses(stated);
    let stated: Vec<Violation> = service_common::validation_message::in_pattern_first_order(&stated)
        .into_iter()
        .cloned()
        .collect();
    let stated =
        service_common::validation_message::aws_validation_refusal_over_elements_quoting_withholding_violations(
            &Refusal::Invalid(stated),
            INPUT_SCHEMAS,
            quoted_pattern,
            // A grouped clause of this service states the MEMBER and the requirement set and
            // no value at all, exactly as every other clause of it does ([`withholds_value`]):
            // the collection the elements belong to is not quoted back.
            |_| None,
            withholds_value,
        )?;
    Some(Refused {
        // The code travels with the message, as it must: a client branches on the code.
        code: INVALID_REQUEST_EXCEPTION.to_string(),
        message: stated.message,
    })
}

/// The sentence this service states `violation` in ITSELF, where it has one, and `None`
/// where the refusal is stated in AWS's validation wording.
///
/// The ONE place that choice is made: a clause this answers for is not stated in the envelope
/// either, because a rule the service words itself is not also a numeric requirement the
/// framework words. Two bounds of this service are stated that way — the amount of capacity a
/// reservation asks for ([`requested_capacity_sentence`]) and the size of a page of a query's
/// results ([`query_results_page_sentence`]) — and a violation neither answers for keeps the
/// validation wording.
fn own_sentence(violation: &Violation) -> Option<String> {
    requested_capacity_sentence(violation).or_else(|| query_results_page_sentence(violation))
}

/// The sentence the amount of provisioned capacity a request states is refused with, where
/// that is the rule it broke.
///
/// A modelled bound the service also states as a rule of its own is reported as that rule:
/// the amount of provisioned capacity a reservation asks for is allocated in blocks, and the
/// `@range` minimum on `TargetDpusInteger` — the only bound that shape declares — is the size
/// of one block, so an amount of capacity that is not a whole number of blocks is refused with
/// the service's own sentence for an amount it cannot allocate
/// ([`crate::state::capacity_dpus_not_in_increments`]) rather than with a clause about a
/// numeric bound. That is also what keeps the refusal of such an amount one sentence whether
/// the framework measured it against the model's bound or the handler against the rule.
///
/// An amount that states no capacity at all broke a different rule — the bound a request's
/// amount has to be positive ([`crate::state::capacity_dpus_below_minimum`]) — and that one IS
/// a numeric bound, so it keeps the validation wording, with the service's own number for it
/// ([`at_requested_capacity_bound`]).
fn requested_capacity_sentence(violation: &Violation) -> Option<String> {
    if !measures_requested_capacity(violation) {
        return None;
    }
    let amount = submitted_capacity(violation)?;
    (!crate::state::capacity_dpus_below_minimum(amount))
        .then(crate::state::capacity_dpus_not_in_increments)
}

/// The sentence a page of a query's RESULTS larger than that read returns is refused with,
/// and `None` for every other violation.
///
/// The second bound this service states as a rule of its own: a page size above the maximum a
/// read of a query's results pages at is refused with that read's own sentence for it
/// ([`crate::ops::get_query_results::max_results_above_the_maximum`]) rather than with a
/// clause about a numeric bound.
///
/// Recognised by the MAXIMUM the clause carries rather than by the operation that was
/// addressed, because the bound belongs to the member's shape: 1000 is the maximum of
/// `MaxQueryResults` (`smithy_query(query="shape",shape="MaxQueryResults")`), the shape
/// `GetQueryResults$MaxResults` targets and the only shape of this model declaring it. Every
/// other page size of this service is bounded by a shape of its own with a smaller maximum, so
/// it is stated in the validation wording, naming that shape's own number.
fn query_results_page_sentence(violation: &Violation) -> Option<String> {
    let ViolationKind::MaxValue(stated) = &violation.kind else {
        return None;
    };
    let bounds_a_results_page = violation.path == MAX_RESULTS_MEMBER
        && stated.parse::<i32>().ok() == Some(crate::ops::get_query_results::MAX_PAGE_ROWS);
    bounds_a_results_page.then(crate::ops::get_query_results::max_results_above_the_maximum)
}

/// Whether `violation` is the clause the framework raises for the amount of requested
/// capacity being below the `@range` minimum of `TargetDpusInteger`.
///
/// The WHOLE member path, not its last segment: these rules are about the one top-level member
/// both operations that request capacity declare, so a nested member that happened to share
/// its name would not be measured against a bound that is not its own.
fn measures_requested_capacity(violation: &Violation) -> bool {
    violation.path == TARGET_DPUS_MEMBER && matches!(violation.kind, ViolationKind::MinValue(_))
}

/// The amount of capacity the refused request stated, read back off the clause the framework
/// wrote — the value half it echoes — and `None` when that half holds no whole number this
/// service's capacity rules are stated over.
///
/// A clause whose amount cannot be read is left to the envelope, where it is stated as the
/// bound the service applies: the fail-safe direction, since the framework writes that half for
/// every `@range` violation and an unreadable one says nothing about which rule was broken.
fn submitted_capacity(violation: &Violation) -> Option<i32> {
    violation.value.as_deref()?.parse().ok()
}

/// `violation` with the bound a clause about an amount of requested capacity states: the
/// smallest amount a request may state ([`crate::state::MIN_REQUESTED_CAPACITY_DPUS`]) rather
/// than the `@range` minimum the framework measured the value against, which is one whole
/// block and the bound a GENERATED client checks. Every other violation is returned as the
/// framework wrote it.
fn at_requested_capacity_bound(violation: Violation) -> Violation {
    if !measures_requested_capacity(&violation) {
        return violation;
    }
    Violation {
        kind: ViolationKind::MinValue(crate::state::MIN_REQUESTED_CAPACITY_DPUS.to_string()),
        ..violation
    }
}

/// The expressions this service PUBLISHES exactly as it writes them, whose clause therefore
/// keeps the pair of anchors around the whole value.
///
/// Keyed by the EXPRESSION, because what is published belongs to the member's shape rather
/// than to an operation: every member of every operation that reaches one of these shapes is
/// published alike. The character constraints the service applies of its own — to a
/// `SessionId` ([`crate::state::SESSION_ID_PATTERN`]) and to a dashboard read's `ResourceARN`
/// ([`crate::state::RESOURCE_ARN_PATTERN`]) — are published with those anchors, as is the
/// modelled expression on `S3Uri` ([`crate::state::S3_URI_PATTERN`]), while every other
/// expression this model declares is published as the expression inside them — the two
/// renderings a clause of this service can quote, and the only reference data either needs
/// ([`service_common::validation::unanchored_unless_published_as_declared`]).
pub const PATTERNS_PUBLISHED_AS_DECLARED: &[&str] = &[
    crate::state::SESSION_ID_PATTERN,
    crate::state::RESOURCE_ARN_PATTERN,
    crate::state::S3_URI_PATTERN,
];

/// The expressions whose refusal this service publishes WITH the value that broke them, so
/// the clause reads `Value '<the rejected value>' at '<member>'` rather than `Value at
/// '<member>'`.
///
/// Keyed by the EXPRESSION for the same reason [`PATTERNS_PUBLISHED_AS_DECLARED`] is: what a
/// refusal quotes belongs to the member's shape, so every operation whose member targets
/// `CatalogNameString` — the catalog a metadata read addresses and the catalog both writes
/// name — quotes the rejected value alike. The value is the only thing the clause reports
/// back about the request, which is what tells a caller WHICH of a multi-valued request's
/// values was refused.
///
/// It is quoted only where the value is one a message can carry ([`statable_in_a_message`]):
/// the clause is text, and a value holding characters text cannot hold is left out of it
/// entirely rather than written into the sentence.
pub const PATTERNS_QUOTING_THE_REJECTED_VALUE: &[&str] = &[crate::state::CATALOG_NAME_PATTERN];

/// Whether `value` is one a refusal's SENTENCE can carry, and so one a clause quotes back.
///
/// A clause is a line of text a client reads, logs and matches on, and not every value a
/// request can carry is text: the characters below the space that are not the tab, the
/// newline or the carriage return have no written form, so a sentence holding them raw is
/// not the sentence a client reads. A value holding one of them is therefore stated as no
/// value at all — the clause still names the member and the requirement, which is what the
/// caller has to act on — while every other value, control characters a text line does carry
/// and characters outside ASCII included, is quoted exactly as the request wrote it.
///
/// This is why one refused value is quoted and another is not, for the very same member and
/// the very same expression: it is a fact of the VALUE, so it holds for every operation that
/// carries the member.
#[must_use]
pub fn statable_in_a_message(value: &str) -> bool {
    !value
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\t' | '\n' | '\r'))
}

/// The value sets this service publishes in a membership and an order of its own, each row
/// holding the values the model declares and the values the service lists
/// (`service_common::validation_message::StatedEnumValueSets`).
///
/// One row: the state of a workgroup, declared `ENABLED` and `DISABLED`
/// (`smithy_query(query="shape",shape="WorkGroupState")`) and published with
/// [`crate::state::WORK_GROUP_STATE_PENDING`] between them. A clause advertises which states
/// exist, so a client told a state is not one mishandles a workgroup reporting it. The row
/// decides the WORDS of a clause alone: which values a member admits is the enumerated type
/// the member targets, and a value the model does not declare is still refused.
pub const STATED_ENUM_VALUE_SETS: &service_common::validation_message::StatedEnumValueSets<
    'static,
> = &[(
    &[
        crate::state::WORK_GROUP_STATE_ENABLED,
        crate::state::WORK_GROUP_STATE_DISABLED,
    ],
    &[
        crate::state::WORK_GROUP_STATE_ENABLED,
        crate::state::WORK_GROUP_STATE_PENDING,
        crate::state::WORK_GROUP_STATE_DISABLED,
    ],
)];

/// `stated` with a clause for every requirement the SERVICE applies to a member the framework
/// refused the request over, which that walk never measured.
///
/// A requirement the service applies itself is measured in the handler that takes the member,
/// and a request the framework refuses before any handler runs never reaches it — so without
/// this a value breaking both a modelled bound and the service's own requirement is told only
/// about the bound, and a client reading the refusal would take the rest of the value to be
/// well formed. The requirement is the published expression on the `ResourceARN` a dashboard
/// read names ([`crate::state::RESOURCE_ARN_PATTERN`]), the one expression this service
/// applies to a member the model also bounds, measured against what the clause the framework
/// wrote holds of the value
/// ([`crate::state::outside_the_published_resource_arn_expression`]).
///
/// At most ONE clause is added for that member, whatever it broke, and none where the member
/// carried no value at all (an absent member is stated as its absence) or where the walk
/// already reported the expression.
fn with_published_expression_clauses(mut stated: Vec<Violation>) -> Vec<Violation> {
    if let Some(published) = published_resource_arn_clause(&stated) {
        stated.push(published);
    }
    stated
}

/// The clause the published resource-ARN expression earns among `stated`, and `None` where
/// no member of the refused request was measured against it or the value it holds is one that
/// expression admits.
fn published_resource_arn_clause(stated: &[Violation]) -> Option<Violation> {
    let measured = stated
        .iter()
        .find(|violation| violation.path == crate::state::RESOURCE_ARN_MEMBER)?;
    if stated.iter().any(|violation| {
        violation.path == crate::state::RESOURCE_ARN_MEMBER
            && matches!(violation.kind, ViolationKind::Pattern(_))
    }) {
        return None;
    }
    let echo = measured.value.as_deref()?;
    crate::state::outside_the_published_resource_arn_expression(echo).then(|| Violation {
        path: measured.path.clone(),
        kind: ViolationKind::Pattern(crate::state::RESOURCE_ARN_PATTERN.to_string()),
        value: measured.value.clone(),
        sensitive: measured.sensitive,
    })
}

/// The expression a clause quotes for the constraint `pattern`, whichever layer measured the
/// value against it.
///
/// ONE rendering for this service, so the clause a framework violation is stated in and the
/// clause a handler states for a constraint of the service's own quote an expression the same
/// way. No expression of this service anchors its own branches, so what every pattern but the
/// ones above is quoted as is the expression inside its whole-value pair.
fn quoted_pattern(pattern: &str) -> String {
    service_common::validation::unanchored_unless_published_as_declared(
        pattern,
        PATTERNS_PUBLISHED_AS_DECLARED,
    )
}

/// The MEMBERS whose refusal for a broken `@length` this service publishes WITH the value
/// that broke it, so the clause reads `Value '<the rejected value>' at '<member>'` rather
/// than `Value at '<member>'`.
///
/// Keyed by the member path, which here names the member's SHAPE: `codeBlock` is the only
/// member of this model that targets `CodeBlock`
/// (`smithy_query(query="operation",operation="StartCalculationExecution")`), the code a
/// calculation runs. What a refusal quotes belongs to the shape, as it does for the character
/// constraints beside this ([`PATTERNS_QUOTING_THE_REJECTED_VALUE`]): the code block IS what
/// a caller refused for its length has to shorten, so the clause hands it back. Every other
/// `@length` of this service names the member and the requirement alone.
pub(crate) const LENGTHS_QUOTING_THE_REJECTED_VALUE: &[&str] = &[CODE_BLOCK_MEMBER];

/// Whether the clause for `violation` states no value at all.
///
/// A member that was ABSENT is stated as `Value null at '<member>'`, because the absence IS
/// what the clause reports; a value refused against one of the character constraints this
/// service publishes its refusals of with the value ([`PATTERNS_QUOTING_THE_REJECTED_VALUE`])
/// is quoted back, and so is one refused against the `@length` of a member it publishes that
/// way ([`LENGTHS_QUOTING_THE_REJECTED_VALUE`]) — each of them only where the value is one the
/// sentence can carry ([`statable_in_a_message`], a fact of the VALUE and so the same question
/// for either requirement). Every other clause names the member and the requirement alone and
/// never the bytes the request carried.
fn withholds_value(violation: &Violation) -> bool {
    match &violation.kind {
        ViolationKind::MissingRequiredMember => false,
        ViolationKind::Pattern(stated) => {
            !quotes_the_rejected_value(stated) || !quotable_value(violation)
        }
        ViolationKind::MinLength(..) | ViolationKind::MaxLength(..) => {
            !LENGTHS_QUOTING_THE_REJECTED_VALUE.contains(&violation.path.as_str())
                || !quotable_value(violation)
        }
        _ => true,
    }
}

/// Whether the value `violation` holds is one a clause can quote: a value the sentence can
/// carry ([`statable_in_a_message`]), and never a violation holding no value at all.
fn quotable_value(violation: &Violation) -> bool {
    violation.value.as_deref().is_some_and(statable_in_a_message)
}

/// Whether a clause stating the character constraint `stated` quotes the value that broke it
/// ([`PATTERNS_QUOTING_THE_REJECTED_VALUE`]).
///
/// `stated` is read as either the expression the model declares or the expression the service
/// publishes it as ([`quoted_pattern`]), because the clause is decided after the requirement
/// has been requoted and the two layers that reach this one hold the expression at different
/// steps of that rendering.
fn quotes_the_rejected_value(stated: &str) -> bool {
    PATTERNS_QUOTING_THE_REJECTED_VALUE
        .iter()
        .any(|declared| *declared == stated || quoted_pattern(declared) == stated)
}

/// The sentence a value that breaks the character constraint at `member` is refused with,
/// in the SAME envelope and clause the framework's own constraint refusal is stated in
/// ([`stated_refusal`]) — one validation error, naming the member and quoting the expression
/// the constraint is stated as ([`quoted_pattern`]).
///
/// It exists because a requirement the framework's boundary applies is not the only one a
/// value is measured against, and two kinds of requirement reach a handler:
///
/// * a `@pattern` the boundary DECLARES but cannot APPLY: its walk compiles an expression with
///   the `regex` crate and treats one that does not compile as satisfied
///   (`vendor/smithy-schema-server/src/constraints.rs`, read-only from here), and the
///   expression every `CatalogNameString` of this model carries is one of those — it writes the
///   astral plane as a surrogate pair, which that crate will not compile
///   ([`crate::state::catalog_name_pattern_error`]);
/// * a character constraint the service applies that the model declares on no shape at all
///   ([`crate::state::session_id_pattern_refusal`]).
///
/// Either way the requirement reaches no request at the boundary and the handler that takes
/// the member states it in these words, so the refusal a client sees is the constraint refusal
/// it would have seen, whichever layer measured the value.
///
/// `value` is the value the member carried, held to the one ceiling a clause of this tree
/// quotes within (`service_common::validation::quoted_echo`, the ceiling every clause restored
/// from the framework's own walk is held to, so neither refusal path can draw a longer message
/// than the other). Whether the clause states those bytes at all is the member's shape's own
/// rendering, exactly as it is for every clause the framework writes about a value
/// ([`withholds_value`]); the CHECK is always made against the value as submitted.
#[must_use]
pub fn pattern_refusal(member: &str, pattern: &str, value: &str) -> Option<String> {
    let violation = Violation {
        path: member.to_string(),
        kind: ViolationKind::Pattern(pattern.to_string()),
        value: Some(service_common::validation::quoted_echo(value).into_owned()),
        sensitive: false,
    };
    service_common::validation_message::aws_validation_refusal_withholding_violations_with(
        &Refusal::Invalid(vec![violation]),
        quoted_pattern,
        withholds_value,
    )
    .map(|stated| stated.message)
}

/// The [`service_common::restated_refusal::Restatement`] [`REFUSAL_BODY`] answers through.
///
/// The request and the words noted at the refusal seam are not read: the sentence is already
/// in the body the framework rendered from the code and message [`stated_refusal`] chose, and
/// which body is completed is decided by the error SHAPE it names rather than by the operation
/// that was addressed, since every operation of this service states an input refusal in that
/// one shape.
///
/// This wrapper is also the one seam that sees a whole rendered RESPONSE, so the service's
/// other response-level rule is applied here too: a response whose body is a byte slice of a
/// larger one is answered `206 Partial Content`
/// ([`super::partial_content::with_partial_status`], which states why that cannot be decided in
/// a handler). The two are independent — a refusal body carries no content range, and a partial
/// success is no refusal — so the order they are applied in does not matter.
fn stated_body(_req: &RtRequest, resp: RtResponse, _noted: Option<String>) -> RtResponse {
    stated_response(resp)
}

/// `resp` as this service answers it, whichever layer rendered it: the whole response-level
/// restatement above, stated once so the wrapper that serves the operations the routing table
/// names ([`REFUSAL_BODY`]) and the one that serves the operation whose refusals quote the
/// submitted value ([`super::quoted_values`]) answer the same body.
#[must_use]
pub(crate) fn stated_response(resp: RtResponse) -> RtResponse {
    super::partial_content::with_partial_status(with_refusal_body(resp))
}

/// `resp` as this service answers it: a refusal body carrying its sentence in the `Message`
/// member this model declares, and the refusal class under both names the wire gives it.
///
/// Everything else stays with the renderer that owns it — the status, the `__type`, every
/// other member and the whole success path — and a body this rule does not own is returned
/// byte for byte.
#[must_use]
pub fn with_refusal_body(resp: RtResponse) -> RtResponse {
    let reported = service_common::error_detail_member::with_renamed_detail_member(
        resp,
        &[INVALID_REQUEST_EXCEPTION],
        RENDERED_MESSAGE_MEMBER,
        MODELLED_MESSAGE_MEMBER,
    );
    with_refusal_class(reported)
}

/// `resp` with the refusal class written under both of its names, where the body is one this
/// rule owns and carries neither — through the one response-level rewrite `service_common`
/// states for every service whose wire carries a member the layer that rendered the body had
/// no value for. It is per MEMBER and non-destructive, so a body a handler serialized keeps
/// the class that handler stated.
fn with_refusal_class(resp: RtResponse) -> RtResponse {
    service_common::error_detail_member::with_error_body_members(
        resp,
        &[INVALID_REQUEST_EXCEPTION],
        &[
            (ATHENA_ERROR_CODE_MEMBER, ERROR_CODE_INVALID_INPUT),
            (ERROR_CODE_MEMBER, ERROR_CODE_INVALID_INPUT),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;
    use serde_json::Value;

    /// A violation of `kind` at `path`, holding `value`.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: one row per constraint class the model declares on this service's inputs — a
    /// member absent, a bound on a value, a bound on a collection's length, a bound on a
    /// string's length and a pattern — so the two renderings are a property of the class and
    /// not of one recorded request.
    #[test]
    fn every_constraint_class_is_stated_in_awss_validation_wording() {
        // (case, the violation, the clause it is stated with)
        let rows: Vec<(&str, Violation, &str)> = vec![
            (
                "a member that was not there at all",
                violation("databaseName", ViolationKind::MissingRequiredMember, None),
                "Value null at 'databaseName' failed to satisfy constraint: \
                 Member must not be null",
            ),
            (
                "a value above its range",
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("50".to_string()),
                    Some("51"),
                ),
                "Value at 'maxResults' failed to satisfy constraint: \
                 Member must have value less than or equal to 50",
            ),
            (
                "a value below its range",
                violation(
                    "maxResults",
                    ViolationKind::MinValue("1".to_string()),
                    Some("0"),
                ),
                "Value at 'maxResults' failed to satisfy constraint: \
                 Member must have value greater than or equal to 1",
            ),
            (
                "a collection longer than its length",
                violation(
                    "queryExecutionIds",
                    ViolationKind::MaxLength(50),
                    Some("51 items"),
                ),
                "Value at 'queryExecutionIds' failed to satisfy constraint: \
                 Member must have length less than or equal to 50",
            ),
            (
                "a string longer than its length",
                violation("statementName", ViolationKind::MaxLength(256), Some("x")),
                "Value at 'statementName' failed to satisfy constraint: \
                 Member must have length less than or equal to 256",
            ),
            (
                "a string outside its pattern, whose anchors the clause drops",
                violation(
                    "statementName",
                    ViolationKind::Pattern("^[a-zA-Z_][a-zA-Z0-9_@:]{1,256}$".to_string()),
                    Some("1bad-name"),
                ),
                "Value at 'statementName' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: [a-zA-Z_][a-zA-Z0-9_@:]{1,256}",
            ),
            (
                "a string outside a constraint this service publishes as written, whose \
                 anchors the clause keeps",
                violation(
                    "sessionId",
                    ViolationKind::Pattern(crate::state::SESSION_ID_PATTERN.to_string()),
                    Some("!! not-a-session-id ??"),
                ),
                "Value at 'sessionId' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: ^[0-9a-z-_]+$",
            ),
            (
                "a value outside an enumerated type, whose set the clause lists out of the \
                 front door's own table",
                violation(
                    "resultConfiguration.encryptionConfiguration.encryptionOption",
                    // As the model declares them
                    // (`smithy_query(query="shape",shape="EncryptionOption")`).
                    ViolationKind::EnumValue(vec![
                        "SSE_S3".to_string(),
                        "SSE_KMS".to_string(),
                        "CSE_KMS".to_string(),
                    ]),
                    Some("SSE_S4"),
                ),
                "Value at 'resultConfiguration.encryptionConfiguration.encryptionOption' \
                 failed to satisfy constraint: \
                 Member must satisfy enum value set: [CSE_KMS, SSE_KMS, SSE_S3]",
            ),
            (
                "a value outside an enumerated type the service publishes a set of its own \
                 for (`smithy_query(query=\"shape\",shape=\"WorkGroupState\")` declares two \
                 of its three values)",
                violation(
                    "state",
                    ViolationKind::EnumValue(vec![
                        "ENABLED".to_string(),
                        "DISABLED".to_string(),
                    ]),
                    Some("SUSPENDED"),
                ),
                "Value at 'state' failed to satisfy constraint: \
                 Member must satisfy enum value set: [ENABLED, PENDING, DISABLED]",
            ),
            (
                "a string outside the character constraint whose refusal the service \
                 publishes with the rejected value",
                violation(
                    "catalogName",
                    ViolationKind::Pattern(crate::state::CATALOG_NAME_PATTERN.to_string()),
                    Some("absent\ncatalog"),
                ),
                "Value 'absent\ncatalog' at 'catalogName' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: \
                 [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*",
            ),
            (
                "a string outside that same character constraint whose value a sentence \
                 cannot carry, which is therefore stated without it",
                violation(
                    "name",
                    ViolationKind::Pattern(crate::state::CATALOG_NAME_PATTERN.to_string()),
                    Some("catalog\u{1}"),
                ),
                "Value at 'name' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: \
                 [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\t]*",
            ),
            (
                "a string outside the modelled expression on `S3Uri`, which the service \
                 publishes as written",
                violation(
                    "notebookS3LocationUri",
                    ViolationKind::Pattern(crate::state::S3_URI_PATTERN.to_string()),
                    Some("not-a-uri"),
                ),
                "Value at 'notebookS3LocationUri' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: \
                 ^(https|s3|S3)://([^/]+)/?(.*)$",
            ),
        ];

        for (case, broken, clause) in rows {
            let stated = stated_refusal(&Refusal::Invalid(vec![broken]))
                .unwrap_or_else(|| panic!("case {case:?}: expected the refusal to be stated"));
            assert_eq!(
                stated.code, INVALID_REQUEST_EXCEPTION,
                "case {case:?}: expected this service's own refusal shape"
            );
            assert_eq!(
                stated.message,
                format!("1 validation error detected: {clause}"),
                "case {case:?}: expected AWS's validation wording, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: the envelope counts the clauses, over as many constraints as one request broke.
    #[test]
    fn a_request_breaking_two_constraints_states_two_clauses() {
        let stated = stated_refusal(&Refusal::Invalid(vec![
            violation(
                "maxResults",
                ViolationKind::MaxValue("50".to_string()),
                Some("51"),
            ),
            violation("expression", ViolationKind::MaxLength(256), Some("x")),
        ]))
        .expect("expected the refusal to be stated");
        assert!(
            stated.message.starts_with("2 validation errors detected: "),
            "expected the envelope to count both clauses, got {:?}",
            stated.message
        );
        for member in ["'maxResults'", "'expression'"] {
            assert!(
                stated.message.contains(member),
                "expected {member} among the clauses, got {:?}",
                stated.message
            );
        }
    }

    /// The ceiling the framework's own constraint walk stores a clause's value under
    /// (`MAX_ECHOED_VALUE` in `aws_smithy_schema_server::constraints`, which is private):
    /// a longer value reaches this seam already elided, which is what the rows below hand
    /// over so each one is the violation that walk would really have written.
    const FRAMEWORK_ECHO_CEILING: usize = 256;

    /// The violation the framework writes for a `ResourceARN` longer than the modelled
    /// maximum, with its value elided exactly as that walk elides it.
    fn over_long_resource_arn(value: &str) -> Violation {
        violation(
            crate::state::RESOURCE_ARN_MEMBER,
            ViolationKind::MaxLength(1011),
            Some(&service_common::validation::quoted_echo_up_to(
                value,
                FRAMEWORK_ECHO_CEILING,
            )),
        )
    }

    /// RULE: a requirement the SERVICE applies to a member is stated beside the modelled
    /// requirements the same member broke, with the member's expression ahead of its bounds —
    /// and a value the published expression admits earns no clause of its own.
    ///
    /// The rows differ along what the over-long value IS: junk, a well-formed ARN of each
    /// resource type the expression admits, one scoped to a session, and ARNs whose head the
    /// expression excludes.
    #[test]
    fn a_requirement_the_service_applies_is_stated_beside_the_modelled_ones() {
        /// One character past the modelled maximum on `AmazonResourceName`.
        const OVER_LONG: usize = 1012;

        /// An ARN of `resource`, padded with admitted resource-name characters to `OVER_LONG`.
        fn long_arn(resource: &str) -> String {
            let head = format!("arn:aws:athena:us-east-1:000000000000:{resource}");
            format!("{head}{}", "a".repeat(OVER_LONG.saturating_sub(head.len())))
        }

        // (case, the value the request carried, whether the published expression admits it)
        let rows: Vec<(&str, String, bool)> = vec![
            ("no ARN at all", "x".repeat(OVER_LONG), false),
            (
                "a value of multi-byte characters, whose elision ends on a character boundary",
                "ü".repeat(OVER_LONG),
                false,
            ),
            ("a workgroup ARN", long_arn("workgroup/"), true),
            ("a data catalog ARN", long_arn("datacatalog/"), true),
            (
                "a capacity reservation ARN",
                long_arn("capacity-reservation/"),
                true,
            ),
            (
                "an ARN scoped to a session",
                format!(
                    "arn:aws:athena:us-east-1:000000000000:workgroup/{}/session/s-0f1e2d3c4b5a",
                    "w".repeat(OVER_LONG)
                ),
                true,
            ),
            (
                "a resource type the expression does not admit",
                long_arn("session/"),
                false,
            ),
            (
                "another vendor",
                format!(
                    "arn:aws:glue:us-east-1:000000000000:workgroup/{}",
                    "a".repeat(OVER_LONG)
                ),
                false,
            ),
            (
                "an account that is not twelve digits",
                format!(
                    "arn:aws:athena:us-east-1:12345:workgroup/{}",
                    "a".repeat(OVER_LONG)
                ),
                false,
            ),
        ];

        let length_clause = format!(
            "Value at '{}' failed to satisfy constraint: Member must have length less than \
             or equal to 1011",
            crate::state::RESOURCE_ARN_MEMBER
        );
        let pattern_clause = format!(
            "Value at '{}' failed to satisfy constraint: Member must satisfy regular \
             expression pattern: {}",
            crate::state::RESOURCE_ARN_MEMBER,
            crate::state::RESOURCE_ARN_PATTERN
        );
        for (case, value, admitted) in rows {
            let stated = stated_refusal(&Refusal::Invalid(vec![over_long_resource_arn(&value)]))
                .unwrap_or_else(|| panic!("case {case:?}: expected the refusal to be stated"));
            let expected = if admitted {
                format!("1 validation error detected: {length_clause}")
            } else {
                // The expression first, then the bound it also broke.
                format!("2 validation errors detected: {pattern_clause}; {length_clause}")
            };
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: the requirement the service applies is stated ONCE, and never where the walk
    /// already reported it or where the member carried no value at all.
    #[test]
    fn the_requirement_the_service_applies_is_stated_once() {
        let already_stated = stated_refusal(&Refusal::Invalid(vec![violation(
            crate::state::RESOURCE_ARN_MEMBER,
            ViolationKind::Pattern(crate::state::RESOURCE_ARN_PATTERN.to_string()),
            Some("not-an-arn"),
        )]))
        .expect("expected the refusal to be stated");
        assert!(
            already_stated
                .message
                .starts_with("1 validation error detected: "),
            "expected the expression stated once, got {:?}",
            already_stated.message
        );

        let absent = stated_refusal(&Refusal::Invalid(vec![violation(
            crate::state::RESOURCE_ARN_MEMBER,
            ViolationKind::MissingRequiredMember,
            None,
        )]))
        .expect("expected the refusal to be stated");
        assert_eq!(
            absent.message,
            format!(
                "1 validation error detected: Value null at '{}' failed to satisfy \
                 constraint: Member must not be null",
                crate::state::RESOURCE_ARN_MEMBER
            ),
            "expected the absence alone, got {:?}",
            absent.message
        );
    }

    /// RULE: a refusal that is not about the request's VALUES keeps the framework's own code
    /// and wording — an unauthenticated caller is answered 403, not as a bad request — and so
    /// does one that names no broken constraint at all.
    #[test]
    fn a_refusal_that_is_not_a_constraint_refusal_is_not_restated() {
        assert_eq!(
            stated_refusal(&Refusal::Unauthenticated),
            None,
            "expected the framework's own wording for a refusal of another class"
        );
        assert_eq!(
            stated_refusal(&Refusal::Invalid(Vec::new())),
            None,
            "expected the framework's own wording for a refusal naming no clause"
        );
    }

    /// RULE: a bound the service states as a rule of its own is reported as that rule, in the
    /// service's sentence for it, wherever the request broke that bound alone — and an amount
    /// that states no capacity at all broke the service's own POSITIVE bound instead, which
    /// keeps the validation wording and names that bound.
    #[test]
    fn a_bound_the_service_states_itself_is_reported_as_that_rule() {
        // (case, the amount the request carried, the sentence it is refused with) —
        // `TargetDpusInteger` declares one bound, the minimum of its `@range`, so every row
        // breaks that one and the service tells the two rules apart from the amount itself.
        let below_the_bound = format!(
            "1 validation error detected: Value at '{TARGET_DPUS_MEMBER}' failed to satisfy \
             constraint: Member must have value greater than or equal to {}",
            crate::state::MIN_REQUESTED_CAPACITY_DPUS
        );
        let inside_a_block = crate::state::capacity_dpus_not_in_increments();
        let rows: Vec<(&str, &str, &str)> = vec![
            ("an amount inside the first block", "1", &inside_a_block),
            (
                "another amount inside the first block",
                "3",
                &inside_a_block,
            ),
            ("no capacity at all", "0", &below_the_bound),
            ("a negative amount", "-4", &below_the_bound),
            ("a far negative amount", "-2147483648", &below_the_bound),
        ];
        for (case, amount, expected) in rows {
            let stated = stated_refusal(&Refusal::Invalid(vec![violation(
                "targetDpus",
                ViolationKind::MinValue("4".to_string()),
                Some(amount),
            )]))
            .unwrap_or_else(|| panic!("case {case:?}: expected the refusal to be stated"));
            assert_eq!(
                stated.code, INVALID_REQUEST_EXCEPTION,
                "case {case:?}: expected this service's own refusal shape"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }

        // A request that broke the service's own bound AND another constraint is stated in the
        // envelope, which names every clause rather than dropping the ones this service has a
        // sentence of its own for — and the clause about the amount names the bound the SERVICE
        // applies rather than the modelled block size.
        let stated = stated_refusal(&Refusal::Invalid(vec![
            violation(
                "targetDpus",
                ViolationKind::MinValue("4".to_string()),
                Some("0"),
            ),
            violation(
                "name",
                ViolationKind::Pattern("^[a-zA-Z0-9._-]+$".to_string()),
                Some("not a name!"),
            ),
        ]))
        .expect("expected the refusal to be stated");
        assert!(
            stated.message.starts_with("2 validation errors detected: "),
            "expected the envelope to count both clauses, got {:?}",
            stated.message
        );
        assert!(
            stated.message.contains(&format!(
                "Value at '{TARGET_DPUS_MEMBER}' failed to satisfy constraint: Member must \
                 have value greater than or equal to {}",
                crate::state::MIN_REQUESTED_CAPACITY_DPUS
            )),
            "expected the clause to name the bound the service applies, got {:?}",
            stated.message
        );

        // An amount that MEETS that bound is not stated in the envelope at all: the clause the
        // framework wrote is about the modelled block size, which is a requirement the amount
        // satisfies as the service states the bound, so only the constraint the request really
        // broke is named.
        let stated = stated_refusal(&Refusal::Invalid(vec![
            violation(
                "targetDpus",
                ViolationKind::MinValue("4".to_string()),
                Some("1"),
            ),
            violation(
                "name",
                ViolationKind::Pattern("^[a-zA-Z0-9._-]+$".to_string()),
                Some("not a name!"),
            ),
        ]))
        .expect("expected the refusal to be stated");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value at 'name' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: [a-zA-Z0-9._-]+",
            "expected only the constraint the request broke, got {:?}",
            stated.message
        );
    }

    /// A response at `status` carrying `body`.
    fn response(status: u16, body: &str) -> RtResponse {
        RtResponse::new(
            aws_smithy_runtime_api::http::StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from(body),
        )
    }

    /// The body of `resp` as JSON.
    fn decoded(resp: &RtResponse) -> Value {
        serde_json::from_slice(resp.body().bytes().expect("an in-memory body"))
            .expect("the body is JSON")
    }

    /// RULE: a refusal body this rule owns reports its sentence in the modelled member and the
    /// class under both names, whether the framework rendered it bare or with a namespaced
    /// `__type`.
    #[test]
    fn a_framework_rendered_refusal_is_completed_into_this_services_body() {
        for (case, body) in [
            (
                "a bare shape name",
                r#"{"__type":"InvalidRequestException","message":"1 validation error detected: x"}"#,
            ),
            (
                "a namespaced shape id",
                r#"{"__type":"com.amazonaws.athena#InvalidRequestException","message":"1 validation error detected: x"}"#,
            ),
        ] {
            let answered = with_refusal_body(response(400, body));
            let document = decoded(&answered);
            assert_eq!(
                document.get(MODELLED_MESSAGE_MEMBER).and_then(Value::as_str),
                Some("1 validation error detected: x"),
                "case {case:?}: expected the sentence under {MODELLED_MESSAGE_MEMBER}, got {document}"
            );
            assert!(
                document.get(RENDERED_MESSAGE_MEMBER).is_none(),
                "case {case:?}: the sentence must travel under ONE member, got {document}"
            );
            for member in [ATHENA_ERROR_CODE_MEMBER, ERROR_CODE_MEMBER] {
                assert_eq!(
                    document.get(member).and_then(Value::as_str),
                    Some(ERROR_CODE_INVALID_INPUT),
                    "case {case:?}: expected the class under {member}, got {document}"
                );
            }
        }
    }

    /// RULE: a body this rule does not own is answered byte for byte as its renderer wrote it
    /// — a success, a refusal of another class, the scaffold's 501, and a refusal a handler
    /// serialized from the modelled shape, which already carries its own class and sentence.
    #[test]
    fn a_body_this_rule_does_not_own_is_answered_unchanged() {
        // (case, status, the body)
        let rows: &[(&str, u16, &str)] = &[
            (
                "a success whose members are not an error's",
                200,
                r#"{"TableMetadataList":[]}"#,
            ),
            (
                "a metastore's refusal, which declares no class member",
                400,
                r#"{"__type":"MetadataException","Message":"the metastore answered"}"#,
            ),
            (
                "the IAM layer's refusal",
                400,
                r#"{"__type":"AccessDeniedException","Message":"not authorized"}"#,
            ),
            (
                "the scaffold's 501, a class this model does not declare",
                501,
                r#"{"__type":"NotImplemented","message":"not implemented in this emulator"}"#,
            ),
            (
                "a refusal a handler serialized from the modelled shape",
                400,
                r#"{"AthenaErrorCode":"QUERY_EXECUTION_NOT_FOUND","Message":"QueryExecution x was not found","ErrorCode":"QUERY_EXECUTION_NOT_FOUND","__type":"InvalidRequestException"}"#,
            ),
        ];

        for (case, status, body) in rows {
            let answered = with_refusal_body(response(*status, body));
            assert_eq!(
                answered.body().bytes().expect("an in-memory body"),
                body.as_bytes(),
                "case {case:?}: expected the body unchanged"
            );
        }
    }
}
