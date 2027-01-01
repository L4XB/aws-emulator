// SPDX-License-Identifier: CC0-1.0

//! What a definition is VALIDATED against: every problem one carries, where it is,
//! and whether it prevents a state machine from being created with it.
//!
//! One concern, split out of [`super`] so that what the interpreter RUNS is read
//! apart from what the service ACCEPTS. A definition this emulator cannot run is
//! still valid Amazon States Language, so this says nothing about the walk: it
//! reports the language's own structural rules, which `CreateStateMachine`,
//! `UpdateStateMachine` and `ValidateStateMachineDefinition` read through
//! [`validate`], [`validate_single_state`] and [`diagnose`].
//!
//! Every budget here is spent against a CALLER-SIZED document (the modelled
//! `Definition` is 1 MiB): the diagnostics one walk collects, the characters one
//! location carries and the states the variable-scope analysis visits each carry
//! their own ceiling, so the work of one request is never the product of the state
//! count and the nesting.

use super::*;

/// What a run reaching one state can count on having been ASSIGNED, which the
/// undefined-variable diagnostics below are read off.
mod scopes;
pub(crate) use scopes::*;

/// What the EXPRESSIONS a state writes are judged against, per query language.
mod expressions;
pub(crate) use expressions::*;

/// Which service integrations the RUN-A-JOB pattern is published for, which is what a
/// `Task` state's `Resource` asking for it is judged against.
mod published_jobs;
use published_jobs::names_an_unpublished_job;

/// What a `Map` state's `Label` — the name its Map Runs are identified by — is judged
/// against.
mod labels;
pub use labels::*;

/// The diagnostic code `INVALID_JSON_DESCRIPTION`: "JSON syntax problem found".
///
/// The codes below are the ones this emulator's validation can reach, out of
/// the error-code list the model documents on
/// `ValidateStateMachineDefinitionDiagnostic`
/// (`smithy_query(query="doc",shape="ValidateStateMachineDefinitionDiagnostic")`).
/// That same documentation is why the code is the stable part of an
/// `InvalidDefinition` message and the detail after it is not: "might add new
/// diagnostics in the future, adjust diagnostic codes, or change the message
/// wording. […] Do not rely on the exact order, count, or wording of diagnostic
/// messages."
pub const INVALID_JSON_DESCRIPTION: &str = "INVALID_JSON_DESCRIPTION";

/// `SCHEMA_VALIDATION_FAILED`: "Schema validation reported errors" — the definition
/// is JSON, but not the shape the Amazon States Language declares.
pub const SCHEMA_VALIDATION_FAILED: &str = "SCHEMA_VALIDATION_FAILED";

/// `UNSUPPORTED_JSONATA_EXPRESSION`: the definition is the shape the language
/// declares, but one of its JSONata expressions is not one the service accepts —
/// a reserved term read where the language does not bind it, which is a problem with
/// the EXPRESSION rather than with the shape of the document around it. The model's
/// own list of codes is not closed ("might add new diagnostics in the future"), so a
/// code it does not list is still a code the service reports.
pub const UNSUPPORTED_JSONATA_EXPRESSION: &str = "UNSUPPORTED_JSONATA_EXPRESSION";

/// `INVALID_JSONATA_EXPRESSION`: a field of a JSONata state carries text the language
/// cannot PARSE at all, so no run of the definition could ever evaluate it. It is told
/// from [`UNSUPPORTED_JSONATA_EXPRESSION`], which is an expression the language parses
/// and this service does not accept there. The model's list of codes is not closed, so
/// a code it does not list is still a code the service reports.
pub const INVALID_JSONATA_EXPRESSION: &str = "INVALID_JSONATA_EXPRESSION";

/// `MISSING_TRANSITION_TARGET`: "The value of \"Next\" field doesn't match a known
/// state name" — reported for every transition target that names no declared state,
/// `StartAt`'s included.
pub const MISSING_TRANSITION_TARGET: &str = "MISSING_TRANSITION_TARGET";

/// `INVALID_STATE_NAME`: "The state name does not follow the naming convention".
pub const INVALID_STATE_NAME: &str = "INVALID_STATE_NAME";

/// `DUPLICATE_STATE_NAME`: "The same state name appears more than once" — the Amazon
/// States Language requires a state name to be unique "within the scope of the whole
/// state machine", so a name a SECOND state machine of the definition declares names two
/// states of one workflow and nothing says which of them a transition to that name, or an
/// event recorded under it, is about.
pub const DUPLICATE_STATE_NAME: &str = "DUPLICATE_STATE_NAME";

/// What a diagnostic says about a state name the definition declares more than once: the
/// name, as the definition declares it.
///
/// The name is the only variable part of it; WHICH of the declarations is reported is what
/// `location` says — the second and every one after it, since the first declaration of a
/// name is the one that is not a duplicate of anything. It is quoted as the definition
/// DECLARES it, like every other sentence about a state's own name
/// ([`state_name_too_long_message`]).
pub fn duplicate_state_name_message(name: &str) -> String {
    format!("Duplicate State name: {name}")
}

/// `MISSING_END_STATE`: "The workflow does not have a terminal state" — no state the
/// state machine DECLARES ends an execution, so nothing it can run ever stops.
pub const MISSING_END_STATE: &str = "MISSING_END_STATE";

/// `MISSING_DESCRIPTION`: "Received a null or empty workflow input" — the request
/// carried no document to validate at all.
pub const MISSING_DESCRIPTION: &str = "MISSING_DESCRIPTION";

/// `TOO_DEEPLY_NESTED`: "The states are too deeply nested".
pub const TOO_DEEPLY_NESTED: &str = "TOO_DEEPLY_NESTED";

/// `NO_DOLLAR`: "No `.$` on a field that appears to be a JSONPath or Intrinsic
/// Function" — a WARNING, because the field is rendered as the literal it is
/// rather than refused.
pub const NO_DOLLAR: &str = "NO_DOLLAR";

/// `NO_PATH`: "Field value looks like a path, but field name does not end with
/// 'Path'" — a WARNING, for the same reason.
pub const NO_PATH: &str = "NO_PATH";

/// `PASS_RESULT_IS_STATIC`: "Attempt to use a path in the result of a pass state"
/// — a WARNING: a `Pass` state's `Result` is its literal result.
pub const PASS_RESULT_IS_STATIC: &str = "PASS_RESULT_IS_STATIC";

/// `POSSIBLY_UNDEFINED_VARIABLE`: a JSONata expression reads a variable that some run
/// of the definition can reach that expression without having assigned — a WARNING,
/// because the expression EVALUATES to nothing rather than preventing the definition
/// from being created. It is told from [`UNDEFINED_VARIABLE`], which is the same read
/// at a field the language RESOLVES a path at. The model's list of codes is not closed
/// ("might add new diagnostics in the future"), so a code it does not list is still a
/// code the service reports.
pub const POSSIBLY_UNDEFINED_VARIABLE: &str = "POSSIBLY_UNDEFINED_VARIABLE";

/// `UNDEFINED_VARIABLE`: a field the language RESOLVES a path at names a variable the
/// scope reaching that field may not hold — an ERROR, because the reference is resolved
/// rather than evaluated, so there is nothing for the language to resolve it against.
/// The model's list of codes is not closed, so a code it does not list is still a code
/// the service reports.
pub const UNDEFINED_VARIABLE: &str = "UNDEFINED_VARIABLE";

/// `VARIABLE_COUNT_LIMIT_EXCEEDED`: one block of assignments declares more variables
/// than a state may assign ([`MAX_ASSIGNED_VARIABLES`]) — the code this service answers
/// for that quota, and one the model's own list does not carry, which is no bar: the
/// list is not closed ("might add new diagnostics in the future").
pub const VARIABLE_COUNT_LIMIT_EXCEEDED: &str = "VARIABLE_COUNT_LIMIT_EXCEEDED";

/// The most variables ONE block of assignments may declare.
///
/// The service's own bound on the variables a state assigns, told apart from the three
/// quotas on their SIZE ([`super::variable_quotas`]): a block of 51 is answered the
/// [`VARIABLE_COUNT_LIMIT_EXCEEDED`] diagnostic, so the bound a block may sit exactly on
/// is 50. Like every other quota here it is a boundary, so a block of exactly this many
/// is admitted and one past it is reported.
///
/// It is held per BLOCK rather than per state because exactly one of a state's blocks
/// runs on any path through it — its own `Assign` where its work completed, a catcher's
/// where that catcher took over, the matching `Choice` rule's — so a block IS what one
/// state assigns on one path.
pub const MAX_ASSIGNED_VARIABLES: usize = 50;

/// What a diagnostic says about a block of assignments past [`MAX_ASSIGNED_VARIABLES`]:
/// the STATE whose block broke the bound, how many variables that block assigned, and
/// the bound itself.
///
/// The two values are read off the submitted definition — the name the state is declared
/// under (clipped by [`echoed`], a caller value quoted inside a sentence) and the number
/// of names the block declares — so a definition of several states tells the caller which
/// one overran and by how much, rather than only restating the quota.
pub fn variable_count_limit_message(state: &str, assigned: usize) -> String {
    format!(
        "State '{}' assigned {assigned} variables. A state can assign a maximum of \
         {MAX_ASSIGNED_VARIABLES} variables.",
        echoed(state)
    )
}

/// `DUPLICATE_VARIABLE_NAME`: a state machine nested in a state assigns a variable the
/// scope around it assigns too, so one name stands for two variables
/// ([`diagnose_assignments`]). Reported under this service's own code for it, beside the
/// two the model's list carries for a name used twice (`DUPLICATE_STATE_NAME`,
/// `DUPLICATE_LABEL_NAME`).
pub const DUPLICATE_VARIABLE_NAME: &str = "DUPLICATE_VARIABLE_NAME";

/// What a diagnostic says about such a name: the name, quoted, and the scope that holds
/// the other variable of it.
///
/// The name is the caller's own, so it is clipped by [`echoed`]; WHICH block assigned it
/// a second time, and under which key, is what the diagnostic's own location names — the
/// pointer runs down to the KEY rather than stopping at the block, so a block of several
/// assignments says which one of them collided.
pub fn duplicate_variable_name_message(name: &str) -> String {
    format!(
        "The variable name '{}' was already defined in a parent scope.",
        echoed(name)
    )
}

/// `RESERVED_VARIABLE_NAME`: a state assigns a variable under a name the language
/// RESERVES ([`super::is_reserved_variable_name`]), which the service binds itself: the
/// name is well formed and already taken, so an assignment to it names no variable of
/// the definition. Reported under this service's own code for it, beside the one a name
/// a parent scope already assigned is reported under ([`DUPLICATE_VARIABLE_NAME`]); the
/// model's list of codes is not closed ("might add new diagnostics in the future"), so a
/// code it does not list is still a code the service reports.
pub const RESERVED_VARIABLE_NAME: &str = "RESERVED_VARIABLE_NAME";

/// What a diagnostic says about such a name: that it cannot be assigned to, and the
/// reserved term it names, spelled as the language READS that term
/// ([`super::read_as_a_term`]).
///
/// RECORDED text. The term is the one the definition named, so a definition assigning a
/// reserved term the service adds later is reported in the same sentence; it is clipped
/// by [`echoed`] like every other value a sentence here quotes.
pub fn reserved_variable_name_message(name: &str) -> String {
    format!(
        "Cannot assign to reserved variable '{}'.",
        echoed(&super::read_as_a_term(name))
    )
}

/// `INVALID_RESOURCE`: "The value of a Task-state resource field is invalid" — a
/// `Task` state's `Resource` names its work in none of the forms the Amazon States
/// Language defines for one ([`crate::state::integration::names_a_task`]) — one of the
/// codes the model's own list documents, and one no diagnosis here reports: such a
/// `Resource` is RECORDED as a defect of the language's SCHEMA
/// ([`SCHEMA_VALIDATION_FAILED`], [`NOT_A_RESOURCE_ARN_MESSAGE`]), which is what the
/// service answers for it.
pub const INVALID_RESOURCE: &str = "INVALID_RESOURCE";

/// The most diagnostics `ValidateStateMachineDefinition` reports in one call, which
/// is also what it reports when the request asks for none in particular
/// (`maxResults`: "The maximum number of diagnostics that are returned per call.
/// The default and maximum value is 100. Setting the value to 0 will also use the
/// default of 100.").
pub const DEFAULT_MAX_DIAGNOSTICS: usize = 100;

/// How many diagnostics of ONE severity a walk collects.
///
/// A definition is caller-sized (the modelled `Definition` is 1 MiB), so the list
/// this walk builds carries its own ceiling like every other walk here. It is one
/// past [`DEFAULT_MAX_DIAGNOSTICS`], which is `maxResults`' modelled maximum: no
/// request can ask for more than that, so one more than the maximum is all it takes
/// to report `truncated`.
///
/// The budget is per SEVERITY, and the walk stops only once the ERROR budget is
/// spent: a definition's warnings can therefore never crowd out an error, which is
/// what [`validate`] — and so what `CreateStateMachine` refuses — reads.
pub const MAX_DIAGNOSTICS: usize = DEFAULT_MAX_DIAGNOSTICS + 1;

/// How many of a definition's JSONata expressions ONE walk PARSES.
///
/// A definition is caller-sized and every field of a JSONata state may carry an
/// expression, and each parse is recursive descent over a caller's text on a stack
/// sized for it, so the work one request can ask for is fixed here rather than by the
/// number of such fields the document declares. It is [`MAX_DIAGNOSTICS`], the most
/// problems of one severity a walk reports at all: a walk that has spent it could
/// report no further parse failure anyway.
pub const MAX_PARSED_EXPRESSIONS: usize = MAX_DIAGNOSTICS;

/// The most characters of a caller's own value one diagnostic echoes.
///
/// A definition is caller-sized and its member names, state names and string values
/// are caller-chosen, so a message that echoed one whole would let one request be
/// amplified into a much larger response. The cap is the longest a state name may
/// be ([`MAX_STATE_NAME_CHARS`]), so a value inside the language's own bounds is
/// quoted in full and only one past them is clipped.
pub const MAX_ECHOED_CHARS: usize = MAX_STATE_NAME_CHARS;
/// The most characters one diagnostic's `location` carries where that location is a
/// PATH into the definition, and the most any path the walk builds carries: the path
/// to a state nests a caller-chosen name per level, so it is clipped AS IT IS BUILT
/// ([`nested_at`]) rather than only where it is reported.
///
/// ONE diagnostic is located somewhere else: a definition that is not JSON at all has
/// no path into it, so it is located at the position the parse ended at
/// ([`crate::state::json_parse_definition_location`]), whose own quoting of the
/// document is what bounds it.
pub const MAX_LOCATION_CHARS: usize = 256;

/// `value` as a diagnostic echoes it: itself when it is short, and its first
/// [`MAX_ECHOED_CHARS`] characters followed by an ellipsis when it is not.
///
/// Public so the one clipping of a quoted caller value serves every cause this
/// crate words, including the ones [`super::super::integration`] builds for a `Task`
/// state's `Resource`.
pub fn echoed(value: &str) -> String {
    clipped(value, MAX_ECHOED_CHARS)
}

/// `arn` as a diagnostic echoes a value that names a RESOURCE: within the characters
/// the ARN of a resource carries ([`crate::state::MAX_ARN_BYTES`], the modelled `Arn`
/// shape's own `len 1..256`), rather than the shorter bound a NAME is echoed through.
///
/// The one thing such a cause carries is WHICH resource is meant, so an ARN inside the
/// bound the model states for one is named in full and only a value longer than any ARN
/// can be is clipped — which bounds the amplification [`echoed`] bounds just the same.
pub fn echoed_arn(arn: &str) -> String {
    clipped(arn, super::super::MAX_ARN_BYTES)
}

/// `value` clipped to `cap` characters, with an ellipsis marking what was dropped.
///
/// The ellipsis is one of the `cap`, so the result never carries more characters
/// than the cap allows.
///
/// Not [`super::clip_cause`], which is the other truncation this module does and a
/// different one: that cuts a `cause` to the BYTES the modelled `SensitiveCause`
/// carries and must leave the text it keeps exactly as the run produced it, since
/// it is a reported value rather than a quotation of one.
pub fn clipped(value: &str, cap: usize) -> String {
    if value.chars().count() <= cap {
        return value.to_string();
    }
    let kept: String = value.chars().take(cap.saturating_sub(1)).collect();
    format!("{kept}\u{2026}")
}

/// One problem found in a definition: what it is, where it is, and whether it
/// prevents creating or updating a state machine with that definition.
///
/// `severity` is [`crate::state::SEVERITY_ERROR`] or
/// [`crate::state::SEVERITY_WARNING`], `code` one of the codes above, and
/// `location` the `/States/<StateName>/<FieldName>` form the `location` member of
/// `ValidateStateMachineDefinitionDiagnostic` documents, for a diagnostic a field
/// or a state owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: &'static str,
    pub code: &'static str,
    pub message: String,
    pub location: Option<String>,
}

/// The place an `InvalidDefinition` subject states for a diagnostic that sits at no
/// position in the definition ([`Diagnostic::stated`]).
///
/// RECORDED text: the refusal states the place of every subject, and for a diagnostic
/// about the definition as a whole that place is the bare word `null`.
const NO_LOCATION_STATED: &str = "null";

/// Whether the diagnostic reported under `code` was found by reading the state machine's
/// transition GRAPH rather than one node of the document.
///
/// A definition is read in two passes: what each NODE of it declares — the members an
/// object carries, their values and the fields its type admits, reported as a defect of
/// the language's SCHEMA — and then what the states a machine declares FORM, which is the
/// graph its transitions make. The two codes read off that graph are
/// [`MISSING_TRANSITION_TARGET`] (a transition naming no declared state, and a state no
/// transition names) and [`MISSING_END_STATE`] (a workflow nothing can stop); every other
/// code states a rule of one node, so it belongs to the pass before them
/// ([`Diagnosis::report_each_pass_in_turn`]).
fn read_off_the_graph(code: &str) -> bool {
    matches!(code, MISSING_TRANSITION_TARGET | MISSING_END_STATE)
}

impl Diagnostic {
    /// Whether this diagnostic prevents a create or an update: "A value of `ERROR`
    /// means that you cannot create or update a state machine with this
    /// definition."
    pub fn is_error(&self) -> bool {
        self.severity == crate::state::SEVERITY_ERROR
    }

    /// This diagnostic as the SUBJECT of an `InvalidDefinition` message: the code
    /// that classifies it, the detail describing it, and where it was found.
    ///
    /// The place is joined to the detail by the bare word ` at ` and nothing else, so
    /// the subject reads as one sentence and a client that parses the location out of
    /// a refusal finds it unwrapped.
    ///
    /// EVERY subject states a place, including a diagnostic about the definition AS A
    /// WHOLE — a workflow that declares no terminal state is the recorded one — which
    /// sits at no position in the document: that place is stated as
    /// [`NO_LOCATION_STATED`], the way the refusal RECORDS it, so a client parsing the
    /// location out of a subject finds the same field in every one of them. The
    /// `location` MEMBER of a `ValidateStateMachineDefinition` diagnostic is a
    /// different report of the same fact and stays absent there.
    pub(super) fn stated(&self) -> String {
        let location = self.location.as_deref().unwrap_or(NO_LOCATION_STATED);
        format!("{}: {} at {location}", self.code, self.message)
    }
}

/// One diagnostic of the given severity.
pub fn diagnostic(
    severity: &'static str,
    code: &'static str,
    location: Option<String>,
    message: impl ::std::fmt::Display,
) -> Diagnostic {
    Diagnostic {
        severity,
        code,
        message: message.to_string(),
        location,
    }
}

/// One ERROR diagnostic: a definition carrying it cannot be created or updated.
pub fn error(code: &'static str, location: Option<String>, message: impl ::std::fmt::Display) -> Diagnostic {
    diagnostic(crate::state::SEVERITY_ERROR, code, location, message)
}

/// One WARNING diagnostic: a definition carrying it is still created.
pub fn warning(code: &'static str, location: Option<String>, message: impl ::std::fmt::Display) -> Diagnostic {
    diagnostic(crate::state::SEVERITY_WARNING, code, location, message)
}

/// Where one diagnostic was found: the enclosing machine's own location followed
/// by `member`, or `None` for the definition as a whole ([`Diagnostic::stated`] is
/// what a refusal states an absent one as).
///
/// `prefix` is itself bounded (every caller builds one through [`nested_at`]), so
/// the only caller-sized part of a location is the one member named here.
pub fn at(prefix: &str, member: &str) -> Option<String> {
    let location = format!("{prefix}{member}");
    (!location.is_empty()).then(|| clipped(&location, MAX_LOCATION_CHARS))
}

/// The location to hand to something nested inside `prefix`: `prefix` followed by
/// `member`, clipped AS IT IS BUILT.
///
/// The path to a state nests one caller-chosen name per level and is then built
/// once per state, so a path that grew with the definition would make the work of
/// one request the PRODUCT of the state count and the nesting; clipping here is
/// what keeps every path handed down O([`MAX_LOCATION_CHARS`]).
pub fn nested_at(prefix: &str, member: impl ::std::fmt::Display) -> String {
    clipped(&format!("{prefix}{member}"), MAX_LOCATION_CHARS)
}

/// The location of the element at `index` of the array `array` locates: the array's
/// own location with the index BRACKETED onto it.
///
/// RECORDED form, and the ONE place an index is written into a location, so every
/// diagnostic about an element of a `Retry`, `Catch`, `Choices`, `Branches` or
/// `ErrorEquals` array addresses it the same way. The index belongs to the FIELD that
/// holds the array rather than being a segment of its own, so a client reading the
/// location to point at the offending element of the document it submitted resolves
/// the node the diagnostic is about.
pub fn indexed_at(array: &str, index: usize) -> String {
    nested_at(array, format_args!("[{index}]"))
}

/// The location of the element at `index` of the array held by `member` of the object
/// at `prefix` — [`indexed_at`] of that member's own location.
pub fn element_at(prefix: &str, member: impl ::std::fmt::Display, index: usize) -> String {
    indexed_at(&nested_at(prefix, format_args!("/{member}")), index)
}

/// Where a diagnostic about the state machine OBJECT itself was found: the object's
/// own location, which for the definition as a whole is the document's root.
///
/// [`at`] answers `None` for the root, because a diagnostic about a MEMBER of the
/// root carries that member's name; a diagnostic about the object carries the object,
/// and the root object is `/`.
pub fn machine_at(prefix: &str) -> Option<String> {
    Some(if prefix.is_empty() {
        "/".to_string()
    } else {
        clipped(prefix, MAX_LOCATION_CHARS)
    })
}

/// The fields the Amazon States Language declares on a state machine object, in the
/// order its schema states them.
///
/// From the language specification's "State Machine Structure": a state machine
/// carries `Comment`, `StartAt`, `TimeoutSeconds`, `Version`, `States` and
/// `QueryLanguage`. The set is CLOSED — a field outside it is a field the language
/// does not define — which is what [`field_not_supported_message`] reports.
const MACHINE_FIELDS: &[&str] = &[
    "Comment",
    "QueryLanguage",
    "StartAt",
    "States",
    "TimeoutSeconds",
    "Version",
];

/// The versions of the Amazon States Language a state machine object may declare
/// itself written in.
///
/// From the language specification's "State Machine Structure": `Version` is "the
/// version of the States language used in the state machine (default is \"1.0\")", and
/// 1.0 is the only version the language defines, so the set is a one-entry enumeration
/// — which is what [`one_of_values_message`] reports a value outside against.
const LANGUAGE_VERSIONS: &[&str] = &["1.0"];

/// What a schema diagnostic says about a member whose value is outside the set the
/// language admits there: the values it admits, in brackets, as a list.
///
/// RECORDED text. The sentence names the admitted values and nothing else — the
/// rejected one is not echoed, exactly as [`STATE_TYPE_VALUES_MESSAGE`] does not echo a
/// `Type` the language does not define, and WHICH member carried it is what `location`
/// says.
pub fn one_of_values_message(values: &[&str]) -> String {
    format!("Value should be one of the following: [{}]", values.join(", "))
}

/// The fields a state machine declared as a `Map` state's processor carries: the
/// machine's own, and the `ProcessorConfig` that says how that state runs it.
///
/// A processor is the one position the language declares that field at, so a
/// definition or a `Parallel` branch carrying it is carrying a field the language
/// does not declare THERE — which is what [`machine_fields`] keys on.
const PROCESSOR_FIELDS: &[&str] = &[
    "Comment",
    "ProcessorConfig",
    "QueryLanguage",
    "StartAt",
    "States",
    "TimeoutSeconds",
    "Version",
];

/// Which closed set a state machine object's fields are judged against: a `Map`
/// state's processor admits one field more than a definition or a branch does.
pub fn machine_fields(processor: bool) -> &'static [&'static str] {
    if processor {
        PROCESSOR_FIELDS
    } else {
        MACHINE_FIELDS
    }
}

/// The fields a state machine object must carry, in the order the refusal lists them.
///
/// "A State Machine MUST have an object field named `States`" and "a string field
/// named `StartAt`", which are the two the schema requires; the order here is the
/// order the service lists them in, and it is the LIST that is reported rather than
/// one diagnostic per field.
pub const MACHINE_REQUIRED_FIELDS: &[&str] = &["States", "StartAt"];

/// What a schema diagnostic says about required fields an object does not carry: the
/// fields, in brackets, as a list.
///
/// RECORDED text. One diagnostic names them all, so a caller is told everything the
/// object owes rather than one field per attempt.
pub fn required_fields_message(fields: &[&str]) -> String {
    format!("These fields are required: [{}]", fields.join(", "))
}

/// What a schema diagnostic says about ONE required field an object does not carry: the
/// field, quoted, and that it is owed.
///
/// RECORDED text. It is told from [`required_fields_message`], which lists an object's
/// owed fields TOGETHER: this sentence is the one the service states for the member a
/// state's own schema is SELECTED by (`Type`), which is asked for before any of the
/// fields that member decides, and it names that one member. It is told as well from the
/// sentence a member of a REQUEST the definition builds is reported with
/// ([`missing_parameter_message`]), which is about a field of another service's API.
pub fn required_field_message(field: &str) -> String {
    format!("The field '{}' is required", echoed(field))
}

