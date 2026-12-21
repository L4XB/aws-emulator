// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a request the framework refused before any handler ran.
//!
//! The framework hands the refusal over structurally — a list of
//! [`aws_smithy_schema_server::Violation`]s, each naming the member, what it failed and
//! what it held — and leaves the sentence to the service being emulated
//! (`smithy_server_runtime::Refusal`). CodeBuild does not state every one of them the
//! same way: a few constraint classes have a sentence of CodeBuild's OWN, worded per
//! RULE and built from the request, and everything else keeps the shared constraint
//! envelope that names the member and the constraint it failed.
//!
//! One module so that the choice is made in one place for every operation of the
//! service: each sentence below is keyed to the rule that was broken — the member path the
//! model gives it and the constraint trait the model puts on it — never to one recorded
//! request. A few rules need the OPERATION as well, because the member path alone does not
//! identify the member: a list of identifiers left empty is refused with a sentence naming
//! the kind of identifier the list holds, and two inputs carry a list of different kinds
//! under one member name — and because one member of one type is not always judged by the
//! same layer, a sort criterion or a sort direction being refused by CodeBuild's own
//! validator on one input and at the front door on another. The framework hands this seam no
//! request, so which operation is
//! being served is read from the scope the service opens around the walk
//! ([`super::served_operation`]), and the sentence is keyed to the MEMBER of that
//! operation's input — still the model, never one request.

use aws_smithy_schema::{Schema, ShapeType};
use aws_smithy_schema_server::constraints::{LengthTrait, PatternTrait, RangeTrait};
use aws_smithy_schema_server::{Violation, ViolationKind};
use service_common::validation::list_of_element;
use service_common::validation_message::{
    collection_clause, element_constraint_set, element_set_requirement, envelope_over, requirement,
    submitted_collection, valueless_clause,
};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::LazyLock;

/// The error CODE every refusal of a request this service could not accept carries.
///
/// CodeBuild states such a request as `InvalidInputException` ("The input value that was
/// provided is not valid"), the client-input error every operation in its model declares;
/// the framework's default code is a synthetic `ValidationException` no CodeBuild client
/// branches on. Named once, because two seams answer such a refusal —
/// `Service::override_refusal` and the collection-quoting pass
/// ([`super::quoted_collection`]) — and one request must not be given two codes.
pub(super) const REFUSAL_CODE: &str = "InvalidInputException";

/// The whole message for a request refused by the constraint walk, as CodeBuild words
/// it.
///
/// A violation of a rule CodeBuild states itself is the WHOLE answer whenever one is
/// among the violations found — the service refuses the rule that was broken rather than
/// reporting a constraint envelope beside it — and the first such violation in the
/// walk's own order decides the sentence. Everything else is the shared envelope, with
/// each clause rendered as this service renders it ([`stated_clause_text`]).
pub(super) fn message(violations: &[Violation]) -> String {
    let stated: Vec<(Violation, Option<String>)> = violations
        .iter()
        .map(|violation| (violation.clone(), None))
        .collect();
    message_quoting(&stated, super::served_operation::served_input())
}

/// [`message`] for the seam that holds the input shape the violations were found against — and
/// the COLLECTION a clause about a collection member quotes, which only the request carries.
///
/// Each violation is paired with the collection a clause stated at its member quotes, or `None`
/// where the framework's own rendering of the value stands
/// (`service_common::validation_message::quoting_the_submitted_collection` is what decides
/// which). A violation the walk reported at one ELEMENT of a list is paired with that LIST,
/// because the clause for it is stated at the list member ([`stated_clause_text`]). The pairing
/// is what keeps the two halves apart: a sentence of CodeBuild's OWN is chosen from the
/// violation as the WALK found it — the walk's `<n> items` summary is how an empty list and an
/// over-long one are told apart — while the shared envelope's clause states the quoted
/// collection.
///
/// The one seam the collection-quoting layer needs ([`super::quoted_collection`]): it re-reads
/// the request for ITS operation, so both the input and the collections are in hand there, and
/// a sentence keyed to a member of one operation's input must be reachable from both seams or
/// the two would word one refusal differently. `input` of `None` is "no operation's input" —
/// the refusal the router raises before any operation is reached — where the shared envelope
/// stands.
pub(super) fn message_quoting(
    violations: &[(Violation, Option<String>)],
    input: Option<&'static Schema>,
) -> String {
    if let Some(stated) = violations
        .iter()
        .find_map(|(violation, _)| codebuild_sentence(violation, input))
    {
        return stated;
    }
    // One clause per violation, with an identical clause stated once: a constraint that two
    // elements of one list broke is ONE validation error about one member, so the clause
    // naming that member is not repeated. Recognised through a set, so the cost stays linear
    // in the clause count.
    let mut clauses: Vec<String> = Vec::with_capacity(violations.len());
    let mut already: HashSet<String> = HashSet::with_capacity(violations.len());
    for (violation, quoted) in violations {
        let clause = stated_clause_text(violation, quoted.as_deref());
        if already.insert(clause.clone()) {
            clauses.push(clause);
        }
    }
    envelope_over(&clauses).unwrap_or_else(|| "Invalid input".to_string())
}

/// The sentence CodeBuild states for `violation`, when that violation is of a rule it
/// words itself rather than through the constraint envelope.
fn codebuild_sentence(violation: &Violation, input: Option<&'static Schema>) -> Option<String> {
    let path = member_path_of(&violation.path);
    match &violation.kind {
        // A request that carries no project identifier at all on an operation whose input
        // addresses ONE project: CodeBuild states what that member takes — a project's name
        // or its ARN — rather than the constraint envelope's "must not be null", which says
        // nothing about the two forms the value may take.
        ViolationKind::MissingRequiredMember if path == PROJECT_IDENTIFIER_PATH => {
            Some(PROJECT_IDENTIFIER_REQUIRED_MESSAGE.to_string())
        }
        // A sort order outside its enum, on a request CodeBuild's own validator judges:
        // CodeBuild's own sentence, so no caller is told its list request failed generic
        // request validation. The requests judged at the front door keep the shared envelope
        // instead ([`ENVELOPED_SORT_ORDERS`]).
        ViolationKind::EnumValue(_)
            if is_sort_order(violation) && states_sort_order(&path, input) =>
        {
            Some(INVALID_SORT_ORDER_MESSAGE.to_string())
        }
        // A sort KEY outside its enum: CodeBuild names the member and quotes the value
        // back, which is the one sentence that serves every criterion a request may ask to
        // be sorted by — on every listing but the ones whose criterion it reports through
        // the shared envelope instead ([`ENVELOPED_SORT_KEYS`]).
        ViolationKind::EnumValue(_) if path == SORT_KEY_PATH && states_sort_key(input) => {
            violation
                .value
                .as_deref()
                .map(|submitted| invalid_sort_key_message(&path, submitted))
        }
        // The STATE a batch-build listing filters on, outside the enum of states a build
        // reaches: CodeBuild names the filter it was carried on and quotes the value back.
        ViolationKind::EnumValue(_) if is_build_status(violation) && path == FILTER_STATUS_PATH => {
            violation
                .value
                .as_deref()
                .map(invalid_build_batch_filter_status_message)
        }
        // The NAMESPACE an artifact destination writes under, outside its enum: CodeBuild
        // names the kind of value it could not read and nothing of the request.
        ViolationKind::EnumValue(_) if is_artifact_namespace(violation) => {
            Some(INVALID_ARTIFACT_NAMESPACE_MESSAGE.to_string())
        }
        // The ACCESS an artifact destination grants the bucket's owner, outside its enum:
        // CodeBuild states its own artifacts sentence, which names the member and the values
        // it takes and nothing of the request.
        ViolationKind::EnumValue(_) if is_bucket_owner_access(violation) => {
            Some(INVALID_BUCKET_OWNER_ACCESS_MESSAGE.to_string())
        }
        // The TYPE an environment variable is given, outside its enum: CodeBuild names the
        // kind of value it could not read and quotes the value back, naming neither the
        // member path the variable arrived on nor the set the type admits.
        ViolationKind::EnumValue(_) if is_environment_variable_type(violation) => violation
            .value
            .as_deref()
            .map(invalid_environment_variable_type_message),
        // An input list of resource identifiers the request left EMPTY, or omitted
        // altogether: both are a request that names nothing to act on, which CodeBuild
        // states in one sentence naming the KIND of identifier the list holds. A value a
        // member's OWN rule refuses is the sibling: the service judges that member's value
        // itself, so it states that rule's sentence rather than the length envelope.
        ViolationKind::MissingRequiredMember | ViolationKind::MinLength(_) => {
            empty_identifier_list_sentence(violation, &path, input)
                .map(str::to_string)
                .or_else(|| service_judged_member_sentence(violation, &path, input))
                .or_else(|| required_nested_member_sentence(&violation.kind, &path))
        }
        // An input list of resource identifiers longer than the model lets a request
        // carry, stated with the KIND of list the operation's own validator names
        // ([`over_long_list_message`]).
        ViolationKind::MaxLength(max) if states_resource_list_length(&path, input) => {
            collection_size(violation).map(|size| over_long_list_message(&path, input, *max, size))
        }
        // More TAGS than the model lets a request carry: CodeBuild states its own sentence
        // for that one, naming neither the tags the request sent nor how many of them there
        // were ([`TOO_MANY_TAGS_MESSAGE`]). Keyed to the member the model carries a tag list
        // on, so every operation that takes tags is refused alike; the length of one tag's
        // KEY or VALUE is a different rule at a different member, and keeps the shared
        // envelope.
        ViolationKind::MaxLength(_)
            if path == TAG_LIST_PATH && collection_size(violation).is_some() =>
        {
            Some(TOO_MANY_TAGS_MESSAGE.to_string())
        }
        // A wait CodeBuild times out — how long a build may RUN, or how long it may sit
        // QUEUED — outside the window the model pins on the member that states it; and, at
        // the one other numeric member this service words itself, a PAGE SIZE outside the
        // range the model pins on it.
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_) => timeout_windows()
            .get(&path)
            .map(|(wait, window)| stated_window(wait, window))
            .or_else(|| page_size_sentence(&path, violation, input)),
        // A resource NAME carrying a character the model's `@pattern` for that kind of
        // name does not allow: CodeBuild states the character set itself. Keyed to the
        // PATTERN rather than to a member name, so a project's name is refused the same
        // way wherever the model constrains it with it — `CreateProject$name`, and the
        // `projectName` the webhook operations carry.
        ViolationKind::Pattern(pattern) => {
            unsupported_name_character_sentence(pattern, violation.value.as_deref())
        }
        _ => None,
    }
}

/// The sentence CodeBuild states for a required member of a nested configuration structure
/// the request left out.
///
/// An input of this service carries its configuration in structures of its own — the build
/// ENVIRONMENT, the SOURCE, the ARTIFACTS, the CACHE — and the model marks some members of
/// each one `@required`. CodeBuild refuses a request that omits one by naming that member and
/// the structure it belongs to, rather than reporting the constraint envelope's "must not be
/// null", which says only that something was absent. Both halves come from the MEMBER PATH
/// the model gives the member, so every required member of every such structure is refused
/// alike — the ones one request happens to omit and the ones a model update adds — and
/// nothing of the request is interpolated.
///
/// `None` for every other violation, which keeps the shared constraint envelope: a violation
/// of another kind, a TOP-LEVEL member of the input (which belongs to no nested structure),
/// and a member nested inside a COLLECTION, whose sentence is not recorded.
fn required_nested_member_sentence(kind: &ViolationKind, path: &str) -> Option<String> {
    if !matches!(kind, ViolationKind::MissingRequiredMember) {
        return None;
    }
    let (structure, member) = path.rsplit_once('.')?;
    // The member of ONE structure the input itself carries: a deeper path, or one stepping
    // through a collection, names a member this sentence is not recorded for.
    if structure.is_empty() || structure.contains('.') {
        return None;
    }
    required_member_message(member, structure)
}

/// What CodeBuild states as the reason a nested configuration structure was given no value
/// for a member it requires, carried by the modelled `InvalidInputException`.
///
/// The text is fixed; the member and the structure are the model's own names for them, the
/// member stated with its first letter capitalized as the start of the sentence. Recorded
/// behaviour — the model states no message for the error.
/// `None` for a member with no name at all, which no model states.
fn required_member_message(member: &str, structure: &str) -> Option<String> {
    let mut characters = member.chars();
    let first = characters.next()?;
    let stated: String = first.to_uppercase().chain(characters).collect();
    Some(format!("{stated} is required for {structure}"))
}


///
/// `None` when the pattern is not one of the names CodeBuild words itself
/// ([`name_character_sentences`]), and `None` when the value broke another clause of the
/// same pattern — one the sentence below would not describe, so it keeps the shared
/// constraint envelope:
///
/// * every character it carries IS one the name's character set allows (so what it broke
///   is the LENGTH or the leading-character clause);
/// * it is LONGER than the maximum the model gives that name. Its characters are then not
///   even readable here: the walk hands a refusal the value already elided for rendering
///   (`Violation::value` is "ALREADY elided"), and an elision introduces characters of
///   its own — so a name written entirely with supported characters would otherwise be
///   refused for carrying unsupported ones. Within the modelled maximum (150 characters
///   for a project, 128 for a fleet) the value reaches this unabridged.
///
/// That is the same split the store's own identifier rules make
/// (`crate::state::project_identifier_violation`), so one name is refused with one
/// sentence however it reaches the service.
///
/// The MEMBER the value came in on is not part of the question: a member the model
/// constrains with a resource's name pattern carries a name of that resource whatever it
/// is called, which is what gives `CreateProject$name` and the webhook operations'
/// `projectName` the same sentence.
fn unsupported_name_character_sentence(pattern: &str, value: Option<&str>) -> Option<String> {
    let value = value?;
    let (longest, stated) = name_character_sentences().get(pattern)?;
    if value.chars().count() > *longest {
        return None;
    }
    if value
        .chars()
        .all(crate::state::is_supported_name_character)
    {
        return None;
    }
    Some((*stated).to_string())
}

/// What CodeBuild states for a name carrying a character its kind's `@pattern` does not
/// allow, with the longest that name may be, keyed by that PATTERN.
///
/// Built once from the schema of the member that NAMES each resource, so nothing here
/// spells a pattern or a bound: a key is whatever the MODEL puts on `CreateProject$name`
/// or `CreateFleet$name`, which covers every member the model constrains with the same
/// pattern — the name an update carries, and any input that grows one — without another
/// edit here, and the length beside it is that member's own `@length` maximum. These are
/// the two resources this service addresses by name, and the two whose sentence is
/// recorded (`crate::state::INVALID_PROJECT_NAME_MESSAGE`,
/// `crate::state::INVALID_FLEET_NAME_MESSAGE`); a pattern that is not a key — one that
/// does not state [`SUPPORTED_NAME_CHARACTER_CLASS`], or whose member the model gives no
/// maximum length — keeps the shared constraint envelope.
fn name_character_sentences() -> &'static BTreeMap<&'static str, (usize, &'static str)> {
    static SENTENCES: LazyLock<BTreeMap<&'static str, (usize, &'static str)>> =
        LazyLock::new(|| {
            /// The resources whose name has a sentence of CodeBuild's own, as the input
            /// that CREATES each one — the schema the pattern and the bound are read from.
            const STATED: [(&::aws_smithy_schema::Schema, &str); 2] = [
                (
                    crate::ops::types::CREATE_PROJECT_INPUT_SCHEMA,
                    crate::state::INVALID_PROJECT_NAME_MESSAGE,
                ),
                (
                    crate::ops::types::CREATE_FLEET_INPUT_SCHEMA,
                    crate::state::INVALID_FLEET_NAME_MESSAGE,
                ),
            ];
            let sentences: BTreeMap<&'static str, (usize, &'static str)> = STATED
                .into_iter()
                .filter_map(|(input, stated)| {
                    let member = name_member(input)?;
                    let pattern = pattern_of(member)?;
                    // Only a pattern that states the character class the shared predicate
                    // implements: the sentence is chosen by the pattern but the clause
                    // that was broken is decided by that predicate, so a name kind whose
                    // pattern admits some OTHER set is left to the shared constraint
                    // envelope rather than classified against the wrong set.
                    if !pattern.contains(SUPPORTED_NAME_CHARACTER_CLASS) {
                        return None;
                    }
                    // The longest that name may be, which is what bounds the value this
                    // sentence may be chosen from — see
                    // [`unsupported_name_character_sentence`].
                    let longest = usize::try_from(max_length_of(member)?).ok()?;
                    Some((pattern, (longest, stated)))
                })
                .collect();
            // Two resources, two patterns: a model in which they collided would silently
            // word one kind's refusal with the other kind's resource name.
            debug_assert_eq!(
                sentences.len(),
                STATED.len(),
                "each name kind CodeBuild words itself needs its own @pattern stating the \
                 supported character class, and a maximum length"
            );
            sentences
        });
    &SENTENCES
}

