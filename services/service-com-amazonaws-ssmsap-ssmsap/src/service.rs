// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-ssmsap-ssmsap` service: how it claims requests and how it words the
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
//!   correctly. THIS service uses it: every modelled operation is served through it
//!   wrapped in `StatedPerOperation`, which is what puts the request's own lists in
//!   hand when a constraint broken by a list's ELEMENT has to be stated at the list
//!   member (see the inline note on that wrapper). The operation served is the one the
//!   generated table's own protocol resolves, so nothing is re-routed.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. THIS service uses it: it keeps the framework's
//!   `ValidationException` envelope, clause and echoed value — bar the value of a member
//!   the model marks `@sensitive`, which no clause quotes — reports a
//!   `@pattern` requirement as the expression without the model's outer `^`/`$`
//!   anchors, and attributes a constraint broken by an element of a list to the list
//!   member with that element's requirement nested (see the inline notes on those
//!   methods).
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
use service_common::sensitive_members::WithheldMembers;
use service_common::validation::list_of_element;
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    Refused, ServerHttpProtocol, Service, Violation, ViolationKind,
};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

/// The error code this service answers an input-constraint violation with: the
/// modelled `ValidationException` (`com.amazonaws.ssmsap#ValidationException`,
/// `@httpError 400`), which every operation of this service declares and which is
/// also the code the framework's own refusal renderer picks. Restated here because
/// [`Service::override_refusal`] replaces the code and the message together, and a
/// message without its matching code is worse than leaving both alone.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A `@pattern` expression without the anchors the model spells it with.
///
/// A model writes `^…$` to turn Smithy's unanchored find into a whole-string match;
/// that anchoring is how the rule is SPELLED, not part of the expression the service
/// reports, so a client that re-validates locally with the expression it read out of
/// the message applies the one AWS states. Only the OUTER anchors go: a `$` or `^`
/// inside an alternation belongs to the expression, and a `$` escaped by a backslash
/// is a literal dollar sign.
///
/// The same rule is inlined in ~24 other service crates
/// (`grep -rln 'fn unanchored' services/*/src`) rather than shared, because
/// `services/common/src/validation.rs` states ("Still to migrate here (staged, not
/// yet wired)") that moving it — together with the requirement and subject halves —
/// is one change of its own and not a side effect of a single service's issue. This
/// is another such copy, pinned by this crate's
/// `tests/all/validation_message_rendering.rs`; the migration that moves the rule
/// owns this copy too.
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

/// The requirement one violation states, as this service phrases it: the framework's
/// own sentence for every class, with a `@pattern` reported [`unanchored`].
///
/// Returns `None` for a violation class this service has no wording for, which lets
/// [`constraint_envelope`] decline the whole refusal and keep the framework's
/// wording rather than invent a sentence for it ([`ViolationKind`] is
/// `#[non_exhaustive]`, so a class can be added upstream).
fn requirement(kind: &ViolationKind) -> Option<String> {
    Some(match kind {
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
        ViolationKind::Pattern(pattern) => pattern_requirement(pattern),
        ViolationKind::EnumValue(allowed) => {
            format!("Member must satisfy enum value set: [{}]", allowed.join(", "))
        }
        ViolationKind::UniqueItems => "Member must have unique values".to_string(),
        _ => return None,
    })
}

/// The requirement a value outside a `@pattern` states, as this service phrases it: the
/// framework's own sentence over the expression reported [`unanchored`].
///
/// Named on its own because a handler states it too: the ONE constraint class no walk
/// ahead of a handler can apply is a `@pattern` on a map's KEY (the walk treats a key as a
/// path segment) — so the sentence a handler-stated refusal carries
/// ([`map_key_pattern_refusal`], [`element_pattern_refusal`]) is this same one rather than
/// a second spelling of it.
fn pattern_requirement(pattern: &str) -> String {
    format!(
        "Member must satisfy regular expression pattern: {}",
        unanchored(pattern)
    )
}

/// What a clause states AROUND the requirement an ELEMENT of a list failed: the element's
/// own requirement nested inside this, so the member reported is the list and the rule
/// reported is the one its elements have to satisfy.
const ELEMENT_CONSTRAINT_OPEN: &str = "Member must satisfy constraint: [";

/// The deepest collection nesting one clause walks out of.
///
/// A step out of a collection is spelled `<position>.member`, and a MAP entry's step is the
/// key the CALLER chose — so a key carrying that spelling inside it (`1.member`) leaves a
/// reported path ending exactly as a list element's does. WHICH of the two a member is, is a
/// property of the model and is read off it ([`collapsed`]), so no entry of a declared map is
/// read as a position. A member no input shape of this service declares is left the
/// positional reading, and the ceiling bounds what such a path can ask for: without it, the
/// nesting would grow with the number of steps the path spells.
///
/// How many steps the lists this service's inputs declare can produce is read off the MODEL
/// rather than asserted here: the census below (`SCALAR_ELEMENT_INPUT_LISTS` and
/// `STRUCTURE_ELEMENT_INPUT_LISTS`, checked against the embedded model by the tests at the
/// end of this file) splits them by what their ELEMENTS are. A list of SCALARS reports an
/// element, a path ending at one collection step, so it produces exactly one; a list of
/// STRUCTURES reports a member INSIDE an element, a path that does not end at a collection
/// step and so is never collapsed at all. The ceiling is one past the one step a scalar
/// list can produce, enough to state a list of lists were the model to grow one — and a
/// list whose elements are themselves a collection fails that census rather than quietly
/// needing a deeper ceiling.
const MAX_ELEMENT_DEPTH: usize = 2;

/// Every operation INPUT shape of this service, as the generated schema statics: the shapes
/// [`collapsed`] reads a collection member's KIND off, so a step into a declared map's entry
/// is never read as a list position.
///
/// All of them, not the input of the operation one refusal happened to name: the refusal seam
/// this service also words its clauses through ([`Service::override_refusal`]) is handed the
/// violations alone, with no operation to read an input schema off, and the two paths may not
/// disagree about what a member IS. Regenerate with
/// `grep -h 'const INPUT_SCHEMA' src/ops/*.rs`, which names exactly these statics; the test
/// below fails when one is missing.
const INPUT_SCHEMAS: &[&aws_smithy_schema::Schema] = {
    use crate::ops::types as t;
    &[
        t::DELETE_RESOURCE_PERMISSION_INPUT_SCHEMA,
        t::DEREGISTER_APPLICATION_INPUT_SCHEMA,
        t::GET_APPLICATION_INPUT_SCHEMA,
        t::GET_COMPONENT_INPUT_SCHEMA,
        t::GET_CONFIGURATION_CHECK_OPERATION_INPUT_SCHEMA,
        t::GET_DATABASE_INPUT_SCHEMA,
        t::GET_OPERATION_INPUT_SCHEMA,
        t::GET_RESOURCE_PERMISSION_INPUT_SCHEMA,
        t::LIST_APPLICATIONS_INPUT_SCHEMA,
        t::LIST_COMPONENTS_INPUT_SCHEMA,
        t::LIST_CONFIGURATION_CHECK_DEFINITIONS_INPUT_SCHEMA,
        t::LIST_CONFIGURATION_CHECK_OPERATIONS_INPUT_SCHEMA,
        t::LIST_DATABASES_INPUT_SCHEMA,
        t::LIST_OPERATION_EVENTS_INPUT_SCHEMA,
        t::LIST_OPERATIONS_INPUT_SCHEMA,
        t::LIST_SUB_CHECK_RESULTS_INPUT_SCHEMA,
        t::LIST_SUB_CHECK_RULE_RESULTS_INPUT_SCHEMA,
        t::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        t::PUT_RESOURCE_PERMISSION_INPUT_SCHEMA,
        t::REGISTER_APPLICATION_INPUT_SCHEMA,
        t::START_APPLICATION_INPUT_SCHEMA,
        t::START_APPLICATION_REFRESH_INPUT_SCHEMA,
        t::START_CONFIGURATION_CHECKS_INPUT_SCHEMA,
        t::STOP_APPLICATION_INPUT_SCHEMA,
        t::TAG_RESOURCE_INPUT_SCHEMA,
        t::UNTAG_RESOURCE_INPUT_SCHEMA,
        t::UPDATE_APPLICATION_SETTINGS_INPUT_SCHEMA,
    ]
};

