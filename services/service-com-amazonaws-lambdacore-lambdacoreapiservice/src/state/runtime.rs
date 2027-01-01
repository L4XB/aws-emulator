// SPDX-License-Identifier: CC0-1.0

//! The customer-managed RUNTIME tree this control plane's second resource family is made
//! of, as this emulator persists it.
//!
//! `CreateRuntime` mints "a resource providing a centrally managed execution environment
//! for your Lambda functions", and that runtime "is the parent of the runtime version and
//! runtime alias child resources": a runtime version "defines the function execution
//! environment by referencing a container image" and is immutable but for its release
//! notes, and a runtime alias "is a named pointer to a runtime version". The records below
//! are the ONE copy of that tree every runtime handler reads and writes, plus the three
//! projections the model asks for (`RuntimeInfo`, `RuntimeVersionInfo`,
//! `RuntimeAliasInfo`).
//!
//! The lifecycle the three resources share is a SCHEDULED deletion: each `Delete…`
//! "schedules" its resource, which "enter[s] the `PENDING_DELETION` state and can be
//! restored during the scheduled deletion window", `RestoreRuntime` "cancels a pending
//! scheduled deletion, returning the resource to the `ACTIVE` state", and once the window
//! runs out the resource moves to `DELETING`, from which it "can no longer be restored".
//! Nothing sleeps: the instant each of those transitions falls due is stored on the record
//! and materialised by whichever later call reports it ([`Runtime::settle`]), so the
//! outcome is owed whether or not anybody calls.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use super::{
    invalid_parameter, settles_at, state_in_words, PendingChange, PendingTransition,
    DELETION_COMPLETES_AFTER,
};
use crate::ops::types::{
    Compatibility, InvalidParameterValueException, ResourceConflictException,
    ResourceNotFoundException, RuntimeAliasInfo, RuntimeInfo, RuntimeReleaseLifecycle,
    RuntimeVersionInfo, ServiceQuotaExceededException,
};

/// `RuntimeState$ACTIVE` — "the runtime is active and available for use". The same spelling
/// is `RuntimeVersionState$ACTIVE` and `RuntimeAliasState$ACTIVE`, each documented the same
/// way, so one constant serves the three enums.
pub const STATE_ACTIVE: &str = "ACTIVE";
/// `RuntimeState$PENDING_DELETION` — "scheduled for deletion. It can be restored to ACTIVE
/// state until the date and time specified in `PendingDeletionAt`". Declared identically by
/// `RuntimeVersionState` and `RuntimeAliasState`.
pub const STATE_PENDING_DELETION: &str = "PENDING_DELETION";
/// `RuntimeState$DELETING` — "being deleted and can no longer be restored". Declared
/// identically by `RuntimeVersionState` and `RuntimeAliasState`.
pub const STATE_DELETING: &str = "DELETING";
/// `RuntimeState$FAILED` — "the runtime deletion failed to complete because the runtime's
/// versions were not removed in time. The runtime is no longer scheduled for deletion."
pub const STATE_FAILED: &str = "FAILED";
/// `RuntimeVersionState$CREATING` — "the runtime version is being created". Declared
/// identically by `RuntimeAliasState`.
pub const STATE_CREATING: &str = "CREATING";
/// `RuntimeAliasState$UPDATING` — "being updated to point to a new runtime version".
pub const STATE_UPDATING: &str = "UPDATING";

/// `RuntimeReleaseState$DEPRECATED` — "the runtime is deprecated".
pub const RELEASE_STATE_DEPRECATED: &str = "DEPRECATED";

/// How many runtimes the store holds before `CreateRuntime` refuses with the modelled
/// `ServiceQuotaExceededException` ("the request would exceed a service quota for your
/// account").
///
/// AWS publishes an adjustable per-account quota and this emulator models neither Service
/// Quotas nor an account's adjustments, so this is the emulator's OWN bound on the store
/// rather than a claim about any account's limit. It is far above any workflow an emulator
/// serves, and it is what stops the state growing without end.
pub const RUNTIME_QUOTA: usize = 1_000;

/// How many versions, and how many aliases, one runtime holds before `CreateRuntimeVersion`
/// / `CreateRuntimeAlias` refuse with that same modelled quota error. The emulator's own
/// bound, for the same reason as [`RUNTIME_QUOTA`].
pub const CHILDREN_PER_RUNTIME_QUOTA: usize = 100;

/// The largest page the runtime listings serve, and the page they serve when the request
/// names no `MaxResults`.
///
/// `MaxResults` is modelled `@range(min: 1, max: 100)` on all three listings and the lists
/// they fill (`RuntimeList`, `RuntimeVersionList`, `RuntimeAliasList`) declare no length
/// bound of their own, so the most one response can carry is what `MaxResults` admits.
pub const RUNTIME_PAGE_LIMIT: i32 = 100;

/// The waiting period a scheduled deletion gets when the request names none.
///
/// `RecoveryWindowInDays` is "optional. The waiting period, in days (7-30), before the
/// runtime is permanently deleted", and the model declares no default for it, so this is the
/// emulator's own choice: the longest window the parameter admits, which is the one that
/// discards least. A window the request DID name keeps the value it asked for
/// ([`recovery_window`]).
pub const DEFAULT_RECOVERY_WINDOW_IN_DAYS: i32 = 30;

/// Seconds in one of those days.
const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

/// How long a scheduled deletion waits before it executes: the `RecoveryWindowInDays` the
/// request asked for, or [`DEFAULT_RECOVERY_WINDOW_IN_DAYS`] when it named none.
///
/// The boundary validator refused anything outside the modelled `@range(min: 7, max: 30)`
/// before a handler ran, so the only case left is an absent value.
pub fn recovery_window(days: Option<i32>) -> Duration {
    let days = days.unwrap_or(DEFAULT_RECOVERY_WINDOW_IN_DAYS);
    Duration::from_secs(u64::try_from(days).unwrap_or(0).saturating_mul(SECONDS_PER_DAY))
}

