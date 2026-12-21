// SPDX-License-Identifier: CC0-1.0

//! The harness (`/harnesses/`): the record `CreateHarness` persists and every harness
//! operation reports from, the endpoints created on it, and the sentences this family
//! refuses a missing or duplicated one in.
//!
//! Lives beside the stores in [`super`] rather than in any one `ops/` file, so the create,
//! the update and every read of a harness cannot drift from each other.

use super::*;

/// How many harnesses this emulator will hold.
///
/// `CreateHarness` models `ServiceQuotaExceededException` (HTTP 402) for
/// exceeding the real service's per-account quota. This number is NOT a fidelity
/// claim about that quota: it is the emulator's own ceiling, set generously so no
/// realistic workflow meets it, so that a caller looping on create cannot grow
/// this process's memory without bound.
pub const MAX_HARNESSES: usize = 1_000;

/// How long a freshly created harness stays `CREATING` before the clock owes it
/// `READY`.
///
/// AWS documents no duration for this transition, so the span is chosen: short
/// enough to keep a client script quick, long enough that a caller acting
/// straight after the call still observes the transient status.
pub const HARNESS_SETTLE_DELAY: Duration = Duration::from_millis(500);

/// The version a created harness carries. `HarnessVersion` is
/// `^([1-9][0-9]{0,4})$`, so versions start at 1; each accepted `UpdateHarness`
/// publishes the next one, and every version published stays readable at its own
/// number ([`HarnessRecord::versions`]).
pub const FIRST_HARNESS_VERSION: u32 = 1;

/// How many versions ONE harness will keep.
///
/// `UpdateHarness` models `ServiceQuotaExceededException` (HTTP 402) for
/// exceeding the real service's quota. The number is NOT a fidelity claim about
/// that quota: it is the emulator's own ceiling, set generously so no realistic
/// workflow meets it, so that a caller looping on update cannot grow this
/// process's memory without bound — each published version is retained, since a
/// read pinned to it has to answer from what that publish stored.
pub const MAX_VERSIONS_PER_HARNESS: usize = 1_000;

/// How many endpoints ONE harness will hold.
///
/// `CreateHarnessEndpoint` models `ServiceQuotaExceededException` (HTTP 402) for
/// exceeding the real service's quota. The number is NOT a fidelity claim about
/// that quota: it is the emulator's own ceiling, set generously so no realistic
/// workflow meets it, so that a caller looping on create cannot grow this
/// process's memory without bound.
pub const MAX_ENDPOINTS_PER_HARNESS: usize = 1_000;

/// How long a freshly created harness endpoint stays `CREATING` before the clock
/// owes it `READY`.
///
/// AWS documents no duration for this transition, so the span is chosen: long
/// enough that a caller acting straight after the call still observes the
/// transient status, short enough to keep a client script quick. An endpoint is
/// served BY its harness, so the span runs from the instant the HARNESS itself is
/// ready ([`HarnessRecord::settles_at`]), not from the create call.
pub const HARNESS_ENDPOINT_SETTLE_DELAY: Duration = Duration::from_secs(2);

/// `NetworkMode` for a runtime reachable over the public internet. The enum's
/// full value list is `PUBLIC | VPC` (`smithy_query shape=NetworkMode`), and
/// `VPC` cannot be defaulted into: `VpcConfig` makes `securityGroups` and
/// `subnets` `@required`, so only the caller can ask for it.
pub const NETWORK_MODE_PUBLIC: &str = "PUBLIC";

/// The modelled not-found error for a harness this account does not hold.
///
/// This control plane words a missing harness in terms of the agent it runs:
/// "Agent with name <harnessId> not found." — the sentence around the
/// identifier is fixed, and the identifier itself is the one the request named.
/// Shared by the handlers rather than written per operation, so one harness
/// cannot be reported missing in two different sentences by two operations.
pub fn harness_not_found(harness_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!("Agent with name {harness_id} not found.")),
    }
}