/// This service's Smithy model, as it ships beside this crate: the one source for which of
/// its members the model marks `@sensitive`, and so for which of them a clause states no
/// value at all.
///
/// Embedded from the copy this crate's build script writes out of that file: the model's
/// WIRE FACTS, without the entries nothing here reads, carried as one DEFLATE stream and
/// inflated on the first read rather than held expanded in this binary's read-only data.
static MODEL_JSON: smithy_model_embed::CompressedModel =
    smithy_model_embed::CompressedModel::new(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/com-amazonaws-ssmsap-ssmsap.json.deflate"
    )));

/// The members of this model whose value a refusal WITHHOLDS, read off [`MODEL_JSON`]
/// rather than listed here, so the rule holds for every `@sensitive` member of every
/// operation at whatever depth a refusal names one.
///
/// Built once, on the first refusal that asks, and asked per clause
/// ([`withholds_value`]).
static WITHHELD_MEMBERS: LazyLock<WithheldMembers> =
    LazyLock::new(|| WithheldMembers::from_model(MODEL_JSON.as_str()));

/// Whether the clause stating `violation` quotes NO value, because what it is about is not
/// this service's to disclose.
///
/// Two readings, and either withholds: the flag the framework's own walk sets as it records
/// a violation it refused to store the value of, and this service's own reading of its model
/// ([`WITHHELD_MEMBERS`]) — needed because the collecting half every refused request of this
/// service is worded from (`service_common::validation::refusing_violations_with_lists`) puts
/// the submitted value BACK and clears that flag, for the services whose published clause
/// quotes it. Asking both means the two refusal paths — the wrapper ahead of each operation
/// and [`Service::override_refusal`] — cannot disagree about a member, whether or not the
/// value reached the violation.
fn withholds_value(violation: &Violation) -> bool {
    violation.sensitive || WITHHELD_MEMBERS.withholds_value(&violation.path)
}

/// The member path a clause names, and how many collection steps it walked out of to get
/// there: `instances.1.member` is stated at `instances`, one step out.
///
/// Nothing is walked out of a path that descends into a declared MAP ([`entry_of_a_map`]):
/// such a path's steps are the KEY the caller chose, so `tags.1.member` is the entry `1.member`
/// of a map and not element 1 of a list, however much the two are spelled alike. Which of the
/// two a member is, is a property of the MODEL, read off this service's own input shapes.
///
/// Bounded by [`MAX_ELEMENT_DEPTH`], so a path no input shape places, and that keeps looking
/// like an element step, cannot nest a requirement without end. The element spelling itself is
/// `service_common::validation::list_of_element`'s, the one place in the tree that mirrors
/// the validating walk's path bookkeeping.
fn collapsed(path: &str) -> (&str, usize) {
    if entry_of_a_map(path) {
        return (path, 0);
    }
    let mut at = path;
    let mut depth = 0;
    while depth < MAX_ELEMENT_DEPTH {
        match list_of_element(at) {
            Some(collection) => {
                at = collection;
                depth += 1;
            }
            None => break,
        }
    }
    (at, depth)
}

/// Whether `path` names something INSIDE a map this service's inputs declare — so every
/// segment below that member is spelled from the KEY the caller chose, and none of them is a
/// position.
///
/// Read off the model rather than off the spelling, through the tree's shared reading of the
/// generated input schemas (`service_common::validation_message::declares_map_member` over
/// [`INPUT_SCHEMAS`]): the walk reports an entry whose VALUE failed at the map member followed
/// by that key, and a member INSIDE an entry's value at that key followed by the same
/// collection step a list element gets, so a key carrying digits and that step is spelled
/// exactly like a position. Were the spelling to decide, one constraint on one member would be
/// answered with two differently shaped clauses, the one a caller gets chosen by the text of
/// their own key.
fn entry_of_a_map(path: &str) -> bool {
    match path.split_once('.') {
        Some((member, _)) => {
            service_common::validation_message::declares_map_member(INPUT_SCHEMAS, member)
        }
        // The map member ITSELF: its own constraint (the map's `@length`) is stated at it,
        // with nothing to walk out of.
        None => false,
    }
}

/// What the list at `path` HELD, as a clause states it.
///
/// The request's own list when it is in hand (`service_common::validation::submitted_lists`
/// renders every element the caller sent, in position order); otherwise the elements of
/// that list the walk REFUSED, which is as much of the member's value as the violations
/// themselves know. The fallback understates a list of which only some elements were
/// refused, and is only reached on the path that is handed the violations alone
/// ([`Service::override_refusal`]).
fn list_value(
    violations: &[Violation],
    path: &str,
    lists: &HashMap<String, String>,
) -> Option<String> {
    if let Some(rendered) = lists.get(path) {
        return Some(rendered.clone());
    }
    let mut elements: Vec<&str> = Vec::new();
    for violation in violations {
        let (list, depth) = collapsed(&violation.path);
        if depth == 0 || list != path {
            continue;
        }
        if let Some(value) = violation.value.as_deref() {
            if !elements.contains(&value) {
                elements.push(value);
            }
        }
    }
    (!elements.is_empty()).then(|| format!("[{}]", elements.join(", ")))
}

/// The `ValidationException` message for a refusal: the AWS envelope
/// (`N validation error(s) detected: `) over one clause per failing (member, requirement),
/// joined with `; `.
///
/// A clause states the submitted value, the input position that carries it and the
/// requirement it failed. The value is echoed as it was SUBMITTED — this message is the
/// only place the server reports the offending input back, and a caller comparing the echo
/// against what it sent must see its own bytes — and an ABSENT member, which has no
/// submitted value, is stated as the `null` it was.
///
/// A member the model does not disclose ([`withholds_value`]) is the exception: its clause
/// names the path and the requirement and NO value, the framework's own rendering for a
/// violation whose value it withheld (`Violation::message`). A value the caller sent is not
/// reported as the `null` an absent member is stated as either: the member WAS there, and
/// only its value is not this service's to word into a response.
///
/// A constraint broken by an ELEMENT of a list is stated at the LIST member, with no
/// position and no `member` step: the value echoed is the whole list the member held
/// ([`list_value`]) and the element's requirement is nested inside
/// [`ELEMENT_CONSTRAINT_OPEN`]. Two elements of one list that broke the same rule are
/// therefore ONE clause, while a member that broke two rules still states both. A
/// constraint broken by the list ITSELF (its own `@length`) is not nested, and neither is
/// one broken by a member INSIDE a structure element, which keeps its own full path.
///
/// A constraint broken by the VALUE of a MAP's entry is NOT restated that way: the entry's
/// step is the key the caller chose rather than a position ([`collapsed`]), so the clause
/// names the entry's own path and states that value's own requirement, un-nested and quoting
/// the value the entry held — and two offending entries of one map are two clauses, whatever
/// their keys are spelled like.
///
/// `None` declines the whole refusal, which keeps the framework's own wording: a violation
/// class this service has no requirement sentence for would otherwise be stated as a clause
/// with no requirement at all.
fn constraint_message(
    violations: &[Violation],
    lists: &HashMap<String, String>,
) -> Option<String> {
    let mut stated: HashSet<(String, String)> = HashSet::new();
    let mut clauses: Vec<String> = Vec::new();
    for violation in violations {
        let (path, depth) = collapsed(&violation.path);
        let mut requirement = requirement(&violation.kind)?;
        for _ in 0..depth {
            requirement = format!("{ELEMENT_CONSTRAINT_OPEN}{requirement}]");
        }
        if !stated.insert((path.to_string(), requirement.clone())) {
            continue;
        }
        if withholds_value(violation) {
            // Asked before the value halves below, because what a withheld clause states is
            // neither of them: not the value — restored or not — and not the `null` of a
            // member that was never sent. A list whose ELEMENTS are not disclosed is
            // withheld by the same reading, since any segment of the path decides, so the
            // whole list is never quoted in its place either.
            clauses.push(format!(
                "Value at '{path}' failed to satisfy constraint: {requirement}"
            ));
            continue;
        }
        let held = (depth > 0)
            .then(|| list_value(violations, path, lists))
            .flatten();
        clauses.push(match (&violation.value, held) {
            (None, _) => {
                format!("Value null at '{path}' failed to satisfy constraint: {requirement}")
            }
            (Some(submitted), held) => {
                let shown = held.as_deref().unwrap_or(submitted.as_str());
                format!("Value '{shown}' at '{path}' failed to satisfy constraint: {requirement}")
            }
        });
    }
    envelope(&clauses)
}