/// What a schema diagnostic says about a field the language does not declare: the
/// field, quoted, and that it is not supported.
///
/// RECORDED text. The field name is the caller's own JSON key, so it is clipped by
/// [`echoed`] like every other caller value a diagnostic quotes.
pub fn field_not_supported_message(field: &str) -> String {
    format!("Field '{}' is not supported", echoed(field))
}

/// [`field_not_supported_message`], followed by the field the definition probably
/// MEANT where the one it wrote is a near miss of a field `declared` names.
///
/// A field the language does not declare is most often a misspelling of one it does,
/// and the service says which: a caller is told the field it meant rather than only
/// that the one it wrote is unknown. The suggestion is the field's own name, read off
/// the closed set the object is judged against, so every position with such a set — a
/// state machine object, a state, a retrier, a catcher, a `Choice` rule, a `Map`'s own
/// objects — suggests out of its OWN fields and no list of names is written for it.
pub fn unsupported_field_message(field: &str, declared: &[&str]) -> String {
    match near_miss(field, declared) {
        Some(meant) => format!("{}. Did you mean '{meant}'?", field_not_supported_message(field)),
        None => field_not_supported_message(field),
    }
}

/// The field of `declared` that `field` is a NEAR MISS of, or `None` when it is a near
/// miss of none of them.
///
/// A near miss is a name ONE edit away from a declared field — a character changed,
/// one added, one dropped or two adjacent ones swapped — or one that differs from it in
/// CASE alone, which are the ways a field name is mistyped. The first such field of the
/// set is suggested; the sets are written in the order the language's schema states
/// them, so a name that is one edit from two of them suggests the earlier.
///
/// Each comparison is refused before it is made for a name whose LENGTH is more than
/// one away from the declared field's ([`differs_by_one_edit`]), so the work of judging
/// one caller-chosen key is bounded by the declared names rather than by the key: no
/// definition can ask for a comparison of its own size.
fn near_miss<'a>(field: &str, declared: &[&'a str]) -> Option<&'a str> {
    declared
        .iter()
        .copied()
        .find(|known| differs_by_one_edit(field, known))
}

/// Whether `written` is ONE edit away from `declared`, or differs from it only in case.
///
/// Four edits, which are the ways one name is mistyped: a character substituted, one
/// inserted, one dropped, and two adjacent ones transposed. A name EQUAL to the
/// declared field is no misspelling of it, so it is not one.
fn differs_by_one_edit(written: &str, declared: &str) -> bool {
    if written == declared {
        return false;
    }
    if written.eq_ignore_ascii_case(declared) {
        return true;
    }
    // A name whose length is more than one from the declared field's cannot be one
    // edit from it, which is also what keeps the walk below bounded by the DECLARED
    // name rather than by the caller's key.
    let written: Vec<char> = written.chars().take(MAX_ECHOED_CHARS + 1).collect();
    let declared: Vec<char> = declared.chars().collect();
    if written.len().abs_diff(declared.len()) > 1 {
        return false;
    }
    let Some(first) = (0..written.len().min(declared.len()))
        .find(|index| written[*index] != declared[*index])
    else {
        // One is a prefix of the other, and their lengths differ by one: the longer
        // carries one character the shorter does not.
        return true;
    };
    match written.len().cmp(&declared.len()) {
        // The same length: the character at the mismatch was substituted, or it and
        // the one after it were swapped.
        ::std::cmp::Ordering::Equal => {
            written[first + 1..] == declared[first + 1..]
                || (written.get(first + 1) == declared.get(first)
                    && written.get(first) == declared.get(first + 1)
                    && written[first + 2..] == declared[first + 2..])
        }
        // One character longer: it carries one the declared field does not.
        ::std::cmp::Ordering::Greater => written[first + 1..] == declared[first..],
        // One character shorter: it is missing one the declared field carries.
        ::std::cmp::Ordering::Less => written[first..] == declared[first + 1..],
    }
}

/// The fields the Amazon States Language declares on ONE rule of a `Choice` state's
/// `Choices` array, in the order its schema states them.
///
/// The UNION of what the two query languages declare for a rule, exactly as a state's
/// own set is ([`state_fields`]): a JSONPath rule names the value it tests (`Variable`)
/// and ONE comparator, a JSONata rule carries a `Condition`, and either may nest rules
/// under `And`, `Or` and `Not`, say where the execution goes (`Next`), assign variables
/// and build its own output. The comparators are the language's own catalogue — the
/// three string, numeric, boolean and timestamp families, each with the `*Path` form
/// that READS its operand from the state's input, the `StringMatches` glob, and the
/// presence and type tests — from the Amazon States Language's "Choice Rules"; the set
/// is CLOSED, so a name outside it is reported as the unsupported field it is
/// ([`unsupported_field_message`], which suggests the comparator a misspelling of one
/// of them was meant to be).
const CHOICE_RULE_FIELDS: &[&str] = &[
    "And",
    "Assign",
    "BooleanEquals",
    "BooleanEqualsPath",
    "Comment",
    "Condition",
    "IsBoolean",
    "IsNull",
    "IsNumeric",
    "IsPresent",
    "IsString",
    "IsTimestamp",
    "Next",
    "Not",
    "NumericEquals",
    "NumericEqualsPath",
    "NumericGreaterThan",
    "NumericGreaterThanEquals",
    "NumericGreaterThanEqualsPath",
    "NumericGreaterThanPath",
    "NumericLessThan",
    "NumericLessThanEquals",
    "NumericLessThanEqualsPath",
    "NumericLessThanPath",
    "Or",
    "Output",
    "StringEquals",
    "StringEqualsPath",
    "StringGreaterThan",
    "StringGreaterThanEquals",
    "StringGreaterThanEqualsPath",
    "StringGreaterThanPath",
    "StringLessThan",
    "StringLessThanEquals",
    "StringLessThanEqualsPath",
    "StringLessThanPath",
    "StringMatches",
    "TimestampEquals",
    "TimestampEqualsPath",
    "TimestampGreaterThan",
    "TimestampGreaterThanEquals",
    "TimestampGreaterThanEqualsPath",
    "TimestampGreaterThanPath",
    "TimestampLessThan",
    "TimestampLessThanEquals",
    "TimestampLessThanEqualsPath",
    "TimestampLessThanPath",
    "Variable",
];

/// The members of a `Choice` rule that carry RULES of their own, and so are walked as
/// rules rather than read as a comparator's operand.
const NESTED_RULE_MEMBERS: &[&str] = &["And", "Not", "Or"];

/// The fields a rule at one LEVEL of a `Choice` state's decision may carry: `transition`
/// says whether a rule at that level is one of the state's own `Choices`, which says where
/// the execution goes when it holds.
///
/// A rule NESTED under `And`, `Or` or `Not` is a CONDITION of the rule that holds it:
/// "Each Choice Rule [of the state's `Choices`] MUST have a 'Next' field", and the rules
/// one of them nests decide nothing of their own, so the member that names a transition is
/// no field of a nested rule — it is reported as the unsupported field it is, exactly as a
/// name outside the set altogether is ([`unsupported_field_message`]). The set a nested
/// rule is judged against is otherwise the same, so every other rule of the language holds
/// at every level.
fn choice_rule_fields(transition: bool) -> &'static [&'static str] {
    match transition {
        true => CHOICE_RULE_FIELDS,
        false => NESTED_CHOICE_RULE_FIELDS,
    }
}

/// [`CHOICE_RULE_FIELDS`] without the member a nested rule cannot carry, in the same
/// order: a rule nested under a boolean combinator names no transition
/// ([`choice_rule_fields`]).
const NESTED_CHOICE_RULE_FIELDS: &[&str] = &[
    "And",
    "Assign",
    "BooleanEquals",
    "BooleanEqualsPath",
    "Comment",
    "Condition",
    "IsBoolean",
    "IsNull",
    "IsNumeric",
    "IsPresent",
    "IsString",
    "IsTimestamp",
    "Not",
    "NumericEquals",
    "NumericEqualsPath",
    "NumericGreaterThan",
    "NumericGreaterThanEquals",
    "NumericGreaterThanEqualsPath",
    "NumericGreaterThanPath",
    "NumericLessThan",
    "NumericLessThanEquals",
    "NumericLessThanEqualsPath",
    "NumericLessThanPath",
    "Or",
    "Output",
    "StringEquals",
    "StringEqualsPath",
    "StringGreaterThan",
    "StringGreaterThanEquals",
    "StringGreaterThanEqualsPath",
    "StringGreaterThanPath",
    "StringLessThan",
    "StringLessThanEquals",
    "StringLessThanEqualsPath",
    "StringLessThanPath",
    "StringMatches",
    "TimestampEquals",
    "TimestampEqualsPath",
    "TimestampGreaterThan",
    "TimestampGreaterThanEquals",
    "TimestampGreaterThanEqualsPath",
    "TimestampGreaterThanPath",
    "TimestampLessThan",
    "TimestampLessThanEquals",
    "TimestampLessThanEqualsPath",
    "TimestampLessThanPath",
    "Variable",
];

/// The COMPARISON OPERATORS of [`CHOICE_RULE_FIELDS`]: the fields of a `Choice` rule
/// that TEST the value the rule names, as against the ones that nest rules, name the
/// operand, say where the execution goes or describe the rule.
///
/// "A Choice Rule […] contains exactly one comparison operator", so a rule writing two
/// of them tests the same value twice and the language says which of the two decides the
/// rule in neither — the alternative-field rule of a `Choice` rule, reported with the
/// sentence that rule is reported with ([`one_of_group_message`]) and naming the whole
/// group, because what a caller has to do is keep exactly one of them.
///
/// The ORDER is the service's own for this group, exactly as every other bracketed list
/// a diagnostic states is ([`EXCLUSIVE_FIELD_GROUPS`], `CSVDelimiter`'s set): RECORDED,
/// it is neither the sorted order the set is written in above nor the order the
/// language's "Choice Rules" introduces the families in, so it is written here as the
/// diagnostic about the group states it.
pub const COMPARISON_OPERATORS: &[&str] = &[
    "StringEquals",
    "IsBoolean",
    "StringLessThan",
    "IsNumeric",
    "BooleanEquals",
    "StringLessThanEqualsPath",
    "NumericLessThan",
    "NumericGreaterThan",
    "NumericLessThanPath",
    "StringMatches",
    "TimestampLessThanEqualsPath",
    "NumericEquals",
    "TimestampGreaterThan",
    "StringGreaterThanEqualsPath",
    "TimestampGreaterThanEqualsPath",
    "TimestampLessThanEquals",
    "NumericLessThanEqualsPath",
    "TimestampEquals",
    "BooleanEqualsPath",
    "IsTimestamp",
    "StringLessThanEquals",
    "NumericLessThanEquals",
    "StringLessThanPath",
    "TimestampGreaterThanPath",
    "StringGreaterThan",
    "StringGreaterThanPath",
    "IsString",
    "StringEqualsPath",
    "TimestampEqualsPath",
    "TimestampLessThan",
    "StringGreaterThanEquals",
    "NumericGreaterThanPath",
    "NumericGreaterThanEquals",
    "NumericEqualsPath",
    "TimestampLessThanPath",
    "IsNull",
    "IsPresent",
    "TimestampGreaterThanEquals",
    "NumericGreaterThanEqualsPath",
];

/// The member a `Choice` rule says where the execution goes with, which is the field
/// every rule of a `Choice` state's own `Choices` array owes: "Each Choice Rule […] MUST
/// have a \"Next\" field, whose value MUST match a state name".
const CHOICE_TRANSITION_MEMBER: &str = "Next";

/// The member a JSONata `Choice` rule declares its test as: "Condition […] a boolean
/// expression" the rule holds on, which is what such a rule carries instead of the
/// comparison operator a JSONPath rule names its test with
/// ([`COMPARISON_OPERATORS`]).
const CHOICE_CONDITION_MEMBER: &str = "Condition";

/// What a diagnostic says about a rule of a `Choice` state that points the execution
/// nowhere: that the transition the rule owes is missing.
///
/// RECORDED text. It has no variable part — WHICH rule of which state left the member
/// out is what `location` carries — and it is told from [`missing_target_message`], which
/// is the other defect of the transition graph: a target that IS named and resolves to no
/// state the machine declares.
pub const MISSING_TRANSITION_POINTER_MESSAGE: &str = "Missing transition pointer";

/// The comparators of a `Choice` rule whose operand the Amazon States Language declares
/// as a LITERAL instant: the five comparisons of the timestamp family written WITHOUT
/// the `Path` suffix.
///
/// "TimestampEquals […] the value MUST be a Timestamp", and a timestamp of this language
/// "MUST conform to the RFC3339 profile of ISO 8601" — so the operand of one of these is
/// the instant itself, written out. A rule that takes its operand from the state's data
/// instead writes the `*Path` form of the same comparator, which is why that form is not
/// in this set: there the value is the PATH the operand is read at, judged by the one
/// checker every path a definition writes is judged by ([`diagnose_reference_paths`]).
const LITERAL_TIMESTAMP_COMPARATORS: &[&str] = &[
    "TimestampEquals",
    "TimestampGreaterThan",
    "TimestampGreaterThanEquals",
    "TimestampLessThan",
    "TimestampLessThanEquals",
];

/// What a schema diagnostic says about such an operand whose text denotes no instant.
///
/// RECORDED text, and the WHOLE of it: the sentence states what the field must carry
/// rather than diagnosing the value it was handed, so none of the submitted document
/// reaches a caller through it — exactly as the sentence a member taking a path earns
/// does not ([`NOT_A_JSONPATH_MESSAGE`]) — and WHICH field carried it is what the
/// diagnostic's own location names.
pub const NOT_AN_RFC3339_TIMESTAMP_MESSAGE: &str = "String does not match RFC3339 timestamp";

/// The fields the Amazon States Language declares on a state of each type, in the
/// order its schema states them.
///
/// Each set is CLOSED, exactly as a state machine object's is ([`machine_fields`]): a
/// state's `Type` selects what the state DOES, and the language declares per type the
/// fields that say how it does it, so a field outside the set of the type the state
/// declares is a field the language does not define THERE —
/// [`field_not_supported_message`] is what reports it. A type the language does not
/// define at all carries no set, because nothing says what such a state would do; it
/// is reported as the type it names instead ([`diagnose_state`]).
///
/// Each set is the UNION of what the two query languages declare for the type — the
/// `*Path` family and the payload templates of JSONPath beside `Arguments`, `Output`
/// and `Assign` of JSONata ([`super::executable_members`] and
/// [`super::jsonata_members`] are the same split for what this emulator RUNS) — plus
/// the fields the language declares that this emulator does not execute, since a
/// definition using one is still valid Amazon States Language. Which language's
/// members a state may MIX is a different rule, reported on its own
/// ([`diagnose_jsonata_state`]).
pub fn state_fields(state_type: &str) -> &'static [&'static str] {
    match state_type {
        "Pass" => &[
            "Assign",
            "Comment",
            "End",
            "InputPath",
            "Next",
            "Output",
            "OutputPath",
            "Parameters",
            "QueryLanguage",
            "Result",
            "ResultPath",
            "Type",
        ],
        "Wait" => &[
            "Assign",
            "Comment",
            "End",
            "InputPath",
            "Next",
            "Output",
            "OutputPath",
            "QueryLanguage",
            "Seconds",
            "SecondsPath",
            "Timestamp",
            "TimestampPath",
            "Type",
        ],
        // A `Choice` goes where its own rules send it, so it declares neither `Next`
        // nor `End`, and it produces no result of its own, so none of the result-side
        // members either.
        "Choice" => &[
            "Assign",
            "Choices",
            "Comment",
            "Default",
            "InputPath",
            "Output",
            "OutputPath",
            "QueryLanguage",
            "Type",
        ],
        // The two types that END an execution: there is nowhere for them to go, and no
        // failure of theirs for a retrier or a catcher to take over. The output a
        // `Succeed` puts out is the execution's own. Neither declares `Assign`: the
        // field is for "assigning values to variables" a LATER state reads, and nothing
        // runs after a state that ends the execution.
        "Succeed" => &[
            "Comment",
            "InputPath",
            "Output",
            "OutputPath",
            "QueryLanguage",
            "Type",
        ],
        "Fail" => &[
            "Cause",
            "CausePath",
            "Comment",
            "Error",
            "ErrorPath",
            "QueryLanguage",
            "Type",
        ],
        // The three types whose work can FAIL — a `Task`'s invocation, and the
        // machines a `Map` and a `Parallel` run — are the ones that declare `Retry`
        // and `Catch`.
        "Task" => &[
            "Arguments",
            "Assign",
            "Catch",
            "Comment",
            "Credentials",
            "End",
            "HeartbeatSeconds",
            "HeartbeatSecondsPath",
            "InputPath",
            "Next",
            "Output",
            "OutputPath",
            "Parameters",
            "QueryLanguage",
            "Resource",
            "ResultPath",
            "ResultSelector",
            "Retry",
            "TimeoutSeconds",
            "TimeoutSecondsPath",
            "Type",
        ],
        "Parallel" => &[
            "Arguments",
            "Assign",
            "Branches",
            "Catch",
            "Comment",
            "End",
            "InputPath",
            "Next",
            "Output",
            "OutputPath",
            "Parameters",
            "QueryLanguage",
            "ResultPath",
            "ResultSelector",
            "Retry",
            "Type",
        ],
        "Map" => &[
            "Assign",
            "Catch",
            "Comment",
            "End",
            "InputPath",
            "ItemBatcher",
            "ItemProcessor",
            "ItemReader",
            "ItemSelector",
            "Items",
            "ItemsPath",
            "Iterator",
            "Label",
            "MaxConcurrency",
            "MaxConcurrencyPath",
            "Next",
            "Output",
            "OutputPath",
            "Parameters",
            "QueryLanguage",
            "ResultPath",
            "ResultSelector",
            "ResultWriter",
            "Retry",
            "ToleratedFailureCount",
            "ToleratedFailureCountPath",
            "ToleratedFailurePercentage",
            "ToleratedFailurePercentagePath",
            "Type",
        ],
        _ => &[],
    }
}

/// The fields the Amazon States Language requires of a state of each type, as
/// ALTERNATIVES: a state carries the first field of each entry, or one of the fields
/// beside it.
///
/// Every state names what it does with `Type`, and a type whose work ONE field declares
/// requires that field too: a `Task` "requires a `Resource` field", a `Choice` carries
/// the `Choices` array its rules live in, a `Parallel` the `Branches` it runs, and a
/// `Map` the `ItemProcessor` its items go through (the language's earlier `Iterator`
/// names the same work). A `Pass`, `Succeed`, `Fail` or `Wait` state declares its work
/// through fields none of which it must carry alone, and a type the language does not
/// define at all requires nothing, because nothing says what such a state would do.
///
/// This is the ONE table the service holds a state to the fields its type owes with:
/// the walk reports a state missing one ([`diagnose_state`], hence every create,
/// update and validation of a DEFINITION), and [`super::validate_single_state`] reports
/// the same field for the lone state `TestState` is handed.
pub fn state_required_fields(state_type: &str) -> &'static [&'static [&'static str]] {
    match state_type {
        "Task" => &[&["Resource"]],
        "Choice" => &[&["Choices"]],
        "Parallel" => &[&["Branches"]],
        "Map" => &[PROCESSOR_FIELDS_OF_A_MAP],
        _ => &[],
    }
}

/// The requirements of `state_type` the state does not satisfy: the entries of
/// [`state_required_fields`] none of whose fields the state carries.
pub fn missing_state_fields<'a>(
    state_type: &str,
    carried: impl Fn(&str) -> bool + 'a,
) -> Vec<&'static [&'static str]> {
    state_required_fields(state_type)
        .iter()
        .copied()
        .filter(|alternatives| !alternatives.iter().any(|field| carried(field)))
        .collect()
}

/// What a schema diagnostic says about a requirement a state does not satisfy: the
/// field it owes.
///
/// RECORDED sentences, and WHICH of the two is stated is decided by the requirement:
/// a requirement the language declares as ONE field is the missing field of an object
/// ([`required_fields_message`]), and one it declares as a GROUP of alternatives — the
/// two names a `Map` state's processor is declared under, the four ways a `Wait` state
/// says how long it waits — is the one-of rule the state satisfied with none of them
/// ([`one_of_group_message`]), which names the whole group because any one of them
/// satisfies it.
pub fn missing_fields_message(alternatives: &[&str]) -> String {
    match alternatives.len() {
        0 | 1 => required_fields_message(alternatives),
        _ => one_of_group_message(alternatives),
    }
}

/// What a schema diagnostic says about a group of fields the language declares as
/// ALTERNATIVES of which an object carries NONE: the whole group, in brackets, as a
/// list.
///
/// RECORDED text. It is told from [`one_of_fields_message`], which is the sentence for
/// the other way the same rule is broken — an object carrying MORE than one field of
/// the group — and names the group the same way: what a caller has to do is keep
/// exactly one of them, so neither sentence names a single field.
pub fn one_of_group_message(fields: &[&str]) -> String {
    format!(
        "This object should have only one of the following fields: [{}]",
        fields.join(", ")
    )
}

/// Where the state `name` of the state machine at `prefix` is: the `/States/<StateName>`
/// pointer the `location` member of `ValidateStateMachineDefinitionDiagnostic`
/// documents ("the location could be in the format /States/<StateName>/<FieldName>").
///
/// The name is the one the definition DECLARES, so the pointer resolves the state in
/// the submitted document; it is bounded by the ceiling every path the walk builds
/// carries ([`nested_at`]) rather than by [`MAX_ECHOED_CHARS`], which bounds a caller
/// value quoted inside a sentence about something else.
pub fn state_pointer(prefix: &str, name: &str) -> String {
    nested_at(prefix, format_args!("/States/{name}"))
}

/// What a diagnostic says about a state whose name is longer than the Amazon States
/// Language admits ([`MAX_STATE_NAME_CHARS`], which is also the modelled `StateName`'s
/// maximum): the offending name and the limit it is past.
///
/// RECORDED text. The name is the only variable part of it, and it is quoted as the
/// definition DECLARES it rather than shortened: this diagnostic is ABOUT that name, so
/// a sentence that cut it short would not name its own subject. It is bounded like the
/// pointer reported beside it ([`MAX_LOCATION_CHARS`]), so the two name the same text.
pub fn state_name_too_long_message(name: &str) -> String {
    format!(
        "Invalid State name: State '{}' exceeds the {MAX_STATE_NAME_CHARS}-character limit \
         allowed by the service",
        clipped(name, MAX_LOCATION_CHARS)
    )
}

/// The member every state names what it DOES with, which is the one field a state of
/// any type owes.
pub const STATE_TYPE_MEMBER: &str = "Type";

/// The member a `Task` state names its work with: "a Task state must set the Resource
/// field to the ARN of the activity or task".
pub const RESOURCE_MEMBER: &str = "Resource";

/// What a schema diagnostic says about a state whose `Type` is not one of the state
/// types the Amazon States Language defines: the member, and the values it admits.
///
/// RECORDED text, bracketed list and ORDER included, and it is the whole sentence: the
/// rejected value is not echoed, so what a caller is told is which values the member
/// admits. The order is the service's own and not the sorted [`STATE_TYPES`], so the
/// list is written here as the diagnostic states it.
pub const STATE_TYPE_VALUES_MESSAGE: &str = "The field 'Type' should have one of these values: \
     [Task, Wait, Pass, Succeed, Fail, Choice, Parallel, Map]";

/// What a diagnostic says about a transition target no state declares: the name it
/// named, as the value of the transition field the language calls `Next`.
///
/// RECORDED text. One construction serves every member a transition is named
/// through — a state's own `Next`, a `Choice` rule's, a `Catch` catcher's and the
/// `Default` beside them, and the machine's own `StartAt` — because they are one
/// problem: a name that resolves to no state of the enclosing `States` map. The field
/// the sentence names is `Next` whichever member declared the transition, as the code
/// it is reported under documents ("The value of \"Next\" field doesn't match a known
/// state name"); WHICH member that was is what `location` carries. The target is the
/// caller's own string, so it is clipped by [`echoed`].
pub fn missing_target_message(target: &str) -> String {
    format!("Missing 'Next' target: {}", echoed(target))
}

/// What a diagnostic says about a state nothing in the definition leads to: the
/// state, quoted, and that nothing reaches it.
///
/// RECORDED text. It is reported under the same code an unresolved transition target
/// is, because it is the other half of one rule about the transition graph: a state
/// machine's states and the transitions between them must agree, so a name that
/// resolves to no state and a state no name resolves to are both reported. The name is
/// the caller's own, so it is clipped by [`echoed`].
pub fn unreachable_state_message(name: &str) -> String {
    format!("State \"{}\" is not reachable.", echoed(name))
}

/// The reserved error name that stands for every error a state can report.
pub const ALL_ERRORS: &str = "States.ALL";

/// The fields the Amazon States Language declares on one `Retry` retrier, in the
/// order its schema states them.
///
/// From the language's own error-handling rules: a retrier names the errors it takes
/// over (`ErrorEquals`) and how the attempts it owes are spaced (`IntervalSeconds`,
/// `MaxAttempts`, `BackoffRate`, `MaxDelaySeconds`, `JitterStrategy`). The set is
/// CLOSED, like every other object's here.
const RETRIER_FIELDS: &[&str] = &[
    "BackoffRate",
    "Comment",
    "ErrorEquals",
    "IntervalSeconds",
    "JitterStrategy",
    "MaxAttempts",
    "MaxDelaySeconds",
];

/// The field a retrier must carry: the errors it takes over.
const RETRIER_REQUIRED_FIELDS: &[&str] = &["ErrorEquals"];

/// The fields the language declares on one `Catch` catcher: the errors it takes over,
/// where the execution continues, and what it puts out on the way there.
const CATCHER_FIELDS: &[&str] = &[
    "Assign",
    "Comment",
    "ErrorEquals",
    "Next",
    "Output",
    "ResultPath",
];

/// The fields a catcher must carry, in the order the refusal lists them: the errors it
/// takes over, and the state the execution continues at.
const CATCHER_REQUIRED_FIELDS: &[&str] = &["ErrorEquals", "Next"];

