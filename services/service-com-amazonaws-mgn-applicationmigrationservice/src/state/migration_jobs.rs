// SPDX-License-Identifier: CC0-1.0

//! The MIGRATION JOB concern of this service's state: the jobs `StartTest`,
//! `StartCutover` and `TerminateTargetInstances` record against an account's source
//! servers, which `DescribeJobs` reports.
//!
//! A job is one run of ONE kind of work (a LAUNCH or a TERMINATE) over the source servers
//! the start named, so the servers participating in it are the servers that request
//! named, in the order it named them. Neither the job's status nor a participating
//! server's launch status is stored: both follow from the instant the job was created,
//! so no read has to move one on and two reads at the same instant answer the same
//! status.

use std::time::{Duration, SystemTime};

use super::*;

/// The most migration jobs this store holds at a time — per account AND in total.
///
/// The emulator's own bound on a caller-driven growth site, not a claim about any AWS
/// quota: the same reasoning as [`APPLICATION_QUOTA`]. A start checks
/// [`ComAmazonawsMgnApplicationmigrationserviceState::migration_job_store_is_full`]
/// before minting anything and refuses past it, so the record count cannot be grown past
/// the bound by varying the request's `accountID`.
pub const MIGRATION_JOB_QUOTA: usize = 1_000;

/// How long a job stays `PENDING` before the clock owes it being `STARTED`.
///
/// The emulator's own span for a transition it owes rather than a figure AWS documents.
/// It is never zero, so a caller that reads a job straight after starting it still sees
/// the job waiting to start.
pub const MIGRATION_JOB_START_DELAY: Duration = Duration::from_secs(3);

/// How long a `STARTED` job's work takes before the clock owes its completion, likewise
/// the emulator's own span: the servers of one job are worked on together, so a job
/// completes one span after it started however many servers participate in it.
pub const MIGRATION_JOB_WORK_DURATION: Duration = Duration::from_secs(3);

/// The `jobID` prefix the model's `^mgnjob-[0-9a-zA-Z]{17}$` pattern requires.
const MIGRATION_JOB_ID_PREFIX: &str = "mgnjob-";

/// How many `[0-9a-zA-Z]` characters follow the prefix of a `JobID` (model pattern
/// `^mgnjob-[0-9a-zA-Z]{17}$`, length 24..24).
const MIGRATION_JOB_ID_BODY_LEN: usize = 17;

/// The `JobType` of a job that launches instances, taken from the model's own generated
/// value list.
pub const JOB_TYPE_LAUNCH: &str = job_type("LAUNCH");

/// The `JobType` of a job that terminates launched instances, likewise.
pub const JOB_TYPE_TERMINATE: &str = job_type("TERMINATE");

/// The `InitiatedBy` of a job `StartTest` recorded, likewise.
pub const INITIATED_BY_START_TEST: &str = initiated_by("START_TEST");

/// The `InitiatedBy` of a job `StartCutover` recorded, likewise.
pub const INITIATED_BY_START_CUTOVER: &str = initiated_by("START_CUTOVER");

/// The `InitiatedBy` of a job `TerminateTargetInstances` recorded, likewise.
pub const INITIATED_BY_TERMINATE: &str = initiated_by("TERMINATE");

/// The `JobStatus` a job carries until the clock owes it being started, likewise.
pub const JOB_STATUS_PENDING: &str = job_status("PENDING");

/// The `JobStatus` a job carries while its work is still due, likewise.
pub const JOB_STATUS_STARTED: &str = job_status("STARTED");

/// The `JobStatus` a job carries once its work is due to have finished, likewise.
pub const JOB_STATUS_COMPLETED: &str = job_status("COMPLETED");

/// The `LaunchStatus` a participating server carries while its job is still `PENDING`,
/// likewise.
pub const LAUNCH_STATUS_PENDING: &str = launch_status("PENDING");