/// How many digits of the fractional second a `RuntimeTimestamp` carries: the MILLISECOND
/// field, which is the precision this control plane reports an instant at ([`timestamp`]).
const SUBSECOND_DIGITS: u32 = 3;

/// The time-zone designator a `RuntimeTimestamp` carries: `Z`, the UTC designator of the
/// ISO-8601 / RFC 3339 instant every answer of this tree writes ([`timestamp`]).
const UTC_DESIGNATOR: &str = "Z";

/// How many digits a nanosecond field holds, which is the whole fractional second
/// [`SUBSECOND_DIGITS`] takes its field out of.
const NANOSECOND_DIGITS: u32 = 9;

/// `at` as a `RuntimeTimestamp`: "a timestamp, represented as a string".
///
/// The shape is a plain `string` with no `@timestampFormat` to read a rendering off, so what
/// this control plane's OWN answers for such a member carry decides the form: the ISO-8601 /
/// RFC 3339 instant in UTC written to the MILLISECOND — `yyyy-MM-dd'T'HH:mm:ss.SSSZ`, a fixed
/// 24 characters — which is the one pattern a client parses every instant of this API with.
/// The date library's own date-time rendering is not that form: handed a `SystemTime` it
/// writes out the whole fractional second it was given, six digits of it for an instant read
/// off this host's clock, which is a precision no answer of this API reports.
///
/// The fractional field is TRUNCATED to that width and written at exactly that many digits,
/// so two instants this service reports compare as strings the way they compare as instants;
/// trimming trailing zeros instead would make one rendering a PREFIX of another (`…:43.8`
/// against `…:43.848`) and so reverse their order under a string comparison, and a caller
/// reading such a member twice has only the string to order them by. Well inside the modelled
/// `@length(min: 1, max: 64)`.
pub fn timestamp(at: SystemTime) -> String {
    let instant = ::aws_smithy_types::DateTime::from(at);
    // The calendar is the date library's, asked for the whole second alone so that nothing
    // here spells out a fractional field it would then have to take apart again.
    let seconds = ::aws_smithy_types::DateTime::from_secs(instant.secs())
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default();
    let width = SUBSECOND_DIGITS as usize;
    let fraction =
        u64::from(instant.subsec_nanos()) / 10_u64.pow(NANOSECOND_DIGITS - SUBSECOND_DIGITS);
    format!(
        "{}.{fraction:0width$}{UTC_DESIGNATOR}",
        seconds.trim_end_matches(UTC_DESIGNATOR)
    )
}

/// How many characters a `RuntimeLifecycleDate` has: "a UTC calendar date, yyyy-mm-dd".
const LIFECYCLE_DATE_LENGTH: usize = 10;

/// Today's UTC calendar date, in the `yyyy-mm-dd` form `RuntimeLifecycleDate` declares.
///
/// Read off the same rendering [`timestamp`] produces, whose leading `yyyy-mm-dd` IS the UTC
/// calendar date of the instant; two dates in that form compare as strings exactly as they
/// compare as dates, which is what the lifecycle rules below are stated over.
pub fn today(now: SystemTime) -> String {
    let mut rendered = timestamp(now);
    rendered.truncate(LIFECYCLE_DATE_LENGTH);
    rendered
}

/// The resource part of a runtime's ARN, which `RuntimeArn` writes as
/// `runtime/<RuntimeName>`, optionally followed by `/version/<name>` or `/alias/<name>`.
const ARN_RESOURCE_TYPE: &str = "runtime";

/// What tells a `RuntimeIdentifier` that IS an ARN from one that is a bare `RuntimeName`:
/// the ARN form is `arn:…:<account>:runtime/<name>` and a `RuntimeName` is
/// `[a-z0-9][a-z0-9_.-]*[a-z0-9]`, which carries neither a colon nor a slash.
const ARN_RESOURCE_INFIX: &str = ":runtime/";

/// The unqualified ARN of the runtime named `name`, in `region`.
pub fn runtime_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn("lambda", region, &format!("{ARN_RESOURCE_TYPE}/{name}"))
}

/// The ARN of version `version` of the runtime whose own ARN is `runtime_arn`:
/// `RuntimeArn`'s expression writes a child as `<runtime ARN>/(version|alias)/<name>`.
pub fn version_arn(runtime_arn: &str, version: &str) -> String {
    format!("{runtime_arn}/version/{version}")
}

/// The ARN of the alias `alias` of the runtime whose own ARN is `runtime_arn`.
pub fn alias_arn(runtime_arn: &str, alias: &str) -> String {
    format!("{runtime_arn}/alias/{alias}")
}

/// The runtime a `RuntimeIdentifier` names: "this can be either the runtime name or the
/// fully qualified runtime ARN", so an ARN contributes the resource part after
/// `:runtime/` and a bare value is the name already.
pub fn runtime_name_of(identifier: &str) -> &str {
    match identifier.split_once(ARN_RESOURCE_INFIX) {
        Some((_, name)) => name,
        None => identifier,
    }
}

/// Whether `identifier` is a runtime ARN of an account other than the caller's.
///
/// An account id is part of an ARN, so an ARN naming another account addresses a resource
/// this caller has no access to — an authorization refusal
/// ([`crate::state::identifier::CROSS_ACCOUNT_DENIED`]) and not an existence answer, decided
/// before the store is read so the answer says nothing about what this account holds. The
/// ARN is read through the tree's ONE ARN parse, and a bare `RuntimeName` parses as no ARN
/// at all.
pub fn names_another_account(identifier: &str) -> bool {
    ::service_common::arn::parse_of(identifier, "lambda")
        .is_some_and(|parsed| parsed.account != ::engine::emulator_account_id())
}

/// Which of the three resources of the tree a refusal is about: what the service calls it in
/// a sentence, at its start and in the plural.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeResource {
    /// The parent: `CreateRuntime`'s "customer-managed runtime".
    Runtime,
    /// `CreateRuntimeVersion`'s "runtime version".
    Version,
    /// `CreateRuntimeAlias`'s "runtime alias".
    Alias,
}