/// The modelled not-found error for a harness endpoint the request addressed.
///
/// An operation whose route addresses ONE endpoint carries both identifiers the
/// endpoint is named by — the harness and the endpoint name, both `@required`
/// `@httpLabel` — so what it could not find is that endpoint, and the sentence is
/// at endpoint granularity: the endpoint name and the harness it was looked for
/// on, both taken from the request path. The parent harness missing is the same
/// answer: the lookup that failed is still the endpoint's, so an operation
/// addressing an endpoint never reports the harness's own sentence
/// ([`harness_not_found`], which belongs to the operations that address a
/// harness). Shared by the handlers rather than written per operation, so one
/// endpoint cannot be reported missing in two different sentences by two
/// operations, and the asking operation's verb never appears.
pub fn harness_endpoint_not_found(endpoint_name: &str, harness_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!("Endpoint {endpoint_name} not found for harness {harness_id}.")),
    }
}

/// How this service words the conflict a SECOND endpoint under one name on one
/// harness is: the name the request asked for and the harness that already holds
/// an endpoint under it.
///
/// The name is what an endpoint's route and its ARN address it by, so one harness
/// holds one endpoint per name. The sentence takes the form every create of this
/// service refuses a duplicate name in (`CreateHarness`, `CreateGateway`,
/// `CreateMemory` and the rest): the resource, the name the request carried, and
/// the resource that already holds it.
pub fn harness_endpoint_name_taken(endpoint_name: &str, harness_id: &str) -> String {
    format!("an endpoint named {endpoint_name} already exists on harness {harness_id}")
}

/// The modelled refusal a request that NAMES a harness version the harness has
/// not published earns: the version the request asked for and the harness it was
/// asked of.
///
/// A version is named as a request MEMBER here — an endpoint's `targetVersion`,
/// which pins the version the endpoint serves invocations from — so what the
/// service reports is a request it cannot satisfy rather than a harness it cannot
/// find: the harness is there, only the version it was asked to point at is not,
/// which is why this is the modelled `ValidationException` (HTTP 400) and not
/// [`harness_not_found`] (HTTP 404). The sentence is fixed around its two
/// variable parts: the version number as the request spelled it
/// (`HarnessVersion`, pattern `^([1-9][0-9]{0,4})$`, so the digits the caller
/// sent) and the harness id from the request path.
///
/// `reason` says a field failed validation — the refused value IS a member of the
/// request — and there is no `fieldList`: no constraint the shape declares was
/// broken, the value simply names no published version.
///
/// Shared by the create and the update of an endpoint, so one unknown version
/// cannot be refused in two sentences.
pub fn harness_version_not_found(version: &str, harness_id: &str) -> ValidationException {
    ValidationException {
        message: format!("Version {version} not found for harness {harness_id}."),
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: None,
    }
}

/// The name ONE hook of a harness is identified by, whichever point of the agent
/// loop it is attached to.
///
/// Every member of `HarnessHook` carries the same `@required` `name`
/// (`smithy_query shape=HarnessHook`), so the name is read off the union rather
/// than per call site.
pub fn harness_hook_name(hook: &HarnessHook) -> &str {
    match hook {
        HarnessHook::beforeInvocation(hook) => &hook.name,
        HarnessHook::afterInvocation(hook) => &hook.name,
        HarnessHook::beforeToolCall(hook) => &hook.name,
        HarnessHook::afterToolCall(hook) => &hook.name,
    }
}

/// The first name `hooks` carries twice, or `None` for a list whose hook names are
/// all distinct.
///
/// A hook's NAME is what a decision applied during an invocation is reported under
/// (`HarnessHookEvent$name` on the invocation's stream), so one harness holds one
/// hook per name — two hooks under one name would leave the hook a reported
/// decision came from undecidable. The check spans the WHOLE list, not one event
/// point: the name identifies the hook of the harness, not of the point it is
/// attached to.
pub fn repeated_harness_hook_name(hooks: &[HarnessHook]) -> Option<&str> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    hooks
        .iter()
        .map(harness_hook_name)
        .find(|name| !seen.insert(name))
}

