// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-networkflowmonitor-networkflowmonitor service.
//!
//! The records here are the ONLY place a Network Flow Monitor scope, monitor,
//! performance monitor or query of any of this service's query families exists
//! ([`QueryKind`], the performance-monitor plane included): every implemented handler
//! in `src/ops/` mints into this store or reads out of it, so a create is observable
//! by the next get/list, a delete by the next reader, and a started query by the next
//! status poll.
//!
//! Two things this slice deliberately does NOT emulate, so a reader does not
//! mistake a modelled error for reachable behaviour: PRINCIPAL authorization (the
//! emulator holds no principals to evaluate, so no handler decides what a caller
//! may do) and throttling (`ThrottlingException`, likewise). The emulator verifies
//! request signatures in the framework, before any handler runs.
//!
//! `AccessDeniedException` is still reachable, for the one condition that does not
//! need a principal: a CREATE that names a scope the store does not hold cannot
//! report the reference it was handed as an absence of the resource it is minting,
//! and a reference it cannot resolve it also cannot authorize, so that is the
//! modelled 403 ([`reference_denied`]). The operations of the QUERY interface that
//! resolve their owner word the same unresolvable reference differently, because
//! resolving that owner is the first thing they do with the caller's input
//! ([`query_owner_missing`], which names them).

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::time::{Duration, SystemTime};

use crate::ops::types::{
    AccessDeniedException, ConflictException, CreateMonitorInput, CreateScopeInput,
    FilterParameter, InternalServerException, MonitorLocalResource, MonitorRemoteResource,
    QueryField, ResourceNotFoundException, ServiceQuotaExceededException, TargetId, TargetResource,
    UpdateMonitorInput, ValidationException,
};

mod create_tokens;
mod monitor_regions;
mod page_tokens;
mod performance_monitors;
mod query_handles;
mod query_schema;
mod update_tokens;
mod query_window;
pub use query_schema::*;
pub use query_window::*;

pub use create_tokens::*;
pub use monitor_regions::*;
pub use page_tokens::*;
pub use performance_monitors::*;
pub use query_handles::*;
pub use update_tokens::*;

/// The Region an ARN carries when the request is unsigned, so no SigV4 credential
/// scope names one.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The ARN service namespace for every resource this service mints
/// (`OPERATIONS.md`: "ARN namespace: `networkflowmonitor`").
pub const ARN_SERVICE: &str = "networkflowmonitor";

/// The ARN resource type of a scope.
pub const SCOPE_RESOURCE: &str = "scope";

/// The ARN resource type of a monitor. A PERFORMANCE monitor carries its own
/// ([`PERFORMANCE_MONITOR_RESOURCE`]).
pub const MONITOR_RESOURCE: &str = "monitor";

/// How long a freshly created MONITOR stays in the non-terminal status the model
/// documents for it (`MonitorStatus` `PENDING`: "The monitor is in the process of
/// being created") before the clock owes it the terminal `ACTIVE`.
///
/// AWS does not document how long a monitor takes, so this span is chosen rather
/// than cited: long enough that a caller acting straight after the create still
/// observes the transient status, short enough that a client script does not wait.
/// The due instant is stored on the record ([`Monitor::active_at`]) and materialized
/// by whichever call runs after it falls due — nothing ever sleeps.
///
/// A SCOPE has no such span: its terminal status is owed from the instant its create
/// returns ([`Scope::succeeded_at`]), so the status a caller reads back never depends
/// on how it spaces its polls. Neither has a PERFORMANCE monitor, which its own create
/// answers `ACTIVE` ([`PerformanceMonitor`]).
pub const PROVISIONING_DELAY: Duration = Duration::from_millis(500);

/// The most items a `@paginated` list in this service returns in one page,
/// including when `maxResults` is absent. It is `MaxResults`' own `@range` maximum
/// (1..25), so no page can exceed what the model lets a caller ask for.
pub const MAX_PAGE_SIZE: i32 = 25;

/// The most tags one resource carries, from `TagMap`'s own `@length` maximum
/// (0..200, `smithy_query(query="shape",shape="TagMap")`). It bounds what
/// `TagResource` can MERGE onto a resource: the model refuses a single request
/// carrying more than 200 entries at the boundary, and this is what keeps repeated
/// requests from growing a resource's tag set past what `ListTagsForResource` is
/// allowed to answer with.
pub const MAX_TAGS: usize = 200;

// What the ARN-ADDRESSED tagging surface refuses a `resourceArn` it holds no resource under
// with: nothing of this service's own, which is why no constant of it stands here.
//
// That surface is asked for no resource class of this service — one member addresses a
// scope, a monitor and a performance monitor alike — so its refusals carry the class, the
// status and the fixed wording of the layer that serves it, which the fleet keeps in one
// place (`service_common::tagging_refusal`). Nothing of them is spelled in this crate; the
// renderers below are for the operations that ARE asked for one named class.

/// The most scopes one account holds in one Region — Network Flow Monitor's
/// published quota for the `scope` resource, which is ONE.
///
/// A scope is "all the resources for a specific root account" (`ScopeId`'s own
/// documentation), and the service holds a single one of them per account and
/// Region: a `CreateScope` that would claim a second slot in the Region the
/// request is made in is refused with the modelled
/// `ServiceQuotaExceededException` (HTTP 402, [`quota_exceeded`]) rather than
/// minting another topology for the same account. Deleting the scope frees the
/// slot again, so the quota bounds what the store holds rather than how many
/// creates a caller may make.
pub const SCOPE_QUOTA: usize = 1;

/// The most scopes this emulator holds at once ACROSS Regions.
///
/// [`SCOPE_QUOTA`] bounds what one Region's slot holds, and the Region comes from
/// the request's own credential scope, so without this the store would still grow
/// one record per Region a caller names. It is the emulator's own ceiling rather
/// than a published quota — chosen well above the number of Regions a client
/// script uses — and a create past it is refused with the same modelled
/// `ServiceQuotaExceededException` (HTTP 402). Deleting a scope frees its slot.
pub const MAX_SCOPES: usize = 100;

/// The most monitors this emulator holds at once, refused with the same modelled
/// `ServiceQuotaExceededException` (HTTP 402). Deleting a monitor frees its slot
/// (and the idempotency record that named it), so the store's size is bounded by
/// the live resources: at most `MAX_MONITORS` records, each holding at most
/// [`MAX_MONITOR_RESOURCES`] entries per resource list and [`MAX_UPDATE_TOKENS`]
/// remembered client tokens. Unlike [`SCOPE_QUOTA`] this number is the emulator's
/// own ceiling rather than a published quota.
pub const MAX_MONITORS: usize = 100;

/// The most queries this emulator holds at once — every query family of this service
/// counted together, because one map holds them all
/// ([`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::queries`]) — for the same
/// reason and with the same refusal as [`MAX_MONITORS`]: a `StartQuery*` past it is
/// refused with the modelled `ServiceQuotaExceededException` (HTTP 402), which all
/// four `StartQuery*` operations declare, rather than letting an unauthenticated
/// caller grow this process's memory one query record at a time. A query record is
/// fixed size (the window, the terms it was started with and its status), so the
/// store's query half is bounded by this number alone. AWS publishes its own query
/// quota and it is not this number; this is the emulator's own ceiling, chosen well
/// above what a client script needs.
pub const MAX_QUERIES: usize = 200;

/// How long a freshly started query stays `QUEUED` before the clock owes it
/// `RUNNING`, and how long it stays `RUNNING` before the clock owes it the terminal
/// `SUCCEEDED` (`QueryStatus`: QUEUED | RUNNING | SUCCEEDED | FAILED | CANCELED).
///
/// AWS does not document how long a query of this service's query interface takes, so
/// both spans are chosen rather than cited: long enough that a caller polling straight after
/// `StartQuery*` still observes `QUEUED`, short enough that a client script does not
/// wait. The due instants are stored on the record ([`Query::running_at`],
/// [`Query::succeeded_at`]) and materialized by whichever call runs after they fall
/// due — nothing ever sleeps.
pub const QUERY_RUNNING_DELAY: Duration = Duration::from_millis(250);

/// The second half of the span [`QUERY_RUNNING_DELAY`] documents: when a query
/// started at `t` is owed `SUCCEEDED`.
pub const QUERY_COMPLETION_DELAY: Duration = Duration::from_millis(500);

/// What a `queryId` names in the modelled errors of the query operations.
pub const QUERY_RESOURCE: &str = "query";

/// The HTTP status a successful TAG MUTATION of this service answers with.
///
/// `TagResource` and `UntagResource` leave their success code defaulted in the model
/// (`@http` carries no `code:`, i.e. `codeDefaulted: true`,
/// `smithy_query(query="operation",operation="TagResource,UntagResource")`), so the
/// Smithy default of 200 is not a statement about this service: the status of a
/// bodiless success is a BEHAVIOURAL fact, and the recorded AWS responses are what
/// state it — a successful tag write answers 204 No Content, because its output shape
/// (`TagResourceOutput`/`UntagResourceOutput`) declares no members and there is
/// nothing for a client to parse. A 200 there promises an entity the response does not
/// carry, so every client path gated on 204 takes the wrong branch.
///
/// This is NOT extended to the other operations of this model whose output structure
/// is also memberless (`DeleteScope`, `DeleteMonitor`, `StopQuery*`): their codes are
/// defaulted too, no recorded response in this corpus states their status, and the
/// model's 200 is all there is to go on until one does.
pub const NO_CONTENT_SUCCESS_STATUS: u16 = 204;

/// The most entries one monitor's `localResources` or `remoteResources` list
/// holds, and the most entries one request may name in any ONE of its resource
/// lists (`CreateMonitor`'s two, `UpdateMonitor`'s four).
///
/// Neither `MonitorLocalResources` nor `MonitorRemoteResources` carries a
/// `@length`, so nothing before a handler caps how long these lists grow, and an
/// entry's `identifier` is caller-chosen free text: without a ceiling here a
/// caller repeating `UpdateMonitor` with fresh identifiers grows one record — and
/// the work every later call does over it — without limit. A request that would
/// leave a list past this ceiling is refused with the modelled
/// `ValidationException` (HTTP 400, naming the member), which is the refusal both
/// operations model for a member they will not accept. AWS publishes its own
/// quota and it is not this number; this is the emulator's own ceiling, chosen
/// well above what a client script needs.
pub const MAX_MONITOR_RESOURCES: usize = 100;

/// The fewest entries one monitor's `localResources` list holds — the model's own
/// minimum, from `CreateMonitor`'s `localResources`
/// (`@required` plus `@length(min: 1)`:
/// `smithy_query(query="operation",operation="CreateMonitor")`): a create naming
/// fewer is refused by the boundary validator before a handler runs, and this is
/// what keeps an UPDATE from leaving a stored monitor outside the same bound. A
/// monitor with no local resource has nowhere the agent runs, so it is not a
/// monitor the create could have minted.
///
/// `remoteResources` has NO counterpart: it is optional on the create and carries
/// no `@length`, so emptying the remote list leaves a monitor the create could
/// have minted and stays allowed.
pub const MIN_MONITOR_LOCAL_RESOURCES: usize = 1;

/// The most targets one scope's `targets` list holds, and the most targets one
/// request may name in `CreateScope`'s `targets` or in either of `UpdateScope`'s
/// two lists.
///
/// The scope counterpart of [`MAX_MONITOR_RESOURCES`], for the same reason: a
/// target's identity includes its caller-chosen `accountId`, so without a ceiling
/// a caller naming fresh account ids — all at once in a create, or a few per
/// `UpdateScope` — would grow one stored record, and the work every later call
/// does over it, without limit. `TargetResourceList` carries `@length(1, 1000)`
/// on `CreateScope`'s `targets` and on both of `UpdateScope`'s members
/// (`smithy_query(query="operation",operation="CreateScope,UpdateScope")`), so the
/// boundary validator lets ten times this many targets reach a handler: EVERY
/// write path of a scope's `targets` is held to this ceiling itself — the create
/// on the list it would store, the update on the list it would leave behind — so a
/// scope past it can neither be minted nor grown into. A request that would leave
/// a scope past it is refused with the modelled `ValidationException` (HTTP 400,
/// naming the member), the refusal both operations model for a member they will
/// not accept.
pub const MAX_SCOPE_TARGETS: usize = 100;

