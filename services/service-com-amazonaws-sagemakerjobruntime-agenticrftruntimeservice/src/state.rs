// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice service.
//!
//! The service's primary resource is a **trajectory**: the ordered turns of one
//! rollout inside a SageMaker job, keyed by the JOB the `JobArn` of a call
//! resolves to and the `TrajectoryId` it carries ([`trajectory_key`]). The
//! lifecycle the model documents is linear:
//!
//! * `Sample` / `SampleWithResponseStream` create the trajectory on its first
//!   turn and append a turn on every later call — "Each turn (prompt and
//!   response) is captured for later use".
//! * `CompleteRollout` seals it — "no further turns will be appended to the
//!   trajectory. After calling this operation, the trajectory is sealed and
//!   eligible for reward submission via the UpdateReward operation".
//! * `UpdateReward` records the reward scores and "transitions it to
//!   reward-received status".
//!
//! Each of the last two is ONE transition of the stored trajectory, admitted only
//! from a status that allows it ([`TrajectoryStatus::admits`]) and refused as a CONFLICT
//! with the trajectory's current state when it is not ([`admit_lifecycle_transition`],
//! worded by [`seal_refusal_message`] and [`transition_message`]) — but a call
//! repeating the very call that took the transition is re-answered rather than refused by
//! it, for BOTH of them, each under the identifier it binds
//! ([`Trajectory::is_seal_retry`], [`Trajectory::is_reward_retry`], over [`is_retry_of`]).
//! A
//! captured turn is no precondition of marking a rollout FAILED: a rollout that failed
//! before it issued any inference call is the normal case of it, so that mark is what
//! establishes the trajectory and its terminal status, under the same lock that applies
//! the transition ([`MissingTrajectory::for_seal`]) — which is what makes exactly one of
//! any number of simultaneous marks the one that commits. A seal claiming the rollout
//! completed successfully is a claim ABOUT a rollout that ran, so it is served only by a
//! record this store already holds, as the reward submission is.
//!
//! The job itself is NOT a resource of this store. This service is the data plane
//! of a job the SageMaker control plane created: its model binds no operation that
//! creates, lists or deletes a job, so the job a call names is resolved against the
//! SHARED job directory ([`::service_common::agentic_rft_jobs::JobDirectory`]) that
//! the control plane writes when it mints one — see [`job_directory`] and
//! [`job_not_found_message`]. WHAT a call's `JobArn` names is read in two steps:
//!
//! * the ARN itself, which is a property of the request and of nothing it names, so it
//!   is settled before any lookup and alike on all four operations
//!   ([`unservable_job_arn_message`], over the scope rules
//!   [`crate::service::job_arn_scope`] holds): an ARN of another partition or addressed
//!   to another Region names a resource of another endpoint, and one whose resource path
//!   names a job category no job is created under names no job of any;
//! * then the JOB, for the calls that have to route the request to it. A sampling call
//!   routes a turn to the job's model session, so a `JobArn` no create ever minted is
//!   refused rather than served an inference ([`serve_sampling_turn`]). `CompleteRollout`
//!   and `UpdateReward` route nothing — they move the lifecycle status of a trajectory
//!   this store owns — so they are served from these records whatever the directory
//!   holds, and the only absence they report is the trajectory's, for the ACCOUNT the
//!   call is served for ([`trajectory_not_found_message`], through the one resolution
//!   both of them serve a call by, [`serve_rollout_trajectory`]).
//!
//! Beside that, a sampling call is refused
//! on state this service owns: a trajectory `CompleteRollout` has sealed, and the
//! emulator bounds below.

use std::collections::HashMap;
use std::time::SystemTime;

use sha2::Digest;

/// How many turns one trajectory may hold.
///
/// An EMULATOR bound, not a published AWS quota: the turns of every trajectory
/// are kept in memory for the whole life of the process, so an unbounded
/// sampling loop would grow the store without limit. Reaching it is answered
/// with the modelled `ServiceQuotaExceededException`.
pub const MAX_TURNS_PER_TRAJECTORY: usize = 1_000;

/// How many trajectories the store keeps.
///
/// Same reason and same answer as [`MAX_TURNS_PER_TRAJECTORY`]: an emulator
/// bound on a store that is never garbage-collected.
pub const MAX_TRAJECTORIES: usize = 10_000;

/// How many bytes of inference payload ONE captured turn may retain.
///
/// An EMULATOR bound, not a published AWS quota, and the reason it exists is
/// different from the two counts above: a turn keeps the caller's payload
/// verbatim for the life of the process, so a count bound alone leaves the
/// RETAINED SIZE of the store chosen by the caller. A single oversized body is
/// refused rather than captured.
pub const MAX_TURN_BODY_BYTES: usize = 1 << 20;

/// How many bytes of payload the whole store may retain, across every turn of
/// every trajectory.
///
/// The store-wide half of the same bound: many in-bound bodies must not add up
/// to an unbounded store either, so the retained total is tracked
/// ([`ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState::retained_body_bytes`])
/// and a turn that would pass this ceiling is refused as a quota, with nothing
/// written.
pub const MAX_RETAINED_BODY_BYTES: usize = 64 << 20;

/// The wire value of the `Content-Type` the OpenAI-compatible inference response
/// is rendered in — the non-streaming body in full, and each chunk of a streamed
/// one — which is the MIME type of the inference result either way.
pub const JSON_CONTENT_TYPE: &str = "application/json";

/// The `:event-type` every frame of a streamed inference response names.
///
/// The model documents the streamed body as "delivered as a series of PayloadPart
/// events" (`smithy_query(query="doc",
/// shape="SampleWithResponseStreamResponse", member="Body")`), so one chunk of the
/// stream travels as one event of that name.
pub const PAYLOAD_PART_EVENT: &str = "PayloadPart";

/// The wire value of the `Content-Type` a streamed inference response is rendered
/// in.
///
/// The body is delivered as a series of [`PAYLOAD_PART_EVENT`] events, so it carries
/// the media type an event-delivered body has — the ONE value the shared framing seam
/// every streaming data plane of this project writes such a body with labels it with,
/// which is why it is that module's constant rather than a second spelling of it here.
/// The media type of the inference result INSIDE the stream travels on each frame's own
/// `:content-type` ([`JSON_CONTENT_TYPE`]), where the media type of an event's payload
/// belongs.
pub use ::service_common::event_stream::EVENT_STREAM_CONTENT_TYPE;

/// Where a trajectory is in the rollout lifecycle, and the vocabulary the service
/// REPORTS that position in.
///
/// The lifecycle is linear and each step is one transition of the stored
/// trajectory: a sampled rollout is in progress, `CompleteRollout` seals it with a
/// terminal status of the modelled `CompletionStatus` enum — which is the status
/// the trajectory then holds, so a sealed trajectory's current status is the one it
/// was sealed with — and `UpdateReward` "transitions it to reward-received status"
/// (`smithy_query(query="doc",shape="UpdateReward")`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrajectoryStatus {
    /// Turns may still be appended.
    InProgress,
    /// `CompleteRollout` sealed it `ready`: no further turns, and it is eligible
    /// for reward submission.
    Ready,
    /// `CompleteRollout` sealed it `failed`: terminal, no further processing.
    Failed,
    /// `UpdateReward` has recorded the reward scores.
    RewardReceived,
}

impl TrajectoryStatus {
    /// The status as the service names it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InProgress => "in_progress",
            Self::Ready => "ready",
            Self::Failed => "failed",
            Self::RewardReceived => "reward_received",
        }
    }

    /// Whether a trajectory in this status may be moved to `target`.
    ///
    /// The lifecycle runs forwards once: an in-progress trajectory may be sealed
    /// with either terminal status, one sealed `ready` may receive its reward, and
    /// nothing else is a transition at all — a status that is already terminal
    /// cannot be re-entered, re-sealed or moved on, including by a call asking for
    /// the status it already holds. Every rollout-lifecycle call of this service is
    /// admitted by this one predicate ([`admit_lifecycle_transition`] classes the refusal
    /// and [`transition_message`] words it), so
    /// `CompleteRollout` and `UpdateReward` cannot come to model two lifecycles.
    ///
    /// A repeated call that asks for no further transition at all — the same call arriving
    /// again under the identifier its operation binds — is answered before this predicate
    /// is reached rather than refused by it ([`Trajectory::is_seal_retry`],
    /// [`Trajectory::is_reward_retry`]); every OTHER later call is a new one and is refused
    /// here.
    #[must_use]
    pub const fn admits(self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::InProgress, Self::Ready | Self::Failed) | (Self::Ready, Self::RewardReceived)
        )
    }
}

/// How this service refuses a rollout-lifecycle call whose transition the
/// trajectory's current status does not admit ([`TrajectoryStatus::admits`]).
///
/// Built from the request's own trajectory id, the status the call would move the
/// trajectory to, and the status the stored trajectory is in.
#[must_use]
pub fn transition_message(
    trajectory_id: &str,
    target: TrajectoryStatus,
    current: TrajectoryStatus,
) -> String {
    format!(
        "Cannot transition trajectory {trajectory_id} to {} from current status: {}",
        target.as_str(),
        current.as_str()
    )
}

/// How this service refuses a lifecycle call that would make a trajectory the platform
/// already failed usable again.
///
/// `failed` is the status a rollout the platform terminated holds — "Trajectory failed;
/// terminal state, no further processing" — so a call asking for the status that makes a
/// trajectory eligible for further processing is answered by naming that termination,
/// rather than as a bare inadmissible transition: the caller's rollout did not merely
/// take a step the lifecycle forbids, the platform ended it.
///
/// Built from the request's own trajectory id, which is what the caller is told to quote.
#[must_use]
pub fn platform_termination_message(trajectory_id: &str) -> String {
    format!(
        "Trajectory {trajectory_id} was terminated by the platform. Contact AWS support with \
         this trajectory id if the issue persists."
    )
}

/// How this service refuses a `CompleteRollout` whose seal the trajectory's current status
/// does not admit ([`TrajectoryStatus::admits`]).
///
/// One wording per reason: sealing a trajectory the platform failed `ready` would make it
/// eligible for reward submission again, which is refused by naming the termination
/// ([`platform_termination_message`]); every other seal the lifecycle does not admit is a
/// transition refusal ([`transition_message`]).
#[must_use]
pub fn seal_refusal_message(
    trajectory_id: &str,
    target: TrajectoryStatus,
    current: TrajectoryStatus,
) -> String {
    if current == TrajectoryStatus::Failed && target == TrajectoryStatus::Ready {
        platform_termination_message(trajectory_id)
    } else {
        transition_message(trajectory_id, target, current)
    }
}

/// Why a rollout-lifecycle call was refused by the trajectory's own status: the sentence,
/// in the class such a refusal belongs to.
///
/// Nothing the REQUEST carries is wrong when a call is refused this way — its syntax and
/// its parameters are the ones the model admits, and the same call would have been served
/// a moment earlier — what it disagrees with is the current state of the trajectory it
/// names. That is the class the model declares for exactly the two operations that
/// transition a trajectory, and for nothing else: `ConflictException`, 409, "The request
/// conflicts with the current state of the resource"
/// (`smithy_query(query="shape",shape="ConflictException")`), where the 400 is documented
/// as "The request is not valid. Check the request syntax and parameters". So every
/// refusal this type carries is reported through the 409, which leaves the 400 to requests
/// whose own values this service will not accept, and leaves a caller able to tell the two
/// apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifecycleConflict {
    message: String,
}

impl LifecycleConflict {
    /// The sentence this conflict is reported with, consuming it.
    #[must_use]
    pub fn into_message(self) -> String {
        self.message
    }
}

/// Admit one rollout-lifecycle transition from `current` to `target`, or answer the
/// conflict the call asking for it is refused with.
///
/// WHETHER the lifecycle admits the transition ([`TrajectoryStatus::admits`]) and WHICH
/// class refuses it ([`LifecycleConflict`]) are decided here for both rollout-lifecycle
/// operations, so neither can come to report a state conflict as something else. What is
/// left to each of them is the one thing they genuinely differ on: `word` states the
/// sentence the refusal carries, a seal having a second wording for the rollout the
/// platform failed ([`seal_refusal_message`]).
pub fn admit_lifecycle_transition(
    current: TrajectoryStatus,
    target: TrajectoryStatus,
    word: impl FnOnce() -> String,
) -> Result<(), LifecycleConflict> {
    if current.admits(target) {
        Ok(())
    } else {
        Err(LifecycleConflict { message: word() })
    }
}