/// What a schema diagnostic says about an `ErrorEquals` list naming [`ALL_ERRORS`]
/// beside other error names.
///
/// RECORDED text. The language admits the catch-all only as the single entry of a
/// retrier's or a catcher's `ErrorEquals`, since a list that holds it matches every
/// error already and the names beside it can never decide anything.
pub const ALL_ERRORS_ALONE_MESSAGE: &str = "States.ALL must appear alone and at end of list";

/// What a schema diagnostic says about a member the language declares as a LIST that
/// a definition carries as something else: the member, and what it holds.
///
/// The sentence is this service's own, as every diagnostic about the SHAPE of a value
/// is: what is recorded is the wording for a field the language does not declare at
/// all ([`field_not_supported_message`]) and for the fields an object owes
/// ([`required_fields_message`]); a value of the wrong shape is stated as the rule it
/// broke, in the words this module states every other such rule in.
pub fn array_member_message(member: &str) -> String {
    format!("'{}' must be an array", echoed(member))
}

/// What a schema diagnostic says about an entry of such a list that is not the object
/// the language declares there.
pub fn entry_object_message(member: &str) -> String {
    format!("every entry of '{}' must be a JSON object", echoed(member))
}

/// What a schema diagnostic says about a value the language requires to carry
/// something and the definition left EMPTY — an `ErrorEquals` that names no error, a
/// `States` map that declares no state.
///
/// RECORDED text, and it has no variable part: WHICH value was left empty is what the
/// diagnostic's `location` carries ("For errors specific to a field, the location
/// could be in the format: `/States/<StateName>/<FieldName>`"), so one sentence serves
/// every field of the schema that may not be empty.
pub const EMPTY_VALUE_MESSAGE: &str = "Value cannot be empty";

/// The EMPTY-VALUE rule of ONE member: a value the language declares as HOLDING
/// something — an array of entries, a map of members — holds at least one, and one the
/// definition left empty is reported with the fixed sentence above, located at the
/// member that holds it.
///
/// Every such member of the schema is reported through here, so the `Choices` array a
/// `Choice` state decides with, the `Branches` a `Parallel` runs, the rules nested under
/// a `Choice` rule's `And` or `Or`, the errors an `ErrorEquals` names and the `States`
/// map of a state machine are reported in one sentence and at one granularity: the
/// member says nothing at all, whatever the member is.
fn diagnose_empty_value(empty: bool, at_member: &str, into: &mut Diagnosis) {
    if empty {
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(at_member, ""),
            EMPTY_VALUE_MESSAGE,
        ));
    }
}

/// What a schema diagnostic says about a figure the definition wrote BELOW the
/// smallest value the language documents for it: that smallest value, as the language
/// writes it.
///
/// RECORDED text. The sentence names the bound and nothing else — which figure broke
/// it is what `location` carries, exactly as [`EMPTY_VALUE_MESSAGE`]'s does.
pub fn minimum_value_message(minimum: &str) -> String {
    format!("Minimum value is {minimum}")
}

/// What a schema diagnostic says about a figure the definition wrote ABOVE the largest
/// value the language documents for it.
///
/// The mirror of [`minimum_value_message`], worded like it and in the same place: a
/// bound is a bound whichever end of the range it is, so the two sentences differ only
/// in the end they name.
pub fn maximum_value_message(maximum: &str) -> String {
    format!("Maximum value is {maximum}")
}

/// One figure the Amazon States Language BOUNDS: the member it is written at, and the
/// ends of the range the language documents for it, each paired with that end as the
/// language writes it (which is what the diagnostic about it states).
///
/// A value outside either end is a schema error of the object that carries it,
/// reported at the figure itself ([`diagnose_figures`]): the definition declares work
/// the service cannot do — a wait of a negative length, a retry interval that goes
/// backwards, a concurrency below none at all — so it is refused where it is submitted
/// rather than failing every execution of the state machine it would have created.
struct Bounded {
    member: &'static str,
    minimum: Option<(f64, &'static str)>,
    maximum: Option<(f64, &'static str)>,
}

/// A figure bounded BELOW only, which is how the language documents most of them.
const fn at_least(member: &'static str, minimum: f64, stated: &'static str) -> Bounded {
    Bounded {
        member,
        minimum: Some((minimum, stated)),
        maximum: None,
    }
}

/// A figure the language documents a CEILING for as well as a floor, each end stated as
/// the language writes it.
const fn between(
    member: &'static str,
    minimum: (f64, &'static str),
    maximum: (f64, &'static str),
) -> Bounded {
    Bounded {
        member,
        minimum: Some(minimum),
        maximum: Some(maximum),
    }
}

/// A WINDOW the language documents as a whole number of seconds, bounded at both ends:
/// the smallest window that admits any work ([`MIN_WINDOW_SECONDS`]) and the largest the
/// language publishes for one ([`MAX_WINDOW_SECONDS`]).
const fn window_seconds(member: &'static str) -> Bounded {
    Bounded {
        member,
        minimum: Some((MIN_WINDOW_SECONDS, MIN_WINDOW_SECONDS_STATED)),
        maximum: Some((MAX_WINDOW_SECONDS as f64, MAX_WINDOW_SECONDS_STATED)),
    }
}

/// The figures a `Wait` state declares.
///
/// "Seconds: A time, in seconds, to wait before beginning the state specified in the
/// Next field" — a duration, so it is not negative, and a wait of none is a wait the
/// language admits, which is why it is the one window whose smallest value is none at
/// all. Its LARGEST is the one the language publishes for a window of seconds
/// ([`MAX_WINDOW_SECONDS`], the same ceiling a `Task`'s two windows and an execution's
/// own carry): a wait past it is a wait no execution could ever finish.
const WAIT_FIGURES: &[Bounded] = &[Bounded {
    member: "Seconds",
    minimum: Some((0.0, "0")),
    maximum: Some((MAX_WINDOW_SECONDS as f64, MAX_WINDOW_SECONDS_STATED)),
}];

/// The figures a `Task` state declares.
///
/// "TimeoutSeconds: If the task runs longer than the specified seconds, this state
/// fails" and "HeartbeatSeconds: If more time than the specified seconds elapses
/// between heartbeats from the task, this state fails" — each a WINDOW the work has to
/// finish something inside, which the language documents as a positive, non-zero number
/// of seconds: a window of none at all admits no work, so the smallest either carries is
/// [`MIN_WINDOW_SECONDS`], and the largest is the one the language publishes for a window
/// ([`MAX_WINDOW_SECONDS`]).
const TASK_FIGURES: &[Bounded] = &[
    window_seconds("TimeoutSeconds"),
    window_seconds("HeartbeatSeconds"),
];

/// The smallest a WINDOW the language documents as a positive, non-zero number of
/// seconds carries: the seconds a `Task`'s work has to finish in and to beat between
/// heartbeats, and the seconds an execution of the state machine has to run in.
///
/// A window of none at all is not a shorter deadline but work the service could never
/// perform, so the language admits none: it is told from the figures whose own documented
/// default IS none — a `Map`'s `MaxConcurrency` ("its default value is 0, which places no
/// limit on concurrency"), a retrier's `MaxAttempts` ("a value of 0 means the error is
/// never retried") and a `Wait`'s `Seconds` — which the language keeps admitting.
const MIN_WINDOW_SECONDS: f64 = 1.0;

/// That bound as the language writes it, which is what the diagnostic about it states
/// ([`minimum_value_message`]): a window is a whole number of seconds, so its bound is
/// stated as the count it is.
const MIN_WINDOW_SECONDS_STATED: &str = "1";

/// The LARGEST such a window carries, as the language writes it
/// ([`MAX_WINDOW_SECONDS`], which the run-time read of the same members is held to).
const MAX_WINDOW_SECONDS_STATED: &str = "99999999";

/// The figures a `Map` state declares.
///
/// "MaxConcurrency: [...] Its default value is 0, which places no limit on
/// concurrency", so none is admitted and less than none is not;
/// "ToleratedFailureCount: [...] the number of failed items" is a count, and
/// "ToleratedFailurePercentage: [...] the percentage of failed items" is a percentage,
/// which is bounded at both ends.
///
/// The two counts state their bounds as the whole numbers they are; the percentage is a
/// FRACTIONAL figure, so each end of its range is stated as the decimal the language
/// writes it as — the same reason a retrier's `BackoffRate` states its own bound as
/// [`MIN_BACKOFF_RATE_STATED`].
const MAP_FIGURES: &[Bounded] = &[
    at_least("MaxConcurrency", 0.0, "0"),
    at_least("ToleratedFailureCount", 0.0, "0"),
    Bounded {
        member: "ToleratedFailurePercentage",
        minimum: Some((0.0, "0.0")),
        maximum: Some((100.0, "100.0")),
    },
];

/// The figures a state machine OBJECT declares: "TimeoutSeconds: the maximum number of
/// seconds an execution of the state machine can run", bounded above like a `Task`'s two
/// windows and for the same reason — a run longer than the largest the language publishes
/// for a window of seconds ([`MAX_WINDOW_SECONDS`]) is one no execution could finish.
///
/// Its FLOOR is none at all, which is RECORDED: a definition writing a figure below the
/// bound is answered "Minimum value is 0" for this member, where a `Task`'s own window
/// states [`MIN_WINDOW_SECONDS_STATED`] — the state machine's timeout is the one the
/// language leaves a default of none for ("there is no timeout" where the field is
/// absent), so the schema admits none where a window the WORK has to finish inside does
/// not. The two are therefore told apart here rather than sharing one window's bounds.
const MACHINE_FIGURES: &[Bounded] = &[Bounded {
    member: "TimeoutSeconds",
    minimum: Some((0.0, "0")),
    maximum: Some((MAX_WINDOW_SECONDS as f64, MAX_WINDOW_SECONDS_STATED)),
}];

/// The figures one `Retry` retrier declares.
///
/// From the language's error-handling rules: "IntervalSeconds [...] represents the
/// number of seconds before the first retry attempt" and "MaxDelaySeconds [...] the
/// maximum amount of time [...] to wait between retry attempts" are each a number of
/// SECONDS; "MaxAttempts [...] the maximum number of retry attempts (default 3). A
/// value of 0 means the error [...] is never retried" is a count, so none is admitted;
/// and "BackoffRate [...] The value must be greater than or equal to 1.0", a rate below
/// which would SHRINK the interval it is documented to grow — the one figure here whose
/// own bound the language states as something other than "not negative".
///
/// `MaxDelaySeconds` is the one of the three the language documents as a POSITIVE number
/// of seconds ([`MIN_RETRY_DELAY_SECONDS`]), so its floor is one second where the first
/// interval's and the attempt count's is none at all.
///
/// Each of the three second/attempt figures is bounded ABOVE as well: the language
/// publishes a maximum for each ("IntervalSeconds [...] has a maximum value of 99999999",
/// "MaxAttempts [...] has a maximum value of 99999999", "MaxDelaySeconds [...] has a
/// maximum value of 31622400"), so a retrier asking for a wait or an attempt count past
/// it declares work the service can never perform and is refused where it is submitted —
/// exactly as a figure below its floor is. `BackoffRate` is bounded below only, which is
/// all the language publishes for it.
const RETRIER_FIGURES: &[Bounded] = &[
    between(
        "IntervalSeconds",
        (0.0, "0"),
        (MAX_RETRY_SECONDS, MAX_RETRY_SECONDS_STATED),
    ),
    between(
        "MaxAttempts",
        (0.0, "0"),
        (MAX_RETRY_ATTEMPTS, MAX_RETRY_ATTEMPTS_STATED),
    ),
    between(
        "MaxDelaySeconds",
        (MIN_RETRY_DELAY_SECONDS, MIN_RETRY_DELAY_SECONDS_STATED),
        (MAX_RETRY_DELAY_SECONDS, MAX_RETRY_DELAY_SECONDS_STATED),
    ),
    at_least(BACKOFF_RATE_MEMBER, MIN_BACKOFF_RATE, MIN_BACKOFF_RATE_STATED),
];

/// The largest `IntervalSeconds` a retrier declares: "IntervalSeconds (Optional) [...] has
/// a maximum value of 99999999", which is the maximum the language publishes for a whole
/// number of seconds anywhere ([`super::MAX_WINDOW_SECONDS`]).
const MAX_RETRY_SECONDS: f64 = super::MAX_WINDOW_SECONDS as f64;

/// That bound as the language writes it, which is what the diagnostic about it states.
const MAX_RETRY_SECONDS_STATED: &str = MAX_WINDOW_SECONDS_STATED;

/// The largest `MaxAttempts` a retrier declares: "MaxAttempts (Optional) [...] has a
/// maximum value of 99999999" — a count rather than a number of seconds, and the same
/// published ceiling.
const MAX_RETRY_ATTEMPTS: f64 = super::MAX_WINDOW_SECONDS as f64;

/// That bound as the language writes it: a count, so it is stated as the whole number it
/// is.
const MAX_RETRY_ATTEMPTS_STATED: &str = MAX_WINDOW_SECONDS_STATED;

/// The largest `MaxDelaySeconds` a retrier declares: "MaxDelaySeconds (Optional) [...]
/// has a maximum value of 31622400" — the cap on how far a retrier's interval may grow,
/// which the language publishes a ceiling of its own for.
const MAX_RETRY_DELAY_SECONDS: f64 = 31_622_400.0;

/// The smallest `MaxDelaySeconds` a retrier declares: "MaxDelaySeconds […] sets the
/// maximum amount of time, in seconds, to wait between retry attempts" — a cap on a WAIT,
/// and a cap of no time at all caps nothing, so the language documents a positive number
/// of seconds there. It is what tells this figure from the two the language documents a
/// default of NONE for, the first interval and the attempt count, which keep admitting
/// none.
const MIN_RETRY_DELAY_SECONDS: f64 = 1.0;

/// That bound as the language writes it, which is what the diagnostic about it states: a
/// whole number of seconds, so it is stated as the count it is.
const MIN_RETRY_DELAY_SECONDS_STATED: &str = "1";

/// That bound as the language writes it, which is what the diagnostic about it states.
const MAX_RETRY_DELAY_SECONDS_STATED: &str = "31622400";

/// Which figures an object of this kind of state declares, for the one checker below:
/// a type the language does not define declares none, exactly as it declares no fields.
fn bounded_figures(state_type: &str) -> &'static [Bounded] {
    match state_type {
        "Wait" => WAIT_FIGURES,
        "Task" => TASK_FIGURES,
        "Map" => MAP_FIGURES,
        _ => &[],
    }
}

/// The bound rules of ONE object of the definition: each figure it writes that the
/// language bounds and the object wrote outside that bound, reported at the figure
/// itself.
///
/// A figure is judged only where the object DECLARES it (`declared`, the object's own
/// closed field set): a member the object cannot carry is reported as the unsupported
/// field it is rather than twice, and a member whose value is not a number at all
/// carries no figure to bound. Both ends are judged, so one figure can state only the
/// end it broke.
fn diagnose_figures(
    object: &Map<String, Value>,
    figures: &[Bounded],
    declared: &[&str],
    here: &str,
    into: &mut Diagnosis,
) {
    for figure in figures {
        if !declared.contains(&figure.member) {
            continue;
        }
        let Some(written) = object.get(figure.member).and_then(Value::as_f64) else {
            continue;
        };
        let at_figure = at(&nested_at(here, format_args!("/{}", figure.member)), "");
        if let Some((minimum, stated)) = figure.minimum {
            if written < minimum {
                into.push(error(
                    SCHEMA_VALIDATION_FAILED,
                    at_figure.clone(),
                    minimum_value_message(stated),
                ));
                continue;
            }
        }
        if let Some((maximum, stated)) = figure.maximum {
            if written > maximum {
                into.push(error(
                    SCHEMA_VALIDATION_FAILED,
                    at_figure,
                    maximum_value_message(stated),
                ));
            }
        }
    }
}

/// The member a retrier grows its interval by on each attempt.
const BACKOFF_RATE_MEMBER: &str = "BackoffRate";

/// The TYPE rules of the figures of ONE object of the definition: each figure it writes
/// that is not a number at all, reported at the figure itself.
///
/// The counterpart of [`diagnose_figures`], which judges the figures an object DID write:
/// a value of another type carries no figure to bound, so what is wrong with it is its
/// type. It is read where the language declares the member as a NUMBER at the position it
/// was written at — a `Retry` retrier's own figures ([`RETRIER_FIGURES`]), whose type is
/// the same in both query languages, and the figures of a state written in JSONPath
/// ([`bounded_figures`]) — and NOT over a JSONata state, which writes an embedded
/// expression wherever the language admits one and what that evaluates to is known when
/// the state RUNS.
///
/// A figure is judged only where the object DECLARES it (`declared`, the object's own
/// closed field set), exactly as its bound is: a member the object cannot carry is
/// reported as the unsupported field it is rather than twice.
fn diagnose_figure_types(
    object: &Map<String, Value>,
    figures: &[Bounded],
    declared: &[&str],
    here: &str,
    into: &mut Diagnosis,
) {
    for figure in figures {
        if !declared.contains(&figure.member) {
            continue;
        }
        let Some(written) = object.get(figure.member) else {
            continue;
        };
        if written.is_number() {
            continue;
        }
        let at_figure = nested_at(here, format_args!("/{}", figure.member));
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(&at_figure, ""),
            figure_type_message(figure.member),
        ));
    }
}

/// What a schema diagnostic says about a figure written as something other than a number:
/// that a value of the type the schema declares for the member was expected.
///
/// RECORDED text, both halves of it. A whole number — an attempt count, a number of seconds,
/// a concurrency — earns `Expected value of type Integer`; a FRACTIONAL figure earns
/// `Expected numeric value`, which is the service's sentence for the two members the
/// language documents as numbers rather than as whole ones: the rate a retrier grows its
/// interval by ("the value must be greater than or equal to 1.0") and the percentage of its
/// items a `Map` tolerates failing. Neither sentence names the field or echoes the value it
/// was handed — WHICH field carried it is what the diagnostic's own location says, exactly
/// as it is for a figure outside its BOUND ([`minimum_value_message`]).
pub fn figure_type_message(member: &str) -> &'static str {
    match member {
        BACKOFF_RATE_MEMBER | TOLERATED_FAILURE_PERCENTAGE_MEMBER => "Expected numeric value",
        _ => "Expected value of type Integer",
    }
}

/// The member a `Map` state states its failure tolerance as a FRACTION of its items at,
/// which is why it is named as the number it is rather than as a whole one.
const TOLERATED_FAILURE_PERCENTAGE_MEMBER: &str = "ToleratedFailurePercentage";

/// The smallest `BackoffRate` the Amazon States Language admits: "BackoffRate
/// (Optional) … The value must be greater than or equal to 1.0", a rate below which
/// would SHRINK the interval it is documented to grow.
const MIN_BACKOFF_RATE: f64 = 1.0;

/// That bound as the language writes it, which is what the diagnostic about it states
/// ([`minimum_value_message`]): the member carries a rate rather than a count, so its
/// bound is stated as the decimal it is.
const MIN_BACKOFF_RATE_STATED: &str = "1.0";

/// What a schema diagnostic says about a state carrying more than one field of a group
/// the language declares as ALTERNATIVES: the whole group, in brackets, as a list.
///
/// RECORDED text. The group is named in full however many of its fields the state
/// carried, because what the caller has to do is keep ONE of them; WHICH state carries
/// them is what `location` says.
pub fn one_of_fields_message(fields: &[&str]) -> String {
    format!(
        "There should only be one of the following fields: [{}]",
        fields.join(", ")
    )
}

/// What a schema diagnostic says about a group of fields of which an object must carry
/// exactly one, where it carries NONE: that exactly one of them is owed, naming them in
/// the order the service states them.
///
/// RECORDED text. It is told from [`one_of_fields_message`], which is the sentence the
/// language's OWN alternative GROUPS are reported with ([`EXCLUSIVE_FIELD_GROUPS`], a
/// state carrying two fields of one group): this one is about a field of a REQUEST a
/// definition builds, of which the service requires exactly one — so the sentence names
/// the FIELD as the subject and the alternatives as its values.
pub fn exactly_one_of_fields_message(fields: &[&str]) -> String {
    let named: Vec<String> = fields.iter().map(|field| format!("'{field}'")).collect();
    format!(
        "The field must contain exactly one of {}",
        named.join(" or ")
    )
}

/// What a schema diagnostic says about an object carrying two fields of such a group:
/// that the one may not be written with the other.
///
/// RECORDED text, and the counterpart of [`exactly_one_of_fields_message`] over the same
/// group: the field the service states first is the subject, and the one it is an
/// alternative to is what it cannot be used with.
pub fn fields_cannot_be_used_together_message(fields: &[&str]) -> String {
    let named: Vec<String> = fields.iter().map(|field| format!("'{field}'")).collect();
    format!(
        "The field {} cannot be used with {}",
        named.first().map_or_else(String::new, String::clone),
        named
            .iter()
            .skip(1)
            .cloned()
            .collect::<Vec<String>>()
            .join(" or ")
    )
}

/// One group of state fields the Amazon States Language declares as ALTERNATIVES: the
/// fields, in the order the diagnostic about the group lists them, and whether the
/// language REQUIRES one of them.
///
/// Both ways the rule is broken are read off this one entry ([`diagnose_exclusive_fields`]):
/// an object carrying more than one of the fields has declared the same thing twice, and
/// an object carrying none of them has declared a thing the language requires of it not
/// at all — which is a defect only where the group is `required`, since the language
/// leaves a `Fail` state's error pair and a `Task`'s bounds to the definition.
struct ExclusiveFields {
    fields: &'static [&'static str],
    required: bool,
}

/// A group the language leaves OPTIONAL: a state carrying none of its fields has left
/// out nothing it owes.
const fn optional_group(fields: &'static [&'static str]) -> ExclusiveFields {
    ExclusiveFields {
        fields,
        required: false,
    }
}

/// A group the language requires ONE field of: a state of a type that declares the
/// group and carries none of its fields has not said the thing the group is about.
const fn required_group(fields: &'static [&'static str]) -> ExclusiveFields {
    ExclusiveFields {
        fields,
        required: true,
    }
}

/// The groups of state fields the Amazon States Language declares as ALTERNATIVES, in
/// the order the diagnostic about each group lists them.
///
/// Four kinds of alternative, which are one rule: a value and the `*Path` that READS
/// that value from the state's input ("Error and Cause […] can also be specified using
/// ErrorPath and CausePath", and the same pairing for a `Task`'s two bounds and a
/// `Map`'s items and tolerances); the four ways a `Wait` state declares how long it
/// waits; the two ways any state declares where the execution goes after it (`Next`, or
/// `"End": true`); and the two NAMES one and the same thing is declared under, which is
/// what a `Map` state's processor carries ([`PROCESSOR_FIELDS_OF_A_MAP`]). A state
/// carrying two fields of one group has declared the same thing twice and the language
/// says which of the two it meant in neither.
///
/// Two of the groups are REQUIRED of the state types that declare them: a state the
/// execution continues from says where it goes ("Either Next or End MUST be present"),
/// and a `Wait` state says how long it waits ("A Wait state MUST contain exactly one of
/// Seconds, SecondsPath, Timestamp or TimestampPath"), so a state of such a type
/// carrying none of the group's fields is reported for the same rule from the other
/// side. A `Map` state's processor is required of it as well, and THAT side of its rule
/// is reported by the one table a state's owed fields are read off
/// ([`state_required_fields`], which states the very same sentence) — so the group is
/// written here as an optional one and a `Map` carrying neither name is reported once.
///
/// Each group is judged only for a state whose TYPE declares its fields
/// ([`state_fields`]), so a field a type does not declare at all is reported as the
/// unsupported field it is and not as an alternative to something.
///
/// The ORDER inside a group is part of the sentence, and it is the service's own for
/// that group rather than one rule across groups: RECORDED, a `Fail` state's error pair
/// is stated value-first (`[Error, ErrorPath]`) and a `Wait` state's four ways are
/// stated path-first, pair by pair (`[SecondsPath, Seconds, TimestampPath,
/// Timestamp]`). So each group is written here exactly as the diagnostic about THAT
/// group states it, and a group added later takes its own order from the same place.
const EXCLUSIVE_FIELD_GROUPS: &[ExclusiveFields] = &[
    required_group(TRANSITION_FIELDS),
    required_group(&["SecondsPath", "Seconds", "TimestampPath", "Timestamp"]),
    optional_group(&["Error", "ErrorPath"]),
    optional_group(&["Cause", "CausePath"]),
    optional_group(&["TimeoutSeconds", "TimeoutSecondsPath"]),
    optional_group(&["HeartbeatSeconds", "HeartbeatSecondsPath"]),
    optional_group(&["Items", "ItemsPath"]),
    optional_group(&["MaxConcurrency", "MaxConcurrencyPath"]),
    optional_group(&["ToleratedFailureCount", "ToleratedFailureCountPath"]),
    optional_group(&["ToleratedFailurePercentage", "ToleratedFailurePercentagePath"]),
    optional_group(PROCESSOR_FIELDS_OF_A_MAP),
];

/// The two ways a state says where the execution goes when its own work is done:
/// `Next`, or `"End": true` — which every state type the execution CONTINUES from
/// declares, and no other type does ([`state_fields`]).
const TRANSITION_FIELDS: &[&str] = &["Next", "End"];

/// The two names the Amazon States Language declares a `Map` state's processor under,
/// of which a `Map` state carries one: `ItemProcessor`, and the earlier `Iterator`
/// naming the same work — which is why the one the diagnostic names is the first.
const PROCESSOR_FIELDS_OF_A_MAP: &[&str] = &["ItemProcessor", "Iterator"];