/// The modelled refusal a hook list repeating a name gets: the rule the service
/// states for hook names, followed by the name the request repeated.
///
/// The sentence states the RULE and names the value that broke it, taken from the
/// request's own hook list; the `fieldList` entry names the member that list is
/// carried in, as every refused member of this service is reported
/// ([`field_validation_failed`]).
pub fn harness_hook_name_repeated(name: &str) -> ValidationException {
    let why = format!("{HOOK_NAMES_UNIQUE_RULE}{name}");
    ValidationException {
        message: why.clone(),
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: HOOKS_MEMBER.to_string(),
            message: why,
        }]),
    }
}

/// The rule a refused hook list is refused by, as this service states it, up to the
/// repeated name the sentence ends with.
const HOOK_NAMES_UNIQUE_RULE: &str = "Lifecycle hook names must be unique within a harness: ";

/// The request member a harness's hooks are carried in, as `CreateHarness` and
/// `UpdateHarness` both spell it.
const HOOKS_MEMBER: &str = "hooks";

/// How this service words [`MAX_ENDPOINTS_PER_HARNESS`] being met: the harness
/// the request named and the ceiling it is at, in the form every ceiling of this
/// service is reported in (`CreateGatewayTarget`'s targets per gateway,
/// `UpdateAgentRuntime`'s versions per runtime).
pub fn harness_endpoint_quota_met(harness_id: &str) -> String {
    format!("harness {harness_id} already holds the maximum of {MAX_ENDPOINTS_PER_HARNESS} endpoints")
}

/// One harness version's key in the version-ordered map a listing pages over:
/// the version number zero-padded to the five digits `HarnessVersion` allows
/// (pattern `^([1-9][0-9]{0,4})$`), so ascending KEY order is ascending VERSION
/// order for every version the wire can carry — which is what makes the shared
/// page walk's "resume strictly after the key the last page ended on" cursor
/// sound for a listing of versions.
fn harness_version_key(version: u32) -> String {
    format!("{version:05}")
}