/// Whether a call carrying `submitted` as its `ClientToken` is a RETRY of the call whose
/// `ClientToken` was `recorded`.
///
/// The two rollout-lifecycle operations are `@idempotent` and each binds a
/// `@idempotencyToken` member, "a unique, case-sensitive identifier that you provide to
/// ensure the idempotency of the request"
/// (`smithy_query(query="doc",shape="UpdateRewardRequest",member="ClientToken")`), so the
/// identifier a call carries is what says whether it is a NEW call or the same one
/// arriving again — a retry after a timeout or a retried server error — and the answer a
/// call already got is the answer its retry gets. The comparison is exact and
/// case-sensitive, as the member documents; a call carrying no identifier identifies no
/// earlier call, so it is never a retry of one, and neither is one made against a
/// transition that was taken without an identifier.
#[must_use]
pub fn is_retry_of(recorded: Option<&str>, submitted: Option<&str>) -> bool {
    matches!((recorded, submitted), (Some(recorded), Some(submitted)) if recorded == submitted)
}

/// Whether two reward submissions carry the same scores.
///
/// Compared VALUE by value over the bits of each score, so two lists match only when
/// they are the same scores in the same order — the retry of one submission — and a
/// value the `DoubleList` admits but equality does not relate to itself (a NaN score)
/// matches its own retry rather than refusing to.
#[must_use]
pub fn same_rewards(recorded: &[f64], submitted: &[f64]) -> bool {
    recorded.len() == submitted.len()
        && ::std::iter::zip(recorded, submitted).all(|(a, b)| a.to_bits() == b.to_bits())
}

/// The terminal status `CompleteRollout` seals a trajectory with.
///
/// The modelled `CompletionStatus` enum: `ready` — "Trajectory completed
/// successfully; sealed and eligible for reward submission" — and `failed` —
/// "Trajectory failed; terminal state, no further processing".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionStatus {
    /// `failed`: terminal, no further processing.
    Failed,
    /// `ready`: sealed and eligible for reward submission.
    Ready,
}

impl CompletionStatus {
    /// The wire value of this status.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::Ready => "ready",
        }
    }

    /// The status a wire value names, or `None` when the value is not one the
    /// model declares.
    #[must_use]
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "failed" => Some(Self::Failed),
            "ready" => Some(Self::Ready),
            _ => None,
        }
    }

    /// The lifecycle status a trajectory sealed with this terminal status is in.
    ///
    /// Sealing a rollout IS the transition that gives the trajectory its status, so
    /// the terminal status a `CompleteRollout` carries and the status the stored
    /// trajectory then reports are the same thing named once.
    #[must_use]
    pub const fn lifecycle_status(self) -> TrajectoryStatus {
        match self {
            Self::Failed => TrajectoryStatus::Failed,
            Self::Ready => TrajectoryStatus::Ready,
        }
    }
}

/// One captured turn of a trajectory: the prompt that was sent and the response
/// that was served for it.
#[derive(Debug, Clone)]
pub struct Turn {
    /// The raw inference request body, as the caller sent it.
    pub request_body: Vec<u8>,
    /// The `Content-Type` the caller labelled the request body with, when it
    /// sent one.
    pub request_content_type: Option<String>,
    /// The inference response body this emulator served for the turn.
    pub response_body: Vec<u8>,
    /// The `Content-Type` the response body was served with.
    pub response_content_type: Option<String>,
    /// Whether the turn was served by `SampleWithResponseStream` rather than
    /// `Sample`.
    pub streamed: bool,
    /// The turn's zero-based position in the trajectory.
    pub index: usize,
    /// When the turn was captured.
    pub at: SystemTime,
}

/// One rollout's trajectory: its turns, its lifecycle status and its rewards.
#[derive(Debug, Clone)]
pub struct Trajectory {
    /// The job the rollout belongs to, as the shared job directory identifies one: the
    /// `<category>/<name>` resource path of its ARN, which is also the job half of the
    /// key this trajectory is held under ([`trajectory_key`]).
    pub job: String,
    /// The trajectory id that groups the turns.
    pub trajectory_id: String,
    /// Where the trajectory is in the lifecycle.
    pub status: TrajectoryStatus,
    /// Every captured turn, in the order they were served.
    pub turns: Vec<Turn>,
    /// The terminal status `CompleteRollout` sealed it with, once sealed.
    pub completion_status: Option<CompletionStatus>,
    /// The reward scores `UpdateReward` recorded, once recorded.
    pub rewards: Option<Vec<f64>>,
    /// The `ClientToken` of the `CompleteRollout` call that sealed it, recorded with the
    /// seal as the identifier that mark was made under.
    pub complete_rollout_token: Option<String>,
    /// The `ClientToken` of the `UpdateReward` call that rewarded it, which is what a
    /// later call of that operation is recognised as a RETRY of the submission by
    /// ([`Self::is_reward_retry`]).
    pub update_reward_token: Option<String>,
    /// When the first turn created the trajectory.
    pub created_at: SystemTime,
    /// When the trajectory last changed.
    pub updated_at: SystemTime,
}

impl Trajectory {
    /// Whether an `UpdateReward` submitting `rewards` under `client_token` is a RETRY of
    /// the submission this trajectory already carries, rather than a new one.
    ///
    /// The trajectory still holds exactly what that submission wrote — the
    /// reward-received status, the scores it recorded ([`same_rewards`]) and the
    /// identifier it was made under ([`is_retry_of`]) — so answering it again records the
    /// same scores on the same trajectory.
    #[must_use]
    pub fn is_reward_retry(&self, rewards: &[f64], client_token: Option<&str>) -> bool {
        self.status == TrajectoryStatus::RewardReceived
            && self
                .rewards
                .as_deref()
                .is_some_and(|recorded| same_rewards(recorded, rewards))
            && is_retry_of(self.update_reward_token.as_deref(), client_token)
    }

    /// Whether a `CompleteRollout` sealing this trajectory with `status` under
    /// `client_token` is a RETRY of the seal this trajectory already carries, rather than a
    /// new one.
    ///
    /// The same comparison the reward submission makes ([`Self::is_reward_retry`]), over
    /// what the seal wrote: the trajectory still holds the terminal status that seal
    /// established, the completion status it was sealed with, and the identifier it was
    /// made under ([`is_retry_of`]) — so answering it again leaves the trajectory sealed
    /// exactly as that call sealed it. A call asking for the other terminal status, or
    /// made against a trajectory that has moved on from the seal, asks for a transition of
    /// its own and is not this seal arriving again.
    #[must_use]
    pub fn is_seal_retry(&self, status: CompletionStatus, client_token: Option<&str>) -> bool {
        self.status == status.lifecycle_status()
            && self.completion_status == Some(status)
            && is_retry_of(self.complete_rollout_token.as_deref(), client_token)
    }

    /// A fresh, empty, in-progress trajectory for `job_arn` / `trajectory_id`.
    #[must_use]
    pub fn new(job_arn: &str, trajectory_id: &str, now: SystemTime) -> Self {
        let (job, trajectory_id) = trajectory_key(job_arn, trajectory_id);
        Self {
            job,
            trajectory_id,
            status: TrajectoryStatus::InProgress,
            turns: Vec::new(),
            completion_status: None,
            rewards: None,
            complete_rollout_token: None,
            update_reward_token: None,
            created_at: now,
            updated_at: now,
        }
    }
}

/// The key a trajectory is stored under: the JOB it belongs to — as the shared directory
/// identifies one, NOT the ARN string a request spelled it with — and its id.
pub type TrajectoryKey = (String, String);

/// The key the trajectory of `job_arn` / `trajectory_id` is held under.
///
/// A trajectory belongs to the JOB a call names, and this crate reads WHICH job that is the
/// way the shared directory identifies one: by the `<category>/<name>` resource
/// path of its ARN alone ([`::service_common::agentic_rft_jobs::job_identity_of_arn`]): the
/// partition and the account an ARN was addressed through identify no job, so
/// they cannot distinguish one job's trajectories either. Keying by the identity rather than
/// by the request's own string is what keeps the turns of one rollout in ONE trajectory
/// however its calls address the job, keeps the seal `CompleteRollout` writes in the way of
/// a later turn, and keeps the rollout-lifecycle pair resolving against the trajectory the
/// sampling calls built. (An ARN of another partition, of another Region, or naming a job
/// category no job is created under addresses no job of this endpoint at all and is refused
/// before any of this, by `crate::service`.)
///
/// What a value naming no `job` resource is keyed under, and what reading the identity does
/// and does not decide, is stated once, where that reading is ([`job_identity`]).
#[must_use]
pub fn trajectory_key(job_arn: &str, trajectory_id: &str) -> TrajectoryKey {
    (job_identity(job_arn).to_string(), trajectory_id.to_string())
}

/// WHICH JOB the `JobArn` of a call resolves to, as the shared directory identifies one:
/// the `<category>/<name>` resource path of the ARN
/// ([`::service_common::agentic_rft_jobs::job_identity_of_arn`]).
///
/// This crate's ONE reading of a request's `JobArn` as the job it addresses, so nothing
/// this service keys, stores or REPORTS per job can be taken from the ARN string one call
/// happened to spell that job with: the partition and the account an ARN was
/// addressed through identify no job, so two calls of one rollout that differ only there
/// address one job and must agree about it. Everything per-job derives from here —
/// [`trajectory_key`] and [`Trajectory::new`] for where a turn is stored, [`completion_id`]
/// and [`completion_envelope`] for what a served turn reports.
///
/// A value naming no `job` resource has no identity to key or report by and stands for
/// itself. That fallback is unreachable from the wire: `JobArn` is patterned
/// `^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:job/[a-zA-Z0-9_\-]+/[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`
/// on all four operations (`smithy_query(query="shape",shape="JobArn")`) and that constraint
/// is enforced at the boundary, so every value reaching a handler already names a `job`
/// resource carrying a `<category>/<name>` path.
///
/// Reading the identity is not a job resolution and guards no store: WHETHER a job of that
/// identity exists is a separate question, asked only by the calls that have to route the
/// request to the job ([`job_exists`], from [`serve_sampling_turn`]). The
/// rollout-lifecycle pair routes nothing and is served from this store's own records
/// whatever the directory holds ([`serve_rollout_trajectory`]), so the mark that
/// establishes a trajectory reaches the store under this identity for a job no create ever
/// minted.
#[must_use]
pub fn job_identity(job_arn: &str) -> &str {
    ::service_common::agentic_rft_jobs::job_identity_of_arn(job_arn).unwrap_or(job_arn)
}

/// How this service reports a `(JobArn, TrajectoryId)` pair it holds no trajectory for.
///
/// Built from the request's own trajectory id and the account the call is served for —
/// the one account every emulated service presents
/// ([`::engine::emulator_account_id`]).
#[must_use]
pub fn trajectory_not_found_message(trajectory_id: &str) -> String {
    format!(
        "Trajectory {trajectory_id} not found for account {}",
        ::engine::emulator_account_id()
    )
}

/// Per-service state for com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice. A handler reaches it through [`service_state`].
#[derive(Debug)]
pub struct ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState {
    /// Every trajectory this emulator has served a turn for, keyed by
    /// `(JobArn, TrajectoryId)`.
    pub trajectories: HashMap<TrajectoryKey, Trajectory>,
    /// How many payload bytes every captured turn of this store retains, summed over
    /// both the request and the response body of each turn.
    ///
    /// Maintained by [`Self::append_turn`], which is the only writer of a turn, and
    /// read through [`Self::retained_body_bytes`]; it is what makes
    /// [`MAX_RETAINED_BODY_BYTES`] a real ceiling rather than a comment.
    retained_body_bytes: usize,
}

impl Default for ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState {
    fn default() -> Self {
        Self {
            trajectories: HashMap::new(),
            retained_body_bytes: 0,
        }
    }
}

