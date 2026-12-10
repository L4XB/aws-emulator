// SPDX-License-Identifier: CC0-1.0

//! The TRAINING CAPACITY slice of this service's state: the ML compute a `ResourceConfig`
//! asks for, what SageMaker will launch of it, and the sentences it refuses the rest with.
//!
//! A training job RUNS on the instances and the storage its `ResourceConfig` names, so the
//! questions this module answers are asked before anything is stored:
//!
//! 1. **Does the configuration NAME ML compute to launch?** A job runs on an instance type
//!    with a count greater than zero ("The number of ML compute instances to use. For
//!    distributed training, provide a value greater than 1." —
//!    `ResourceConfig$InstanceCount`), or on the instance groups of a heterogeneous
//!    cluster (`ResourceConfig$InstanceGroups`), each of which names its own type and
//!    count, or on ONE type chosen from the candidates it offers in priority order
//!    (`ResourceConfig$InstancePreferences`). The modelled `@range` is wider —
//!    `InstanceCount` targets `TrainingInstanceCount` (`@range min 0`), a shape it shares
//!    with the read-only `SelectedInstanceCount` — and both members are modelled optional,
//!    so the boundary validator passes a configuration nothing can be launched on and this
//!    is where it is refused, as a 400 `ValidationException`.
//! 2. **Which of the candidates does it run on?** A configuration that offers candidates
//!    states its compute as a list rather than as a single type, so the members a
//!    single-type configuration uses are not its ("`InstancePreferences` is mutually
//!    exclusive with `InstanceType`, `InstanceGroups`, `InstancePlacementConfig`, and
//!    `EnableManagedSpotTraining`" — `ResourceConfig$InstancePreferences`), each candidate
//!    appears once, and the instance count is stated EITHER on every candidate or once for
//!    the job (`InstancePreference$InstanceCount`). SageMaker then "launches the training
//!    job on the first instance type in the list that has available capacity" and reports
//!    the one it took in the read-only pair `SelectedInstanceType`/`SelectedInstanceCount`
//!    ([`select_preferred_instance`]), which no request may carry.
//! 3. **Is the storage one SageMaker provisions?** The ML storage volume a job's instance
//!    is given is an Amazon EBS General Purpose SSD (gp2) volume
//!    (`ResourceConfig$VolumeSizeInGB`'s own doc names that volume type), and Service
//!    Quotas bounds the size of it per training job instance
//!    ([`TRAINING_VOLUME_QUOTA_NAME`]) where `OptionalVolumeSizeInGB` declares no maximum
//!    at all — so a size past that is the modelled `ResourceLimitExceeded`.
//! 4. **Will the account's quota provision the instances?** Service Quotas bounds how many
//!    instances of one ML instance type an account may run for training jobs
//!    ([`training_usage_quota_name`]), the same way it bounds the hosting ones
//!    ([`crate::state::endpoint_usage_quota_name`]) and the HyperPod ones
//!    ([`crate::state::cluster_usage_quota_name`]) — so a request past it is the modelled
//!    `ResourceLimitExceeded` too.
//!
//! Each quota refusal is an account-level-limit sentence over that quota's own entry, with
//! the limit from this module. WHICH sentence follows what the quota bounds: a quota on the
//! SIZE one resource of one request may be given states the total that request asked for
//! ([`crate::state::account_quota_total_requested_exceeded`]), since the account holds
//! nothing of it to weigh the ask against; a quota on a COUNT the account accumulates
//! across resources states its utilisation and this request's delta beside the limit
//! ([`crate::state::account_quota_exceeded`]).
//!
//! All four readings are stated here once, over the `ResourceConfig` SHAPE, so every
//! operation that carries one judges the same configuration the same way rather than each
//! wording its own idea of a launchable cluster.

use super::*;
use crate::ops::types::{InstancePreference, ResourceConfig};

/// The fewest ML compute instances a training job can run on: a job that asks for none
/// launches nothing at all.
pub const TRAINING_INSTANCE_COUNT_MIN: i32 = 1;

/// How SageMaker states a `ResourceConfig` that names no ML compute to launch: a FIXED
/// sentence naming the pair a configuration has to carry, and nothing from the request.
///
/// The one sentence for the whole class — no instance type, no instance count, or a count
/// that is not greater than zero — because what the caller has to supply is the same in
/// each case.
pub const INSTANCE_TYPE_AND_COUNT_REQUIRED: &str =
    "InstanceType and InstanceCount greater than 0 must be specified";

/// The largest ML storage volume SageMaker provisions for one training job instance, in
/// GB: the quota [`TRAINING_VOLUME_QUOTA_NAME`] publishes for the Amazon EBS General
/// Purpose SSD (gp2) volume `ResourceConfig$VolumeSizeInGB` names, at its published default
/// of 1024 GB.
///
/// `OptionalVolumeSizeInGB` declares no maximum, so the boundary validator passes a size
/// nothing can be provisioned at and this is the bound the service holds it to. This
/// emulator models neither Service Quotas nor an account's adjustments, so every account is
/// held to that published default. A size of ZERO stays admitted: the member's own doc says
/// SageMaker selects the volume for an instance type whose storage is fixed.
pub const TRAINING_VOLUME_SIZE_MAX_GB: i32 = 1_024;