/// How many `clientToken`s of already-applied updates a monitor remembers, so a
/// replayed `@idempotent` update is recognized as a replay instead of applying
/// twice ([`Monitor::update_replayed`]).
///
/// AWS does not document how long a client token is remembered, so this window is
/// chosen rather than cited: deep enough that a retry — even behind a few other
/// updates to the same monitor — is still recognized, and bounded so that a caller
/// issuing updates forever cannot grow this process's memory without limit. The
/// oldest token is forgotten first.
pub const MAX_UPDATE_TOKENS: usize = 64;

/// `ScopeStatus`, the lifecycle status of a scope. The wire values are the model's
/// (SUCCEEDED | IN_PROGRESS | FAILED | DEACTIVATING | DEACTIVATED); only the ones
/// this slice can produce are modelled here, and the others arrive with the
/// operations that move a scope into them. `DeleteScope` is not one of them: it
/// removes the scope outright, so no reader sees a deactivation status for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeStatus {
    /// The scope is being set up: the status a create answers with.
    InProgress,
    /// The scope is ready, and metrics can be requested for its topology.
    Succeeded,
}

impl ScopeStatus {
    /// The value this status serializes as.
    pub fn as_wire(self) -> &'static str {
        match self {
            Self::InProgress => "IN_PROGRESS",
            Self::Succeeded => "SUCCEEDED",
        }
    }
}

/// `MonitorStatus`, the lifecycle status of a monitor. As with [`ScopeStatus`],
/// only the values this slice produces are modelled; `INACTIVE`, `ERROR` and
/// `DELETING` arrive with the operations that produce them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorStatus {
    /// "The monitor is in the process of being created" — the status a MONITOR's
    /// create answers with, until the clock owes it [`Self::Active`]
    /// ([`PROVISIONING_DELAY`]). A performance monitor's create answers
    /// [`Self::Active`] outright.
    Pending,
    /// "The monitor is active."
    Active,
}

impl MonitorStatus {
    /// The value this status serializes as.
    pub fn as_wire(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Active => "ACTIVE",
        }
    }
}

/// What an ARN in [`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::arn_index`]
/// names: the store it lives in and its key there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceRef {
    /// A scope, by `scopeId`.
    Scope(String),
    /// A monitor, by `monitorName`.
    Monitor(String),
    /// A performance monitor, by `monitorName`. Its own variant because a monitor
    /// and a performance monitor of one name are two resources in two stores.
    PerformanceMonitor(String),
}

/// The tag-writable view of one resource of this service: the `tags` the stored
/// record carries and, for a record that reports when it was last modified, the
/// field that says so.
///
/// `tags` is a member of the record every reader of such a resource reports
/// (`GetMonitor`'s and `GetPerformanceMonitor`'s `tags`), so a tag write is a
/// change to the record and not just to a side table — which is why the write goes
/// through this view rather than through a bare `&mut` map: [`Self::edit`] is the
/// one place that states what a tag write does to the record's timestamp. A
/// scope's record reports no such timestamp (`GetScope`'s output declares no
/// `modifiedAt` member), so its view carries none and a tag write there has
/// nothing to move.
#[derive(Debug)]
pub struct TaggedResource<'a> {
    /// The record's own tag map — the very field a read of this resource reports.
    tags: &'a mut BTreeMap<String, String>,
    /// The record's "last modified" instant, for a record that has one.
    modified_at: Option<&'a mut SystemTime>,
}

impl TaggedResource<'_> {
    /// The tags the record carries as it stands, for a writer that has to decide
    /// what its request would leave behind before it applies it.
    pub fn tags(&self) -> &BTreeMap<String, String> {
        self.tags
    }

    /// Apply `edit` to the record's tags, moving the record's "last modified"
    /// instant to `now` when the edit left a different tag set behind.
    ///
    /// This is the tag-writing side of the one rule this service's records follow
    /// for that timestamp — the same one [`Monitor::settle`] applies to a status
    /// transition and an update applies to a resource-list edit
    /// ([`Monitor::apply_update`]): it names the instant of the last change to the
    /// record a reader can see, so it moves exactly when a write changed the
    /// record, and a write that leaves the tags as they were is a no-op.
    pub fn edit(&mut self, now: SystemTime, edit: impl FnOnce(&mut BTreeMap<String, String>)) {
        let before = self.tags.clone();
        edit(&mut *self.tags);
        if *self.tags == before {
            return;
        }
        if let Some(modified_at) = self.modified_at.as_deref_mut() {
            *modified_at = now;
        }
    }
}

/// A Network Flow Monitor scope, as this emulator holds it.
#[derive(Debug, Clone)]
pub struct Scope {
    /// `scopeId`.
    pub scope_id: String,
    /// `scopeArn`.
    pub scope_arn: String,
    /// The Region this scope lives in: the one the create request was made in,
    /// which is also its ARN's Region segment. A scope is a per-account/Region
    /// resource, so this is what [`SCOPE_QUOTA`] is counted per
    /// ([`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::scopes_in_region`]).
    pub region: String,
    /// `status`.
    pub status: ScopeStatus,
    /// `targets` — the Region/account pairs this scope covers, as a SET
    /// keyed by [`target_identity`] ([`deduped_entries`], [`merged_entries`]): a
    /// pair is held once whether the create named it twice or an update added it.
    pub targets: Vec<TargetResource>,
    /// The tags the create request carried.
    pub tags: BTreeMap<String, String>,
    /// When the clock owes this scope its terminal status: the instant the create
    /// that minted it returned, because setting a scope up is finished by the time
    /// the create answers — the create reports the non-terminal `IN_PROGRESS` the
    /// record is minted with, and the first read that follows it reports
    /// `SUCCEEDED`. A scope therefore has no provisioning span of the host clock
    /// for a caller's polling cadence to miss ([`PROVISIONING_DELAY`], which is the
    /// monitor's).
    pub succeeded_at: SystemTime,
    /// When this scope was created.
    pub created_at: SystemTime,
}

impl Scope {
    /// Materialize the status change the clock has already made due. Called by
    /// every handler before it reads or writes, so a reporting operation reports
    /// what a caller would see at this instant without changing anything a later
    /// caller would not already have seen.
    fn settle(&mut self, now: SystemTime) {
        if self.status == ScopeStatus::InProgress && now >= self.succeeded_at {
            self.status = ScopeStatus::Succeeded;
        }
    }
}

/// A Network Flow Monitor monitor, as this emulator holds it.
#[derive(Debug, Clone)]
pub struct Monitor {
    /// `monitorName` — unique within the store, and this monitor's key.
    pub monitor_name: String,
    /// `monitorArn`.
    pub monitor_arn: String,
    /// `monitorStatus`.
    pub monitor_status: MonitorStatus,
    /// The `scopeArn` this monitor was created under.
    pub scope_arn: String,
    /// The Region this monitor lives in: the one its create request was made in,
    /// which is also its ARN's Region segment. The monitor measures flows from
    /// hosts in this Region, so it is the Region its resource lists are held
    /// against on every write path ([`cross_region_resources`]) — the monitor
    /// counterpart of [`Scope::region`].
    pub region: String,
    /// `localResources`.
    pub local_resources: Vec<MonitorLocalResource>,
    /// `remoteResources` — empty when the create request carried none.
    pub remote_resources: Vec<MonitorRemoteResource>,
    /// The tags the create request carried.
    pub tags: BTreeMap<String, String>,
    /// `createdAt`.
    pub created_at: SystemTime,
    /// `modifiedAt`.
    pub modified_at: SystemTime,
    /// When the clock owes this monitor its terminal status.
    pub active_at: SystemTime,
    /// The `clientToken`s of the updates already applied to this monitor, each
    /// with the fingerprint of the change it carried ([`update_fingerprint`]),
    /// oldest first and at most [`MAX_UPDATE_TOKENS`] of them. A deque rather than
    /// a map because the eviction order is what bounds it; the tokens go away with
    /// the monitor.
    pub update_tokens: VecDeque<(String, String)>,
}

impl Monitor {
    /// The monitor counterpart of [`Scope::settle`]. Reaching `ACTIVE` is a change
    /// to the monitor, so `modifiedAt` moves to the instant that change fell due —
    /// the stored due instant, never "now", so two readers see one value.
    fn settle(&mut self, now: SystemTime) {
        if self.monitor_status == MonitorStatus::Pending && now >= self.active_at {
            self.monitor_status = MonitorStatus::Active;
            self.modified_at = self.active_at;
        }
    }

    /// What `token` means for this monitor, given the change `fingerprint` the
    /// request carries ([`update_fingerprint`]) — the one replay rule every update
    /// of this service follows ([`replay_of`]), so a retried update neither applies
    /// twice nor moves `modifiedAt` again.
    pub fn update_replay(&self, token: Option<&str>, fingerprint: &str) -> UpdateReplay {
        replay_of(&self.update_tokens, token, fingerprint)
    }

    /// Remember `token` as having applied the change `fingerprint` describes,
    /// forgetting the oldest once the window is full ([`remember`]).
    pub fn remember_update(&mut self, token: String, fingerprint: String) {
        remember(&mut self.update_tokens, token, fingerprint);
    }

    /// Apply an `UpdateMonitor` request's additions and removals to this monitor's
    /// resource lists, answering whether the stored record actually changed (which
    /// is what decides whether `modifiedAt` moves).
    ///
    /// Each list is edited as a SET keyed by an entry's identity (`type` +
    /// `identifier`): the removals land first and then the additions, so
    /// repeating either is a no-op rather than a duplicate or an error. A request
    /// naming one resource in BOTH an add and a remove list never reaches here —
    /// it is refused as a contradiction before the monitor is read.
    ///
    /// A request that would leave a stored list outside the bounds the create's
    /// members carry is refused: past [`MAX_MONITOR_RESOURCES`], or below
    /// [`MIN_MONITOR_LOCAL_RESOURCES`] for the local list, whose model minimum the
    /// update path has to keep for itself — and so is one that would leave the
    /// lists naming places a monitor of this Region cannot measure flows between
    /// ([`cross_region_resources`], decided over the lists this update would leave
    /// behind rather than over the entries it names). The answer is the modelled
    /// `ValidationException` to refuse the request with, and NOTHING is applied,
    /// so a refused update leaves the record exactly as it was. The request's own
    /// list lengths are refused earlier, by [`request_overflow`], before this
    /// monitor is touched or the request is fingerprinted.
    pub fn apply_update(
        &mut self,
        input: &UpdateMonitorInput,
    ) -> Result<bool, ValidationException> {
        let local_to_add = input.local_resources_to_add.as_deref().unwrap_or_default();
        let local_to_remove = input
            .local_resources_to_remove
            .as_deref()
            .unwrap_or_default();
        let remote_to_add = input.remote_resources_to_add.as_deref().unwrap_or_default();
        let remote_to_remove = input
            .remote_resources_to_remove
            .as_deref()
            .unwrap_or_default();

        let local = merged_entries(&self.local_resources, local_to_remove, local_to_add);
        if let Some(refusal) = list_overflow(
            &[("localResourcesToAdd", local.len())],
            MAX_MONITOR_RESOURCES,
            too_many_resources,
        ) {
            return Err(refusal);
        }
        if local.len() < MIN_MONITOR_LOCAL_RESOURCES {
            return Err(field_validation(
                "localResourcesToRemove",
                no_local_resources_left(),
            ));
        }
        let remote = merged_entries(&self.remote_resources, remote_to_remove, remote_to_add);
        if let Some(refusal) = list_overflow(
            &[("remoteResourcesToAdd", remote.len())],
            MAX_MONITOR_RESOURCES,
            too_many_resources,
        ) {
            return Err(refusal);
        }

        // The Region rule of this monitor's own Region, over the lists this update
        // would leave behind: a monitor cannot be GROWN into a pair of lists the
        // create that minted it could not have stored.
        if let Some(refusal) = cross_region_resources(&local, &remote, &self.region) {
            return Err(refusal);
        }

        // "The last date and time that the monitor was modified": the record
        // changed only if a list really ended up different, so a request whose
        // removals and additions cancel out is a no-op.
        let changed = !same_entries(&local, &self.local_resources)
            || !same_entries(&remote, &self.remote_resources);
        self.local_resources = local;
        self.remote_resources = remote;
        Ok(changed)
    }
}