/// The fields the Amazon States Language declares on each object a STATE carries beside
/// its own members, in the order its schema states them, paired with the member that
/// carries it.
///
/// Each set is CLOSED like every other object's here, and the source is the language's
/// own schema for the state that carries the object. From "Map state": a
/// `ProcessorConfig` says how the processor runs (`Mode`, and the `ExecutionType` a
/// distributed one runs its children as); an `ItemReader` names the dataset the items
/// are read from (`Resource`, the `ReaderConfig` describing the dataset's own format,
/// and the payload the read is made with under either query language); an `ItemBatcher`
/// says how the items are grouped (`MaxItemsPerBatch`, `MaxInputBytesPerBatch`, each
/// with the `*Path` that reads it, and the `BatchInput` every batch carries); and a
/// `ResultWriter` names where the results are written (`Resource`, its payload, and the
/// `WriterConfig` describing the output). From "Task state": the `Credentials` a task's
/// call is made under, which names the role to assume for it and the external id that
/// assume presents.
///
/// A field outside the set of the object it is written in is reported as the
/// unsupported field it is ([`unsupported_field_message`], which suggests the field a
/// misspelling of one of these was meant to be), exactly as a state's own is.
const DECLARED_OBJECT_FIELDS: &[(&str, &[&str])] = &[
    // "Credentials": "Specify a target role ... the Amazon Resource Name (ARN) of the
    // role", and the `ExternalId` the assume of that role presents — the value a target
    // role's own `sts:ExternalId` trust condition is written against. Each field is
    // written as the value itself or, in JSONPath, as the reference field that reads it
    // from the state's data.
    (
        "Credentials",
        &["ExternalId", "ExternalId.$", "RoleArn", "RoleArn.$"],
    ),
    ("ProcessorConfig", &["ExecutionType", "Mode"]),
    (
        "ItemReader",
        &["Arguments", "Parameters", "ReaderConfig", "Resource"],
    ),
    // A `ReaderConfig` says how the dataset an `ItemReader` names is read: its
    // `InputType`, the three fields reading a delimited one, the bound on how many items
    // it delivers (and the path reading that figure), and the `ItemsPointer` — "a valid,
    // RFC 6901 compliant JSON pointer" naming which array of a JSON document the items
    // are, which this emulator's own reader resolves ([`crate::state::item_reader`]).
    (
        "ReaderConfig",
        &[
            "CSVDelimiter",
            "CSVHeaderLocation",
            "CSVHeaders",
            "InputType",
            "ItemsPointer",
            "MaxItems",
            "MaxItemsPath",
        ],
    ),
    (
        "ItemBatcher",
        &[
            "BatchInput",
            "MaxInputBytesPerBatch",
            "MaxInputBytesPerBatchPath",
            "MaxItemsPerBatch",
            "MaxItemsPerBatchPath",
        ],
    ),
    (
        "ResultWriter",
        &["Arguments", "Parameters", "Resource", "WriterConfig"],
    ),
    ("WriterConfig", &["OutputType", "Transformation"]),
];

/// The field an object a state carries may not be written WITHOUT: the member that names
/// what the object is FOR, paired with the member that carries the object and, where the
/// language owes it only in one case, the member and value that make it owed.
///
/// The source is the language's own schema for that object. From "Task state": the
/// `Credentials` a task's call is made under "must specify" the role to assume for it, so
/// an object naming no role declares a call under no identity at all. From "Map state":
/// a processor running in `DISTRIBUTED` mode runs each batch of items as a state machine
/// execution of its own, and `ExecutionType` is what says which workflow type those
/// executions run as — "required if Mode is DISTRIBUTED" — where an `INLINE` processor
/// starts no execution and owes nothing.
///
/// The field is owed in either of the two forms the language writes it in, the value
/// itself and the reference field that READS it from the state's data
/// ([`REFERENCE_FIELD_SUFFIX`]), because both name the thing; an object carrying neither is
/// reported as owing the field, located at the object that owes it and stated by the
/// sentence the service words THAT field's absence with — RECORDED per field, and the two
/// are worded differently: a `Credentials` naming no role is told the field is owed and was
/// not written ([`missing_parameter_message`]), while a `ProcessorConfig` owing the field
/// its `Mode` makes owed is told it in the sentence that LISTS an object's owed fields
/// ([`required_fields_message`], the sentence the state machine object's own missing fields
/// are listed by).
const REQUIRED_OBJECT_FIELDS: &[OwedField] = &[
    OwedField {
        object: "Credentials",
        field: "RoleArn",
        when: None,
        said: missing_parameter_message,
    },
    OwedField {
        object: "ProcessorConfig",
        field: "ExecutionType",
        when: Some(("Mode", "DISTRIBUTED")),
        said: one_owed_field_message,
    },
];

/// The sentence that lists an object's owed fields ([`required_fields_message`]), stated
/// for the ONE field an object of [`REQUIRED_OBJECT_FIELDS`] owes.
fn one_owed_field_message(field: &str) -> String {
    required_fields_message(&[field])
}

/// One field an object of the definition owes ([`REQUIRED_OBJECT_FIELDS`]).
struct OwedField {
    /// The member that carries the object.
    object: &'static str,
    /// The field the object is not written without.
    field: &'static str,
    /// The member and value of the object that make the field owed, for a field the
    /// language owes in one case only; `None` for one it always owes.
    when: Option<(&'static str, &'static str)>,
    /// What the diagnostic about the owed field says.
    said: fn(&str) -> String,
}

/// The field an object owes and the sentence its absence is stated with, as
/// [`required_object_field`] answers them.
type OwedFieldSaid = (&'static str, fn(&str) -> String);

/// The field the object `member` is not written without and the sentence its absence is
/// stated with, read off [`REQUIRED_OBJECT_FIELDS`] for the members `object` carries, or
/// `None` where the language owes none: an object of another kind, or one whose case does
/// not owe it.
fn required_object_field(member: &str, object: &Map<String, Value>) -> Option<OwedFieldSaid> {
    REQUIRED_OBJECT_FIELDS
        .iter()
        .find(|owed| {
            owed.object == member
                && owed.when.is_none_or(|(named, value)| {
                    object.get(named).and_then(Value::as_str) == Some(value)
                })
        })
        .map(|owed| (owed.field, owed.said))
}

/// The groups of fields the Amazon States Language declares as ALTERNATIVES inside one of
/// the objects a state carries ([`DECLARED_OBJECT_FIELDS`] declares those objects), paired
/// with the member that carries the object, in the order the diagnostic about each group
/// lists them.
///
/// One rule, the same one a STATE's own alternatives are
/// ([`EXCLUSIVE_FIELD_GROUPS`]): a figure the object states and the `*Path` that READS
/// that figure from the state's input declare the same thing, so an object carrying both
/// has declared it twice and the language says which of the two it meant in neither. The
/// source is the language's own schema for the object — an `ItemBatcher` bounds a batch
/// by its item count and by its size, each stated as the figure or read as a path, and a
/// `ReaderConfig` bounds how many items the dataset delivers the same two ways.
///
/// The ORDER inside a group is part of the sentence ([`one_of_fields_message`]) and is the
/// service's own for that group: RECORDED, an `ItemBatcher`'s pair is stated PATH-first.
/// None of these groups is required — the language bounds neither a batch nor a read by
/// default — so an object carrying none of a group's fields owes nothing.
const EXCLUSIVE_OBJECT_FIELD_GROUPS: &[(&str, &[&str])] = &[
    (
        "ItemBatcher",
        &["MaxItemsPerBatchPath", "MaxItemsPerBatch"],
    ),
    (
        "ItemBatcher",
        &["MaxInputBytesPerBatchPath", "MaxInputBytesPerBatch"],
    ),
    ("ReaderConfig", &["MaxItemsPath", "MaxItems"]),
];

/// What a schema diagnostic says about a field whose value the language restricts to a
/// NAMED SET and the definition wrote outside it: the values the field admits.
///
/// RECORDED text, bracketed list and ORDER included. It names no field and does not echo
/// the rejected value — WHICH field broke the rule is what `location` carries, exactly as
/// it is for a figure written outside its bound ([`minimum_value_message`]) — so one
/// sentence serves every field of the schema whose values the language names. The `Type`
/// member is the one such field the service words its own sentence for
/// ([`STATE_TYPE_VALUES_MESSAGE`]).
pub fn field_values_message(values: &[&str]) -> String {
    format!("Value should be one of the following: [{}]", values.join(", "))
}

/// One field of the Amazon States Language whose value the language restricts to a
/// NAMED SET: the field, and the values it admits in the ORDER the service's own
/// sentence about them lists them ([`field_values_message`], which lists the set as it
/// stands here).
///
/// A value outside the set is a schema error of the object that carries it, reported at
/// the field itself ([`diagnose_named_values`]), for the reason a figure outside its
/// bound is ([`Bounded`]): the definition declares work the service cannot do — a
/// column separator that is no separator, an input format nothing reads, a processor
/// mode that is neither of the two the language has — so it is refused where it is
/// submitted rather than failing every execution of the state machine it would have
/// created. A value of any OTHER JSON type is outside the set like any unknown name is,
/// as the `Type` member's own reading records.
struct NamedValues {
    field: &'static str,
    values: &'static [&'static str],
}

/// The fields of the objects a state carries whose values the language names
/// ([`DECLARED_OBJECT_FIELDS`] declares those objects; this declares the sets their
/// fields admit).
///
/// The sets are the language's own, and this emulator's data plane reads each of them
/// in the module that serves it — which is where each entry's source is recorded:
///
/// * a `ReaderConfig` says how a dataset's bytes are items
///   ([`crate::state::item_reader`]): the `InputType` of the dataset, where a CSV
///   dataset's header row comes from (`CSVHeaderLocation`) and which column separator it
///   is written with (`CSVDelimiter`);
/// * a `ProcessorConfig` says how a `Map` state's processor runs — the `Mode` it runs in
///   and, for the distributed one, the `ExecutionType` its child workflow executions run
///   as;
/// * a `WriterConfig` says how the results of such a state are written
///   ([`crate::state::result_writer`]): the `OutputType` of the dataset it writes and the
///   `Transformation` applied to the results before they are written.
///
/// `MANIFEST` is an `InputType` of a dataset this emulator does not READ — an Amazon S3
/// Inventory manifest — and is in the set all the same: what the set says is which values
/// the LANGUAGE admits, so a definition naming one is created and the state that reads it
/// says what was not read ([`crate::state::item_reader`]), exactly as it does for every
/// other dataset it cannot read.
const NAMED_VALUE_FIELDS: &[NamedValues] = &[
    NamedValues {
        field: "InputType",
        values: &["CSV", "JSON", "JSONL", "MANIFEST"],
    },
    NamedValues {
        field: "CSVHeaderLocation",
        values: &["FIRST_ROW", "GIVEN"],
    },
    NamedValues {
        field: "CSVDelimiter",
        // RECORDED order, which is neither the sorted one nor the one the member's
        // documentation lists.
        values: &["COMMA", "SEMICOLON", "PIPE", "SPACE", "TAB"],
    },
    NamedValues {
        field: "Mode",
        values: &["INLINE", DISTRIBUTED_MODE],
    },
    NamedValues {
        field: "ExecutionType",
        values: &[
            crate::state::STATE_MACHINE_TYPE_STANDARD,
            crate::state::STATE_MACHINE_TYPE_EXPRESS,
        ],
    },
    NamedValues {
        field: "OutputType",
        values: &["JSON", "JSONL"],
    },
    NamedValues {
        field: "Transformation",
        values: &["NONE", "COMPACT", "FLATTEN"],
    },
    // A retrier spreads its waits by one of the two strategies the language names:
    // "If you choose FULL ... If you choose NONE" (`super::JITTER_STRATEGY_FULL` is the
    // one this emulator spreads by). The set is ADVERTISED in the order the service
    // states it, which is not the order the member's documentation introduces the two in
    // — the same reason `CSVDelimiter`'s set is written in its own order here.
    NamedValues {
        field: "JitterStrategy",
        values: &["NONE", super::JITTER_STRATEGY_FULL],
    },
];

/// The values the language admits for the field `field`, or `None` for a field whose
/// value it does not restrict to a named set ([`NAMED_VALUE_FIELDS`]).
fn declared_field_values(field: &str) -> Option<&'static [&'static str]> {
    NAMED_VALUE_FIELDS
        .iter()
        .find(|named| named.field == field)
        .map(|named| named.values)
}

/// The NAMED-VALUE rules of ONE object of the definition: each field it writes that the
/// language restricts to a named set and the object wrote outside that set, reported at
/// the field itself.
///
/// A field is judged only where the object DECLARES it (`declared`, the object's own
/// closed field set), exactly as a bounded figure is: a field the object cannot carry is
/// reported as the unsupported field it is rather than twice.
fn diagnose_named_values(
    object: &Map<String, Value>,
    declared: &[&str],
    here: &str,
    into: &mut Diagnosis,
) {
    for field in into.order().names(here, object) {
        if !declared.contains(&field.as_str()) {
            continue;
        }
        let Some(values) = declared_field_values(field) else {
            continue;
        };
        let Some(written) = object.get(field) else {
            continue;
        };
        if written.as_str().is_some_and(|written| values.contains(&written)) {
            continue;
        }
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(&nested_at(here, format_args!("/{}", echoed(field))), ""),
            field_values_message(values),
        ));
    }
}

/// The fields the Amazon States Language declares as a REFERENCE PATH, which "is a Path
/// with syntax limited so that it can identify only a single node in a JSON structure",
/// and whose PLACEMENT of a value is what that limit is read for: `ResultPath`, which
/// "tells the state where to place the result" — the one a state and one of its catchers
/// each write.
///
/// A SUBSCRIPT of such a path names a member or a position and never a selector over the
/// members of a value, and the marker it begins at is followed by a step into the data or
/// by nothing at all, so a definition writing either a selector or a name after the marker
/// declares a placement no run could make. It is refused where it is submitted
/// ([`diagnose_reference_paths`]), for the reason a figure outside its bound is
/// ([`Bounded`]).
const REFERENCE_PATH_FIELDS: &[&str] = &[RESULT_PATH_MEMBER];

/// The field a state, and each of its catchers, places its result at.
const RESULT_PATH_MEMBER: &str = "ResultPath";

/// The fields of a STATE whose value the language declares as a LITERAL instant: a `Wait`
/// state's `Timestamp`, the absolute instant such a state waits until.
///
/// The `*Path` form beside it READS its instant from the state's data, so there is nothing
/// about its own text to judge: it is a path, and is read as one
/// ([`diagnose_reference_paths`]) — the same split as the timestamp comparators of a
/// `Choice` rule ([`LITERAL_TIMESTAMP_COMPARATORS`]), which are the other position the
/// language writes an instant out at.
const TIMESTAMP_FIELDS_OF_A_STATE: &[&str] = &["Timestamp"];

/// The two members the language declares as a PATH rather than as a reference path: "The
/// value of 'InputPath' MUST be a Path" and the same for `OutputPath`, each of which
/// selects the WHOLE document the state is handed or puts out — so a path that names many
/// nodes is one they may carry, and what a value outside the shape of a path earns is the
/// sentence the service words a malformed PATH with ([`NOT_A_JSONPATH_MESSAGE`]). Every
/// other member of the family names ONE value, and is worded as the reference path it is
/// ([`NOT_A_REFERENCE_PATH_MESSAGE`]).
const PATH_FIELDS: &[&str] = &["InputPath", "OutputPath"];

/// The two fields of a `Fail` state the language reads an INTRINSIC INVOCATION at beside
/// a path: "ErrorPath" and "CausePath" each "can be a reference path or an intrinsic
/// function", so a value written as a call of one of the language's functions
/// ([`reads_as_an_expression`]) is a value such a field may carry.
const INTRINSIC_PATH_FIELDS: &[&str] = &["CausePath", "ErrorPath"];

/// What the language ends the name of a REFERENCE FIELD with, which is how a payload
/// template says that the member it names is READ from the state's data rather than
/// written as the literal it carries.
const REFERENCE_FIELD_SUFFIX: &str = ".$";

/// How a schema diagnostic about a value that is no REFERENCE PATH opens: that the value
/// is not one, and then the reading's own diagnosis of it
/// ([`reference_path_message`]).
///
/// RECORDED text. The submitted value is deliberately NOT quoted in it, exactly as it is
/// not in the sentence a `Resource` outside the language's forms earns
/// ([`NOT_A_RESOURCE_ARN_MESSAGE`]); WHICH field carried it is what the diagnostic's own
/// location names.
pub const NOT_A_REFERENCE_PATH_MESSAGE: &str = "Value is not a Reference Path";

/// The diagnosis a reference path that does not begin at the data earns: a path is
/// written from the data it selects in, and this one is not.
///
/// RECORDED text, word for word, and the counterpart of the SUBSCRIPT diagnosis
/// ([`super::reference_path_subscript`]): that one is about the `[` that could not be
/// read, this one about the path having no opening at all.
pub const REFERENCE_PATH_ROOT_DIAGNOSIS: &str = "Reference path didn't start with '$'";

/// What a schema diagnostic says about a member that takes a PATH ([`PATH_FIELDS`]) and
/// carries a value that is not one.
///
/// RECORDED text, and the WHOLE sentence, the closing stop included: the service states
/// what such a member must carry rather than diagnosing the value it was handed, so none
/// of the submitted document reaches a caller through this refusal and WHICH member
/// carried it is what the diagnostic's own location names.
pub const NOT_A_JSONPATH_MESSAGE: &str = "Value must be a valid JSONPath.";

/// What a schema diagnostic says about such a field whose value is not a reference path:
/// that it is not one, and the reading's own diagnosis of it.
///
/// RECORDED text — the sentence the refusal states around that diagnosis, word for word.
/// The diagnosis is the reading of the path itself: its opening
/// ([`REFERENCE_PATH_ROOT_DIAGNOSIS`]) or its subscripts
/// ([`super::reference_path_subscript`]), so what the two say together is what about the
/// submitted path could not be read as part of one. WHICH field carried it is what the
/// diagnostic's own location names.
fn reference_path_message(diagnosis: &str) -> String {
    format!("{NOT_A_REFERENCE_PATH_MESSAGE}: {diagnosis}")
}

/// The PATH rules of ONE object of the definition: each field it writes whose value the
/// language reads as a path and that is not written as one, reported at the field itself.
///
/// Two rules, read off the same fields:
///
/// * a path is written from the data it selects IN — "a Path is a string, beginning with
///   `$`", and a path beginning `$$` is "evaluated against the Context Object" — so a
///   value that starts at neither selects nothing for any execution's data, whatever that
///   data turns out to be, and the definition is refused where it is submitted rather
///   than mis-evaluated once per execution. It holds for every member the language READS
///   a path at ([`reads_a_path`]: the `*Path` family and a `Choice` rule's `Variable`),
///   which is the same reading the undefined-variable diagnostics are keyed on, so one
///   statement of which members those are serves both. WHICH sentence it earns is what
///   the language declares that member as: the two that take a whole document are worded
///   as the PATH they take ([`PATH_FIELDS`]), and every other member names one value and
///   is worded as the reference path it is;
/// * the member a state PLACES its result through ([`REFERENCE_PATH_FIELDS`]) is written
///   as a RAW reference path: the marker it begins at is followed by a step into the data
///   or by nothing at all ([`super::reference_path_opening`]), so the shorthand a variable
///   is read by names no node any run could place a value at, and it carries no SELECTOR
///   over the members of a value either, because the path a value is written at "can
///   identify only a single node"; a path the language READS may name a variable and may
///   select many nodes, so both rules are read only where a value is placed.
///
/// A field is judged only where the object DECLARES it (`declared`, the object's own
/// closed field set), exactly as a bounded figure and a named value are, so a field an
/// object cannot carry is reported as the unsupported field it is rather than twice. A
/// value that is not a string carries no path (a `ResultPath` of `null` is how the
/// language says the result is DISCARDED, and an `InputPath` of `null` that the state is
/// handed no input).
fn diagnose_reference_paths(
    object: &Map<String, Value>,
    declared: &[&str],
    here: &str,
    into: &mut Diagnosis,
) {
    for field in into.order().names(here, object) {
        // A member whose name ends in `.$` is a REFERENCE FIELD, which the language reads
        // as a path or as an intrinsic invocation and which has its own checker
        // ([`diagnose_reference_fields`]): it is not judged here, so a value either of
        // those two readings admits is not reported twice.
        if !declared.contains(&field.as_str())
            || field.ends_with(REFERENCE_FIELD_SUFFIX)
            || !reads_a_path(field)
        {
            continue;
        }
        let Some(written) = object.get(field).and_then(Value::as_str) else {
            continue;
        };
        let at_field = nested_at(here, format_args!("/{}", echoed(field)));
        if !looks_like_a_path(written) {
            // The two fields that read an intrinsic invocation as readily as a path: a
            // call of one of the language's own functions is a value they may carry.
            if INTRINSIC_PATH_FIELDS.contains(&field.as_str())
                && reads_as_an_expression(written)
            {
                continue;
            }
            let said = match PATH_FIELDS.contains(&field.as_str()) {
                true => NOT_A_JSONPATH_MESSAGE.to_string(),
                false => reference_path_message(REFERENCE_PATH_ROOT_DIAGNOSIS),
            };
            into.push(error(SCHEMA_VALIDATION_FAILED, at(&at_field, ""), said));
            continue;
        }
        if !REFERENCE_PATH_FIELDS.contains(&field.as_str()) {
            continue;
        }
        // The OPENING of a raw reference path: the marker it begins at is followed by a
        // step into the data (`.` or `[`) or by nothing at all, and by anything else the
        // text names a value of its own rather than a node of the data — the shorthand a
        // variable is read by is written exactly so. Reported before the subscripts
        // below, which are about a step the path did write: one field is one problem to
        // fix, so it earns one diagnostic.
        if let Some(diagnosis) = super::reference_path_opening(written) {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(&at_field, ""),
                reference_path_message(diagnosis),
            ));
            continue;
        }
        // The STEPS the path writes outside its subscripts, each of which names one member
        // of a reference path ([`super::reference_path_step`]): the deep scan and the
        // wildcard each name a list, so the placement the field declares is one no run
        // could make. Reported before the subscripts below, which are about a `[` the path
        // did write — one field is one problem to fix, so it earns one diagnostic.
        if let Some(step) = super::reference_path_step(written) {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(&at_field, ""),
                reference_path_message(&super::illegal_step_diagnosis(step)),
            ));
            continue;
        }
        // The ONE reading of a reference path's subscripts this service has
        // ([`super::reference_path_subscript`]), so the syntax judged here and the syntax
        // a run places a result through are one reading.
        let Some(diagnosis) = super::reference_path_subscript(written) else {
            continue;
        };
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(&at_field, ""),
            reference_path_message(diagnosis),
        ));
    }
}

/// The fields the language declares on the object `member` carries, or `None` for a
/// member whose value is not such an object ([`DECLARED_OBJECT_FIELDS`]).
fn declared_object_fields(member: &str) -> Option<&'static [&'static str]> {
    DECLARED_OBJECT_FIELDS
        .iter()
        .find(|(name, _)| *name == member)
        .map(|(_, fields)| *fields)
}

/// WHICH of the objects the language declares `member` carries, as this module names it
/// — the key the rules keyed on the object itself are read with ([`object_figures`]) —
/// or the empty name for a member that carries none of them.
fn declared_object(member: &str) -> &'static str {
    DECLARED_OBJECT_FIELDS
        .iter()
        .find(|(name, _)| *name == member)
        .map_or("", |(name, _)| *name)
}

/// The figures the Amazon States Language bounds on an `ItemBatcher`, which says how a
/// `Map` state groups its items.
///
/// "MaxItemsPerBatch: […] Specify a value that is greater than 0" and
/// "MaxInputBytesPerBatch: […] Specify a value that is greater than 0" — a batch of no
/// items and a batch of no bytes each describe work no execution could perform, so the
/// smallest either carries is one, stated as the count it is.
///
/// `MaxInputBytesPerBatch` is bounded ABOVE as well: "Specify the maximum size of a
/// batch in bytes, up to 262,144 bytes" ([`MAX_BATCH_INPUT_BYTES`]) — a batch IS the
/// input one child workflow execution is started with, so a batch larger than the
/// payload such an execution carries ([`super::MAX_PAYLOAD_BYTES`]) describes work no
/// execution of the definition could perform, exactly as a batch of no bytes does.
const ITEM_BATCHER_FIGURES: &[Bounded] = &[
    at_least("MaxItemsPerBatch", 1.0, "1"),
    between(
        "MaxInputBytesPerBatch",
        (1.0, "1"),
        (MAX_BATCH_INPUT_BYTES, MAX_BATCH_INPUT_BYTES_STATED),
    ),
];

/// The largest `MaxInputBytesPerBatch` an `ItemBatcher` declares: the bytes the input of
/// one child workflow execution carries ([`super::MAX_PAYLOAD_BYTES`]), which is the
/// figure the member's own documentation publishes ("up to 262,144 bytes").
const MAX_BATCH_INPUT_BYTES: f64 = super::MAX_PAYLOAD_BYTES as f64;

/// That bound as the language writes it, which is what the diagnostic about it states
/// ([`maximum_value_message`]): a count of bytes, so it is stated as the whole number it
/// is.
const MAX_BATCH_INPUT_BYTES_STATED: &str = "262144";

/// The figures the language bounds on a `ReaderConfig`, which says how the dataset an
/// `ItemReader` names is read.
///
/// "MaxItems: Limits the number of data items passed to the `Map` state […] must be a
/// positive integer value greater than zero", so it is bounded below like a batch's own
/// two figures and for the same reason — and ABOVE by the ceiling the member publishes
/// ([`MAX_READER_ITEMS`]): a read asking for more items than the service delivers
/// describes work no execution of the definition could perform, exactly as a read of none
/// does.
const READER_CONFIG_FIGURES: &[Bounded] = &[between(
    "MaxItems",
    (1.0, "1"),
    (MAX_READER_ITEMS, MAX_READER_ITEMS_STATED),
)];

/// The largest `MaxItems` a `ReaderConfig` declares: "MaxItems […] The maximum value you
/// can specify is 100,000,000" — the items ONE `Map` state's reader delivers.
const MAX_READER_ITEMS: f64 = 100_000_000.0;

/// That bound as the language writes it, which is what the diagnostic about it states
/// ([`maximum_value_message`]): a count of items, so it is stated as the whole number it
/// is.
const MAX_READER_ITEMS_STATED: &str = "100000000";

/// Which figures the object `object` declares, for the one checker every bounded figure
/// of a definition is judged by: an object whose fields the language bounds none of
/// declares none, exactly as a state type it does not define declares no field.
fn object_figures(object: &str) -> &'static [Bounded] {
    match object {
        "ItemBatcher" => ITEM_BATCHER_FIGURES,
        "ReaderConfig" => READER_CONFIG_FIGURES,
        _ => &[],
    }
}

/// What a schema diagnostic says about an entry of an `ErrorEquals` that is not an
/// error NAME.
pub const ERROR_NAME_MESSAGE: &str = "'ErrorEquals' must name errors as strings";