/// How the model's name patterns write the characters a name may carry — the class
/// `crate::state::is_supported_name_character` implements, as `ProjectName` and
/// `FleetName` spell it inside their own `@pattern`.
const SUPPORTED_NAME_CHARACTER_CLASS: &str = r"[A-Za-z0-9\-_]";

/// The member of `input` that carries the resource's own name, if it has one.
fn name_member(input: &'static Schema) -> Option<&'static Schema> {
    input
        .members()
        .iter()
        .find(|member| member.member_name() == Some(NAME_MEMBER))
        .copied()
}

/// The `@pattern` the model attaches to `member`, if it puts one on it.
fn pattern_of(member: &Schema) -> Option<&'static str> {
    let carried = member.traits()?.get(&PatternTrait::TRAIT_ID)?;
    carried
        .as_any()
        .downcast_ref::<PatternTrait>()
        .map(|pattern| pattern.regex)
}

/// The `@length` the model attaches to `member`, if it bounds its length at all.
fn length_of(member: &Schema) -> Option<LengthTrait> {
    let carried = member.traits()?.get(&LengthTrait::TRAIT_ID)?;
    carried.as_any().downcast_ref::<LengthTrait>().copied()
}

/// The maximum the model's `@length` allows `member` to be, if it bounds it above.
fn max_length_of(member: &Schema) -> Option<i64> {
    length_of(member)?.max
}

/// The name the model gives the member that carries a resource's own name on the
/// operation that CREATES it — the member the pattern and the length bound above are read
/// from.
const NAME_MEMBER: &str = "name";

/// The name the model gives the member that carries the ARN of the resource an operation acts
/// on, on every operation of this service that addresses one by ARN alone (`DeleteReport`,
/// `DeleteReportGroup`, `UpdateReportGroup`, `DeleteFleet`, `DeleteSourceCredentials`) — so an
/// entry keyed to it names the input shape as well, since the resource kind differs per
/// operation.
const ARN_MEMBER: &str = "arn";

/// The name the model gives the member that carries the ID of the ONE build or batch build an
/// operation acts on (`StopBuild`, `RetryBuild`, `StopBuildBatch`, `DeleteBuildBatch`,
/// `RetryBuildBatch`) — keyed with the input shape for the same reason [`ARN_MEMBER`] is: the
/// kind of work the id names differs per operation.
const ID_MEMBER: &str = "id";

/// The name the model gives the member that carries the ARN of the resource a resource-based
/// policy is attached to, on every operation of this service that reads or writes one
/// (`PutResourcePolicy`, `GetResourcePolicy`, `DeleteResourcePolicy`) — and on no other input,
/// so an entry keyed to it names no input shape: the value is the ARN of a shared resource
/// wherever this service declares the member.
const RESOURCE_ARN_MEMBER: &str = "resourceArn";

/// The name the model gives the member that carries the continuation token a paginated
/// request resumes at.
///
/// Every paginated operation of this service names it `nextToken`, so an entry keyed to it
/// names no input shape either: the value is an opaque token this service handed the caller
/// wherever the member appears. Only the inputs whose token the model bounds below
/// (`ListProjects`, `ListSharedProjects`, each targeting `NonEmptyString`) can be refused for
/// it before a handler runs; on the rest the same rule is reached through the listing itself.
const CONTINUATION_TOKEN_MEMBER: &str = "nextToken";

/// What CodeBuild states as the reason a request addressing ONE project carries no project
/// identifier, carried by the modelled `InvalidInputException`.
///
/// Fixed text, and it names the two FORMS the member takes rather than the member itself:
/// those members are typed as plain strings precisely because either a project's name or
/// its ARN is a legal value there (`crate::state::ProjectReference` reads both). Recorded
/// behaviour — the model states no message for the error.
const PROJECT_IDENTIFIER_REQUIRED_MESSAGE: &str = "Project name or ARN is required";

/// The validation path of the input member that carries ONE project's identifier.
///
/// Every operation of this service that addresses a single project by a plain-string
/// identifier names that member `projectName` — the per-project listings, the
/// build-starting operations, the cache invalidation and the webhook operations — so a
/// missing-member violation at this path is a request that named no project. The members
/// called `name` are NOT this path: `name` carries the project's own name on the operations
/// that create or change one, and the same spelling carries a FLEET's and a report group's.
const PROJECT_IDENTIFIER_PATH: &str = "projectName";

/// What CodeBuild states as the reason a list request asked for a sort order it does
/// not define, carried by the modelled `InvalidInputException`.
///
/// The sentence is FIXED: it quotes neither the rejected value, the member path nor the
/// permitted set, so it is the same on every request whose sort order CodeBuild's own
/// validator judges. Recorded behaviour — the model states no message for the error. The
/// requests refused at the front door instead, with the shared constraint envelope naming the
/// member, quoting the value and listing the value set, are [`ENVELOPED_SORT_ORDERS`].
const INVALID_SORT_ORDER_MESSAGE: &str = "Invalid sort order specified";

/// What CodeBuild states as the reason a batch request names no build to act on,
/// carried by the modelled `InvalidInputException`.
///
/// Fixed text that names the KIND of list the request left empty rather than the member
/// path or the size it carried, so the sentence is the same for every such request.
/// Recorded behaviour — the model states no message for the error.
const EMPTY_BUILD_ID_LIST_MESSAGE: &str = "The input build ID list cannot be empty.";

/// What CodeBuild states as the reason a batch request names no project to act on, worded
/// the same way and for the same reason as [`EMPTY_BUILD_ID_LIST_MESSAGE`]: fixed text
/// naming the KIND of list, with nothing of the request interpolated. Recorded behaviour.
const EMPTY_PROJECT_NAME_LIST_MESSAGE: &str = "The input project name list cannot be empty.";

/// What CodeBuild states as the reason a batch request names no report to report on, worded
/// the same way and for the same reason as [`EMPTY_BUILD_ID_LIST_MESSAGE`]: fixed text naming
/// the KIND of list — the resource the list addresses, spelled as the member spells it — with
/// nothing of the request interpolated. Recorded behaviour.
const EMPTY_REPORT_ARN_LIST_MESSAGE: &str = "The input report arn list cannot be empty.";

/// What CodeBuild states as the reason a batch request names no report GROUP to report on,
/// under [`EMPTY_REPORT_ARN_LIST_MESSAGE`]'s rule for the other resource the report operations
/// address by ARN. Recorded behaviour.
const EMPTY_REPORT_GROUP_ARN_LIST_MESSAGE: &str =
    "The input report group arn list cannot be empty.";

/// The sentence CodeBuild states for an input list of resource identifiers a request left
/// empty or omitted, keyed by the INPUT SHAPE the list belongs to and the member that
/// carries it — the two halves of that member's own shape id
/// (`com.amazonaws.codebuild#BatchGetProjectsInput$names`).
///
/// Keyed to the member rather than to the member's NAME, because the name alone does not
/// say what kind of identifier the list holds: `names` is a list of project names on one
/// operation and of fleet names on another, and a member schema carries its target's kind
/// but not its target's name (`super::served_operation` says how the input in hand is
/// known). Each entry is a list the model bounds below at one
/// (`smithy_query(query="shape",shape="BuildIds,ProjectNames")`, both `@length(min: 1)`),
/// which `every_stated_empty_list_is_a_list_the_model_bounds_below` pins — so an entry
/// cannot claim a sentence for a list the model lets a request leave empty.
///
/// The lists whose sentence is NOT recorded — the fleet names, the command-execution ids —
/// keep the shared constraint envelope naming the member and the constraint it failed:
/// CodeBuild words those refusals somewhere, but not in words this emulator has seen, and a
/// sentence guessed for one list is a sentence no client matches.
const EMPTY_IDENTIFIER_LIST_SENTENCES: [(&str, &str, &str); 5] = [
    (
        "BatchDeleteBuildsInput",
        BUILD_ID_LIST_MEMBER,
        EMPTY_BUILD_ID_LIST_MESSAGE,
    ),
    (
        "BatchGetBuildsInput",
        BUILD_ID_LIST_MEMBER,
        EMPTY_BUILD_ID_LIST_MESSAGE,
    ),
    (
        "BatchGetProjectsInput",
        "names",
        EMPTY_PROJECT_NAME_LIST_MESSAGE,
    ),
    (
        "BatchGetReportsInput",
        REPORT_ARN_LIST_MEMBER,
        EMPTY_REPORT_ARN_LIST_MESSAGE,
    ),
    (
        "BatchGetReportGroupsInput",
        REPORT_GROUP_ARN_LIST_MEMBER,
        EMPTY_REPORT_GROUP_ARN_LIST_MESSAGE,
    ),
];

/// The name the model gives the member that carries a list of BUILD ids, on both operations
/// that take one (`BatchGetBuilds` and `BatchDeleteBuilds`, each targeting `BuildIds`).
const BUILD_ID_LIST_MEMBER: &str = "ids";

/// The name the model gives the member that carries a list of REPORT ARNs, on the one
/// operation that takes one (`BatchGetReports`, targeting `ReportArns`).
const REPORT_ARN_LIST_MEMBER: &str = "reportArns";

/// The name the model gives the member that carries a list of REPORT GROUP ARNs, on the one
/// operation that takes one (`BatchGetReportGroups`, targeting `ReportGroupArns`).
const REPORT_GROUP_ARN_LIST_MEMBER: &str = "reportGroupArns";

/// One member of this service's inputs whose VALUE the service judges itself: the input shape
/// the member belongs to where its name alone does not say what the value is, the validation
/// path of the member, and the rule that judges a value arriving on it.
type ServiceJudgedMember = (Option<&'static str>, &'static str, fn(&str) -> Option<String>);

/// The members whose value this service decides on, with the rule that decides it.
///
/// Each of these members is typed so that the MODEL constrains only how long the value may be
/// — `NonEmptyString` and the lists of it — while what the value may BE is the service's rule
/// (`crate::state`). The two layers then see the same member: the constraint walk refuses the
/// empty string before any handler runs, and the handler refuses every other value the rule
/// rejects. Stated here so that ONE value gets ONE sentence whichever layer sees it first: a
/// caller that sent an empty report ARN is told its report ARN is invalid, as it is told for
/// every other value that is no report ARN, rather than being pointed at a length bound whose
/// repair (padding the value) would not make it valid.
///
/// An entry's input shape is `None` where the member's name identifies the value on every
/// input of this service that declares it — the ARN a resource policy is attached to, the
/// continuation token a listing resumes at — and `Some(shape)` where it does not: `name`
/// carries a project's name on the project operations and a fleet's or a report group's
/// elsewhere, `names` is a list of project names on one operation and of fleet names on
/// another, and `ids` is a list of BUILD ids on two operations and of BATCH BUILD ids on a
/// third (`super::served_operation` says how the input in hand is known). Where the MODEL
/// itself constrains the value instead — `CreateProjectInput$name` targets `ProjectName`,
/// which carries the `@pattern` and the `@length` — the walk's own refusal stands, worded by
/// the rules keyed to those traits.
///
/// A member whose rule the service applies to one ELEMENT of a list is here only where that
/// list's own sentence is recorded. The compute types a batch build may be restricted to are
/// the one such member: the restrictions a PROJECT is stored with
/// (`ProjectBuildBatchConfig$restrictions` reached through `buildBatchConfig`, the member
/// only the two inputs that write a project carry) are refused with CodeBuild's own
/// compute-type sentence, element length and unknown value alike, while the
/// `buildBatchConfigOverride` one start call carries for one batch keeps the shared
/// constraint report stated at the list ([`stated_clause_text`]) — recorded behaviour of
/// each, which is why the entry is keyed to the member path that names the stored
/// configuration rather than to the restrictions wherever they arrive.
const SERVICE_JUDGED_MEMBERS: [ServiceJudgedMember; 22] = [
    (
        None,
        "buildBatchConfig.restrictions.computeTypesAllowed.member",
        crate::state::batch_compute_type_violation,
    ),
    (None, "reportArns.member", crate::state::report_arn_violation),
    (
        Some("BatchGetBuildBatchesInput"),
        "ids.member",
        crate::state::build_batch_id_violation,
    ),
    (
        Some("BatchDeleteBuildsInput"),
        "ids.member",
        crate::state::build_id_violation,
    ),
    (
        Some("BatchGetBuildsInput"),
        "ids.member",
        crate::state::build_id_violation,
    ),
    (
        Some("StopBuildInput"),
        ID_MEMBER,
        crate::state::build_id_violation,
    ),
    (
        Some("RetryBuildInput"),
        ID_MEMBER,
        crate::state::build_id_violation,
    ),
    (
        Some("DeleteBuildBatchInput"),
        ID_MEMBER,
        crate::state::build_batch_id_violation,
    ),
    (
        Some("StopBuildBatchInput"),
        ID_MEMBER,
        crate::state::build_batch_id_violation,
    ),
    (
        Some("RetryBuildBatchInput"),
        ID_MEMBER,
        crate::state::build_batch_id_violation,
    ),
    (
        Some("DeleteReportInput"),
        ARN_MEMBER,
        crate::state::report_arn_violation,
    ),
    (
        None,
        "reportGroupArns.member",
        crate::state::report_group_arn_violation,
    ),
    (
        None,
        "reportGroupArn",
        crate::state::report_group_arn_violation,
    ),
    (
        Some("DeleteReportGroupInput"),
        ARN_MEMBER,
        crate::state::report_group_arn_violation,
    ),
    (
        Some("UpdateReportGroupInput"),
        ARN_MEMBER,
        crate::state::report_group_arn_violation,
    ),
    (None, "serviceRole", crate::state::service_role_violation),
    (
        None,
        RESOURCE_ARN_MEMBER,
        crate::state::resource_arn_violation,
    ),
    (
        None,
        CONTINUATION_TOKEN_MEMBER,
        crate::state::continuation_token_violation,
    ),
    (
        None,
        PROJECT_IDENTIFIER_PATH,
        crate::state::project_name_violation,
    ),
    (
        Some("BatchGetProjectsInput"),
        "names.member",
        crate::state::project_name_violation,
    ),
    (
        Some("DeleteProjectInput"),
        NAME_MEMBER,
        crate::state::project_name_violation,
    ),
    (
        Some("UpdateProjectInput"),
        NAME_MEMBER,
        crate::state::project_name_violation,
    ),
];