/// AWS's envelope over the clauses of one refusal: `1 validation error detected: <clause>`
/// for one, `<N> validation errors detected: <clause>; <clause>` for several.
///
/// The wording is the framework's own (`aws_smithy_schema_server::constraints::envelope`),
/// which cannot be CALLED here because it renders each clause from a [`Violation`] and a
/// nested element requirement is not a [`ViolationKind`] any violation carries. The two are
/// pinned against each other in [`tests`].
fn envelope(clauses: &[String]) -> Option<String> {
    match clauses.len() {
        0 => None,
        1 => Some(format!("1 validation error detected: {}", clauses[0])),
        n => Some(format!(
            "{n} validation errors detected: {}",
            clauses.join("; ")
        )),
    }
}

/// [`constraint_message`] for the path that is handed the violations ALONE, with no
/// request's lists to read ([`Service::override_refusal`]).
fn constraint_envelope(violations: &[Violation]) -> Option<String> {
    constraint_message(violations, &HashMap::new())
}

/// The whole `ValidationException` message for a MAP whose KEY is outside the `@pattern`
/// the map's KEY SHAPE declares.
///
/// A HANDLER states this, because no walk ahead of one can: the validating walk treats a
/// map's key as a path segment rather than as a constrained leaf, so it applies no
/// constraint a key shape declares. The wording is still the framework's envelope and
/// clause over the map MEMBER, with the requirement a KEY has to satisfy listed as such
/// and no value quoted — a map has no scalar rendering to echo — and the requirement
/// sentence is [`pattern_requirement`]'s, the same one a reported member gets, so a clause
/// about a key cannot drift from a clause about a member.
pub(crate) fn map_key_pattern_refusal(member_path: &str, pattern: &str) -> String {
    let clause = format!(
        "Value at '{member_path}' failed to satisfy constraint: Map keys must satisfy \
         constraint: {}",
        service_common::validation_message::bracketed_findings(&[pattern_requirement(pattern)])
    );
    match envelope(std::slice::from_ref(&clause)) {
        Some(stated) => stated,
        None => clause,
    }
}

/// The whole `ValidationException` message for a LIST one of whose ELEMENTS is outside the
/// `@pattern` the element shape declares, for a handler that applies that expression itself
/// — the one reading of a tag key's form this service holds, whichever member a key
/// arrived on.
///
/// Worded by the SAME renderer every refused request of this service is worded by
/// ([`constraint_message`]), handed the violation the walk would have reported — at the
/// element's own path, spelled by the walk's own path builder — and the list the caller
/// sent: so the clause lands at the LIST member quoting the whole list, and two elements
/// breaking one rule are one clause, exactly as when the walk reports them. `position` is
/// the 1-based position of the offending element.
pub(crate) fn element_pattern_refusal(
    member_path: &str,
    elements: &[String],
    position: usize,
    pattern: &str,
) -> String {
    use aws_smithy_schema_server::constraints::path;

    let violation = Violation {
        path: path::join(&[member_path.to_string(), path::element(position)]),
        kind: ViolationKind::Pattern(pattern.to_string()),
        value: Some(
            elements
                .get(position.saturating_sub(1))
                .cloned()
                .unwrap_or_default(),
        ),
        sensitive: false,
    };
    // The value a clause states at a list member is the whole list, rendered the way the
    // walk's own collector renders one (`service_common::validation::submitted_lists`):
    // the elements in position order, comma-separated, in brackets.
    let lists: HashMap<String, String> = [(
        member_path.to_string(),
        format!("[{}]", elements.join(", ")),
    )]
    .into_iter()
    .collect();
    constraint_message(std::slice::from_ref(&violation), &lists)
        .unwrap_or_else(|| violation.message())
}

/// The `com-amazonaws-ssmsap-ssmsap` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same modelled operations the generated table holds, each wrapped in
    /// [`StatedPerOperation`] so a refused request is worded the way this service words it,
    /// with the request's own lists in hand. Keyed by the routing key the protocol resolves
    /// — the key the generated table uses — and built from the SAME shared engine, so a
    /// wrapped operation reads and writes the one store.
    stated: OperationRoutingTable,
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each wrapped in
/// [`StatedPerOperation`] and keyed by its operation shape name — the routing key
/// `ServerProtocol::routing_key` resolves and the generated table is keyed by.
macro_rules! stated_operations {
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

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        let mut stated = OperationRoutingTable::new();
        // EVERY modelled operation (27 of them, one per file in `src/ops/`), because the
        // rule is the SERVICE's and not one operation's: an operation whose input declares
        // no constrained list simply never has such a violation to state, which the wrapper
        // reads off that operation's own input schema. An operation added later is added
        // here as well, or it answers a refusal without the request's lists in hand; the
        // test below fails when one is missing.
        stated_operations!(
            stated,
            engine,
            delete_resource_permission::DeleteResourcePermission,
            deregister_application::DeregisterApplication,
            get_application::GetApplication,
            get_component::GetComponent,
            get_configuration_check_operation::GetConfigurationCheckOperation,
            get_database::GetDatabase,
            get_operation::GetOperation,
            get_resource_permission::GetResourcePermission,
            list_applications::ListApplications,
            list_components::ListComponents,
            list_configuration_check_definitions::ListConfigurationCheckDefinitions,
            list_configuration_check_operations::ListConfigurationCheckOperations,
            list_databases::ListDatabases,
            list_operation_events::ListOperationEvents,
            list_operations::ListOperations,
            list_sub_check_results::ListSubCheckResults,
            list_sub_check_rule_results::ListSubCheckRuleResults,
            list_tags_for_resource::ListTagsForResource,
            put_resource_permission::PutResourcePermission,
            register_application::RegisterApplication,
            start_application::StartApplication,
            start_application_refresh::StartApplicationRefresh,
            start_configuration_checks::StartConfigurationChecks,
            stop_application::StopApplication,
            tag_resource::TagResource,
            untag_resource::UntagResource,
            update_application_settings::UpdateApplicationSettings,
        );
        Self {
            entry: crate::ServiceDefinition::new(engine),
            stated,
        }
    }
}

/// One modelled operation, served so that a refused request is stated the way this service
/// states it — in particular with the value a clause quotes at a LIST member, which is the
/// whole list the caller sent and which no [`Violation`] carries.
///
/// Nothing else is re-implemented. A request this wrapper does not refuse is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle ->
/// serialize, telemetry and every modelled error. The violations come from the framework's
/// own machinery ([`stated_refusal`]), so this cannot refuse a request the framework's own
/// walk would accept, nor accept one it would refuse. The cost is that a request this
/// wrapper does not refuse is read twice, once here and once in the operation's own
/// sequence, because the framework hands no already-built input to an operation. The
/// structurally right place for the collecting half is the frozen crate — handing a handler,
/// or `override_refusal`, the input it already built — which
/// `services/common/src/validation.rs` records as the core seam this re-read exists only
/// until.
struct StatedPerOperation<O> {
    operation: O,
}