impl ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState {
    /// The trajectory the JOB `job_arn` resolves to holds under `trajectory_id`, if
    /// this emulator has one.
    #[must_use]
    pub fn trajectory(&self, job_arn: &str, trajectory_id: &str) -> Option<&Trajectory> {
        self.trajectories
            .get(&trajectory_key(job_arn, trajectory_id))
    }

    /// The trajectory the JOB `job_arn` resolves to holds under `trajectory_id`, for
    /// writing.
    pub fn trajectory_mut(
        &mut self,
        job_arn: &str,
        trajectory_id: &str,
    ) -> Option<&mut Trajectory> {
        self.trajectories
            .get_mut(&trajectory_key(job_arn, trajectory_id))
    }

    /// How many bytes of payload every captured turn of this store retains.
    #[must_use]
    pub const fn retained_body_bytes(&self) -> usize {
        self.retained_body_bytes
    }

    /// Whether this store admits the trajectory `key` stands for: the ONE statement of
    /// the store-bound admission rule, which BOTH creators of a trajectory record ask —
    /// a sampling call capturing a first turn ([`Self::append_turn`]) and a `failed`
    /// `CompleteRollout` sealing a rollout nothing sampled
    /// ([`serve_rollout_trajectory`]'s [`MissingTrajectory::Create`] arm).
    ///
    /// A pair this store already holds is admitted however full the store is, because
    /// serving it adds no record; a pair it holds NOTHING under consumes new capacity, so
    /// it is admitted only while the store holds fewer than [`MAX_TRAJECTORIES`] and
    /// otherwise answers the one refusal both creators report that bound with
    /// ([`TrajectoryBoundReached`]). Asked before anything is written, so the call it
    /// refuses leaves the store exactly as it was.
    pub fn admits_trajectory(&self, key: &TrajectoryKey) -> Result<(), TrajectoryBoundReached> {
        if self.trajectories.contains_key(key) || self.trajectories.len() < MAX_TRAJECTORIES {
            Ok(())
        } else {
            Err(TrajectoryBoundReached)
        }
    }

    /// Capture one turn on the trajectory `request` names, creating the
    /// trajectory when this is its first turn, and answer what was served for
    /// it.
    ///
    /// `respond` is handed the turn's index and answers the response body and
    /// its `Content-Type`, or [`ResponseBodyFailure`] when it could not render
    /// that body WHOLE; it runs BEFORE the turn is recorded, so what the
    /// caller is served and what the trajectory holds are the same bytes, and
    /// before the store-wide byte ceiling is checked, so the check can measure
    /// the whole turn it admits. It renders a body and writes nothing, so a turn
    /// refused after it ran leaves the store exactly as it was. The answer is
    /// the [`ServedTurn`] — the response alone, never a copy of the caller's own
    /// payload, which is retained exactly once.
    ///
    /// A body that could not be rendered whole captures NOTHING: there is no
    /// complete answer to serve, so a partial one is neither answered nor
    /// retained, and the caller is reported the failure
    /// ([`TurnNotCaptured::BodyNotRendered`]) instead of a success.
    ///
    /// `respond` runs while the store this method writes is LOCKED (the guard
    /// [`serve_sampling_turn`] takes), so it renders its bytes from what it was
    /// handed and must neither reach this store again ([`service_state`]) nor
    /// block.
    ///
    /// Refused — with nothing written — when the trajectory is already sealed
    /// ("no further turns will be appended to the trajectory") or when an
    /// emulator bound is reached, including the two BYTE bounds
    /// ([`MAX_TURN_BODY_BYTES`], [`MAX_RETAINED_BODY_BYTES`]) that keep the
    /// store's retained size from being the caller's choice.
    pub fn append_turn<F>(
        &mut self,
        request: &TurnRequest<'_>,
        respond: F,
    ) -> Result<ServedTurn, TurnNotCaptured>
    where
        F: FnOnce(usize) -> Result<(Vec<u8>, String), ResponseBodyFailure>,
    {
        // The job a call names is the job its caller is running under, created in the
        // SageMaker control plane and resolved by the handler against the shared job
        // directory before it gets here (`crate::state::job_exists`): the trajectory is
        // keyed by the JOB that resolution identifies and the request's trajectory id
        // (`trajectory_key`), and created on that pair's first turn.
        let key = trajectory_key(request.job_arn, request.trajectory_id);
        // The store's ONE admission rule for a record it holds nothing under, asked here
        // and by the sealing creator through the same accessor.
        self.admits_trajectory(&key)
            .map_err(|_bound| AppendRefusal::TrajectoryQuota)?;
        if let Some(existing) = self.trajectories.get(&key) {
            if existing.status != TrajectoryStatus::InProgress {
                return Err(AppendRefusal::Sealed {
                    status: existing.status,
                    completion_status: existing.completion_status,
                }
                .into());
            }
            if existing.turns.len() >= MAX_TURNS_PER_TRAJECTORY {
                return Err(AppendRefusal::TurnQuota.into());
            }
        }
        // The caller's payload is retained for the life of the process, so its
        // SIZE is bounded before anything is written: one body that is too big
        // to capture, and a turn that would pass the store-wide retained total,
        // are both refused here.
        let request_bytes = request.request_body.len();
        if request_bytes > MAX_TURN_BODY_BYTES {
            return Err(AppendRefusal::BodyTooLarge {
                bytes: request_bytes,
            }
            .into());
        }
        // The position the turn would take is what `respond` is handed, and it is
        // known before anything is written — the turns the trajectory already holds —
        // so the response half is rendered, and MEASURED, before the turn is admitted.
        let index = self
            .trajectories
            .get(&key)
            .map_or(0, |trajectory| trajectory.turns.len());
        // A response body the emulator could not render WHOLE is reported, never
        // served: the turn is not captured and nothing is written for it, so no
        // caller is answered a success for a body known to be incomplete and no
        // trajectory retains one.
        let (response_body, response_content_type) =
            respond(index).map_err(TurnNotCaptured::BodyNotRendered)?;
        // A captured turn retains BOTH halves, and both are what the counter below is
        // advanced by, so both are what the ceiling is measured against: a turn whose
        // request half alone would fit is still refused when the pair would pass the
        // ceiling, and nothing is written for it.
        let turn_bytes = request_bytes.saturating_add(response_body.len());
        let retained_before = self.retained_body_bytes;
        if retained_before.saturating_add(turn_bytes) > MAX_RETAINED_BODY_BYTES {
            return Err(AppendRefusal::RetainedBytesQuota {
                bytes: turn_bytes,
                retained: retained_before,
            }
            .into());
        }
        let served = ServedTurn {
            body: response_body.clone(),
            content_type: response_content_type.clone(),
            index,
        };
        let trajectory = self.trajectories.entry(key).or_insert_with(|| {
            Trajectory::new(request.job_arn, request.trajectory_id, request.at)
        });
        trajectory.turns.push(Turn {
            request_body: request.request_body.to_vec(),
            request_content_type: request.request_content_type(),
            response_body,
            response_content_type: Some(response_content_type),
            streamed: request.streamed,
            index,
            at: request.at,
        });
        trajectory.updated_at = request.at;
        self.retained_body_bytes = retained_before.saturating_add(turn_bytes);
        Ok(served)
    }
}

/// What one sampling call brings to a trajectory: which trajectory it is for,
/// the prompt it carries and the headers it labelled that prompt with, which
/// sampling operation served it, and when.
#[derive(Debug, Clone)]
pub struct TurnRequest<'a> {
    /// The job the rollout belongs to.
    pub job_arn: &'a str,
    /// The trajectory the turn is appended to.
    pub trajectory_id: &'a str,
    /// The raw inference request body.
    pub request_body: &'a [u8],
    /// The headers the sampling call arrived with, which is where everything a
    /// captured turn records about HOW the caller labelled its payload is read
    /// from ([`TurnRequest::request_content_type`]).
    pub headers: &'a ::http::HeaderMap,
    /// Whether `SampleWithResponseStream`, rather than `Sample`, serves it.
    pub streamed: bool,
    /// The instant the turn is served at.
    pub at: SystemTime,
}

impl TurnRequest<'_> {
    /// The `Content-Type` the caller labelled the request body with, when it
    /// sent one a header value can be read as text.
    ///
    /// Read HERE rather than at either handler: what a captured turn records
    /// about the request is the same for both sampling operations, so the read
    /// belongs to the one sampling path they share ([`serve_sampling_turn`]) and
    /// neither of them can drift from the other on how a turn of one trajectory
    /// labels its prompt.
    #[must_use]
    pub fn request_content_type(&self) -> Option<String> {
        self.headers
            .get(::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    }
}

/// What one captured turn served its caller: the response body and its
/// `Content-Type`, plus the turn's position in the trajectory.
///
/// The answer of
/// [`ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState::append_turn`].
/// Deliberately NOT the whole [`Turn`]: the caller's own payload is retained
/// once, in the store, and never copied back out into a response value.
#[derive(Debug, Clone)]
pub struct ServedTurn {
    /// The response body the turn was served with, byte for byte what the store
    /// holds for it.
    pub body: Vec<u8>,
    /// The `Content-Type` that body is served with.
    pub content_type: String,
    /// The turn's zero-based position in the trajectory.
    pub index: usize,
}

/// Why the emulator could not render the response body of a turn WHOLE, carrying
/// the sentence it is reported with.
///
/// Rendering the answer is the emulator's own work and no part of it is the
/// caller's choice, so a failure of it is not a refusal of the request: it is
/// reported as the calling operation's modelled server error
/// ([`SamplingRefusal::into_modelled_error`]), and the turn it was rendered for is
/// not captured. An incomplete body is never served and never retained — a client
/// that concatenates the chunks of a streamed completion would otherwise
/// reconstruct text with a piece missing, under a `usage` describing text the
/// stream did not deliver, and the stored turn would hold the same bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponseBodyFailure {
    message: String,
}

impl ResponseBodyFailure {
    /// A failure reported with `message`.
    #[must_use]
    pub const fn new(message: String) -> Self {
        Self { message }
    }

    /// The sentence this failure is reported with, consuming it.
    #[must_use]
    pub fn into_message(self) -> String {
        self.message
    }

    /// The sentence this failure is reported with.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// Why [`ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState::append_turn`]
/// captured no turn: the trajectory's own state or an emulator bound refused it, or
/// the response body it would have been served could not be rendered whole.
///
/// The two are different KINDS of answer — one is about the call, the other about
/// this emulator — and each sampling operation reports them through different
/// modelled errors, so they travel apart rather than as one worded sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnNotCaptured {
    /// The trajectory's state, or an emulator bound, refused the turn.
    Refused(AppendRefusal),
    /// The response body could not be rendered whole, so there was nothing
    /// complete to serve or to retain.
    BodyNotRendered(ResponseBodyFailure),
}

impl From<AppendRefusal> for TurnNotCaptured {
    fn from(refusal: AppendRefusal) -> Self {
        Self::Refused(refusal)
    }
}

impl From<ResponseBodyFailure> for TurnNotCaptured {
    fn from(failure: ResponseBodyFailure) -> Self {
        Self::BodyNotRendered(failure)
    }
}

/// Why [`ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState::append_turn`]
/// refused to capture a turn. Each sampling operation renders this as one of its
/// OWN modelled errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppendRefusal {
    /// `CompleteRollout` has already sealed the trajectory.
    Sealed {
        /// The lifecycle status it is sealed in.
        status: TrajectoryStatus,
        /// The terminal status it was sealed with.
        completion_status: Option<CompletionStatus>,
    },
    /// The payload is larger than [`MAX_TURN_BODY_BYTES`], so no single turn can
    /// retain it.
    BodyTooLarge {
        /// How many bytes the request carried.
        bytes: usize,
    },
    /// The trajectory already holds [`MAX_TURNS_PER_TRAJECTORY`] turns.
    TurnQuota,
    /// The store already holds [`MAX_TRAJECTORIES`] trajectories.
    TrajectoryQuota,
    /// Capturing the turn would pass [`MAX_RETAINED_BODY_BYTES`], the store-wide
    /// ceiling on retained payload.
    RetainedBytesQuota {
        /// How many bytes capturing the turn would retain, summed over both of its
        /// halves — the quantity the ceiling is measured against.
        bytes: usize,
        /// How many bytes the store already retains for the turns it holds.
        retained: usize,
    },
}