/// The sentence the rule of the member at `path` states for the value `violation` carries,
/// when that member is one this service judges the value of itself.
///
/// Only the EMPTY value is stated here, because the empty value is the whole of what the
/// model's own bound on these members refuses: they are typed `NonEmptyString`, so a value
/// the constraint walk brings this far is the empty string and every other value reaches the
/// handler, where the same rule judges it. A member the model constrains FURTHER — the
/// `projectName` the webhook operations carry targets `ProjectName`, whose `@pattern` and
/// `@length(min: 2)` refuse values that are not empty at all — keeps the wording of the rule
/// that was broken, stated by the rules keyed to those traits.
///
/// `None` for every other violation, which keeps the shared constraint envelope: a member no
/// rule of this service judges, a member of another input, a value the rule accepts — and,
/// outside a served request, a violation at a path keyed to an input, since which input the
/// path names is then unknown.
fn service_judged_member_sentence(
    violation: &Violation,
    path: &str,
    input: Option<&'static Schema>,
) -> Option<String> {
    let submitted = violation.value.as_deref()?;
    if !submitted.is_empty() {
        return None;
    }
    let shape = input.map(|input| input.shape_id().shape_name());
    SERVICE_JUDGED_MEMBERS
        .iter()
        .filter(|(input_shape, member, _)| {
            *member == path && input_shape.is_none_or(|keyed| Some(keyed) == shape)
        })
        .find_map(|(_, _, rule)| rule(submitted))
}

/// The sentence CodeBuild states for the identifier list at `path` of the input being
/// served, when that list is one it refuses empty in its own words.
///
/// `None` for every other violation, which keeps the shared constraint envelope: a
/// violation of another kind, a list of identifiers whose sentence is not recorded, a
/// member of another input, and — outside a served request — any violation at all, since
/// which input the path names is then unknown.
fn empty_identifier_list_sentence(
    violation: &Violation,
    path: &str,
    input: Option<&'static Schema>,
) -> Option<&'static str> {
    match &violation.kind {
        // Omitted, or sent as JSON `null`: the deserializer reports the member absent.
        ViolationKind::MissingRequiredMember => {}
        // Sent as a list with nothing in it. The element count is what tells a COLLECTION
        // apart from a string the model bounds below ([`collection_size`]), and zero is what
        // makes the request one that names nothing — a list shorter than a minimum above one
        // is not an empty list and keeps the envelope.
        ViolationKind::MinLength(_) if collection_size(violation) == Some(0) => {}
        _ => return None,
    }
    let shape = input?.shape_id().shape_name();
    EMPTY_IDENTIFIER_LIST_SENTENCES
        .iter()
        .find(|(input_shape, member, _)| *input_shape == shape && *member == path)
        .map(|(_, _, stated)| *stated)
}

/// What CodeBuild states as the reason a listing was asked to sort by a criterion it does
/// not define, carried by the modelled `InvalidInputException`.
///
/// The prefix is fixed and names the MEMBER the value arrived on; the trailing token is that
/// value, taken from the request exactly as sent — so a wrong-case spelling of a modelled
/// value is quoted back as the caller wrote it. Recorded behaviour — the model states no
/// message for the error.
fn invalid_sort_key_message(member: &str, submitted: &str) -> String {
    format!("Invalid {member} type specified: {submitted}")
}

/// The sentence CodeBuild states for the PAGE SIZE a request asked for, when that size is
/// outside the range the model pins on the member and the request is one whose page size
/// CodeBuild's own validator judges.
///
/// `None` for every other violation, which keeps the shared constraint envelope: a bound
/// broken at another member, a refusal carrying no value to quote back, and — the common
/// case — a page size on any paginated read but the few this service words itself
/// ([`SERVICE_STATED_PAGE_SIZES`]).
fn page_size_sentence(
    path: &str,
    violation: &Violation,
    input: Option<&'static Schema>,
) -> Option<String> {
    if path != PAGE_SIZE_PATH || !states_page_size(input) {
        return None;
    }
    violation
        .value
        .as_deref()
        .map(|submitted| invalid_page_size_message(PAGE_SIZE_PATH, submitted))
}

/// What CodeBuild states as the reason a request asked for a page of a size it does not
/// serve, carried by the modelled `InvalidInputException`.
///
/// Worded as [`invalid_sort_key_message`] is: the prefix is fixed and names the MEMBER the
/// value arrived on, and the trailing token is that value, taken from the request exactly as
/// sent — so the number a client reads back is the one it asked for, at either end of the
/// range. Recorded behaviour — the model states no message for the error.
fn invalid_page_size_message(member: &str, submitted: &str) -> String {
    format!("Invalid {member} specified: {submitted}")
}

/// The validation path of the input member that carries the SIZE of the page a request asks
/// for.
///
/// Every operation of this service that takes one names it `maxResults` and types it with the
/// one page-size shape the model declares (`PageSize`, `@range(min: 1, max: 100)`), so a
/// range violation at this path is a request that asked for a page this service does not
/// serve, whichever operation it was sent to.
const PAGE_SIZE_PATH: &str = "maxResults";

/// The requests whose refused PAGE SIZE CodeBuild states in its OWN words rather than through
/// the shared constraint envelope, keyed as [`EMPTY_IDENTIFIER_LIST_SENTENCES`] is: the input
/// shape and the member that carries it.
///
/// The reads that list the resources SHARED with this account are the ones. Recorded behaviour
/// answers a page size outside the modelled range with the sentence above on those, and with
/// the shared constraint envelope — naming the member, quoting the size the request asked for
/// and stating the model's own bound — on every other paginated read of this service, which is
/// what the model itself declares the bound as. Nothing of the model tells the members apart,
/// every one of them being `PageSize` under one name, so this is keyed to the input;
/// `every_page_size_this_service_words_itself_is_a_shared_resource_listing` pins the entries
/// against the model, which gives the shared-resource listings a sort criterion of their own
/// (`SharedResourceSortByType`) that no other read of this service declares.
///
/// Of the two, the report-group listing is the one whose page-size wording is recorded; the
/// projects listing rests on that shared sort criterion — the model makes the two one kind of
/// read — rather than on a recording of its own, so a recording that words it otherwise is
/// answered by dropping its entry here.
const SERVICE_STATED_PAGE_SIZES: [(&str, &str); 2] = [
    ("ListSharedProjectsInput", PAGE_SIZE_PATH),
    ("ListSharedReportGroupsInput", PAGE_SIZE_PATH),
];

/// Whether a refused page size of the input being served is one CodeBuild states its own
/// sentence for, which is the reads [`SERVICE_STATED_PAGE_SIZES`] names and no other — every
/// other paginated read, and a refusal raised outside any served operation, keeps the shared
/// constraint envelope.
fn states_page_size(input: Option<&'static Schema>) -> bool {
    let shape = input.map(|input| input.shape_id().shape_name());
    SERVICE_STATED_PAGE_SIZES
        .iter()
        .any(|(input_shape, member)| Some(*input_shape) == shape && *member == PAGE_SIZE_PATH)
}

/// What CodeBuild states as the reason a batch-build listing was asked to filter on a state
/// no build reaches, carried by the modelled `InvalidInputException`.
///
/// The prefix is fixed and names the FILTER the value arrived on — a batch build's — and the
/// trailing token is that value, taken from the request exactly as sent, so a wrong-case
/// spelling of a modelled state is quoted back as the caller wrote it. Recorded behaviour —
/// the model states no message for the error.
fn invalid_build_batch_filter_status_message(submitted: &str) -> String {
    format!("Invalid build batch filter status type: {submitted}")
}

/// The validation path of the member a listing carries the state it filters on: the `status`
/// of its `filter`.
///
/// Both inputs that filter batch builds by state name it this way (`ListBuildBatches` and
/// `ListBuildBatchesForProject`, each carrying a `BuildBatchFilter`), and so do the report
/// listings — which is why the sentence above is keyed to the enumerated type as well
/// ([`is_build_status`]): a report run's state is a different type and a different refusal.
const FILTER_STATUS_PATH: &str = "filter.status";

/// What CodeBuild states as the reason a build was given an artifact namespace it does not
/// define, carried by the modelled `InvalidInputException`.
///
/// The sentence is FIXED: it names the KIND of value that could not be read and quotes
/// neither the rejected value, the member path nor the permitted set, so it is the same
/// wherever an artifact destination is configured or overridden. Recorded behaviour — the
/// model states no message for the error.
const INVALID_ARTIFACT_NAMESPACE_MESSAGE: &str = "Invalid type provided: Artifact namespace type";

/// What CodeBuild states as the reason a build's artifacts were given an access for the
/// bucket's owner that `BucketOwnerAccess` does not define, carried by the modelled
/// `InvalidInputException`.
///
/// The sentence is FIXED: it names the member and the values that member takes, and quotes
/// neither the rejected value nor the member PATH it arrived on, so it is the same wherever
/// an artifact destination is configured or overridden — the primary destination and each
/// secondary one alike. Recorded behaviour — the model states no message for the error — and
/// the values it names are the enumerated type's own
/// (`smithy_query(query="shape",shape="BucketOwnerAccess")`: NONE, READ_ONLY, FULL).
const INVALID_BUCKET_OWNER_ACCESS_MESSAGE: &str =
    "Invalid artifacts: BucketOwnerAccess must be NONE, READ_ONLY, or FULL";

/// The validation path of the input member that names the criterion a listing is sorted BY.
///
/// Every operation of this service that takes one names it `sortBy` — the project, fleet,
/// report-group and shared-resource listings, and the code-coverage report read — each
/// targeting an enumerated type of its own. The sentence above names the member rather than
/// the type or the permitted set, so one rule covers all of them; the sibling
/// [`SORT_ORDER_PATH`], which names the DIRECTION rather than the criterion, has a fixed
/// sentence of its own ([`INVALID_SORT_ORDER_MESSAGE`]).
const SORT_KEY_PATH: &str = "sortBy";

/// The validation paths of the input members that carry a list of RESOURCE IDENTIFIERS —
/// the lists CodeBuild's over-long-list sentence calls an "input resource list".
///
/// Every batch operation of this service takes exactly one such member, and these are
/// their names: `ids` (`BuildIds` on the build read and delete, `BuildBatchIds`,
/// `SandboxIds`), `names` (`ProjectNames`, `FleetNames`), `reportGroupArns` and
/// `reportArns`. Keyed to them rather than applied to every collection the model bounds,
/// because this service bounds lists that are NOT identifier lists — a project's `tags`
/// (`TagList`, max 50), its `secondarySources` (`ProjectSources`, max 12) and their
/// siblings — and a request refused for one of those is not a request whose resource list
/// was too long, so it keeps the shared constraint envelope naming the member and the
/// constraint it failed.
///
/// The command executions a sandbox ran are addressed by a list of their own
/// (`BatchGetCommandExecutionsInput$commandExecutionIds`, `CommandExecutionIds`) and are NOT
/// among them: recorded behaviour refuses a list of them past its maximum with the shared
/// constraint envelope — naming the member, quoting the list the request sent and stating
/// the model's bound — rather than with this sentence, so the sandbox operations keep that
/// envelope.
const IDENTIFIER_LIST_PATHS: [&str; 4] = [
    BUILD_ID_LIST_MEMBER,
    "names",
    REPORT_GROUP_ARN_LIST_MEMBER,
    REPORT_ARN_LIST_MEMBER,
];

/// The validation path of the input member that carries the TAGS a request sets on a resource.
///
/// Every operation of this service that takes tags names that member `tags` and types it with
/// the one list of tags the model declares — the two that write a project, the two that write a
/// fleet and the two that write a report group
/// (`smithy_query(query="shape",shape="TagList")`: `@length(min: 0, max: 50)` over `Tag`) — so
/// a collection-length violation at this path is a request that carried more tags than a
/// resource may have, whichever operation it was sent to.
/// `every_tagged_member_is_the_tag_list_the_model_bounds` pins that against the model.
const TAG_LIST_PATH: &str = "tags";

/// What CodeBuild states as the reason a request carried more tags than a resource may have,
/// carried by the modelled `InvalidInputException`.
///
/// The sentence is wholly FIXED, trailing period included: it states neither the tags the
/// request sent, nor how many it sent, nor the maximum, so the same sentence answers every such
/// request and nothing of the request's own payload reaches the message. Recorded behaviour —
/// the model states no message for the error.
const TOO_MANY_TAGS_MESSAGE: &str = "Too many tags provided.";

/// The identifier lists CodeBuild refuses past their maximum with the shared constraint
/// envelope rather than with the sentence above, keyed as [`EMPTY_IDENTIFIER_LIST_SENTENCES`]
/// is: the input shape and the member that carries the list.
///
/// One entry, for the same reason the command-execution ids are left out of
/// [`IDENTIFIER_LIST_PATHS`] altogether: recorded behaviour refuses a list of BATCH BUILD ids
/// past its maximum by naming the member, quoting the list the request sent and stating the
/// model's bound — the envelope — while the sibling list of BUILD ids, carried under the same
/// member name, gets the sentence. The two can only be told apart by the operation, so this
/// is keyed to the input.
const ENVELOPED_IDENTIFIER_LISTS: [(&str, &str); 1] = [("BatchGetBuildBatchesInput", "ids")];

/// Whether an over-long list at `path` of the input being served is one CodeBuild states a
/// list-size sentence of its own for.
///
/// The two halves of the rule: the member carries a list of resource identifiers at all
/// ([`IDENTIFIER_LIST_PATHS`]), and that list is not one of the few refused with the shared
/// envelope instead ([`ENVELOPED_IDENTIFIER_LISTS`]). Which of the sentences is stated —
/// the resource-generic one or a list's own — is [`over_long_list_message`]'s question.
fn states_resource_list_length(path: &str, input: Option<&'static Schema>) -> bool {
    if !IDENTIFIER_LIST_PATHS.contains(&path) {
        return false;
    }
    let shape = input.map(|input| input.shape_id().shape_name());
    !ENVELOPED_IDENTIFIER_LISTS
        .iter()
        .any(|(input_shape, member)| Some(*input_shape) == shape && *member == path)
}

/// What CodeBuild states as the reason a request carried a longer list of resource identifiers
/// than the model lets it carry: the maximum the model puts on that list and the number of
/// entries the request sent, with the list named the way the operation's own validator names
/// it — by the KIND of identifier it holds on the few lists CodeBuild spells that way
/// ([`NAMED_OVER_LONG_LISTS`]), and resource-generically everywhere else.
fn over_long_list_message(
    path: &str,
    input: Option<&'static Schema>,
    max: i64,
    size: usize,
) -> String {
    let shape = input.map(|input| input.shape_id().shape_name());
    let named = NAMED_OVER_LONG_LISTS
        .iter()
        .find(|(input_shape, member, _)| Some(*input_shape) == shape && *member == path)
        .map(|(_, _, kind)| *kind);
    over_long_list_sentence(named, max, size)
}

/// The over-long lists CodeBuild names by the KIND of identifier they hold rather than
/// resource-generically, keyed as [`EMPTY_IDENTIFIER_LIST_SENTENCES`] is: the input shape, the
/// member that carries the list, and the noun naming that kind.
///
/// One entry: the list of build ids a request to DELETE builds names. Recorded behaviour words
/// that one with the identifier the list holds in both of its clauses, while the sibling read
/// of builds and the read of projects — the same member name, and in the build read the same
/// list shape — are recorded with the resource-generic sentence, so the kind named is the
/// operation's and the two can only be told apart by the input.
const NAMED_OVER_LONG_LISTS: [(&str, &str, &str); 1] =
    [("BatchDeleteBuildsInput", BUILD_ID_LIST_MEMBER, "build ID")];