/// Which query family a record is, and so which operations reach it: the model binds
/// FOUR independent query lifecycles over four different URI families — the three
/// top-contributors families and the performance-monitor one — each with its own
/// `StartQuery*`, `StopQuery*`, `GetQueryStatus*` and `GetQueryResults*`. A `queryId`
/// minted by one is not a query of another, so the kind is part of a lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryKind {
    /// `POST /monitors/{monitorName}/topContributorsQueries`.
    MonitorTopContributors,
    /// `POST /workloadInsights/{scopeId}/topContributorsQueries`.
    WorkloadInsightsTopContributors,
    /// `POST /workloadInsights/{scopeId}/topContributorsDataQueries`.
    WorkloadInsightsTopContributorsData,
    /// `POST /performance-monitors/{monitorName}/queries`.
    PerformanceMonitor,
}

impl QueryKind {
    /// The families whose `owner` is a SCOPE — the `scopeId` their URI carries —
    /// rather than a monitor name. A scope owns every query of these, so a delete of
    /// the scope takes all of them with it
    /// ([`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::drop_scope_queries`]).
    pub const SCOPE_OWNED: [Self; 2] = [
        Self::WorkloadInsightsTopContributors,
        Self::WorkloadInsightsTopContributorsData,
    ];

    /// The KIND of resource a query of this family hangs off, as the resource type its
    /// ARN carries: a monitor for the monitor top-contributors family
    /// ([`MONITOR_RESOURCE`]), a scope for the two workload-insights families
    /// ([`SCOPE_RESOURCE`], the families [`Self::SCOPE_OWNED`] names) and a performance
    /// monitor for the performance-monitor family ([`PERFORMANCE_MONITOR_RESOURCE`]).
    ///
    /// This is the one variable part of the sentence the top-contributors families word
    /// an owner the store does not hold with
    /// ([`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::query_owner_refusal`]),
    /// so which owner a family names is stated here, beside the store that owner lives
    /// in, rather than at each call site that resolves one.
    pub fn owner_resource(self) -> &'static str {
        match self {
            Self::MonitorTopContributors => MONITOR_RESOURCE,
            Self::WorkloadInsightsTopContributors | Self::WorkloadInsightsTopContributorsData => {
                SCOPE_RESOURCE
            }
            Self::PerformanceMonitor => PERFORMANCE_MONITOR_RESOURCE,
        }
    }
}

/// `QueryStatus`, the lifecycle status of a query. The wire values are the model's
/// (QUEUED | RUNNING | SUCCEEDED | FAILED | CANCELED); `FAILED` is not modelled
/// here because nothing in this emulator makes a query fail — a query whose window
/// holds no observed network flow still succeeds, with no rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryStatus {
    /// The query has been accepted and not started yet: the status a start
    /// answers with.
    Queued,
    /// The query is running.
    Running,
    /// The query finished and its results can be read.
    Succeeded,
    /// The query was stopped by `StopQuery*` before it finished.
    Canceled,
}

impl QueryStatus {
    /// The value this status serializes as.
    pub fn as_wire(self) -> &'static str {
        match self {
            Self::Queued => "QUEUED",
            Self::Running => "RUNNING",
            Self::Succeeded => "SUCCEEDED",
            Self::Canceled => "CANCELED",
        }
    }

    /// Whether this status is terminal: the query will not move again on its own.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Canceled)
    }
}

/// What a query was started WITH: the members of its own `StartQuery*` request that
/// its results are reported from.
///
/// The two query planes of this service name different ones — the three
/// top-contributors families name a metric and a destination category, and the
/// performance-monitor family names a query type and its filters — so a record
/// holds whichever its own plane carries rather than an empty member standing in
/// for the other's.
#[derive(Debug, Clone)]
pub enum QueryTerms {
    /// A top-contributors query: the `metricName` whose unit its rows are reported
    /// in, and the `destinationCategory` it was started for.
    TopContributors {
        /// `metricName`.
        metric_name: String,
        /// `destinationCategory`.
        destination_category: String,
    },
    /// A performance-monitor query: the `queryType` whose schema its results are
    /// reported under, and the `filterParameters` the request carried.
    Paths {
        /// `queryType`.
        query_type: String,
        /// `filterParameters`, in request order and empty when the request carried
        /// none.
        filters: Vec<FilterParameter>,
    },
}

impl QueryTerms {
    /// The `metricName` this query was started with, or `None` for a plane that
    /// names no metric: what decides the `unit` a top-contributors result set is
    /// reported in ([`metric_unit`]).
    pub fn metric_name(&self) -> Option<&str> {
        match self {
            Self::TopContributors { metric_name, .. } => Some(metric_name.as_str()),
            Self::Paths { .. } => None,
        }
    }

    /// The `queryType` this query was started with, or `None` for a plane that
    /// names no query type.
    pub fn query_type(&self) -> Option<&str> {
        match self {
            Self::TopContributors { .. } => None,
            Self::Paths { query_type, .. } => Some(query_type.as_str()),
        }
    }
}

/// A query of either of this service's query planes, as this emulator holds it.
///
/// The record is everything the `StartQuery*` request asked for plus the lifecycle
/// the clock drives, so `GetQueryStatus*` and `GetQueryResults*` answer from what
/// was started rather than from their own arguments.
#[derive(Debug, Clone)]
pub struct Query {
    /// `queryId` — unique within the store, and this query's key.
    pub query_id: String,
    /// Which query lifecycle this record belongs to.
    pub kind: QueryKind,
    /// The resource the query was started for: the `monitorName` of a monitor or
    /// performance-monitor query, the `scopeId` of a workload-insights one. A query
    /// is only reachable under the resource it was started for.
    pub owner: String,
    /// What the query was started with, as its own plane names it.
    pub terms: QueryTerms,
    /// `startTime` — the beginning of the window the query covers, kept exactly as
    /// the request carried it.
    pub start_time: ::aws_smithy_types::DateTime,
    /// `endTime` — the end of that window.
    pub end_time: ::aws_smithy_types::DateTime,
    /// `limit`, when the request carried one.
    pub limit: Option<i32>,
    /// `status`.
    pub status: QueryStatus,
    /// When the clock owes this query `RUNNING`.
    pub running_at: SystemTime,
    /// When the clock owes this query `SUCCEEDED`.
    pub succeeded_at: SystemTime,
}

impl Query {
    /// The query counterpart of [`Scope::settle`]: materialize the status changes
    /// the clock has already made due. A terminal status never moves, so a query
    /// `StopQuery*` canceled stays canceled however long the completion instant it
    /// would otherwise have reached is past.
    fn settle(&mut self, now: SystemTime) {
        if self.status == QueryStatus::Queued && now >= self.running_at {
            self.status = QueryStatus::Running;
        }
        if self.status == QueryStatus::Running && now >= self.succeeded_at {
            self.status = QueryStatus::Succeeded;
        }
    }

    /// What `StopQuery*` does to this query: cancel it while it is still moving,
    /// and nothing at all once it has reached a terminal status.
    ///
    /// The stop is modelled as an idempotent fire-and-forget — `@idempotent`, an
    /// EMPTY output shape, and no status of its own to report — so it asks only
    /// that the query not go on running, which is already true of a query that
    /// finished or was already canceled. Such a query KEEPS the outcome it
    /// reached, so a later `GetQueryStatus*` still reports it, and the call
    /// succeeds: refusing the retry of a stop that already landed, or the
    /// defensive stop a cleanup path makes, would fail a request the service has
    /// nothing left to do for.
    pub fn stop(&mut self) {
        if !self.status.is_terminal() {
            self.status = QueryStatus::Canceled;
        }
    }
}

/// The `MetricUnit` a metric's values are reported in, from the metric's own
/// meaning: a byte count for data transferred, a duration for a round trip, and a
/// plain count for the two event metrics.
///
/// The values are `MetricUnit`'s own (`smithy_query(query="shape",
/// shape="MetricUnit")`: Seconds | … | Bytes | … | Count | …), and the metrics are
/// the union of `MonitorMetric` (ROUND_TRIP_TIME | TIMEOUTS | RETRANSMISSIONS |
/// DATA_TRANSFERRED) and `WorkloadInsightsMetric` (TIMEOUTS | RETRANSMISSIONS |
/// DATA_TRANSFERRED), so one function serves both query families. A metric the
/// model does not declare cannot reach here — the boundary validator refuses it
/// against `MonitorMetric`/`WorkloadInsightsMetric` before a handler runs — so an
/// unknown name is reported as `None`, the unit the model has for "no unit".
pub fn metric_unit(metric_name: &str) -> &'static str {
    match metric_name {
        "DATA_TRANSFERRED" => "Bytes",
        "ROUND_TRIP_TIME" => "Milliseconds",
        "TIMEOUTS" | "RETRANSMISSIONS" => "Count",
        _ => "None",
    }
}

/// A create request's `tags` as a record holds them: ordered, and empty when the
/// member is absent.
pub fn tags_of(tags: Option<&HashMap<String, String>>) -> BTreeMap<String, String> {
    tags.map(|tags| {
        tags.iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    })
    .unwrap_or_default()
}

/// The stored tags as the wire carries them: present only when the resource has
/// any, so a resource created without tags reports none rather than an empty map.
pub fn tags_for_output(tags: &BTreeMap<String, String>) -> Option<HashMap<String, String>> {
    if tags.is_empty() {
        None
    } else {
        Some(
            tags.iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        )
    }
}

/// The stored tags as a TAG LISTING carries them: always a map, and empty when
/// the resource has none.
///
/// `tags` is the whole of `ListTagsForResource`'s output ("Returns all the tags for
/// a resource"), so an untagged resource answers `{}` — the listing says "this
/// resource has no tags" rather than leaving the one member it has unset. The
/// create/read shapes use [`tags_for_output`] instead, where the record's other
/// members already say what was read.
pub fn tags_as_map(tags: &BTreeMap<String, String>) -> HashMap<String, String> {
    tags.iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// A stored instant as a response of this service carries it: a `timestamp` whose
/// value this wire reports as the protocol's own number of seconds since the epoch,
/// at the MILLISECOND resolution this service keeps its records at.
///
/// Every instant this service reports targets its own `Iso8601Timestamp`
/// (`smithy_query(query="shape",shape="Iso8601Timestamp")`), a bare `timestamp`
/// carrying no `@timestampFormat`, and no member reporting one overrides it — so the
/// FORM is whatever `restJson1` writes a format-less timestamp as, which is that
/// number rather than a date-time string. What this function settles is the
/// RESOLUTION of the value: a record of this service names its instants to the
/// millisecond, so a reading the host clock handed back at a finer resolution is
/// truncated to whole milliseconds and the number carries at most three fractional
/// digits.
///
/// One home for the rule, called by every handler that reports an instant, so a
/// create, a read and an update of one record all report that record's instants the
/// same way.
pub fn reported_instant(at: SystemTime) -> ::aws_smithy_types::DateTime {
    let at = ::aws_smithy_types::DateTime::from(at);
    match at.to_millis() {
        Ok(millis) => ::aws_smithy_types::DateTime::from_millis(millis),
        // An instant outside the range that conversion can express keeps the reading
        // it came with: this truncates an instant, it never substitutes another one.
        Err(_) => at,
    }
}

/// The account id a `TargetId` union carries. `accountId` is its only member
/// today ("currently, a target is always an Amazon Web Services account"), so an
/// id that is not one compares equal to nothing.
pub fn target_account_id(id: &TargetId) -> &str {
    match id {
        TargetId::accountId(account_id) => account_id.as_str(),
    }
}

/// The account that owns every resource this emulator holds — the account segment
/// of every ARN it mints. A scope is "all the resources for a specific root
/// account", and that root account here is the emulator's own.
pub fn owner_account_id() -> &'static str {
    ::engine::emulator_account_id()
}

/// An entry of a list that an update edits as a SET: the scope's `targets` and a
/// monitor's `localResources` / `remoteResources`.
///
/// `MonitorLocalResource` and `MonitorRemoteResource` are generated wire shapes
/// that derive no `PartialEq` and share no trait, so this is how ONE comparison
/// serves both lists (and any further resource list the service grows). It is
/// `pub` only because the handlers' entry points ([`deduped_entries`]) are
/// generic over it; nothing outside this module implements it.
pub trait MonitorResource {
    /// The entry's `type` member.
    fn resource_type(&self) -> &str;
    /// The entry's `identifier` member.
    fn identifier(&self) -> &str;
}