/// One harness: everything the caller configured, plus what the service minted
/// for it and the status the clock drives.
///
/// `CreateHarness`, `GetHarness` and `DeleteHarness` all report the SAME
/// `Harness` structure, so it is rendered from this one record
/// ([`Self::harness`]) rather than in any handler: a member the create reports
/// and the read does not would be a difference no stored state justifies.
#[derive(Debug, Clone)]
pub struct HarnessRecord {
    pub harness_id: String,
    pub harness_arn: String,
    pub harness_name: String,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// The version this harness reports, as a number; rendered by
    /// [`Self::version_string`].
    pub version: u32,
    /// The status until [`settles_at`](Self::settles_at) passes.
    pub transient_status: String,
    /// The status from [`settles_at`](Self::settles_at) onwards.
    pub settled_status: String,
    /// The instant the transient status is owed its transition. Stored, never
    /// slept on: a read materialises the transition the clock already made due.
    pub settles_at: SystemTime,
    pub execution_role_arn: String,
    /// The model the harness runs with: the caller's configuration, or the one
    /// the service resolved for a harness created without one
    /// ([`created_model_configuration`]). `None` only where no create wrote the
    /// member, which `Harness` leaves optional.
    pub model: Option<HarnessModelConfiguration>,
    pub system_prompt: Vec<HarnessSystemContentBlock>,
    pub tools: Vec<HarnessTool>,
    pub skills: Vec<HarnessSkill>,
    pub allowed_tools: Vec<String>,
    pub truncation: HarnessTruncationConfiguration,
    /// The AgentCore Runtime environment this harness runs in: the identity the
    /// service minted for it, with the lifecycle, network and filesystem
    /// configuration the request asked for (or the documented defaults).
    pub environment: HarnessAgentCoreRuntimeEnvironment,
    pub environment_artifact: Option<HarnessEnvironmentArtifact>,
    pub environment_variables: BTreeMap<String, String>,
    pub authorizer_configuration: Option<AuthorizerConfiguration>,
    /// The memory configuration this harness runs with, complete with the default
    /// the service applied at create time ([`effective_harness_memory`]): a
    /// harness created without one holds the managed configuration, whose memory
    /// the service created for it. `None` only for a harness an update CLEARED
    /// the member on, which `Harness` leaves optional.
    pub memory: Option<HarnessMemoryConfiguration>,
    /// The `memoryId` of the memory this harness MANAGES, for a harness whose
    /// memory configuration is the managed one; `None` for one that names
    /// another memory or opts out. What `DeleteHarness` deletes or disassociates.
    pub managed_memory_id: Option<String>,
    pub hooks: Vec<HarnessHook>,
    pub max_iterations: Option<i32>,
    pub max_tokens: Option<i32>,
    pub timeout_seconds: Option<i32>,
    pub tags: BTreeMap<String, String>,
    /// The endpoints created on this harness, keyed by `endpointName` — the one
    /// identifier every harness-endpoint route addresses an endpoint by, and what
    /// its ARN ends in. An endpoint is reached only THROUGH its harness, so it is
    /// held here rather than in a map of its own: a harness and its endpoints
    /// cannot drift apart, and deleting the harness takes them with it.
    pub endpoints: BTreeMap<String, HarnessEndpointRecord>,
    /// Every version this harness has PUBLISHED, keyed by version number: the
    /// create publishes [`FIRST_HARNESS_VERSION`] and each accepted update the
    /// next. A version is kept because a caller can still address it — a read
    /// pinned with `harnessVersion`, an endpoint pinned with `targetVersion` —
    /// long after another version became the current one, and what such a call
    /// must answer from is the configuration that publish stored, not the
    /// configuration the harness holds now.
    pub versions: BTreeMap<u32, HarnessVersionSnapshot>,
}

impl HarnessRecord {
    /// The status this harness reports at `now`: the transient one until the
    /// transition the clock owes comes due, the settled one afterwards.
    pub fn status_at(&self, now: SystemTime) -> &str {
        if now < self.settles_at {
            &self.transient_status
        } else {
            &self.settled_status
        }
    }

    /// The version number as the wire renders it (`HarnessVersion`, pattern
    /// `^([1-9][0-9]{0,4})$`).
    pub fn version_string(&self) -> String {
        self.version.to_string()
    }

    /// The version number a `harnessVersion` or `targetVersion` value names, or
    /// `None` when this harness has published no such version.
    ///
    /// `None` requested asks for the version the harness holds NOW, which it
    /// always has. A number is resolved against the versions this harness
    /// PUBLISHED, so a version superseded by a later update is still a version
    /// the caller can name; an unparseable number, or one nothing was published
    /// for, resolves to nothing.
    pub fn resolve_version(&self, requested: Option<&str>) -> Option<u32> {
        match requested {
            None => Some(self.version),
            Some(raw) => raw
                .parse::<u32>()
                .ok()
                .filter(|version| *version == self.version || self.versions.contains_key(version)),
        }
    }

    /// This harness AT the version a request named, at `now`, or `None` when it
    /// published no such version.
    ///
    /// The version the harness holds now is reported from the record itself, so a
    /// pinned read of it and an unpinned one cannot disagree; an earlier version
    /// is reported from what the publish of that version stored
    /// ([`HarnessVersionSnapshot`]), which is what makes a prior version readable
    /// after the configuration moved on.
    pub fn harness_at(&self, requested: Option<&str>, now: SystemTime) -> Option<Harness> {
        let version = self.resolve_version(requested)?;
        if version == self.version {
            return Some(self.harness(now));
        }
        Some(self.versions.get(&version)?.harness(now))
    }