/// What CodeBuild states for a list past its maximum, carried by the modelled
/// `InvalidInputException`: the ONE place both spellings of that sentence are written.
///
/// `kind` is the noun naming what the list holds, for a list CodeBuild names that way
/// ([`NAMED_OVER_LONG_LISTS`]): the sentence then calls it an "input <kind> list" in both of
/// its clauses. `None` is the resource-generic spelling, which calls it an "input resource
/// list" once and plain "input list" in the clause stating what arrived. The trailing period
/// is part of the fixed text either way, while `max` is the `@length` maximum the MODEL puts on
/// the list and `size` the number of entries the request sent, so nothing of the sentence is
/// pinned to one request. Recorded behaviour — the model states no message for the error.
fn over_long_list_sentence(kind: Option<&str>, max: i64, size: usize) -> String {
    let (declared, arrived) = match kind {
        Some(kind) => (format!("input {kind} list"), format!("input {kind} list")),
        None => ("input resource list".to_string(), "input list".to_string()),
    };
    format!("The maximum length of {declared} is {max} but {arrived} with size {size} is found.")
}

/// `true` when `violation` is a value outside the model's `SortOrderType` value set.
///
/// A violation carries the value set from the schema of the member that failed, so the
/// comparison is against the MODEL rather than against a member name: every operation
/// whose input models a sort order is covered, including the ones whose handlers are
/// still scaffolded, and no other enum of this service declares the same values.
fn is_sort_order(violation: &Violation) -> bool {
    is_value_of(violation, crate::ops::types::SORT_ORDER_TYPE_VALUES)
}

/// `true` when `violation` is a value outside the model's `StatusType` value set — the states
/// a BUILD reaches, which is what a batch-build listing filters on
/// (`smithy_query(query="shape", shape="BuildBatchFilter")`).
///
/// Keyed to the enumerated TYPE for the reason [`is_sort_order`] is, and needed beside the
/// member path because the report listings spell their own filter's state the same way over a
/// type of their own.
fn is_build_status(violation: &Violation) -> bool {
    is_value_of(violation, crate::ops::types::STATUS_TYPE_VALUES)
}

/// `true` when `violation` is a value outside the model's `ArtifactNamespace` value set — the
/// namespace an artifact destination writes its output under.
///
/// Keyed to the enumerated TYPE for the reason [`is_sort_order`] is, so every member the
/// model types with it is refused alike: the destination a project is created or updated with,
/// the one a build overrides it with, and each secondary destination beside them.
fn is_artifact_namespace(violation: &Violation) -> bool {
    is_value_of(violation, crate::ops::types::ARTIFACT_NAMESPACE_VALUES)
}

/// `true` when `violation` is a value outside the model's `BucketOwnerAccess` value set — the
/// access an artifact destination grants the owner of the bucket it writes to.
///
/// Keyed to the enumerated TYPE for the reason [`is_sort_order`] is, so every member the
/// model types with it is refused alike: the destination a project is created or updated
/// with, the one a build overrides it with, and each secondary destination beside them.
fn is_bucket_owner_access(violation: &Violation) -> bool {
    is_value_of(violation, crate::ops::types::BUCKET_OWNER_ACCESS_VALUES)
}

/// `true` when `violation` is a value outside the model's `EnvironmentVariableType` value set
/// — the TYPE an environment variable of a build environment is given.
///
/// Keyed to the enumerated TYPE for the reason [`is_sort_order`] is, so every member the model
/// types with it is refused alike: the variables a project is created or updated with, and the
/// ones a build, a batch build, a sandbox or a command execution overrides them with.
fn is_environment_variable_type(violation: &Violation) -> bool {
    is_value_of(
        violation,
        crate::ops::types::ENVIRONMENT_VARIABLE_TYPE_VALUES,
    )
}

/// What CodeBuild states as the reason a build environment was given a variable of a type
/// `EnvironmentVariableType` does not define, carried by the modelled `InvalidInputException`.
///
/// The prefix is fixed and names the KIND of value that could not be read; the trailing token
/// is the rejected type, taken from the request exactly as sent — so a wrong-case or
/// mis-punctuated spelling of a modelled value is quoted back as the caller wrote it, and
/// neither the member path the variable arrived on nor the set the type admits is stated.
/// Recorded behaviour — the model states no message for the error.
fn invalid_environment_variable_type_message(submitted: &str) -> String {
    format!("Invalid environment variable type provided: {submitted}")
}

/// `true` when `violation` is a value outside the enumerated type whose value set is
/// `declared`.
///
/// The ONE place a violation is matched against an enumerated type of this model: the set a
/// violation carries comes from the schema of the member that failed, so the comparison is
/// against the MODEL rather than against a member name, and it is set equality — the order
/// codegen happens to list an enum's values in is not part of the test.
fn is_value_of(violation: &Violation, declared: &[&str]) -> bool {
    match &violation.kind {
        ViolationKind::EnumValue(allowed) => {
            allowed.len() == declared.len()
                && allowed
                    .iter()
                    .all(|value| declared.contains(&value.as_str()))
        }
        _ => false,
    }
}

/// The element count a COLLECTION-length violation carries, or `None` for a violation of
/// any other kind of length.
///
/// The constraint walk renders a collection's value as its element count followed by
/// [`ITEMS_SUFFIX`] (`101 items`), where a string's is the string itself — so this is
/// what tells a list that is too long apart from a string that is, and it is what the
/// size CodeBuild states in its own sentence is read from.
fn collection_size(violation: &Violation) -> Option<usize> {
    violation
        .value
        .as_deref()?
        .strip_suffix(ITEMS_SUFFIX)?
        .parse()
        .ok()
}

/// How the constraint walk spells the element count of a collection it refused.
const ITEMS_SUFFIX: &str = " items";

/// The window a timeout member is held to, as the sentence CodeBuild states for a value
/// outside it: the WAIT the member states, then the bounds of that wait's own window.
///
/// Nothing of the request is interpolated — not the value it carried, not the member it
/// carried it on — so one wait is refused with one sentence however a request sets it.
/// `wait` names the wait the way AWS names it ([`TIMEOUT_MEMBERS`]), and both bounds come
/// from the `@range` the MODEL puts on the member, each stated in hours exactly when it is
/// a whole number of them — which is how AWS words the window of `BuildTimeOut`
/// (`@range(min: 5, max: 2160)`): "between 5 minutes and 36 hours", and that of `TimeOut`
/// (`@range(min: 5, max: 480)`): "between 5 minutes and 8 hours". Recorded behaviour — the
/// model states no message for the error.
fn stated_window(wait: &str, window: &RangeTrait) -> String {
    format!(
        "Invalid {wait}. Should be between {} and {}",
        window.min.map_or_else(|| "0 minutes".to_string(), minutes),
        window.max.map_or_else(|| "0 minutes".to_string(), minutes),
    )
}

/// `minutes` worth of wait, in the unit AWS states it in: whole hours where it is a
/// whole number of them, minutes otherwise.
fn minutes(minutes: f64) -> String {
    let whole = minutes.max(0.0).round() as i64;
    /// Minutes in an hour, for the unit the window above is stated in.
    const MINUTES_PER_HOUR: i64 = 60;
    if whole >= MINUTES_PER_HOUR && whole % MINUTES_PER_HOUR == 0 {
        return format!("{} hours", whole / MINUTES_PER_HOUR);
    }
    format!("{whole} minutes")
}

/// The wait each input member that states a timeout holds, and the `@range` window the
/// model pins on it, by validation path.
///
/// Built once from the schemas themselves, so nothing here names a bound: a path is in
/// this map exactly when the MODEL puts a `@range` on a member [`TIMEOUT_MEMBERS`] names,
/// and the window stated is that member's own — so every operation whose input carries one
/// of those members is covered, and a member the model stops bounding leaves the map on
/// its own.
fn timeout_windows() -> &'static BTreeMap<String, (&'static str, RangeTrait)> {
    static WINDOWS: LazyLock<BTreeMap<String, (&'static str, RangeTrait)>> = LazyLock::new(|| {
        let mut windows = BTreeMap::new();
        for input in super::INPUT_SCHEMAS {
            for member in input.members() {
                let Some(name) = member.member_name() else {
                    continue;
                };
                let Some((_, wait)) = TIMEOUT_MEMBERS
                    .iter()
                    .find(|(member_name, _)| *member_name == name)
                else {
                    continue;
                };
                if let Some(window) = range_of(member) {
                    windows.insert(
                        aws_smithy_schema_server::constraints::path::member(name),
                        (*wait, window),
                    );
                }
            }
        }
        windows
    });
    &WINDOWS
}

/// The members that state a wait CodeBuild times out, each with the WAIT it states as AWS
/// names it in the sentence above.
///
/// Two waits, each with a window of its own, and a member states one of them wherever a
/// request sets it — on the project that holds the setting, and on the override a start
/// takes for one build or one batch only:
///
/// * how long a build may RUN before CodeBuild times it out (`BuildTimeOut`, whose window
///   AWS words as "from 5 to 2160 (36 hours)");
/// * how long a build may sit QUEUED before it times out (`TimeOut`, 5..480 minutes).
///
/// A member that states some OTHER wait is not here: its window is its own and the words
/// AWS names it by are not recorded, so it keeps the shared constraint envelope naming the
/// member and the constraint it failed, rather than a sentence guessed for it.
const TIMEOUT_MEMBERS: [(&str, &str); 5] = [
    ("timeoutInMinutes", BUILD_WAIT),
    ("timeoutInMinutesOverride", BUILD_WAIT),
    ("buildTimeoutInMinutesOverride", BUILD_WAIT),
    ("queuedTimeoutInMinutes", QUEUED_WAIT),
    ("queuedTimeoutInMinutesOverride", QUEUED_WAIT),
];

/// How AWS names the wait a build spends RUNNING in the sentence that refuses a value
/// outside its window.
const BUILD_WAIT: &str = "timeout";

/// How AWS names the wait a build spends QUEUED in that same sentence — a different wait,
/// named by what it is a timeout OF.
const QUEUED_WAIT: &str = "queued timeout";

/// The `@range` trait codegen attached to `member`, if the model puts one on it.
fn range_of(member: &Schema) -> Option<RangeTrait> {
    let carried = member.traits()?.get(&RangeTrait::TRAIT_ID)?;
    carried.as_any().downcast_ref::<RangeTrait>().copied()
}

/// `violation` with the three halves this service states its own way: the COLLECTION a clause
/// about a collection member quotes, the offending value rendered in the wire form of the
/// member's own modelled type, and an enumerated value set stated in the order CodeBuild
/// states it.
///
/// AWS states a constraint violation as `Value '<value>' at '<member path>' failed
/// to satisfy constraint: …`, and the value it echoes is written the way that
/// member's type is written on the wire: a floating-point member always carries a
/// fractional part (`150` sent for a `double` is stated as `'150.0'`), an integral
/// member never does. The framework renders every numeric leaf with Rust's
/// `to_string`, which prints an integral `f64` as `150`, so this restores the point
/// for exactly the members [`floating_point_member_paths`] reports as floating
/// point. Every other violation — and any value that is not a number — keeps the value
/// the framework worded it with.
///
/// `quoted` is the collection the request submitted at this member, where a clause about a
/// collection states one ([`message_quoting`]): the framework's walk checks a `@length` on the
/// member before it descends into the elements, so the value it stores there is a SUMMARY of
/// the collection's size and not a value any caller sent. A collection quoted on purpose is
/// not a value the walk withheld, so the clause states it.
fn stated_clause(violation: &Violation, quoted: Option<&str>) -> Violation {
    let stated = stated_value_set(violation);
    let stated = match quoted {
        Some(collection) => Violation {
            value: Some(collection.to_string()),
            sensitive: false,
            ..stated
        },
        None => stated,
    };
    let Some(shown) = stated.value.as_deref() else {
        return stated;
    };
    if !floating_point_member_paths().contains(&member_path_of(&violation.path)) {
        return stated;
    }
    let Ok(value) = shown.parse::<f64>() else {
        return stated;
    };
    Violation {
        // `{value:?}` is the shortest text that round-trips an `f64` AND always
        // carries a point or an exponent; `to_string` would print `150` again.
        value: Some(format!("{value:?}")),
        ..stated
    }
}

/// The whole clause the shared constraint envelope states for `violation`, as CodeBuild words
/// it: WHERE the violation is reported, and WHETHER the clause states a value at all.
///
/// Two renderings beside the framework's own, each applied wherever it holds rather than to
/// the members one recording exercises:
///
/// * a constraint one SCALAR ELEMENT of a list broke is reported once at the LIST member, with
///   the whole constraint set the element shape declares nested inside `Member must satisfy
///   constraint: [ … ]` and the list the request carried as the value — the framework reports
///   it at the element (`<list>.<position>.member`), which names a position of a list that may
///   hold no such element at all, and states only the one constraint that failed. The set is
///   read off the MODEL ([`element_requirements`]) because the refusal carries only the
///   constraints that failed, and the nesting and the clause are the tree's own spellings of
///   them, so no two services word one grouped clause differently.
/// * a clause stated at a member whose value this service does not DISCLOSE states no value
///   at all ([`WITHHELD_MEMBERS`]), and so does one about a COLLECTION the walk could only
///   summarise: a list and a map have no scalar rendering, so the walk's own `<n> items`
///   summary is wire text no caller sent and AWS never emits. The clause that quotes the
///   collection the request carried states that collection instead ([`message_quoting`]), and
///   every other member's clause states the value the framework worded it with.
fn stated_clause_text(violation: &Violation, quoted: Option<&str>) -> String {
    if let Some(collection) = list_of_element(&violation.path) {
        if let Some(requirements) = element_requirements(collection) {
            return collection_clause(
                collection,
                quoted,
                &element_set_requirement(&requirements),
            );
        }
        // No set to nest — no shape of this service declares an element constraint set for
        // that member — so the clause stays at the element the walk reported it on, where the
        // collection quoted for the LIST is not the value that element carried.
        return member_clause(violation, None);
    }
    member_clause(violation, quoted)
}

/// The clause stated at the member the walk reported `violation` on, with the value half
/// dropped where this service states none.
///
/// The clause itself — the member path, the requirement and the punctuation around them — is
/// the framework's, and the drop is the tree's own
/// (`service_common::validation_message::valueless_clause`), so only the choice is made here.
fn member_clause(violation: &Violation, quoted: Option<&str>) -> String {
    let stated = stated_clause(violation, quoted);
    if withholds_the_rejected_value(violation, quoted) {
        if let Some(clause) = valueless_clause(&stated) {
            return clause;
        }
    }
    stated.message()
}

/// Whether the clause stated for `violation` states NO value: a member whose value this
/// service does not disclose, or a collection the walk could only summarise — outside the one
/// case a clause about a collection quotes what the request carried.
fn withholds_the_rejected_value(violation: &Violation, quoted: Option<&str>) -> bool {
    if quoted.is_some() {
        return false;
    }
    if WITHHELD_MEMBERS.contains(&member_path_of(&violation.path).as_str()) {
        return true;
    }
    // A COLLECTION whose `@length` was broken, where all the walk stored for it is its own
    // count of what it held: a list and a map have no scalar rendering, so none is invented.
    matches!(
        violation.kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    ) && submitted_collection(violation).is_some()
}