impl MonitorResource for MonitorLocalResource {
    fn resource_type(&self) -> &str {
        self.r#type.as_str()
    }

    fn identifier(&self) -> &str {
        self.identifier.as_str()
    }
}

impl MonitorResource for MonitorRemoteResource {
    fn resource_type(&self) -> &str {
        self.r#type.as_str()
    }

    fn identifier(&self) -> &str {
        self.identifier.as_str()
    }
}

/// How ONE entry of a list this service edits as a SET is identified: the value
/// two entries are the same entry when they agree on.
///
/// A monitor resource is identified by two members (`type` + `identifier`,
/// [`identity`]) and a scope target by three (Region, target type and account,
/// [`target_identity`]), and that arity is the ONLY difference between the two —
/// so the add/remove merge, the overlap check and the list comparison are written
/// ONCE over this trait ([`merged_entries`], [`overlapping_entries`],
/// [`same_entries`]) and each list brings only its key. A further list the service
/// grows joins them by implementing this.
///
/// The key is `Ord` because the identities of a list are collected into a
/// `BTreeSet`, which is what makes one merge cost O((n + m) log n) rather than a
/// scan per entry, and owned so it can be compared against a list that is being
/// rebuilt.
pub trait SetEntry {
    /// The members that say WHICH entry this is.
    type Key: Ord;

    /// This entry's identity.
    fn set_key(&self) -> Self::Key;
}

impl SetEntry for MonitorLocalResource {
    type Key = (String, String);

    fn set_key(&self) -> Self::Key {
        identity(self)
    }
}

impl SetEntry for MonitorRemoteResource {
    type Key = (String, String);

    fn set_key(&self) -> Self::Key {
        identity(self)
    }
}

/// The first entry an update names in BOTH its add list and its remove list, or
/// `None` when the two lists are disjoint.
///
/// An update that names one entry in both says two contradictory things about
/// that entry, which is what makes the REQUEST bad rather than an edit with a
/// winner, so every add/remove pair is checked through here before anything is
/// applied — a monitor's resource lists and a scope's `targets` alike, each keyed
/// by its own [`SetEntry::Key`].
pub fn overlapping_entries<'a, T: SetEntry>(to_add: &'a [T], to_remove: &[T]) -> Option<&'a T> {
    let removed: BTreeSet<T::Key> = to_remove.iter().map(T::set_key).collect();
    to_add
        .iter()
        .find(|entry| removed.contains(&entry.set_key()))
}

/// The list `stored` becomes when a request's removals and additions are applied:
/// every entry `to_remove` does not name, in its stored order, followed by every
/// entry of `to_add` the result does not already hold. Entries are compared by
/// identity ([`SetEntry`]) through a `BTreeSet` of identities, so one call costs
/// O((n + m) log n) rather than a scan per entry.
///
/// This is the ONE add/remove merge of this service: a monitor's local and remote
/// lists, a performance monitor's `targets` and a scope's `targets` are all edited
/// through it, each with its own key, so the order the two lists land in and the
/// rule a repeat is folded away by cannot differ between them. It never grows the
/// result past what it was asked to merge, so the caller bounds the stored list by
/// checking the length it answers with.
pub fn merged_entries<T: SetEntry + Clone>(stored: &[T], to_remove: &[T], to_add: &[T]) -> Vec<T> {
    let removed: BTreeSet<T::Key> = to_remove.iter().map(T::set_key).collect();
    let mut merged: Vec<T> = stored
        .iter()
        .filter(|entry| !removed.contains(&entry.set_key()))
        .cloned()
        .collect();
    let mut present: BTreeSet<T::Key> = merged.iter().map(T::set_key).collect();
    for addition in to_add {
        if present.insert(addition.set_key()) {
            merged.push(addition.clone());
        }
    }
    merged
}

/// The reason text of the modelled 400 for a resource list this service will not
/// hold, built from the request so a caller can fix the request from it alone.
/// `CreateMonitor` refuses its own two lists with it, `UpdateMonitor` its four.
pub fn too_many_resources(named: usize) -> String {
    format!(
        "{named} resources, more than the {MAX_MONITOR_RESOURCES} one monitor list \
         holds in this emulator"
    )
}

/// The reason text of the modelled 400 for an update that would leave a monitor
/// with no local resource: `localResources` is `@required` with `@length(min: 1)`
/// on the create, so a monitor without one is not a monitor a create could have
/// minted. The text is a constant for the condition — the request named no bad
/// value, it asked for a result the resource cannot be left in.
pub fn no_local_resources_left() -> String {
    format!(
        "a monitor has at least {MIN_MONITOR_LOCAL_RESOURCES} local resource, so \
         its last one cannot be removed"
    )
}

/// The scope counterpart of [`too_many_resources`]: the reason text of the
/// modelled 400 for a `targets` list this service will not hold, built from the
/// request so a caller can fix the request from it alone.
pub fn too_many_targets(named: usize) -> String {
    format!(
        "{named} targets, more than the {MAX_SCOPE_TARGETS} one scope holds in \
         this emulator"
    )
}

/// The Region rule every target a request WRITES into a scope is held to, as the
/// modelled 400 such a request is refused with — or `None` when every target in
/// `targets` names `region`.
///
/// Network Flow Monitor generates metrics for the Region a scope lives in, so a
/// target a request would store or add has to name the Region of the SCOPE it is
/// written into — never the Region of the caller's own credential scope, which a
/// scope already stored says nothing about. Both write paths of a scope's
/// `targets` decide it here, each passing the Region of the record the write lands
/// in: `CreateScope` the Region its request is made in, because that is the Region
/// the record it mints lives in ([`Scope::region`]), and `UpdateScope` the Region
/// the addressed record carries. So one Region/account pair is admissible through
/// both of them or through neither, and every pair one scope holds names that
/// scope's Region whichever Region a caller edited it from.
///
/// The message is a constant for the condition: which entry of the list named
/// another Region is the caller's own input, and the rule is the same for every
/// one of them, so the position of the offending entry does not change the
/// wording.
pub fn cross_region_targets(
    targets: &[TargetResource],
    region: &str,
) -> Option<ValidationException> {
    targets
        .iter()
        .any(|target| target.region != region)
        .then(|| ValidationException {
            message: Some(refusal_message(
                "invalid input -> (invalid targets -> (The target region must match the \
                 service region -> (for the specified target resource)))",
            )),
        })
}

/// Which list-shaped member of a request names more entries than this service
/// holds, as the modelled 400 to refuse that request with — or `None` when every
/// `(member, length)` pair is within `ceiling`.
///
/// The ONE place this service decides that rule. Every list a record of this
/// service holds is bounded by a stored ceiling, and a request past it is always
/// refused the same way: take the request's `(member, length)` pairs in the order
/// the member list is written, find the FIRST one past the ceiling, and render
/// [`field_validation`] from that member's own name and the reason the family's
/// renderer words for that length ([`too_many_resources`] for a monitor's
/// resource lists, [`too_many_targets`] for a scope's `targets`). Both write
/// paths of each record call it with the lists they would store, so a ceiling can
/// never be sidestepped by creating the oversized record instead of growing one
/// into it, and which member is named, which length is measured and the order the
/// pairs are examined in change for every caller at once.
pub fn list_overflow(
    named: &[(&'static str, usize)],
    ceiling: usize,
    reason: fn(usize) -> String,
) -> Option<ValidationException> {
    named
        .iter()
        .find(|(_, length)| *length > ceiling)
        .map(|&(member, length)| field_validation(member, reason(length)))
}

/// Which member of an `UpdateMonitor` request this service will not accept on the
/// request's own terms, as the modelled 400 to refuse it with — or `None` when
/// every one of its four resource lists is within [`MAX_MONITOR_RESOURCES`].
///
/// This is the FIRST thing the handler checks, before it reads the monitor,
/// fingerprints the request or merges anything: no list a monitor may hold can
/// name more entries than a monitor holds, whether it adds them or removes them,
/// so every later step — the work the merge does, and the digest the remembered
/// `clientToken` keeps — is derived from a request this ceiling already bounds.
/// The refusal itself is rendered by [`list_overflow`], the one place this
/// service words a list past its ceiling.
pub fn request_overflow(input: &UpdateMonitorInput) -> Option<ValidationException> {
    list_overflow(
        &[
            (
                "localResourcesToAdd",
                input.local_resources_to_add.as_deref().unwrap_or_default().len(),
            ),
            (
                "localResourcesToRemove",
                input
                    .local_resources_to_remove
                    .as_deref()
                    .unwrap_or_default()
                    .len(),
            ),
            (
                "remoteResourcesToAdd",
                input
                    .remote_resources_to_add
                    .as_deref()
                    .unwrap_or_default()
                    .len(),
            ),
            (
                "remoteResourcesToRemove",
                input
                    .remote_resources_to_remove
                    .as_deref()
                    .unwrap_or_default()
                    .len(),
            ),
        ],
        MAX_MONITOR_RESOURCES,
        too_many_resources,
    )
}

/// Which member of a `CreateMonitor` request this service will not accept on the
/// request's own terms, as the modelled 400 to refuse it with — or `None` when
/// both resource lists the request names are within [`MAX_MONITOR_RESOURCES`].
///
/// The create counterpart of [`request_overflow`], measured on the lists the
/// REQUEST names rather than on the set they collapse to: the ceiling is the most
/// entries one request may name in any one of its resource lists as much as it is
/// the most one monitor holds, and neither `MonitorLocalResources` nor
/// `MonitorRemoteResources` carries a `@length` maximum, so nothing before a
/// handler bounds them. Like the update's, it is the FIRST thing the handler
/// checks, so every later step — the digest the remembered `clientToken` keeps,
/// and the set the create stores — is derived from a request this ceiling already
/// bounds. The STORED list is bounded with it: dropping the entries an earlier one
/// already names can only shorten a list ([`deduped_entries`]).
pub fn monitor_create_overflow(input: &CreateMonitorInput) -> Option<ValidationException> {
    list_overflow(
        &[
            ("localResources", input.local_resources.len()),
            (
                "remoteResources",
                input.remote_resources.as_deref().unwrap_or_default().len(),
            ),
        ],
        MAX_MONITOR_RESOURCES,
        too_many_resources,
    )
}

/// The scope counterpart of [`monitor_create_overflow`]: the `targets` a
/// `CreateScope` request names, held to [`MAX_SCOPE_TARGETS`] on the request's own
/// length before any work is derived from the list, exactly as `UpdateScope` holds
/// the two lists ITS request names. `TargetResourceList` carries `@length(1,
/// 1000)`, so the boundary validator lets ten times the ceiling reach the handler.
pub fn scope_create_overflow(input: &CreateScopeInput) -> Option<ValidationException> {
    list_overflow(
        &[("targets", input.targets.len())],
        MAX_SCOPE_TARGETS,
        too_many_targets,
    )
}

/// The list a create stores for the list a request carried: the same entries in
/// the same order, with any entry whose identity an earlier one already carries
/// dropped — [`merged_entries`] with nothing stored and nothing removed.
///
/// Every list this service edits as a set is a set from the moment the record is
/// minted, so a monitor holds the same resources, and a scope the same `targets`,
/// whether an entry was named twice by the create or added later by an update.
pub fn deduped_entries<T: SetEntry + Clone>(list: &[T]) -> Vec<T> {
    merged_entries(&[], &[], list)
}

/// What an `UpdateMonitor` request asks for, as ONE fixed-size value a later
/// replay can be compared against: the SHA-256 digest, hex encoded, of the
/// identities its four resource lists name, each list taken as the SET the update
/// applies ([`hash_list`]).
///
/// A digest rather than the serialized lists themselves, because this value is
/// retained in the store next to the `clientToken` that applied it
/// ([`Monitor::update_tokens`]): the digest is 64 characters whatever the request
/// carried, so what one remembered token costs the store does not depend on the
/// size of the request that minted it. Each piece going into the digest is
/// length-prefixed, so no identifier's own punctuation can make two different
/// requests fingerprint alike.
pub fn update_fingerprint(input: &UpdateMonitorInput) -> String {
    use ::sha2::Digest;

    let mut hasher = ::sha2::Sha256::new();
    hash_list(
        &mut hasher,
        input.local_resources_to_add.as_deref().unwrap_or_default(),
    );
    hash_list(
        &mut hasher,
        input
            .local_resources_to_remove
            .as_deref()
            .unwrap_or_default(),
    );
    hash_list(
        &mut hasher,
        input.remote_resources_to_add.as_deref().unwrap_or_default(),
    );
    hash_list(
        &mut hasher,
        input
            .remote_resources_to_remove
            .as_deref()
            .unwrap_or_default(),
    );
    ::hex::encode(hasher.finalize())
}

/// Feed one resource list into `hasher` as the SET an update applies: the
/// length-prefixed identities it names, each one once and in one fixed order
/// whatever order the request named them in.
///
/// An update edits every such list as a set keyed by an entry's identity
/// ([`Monitor::apply_update`], [`merged_entries`]), so the order of its entries
/// and an entry it names twice make no difference to the record the update leaves
/// behind. The digest a remembered `clientToken` is compared against describes
/// that same change, so it is taken over the identity SET too — otherwise a retry
/// of the very change the token applied would be read as a different one and
/// refused.
fn hash_list<T: MonitorResource>(hasher: &mut ::sha2::Sha256, list: &[T]) {
    use ::sha2::Digest;

    let identities: BTreeSet<(&str, &str)> = list.iter().map(identity_ref).collect();
    hasher.update(identities.len().to_le_bytes());
    for (resource_type, identifier) in identities {
        hash_field(hasher, resource_type);
        hash_field(hasher, identifier);
    }
}

/// Feed one string into `hasher`, length-prefixed, so no value's own punctuation
/// can make two different requests fingerprint alike. The one framing every digest
/// of this store is built from, whether it describes an update's change
/// ([`update_fingerprint`]) or the record a create would mint
/// ([`monitor_create_fingerprint`]).
fn hash_field(hasher: &mut ::sha2::Sha256, value: &str) {
    use ::sha2::Digest;

    hasher.update(value.len().to_le_bytes());
    hasher.update(value.as_bytes());
}

/// A resource list entry's identity: the two members that say WHICH resource it
/// is, owned so it can be compared against a list that is being rebuilt.
fn identity<T: MonitorResource>(entry: &T) -> (String, String) {
    let (resource_type, identifier) = identity_ref(entry);
    (resource_type.to_string(), identifier.to_string())
}

/// The same identity, borrowed: what the fingerprint path reads, so digesting a
/// list's identities allocates nothing.
fn identity_ref<T: MonitorResource>(entry: &T) -> (&str, &str) {
    (entry.resource_type(), entry.identifier())
}

/// Whether two lists name the same entries in the same order, compared by each
/// entry's identity ([`SetEntry`]) because the generated wire shapes derive no
/// `PartialEq`. One function for every such list, for the same reason
/// [`merged_entries`] is one.
fn same_entries<T: SetEntry>(stored: &[T], requested: &[T]) -> bool {
    stored.len() == requested.len()
        && stored
            .iter()
            .zip(requested)
            .all(|(left, right)| left.set_key() == right.set_key())
}

/// A target's identity: the Region, the target type and the account it names —
/// the three members that say WHICH Region-account pair a target is, so a scope's
/// `targets` is edited as a set keyed by them, the way a monitor's resource lists
/// are keyed by [`identity`].
fn target_identity(target: &TargetResource) -> (String, String, String) {
    (
        target.region.clone(),
        target.target_identifier.target_type.clone(),
        target_account_id(&target.target_identifier.target_id).to_string(),
    )
}

/// A scope's `targets` is a list this service edits as a set, so it is merged,
/// deduped and compared through the same three functions a monitor's resource
/// lists are — with the three members that identify a target as its key.
impl SetEntry for TargetResource {
    type Key = (String, String, String);

    fn set_key(&self) -> Self::Key {
        target_identity(self)
    }
}

/// The entries of `to_add` that `stored` ALREADY holds, in the order the request
/// named them, keyed by [`SetEntry`] the way [`merged_entries`] keys them.
///
/// Empty when every addition is new. An update that asks to add a Region/account
/// pair the scope already holds is asking for something already true, so
/// `UpdateScope` refuses the request with these pairs named rather than folding
/// them away.
pub fn entries_already_present<'a, T: SetEntry>(stored: &[T], to_add: &'a [T]) -> Vec<&'a T> {
    let present: BTreeSet<T::Key> = stored.iter().map(T::set_key).collect();
    to_add
        .iter()
        .filter(|entry| present.contains(&entry.set_key()))
        .collect()
}