/// The published name of the quota [`TRAINING_VOLUME_SIZE_MAX_GB`] is the limit of, as a
/// refusal states it: the Service Quotas entry for the ML storage volume one training job
/// INSTANCE may be given, worded in the shape that service publishes its per-resource EBS
/// entries in.
pub const TRAINING_VOLUME_QUOTA_NAME: &str = "Size of EBS volume for a training job instance";

/// The unit the ML storage volume quota is counted in: what its limit and the total a
/// request asked for are numbers OF, as
/// [`account_quota_total_requested_exceeded`] states them. Spelled as the refusal spells
/// it — a plural of gigabytes — in both of the sentence's slots.
pub const VOLUME_SIZE_UNIT: &str = "GBs";

/// How many instances of ONE ML instance type an account may run for its training jobs.
///
/// This emulator models neither Service Quotas nor an account's adjustments, so — as with
/// [`MODEL_QUOTA`] and the hosting bound [`DEFAULT_ENDPOINT_USAGE_QUOTA`] — this is the
/// emulator's OWN bound rather than a claim about any account's limit for a particular
/// type: far above any training job an emulator serves, and what stops one request asking
/// for an unbounded number of instances.
pub const DEFAULT_TRAINING_USAGE_QUOTA: i64 = 1_000;

/// The published name of the quota that bounds how many instances of ONE ML instance type
/// an account may run for training jobs, as a refusal states it.
///
/// Service Quotas names the entry `<instance type> for training job usage`, the same shape
/// as the endpoint-usage entry [`endpoint_usage_quota_name`] words, so the instance type is
/// part of the quota's NAME rather than prose around it.
#[must_use]
pub fn training_usage_quota_name(instance_type: &str) -> String {
    format!("{instance_type} for training job usage")
}

/// The instance type a `ResourceConfig` that names none is counted under, so a request's
/// demand is still measured against a quota entry.
///
/// A configuration that names no type at all is refused before any demand is counted
/// ([`resource_config_refusal`]); this label is what remains for one whose compute is
/// stated as instance groups, which carry their own types.
pub const UNNAMED_INSTANCE_TYPE: &str = "ml.unspecified";

/// How SageMaker states a request that carries the pair only a READ reports: a fixed
/// sentence naming both members, whichever of them the request wrote.
///
/// `SelectedInstanceType`/`SelectedInstanceCount` are "Returned by `DescribeTrainingJob`
/// after an instance type is selected. This field is read-only and isn't accepted in
/// `CreateTrainingJob` requests" (each member's own doc), and the model marks neither, so
/// the boundary validator passes a request that carries them and this is where it is
/// refused.
pub const SELECTED_INSTANCE_IS_READ_ONLY: &str =
    "ResourceConfig.SelectedInstanceType and SelectedInstanceCount are read-only and are \
     not accepted in a request that creates a training job.";

/// How SageMaker states a configuration that offers candidate instance types AND the
/// members a single-type configuration states its compute in.
///
/// One sentence for the whole class — the member that cannot sit beside the list is named
/// in the list of them, because what the caller has to drop is the same in each case:
/// "`InstancePreferences` is mutually exclusive with `InstanceType`, `InstanceGroups`,
/// `InstancePlacementConfig`, and `EnableManagedSpotTraining`"
/// (`ResourceConfig$InstancePreferences`).
pub const INSTANCE_PREFERENCES_ARE_EXCLUSIVE: &str =
    "ResourceConfig.InstancePreferences is mutually exclusive with InstanceType, \
     InstanceGroups, InstancePlacementConfig and EnableManagedSpotTraining.";

/// How SageMaker states a candidate list that names one instance type twice: "An instance
/// type can appear only once in an `InstancePreferences` list"
/// (`InstancePreference$InstanceType`), with the type that appears again.
#[must_use]
pub fn instance_preference_is_repeated(instance_type: &str) -> String {
    format!(
        "ResourceConfig.InstancePreferences must name each instance type only once, but \
         \"{instance_type}\" appears more than once."
    )
}

/// How SageMaker states a candidate list that sets `InstanceCount` on SOME of its
/// candidates: "in a list of five preferences, either all five specify `InstanceCount` or
/// none of them do. SageMaker rejects requests that set `InstanceCount` on only some
/// preferences" (`InstancePreference$InstanceCount`), with how many of them did.
#[must_use]
pub fn instance_preference_counts_are_partial(stated: usize, of: usize) -> String {
    format!(
        "ResourceConfig.InstancePreferences must set InstanceCount on every preference or \
         on none of them, but {stated} of {of} set it."
    )
}

/// How SageMaker states a request that sets `InstanceCount` both per candidate and for the
/// job: SageMaker "rejects requests that … set it both per preference and in
/// `ResourceConfig`" (`InstancePreference$InstanceCount`).
pub const INSTANCE_PREFERENCE_COUNTS_ARE_DOUBLED: &str =
    "ResourceConfig.InstanceCount must not be set both per InstancePreferences entry and \
     on the resource configuration.";

/// How SageMaker states a request that sets `InstanceCount` in neither place: SageMaker
/// "rejects requests that … omit it in both places" (`InstancePreference$InstanceCount`).
pub const INSTANCE_PREFERENCE_COUNTS_ARE_ABSENT: &str =
    "ResourceConfig requires InstanceCount either on every InstancePreferences entry or on \
     the resource configuration, but it was omitted in both places.";