/// What the diagnostic for a state machine that cannot stop says.
///
/// RECORDED text. It names no state and no member: what is missing is a terminal
/// state anywhere in the machine, so there is no position in the document to place it
/// at.
pub const MISSING_END_STATE_MESSAGE: &str = "Workflow has no terminal state";

/// What a diagnostic says about a field whose text CARRIES the marks an embedded JSONata
/// expression is delimited by without being one whole expression between them
/// ([`is_malformed_expression`]): the FORM such a string takes, and nothing else.
///
/// All fixed text: the offending value is the caller's own and is not quoted into the
/// sentence, so the diagnostic neither echoes the submitted expression back nor grows
/// with it. WHICH field carried it is what the diagnostic's own location names.
///
/// Told apart from [`JSONATA_STRING_ONLY_MESSAGE`], which is the other way a string
/// fails to be an expression: this one is a wrapper the definition OPENED and did not
/// close (or closed where it opened nothing, or wrote text outside), that one a value
/// carrying no wrapper at all.
pub const MALFORMED_JSONATA_STRING_MESSAGE: &str = "JSONata string must start with {% and end with %}";

/// What a diagnostic says about a plain string written at a member whose only STRING
/// form is an embedded JSONata expression: that such a member permits only those, and
/// nothing else.
///
/// All fixed text, for the reason [`MALFORMED_JSONATA_STRING_MESSAGE`] records. A string
/// that opens no expression at all is the literal it is written as, and a literal is of
/// none of the shapes such a member declares ([`DeclaredShape`]).
pub const JSONATA_STRING_ONLY_MESSAGE: &str =
    "Only JSONata strings starting with {% and ending with %} are permitted";

/// What a diagnostic says about a variable a JSONata expression reads and the scope
/// reaching it may not hold: the variable, quoted.
///
/// RECORDED text. The name is the caller's own, so it is clipped by [`echoed`].
pub fn possibly_undefined_variable_message(name: &str) -> String {
    format!("Variable '{}' is possibly not defined.", echoed(name))
}

/// What a diagnostic says about a variable a field the language RESOLVES a path at
/// names and the scope reaching that field may not hold: the variable's NAME, without
/// the sigil a read spells it with, the FIELD that referenced it, and that it is not
/// defined.
///
/// The counterpart of [`possibly_undefined_variable_message`]: that one is about a read
/// a run may or may not resolve, and this one about a path there is nothing to resolve
/// against. It names the referencing field because several fields of one state can
/// reference different variables and the diagnostic is located at the OBJECT that
/// carries the field, so the field is what attributes the problem; both values are the
/// caller's own, so each is clipped by [`echoed`].
pub fn undefined_variable_message(name: &str, field: &str) -> String {
    format!(
        "Variable '{}' referenced in the field '{}' is not defined.",
        echoed(name),
        echoed(field)
    )
}

/// The field a read was written at, split out of the path the walk reports that read
/// under: the pointer of the OBJECT carrying the field (relative to the state, so empty
/// for a member of the state itself) and the NAME of the member that carried it.
///
/// What tells a diagnostic's `location` from the field its sentence names: the location
/// resolves the node the field was written in and the sentence attributes the problem to
/// the field, so a state several of whose fields read different variables earns one
/// diagnostic per field without the location having to carry it.
fn referencing_field(field: &str) -> (&str, &str) {
    field
        .rsplit_once('/')
        .map_or(("", field), |(container, member)| (container, member))
}

/// What a diagnostic says about an `Assign` block whose KEY is not a name a state could
/// assign a variable under ([`super::is_variable_name`]).
///
/// RECORDED text: the service states the KEY it could not read as a variable name — the
/// one value in the sentence — and then the rule that name broke. ONE sentence, so the
/// name a `TestState` request supplies and the name a definition assigns are refused in
/// the same words.
pub fn invalid_variable_name_message(name: &str) -> String {
    format!(
        "Invalid variable name '{}': the variable name contains invalid characters.",
        echoed(name)
    )
}

/// Everything ONE walk of a definition found: the diagnostics it reports, and
/// whether it had to drop any of them.
///
/// The walk collects at most [`MAX_DIAGNOSTICS`] of each severity, so a caller is
/// told that more exist (`truncated`) rather than being handed a list that grows
/// with the definition.
#[derive(Debug, Clone)]
pub struct Diagnosis {
    /// What was found: in the order the DEFINITION writes the members each diagnostic is
    /// located at, within every node that is read as a whole ([`Self::collecting_members`]),
    /// and in the order found between those nodes.
    pub diagnostics: Vec<Diagnostic>,
    /// Whether an ERROR was found and not reported, the error budget being spent.
    pub errors_dropped: bool,
    /// Whether a WARNING was found and not reported, that budget being spent.
    pub warnings_dropped: bool,
    /// How many of each severity have been reported, which is what spends each
    /// budget.
    errors: usize,
    warnings: usize,
    /// Whether this walk reports no WARNING at all — what reads it ([`validate`],
    /// [`validate_single_state`]) refuses a definition for its ERRORS, so a warning
    /// would be built only to be discarded.
    errors_only: bool,
    /// What is LEFT of this diagnosis's variable-scope budget
    /// ([`MAX_SCOPE_VISITS`]), spent by every state that analysis visits, in this
    /// definition and in every machine nested in it.
    scope_visits: usize,
    /// What is LEFT of this diagnosis's expression-PARSE budget
    /// ([`MAX_PARSED_EXPRESSIONS`]), spent by every field of a JSONata state whose
    /// value is one whole expression, in this definition and in every machine nested
    /// in it.
    parses: usize,
    /// The order the DEFINITION writes its members in, which is the order the problems
    /// found in them are reported in ([`MemberOrder`]): the walk reads every object of
    /// the definition through it, so what it reports follows the submitted document
    /// rather than the parse's sorting of the names.
    order: MemberOrder,
    /// The WORKFLOW TYPE the definition is being judged as, which the rules that depend
    /// on it read ([`Self::express`]): the Amazon States Language is one language for
    /// both types, and what differs is the work a state machine of each type can
    /// perform. `CreateStateMachine`'s own `type` (defaulting to
    /// [`crate::state::STATE_MACHINE_TYPE_STANDARD`], as that member documents) is what
    /// decides it, so a walk told nothing judges a definition as the default type.
    workflow_type: &'static str,
    /// The variables already in scope for the definition being judged, which no state
    /// of it assigns: `TestState`'s `variables` are "variables set up as part of the
    /// test", so a state under test reads them exactly as it reads what a state before
    /// it assigned. A walk told of none judges every read against the definition alone.
    given: BTreeSet<String>,
    /// Every state NAME this walk has read declared, in the definition and in every state
    /// machine nested in it: the language requires a name to be unique "within the scope of
    /// the whole state machine", so uniqueness is a property of the WALK rather than of one
    /// machine ([`Self::declare_state_name`]) — the nested machines of a definition are one
    /// workflow, whose state names reach one execution history.
    names: BTreeSet<String>,
    /// Every `Map` state LABEL this walk has read declared, in the definition and in every
    /// state machine nested in it: a label identifies a Map Run of the state machine the
    /// definition created, so uniqueness is a property of the WALK rather than of one
    /// machine ([`Self::declare_label`]).
    labels: BTreeSet<String>,
    /// What the walk has found inside a node it reports in the order the DEFINITION writes
    /// that node's members, innermost last ([`Self::collecting_members`]).
    ///
    /// A walk reads the rules of one node one after another — a state's figures, then its
    /// transitions, then the request its template builds — so the order it finds things in
    /// is the service's own; what a caller is told is the submitted document's order
    /// ([`MemberOrder`]), so what one node earns is collected here and placed when the node
    /// is done. Empty outside such a node, which is where a diagnostic is reported as it is
    /// found.
    collecting: Vec<Vec<Diagnostic>>,
}

/// A walk with every budget of it unspent.
impl Default for Diagnosis {
    fn default() -> Self {
        Self {
            diagnostics: Vec::new(),
            errors_dropped: false,
            warnings_dropped: false,
            errors: 0,
            warnings: 0,
            errors_only: false,
            scope_visits: MAX_SCOPE_VISITS,
            parses: MAX_PARSED_EXPRESSIONS,
            order: MemberOrder::none(),
            workflow_type: crate::state::STATE_MACHINE_TYPE_STANDARD,
            given: BTreeSet::new(),
            names: BTreeSet::new(),
            labels: BTreeSet::new(),
            collecting: Vec::new(),
        }
    }
}

impl Diagnosis {
    /// A walk that reports every ERROR and no warning, for [`validate`]: the refusal it
    /// words states one subject per error the definition carries, and a warning is not
    /// one of them.
    pub(super) fn errors_only() -> Self {
        Self {
            errors_only: true,
            ..Self::default()
        }
    }

    /// Whether the definition carries a problem that prevents creating or updating
    /// a state machine with it — what `result` reports as `FAIL`.
    pub fn failed(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }

    /// Whether a diagnostic of a severity this request reports was dropped, so the
    /// reported list is short of what the definition carries.
    pub fn dropped(&self, severity: &str) -> bool {
        self.errors_dropped
            || (severity == crate::state::SEVERITY_WARNING && self.warnings_dropped)
    }

    /// Record one diagnostic, or that its severity's budget is spent.
    pub(super) fn push(&mut self, found: Diagnostic) {
        let (reported, dropped) = if found.is_error() {
            (&mut self.errors, &mut self.errors_dropped)
        } else {
            (&mut self.warnings, &mut self.warnings_dropped)
        };
        if *reported >= MAX_DIAGNOSTICS || (self.errors_only && !found.is_error()) {
            *dropped = true;
            return;
        }
        *reported += 1;
        match self.collecting.last_mut() {
            Some(collecting) => collecting.push(found),
            None => self.diagnostics.push(found),
        }
    }

    /// Begin collecting what is found inside ONE node of the definition, to be reported in
    /// the order that node's members are written in ([`Self::report_as_the_document_writes_them`]).
    ///
    /// Every budget is spent as the diagnostics are FOUND, exactly as it is outside such a
    /// node: what is collected is which order they are reported in and nothing else.
    pub(super) fn collecting_members(&mut self) {
        self.collecting.push(Vec::new());
    }

    /// Report what the node begun by [`Self::collecting_members`] earned, in the order the
    /// definition writes the members each diagnostic is located at.
    ///
    /// A diagnostic located at the node ITSELF — a field the node may not carry, a member
    /// it owes — is written before every member of it, so it keeps its place at the front;
    /// one that sits at no position in the document at all takes the last place. The sort
    /// is STABLE, so two diagnostics about one member stay in the order the rules found
    /// them.
    pub(super) fn report_as_the_document_writes_them(&mut self) {
        let Some(collected) = self.collecting.pop() else {
            return;
        };
        let mut found: Vec<(String, Diagnostic)> = collected
            .into_iter()
            .map(|found| (found.location.clone().unwrap_or_default(), found))
            .collect();
        self.order.paths("", &mut found);
        let reported = found.into_iter().map(|(_, found)| found);
        match self.collecting.last_mut() {
            Some(collecting) => collecting.extend(reported),
            None => self.diagnostics.extend(reported),
        }
    }

    /// This walk, reading every object of the definition in the order `order` says
    /// that definition writes its members in.
    pub(super) fn ordered_by(mut self, order: MemberOrder) -> Self {
        self.order = order;
        self
    }

    /// That order, for the walk to read one object's members through.
    pub(super) fn order(&self) -> &MemberOrder {
        &self.order
    }

    /// This walk, judging the definition as a state machine of the workflow type
    /// `workflow_type` — [`crate::state::STATE_MACHINE_TYPE_STANDARD`] or
    /// [`crate::state::STATE_MACHINE_TYPE_EXPRESS`].
    pub(super) fn for_workflow_type(mut self, workflow_type: &'static str) -> Self {
        self.workflow_type = workflow_type;
        self
    }

    /// Whether the definition is being judged as an EXPRESS state machine, which is
    /// what the rules about the work each workflow type can perform read.
    pub(super) fn express(&self) -> bool {
        self.workflow_type == crate::state::STATE_MACHINE_TYPE_EXPRESS
    }

    /// This walk, with `given` already in scope for every state it judges.
    pub(super) fn with_variables(mut self, given: BTreeSet<String>) -> Self {
        self.given = given;
        self
    }

    /// Whether `name` is one of the variables the REQUEST supplied, which a read of it
    /// resolves against however the definition assigns it.
    pub(super) fn given_variable(&self, name: &str) -> bool {
        self.given.contains(name)
    }

    /// Record that a state machine of the definition declares a state called `name`, and
    /// answer whether it is the FIRST declaration of that name in the whole definition.
    ///
    /// A name is unique "within the scope of the whole state machine", so what answers this
    /// is the walk and not the machine: a name a nested machine declares is a duplicate of
    /// the same name declared anywhere else in the definition, and the one declaration that
    /// is a duplicate of nothing is the first the walk reads — which is the first the
    /// DEFINITION writes, since the walk reads every machine in the order its members are
    /// written ([`MemberOrder`]).
    pub(super) fn declare_state_name(&mut self, name: &str) -> bool {
        self.names.insert(name.to_string())
    }

    /// Record that a `Map` state of the definition is identified by the label `label`, and
    /// answer whether it is the FIRST declaration of that label in the whole definition.
    ///
    /// Read exactly as a state name's own uniqueness is ([`Self::declare_state_name`]):
    /// the declaration that is a duplicate of nothing is the first the walk reads, which
    /// is the first the DEFINITION writes.
    pub(super) fn declare_label(&mut self, label: &str) -> bool {
        self.labels.insert(label.to_string())
    }

    /// Whether this walk reports WARNINGS at all: the lints that cost a walk of their
    /// own are built only where one can be reported.
    pub(super) fn warnings_wanted(&self) -> bool {
        !self.errors_only
    }

    /// Spend `visits` states of the variable-scope budget, or report that what is left
    /// does not cover them.
    ///
    /// The budget is the ONE this diagnosis has for every machine it walks, so the
    /// analysis's cost cannot be the product of the machines a definition declares and
    /// the states each of them holds.
    pub(super) fn spend_scope_visits(&mut self, visits: usize) -> bool {
        match self.scope_visits.checked_sub(visits) {
            Some(left) => {
                self.scope_visits = left;
                true
            }
            None => false,
        }
    }

    /// Spend ONE expression of the parse budget, or report that it is spent.
    ///
    /// The budget is the ONE this diagnosis has for every machine it walks: a parse is
    /// recursive descent over a caller's text on a stack sized for it
    /// ([`super::super::jsonata::parse_diagnostic`]), so how many of them one request
    /// can ask for is fixed here rather than by the number of expressions a
    /// caller-sized definition declares. It is the per-severity diagnostic budget
    /// ([`MAX_DIAGNOSTICS`]), so a walk can still report every parse failure it is
    /// allowed to report.
    pub(super) fn spend_parse(&mut self) -> bool {
        match self.parses.checked_sub(1) {
            Some(left) => {
                self.parses = left;
                true
            }
            None => false,
        }
    }

    /// Whether the walk keeps looking: it stops once it can report no further ERROR —
    /// its error budget spent. Every error past that point would change neither the
    /// result nor the reported list.
    pub(super) fn looking(&self) -> bool {
        !self.errors_dropped
    }

    /// Report what each PASS over the definition found in turn: everything read off the
    /// document's own nodes first, then everything read off the transition graph the
    /// states of a machine form ([`read_off_the_graph`]).
    ///
    /// A definition is judged against the language's schema and then against the graph
    /// its states describe, and that is the order a caller is told what was found in:
    /// a state whose `Type` names no state type the language defines is reported before
    /// a transition of ANOTHER state that names nothing, however the document writes the
    /// two states. The sort is STABLE, so within one pass every diagnostic keeps the
    /// place it was reported at — the order the submitted document writes the member it
    /// is located at ([`MemberOrder`]) — and nothing is reordered among findings of one
    /// pass.
    pub(super) fn report_each_pass_in_turn(&mut self) {
        self.diagnostics
            .sort_by_key(|found| read_off_the_graph(found.code));
    }
}

/// What separates the subjects of an `InvalidDefinition` message: a definition
/// carrying several problems is refused with one subject per problem, written one
/// after another in the order the walk found them.
pub(super) const SUBJECT_SEPARATOR: &str = ", ";

/// Why `definition` is not a definition this service accepts, or `Ok` when it is.
///
/// These are the Amazon States Language's own structural rules, so the refusal is
/// `CreateStateMachine`'s modelled `InvalidDefinition`: the definition is a JSON
/// object carrying `StartAt` and a non-empty `States` map, `StartAt` names a declared
/// state, every state is an object with a string `Type`, every `Next` names a
/// declared state, a terminal state carries no `Next`, and a continuing state carries
/// `Next` or `"End": true`.
///
/// The `Err` is the SUBJECT of that error's message, which the operation states
/// through [`crate::state::resource_error_message`] with
/// [`crate::state::INVALID_STATE_MACHINE_DEFINITION`]: ONE subject per error
/// [`diagnose`] found, each `<code>: <detail> at <location>` ([`Diagnostic::stated`]),
/// separated by [`SUBJECT_SEPARATOR`]. Every error the definition carries is stated,
/// so a caller fixing a definition is told all of them rather than one per attempt,
/// and what a create refuses a definition for cannot disagree with what
/// `ValidateStateMachineDefinition` reports `FAIL` for.
///
/// The subjects are stated in the order the members they are about are written in the
/// SUBMITTED definition, which is the order the walk reads every object of it in
/// ([`MemberOrder`]) — not sorted by location, which is what the parse's own ordering
/// of an object's names would state them in.
///
/// The message is bounded by the walk itself rather than by the definition: the walk
/// reports at most [`MAX_DIAGNOSTICS`] errors, each one's quoted value is capped by
/// [`MAX_ECHOED_CHARS`] and its location by [`MAX_LOCATION_CHARS`], so a caller-sized
/// definition cannot be amplified into a larger refusal.
///
/// A definition may use states this emulator does not EXECUTE and still be valid,
/// because it is valid ASL: what cannot be run surfaces at execution time, as a
/// `FAILED` execution, not as a rejected create.
pub fn validate(definition: &str) -> Result<(), String> {
    validate_as(definition, crate::state::STATE_MACHINE_TYPE_STANDARD)
}

/// [`validate`] for a definition being created as a state machine of the workflow type
/// `workflow_type`.
///
/// The Amazon States Language is ONE language for both workflow types, and what differs
/// is the work a state machine of each type can perform: an integration pattern only
/// the STANDARD type serves ([`diagnose_task_resource`]) is a defect of the definition
/// where the type being created cannot perform it, so the type is part of what the
/// definition is judged against. Every other rule reads it not at all, which is why
/// [`validate`] — the reader for a definition whose type is the default — is the same
/// walk.
pub fn validate_as(definition: &str, workflow_type: &'static str) -> Result<(), String> {
    validate_with(definition, workflow_type, BTreeSet::new())
}

/// [`validate_as`] with `given` already in scope for every state of the definition:
/// `TestState`'s `variables` are supplied with the request, so a state machine
/// definition it tests one state OF reads them like any other variable in scope
/// ([`validate_single_state_with`] is the same reading for a lone state).
pub fn validate_with(
    definition: &str,
    workflow_type: &'static str,
    given: BTreeSet<String>,
) -> Result<(), String> {
    let stated: Vec<String> = collect(
        definition,
        Diagnosis::errors_only()
            .for_workflow_type(workflow_type)
            .with_variables(given),
    )
    .diagnostics
    .iter()
    .filter(|found| found.is_error())
    .map(Diagnostic::stated)
    .collect();
    if stated.is_empty() {
        return Ok(());
    }
    Err(stated.join(SUBJECT_SEPARATOR))
}

/// Every problem `definition` carries: the errors that would prevent creating or
/// updating a state machine with it, and the warnings that would not.
///
/// This is what `ValidateStateMachineDefinition` reports — "Validation will look
/// for problems in your state machine definition and return a result and a list of
/// diagnostic elements" — and, through [`validate`], what `CreateStateMachine` and
/// `UpdateStateMachine` refuse a definition for.
///
/// The rules are applied to EVERY state list the definition declares, not only the
/// top-level one: a `Map` state's `ItemProcessor`/`Iterator` and a `Parallel` state's
/// `Branches` each declare their own state machine, whose state names reach the same
/// execution history and whose states take the query language that state machine
/// declares, else the one the DEFINITION does.
///
/// The list is bounded by [`MAX_DIAGNOSTICS`] per severity; a definition carrying
/// more problems than that is reported as truncated rather than reported in full.
///
/// The walk costs the same ORDER as the parse that precedes it: it visits each
/// member once, every path it builds is bounded by [`MAX_LOCATION_CHARS`] and every
/// value it quotes by [`MAX_ECHOED_CHARS`], so no cost that is the product of the
/// state count and the nesting can be built from a caller's definition.
pub fn diagnose(definition: &str) -> Diagnosis {
    diagnose_as(definition, crate::state::STATE_MACHINE_TYPE_STANDARD)
}

/// [`diagnose`] for a definition judged as a state machine of the workflow type
/// `workflow_type`, which `ValidateStateMachineDefinition`'s own `type` member names
/// ("The target type of state machine for this definition") and which
/// [`validate_as`] judges a create against.
pub fn diagnose_as(definition: &str, workflow_type: &'static str) -> Diagnosis {
    collect(
        definition,
        Diagnosis::default().for_workflow_type(workflow_type),
    )
}

/// [`diagnose`] into the walk `found` describes: every problem, only the errors — or,
/// for [`super::validate_single_state`], the first error and nothing else.
pub(super) fn collect(definition: &str, mut found: Diagnosis) -> Diagnosis {
    if definition.trim().is_empty() {
        found.push(error(
            MISSING_DESCRIPTION,
            None,
            "the request carried no definition to validate",
        ));
        return found;
    }
    // What is found in the definition is reported in the order the definition writes
    // the members it is found in, so that order is read off the submitted document
    // before anything is judged.
    let mut found = found.ordered_by(MemberOrder::of(definition));
    match serde_json::from_str::<Value>(definition) {
        Ok(document) => diagnose_machine(
            &document,
            "",
            // The definition itself: there is no enclosing definition for it to take a
            // query language from, so its own `QueryLanguage` — or the one the language
            // defaults to — is what every state below it falls back to.
            None,
            1,
            false,
            Outer::Nothing,
            &mut found,
        ),
        // The diagnostic is the service's own, naming where the definition stopped
        // parsing, the mark it left unmatched and what was expected there — the one
        // construction every document this service reads is reported through — and
        // it is LOCATED at the position in the definition the parse ended at, which
        // is where a client has to look.
        Err(why) => found.push(error(
            INVALID_JSON_DESCRIPTION,
            Some(crate::state::json_parse_definition_location(definition, &why)),
            crate::state::json_parse_definition_diagnostic(definition, &why),
        )),
    }
    // What the walk found, pass by pass: the rules of the document's own nodes are
    // reported before the rules of the graph its states form, whichever of them the
    // walk read first.
    found.report_each_pass_in_turn();
    found
}