/// The `LaunchStatus` a participating server carries while its job is `STARTED`,
/// likewise.
pub const LAUNCH_STATUS_IN_PROGRESS: &str = launch_status("IN_PROGRESS");

/// The `LaunchStatus` a participating server of a completed LAUNCH job carries, likewise.
pub const LAUNCH_STATUS_LAUNCHED: &str = launch_status("LAUNCHED");

/// The `LaunchStatus` a participating server of a completed TERMINATE job carries,
/// likewise.
pub const LAUNCH_STATUS_TERMINATED: &str = launch_status("TERMINATED");

/// The `LifeCycleState` a source server is put into by a test launch, taken from the
/// model's own generated value list — the state `StartTest` documents itself as moving a
/// server to (`smithy_query(query="doc",shape="StartTest")`: "changes the
/// SourceServer.lifeCycle.state property to TESTING").
pub const LIFE_CYCLE_STATE_TESTING: &str = life_cycle_state("TESTING");

/// The `LifeCycleState` a source server is put into by a cutover launch, likewise
/// (`smithy_query(query="doc",shape="StartCutover")`: "changes the
/// SourceServer.lifeCycle.state property to CUTTING_OVER").
pub const LIFE_CYCLE_STATE_CUTTING_OVER: &str = life_cycle_state("CUTTING_OVER");

/// The `LifeCycleState` of a server whose cutover was finalized, likewise: the third
/// state a terminate request is refused for.
pub const LIFE_CYCLE_STATE_CUTOVER: &str = life_cycle_state("CUTOVER");

/// The `JobType` value the model spells `wanted`, resolved at compile time against the
/// list generated from the Smithy model, exactly as [`VALIDATION_FIELD_FAILED`] is: a
/// name the model does not declare is a compile error, not a wire value no client would
/// recognise.
const fn job_type(wanted: &str) -> &str {
    declared(crate::ops::types::JOB_TYPE_VALUES, wanted)
}

/// The `InitiatedBy` value the model spells `wanted`, resolved the same way.
const fn initiated_by(wanted: &str) -> &str {
    declared(crate::ops::types::INITIATED_BY_VALUES, wanted)
}

/// The `JobStatus` value the model spells `wanted`, resolved the same way.
const fn job_status(wanted: &str) -> &str {
    declared(crate::ops::types::JOB_STATUS_VALUES, wanted)
}

/// The `LaunchStatus` value the model spells `wanted`, resolved the same way.
const fn launch_status(wanted: &str) -> &str {
    declared(crate::ops::types::LAUNCH_STATUS_VALUES, wanted)
}

/// The `LifeCycleState` value the model spells `wanted`, resolved the same way.
const fn life_cycle_state(wanted: &str) -> &str {
    declared(crate::ops::types::LIFE_CYCLE_STATE_VALUES, wanted)
}

/// The entry of `declared_values` that spells `wanted`, or a compile error when the
/// model declares no such value.
const fn declared<'a>(declared_values: &'a [&'a str], wanted: &str) -> &'a str {
    let mut index = 0;
    while index < declared_values.len() {
        if same_ascii(declared_values[index], wanted) {
            return declared_values[index];
        }
        index += 1;
    }
    panic!("the model declares no such value")
}

/// Which work a migration job does, which fixes its `type`, its `initiatedBy` and the
/// `lifeCycle.state` the start it came from leaves its source servers in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationJobKind {
    /// `StartTest`: a LAUNCH job that launches test instances.
    Test,
    /// `StartCutover`: a LAUNCH job that launches cutover instances.
    Cutover,
    /// `TerminateTargetInstances`: a TERMINATE job that terminates launched instances.
    Terminate,
}