/// What an `@idempotencyToken` record a create leaves behind is keyed by: the
/// Region the create request was made in, and the `clientToken` it carried.
///
/// A create of this service mints a REGIONAL resource — the Region its request was
/// made in is the Region segment of the ARN it answers with
/// ([`resource_arn`], [`request_region`]) and, for a scope, the Region whose
/// per-Region slot it claims ([`SCOPE_QUOTA`],
/// [`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::scopes_in_region`]) —
/// so the token names that resource again only for a request made in the SAME
/// Region. A request made in another Region carries a token nothing was minted
/// under there: it is not a replay, and answering it with the first Region's
/// resource would report a success in a Region that holds nothing.
pub type IdempotencyKey = (String, String);

/// The key the token `token` of a create made in `region` is remembered under
/// ([`IdempotencyKey`]) — the one key every idempotency map of this store is read
/// and written through, so a lookup can never forget the Region.
pub fn idempotency_key(region: &str, token: &str) -> IdempotencyKey {
    (region.to_string(), token.to_string())
}

/// Per-service state for com-amazonaws-networkflowmonitor-networkflowmonitor. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsNetworkflowmonitorNetworkflowmonitorState {
    /// Every scope, keyed by `scopeId` — a `BTreeMap`, so every list page is in a
    /// stable, resumable order.
    pub scopes: BTreeMap<String, Scope>,
    /// Every monitor, keyed by `monitorName`, for the same reason. The name is the
    /// key because the API addresses a monitor by it (`GET /monitors/{monitorName}`),
    /// which is also what makes a second create of one name a conflict.
    pub monitors: BTreeMap<String, Monitor>,
    /// Every performance monitor, keyed by `monitorName` — its own store, because a
    /// performance monitor is its own resource with its own collection (`GET
    /// /performance-monitors/{monitorName}`) and its own name space.
    pub performance_monitors: BTreeMap<String, PerformanceMonitor>,
    /// (Region, `clientToken`) -> the `scopeId` that token minted and the
    /// FINGERPRINT of the create that minted it ([`MintedCreate`]), so an
    /// `@idempotent` `CreateScope` replayed with the same token IN THE SAME REGION
    /// answers with the scope that token already minted there ([`IdempotencyKey`]),
    /// however the scope has been edited since.
    pub scope_idempotency: HashMap<IdempotencyKey, MintedCreate>,
    /// (Region, `clientToken`) -> the `monitorName` that token minted and its
    /// create's fingerprint, for the same reason. Kept separate from
    /// `scope_idempotency` because the two creates are different operations: one
    /// token reused across both must not make `CreateMonitor` answer with a scope.
    pub monitor_idempotency: HashMap<IdempotencyKey, MintedCreate>,
    /// The same for the `monitorName` of a PERFORMANCE monitor, for the same reason
    /// and kept separate for the same one: one token reused across the two creates
    /// must not make either answer with the other's resource.
    pub performance_monitor_idempotency: HashMap<IdempotencyKey, MintedCreate>,
    /// Every minted ARN -> the record it names, so an operation handed a
    /// `scopeArn` or a `resourceArn` resolves it without scanning the store. This
    /// is how `CreateMonitor` refuses a `scopeArn` that is not a stored scope.
    pub arn_index: HashMap<String, ResourceRef>,
    /// Every query of every family, keyed by `queryId` — a `BTreeMap`, so a walk over
    /// the store is in a stable order. One map holds all FOUR query families
    /// ([`QueryKind`]), the sealed handles of the performance-monitor plane included,
    /// because a `queryId` is unique across the store and each record names its own
    /// kind; splitting them would mean four lookups for one id.
    pub queries: BTreeMap<String, Query>,
    /// Source of the sequence number behind every minted `scopeId`. Monotonic, so
    /// no two scopes in one store ever share an id.
    pub next_sequence: u64,
    /// The secret this store's paginated listings authenticate every `nextToken` they
    /// issue under, and the only thing that can recognise one of them again: a token no
    /// page of this store handed out resumes no walk here ([`page_token`],
    /// [`decode_page_token`]).
    pub page_token_key: PageTokenKey,
    /// The secret this store seals every PERFORMANCE-MONITOR query handle it mints
    /// under ([`performance_query_handle`]). Its own secret rather than the listings'
    /// ([`Self::page_token_key`]), so the two kinds of opaque value this store hands
    /// out are sealed independently and neither can be turned into the other.
    pub query_handle_key: PageTokenKey,
}

impl ComAmazonawsNetworkflowmonitorNetworkflowmonitorState {
    /// Materialize every status change the clock has made due, as of `now`.
    pub fn settle(&mut self, now: SystemTime) {
        for scope in self.scopes.values_mut() {
            scope.settle(now);
        }
        for monitor in self.monitors.values_mut() {
            monitor.settle(now);
        }
        // A performance monitor is served `ACTIVE` by its own create, so the clock owes
        // one nothing and there is no status here to materialize.
        for query in self.queries.values_mut() {
            query.settle(now);
        }
    }

    /// How many scopes this account holds in `region` — what [`SCOPE_QUOTA`] is
    /// counted against, so a create claims a slot in the Region its request was
    /// made in and leaves every other Region's slot alone.
    pub fn scopes_in_region(&self, region: &str) -> usize {
        self.scopes
            .values()
            .filter(|scope| scope.region == region)
            .count()
    }