impl AppendRefusal {
    /// The sentence this refusal is reported with, naming the trajectory and
    /// what about its state stops the turn being captured.
    #[must_use]
    pub fn message(self, trajectory_id: &str) -> String {
        match self {
            Self::Sealed {
                status,
                completion_status,
            } => {
                let sealed_with = completion_status.map_or_else(
                    || String::from("completed"),
                    |status| format!("completed with Status {}", status.as_str()),
                );
                format!(
                    "Trajectory {trajectory_id} is {sealed_with} and is in {} status; no further \
                     turns can be appended to a completed trajectory.",
                    status.as_str()
                )
            }
            Self::BodyTooLarge { bytes } => format!(
                "Body carries {bytes} byte(s), more than the {MAX_TURN_BODY_BYTES} bytes one \
                 captured turn of trajectory {trajectory_id} can hold."
            ),
            Self::TurnQuota => format!(
                "Trajectory {trajectory_id} already holds the maximum of \
                 {MAX_TURNS_PER_TRAJECTORY} turns."
            ),
            Self::TrajectoryQuota => trajectory_bound_message(trajectory_id),
            Self::RetainedBytesQuota { bytes, retained } => format!(
                "Capturing a turn of {bytes} byte(s) would take this emulator past the maximum of \
                 {MAX_RETAINED_BODY_BYTES} bytes of captured payload it retains, of which \
                 {retained} byte(s) are already retained, so no further turn can be appended to \
                 trajectory {trajectory_id}."
            ),
        }
    }

    /// Whether the refusal is a quota being reached — reported as the modelled
    /// `ServiceQuotaExceededException` — rather than a request that conflicts
    /// with the trajectory's state or carries too much to capture.
    ///
    /// `BodyTooLarge` is deliberately NOT one: it is a property of the request the
    /// caller sent, so it is refused as invalid rather than as a quota.
    #[must_use]
    pub const fn is_quota(self) -> bool {
        matches!(
            self,
            Self::TurnQuota | Self::TrajectoryQuota | Self::RetainedBytesQuota { .. }
        )
    }
}

/// How this emulator reports a trajectory it cannot create because the store already
/// holds [`MAX_TRAJECTORIES`].
///
/// The ONE wording of that bound: a trajectory is created either by a sampling call
/// capturing its first turn or by `CompleteRollout` sealing a rollout that was never
/// sampled, and both are refused with this sentence when the store is full — because both
/// ask the one admission rule
/// ([`ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState::admits_trajectory`])
/// and report what it answers them ([`TrajectoryBoundReached`]).
#[must_use]
pub fn trajectory_bound_message(trajectory_id: &str) -> String {
    format!(
        "This emulator already holds the maximum of {MAX_TRAJECTORIES} trajectories, so \
         trajectory {trajectory_id} cannot be created."
    )
}

/// What the store answers a creator asking to admit a pair it holds nothing under while it
/// already holds [`MAX_TRAJECTORIES`]
/// ([`ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState::admits_trajectory`]).
///
/// It carries nothing, because the bound is a property of the store and of no value the
/// caller sent: all a creator needs of it is the sentence to report for the trajectory it
/// could not create ([`Self::message`]) and which class of its own modelled errors reports
/// it — the quota one, as both creators do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrajectoryBoundReached;

impl TrajectoryBoundReached {
    /// The sentence this bound is reported with for `trajectory_id`
    /// ([`trajectory_bound_message`]).
    #[must_use]
    pub fn message(self, trajectory_id: &str) -> String {
        trajectory_bound_message(trajectory_id)
    }
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine — which is what
/// [`require_service_state`] does, so no operation of this crate writes that branch itself.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState>)
}

/// The sentence a call is reported with when this service is mounted on an engine that
/// holds no state store at all, and so holds nothing this data plane could serve the call
/// from.
///
/// It names the emulator rather than anything the request carried, because the condition
/// is a property of how the service was mounted and of no value the caller sent.
pub const NO_STATE_STORE_MESSAGE: &str = "the AgenticRFT runtime emulator has no state store";

/// This service's store, or the calling operation's OWN modelled `InternalServiceError`
/// carrying [`NO_STATE_STORE_MESSAGE`]: the one way an operation of this crate reaches
/// [`service_state`].
///
/// The branch itself lives HERE, beside the lookup that decides it, so an operation hands
/// this its `InternalServiceError` constructor and names nothing but its own enum — no two
/// of them can come to report a store that answers nothing through a different error or
/// with a different sentence, which is exactly what four copies of the branch left open.
/// `InternalServiceError` is the server error every operation of this model binds
/// (`smithy_query(query="digest")`), at its modelled 500.
pub fn require_service_state<Eng, E>(
    engine: &Eng,
    internal_service_error: impl FnOnce(String) -> E,
) -> Result<
    ::engine::ServiceState<ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState>,
    E,
>
where
    Eng: Send + Sync + 'static,
{
    service_state(engine)
        .ok_or_else(|| internal_service_error(NO_STATE_STORE_MESSAGE.to_string()))
}

/// The SHARED job directory in the shared engine: call it with a handler's
/// `&*self.engine`.
///
/// A job is created in the SageMaker control plane and this is its data plane: a request
/// here names a job by ARN in a header and carries no job definition, and this model
/// binds no operation that creates one. So the directory the control plane writes when it
/// mints a job ([`::service_common::agentic_rft_jobs::JobDirectory`]) is the only place a
/// `JobArn` can be resolved against. The engine keys state by TYPE, so a copy of its own
/// inside this service's state would be invisible to the writer.
///
/// `None` only when this service is mounted on an engine that holds no state at all,
/// which is the same condition [`service_state`] answers `None` for: a handler answers it
/// with a modelled server error, never with a fresh engine.
pub fn job_directory<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<::service_common::agentic_rft_jobs::JobDirectory>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<::service_common::agentic_rft_jobs::JobDirectory>)
}

/// Whether `job_arn` names a job the SageMaker control plane created.
///
/// This is the ONE job resolution this data plane performs, so no two of its operations
/// can disagree about whether an ARN denotes a job: a job exists only because a create
/// minted one, and this API has no call that creates one. An engine holding no directory
/// at all holds no job either, so nothing resolves.
pub fn job_exists<Eng: Send + Sync + 'static>(engine: &Eng, job_arn: &str) -> bool {
    job_directory(engine)
        .is_some_and(|directory| directory.lock().get_by_arn(job_arn).is_some())
}

/// How this service reports a `JobArn` that names no job of this account.
///
/// Built from the request's own `JobArn`: the ARN the caller asked to be routed to is
/// what the sentence names, so the refusal says which value could not be resolved.
///
/// WHICH modelled error carries this sentence is not a choice between the members of an
/// error set. Every operation of this model binds both `ValidationException` (400) and
/// `ResourceNotFoundException` (404) (`smithy_query(query="digest")`), and an error set
/// states what an operation MAY answer, never which member answers which condition; what
/// decides that is the answer the service serves for the condition. For a well-formed
/// `JobArn` no job was ever created for, the recorded answer of the sampling pair is the
/// 400 carrying this sentence, so that is the class it is reported through (the `Invalid`
/// class of [`SamplingRefusal`], from [`serve_sampling_turn`]; the recorded sentence
/// itself is pinned by `tests/all/job_resolution.rs`). The 404 those two operations also
/// declare is left to the condition the rollout-lifecycle pair reports it for — the
/// absence of the TRAJECTORY they are served by ([`trajectory_not_found_message`], the
/// `NotFound` class of [`RolloutRefusal`]) — so the two
/// families answer "the resource this request names is not here" through different
/// modelled errors because they are not reporting the same resource.
#[must_use]
pub fn job_not_found_message(job_arn: &str) -> String {
    format!("Could not find job with jobArn {job_arn}")
}

// ---------------------------------------------------------------------------
// How a call ADDRESSES the job, before anything it names is resolved
// ---------------------------------------------------------------------------

/// The Region a call is served in when its request names none.
///
/// A request reaching this data plane carries the Region it addressed in its SigV4
/// credential scope ([`serving_region`]); one signed with no scope at all addressed no
/// Region, and this is the Region the emulator then serves it in — the same default the
/// framework signs its own URLs in.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The Region this call is served in: the Region of the SigV4 credential scope the request
/// was signed under, or [`DEFAULT_REGION`] when it carries no scope or one whose Region is
/// not a Region label.
///
/// The scope is parsed by the framework's own single source of it
/// (`emulator_server::sigv4_credential_scope`), so this crate holds no second parse, and
/// the Region it reports is the one the CALLER addressed — which is what an input ARN of
/// this service has to agree with ([`unservable_job_arn_message`]).
#[must_use]
pub fn serving_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map(|scope| scope.region)
        .and_then(|region| {
            ::service_common::arn::region_label(region.as_str()).map(str::to_string)
        })
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The refusal a request's `JobArn` gets for the way it names a job, or `None` when the
/// ARN is one this data plane can serve a call for.
///
/// Three rules, all about the VALUE the request carries and about nothing it resolves to,
/// so all three are decided before the job, the trajectory or anything else the request
/// names is looked up, and all three are the same for every operation of this data plane:
/// the ARN's partition, the Region it is addressed to, and the job category its resource
/// path names. They live with the rest of what this service decides about the REQUEST
/// rather than here ([`crate::service::job_arn_scope`], which states each rule and the
/// sentence it is refused with); this is the seam the two shared resolutions both
/// operation families are served by ([`serve_sampling_turn`], [`serve_rollout_trajectory`])
/// apply them through, so no operation can be served for an ARN this endpoint does not
/// answer for.
///
/// The ARN's own syntax is not re-checked: `JobArn`'s `@pattern` is enforced at the
/// boundary before a handler runs, so a value reaching this is already an ARN of this
/// service naming a `job` resource.
#[must_use]
pub fn unservable_job_arn_message(job_arn: &str, region: &str) -> Option<String> {
    crate::service::job_arn_scope::refusal(job_arn, region)
}

// ---------------------------------------------------------------------------
// The rollout-lifecycle call, once
// ---------------------------------------------------------------------------

/// What the shared rollout resolution owes a resolved pair this store holds no
/// trajectory under.
///
/// Which of the two a call gets follows from what the operation DOES: one that
/// reports or scores a trajectory can only be served by a record that already
/// exists, while one whose own effect is to establish the trajectory's terminal
/// status is the call that brings the record into being.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingTrajectory {
    /// Refuse the call as a pair naming no trajectory
    /// ([`trajectory_not_found_message`]).
    Refuse,
    /// Create the record under the pair, in progress, and hand it to `apply` under
    /// the same lock — so the transition `apply` makes and the creation it is made
    /// on are one atomic step and, of any number of simultaneous calls, exactly one
    /// finds a trajectory its transition is admitted from.
    Create,
}

impl MissingTrajectory {
    /// What a `CompleteRollout` sealing a pair with `status` owes a pair this store holds
    /// no trajectory under.
    ///
    /// The two terminal statuses say different things about the rollout, so they need
    /// different records to be served by: `failed` is "Trajectory failed; terminal state,
    /// no further processing" — a rollout that failed before it captured anything is the
    /// normal case of it, so the mark itself is what establishes the trajectory and its
    /// terminal status — while `ready` is "Trajectory completed successfully; sealed and
    /// eligible for reward submission", which is a claim ABOUT a rollout that ran, so it
    /// is served only by a trajectory this service already holds and is otherwise reported
    /// absent for the account ([`trajectory_not_found_message`]).
    #[must_use]
    pub const fn for_seal(status: CompletionStatus) -> Self {
        match status {
            CompletionStatus::Failed => Self::Create,
            CompletionStatus::Ready => Self::Refuse,
        }
    }
}

/// Why a rollout-lifecycle call was not served by the shared resolution, in the only
/// terms the two rollout operations differ on when they report it: WHICH class of their
/// modelled errors answers it, and the sentence to report.
///
/// Each operation renders this as one of its OWN modelled errors — a bound as its
/// `ServiceQuotaExceededException`, a request this service will not accept as its
/// `ValidationException`, a pair naming no trajectory as its `ResourceNotFoundException`
/// — through [`RolloutRefusal::into_modelled_error`], the one place that branch is
/// written, so only the error enum is named at the handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolloutRefusal {
    message: String,
    kind: RolloutRefusalKind,
}