impl MigrationJobKind {
    /// The job's `type`: both launching kinds record a LAUNCH job, the terminating kind
    /// a TERMINATE job.
    pub fn job_type(self) -> &'static str {
        match self {
            Self::Test | Self::Cutover => JOB_TYPE_LAUNCH,
            Self::Terminate => JOB_TYPE_TERMINATE,
        }
    }

    /// The job's `initiatedBy`: which API recorded it.
    pub fn initiated_by(self) -> &'static str {
        match self {
            Self::Test => INITIATED_BY_START_TEST,
            Self::Cutover => INITIATED_BY_START_CUTOVER,
            Self::Terminate => INITIATED_BY_TERMINATE,
        }
    }

    /// The `lifeCycle.state` this kind of start puts its source servers into, or `None`
    /// for a kind that documents no such change.
    pub fn life_cycle_state(self) -> Option<&'static str> {
        match self {
            Self::Test => Some(LIFE_CYCLE_STATE_TESTING),
            Self::Cutover => Some(LIFE_CYCLE_STATE_CUTTING_OVER),
            Self::Terminate => None,
        }
    }

    /// The `launchStatus` a participating server carries once this kind of job has
    /// finished: a launched instance for a LAUNCH job, a terminated one for a TERMINATE
    /// job.
    pub fn finished_launch_status(self) -> &'static str {
        match self {
            Self::Test | Self::Cutover => LAUNCH_STATUS_LAUNCHED,
            Self::Terminate => LAUNCH_STATUS_TERMINATED,
        }
    }
}

/// One stored migration job: the run a start recorded over the source servers it named.
///
/// The status is NOT stored, for the same reason a source action job's is not: it follows
/// from [`Self::created_at`], so no read has to move it on.
#[derive(Debug, Clone)]
pub struct MigrationJob {
    pub job_id: String,
    pub arn: String,
    /// The account the job lives in, so one account's jobs are never another's to read.
    pub account_id: String,
    /// Which work the job does — see [`MigrationJobKind`].
    pub kind: MigrationJobKind,
    /// The instant the start recorded the job, which its `creationDateTime` renders and
    /// every status it reports is read against.
    pub created_at: SystemTime,
    /// The `sourceServerID`s participating in the job, in the order the start named them
    /// and each of them once.
    pub participating_server_ids: Vec<String>,
    /// Stored sorted, so the tags a read reports are in one stable order.
    pub tags: BTreeMap<String, String>,
}

impl MigrationJob {
    /// The instant the clock owes this job being started at.
    pub fn starts_at(&self) -> SystemTime {
        self.created_at + MIGRATION_JOB_START_DELAY
    }

    /// The instant the clock owes this job's completion at.
    pub fn completes_at(&self) -> SystemTime {
        self.starts_at() + MIGRATION_JOB_WORK_DURATION
    }