    /// What the `clientToken` `token` of a `CreateScope` made in `region` means for
    /// this store, given the `fingerprint` of the request carrying it
    /// ([`create_replay`]): the scope that token minted and whether THIS request is
    /// the one it minted it for, or `None` when this Region has no record of the
    /// token — which is what a create made in another Region carries, and what a
    /// token whose scope has since been deleted leaves behind, so such a create goes
    /// on to mint the scope it asked for.
    pub fn scope_create_replay(
        &self,
        region: &str,
        token: &str,
        fingerprint: &str,
    ) -> Option<CreateReplay<'_, Scope>> {
        create_replay(
            &self.scope_idempotency,
            &self.scopes,
            region,
            token,
            fingerprint,
        )
    }

    /// The monitor counterpart of [`Self::scope_create_replay`].
    pub fn monitor_create_replay(
        &self,
        region: &str,
        token: &str,
        fingerprint: &str,
    ) -> Option<CreateReplay<'_, Monitor>> {
        create_replay(
            &self.monitor_idempotency,
            &self.monitors,
            region,
            token,
            fingerprint,
        )
    }

    /// The performance-monitor counterpart of [`Self::scope_create_replay`].
    pub fn performance_monitor_create_replay(
        &self,
        region: &str,
        token: &str,
        fingerprint: &str,
    ) -> Option<CreateReplay<'_, PerformanceMonitor>> {
        create_replay(
            &self.performance_monitor_idempotency,
            &self.performance_monitors,
            region,
            token,
            fingerprint,
        )
    }

    /// The next sequence number: unique within this store for the life of the
    /// process.
    pub fn next_sequence(&mut self) -> u64 {
        self.next_sequence += 1;
        self.next_sequence
    }

    /// The scope an ARN names, or `None` when the ARN names nothing in this store
    /// (or names a monitor rather than a scope).
    pub fn scope_by_arn(&self, arn: &str) -> Option<&Scope> {
        match self.arn_index.get(arn) {
            Some(ResourceRef::Scope(scope_id)) => self.scopes.get(scope_id),
            _ => None,
        }
    }

    /// The monitor an ARN names, or `None` when the ARN names nothing in this store
    /// (or names a resource of this service that is not a monitor).
    pub fn monitor_by_arn(&self, arn: &str) -> Option<&Monitor> {
        match self.arn_index.get(arn) {
            Some(ResourceRef::Monitor(monitor_name)) => self.monitors.get(monitor_name),
            _ => None,
        }
    }

    /// The MONITORING state of whichever monitor an ARN names: the status that monitor
    /// reports and the instant it reached `ACTIVE`.
    ///
    /// A `MonitorArn` of this service names a monitor OR a performance monitor — both
    /// families mint one, both report it as their `monitorArn`, and the member every
    /// ARN-addressed operation takes is the one `MonitorArn` shape
    /// (`smithy_query(query="shape",shape="MonitorArn")`) — so an operation that
    /// resolves a monitor by ARN resolves it here rather than through one family's own
    /// store. `None` when the ARN names nothing this store holds, or names a resource
    /// of this service that is no monitor at all (a scope).
    pub fn monitored_state_by_arn(&self, arn: &str) -> Option<(MonitorStatus, SystemTime)> {
        match self.arn_index.get(arn)? {
            ResourceRef::Monitor(name) => self
                .monitors
                .get(name)
                .map(|monitor| (monitor.monitor_status, monitor.active_at)),
            ResourceRef::PerformanceMonitor(name) => self
                .performance_monitors
                .get(name)
                .map(|monitor| (monitor.monitor_status, monitor.active_at)),
            ResourceRef::Scope(_) => None,
        }
    }

    /// Whether any record this store holds was created under the scope `scope_arn`
    /// names.
    ///
    /// EVERY stored `scopeArn` is a live reference to that scope, whichever record
    /// holds it: a monitor names one as a `@required` member
    /// (`CreateMonitor.scopeArn`) and a performance monitor as an optional one
    /// (`CreatePerformanceMonitor.scopeArn`), and both creates refuse an ARN this
    /// store cannot resolve. This is what a destructive operation on the scope
    /// consults before it removes anything, so a scope anything still depends on is
    /// not taken out from under it ([`scope_in_use`]); a performance monitor that
    /// named no scope holds no reference and constrains no delete.
    pub fn scope_is_referenced(&self, scope_arn: &str) -> bool {
        self.monitors
            .values()
            .any(|monitor| monitor.scope_arn == scope_arn)
            || self
                .performance_monitors
                .values()
                .any(|monitor| monitor.scope_arn.as_deref() == Some(scope_arn))
    }

    /// The tags of the resource an ARN names, or `None` when the ARN names nothing
    /// in this store.
    ///
    /// The tagging operations address EVERY taggable resource of this service
    /// through one `resourceArn` member, so they resolve it here rather than each
    /// naming the stores: whatever [`arn_index`](Self::arn_index) holds is
    /// taggable, and a resource type added later is reachable without touching
    /// them.
    pub fn tags_by_arn(&self, arn: &str) -> Option<&BTreeMap<String, String>> {
        match self.arn_index.get(arn)? {
            ResourceRef::Scope(scope_id) => self.scopes.get(scope_id).map(|scope| &scope.tags),
            ResourceRef::Monitor(name) => self.monitors.get(name).map(|monitor| &monitor.tags),
            ResourceRef::PerformanceMonitor(name) => self
                .performance_monitors
                .get(name)
                .map(|monitor| &monitor.tags),
        }
    }

    /// The same lookup for a WRITER, handing back the record's tags together with
    /// the timestamp a change to them moves ([`TaggedResource`]) rather than the
    /// map alone: the tags live ON the record, so whoever writes them writes the
    /// record. The reference is cloned out of the index first, so the borrow of the
    /// index ends before the record is reached.
    pub fn tagged_resource_mut(&mut self, arn: &str) -> Option<TaggedResource<'_>> {
        match self.arn_index.get(arn)?.clone() {
            ResourceRef::Scope(scope_id) => {
                self.scopes.get_mut(&scope_id).map(|scope| TaggedResource {
                    tags: &mut scope.tags,
                    modified_at: None,
                })
            }
            ResourceRef::Monitor(name) => {
                self.monitors.get_mut(&name).map(|monitor| TaggedResource {
                    tags: &mut monitor.tags,
                    modified_at: Some(&mut monitor.modified_at),
                })
            }
            ResourceRef::PerformanceMonitor(name) => {
                self.performance_monitors
                    .get_mut(&name)
                    .map(|monitor| TaggedResource {
                        tags: &mut monitor.tags,
                        modified_at: Some(&mut monitor.modified_at),
                    })
            }
        }
    }

    /// Whether this store holds the resource a `kind` query hangs off under `owner`.
    ///
    /// The ONE place this service resolves a query's owner. WHICH store a family's
    /// `owner` lives in is a property of the family, not of an operation — a monitor
    /// name for the monitor top-contributors family, a `scopeId` for the two
    /// workload-insights families ([`QueryKind::SCOPE_OWNED`], the same constant the
    /// delete path decides it from), a performance monitor's name for the
    /// performance-monitor family — so it is stated here once, beside the kind whose
    /// property it is, and the operations of the query interface that resolve an owner
    /// all decide it from this one mapping rather than each naming a store of its own.
    pub fn query_owner_held(&self, kind: QueryKind, owner: &str) -> bool {
        match kind {
            QueryKind::MonitorTopContributors => self.monitors.contains_key(owner),
            QueryKind::WorkloadInsightsTopContributors
            | QueryKind::WorkloadInsightsTopContributorsData => self.scopes.contains_key(owner),
            QueryKind::PerformanceMonitor => self.performance_monitors.contains_key(owner),
        }
    }

    /// The modelled 400 a TOP-CONTRIBUTORS query operation refuses an `owner` this
    /// store does not hold with, or `None` when it holds it.
    ///
    /// This is the WHOLE of the decision those operations make about the resource a
    /// query hangs off: the store the `kind` family's owner lives in
    /// ([`Self::query_owner_held`]) and the sentence an owner of that kind reads
    /// ([`query_owner_missing`], worded from [`QueryKind::owner_resource`]), paired
    /// once here rather than once per handler — a handler only lifts the refusal into
    /// its own `ValidationException` variant, so changing which store a family resolves
    /// against, or how an unheld owner is worded, reaches every one of them at once.
    /// The operations that resolve NO owner never call it, which is how they go on
    /// serving the call whatever identifier it carries ([`query_owner_missing`]'s own
    /// census names them).
    pub fn query_owner_refusal(&self, kind: QueryKind, owner: &str) -> Option<ValidationException> {
        (!self.query_owner_held(kind, owner))
            .then(|| query_owner_missing(kind.owner_resource()))
    }

    /// The PERFORMANCE-MONITOR plane's counterpart: the modelled 404 its query
    /// operations report a `monitor_name` this store holds no performance monitor
    /// under with, or `None` when it holds one.
    ///
    /// That plane DOES model `ResourceNotFoundException`, so its refusal is the absence
    /// of the monitor in this family's own wording ([`performance_monitor_not_found`])
    /// rather than the top-contributors sentence — the same pairing of store and
    /// renderer as [`Self::query_owner_refusal`], made once for the plane whose
    /// renderer it is, with each handler only lifting it into its own
    /// `ResourceNotFoundException` variant.
    pub fn performance_owner_refusal(
        &self,
        region: &str,
        monitor_name: &str,
    ) -> Option<ResourceNotFoundException> {
        (!self.query_owner_held(QueryKind::PerformanceMonitor, monitor_name))
            .then(|| performance_monitor_not_found(region, monitor_name))
    }

    /// The query `query_id` names in the `kind` lifecycle of `owner`, or `None` when
    /// no such query is in the store.
    ///
    /// All three parts have to match: a `queryId` is only reachable through the
    /// operation family that minted it and under the monitor or scope it was started
    /// for, so one query's id is never an id of another's lifecycle.
    pub fn query(&self, kind: QueryKind, owner: &str, query_id: &str) -> Option<&Query> {
        self.queries
            .get(query_id)
            .filter(|query| query.kind == kind && query.owner == owner)
    }

    /// The same lookup for a writer.
    pub fn query_mut(
        &mut self,
        kind: QueryKind,
        owner: &str,
        query_id: &str,
    ) -> Option<&mut Query> {
        self.queries
            .get_mut(query_id)
            .filter(|query| query.kind == kind && query.owner == owner)
    }

    /// The `status` a TOP-CONTRIBUTORS `GetQueryStatus*` reports for `query_id`.
    ///
    /// The three top-contributors families model no `ResourceNotFoundException` and
    /// their output's `status` is `@required`, so a `queryId` one of these reads
    /// cannot resolve leaves it no absence to report and no member it may leave
    /// unset. What AWS answers there is the terminal `SUCCEEDED` — recorded for a
    /// `queryId` no start minted, under a monitor that was never created at that —
    /// which is also what an id naming no work says: nothing is running under it, so
    /// a client polling for a terminal status reaches one instead of spinning. A
    /// query the store DOES hold reports the status it actually reached.
    ///
    /// The `owner` is a second part of the key here, not a resolution step: the two
    /// SCOPE-owned status readers refuse an owner their store does not hold before
    /// they reach this ([`query_owner_missing`]), while
    /// `GetQueryStatusMonitorTopContributors` reads straight through it, so a
    /// monitor that was never created reports `SUCCEEDED` too.
    ///
    /// The performance-monitor family models an absence and reports it
    /// ([`query_not_found`]), so it does not read its status through here.
    pub fn reported_query_status(
        &self,
        kind: QueryKind,
        owner: &str,
        query_id: &str,
    ) -> QueryStatus {
        self.query(kind, owner, query_id)
            .map_or(QueryStatus::Succeeded, |query| query.status)
    }

    /// What a TOP-CONTRIBUTORS `StopQuery*` does: cancel the query `query_id` names
    /// while it is still moving ([`Query::stop`]), and nothing at all when the store
    /// holds no such query under `owner`.
    ///
    /// These stops have an EMPTY output shape and model no
    /// `ResourceNotFoundException`, so they have neither an absence to report nor
    /// anything of their own to answer with: a stop whose identifiers resolve to no
    /// query — a retry of one that already landed, a cleanup path stopping an id it
    /// never started, a teardown after the monitor or scope is gone — asks for a
    /// state the service is already in, and succeeds. The performance-monitor stop
    /// models an absence and reports it instead, so it does not stop through here.
    pub fn stop_query(&mut self, kind: QueryKind, owner: &str, query_id: &str) {
        if let Some(query) = self.query_mut(kind, owner, query_id) {
            query.stop();
        }
    }

    /// Mint a query for a `StartQuery*` request and store it, answering the
    /// `queryId` the caller polls it with.
    ///
    /// `started_at` is the instant the call ran, which is what the two due instants
    /// are measured from, so the lifecycle a later reader materializes is the one
    /// this call started rather than one measured from whenever that reader ran.
    ///
    /// The KIND of value the `queryId` is, is the one its own plane hands out: an
    /// internally-generated identifier on the three top-contributors planes
    /// ([`query_id`]), whose own operations examine a `queryId` for that form, and the
    /// opaque encoded handle of the started query on the performance-monitor plane
    /// ([`performance_query_handle`]). Whichever it is, it is the key this store holds
    /// the record under, so every reader resolves it the same way.
    #[allow(clippy::too_many_arguments)]
    pub fn start_query(
        &mut self,
        kind: QueryKind,
        owner: &str,
        terms: QueryTerms,
        start_time: ::aws_smithy_types::DateTime,
        end_time: ::aws_smithy_types::DateTime,
        limit: Option<i32>,
        started_at: SystemTime,
    ) -> String {
        let sequence = self.next_sequence();
        let mut query = Query {
            query_id: String::new(),
            kind,
            owner: owner.to_string(),
            terms,
            start_time,
            end_time,
            limit,
            status: QueryStatus::Queued,
            running_at: started_at + QUERY_RUNNING_DELAY,
            succeeded_at: started_at + QUERY_COMPLETION_DELAY,
        };
        let id = match kind {
            QueryKind::PerformanceMonitor => {
                performance_query_handle(&self.query_handle_key, &query, sequence)
            }
            QueryKind::MonitorTopContributors
            | QueryKind::WorkloadInsightsTopContributors
            | QueryKind::WorkloadInsightsTopContributorsData => query_id(sequence),
        };
        query.query_id = id.clone();
        self.queries.insert(id.clone(), query);
        id
    }

    /// Forget every query started under `owner` in the `kind` lifecycle.
    ///
    /// A query is only reachable under the resource it was started for, so the
    /// queries of a resource that is being deleted are reachable by nobody
    /// afterwards: dropping them with the resource is what keeps the store bounded
    /// by what is still live, the way a deleted resource's ARN and idempotency
    /// records go with it. The readers of those queries then answer as they do for
    /// any id the store holds nothing under: the terminal `SUCCEEDED` from a
    /// top-contributors status read ([`Self::reported_query_status`]), the modelled
    /// absence from a `GetQueryResults*`.
    pub fn drop_queries(&mut self, kind: QueryKind, owner: &str) {
        self.queries
            .retain(|_, query| !(query.kind == kind && query.owner == owner));
    }

    /// The same for a SCOPE, which owns more than one of this service's query
    /// families ([`QueryKind::SCOPE_OWNED`]): a scope that is being deleted takes
    /// every query started under its `scopeId` with it, whichever
    /// workload-insights collection it was started in.
    pub fn drop_scope_queries(&mut self, scope_id: &str) {
        for kind in QueryKind::SCOPE_OWNED {
            self.drop_queries(kind, scope_id);
        }
    }
}