/// How SageMaker states a candidate that names its own training plan beside the job's:
/// "Per-preference `TrainingPlanArns` is mutually exclusive with the job-level
/// `TrainingPlanArn` in `ResourceConfig`" (`InstancePreference$TrainingPlanArns`).
pub const PREFERENCE_TRAINING_PLAN_IS_EXCLUSIVE: &str =
    "ResourceConfig.InstancePreferences entries that name TrainingPlanArns are mutually \
     exclusive with ResourceConfig.TrainingPlanArn.";

/// Why the ML compute `config` names is not compute SageMaker launches for a request that
/// asked for `enable_managed_spot_training`, or `None` when it is — the 400
/// `ValidationException` half of this module's reading.
///
/// The spot switch is a SIBLING of the configuration (`CreateTrainingJobInput` and
/// `HyperParameterTrainingJobDefinition` each carry one) rather than a member of it, and it
/// is one of the members a candidate list cannot sit beside, so it is handed in here rather
/// than read off `config`: a request that stated none asked for no spot training.
#[must_use]
pub fn resource_config_refusal(
    config: &ResourceConfig,
    enable_managed_spot_training: Option<bool>,
) -> Option<String> {
    // The pair only a READ reports, before anything about the compute itself: a request
    // carrying it is refused whatever compute it asks for, because the member it wrote is
    // not a member any request may write.
    if config.selected_instance_type.is_some() || config.selected_instance_count.is_some() {
        return Some(SELECTED_INSTANCE_IS_READ_ONLY.to_string());
    }
    // A configuration that offers CANDIDATES states its compute as a priority list, so it
    // is judged on that list rather than on the members a single-type configuration uses.
    let preferences: Vec<&InstancePreference> =
        config.instance_preferences.iter().flatten().collect();
    if !preferences.is_empty() {
        return instance_preferences_refusal(config, &preferences, enable_managed_spot_training);
    }
    // A heterogeneous cluster states its compute in its groups, so a configuration
    // carrying groups is judged on THEM rather than on the members a single-type
    // configuration uses. Either way every count has to be greater than zero: a group
    // asking for no instances provisions nothing, exactly as a bare count of zero does.
    let groups: Vec<&crate::ops::types::InstanceGroup> =
        config.instance_groups.iter().flatten().collect();
    if !groups.is_empty() {
        let launchable = groups.iter().all(|group| {
            !group.instance_type.is_empty() && group.instance_count >= TRAINING_INSTANCE_COUNT_MIN
        });
        return (!launchable).then(|| INSTANCE_TYPE_AND_COUNT_REQUIRED.to_string());
    }
    let named = config
        .instance_type
        .as_deref()
        .is_some_and(|instance_type| !instance_type.is_empty());
    let counted = config
        .instance_count
        .is_some_and(|count| count >= TRAINING_INSTANCE_COUNT_MIN);
    (!named || !counted).then(|| INSTANCE_TYPE_AND_COUNT_REQUIRED.to_string())
}

/// Why the candidate list `preferences` is not a list SageMaker launches one of, or `None`
/// when it is: the reading of a configuration that states its compute as candidates in
/// priority order.
///
/// Every clause is a rule the model states in PROSE on `ResourceConfig$InstancePreferences`
/// or on `InstancePreference`'s own members, so none of them is a constraint the boundary
/// validator could have refused already. The exclusions come first — a configuration that
/// mixes the two ways of stating compute does not say what to launch at all — then the
/// identity of the candidates, then the count, which is what a launch needs a number for.
fn instance_preferences_refusal(
    config: &ResourceConfig,
    preferences: &[&InstancePreference],
    enable_managed_spot_training: Option<bool>,
) -> Option<String> {
    if config.instance_type.is_some()
        || config.instance_groups.is_some()
        || config.instance_placement_config.is_some()
        || enable_managed_spot_training == Some(true)
    {
        return Some(INSTANCE_PREFERENCES_ARE_EXCLUSIVE.to_string());
    }
    // "A preference with a training plan uses that plan's reserved capacity"
    // (`InstancePreference$TrainingPlanArns`), which is what the job-level member reserves
    // for the whole configuration: a request that names both does not say which reservation
    // the selected candidate runs on.
    if config.training_plan_arn.is_some()
        && preferences
            .iter()
            .any(|preference| preference.training_plan_arns.is_some())
    {
        return Some(PREFERENCE_TRAINING_PLAN_IS_EXCLUSIVE.to_string());
    }
    // Each candidate is a type SageMaker could launch, so one named twice is no second
    // candidate — and a candidate naming no type at all is none (the member is `@required`,
    // which admits the empty string).
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for preference in preferences {
        if preference.instance_type.is_empty() {
            return Some(INSTANCE_TYPE_AND_COUNT_REQUIRED.to_string());
        }
        if !seen.insert(preference.instance_type.as_str()) {
            return Some(instance_preference_is_repeated(&preference.instance_type));
        }
    }
    // The count is stated EITHER on every candidate or once for the job, never on some of
    // them, never in both places and never in neither.
    let stated = preferences
        .iter()
        .filter(|preference| preference.instance_count.is_some())
        .count();
    if stated != 0 && stated != preferences.len() {
        return Some(instance_preference_counts_are_partial(
            stated,
            preferences.len(),
        ));
    }
    match (stated, config.instance_count) {
        (0, None) => return Some(INSTANCE_PREFERENCE_COUNTS_ARE_ABSENT.to_string()),
        (stated, Some(_)) if stated != 0 => {
            return Some(INSTANCE_PREFERENCE_COUNTS_ARE_DOUBLED.to_string())
        }
        _ => {}
    }
    // Whichever place states it, the count has to launch something: a candidate the service
    // would run no instances of is no candidate, exactly as a bare count of zero is no
    // single-type cluster.
    let launchable = preferences.iter().all(|preference| {
        preference
            .instance_count
            .or(config.instance_count)
            .is_some_and(|count| count >= TRAINING_INSTANCE_COUNT_MIN)
    });
    (!launchable).then(|| INSTANCE_TYPE_AND_COUNT_REQUIRED.to_string())
}