impl<O> StatedPerOperation<O> {
    /// Wrap one operation, already constructed from the shared engine.
    fn new(operation: O) -> Self {
        Self { operation }
    }
}

/// This service's answer to every modelled constraint `req` breaks, for the operation `O`:
/// the violations the framework's own walk finds and the wording this file gives them.
/// `None` when the request breaks none — and for a failure that is NOT a refusal (a body
/// the codec cannot read at all, a member of the wrong type), which the framework's own
/// walk answers in its own envelope.
///
/// The collecting half is the tree's shared one,
/// `service_common::validation::refusing_violations_with_lists`: one read of the request
/// yields the framework's own violations (the protocol's deserializer for an absent
/// `@required` member, `constraints::validate` over the built input) with each value echo
/// restored to the bytes the caller sent, plus the request's own lists — the value a clause
/// states at a LIST member. Nothing is re-checked here, and no second copy of that walk
/// lives in this crate: both halves are bounded where those bounds are stated.
fn stated_refusal<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(Vec<Violation>, Refused)> {
    let (violations, lists) =
        service_common::validation::refusing_violations_with_lists::<O>(protocol, req);
    if violations.is_empty() {
        return None;
    }
    let stated = Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: constraint_message(&violations, &lists)?,
    };
    Some((violations, stated))
}

/// One response as the future this seam hands back: the answer is already in hand, so the
/// future is a ready one.
///
/// Non-generic ON PURPOSE, and the reason [`StatedPerOperation::run`] wraps no `async` block
/// of its own: a body generic in the operation is compiled once per operation of this service,
/// and the one integration-test binary of this workspace links every service crate at once,
/// unoptimised, where nothing is inlined away. The refusal branch below is therefore this one
/// body for all 27 operations, and the served branch hands back the operation's own future
/// unchanged rather than awaiting it inside a second state machine per operation.
fn answered(response: RtResponse) -> BoxFuture<'static, RtResponse> {
    Box::pin(std::future::ready(response))
}