/// A `scopeId` for sequence number `sequence`.
///
/// `ScopeId` carries no pattern, and the real service's ids are UUIDs ("an
/// internally-generated identifier"), so this is UUID-shaped — 8-4-4-4-12
/// lowercase hex with RFC 4122's version (4) and variant (8) nibbles — with the
/// store's own monotonic sequence in the node field. That keeps every id unique
/// and makes id order creation order, so a list page resumes deterministically.
pub fn scope_id(sequence: u64) -> String {
    format!("00000000-0000-4000-8000-{sequence:012x}")
}

/// Whether `value` has the FORM of a UUID: 8-4-4-4-12 groups of hex digits.
///
/// That is the shape EVERY "internally-generated identifier" of this service takes —
/// the `scopeId` [`scope_id`] mints and the `queryId` [`query_id`] mints — so one
/// predicate decides the form of both and no id this store holds is ever refused by
/// it. Hex is accepted in either case, so a client that upper-cases an identifier it
/// was handed is not told its request is malformed.
pub fn is_uuid_shaped(value: &str) -> bool {
    let mut groups = value.split('-');
    let well_formed = [8usize, 4, 4, 4, 12].iter().all(|len| {
        groups.next().is_some_and(|group| {
            group.len() == *len && group.chars().all(|c| c.is_ascii_hexdigit())
        })
    });
    well_formed && groups.next().is_none()
}

/// Whether `value` has the FORM of a `scopeId`: the UUID shape the real service's
/// "internally-generated identifier"s take ([`is_uuid_shaped`]) and the one
/// [`scope_id`] mints.
///
/// `ScopeId` carries no `@pattern`, so nothing before a handler runs checks the form —
/// but the form is still part of the request's SHAPE: a value that cannot be an
/// identifier this service generates names no scope under any state of the store, and
/// is refused as a bad request ([`invalid_scope_id`]) rather than looked up.
pub fn is_scope_id(value: &str) -> bool {
    is_uuid_shaped(value)
}

/// A `queryId` for sequence number `sequence` on the TOP-CONTRIBUTORS query planes.
///
/// `queryId` is a plain `String` in the model with no pattern, and the identifier
/// those three planes address a query by is an "internally-generated identifier":
/// their own stops refuse any value that is not a UUID
/// ([`is_query_id`], [`invalid_query_id`]), so what they mint is UUID-shaped for the
/// same reason [`scope_id`] is — with RFC 4122's version (4) nibble and a DIFFERENT
/// variant nibble (9 rather than 8), so a minted query id is never equal to a minted
/// scope id even though both draw on the one store sequence.
///
/// The PERFORMANCE-MONITOR plane hands out a handle rather than an identifier
/// ([`performance_query_handle`]), so it does not mint through here.
pub fn query_id(sequence: u64) -> String {
    format!("00000000-0000-4000-9000-{sequence:012x}")
}

/// Whether `value` has the FORM of a top-contributors `queryId`: the same UUID shape
/// ([`is_uuid_shaped`]) every identifier this service generates takes, and the one
/// [`query_id`] mints.
///
/// `queryId` is a plain `String` in the model, so nothing before a handler runs
/// narrows it; the form is still part of the request's SHAPE, and an operation with
/// NOTHING ELSE to answer about an id refuses it on that form alone
/// ([`invalid_query_id`]). Those are the operations whose output shape is EMPTY and
/// whose model declares no absence — three of them, the top-contributors stops
/// `StopQueryMonitorTopContributors`, `StopQueryWorkloadInsightsTopContributors` and
/// `StopQueryWorkloadInsightsTopContributorsData` — and they are the ONLY call sites of
/// this predicate: this census names them so that a fourth is not added to it.
///
/// Every other operation taking a `queryId` has something of its own to answer with and
/// so decides on what the id RESOLVES to, never on its form. The three
/// `GetQueryStatus*TopContributors` carry a `@required` `status` and no modelled
/// absence, so whatever they cannot resolve reports the terminal status of work nobody
/// is running
/// ([`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::reported_query_status`]);
/// the three `GetQueryResults*TopContributors` and the whole performance-monitor plane
/// declare `ResourceNotFoundException` and report that absence ([`query_not_found`]),
/// the performance-monitor plane's handles not being identifiers at all. Asking this of
/// any of them would refuse a call AWS serves or re-word an absence it reports.
pub fn is_query_id(value: &str) -> bool {
    is_uuid_shaped(value)
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsNetworkflowmonitorNetworkflowmonitorState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsNetworkflowmonitorNetworkflowmonitorState>)
}

/// The Region an ARN this request mints belongs in: the one the request's SigV4
/// credential scope names, else [`DEFAULT_REGION`].
///
/// A scope region that could not be an ARN region segment is not used, so a
/// crafted `Authorization` header can never produce a stored ARN a client cannot
/// parse.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .filter(|region| {
            !region.is_empty()
                && region.len() <= 63
                && region
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The ARN of one of this service's resources, through the one ARN builder the
/// framework vends (so the account segment is the canonical emulator account).
pub fn resource_arn(region: &str, resource_type: &str, id: &str) -> String {
    ::engine::emulator_arn(ARN_SERVICE, region, &format!("{resource_type}/{id}"))
}

/// What a refusal of this service states around its sentence: NOTHING.
///
/// `sentence` as a client is answered it: this service's own wording for the condition, and
/// nothing after it. Every CLIENT-ERROR refusal of this service is worded through here, so one
/// condition reads one sentence whichever operation refused and whichever class it refused
/// under, and the id of the request travels in the header this protocol names a request in
/// ([`crate::service::sdk_envelope`]).
///
/// What the WIRE body carries is the sentence alone. The parenthetical a Java client prints
/// after it — the service it called, the status of the answer, the id the answer named its
/// request by and how many attempts the call took — is that CLIENT's rendering of its own
/// exception, assembled from the response's status line and its request-id header, so a
/// service that serialized it into `message` would have the client print it twice and would
/// make one condition's body differ per call.
pub fn refusal_message(sentence: impl Into<String>) -> String {
    sentence.into()
}

/// The modelled 500 for a request that could not reach this service's store.
pub fn state_unavailable() -> InternalServerException {
    InternalServerException {
        message: Some("the Network Flow Monitor state store is unavailable".to_string()),
    }
}

// The modelled 404 for an id that names nothing in the store and names no resource this
// service mints an ARN for.
//
// The ARN-qualified forms below are for the resources this service DOES mint an ARN for — a
// monitor (`monitor_not_found`) and a scope (`scope_not_found`) — and a `queryId` has its own
// renderer (`query_not_found`).
//
// The ARN-ADDRESSED TAGGING surface has none of its own: it is asked for no resource class of
// this service, so an ARN it resolves to nothing is refused under the class, status and fixed
// sentence of the layer that serves it (`service_common::tagging_refusal`, reached through
// `crate::scaffolded::Scaffolded::tagging`) rather than through any renderer here.

/// The modelled 404 for a `monitorName` this store holds no monitor under.
///
/// The message is BUILT FROM THE REQUEST and identifies the missing monitor by the
/// ARN it would carry — [`resource_arn`] over the request's Region, the same
/// builder `CreateMonitor` mints `monitorArn` with — so the partition, Region,
/// account and resource type of what is missing are all readable from the refusal
/// alone, and a caller holding a batch of names learns WHICH resource was absent.
///
/// The fixed words around the ARN are this service's own wording for a missing
/// MONITOR. A missing scope is worded differently ([`scope_not_found`]), and so is a
/// missing PERFORMANCE monitor ([`performance_monitor_not_found`]), which is why
/// each is its own renderer rather than one template parameterized by a resource
/// type.
///
/// The answer closes at that sentence, like every other refusal of this service
/// ([`refusal_message`]).
///
/// This is the wording of the operations that READ or REMOVE a monitor they resolve by
/// name. An UPDATE words the same absence in its own fixed sentence
/// ([`updated_monitor_not_found`]).
pub fn monitor_not_found(region: &str, monitor_name: &str) -> ResourceNotFoundException {
    monitor_absent(&resource_arn(region, MONITOR_RESOURCE, monitor_name))
}

/// The modelled 404 an UPDATE of a monitor reports a `monitorName` this store holds no
/// monitor under with: a sentence of WHOLLY FIXED text, naming no identifier at all.
///
/// The update plane words this absence its own way: where the reader and the delete name
/// the monitor by the ARN it would carry ([`monitor_not_found`]), the update states only
/// that the monitor is not there — it carries no ARN, no name and no Region, so nothing of
/// the request or of this store is interpolated into it and two updates of two absent
/// monitors read alike.
pub fn updated_monitor_not_found() -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(refusal_message("monitor doesn't exist")),
    }
}

/// The SAME condition for an operation that addresses the monitor by ARN rather than by
/// name: the ARN the answer names the monitor by is the ARN the REQUEST addressed it by.
///
/// Such an operation resolves the monitor by that very ARN
/// ([`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::monitor_by_arn`]), so the
/// condition it reports is that no monitor of this store carries THAT ARN, and an ARN of
/// the form this service mints is byte for byte the [`resource_arn`] the name-addressed
/// sites report ([`monitor_not_found`]). Minting one from an identifier that resolves to
/// nothing would instead state the absence of a monitor the request never named — and,
/// for an identifier carrying the name of a monitor this store DOES hold, would name an
/// ARN that resolves.
///
/// One sentence serves both ([`monitor_absent`]), so the condition reads one way whichever
/// of those operations reported it and however the request named the monitor.
pub fn monitor_arn_not_found(monitor_arn: &str) -> ResourceNotFoundException {
    monitor_absent(monitor_arn)
}

/// The one sentence a monitor addressed by ARN, or by a name an ARN is minted from, is
/// reported missing with, over the ARN that names it.
fn monitor_absent(monitor_arn: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(refusal_message(format!(
            "Monitor [{monitor_arn}] doesn't exist"
        ))),
    }
}

/// The modelled 404 for a `scopeId` this store holds no scope under: the scope
/// counterpart of [`monitor_not_found`], ARN-qualified in the same way and from the
/// same builder, in this service's own wording for a missing SCOPE.
pub fn scope_not_found(region: &str, scope_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(refusal_message(format!(
            "There's no scope with ARN: [{}]",
            resource_arn(region, SCOPE_RESOURCE, scope_id)
        ))),
    }
}

/// How this service names a `queryId` that names no query it holds: a fixed prefix
/// and the request's own id in braces.
///
/// A query carries no ARN of its own — it is an identifier inside a monitor's or a
/// scope's own lifecycle — so the refusal identifies it by the id the REQUEST
/// carried, the way the renderers above identify a monitor or a scope by the ARN
/// built from the request. One sentence serves every operation that reports an id
/// naming no query at all — the `GetQueryResults*` readers and the
/// performance-monitor query operations, whose models declare
/// `ResourceNotFoundException` for it.
fn no_such_query(query_id: &str) -> String {
    format!("There's no query with id {{{query_id}}}")
}

/// The modelled 404 for a `queryId` the store holds no query under, on the
/// `GetQueryResults*` readers — the operations whose model declares
/// `ResourceNotFoundException`.
pub fn query_not_found(query_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(refusal_message(no_such_query(query_id))),
    }
}

/// The modelled 400 for an update that names one item BOTH in an add list and in
/// the matching remove list.
///
/// The text is a constant for the condition, echoing nothing of the request: the
/// request carried no bad value — every entry of it is admissible on its own — it
/// said two contradictory things about one item, which is the whole of what the
/// caller has to be told. Every update of this service refuses the contradiction
/// with it, so the pair of lists it was found in does not change the wording.
pub fn add_remove_overlap() -> ValidationException {
    ValidationException {
        message: Some(refusal_message(
            "invalid input -> (detected overlap between add/remove resources)",
        )),
    }
}