/// The members whose value this service does not DISCLOSE, by the validation path of the
/// member itself — the position of a list element dropped, so one entry covers the member
/// wherever in a list it was carried ([`member_path_of`]).
///
/// A clause stated at one of them names the member and the requirement and no value at all:
/// neither the text the request carried nor the `null` the framework writes for a member that
/// was absent. Recorded behaviour, and the reason is the kind of value each holds rather than
/// the operation it arrived on, so one entry covers every input of this service that declares
/// it:
///
/// * the POLICY DOCUMENT a resource is shared under (`PutResourcePolicy$policy`) — a document
///   this service stores for the caller and never reads back into an error string;
/// * the KEY and the VALUE of a TAG (`Tag$key`, `Tag$value`, carried by every operation of
///   this service that tags a resource) — caller-chosen text about the resource rather than a
///   value of the API, which AWS does not echo back either.
///
/// Every other member's clause states the value the request carried — the bucket a report
/// group exports to, the ARNs and names it addresses resources by, the numbers it bounds — so
/// this is the exception and not the rule.
const WITHHELD_MEMBERS: [&str; 3] = ["policy", "tags.member.key", "tags.member.value"];

/// The requirements the ELEMENT shape of the collection member `collection` declares, in the
/// order a grouped clause nests them — or `None` where no shape of this service declares an
/// element constraint set for that member.
///
/// The set and every sentence in it are the tree's readings of the same schemas
/// (`service_common::validation_message::element_constraint_set` over [`member_shapes`],
/// `requirement` over each constraint it reads), so a requirement nested into a grouped clause
/// reads exactly like one a reported member gets. `collection` is the member as a violation
/// path spells it, and the shapes are looked up by the member's OWN name, which is how a member
/// nested inside a structure is found in the shape that declares it.
fn element_requirements(collection: &str) -> Option<Vec<String>> {
    let member = collection
        .rsplit_once('.')
        .map_or(collection, |(_, name)| name);
    let declared = element_constraint_set(member_shapes(), member)?;
    Some(declared.into_iter().map(requirement).collect())
}

/// The shapes of this service whose own members an element constraint set is read off: every
/// operation input, and the structures those inputs nest that declare a collection of
/// constrained scalars.
///
/// Codegen emits a member schema without its target's own members (`Schema::new_member` takes a
/// shape type and a name), so a structure an input nests has to be named here to be looked into
/// at all; `tests::every_nested_collection_shape_is_looked_into` rebuilds the set from the
/// Smithy model that ships beside this crate and fails when one is missing.
fn member_shapes() -> &'static [&'static Schema] {
    static SHAPES: LazyLock<Vec<&'static Schema>> = LazyLock::new(|| {
        let mut shapes: Vec<&'static Schema> = super::INPUT_SCHEMAS.to_vec();
        shapes.extend(NESTED_COLLECTION_SHAPES);
        shapes
    });
    &SHAPES
}

/// The structures this service's inputs NEST that declare a collection of constrained scalars:
/// the compute types and fleets a batch build may be restricted to, the subnets and security
/// groups a VPC configuration and a docker server name, the modes a cache runs in, and the
/// roles that may approve a pull-request build.
///
/// Derived from the model rather than from the members one recording exercises — see
/// `tests::every_nested_collection_shape_is_looked_into`, which rebuilds it from the model and
/// fails on a structure this service's inputs reach that is missing from it.
const NESTED_COLLECTION_SHAPES: [&Schema; 5] = [
    crate::ops::types::BATCH_RESTRICTIONS_SCHEMA,
    crate::ops::types::DOCKER_SERVER_SCHEMA,
    crate::ops::types::PROJECT_CACHE_SCHEMA,
    crate::ops::types::PULL_REQUEST_BUILD_POLICY_SCHEMA,
    crate::ops::types::VPC_CONFIG_SCHEMA,
];

/// The listings whose refused sort CRITERION is reported through the shared constraint
/// envelope rather than with CodeBuild's own sentence, keyed as
/// [`ENVELOPED_IDENTIFIER_LISTS`] is: the input shape and the member that carries it.
///
/// One entry. Recorded behaviour refuses a report-group listing's criterion by naming the
/// member, quoting the value the request sent and stating the model's value set — the
/// envelope — while the sibling listings get the sentence, `ListProjects` among them with a
/// criterion type whose values are the very same three. Nothing of the model tells those two
/// members apart, so this is keyed to the input.
const ENVELOPED_SORT_KEYS: [(&str, &str); 1] = [("ListReportGroupsInput", SORT_KEY_PATH)];

/// Whether a refused sort criterion of the input being served is one CodeBuild states its own
/// sentence for, which is every listing but the ones refused with the envelope instead
/// ([`ENVELOPED_SORT_KEYS`]).
fn states_sort_key(input: Option<&'static Schema>) -> bool {
    let shape = input.map(|input| input.shape_id().shape_name());
    !ENVELOPED_SORT_KEYS
        .iter()
        .any(|(input_shape, member)| Some(*input_shape) == shape && *member == SORT_KEY_PATH)
}

/// The validation path of the input member that names the DIRECTION a request is sorted in.
///
/// Every input of this service that models one names it `sortOrder` and targets the one
/// enumerated type of directions ([`is_sort_order`] is what recognises that type), so the
/// member name is the same wherever the refusals below are keyed to it.
const SORT_ORDER_PATH: &str = "sortOrder";

/// The requests whose refused sort DIRECTION is reported through the shared constraint
/// envelope rather than with CodeBuild's own sentence, keyed as [`ENVELOPED_SORT_KEYS`] is:
/// the input shape and the member that carries it.
///
/// One entry, and it is the one input of this service that models a sort order on something
/// other than a LISTING: every other is a `List*` operation enumerating resources, whose own
/// validator refuses an unmodelled direction with CodeBuild's fixed sentence
/// ([`INVALID_SORT_ORDER_MESSAGE`], recorded for the per-project build listing), while the
/// read that reports the code coverage of ONE report is judged at the front door, which
/// refuses it with the envelope — naming the member, quoting the value as the request wrote it
/// and listing the directions the type admits. Nothing of the model tells the two members
/// apart, both being the same type under the same name, so this is keyed to the input.
const ENVELOPED_SORT_ORDERS: [(&str, &str); 1] =
    [("DescribeCodeCoveragesInput", SORT_ORDER_PATH)];

/// Whether a refused sort direction at `path` of the input being served is one CodeBuild
/// states its own sentence for, which is every request but the ones refused with the envelope
/// instead ([`ENVELOPED_SORT_ORDERS`]).
fn states_sort_order(path: &str, input: Option<&'static Schema>) -> bool {
    let shape = input.map(|input| input.shape_id().shape_name());
    !ENVELOPED_SORT_ORDERS
        .iter()
        .any(|(input_shape, member)| Some(*input_shape) == shape && *member == path)
}

/// `violation` with an enumerated type's value set stated in the order CodeBuild lists it:
/// the order the front door's own TABLE of those values is walked, which is
/// `::service_common::validation_message::in_hashed_enum_order`.
///
/// WHICH values are stated is decided first, by the set this service ADMITS for the type
/// (`super::published_enum_sets`): a type whose live set has grown past the model snapshot
/// states the live one, so a caller is never told a value the service takes is illegal. The
/// order is then derived from the values that end up being stated, so a live set and a
/// snapshot one are listed by the one derivation.
///
/// Neither the order the model declares a type's values in nor a sorted one: the admissible
/// values are held in a table keyed on each value's own text, and the refusal enumerates that
/// table. Recorded behaviour for both types a recording of this service pins —
/// `RetryBuildBatchType`, declared `RETRY_ALL_BUILDS, RETRY_FAILED_BUILDS` and stated
/// `[RETRY_FAILED_BUILDS, RETRY_ALL_BUILDS]`, and `ProjectVisibilityType`, declared
/// `PUBLIC_READ, PRIVATE` and stated `[PRIVATE, PUBLIC_READ]` — and the order is part of the
/// sentence a client matches on. Computed from the declared values themselves, so it belongs
/// to the enumerated TYPE rather than to a member or an operation: one type is listed alike
/// wherever it is carried, and a type the model gains needs no entry anywhere. A violation of
/// any other kind is left exactly as the framework worded it.
fn stated_value_set(violation: &Violation) -> Violation {
    ::service_common::validation_message::in_hashed_enum_order(
        &super::published_enum_sets::in_admitted_set(violation),
    )
}

/// The validation paths, across every input in [`super::INPUT_SCHEMAS`], of the members
/// the model types as `float` or `double`.
///
/// Built once from the schemas themselves, so nothing here names a member: a path is in
/// this set exactly when the MODEL says that member is floating point.
/// Codegen emits a member schema without its target's own members
/// (`Schema::new_member` takes a shape type and a name), so the walk sees each
/// input's top-level members — which is where this service's floating-point
/// members are (`DescribeCodeCoverages$minLineCoveragePercentage` and
/// `$maxLineCoveragePercentage`, both targeting `Percentage`).
fn floating_point_member_paths() -> &'static BTreeSet<String> {
    static PATHS: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
        let mut paths = BTreeSet::new();
        for input in super::INPUT_SCHEMAS {
            for member in input.members() {
                let Some(name) = member.member_name() else {
                    continue;
                };
                if matches!(member.shape_type(), ShapeType::Float | ShapeType::Double) {
                    // The casing of a validation path segment belongs to the path,
                    // not to the model, so it is spelled by the framework module
                    // that owns that spelling.
                    paths.insert(aws_smithy_schema_server::constraints::path::member(name));
                }
            }
        }
        paths
    });
    &PATHS
}

/// `path` with the position or key of each collection step dropped, so a member
/// inside a list or a map answers to the one path its member schema has.
///
/// A violation path spells a collection step as `<position-or-key>.member`
/// (`ids.1.member`); the model knows that member only as `ids.member`.
fn member_path_of(path: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('.') {
        // The caller-chosen key of a map entry could itself be the literal
        // `member`; that only ever costs this one path a match, since the key is
        // dropped either way.
        if segment == COLLECTION_STEP {
            segments.pop();
        }
        segments.push(segment);
    }
    segments.join(".")
}

/// The segment a validation path puts between a collection and its element, as
/// `aws_smithy_schema_server::constraints::path` spells it.
const COLLECTION_STEP: &str = "member";

#[cfg(test)]
mod tests {
    use super::*;
    // The model reading, the shape-name spelling and the element-constraint question are the
    // crate's, shared with the sibling suites that ask the same of the same model
    // (`super::super::tests`).
    use super::super::tests::{constrains_its_elements, model_shapes, simple_name, MAX_MEMBER_DEPTH};
    use aws_smithy_schema_server::constraints::EnumTrait;