/// WHICH class of a rollout operation's modelled errors a [`RolloutRefusal`] is answered
/// through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RolloutRefusalKind {
    /// The request itself is one this service will not accept.
    Invalid,
    /// The pair names no trajectory this call can be served by.
    NotFound,
    /// An emulator bound was reached.
    Quota,
}

impl RolloutRefusal {
    /// A request this service will not accept, whatever it names.
    fn invalid(message: String) -> Self {
        Self {
            message,
            kind: RolloutRefusalKind::Invalid,
        }
    }

    /// A pair that names no trajectory this call can be served by.
    fn not_found(message: String) -> Self {
        Self {
            message,
            kind: RolloutRefusalKind::NotFound,
        }
    }

    /// A refusal because an emulator bound was reached.
    fn quota(message: String) -> Self {
        Self {
            message,
            kind: RolloutRefusalKind::Quota,
        }
    }

    /// Whether a bound was reached, rather than the pair naming no trajectory.
    #[must_use]
    pub const fn is_quota(&self) -> bool {
        matches!(self.kind, RolloutRefusalKind::Quota)
    }

    /// Whether the request itself is what was refused, rather than anything it names.
    #[must_use]
    pub const fn is_invalid(&self) -> bool {
        matches!(self.kind, RolloutRefusalKind::Invalid)
    }

    /// The sentence this refusal is reported with, consuming the refusal.
    #[must_use]
    pub fn into_message(self) -> String {
        self.message
    }

    /// Report this refusal as one of the calling operation's OWN modelled errors: a
    /// bound through `quota`, a request this service will not accept through `invalid`,
    /// anything else through `not_found`, each handed the sentence to report.
    #[must_use]
    pub fn into_modelled_error<E>(
        self,
        quota: impl FnOnce(String) -> E,
        invalid: impl FnOnce(String) -> E,
        not_found: impl FnOnce(String) -> E,
    ) -> E {
        match self.kind {
            RolloutRefusalKind::Quota => quota(self.message),
            RolloutRefusalKind::Invalid => invalid(self.message),
            RolloutRefusalKind::NotFound => not_found(self.message),
        }
    }
}

/// Resolve the `(JobArn, TrajectoryId)` pair one rollout-lifecycle call carries and hand
/// the stored trajectory to `apply`, or answer the refusal the call gets.
///
/// `CompleteRollout` and `UpdateReward` reach the SAME state through this, so neither can
/// drift from the other on which calls are refused, in which order, or with which
/// sentence: HOW the call addressed the job is settled first, before the store is locked
/// and before anything the request names is looked up
/// ([`unservable_job_arn_message`] — a `JobArn` naming another Region addresses an
/// endpoint this call did not reach, and one naming an unknown job category names no job
/// of any), then the calling operation's own request checks are taken
/// (`own_request_checks`), and only then is the pair looked up in this service's
/// own map. The job itself is NOT resolved here: a rollout-lifecycle call routes no turn to
/// a model session and carries no inference, it moves the lifecycle status of a trajectory
/// this service owns, which is why the only absence it reports is the trajectory's and is
/// reported for the ACCOUNT the call is served for ([`trajectory_not_found_message`]).
///
/// `own_request_checks` is where a refusal an operation makes up ITSELF — one about the
/// request's own values that the model does not state, so the validating walk in front of
/// the handler cannot take it — is answered from, and it answers the sentence or `None`.
/// It is called AFTER the scope decision, which is what keeps one invented check from
/// pre-empting the fact a caller that addressed the wrong partition, Region or job
/// category has to be told; a refusal the MODEL requires of the request's own values is
/// not taken here at all, being answered before any handler of this service runs
/// (`crate::service::InModelledEnvelope`), which is what puts it ahead of the scope
/// decision instead.
///
/// What a pair the store holds nothing under owes the caller is the calling operation's to
/// state ([`MissingTrajectory`]): a call that scores a trajectory, or one that claims a
/// rollout ran, is refused with the sentence an id that was never sampled gets, while the
/// call whose own effect establishes the trajectory's terminal status creates the record
/// here, under the lock the transition is applied in, and is bounded by the store's own
/// ceiling on trajectories (the one admission rule both creators of a trajectory ask,
/// [`ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState::admits_trajectory`],
/// reported as a quota). What is left to each of them is what genuinely differs:
/// the modelled error constructor a refusal is reported through, the request checks that
/// operation owns, and what it does to the trajectory once it has it.
///
/// `apply` is handed the trajectory for writing and the instant the call is served
/// at, so both operations stamp one clock reading taken before the lock, and answers
/// whatever that operation owes its caller — including its own refusal, which is why the
/// answer is nested: the outer `Err` is the shared resolution's, the inner value
/// is the operation's own.
pub fn serve_rollout_trajectory<T, F>(
    state: &::engine::ServiceState<ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState>,
    region: &str,
    job_arn: &str,
    trajectory_id: &str,
    missing: MissingTrajectory,
    own_request_checks: impl FnOnce() -> Option<String>,
    apply: F,
) -> Result<T, RolloutRefusal>
where
    F: FnOnce(&mut Trajectory, SystemTime) -> T,
{
    if let Some(message) = unservable_job_arn_message(job_arn, region) {
        return Err(RolloutRefusal::invalid(message));
    }
    // The calling operation's OWN request checks — the ones this service makes about the
    // request's values that the model does not state — are taken from HERE, which is the
    // one position they can be taken from: after the scope of the ARN, because a request
    // the model admits owes no refusal about its own values and the scope of the ARN it
    // carries is then the answer, and before the store is locked, because they are about
    // the request alone and so cannot depend on anything it names.
    if let Some(message) = own_request_checks() {
        return Err(RolloutRefusal::invalid(message));
    }
    let now = SystemTime::now();
    let mut guard = state.lock();
    let trajectory = match missing {
        MissingTrajectory::Refuse => {
            let Some(trajectory) = guard.trajectory_mut(job_arn, trajectory_id) else {
                return Err(RolloutRefusal::not_found(trajectory_not_found_message(
                    trajectory_id,
                )));
            };
            trajectory
        }
        MissingTrajectory::Create => {
            let key = trajectory_key(job_arn, trajectory_id);
            // The store's ONE admission rule for a record it holds nothing under, the
            // same accessor the sampling creator asks: a pair the store already holds
            // consumes no capacity, and the rule is applied before anything is written,
            // so a refused mark leaves the store exactly as it was.
            guard
                .admits_trajectory(&key)
                .map_err(|bound| RolloutRefusal::quota(bound.message(trajectory_id)))?;
            guard
                .trajectories
                .entry(key)
                .or_insert_with(|| Trajectory::new(job_arn, trajectory_id, now))
        }
    };
    Ok(apply(trajectory, now))
}

// ---------------------------------------------------------------------------
// The sampling call, once
// ---------------------------------------------------------------------------

/// How a sampling call whose `Body` carries no inference request is reported: the
/// modelled `@required` violation of that member, worded by the one place this service
/// words a broken constraint ([`crate::service::required_payload`]).
///
/// `Body` is `@required` and `@httpPayload`, so the whole request body IS the member's
/// value and a request carrying no body carries no member: the layer in front of every
/// operation refuses such a call before any handler runs. This states the same
/// requirement for a call that reaches this path without a payload, with the same
/// sentence and from the same position in the order — ahead of every rule about what the
/// request addresses or names — so one requirement cannot be worded two ways and cannot
/// be answered in two orders either.
#[must_use]
pub fn empty_body_message() -> String {
    crate::service::required_payload::absent_payload_message()
}

/// Why a sampling call was not served, in the only terms the two sampling
/// operations differ on when they report it: WHICH class of their modelled
/// errors the answer belongs to, and the sentence to report.
///
/// Each operation renders this as one of its OWN modelled errors — a quota as
/// its `ServiceQuotaExceededException`, a call this emulator could not serve as
/// its `InternalServiceError`, anything else as its `ValidationException` —
/// through [`SamplingRefusal::into_modelled_error`], the
/// one place that branch is written: the decision lives here, beside the value it
/// reads, and only the error enum is named at the handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SamplingRefusal {
    message: String,
    kind: SamplingRefusalKind,
}

/// Which class of a sampling operation's modelled errors a [`SamplingRefusal`]
/// belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SamplingRefusalKind {
    /// The request itself, or what it conflicts with.
    Invalid,
    /// A bound was reached.
    Quota,
    /// This EMULATOR could not serve the call; nothing about the request is wrong.
    Internal,
}

impl SamplingRefusal {
    /// A refusal of the request itself, or of what it conflicts with.
    fn invalid(message: String) -> Self {
        Self {
            message,
            kind: SamplingRefusalKind::Invalid,
        }
    }

    /// A refusal because a bound was reached.
    fn quota(message: String) -> Self {
        Self {
            message,
            kind: SamplingRefusalKind::Quota,
        }
    }

    /// A call this emulator could not serve — a failure of the server, not of the
    /// request.
    fn internal(message: String) -> Self {
        Self {
            message,
            kind: SamplingRefusalKind::Internal,
        }
    }

    /// Whether a quota was reached, rather than the request being invalid or
    /// conflicting with the trajectory's state.
    #[must_use]
    pub const fn is_quota(&self) -> bool {
        matches!(self.kind, SamplingRefusalKind::Quota)
    }

    /// Whether this is a failure of the EMULATOR rather than anything about the
    /// request, which is what makes it a server error.
    #[must_use]
    pub const fn is_internal(&self) -> bool {
        matches!(self.kind, SamplingRefusalKind::Internal)
    }

    /// The sentence this refusal is reported with, consuming the refusal.
    #[must_use]
    pub fn into_message(self) -> String {
        self.message
    }

    /// Report this refusal as one of the calling operation's OWN modelled
    /// errors: a quota through `quota`, a call this emulator could not serve
    /// through `internal`, anything else through `invalid`, each handed the
    /// sentence to report.
    ///
    /// The branch itself lives HERE, beside the value that decides it, so a
    /// sampling operation hands this its error constructors and names
    /// nothing but its own enum — none of them can come to report a
    /// non-quota refusal as something else, or a failure of this emulator as a
    /// bad request, while this module still owns which refusal is which.
    #[must_use]
    pub fn into_modelled_error<E>(
        self,
        quota: impl FnOnce(String) -> E,
        invalid: impl FnOnce(String) -> E,
        internal: impl FnOnce(String) -> E,
    ) -> E {
        match self.kind {
            SamplingRefusalKind::Quota => quota(self.message),
            SamplingRefusalKind::Invalid => invalid(self.message),
            SamplingRefusalKind::Internal => internal(self.message),
        }
    }
}