/// Materialise the candidate SageMaker launches the job on, for a configuration that offers
/// candidates: the read-only pair `SelectedInstanceType`/`SelectedInstanceCount` every later
/// read replays.
///
/// "SageMaker launches the training job on the first instance type in the list that has
/// available capacity. If capacity is insufficient, SageMaker evaluates the next instance
/// type in the preferred list. Exactly one instance type is selected for the job."
/// (`ResourceConfig$InstancePreferences`.) This emulator constrains no capacity, so the
/// first candidate is the one every launch takes. The count is the candidate's own when the
/// list states one per candidate, and the configuration's when it states one for the job
/// ([`instance_preferences_refusal`] has already refused a list that states it in both
/// places or in neither).
///
/// Applied by the create that LAUNCHES the job, once, so the stored configuration is the one
/// every reader replays — never on a read, which would make the selection the observer's
/// rather than the launch's. A configuration that offers no candidates is left alone: there
/// is nothing to select from, and the pair stays absent.
pub fn select_preferred_instance(config: &mut ResourceConfig) {
    let Some(selected) = config.instance_preferences.iter().flatten().next().cloned() else {
        return;
    };
    config.selected_instance_count = selected.instance_count.or(config.instance_count);
    config.selected_instance_type = Some(selected.instance_type);
}

/// The training plan the compute `config` asks for is RESERVED under, or `None` for compute
/// the job takes on-demand.
///
/// A training plan IS that reservation ("the training plan to use for this resource
/// configuration" — `ResourceConfig$TrainingPlanArn`), and a configuration that offers
/// candidates names one per candidate instead ("A preference with a training plan uses that
/// plan's reserved capacity; a preference without one uses on-demand capacity" —
/// `InstancePreference$TrainingPlanArns`, `@length 1..1`), so what reserves such a
/// configuration's compute is the plan of the candidate the job was LAUNCHED on and not of
/// the ones it was not. The two are never both named ([`instance_preferences_refusal`]).
#[must_use]
pub fn reserved_training_plan_arn(config: &ResourceConfig) -> Option<String> {
    if let Some(arn) = config.training_plan_arn.clone() {
        return Some(arn);
    }
    let selected = config.selected_instance_type.as_deref();
    config
        .instance_preferences
        .iter()
        .flatten()
        .filter(|preference| Some(preference.instance_type.as_str()) == selected)
        .find_map(|preference| {
            preference
                .training_plan_arns
                .iter()
                .flatten()
                .next()
                .cloned()
        })
}

/// Whether the compute `config` asks for runs on capacity RESERVED ahead of the job rather
/// than on-demand: whether it is reserved under a training plan at all
/// ([`reserved_training_plan_arn`]).
#[must_use]
pub fn runs_on_reserved_capacity(config: &ResourceConfig) -> bool {
    reserved_training_plan_arn(config).is_some()
}

/// Why the capacity `config` asks for is past an account quota, or `None` when every quota
/// it draws on has room — the modelled `ResourceLimitExceeded` half of this module's
/// reading, worded over the quota's own entry.
///
/// `instances_in_use` answers how many instances of one type the account is already
/// running, so the COUNT quota is weighed against the account's own utilisation of it. The
/// per-instance volume quota takes no utilisation: it bounds the size of ONE instance's
/// volume, which is what this request asks for and nothing the account accumulates.
pub fn resource_config_quota_refusal(
    config: &ResourceConfig,
    instances_in_use: impl Fn(&str) -> i64,
) -> Option<String> {
    // The storage first: it is a property of ONE instance, so the quota it draws on is the
    // per-instance entry rather than a per-type one, and the refusal states the total this
    // request asked for rather than a utilisation the quota does not accumulate.
    if let Some(size) = config.volume_size_in_gb {
        if size > TRAINING_VOLUME_SIZE_MAX_GB {
            return Some(account_quota_total_requested_exceeded(
                TRAINING_VOLUME_QUOTA_NAME,
                VOLUME_SIZE_UNIT,
                i64::from(TRAINING_VOLUME_SIZE_MAX_GB),
                i64::from(size),
            ));
        }
    }
    // Then the instances, per type: one type past its quota refuses the whole request, and
    // the one reported is the first in type order, so the same request is always refused
    // the same way — the reading the hosting quota takes
    // ([`ComAmazonawsSagemakerSagemakerState::hosting_quota_exceeded`]).
    training_instance_demand(config)
        .iter()
        .find_map(|(instance_type, delta)| {
            let held = instances_in_use(instance_type);
            (held + delta > DEFAULT_TRAINING_USAGE_QUOTA).then(|| {
                account_quota_exceeded(
                    &training_usage_quota_name(instance_type),
                    INSTANCES_UNIT,
                    DEFAULT_TRAINING_USAGE_QUOTA,
                    held,
                    *delta,
                )
            })
        })
}