/// [`diagnose`] for one state machine — the definition itself, or one nested inside
/// it — carrying where it was found (`prefix`), the query language its states fall
/// back to (`inherited`: the TOP-LEVEL definition's, and `None` for the definition
/// itself, which has none to take), how deeply it is nested, and whether it is a `Map`
/// state's PROCESSOR, which admits one field more than a definition or a `Parallel`
/// branch does ([`machine_fields`]), and what was already in scope where it is
/// declared ([`Outer`]).
pub(super) fn diagnose_machine(
    document: &Value,
    prefix: &str,
    inherited: Option<&str>,
    depth: usize,
    processor: bool,
    outer: Outer<'_>,
    into: &mut Diagnosis,
) {
    if !into.looking() {
        return;
    }
    if depth > MAX_DEFINITION_DEPTH {
        into.push(error(
            TOO_DEEPLY_NESTED,
            machine_at(prefix),
            format!(
                "the definition nests state machines more than the {MAX_DEFINITION_DEPTH} levels \
                 this service reads"
            ),
        ));
        return;
    }
    let Some(document) = document.as_object() else {
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            machine_at(prefix),
            "a state machine definition must be a JSON object",
        ));
        return;
    };
    // `QueryLanguage` selects which members the states below are written with, so
    // it is read before them; a definition that names neither language is written
    // in the one `QueryLanguage` defaults to.
    let fallback = inherited.unwrap_or(JSONPATH);
    let language = match declared_language(document.get("QueryLanguage")) {
        Ok(declared) => declared.unwrap_or(fallback),
        Err(why) => {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(prefix, "/QueryLanguage"),
                why,
            ));
            fallback
        }
    };
    // What the state machines nested in THIS one's states fall back to: the TOP-LEVEL
    // definition's query language, which is this object's own only where this object IS
    // the definition. `QueryLanguage` is "the state machine's query language" at the top
    // level and overrides it "for an individual state" where a state declares it, so a
    // sub-workflow's states take the state machine's language and never the language of
    // the state that declares the sub-workflow.
    let definition_language = inherited.unwrap_or(language);
    // The language's schema for a state machine object is CLOSED: it declares the
    // fields a definition may carry ([`MACHINE_FIELDS`]) and the two it must
    // ([`MACHINE_REQUIRED_FIELDS`]). Fields the object does not carry are reported
    // TOGETHER, in one diagnostic that lists them, and each field the schema does
    // not declare is reported on its own — both located at the OBJECT, which is
    // what a field belongs to, rather than at a position the document has not got.
    let object = machine_at(prefix);
    let missing: Vec<&str> = MACHINE_REQUIRED_FIELDS
        .iter()
        .copied()
        .filter(|field| !document.contains_key(*field))
        .collect();
    if !missing.is_empty() {
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            object.clone(),
            required_fields_message(&missing),
        ));
    }
    // Whether the object carries a field the language does not declare THERE, which is
    // what decides whether the state list it declares is judged at all (the `undeclared`
    // return below).
    let mut undeclared = false;
    for field in into.order().names(prefix, document) {
        if !machine_fields(processor).contains(&field.as_str()) {
            undeclared = true;
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                object.clone(),
                unsupported_field_message(field, machine_fields(processor)),
            ));
        }
    }
    let states = document.get("States").and_then(Value::as_object);
    // The figures a state machine OBJECT writes that the language bounds, judged by the
    // one checker every bounded figure of a definition is judged by.
    diagnose_figures(
        document,
        MACHINE_FIGURES,
        machine_fields(processor),
        prefix,
        into,
    );
    // `Version` names the version of the Amazon States Language the object is written
    // in, and the language defines ONE ([`LANGUAGE_VERSIONS`]): a value outside that set
    // names a language this service does not implement, so the object declares semantics
    // nothing could run it under. Judged where the object DECLARES the member, like every
    // figure above, and reported at the member itself.
    if let Some(declared) = document.get("Version") {
        if !declared
            .as_str()
            .is_some_and(|named| LANGUAGE_VERSIONS.contains(&named))
        {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(prefix, "/Version"),
                one_of_values_message(LANGUAGE_VERSIONS),
            ));
        }
    }
    // And the OBJECTS it carries whose own fields the language declares — a `Map`
    // state's processor carries the `ProcessorConfig` that says how it runs.
    diagnose_declared_objects(document, machine_fields(processor), prefix, into);
    // A field the object DOES carry is judged on its own: that it is absent is
    // already stated above, so what is left to say about it is its value. Where that
    // value NAMES a state, the name is resolved below against the state list, with the
    // rest of the graph.
    let mut start_at: Option<&str> = None;
    if let Some(declared) = document.get("StartAt") {
        match declared.as_str() {
            Some(declared) => start_at = Some(declared),
            None => into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(prefix, "/StartAt"),
                "a state machine definition must carry a string 'StartAt' member",
            )),
        }
    }
    let Some(states) = states else {
        if document.contains_key("States") {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(prefix, "/States"),
                "a state machine definition must carry an object 'States' member",
            ));
        }
        return;
    };
    // An object carrying a field the language does not declare there is reported for
    // that field, and the state list it declares is not judged: the fields an object
    // carries are what say what the object IS, so a state list held by an object the
    // language does not recognise describes the states of nothing. What is left unsaid
    // is everything read off that list — the states themselves and the graph their
    // transitions form; the object's OWN members are reported above, as they are for an
    // object the language does recognise.
    if undeclared {
        return;
    }
    // `StartAt` names the state an execution of this machine begins at, so a name that
    // resolves to no state the machine declares is read off the graph exactly as every
    // other transition target is, and reported at the member that named it.
    if let Some(declared) = start_at {
        if !states.contains_key(declared) {
            into.push(error(
                MISSING_TRANSITION_TARGET,
                at(prefix, "/StartAt"),
                missing_target_message(declared),
            ));
        }
    }
    if states.is_empty() {
        diagnose_empty_value(true, &nested_at(prefix, "/States"), into);
        diagnose_terminal_state(states, into);
        return;
    }
    // Which states of this machine something NAMES: the state its `StartAt` names, and
    // every state a transition of a declared state names. Read once per machine, before
    // any state is judged, because it is a property of the whole graph rather than of one
    // state.
    let named = named_states(states, start_at);
    // Which variables each state of THIS machine can count on having been assigned
    // by the time it runs, and which ones it assigns at all, which is what its own
    // reads are judged against. Built once per machine, before any state is judged,
    // because it is a property of the whole graph rather than of one state: a read
    // nothing in scope assigns is an ERROR, so every walk needs it and not only one
    // reporting WARNINGS.
    let scopes = Scopes::of(states, start_at, outer, into);
    // The states are judged in the order the definition DECLARES them, so what is
    // reported about one state follows what is reported about the state written before
    // it.
    let declared_states = nested_at(prefix, "/States");
    for (name, state) in into.order().members(&declared_states, states) {
        if !into.looking() {
            break;
        }
        // "State names must be unique within the scope of the whole state machine": a name
        // the walk has already read declared — by this machine or by any other state
        // machine of the definition, however deeply nested — names a second state of one
        // workflow, and nothing says which of the two a transition to that name, or a
        // history event recorded under it, is about. It is reported at the declaration
        // that REPEATS the name, since the first declaration of a name repeats nothing,
        // and before what is wrong INSIDE that state, which is about the state rather than
        // about its name.
        if !into.declare_state_name(name) {
            into.push(error(
                DUPLICATE_STATE_NAME,
                at(&state_pointer(prefix, name), ""),
                duplicate_state_name_message(name),
            ));
        }
        diagnose_state(
            name,
            state,
            &Machine {
                states,
                language,
                definition_language,
                prefix,
                depth,
            },
            &scopes,
            into,
        );
    }
    // The transition graph is also read the other way round: a state NOTHING in the
    // definition names — no `StartAt` and no transition of any state it declares — is a
    // state no caller can enter, so it is reported under the code the transition graph's
    // problems are reported under, at the state itself: what is wrong is not a member the
    // state carries but that nothing leads to it. These follow the diagnostics about the
    // states, because they are about the graph those states form.
    //
    // A machine that declares no entry point at all has no graph to judge this way:
    // that it carries no `StartAt` is already reported above, and every state of it
    // would be unnamed for that one reason.
    for name in into.order().names(&declared_states, states) {
        if !into.looking() {
            break;
        }
        if start_at.is_none() || named.contains(name.as_str()) {
            continue;
        }
        into.push(error(
            MISSING_TRANSITION_TARGET,
            at(&state_pointer(prefix, name), ""),
            unreachable_state_message(name),
        ));
    }
    // And whether the workflow these states form can STOP at all, which is the last
    // thing said about the machine because it is about the machine as a whole
    // ([`diagnose_terminal_state`]).
    diagnose_terminal_state(states, into);
}

/// What every state of ONE state machine is judged in: the state list its transition
/// targets resolve against, the query language it takes from the machine, the one the
/// TOP-LEVEL definition is written in (which is what the state machines nested in its
/// states take), where that machine was found and how deeply it is nested.
struct Machine<'a> {
    states: &'a Map<String, Value>,
    language: &'a str,
    definition_language: &'a str,
    prefix: &'a str,
    depth: usize,
}

/// The states of `states` something NAMES: the one `start_at` names, and every one a
/// transition of a declared state names ([`transitions`]).
///
/// A state outside this set is one nothing in the definition leads to, which is what
/// [`unreachable_state_message`] reports — and it is read off the names the definition
/// STATES rather than followed from the entry point, because what the diagnostic reports
/// is the state nothing names: a state the definition does name is reported at the
/// transition that names it when that transition is the broken part, and is not reported
/// a second time here. Recorded behaviour decides this where a definition declares a
/// CHAIN its entry point does not enter: the chain's head is reported and the states that
/// head names are not. The other shape the reading covers — a group of states that name
/// one another and nothing else, which this reports nothing about — follows from the same
/// reading rather than from a recording of its own. A transition naming a state the
/// machine does not declare names nothing of it and is reported on its own
/// ([`MISSING_TRANSITION_TARGET`]).
///
/// One pass over the machine's states and their transitions, whatever shape its graph
/// has — a cycle included.
fn named_states<'a>(
    states: &'a Map<String, Value>,
    start_at: Option<&str>,
) -> BTreeSet<&'a str> {
    // The name is taken from the `States` map rather than from what named it, so the
    // set holds the machine's own text once however many transitions name a state.
    let declared = |name: &str| {
        states
            .get_key_value(name)
            .map(|(declared, _)| declared.as_str())
    };
    let mut named: BTreeSet<&str> = start_at.and_then(declared).into_iter().collect();
    for state in states.values() {
        let Some(state) = state.as_object() else {
            continue;
        };
        for transition in transitions(state) {
            if let Some(target) = declared(transition.target.as_str()) {
                named.insert(target);
            }
        }
    }
    named
}

/// Whether `state` ENDS an execution: a state of a type that terminates one
/// ([`TERMINAL_STATE_TYPES`]), or any state declaring `"End": true`.
///
/// This is what [`MISSING_END_STATE`] is read off, over every state a machine
/// DECLARES: what that diagnostic reports is that the workflow has no terminal state,
/// and a state machine that declares one has one — whether anything this definition
/// declares LEADS to it is a different question, and the one [`named_states`]
/// answers.
fn ends_an_execution(state: &Value) -> bool {
    let Some(state) = state.as_object() else {
        return false;
    };
    if state.get("End").and_then(Value::as_bool) == Some(true) {
        return true;
    }
    state
        .get("Type")
        .and_then(Value::as_str)
        .is_some_and(|state_type| TERMINAL_STATE_TYPES.contains(&state_type))
}

/// "MISSING_END_STATE: The workflow does not have a terminal state." A state machine is
/// a graph that must be able to STOP, so at least one of the states it declares ends an
/// execution ([`ends_an_execution`]); one that declares none describes a workflow no run
/// of it can leave.
///
/// It is read off the states the machine declares, so it holds whatever ELSE is wrong
/// with the `States` member it declares them in: a machine declaring that member EMPTY
/// declares no terminal state either, and the workflow it describes can stop no more than
/// one whose states all continue. That the member is itself empty is reported on its own,
/// so this is stated beside it rather than instead of it. A machine that declares no
/// `States` member at all is a different case and reported as the field it owes: nothing
/// of its graph is stated, so there is no graph to read this off.
///
/// What is missing is a terminal state ANYWHERE in the workflow this machine describes,
/// so the diagnostic sits at no position in the document and carries no location — for a
/// `Parallel` branch and a `Map` state's processor, each its own scope, exactly as for
/// the definition itself ([`Diagnostic::stated`] is what a refusal states an absent
/// location as). Whether there is room left to report it is `push`'s own answer, as it is
/// for every other diagnostic.
fn diagnose_terminal_state(states: &Map<String, Value>, into: &mut Diagnosis) {
    if !states.values().any(ends_an_execution) {
        into.push(error(MISSING_END_STATE, None, MISSING_END_STATE_MESSAGE));
    }
}

/// [`diagnose_machine`] for ONE state of a state machine: the rules the state's own
/// members must satisfy, then the state machines nested inside it.
///
/// `scopes` is its machine's variable-scope analysis, which answers what every run
/// reaching this state has already assigned — what its own reads are judged against.
///
/// What the state's own members earn is reported in the order the definition WRITES those
/// members ([`MemberOrder`]), which is the order every other part of a definition is
/// reported in: the rules below are read one after another — the figures a state bounds,
/// the targets its transitions name, the request its template builds — so the order they
/// are read in is the service's, and the order a caller is told them in is the submitted
/// document's. The state machines NESTED in the state are judged after that, each
/// ordering what it finds the same way.
fn diagnose_state<'a>(
    name: &'a str,
    state: &Value,
    machine: &Machine<'_>,
    scopes: &'a Scopes<'a>,
    into: &mut Diagnosis,
) {
    into.collecting_members();
    let found = diagnose_state_members(name, state, machine, scopes, into);
    into.report_as_the_document_writes_them();
    let Some((here, state)) = found else {
        return;
    };
    // What the state machines nested in this state inherit: what reaching this state
    // had in scope, asked of its machine rather than copied into each of them.
    //
    // NOT this state's own `Assign`: only a `Map` and a `Parallel` declare a machine,
    // and their own assignments are evaluated when the work those machines DO has
    // completed, so a state inside one cannot count on them.
    let outer = Outer::State {
        machine: scopes,
        state: name,
    };
    // A nested state machine's names reach the same history as this one's, so every
    // rule above holds for it too, and its states read the variables this state has in
    // scope. Its states fall back to the query language the DEFINITION declares, never
    // to the one this state declares: `QueryLanguage` set on a state overrides the
    // state machine's language for that state alone, and a sub-workflow is a state list
    // of its own rather than part of the state that declares it.
    //
    // A `Map` state runs ONE processor, which the language declares under either of two
    // names ([`PROCESSOR_FIELDS_OF_A_MAP`]), so a state writing both has written one
    // processor twice over rather than two sub-workflows: what is judged is the one the
    // state would run — the current spelling where the state carries it, as the walk that
    // RUNS a `Map` state reads it — and that the other declaration is there at all is
    // already reported as the alternative-field rule it breaks
    // ([`diagnose_exclusive_fields`]). Judging both would read the SAME processor twice
    // and report everything in it, its state names included, as a second machine's.
    if let Some((member, processor)) = PROCESSOR_FIELDS_OF_A_MAP
        .iter()
        .find_map(|member| state.get(*member).map(|processor| (*member, processor)))
    {
        diagnose_machine(
            processor,
            &nested_at(&here, format_args!("/{member}")),
            Some(machine.definition_language),
            machine.depth + 1,
            // A processor is the one position the language declares
            // `ProcessorConfig` at.
            true,
            // A processor the state runs in DISTRIBUTED mode is a scope BOUNDARY:
            // each of its items "starts a child workflow execution", which begins
            // with the variables such an execution begins with — none — so a state
            // inside it inherits nothing the enclosing scope assigned, whatever
            // that scope holds. The INLINE mode runs the processor inside this
            // execution, which is what inherits.
            match distributed_processor(processor) {
                true => Outer::Nothing,
                false => outer,
            },
            into,
        );
    }
    if let Some(branches) = state.get("Branches").and_then(Value::as_array) {
        // The `Branches` array holds the state machines a `Parallel` runs, so it holds
        // at least one: the same empty-value rule as every other member of the schema
        // that holds something.
        diagnose_empty_value(branches.is_empty(), &nested_at(&here, "/Branches"), into);
        for (index, branch) in branches.iter().enumerate() {
            diagnose_machine(
                branch,
                &element_at(&here, "Branches", index),
                Some(machine.definition_language),
                machine.depth + 1,
                false,
                outer,
                into,
            );
        }
    }
}

/// [`diagnose_state`] for the state's OWN members, and `None` where nothing further
/// could be judged about the state — it is no object, or says nothing the rest of its
/// schema is selected by.
///
/// Answers where the state is and the object it declares, which is what the state
/// machines nested inside it are judged under.
fn diagnose_state_members<'a, 'b>(
    name: &'a str,
    state: &'b Value,
    machine: &Machine<'_>,
    scopes: &'a Scopes<'a>,
    into: &mut Diagnosis,
) -> Option<(String, &'b Map<String, Value>)> {
    let Machine {
        states,
        language: inherited,
        prefix,
        ..
    } = *machine;
    // The name the state is DECLARED under, which is what its machine's analysis
    // answers for.
    let declared = name;
    // A state name is a caller-chosen JSON object key and lands in every history
    // event of that state, so its LENGTH is bounded here, not only the number of
    // events: this is what keeps a history's bytes bounded. The length checked and
    // reported is the DECLARED one.
    let declared_chars = name.chars().count();
    // WHERE this state is: the pointer every diagnostic about it is located at, and
    // the prefix the machines nested in it are judged under. It names the state as the
    // DEFINITION declares it ([`state_pointer`]) — a pointer carrying a shortened
    // rendering of the name would resolve to no state of the submitted document, which
    // is what a client reads it to find.
    let here = state_pointer(prefix, declared);
    // The name a sentence about one of the state's OTHER rules quotes is the clipped
    // one, for the reason [`echoed`] records: it is a caller value quoted inside a
    // sentence about something else.
    let shown = echoed(name);
    let name = shown.as_str();
    if declared_chars > MAX_STATE_NAME_CHARS {
        into.push(error(
            INVALID_STATE_NAME,
            at(&here, ""),
            state_name_too_long_message(declared),
        ));
    }
    let Some(state) = state.as_object() else {
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(&here, ""),
            format!("state '{name}' must be a JSON object"),
        ));
        return None;
    };
    // `Type` is the field EVERY state owes, whatever work it does, and it is the field
    // the rest of a state's schema is SELECTED by: nothing about the state can be judged
    // until it says what it does. So it is the one required member the service names on
    // its own ([`required_field_message`]), located at the state that owes it.
    let Some(declared_type) = state.get("Type") else {
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(&here, ""),
            required_field_message(STATE_TYPE_MEMBER),
        ));
        return None;
    };
    // `Type` selects one of the state types the Amazon States Language DEFINES
    // ([`STATE_TYPES`]), so a state whose `Type` is not one of them describes no state
    // at all: nothing says what it reads, what it writes or where it goes next, which
    // is why the walk stops here rather than judging the state's other members under
    // rules that are keyed on its type. A value of any OTHER JSON type is outside that
    // set like any unknown name is, and is reported as the member it is written at.
    let Some(state_type) = declared_type
        .as_str()
        .filter(|declared| STATE_TYPES.contains(declared))
    else {
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(&here, &format!("/{STATE_TYPE_MEMBER}")),
            STATE_TYPE_VALUES_MESSAGE,
        ));
        return None;
    };
    // The language's schema for a state says which fields the type it names OWES
    // ([`state_required_fields`]) as well as which it may carry: a state satisfying
    // none of a requirement declares no work for the thing its type does, so it is
    // reported exactly as a state machine object's missing fields are — stated as the
    // requirement it broke ([`missing_fields_message`]) and located at the STATE,
    // which is what owes it.
    for alternatives in missing_state_fields(state_type, |field| state.contains_key(field)) {
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(&here, ""),
            missing_fields_message(alternatives),
        ));
    }
    // The language's schema for a state is CLOSED per TYPE, exactly as a state
    // machine object's is: the type selects what the state does, and the fields
    // beside it say how ([`state_fields`]), so each field outside that set is
    // reported on its own, located at the STATE — the field belongs to the state
    // rather than to a position under it.
    for field in into.order().names(&here, state) {
        if !state_fields(state_type).contains(&field.as_str()) {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(&here, ""),
                unsupported_field_message(field, state_fields(state_type)),
            ));
        }
    }
    // What the state does with a failure of its own work, for a type that declares
    // it.
    diagnose_error_handlers(state, state_type, &here, into);
    // The `Label` a `Map` state's Map Runs are identified by, judged where the state's own
    // type declares the member ([`diagnose_map_label`]).
    diagnose_map_label(state, state_type, name, &here, into);
    // The figures the state writes that the language BOUNDS, each judged where its
    // own type declares it ([`bounded_figures`]).
    diagnose_figures(
        state,
        bounded_figures(state_type),
        state_fields(state_type),
        &here,
        into,
    );
    // And the fields it writes whose values the language reads as a PATH, judged the
    // same way: only where the state's own type declares the field
    // ([`diagnose_reference_paths`]).
    diagnose_reference_paths(state, state_fields(state_type), &here, into);
    // What a `Task` state's work IS, judged against the workflow type the definition
    // is being created as: an integration PATTERN this workflow type cannot perform is
    // work no execution of it could ever do.
    let resource_reported = diagnose_task_resource(state, state_type, &here, into);
    // The rules a `Choice` state's own rules must satisfy: each is an object whose
    // fields the language declares, and each of the state's OWN rules says where the
    // execution goes when it is the rule that holds.
    if state_type == "Choice" {
        diagnose_choice_rules(
            state.get("Choices"),
            &here,
            "Choices",
            true,
            MAX_EXPRESSION_DEPTH,
            into,
        );
    }
    // And the OBJECTS a state carries beside its own members, whose fields the language
    // declares as closely as it declares a state's ([`DECLARED_OBJECT_FIELDS`]): a field
    // outside one of those sets is reported as the unsupported field it is, located at
    // the object that carries it.
    diagnose_declared_objects(state, state_fields(state_type), &here, into);
    // The fields the language declares as ALTERNATIVES, of which a state may carry
    // one.
    diagnose_exclusive_fields(state, state_type, &here, into);
    // A `Fail` state's `Error` is the error NAME a `Retry` and a `Catch` match on, which
    // this service holds to the bytes the member that carries it takes.
    //
    // Its `Cause` is not held to any bound where it is WRITTEN: the language states none
    // for the field, so what bounds it is the size of the definition itself, and a cause
    // longer than the member that reports it is cut to that member where it is reported
    // ([`super::clip_cause`]) rather than refused here — a definition whose cause runs past
    // that member is created, and its executions report as much of the cause as the member
    // carries.
    if let Some(value) = state.get("Error").and_then(Value::as_str) {
        if value.len() > MAX_ERROR_BYTES {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(&here, "/Error"),
                format!(
                    "state '{name}' carries a 'Error' of {} bytes, more than the \
                     {MAX_ERROR_BYTES} this service reports",
                    value.len()
                ),
            ));
        }
    }
    // Every member the state names a transition through — its own `Next`, the
    // `Default` of a `Choice`, each `Choice` rule's own `Next` and each `Catch`
    // catcher's `Next` — resolves by ONE rule: the name must be one the enclosing
    // `States` map declares. Each is reported at the member that names it.
    for transition in transitions(state) {
        if !states.contains_key(transition.target.as_str()) {
            into.push(error(
                MISSING_TRANSITION_TARGET,
                at(&here, &transition.path),
                missing_target_message(&transition.target),
            ));
        }
    }
    // A type that ENDS an execution declares no `Next` at all, so a state of one
    // carrying the member is reported ONCE, by the closed field set every state is
    // judged against above ([`state_fields`]): the field is not one the language
    // declares there, which is the whole of what is wrong with it. That a state the
    // execution CONTINUES from carries neither `Next` nor `End` is the alternative-field
    // rule those two fields form, reported by the one checker that rule is read off
    // ([`diagnose_exclusive_fields`]); what is left to say about a `Next` the state DOES
    // carry is the value it wrote there.
    if let Some(next) = state.get("Next") {
        if next.as_str().is_none() {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(&here, "/Next"),
                format!("state '{name}' has a non-string 'Next' member"),
            ));
        }
    }
    // A state may be written in a query language of its own — but only in the
    // direction the service allows: a JSONPath state machine may hold a JSONata
    // state, a JSONata one may not hold a JSONPath state.
    let language = match declared_language(state.get("QueryLanguage")) {
        Ok(Some(declared)) => {
            if declared == JSONPATH && inherited == JSONATA {
                // The service blames the overriding STATE rather than the member it
                // declares the override in: the state is the thing a state machine of
                // this query language may not hold. Which state that is, is reported
                // by `location` alone — the sentence is about the member and is the
                // same for every state that carries it.
                into.push(error(
                    SCHEMA_VALIDATION_FAILED,
                    at(&here, ""),
                    format!(
                        "'QueryLanguage' can not be '{JSONPATH}' if set to '{JSONATA}' \
                         for whole state machine"
                    ),
                ));
            }
            declared
        }
        Ok(None) => inherited,
        Err(why) => {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(&here, "/QueryLanguage"),
                why,
            ));
            inherited
        }
    };
    if language == JSONATA {
        diagnose_jsonata_state(state, state_type, &here, into);
    } else {
        diagnose_jsonpath_state(name, state, state_type, &here, into);
        // The figures the state writes at another TYPE, judged here for the reason the
        // literal instants below are: a figure the language declares as a number carries
        // the number it is written as in JSONPath, where a JSONata state writes an
        // embedded expression wherever the language admits one and what that evaluates to
        // is known when the state RUNS. It is the same rule a retrier's own figures are
        // held to ([`diagnose_figure_types`]), read over the figures the state's own type
        // declares ([`bounded_figures`]).
        diagnose_figure_types(
            state,
            bounded_figures(state_type),
            state_fields(state_type),
            &here,
            into,
        );
    }
    // And the fields whose value the language declares as a LITERAL instant, judged here
    // because WHICH strings such a field admits is the state's own query language's answer:
    // a JSONata state writes an embedded expression where an instant belongs and what that
    // evaluates to is known when the state RUNS, where a JSONPath state's field carries the
    // literal it is written as.
    diagnose_literal_timestamps(
        state,
        TIMESTAMP_FIELDS_OF_A_STATE,
        state_fields(state_type),
        language == JSONATA,
        &here,
        into,
    );
    // The members a `Task` state's own API cannot be called without, and the members it
    // ADMITS at all, judged against the payload template that state builds its request
    // in — which is the one its own query language declares.
    diagnose_task_parameters(state, state_type, language, &here, resource_reported, into);
    // And the members the HTTP Task's own request owes, which are members of a REQUEST
    // rather than of an operation's input: exactly one EventBridge connection authorizes
    // it, named through exactly one of the two members that name one.
    diagnose_http_task_connection(state, state_type, language, &here, into);
    // A variable the state ASSIGNS is one the definition declares AT this state, so a
    // read of it here names nothing the definition leaves undeclared: a field that reads
    // it before the assignment that writes it has been made fails when the state RUNS
    // rather than when it is created, which is what the warning below reports.
    let own = assigned_variables(state);
    // The ASSIGNMENTS themselves: a block of them is an object, each name it assigns is
    // a name the language admits for a variable, a block assigns no more variables than
    // one state may, and no name it assigns is one the scope AROUND this state machine
    // assigns too — which is what `scopes.outer` is.
    diagnose_assignments(name, state, state_type, &here, scopes.outer, into);
    // One diagnostic per FIELD that reads a variable the scope reaching it may not
    // hold, which is the granularity `location` documents
    // (`/States/<StateName>/<FieldName>`), reported in the order the state writes those
    // fields — of the code and the severity WHAT COULD HAVE ASSIGNED IT decides:
    //
    // * a name NO run reaching the field could have assigned is a read with nothing to
    //   resolve against on any run, so a field the language RESOLVES a path at
    //   ([`reads_a_path`]: the `*Path` family, a payload template's reference field, a
    //   `Choice` rule's `Variable`) is an ERROR ([`UNDEFINED_VARIABLE`]): the definition
    //   declares no assignment that could reach it;
    // * a name SOME run reaching the field has assigned and another has not resolves on
    //   some runs and not on others — a `Catch` catcher's `Assign` seen by a state the
    //   success path also reaches is exactly that — so the definition is CREATED and the
    //   read earns the warning ([`POSSIBLY_UNDEFINED_VARIABLE`]), whichever language it
    //   is written in;
    // * every read written as a JSONata expression is that warning too, whatever the
    //   scope: the expression EVALUATES to nothing where the scope does not hold the
    //   name and fails the state that reads it then (`States.QueryEvaluationError`).
    let reads = variable_reads(state, &here, into.order());
    for (field, (read, reference_field)) in reads {
        if own.contains(&read) || scopes.holds(declared, &read) || into.given_variable(&read) {
            continue;
        }
        if reference_field && !scopes.may_hold(declared, &read) {
            // The ERROR is attributed by its SENTENCE and located at the object that
            // carries the field: the last segment of the field's own path is the member
            // that referenced the variable, so the sentence names it and the location
            // resolves the node — a state, a `Choice` rule, a payload template — that
            // member was written in.
            let (container, member) = referencing_field(&field);
            into.push(error(
                UNDEFINED_VARIABLE,
                at(&here, container),
                undefined_variable_message(&read, member),
            ));
            continue;
        }
        if into.warnings_wanted() {
            into.push(warning(
                POSSIBLY_UNDEFINED_VARIABLE,
                at(&here, &field),
                possibly_undefined_variable_message(&read),
            ));
        }
    }
    // What the state machines nested in this state are judged under: where it is, and
    // the object it declares. They are walked by the caller, after what the state's own
    // members earned has been reported.
    Some((here, state))
}