impl<O> ErasedOperation for StatedPerOperation<O>
where
    O: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The definition is read, used and dropped inside each statement:
        // `&dyn ErasedServiceDefinition` is not `Sync`, so nothing of it may be held by the
        // future handed back, which would make that future non-`Send`.
        match stated_refusal::<O>(svc.definition().protocol(), req) {
            Some((violations, stated)) => answered(svc.definition().refusal_response(
                ProtocolError::Invalid(violations),
                Some(stated),
                req,
            )),
            // Not refused: the generated sequence owns deserialize -> validate -> handle ->
            // serialize, and its own future is handed back as it is.
            None => self.operation.run(svc, req, ctx),
        }
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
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
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — wrapped in [`StatedPerOperation`]
        // so a refused request is worded with the request's own lists in hand. A key the
        // model does not name resolves to `None` here exactly as it does in the generated
        // table, so the router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.stated.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. It is handed the violations ALONE — no request — so a
        // clause stated at a LIST member has only the REFUSED elements of that list to
        // quote; `StatedPerOperation` answers a modelled operation's refusals before this
        // walk is reached, with the list the caller sent in hand. A refusal that gets here
        // anyway is still stated by the SAME wording, so the two paths cannot differ on
        // anything but how much of a list's value is known.
        //
        // The differences from the framework's own wording are the requirement a
        // `@pattern` violation states — the expression without the model's outer
        // anchors (see [`unanchored`]) — and the member a constraint broken by a
        // list's ELEMENT is attributed to (see [`constraint_message`]). The count, the
        // clause form, the echoed value — withheld for a member the model does not
        // disclose, exactly as the framework withholds it ([`withholds_value`]) — and the
        // envelope stay the framework's, and the code stays the modelled
        // `ValidationException` (HTTP 400) the framework would have answered.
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
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    /// Every `@pattern` this service's model declares, paired with the expression a
    /// requirement must name: the modelled spelling with its OUTER anchors removed.
    ///
    /// That the census is complete is not a sentence to be taken on trust: the rows are
    /// checked against the model this crate embeds, name by name and expression by
    /// expression, by [`the_census_names_every_pattern_the_model_declares`]. So a shape
    /// the model gains a `@pattern` on — or one a row here names that the model no longer
    /// declares with that expression — fails this target instead of leaving the rendering
    /// of a requirement this service really answers with asserted by nothing.
    const MODELLED_PATTERNS: &[(&str, &str, &str)] = &[
        ("ApplicationId", r"^[\w\d\.-]+$", r"[\w\d\.-]+"),
        ("ComponentId", r"^[\w\d-]+$", r"[\w\d-]+"),
        (
            "AppRegistryArn",
            r"^arn:aws:servicecatalog:[a-z0-9:\/-]+$",
            r"arn:aws:servicecatalog:[a-z0-9:\/-]+",
        ),
        ("NextToken", r"^.{16,2048}$", r".{16,2048}"),
        (
            "OperationId",
            r"^[{]?[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}[}]?$",
            r"[{]?[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}[}]?",
        ),
        ("SID", r"^[A-Z][A-Z0-9]{2}$", r"[A-Z][A-Z0-9]{2}"),
        ("SAPInstanceNumber", r"^[0-9]{2}$", r"[0-9]{2}"),
        ("TagKey", r"^[a-zA-Z+-=._:/]+$", r"[a-zA-Z+-=._:/]+"),
        // The two identifier shapes a configuration check's results are addressed by
        // spell the same expression `OperationId` does; each is still its own declaration,
        // so each is its own row.
        (
            "SubCheckResultId",
            r"^[{]?[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}[}]?$",
            r"[{]?[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}[}]?",
        ),
        (
            "RuleResultId",
            r"^[{]?[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}[}]?$",
            r"[{]?[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}[}]?",
        ),
        // The type an operation event names its resource by: three `::`-separated runs.
        (
            "OperationEventResourceType",
            r"^[\w]+::[\w]+::[\w]+$",
            r"[\w]+::[\w]+::[\w]+",
        ),
        // `DatabaseId` spells only the end anchor, which is still an outer one.
        ("DatabaseId", r"[\w\d]+$", r"[\w\d]+"),
        // Only the OUTER anchors go: the `$` and `^` either side of `SsmSapArn`'s
        // alternation belong to its branches, so they are part of the expression.
        (
            "SsmSapArn",
            r"^arn:(.+:){2,4}.+$|^arn:(.+:){1,3}.+\/.+$",
            r"arn:(.+:){2,4}.+$|^arn:(.+:){1,3}.+\/.+",
        ),
        // `Arn` — the shape the resource-permission and tagging members target — declares
        // that same alternation as its own `@pattern`, so the inner pair survives here too.
        (
            "Arn",
            r"^arn:(.+:){2,4}.+$|^arn:(.+:){1,3}.+\/.+$",
            r"arn:(.+:){2,4}.+$|^arn:(.+:){1,3}.+\/.+",
        ),
        // The one declaration whose expression no other row spells: an Amazon EC2
        // instance id at either of its two widths, alternated — and the `$|^` between the
        // branches is the alternation's, not the model's wrapping, so it stays.
        (
            "InstanceId",
            r"^i-[\w\d]{8}$|^i-[\w\d]{17}$",
            r"i-[\w\d]{8}$|^i-[\w\d]{17}",
        ),
    ];

    /// How the Smithy AST spells the `@pattern` trait.
    const PATTERN_TRAIT: &str = "smithy.api#pattern";

    /// Every `@pattern` the model declares, as `(what declares it, the expression)`: a
    /// shape's own trait under that shape's name, a member's under `Shape$Member`.
    ///
    /// Read off [`MODEL_JSON`] — the copy of this crate's own model the build embeds, the
    /// same one a refusal reads its withheld members from — so the census above is checked
    /// against the model this service is generated from rather than against a list of
    /// shapes someone read out of it once.
    fn declared_patterns() -> Vec<(String, String)> {
        let model: serde_json::Value =
            serde_json::from_str(MODEL_JSON.as_str()).expect("the embedded model is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("the embedded model declares shapes");
        let mut declared: Vec<(String, String)> = Vec::new();
        for (id, shape) in shapes {
            let name = id.rsplit('#').next().unwrap_or(id).to_string();
            if let Some(pattern) = shape["traits"][PATTERN_TRAIT].as_str() {
                declared.push((name.clone(), pattern.to_string()));
            }
            let Some(members) = shape["members"].as_object() else {
                continue;
            };
            for (member, declaration) in members {
                if let Some(pattern) = declaration["traits"][PATTERN_TRAIT].as_str() {
                    declared.push((format!("{name}${member}"), pattern.to_string()));
                }
            }
        }
        declared
    }

    #[test]
    fn the_census_names_every_pattern_the_model_declares() {
        let declared = declared_patterns();
        assert!(
            !declared.is_empty(),
            "the embedded model must declare the @patterns this service reports, got none"
        );

        for (shape, modelled) in &declared {
            let row = MODELLED_PATTERNS
                .iter()
                .find(|(name, _, _)| *name == shape.as_str());
            let Some((_, census, _)) = row else {
                panic!(
                    "case {shape:?}: the census states it names every @pattern the model \
                     declares, and names no row for this one ({modelled:?})"
                );
            };
            assert_eq!(
                *census,
                modelled.as_str(),
                "case {shape:?}: expected the census to carry the modelled spelling \
                 {modelled:?}, got {census:?}"
            );
        }

        // And the other way: a row naming an expression the model does not declare would
        // pin a rendering of nothing.
        for (shape, modelled, _) in MODELLED_PATTERNS {
            assert!(
                declared
                    .iter()
                    .any(|(name, pattern)| name == shape && pattern == modelled),
                "case {shape:?}: the census names a @pattern the model does not declare \
                 ({modelled:?}), among {declared:?}"
            );
        }
    }

    #[test]
    fn every_modelled_pattern_is_reported_without_its_outer_anchors() {
        for (shape, modelled, expected) in MODELLED_PATTERNS {
            let reported = unanchored(modelled);
            assert_eq!(
                reported, *expected,
                "case {shape:?}: expected the requirement to name {expected:?}, got \
                 {reported:?}"
            );
        }
    }

    #[test]
    fn an_escaped_trailing_dollar_is_a_literal_and_stays() {
        // A `$` preceded by an odd number of backslashes is a dollar sign inside the
        // expression rather than the end anchor; one past an even number is the anchor.
        let cases: &[(&str, &str)] = &[
            (r"^cost\$", r"cost\$"),
            (r"^cost\$$", r"cost\$"),
            (r"^cost\\$", r"cost\\"),
            ("^$", ""),
        ];
        for (modelled, expected) in cases {
            let reported = unanchored(modelled);
            assert_eq!(
                reported, *expected,
                "case {modelled:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    #[test]
    fn only_the_pattern_requirement_differs_from_the_frameworks_own_wording() {
        let pattern = Violation {
            path: "applicationId".to_string(),
            kind: ViolationKind::Pattern(r"^[\w\d\.-]+$".to_string()),
            value: Some("bad app id!".to_string()),
            sensitive: false,
        };
        let stated = constraint_envelope(std::slice::from_ref(&pattern))
            .expect("one clause is stated");
        assert_eq!(
            stated,
            "1 validation error detected: Value 'bad app id!' at 'applicationId' failed \
             to satisfy constraint: Member must satisfy regular expression pattern: \
             [\\w\\d\\.-]+",
            "case \"a pattern clause\": got {stated:?}"
        );

        // Every other class keeps the sentence the framework (and AWS) states, which
        // `Violation::message` renders.
        for kind in [
            ViolationKind::MissingRequiredMember,
            ViolationKind::MinLength(1),
            ViolationKind::MaxLength(60),
            ViolationKind::MinValue("1".to_string()),
            ViolationKind::MaxValue("50".to_string()),
            ViolationKind::UniqueItems,
        ] {
            let violation = Violation {
                path: "applicationId".to_string(),
                kind: kind.clone(),
                value: match kind {
                    ViolationKind::MissingRequiredMember => None,
                    _ => Some("x".to_string()),
                },
                sensitive: false,
            };
            let stated = constraint_envelope(std::slice::from_ref(&violation))
                .expect("one clause is stated");
            let framework =
                aws_smithy_schema_server::constraints::envelope(std::slice::from_ref(
                    &violation,
                ))
                .expect("the framework states it");
            assert_eq!(
                stated, framework,
                "case {kind:?}: expected the framework's own wording {framework:?}, got \
                 {stated:?}"
            );
        }

        assert!(
            constraint_envelope(&[]).is_none(),
            "case \"no violations\": there is nothing to state"
        );
    }

    /// A violation of `kind` at `path` holding `value`.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// The count and the join are the framework's, for every clause count a refusal can
    /// carry — pinned against the framework's own renderer, which [`envelope`] cannot call
    /// because a nested element requirement is no [`ViolationKind`].
    #[test]
    fn the_envelope_counts_and_joins_clauses_the_way_the_framework_does() {
        for count in 0_usize..4 {
            let violations: Vec<Violation> = (0..count)
                .map(|index| {
                    violation(
                        &format!("member{index}"),
                        ViolationKind::MaxLength(8),
                        Some("too long a value"),
                    )
                })
                .collect();
            let framework = aws_smithy_schema_server::constraints::envelope(&violations);
            let clauses: Vec<String> = violations.iter().map(Violation::message).collect();
            let mine = envelope(&clauses);
            assert_eq!(
                mine, framework,
                "case {count} clause(s): expected the framework's envelope {framework:?}, \
                 got {mine:?}"
            );
        }
    }

    /// A constraint broken by an ELEMENT of a list is stated at the LIST member, whatever
    /// the constraint class — and a failure that is NOT on an element keeps its own path.
    #[test]
    fn an_elements_failure_is_stated_at_its_list_with_the_requirement_nested() {
        // (case, violation, the whole expected message)
        let rows = [
            (
                "an element outside its enum value set",
                violation(
                    "configurationCheckIds.1.member",
                    ViolationKind::EnumValue(vec![
                        "SAP_CHECK_01".to_string(),
                        "SAP_CHECK_02".to_string(),
                        "SAP_CHECK_03".to_string(),
                    ]),
                    Some("SAP_CHECK_NOT_A_REAL_ID"),
                ),
                "1 validation error detected: Value '[SAP_CHECK_NOT_A_REAL_ID]' at \
                 'configurationCheckIds' failed to satisfy constraint: Member must satisfy \
                 constraint: [Member must satisfy enum value set: [SAP_CHECK_01, \
                 SAP_CHECK_02, SAP_CHECK_03]]",
            ),
            (
                "an element outside its pattern, at a position past the first",
                violation(
                    "instances.3.member",
                    ViolationKind::Pattern(r"^i-[\w\d]{8}$|^i-[\w\d]{17}$".to_string()),
                    Some("not-an-instance"),
                ),
                "1 validation error detected: Value '[not-an-instance]' at 'instances' \
                 failed to satisfy constraint: Member must satisfy constraint: [Member must \
                 satisfy regular expression pattern: i-[\\w\\d]{8}$|^i-[\\w\\d]{17}]",
            ),
            (
                "an element shorter than its minimum",
                violation("tagKeys.1.member", ViolationKind::MinLength(1), Some("")),
                "1 validation error detected: Value '[]' at 'tagKeys' failed to satisfy \
                 constraint: Member must satisfy constraint: [Member must have length \
                 greater than or equal to 1]",
            ),
            (
                // The LIST's own constraint, not an element's: stated at the same path and
                // NOT nested.
                "the list's own length",
                violation("instances", ViolationKind::MaxLength(1), Some("2 items")),
                "1 validation error detected: Value '2 items' at 'instances' failed to \
                 satisfy constraint: Member must have length less than or equal to 1",
            ),
            (
                // A member INSIDE a structure element keeps its own full path.
                "a member of a structure element",
                violation("filters.1.member.name", ViolationKind::MinLength(1), Some("")),
                "1 validation error detected: Value '' at 'filters.1.member.name' failed to \
                 satisfy constraint: Member must have length greater than or equal to 1",
            ),
            (
                // A map entry's step carries the caller's key, not a position.
                "a map entry value",
                violation(
                    "tags.someKey.member",
                    ViolationKind::MaxLength(256),
                    Some("over long"),
                ),
                "1 validation error detected: Value 'over long' at 'tags.someKey.member' \
                 failed to satisfy constraint: Member must have length less than or equal \
                 to 256",
            ),
            (
                "an absent required member",
                violation("applicationId", ViolationKind::MissingRequiredMember, None),
                "1 validation error detected: Value null at 'applicationId' failed to \
                 satisfy constraint: Member must not be null",
            ),
        ];

        for (case, violation, expected) in rows {
            let stated = constraint_envelope(std::slice::from_ref(&violation))
                .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal is stated"));
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// A value no clause of this service words into a response, so a test asserting on
    /// the whole message also asserts the value is nowhere in it.
    const WITHHELD_SECRET: &str = "sap-hana-admin-secret-arn";

    /// The paths a refusal names the one `@sensitive` member of this service's inputs at:
    /// `ApplicationCredential$SecretId`, reached through `RegisterApplication$Credentials`
    /// and `UpdateApplicationSettings`'s two credential lists, as the validating walk
    /// spells a path into a list of structures. Source: `smithy_query(query="shape",
    /// shape="ApplicationCredential")` — `SecretId` is `@sensitive` with `@length(min: 1,
    /// max: 100)`.
    const SECRET_MEMBER_PATHS: &[&str] = &[
        "credentials.1.member.secretId",
        "credentialsToAddOrUpdate.2.member.secretId",
        "credentialsToRemove.1.member.secretId",
    ];

    /// A clause about a member the model does not disclose names the path and the
    /// requirement and NO value — whether the violation reached this file still carrying
    /// the framework's withholding flag ([`Service::override_refusal`]) or with the
    /// submitted value put back by the collecting half ([`stated_refusal`]).
    #[test]
    fn a_clause_about_a_sensitive_member_states_no_value_on_either_path() {
        for path in SECRET_MEMBER_PATHS {
            // (case, the violation as that path hands it over)
            let rows = [
                (
                    "the framework's own withholding",
                    Violation {
                        path: (*path).to_string(),
                        kind: ViolationKind::MaxLength(100),
                        value: None,
                        sensitive: true,
                    },
                ),
                (
                    "the value the collecting half put back",
                    Violation {
                        path: (*path).to_string(),
                        kind: ViolationKind::MaxLength(100),
                        value: Some(WITHHELD_SECRET.to_string()),
                        sensitive: false,
                    },
                ),
                (
                    "a value the framework had already elided",
                    Violation {
                        path: (*path).to_string(),
                        kind: ViolationKind::MinLength(1),
                        value: Some(format!("{WITHHELD_SECRET}... [4096 bytes]")),
                        sensitive: false,
                    },
                ),
            ];
            for (case, violation) in rows {
                let stated = constraint_envelope(std::slice::from_ref(&violation))
                    .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal is stated"));
                let requirement = requirement(&violation.kind).expect("a stated class");
                let expected = format!(
                    "1 validation error detected: Value at '{path}' failed to satisfy \
                     constraint: {requirement}"
                );
                assert_eq!(
                    stated, expected,
                    "case {case:?} at {path:?}: expected {expected:?}, got {stated:?}"
                );
                assert!(
                    !stated.contains(WITHHELD_SECRET),
                    "case {case:?} at {path:?}: expected no part of the value in the \
                     message, got {stated:?}"
                );
            }

            // And the clause is the framework's own rendering for a violation it marked
            // withheld, so the two cannot drift apart.
            let withheld = Violation {
                path: (*path).to_string(),
                kind: ViolationKind::MaxLength(100),
                value: None,
                sensitive: true,
            };
            let framework = aws_smithy_schema_server::constraints::envelope(
                std::slice::from_ref(&withheld),
            )
            .expect("the framework states it");
            let stated =
                constraint_envelope(std::slice::from_ref(&withheld)).expect("one clause");
            assert_eq!(
                stated, framework,
                "case \"the framework's wording\" at {path:?}: expected {framework:?}, got \
                 {stated:?}"
            );
        }
    }

    /// Which members are withheld is read off the MODEL, so the member beside a secret in
    /// the same structure — and every other member of this service's inputs — keeps the
    /// value half a clause states.
    #[test]
    fn only_the_models_sensitive_members_are_withheld() {
        assert!(
            WITHHELD_MEMBERS.names().contains("secretId"),
            "case \"the model's sensitive member\": expected secretId to be withheld, got \
             the withheld set {:?}",
            WITHHELD_MEMBERS.names()
        );
        // (case, the path a clause is stated at)
        let disclosed = [
            ("the member beside the secret", "credentials.1.member.databaseName"),
            ("the credential's type", "credentials.1.member.credentialType"),
            ("the list the credentials sit in", "credentials"),
            ("a scalar member of the same input", "applicationId"),
            ("a member of another operation", "nextToken"),
        ];
        for (case, path) in disclosed {
            let violation = violation(path, ViolationKind::MinLength(1), Some(""));
            assert!(
                !withholds_value(&violation),
                "case {case:?}: expected the clause at {path:?} to quote its value, got the \
                 withheld set {:?}",
                WITHHELD_MEMBERS.names()
            );
        }
    }

    /// The value a clause states at a list member is the WHOLE list when the request's
    /// lists are in hand, and the refused elements when only the violations are — and two
    /// elements breaking ONE rule are one clause, not two.
    #[test]
    fn a_list_clause_states_the_whole_list_when_it_is_in_hand() {
        let allowed = ViolationKind::EnumValue(vec!["SAP_CHECK_01".to_string()]);
        let violations = vec![
            violation(
                "configurationCheckIds.2.member",
                allowed.clone(),
                Some("NOPE_ONE"),
            ),
            violation(
                "configurationCheckIds.3.member",
                allowed,
                Some("NOPE_TWO"),
            ),
        ];
        let lists: HashMap<String, String> = [(
            "configurationCheckIds".to_string(),
            "[SAP_CHECK_01, NOPE_ONE, NOPE_TWO]".to_string(),
        )]
        .into_iter()
        .collect();

        let with_lists =
            constraint_message(&violations, &lists).expect("a constraint refusal is stated");
        assert_eq!(
            with_lists,
            "1 validation error detected: Value '[SAP_CHECK_01, NOPE_ONE, NOPE_TWO]' at \
             'configurationCheckIds' failed to satisfy constraint: Member must satisfy \
             constraint: [Member must satisfy enum value set: [SAP_CHECK_01]]",
            "case \"the request's lists in hand\": got {with_lists:?}"
        );

        let without = constraint_envelope(&violations).expect("a constraint refusal is stated");
        assert_eq!(
            without,
            "1 validation error detected: Value '[NOPE_ONE, NOPE_TWO]' at \
             'configurationCheckIds' failed to satisfy constraint: Member must satisfy \
             constraint: [Member must satisfy enum value set: [SAP_CHECK_01]]",
            "case \"the violations alone\": got {without:?}"
        );
    }

    /// A path that keeps looking like an element step nests at most [`MAX_ELEMENT_DEPTH`]
    /// times, so the nesting a request can ask for is bounded.
    #[test]
    fn the_element_nesting_is_bounded() {
        let deep = format!("outer{}", ".1.member".repeat(8));
        let (path, depth) = collapsed(&deep);
        assert_eq!(
            depth, MAX_ELEMENT_DEPTH,
            "case {deep:?}: expected at most {MAX_ELEMENT_DEPTH} steps out, got {depth}"
        );
        assert!(
            path.starts_with("outer"),
            "case {deep:?}: expected the remaining path to start at the outermost member, \
             got {path:?}"
        );
        let stated = constraint_envelope(&[violation(
            &deep,
            ViolationKind::MinLength(1),
            Some(""),
        )])
        .expect("a constraint refusal is stated");
        assert_eq!(
            stated.matches(ELEMENT_CONSTRAINT_OPEN).count(),
            MAX_ELEMENT_DEPTH,
            "case {deep:?}: expected {MAX_ELEMENT_DEPTH} nested requirements, got {stated:?}"
        );
    }

    /// The lists this service's inputs declare whose ELEMENTS are scalars: the lists a
    /// clause is ever stated at the list member for, and so the ones [`MAX_ELEMENT_DEPTH`]
    /// is measured against — one step each.
    ///
    /// Alphabetical, and checked name by name against the embedded model by
    /// [`the_census_names_every_list_this_services_inputs_declare`], so neither half of this
    /// census is a sentence to be taken on trust.
    const SCALAR_ELEMENT_INPUT_LISTS: &[&str] = &[
        "ConfigurationCheckTypeList",
        "InstanceList",
        "TagKeyList",
    ];

    /// The lists this service's inputs declare whose ELEMENTS are structures: a constraint
    /// broken inside one of these is declared on a member of the ELEMENT, so the path
    /// reported ends at that member rather than at a collection step and nothing is walked
    /// out of it — no step, and no nesting.
    ///
    /// Alphabetical, and checked the same way as its scalar counterpart above.
    const STRUCTURE_ELEMENT_INPUT_LISTS: &[&str] = &[
        "ApplicationCredentialList",
        "ComponentInfoList",
        "FilterList",
    ];

    /// One list this service's inputs declare, as the model states it.
    #[derive(Debug, Default)]
    struct InputList {
        /// The TYPE the model declares the list's ELEMENT shape with.
        element: String,
        /// The members this list is reached on, under the model's own spelling of each; a
        /// path names one as `aws_smithy_schema_server::constraints::path::member` spells it.
        members: BTreeSet<String>,
        /// The members a STRUCTURE element declares, under the model's spelling too; empty
        /// for a list of scalars, which has none.
        element_members: BTreeSet<String>,
        /// The shape ids read into this row, namespace included: the census is keyed by the
        /// SHORT name a reader names a list by, so two shapes sharing one short name would
        /// otherwise merge into one row unnoticed.
        shape_ids: BTreeSet<String>,
    }

    /// Every list shape reachable from an operation INPUT of this service, keyed by the
    /// list's own name.
    ///
    /// Read off [`MODEL_JSON`], transitively from each operation's input shape — a list is an
    /// input list wherever it is reached from one, at whatever depth — so the census above
    /// is held against the model this crate is generated from rather than against a set of
    /// shapes someone read out of it once. A target the model does not declare is a shape of
    /// the Smithy prelude (`smithy.api#String` and its siblings), every one of which is a
    /// scalar.
    fn input_lists() -> BTreeMap<String, InputList> {
        let model: serde_json::Value =
            serde_json::from_str(MODEL_JSON.as_str()).expect("the embedded model is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let mut pending: Vec<String> = shapes
            .values()
            .filter(|shape| shape["type"] == "operation")
            .filter_map(|shape| shape["input"]["target"].as_str())
            .map(str::to_string)
            .collect();
        let mut seen: HashSet<String> = pending.iter().cloned().collect();
        let mut lists: BTreeMap<String, InputList> = BTreeMap::new();
        let short = |id: &str| id.rsplit('#').next().unwrap_or(id).to_string();
        while let Some(id) = pending.pop() {
            let Some(shape) = shapes.get(&id) else {
                // A prelude shape, which declares no member to walk into.
                continue;
            };
            let mut targets: Vec<String> = Vec::new();
            if let Some(members) = shape["members"].as_object() {
                for (member, declaration) in members {
                    let Some(target) = declaration["target"].as_str() else {
                        continue;
                    };
                    targets.push(target.to_string());
                    if shapes.get(target).is_some_and(|held| held["type"] == "list") {
                        let entry = lists.entry(short(target)).or_default();
                        entry.members.insert(member.clone());
                        entry.shape_ids.insert(target.to_string());
                    }
                }
            }
            // A list's element, and a map's key and value: the three ways a collection names
            // the shape it holds.
            for held in ["member", "key", "value"] {
                if let Some(target) = shape[held]["target"].as_str() {
                    targets.push(target.to_string());
                }
            }
            if shape["type"] == "list" {
                let element = shape["member"]["target"]
                    .as_str()
                    .expect("a declared list names its element shape");
                let held = shapes.get(element);
                let entry = lists.entry(short(&id)).or_default();
                entry.shape_ids.insert(id.clone());
                entry.element = held
                    .and_then(|shape| shape["type"].as_str())
                    .unwrap_or("string")
                    .to_string();
                if let Some(members) = held.and_then(|shape| shape["members"].as_object()) {
                    entry.element_members.extend(members.keys().cloned());
                }
            }
            for target in targets {
                if seen.insert(target.clone()) {
                    pending.push(target);
                }
            }
        }
        lists
    }

    /// RULE: the census [`MAX_ELEMENT_DEPTH`] rests on names every list this service's
    /// inputs declare, split by what its ELEMENTS are — so a list the model gains, or one
    /// whose element shape changes kind, fails here instead of leaving the ceiling resting
    /// on a premise the model contradicts.
    #[test]
    fn the_census_names_every_list_this_services_inputs_declare() {
        let declared = input_lists();
        assert!(
            !declared.is_empty(),
            "the embedded model must declare the lists this service's inputs carry, got none"
        );

        let mut scalars: Vec<&str> = Vec::new();
        let mut structures: Vec<&str> = Vec::new();
        for (list, declaration) in &declared {
            assert!(
                !declaration.members.is_empty(),
                "case {list:?}: an input list is reached on a member of an input shape, and \
                 this one is reached on none: {declaration:?}"
            );
            assert_eq!(
                declaration.shape_ids.len(),
                1,
                "case {list:?}: the census names one list per name, and this name covers \
                 several shapes: {:?}",
                declaration.shape_ids
            );
            match declaration.element.as_str() {
                "structure" | "union" => {
                    assert!(
                        !declaration.element_members.is_empty(),
                        "case {list:?}: a structure element declares the members a clause \
                         about one names, and this one declares none: {declaration:?}"
                    );
                    structures.push(list);
                }
                // A list, a map or a set as an ELEMENT is the one case a ceiling of one step
                // past a scalar list's step does not cover: such a list reports a path ending
                // at a collection step twice over, so it is named here rather than met with a
                // silently too-small ceiling.
                "list" | "map" | "set" => panic!(
                    "case {list:?}: an element that is itself a collection ({:?}) reports \
                     more collection steps than MAX_ELEMENT_DEPTH walks out of",
                    declaration.element
                ),
                _ => scalars.push(list),
            }
        }

        assert_eq!(
            scalars, SCALAR_ELEMENT_INPUT_LISTS,
            "case \"the scalar half\": expected the census to name exactly the input lists \
             the model declares over a scalar element, got {scalars:?} against {declared:?}"
        );
        assert_eq!(
            structures, STRUCTURE_ELEMENT_INPUT_LISTS,
            "case \"the structure half\": expected the census to name exactly the input \
             lists the model declares over a structure element, got {structures:?} against \
             {declared:?}"
        );
    }

    /// RULE, the half the census is read for: an element of a list of SCALARS is one step
    /// out of its list, while a member inside an element of a list of STRUCTURES is no step
    /// at all — so a scalar list produces the one step the ceiling is measured against and a
    /// structure list produces none.
    ///
    /// Every row comes from the model: each list the census names, on each member it is
    /// reached on, and — for a structure element — each member that element declares, at
    /// several positions. The paths are built by the framework's own path builder, the one
    /// the validating walk spells a path with, so this pins no spelling that walk does not
    /// use.
    #[test]
    fn a_scalar_list_produces_one_step_and_a_structure_list_produces_none() {
        use aws_smithy_schema_server::constraints::path;

        let declared = input_lists();
        for (list, declaration) in &declared {
            // Read off the MODEL, the same place the census is checked against, so what a
            // row drives is what the model declares rather than what the census says.
            let structure_element =
                matches!(declaration.element.as_str(), "structure" | "union");
            for member in &declaration.members {
                let reported = path::member(member);
                // The position is the walk's own bookkeeping and no part of the rule, so each
                // member is driven at the first position, the next one and one well past
                // either.
                for position in [1_usize, 2, 7] {
                    let element = path::join(&[reported.clone(), path::element(position)]);
                    if !structure_element {
                        let (at, depth) = collapsed(&element);
                        assert_eq!(
                            (at, depth),
                            (reported.as_str(), 1),
                            "case {list:?} at {element:?}: expected the list member one step \
                             out, got {at:?} at depth {depth}"
                        );
                        continue;
                    }
                    for inner in &declaration.element_members {
                        let inside = path::join(&[element.clone(), path::member(inner)]);
                        let (at, depth) = collapsed(&inside);
                        assert_eq!(
                            (at, depth),
                            (inside.as_str(), 0),
                            "case {list:?} at {inside:?}: expected the member inside the \
                             element to keep its own path, got {at:?} at depth {depth}"
                        );
                        let stated = constraint_envelope(&[violation(
                            &inside,
                            ViolationKind::MinLength(1),
                            Some(""),
                        )])
                        .expect("a constraint refusal is stated");
                        assert!(
                            !stated.contains(ELEMENT_CONSTRAINT_OPEN),
                            "case {list:?} at {inside:?}: a member inside an element states \
                             its own requirement un-nested, got {stated:?}"
                        );
                    }
                }
            }
        }
    }

    /// The whole surface: every operation the model declares is served behind
    /// [`StatedPerOperation`], under the same key the generated routing table is keyed by.
    ///
    /// The names come from the MODEL rather than from a second hand list, so an operation
    /// added to the model and not to `stated_operations!` fails here instead of silently
    /// answering a list-element refusal without the request's lists in hand. It is
    /// [`MODEL_JSON`] — the one copy of the model this file reads, the same text
    /// [`WITHHELD_MEMBERS`] is built from — so the two readings cannot drift.
    #[test]
    fn every_modelled_operation_is_served_with_this_services_refusal_wording() {
        let model: serde_json::Value = serde_json::from_str(MODEL_JSON.as_str())
            .expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert_eq!(
            operations.len(),
            27,
            "case \"the model's surface\": expected this service's 27 operations, got \
             {operations:?}"
        );

        let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        for operation in &operations {
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation}: the generated table keys an operation by its shape name; \
                 this one resolved to nothing, so the wrapper's key spelling is wrong"
            );
            assert!(
                service.stated.get(operation).is_some(),
                "case {operation}: every modelled operation is served behind \
                 StatedPerOperation; this one is missing from stated_operations!, so a \
                 list-element refusal of it quotes only the refused entries"
            );
        }

        // And the shapes a collection member's KIND is read off cover that same surface: one
        // input per operation, each a shape of its own. An input left out of
        // [`INPUT_SCHEMAS`] is a member whose kind nothing can be read for, so its map
        // entries would be read as list positions again.
        assert_eq!(
            INPUT_SCHEMAS.len(),
            operations.len(),
            "case \"the shapes a member's kind is read off\": expected one input schema per \
             modelled operation ({}), got {}",
            operations.len(),
            INPUT_SCHEMAS.len()
        );
        let named: std::collections::BTreeSet<&str> = INPUT_SCHEMAS
            .iter()
            .map(|schema| schema.shape_id().shape_name())
            .collect();
        assert_eq!(
            named.len(),
            INPUT_SCHEMAS.len(),
            "case \"the shapes a member's kind is read off\": expected every input shape once, \
             got {named:?}"
        );
    }

    /// RULE: a step into a MAP entry is never read as a list position, however the key is
    /// spelled — the clause stays at the entry's own path, states that value's own
    /// requirement un-nested, and is stated once per offending entry — while an ELEMENT of a
    /// declared list is still restated at the list member.
    ///
    /// The paths are the ones the validating walk really reports a map's VALUE at: the map
    /// member, then the key the caller chose, as that walk spells an entry whose value is what
    /// failed. The key spellings span what the rule generalises over: a word, a position a
    /// list could have, digits around the separator, and the collection step written out
    /// inside the key — which makes the reported path end exactly as a list element's does.
    /// Every one of them is a key the modelled `TagKey` expression admits
    /// (`smithy_query(query="shape", shape="TagKey")`: `^[a-zA-Z+-=._:/]+$`, whose `+-=`
    /// range spans `+ , - . / 0-9 : ; < =`).
    #[test]
    fn a_map_entry_is_never_read_as_a_list_position() {
        use aws_smithy_schema_server::constraints::path;

        // (case, the key the caller chose)
        let keys = [
            ("a word", "env"),
            ("a digit, spelled like the first position", "1"),
            ("digits, spelled like a later position", "42"),
            ("digits around the separator", "1.1"),
            ("a position and the collection step", "1.member"),
            ("a later position and the collection step", "7.member"),
            ("two positions and the collection step", "1.2.member"),
            ("a word and the collection step", "env.member"),
            ("a key closing with a digit", "tier1"),
        ];
        let over_long = "a".repeat(257);
        for (case, key) in keys {
            let reported = path::join(&["tags".to_string(), key.to_string()]);
            let (at, depth) = collapsed(&reported);
            assert_eq!(
                (at, depth),
                (reported.as_str(), 0),
                "case {case:?}: expected the entry's own path, got {at:?} at depth {depth}"
            );
            let stated = constraint_envelope(&[violation(
                &reported,
                ViolationKind::MaxLength(256),
                Some(&over_long),
            )])
            .expect("a constraint refusal is stated");
            let expected = format!(
                "1 validation error detected: Value '{over_long}' at '{reported}' failed to \
                 satisfy constraint: Member must have length less than or equal to 256"
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }

        // Two offending entries of one map are two clauses: the entry is what broke the rule,
        // so neither of them is left unreported.
        let entries: Vec<Violation> = ["1.member", "2.member"]
            .into_iter()
            .map(|key| {
                violation(
                    &path::join(&["tags".to_string(), key.to_string()]),
                    ViolationKind::MaxLength(256),
                    Some(&over_long),
                )
            })
            .collect();
        let stated = constraint_envelope(&entries).expect("a constraint refusal is stated");
        assert!(
            stated.starts_with("2 validation errors detected: "),
            "case \"two offending entries\": expected one clause each, got {stated:?}"
        );
        for key in ["1.member", "2.member"] {
            let clause = format!("at 'tags.{key}' failed to satisfy constraint");
            assert!(
                stated.contains(&clause),
                "case \"two offending entries\": expected the clause {clause:?}, got {stated:?}"
            );
        }

        // A member INSIDE an entry's value, which the same walk spells with the collection
        // step after the key, is no list element either.
        let descended = path::join(&[
            "tags".to_string(),
            path::entry("1"),
            path::member("Name"),
        ]);
        let (at, depth) = collapsed(&descended);
        assert_eq!(
            (at, depth),
            (descended.as_str(), 0),
            "case \"a member inside an entry's value\": expected the member's own path, got \
             {at:?} at depth {depth}"
        );

        // The other side of the rule: an element of a member the model declares a LIST is
        // still stated at the list member, with the element's requirement nested.
        let element = path::join(&["configurationCheckIds".to_string(), path::element(1)]);
        let (at, depth) = collapsed(&element);
        assert_eq!(
            (at, depth),
            ("configurationCheckIds", 1),
            "case \"a declared list's element\": expected the list member one step out, got \
             {at:?} at depth {depth}"
        );
    }
}