    /// This job's `status` at `now`: one of the model's `JobStatus` values, read from the
    /// stored instant — pending until its start is due, started while its work is due,
    /// completed from then on.
    pub fn status(&self, now: SystemTime) -> &'static str {
        if now < self.starts_at() {
            JOB_STATUS_PENDING
        } else if now < self.completes_at() {
            JOB_STATUS_STARTED
        } else {
            JOB_STATUS_COMPLETED
        }
    }

    /// The instant this job ended, or `None` while it has not completed.
    pub fn ended_at(&self, now: SystemTime) -> Option<SystemTime> {
        if now < self.completes_at() {
            None
        } else {
            Some(self.completes_at())
        }
    }

    /// The `launchStatus` every participating server of this job carries at `now`: the
    /// servers of one job are worked on together, so they share the job's own progress.
    pub fn launch_status(&self, now: SystemTime) -> &'static str {
        if now < self.starts_at() {
            LAUNCH_STATUS_PENDING
        } else if now < self.completes_at() {
            LAUNCH_STATUS_IN_PROGRESS
        } else {
            self.kind.finished_launch_status()
        }
    }

    /// The `tags` member: the job's tag container — see [`tags_map_shape`].
    pub fn tags_shape(&self) -> Option<std::collections::HashMap<String, String>> {
        tags_map_shape(&self.tags)
    }

    /// This job as the model's `Job` structure — the shape a start answers with and
    /// `DescribeJobs` lists — as of `now`, which is what the statuses it reports are read
    /// against.
    ///
    /// `launchedEc2InstanceID` is absent on every participating server: the member names
    /// the EC2 instance a launch produced, and this emulator launches none, so reporting
    /// one would name an instance no EC2 read answers for. `postLaunchActionsStatus` is
    /// absent likewise — nothing ran a post-launch action.
    pub fn to_shape(&self, now: SystemTime) -> JobShape {
        let launch_status = self.launch_status(now);
        JobShape {
            job_id: self.job_id.clone(),
            arn: Some(self.arn.clone()),
            r#type: Some(self.kind.job_type().to_string()),
            initiated_by: Some(self.kind.initiated_by().to_string()),
            creation_date_time: Some(iso8601_at(self.created_at)),
            end_date_time: self.ended_at(now).map(iso8601_at),
            status: Some(self.status(now).to_string()),
            participating_servers: Some(
                self.participating_server_ids
                    .iter()
                    .map(|source_server_id| ParticipatingServer {
                        source_server_id: source_server_id.clone(),
                        launch_status: Some(launch_status.to_string()),
                        launched_ec2_instance_id: None,
                        post_launch_actions_status: None,
                    })
                    .collect(),
            ),
            tags: self.tags_shape(),
        }
    }
}

/// Why a start recorded no migration job, so each operation can answer the refusal in
/// the shape its own model declares for it.
#[derive(Debug)]
pub enum MigrationJobRefusal {
    /// The request named `sourceServerID`s the account holds no source server under:
    /// `ConflictException` (HTTP 409) carrying one entry per unresolved id — see
    /// [`unresolved_source_servers`].
    UnresolvedSourceServers(ConflictException),
    /// The request asked to terminate the target instances of a source server whose
    /// life cycle state the operation does not act on.
    LifeCycleStateConflict(ConflictException),
    /// The store already holds [`MIGRATION_JOB_QUOTA`] jobs. Boxed: the modelled shape
    /// is the largest of these refusals, and this one is the rarest.
    QuotaExceeded(Box<ServiceQuotaExceededException>),
    /// The store would not take the job, though the bound was read and the id minted
    /// unheld under the same lock.
    NotStored(InternalServerException),
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every migration job of `account_id`, in creation order.
    pub fn migration_jobs_of(&self, account_id: &str) -> Vec<&MigrationJob> {
        self.migration_job_order
            .iter()
            .filter_map(|id| self.migration_jobs.get(id))
            .filter(|job| job.account_id == account_id)
            .collect()
    }

    /// The job `job_id` names within `account_id`, or `None` — a job of another account
    /// is not visible to this one.
    pub fn migration_job_of(&self, account_id: &str, job_id: &str) -> Option<&MigrationJob> {
        self.migration_jobs
            .get(job_id)
            .filter(|job| job.account_id == account_id)
    }