impl RuntimeResource {
    /// The resource's name as a sentence STARTS with it.
    pub fn sentence_start(self) -> &'static str {
        match self {
            Self::Runtime => "Runtime",
            Self::Version => "Runtime version",
            Self::Alias => "Runtime alias",
        }
    }

    /// More than one of them.
    pub fn plural(self) -> &'static str {
        match self {
            Self::Runtime => "runtimes",
            Self::Version => "runtime versions",
            Self::Alias => "runtime aliases",
        }
    }
}

/// The `ResourceNotFoundException` payload stating `message` and nothing else.
///
/// The sentence a not-found refusal carries belongs to the OPERATION that refused and to the
/// branch of it that could not resolve its target: the service words each of them itself, so
/// an operation whose wording this emulator knows states that wording through here
/// ([`CREATE_RUNTIME_ALIAS_RUNTIME_ABSENT`] and the constants beside it), and one whose
/// wording it does not know falls back to this tree's shared sentence ([`not_found`]). The
/// connector family of this same service already words one refusal two ways for the same
/// reason ([`crate::state::connector_not_found_naming_the_identifier`]).
pub fn not_found_stating(message: impl Into<String>) -> ResourceNotFoundException {
    ResourceNotFoundException {
        // `Type` is "the exception type", a value no documented rule gives for this class, so
        // it is left unset rather than invented — as it is for every not-found this service
        // answers.
        r#type: None,
        message: Some(message.into()),
    }
}

/// What `CreateRuntimeAlias` states when its `RuntimeName` names no runtime of this account
/// and Region: this operation's own fixed sentence, ending in the exclamation mark the
/// service ends it with.
pub const CREATE_RUNTIME_ALIAS_RUNTIME_ABSENT: &str = "Runtime does not exist!";

/// What `CreateRuntimeVersion` states when the runtime its `RuntimeName` names cannot take a
/// new version: one fixed sentence naming the call that could not be served and both
/// conditions that stop it — the runtime is not there, or it is there and not active.
pub const CREATE_RUNTIME_VERSION_RUNTIME_UNUSABLE: &str =
    "Could not create version! Runtime does not exist or is not active.";

/// What `DeleteRuntimeVersion` states for a runtime version it cannot resolve, whether the
/// version is absent under a runtime this account holds or its runtime is absent as well:
/// the resource this call addresses is the VERSION, so the version is what the refusal
/// names in either case.
pub const DELETE_RUNTIME_VERSION_ABSENT: &str = "Runtime version not found";

/// What `RestoreRuntime` states when its `RuntimeAlias` query parameter — the one that
/// scopes the restore to an alias — names an alias the runtime does not hold.
pub const RESTORE_RUNTIME_ALIAS_ABSENT: &str = "Alias does not exist";

/// The `ResourceNotFoundException` payload for an identifier that names no resource of this
/// account and Region, as every operation of this tree whose own wording is not known states
/// it: one FIXED sentence naming the KIND of resource the request addressed and nothing else.
///
/// The sentence carries no variable part at all — not the identifier the caller supplied and
/// not an ARN built from it. A resource that is not there has no ARN of this account to
/// name, so reporting one would state an address for something that does not exist, and a
/// caller matching the documented refusal would have to match on its own input as well.
/// The connector family, whose recordings DO echo what the request addressed, keeps its own
/// sentence ([`crate::state::NOT_FOUND_PREFIX`]).
pub fn not_found(resource: RuntimeResource) -> ResourceNotFoundException {
    not_found_stating(format!(
        "{} {NOT_FOUND_PREDICATE}",
        resource.sentence_start()
    ))
}

/// What this tree's shared not-found sentence states of the resource kind it names
/// ([`not_found`]).
pub const NOT_FOUND_PREDICATE: &str = "does not exist";

/// What a `Name` already held is refused with: the one FIXED sentence this tree states a
/// name collision in, naming the KIND of resource the request asked to create and nothing
/// else.
///
/// The sentence carries no variable part at all — not the name the caller supplied, not the
/// runtime a child would have been created under and not the scope the name is unique in
/// (the account and Region for a runtime, its runtime for a child). A caller matching the
/// refusal would otherwise have to match on its own input, and the collision is with a
/// resource the answer deliberately says nothing about. This is the same shape the tree
/// states a missing resource in ([`not_found`]). The connector family, whose recordings DO
/// echo the colliding name, keeps its own sentence
/// ([`crate::state::duplicate_connector_name`]).
pub fn duplicate_name(resource: RuntimeResource) -> ResourceConflictException {
    super::connector_conflict(format!(
        "{} {ALREADY_EXISTS_PREDICATE}",
        resource.sentence_start()
    ))
}

/// What this tree's name-collision sentence states of the resource kind it names
/// ([`duplicate_name`]).
pub const ALREADY_EXISTS_PREDICATE: &str = "already exists";

/// What a request a resource's current state does not permit is refused with — which is what
/// `ResourceConflictException` is modelled for ("for example, attempting to modify a
/// resource that is not in a state that permits the operation").
///
/// The sentence is BUILT FROM THE RESOURCE: it names the resource and the state it is in,
/// spelled as this service spells a state's name in prose
/// (`crate::state::state_in_words`), then states the requirement — the same sentence shape
/// this service already states a connector's state gate in.
pub fn refused_in_state(
    resource: RuntimeResource,
    name: &str,
    state: &str,
    action: &str,
    required: &str,
) -> ResourceConflictException {
    super::connector_conflict(format!(
        "{} {name} is in state {} and cannot be {action}. Only {required} {} can be {action}.",
        resource.sentence_start(),
        state_in_words(state),
        resource.plural(),
    ))
}