/// Serve one sampling call: the pre-flight and the capture that `Sample` and
/// `SampleWithResponseStream` share, answering what was served or why it was
/// refused, or why this emulator could not serve it.
///
/// The two operations reach the SAME state through this, so one trajectory can
/// mix turns served by either of them and neither can drift from the other on
/// which calls are refused, in which order, or with which sentence. What is
/// left to each of them is what genuinely differs: the response body it renders
/// (`respond`), the `Content-Type` that body carries, the `streamed` flag the
/// captured turn records, and the modelled error enum it reports a
/// [`SamplingRefusal`] through. Everything a captured turn records about the
/// REQUEST — including the `Content-Type` the caller labelled its payload with
/// ([`TurnRequest::request_content_type`]) — is derived here, from the request
/// this path is handed.
///
/// In order: a request carrying no inference request payload is refused FIRST,
/// because the payload is a member the model itself requires and a request the
/// model would not admit is answered about its own values before the service
/// decides anything about what the request addresses — which is the position the
/// layer in front of every operation answers that same requirement from
/// ([`crate::service::required_payload`]), so the sentence a caller gets for it
/// does not depend on which of the two read the request. Then HOW the call
/// addressed the job is settled, because that is a property of the request alone
/// and of nothing it names ([`unservable_job_arn_message`]); then the `JobArn` is
/// resolved, because it names
/// the job the turn belongs to, created in the SageMaker control plane — this
/// service's model binds no operation that creates, lists or deletes one, so the
/// job is resolved against the directory that control plane writes
/// ([`job_exists`]). The member's modelled constraints (`@length` 1..256 and the
/// ARN `@pattern`) are already enforced by the time a handler runs, and they
/// admit any partition, region, account and job name: an ARN no create ever
/// minted is well formed and still names no job, so the request cannot be routed
/// to a model session and is refused rather than served an inference. Only then
/// is the turn captured, with
/// [`ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState::append_turn`]
/// refusing it — writing nothing — on the trajectory's own state and the
/// emulator's bounds.
///
/// A `respond` that could not render the whole body is the one answer here that is
/// about this EMULATOR rather than about the call
/// ([`TurnNotCaptured::BodyNotRendered`]): it captures nothing and is reported as
/// the calling operation's modelled server error, so an incomplete body is never
/// answered as a success.
pub fn serve_sampling_turn<Eng, F>(
    engine: &Eng,
    state: &::engine::ServiceState<ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState>,
    region: &str,
    request: &TurnRequest<'_>,
    respond: F,
) -> Result<ServedTurn, SamplingRefusal>
where
    Eng: Send + Sync + 'static,
    F: FnOnce(usize) -> Result<(Vec<u8>, String), ResponseBodyFailure>,
{
    if request.request_body.is_empty() {
        return Err(SamplingRefusal::invalid(empty_body_message()));
    }
    if let Some(message) = unservable_job_arn_message(request.job_arn, region) {
        return Err(SamplingRefusal::invalid(message));
    }
    // The job the turn would be routed to does not exist. Nothing the request carries is
    // wrong, and which modelled error reports that is stated where the sentence is worded
    // (`job_not_found_message`): the class the service's recorded answer to a
    // well-formed `JobArn` no job was created for carries, which is this pair's
    // `ValidationException` and not the `ResourceNotFoundException` the rollout pair
    // reports ITS resource, the trajectory, absent through.
    if !job_exists(engine, request.job_arn) {
        return Err(SamplingRefusal::invalid(job_not_found_message(
            request.job_arn,
        )));
    }
    state
        .lock()
        .append_turn(request, respond)
        .map_err(|not_captured| match not_captured {
            TurnNotCaptured::Refused(refusal) => {
                let message = refusal.message(request.trajectory_id);
                if refusal.is_quota() {
                    SamplingRefusal::quota(message)
                } else {
                    // Neither sampling operation models a `ConflictException`, so a
                    // request that conflicts with the trajectory's sealed state is
                    // refused with the client error they do model.
                    SamplingRefusal::invalid(message)
                }
            }
            // Nothing the caller sent decides this one: the emulator undertook to
            // serve a body and could not render it whole, which is the server's
            // failure and is reported as one.
            TurnNotCaptured::BodyNotRendered(failure) => {
                SamplingRefusal::internal(failure.into_message())
            }
        })
}

// ---------------------------------------------------------------------------
// Inference bodies
// ---------------------------------------------------------------------------

/// The field names an OpenAI-compatible inference request body carries prompt
/// text under.
///
/// Source: the OpenAI API request bodies this service's `Body` member is
/// documented to be in ("The raw inference request body in OpenAI-compatible
/// JSON format") — chat completions bind their text to
/// `messages[].content` (a string, or `content[].text` blocks), the
/// completions endpoint to `prompt`, and the responses/embeddings endpoints to
/// `input`.
pub const PROMPT_TEXT_FIELDS: [&str; 4] = ["content", "prompt", "input", "text"];

/// How deep the prompt-text walk descends before it stops, so a deeply nested
/// request body cannot drive unbounded recursion.
const MAX_BODY_DEPTH: usize = 32;

/// Every string the body binds under a [`PROMPT_TEXT_FIELDS`] name, joined by
/// newlines in key order.
fn prompt_text_of_json(value: &serde_json::Value) -> String {
    fn walk(value: &serde_json::Value, field: Option<&str>, depth: usize, out: &mut Vec<String>) {
        if depth > MAX_BODY_DEPTH {
            return;
        }
        match value {
            serde_json::Value::String(text) => {
                if field.is_some_and(|name| PROMPT_TEXT_FIELDS.contains(&name)) {
                    out.push(text.clone());
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    walk(item, field, depth + 1, out);
                }
            }
            serde_json::Value::Object(members) => {
                for (name, member) in members {
                    walk(member, Some(name.as_str()), depth + 1, out);
                }
            }
            _ => {}
        }
    }
    let mut parts = Vec::new();
    walk(value, None, 0, &mut parts);
    parts.join("\n")
}

/// The prompt text an inference request body carries.
///
/// A JSON body contributes the strings it binds under a prompt-bearing field
/// name; a body that is not JSON, or that binds no such field, contributes its
/// own bytes as text, so no request is counted as zero tokens just because this
/// emulator does not know the field it used.
#[must_use]
pub fn prompt_text_of_body(body: &[u8]) -> String {
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) {
        let text = prompt_text_of_json(&value);
        if !text.trim().is_empty() {
            return text;
        }
    }
    String::from_utf8_lossy(body).into_owned()
}

/// How many tokens `text` is, counted as whitespace-separated pieces.
///
/// An approximation this emulator computes itself — no tokenizer of any model
/// family runs here — so it is the same count for the same text on every call,
/// which is what makes a reported `usage` reproducible.
#[must_use]
pub fn count_text_tokens(text: &str) -> u64 {
    u64::try_from(text.split_whitespace().count()).unwrap_or(u64::MAX)
}

/// The opaque, stable id of one turn's completion.
///
/// Derived from the trajectory's identity — the JOB the call resolves to and the
/// trajectory id, the pair the turn is stored under ([`trajectory_key`]) — and the
/// turn's position, so the same turn always reports the same id however its call
/// addressed the job, and two different turns do not collide. It is not a random
/// value: nothing about it changes between reads.
#[must_use]
pub fn completion_id(job_arn: &str, trajectory_id: &str, index: usize) -> String {
    let (job, trajectory_id) = trajectory_key(job_arn, trajectory_id);
    let mut hasher = sha2::Sha256::new();
    hasher.update(job.as_bytes());
    hasher.update([0u8]);
    hasher.update(trajectory_id.as_bytes());
    hasher.update([0u8]);
    hasher.update(index.to_be_bytes());
    format!("chatcmpl-{}", hex::encode(&hasher.finalize()[..12]))
}

/// The assistant text a turn of this emulator answers with.
///
/// No language model runs in this emulator, so this says so, and carries only
/// facts about the turn that was actually served: which turn of the trajectory
/// it is and how many tokens of prompt it carried. It is never the request's
/// own text echoed back as if it had been generated.
#[must_use]
pub fn emulated_turn_text(turn_number: usize, prompt_tokens: u64) -> String {
    format!(
        "No language model runs in this SageMaker AgenticRFT runtime emulator, so no text was \
         generated for turn {turn_number} of this trajectory. The prompt carried {prompt_tokens} \
         token(s) and the turn has been captured on the trajectory."
    )
}

/// The `object` an OpenAI-compatible chat-completions response names itself with,
/// and the one a single chunk of a streamed completion names itself with.
const COMPLETION_OBJECT: &str = "chat.completion";
const COMPLETION_CHUNK_OBJECT: &str = "chat.completion.chunk";

/// The role the assistant's own text is attributed to, and the reason a completion
/// that ran to its end finished for — both per the OpenAI chat-completions objects
/// this service's `Body` members are documented to carry.
const ASSISTANT_ROLE: &str = "assistant";
const FINISH_REASON_STOP: &str = "stop";

/// What one captured turn's completion reports, derived once for EITHER framing.
///
/// The one document `Sample` answers with and the successive chunks
/// `SampleWithResponseStream` delivers report the same facts about the same turn, so
/// they are derived here once and neither framing can report a different turn from the
/// other.
///
/// Both of the per-job values — the turn's `id` and the `model` that served it — are
/// derived from the JOB the call resolves to ([`job_identity`]), never from the ARN
/// string the request addressed that job through, so every retained turn of ONE
/// trajectory reports one job, whichever partition or account its own call
/// spelled the ARN with. No language model runs here ([`emulated_turn_text`]), so the
/// job the turn was routed to is what `model` reports.
#[derive(Debug, Clone)]
struct TurnCompletion {
    /// The turn's opaque, stable id ([`completion_id`]).
    id: String,
    /// The job the turn was routed to, which is what `model` reports.
    model: String,
    /// `created`, in whole seconds since the epoch, as the OpenAI objects carry it.
    created_secs: u64,
    /// The assistant text the turn answers with ([`emulated_turn_text`]).
    text: String,
    /// How many tokens the prompt carried, and how many the answer does.
    prompt_tokens: u64,
    completion_tokens: u64,
}

/// What the turn at `index` of the trajectory `(job_arn, trajectory_id)` names reports
/// for the prompt it was served.
fn turn_completion(
    job_arn: &str,
    trajectory_id: &str,
    index: usize,
    prompt: &[u8],
    created: SystemTime,
) -> TurnCompletion {
    let prompt_tokens = count_text_tokens(&prompt_text_of_body(prompt));
    let text = emulated_turn_text(index + 1, prompt_tokens);
    let completion_tokens = count_text_tokens(&text);
    TurnCompletion {
        id: completion_id(job_arn, trajectory_id, index),
        model: job_identity(job_arn).to_string(),
        created_secs: created
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs()),
        text,
        prompt_tokens,
        completion_tokens,
    }
}

impl TurnCompletion {
    /// One document of either framing: the turn's own identity, the `object` the
    /// framing names, the single `choices` entry this document carries and the `usage`
    /// it reports — `null` on a chunk that reports none, which is where an
    /// OpenAI-compatible stream carries the member before the totals are known.
    fn document(
        &self,
        object: &str,
        choice: serde_json::Value,
        usage: serde_json::Value,
    ) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "object": object,
            "created": self.created_secs,
            "model": self.model,
            "choices": [choice],
            "usage": usage,
        })
    }

    /// The token totals the turn reports once its whole answer is known.
    fn usage(&self) -> serde_json::Value {
        serde_json::json!({
            "prompt_tokens": self.prompt_tokens,
            "completion_tokens": self.completion_tokens,
            "total_tokens": self.prompt_tokens + self.completion_tokens,
        })
    }
}

/// The OpenAI-compatible chat-completion envelope for one captured turn.
///
/// Shape per the OpenAI chat-completions response object, which is the format
/// this service's `Body` members are documented to carry: `id`, `object`,
/// `created`, `model`, `choices[].message`, `choices[].finish_reason` and
/// `usage`. The facts it reports about the turn are [`TurnCompletion`]'s.
#[must_use]
pub fn completion_envelope(
    job_arn: &str,
    trajectory_id: &str,
    index: usize,
    prompt: &[u8],
    created: SystemTime,
) -> serde_json::Value {
    let completion = turn_completion(job_arn, trajectory_id, index, prompt, created);
    completion.document(
        COMPLETION_OBJECT,
        serde_json::json!({
            "index": 0,
            "message": { "role": ASSISTANT_ROLE, "content": completion.text },
            "finish_reason": FINISH_REASON_STOP,
        }),
        completion.usage(),
    )
}

/// The pieces one text is DELIVERED in, one per token [`count_text_tokens`] counts.
///
/// Each piece carries its token and the whitespace that follows it (the first also
/// whatever precedes it), so the pieces concatenate back into the text byte for byte and
/// there is exactly one of them per counted token, whatever whitespace the text uses —
/// the invariant the streamed framing's "one chunk per token" rests on.
fn text_chunks(text: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = Vec::new();
    let mut in_token = false;
    for (at, character) in text.char_indices() {
        if character.is_whitespace() {
            in_token = false;
        } else if !in_token {
            in_token = true;
            starts.push(at);
        }
    }
    // The first piece reaches back to the start of the text, so nothing is dropped.
    if let Some(first) = starts.first_mut() {
        *first = 0;
    }
    let mut chunks: Vec<&str> = Vec::with_capacity(starts.len());
    for (position, start) in starts.iter().enumerate() {
        let end = starts.get(position + 1).copied().unwrap_or(text.len());
        if let Some(chunk) = text.get(*start..end) {
            chunks.push(chunk);
        }
    }
    chunks
}