    /// A fresh `jobID` no stored job holds.
    pub fn mint_migration_job_id(&self) -> String {
        loop {
            let candidate = mint_id(MIGRATION_JOB_ID_PREFIX, MIGRATION_JOB_ID_BODY_LEN);
            if !self.migration_jobs.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Whether the job store is full: either the account already holds
    /// [`MIGRATION_JOB_QUOTA`] jobs, or the whole store does. Read before a start mints
    /// anything, so neither count can be grown past the bound by varying the request's
    /// `accountID`.
    pub fn migration_job_store_is_full(&self, account_id: &str) -> bool {
        self.migration_jobs.len() >= MIGRATION_JOB_QUOTA
            || self.migration_jobs_of(account_id).len() >= MIGRATION_JOB_QUOTA
    }

    /// Store a recorded migration job, remembering its place in creation order.
    ///
    /// Answers whether it was stored, exactly as [`Self::insert_application`] does: a
    /// store already at [`MIGRATION_JOB_QUOTA`] refuses rather than growing past the
    /// bound, and an insert under an id another account already holds is refused rather
    /// than replacing that account's record.
    pub fn insert_migration_job(&mut self, job: MigrationJob) -> bool {
        let id = job.job_id.clone();
        let held = self.migration_jobs.get(&id);
        if held.is_some_and(|held| held.account_id != job.account_id) {
            return false;
        }
        let known = held.is_some();
        if !known && self.migration_jobs.len() >= MIGRATION_JOB_QUOTA {
            return false;
        }
        if !known {
            self.migration_job_order.push(id.clone());
        }
        self.migration_jobs.insert(id, job);
        true
    }

    /// Record the migration job a start asks for: resolve every `sourceServerID` the
    /// request named against this account, refuse what the operation cannot act on, mint
    /// the job and put the source servers it launches into the life cycle state that
    /// start documents — all under the ONE lock the caller holds, so a job is answered
    /// only for a record the store holds.
    ///
    /// The ids are taken in the order the request named them, each of them once: naming
    /// one source server twice asks for one participation in the job, not two.
    pub fn start_migration_job(
        &mut self,
        account_id: &str,
        region: &str,
        kind: MigrationJobKind,
        source_server_ids: &[String],
        tags: Option<&std::collections::HashMap<String, String>>,
        now: SystemTime,
    ) -> Result<MigrationJob, MigrationJobRefusal> {
        // The WHOLE batch is resolved before anything acts on it: every id must address a
        // source server this account holds, and a request naming ids that address none is
        // refused with one entry per unresolved id, so a client batching over many servers
        // learns every id that was rejected rather than only the first.
        let mut unresolved: Vec<String> = Vec::new();
        for source_server_id in source_server_ids {
            if self.source_server_of(account_id, source_server_id).is_none()
                && !unresolved.contains(source_server_id)
            {
                unresolved.push(source_server_id.clone());
            }
        }
        if !unresolved.is_empty() {
            return Err(MigrationJobRefusal::UnresolvedSourceServers(
                unresolved_source_servers(&unresolved),
            ));
        }

        let mut participating_server_ids: Vec<String> = Vec::new();
        for source_server_id in source_server_ids {
            let Some(server) = self.source_server_of(account_id, source_server_id) else {
                continue;
            };
            // A terminate acts on the instances a launch produced, and the API documents
            // the life cycle states it does not act on
            // (`smithy_query(query="doc",shape="TerminateTargetInstances")`).
            if kind == MigrationJobKind::Terminate {
                if let Some(state) = server.life_cycle_state() {
                    if TERMINATE_REFUSED_LIFE_CYCLE_STATES.contains(&state) {
                        let conflict = source_server_life_cycle_state_conflict(
                            source_server_id,
                            state,
                        );
                        return Err(MigrationJobRefusal::LifeCycleStateConflict(conflict));
                    }
                }
            }
            if !participating_server_ids.contains(source_server_id) {
                participating_server_ids.push(source_server_id.clone());
            }
        }

        // The store is bounded per account AND in total, and the bound is read ahead of
        // minting anything: see `MIGRATION_JOB_QUOTA`.
        if self.migration_job_store_is_full(account_id) {
            return Err(MigrationJobRefusal::QuotaExceeded(Box::new(
                migration_job_quota_exceeded(account_id),
            )));
        }

        let job_id = self.mint_migration_job_id();
        let job = MigrationJob {
            arn: migration_job_arn(region, &job_id),
            job_id: job_id.clone(),
            account_id: account_id.to_string(),
            kind,
            created_at: now,
            participating_server_ids: participating_server_ids.clone(),
            tags: tags
                .map(|tags| {
                    tags.iter()
                        .map(|(key, value)| (key.clone(), value.clone()))
                        .collect()
                })
                .unwrap_or_default(),
        };
        if !self.insert_migration_job(job.clone()) {
            return Err(MigrationJobRefusal::NotStored(migration_job_not_stored()));
        }

        // The life cycle change the start documents, recorded on each participating
        // server beside the job that caused it, so a later `DescribeSourceServers` reports
        // the state this call left the server in.
        if let Some(state) = kind.life_cycle_state() {
            let api_call_date_time = iso8601_at(now);
            for source_server_id in &participating_server_ids {
                let Some(server) = self.source_server_of_mut(account_id, source_server_id) else {
                    continue;
                };
                let mut life_cycle = server.life_cycle.clone().unwrap_or_default();
                life_cycle.state = Some(state.to_string());
                match kind {
                    MigrationJobKind::Test => {
                        let mut last_test = life_cycle.last_test.clone().unwrap_or_default();
                        last_test.initiated = Some(LifeCycleLastTestInitiated {
                            api_call_date_time: Some(api_call_date_time.clone()),
                            job_id: Some(job_id.clone()),
                        });
                        life_cycle.last_test = Some(last_test);
                    }
                    MigrationJobKind::Cutover => {
                        let mut last_cutover = life_cycle.last_cutover.clone().unwrap_or_default();
                        last_cutover.initiated = Some(LifeCycleLastCutoverInitiated {
                            api_call_date_time: Some(api_call_date_time.clone()),
                            job_id: Some(job_id.clone()),
                        });
                        life_cycle.last_cutover = Some(last_cutover);
                    }
                    MigrationJobKind::Terminate => {}
                }
                server.life_cycle = Some(life_cycle);
            }
        }

        Ok(job)
    }
}

/// The `lifeCycle.state` values `TerminateTargetInstances` does not act on, as the
/// operation documents them
/// (`smithy_query(query="doc",shape="TerminateTargetInstances")`: "This command will not
/// work for any Source Server with a lifecycle.state of TESTING, CUTTING_OVER, or
/// CUTOVER").
const TERMINATE_REFUSED_LIFE_CYCLE_STATES: &[&str] = &[
    LIFE_CYCLE_STATE_TESTING,
    LIFE_CYCLE_STATE_CUTTING_OVER,
    LIFE_CYCLE_STATE_CUTOVER,
];

/// The ARN of a migration job: `arn:aws:mgn:<region>:<account>:job/<jobID>`.
pub fn migration_job_arn(region: &str, job_id: &str) -> String {
    ::engine::emulator_arn(ARN_NAMESPACE, region, &format!("job/{job_id}"))
}

/// The modelled refusal for a start whose `sourceServerIDs` named ids the account holds
/// no source server under — one `ErrorDetails` entry per unresolved id, in the order the
/// request named them.
///
/// The SHAPE is the one these three starts model: they take a `sourceServerIDs` list and
/// bind no 404 at all (`smithy_query(query="operation",operation="StartTest")`), so the
/// batch refusal is the `ConflictException` (HTTP 409) they do bind, whose `errors`
/// member — the list the model documents as "Conflict Exception specific errors." — is
/// the only place a per-server reason can be carried. Each entry reports WHICH id failed
/// (`resourceId`), of WHICH kind (`resourceType`) and WHY, naming the condition's own
/// error shape (`com.amazonaws.mgn#ResourceNotFoundException`) in `code`.
///
/// The SENTENCE each entry carries, and the top-level one, is the one this service words
/// a missing source server with — the one [`source_server_not_found`] builds for every
/// operation that addresses ONE server — so one condition reads the same whichever
/// operation met it.
///
/// `source_server_ids` is never empty: a caller builds this only for ids that resolved to
/// nothing.
pub fn unresolved_source_servers(source_server_ids: &[String]) -> ConflictException {
    let errors: Vec<ErrorDetails> = source_server_ids
        .iter()
        .map(|source_server_id| ErrorDetails {
            message: Some(resource_not_found_message(
                super::remote_source_action_jobs::SOURCE_SERVER_RESOURCE_TYPE,
                source_server_id,
            )),
            code: Some(RESOURCE_NOT_FOUND_ERROR_CODE.to_string()),
            resource_id: Some(source_server_id.to_string()),
            resource_type: Some(
                super::remote_source_action_jobs::SOURCE_SERVER_RESOURCE_TYPE.to_string(),
            ),
        })
        .collect();
    ConflictException {
        message: errors.first().and_then(|first| first.message.clone()),
        code: None,
        resource_id: None,
        resource_type: None,
        errors: Some(errors),
    }
}

/// The `code` an [`ErrorDetails`] entry carries for an id that resolved to nothing: this
/// service's own `com.amazonaws.mgn#ResourceNotFoundException` error shape, the condition
/// the entry reports, spelled as the model names it — so a client branching on the entry
/// compares it against the same name it would have seen had the operation bound that
/// error itself.
const RESOURCE_NOT_FOUND_ERROR_CODE: &str = "ResourceNotFoundException";

/// The modelled refusal for a date member that names no instant: a value the modelled
/// `ISO8601DatetimeString` pattern would have refused at the boundary. Worded like every
/// other refused member of this service ([`VALIDATION_FAILED`]), naming the member and
/// quoting no part of the request.
pub fn not_a_date_time(member: &str) -> ValidationException {
    ValidationException {
        message: Some(VALIDATION_FAILED.to_string()),
        code: None,
        reason: Some(VALIDATION_FIELD_FAILED.to_string()),
        field_list: Some(vec![ValidationExceptionField {
            name: Some(member.to_string()),
            message: Some(NOT_A_DATE_TIME_FIELD_MESSAGE.to_string()),
        }]),
    }
}

/// What the `fieldList` entry of such a refusal says about the member.
const NOT_A_DATE_TIME_FIELD_MESSAGE: &str = "not a date and time";

/// The modelled refusal for a request to terminate the target instances of a source
/// server whose life cycle state that operation does not act on: the request conflicts
/// with the server's current state, which the message names beside the server in
/// `resourceId`.
pub fn source_server_life_cycle_state_conflict(
    source_server_id: &str,
    life_cycle_state: &str,
) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Cannot terminate the target instances of a source server with a \
             lifeCycle.state of {life_cycle_state}"
        )),
        code: None,
        resource_id: Some(source_server_id.to_string()),
        resource_type: Some(super::remote_source_action_jobs::SOURCE_SERVER_RESOURCE_TYPE.to_string()),
        errors: None,
    }
}

/// The `resourceType` a migration-job refusal names: the modelled resource shape
/// `com.amazonaws.mgn#JobResource` without the `Resource` suffix, as the API spells the
/// kind.
const MIGRATION_JOB_RESOURCE_TYPE: &str = "Job";

/// The modelled refusal for an account already holding [`MIGRATION_JOB_QUOTA`] migration
/// jobs, so no further run can be recorded.
pub fn migration_job_quota_exceeded(account_id: &str) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: Some(format!(
            "Account {account_id} already holds the maximum of {MIGRATION_JOB_QUOTA} jobs."
        )),
        code: None,
        resource_id: None,
        resource_type: Some(MIGRATION_JOB_RESOURCE_TYPE.to_string()),
        service_code: Some(ARN_NAMESPACE.to_string()),
        quota_code: None,
        quota_value: i32::try_from(MIGRATION_JOB_QUOTA).ok(),
    }
}

/// The modelled server fault for a job the store would not take, though the bound was
/// read and the id minted unheld under the same lock.
pub fn migration_job_not_stored() -> InternalServerException {
    InternalServerException {
        message: "the job could not be stored".to_string(),
        retry_after_seconds: 0,
    }
}