    /// Keep the configuration this harness holds now as the version it has just
    /// published.
    ///
    /// Called by the create and by each accepted update, right after the record
    /// carries the version's own number, configuration and clock-owed transition:
    /// the snapshot is rendered from THIS record, so a version read later cannot
    /// report anything the publish of that version did not.
    pub fn publish_version(&mut self) {
        let snapshot = HarnessVersionSnapshot {
            version: self.version,
            published: self.harness_with_status(self.settled_status.clone()),
            transient_status: self.transient_status.clone(),
            settled_status: self.settled_status.clone(),
            settles_at: self.settles_at,
        };
        self.versions.insert(self.version, snapshot);
    }

    /// The instant the version numbered `version` is itself ready.
    ///
    /// An endpoint fronts ONE version of the harness, so what it has to wait for
    /// before it can serve invocations is that version becoming ready — not
    /// whatever the harness is doing now. A number this harness published nothing
    /// for has no instant of its own, so the harness's own answers for it.
    pub fn version_settles_at(&self, version: u32) -> SystemTime {
        if version == self.version {
            return self.settles_at;
        }
        self.versions
            .get(&version)
            .map_or(self.settles_at, |snapshot| snapshot.settles_at)
    }

    /// This harness's `HarnessVersionSummary` for the version it holds, as a
    /// listing of versions reports it at `now`. Rendered from the same record
    /// [`Self::harness`] reads, so a summary and a full read cannot disagree on
    /// the identity, the version or the status of one harness.
    pub fn version_summary(&self, now: SystemTime) -> HarnessVersionSummary {
        HarnessVersionSummary {
            harness_id: self.harness_id.clone(),
            harness_name: self.harness_name.clone(),
            arn: self.harness_arn.clone(),
            harness_version: self.version_string(),
            status: self.status_at(now).to_string(),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            // Reported only for a version in a failed status; one this emulator
            // drives reaches READY, which has no failure.
            failure_reason: None,
        }
    }

    /// This harness's `HarnessSummary`, as a listing of harnesses reports it at
    /// `now`.
    ///
    /// Rendered from the same record [`Self::harness`] reads, so a summary and a
    /// full read cannot disagree on the identity, the version, the status or the
    /// timestamps of one harness. `HarnessSummary` carries only the identity, the
    /// status, the timestamps and the latest version
    /// (`smithy_query shape=HarnessSummary`) — the configuration stays with the
    /// full read.
    pub fn summary(&self, now: SystemTime) -> HarnessSummary {
        HarnessSummary {
            harness_id: self.harness_id.clone(),
            harness_name: self.harness_name.clone(),
            arn: self.harness_arn.clone(),
            status: self.status_at(now).to_string(),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            // The latest version this harness holds; a create publishes the
            // first, and only an update publishes another.
            harness_version: Some(self.version_string()),
        }
    }

    /// Every version this harness holds, keyed by [`harness_version_key`] so the
    /// map's own order IS ascending version order.
    ///
    /// A harness gains one version per publish: a create publishes
    /// [`FIRST_HARNESS_VERSION`] and only an update publishes another, so a
    /// stored harness holds exactly the version in [`Self::version`] — the
    /// listing reports the versions this record persists rather than a range of
    /// numbers nothing was ever stored for.
    /// A harness gains one version per publish: a create publishes
    /// [`FIRST_HARNESS_VERSION`] and each accepted update the next, so the
    /// listing reports the versions this record persists rather than a range of
    /// numbers nothing was ever stored for. The version the harness holds now is
    /// reported from the record itself, every earlier one from what its publish
    /// stored.
    pub fn version_summaries(&self, now: SystemTime) -> BTreeMap<String, HarnessVersionSummary> {
        let mut summaries: BTreeMap<String, HarnessVersionSummary> = self
            .versions
            .values()
            .map(|snapshot| {
                (
                    harness_version_key(snapshot.version),
                    snapshot.version_summary(now),
                )
            })
            .collect();
        summaries.insert(harness_version_key(self.version), self.version_summary(now));
        summaries
    }