/// The successive chunks of ONE streamed turn's completion, in the order they are
/// delivered.
///
/// The stream is "composed of successive payload chunks"
/// (`smithy_query(query="doc", shape="ResponseStream")`), so the completion is
/// delivered as a SERIES rather than in one piece: one chunk per token of the
/// assistant text ([`text_chunks`], one piece per token [`count_text_tokens`] counts),
/// each carrying its own text as the `delta` an OpenAI-compatible stream reports a
/// chunk's increment in — and then a last chunk that carries no text, the
/// `finish_reason` the completion ended for and the turn's `usage`. A client that
/// concatenates the deltas reconstructs exactly the text [`completion_envelope`]
/// reports in one document, so the two framings deliver the same answer.
#[must_use]
pub fn stream_chunk_documents(
    job_arn: &str,
    trajectory_id: &str,
    index: usize,
    prompt: &[u8],
    created: SystemTime,
) -> Vec<serde_json::Value> {
    let completion = turn_completion(job_arn, trajectory_id, index, prompt, created);
    let mut documents: Vec<serde_json::Value> = text_chunks(&completion.text)
        .into_iter()
        .enumerate()
        .map(|(position, piece)| {
            // The role is on the first chunk's delta alone, as an OpenAI-compatible
            // stream reports it: every later chunk increments the same message.
            let delta = if position == 0 {
                serde_json::json!({ "role": ASSISTANT_ROLE, "content": piece })
            } else {
                serde_json::json!({ "content": piece })
            };
            completion.document(
                COMPLETION_CHUNK_OBJECT,
                serde_json::json!({
                    "index": 0,
                    "delta": delta,
                    "finish_reason": serde_json::Value::Null,
                }),
                serde_json::Value::Null,
            )
        })
        .collect();
    documents.push(completion.document(
        COMPLETION_CHUNK_OBJECT,
        serde_json::json!({
            "index": 0,
            "delta": {},
            "finish_reason": FINISH_REASON_STOP,
        }),
        completion.usage(),
    ));
    documents
}

/// The sentence a sampling call is reported with when this emulator could not render
/// the response body it undertook to serve.
///
/// It names WHICH part of the body could not be rendered and what the rendering said
/// about it, and nothing the caller sent, because the condition is a property of this
/// emulator's own rendering and of no value in the request — the same reason
/// [`NO_STATE_STORE_MESSAGE`] names the emulator.
#[must_use]
pub fn unrendered_body_message(part: &str, cause: &str) -> String {
    format!(
        "the AgenticRFT runtime emulator could not render {part} of the inference response for \
         this turn: {cause}"
    )
}

/// How the non-streaming body's one document is named in [`unrendered_body_message`].
const COMPLETION_DOCUMENT_PART: &str = "the completion document";

/// One document of an inference response, encoded as the bytes it travels as, or why
/// it could not be ([`unrendered_body_message`]).
fn encode_document(
    part: &str,
    document: &serde_json::Value,
) -> Result<Vec<u8>, ResponseBodyFailure> {
    serde_json::to_vec(document).map_err(|error| {
        ResponseBodyFailure::new(unrendered_body_message(part, &error.to_string()))
    })
}

/// The frames the chunk documents of ONE streamed turn are delivered as: one
/// [`PAYLOAD_PART_EVENT`] event per chunk, concatenated in order.
///
/// The frames are written by the shared seam every streaming data plane of this
/// project frames an event body with
/// (`service_common::event_stream::frame_payload_event`), so one chunk is one frame,
/// announcing the media type that chunk is in ([`JSON_CONTENT_TYPE`]).
///
/// A chunk that cannot be encoded or framed stops the whole body: the frames before it
/// are NOT answered, because a stream missing one chunk delivers text a client's
/// concatenation of the deltas cannot reconstruct, under totals describing text it
/// never received. The failure is reported instead ([`ResponseBodyFailure`]), and it
/// names which chunk of how many it was.
pub fn frame_stream_chunks(
    documents: &[serde_json::Value],
) -> Result<Vec<u8>, ResponseBodyFailure> {
    let total = documents.len();
    let mut body = Vec::new();
    for (position, document) in documents.iter().enumerate() {
        let part = format!("chunk {} of {total}", position + 1);
        let payload = encode_document(&part, document)?;
        let frame = ::service_common::event_stream::frame_payload_event(
            PAYLOAD_PART_EVENT,
            JSON_CONTENT_TYPE,
            payload,
        )
        .map_err(|error| {
            ResponseBodyFailure::new(unrendered_body_message(&part, &error.to_string()))
        })?;
        body.extend_from_slice(&frame);
    }
    Ok(body)
}

/// The non-streaming response body for one captured turn, or why it could not be
/// rendered ([`ResponseBodyFailure`]).
pub fn sample_response_body(
    job_arn: &str,
    trajectory_id: &str,
    index: usize,
    prompt: &[u8],
    created: SystemTime,
) -> Result<Vec<u8>, ResponseBodyFailure> {
    let envelope = completion_envelope(job_arn, trajectory_id, index, prompt, created);
    encode_document(COMPLETION_DOCUMENT_PART, &envelope)
}

/// The streamed response body for one captured turn: the successive chunks of the
/// same completion ([`stream_chunk_documents`]), each delivered as ONE
/// [`PAYLOAD_PART_EVENT`] event of an event-stream body ([`frame_stream_chunks`]).
///
/// That is the delivery the model documents for this member — "a series of PayloadPart
/// events" — under the media type an event-delivered body carries
/// ([`EVENT_STREAM_CONTENT_TYPE`]), while each frame announces the media type its own
/// chunk is in ([`JSON_CONTENT_TYPE`]).
///
/// `Err` when any chunk could not be rendered, so the caller of this is never handed a
/// body with a chunk missing to serve as a success.
pub fn sample_stream_response_body(
    job_arn: &str,
    trajectory_id: &str,
    index: usize,
    prompt: &[u8],
    created: SystemTime,
) -> Result<Vec<u8>, ResponseBodyFailure> {
    frame_stream_chunks(&stream_chunk_documents(
        job_arn,
        trajectory_id,
        index,
        prompt,
        created,
    ))
}

/// What a UNIT test of an OPERATION module of this crate needs to stand one job up, stated
/// once so the two rollout handlers do not each state it: a job comes to exist only because
/// the SageMaker control plane registered it in the shared directory ([`job_directory`]),
/// and the categories it can be registered under are that control plane's own
/// (`::service_common::agentic_rft_jobs::JOB_CATEGORIES`).
#[cfg(test)]
pub(crate) mod test_jobs {
    /// The two entries of the shared catalog a unit test addresses a job under.
    pub(crate) const ROLLOUT_CATEGORY: &str = ::service_common::agentic_rft_jobs::JOB_CATEGORIES[0];
    pub(crate) const EVALUATION_CATEGORY: &str =
        ::service_common::agentic_rft_jobs::JOB_CATEGORIES[3];