/// What a delete of a runtime that still has live children is refused with: "runtime
/// versions and aliases must be deleted or scheduled for deletion before deleting the
/// runtime", so a runtime that still holds one conflicts with the request.
pub fn runtime_still_has_children(name: &str) -> ResourceConflictException {
    super::connector_conflict(format!(
        "Runtime {name} cannot be deleted. Runtime versions and aliases must be deleted or \
         scheduled for deletion before deleting the runtime."
    ))
}

/// What a request past one of the store's bounds is refused with: the modelled
/// `ServiceQuotaExceededException`, naming the quota it would exceed and the scope that
/// holds it.
pub fn quota_exceeded(
    resource: RuntimeResource,
    runtime: Option<&str>,
    quota: usize,
) -> ServiceQuotaExceededException {
    let message = match runtime {
        Some(runtime) => format!(
            "Runtime {runtime} has reached the maximum of {quota} {} allowed",
            resource.plural()
        ),
        None => format!(
            "This account has reached the maximum of {quota} {} allowed in this Region",
            resource.plural()
        ),
    };
    ServiceQuotaExceededException {
        r#type: None,
        message: Some(message),
    }
}

/// What `RestoreRuntime` refuses a request naming both of its optional scope parameters
/// with: they are "an optional, mutually exclusive `RuntimeVersion` or `RuntimeAlias` query
/// parameter", so a request carrying both names no one target to restore.
pub fn restore_scope_is_ambiguous() -> InvalidParameterValueException {
    invalid_parameter(
        "RuntimeVersion and RuntimeAlias are mutually exclusive: specify at most one"
            .to_string(),
    )
}