/// The modelled 409 for a MONITOR create of a name the store already holds.
///
/// The text is a constant for the condition, carrying no value from the request:
/// the caller already named the resource, and the condition is the same whichever
/// one it was. The PERFORMANCE MONITOR family words the same condition in its own
/// sentence, which DOES name the colliding name
/// ([`performance_monitor_name_taken`]), so the two are separate renderers rather
/// than one template over a resource type.
pub fn already_exists(resource_type: &str) -> ConflictException {
    ConflictException {
        message: Some(refusal_message(format!(
            "Cannot create a {resource_type} which already exists"
        ))),
    }
}

/// The modelled 409 for an `@idempotencyToken` replayed with parameters that do
/// not match the resource it already minted.
pub fn idempotency_conflict(resource_type: &str, id: &str) -> ConflictException {
    ConflictException {
        message: Some(refusal_message(format!(
            "the clientToken of this request already created {resource_type} {id}, \
             with different parameters"
        ))),
    }
}

/// The modelled 402 for a create that would pass a quota, in the fixed wording the
/// real service answers an exceeded quota with.
///
/// The variable parts are the limit that was reached, the resource type it is a
/// limit on and the account the limit applies to — the caller's, which is the one
/// account this emulator holds resources for ([`owner_account_id`]) — so a client
/// that parses or logs the refusal reads the limit, what it limits and whose it is.
/// Every quota refusal of this service renders through here, whichever resource's
/// limit was reached.
pub fn quota_exceeded(resource_type: &str, limit: usize) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: Some(refusal_message(format!(
            "Maximum limit of [{limit}] for resource [{resource_type}] exceeded for account [{}].",
            owner_account_id()
        ))),
    }
}

/// The modelled 400 for a member this service refuses, naming the member and the
/// rule it broke — the text is built from the request, so a caller can fix the
/// request from it alone.
pub fn field_validation(member: &str, message: impl Into<String>) -> ValidationException {
    ValidationException {
        message: Some(refusal_message(format!("{member}: {}", message.into()))),
    }
}

/// The fixed sentence this service refuses a MEMBER whose form it cannot accept
/// with: the member's own name, spelled as the model spells the shape it targets,
/// followed by the fixed words. One template words every such refusal
/// ([`invalid_next_token`], [`invalid_query_scope_id`]), so a client reading one
/// learns which input it has to correct and nothing of the value it supplied is
/// echoed back.
fn member_not_valid(member: &str) -> String {
    format!("{member} provided isn't valid.")
}

/// The modelled 400 for a `nextToken` this service did not issue.
///
/// Worded from the member alone rather than from the rejected token: every paginated
/// list in this service refuses an unissued cursor with the same text, so a
/// paginating client can recognise "restart the scan" without parsing anything out of
/// the message.
pub fn invalid_next_token() -> ValidationException {
    ValidationException {
        message: Some(refusal_message(member_not_valid("NextToken"))),
    }
}

/// The wording the SCOPE RESOURCE operations refuse a `scopeId` that is not of the
/// generated form with.
///
/// The status (400) and the code (`ValidationException`) are the contract; the text is
/// the fixed sentence the real service answers this condition with on the operations
/// that address the scope itself, recorded rather than built from the request, which is
/// why it is a constant and echoes nothing of the `scopeId` that failed. The QUERY
/// interface, which takes the same identifier as an input member of a query call, words
/// it after that member instead ([`invalid_query_scope_id`]).
pub const INVALID_SCOPE_ID: &str = "The provided Scope ARN is not valid";

/// The modelled 400 for a `scopeId` whose FORM is not one this service generates
/// ([`is_scope_id`]), on the operations that address the scope as a resource.
///
/// Raised BEFORE the store is consulted: a malformed identifier is a fault in the
/// request itself (the client's own bug, never retryable), and reporting it as the
/// absence of a resource (404) would tell a reconciling client to retry or recreate.
///
/// The answer is that sentence and nothing after it ([`refusal_message`]). The QUERY
/// interface's own refusal of the same identifier names the member instead
/// ([`invalid_query_scope_id`]).
pub fn invalid_scope_id() -> ValidationException {
    ValidationException {
        message: Some(refusal_message(INVALID_SCOPE_ID)),
    }
}

/// The same condition on the QUERY interface, whose `scopeId` is an input member of a
/// query call rather than the resource the call addresses.
///
/// What the caller has to correct is that member, so the refusal names it — the one
/// template this service words an unacceptable member with ([`member_not_valid`]) —
/// rather than describing the input as an ARN the caller never supplied. Raised before
/// the store is consulted, for the same reason as [`invalid_scope_id`].
pub fn invalid_query_scope_id() -> ValidationException {
    ValidationException {
        message: Some(refusal_message(member_not_valid("ScopeId"))),
    }
}

/// The modelled 400 for a `queryId` that is not of the UUID form this service's
/// internally-generated identifiers take ([`is_query_id`]).
///
/// A value that cannot be an id this service minted names no query under any state of
/// the store, so nothing is resolved before it is refused — which is what makes it the
/// only check an operation with an EMPTY output shape and no modelled absence has left
/// to make: such an operation serves every well-formed id, whatever it resolves to
/// ([`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::stop_query`]), and refuses
/// only a value that is not an identifier at all.
///
/// The variable part is the rejected value, carried from the request in the braces this
/// service names a query id in ([`no_such_query`] words a missing one the same way), so
/// a caller reads back exactly the id it has to correct.
pub fn invalid_query_id(query_id: &str) -> ValidationException {
    ValidationException {
        message: Some(refusal_message(format!(
            "String [{{{query_id}}}] is not a valid UUID"
        ))),
    }
}

/// The wording a delete of a scope some monitor still names is refused with.
///
/// The sentence is wholly fixed — it has no variable parts: the caller already named
/// the scope it addressed, and what it has to be told is that the scope still has
/// monitors associated with it, which is the same whichever scope, whichever kind of
/// monitor and however many of them.
pub const SCOPE_IN_USE: &str = "Scope can't be deleted as there's monitors associated with it";

/// The modelled 400 for a destructive request on a scope that something still
/// references ([`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::scope_is_referenced`]).
///
/// A monitor holds a `@required` `scopeArn` and a performance monitor may hold one,
/// so removing the scope while such a record names it would leave it pointing at an
/// ARN this store no longer resolves. The request is therefore refused BEFORE
/// anything is written, in the real service's own wording for the condition, and the
/// caller deletes the referencing monitors first.
pub fn scope_in_use() -> ValidationException {
    ValidationException {
        message: Some(refusal_message(SCOPE_IN_USE)),
    }
}

/// The modelled 403 for a CREATE that names, in a member of its body, a scope this
/// store does not hold.
///
/// A create cannot report such a reference as the absence of the resource it is
/// minting, and a scope it cannot resolve it also cannot authorize — a scope carries
/// its own ARN, and so its own resource-level permission — so the refusal is the
/// modelled `AccessDeniedException` (403), in the wording the real service answers
/// this condition with. An owner the QUERY interface resolves out of the request's
/// own URI is a different condition and reads differently
/// ([`query_owner_missing`]).
///
/// The answer is that sentence and nothing after it ([`refusal_message`]).
pub fn reference_denied(resource_type: &str) -> AccessDeniedException {
    AccessDeniedException {
        message: Some(refusal_message(format!(
            "{resource_type} supplied doesn't exist"
        ))),
    }
}

/// The modelled 400 for a query-interface call whose OWNER — the monitor or the
/// scope the query hangs off — this store does not hold.
///
/// Eight of the twelve operations of the top-contributors families resolve that
/// owner, and each of them does it first, before any `queryId` is looked at: the
/// three `StartQuery*`, the three `GetQueryResults*` and the two SCOPE-owned
/// `GetQueryStatus*` (`...WorkloadInsightsTopContributors` and
/// `...WorkloadInsightsTopContributorsData`). For those, an identifier that resolves
/// to no owner is a fault in what the CALLER supplied — not an authorization
/// decision about a principal, and not the absence of the resource the call
/// addresses — so it is refused with the `ValidationException` (HTTP 400) each of
/// them models, including the ones whose model declares no
/// `ResourceNotFoundException` at all.
///
/// The other four resolve NO owner and so never answer this, whatever the monitor
/// name or `scopeId` the request carries: the three top-contributors `StopQuery*`,
/// whose output shape is EMPTY
/// ([`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::stop_query`]), and
/// `GetQueryStatusMonitorTopContributors`, whose `@required` `status` reports the
/// terminal status of work nobody is running
/// ([`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::reported_query_status`]).
/// Neither has an absence to report, and both are SERVED by AWS for an owner it does
/// not hold, so gating them on the owner would be a divergence — this census names
/// the call sites rather than the families so that nobody reinstates one.
///
/// The sentence's only variable part is the KIND of owner the request named
/// ([`MONITOR_RESOURCE`] or [`SCOPE_RESOURCE`]), which is why one renderer words both
/// families; nothing of the request or of the store — no name, no id, no ARN — is
/// interpolated, so a client matching the text matches it for every owner.
///
/// Those eight call sites reach this through
/// [`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::query_owner_refusal`],
/// which pairs the store a family's owner lives in with the owner kind its sentence
/// names, so a handler decides nothing of that itself.
pub fn query_owner_missing(owner_type: &str) -> ValidationException {
    ValidationException {
        message: Some(refusal_message(format!(
            "Specified {owner_type} does not exist."
        ))),
    }
}

/// `Some(the modelled 400)` when `query` has no result page to report, `None` when
/// it does.
///
/// A query's results exist once that query has SUCCEEDED: one still `QUEUED` or
/// `RUNNING` has not produced them yet, and one `StopQuery*` left `CANCELED` never
/// will. Answering a successful empty page for either would make a query that never
/// finished indistinguishable from one that did, so the read is refused with the
/// modelled `ValidationException` — which, with the 404 for an id that names no
/// query, is the whole of what the results readers model for a client.
pub fn results_unavailable(query: &Query) -> Option<ValidationException> {
    if query.status == QueryStatus::Succeeded {
        return None;
    }
    Some(ValidationException {
        message: Some(refusal_message(format!(
            "query {} is {}; results are reported once a query has SUCCEEDED",
            query.query_id,
            query.status.as_wire()
        ))),
    })
}

/// The listing a page token belongs to, so a token minted by one list is not
/// accepted by another: a `ListMonitors` token carries this tag. The filters that
/// were in force are the rest of what it belongs to ([`page_scope`]).
pub const MONITORS_PAGE_TAG: &str = "monitors/1:";

/// The same, for `ListScopes`: its own tag, so a token one listing issued never
/// resumes the other's walk.
///
/// A tag names the listing a cursor belongs to, and the filters in force name which
/// of that listing's sequences it was taken in ([`page_scope`]); what makes a token
/// one this store ISSUED is that this store's key opens the seal they travel inside
/// ([`page_token`]).
pub const SCOPES_PAGE_TAG: &str = "scopes/1:";

/// One page of a `@paginated` READ whose whole answer is computed complete in a
/// single page, resolved against the `nextToken` the request carried.
///
/// Such a read issues no resume token on any page, so its token sequence has one
/// position only — the first page — and `nextToken` is an unconstrained optional
/// `String` the model states no validity rule for. A token no page of this answer
/// issued therefore names no position inside that sequence and resolves to the END
/// of the answer: the empty terminal page, carrying nothing onward. The read is
/// ANSWERED rather than refused, so a paginating client that hands back a stale
/// cursor, or replays a saved one, reads its final empty page and stops.
///
/// The LISTINGS of this service are the other case: they mint their own tagged,
/// sealed cursors ([`page_token`]) and so can place a token in a sequence of
/// several pages, which is why a token they did not issue is still refused there
/// ([`invalid_next_token`]).
pub fn single_page<T>(rows: Vec<T>, next_token: Option<&str>) -> (Vec<T>, Option<String>) {
    match next_token {
        // The whole answer, which is also its last page.
        None => (rows, None),
        // Past the end of a one-page answer.
        Some(_) => (Vec::new(), None),
    }
}

