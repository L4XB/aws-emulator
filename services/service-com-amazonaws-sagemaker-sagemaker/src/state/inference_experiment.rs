// SPDX-License-Identifier: CC0-1.0

//! The INFERENCE EXPERIMENT slice of this service's state: the shadow test
//! `CreateInferenceExperiment` schedules on an endpoint, as `DescribeInferenceExperiment`
//! replays it and `DeleteInferenceExperiment` releases it.
//!
//! An experiment is METADATA about an endpoint's model variants: it names the endpoint it
//! runs on and the variants it compares, and its whole lifecycle is a SCHEDULE — the
//! instants it is owed to begin and to conclude, which the record stores and the readers
//! only materialise. Deleting one "does not delete your endpoint, variants, or any
//! underlying resources" (`smithy_query(query="doc",shape="DeleteInferenceExperiment")`),
//! so nothing here owns another resource's state.
//!
//! Every name is re-exported from [`super`], so a handler keeps naming `crate::state::…`.

use super::*;

/// The ARN resource kind an inference experiment carries, i.e. the `<kind>` in
/// [`resource_arn`]. Fixed by `InferenceExperimentArn`'s modelled pattern
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:inference-experiment/`), and named
/// once here so the create mints and the readers match the same ARN.
pub const INFERENCE_EXPERIMENT_KIND: &str = "inference-experiment";

/// The kind label [`could_not_find`] names an inference experiment by.
///
/// The hosting family's own template (`Could not find <kind> "<identifier>".`) rather than
/// the lineage one: an experiment is addressed by `InferenceExperimentName` alone, like the
/// endpoint it runs on, so a consumer cutting the offending name out of the message finds
/// exactly what it sent.
pub const INFERENCE_EXPERIMENT_KIND_LABEL: &str = "inference experiment";

/// See [`ENDPOINT_QUOTA`]. Bounds the inference-experiment store the same way, and is what
/// `CreateInferenceExperiment` answers `ResourceLimitExceeded` past.
pub const INFERENCE_EXPERIMENT_QUOTA: usize = 1_000;

/// `InferenceExperimentStatus`'s members an experiment nobody stops moves through
/// (`smithy_query(query="shape",shape="InferenceExperimentStatus")` also declares
/// `Updating`, `Stopping` and `Cancelled`, which an update and a stop reach). `Creating`
/// and `Completed` are this module's [`STATUS_CREATING`] and [`STATUS_COMPLETED`], so they
/// are not spelled again. Named once here so no handler compares a bare string literal.
pub const INFERENCE_EXPERIMENT_STATUS_CREATED: &str = "Created";
/// See [`INFERENCE_EXPERIMENT_STATUS_CREATED`]: "Amazon SageMaker is beginning your
/// experiment", i.e. the transient status between the scheduled start and the running
/// experiment.
pub const INFERENCE_EXPERIMENT_STATUS_STARTING: &str = "Starting";
/// See [`INFERENCE_EXPERIMENT_STATUS_CREATED`]: "Your experiment is in progress."
pub const INFERENCE_EXPERIMENT_STATUS_RUNNING: &str = "Running";
/// See [`INFERENCE_EXPERIMENT_STATUS_CREATED`]: the status an experiment concluded early
/// through `StopInferenceExperiment` carries.
pub const INFERENCE_EXPERIMENT_STATUS_CANCELLED: &str = "Cancelled";

/// How long an experiment created without a `Schedule` runs for: SEVEN DAYS, because
/// `CreateInferenceExperiment$Schedule` documents that "If you don't specify this field,
/// the experiment automatically starts immediately upon creation and concludes after 7
/// days." A documented duration, so it keeps its documented value.
pub const DEFAULT_INFERENCE_EXPERIMENT_DURATION: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The longest an experiment may be scheduled to run: THIRTY DAYS, because
/// `InferenceExperimentSchedule`'s own doc states "The maximum duration that you can set
/// for an inference experiment is 30 days."
pub const MAX_INFERENCE_EXPERIMENT_DURATION: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The instant a modelled `Timestamp` a REQUEST carried names, as this store keeps
/// instants — the inverse of [`timestamp`], and `None` for a value naming an instant the
/// host clock cannot represent at all.
///
/// A schedule is the only input this service compares against its own clock, so this is
/// where a wire timestamp becomes one, through the conversion the timestamp type itself
/// provides. The reading is TOTAL: a modelled timestamp carries any epoch offset a caller
/// cares to send, and one past the clock's own range is answered as no instant rather than
/// taken as one.
pub fn instant_of(at: ::aws_smithy_types::DateTime) -> Option<SystemTime> {
    SystemTime::try_from(at).ok()
}

/// `at` plus `span`, and `at` itself where the host clock cannot represent the sum — the one
/// reading this slice adds a span to a stored instant with.
///
/// A due instant is only ever compared against the clock, so an instant so far out that
/// adding the span leaves the clock's range is already past nothing: saturating keeps every
/// comparison total instead of making a schedule a caller chose able to end the process.
fn due_after(at: SystemTime, span: Duration) -> SystemTime {
    at.checked_add(span).unwrap_or(at)
}

/// Why a schedule naming an instant the service cannot schedule against is refused: a
/// modelled timestamp carries any epoch offset, and one outside the range the service keeps
/// instants in names no window at all ([`instant_of`]).
pub const INFERENCE_EXPERIMENT_SCHEDULE_OUT_OF_RANGE: &str =
    "The inference experiment schedule's StartTime and EndTime must name instants the \
     service can schedule an experiment against.";

/// Why a `ShadowModeConfig` naming a variant the experiment does not declare is refused.
///
/// `ShadowModeConfig` picks "a production variant which takes all the inference requests,
/// and a shadow variant to which Amazon SageMaker replicates a percentage of the inference
/// requests" out of the experiment's own `ModelVariants`, so a name that is not one of them
/// selects nothing to compare. The operation models no error for it, so the refusal is a
/// 400 `ValidationException` carrying this sentence.
pub fn inference_experiment_variant_not_declared(variant_name: &str) -> String {
    format!(
        "ShadowModeConfig names model variant \"{variant_name}\", which is not one of the \
         experiment's ModelVariants."
    )
}

/// Why a schedule whose end is not after its start is refused: an experiment is "the
/// duration for which you want the inference experiment to run"
/// (`CreateInferenceExperiment$Schedule`), and a window that does not open is no duration.
pub fn inference_experiment_schedule_not_a_window() -> String {
    "The inference experiment schedule's EndTime must be after its StartTime.".to_string()
}

/// Why a schedule longer than [`MAX_INFERENCE_EXPERIMENT_DURATION`] is refused, naming the
/// documented maximum in days.
pub fn inference_experiment_schedule_too_long() -> String {
    format!(
        "The maximum duration that you can set for an inference experiment is {} days.",
        MAX_INFERENCE_EXPERIMENT_DURATION.as_secs() / (24 * 60 * 60)
    )
}

/// Why a delete of an experiment whose schedule is still being served is refused: the
/// status it carries and the statuses a delete is admitted in.
///
/// `DeleteInferenceExperiment` releases an experiment's metadata, and an experiment the
/// service is still creating, beginning, running or stopping is one the service is moving:
/// that is the conflict this operation models, so the delete is refused and the experiment
/// survives it. The sentence names the experiment, quotes the status read from state, and
/// lists the statuses [`InferenceExperiment::accepts_deletion`] admits, so a caller knows
/// what to wait for.
pub fn inference_experiment_not_deletable(name: &str, status: &str) -> String {
    format!(
        "Inference experiment \"{name}\" cannot be deleted while it is in {status} status. \
         Only an experiment in {INFERENCE_EXPERIMENT_STATUS_CREATED}, {STATUS_COMPLETED} or \
         {INFERENCE_EXPERIMENT_STATUS_CANCELLED} status can be deleted."
    )
}

/// Every variant a SHADOW-MODE experiment stands up on the endpoint as a shadow variant:
/// the `ModelVariants` entry each `ShadowModeConfig$ShadowModelVariants` name selects,
/// as the endpoint's own `ProductionVariant` form
/// ([`experiment_variant_deployment`]).
///
/// An experiment "routes traffic to your endpoint's model variants based on your specified
/// configuration" (`smithy_query(query="doc",shape="CreateInferenceExperiment")`), and for
/// a shadow test that means the source variant keeps taking every request while each shadow
/// variant is deployed BESIDE it and takes a replicated share — so the endpoint reports the
/// shadow variants from the moment the experiment is created. A name the experiment does
/// not declare selects nothing (the create refuses one with
/// [`inference_experiment_variant_not_declared`] before it reaches here).
pub fn shadow_variant_deployments(
    model_variants: &[crate::ops::types::ModelVariantConfig],
    shadow_mode_config: &crate::ops::types::ShadowModeConfig,
) -> Vec<ProductionVariant> {
    shadow_mode_config
        .shadow_model_variants
        .iter()
        .filter_map(|shadow| {
            model_variants
                .iter()
                .find(|variant| variant.variant_name == shadow.shadow_model_variant_name)
        })
        .map(experiment_variant_deployment)
        .collect()
}

/// One of an experiment's `ModelVariantConfig`s as the endpoint `ProductionVariant` it
/// stands up: the variant's name, the model it hosts and the capacity its
/// `ModelInfrastructureConfig` asks for.
///
/// The two shapes describe the same thing from two surfaces — "the infrastructure
/// configuration for the corresponding variant" — so the experiment's variant is read into
/// the endpoint's form ONCE, here, and the endpoint's own readings of a variant (its
/// summaries, its deployed images and the instances it holds) then apply to it unchanged.
/// Only `RealTimeInferenceConfig` carries capacity, which is the one member
/// `ModelInfrastructureType` has.
pub fn experiment_variant_deployment(
    variant: &crate::ops::types::ModelVariantConfig,
) -> ProductionVariant {
    let capacity = &variant.infrastructure_config.real_time_inference_config;
    ProductionVariant {
        variant_name: variant.variant_name.clone(),
        model_name: Some(variant.model_name.clone()),
        initial_instance_count: Some(capacity.instance_count),
        instance_type: Some(capacity.instance_type.clone()),
        ..ProductionVariant::default()
    }
}

/// An inference experiment created by `CreateInferenceExperiment`, as
/// `DescribeInferenceExperiment` replays it.
///
/// `starts_at` and `ends_at` are the RESOLVED schedule — the request's `Schedule` where it
/// named one, and otherwise the window its own doc fixes (immediately, for
/// [`DEFAULT_INFERENCE_EXPERIMENT_DURATION`]). Every status the clock owes this experiment
/// follows from them and from `creation_time`, and they are stored rather than slept on:
/// [`InferenceExperiment::settle_status`] materialises whatever was already due.
#[derive(Debug, Clone)]
pub struct InferenceExperiment {
    pub name: String,
    pub arn: String,
    /// The modelled `Type` the create declared (`InferenceExperimentType`, whose one member
    /// is `ShadowMode`), kept as sent because the read reports it back.
    pub experiment_type: String,
    pub role_arn: String,
    /// The endpoint this experiment runs on, by `EndpointName`: the key the endpoint store
    /// is kept under, so the read resolves the endpoint's CURRENT metadata rather than a
    /// copy taken at create time.
    pub endpoint_name: String,
    pub model_variants: Vec<crate::ops::types::ModelVariantConfig>,
    pub shadow_mode_config: crate::ops::types::ShadowModeConfig,
    pub data_storage_config: Option<crate::ops::types::InferenceExperimentDataStorageConfig>,
    pub kms_key: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<Tag>,
    pub status: String,
    pub status_reason: Option<String>,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    /// When the experiment concluded, which is reported only once it HAS: an experiment
    /// still scheduled or running has no completion instant.
    pub completion_time: Option<SystemTime>,
    pub starts_at: SystemTime,
    pub ends_at: SystemTime,
}

impl InferenceExperiment {
    /// The instant the `Creating` -> `Created` move is owed: creation plus the span this
    /// service fixes for a transient state ([`TRANSIENT_STATE_SETTLES_AFTER`]). Never zero,
    /// so a caller describing the experiment straight after creating it still observes
    /// `Creating`.
    pub fn created_at(&self) -> SystemTime {
        due_after(self.creation_time, TRANSIENT_STATE_SETTLES_AFTER)
    }

    /// The instant SageMaker begins the experiment: the scheduled start, but never before
    /// the creation itself has finished — "Amazon SageMaker has finished the creation of
    /// your experiment and will begin the experiment at the scheduled time"
    /// (`DescribeInferenceExperiment$Status`).
    pub fn starting_at(&self) -> SystemTime {
        self.starts_at.max(self.created_at())
    }

    /// The instant the experiment is in progress: the span after it began.
    pub fn running_at(&self) -> SystemTime {
        due_after(self.starting_at(), TRANSIENT_STATE_SETTLES_AFTER)
    }

    /// The instant the experiment concludes: the scheduled end, but never before it is
    /// running — an experiment cannot conclude a window it never entered.
    pub fn completed_at(&self) -> SystemTime {
        self.ends_at.max(self.running_at())
    }

    /// Materialise every transition the clock already owes this experiment:
    /// `Creating` -> `Created` once the creation is done, `Created` -> `Starting` at the
    /// scheduled start, `Starting` -> `Running` once it has begun, and
    /// `Running` -> `Completed` at the scheduled end.
    ///
    /// This is the one write a reporting operation may make: each move was due at a stored
    /// instant whether or not anybody read the experiment, so the observer makes no
    /// difference to the result, and `LastModifiedTime` (and `CompletionTime`) take the
    /// instant the move was DUE rather than "now", so they are stable across later reads. A
    /// schedule whose whole window has already passed settles through every status in one
    /// call, because each move was owed at its own instant.
    ///
    /// Answers whether anything moved on this call, so the caller can record it.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        let mut settled = false;
        loop {
            let (next, due) = match self.status.as_str() {
                STATUS_CREATING => (INFERENCE_EXPERIMENT_STATUS_CREATED, self.created_at()),
                INFERENCE_EXPERIMENT_STATUS_CREATED => {
                    (INFERENCE_EXPERIMENT_STATUS_STARTING, self.starting_at())
                }
                INFERENCE_EXPERIMENT_STATUS_STARTING => {
                    (INFERENCE_EXPERIMENT_STATUS_RUNNING, self.running_at())
                }
                INFERENCE_EXPERIMENT_STATUS_RUNNING => (STATUS_COMPLETED, self.completed_at()),
                // Nothing the clock owes: the experiment has concluded, or it is in a
                // status only another call moves it out of.
                _ => return settled,
            };
            if now < due {
                return settled;
            }
            self.status = next.to_string();
            self.last_modified_time = due;
            if next == STATUS_COMPLETED {
                self.completion_time = Some(due);
            }
            settled = true;
        }
    }

    /// Whether a delete is admitted: the experiment has finished being created and the
    /// service is not moving it — `Created` before its window opens, and `Completed` or
    /// `Cancelled` once it has concluded.
    pub fn accepts_deletion(&self) -> bool {
        matches!(
            self.status.as_str(),
            INFERENCE_EXPERIMENT_STATUS_CREATED
                | STATUS_COMPLETED
                | INFERENCE_EXPERIMENT_STATUS_CANCELLED
        )
    }

    /// The `ModelVariantConfigSummary` list `DescribeInferenceExperiment` reports: every
    /// variant the create declared, with the `ModelVariantStatus` the experiment's own
    /// progress gives it — `Creating` while SageMaker is still creating the experiment, and
    /// `InService` once it has, since the variants are what the experiment compares on the
    /// endpoint from then on.
    pub fn model_variant_summaries(&self) -> Vec<crate::ops::types::ModelVariantConfigSummary> {
        let status = if self.status == STATUS_CREATING {
            STATUS_CREATING
        } else {
            STATUS_IN_SERVICE
        };
        self.model_variants
            .iter()
            .map(
                |variant| crate::ops::types::ModelVariantConfigSummary {
                    model_name: variant.model_name.clone(),
                    variant_name: variant.variant_name.clone(),
                    infrastructure_config: variant.infrastructure_config.clone(),
                    status: status.to_string(),
                },
            )
            .collect()
    }

    /// The resolved schedule, as the modelled `InferenceExperimentSchedule` reports it:
    /// "the duration for which the inference experiment ran or will run"
    /// (`DescribeInferenceExperiment$Schedule`), which is the window the experiment's own
    /// statuses are owed against whether the create named it or left it to the default.
    pub fn schedule(&self) -> crate::ops::types::InferenceExperimentSchedule {
        crate::ops::types::InferenceExperimentSchedule {
            start_time: Some(timestamp(self.starts_at)),
            end_time: Some(timestamp(self.ends_at)),
        }
    }

    /// The `InferenceExperimentSummary` a listing reports, which is "a summary of
    /// properties of an inference experiment"
    /// (`smithy_query(query="shape",shape="InferenceExperimentSummary")`): every member of
    /// it read off this same record, so one listing and one `DescribeInferenceExperiment`
    /// at one instant cannot report different properties for one experiment. Like the
    /// describe, the completion instant is reported only for an experiment that HAS
    /// concluded.
    pub fn summary(&self) -> crate::ops::types::InferenceExperimentSummary {
        crate::ops::types::InferenceExperimentSummary {
            name: self.name.clone(),
            r#type: self.experiment_type.clone(),
            schedule: Some(self.schedule()),
            status: self.status.clone(),
            status_reason: self.status_reason.clone(),
            description: self.description.clone(),
            creation_time: timestamp(self.creation_time),
            completion_time: self.completion_time.map(timestamp),
            last_modified_time: timestamp(self.last_modified_time),
            role_arn: Some(self.role_arn.clone()),
        }
    }
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Whether another inference experiment fits, i.e. the store is below
    /// [`INFERENCE_EXPERIMENT_QUOTA`].
    pub fn inference_experiments_below_quota(&self) -> bool {
        self.inference_experiments.len() < INFERENCE_EXPERIMENT_QUOTA
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A schedule-less experiment created at `at`, the way `CreateInferenceExperiment`
    /// stores one.
    fn experiment(at: SystemTime, starts_at: SystemTime, ends_at: SystemTime) -> InferenceExperiment {
        InferenceExperiment {
            name: "shadow-test".to_string(),
            arn: "arn:aws:sagemaker:us-east-1:000000000000:inference-experiment/shadow-test"
                .to_string(),
            experiment_type: "ShadowMode".to_string(),
            role_arn: "arn:aws:iam::000000000000:role/SageMakerRole".to_string(),
            endpoint_name: "shadow-endpoint".to_string(),
            model_variants: Vec::new(),
            shadow_mode_config: crate::ops::types::ShadowModeConfig::default(),
            data_storage_config: None,
            kms_key: None,
            description: None,
            tags: Vec::new(),
            status: STATUS_CREATING.to_string(),
            status_reason: None,
            creation_time: at,
            last_modified_time: at,
            completion_time: None,
            starts_at,
            ends_at,
        }
    }

    /// RULE: a wire timestamp read into an instant and back is the same timestamp, at the
    /// resolution the wire carries.
    #[test]
    fn a_request_timestamp_round_trips_through_an_instant() {
        // Rows span the axes the conversion generalises over: the epoch itself, a whole
        // second, a sub-second fraction, and an instant BEFORE the epoch.
        for secs in [0_i64, 1_700_000_000, -1_000] {
            for nanos in [0_u32, 123_000_000] {
                let wire = ::aws_smithy_types::DateTime::from_secs_and_nanos(secs, nanos);
                let read = timestamp(instant_of(wire).expect("an instant the clock holds"));
                assert_eq!(
                    (read.secs(), read.subsec_nanos()),
                    (secs, nanos),
                    "case secs={secs} nanos={nanos}: expected the timestamp to round-trip, \
                     got {read:?}"
                );
            }
        }
        // The reading is total: an extreme epoch offset is read as an instant or as none,
        // and a span added to whatever it answers saturates rather than ending the process
        // for the caller that sent it.
        for secs in [i64::MAX, i64::MIN] {
            let wire = ::aws_smithy_types::DateTime::from_secs(secs);
            if let Some(instant) = instant_of(wire) {
                assert!(
                    due_after(instant, TRANSIENT_STATE_SETTLES_AFTER) >= instant,
                    "case secs={secs}: expected a due instant at or after the one it is \
                     derived from"
                );
            }
        }
    }

    /// RULE: every status an experiment reaches is owed at a stored instant, so a reader at
    /// a given instant sees exactly the status the schedule had reached by then — and a
    /// reader before the first instant sees the transient `Creating`.
    #[test]
    fn the_schedule_decides_every_status_the_clock_owes() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let starts_at = created + Duration::from_secs(60);
        let ends_at = starts_at + Duration::from_secs(600);
        // Rows walk the window: before the creation settles, after it, before and after the
        // scheduled start, inside the running window, and past the scheduled end.
        let rows: [(&str, SystemTime, &str); 6] = [
            ("at the create", created, STATUS_CREATING),
            (
                "creation settled, schedule not open",
                created + TRANSIENT_STATE_SETTLES_AFTER,
                INFERENCE_EXPERIMENT_STATUS_CREATED,
            ),
            (
                "at the scheduled start",
                starts_at,
                INFERENCE_EXPERIMENT_STATUS_STARTING,
            ),
            (
                "the experiment has begun",
                starts_at + TRANSIENT_STATE_SETTLES_AFTER,
                INFERENCE_EXPERIMENT_STATUS_RUNNING,
            ),
            (
                "inside the window",
                starts_at + Duration::from_secs(300),
                INFERENCE_EXPERIMENT_STATUS_RUNNING,
            ),
            ("past the scheduled end", ends_at, STATUS_COMPLETED),
        ];
        for (case, now, expected) in rows {
            let mut subject = experiment(created, starts_at, ends_at);
            subject.settle_status(now);
            assert_eq!(
                subject.status, expected,
                "case {case:?}: expected the status the schedule owes, got {:?}",
                subject.status
            );
            // A concluded experiment reports WHEN it concluded, and one still scheduled or
            // running reports no completion instant at all.
            let completed = subject.status == STATUS_COMPLETED;
            assert_eq!(
                subject.completion_time.is_some(),
                completed,
                "case {case:?}: expected a completion instant only once concluded, got {:?}",
                subject.completion_time
            );
            if completed {
                assert_eq!(
                    subject.completion_time,
                    Some(subject.completed_at()),
                    "case {case:?}: expected the completion instant the schedule owed, got {:?}",
                    subject.completion_time
                );
            }
        }
    }

    /// RULE: reading twice at the same instant reports the same thing — the second read
    /// settles nothing, because the first materialised everything already due.
    #[test]
    fn a_second_read_at_the_same_instant_settles_nothing() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let mut subject = experiment(created, created, created + Duration::from_secs(600));
        let now = created + TRANSIENT_STATE_SETTLES_AFTER;
        assert!(
            subject.settle_status(now),
            "case first read: expected the creation the clock owed to be materialised"
        );
        let after_first = subject.clone();
        assert!(
            !subject.settle_status(now),
            "case second read: expected nothing further to be owed, got {:?}",
            subject.status
        );
        assert_eq!(
            (subject.status.as_str(), subject.last_modified_time),
            (after_first.status.as_str(), after_first.last_modified_time),
            "case second read: expected the same report as the first, got {:?}",
            subject.status
        );
    }

    /// RULE: a delete is admitted only in the statuses nothing is moving out of on its own.
    #[test]
    fn only_a_settled_experiment_admits_a_delete() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        // Every member of the modelled `InferenceExperimentStatus`
        // (smithy_query shape=InferenceExperimentStatus), with whether a delete is admitted.
        let rows: [(&str, bool); 8] = [
            (STATUS_CREATING, false),
            (INFERENCE_EXPERIMENT_STATUS_CREATED, true),
            (STATUS_UPDATING, false),
            (INFERENCE_EXPERIMENT_STATUS_STARTING, false),
            (INFERENCE_EXPERIMENT_STATUS_RUNNING, false),
            ("Stopping", false),
            (STATUS_COMPLETED, true),
            (INFERENCE_EXPERIMENT_STATUS_CANCELLED, true),
        ];
        for (status, admitted) in rows {
            let mut subject = experiment(created, created, created + Duration::from_secs(600));
            subject.status = status.to_string();
            assert_eq!(
                subject.accepts_deletion(),
                admitted,
                "case {status:?}: expected accepts_deletion to be {admitted}"
            );
        }
    }
}