    /// This harness as every harness operation reports it, at `now`.
    pub fn harness(&self, now: SystemTime) -> Harness {
        self.harness_with_status(self.status_at(now).to_string())
    }

    /// This harness reported with `status` instead of the one the clock resolves
    /// — the delete path, which reports the harness it just removed as
    /// `DELETING`.
    pub fn harness_with_status(&self, status: String) -> Harness {
        Harness {
            harness_id: self.harness_id.clone(),
            harness_name: self.harness_name.clone(),
            arn: self.harness_arn.clone(),
            status,
            harness_version: Some(self.version_string()),
            execution_role_arn: self.execution_role_arn.clone(),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            model: self.model.clone(),
            system_prompt: self.system_prompt.clone(),
            tools: self.tools.clone(),
            skills: self.skills.clone(),
            allowed_tools: self.allowed_tools.clone(),
            truncation: self.truncation.clone(),
            environment: HarnessEnvironmentProvider::agentCoreRuntimeEnvironment(
                self.environment.clone(),
            ),
            environment_artifact: self.environment_artifact.clone(),
            environment_variables: (!self.environment_variables.is_empty()).then(|| {
                self.environment_variables
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            }),
            authorizer_configuration: self.authorizer_configuration.clone(),
            memory: self.memory.clone(),
            hooks: (!self.hooks.is_empty()).then(|| self.hooks.clone()),
            max_iterations: self.max_iterations,
            max_tokens: self.max_tokens,
            timeout_seconds: self.timeout_seconds,
            // Reported only for a harness in a failed status; one this emulator
            // drives reaches READY, which has no failure.
            failure_reason: None,
        }
    }
}

/// One version a harness PUBLISHED: the harness exactly as that publish left it,
/// with the transition the clock owed it.
///
/// A published version never changes — only a new publish moves the harness on —
/// so a version is kept as the `Harness` structure that publish reported rather
/// than as a second copy of every configuration member: a read pinned to a
/// version cannot then drift from what the publish of that version answered, and
/// a member added to the resource is carried by both without being listed twice.
/// The STATUS is the one exception: it is the clock's, so it is resolved at read
/// time from the transition stored here, exactly as [`HarnessRecord`] resolves
/// its own.
#[derive(Debug, Clone)]
pub struct HarnessVersionSnapshot {
    /// The version number this snapshot is the harness at.
    pub version: u32,
    /// The harness as the publish of this version reported it. Its `status`
    /// member is replaced on every read by the one [`Self::status_at`] resolves,
    /// so the value stored in it is never the one reported.
    published: Harness,
    /// The status until [`settles_at`](Self::settles_at) passes.
    pub transient_status: String,
    /// The status from [`settles_at`](Self::settles_at) onwards.
    pub settled_status: String,
    /// The instant the transient status is owed its transition. Stored, never
    /// slept on: a read materialises the transition the clock already made due.
    pub settles_at: SystemTime,
}

impl HarnessVersionSnapshot {
    /// The status this version reports at `now`: the transient one until the
    /// transition the clock owed its publish comes due, the settled one
    /// afterwards.
    pub fn status_at(&self, now: SystemTime) -> &str {
        if now < self.settles_at {
            &self.transient_status
        } else {
            &self.settled_status
        }
    }

    /// This version as a read pinned to it reports the harness at `now`.
    pub fn harness(&self, now: SystemTime) -> Harness {
        Harness {
            status: self.status_at(now).to_string(),
            ..self.published.clone()
        }
    }