/// The members of `RuntimeReleaseLifecycle` that carry a `RuntimeLifecycleDate`, each paired
/// with the name the refusal below states it by — the member name as the model declares it.
///
/// Every one of them targets the same shape ("a UTC calendar date, yyyy-mm-dd"), so the
/// calendar rule holds of each rather than of the one a report happened to cite. A member
/// added to the structure is added here, or its date goes unchecked.
type LifecycleDate = (&'static str, fn(&RuntimeReleaseLifecycle) -> Option<&str>);

/// Those members, in the order the model declares them.
const LIFECYCLE_DATES: &[LifecycleDate] = &[
    ("DeprecationDate", |lifecycle| {
        lifecycle.deprecation_date.as_deref()
    }),
    ("FunctionCreateBlockDate", |lifecycle| {
        lifecycle.function_create_block_date.as_deref()
    }),
    ("FunctionUpdateBlockDate", |lifecycle| {
        lifecycle.function_update_block_date.as_deref()
    }),
];

/// Whether `date` names a day of the calendar, which is what `RuntimeLifecycleDate` is: "a
/// UTC calendar date, yyyy-mm-dd".
///
/// The shape's `@pattern` (`^\d{4}-\d{2}-\d{2}$`) admits digit strings no calendar holds — a
/// thirteenth month, a thirty-first of April, a twenty-ninth of February in a common year —
/// so the day itself is settled by the date library this tree already renders its timestamps
/// with ([`timestamp`]), asked the question with the time of day written on. Nothing about
/// the calendar is spelled out here.
fn names_a_calendar_date(date: &str) -> bool {
    date.len() == LIFECYCLE_DATE_LENGTH
        && ::aws_smithy_types::DateTime::from_str(
            &format!("{date}T00:00:00Z"),
            ::aws_smithy_types::date_time::Format::DateTime,
        )
        .is_ok()
}

/// What a `RuntimeLifecycleDate` that is no day of the calendar is refused with: the member
/// it arrived on and the value as the request wrote it.
fn not_a_calendar_date(member: &str, date: &str) -> InvalidParameterValueException {
    invalid_parameter(format!(
        "Invalid {member} '{date}'. It must be a real calendar date in yyyy-mm-dd form."
    ))
}

/// Whether the `ReleaseLifecycle` a request carries breaks a rule the model states over it,
/// and the refusal if it does.
///
/// Two rules, settled in this order:
///
/// 1. every `RuntimeLifecycleDate` the lifecycle carries names a day of the calendar
///    ([`names_a_calendar_date`]) — the shape's own `@pattern` admits digit strings that name
///    none, and a lifecycle scheduled for a day no clock reaches is unusable whatever else
///    the request says, so this is settled first and for every date member alike;
/// 2. the rule `RuntimeReleaseLifecycle$ReleaseState` states: "`DEPRECATED` requires a
///    `DeprecationDate` on or before today (UTC); `PREVIEW` and `GA` require a later one, or
///    none." A lifecycle that declares no `ReleaseState` declares nothing for THAT rule to
///    hold of — the member is "optional, with no default applied" — so it passes whatever
///    date it carries, the first rule having already held.
pub fn unusable_lifecycle(
    lifecycle: Option<&RuntimeReleaseLifecycle>,
    today: &str,
) -> Option<InvalidParameterValueException> {
    let lifecycle = lifecycle?;
    for (member, declared) in LIFECYCLE_DATES {
        if let Some(date) = declared(lifecycle) {
            if !names_a_calendar_date(date) {
                return Some(not_a_calendar_date(member, date));
            }
        }
    }
    let release_state = lifecycle.release_state.as_deref()?;
    let deprecation_date = lifecycle.deprecation_date.as_deref();
    let reached = deprecation_date.is_some_and(|date| date <= today);
    if release_state == RELEASE_STATE_DEPRECATED {
        return (!reached).then(|| {
            invalid_parameter(format!(
                "ReleaseState '{RELEASE_STATE_DEPRECATED}' requires a DeprecationDate on or \
                 before today ({today}). Supply one, or declare PREVIEW or GA."
            ))
        });
    }
    reached.then(|| {
        let date = deprecation_date.unwrap_or_default();
        invalid_parameter(format!(
            "ReleaseState '{release_state}' is inconsistent with DeprecationDate '{date}', \
             which is on or before today ({today}). Declare DEPRECATED, or supply a later \
             DeprecationDate."
        ))
    })
}

/// The `ReleaseLifecycle` a read REPORTS for the one stored: the same lifecycle, except that
/// "reads report `DEPRECATED` once `DeprecationDate` is reached".
///
/// A projection and never a write: the state the clock moved the release through is computed
/// from the stored date at the instant of the read, so a read changes nothing a later caller
/// sees and the answer is the same whether or not anybody looked earlier.
pub fn reported_lifecycle(
    lifecycle: Option<&RuntimeReleaseLifecycle>,
    today: &str,
) -> Option<RuntimeReleaseLifecycle> {
    let mut reported = lifecycle?.clone();
    if reported
        .deprecation_date
        .as_deref()
        .is_some_and(|date| date <= today)
    {
        reported.release_state = Some(RELEASE_STATE_DEPRECATED.to_string());
    }
    Some(reported)
}

/// One runtime version: "a runtime version defines the function execution environment by
/// referencing a container image. Runtime versions are immutable."
#[derive(Debug, Clone)]
pub struct RuntimeVersion {
    pub name: String,
    /// `<runtime ARN>/version/<Name>`.
    pub arn: String,
    /// The `ImageUri` the create referenced, which is what the version resolves to
    /// ([`RuntimeVersion::resolved_uri`]).
    pub image_uri: String,
    pub release_notes: Option<String>,
    /// One of `RuntimeVersionState`'s values.
    pub state: String,
    /// The state this version takes once the work in flight on it falls due.
    pub pending: Option<PendingTransition>,
    /// When a scheduled deletion of this version executes — reported while, and only while,
    /// it is `PENDING_DELETION`.
    pub pending_deletion_at: Option<SystemTime>,
    pub created: SystemTime,
    pub last_modified: SystemTime,
}

impl RuntimeVersion {
    /// "The resolved image URI of the runtime version."
    ///
    /// This emulator reaches no registry — it opens no outbound connection — so there is no
    /// tag-to-digest resolution to report: the reference the create supplied IS what this
    /// version resolves to, and it is stable across every read of the record.
    pub fn resolved_uri(&self) -> String {
        self.image_uri.clone()
    }

    /// The compatibility matrix of this version.
    ///
    /// `Compatibility` reports which integration models, architectures and features the
    /// version's IMAGE supports. Nothing in this emulator inspects an image, so no measured
    /// matrix exists and the optional member is left unset rather than invented.
    pub fn compatibility(&self) -> Option<Compatibility> {
        None
    }

    /// Materialise what the clock owes this version; `true` when the record is due to be
    /// forgotten, which only the runtime that holds it can do.
    fn settle(&mut self, now: SystemTime) -> bool {
        loop {
            let Some(pending) = self.pending.clone() else {
                return false;
            };
            if now < pending.due {
                return false;
            }
            match pending.change {
                PendingChange::State(state) => {
                    self.state = state;
                    self.pending = completes_after_deleting(&self.state, pending.due);
                }
                PendingChange::Removal => return true,
            }
        }
    }

    /// The `RuntimeVersionInfo` projection `ListRuntimeVersions` returns.
    pub fn to_info(&self) -> RuntimeVersionInfo {
        RuntimeVersionInfo {
            name: self.name.clone(),
            arn: self.arn.clone(),
            resolved_uri: self.resolved_uri(),
            state: self.state.clone(),
            pending_deletion_at: pending_deletion_text(&self.state, self.pending_deletion_at),
            release_notes: self.release_notes.clone(),
            compatibility: self.compatibility(),
            created: timestamp(self.created),
            last_modified: timestamp(self.last_modified),
        }
    }
}

/// One runtime alias: "a named pointer to a runtime version. Functions consume the
/// customer-managed runtime through the runtime alias."
#[derive(Debug, Clone)]
pub struct RuntimeAlias {
    pub name: String,
    /// `<runtime ARN>/alias/<Name>`.
    pub arn: String,
    /// The `Name` of the runtime version this alias points at.
    pub runtime_version: String,
    pub description: Option<String>,
    pub release_lifecycle: Option<RuntimeReleaseLifecycle>,
    /// One of `RuntimeAliasState`'s values.
    pub state: String,
    pub pending: Option<PendingTransition>,
    pub pending_deletion_at: Option<SystemTime>,
    pub created: SystemTime,
    pub last_modified: SystemTime,
}

impl RuntimeAlias {
    /// Materialise what the clock owes this alias; `true` when the record is due to be
    /// forgotten.
    fn settle(&mut self, now: SystemTime) -> bool {
        loop {
            let Some(pending) = self.pending.clone() else {
                return false;
            };
            if now < pending.due {
                return false;
            }
            match pending.change {
                PendingChange::State(state) => {
                    self.state = state;
                    self.pending = completes_after_deleting(&self.state, pending.due);
                }
                PendingChange::Removal => return true,
            }
        }
    }

    /// The ARN of the runtime version this alias points at, under the runtime whose own ARN
    /// is `runtime_arn`.
    pub fn runtime_version_arn(&self, runtime_arn: &str) -> String {
        version_arn(runtime_arn, &self.runtime_version)
    }

    /// The `RuntimeAliasInfo` projection `ListRuntimeAliases` returns, for the runtime whose
    /// own ARN is `runtime_arn` and the version this alias points at.
    pub fn to_info(
        &self,
        runtime_arn: &str,
        version: Option<&RuntimeVersion>,
        today: &str,
    ) -> RuntimeAliasInfo {
        RuntimeAliasInfo {
            name: self.name.clone(),
            arn: self.arn.clone(),
            runtime_version: self.runtime_version.clone(),
            runtime_version_arn: self.runtime_version_arn(runtime_arn),
            state: self.state.clone(),
            pending_deletion_at: pending_deletion_text(&self.state, self.pending_deletion_at),
            description: self.description.clone(),
            // "The compatibility matrix of the runtime version the alias points to": the
            // version's own, which is whatever that record reports.
            compatibility: version.and_then(RuntimeVersion::compatibility),
            release_lifecycle: reported_lifecycle(self.release_lifecycle.as_ref(), today),
            created: timestamp(self.created),
            last_modified: timestamp(self.last_modified),
        }
    }
}

/// One customer-managed runtime, with the versions and aliases it parents.
#[derive(Debug, Clone)]
pub struct Runtime {
    pub name: String,
    /// "The unique identifier of the runtime", minted by
    /// [`crate::state::ComAmazonawsLambdacoreLambdacoreapiserviceState::mint_runtime_id`].
    pub id: String,
    /// `arn:aws:lambda:<region>:<account>:runtime/<Name>`.
    pub arn: String,
    pub description: Option<String>,
    pub license_info: Option<String>,
    pub release_lifecycle: Option<RuntimeReleaseLifecycle>,
    /// One of `RuntimeState`'s values.
    pub state: String,
    pub pending: Option<PendingTransition>,
    pub pending_deletion_at: Option<SystemTime>,
    pub tags: BTreeMap<String, String>,
    pub created: SystemTime,
    pub last_modified: SystemTime,
    /// Every persisted version, ordered by name — the stable total order the versions
    /// listing's `NextToken` indexes into.
    pub versions: BTreeMap<String, RuntimeVersion>,
    /// Every persisted alias, in that same kind of order.
    pub aliases: BTreeMap<String, RuntimeAlias>,
}

impl Runtime {
    /// Materialise every change the clock owes this runtime and its children; `true` when
    /// the record is due to be forgotten, which only the owner of the map can do.
    pub fn settle(&mut self, now: SystemTime) -> bool {
        let forgotten: Vec<String> = self
            .versions
            .iter_mut()
            .filter_map(|(name, version)| version.settle(now).then(|| name.clone()))
            .collect();
        for name in forgotten {
            self.versions.remove(&name);
        }
        let forgotten: Vec<String> = self
            .aliases
            .iter_mut()
            .filter_map(|(name, alias)| alias.settle(now).then(|| name.clone()))
            .collect();
        for name in forgotten {
            self.aliases.remove(&name);
        }

        loop {
            let Some(pending) = self.pending.clone() else {
                return false;
            };
            if now < pending.due {
                return false;
            }
            match pending.change {
                PendingChange::State(state) => {
                    // "The runtime deletion failed to complete because the runtime's
                    // versions were not removed in time. The runtime is no longer scheduled
                    // for deletion." A scheduled deletion that comes due while children
                    // remain is exactly that, so the runtime lands in FAILED and keeps no
                    // schedule.
                    if state == STATE_DELETING && self.has_children() {
                        self.state = STATE_FAILED.to_string();
                        self.pending = None;
                        self.pending_deletion_at = None;
                        return false;
                    }
                    self.state = state;
                    self.pending = completes_after_deleting(&self.state, pending.due);
                }
                PendingChange::Removal => return true,
            }
        }
    }

    /// Whether this runtime still holds a version or an alias.
    pub fn has_children(&self) -> bool {
        !self.versions.is_empty() || !self.aliases.is_empty()
    }

    /// Whether every child of this runtime is already deleted or scheduled for deletion,
    /// which is what `DeleteRuntime` requires before it will schedule the runtime itself.
    pub fn children_are_released(&self) -> bool {
        self.versions
            .values()
            .all(|version| is_released(&version.state))
            && self.aliases.values().all(|alias| is_released(&alias.state))
    }

    /// The `RuntimeInfo` projection `ListRuntimes` returns.
    pub fn to_info(&self, today: &str) -> RuntimeInfo {
        RuntimeInfo {
            arn: self.arn.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            license_info: self.license_info.clone(),
            release_lifecycle: reported_lifecycle(self.release_lifecycle.as_ref(), today),
            state: Some(self.state.clone()),
            pending_deletion_at: pending_deletion_text(&self.state, self.pending_deletion_at),
            created: timestamp(self.created),
            last_modified: timestamp(self.last_modified),
        }
    }
}

/// Whether a resource in `state` has been released by its owner: it is being deleted, or is
/// scheduled to be.
pub fn is_released(state: &str) -> bool {
    state == STATE_PENDING_DELETION || state == STATE_DELETING
}

/// `PendingDeletionAt` as an answer reports it: "present only when `State` is
/// `PENDING_DELETION`. The date and time at which the … will be permanently deleted."
fn pending_deletion_text(state: &str, at: Option<SystemTime>) -> Option<String> {
    (state == STATE_PENDING_DELETION)
        .then_some(at)
        .flatten()
        .map(timestamp)
}

/// What the clock owes a resource that has just reached `state`.
///
/// Only one state owes anything further: a resource that is `DELETING` "can no longer be
/// restored", so what remains is for the record to be forgotten, at
/// [`crate::state::DELETION_COMPLETES_AFTER`] past the instant the deletion began executing
/// (`began`) rather than past whenever somebody happened to look.
fn completes_after_deleting(state: &str, began: SystemTime) -> Option<PendingTransition> {
    (state == STATE_DELETING).then(|| PendingTransition {
        due: began
            .checked_add(DELETION_COMPLETES_AFTER)
            .unwrap_or(began),
        change: PendingChange::Removal,
        reason: None,
    })
}

/// The transition a scheduled deletion owes: the resource moves to `DELETING` once its
/// recovery window runs out, from where it can no longer be restored.
pub fn scheduled_deletion(executes_at: SystemTime) -> PendingTransition {
    PendingTransition {
        due: executes_at,
        change: PendingChange::State(STATE_DELETING.to_string()),
        reason: None,
    }
}

/// The transition the asynchronous half of a create or an update owes: the resource reaches
/// `ACTIVE` once the work the call started finishes, which falls due a span past the call that
/// started it ([`settles_at`]).
///
/// `RuntimeVersionState$CREATING` is "being created" and `RuntimeAliasState$CREATING` "not
/// yet available for use", with `UPDATING` for an alias "being updated to point to a new
/// runtime version": each is the state the call that starts the work reports in its own
/// answer AND the state the record carries until the outcome falls due, so a client that reads
/// the resource next still finds the work in flight — the same rule the connectors in [`super`]
/// provision under.
pub fn becomes_active(started: SystemTime) -> PendingTransition {
    PendingTransition {
        due: settles_at(started),
        change: PendingChange::State(STATE_ACTIVE.to_string()),
        reason: None,
    }
}

#[cfg(test)]
mod tests {
    //! The rules this module settles, each over a SET of inputs.

    use super::*;

    /// A lifecycle carrying `release_state` and `deprecation_date`.
    fn lifecycle(release_state: Option<&str>, deprecation_date: Option<&str>) -> RuntimeReleaseLifecycle {
        RuntimeReleaseLifecycle {
            release_state: release_state.map(str::to_string),
            deprecation_date: deprecation_date.map(str::to_string),
            function_create_block_date: None,
            function_update_block_date: None,
        }
    }

    /// RULE: `DEPRECATED` requires a `DeprecationDate` on or before today (UTC); `PREVIEW`
    /// and `GA` require a later one, or none.
    ///
    /// The rows span the rule rather than one example: every `RuntimeReleaseState` value the
    /// model declares (`smithy_query(query="shape",shape="RuntimeReleaseState")` ->
    /// `PREVIEW | GA | DEPRECATED`), against a past date, today itself (the boundary the rule
    /// words as "on or before"), a later date and no date at all.
    #[test]
    fn a_release_state_is_refused_against_the_deprecation_date_it_needs() {
        const TODAY: &str = "2026-10-01";
        let rows = [
            ("DEPRECATED, a past date", "DEPRECATED", Some("2020-01-01"), true),
            ("DEPRECATED, today itself", "DEPRECATED", Some(TODAY), true),
            ("DEPRECATED, a later date", "DEPRECATED", Some("2099-01-01"), false),
            ("DEPRECATED, no date", "DEPRECATED", None, false),
            ("GA, a past date", "GA", Some("2020-01-01"), false),
            ("GA, today itself", "GA", Some(TODAY), false),
            ("GA, a later date", "GA", Some("2099-01-01"), true),
            ("GA, no date", "GA", None, true),
            ("PREVIEW, a past date", "PREVIEW", Some("2020-01-01"), false),
            ("PREVIEW, today itself", "PREVIEW", Some(TODAY), false),
            ("PREVIEW, a later date", "PREVIEW", Some("2099-01-01"), true),
            ("PREVIEW, no date", "PREVIEW", None, true),
        ];
        for (case, release_state, date, accepted) in rows {
            let declared = lifecycle(Some(release_state), date);
            let refusal = unusable_lifecycle(Some(&declared), TODAY);
            assert_eq!(
                refusal.is_none(),
                accepted,
                "case {case:?}: expected accepted={accepted}, got {:?}",
                refusal.map(|refused| refused.message)
            );
        }
        // A lifecycle that declares no release state declares nothing for the rule to hold
        // of, whatever date it carries, and neither does an absent lifecycle.
        for (case, declared) in [
            ("no release state, a past date", Some(lifecycle(None, Some("2020-01-01")))),
            ("no release state, a later date", Some(lifecycle(None, Some("2099-01-01")))),
            ("no lifecycle at all", None),
        ] {
            let refusal = unusable_lifecycle(declared.as_ref(), TODAY);
            assert!(
                refusal.is_none(),
                "case {case:?}: expected the request to be accepted, got {:?}",
                refusal.map(|refused| refused.message)
            );
        }
    }

    /// RULE: reads report `DEPRECATED` once `DeprecationDate` is reached, and report the
    /// stored release state until then.
    #[test]
    fn a_read_reports_deprecated_once_the_deprecation_date_is_reached() {
        const TODAY: &str = "2026-10-01";
        let rows = [
            ("a date already past", Some("GA"), Some("2020-01-01"), Some("DEPRECATED")),
            ("today itself", Some("GA"), Some(TODAY), Some("DEPRECATED")),
            ("a later date", Some("GA"), Some("2099-01-01"), Some("GA")),
            ("a later date, preview", Some("PREVIEW"), Some("2099-01-01"), Some("PREVIEW")),
            ("no date at all", Some("GA"), None, Some("GA")),
            ("no release state, a past date", None, Some("2020-01-01"), Some("DEPRECATED")),
            ("no release state, no date", None, None, None),
        ];
        for (case, release_state, date, expected) in rows {
            let stored = lifecycle(release_state, date);
            let reported = reported_lifecycle(Some(&stored), TODAY)
                .unwrap_or_else(|| panic!("case {case:?}: a stored lifecycle is reported"));
            assert_eq!(
                reported.release_state.as_deref(),
                expected,
                "case {case:?}: expected the reported release state {expected:?}, got {:?}",
                reported.release_state
            );
            assert_eq!(
                reported.deprecation_date.as_deref(),
                date,
                "case {case:?}: the reported deprecation date is the stored one"
            );
        }
        assert!(
            reported_lifecycle(None, TODAY).is_none(),
            "a runtime that stores no lifecycle reports none"
        );
    }

    /// RULE: a `RuntimeIdentifier` is "either the runtime name or the fully qualified runtime
    /// ARN", and an ARN of another account names no resource this caller may reach.
    #[test]
    fn a_runtime_identifier_resolves_to_the_runtime_it_names() {
        let own = ::engine::emulator_account_id();
        let rows: Vec<(&str, String, &str, bool)> = vec![
            ("a bare name", "python3.14".to_string(), "python3.14", false),
            (
                "this account's runtime ARN",
                format!("arn:aws:lambda:us-west-2:{own}:runtime/python3.14"),
                "python3.14",
                false,
            ),
            (
                "another partition, this account",
                format!("arn:aws-us-gov:lambda:us-gov-west-1:{own}:runtime/gov.runtime"),
                "gov.runtime",
                false,
            ),
            (
                "another account's runtime ARN",
                "arn:aws:lambda:us-west-2:111122223333:runtime/theirs".to_string(),
                "theirs",
                true,
            ),
        ];
        for (case, identifier, name, cross_account) in rows {
            assert_eq!(
                runtime_name_of(&identifier),
                name,
                "case {case:?}: expected the identifier to name {name:?}"
            );
            assert_eq!(
                names_another_account(&identifier),
                cross_account,
                "case {case:?}: expected cross_account={cross_account}"
            );
        }
    }

    /// RULE: a scheduled deletion waits the `RecoveryWindowInDays` the request asked for, and
    /// the longest window the parameter admits when it asked for none.
    ///
    /// The rows are each published bound of the modelled `@range(min: 7, max: 30)` and one
    /// value inside it, plus the absent case.
    #[test]
    fn a_recovery_window_is_the_one_the_request_asked_for() {
        for (case, days, expected_days) in [
            ("the shortest window", Some(7), 7),
            ("a window inside the range", Some(14), 14),
            ("the longest window", Some(30), 30),
            ("no window named", None, DEFAULT_RECOVERY_WINDOW_IN_DAYS),
        ] {
            let window = recovery_window(days);
            let expected =
                Duration::from_secs(u64::try_from(expected_days).unwrap() * SECONDS_PER_DAY);
            assert_eq!(
                window, expected,
                "case {case:?}: expected {expected:?}, got {window:?}"
            );
        }
    }

    /// RULE: `PendingDeletionAt` is present only while the resource is `PENDING_DELETION`.
    #[test]
    fn pending_deletion_at_is_reported_only_while_the_deletion_is_pending() {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        for (case, state, reported) in [
            ("scheduled for deletion", STATE_PENDING_DELETION, true),
            ("already executing", STATE_DELETING, false),
            ("active", STATE_ACTIVE, false),
            ("creating", STATE_CREATING, false),
            ("failed", STATE_FAILED, false),
        ] {
            let text = pending_deletion_text(state, Some(at));
            assert_eq!(
                text.is_some(),
                reported,
                "case {case:?}: expected reported={reported}, got {text:?}"
            );
            if reported {
                assert_eq!(
                    text.as_deref(),
                    Some(timestamp(at).as_str()),
                    "case {case:?}: the reported instant is the stored one"
                );
            }
        }
        assert!(
            pending_deletion_text(STATE_PENDING_DELETION, None).is_none(),
            "a record with no scheduled instant reports none"
        );
    }

    /// RULE: every `RuntimeTimestamp` this tree reports is the instant written as the ISO-8601
    /// / RFC 3339 UTC date-time this control plane reports an instant as, to the MILLISECOND
    /// (`yyyy-MM-dd'T'HH:mm:ss.SSSZ`).
    ///
    /// The rows vary what the rule generalises over — where the instant sits on the calendar
    /// and what its fractional second holds: the epoch itself, a whole second with no
    /// fraction, a fraction of exactly millisecond width, one finer than that width (which is
    /// truncated, not rounded), the largest fraction a nanosecond field holds, one whose
    /// milliseconds are leading zeros (the digits a trimming formatter would drop), and a
    /// date past the year 2038.
    #[test]
    fn every_runtime_instant_is_written_in_the_control_plane_s_iso_8601_form() {
        let rows = [
            ("the epoch itself", Duration::ZERO, "1970-01-01T00:00:00.000Z"),
            (
                "a whole second",
                Duration::from_secs(1_800_000_000),
                "2027-01-15T08:00:00.000Z",
            ),
            (
                "a fraction of millisecond width",
                Duration::new(1_800_000_000, 123_000_000),
                "2027-01-15T08:00:00.123Z",
            ),
            (
                "a fraction finer than the reported width",
                Duration::new(1_800_000_000, 123_456_789),
                "2027-01-15T08:00:00.123Z",
            ),
            (
                "the largest fraction a nanosecond field holds",
                Duration::new(1_800_000_000, 999_999_999),
                "2027-01-15T08:00:00.999Z",
            ),
            (
                "a fraction whose milliseconds are leading zeros",
                Duration::new(1_800_000_000, 7_000_000),
                "2027-01-15T08:00:00.007Z",
            ),
            (
                "a date past 2038",
                Duration::from_secs(4_102_444_800),
                "2100-01-01T00:00:00.000Z",
            ),
        ];

        for (case, since_epoch, expected) in rows {
            let at = SystemTime::UNIX_EPOCH + since_epoch;
            let rendered = timestamp(at);
            assert_eq!(
                rendered, expected,
                "case {case:?}: expected {expected:?}, got {rendered:?}"
            );
            assert!(
                rendered.len() <= 64 && !rendered.is_empty(),
                "case {case:?}: a RuntimeTimestamp is 1..64 characters, got {} in {rendered:?}",
                rendered.len()
            );
            assert_eq!(
                today(at),
                expected[..LIFECYCLE_DATE_LENGTH],
                "case {case:?}: today reads the calendar date off the same rendering, got {:?}",
                today(at)
            );
        }

        // Two instants inside one millisecond render alike, and one in a later millisecond
        // renders LATER as a string too: the fractional field is written at a fixed width, so
        // string order never reverses instant order.
        let base = SystemTime::UNIX_EPOCH + Duration::new(1_800_000_000, 1_000_000);
        let same = SystemTime::UNIX_EPOCH + Duration::new(1_800_000_000, 1_999_999);
        let later = SystemTime::UNIX_EPOCH + Duration::new(1_800_000_000, 20_000_000);
        assert_eq!(
            timestamp(base),
            timestamp(same),
            "two instants inside one millisecond render alike, got {:?} and {:?}",
            timestamp(base),
            timestamp(same)
        );
        assert!(
            timestamp(base) < timestamp(later),
            "a later instant renders later as a string, got {:?} and {:?}",
            timestamp(base),
            timestamp(later)
        );
    }
}