    /// RULE: a required member of a structure an input NESTS is refused naming that member and
    /// the structure it belongs to; a member of the input ITSELF, a member nested deeper or
    /// inside a collection, and a violation of any other kind keep the shared envelope.
    ///
    /// The rows differ along what the rule generalises over: which structure the member belongs
    /// to, how its name is spelled (one word, two), and the paths and kinds the rule leaves to
    /// the envelope.
    #[test]
    fn a_required_member_of_a_nested_structure_is_named_with_its_structure() {
        // (case, the violation's kind, the member path, the sentence expected)
        let rows: [(&str, ViolationKind, &str, Option<&str>); 9] = [
            (
                "the build environment's type",
                ViolationKind::MissingRequiredMember,
                "environment.type",
                Some("Type is required for environment"),
            ),
            (
                "the build environment's image",
                ViolationKind::MissingRequiredMember,
                "environment.image",
                Some("Image is required for environment"),
            ),
            (
                "a member whose name is two words",
                ViolationKind::MissingRequiredMember,
                "environment.computeType",
                Some("ComputeType is required for environment"),
            ),
            (
                "the input source's type",
                ViolationKind::MissingRequiredMember,
                "source.type",
                Some("Type is required for source"),
            ),
            (
                "the output artifacts' type",
                ViolationKind::MissingRequiredMember,
                "artifacts.type",
                Some("Type is required for artifacts"),
            ),
            (
                "the same structure under an override member",
                ViolationKind::MissingRequiredMember,
                "artifactsOverride.type",
                Some("Type is required for artifactsOverride"),
            ),
            (
                "a member of the input itself",
                ViolationKind::MissingRequiredMember,
                "environment",
                None,
            ),
            (
                "a member nested deeper than one structure",
                ViolationKind::MissingRequiredMember,
                "environment.registryCredential.credential",
                None,
            ),
            (
                "a value the walk refused for another reason",
                ViolationKind::MinLength(1),
                "environment.image",
                None,
            ),
        ];
        for (case, kind, path, expected) in rows {
            let stated = required_nested_member_sentence(&kind, path);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a variable TYPE outside `EnvironmentVariableType` is refused naming the kind of
    /// value CodeBuild could not read and quoting the value as the request wrote it, wherever
    /// the variable arrived; a value outside ANOTHER enumerated type of this model is not that
    /// refusal.
    ///
    /// The rows differ along what the rule generalises over: the member path the variable
    /// arrived on (a project's environment, a start's override, an element of either), the form
    /// of the rejected value, and the control of another enum's value set.
    #[test]
    fn a_variable_type_outside_its_enum_is_refused_quoting_the_type() {
        // (case, the member path, the value set the walk carried, the rejected value, the
        // sentence expected)
        /// One row: the case, the member path, the value set the walk carried, the rejected
        /// value, and the sentence expected.
        type Row = (&'static str, &'static str, &'static [&'static str], &'static str, Option<String>);
        let rows: [Row; 5] = [
            (
                "a project's own environment",
                "environment.environmentVariables.1.member.type",
                crate::ops::types::ENVIRONMENT_VARIABLE_TYPE_VALUES,
                "PARAMETERSTORE",
                Some("Invalid environment variable type provided: PARAMETERSTORE".to_string()),
            ),
            (
                "a start's override",
                "environmentVariablesOverride.1.member.type",
                crate::ops::types::ENVIRONMENT_VARIABLE_TYPE_VALUES,
                "PARAMETERSTORE",
                Some("Invalid environment variable type provided: PARAMETERSTORE".to_string()),
            ),
            (
                "another element of the same override",
                "environmentVariablesOverride.7.member.type",
                crate::ops::types::ENVIRONMENT_VARIABLE_TYPE_VALUES,
                "parameter_store",
                Some("Invalid environment variable type provided: parameter_store".to_string()),
            ),
            (
                "a declared value with a trailing space",
                "environmentVariablesOverride.1.member.type",
                crate::ops::types::ENVIRONMENT_VARIABLE_TYPE_VALUES,
                "PLAINTEXT ",
                Some("Invalid environment variable type provided: PLAINTEXT ".to_string()),
            ),
            (
                // Another enumerated type of this model at a member spelled the same way: the
                // sentence is keyed to the TYPE, so this one is not it.
                "a value outside another enumerated type",
                "environment.type",
                crate::ops::types::ENVIRONMENT_TYPE_VALUES,
                "ARM",
                None,
            ),
        ];
        for (case, path, declared, submitted, expected) in rows {
            let violation = Violation {
                path: path.to_string(),
                kind: ViolationKind::EnumValue(
                    declared.iter().map(|value| (*value).to_string()).collect(),
                ),
                value: Some(submitted.to_string()),
                sensitive: false,
            };
            let stated = codebuild_sentence(&violation, None);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// Every member of a STRUCTURE reachable from `shape_id` that carries a collection of
    /// constrained scalars, as the pair (the declaring structure's simple name, the member's
    /// own name).
    fn collection_members(
        shapes: &serde_json::Map<String, serde_json::Value>,
        shape_id: &str,
        depth: usize,
        found: &mut BTreeSet<(String, String)>,
    ) {
        if depth == 0 {
            return;
        }
        let Some(shape) = shapes.get(shape_id) else {
            return;
        };
        let Some(members) = shape["members"].as_object() else {
            return;
        };
        for (name, member) in members {
            let Some(target) = member["target"].as_str() else {
                continue;
            };
            let Some(targeted) = shapes.get(target) else {
                continue;
            };
            if constrains_its_elements(shapes, targeted) {
                found.insert((simple_name(shape_id).to_string(), name.clone()));
            }
            if targeted["type"] == "structure" {
                collection_members(shapes, target, depth - 1, found);
            }
        }
    }

    /// Every (structure, member) pair of this model's operation INPUTS, and the structures
    /// they nest, that carries a collection of constrained scalars.
    fn element_constrained_members() -> BTreeSet<(String, String)> {
        let shapes = model_shapes();
        let mut declared: BTreeSet<(String, String)> = BTreeSet::new();
        for shape in shapes.values() {
            if shape["type"] != "operation" {
                continue;
            }
            if let Some(input) = shape["input"]["target"].as_str() {
                collection_members(&shapes, input, MAX_MEMBER_DEPTH, &mut declared);
            }
        }
        declared
    }

    /// RULE applied to the whole model: every structure this service's inputs NEST that
    /// declares a collection of constrained scalars is a shape an element constraint set is
    /// read off, and no shape that declares none is named — so a structure the model gains
    /// such a collection on fails here instead of silently answering a clause stated at the
    /// offending element rather than at the list.
    ///
    /// The inputs themselves are reached through `super::super::INPUT_SCHEMAS`, which is
    /// pinned against the model elsewhere, so only the NESTED half is derived here.
    #[test]
    fn every_nested_collection_shape_is_looked_into() {
        let inputs: BTreeSet<String> = super::super::INPUT_SCHEMAS
            .iter()
            .map(|input| input.shape_id().shape_name().to_string())
            .collect();
        // An input is looked into through `INPUT_SCHEMAS`; what has to be NAMED is every
        // other structure.
        let nested: BTreeSet<String> = element_constrained_members()
            .into_iter()
            .map(|(shape, _)| shape)
            .filter(|shape| !inputs.contains(shape))
            .collect();
        let named: BTreeSet<String> = NESTED_COLLECTION_SHAPES
            .iter()
            .map(|shape| shape.shape_id().shape_name().to_string())
            .collect();
        assert_eq!(
            named, nested,
            "the structures an element constraint set is read off must be exactly the ones \
             this service's inputs nest that declare a collection of constrained scalars; \
             named {named:?}, the model says {nested:?}"
        );
    }

    /// RULE applied to the whole model: every collection of constrained scalars this
    /// service's inputs declare resolves to ONE element constraint set — so a model in which
    /// two shapes gave one member name different sets, which the shared reading answers `None`
    /// for, fails here rather than silently falling back to a clause stated at the offending
    /// element.
    #[test]
    fn every_element_constrained_member_resolves_to_one_set() {
        for (shape, member) in element_constrained_members() {
            // The casing of a validation path segment belongs to the path, so it is spelled by
            // the framework module that owns that spelling.
            let path = aws_smithy_schema_server::constraints::path::member(&member);
            let requirements = element_requirements(&path);
            assert!(
                requirements.as_ref().is_some_and(|set| !set.is_empty()),
                "case {shape}${member}: expected the element constraint set the model declares, \
                 got {requirements:?}"
            );
        }
    }

    /// RULE: a constraint one SCALAR ELEMENT of a list broke is stated once at the LIST
    /// member, quoting the list the request carried and nesting the whole constraint set the
    /// element shape declares; every other violation keeps the member the walk reported it
    /// on.
    ///
    /// The rows span the forms such a list takes in this model — a top-level list of
    /// identifiers, and one nested two structures deep — plus the two negatives: a member
    /// INSIDE a structure element of a list, which is no element of it, and a list no shape
    /// of this service declares a set for.
    #[test]
    fn an_element_constraint_is_stated_at_the_list_with_its_declared_set() {
        // (case, the path the walk reported, the collection the request carried, the clause
        // expected)
        let rows: [(&str, &str, Option<&str>, &str); 5] = [
            (
                "a top-level list of identifiers",
                "ids.1.member",
                Some("[]"),
                "Value '[]' at 'ids' failed to satisfy constraint: Member must satisfy \
                 constraint: [Member must have length greater than or equal to 1]",
            ),
            (
                "a list nested two structures deep",
                "buildBatchConfigOverride.restrictions.computeTypesAllowed.1.member",
                Some("[BUILD_GENERAL1_SMALL, ]"),
                "Value '[BUILD_GENERAL1_SMALL, ]' at \
                 'buildBatchConfigOverride.restrictions.computeTypesAllowed' failed to satisfy \
                 constraint: Member must satisfy constraint: [Member must have length greater \
                 than or equal to 1]",
            ),
            (
                "the same list with no collection to quote",
                "buildBatchConfig.restrictions.fleetsAllowed.2.member",
                None,
                "Value at 'buildBatchConfig.restrictions.fleetsAllowed' failed to satisfy \
                 constraint: Member must satisfy constraint: [Member must have length greater \
                 than or equal to 1]",
            ),
            (
                "a member inside a structure element, which is no element of the list",
                "tags.1.member.key",
                None,
                "Value at 'tags.1.member.key' failed to satisfy constraint: Member must have \
                 length greater than or equal to 1",
            ),
            (
                "an element of a list no shape of this service declares a set for",
                "noSuchList.1.member",
                None,
                "Value '' at 'noSuchList.1.member' failed to satisfy constraint: Member must \
                 have length greater than or equal to 1",
            ),
        ];

        for (case, path, quoted, expected) in rows {
            let violation = Violation {
                path: path.to_string(),
                kind: ViolationKind::MinLength(1),
                value: Some(String::new()),
                sensitive: false,
            };
            let stated = stated_clause_text(&violation, quoted);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }

        // A list whose elements are an enumerated TYPE nests that type's whole value set,
        // which the model declares rather than this test: every value it admits is stated,
        // inside the one wrapper a grouped clause uses.
        let modes = Violation {
            path: "cacheOverride.modes.1.member".to_string(),
            kind: ViolationKind::EnumValue(vec!["LOCAL_SOURCE_CACHE".to_string()]),
            value: Some("NO_CACHE".to_string()),
            sensitive: false,
        };
        let stated = stated_clause_text(&modes, Some("[NO_CACHE]"));
        assert!(
            stated.starts_with(
                "Value '[NO_CACHE]' at 'cacheOverride.modes' failed to satisfy constraint: \
                 Member must satisfy constraint: [Member must satisfy enum value set: ["
            ),
            "an element of an enumerated list: expected the grouped clause nesting the value \
             set, got {stated:?}"
        );
        for value in crate::ops::types::CACHE_MODE_VALUES {
            assert!(
                stated.contains(value),
                "an element of an enumerated list: expected the set to state {value:?}, got \
                 {stated:?}"
            );
        }
    }

    /// RULE: a clause stated at a member whose value this service does not disclose — the
    /// policy document a resource is shared under, a tag's key and its value — states no value
    /// at all, and so does one about a collection the walk could only count; every other
    /// member's clause states the value the request carried, and a clause quoting the
    /// collection the request carried states that collection.
    ///
    /// The rows span the classes: a withheld member under its floor, past its ceiling and
    /// absent altogether, a member of the same kind of value that is NOT withheld, the walk's
    /// own count summary of a collection, that same collection quoted, an absent member and a
    /// numeric bound.
    #[test]
    fn a_clause_states_no_value_for_a_member_this_service_does_not_disclose() {
        // (case, the violation as the walk found it, the collection a clause quotes, the
        // clause expected)
        let rows: [(&str, Violation, Option<&str>, &str); 8] = [
            (
                "the policy document a resource is shared under",
                length_violation("policy", ViolationKind::MinLength(1), Some("")),
                None,
                "Value at 'policy' failed to satisfy constraint: Member must have length \
                 greater than or equal to 1",
            ),
            (
                "the same document, absent altogether",
                length_violation("policy", ViolationKind::MissingRequiredMember, None),
                None,
                "Value at 'policy' failed to satisfy constraint: Member must not be null",
            ),
            (
                "a tag key past its ceiling",
                length_violation("tags.1.member.key", ViolationKind::MaxLength(127), Some("kk")),
                None,
                "Value at 'tags.1.member.key' failed to satisfy constraint: Member must have \
                 length less than or equal to 127",
            ),
            (
                "a tag value past its ceiling, on another element",
                length_violation(
                    "tags.7.member.value",
                    ViolationKind::MaxLength(255),
                    Some("vv"),
                ),
                None,
                "Value at 'tags.7.member.value' failed to satisfy constraint: Member must have \
                 length less than or equal to 255",
            ),
            (
                "a member this service does disclose, under the same floor",
                length_violation(
                    "exportConfig.s3Destination.bucket",
                    ViolationKind::MinLength(1),
                    Some(""),
                ),
                None,
                "Value '' at 'exportConfig.s3Destination.bucket' failed to satisfy constraint: \
                 Member must have length greater than or equal to 1",
            ),
            (
                "a collection the walk only counted",
                length_violation("tags", ViolationKind::MaxLength(50), Some("51 items")),
                None,
                "Value at 'tags' failed to satisfy constraint: Member must have length less \
                 than or equal to 50",
            ),
            (
                "the same collection, quoted",
                length_violation("ids", ViolationKind::MaxLength(100), Some("101 items")),
                Some("[one, two]"),
                "Value '[one, two]' at 'ids' failed to satisfy constraint: Member must have \
                 length less than or equal to 100",
            ),
            (
                "a number past its ceiling",
                length_violation(
                    "maxResults",
                    ViolationKind::MaxValue("100".to_string()),
                    Some("101"),
                ),
                None,
                "Value '101' at 'maxResults' failed to satisfy constraint: Member must have \
                 value less than or equal to 100",
            ),
        ];

        for (case, violation, quoted, expected) in rows {
            let stated = stated_clause_text(&violation, quoted);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: every member whose value this service withholds is one the MODEL declares, keyed
    /// by the path a violation at it normalises to — so an entry cannot withhold the value of a
    /// member no input of this service carries, nor sit at a path no violation ever matches.
    #[test]
    fn every_withheld_member_is_one_the_model_declares() {
        for path in WITHHELD_MEMBERS {
            // The member the path names, with each collection step dropped: a tag's key is
            // declared on `Tag`, which an input reaches through the member carrying the list.
            let top = path.split('.').next().unwrap_or(path);
            assert!(
                super::super::INPUT_SCHEMAS.iter().any(|input| input
                    .members()
                    .iter()
                    .any(|member| member.member_name() == Some(top))),
                "case {path}: no input of this service declares the member {top:?}"
            );
        }
        // The path a violation at a tag's own members normalises to is the path the entries
        // are keyed by, wherever in the list the offending tag sat.
        for (reported, keyed) in [
            ("tags.1.member.key", "tags.member.key"),
            ("tags.9.member.value", "tags.member.value"),
            ("policy", "policy"),
        ] {
            assert_eq!(
                member_path_of(reported),
                keyed,
                "case {reported}: expected the entry key {keyed:?}, got {:?}",
                member_path_of(reported)
            );
            assert!(
                WITHHELD_MEMBERS.contains(&keyed),
                "case {reported}: expected {keyed:?} among the withheld members"
            );
        }
    }

    /// One violation at `path` of the class `kind`, holding `value`, as the constraint walk
    /// reports one.
    fn length_violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: every list this service refuses empty in CodeBuild's own words is a list the
    /// MODEL declares and bounds below at one — so an entry cannot claim that sentence for a
    /// member that is not a list, or for one a request may legally leave empty.
    #[test]
    fn every_stated_empty_list_is_a_list_the_model_bounds_below() {
        for (shape, member_name, stated) in EMPTY_IDENTIFIER_LIST_SENTENCES {
            let input = super::super::INPUT_SCHEMAS
                .iter()
                .copied()
                .find(|input| input.shape_id().shape_name() == shape)
                .unwrap_or_else(|| panic!("case {shape}: this service validates no such input"));
            let member = input
                .members()
                .iter()
                .copied()
                .find(|member| member.member_name() == Some(member_name))
                .unwrap_or_else(|| {
                    panic!("case {shape}${member_name}: the input declares no such member")
                });
            assert_eq!(
                member.shape_type(),
                ShapeType::List,
                "case {shape}${member_name}: expected a list, got {:?}",
                member.shape_type()
            );
            assert_eq!(
                length_of(member).and_then(|length| length.min),
                Some(1),
                "case {shape}${member_name}: expected a list the model bounds below at one, \
                 got {:?}",
                length_of(member).and_then(|length| length.min)
            );
            assert!(
                stated.ends_with("list cannot be empty."),
                "case {shape}${member_name}: expected the empty-list sentence, got {stated:?}"
            );
        }
    }

    /// RULE applied to the whole model: every input member this service refuses too many tags
    /// on is the ONE tag list the model declares — a list of tags the model bounds ABOVE — so
    /// the sentence cannot be claimed for a member that carries something else, and an input
    /// the model gains tags on is covered without another edit.
    ///
    /// The member each such input declares is read off the schemas this service validates
    /// against, which span the two operations that write a project, the two that write a
    /// fleet and the two that write a report group.
    #[test]
    fn every_tagged_member_is_the_tag_list_the_model_bounds() {
        let tagged: Vec<(&str, &'static Schema)> = super::super::INPUT_SCHEMAS
            .iter()
            .filter_map(|input| {
                let member = input
                    .members()
                    .iter()
                    .copied()
                    .find(|member| member.member_name() == Some(TAG_LIST_PATH))?;
                Some((input.shape_id().shape_name(), member))
            })
            .collect();
        assert!(
            !tagged.is_empty(),
            "expected this service's inputs to declare the member {TAG_LIST_PATH:?}"
        );
        for (shape, member) in tagged {
            assert_eq!(
                member.shape_type(),
                ShapeType::List,
                "case {shape}${TAG_LIST_PATH}: expected a list, got {:?}",
                member.shape_type()
            );
            assert!(
                max_length_of(member).is_some(),
                "case {shape}${TAG_LIST_PATH}: expected a list the model bounds above, got {:?}",
                length_of(member)
            );
        }
    }

    /// RULE: a request carrying more tags than the model's tag list admits is refused with
    /// CodeBuild's own fixed sentence, whichever operation it was sent to — and a violation of
    /// any OTHER rule at or around that member keeps the wording of the rule it broke.
    ///
    /// The rows differ along what the rule generalises over: how far past the maximum the
    /// request went, which operation's input the violation was found against (including none
    /// at all), and the neighbouring rules — one tag's key and value past their own maxima, a
    /// tag list a request left empty, and another member's over-long list.
    #[test]
    fn more_tags_than_the_model_admits_is_refused_in_codebuilds_own_words() {
        // (case, the violation as the walk found it, the input it was found against, the
        // sentence expected)
        let rows: [(&str, Violation, Option<&'static Schema>, Option<&str>); 8] = [
            (
                "one tag past the maximum on an update",
                length_violation(TAG_LIST_PATH, ViolationKind::MaxLength(50), Some("51 items")),
                Some(crate::ops::types::UPDATE_PROJECT_INPUT_SCHEMA),
                Some(TOO_MANY_TAGS_MESSAGE),
            ),
            (
                "far past the maximum on a create",
                length_violation(
                    TAG_LIST_PATH,
                    ViolationKind::MaxLength(50),
                    Some("400 items"),
                ),
                Some(crate::ops::types::CREATE_PROJECT_INPUT_SCHEMA),
                Some(TOO_MANY_TAGS_MESSAGE),
            ),
            (
                "the same on a fleet",
                length_violation(TAG_LIST_PATH, ViolationKind::MaxLength(50), Some("51 items")),
                Some(crate::ops::types::CREATE_FLEET_INPUT_SCHEMA),
                Some(TOO_MANY_TAGS_MESSAGE),
            ),
            (
                "the same on a report group",
                length_violation(TAG_LIST_PATH, ViolationKind::MaxLength(50), Some("51 items")),
                Some(crate::ops::types::CREATE_REPORT_GROUP_INPUT_SCHEMA),
                Some(TOO_MANY_TAGS_MESSAGE),
            ),
            (
                "the same outside any served operation",
                length_violation(TAG_LIST_PATH, ViolationKind::MaxLength(50), Some("51 items")),
                None,
                Some(TOO_MANY_TAGS_MESSAGE),
            ),
            (
                "one tag's key past its own maximum",
                length_violation(
                    "tags.1.member.key",
                    ViolationKind::MaxLength(127),
                    Some("a-key"),
                ),
                Some(crate::ops::types::UPDATE_PROJECT_INPUT_SCHEMA),
                None,
            ),
            (
                "a tag list the request left empty",
                length_violation(TAG_LIST_PATH, ViolationKind::MinLength(1), Some("0 items")),
                Some(crate::ops::types::UPDATE_PROJECT_INPUT_SCHEMA),
                None,
            ),
            (
                "another member's over-long list",
                length_violation("ids", ViolationKind::MaxLength(100), Some("101 items")),
                Some(crate::ops::types::BATCH_GET_BUILDS_INPUT_SCHEMA),
                Some(
                    "The maximum length of input resource list is 100 but input list with size \
                     101 is found.",
                ),
            ),
        ];

        for (case, violation, input, expected) in rows {
            let stated = codebuild_sentence(&violation, input);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: every member this service judges the value of itself is a member the MODEL
    /// declares on the input the entry keys it to — so an entry cannot claim a rule's sentence
    /// for a member no input of this service has — and the rule it is judged by refuses the
    /// empty string, which is the value the constraint walk brings here.
    #[test]
    fn every_service_judged_member_is_one_the_model_declares() {
        for (input_shape, path, rule) in SERVICE_JUDGED_MEMBERS {
            // The member the path names, with each collection step dropped: the model knows a
            // list's element as the list member, and a nested member as its own name.
            let member_name = path
                .split('.')
                .rfind(|segment| *segment != COLLECTION_STEP)
                .unwrap_or(path);
            let inputs: Vec<&'static Schema> = super::super::INPUT_SCHEMAS
                .iter()
                .copied()
                .filter(|input| input_shape.is_none_or(|shape| input.shape_id().shape_name() == shape))
                .collect();
            assert!(
                !inputs.is_empty(),
                "case {input_shape:?}/{path}: this service validates no such input"
            );
            // The member is declared somewhere in the closure of one of those inputs. A
            // top-level member is on the input itself; a nested one (a batch restriction's
            // compute types) is reached through the member that carries the structure, which
            // codegen emits without its target's own members — so the TOP segment is what can
            // be asserted here.
            let top = path.split('.').next().unwrap_or(path);
            assert!(
                inputs.iter().any(|input| input
                    .members()
                    .iter()
                    .any(|member| member.member_name() == Some(top))),
                "case {input_shape:?}/{path}: no input declares the member {top:?}"
            );
            assert!(
                rule("").is_some(),
                "case {input_shape:?}/{path}: the rule judging {member_name:?} must refuse the \
                 empty value, which is what the constraint walk brings here"
            );
        }
    }

    /// RULE: where the MODEL bounds only how LONG a value may be while the DOMAIN the value
    /// has to belong to is this service's own, the empty value the constraint walk brings is
    /// stated by that member's own rule — this service's sentence for the domain, which is
    /// wholly fixed text for the domains it words that way — rather than by the length
    /// envelope, so a caller is pointed at the domain rather than at a bound whose repair
    /// (padding the value) would not make the value valid.
    ///
    /// Driven over the WHOLE table rather than for one member, so a member added to it is
    /// covered without another edit here, and each element of a list is driven at the INDEX the
    /// walk reports it on. The envelope rows span the ways the sentence is NOT claimed: the
    /// restrictions arriving on the configuration one start call overrides (whose recorded
    /// refusal is the constraint report stated at the list), a list of identifiers of a kind no
    /// rule of this service judges, a member no entry keys at all, and a keyed member outside
    /// any served request — plus, for every member in the table, a value that is not empty.
    #[test]
    fn every_service_judged_members_empty_value_is_stated_by_its_own_rule() {
        let element = format!(".{COLLECTION_STEP}");
        for (input_shape, path, rule) in SERVICE_JUDGED_MEMBERS {
            let input = input_shape.map(|shape| {
                super::super::INPUT_SCHEMAS
                    .iter()
                    .copied()
                    .find(|input| input.shape_id().shape_name() == shape)
                    .unwrap_or_else(|| {
                        panic!("case {shape}/{path}: this service validates no such input")
                    })
            });
            // The walk reports an ELEMENT of a list at the index it sat on, which
            // `member_path_of` resolves back to the list's member; a scalar member is reported
            // at the member itself.
            let reported = match path.strip_suffix(element.as_str()) {
                Some(collection) => format!("{collection}.1.{COLLECTION_STEP}"),
                None => path.to_string(),
            };

            let violation = length_violation(&reported, ViolationKind::MinLength(1), Some(""));
            let stated = codebuild_sentence(&violation, input);
            assert_eq!(
                stated,
                rule(""),
                "case {input_shape:?}/{path}: expected the sentence of the rule judging that \
                 member, got {stated:?}"
            );
            assert!(
                stated.is_some(),
                "case {input_shape:?}/{path}: expected a sentence of this service's own rather \
                 than the constraint envelope, got {stated:?}"
            );

            // A value that is NOT empty is no violation of this rule: the walk brings only the
            // empty one here, and every other value the rule rejects is refused by the handler
            // that owns the member.
            let non_empty = length_violation(&reported, ViolationKind::MinLength(2), Some("x"));
            let stated = codebuild_sentence(&non_empty, input);
            assert_eq!(
                stated, None,
                "case {input_shape:?}/{path}: a value that is not empty keeps the envelope, got \
                 {stated:?}"
            );
        }

        // (case, the path the walk reported, the input being served)
        let envelope: [(&str, &str, Option<&'static Schema>); 4] = [
            (
                "the restrictions on the configuration one start call overrides",
                "buildBatchConfigOverride.restrictions.computeTypesAllowed.1.member",
                Some(crate::ops::types::START_BUILD_BATCH_INPUT_SCHEMA),
            ),
            (
                "a list of identifiers of a kind no rule of this service judges",
                "ids.1.member",
                Some(crate::ops::types::BATCH_GET_SANDBOXES_INPUT_SCHEMA),
            ),
            (
                "a member no entry of the table keys",
                "sourceVersion",
                Some(crate::ops::types::CREATE_PROJECT_INPUT_SCHEMA),
            ),
            (
                "a member keyed to an input, outside any served request",
                "ids.1.member",
                None,
            ),
        ];
        for (case, path, input) in envelope {
            let violation = length_violation(path, ViolationKind::MinLength(1), Some(""));
            let stated = codebuild_sentence(&violation, input);
            assert_eq!(
                stated, None,
                "case {case:?}: expected the constraint envelope, got {stated:?}"
            );
        }
    }

    /// RULE: the sort-key sentence names the member the value arrived on and quotes the value
    /// exactly as the request wrote it.
    ///
    /// The rows span the forms an unmodelled value takes: a modelled value in the wrong case,
    /// a token of the right shape, the empty string and one carrying a space.
    #[test]
    fn the_sort_key_sentence_names_the_member_and_quotes_the_value() {
        for submitted in ["name", "BOGUS", "", "NAME "] {
            let stated = invalid_sort_key_message(SORT_KEY_PATH, submitted);
            assert_eq!(
                stated,
                format!("Invalid sortBy type specified: {submitted}"),
                "case {submitted:?}: expected CodeBuild's sort-key sentence, got {stated:?}"
            );
        }
    }

    /// RULE applied to the whole model: every input member a page-size sentence can be stated
    /// for is a numeric member the MODEL bounds with a `@range` — so the sentence cannot be
    /// claimed for a member that carries something else, and an input the model gains a page
    /// size on is covered without another edit here.
    #[test]
    fn every_page_size_member_is_one_the_model_bounds() {
        let sized: Vec<(&str, &'static Schema)> = super::super::INPUT_SCHEMAS
            .iter()
            .filter_map(|input| {
                let member = input
                    .members()
                    .iter()
                    .copied()
                    .find(|member| member.member_name() == Some(PAGE_SIZE_PATH))?;
                Some((input.shape_id().shape_name(), member))
            })
            .collect();
        assert!(
            !sized.is_empty(),
            "expected this service's inputs to declare the member {PAGE_SIZE_PATH:?}"
        );
        for (shape, member) in sized {
            assert_eq!(
                member.shape_type(),
                ShapeType::Integer,
                "case {shape}${PAGE_SIZE_PATH}: expected an integer, got {:?}",
                member.shape_type()
            );
            assert!(
                range_of(member).is_some(),
                "case {shape}${PAGE_SIZE_PATH}: expected a member the model bounds with a range"
            );
        }
    }

    /// RULE: a page size outside the range the model pins on it is refused with CodeBuild's own
    /// sentence, which names the member and quotes the size the request asked for, on the reads
    /// whose page size its own validator judges — while every other paginated read reports the
    /// modelled bound through the shared envelope, and a bound broken at another member keeps
    /// the wording of the rule it broke.
    ///
    /// The rows differ along what the rule generalises over: which bound was left and by how
    /// much, which operation's input the violation was found against (including none at all),
    /// and a neighbouring numeric rule.
    #[test]
    fn a_page_size_is_refused_either_in_codebuilds_words_or_in_the_envelope() {
        // (case, the violation as the walk found it, the input it was found against, the
        // sentence expected)
        let rows: [(&str, Violation, Option<&'static Schema>, Option<&str>); 7] = [
            (
                "past the ceiling on a shared-resource listing",
                length_violation(
                    PAGE_SIZE_PATH,
                    ViolationKind::MaxValue("100".to_string()),
                    Some("101"),
                ),
                Some(crate::ops::types::LIST_SHARED_REPORT_GROUPS_INPUT_SCHEMA),
                Some("Invalid maxResults specified: 101"),
            ),
            (
                "below the floor on the other shared-resource listing",
                length_violation(
                    PAGE_SIZE_PATH,
                    ViolationKind::MinValue("1".to_string()),
                    Some("0"),
                ),
                Some(crate::ops::types::LIST_SHARED_PROJECTS_INPUT_SCHEMA),
                Some("Invalid maxResults specified: 0"),
            ),
            (
                "far past the ceiling on a shared-resource listing",
                length_violation(
                    PAGE_SIZE_PATH,
                    ViolationKind::MaxValue("100".to_string()),
                    Some("1000"),
                ),
                Some(crate::ops::types::LIST_SHARED_PROJECTS_INPUT_SCHEMA),
                Some("Invalid maxResults specified: 1000"),
            ),
            (
                "past the ceiling on a report-group listing",
                length_violation(
                    PAGE_SIZE_PATH,
                    ViolationKind::MaxValue("100".to_string()),
                    Some("101"),
                ),
                Some(crate::ops::types::LIST_REPORT_GROUPS_INPUT_SCHEMA),
                None,
            ),
            (
                "the read that reports one report's code coverage",
                length_violation(
                    PAGE_SIZE_PATH,
                    ViolationKind::MaxValue("100".to_string()),
                    Some("101"),
                ),
                Some(crate::ops::types::DESCRIBE_CODE_COVERAGES_INPUT_SCHEMA),
                None,
            ),
            (
                "far past the ceiling outside any served operation",
                length_violation(
                    PAGE_SIZE_PATH,
                    ViolationKind::MaxValue("100".to_string()),
                    Some("1000"),
                ),
                None,
                None,
            ),
            (
                "another numeric member's own window",
                length_violation(
                    "timeoutInMinutes",
                    ViolationKind::MaxValue("2160".to_string()),
                    Some("3000"),
                ),
                Some(crate::ops::types::CREATE_PROJECT_INPUT_SCHEMA),
                Some("Invalid timeout. Should be between 5 minutes and 36 hours"),
            ),
        ];

        for (case, violation, input, expected) in rows {
            let stated = codebuild_sentence(&violation, input);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE applied to the whole model: the reads whose refused page size this service words
    /// itself are exactly the ones that list the resources SHARED with the account — the
    /// inputs the model gives the shared-resource sort criterion to — and each of them really
    /// declares a page size, so neither an entry claiming the sentence for a read the model
    /// does not make a shared-resource listing nor a shared-resource listing left out of the
    /// table can pass.
    #[test]
    fn every_page_size_this_service_words_itself_is_a_shared_resource_listing() {
        /// The sort criterion the model declares for the listings of SHARED resources, and
        /// for nothing else (`smithy_query(query="operation",
        /// operation="ListSharedProjects,ListSharedReportGroups")`).
        const SHARED_RESOURCE_SORT_BY: &str = "SharedResourceSortByType";

        let shapes = model_shapes();
        let mut shared: BTreeSet<String> = BTreeSet::new();
        for (shape_id, shape) in &shapes {
            if shape["type"] != "structure" {
                continue;
            }
            let sorts_shared_resources = shape["members"]["sortBy"]["target"]
                .as_str()
                .is_some_and(|target| simple_name(target) == SHARED_RESOURCE_SORT_BY);
            if sorts_shared_resources {
                shared.insert(simple_name(shape_id).to_string());
            }
        }
        let stated: BTreeSet<String> = SERVICE_STATED_PAGE_SIZES
            .iter()
            .map(|(input_shape, _)| (*input_shape).to_string())
            .collect();
        assert_eq!(
            stated, shared,
            "the inputs whose page size this service words itself must be exactly the \
             shared-resource listings; stated {stated:?}, the model says {shared:?}"
        );
        for (input_shape, member) in SERVICE_STATED_PAGE_SIZES {
            assert_eq!(
                member, PAGE_SIZE_PATH,
                "case {input_shape}: a page-size entry keys the page-size member"
            );
            let declares = super::super::INPUT_SCHEMAS
                .iter()
                .filter(|input| input.shape_id().shape_name() == input_shape)
                .any(|input| {
                    input
                        .members()
                        .iter()
                        .any(|declared| declared.member_name() == Some(member))
                });
            assert!(
                declares,
                "case {input_shape}: this service validates no such input declaring {member:?}"
            );
        }
    }

    /// RULE: an input list longer than the model lets a request carry is refused with the
    /// maximum the model declares and the size the request sent, stated with the kind of list
    /// the operation's own validator names — the identifier the list holds where CodeBuild
    /// names it, and resource-generically everywhere else.
    ///
    /// The rows differ along what the rule generalises over: the operation the list arrived
    /// on (including two carrying the same member name over the same list shape), the member
    /// carrying it, the maximum the model declares and the number of entries sent.
    #[test]
    fn an_over_long_list_is_stated_with_the_kind_its_operation_names() {
        // (case, the member the walk reported, the input it was found against, how many
        // entries the request sent, the sentence expected)
        let rows: [(&str, &str, &'static Schema, usize, String); 5] = [
            (
                "the build ids a delete names",
                BUILD_ID_LIST_MEMBER,
                crate::ops::types::BATCH_DELETE_BUILDS_INPUT_SCHEMA,
                101,
                "The maximum length of input build ID list is 100 but input build ID list \
                 with size 101 is found."
                    .to_string(),
            ),
            (
                "far past the maximum on the same delete",
                BUILD_ID_LIST_MEMBER,
                crate::ops::types::BATCH_DELETE_BUILDS_INPUT_SCHEMA,
                150,
                "The maximum length of input build ID list is 100 but input build ID list \
                 with size 150 is found."
                    .to_string(),
            ),
            (
                "the same list on the READ of builds",
                BUILD_ID_LIST_MEMBER,
                crate::ops::types::BATCH_GET_BUILDS_INPUT_SCHEMA,
                101,
                "The maximum length of input resource list is 100 but input list with size \
                 101 is found."
                    .to_string(),
            ),
            (
                "the project names a read of projects carries",
                "names",
                crate::ops::types::BATCH_GET_PROJECTS_INPUT_SCHEMA,
                102,
                "The maximum length of input resource list is 100 but input list with size \
                 102 is found."
                    .to_string(),
            ),
            (
                "the report ARNs a read of reports carries",
                REPORT_ARN_LIST_MEMBER,
                crate::ops::types::BATCH_GET_REPORTS_INPUT_SCHEMA,
                101,
                "The maximum length of input resource list is 100 but input list with size \
                 101 is found."
                    .to_string(),
            ),
        ];

        for (case, member, input, size, expected) in rows {
            let violation = length_violation(
                member,
                ViolationKind::MaxLength(100),
                Some(&format!("{size}{ITEMS_SUFFIX}")),
            );
            let stated = codebuild_sentence(&violation, Some(input));
            assert_eq!(
                stated.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE applied to the whole model: every list whose over-long sentence names the kind of
    /// identifier it holds is a list the MODEL declares on the input the entry keys it to and
    /// BOUNDS above — so an entry cannot claim a sentence for a member no input of this
    /// service carries, or for a list a request cannot send too many entries on.
    #[test]
    fn every_over_long_list_sentence_is_keyed_to_a_list_the_model_bounds() {
        let shapes = model_shapes();
        for (input_shape, member, kind) in NAMED_OVER_LONG_LISTS {
            assert!(
                !kind.is_empty(),
                "case {input_shape}${member}: the entry must name the kind of list"
            );
            assert!(
                IDENTIFIER_LIST_PATHS.contains(&member),
                "case {input_shape}${member}: the member must carry a list of identifiers"
            );
            let mut found: Option<&serde_json::Value> = None;
            for (shape_id, shape) in &shapes {
                if shape["type"] == "structure" && simple_name(shape_id) == input_shape {
                    found = Some(shape);
                }
            }
            let input = found
                .unwrap_or_else(|| panic!("case {input_shape}: the model declares no such shape"));
            let list = input["members"][member]["target"]
                .as_str()
                .and_then(|target| shapes.get(target))
                .unwrap_or_else(|| {
                    panic!("case {input_shape}${member}: the model declares no such member")
                });
            assert_eq!(
                list["type"], "list",
                "case {input_shape}${member}: expected a list, got {:?}",
                list["type"]
            );
            assert!(
                list["traits"]["smithy.api#length"]["max"].is_number(),
                "case {input_shape}${member}: expected a list the model bounds above, got {:?}",
                list["traits"]
            );
        }
    }

    /// RULE: every member a timeout sentence is keyed to is a numeric member the MODEL
    /// bounds with a `@range` on an input this service validates, and the window the
    /// sentence states is that member's own — so no sentence can be claimed for a member
    /// that carries no window, and no bound is spelled here.
    #[test]
    fn every_stated_timeout_member_is_one_the_model_bounds() {
        for (member_name, wait) in TIMEOUT_MEMBERS {
            let member = super::super::INPUT_SCHEMAS
                .iter()
                .copied()
                .flat_map(|input| input.members().iter().copied())
                .find(|member| member.member_name() == Some(member_name))
                .unwrap_or_else(|| {
                    panic!("case {member_name}: no input of this service declares such a member")
                });
            assert_eq!(
                member.shape_type(),
                ShapeType::Integer,
                "case {member_name}: expected a whole number of minutes, got {:?}",
                member.shape_type()
            );
            let window = range_of(member).unwrap_or_else(|| {
                panic!("case {member_name}: the model puts no @range on this member")
            });
            let path = aws_smithy_schema_server::constraints::path::member(member_name);
            assert_eq!(
                timeout_windows().get(&path),
                Some(&(wait, window)),
                "case {member_name}: expected the wait {wait:?} with the model's own window \
                 {window:?}, got {:?}",
                timeout_windows().get(&path)
            );
        }
    }

    /// RULE: the sentence that refuses a wait outside its window names the WAIT and states
    /// each bound in whole hours exactly when that bound is a whole number of them,
    /// interpolating nothing of the request.
    ///
    /// The rows span both waits this service times out at the windows the model gives them,
    /// plus a window whose bounds are not whole hours — the unit is decided by the bound,
    /// not by the wait.
    #[test]
    fn the_window_sentence_names_the_wait_and_states_each_bound_in_its_unit() {
        let windows: [(&str, Option<f64>, Option<f64>, &str); 4] = [
            (
                BUILD_WAIT,
                Some(5.0),
                Some(2160.0),
                "Invalid timeout. Should be between 5 minutes and 36 hours",
            ),
            (
                QUEUED_WAIT,
                Some(5.0),
                Some(480.0),
                "Invalid queued timeout. Should be between 5 minutes and 8 hours",
            ),
            (
                QUEUED_WAIT,
                Some(60.0),
                Some(90.0),
                "Invalid queued timeout. Should be between 1 hours and 90 minutes",
            ),
            (
                BUILD_WAIT,
                None,
                None,
                "Invalid timeout. Should be between 0 minutes and 0 minutes",
            ),
        ];

        for (wait, min, max, expected) in windows {
            let stated = stated_window(wait, &RangeTrait::new(min, max));
            assert_eq!(
                stated, expected,
                "case {wait:?} over {min:?}..{max:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// One enumerated violation at `path` over `declared`, as the constraint walk reports one.
    fn enum_violation(path: &str, submitted: &str, declared: &[&str]) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(
                declared.iter().map(|value| (*value).to_string()).collect(),
            ),
            value: Some(submitted.to_string()),
            sensitive: false,
        }
    }

    /// The input shape of the operation `operation` names, which is what a sentence keyed to
    /// an input is chosen by.
    fn input_of(operation: &str) -> Option<&'static Schema> {
        super::super::input_schema(operation)
    }

    /// RULE: which sentence an enumerated member's refusal gets is decided by the enumerated
    /// TYPE the member carries — the states a build reaches, the namespace an artifact writes
    /// under, the direction a request is sorted in — and, for the criterion a listing is
    /// sorted BY and the direction a request is sorted IN, by the input as well, since two
    /// inputs carry the same value set under the same member name and are refused differently.
    ///
    /// The rows span every enumerated type this service words a refusal of itself, the two
    /// report-side types it does not (a report run's state, carried under the same `filter`
    /// member as a build's, and the kind of a report group), both listings whose criterion is
    /// the same value set, and both sides of the sort DIRECTION — a listing, whose direction
    /// CodeBuild's own validator refuses, and the code-coverage read, whose direction is
    /// refused at the front door with the envelope.
    #[test]
    fn an_enumerated_refusal_is_keyed_to_the_type_and_to_the_input() {
        let rows: [(&str, Violation, Option<&str>, Option<&'static str>); 10] = [
            (
                "a batch-build listing filtering on a state no build reaches",
                enum_violation(
                    FILTER_STATUS_PATH,
                    "COMPLETED",
                    crate::ops::types::STATUS_TYPE_VALUES,
                ),
                Some("ListBuildBatches"),
                Some("Invalid build batch filter status type: COMPLETED"),
            ),
            (
                "the same filter on the per-project listing",
                enum_violation(
                    FILTER_STATUS_PATH,
                    "in_progress",
                    crate::ops::types::STATUS_TYPE_VALUES,
                ),
                Some("ListBuildBatchesForProject"),
                Some("Invalid build batch filter status type: in_progress"),
            ),
            (
                "a report listing filtering on a state no report run reaches",
                enum_violation(
                    FILTER_STATUS_PATH,
                    "BOGUS",
                    crate::ops::types::REPORT_STATUS_TYPE_VALUES,
                ),
                Some("ListReportsForReportGroup"),
                None,
            ),
            (
                "an artifact namespace outside its enum, overridden by a build",
                enum_violation(
                    "artifactsOverride.namespaceType",
                    "BUILD",
                    crate::ops::types::ARTIFACT_NAMESPACE_VALUES,
                ),
                Some("StartBuild"),
                Some("Invalid type provided: Artifact namespace type"),
            ),
            (
                "the same namespace on the destination a project is created with",
                enum_violation(
                    "artifacts.namespaceType",
                    "none",
                    crate::ops::types::ARTIFACT_NAMESPACE_VALUES,
                ),
                Some("CreateProject"),
                Some("Invalid type provided: Artifact namespace type"),
            ),
            (
                "a project listing's criterion",
                enum_violation(
                    SORT_KEY_PATH,
                    "name",
                    crate::ops::types::PROJECT_SORT_BY_TYPE_VALUES,
                ),
                Some("ListProjects"),
                Some("Invalid sortBy type specified: name"),
            ),
            (
                "a report-group listing's criterion, the same three values",
                enum_violation(
                    SORT_KEY_PATH,
                    "MODIFIED_TIME",
                    crate::ops::types::REPORT_GROUP_SORT_BY_TYPE_VALUES,
                ),
                Some("ListReportGroups"),
                None,
            ),
            (
                "the kind a report group is created with",
                enum_violation("type", "SBOM_REPORT", crate::ops::types::REPORT_TYPE_VALUES),
                Some("CreateReportGroup"),
                None,
            ),
            (
                "the direction a per-project build listing is sorted in",
                enum_violation(
                    SORT_ORDER_PATH,
                    "UPWARD",
                    crate::ops::types::SORT_ORDER_TYPE_VALUES,
                ),
                Some("ListBuildsForProject"),
                Some(INVALID_SORT_ORDER_MESSAGE),
            ),
            (
                "the direction a code-coverage read is sorted in, the same two values",
                enum_violation(
                    SORT_ORDER_PATH,
                    "UPWARD",
                    crate::ops::types::SORT_ORDER_TYPE_VALUES,
                ),
                Some("DescribeCodeCoverages"),
                None,
            ),
        ];

        for (case, violation, operation, expected) in rows {
            let input = operation.and_then(input_of);
            assert!(
                operation.is_none() || input.is_some(),
                "case {case:?}: this service validates no input for {operation:?}"
            );
            let stated = codebuild_sentence(&violation, input);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a listing whose refused criterion keeps the shared envelope is a listing the
    /// MODEL gives a `sortBy` member — so an entry cannot silence the sentence for an input
    /// that carries no criterion at all.
    #[test]
    fn every_enveloped_sort_key_is_a_criterion_the_model_declares() {
        for (shape, member_name) in ENVELOPED_SORT_KEYS {
            let input = super::super::INPUT_SCHEMAS
                .iter()
                .copied()
                .find(|input| input.shape_id().shape_name() == shape)
                .unwrap_or_else(|| panic!("case {shape}: this service validates no such input"));
            let member = input
                .members()
                .iter()
                .copied()
                .find(|member| member.member_name() == Some(member_name))
                .unwrap_or_else(|| {
                    panic!("case {shape}${member_name}: the input declares no such member")
                });
            let declared = member
                .traits()
                .and_then(|traits| traits.get(&EnumTrait::TRAIT_ID))
                .and_then(|carried| carried.as_any().downcast_ref::<EnumTrait>())
                .unwrap_or_else(|| {
                    panic!("case {shape}${member_name}: the model declares no value set here")
                });
            assert!(
                !declared.values.is_empty(),
                "case {shape}${member_name}: expected an enumerated member, got an empty set"
            );
            assert!(
                !states_sort_key(Some(input)),
                "case {shape}${member_name}: expected the shared envelope for this listing"
            );
        }
    }

    /// The member of `input` that carries the direction a request is sorted in, when the model
    /// gives that input one typed as the directions enum — the seam every input modelling a
    /// sort direction is found through, so nothing below lists operations by hand.
    fn sort_order_member(input: &'static Schema) -> Option<&'static Schema> {
        let member = input
            .members()
            .iter()
            .copied()
            .find(|member| member.member_name() == Some(SORT_ORDER_PATH))?;
        let declared = member
            .traits()
            .and_then(|traits| traits.get(&EnumTrait::TRAIT_ID))
            .and_then(|carried| carried.as_any().downcast_ref::<EnumTrait>())?;
        let values: Vec<&str> = declared.values.iter().map(|value| &**value).collect();
        let modelled = crate::ops::types::SORT_ORDER_TYPE_VALUES;
        (values.len() == modelled.len() && values.iter().all(|value| modelled.contains(value)))
            .then_some(member)
    }

    /// RULE: a request whose refused sort direction keeps the shared envelope is one the MODEL
    /// gives a `sortOrder` member targeting the directions enum — so an entry cannot silence
    /// CodeBuild's own sentence for an input that carries no direction at all — and the
    /// envelope is the whole sentence it is then refused with: the position the value arrived
    /// at, the value exactly as the request wrote it, and the directions the type admits.
    /// Every OTHER input of this service that models a direction keeps the fixed sentence.
    ///
    /// The carriers are read off the input schemas rather than listed here, so an operation the
    /// model gains is covered; the rejected values span a token of the right shape, a modelled
    /// value in the wrong case, the empty string and one carrying a trailing space.
    #[test]
    fn a_sort_direction_is_refused_either_in_codebuilds_words_or_in_the_envelope() {
        let carriers: Vec<&'static Schema> = super::super::INPUT_SCHEMAS
            .iter()
            .copied()
            .filter(|input| sort_order_member(input).is_some())
            .collect();
        assert!(
            carriers.len() > 1,
            "expected several inputs modelling a sort direction, got {}",
            carriers.len()
        );
        // Each row of `ENVELOPED_SORT_ORDERS` is one of those carriers: an entry for an input
        // that models no direction would silence nothing.
        for (shape, member_name) in ENVELOPED_SORT_ORDERS {
            assert!(
                carriers
                    .iter()
                    .any(|input| input.shape_id().shape_name() == shape),
                "case {shape}${member_name}: expected an input modelling a sort direction"
            );
        }

        for input in carriers {
            let shape = input.shape_id().shape_name();
            let enveloped = !states_sort_order(SORT_ORDER_PATH, Some(input));
            for submitted in ["UPWARD", "ascending", "", "ASCENDING "] {
                let violation = enum_violation(
                    SORT_ORDER_PATH,
                    submitted,
                    crate::ops::types::SORT_ORDER_TYPE_VALUES,
                );
                let stated = message_quoting(&[(violation, None)], Some(input));
                // The bracketed set is the two directions the model declares, in the order
                // this service states a value set in ([`stated_value_set`]): both hash to one
                // bucket of the front door's table, which is read from the head each value was
                // pushed onto, so the later-declared one is stated first.
                let expected = if enveloped {
                    format!(
                        "1 validation error detected: Value '{submitted}' at 'sortOrder' failed \
                         to satisfy constraint: Member must satisfy enum value set: \
                         [DESCENDING, ASCENDING]"
                    )
                } else {
                    INVALID_SORT_ORDER_MESSAGE.to_string()
                };
                assert_eq!(
                    stated, expected,
                    "case {shape} with sortOrder {submitted:?}: expected {expected:?}, got \
                     {stated:?}"
                );
            }
        }
    }
}