/// Whether `processor` is one a `Map` state runs in DISTRIBUTED mode, which is the one
/// thing its `ProcessorConfig` says that the rules here read: an item of such a
/// processor "starts a child workflow execution", so what it inherits from the scope
/// around it is what a new execution inherits.
///
/// Read as the walk that RUNS a `Map` state reads it (`super`'s own `map_processor`),
/// mode names compared without regard to case, so the create-time analysis and the run
/// cannot disagree about which processors are a scope boundary.
fn distributed_processor(processor: &Value) -> bool {
    processor
        .get("ProcessorConfig")
        .and_then(|config| config.get("Mode"))
        .and_then(Value::as_str)
        .is_some_and(|mode| mode.eq_ignore_ascii_case(DISTRIBUTED_MODE))
}

/// The `ProcessorConfig` mode that runs each item of a `Map` state's processor as a
/// child workflow execution of its own.
const DISTRIBUTED_MODE: &str = "DISTRIBUTED";

/// The RULE rules of one `Choice` state: every entry of the array that holds its rules
/// is an object, and every field of such an entry is one the language declares on a
/// rule ([`CHOICE_RULE_FIELDS`]).
///
/// The rules nested under `And`, `Or` and `Not` are judged the same way and at their own
/// positions, `depth` bounding the nesting this follows exactly as every other
/// caller-shaped tree here is bounded. A field the language does not declare is reported
/// as the unsupported field it is, with the field it is a near miss of suggested
/// ([`unsupported_field_message`]) — a misspelled comparator is a rule that can never
/// decide anything, so it is refused where it is submitted rather than failing every
/// execution that reaches the state.
///
/// `transition` says whether a rule at this level owes the member that says where the
/// execution goes: a rule of the state's OWN `Choices` array is the whole of a branch of
/// the state's decision ("Each Choice Rule […] MUST have a "Next" field"), so one that
/// names no transition leaves the state with nowhere to go when it holds; a rule nested
/// under `And`, `Or` or `Not` is a CONDITION of the rule that holds it and decides no
/// transition of its own.
fn diagnose_choice_rules(
    rules: Option<&Value>,
    here: &str,
    member: &str,
    transition: bool,
    depth: usize,
    into: &mut Diagnosis,
) {
    let Some(depth) = depth.checked_sub(1) else {
        return;
    };
    let Some(rules) = rules else {
        return;
    };
    // WHICH fields a rule at this level may carry: a rule of the state's own `Choices`
    // array says where the execution goes, and a rule NESTED under `And`, `Or` or `Not`
    // is a condition of the rule that holds it — it decides no transition of its own, so
    // the member that names one is no field of it and is reported as the unsupported
    // field it is ([`choice_rule_fields`]).
    let declared = choice_rule_fields(transition);
    // A member holding a LIST of rules that is not one, and the one member that holds a
    // single rule (`Not`), are read as what they are: `Choices` being an array at all is
    // the state's own schema rule, reported where that array is read.
    let entries: Vec<&Value> = match rules.as_array() {
        Some(entries) => entries.iter().collect(),
        None if member == "Not" => vec![rules],
        None => return,
    };
    // An array the language declares as holding RULES holds at least one: a `Choices`
    // array that decides nothing leaves every execution reaching the state with no rule
    // to hold, and a nested `And` or `Or` with no rule in it is a condition that tests
    // nothing. It is the empty-value rule of the schema, reported where that rule is.
    if rules.is_array() {
        diagnose_empty_value(
            entries.is_empty(),
            &nested_at(here, format_args!("/{member}")),
            into,
        );
    }
    for (index, entry) in entries.into_iter().enumerate() {
        let at_entry = match rules.is_array() {
            true => element_at(here, member, index),
            false => nested_at(here, format_args!("/{member}")),
        };
        let Some(entry) = entry.as_object() else {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(&at_entry, ""),
                entry_object_message(member),
            ));
            continue;
        };
        // The transition the rule owes is reported exactly as every other field an
        // object of the language owes is — the field, located at the object that owes it
        // ([`required_fields_message`]) — and then as the transition that is MISSING:
        // the rule points the execution nowhere, which is the defect of the transition
        // graph it is, reported under the code that graph's problems are reported under
        // and located at the member that would have named the target.
        if transition && !entry.contains_key(CHOICE_TRANSITION_MEMBER) {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(&at_entry, ""),
                required_fields_message(&[CHOICE_TRANSITION_MEMBER]),
            ));
            into.push(error(
                MISSING_TRANSITION_TARGET,
                at(&at_entry, &format!("/{CHOICE_TRANSITION_MEMBER}")),
                MISSING_TRANSITION_POINTER_MESSAGE,
            ));
        }
        // "A Choice Rule […] contains exactly one comparison operator": the comparison
        // operators ([`COMPARISON_OPERATORS`]) are the ALTERNATIVE-field group of a
        // `Choice` rule, and both ways the rule is broken are read off it exactly as they
        // are for a state's own groups ([`diagnose_exclusive_fields`]) — a rule writing
        // more than one of them tests the value it names twice over and the language says
        // which test decides it in neither, and a rule writing none of them declares no
        // test at all. Each is located at the RULE, which is what carries one test too
        // many or none: no single operator of the group is the one to remove or the one
        // to add, which is why both sentences name the whole group.
        //
        // A rule that nests rules of its own ([`NESTED_RULE_MEMBERS`]) declares its test
        // as those rules, and a JSONata rule declares it as the `Condition` it carries,
        // so neither owes a comparator of its own.
        let operators = COMPARISON_OPERATORS
            .iter()
            .filter(|operator| entry.contains_key(**operator))
            .count();
        let tests_otherwise = entry.contains_key(CHOICE_CONDITION_MEMBER)
            || NESTED_RULE_MEMBERS
                .iter()
                .any(|member| entry.contains_key(*member));
        let broken = match operators {
            0 if !tests_otherwise => Some(one_of_group_message(COMPARISON_OPERATORS)),
            operators if operators > 1 => Some(one_of_fields_message(COMPARISON_OPERATORS)),
            _ => None,
        };
        if let Some(broken) = broken {
            into.push(error(SCHEMA_VALIDATION_FAILED, at(&at_entry, ""), broken));
        }
        for (field, value) in into.order().members(&at_entry, entry) {
            if !declared.contains(&field.as_str()) {
                into.push(error(
                    SCHEMA_VALIDATION_FAILED,
                    at(&at_entry, ""),
                    unsupported_field_message(field, declared),
                ));
                continue;
            }
            if NESTED_RULE_MEMBERS.contains(&field.as_str()) {
                diagnose_choice_rules(Some(value), &at_entry, field, false, depth, into);
            }
        }
        // And the fields of the rule whose values the language reads as PATHS — the
        // `Variable` a JSONPath rule names the value it tests with, and the `*Path` form
        // of each comparator, which READS its operand from the state's input — judged by
        // the one checker every path a definition writes is read by.
        diagnose_reference_paths(entry, declared, &at_entry, into);
        // And the operands the language declares as LITERAL instants, which is the other
        // half of the same reading: a comparator naming no path writes the instant out.
        diagnose_literal_timestamps(
            entry,
            LITERAL_TIMESTAMP_COMPARATORS,
            declared,
            false,
            &at_entry,
            into,
        );
    }
}

/// The LITERAL-TIMESTAMP rule of ONE object of the definition: each field of `fields` the
/// object wrote that carries text denoting no instant, reported at that field.
///
/// The fields are the positions the Amazon States Language writes an instant OUT at — the
/// timestamp comparators of a `Choice` rule ([`LITERAL_TIMESTAMP_COMPARATORS`]) and the
/// `Timestamp` a `Wait` state waits until ([`TIMESTAMP_FIELDS_OF_A_STATE`]) — and each is
/// judged only where the object DECLARES it (`declared`, the object's own closed field
/// set), exactly as a bounded figure is ([`diagnose_figures`]): a member the object cannot
/// carry at all is reported as the unsupported field it is rather than twice.
///
/// A timestamp of the language "MUST conform to the RFC3339 profile of ISO 8601", so text
/// outside that profile — the shorthand a variable is read by, a path, a date with no time,
/// a word — names no instant for ANY execution's data, whatever that data turns out to be:
/// the field could never be read and the definition is refused where it is submitted rather
/// than failing once per execution. An object that means to take the value FROM the data
/// writes the `*Path` form of the same field, which is where a path, and the variable
/// shorthand with it, is served.
///
/// The ONE reading of such text this service has is the one a timestamp comparator compares
/// instants by ([`super::iso_millis`]), so what a create accepts and what an execution can
/// read cannot disagree. A value of another JSON type carries no text to read as an instant
/// at all: what is wrong with such a value is its TYPE, which is the schema's own reading of
/// the member rather than this rule, so it is not reported here. `expressions` is whether an
/// embedded JSONata expression is admitted at the object's fields — a JSONata state writes
/// one where an instant belongs and what it evaluates to is known when the state RUNS — and
/// it is false everywhere the language reads the field as the literal it is written as, a
/// `Choice` rule's comparators included, since a JSONata rule states its test in its own
/// `Condition` instead.
fn diagnose_literal_timestamps(
    object: &Map<String, Value>,
    fields: &[&str],
    declared: &[&str],
    expressions: bool,
    here: &str,
    into: &mut Diagnosis,
) {
    for (field, value) in into.order().members(here, object) {
        if !fields.contains(&field.as_str()) || !declared.contains(&field.as_str()) {
            continue;
        }
        let Some(written) = value.as_str() else {
            continue;
        };
        if iso_millis(written).is_ok()
            || (expressions && crate::state::jsonata::is_expression(written))
        {
            continue;
        }
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(&nested_at(here, format_args!("/{}", echoed(field))), ""),
            NOT_AN_RFC3339_TIMESTAMP_MESSAGE,
        ));
    }
}

/// The OBJECT rules of one state: every object it carries whose fields the language
/// declares ([`DECLARED_OBJECT_FIELDS`]) carries only those fields, and so does every such
/// object nested inside one of them.
///
/// `declared` is the state's own closed field set, so an object written at a member the
/// state's type does not declare at all is not judged here: that it is there is already
/// reported, and what it holds says nothing more about a state that cannot carry it.
/// The objects are judged in the order the definition writes them — the queue is drained
/// from the FRONT, so what is reported about one object follows what is reported about
/// the object written before it — and each diagnostic is located at the object that
/// carries the field, which is the position a client has to look at.
fn diagnose_declared_objects(
    state: &Map<String, Value>,
    declared: &[&str],
    here: &str,
    into: &mut Diagnosis,
) {
    type Object<'a> = (String, &'static str, &'static [&'static str], &'a Value);
    let mut pending: ::std::collections::VecDeque<Object<'_>> =
        ::std::collections::VecDeque::new();
    for member in into.order().names(here, state) {
        if !declared.contains(&member.as_str()) {
            continue;
        }
        if let Some((fields, value)) = declared_object_fields(member).zip(state.get(member)) {
            pending.push_back((
                nested_at(here, format_args!("/{}", echoed(member))),
                declared_object(member),
                fields,
                value,
            ));
        }
    }
    while let Some((at_object, member, fields, value)) = pending.pop_front() {
        let Some(members) = value.as_object() else {
            continue;
        };
        for field in into.order().names(&at_object, members) {
            if !fields.contains(&field.as_str()) {
                into.push(error(
                    SCHEMA_VALIDATION_FAILED,
                    at(&at_object, ""),
                    unsupported_field_message(field, fields),
                ));
                continue;
            }
            // An object nested inside this one is judged by its own set, exactly as
            // this one is judged by the state's, and after the objects beside it.
            if let Some((nested, value)) = declared_object_fields(field).zip(members.get(field)) {
                pending.push_back((
                    nested_at(&at_object, format_args!("/{}", echoed(field))),
                    declared_object(field),
                    nested,
                    value,
                ));
            }
        }
        // And the field the language declares the object is not written without
        // ([`REQUIRED_OBJECT_FIELDS`]), owed in either of the forms the language writes it
        // in, reported before the values the fields it DID write carry: what a caller has
        // to do first is name what the object is for.
        if let Some((owed, said)) = required_object_field(member, members) {
            let read_from_data = format!("{owed}{REFERENCE_FIELD_SUFFIX}");
            if !members.contains_key(owed) && !members.contains_key(&read_from_data) {
                into.push(error(
                    SCHEMA_VALIDATION_FAILED,
                    at(&at_object, ""),
                    said(owed),
                ));
            }
        }
        // And the values this object's own fields carry, where the language names the
        // values one of them admits ([`NAMED_VALUE_FIELDS`]), BOUNDS the figure one of
        // them writes ([`object_figures`]) or READS one of them as a path
        // ([`diagnose_reference_paths`]) — each judged by the one checker that rule is
        // read off anywhere in a definition, so a figure the language bounds is held to
        // that bound wherever the schema declares it, and a path is written from the
        // data wherever the schema declares one.
        diagnose_named_values(members, fields, &at_object, into);
        diagnose_figures(members, object_figures(member), fields, &at_object, into);
        diagnose_reference_paths(members, fields, &at_object, into);
        // And the fields of this object the language declares as ALTERNATIVES, of which
        // it may carry one ([`EXCLUSIVE_OBJECT_FIELD_GROUPS`]) — the rule a STATE's own
        // alternatives are held to, read off the object that carries them.
        diagnose_exclusive_object_fields(members, member, &at_object, into);
    }
}

/// The ALTERNATIVE-field rule of one object a state carries: of a group the language
/// declares as alternatives inside an object of this kind
/// ([`EXCLUSIVE_OBJECT_FIELD_GROUPS`]), the object carries at most one field.
///
/// The diagnostic is located at the OBJECT rather than at any one field, and names the
/// whole group, for the reason a state's own is ([`diagnose_exclusive_fields`], which
/// states the same sentence): the object is what carries one field too many, and no single
/// field of the group is the one to remove.
fn diagnose_exclusive_object_fields(
    object: &Map<String, Value>,
    member: &'static str,
    at_object: &str,
    into: &mut Diagnosis,
) {
    for (carried_in, group) in EXCLUSIVE_OBJECT_FIELD_GROUPS {
        if *carried_in != member {
            continue;
        }
        if group
            .iter()
            .filter(|field| object.contains_key(**field))
            .count()
            > 1
        {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(at_object, ""),
                one_of_fields_message(group),
            ));
        }
    }
}

/// The INTEGRATION-PATTERN rule of one `Task` state: the pattern its `Resource` asks
/// for must be one the workflow type this definition is being created as can perform —
/// and, before that, the `Resource` must name work at all.
///
/// A `Task` state's `Resource` "uniquely identifies the specific task to execute", and
/// the language defines the FORMS it takes: a service integration of this service's own
/// namespace, an activity, or a function invoked directly
/// ([`crate::state::integration::names_a_task`]). Text outside those forms names no work
/// for any execution's data, so it is a defect of the submitted document and is reported
/// under the code every defect of the language's SCHEMA is reported under
/// ([`SCHEMA_VALIDATION_FAILED`]), stated by the one sentence the service words such a
/// value with ([`NOT_A_RESOURCE_ARN_MESSAGE`]). WHICH service and which action a well-formed
/// integration ARN names is the published catalogue's fact rather than the language's, so
/// an integration this emulator makes no call for is created and reported at the state
/// its execution reaches, which is what the data plane's own reading
/// ([`crate::state::integration::read`]) answers.
///
/// An integration pattern is what FINISHES a task: the run-a-job pattern (`.sync`)
/// waits for a job the call started to reach an end state, and the callback pattern
/// (`.waitForTaskToken`) waits for an answer from outside the execution. Both are
/// served for the STANDARD workflow type alone — an EXPRESS execution is a single
/// at-most-once run with no durable state to suspend — and both are stated by the one
/// sentence this service words an unsupported pattern with
/// ([`super::EXPRESS_CALLBACK_UNSUPPORTED`], [`super::EXPRESS_RUN_A_JOB_UNSUPPORTED`]),
/// so the create-time refusal and the data plane's own cannot word one rule two ways.
///
/// WHERE each is refused is decided by the INTEGRATION the `Resource` names. RECORDED:
/// an EXPRESS create naming the run-a-job pattern of an Amazon Web Services service's
/// integration (`arn:aws:states:::ecs:runTask.sync`) is refused HERE, where the document
/// is submitted, and so is one naming the callback pattern; the one run-a-job integration
/// a create is ACCEPTED on is this service's OWN nested execution
/// (`arn:aws:states:::states:startExecution.sync`,
/// [`crate::state::integration::names_nested_execution`]), whose state machine is created
/// and whose every execution then fails AT that state with the same sentence
/// ([`super::EXPRESS_RUN_A_JOB_UNSUPPORTED`], raised by the interpreter, which starts no
/// child) — so a client that deploys such a definition gets the state machine and sees
/// the failure per execution.
///
/// Each is located at the member that named the work, and the pattern rule is reported
/// under the code every defect of the language's SCHEMA is reported under
/// ([`SCHEMA_VALIDATION_FAILED`]).
///
/// Answers whether the `Resource` itself was reported: ONE diagnostic is stated about the
/// work a state names — RECORDED, an EXPRESS definition naming a pattern this workflow
/// type cannot perform is told that and nothing else about the same member — so what the
/// request built for that work owes is judged only where the work itself was named
/// acceptably ([`diagnose_task_parameters`]).
fn diagnose_task_resource(
    state: &Map<String, Value>,
    state_type: &str,
    here: &str,
    into: &mut Diagnosis,
) -> bool {
    if state_type != "Task" {
        return false;
    }
    let Some(resource) = state.get(RESOURCE_MEMBER).and_then(Value::as_str) else {
        return false;
    };
    // A `Resource` naming work in none of the language's forms is reported for that and
    // nothing else: there is no pattern to judge for work that was never named. It is a
    // defect of the language's SCHEMA, stated by the one sentence the service words such
    // a value with, and located at the member that was to have named the work.
    if !crate::state::integration::names_a_task(resource) {
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(here, &format!("/{RESOURCE_MEMBER}")),
            NOT_A_RESOURCE_ARN_MESSAGE.to_string(),
        ));
        return true;
    }
    // An AWS SDK integration's `Resource` names a service and an action of that
    // service's API, and a pair that names no API of that family names no task Amazon
    // Web Services would run for ANY execution's data — so it is a defect of the
    // submitted document rather than work to report at the state
    // ([`crate::state::integration::names_a_published_sdk_api`] is the one reading of
    // that question, and says what it is read from). Reported under the code every
    // defect of the language's SCHEMA is reported under, and located at the member that
    // named the work.
    if let Some((service, api)) = crate::state::integration::aws_sdk_pair(resource) {
        if !crate::state::integration::names_a_published_sdk_api(service, api) {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(here, &format!("/{RESOURCE_MEMBER}")),
                unrecognized_resource_message(resource),
            ));
            return true;
        }
    }
    // The run-a-job pattern is published PER INTEGRATION, because what it waits for is the
    // invoked service's own report of a job ([`names_an_unpublished_job`]): an integration
    // AWS publishes it for is the work a `Resource` may ask it of, and every other
    // integration answers in the call the task makes. A pattern asked of one of those names
    // work Amazon Web Services would run for no execution's data, so it is reported here,
    // where the document is submitted, under the code every defect of the language's SCHEMA
    // is reported under and in the sentence a `Resource` the service does not recognise is
    // stated with ([`unrecognized_resource_message`], which is what the other family's
    // unpublished pair earns just above).
    if names_an_unpublished_job(resource) {
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(here, &format!("/{RESOURCE_MEMBER}")),
            unrecognized_resource_message(resource),
        ));
        return true;
    }
    if !into.express() {
        return false;
    }
    // An ACTIVITY is work a worker polls for and answers, which outlives the call that
    // scheduled it: the task waits for that answer, and only the STANDARD workflow type
    // waits — so a `Resource` naming an activity describes work an EXPRESS state machine
    // could never perform, whatever its executions are handed. It is refused where the
    // document is submitted, under the code every defect of the language's SCHEMA is
    // reported under, and located at the member that named the work.
    if crate::state::names_an_activity(resource) {
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(here, &format!("/{RESOURCE_MEMBER}")),
            EXPRESS_ACTIVITY_UNSUPPORTED.to_string(),
        ));
        return true;
    }
    let unsupported = match crate::state::integration::named_pattern(resource) {
        Some(crate::state::integration::CALLBACK_PATTERN) => super::EXPRESS_CALLBACK_UNSUPPORTED,
        Some(
            crate::state::integration::RUN_A_JOB_PATTERN
            | crate::state::integration::RUN_A_JOB_PATTERN_2,
        ) if !crate::state::integration::names_nested_execution(resource) => {
            super::EXPRESS_RUN_A_JOB_UNSUPPORTED
        }
        _ => return false,
    };
    into.push(error(
        SCHEMA_VALIDATION_FAILED,
        at(here, &format!("/{RESOURCE_MEMBER}")),
        // The create-time refusal of an unsupported pattern is rendered the way the
        // service renders it ([`super::express_pattern_diagnostic`]), which is not how
        // the same sentence reads as the cause of a failed execution.
        super::express_pattern_diagnostic(unsupported),
    ));
    true
}

/// What a diagnostic says about an EXPRESS definition whose `Task` state names an
/// activity: that this workflow type does not perform that work.
///
/// RECORDED text, and the WHOLE sentence: the service states the work it does not perform
/// and nothing about the ARN it was handed, so WHICH state named it is what the
/// diagnostic's own location says and no text of the submitted document reaches a caller
/// through this refusal. It is the counterpart of the two sentences an unsupported
/// integration PATTERN is stated with ([`super::EXPRESS_CALLBACK_UNSUPPORTED`],
/// [`super::EXPRESS_RUN_A_JOB_UNSUPPORTED`]): all three are work that waits for an answer
/// from outside the execution.
pub const EXPRESS_ACTIVITY_UNSUPPORTED: &str = "Express state machine does not support Activity ARN";

/// What a diagnostic says about a `Resource` naming work in none of the forms the
/// language defines.
///
/// RECORDED text, and the WHOLE sentence: it is FIXED. The service states that the value
/// it was handed is no resource ARN and nothing else, so the only variable part of the
/// subject built around it is the place the member sits at, which [`Diagnostic::stated`]
/// writes after it. The submitted value is deliberately NOT quoted in it — the recording
/// of a `Task` naming a function by name rather than by ARN carries this sentence alone —
/// so no text of the submitted document reaches a caller through this refusal.
pub const NOT_A_RESOURCE_ARN_MESSAGE: &str = "Value is not a valid resource ARN";

/// What a diagnostic says about a `Resource` whose AWS SDK integration pair names no API
/// of that family.
///
/// RECORDED text (`sfn-create-state-machine-rejects-unknown-aws-sdk-operation#task#2`
/// records `SCHEMA_VALIDATION_FAILED: The resource provided <resource> is not recognized.
/// The value is not a valid resource ARN, or the resource is not available in this
/// region. at <location>` for `arn:aws:states:::aws-sdk:<service>:<action>` naming an
/// action that service does not have): the service states the `Resource` the definition
/// wrote, unquoted, and then the two sentences — one that it is not recognized, one
/// naming the two reasons it may not be. The only value in it is the caller's own
/// `Resource`, clipped by [`echoed`] exactly as every other value a sentence here quotes
/// is.
fn unrecognized_resource_message(resource: &str) -> String {
    format!(
        "The resource provided {} is not recognized. The value is not a valid resource ARN, or \
         the resource is not available in this region.",
        echoed(resource)
    )
}

/// The REQUIRED-PARAMETER and ADMITTED-MEMBER rules of one `Task` state: the request
/// its payload template builds must carry every member the API its `Resource` names
/// cannot be called without, and every field it does carry must name a member that API
/// admits ([`diagnose_unsupported_parameters`]).
///
/// A service integration's unit of work is one API call whose request IS the document the
/// state's payload template builds ([`crate::state::integration`]), so a template that
/// omits a member the invoked operation's model marks `required` describes a request that
/// service could never serve — for any execution's data, since what the template does not
/// write no input can supply. That is a defect in the DEFINITION, and it is reported here,
/// where the document is submitted, rather than left to fail once per execution. Which
/// members those are is the invoked model's own fact, stated per integration
/// ([`crate::state::integration::REQUIRED_PARAMETERS`]); an integration no entry is stated
/// for is judged on nothing, so its definition is created exactly as before.
///
/// A state that declares a template is judged on the members that template carries, and
/// the template read is the one the state's OWN query language builds a request in:
/// `Parameters` for a JSONPath state, `Arguments` for a JSONata one. The other language's
/// member is no request at all there, and that it was written is reported as the field it
/// is. A member written for evaluation (`"<name>.$"`) counts as carried — what it holds is
/// judged by the reference-field rule ([`diagnose_reference_fields`]). A template that is
/// not an object at all builds no request to judge: that it is not one is already reported
/// as the field it is.
///
/// Reported under the code every defect of the language's SCHEMA is reported under
/// ([`SCHEMA_VALIDATION_FAILED`]), ONE diagnostic per member the request owes
/// ([`missing_parameter_message`]) in the order that integration's refusal lists them,
/// each located at the template node that owes it — and a template that owes one is
/// reported for THAT alone, the fields it may not carry at all
/// ([`diagnose_unsupported_parameters`]) being judged only once the request carries every
/// member its call needs.
///
/// A state that declares NO template at all, where the call its `Resource` names cannot
/// be made without members, owes the TEMPLATE rather than any one member of it: nothing
/// writes the request, so no execution's data can carry what the call needs. That one is
/// stated by the sentence the service words a missing template with
/// ([`template_required_message`]) and located at the `Resource` that named the work,
/// which is what decides the request's members.
fn diagnose_task_parameters(
    state: &Map<String, Value>,
    state_type: &str,
    language: &str,
    here: &str,
    resource_reported: bool,
    into: &mut Diagnosis,
) {
    if state_type != "Task" {
        return;
    }
    let Some(resource) = state.get(RESOURCE_MEMBER).and_then(Value::as_str) else {
        return;
    };
    let member = match language {
        JSONATA => ARGUMENTS_MEMBER,
        _ => PARAMETERS_MEMBER,
    };
    let Some(template) = state.get(member).and_then(Value::as_object) else {
        // A member that is THERE and is not an object builds no request to judge: that it
        // is not one is already reported as the field it is. A state that writes none at
        // all owes the template itself, where the call needs members and the work it
        // names was named acceptably.
        let owes_a_template = !state.contains_key(member)
            && !resource_reported
            && crate::state::integration::required_parameters(resource).is_some();
        if owes_a_template {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(here, &format!("/{RESOURCE_MEMBER}")),
                template_required_message(member, resource),
            ));
        }
        return;
    };
    // The members the request OWES are reported FIRST, and a request that does not carry
    // one of them is reported for THAT and nothing else: a template missing what the call
    // cannot be made without describes no request to judge the rest of, which is why a
    // member written in another case earns the missing-member subject rather than both.
    // Only a request carrying every one of them is judged on the fields it may not carry
    // at all ([`diagnose_unsupported_parameters`]).
    if let Some((required, spelling)) = crate::state::integration::required_parameters(resource) {
        // The fields are stated in the order the entry records for that integration,
        // which is the order its refusal states them in
        // ([`crate::state::integration::RequiredParameters::members`]).
        let owed: Vec<String> = required
            .members
            .iter()
            .filter(|member| {
                !crate::state::integration::RequiredParameters::carried(
                    template, member, spelling,
                )
            })
            .map(|member| crate::state::integration::RequiredParameters::field(member))
            .collect();
        if !owed.is_empty() {
            for field in owed {
                into.push(error(
                    SCHEMA_VALIDATION_FAILED,
                    at(here, &format!("/{member}")),
                    missing_parameter_message(&field),
                ));
            }
            return;
        }
    }
    diagnose_unsupported_parameters(template, resource, member, here, into);
}