/// How many instances of each ML instance type `config` asks for: one entry per type, the
/// counts of the configuration itself and of its instance groups added up.
///
/// A heterogeneous cluster's groups each name their own type, so a request naming one type
/// twice demands the sum rather than the larger of the two. A configuration that offers
/// CANDIDATES holds instances of exactly the one that was selected from them
/// ("Exactly one instance type is selected for the job" —
/// `ResourceConfig$InstancePreferences`), so its demand is that candidate's and the ones it
/// was not launched on count for nothing.
#[must_use]
pub fn training_instance_demand(config: &ResourceConfig) -> BTreeMap<String, i64> {
    let mut demand: BTreeMap<String, i64> = BTreeMap::new();
    if let Some(instance_type) = config.selected_instance_type.clone() {
        if let Some(count) = config.selected_instance_count {
            *demand.entry(instance_type).or_default() += i64::from(count);
        }
        return demand;
    }
    if let Some(count) = config.instance_count {
        let instance_type = config
            .instance_type
            .clone()
            .unwrap_or_else(|| UNNAMED_INSTANCE_TYPE.to_string());
        *demand.entry(instance_type).or_default() += i64::from(count);
    }
    for group in config.instance_groups.iter().flatten() {
        *demand.entry(group.instance_type.clone()).or_default() += i64::from(group.instance_count);
    }
    demand
}

impl ComAmazonawsSagemakerSagemakerState {
    /// How many instances of `instance_type` the account's training jobs are already
    /// using — the utilisation its training quota is measured against.
    ///
    /// Only a job that has NOT reached a terminal status holds instances — one still
    /// running, and one whose stop is in flight, because its cluster comes down with the
    /// `Stopped` the clock owes it: a job the clock has settled into a terminal status has
    /// released its cluster, so it counts for nothing, exactly as a deleted endpoint does
    /// for the hosting quota.
    pub fn training_instances_in_use(&self, instance_type: &str) -> i64 {
        self.training_jobs
            .values()
            .filter(|job| !job.is_terminal())
            .filter_map(|job| job.request.resource_config.as_ref())
            .filter_map(|config| training_instance_demand(config).remove(instance_type))
            .sum()
    }