    /// This version's `HarnessVersionSummary`, as a listing of versions reports
    /// it at `now`. Rendered from the same snapshot [`Self::harness`] reads, so a
    /// summary and a pinned read cannot disagree on the identity, the version or
    /// the status of one version.
    pub fn version_summary(&self, now: SystemTime) -> HarnessVersionSummary {
        HarnessVersionSummary {
            harness_id: self.published.harness_id.clone(),
            harness_name: self.published.harness_name.clone(),
            arn: self.published.arn.clone(),
            harness_version: self.version.to_string(),
            status: self.status_at(now).to_string(),
            created_at: self.published.created_at,
            updated_at: self.published.updated_at,
            // Reported only for a version in a failed status; one this emulator
            // drives reaches READY, which has no failure.
            failure_reason: None,
        }
    }
}

/// One endpoint of a harness: the stable name callers invoke, the harness
/// version it serves, and the status the clock drives.
///
/// `CreateHarnessEndpoint` and every later read of the endpoint report the SAME
/// `HarnessEndpoint` structure, so it is rendered from this one record
/// ([`Self::endpoint`]) rather than in any handler: a member the create reports
/// and a read does not would be a difference no stored state justifies. The
/// harness's own id and name are NOT copied in — they are read from the harness
/// that holds the record, so a rename cannot leave two spellings behind.
#[derive(Debug, Clone)]
pub struct HarnessEndpointRecord {
    pub endpoint_name: String,
    pub endpoint_arn: String,
    pub description: Option<String>,
    /// The harness version this endpoint points to, as a number; rendered like
    /// [`HarnessRecord::version_string`] does.
    pub target_version: u32,
    /// The version the endpoint is SERVING until [`settles_at`](Self::settles_at)
    /// passes — `None` for an endpoint that has never finished a transition, which
    /// serves nothing yet.
    pub live_version: Option<u32>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// The status until [`settles_at`](Self::settles_at) passes.
    pub transient_status: String,
    /// The status from [`settles_at`](Self::settles_at) onwards.
    pub settled_status: String,
    /// The instant the transient status is owed its transition. Stored, never
    /// slept on: a read materialises the transition the clock already made due.
    pub settles_at: SystemTime,
    pub tags: BTreeMap<String, String>,
}

impl HarnessEndpointRecord {
    /// The status this endpoint reports at `now`: the transient one until the
    /// transition the clock owes comes due, the settled one afterwards.
    pub fn status_at(&self, now: SystemTime) -> &str {
        if now < self.settles_at {
            &self.transient_status
        } else {
            &self.settled_status
        }
    }

    /// The version this endpoint is SERVING at `now`.
    ///
    /// An endpoint serves the version it points to only once the transition onto it has
    /// come due; until then it serves whatever it served before, which is nothing at all
    /// for an endpoint that was only just created — exactly the difference the model
    /// documents between `liveVersion` and `targetVersion`.
    fn live_version(&self, now: SystemTime) -> Option<String> {
        if now < self.settles_at {
            self.live_version.map(|version| version.to_string())
        } else {
            Some(self.target_version.to_string())
        }
    }

    /// This endpoint as every harness-endpoint operation reports it at `now`, for
    /// the harness that holds it.
    pub fn endpoint(&self, harness_id: &str, harness_name: &str, now: SystemTime) -> HarnessEndpoint {
        self.endpoint_with_status(harness_id, harness_name, self.status_at(now).to_string(), now)
    }

    /// This endpoint reported with `status` instead of the one the clock resolves
    /// — the delete path, which reports the endpoint it just removed as
    /// `DELETING`.
    pub fn endpoint_with_status(
        &self,
        harness_id: &str,
        harness_name: &str,
        status: String,
        now: SystemTime,
    ) -> HarnessEndpoint {
        HarnessEndpoint {
            harness_id: harness_id.to_string(),
            harness_name: harness_name.to_string(),
            endpoint_name: self.endpoint_name.clone(),
            arn: self.endpoint_arn.clone(),
            status,
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            live_version: self.live_version(now),
            target_version: Some(self.target_version.to_string()),
            description: self.description.clone(),
            // Reported only for an endpoint whose create or update failed; one
            // this emulator drives reaches READY, which has no failure.
            failure_reason: None,
        }
    }
}