/// The CONNECTION-REFERENCE rule of one HTTP Task: the request its payload template
/// describes names EXACTLY ONE EventBridge connection, through exactly one of the two
/// members that name one, and the member it names it through carries the connection's
/// ARN.
///
/// This service's own HTTP Task (`arn:aws:states:::http:invoke`,
/// [`crate::state::integration::names_the_http_task`]) performs one HTTP request, and the
/// connection it names is what AUTHORIZES that request: "defines the authorization type
/// and credentials to use for authorization with an API destination HTTP endpoint"
/// (`CreateConnection`). A template that names no connection describes a request with no
/// authorization to make it under, one that names a connection block without the ARN of a
/// connection names none either, and one that names BOTH blocks has not said which of the
/// two connections authorizes the request — none of which any execution's data can
/// supply, since what the template does not write no input writes for it. Each is
/// therefore a defect of the DEFINITION, reported here, where the document is submitted,
/// rather than left to fail once per execution — exactly as a request omitting a member
/// the invoked operation requires is ([`diagnose_task_parameters`]).
///
/// Only a state that DECLARES a payload template is judged, and only the one its own
/// query language builds a request in, for the reason [`diagnose_task_parameters`] states:
/// a `Task` with none passes its effective input on as the request, and what that input
/// carries is an execution's own data. A member written for EVALUATION (`"<name>.$"`)
/// counts as carried, and what it then holds is judged where the request is made
/// ([`crate::state::http_task`]) — the only path by which such a task can still reach an
/// execution naming no connection.
///
/// Reported under the code every defect of the language's SCHEMA is reported under
/// ([`SCHEMA_VALIDATION_FAILED`]), located at the template that owes the member, and at
/// the connection block itself for the ARN that block owes.
fn diagnose_http_task_connection(
    state: &Map<String, Value>,
    state_type: &str,
    language: &str,
    here: &str,
    into: &mut Diagnosis,
) {
    if state_type != "Task" {
        return;
    }
    let Some(resource) = state.get(RESOURCE_MEMBER).and_then(Value::as_str) else {
        return;
    };
    if !crate::state::integration::names_the_http_task(resource) {
        return;
    }
    let member = match language {
        JSONATA => ARGUMENTS_MEMBER,
        _ => PARAMETERS_MEMBER,
    };
    let Some(template) = state.get(member).and_then(Value::as_object) else {
        return;
    };
    let at_template = nested_at(here, format_args!("/{member}"));
    let named: Vec<&str> = crate::state::http_task::CONNECTION_MEMBERS
        .iter()
        .copied()
        .filter(|block| declares(template, block))
        .collect();
    match named.as_slice() {
        // The one block that names the connection: it carries the ARN of one. The field
        // the request owes is named relative to the TEMPLATE it is a field of — the
        // member and the ARN under it — which is where every subject about this request
        // is located.
        [block] => {
            let Some(carried) = template.get(*block).and_then(Value::as_object) else {
                // The block itself is written for evaluation, or is not an object at all:
                // what it holds is an execution's own data, which the field rule has
                // already reported if it is not a document at all.
                return;
            };
            if declares(carried, crate::state::http_task::CONNECTION_ARN_MEMBER) {
                return;
            }
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(&at_template, ""),
                missing_parameter_message(&connection_arn_field(block)),
            ));
        }
        // NEITHER: the request owes the member the service states first, and the pair it
        // states the alternative between — two subjects, the group's own and the member's,
        // exactly as the service reports both.
        [] => {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(&at_template, ""),
                exactly_one_of_fields_message(crate::state::http_task::CONNECTION_MEMBERS),
            ));
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(&at_template, ""),
                missing_parameter_message(&connection_arn_field(
                    crate::state::http_task::INVOCATION_CONFIG_MEMBER,
                )),
            ));
        }
        _ => into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(&at_template, ""),
            fields_cannot_be_used_together_message(crate::state::http_task::CONNECTION_MEMBERS),
        )),
    }
}

/// The field of a request a connection reference's ARN IS, named relative to the payload
/// template it is a field of: the member that names the connection and the ARN under it.
///
/// A subject about this request is located at the TEMPLATE and names its field from there,
/// which for a field nested inside the template is the path to it.
fn connection_arn_field(block: &str) -> String {
    format!(
        "{block}.{}",
        crate::state::http_task::CONNECTION_ARN_MEMBER
    )
}

/// Whether `template` DECLARES `member`: the member itself, or the `"<name>.$"` the
/// language writes a member whose value is EVALUATED under, which is the same reading
/// [`diagnose_task_parameters`] takes of a member a request owes.
fn declares(template: &Map<String, Value>, member: &str) -> bool {
    template.contains_key(member) || template.contains_key(&format!("{member}.$"))
}

/// The ADMITTED-MEMBER rule of one `Task` state's payload template: every field of the
/// request it builds names a member the invoked API admits, and a field that is a near
/// miss of one of them is that member mistyped, which the refusal says.
///
/// Which members a request may carry is the invoked operation's own fact, stated per
/// integration ([`crate::state::integration::ADMITTED_PARAMETERS`]) because the Amazon
/// States Language declares the SHAPE of a payload template and leaves the names in it to
/// whatever the template is a request for: the admitted set at this position is not the
/// language's but the integration's. The set is CLOSED, exactly as the language's own sets
/// are — a field naming no member of the operation's input describes a request that
/// service could never serve, whatever an execution's data turns out to be — so each such
/// field is reported on its own ([`unsupported_parameter_message`], which names the member
/// a near miss of one was meant to be), located at the template that carries it.
///
/// An integration no set is stated for is judged on nothing, so its definition is created
/// exactly as before and every field of its request is judged by the service the call is
/// made to. Which SPELLINGS of a member a field may use is the integration FAMILY's own
/// fact ([`crate::state::integration::Spelling`]): the optimized family's parameters are
/// the integration's own convention, so a member written in another case there names no
/// member of the request and is reported as the field it is, while the AWS SDK family's
/// are an SDK request a client wrote and admit that SDK's own spelling beside it. Only
/// the template's own members are judged: what a member CARRIES is that member's own
/// shape in the invoked model, which this service does not state.
fn diagnose_unsupported_parameters(
    template: &Map<String, Value>,
    resource: &str,
    member: &str,
    here: &str,
    into: &mut Diagnosis,
) {
    let Some((admitted, spelling)) = crate::state::integration::admitted_parameters(resource)
    else {
        return;
    };
    let spelled = admitted.spellings(spelling);
    let declared: Vec<&str> = spelled.iter().map(String::as_str).collect();
    let at_template = nested_at(here, format_args!("/{member}"));
    for field in into.order().names(&at_template, template) {
        if admitted.admits(field, spelling) {
            continue;
        }
        into.push(error(
            SCHEMA_VALIDATION_FAILED,
            at(&at_template, ""),
            unsupported_parameter_message(field, &declared),
        ));
    }
}

/// What a diagnostic says about a field of an integration's request that names no member
/// the invoked API admits: the field, that this service does not support it, and — where
/// the field is a NEAR MISS of a member — the member it was meant to be.
///
/// RECORDED text, down to the quoting of each half: the field is named as this layer
/// names it and the member suggested as the hint spells it. It is told from the sentence
/// the language's OWN closed sets are reported with ([`field_not_supported_message`],
/// which is about a field of the Amazon States Language's schema): this one is about a
/// field of a REQUEST the definition builds for another service's API, which is not a
/// field of the language at all.
///
/// The field is the caller's own JSON key, so it is clipped by [`echoed`] like every
/// other caller value a diagnostic quotes; the member suggested is the invoked model's
/// own name.
fn unsupported_parameter_message(field: &str, declared: &[&str]) -> String {
    let stated = format!(
        "The field \"{}\" is not supported by Step Functions",
        echoed(field)
    );
    match near_miss(field, declared) {
        Some(meant) => format!("{stated}. Did you mean '{meant}'?"),
        None => stated,
    }
}

/// What a schema diagnostic says about a member the invoked API requires and the request
/// does not carry: the field, quoted, and that it is owed.
///
/// RECORDED text — the sentence the refusal states about such a field, word for word. It
/// is told from the one a schema OBJECT's own required fields are reported with
/// ([`required_fields_message`], which lists them together): this is one field of a
/// REQUEST, and the service names each of them on its own.
fn missing_parameter_message(field: &str) -> String {
    format!("The field '{field}' is required but was missing")
}

/// What a schema diagnostic says about a `Task` state that writes no payload template at
/// all for a call that cannot be made without members: the member the state's own query
/// language builds that request in, and the `Resource` whose call decides which members
/// it owes.
///
/// RECORDED text for a JSONPath state, whose request is built in `Parameters`; a JSONata
/// state is told the member IT builds a request in, since that is the field such a state
/// would have to write. The ARN is the caller's own value and is clipped by
/// [`echoed_arn`], the bound every value naming a resource is quoted through.
fn template_required_message(member: &str, resource: &str) -> String {
    format!(
        "{member} field is required for resource ARN: {}",
        echoed_arn(resource)
    )
}

/// The ALTERNATIVE-field rule of one state: of a group of fields the language declares
/// as alternatives ([`EXCLUSIVE_FIELD_GROUPS`]), a state carries exactly one where the
/// language requires the group, and at most one everywhere else.
///
/// The diagnostic is located at the STATE rather than at any one field: the state is
/// what carries one field too many or none at all, and no single field of the group is
/// the one to remove or the one to add — which is why both sentences name the whole
/// group ([`one_of_fields_message`], [`one_of_group_message`]).
///
/// A field is counted as DECLARED where the state writes the member at all, whatever
/// it wrote in it: the language gives each of these fields one admitted form — `"End"`
/// is only ever `true` — so a state that writes the member has declared the thing the
/// group is about there.
fn diagnose_exclusive_fields(
    state: &Map<String, Value>,
    state_type: &str,
    here: &str,
    into: &mut Diagnosis,
) {
    let declared = state_fields(state_type);
    for group in EXCLUSIVE_FIELD_GROUPS {
        // A group whose fields the type does not declare says nothing about a state of
        // that type: such a field earns the unsupported-field diagnostic instead.
        if !group.fields.iter().all(|field| declared.contains(field)) {
            continue;
        }
        let carried = group
            .fields
            .iter()
            .filter(|field| state.contains_key(**field))
            .count();
        let broken = match carried {
            0 if group.required => one_of_group_message(group.fields),
            carried if carried > 1 => one_of_fields_message(group.fields),
            _ => continue,
        };
        into.push(error(SCHEMA_VALIDATION_FAILED, at(here, ""), broken));
    }
}

/// The `Retry` and `Catch` rules of one state: what the language requires of the
/// retriers and catchers a state of this type declares — the fields each entry owes
/// and may carry, the errors it takes over, and the bounds the language documents for
/// a retrier's own figures.
///
/// A member the type does not declare at all is not judged here: that it is there is
/// already reported ([`state_fields`]), and what it holds says nothing more about a
/// definition whose state cannot carry it.
fn diagnose_error_handlers(
    state: &Map<String, Value>,
    state_type: &str,
    here: &str,
    into: &mut Diagnosis,
) {
    for member in [RETRY_MEMBER, CATCH_MEMBER] {
        if !state_fields(state_type).contains(&member) {
            continue;
        }
        let (fields, required) = if member == CATCH_MEMBER {
            (CATCHER_FIELDS, CATCHER_REQUIRED_FIELDS)
        } else {
            (RETRIER_FIELDS, RETRIER_REQUIRED_FIELDS)
        };
        let Some(declared) = state.get(member) else {
            continue;
        };
        // The member holds a LIST of entries, so a value that is not one carries no
        // entry to judge: it is reported as the member it is instead.
        let Some(entries) = declared.as_array() else {
            into.push(error(
                SCHEMA_VALIDATION_FAILED,
                at(here, &format!("/{member}")),
                array_member_message(member),
            ));
            continue;
        };
        for (index, entry) in entries.iter().enumerate() {
            let at_entry = element_at(here, member, index);
            let Some(entry) = entry.as_object() else {
                into.push(error(
                    SCHEMA_VALIDATION_FAILED,
                    at(&at_entry, ""),
                    entry_object_message(member),
                ));
                continue;
            };
            // An entry of either array is an object the language declares a closed set
            // of fields on, reported exactly as a state machine object's and a state's
            // are: the fields it owes together, each field outside the set on its own,
            // both located at the ENTRY the fields belong to.
            let missing: Vec<&str> = required
                .iter()
                .copied()
                .filter(|field| !entry.contains_key(*field))
                .collect();
            if !missing.is_empty() {
                into.push(error(
                    SCHEMA_VALIDATION_FAILED,
                    at(&at_entry, ""),
                    required_fields_message(&missing),
                ));
            }
            for field in into.order().names(&at_entry, entry) {
                if !fields.contains(&field.as_str()) {
                    into.push(error(
                        SCHEMA_VALIDATION_FAILED,
                        at(&at_entry, ""),
                        unsupported_field_message(field, fields),
                    ));
                }
            }
            // `ErrorEquals` names the errors the entry takes over, so what it holds is
            // a non-empty list of error NAMES: a list that is neither is reported at
            // the member, and one name that is not a string at that name's own
            // position. The checks below it are about OTHER members of the same entry,
            // so what this one has nothing left to say about leaves the block rather
            // than the entry.
            'error_equals: {
                let Some(declared) = entry.get(ERROR_EQUALS_MEMBER) else {
                    break 'error_equals;
                };
                let array = nested_at(&at_entry, format_args!("/{ERROR_EQUALS_MEMBER}"));
                let Some(names) = declared.as_array() else {
                    into.push(error(
                        SCHEMA_VALIDATION_FAILED,
                        at(&array, ""),
                        array_member_message(ERROR_EQUALS_MEMBER),
                    ));
                    break 'error_equals;
                };
                if names.is_empty() {
                    diagnose_empty_value(true, &array, into);
                }
                for (position, name) in names.iter().enumerate() {
                    if !name.is_string() {
                        into.push(error(
                            SCHEMA_VALIDATION_FAILED,
                            at(&indexed_at(&array, position), ""),
                            ERROR_NAME_MESSAGE,
                        ));
                    }
                }
                // `States.ALL` matches every error there is, so the language admits it
                // only as the ONE entry of the list it is named in, and only in the LAST
                // entry of the array that holds that list: a name beside it, and an entry
                // after it, can never decide anything. Each entry that names it outside
                // those two positions is reported at the name itself, which is what the
                // caller has to move.
                if names.len() < 2 && index + 1 == entries.len() {
                    break 'error_equals;
                }
                for (position, name) in names.iter().enumerate() {
                    if name.as_str() == Some(ALL_ERRORS) {
                        into.push(error(
                            SCHEMA_VALIDATION_FAILED,
                            at(&indexed_at(&array, position), ""),
                            ALL_ERRORS_ALONE_MESSAGE,
                        ));
                    }
                }
            }
            // A retrier's own figures carry NUMBERS the language bounds, so one the
            // definition wrote outside its bound is a schema error of this entry,
            // reported at the figure itself ([`RETRIER_FIGURES`], judged by the one
            // checker every bounded figure of a definition is judged by). Each is
            // judged only where the entry DECLARES it: a catcher carries none of them,
            // and one written there is reported as the unsupported field it is above
            // rather than twice.
            diagnose_figures(entry, RETRIER_FIGURES, fields, &at_entry, into);
            // And a retrier figure the entry wrote as something OTHER than a number
            // carries no figure at all, which the bound checker above has nothing to say
            // about: the language declares each of them as a number in BOTH query
            // languages — a retrier takes no JSONata expression — so a value of another
            // type is a schema error of this entry ([`diagnose_figure_types`]).
            diagnose_figure_types(entry, RETRIER_FIGURES, fields, &at_entry, into);
            // And its `JitterStrategy` names one of the two strategies the language
            // has, judged by the one checker every named-value field is judged by
            // ([`NAMED_VALUE_FIELDS`]) and only where the entry declares it — a catcher
            // declares none of these fields.
            diagnose_named_values(entry, fields, &at_entry, into);
            // And the PATHS the entry writes — the reference path a catcher places the
            // error output at — judged by the one checker every path of a definition is
            // judged by and only where the entry declares it: a retrier declares none of
            // these fields.
            diagnose_reference_paths(entry, fields, &at_entry, into);
        }
    }
}

/// Whether `text` reads as a JSONPath: every path the language takes starts at the
/// state's data (`$`) or at the context object (`$$`).
fn looks_like_a_path(text: &str) -> bool {
    text.starts_with('$')
}

/// The REFERENCE-FIELD rule of one object a JSONPath state declares: a member whose
/// name ends in `.$` is READ from the state's data, so what it holds is a path or an
/// invocation of an intrinsic function and never a literal.
///
/// "To use a path in a payload template, the field name must end with `.$`" — the
/// suffix is how the language says the value is to be EVALUATED, so a member carrying
/// it and holding anything else (a plain string, a number, an object) asks for an
/// evaluation of something that is not an expression, which no run could perform. It is
/// the mirror of the [`NO_DOLLAR`] warning, and an ERROR for the reason that one is
/// not: there the field is used as the literal it is, here there is nothing to use.
///
/// The whole object is walked, so a reference field nested inside a payload template is
/// judged exactly as a top-level one is; the walk is
/// ITERATIVE and drains its queue from the FRONT, so the fields are judged in the order
/// the definition writes them, and every path is built through [`nested_at`], like every
/// other walk here.
///
/// WHERE such a diagnostic sits is the object that CARRIES the field — the payload
/// template or the assignment block itself for a field written at its top level, and the
/// nested member for a field written inside one — and not the field: the field whose value
/// could not be read is named by the MESSAGE, and the place is the node of the document
/// that holds it. A client that resolves the location against the document it submitted
/// therefore reaches the object to look in, and the field the message names says which
/// member of that object to correct.
fn diagnose_reference_fields(declared: &Value, at_object: &str, into: &mut Diagnosis) {
    let mut pending: ::std::collections::VecDeque<(String, &Value)> =
        ::std::collections::VecDeque::from([(at_object.to_string(), declared)]);
    while let Some((path, value)) = pending.pop_front() {
        match value {
            Value::Object(members) => {
                for (member, value) in into.order().members(&path, members) {
                    let here = nested_at(&path, format_args!("/{}", echoed(member)));
                    let reads_a_path = member.ends_with(".$");
                    if reads_a_path && !value.as_str().is_some_and(reads_as_an_expression) {
                        into.push(error(
                            SCHEMA_VALIDATION_FAILED,
                            at(&path, ""),
                            reference_field_message(member),
                        ));
                        continue;
                    }
                    if !reads_a_path {
                        pending.push_back((here, value));
                    }
                }
            }
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    pending.push_back((indexed_at(&path, index), item));
                }
            }
            _ => {}
        }
    }
}

/// What a schema diagnostic says about such a field: the field, and the two things its
/// value may be.
///
/// RECORDED text — the sentence the refusal states around the field, word for word. The
/// field is the caller's own JSON key, so it is clipped by [`echoed`] like every other
/// caller value a diagnostic quotes.
fn reference_field_message(field: &str) -> String {
    format!(
        "The value for the field '{}' must be a valid JSONPath or a valid intrinsic function \
         call",
        echoed(field)
    )
}

/// Whether `text` is written as something the language EVALUATES: a reference path, or
/// an invocation of an intrinsic function a definition may carry.
///
/// The two forms the language spells an evaluated value in: a path starts at the
/// state's data, at a variable or at the context object and is written in segments the
/// service follows ([`super::parses_as_a_path`]), and every intrinsic the language
/// defines is named `States.<Name>`. An invocation is judged by the rules
/// of its own grammar that hold whatever the state's data turns out to be — that the
/// text reads as a CALL at all (a named function, an argument list that opens and
/// closes, quoting that terminates), how many functions it nests, and the forms its
/// arguments are written in ([`super::intrinsics::admissible_intrinsic_call`]), so text
/// that merely opens with the prefix of an intrinsic is neither of the two forms and is
/// reported where it is submitted. Everything else about it — whether its name is a
/// function this service carries, whether it was handed the arguments that function
/// takes — is not decided here: that is what evaluating it answers, and a definition
/// carrying such an invocation is created and fails at the state that evaluates it.
fn reads_as_an_expression(text: &str) -> bool {
    if looks_like_a_path(text) {
        // A path is READ rather than recognized by its first mark: the language's own
        // reading of one ([`super::parses_as_a_path`]) is what decides, so text that
        // merely opens with the mark and names no node of any document is reported where
        // it is submitted, exactly as text that opens with an intrinsic's prefix and
        // reads as no call is.
        return super::parses_as_a_path(text);
    }
    text.starts_with(INTRINSIC_PREFIX) && super::intrinsics::admissible_intrinsic_call(text)
}

/// What every intrinsic function the Amazon States Language defines is named with,
/// which is the name the evaluator reads one by ([`super::intrinsics`]).
const INTRINSIC_PREFIX: &str = super::intrinsics::INTRINSIC_NAME_PREFIX;

/// Whether `text` reads as an intrinsic-function invocation, which the language
/// spells `States.<Name>(<arguments>)`.
fn looks_like_an_intrinsic(text: &str) -> bool {
    text.starts_with(INTRINSIC_PREFIX) && text.contains('(') && text.ends_with(')')
}

/// One transition a state declares: where it goes, where in the state the member that
/// names it sits, and WHICH of the state's assignment blocks runs on the way there.
pub(super) struct Transition {
    pub(super) target: String,
    /// The path from the state to the member naming the target.
    path: String,
    /// Which block of the state's assignments the language evaluates on the way along
    /// this transition.
    assigns: AssignedOnTheWay,
}

/// Which of a state's assignment blocks runs on the way along one of its transitions.
///
/// A state declares its assignments in three positions and the position decides WHEN
/// they run, so which of them a state the transition leads to can count on is a fact
/// about the transition rather than about the state: the state's own `Assign` runs when
/// its work COMPLETED, a `Catch` catcher's instead where the work failed and that
/// catcher took over, and a `Choice` rule's for the ONE rule that matched.
#[derive(Clone, Copy)]
enum AssignedOnTheWay {
    /// The state's own `Assign`.
    Own,
    /// The `Assign` of the `Catch` catcher at that index.
    Catcher(usize),
    /// The `Assign` of the `Choice` rule at that index.
    ChoiceRule(usize),
}

/// Every transition `state` declares, in the order the members that name them are
/// judged: its own `Next`, the `Default` of a `Choice`, each `Choice` rule's own
/// `Next`, and each `Catch` catcher's `Next`.
///
/// ONE enumeration, read both by the diagnostic that resolves a target against the
/// enclosing `States` map and by the state graph the variable-scope analysis walks, so
/// the two cannot disagree about where a state can go.
///
/// Linear in the state's own size, which the modelled `Definition` (1 MiB) bounds, so
/// the list this builds is bounded by the request exactly as the state is.
pub(super) fn transitions(state: &Map<String, Value>) -> Vec<Transition> {
    let mut transitions = Vec::new();
    for member in ["Next", "Default"] {
        if let Some(target) = state.get(member).and_then(Value::as_str) {
            transitions.push(Transition {
                target: target.to_string(),
                path: format!("/{member}"),
                assigns: AssignedOnTheWay::Own,
            });
        }
    }
    for (member, from_choices) in [(CHOICES_MEMBER, true), (CATCH_MEMBER, false)] {
        let entries = state
            .get(member)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for (index, entry) in entries.iter().enumerate() {
            if let Some(target) = entry.get("Next").and_then(Value::as_str) {
                transitions.push(Transition {
                    target: target.to_string(),
                    path: nested_at(&element_at("", member, index), "/Next"),
                    assigns: match from_choices {
                        true => AssignedOnTheWay::ChoiceRule(index),
                        false => AssignedOnTheWay::Catcher(index),
                    },
                });
            }
        }
    }
    transitions
}

/// The states `state` can transition to, however it names them: what the lone state
/// of a [`super::validate_single_state`] has declared beside it.
pub(super) fn transition_targets(state: &Value) -> Vec<String> {
    state
        .as_object()
        .map(|state| {
            transitions(state)
                .into_iter()
                .map(|transition| transition.target)
                .collect()
        })
        .unwrap_or_default()
}