    /// Why this account cannot run the capacity `config` asks for, or `None` when every
    /// quota it draws on has room: [`resource_config_quota_refusal`] over this account's
    /// own utilisation.
    pub fn training_quota_refusal(&self, config: &ResourceConfig) -> Option<String> {
        resource_config_quota_refusal(config, |instance_type| {
            self.training_instances_in_use(instance_type)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        instance_preference_counts_are_partial, instance_preference_is_repeated,
        resource_config_quota_refusal, resource_config_refusal, runs_on_reserved_capacity,
        select_preferred_instance, training_instance_demand, training_usage_quota_name,
        DEFAULT_TRAINING_USAGE_QUOTA, INSTANCE_PREFERENCES_ARE_EXCLUSIVE,
        INSTANCE_PREFERENCE_COUNTS_ARE_ABSENT, INSTANCE_PREFERENCE_COUNTS_ARE_DOUBLED,
        INSTANCE_TYPE_AND_COUNT_REQUIRED, PREFERENCE_TRAINING_PLAN_IS_EXCLUSIVE,
        SELECTED_INSTANCE_IS_READ_ONLY, TRAINING_VOLUME_QUOTA_NAME, TRAINING_VOLUME_SIZE_MAX_GB,
        UNNAMED_INSTANCE_TYPE, VOLUME_SIZE_UNIT,
    };
    use crate::ops::types::{
        InstanceGroup, InstancePlacementConfig, InstancePreference, ResourceConfig,
    };
    use crate::state::{
        account_quota_exceeded, account_quota_total_requested_exceeded, INSTANCES_UNIT,
    };

    /// A configuration of `count` instances of `instance_type` with a `size` GiB volume.
    fn config(instance_type: Option<&str>, count: Option<i32>, size: Option<i32>) -> ResourceConfig {
        ResourceConfig {
            instance_type: instance_type.map(str::to_string),
            instance_count: count,
            volume_size_in_gb: size,
            ..ResourceConfig::default()
        }
    }

    /// One instance group asking for `count` instances of `instance_type`.
    fn group(instance_type: &str, count: i32) -> InstanceGroup {
        InstanceGroup {
            instance_type: instance_type.to_string(),
            instance_count: count,
            instance_group_name: format!("group-{count}"),
        }
    }

    /// RULE: a configuration names launchable compute exactly when it carries an instance
    /// type with a count greater than zero, or instance groups that each do.
    #[test]
    fn launchable_compute_is_a_type_and_a_count_greater_than_zero() {
        // (case, configuration, launchable)
        let rows: Vec<(&str, ResourceConfig, bool)> = vec![
            (
                "one instance of a named type",
                config(Some("ml.m5.large"), Some(1), Some(30)),
                true,
            ),
            (
                "a distributed job",
                config(Some("ml.m5.large"), Some(8), Some(30)),
                true,
            ),
            (
                "no volume size stated at all",
                config(Some("ml.m5.large"), Some(2), None),
                true,
            ),
            (
                "a count of zero",
                config(Some("ml.m5.large"), Some(0), Some(30)),
                false,
            ),
            (
                "no count at all",
                config(Some("ml.m5.large"), None, Some(30)),
                false,
            ),
            (
                "a count with no instance type",
                config(None, Some(2), Some(30)),
                false,
            ),
            (
                "an empty instance type",
                config(Some(""), Some(2), Some(30)),
                false,
            ),
            ("neither member", config(None, None, Some(30)), false),
            (
                "a heterogeneous cluster of two populated groups",
                ResourceConfig {
                    instance_groups: Some(vec![group("ml.m5.large", 2), group("ml.c5.xlarge", 3)]),
                    ..ResourceConfig::default()
                },
                true,
            ),
            (
                "a heterogeneous cluster whose second group asks for nothing",
                ResourceConfig {
                    instance_groups: Some(vec![group("ml.m5.large", 2), group("ml.c5.xlarge", 0)]),
                    ..ResourceConfig::default()
                },
                false,
            ),
            (
                "a group with no instance type",
                ResourceConfig {
                    instance_groups: Some(vec![group("", 2)]),
                    ..ResourceConfig::default()
                },
                false,
            ),
        ];

        for (case, held, launchable) in rows {
            let refusal = resource_config_refusal(&held, None);
            assert!(
                refusal.is_none() == launchable,
                "case {case:?}: expected launchable={launchable}, got {refusal:?}"
            );
        }
    }

    /// One candidate instance type: `count` instances of `instance_type` when it states a
    /// count of its own, reserved under `plan` when it names a training plan.
    fn preference(
        instance_type: &str,
        count: Option<i32>,
        plan: Option<&str>,
    ) -> InstancePreference {
        InstancePreference {
            instance_type: instance_type.to_string(),
            instance_count: count,
            training_plan_arns: plan.map(|arn| vec![arn.to_string()]),
        }
    }

    /// A configuration offering `preferences`, with the job-level `count` when it states one.
    fn preferring(preferences: Vec<InstancePreference>, count: Option<i32>) -> ResourceConfig {
        ResourceConfig {
            instance_preferences: Some(preferences),
            instance_count: count,
            volume_size_in_gb: Some(30),
            ..ResourceConfig::default()
        }
    }

    /// A training plan ARN, as `TrainingPlanArn`'s pattern spells one.
    const PLAN: &str = "arn:aws:sagemaker:us-east-1:123456789012:training-plan/reserved";

    /// RULE: a configuration that offers candidate instance types names launchable compute
    /// exactly when the candidates are each a distinct type, the instance count is stated
    /// either on every candidate or once for the job, and no member a single-type
    /// configuration states its compute in sits beside the list.
    #[test]
    fn a_candidate_list_is_launchable_when_it_names_one_count_for_distinct_types() {
        // (case, configuration, the spot switch the request carried, the refusal expected)
        let rows: Vec<(&str, ResourceConfig, Option<bool>, Option<String>)> = vec![
            (
                "one candidate with its own count",
                preferring(vec![preference("ml.m5.large", Some(2), None)], None),
                None,
                None,
            ),
            (
                "five candidates, each with its own count",
                preferring(
                    vec![
                        preference("ml.m5.large", Some(1), None),
                        preference("ml.m5.xlarge", Some(2), None),
                        preference("ml.c5.xlarge", Some(3), None),
                        preference("ml.c5.2xlarge", Some(4), None),
                        preference("ml.m4.xlarge", Some(5), None),
                    ],
                    None,
                ),
                None,
                None,
            ),
            (
                "two candidates under one count for the job",
                preferring(
                    vec![
                        preference("ml.m5.large", None, None),
                        preference("ml.m5.xlarge", None, None),
                    ],
                    Some(4),
                ),
                Some(false),
                None,
            ),
            (
                "a candidate reserved under its own training plan",
                preferring(vec![preference("ml.m5.large", Some(1), Some(PLAN))], None),
                None,
                None,
            ),
            (
                "a count on only one of two candidates",
                preferring(
                    vec![
                        preference("ml.m5.large", Some(1), None),
                        preference("ml.m5.xlarge", None, None),
                    ],
                    None,
                ),
                None,
                Some(instance_preference_counts_are_partial(1, 2)),
            ),
            (
                "a count per candidate and for the job",
                preferring(vec![preference("ml.m5.large", Some(1), None)], Some(1)),
                None,
                Some(INSTANCE_PREFERENCE_COUNTS_ARE_DOUBLED.to_string()),
            ),
            (
                "a count in neither place",
                preferring(vec![preference("ml.m5.large", None, None)], None),
                None,
                Some(INSTANCE_PREFERENCE_COUNTS_ARE_ABSENT.to_string()),
            ),
            (
                "a candidate count of zero",
                preferring(vec![preference("ml.m5.large", Some(0), None)], None),
                None,
                Some(INSTANCE_TYPE_AND_COUNT_REQUIRED.to_string()),
            ),
            (
                "a job-level count of zero over two candidates",
                preferring(
                    vec![
                        preference("ml.m5.large", None, None),
                        preference("ml.m5.xlarge", None, None),
                    ],
                    Some(0),
                ),
                None,
                Some(INSTANCE_TYPE_AND_COUNT_REQUIRED.to_string()),
            ),
            (
                "a candidate naming no instance type",
                preferring(vec![preference("", Some(1), None)], None),
                None,
                Some(INSTANCE_TYPE_AND_COUNT_REQUIRED.to_string()),
            ),
            (
                "one type offered twice",
                preferring(
                    vec![
                        preference("ml.m5.large", Some(1), None),
                        preference("ml.m5.large", Some(2), None),
                    ],
                    None,
                ),
                None,
                Some(instance_preference_is_repeated("ml.m5.large")),
            ),
            (
                "candidates beside a single instance type",
                ResourceConfig {
                    instance_type: Some("ml.m5.large".to_string()),
                    ..preferring(vec![preference("ml.m5.xlarge", Some(1), None)], None)
                },
                None,
                Some(INSTANCE_PREFERENCES_ARE_EXCLUSIVE.to_string()),
            ),
            (
                "candidates beside a heterogeneous cluster",
                ResourceConfig {
                    instance_groups: Some(vec![group("ml.m5.large", 2)]),
                    ..preferring(vec![preference("ml.m5.xlarge", Some(1), None)], None)
                },
                None,
                Some(INSTANCE_PREFERENCES_ARE_EXCLUSIVE.to_string()),
            ),
            (
                "candidates beside a placement configuration",
                ResourceConfig {
                    instance_placement_config: Some(InstancePlacementConfig::default()),
                    ..preferring(vec![preference("ml.m5.xlarge", Some(1), None)], None)
                },
                None,
                Some(INSTANCE_PREFERENCES_ARE_EXCLUSIVE.to_string()),
            ),
            (
                "candidates for a job asking for managed spot training",
                preferring(vec![preference("ml.m5.large", Some(1), None)], None),
                Some(true),
                Some(INSTANCE_PREFERENCES_ARE_EXCLUSIVE.to_string()),
            ),
            (
                "a candidate's training plan beside the job's",
                ResourceConfig {
                    training_plan_arn: Some(PLAN.to_string()),
                    ..preferring(vec![preference("ml.m5.large", Some(1), Some(PLAN))], None)
                },
                None,
                Some(PREFERENCE_TRAINING_PLAN_IS_EXCLUSIVE.to_string()),
            ),
            (
                "the read-only selected type",
                ResourceConfig {
                    selected_instance_type: Some("ml.m5.large".to_string()),
                    ..preferring(vec![preference("ml.m5.large", Some(1), None)], None)
                },
                None,
                Some(SELECTED_INSTANCE_IS_READ_ONLY.to_string()),
            ),
            (
                "the read-only selected count on a single-type configuration",
                ResourceConfig {
                    selected_instance_count: Some(1),
                    ..config(Some("ml.m5.large"), Some(1), Some(30))
                },
                None,
                Some(SELECTED_INSTANCE_IS_READ_ONLY.to_string()),
            ),
        ];

        for (case, held, spot, expected) in rows {
            let refusal = resource_config_refusal(&held, spot);
            assert_eq!(
                refusal, expected,
                "case {case:?}: the refusal of this configuration, got {refusal:?}"
            );
        }
    }

    /// RULE: the candidate a job is launched on is the first of them, reported in the
    /// read-only pair with the count that candidate runs, and it is the only type the
    /// demand — and so the account's quota — counts.
    #[test]
    fn the_first_candidate_is_the_one_selected_and_the_only_one_counted() {
        /// One row: the case, the configuration, the type and count the launch selects
        /// from it, and whether that selection reserves capacity.
        type Row = (
            &'static str,
            ResourceConfig,
            Option<&'static str>,
            Option<i32>,
            bool,
        );

        let rows: Vec<Row> = vec![
            (
                "one candidate with its own count",
                preferring(vec![preference("ml.m5.large", Some(2), None)], None),
                Some("ml.m5.large"),
                Some(2),
                false,
            ),
            (
                "the first of three, each with its own count",
                preferring(
                    vec![
                        preference("ml.c5.xlarge", Some(3), None),
                        preference("ml.m5.large", Some(1), None),
                        preference("ml.m5.xlarge", Some(2), None),
                    ],
                    None,
                ),
                Some("ml.c5.xlarge"),
                Some(3),
                false,
            ),
            (
                "two candidates under one count for the job",
                preferring(
                    vec![
                        preference("ml.m5.xlarge", None, None),
                        preference("ml.m5.large", None, None),
                    ],
                    Some(4),
                ),
                Some("ml.m5.xlarge"),
                Some(4),
                false,
            ),
            (
                "the first candidate reserved under its own training plan",
                preferring(
                    vec![
                        preference("ml.m5.large", Some(1), Some(PLAN)),
                        preference("ml.m5.xlarge", Some(1), None),
                    ],
                    None,
                ),
                Some("ml.m5.large"),
                Some(1),
                true,
            ),
            (
                "a plan named only by a candidate the job was not launched on",
                preferring(
                    vec![
                        preference("ml.m5.large", Some(1), None),
                        preference("ml.m5.xlarge", Some(1), Some(PLAN)),
                    ],
                    None,
                ),
                Some("ml.m5.large"),
                Some(1),
                false,
            ),
            (
                "no candidates at all, which selects nothing",
                config(Some("ml.m5.large"), Some(2), Some(30)),
                None,
                None,
                false,
            ),
        ];

        for (case, mut held, instance_type, count, reserved) in rows {
            select_preferred_instance(&mut held);
            assert_eq!(
                (held.selected_instance_type.as_deref(), held.selected_instance_count),
                (instance_type, count),
                "case {case:?}: the candidate the job launched on, got {held:?}"
            );
            assert_eq!(
                runs_on_reserved_capacity(&held),
                reserved,
                "case {case:?}: expected reserved={reserved}, got {held:?}"
            );
            let demand = training_instance_demand(&held);
            let expected: BTreeMap<String, i64> = instance_type
                .zip(count)
                .map(|(instance_type, count)| {
                    [(instance_type.to_string(), i64::from(count))].into()
                })
                .unwrap_or_else(|| [("ml.m5.large".to_string(), 2)].into());
            assert_eq!(
                demand, expected,
                "case {case:?}: only the selected candidate holds instances, got {demand:?}"
            );
        }
    }

    /// RULE: a volume past the published per-instance quota, and instances past the
    /// account's quota for their type, are each refused; everything inside both is
    /// admitted.
    #[test]
    fn the_quotas_bound_the_volume_and_the_instances_of_each_type() {
        // (case, configuration, instances of ml.m5.large already held, refused)
        let rows: Vec<(&str, ResourceConfig, i64, bool)> = vec![
            (
                "a volume size of zero, which SageMaker selects for itself",
                config(Some("ml.m5.large"), Some(1), Some(0)),
                0,
                false,
            ),
            (
                "a volume at the published quota",
                config(Some("ml.m5.large"), Some(1), Some(TRAINING_VOLUME_SIZE_MAX_GB)),
                0,
                false,
            ),
            (
                "a volume one past the published quota",
                config(
                    Some("ml.m5.large"),
                    Some(1),
                    Some(TRAINING_VOLUME_SIZE_MAX_GB + 1),
                ),
                0,
                true,
            ),
            (
                "instances at the quota",
                config(Some("ml.m5.large"), Some(1_000), Some(30)),
                0,
                false,
            ),
            (
                "instances one past the quota",
                config(Some("ml.m5.large"), Some(1_001), Some(30)),
                0,
                true,
            ),
            (
                "instances that fit only because another type holds the rest",
                config(Some("ml.m5.large"), Some(500), Some(30)),
                500,
                false,
            ),
            (
                "instances past the quota once the account's own are counted",
                config(Some("ml.m5.large"), Some(501), Some(30)),
                500,
                true,
            ),
            (
                "a group past the quota for its own type",
                ResourceConfig {
                    instance_groups: Some(vec![group("ml.c5.xlarge", 1_001)]),
                    ..ResourceConfig::default()
                },
                0,
                true,
            ),
        ];

        for (case, held, in_use, refused) in rows {
            let refusal = resource_config_quota_refusal(&held, |instance_type| {
                if instance_type == "ml.m5.large" {
                    in_use
                } else {
                    0
                }
            });
            assert!(
                refusal.is_some() == refused,
                "case {case:?}: expected refused={refused}, got {refusal:?}"
            );
        }
    }

    /// RULE: a SIZE quota's refusal states the entry, the limit and the total this request
    /// asked for; a COUNT quota's states the entry, the limit, the account's utilisation and
    /// this request's delta.
    #[test]
    fn a_quota_refusal_states_the_entry_the_limit_and_what_the_request_asked_for() {
        let size = TRAINING_VOLUME_SIZE_MAX_GB + 1;
        let refusal =
            resource_config_quota_refusal(&config(Some("ml.m5.large"), Some(1), Some(size)), |_| 0);
        assert_eq!(
            refusal.as_deref(),
            Some(
                account_quota_total_requested_exceeded(
                    TRAINING_VOLUME_QUOTA_NAME,
                    VOLUME_SIZE_UNIT,
                    i64::from(TRAINING_VOLUME_SIZE_MAX_GB),
                    i64::from(size),
                )
                .as_str()
            ),
            "case \"a volume past its quota\": the refusal's message, got {refusal:?}"
        );

        let refusal =
            resource_config_quota_refusal(&config(Some("ml.m5.large"), Some(600), Some(30)), |_| {
                500
            });
        assert_eq!(
            refusal.as_deref(),
            Some(
                account_quota_exceeded(
                    &training_usage_quota_name("ml.m5.large"),
                    INSTANCES_UNIT,
                    DEFAULT_TRAINING_USAGE_QUOTA,
                    500,
                    600,
                )
                .as_str()
            ),
            "case \"instances past their quota\": the refusal's message, got {refusal:?}"
        );
    }

    /// RULE: the demand is counted per instance type, groups included, and a
    /// configuration naming no type is counted under its own label.
    #[test]
    fn the_demand_is_summed_per_instance_type() {
        let mut held = config(Some("ml.m5.large"), Some(2), Some(30));
        held.instance_groups = Some(vec![group("ml.m5.large", 3), group("ml.c5.xlarge", 4)]);
        let demand = training_instance_demand(&held);
        assert_eq!(
            demand.get("ml.m5.large").copied(),
            Some(5),
            "case \"a type named twice\": the counts add up, got {demand:?}"
        );
        assert_eq!(
            demand.get("ml.c5.xlarge").copied(),
            Some(4),
            "case \"a group's own type\": got {demand:?}"
        );

        let unnamed = training_instance_demand(&ResourceConfig {
            instance_count: Some(2),
            ..ResourceConfig::default()
        });
        assert_eq!(
            unnamed.get(UNNAMED_INSTANCE_TYPE).copied(),
            Some(2),
            "case \"no instance type\": the demand is counted under the unnamed label, got \
             {unnamed:?}"
        );
    }
}