    /// An engine holding this service's own store and, when `created`, the job
    /// `category` / `name` in the shared directory the control plane writes — the only
    /// thing that makes a `JobArn` resolve in this data plane. Answers the engine and the
    /// ARN a call addresses that job by: the ARN this emulator mints for the job resource
    /// (`::engine::emulator_arn`, which carries the one account every emulated service
    /// presents), in the Region such a call is served in ([`super::DEFAULT_REGION`]).
    pub(crate) fn engine_with_job(
        category: &str,
        name: &str,
        created: bool,
    ) -> (::engine::InMemoryEngine, String) {
        let engine = ::engine::InMemoryEngine::new();
        let job_arn = ::engine::emulator_arn(
            "sagemaker",
            super::DEFAULT_REGION,
            &format!("job/{category}/{name}"),
        );
        if created {
            engine
                .state::<::service_common::agentic_rft_jobs::JobDirectory>()
                .lock()
                .register(::service_common::agentic_rft_jobs::JobRecord {
                    name: name.to_string(),
                    category: category.to_string(),
                    arn: job_arn.clone(),
                });
        }
        (engine, job_arn)
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::{
        job_identity, job_not_found_message, serve_rollout_trajectory, serve_sampling_turn,
        service_state, trajectory_key, trajectory_not_found_message, CompletionStatus,
        MissingTrajectory, SamplingRefusal, TrajectoryStatus, TurnRequest, DEFAULT_REGION,
    };

    /// The two job categories these rows address a job under, from the shared catalog the
    /// control plane creates jobs under
    /// (`::service_common::agentic_rft_jobs::JOB_CATEGORIES`).
    const ROLLOUT_CATEGORY: &str = ::service_common::agentic_rft_jobs::JOB_CATEGORIES[0];
    const EVALUATION_CATEGORY: &str = ::service_common::agentic_rft_jobs::JOB_CATEGORIES[3];

    /// The account the control plane of this emulator mints an ARN in.
    const ACCOUNT: &str = "000000000000";

    /// One `JobArn` as a caller spells it, in the Region the call is served in.
    fn job_arn(account: &str, category: &str, name: &str) -> String {
        format!("arn:aws:sagemaker:{DEFAULT_REGION}:{account}:job/{category}/{name}")
    }

    /// An engine with nothing on it: this service's store and the shared job directory are
    /// both empty until something writes them, which is what a `JobArn` naming no created
    /// job means.
    fn mounted() -> ::engine::InMemoryEngine {
        ::engine::InMemoryEngine::new()
    }

    /// Record the job `category` / `name` in the shared directory, as the SageMaker control
    /// plane's own create does — the only thing that makes a `JobArn` resolve here.
    fn register_job(engine: &::engine::InMemoryEngine, category: &str, name: &str, arn: &str) {
        engine
            .state::<::service_common::agentic_rft_jobs::JobDirectory>()
            .lock()
            .register(::service_common::agentic_rft_jobs::JobRecord {
                name: name.to_string(),
                category: category.to_string(),
                arn: arn.to_string(),
            });
    }

    /// One row: the ARN a first call carries, the ARN a later call carries, and whether the
    /// two name one job.
    struct Row {
        case: &'static str,
        first: String,
        later: String,
        same_job: bool,
    }

    /// Rows differ along what the identity rule generalises over — the account an ARN was
    /// addressed through (which names no job), the job category, and the job name and its
    /// length, up to the 63-character maximum the member's `@pattern` admits.
    fn rows() -> Vec<Row> {
        let at_max_name = format!("r{}", "a".repeat(62));
        vec![
            Row {
                case: "the very spelling the control plane minted",
                first: job_arn(ACCOUNT, ROLLOUT_CATEGORY, "rollout-1"),
                later: job_arn(ACCOUNT, ROLLOUT_CATEGORY, "rollout-1"),
                same_job: true,
            },
            Row {
                case: "the same job addressed through another account",
                first: job_arn(ACCOUNT, ROLLOUT_CATEGORY, "rollout-2"),
                later: job_arn("210987654321", ROLLOUT_CATEGORY, "rollout-2"),
                same_job: true,
            },
            Row {
                case: "an evaluation job, whose name is at the pattern's maximum",
                first: job_arn("123456789012", EVALUATION_CATEGORY, &at_max_name),
                later: job_arn("210987654321", EVALUATION_CATEGORY, &at_max_name),
                same_job: true,
            },
            Row {
                case: "a one-character job name, addressed through another account",
                first: job_arn(ACCOUNT, EVALUATION_CATEGORY, "r"),
                later: job_arn("123456789012", EVALUATION_CATEGORY, "r"),
                same_job: true,
            },
            Row {
                case: "another job name, which is another job",
                first: job_arn(ACCOUNT, ROLLOUT_CATEGORY, "rollout-5"),
                later: job_arn(ACCOUNT, ROLLOUT_CATEGORY, "rollout-6"),
                same_job: false,
            },
            Row {
                case: "the same job name under another job category",
                first: job_arn(ACCOUNT, ROLLOUT_CATEGORY, "rollout-7"),
                later: job_arn(ACCOUNT, EVALUATION_CATEGORY, "rollout-7"),
                same_job: false,
            },
        ]
    }

    /// RULE: reading WHICH job an ARN names ([`job_identity`], the one reading
    /// [`trajectory_key`] keys by) decides the key and nothing about whether that job
    /// exists, so the rollout-lifecycle path `CompleteRollout` and `UpdateReward` are served
    /// by reaches this store under that key with no job resolved at all: the mark that
    /// establishes a trajectory is served for a job the directory holds none of, and the
    /// record it leaves is reachable through every spelling of that job's ARN and through no
    /// other job's.
    #[test]
    fn the_rollout_path_keys_the_store_by_the_job_identity_with_no_job_resolved() {
        for Row {
            case,
            first,
            later,
            same_job,
        } in rows()
        {
            let engine = mounted();
            let state = service_state(&engine).expect("the engine holds this service's store");
            // Nothing is registered: the directory holds no job for either spelling.
            let sealed = serve_rollout_trajectory(
                &state,
                DEFAULT_REGION,
                &first,
                "traj-1",
                MissingTrajectory::Create,
                // This row invents no check about the request's own values.
                || None,
                |trajectory, now| {
                    trajectory.status = TrajectoryStatus::Failed;
                    trajectory.completion_status = Some(CompletionStatus::Failed);
                    trajectory.updated_at = now;
                    trajectory.job.clone()
                },
            );
            let stored_job = sealed.unwrap_or_else(|refusal| {
                panic!(
                    "case {case:?}: expected the failed mark to be served for a job no create \
                     minted, got {:?}",
                    refusal.into_message()
                )
            });
            assert_eq!(
                stored_job,
                job_identity(&first),
                "case {case:?}: expected the record to be held under the job identity {:?}, got \
                 {stored_job:?}",
                job_identity(&first)
            );

            let guard = state.lock();
            let keys: Vec<super::TrajectoryKey> = guard.trajectories.keys().cloned().collect();
            assert_eq!(
                keys,
                vec![trajectory_key(&first, "traj-1")],
                "case {case:?}: expected exactly the one key the identity builds, got {keys:?}"
            );
            let reached = guard.trajectory(&later, "traj-1").is_some();
            assert_eq!(
                reached, same_job,
                "case {case:?}: expected the later spelling {later:?} to reach the record \
                 ({same_job}), got {reached}"
            );
        }
    }

    /// RULE: whether the job EXISTS is a separate question, asked only by the calls that
    /// route the request to it. The sampling path `Sample` and `SampleWithResponseStream`
    /// are served by refuses an ARN the directory holds no job for — naming that ARN, and
    /// writing nothing — and, once the control plane has created the job, captures the turn
    /// under the same job-identity key the rollout path used, whichever spelling of that
    /// job's ARN carries it.
    #[test]
    fn the_sampling_path_resolves_the_job_before_it_reaches_the_store() {
        for Row {
            case,
            first,
            later,
            same_job,
        } in rows()
        {
            let engine = mounted();
            let state = service_state(&engine).expect("the engine holds this service's store");
            let headers = ::http::HeaderMap::new();
            let body = br#"{"messages":[{"role":"user","content":"go"}]}"#;
            let turn = |arn: &str| {
                serve_sampling_turn(
                    &engine,
                    &state,
                    DEFAULT_REGION,
                    &TurnRequest {
                        job_arn: arn,
                        trajectory_id: "traj-1",
                        request_body: body,
                        headers: &headers,
                        streamed: false,
                        at: SystemTime::now(),
                    },
                    |_index| Ok((b"{}".to_vec(), "application/json".to_string())),
                )
            };

            let refused = turn(&first)
                .err()
                .map(SamplingRefusal::into_message)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a turn for an unresolved job to be refused")
                });
            assert_eq!(
                refused,
                job_not_found_message(&first),
                "case {case:?}: expected the refusal to name the ARN that resolved to no job, \
                 got {refused:?}"
            );
            let held = state.lock().trajectories.len();
            assert_eq!(
                held, 0,
                "case {case:?}: expected the refused turn to reach no store, got {held} \
                 trajectory/ies"
            );

            // The control plane creates the job each spelling names, so what a row still
            // varies is only whether the two spellings name ONE job.
            for arn in [&first, &later] {
                let identity = job_identity(arn);
                let (category, name) = identity
                    .split_once('/')
                    .expect("a job ARN's resource path is <category>/<name>");
                register_job(&engine, category, name, arn);
            }
            turn(&first).unwrap_or_else(|refusal| {
                panic!(
                    "case {case:?}: expected the turn to be captured once the job resolves, got \
                     {:?}",
                    refusal.into_message()
                )
            });
            turn(&later).unwrap_or_else(|refusal| {
                panic!(
                    "case {case:?}: expected the later spelling's turn to be captured, got {:?}",
                    refusal.into_message()
                )
            });

            let guard = state.lock();
            let turns = guard
                .trajectory(&first, "traj-1")
                .map_or(0, |trajectory| trajectory.turns.len());
            let expected_turns = if same_job { 2 } else { 1 };
            assert_eq!(
                turns, expected_turns,
                "case {case:?}: expected {expected_turns} turn(s) under {first:?}, got {turns}"
            );
            let expected_records = if same_job { 1 } else { 2 };
            assert_eq!(
                guard.trajectories.len(),
                expected_records,
                "case {case:?}: expected {expected_records} record(s) for one trajectory id \
                 across {first:?} and {later:?}, got {}",
                guard.trajectories.len()
            );
        }
    }

    /// RULE: a rollout-lifecycle call that is served only by a record this store already
    /// holds reports the trajectory's absence — never the job's — for a pair nothing has
    /// established, whatever the directory holds.
    #[test]
    fn the_rollout_path_reports_the_trajectory_absent_and_never_the_job() {
        for Row { case, first, .. } in rows() {
            for registered in [false, true] {
                let engine = mounted();
                let state = service_state(&engine).expect("the engine holds this service's store");
                if registered {
                    let identity = job_identity(&first);
                    let (category, name) = identity
                        .split_once('/')
                        .expect("a job ARN's resource path is <category>/<name>");
                    register_job(&engine, category, name, &first);
                }
                let refusal = serve_rollout_trajectory(
                    &state,
                    DEFAULT_REGION,
                    &first,
                    "traj-1",
                    MissingTrajectory::Refuse,
                    // This row invents no check about the request's own values.
                    || None,
                    |_trajectory, _now| (),
                )
                .expect_err("a pair this store holds nothing under is refused");
                assert_eq!(
                    refusal.into_message(),
                    trajectory_not_found_message("traj-1"),
                    "case {case:?} (job registered={registered}): expected the trajectory-absent \
                     sentence"
                );
                let held = state.lock().trajectories.len();
                assert_eq!(
                    held, 0,
                    "case {case:?} (job registered={registered}): expected the refused call to \
                     write nothing, got {held} trajectory/ies"
                );
            }
        }
    }

    /// RULE: a lifecycle call is the RETRY of the one that took a transition when it
    /// repeats that call's `ClientToken` exactly — the identifier is "unique,
    /// case-sensitive" — and asks for what the trajectory already holds; anything else is
    /// a new call. Both `@idempotent` operations of this lifecycle are recognised that
    /// way, each under the identifier it binds ([`super::Trajectory::is_seal_retry`],
    /// [`super::Trajectory::is_reward_retry`]).
    ///
    /// Rows span what the rule generalises over: whether each side carries an identifier
    /// at all, how the two identifiers differ (equal, case, prefix, surrounding space,
    /// empty), the terminal status sealed with, and the scores recorded — including the
    /// lengths and values a wire test cannot submit.
    #[test]
    fn a_retry_repeats_the_recorded_identifier_and_what_it_recorded() {
        // (case, recorded identifier, submitted identifier, whether it is a retry)
        for (case, recorded, submitted, retry) in [
            ("the identifier repeated", Some("tok-1"), Some("tok-1"), true),
            ("the empty identifier repeated", Some(""), Some(""), true),
            ("another identifier", Some("tok-1"), Some("tok-2"), false),
            ("the same letters in another case", Some("tok-1"), Some("TOK-1"), false),
            ("the identifier with a space around it", Some("tok-1"), Some(" tok-1"), false),
            ("the identifier as a prefix", Some("tok-1"), Some("tok-10"), false),
            ("no identifier submitted", Some("tok-1"), None, false),
            ("no identifier recorded", None, Some("tok-1"), false),
            ("no identifier on either side", None, None, false),
        ] {
            assert_eq!(
                super::is_retry_of(recorded, submitted),
                retry,
                "case {case:?}: expected is_retry_of({recorded:?}, {submitted:?}) to be {retry}"
            );
        }

        // (case, recorded scores, submitted scores, whether they are the same submission)
        for (case, recorded, submitted, same) in [
            ("one score repeated", vec![0.5], vec![0.5], true),
            ("no score on either side", vec![], vec![], true),
            (
                "three scores repeated, a zero and a negative among them",
                vec![0.0, -1.5, 2.25],
                vec![0.0, -1.5, 2.25],
                true,
            ),
            (
                "a score equality does not relate to itself, repeated",
                vec![f64::NAN, 1.0],
                vec![f64::NAN, 1.0],
                true,
            ),
            ("one score changed", vec![1.0, 1.0], vec![1.0, 2.0], false),
            (
                "the same scores in another order",
                vec![0.1, -0.2, 7.5],
                vec![7.5, 0.1, -0.2],
                false,
            ),
            ("a score dropped", vec![0.1, -0.2], vec![0.1], false),
            ("a score added", vec![0.1], vec![0.1, -0.2], false),
            ("the sign of a zero", vec![0.0], vec![-0.0], false),
        ] {
            assert_eq!(
                super::same_rewards(&recorded, &submitted),
                same,
                "case {case:?}: expected same_rewards({recorded:?}, {submitted:?}) to be {same}"
            );
        }

        // And the two together, on the trajectory each predicate reads: the retry is
        // recognised only while the trajectory still holds what the recorded call left.
        let now = SystemTime::now();
        let mut trajectory =
            super::Trajectory::new(&job_arn(ACCOUNT, ROLLOUT_CATEGORY, "run-1"), "traj-1", now);
        trajectory.status = TrajectoryStatus::Ready;
        trajectory.completion_status = Some(CompletionStatus::Ready);
        trajectory.complete_rollout_token = Some("tok-1".to_string());
        // A SEAL the trajectory already carries admits no further TRANSITION, whichever
        // identifier a later one repeats — the lifecycle runs forwards once — so a repeat
        // of it is recognised by the identifier it was made under instead, which is what
        // keeps the answer the recorded call got the answer its retry gets.
        for (case, target) in [
            ("the status it already holds", TrajectoryStatus::Ready),
            ("the other terminal status", TrajectoryStatus::Failed),
        ] {
            assert!(
                !trajectory.status.admits(target),
                "case {case:?}: expected a sealed trajectory to admit no further seal, got \
                 {trajectory:?}"
            );
        }
        for (case, status, token, retry) in [
            ("the recorded seal", CompletionStatus::Ready, Some("tok-1"), true),
            (
                "the other terminal status",
                CompletionStatus::Failed,
                Some("tok-1"),
                false,
            ),
            ("another identifier", CompletionStatus::Ready, Some("tok-2"), false),
            ("no identifier", CompletionStatus::Ready, None, false),
        ] {
            assert_eq!(
                trajectory.is_seal_retry(status, token),
                retry,
                "case {case:?}: expected is_seal_retry({status:?}, {token:?}) to be {retry}, got \
                 {trajectory:?}"
            );
        }

        assert!(
            !trajectory.is_reward_retry(&[0.5], Some("tok-r")),
            "case \"a trajectory holding no scores\": expected no submission to be a retry, got \
             {trajectory:?}"
        );
        trajectory.status = TrajectoryStatus::RewardReceived;
        trajectory.rewards = Some(vec![0.5]);
        trajectory.update_reward_token = Some("tok-r".to_string());
        // The trajectory has moved ON from the seal, so the call that took it is no longer
        // the call a repeat of it would be arriving again.
        assert!(
            !trajectory.is_seal_retry(CompletionStatus::Ready, Some("tok-1")),
            "case \"a trajectory that moved on from the seal\": expected no seal to be a retry, \
             got {trajectory:?}"
        );
        for (case, rewards, token, retry) in [
            ("the recorded submission", vec![0.5], Some("tok-r"), true),
            ("other scores", vec![0.75], Some("tok-r"), false),
            ("another identifier", vec![0.5], Some("tok-r2"), false),
            ("no identifier", vec![0.5], None, false),
        ] {
            assert_eq!(
                trajectory.is_reward_retry(&rewards, token),
                retry,
                "case {case:?}: expected is_reward_retry({rewards:?}, {token:?}) to be {retry}, \
                 got {trajectory:?}"
            );
        }
    }
}

