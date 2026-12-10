// SPDX-License-Identifier: CC0-1.0

//! The idle resources Compute Optimizer finds in the account's LIVE inventory.
//!
//! Compute Optimizer "generates recommendations for idle resources that meet a specific set of
//! requirements" from the utilization it OBSERVES, so the resources it can find idle are the
//! account's own and the inputs are the ones the rightsizing analysis of each resource type
//! already reads: the Amazon EC2 instances the account runs and what was published for them
//! ([`analysed_instances`]), the Amazon EBS volumes it owns and whether Amazon EC2 holds each
//! attached ([`observed_volumes`]), its Amazon Aurora and RDS databases
//! ([`analysed_databases`]), its Amazon ECS services ([`analysed_ecs_service_rows`]) and its
//! Auto Scaling groups ([`AnalyzedAutoScalingGroup`]). A resource the idle analysis reports is
//! therefore a resource the account holds, and the `idle` member of a rightsizing
//! recommendation is True for exactly the resources reported here.
//!
//! The resource kinds Compute Optimizer reports ONLY as idle resources are the analysis this
//! store was built with ([`seed_idle_resource_analyses`]): the emulator holds no inventory
//! reader for them, so no live sweep can reach them. [`analysed_idle_resources`] is the WHOLE
//! idle analysis one regional endpoint holds — those records and the live ones together — and
//! every idle surface of this service reads it, so the reader, its export and the summary
//! cannot disagree about which resources are idle.
//!
//! Reads only: the inventories and the metric store are other services' state, and nothing here
//! writes to them or to this service's own store.

use super::*;
use crate::ops::types::{ECSServiceRecommendation, IDLE_METRIC_NAME_VALUES};

/// The ARN service namespace of an Amazon EC2 resource — an instance and an Amazon EBS volume
/// alike — which with the resource's own kind decides the `IdleRecommendationResourceType`
/// reported for it ([`idle_resource_type_of`]).
const EC2_ARN_SERVICE: &str = "ec2";

/// The share of a resource's own capacity a workload may use over the look-back period and
/// still leave the resource IDLE, as a percentage of that capacity.
///
/// Compute Optimizer states the condition as a resource that showed little to no utilization
/// and publishes no figure for "little to no", so this is the emulator's own: a resource whose
/// every capacity measurement peaked at or below one percent over the period was doing nothing
/// with what it is paid for. Stated once, and applied to every resource type whose analysis
/// measures utilization as a share of capacity, so no two idle findings of this service are
/// reached at different thresholds.
pub const IDLE_UTILIZATION_CEILING: f64 = 1.0;

/// The `IdleMetricName` values (`crate::ops::types::IDLE_METRIC_NAME_VALUES`) a live resource's
/// analysis can record, named so the rules below read as the model's own vocabulary.
pub const IDLE_METRIC_CPU: &str = "CPU";
/// See [`IDLE_METRIC_CPU`].
pub const IDLE_METRIC_MEMORY: &str = "Memory";
/// See [`IDLE_METRIC_CPU`].
pub const IDLE_METRIC_ENGINE_CPU_UTILIZATION: &str = "EngineCPUUtilization";
/// See [`IDLE_METRIC_CPU`].
pub const IDLE_METRIC_NETWORK_IN_BYTES_PER_SECOND: &str = "NetworkInBytesPerSecond";
/// See [`IDLE_METRIC_CPU`].
pub const IDLE_METRIC_NETWORK_OUT_BYTES_PER_SECOND: &str = "NetworkOutBytesPerSecond";
/// See [`IDLE_METRIC_CPU`].
pub const IDLE_METRIC_EBS_VOLUME_READ_IOPS: &str = "EBSVolumeReadIOPS";
/// See [`IDLE_METRIC_CPU`].
pub const IDLE_METRIC_EBS_VOLUME_WRITE_IOPS: &str = "EBSVolumeWriteIOPS";
/// See [`IDLE_METRIC_CPU`].
pub const IDLE_METRIC_DATABASE_CONNECTIONS: &str = "DatabaseConnections";

/// Each metric name a resource's OWN analysis reports, paired with the `IdleMetricName` the
/// idle analysis records that same measurement under.
///
/// A resource type names its metrics with its own enum — `MetricName` for an Amazon EC2
/// instance and an Auto Scaling group, `ECSServiceMetricName` for an Amazon ECS service,
/// `RDSDBMetricName` for a database — while an idle record names them with `IdleMetricName`,
/// and the enums spell several of the same measurements differently (`Cpu` against `CPU`,
/// `EBS_READ_OPS_PER_SECOND` against `EBSVolumeReadIOPS`). Stated once here, so one measurement
/// is one metric whichever analysis observed it, and a measurement the idle vocabulary has no
/// name for is no evidence an idle record can carry.
const IDLE_METRIC_NAMES: &[(&str, &str)] = &[
    (METRIC_CPU, IDLE_METRIC_CPU),
    (RDS_METRIC_CPU, IDLE_METRIC_CPU),
    (METRIC_MEMORY, IDLE_METRIC_MEMORY),
    (
        "NETWORK_IN_BYTES_PER_SECOND",
        IDLE_METRIC_NETWORK_IN_BYTES_PER_SECOND,
    ),
    (
        "NETWORK_OUT_BYTES_PER_SECOND",
        IDLE_METRIC_NETWORK_OUT_BYTES_PER_SECOND,
    ),
    ("EBS_READ_OPS_PER_SECOND", IDLE_METRIC_EBS_VOLUME_READ_IOPS),
    (
        "EBS_WRITE_OPS_PER_SECOND",
        IDLE_METRIC_EBS_VOLUME_WRITE_IOPS,
    ),
    (
        IDLE_METRIC_EBS_VOLUME_READ_IOPS,
        IDLE_METRIC_EBS_VOLUME_READ_IOPS,
    ),
    (
        IDLE_METRIC_EBS_VOLUME_WRITE_IOPS,
        IDLE_METRIC_EBS_VOLUME_WRITE_IOPS,
    ),
    (
        IDLE_METRIC_DATABASE_CONNECTIONS,
        IDLE_METRIC_DATABASE_CONNECTIONS,
    ),
];

/// Whether an `IdleMetricName` measures a share of the resource's own CAPACITY, which is what
/// makes [`IDLE_UTILIZATION_CEILING`] a reading of it: the processor and the memory a resource
/// is sized with, each measured as a percentage of what it provides
/// ([`metric_sized_by_instance_type`] states the same reading for an instance's own metrics).
///
/// Every other measurement of the vocabulary COUNTS the workload's own traffic — bytes,
/// operations, connections, invocations — which is a quantity with no capacity to be a share
/// of, so it is recorded as the evidence a reader reports and decides no finding.
pub fn idle_metric_measures_capacity_share(metric_name: &str) -> bool {
    metric_name == IDLE_METRIC_CPU
        || metric_name == IDLE_METRIC_MEMORY
        || metric_name == IDLE_METRIC_ENGINE_CPU_UTILIZATION
}

/// Whether the utilization `observed` on a live resource leaves it IDLE: every measurement of
/// a resource its own analysis sizes it by peaked at or below [`IDLE_UTILIZATION_CEILING`] over
/// the look-back period.
///
/// A resource the analysis measured no such capacity share for is NOT found idle: an idle
/// finding is a statement about how much of the resource was used, and nothing measured it. A
/// figure that is not finite measures nothing either, so it leaves the resource unreported
/// rather than silently idle.
///
/// The ONE idle test of this service, so the finding an idle reader reports for a resource and
/// the `idle` member its rightsizing reader reports for the same resource are one decision.
pub fn observed_idle(observed: &[IdleUtilizationMetric]) -> bool {
    let mut measured = false;
    for metric in observed {
        let Some(name) = metric.name.as_deref() else {
            continue;
        };
        if !idle_metric_measures_capacity_share(name) {
            continue;
        }
        measured = true;
        if !metric.value.is_finite() || metric.value > IDLE_UTILIZATION_CEILING {
            return false;
        }
    }
    measured
}

/// One utilization figure an idle record carries: the peak observed of `metric_name`, which is
/// the one statistic this API reports ("the Compute Optimizer API, Command Line Interface (CLI),
/// and SDKs return utilization metrics using only the `Maximum` statistic").
fn idle_metric(metric_name: &str, value: f64) -> IdleUtilizationMetric {
    debug_assert!(
        IDLE_METRIC_NAME_VALUES.contains(&metric_name),
        "an idle record may only carry a modelled IdleMetricName"
    );
    IdleUtilizationMetric {
        name: Some(metric_name.to_string()),
        statistic: Some(METRIC_STATISTIC_MAXIMUM.to_string()),
        value,
        // The analysis records no dimension breakdown of a resource's own utilization.
        dimensions: None,
    }
}

/// The utilization an idle record carries for a resource whose own analysis observed
/// `observed`, as `(metric name, statistic, value)` triples in that analysis's vocabulary.
///
/// The peaks alone are kept — the statistic this API reports — each under the `IdleMetricName`
/// the measurement is recorded as ([`IDLE_METRIC_NAMES`]), in the order the analysis observed
/// them, and one figure per metric: a measurement the idle vocabulary does not name is no
/// evidence this record can carry.
fn idle_utilization_metrics<'a>(
    observed: impl IntoIterator<Item = (Option<&'a str>, Option<&'a str>, f64)>,
) -> Vec<IdleUtilizationMetric> {
    let mut metrics: Vec<IdleUtilizationMetric> = Vec::new();
    for (name, statistic, value) in observed {
        if statistic != Some(METRIC_STATISTIC_MAXIMUM) {
            continue;
        }
        let Some(idle_name) = name.and_then(|name| {
            IDLE_METRIC_NAMES
                .iter()
                .find(|(observed_name, _)| *observed_name == name)
                .map(|(_, idle_name)| *idle_name)
        }) else {
            continue;
        };
        if metrics
            .iter()
            .any(|held| held.name.as_deref() == Some(idle_name))
        {
            continue;
        }
        metrics.push(idle_metric(idle_name, value));
    }
    metrics
}

/// The idle analysis of one Amazon EC2 instance the account runs, or `None` for an instance the
/// utilization observed on it does not leave idle ([`observed_idle`]).
///
/// The record is built from the SAME observation `GetEC2InstanceRecommendations` reports the
/// instance from ([`analysed_instances`]): the peaks observed on it are the evidence, what the
/// instance type costs per month is what dropping it would save, and its tags are Amazon EC2's
/// own — so the idle reader and the instance reader cannot disagree about the instance.
pub fn idle_instance_analysis(
    observed: &ObservedInstance,
    look_back_days: f64,
) -> Option<IdleResourceAnalysis> {
    let utilization = idle_utilization_metrics(observed.utilization.iter().map(|metric| {
        (
            Some(metric.name.as_str()),
            Some(metric.statistic.as_str()),
            metric.value,
        )
    }));
    observed_idle(&utilization).then(|| IdleResourceAnalysis {
        account_id: observed.account_id.clone(),
        arn_service: EC2_ARN_SERVICE.to_string(),
        arn_resource: format!("instance/{}", observed.instance_id),
        finding: IDLE_FINDING_IDLE.to_string(),
        utilization_metrics: utilization,
        days_observed: look_back_days,
        monthly_cost: observed.current.monthly_cost(),
        tags: observed.tags.clone(),
    })
}

/// The idle analysis of one Amazon EBS volume the account owns, or `None` for a volume Amazon
/// EC2 holds attached to an instance.
///
/// `Unattached` is the `IdleFinding` of a volume attached to nothing: Amazon EBS publishes a
/// volume's utilization while it is attached to a running instance, so a volume no instance
/// holds carries no workload at all while its account keeps paying for every provisioned GiB.
/// The evidence is the demand observed on it over the period — no operation and no byte for a
/// volume nothing has been using — read from the same samples
/// `GetEBSVolumeRecommendations` reports the volume's utilization from.
pub fn idle_volume_analysis(
    volume: &ObservedVolume,
    look_back_days: f64,
) -> Option<IdleResourceAnalysis> {
    if volume.attached {
        return None;
    }
    Some(IdleResourceAnalysis {
        account_id: volume.account_id.clone(),
        arn_service: EC2_ARN_SERVICE.to_string(),
        arn_resource: format!("volume/{}", volume.volume_id),
        finding: IDLE_FINDING_UNATTACHED.to_string(),
        utilization_metrics: vec![
            idle_metric(
                EBS_METRIC_READ_OPS_PER_SECOND,
                volume.peak(look_back_days, |sample| sample.read_ops_per_second),
            ),
            idle_metric(
                EBS_METRIC_WRITE_OPS_PER_SECOND,
                volume.peak(look_back_days, |sample| sample.write_ops_per_second),
            ),
            idle_metric(
                EBS_METRIC_CONSUMED_BYTES,
                volume.peak(look_back_days, VolumeSample::consumed_bytes),
            ),
        ],
        days_observed: look_back_days,
        monthly_cost: volume_monthly_cost(&volume.configuration).unwrap_or_default(),
        tags: volume.tags.clone(),
    })
}

/// The idle analysis of one Amazon Aurora or RDS database of the account, or `None` for a
/// database the utilization observed on it does not leave idle ([`observed_idle`]).
///
/// `resource` is the findings-catalog row the database analysis holds for it
/// ([`analysed_databases`]), which carries the database's identity, what it costs its account
/// per month and the utilization observed on it — so the record reported here and the
/// `RDSDBRecommendation` the same row yields are one analysis seen twice. A row the analysis
/// recorded no database observation on states nothing about the database's utilization, so it
/// reaches no idle finding either.
pub fn idle_database_analysis(
    resource: &AnalysedResource,
    look_back_days: f64,
) -> Option<IdleResourceAnalysis> {
    let detail = resource.rds_database.as_ref()?;
    let utilization = idle_utilization_metrics(detail.utilization_metrics.iter().map(|metric| {
        (
            metric.name.as_deref(),
            metric.statistic.as_deref(),
            metric.value,
        )
    }));
    observed_idle(&utilization).then(|| IdleResourceAnalysis {
        account_id: resource.account_id.clone(),
        arn_service: resource.arn_service.clone(),
        arn_resource: resource.arn_resource.clone(),
        finding: IDLE_FINDING_IDLE.to_string(),
        utilization_metrics: utilization,
        days_observed: look_back_days,
        monthly_cost: resource.current_monthly_cost,
        // A database recommendation reports no tags (`RDSDBRecommendation` declares no such
        // member), so the analysis recorded none for it.
        tags: Vec::new(),
    })
}

/// The idle analysis of one Amazon ECS service of the account, or `None` for a service the
/// utilization observed on it does not leave idle ([`observed_idle`]).
///
/// `row` and `recommendation` are the two readings of ONE analysed service
/// ([`analysed_ecs_service_rows`]): the row carries what the service's tasks cost per month and
/// the service's identity, the recommendation the utilization observed on it and its tags — so
/// the record reported here cannot disagree with what `GetECSServiceRecommendations` reports
/// about the same service.
pub fn idle_ecs_service_analysis(
    row: &AnalysedResource,
    recommendation: &ECSServiceRecommendation,
    look_back_days: f64,
) -> Option<IdleResourceAnalysis> {
    let utilization = idle_utilization_metrics(
        recommendation
            .utilization_metrics
            .iter()
            .flatten()
            .map(|metric| {
                (
                    metric.name.as_deref(),
                    metric.statistic.as_deref(),
                    metric.value,
                )
            }),
    );
    observed_idle(&utilization).then(|| IdleResourceAnalysis {
        account_id: row.account_id.clone(),
        arn_service: row.arn_service.clone(),
        arn_resource: row.arn_resource.clone(),
        finding: IDLE_FINDING_IDLE.to_string(),
        utilization_metrics: utilization,
        days_observed: look_back_days,
        monthly_cost: row.current_monthly_cost,
        tags: recommendation
            .tags
            .iter()
            .flatten()
            .map(|tag| {
                (
                    tag.key.clone().unwrap_or_default(),
                    tag.value.clone().unwrap_or_default(),
                )
            })
            .collect(),
    })
}

/// The idle analysis of one Auto Scaling group of the account, or `None` for a group the
/// utilization observed on it does not leave idle ([`observed_idle`]).
///
/// The record is built from the SAME analysis `GetAutoScalingGroupRecommendations` reports the
/// group from: the peaks observed across its instances are the evidence and what the group's
/// desired capacity costs per month is what dropping it would save.
pub fn idle_auto_scaling_group_analysis(
    group: &AnalyzedAutoScalingGroup,
    look_back_days: f64,
) -> Option<IdleResourceAnalysis> {
    let utilization = idle_utilization_metrics(
        group
            .utilization
            .iter()
            .map(|(name, value)| (Some(name.as_str()), Some(METRIC_STATISTIC_MAXIMUM), *value)),
    );
    observed_idle(&utilization).then(|| IdleResourceAnalysis {
        account_id: group.account_id.clone(),
        arn_service: AUTO_SCALING_ARN_SERVICE.to_string(),
        arn_resource: group.arn_resource(),
        finding: IDLE_FINDING_IDLE.to_string(),
        utilization_metrics: utilization,
        days_observed: look_back_days,
        monthly_cost: group.current.monthly_cost(),
        // An Auto Scaling group recommendation reports no tags
        // (`AutoScalingGroupRecommendation` declares no such member), so the analysis recorded
        // none for it.
        tags: Vec::new(),
    })
}

/// The WHOLE idle resource analysis one regional endpoint holds for `account_id`: the resources
/// of the account's live inventory the analysis finds idle, and the records this store was built
/// with for the resource kinds Compute Optimizer reports only as idle resources.
///
/// The ONE selection every idle surface of this service reads — `GetIdleRecommendations`, the
/// export of the same records and the summary that counts them — so no two of them can disagree
/// about which of the account's resources are idle, and the `idle` member of a rightsizing
/// recommendation is True for exactly the resources reported here.
///
/// The gate is the one every reader of this service applies ([`Enrollment::analysis_visible`]),
/// which each sweep read below applies for itself: an account that never opted in, one that
/// opted out and one whose analysis is not due yet hold no idle analysis at all, whatever their
/// inventory holds.
///
/// The live records are ordered by the resource's own identity, so the sequence a page of this
/// analysis walks is the same sequence on every call, whatever order another service's store
/// iterates its resources in.
pub fn analysed_idle_resources<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &ComAmazonawsComputeoptimizerComputeoptimizerserviceState,
    region: &str,
    account_id: &str,
    now: f64,
) -> Vec<IdleResourceAnalysis> {
    // The records the store was built with, which no live sweep can reach.
    let mut analyses: Vec<IdleResourceAnalysis> = store
        .visible_idle_recommendations()
        .filter(|analysis| analysis.account_id == account_id)
        .cloned()
        .collect();
    let mut live: Vec<IdleResourceAnalysis> = Vec::new();

    // The Amazon EC2 instances the account runs, analysed under the look-back period in force
    // for each of them — the window the utilization read for it was observed over.
    for instance in analysed_instances(engine, store, region, account_id, now) {
        let look_back_days = look_back_period_in_days(
            &store
                .effective_preferences_for(
                    &instance.instance_arn(region),
                    RESOURCE_TYPE_EC2_INSTANCE,
                    &instance.account_id,
                )
                .look_back_period,
        );
        live.extend(idle_instance_analysis(&instance, look_back_days));
    }

    // The Amazon EBS volumes the account owns, whether or not utilization was published for
    // them: a volume attached to nothing is idle BECAUSE nothing holds it, so the record does
    // not wait on a series Amazon EBS only publishes while it is attached.
    for volume in observed_volumes(engine, store, region, account_id, now) {
        let look_back_days = look_back_period_in_days(
            &store
                .effective_preferences_for(
                    &volume.volume_arn(region),
                    RESOURCE_TYPE_EBS_VOLUME,
                    &volume.account_id,
                )
                .look_back_period,
        );
        live.extend(idle_volume_analysis(&volume, look_back_days));
    }

    // The account's Amazon Aurora and RDS databases.
    for database in analysed_databases(engine, store, region, account_id, now) {
        let look_back_days = look_back_period_in_days(
            &store
                .effective_preferences_for(
                    &database.arn_in(region),
                    SOURCE_TYPE_RDS_DB_INSTANCE,
                    &database.account_id,
                )
                .look_back_period,
        );
        live.extend(idle_database_analysis(&database, look_back_days));
    }

    // The account's Amazon ECS services, each analysed over the window its own recommendation
    // states it was analysed over.
    for (row, recommendation) in analysed_ecs_service_rows(engine, store, region, account_id, now) {
        let look_back_days = recommendation.lookback_period_in_days;
        live.extend(idle_ecs_service_analysis(
            &row,
            &recommendation,
            look_back_days,
        ));
    }

    // The account's Auto Scaling groups, whose analysis is this store's own.
    for group in store.visible_auto_scaling_group_analyses() {
        if group.account_id != account_id {
            continue;
        }
        let look_back_days = look_back_period_in_days(
            &store
                .effective_preferences_for(
                    &group.arn_in(region),
                    RESOURCE_TYPE_AUTO_SCALING_GROUP,
                    &group.account_id,
                )
                .look_back_period,
        );
        live.extend(idle_auto_scaling_group_analysis(group, look_back_days));
    }

    live.sort_by_key(IdleResourceAnalysis::identity);
    analyses.extend(live);
    analyses
}

/// Whether the idle analysis `analyses` holds the resource `resource_arn` names — what the
/// `idle` member of that resource's rightsizing recommendation states, and what the `Idle`
/// column of an export of it carries.
///
/// The lookup is region-free, as every lookup of an idle record is
/// ([`IdleRecommendationStore::get`]): an ARN naming the resource at any regional endpoint
/// finds the record the analysis holds for it.
pub fn reported_idle(analyses: &[IdleResourceAnalysis], resource_arn: &str) -> bool {
    identity_of_arn(resource_arn).is_some_and(|identity| {
        analyses
            .iter()
            .any(|analysis| analysis.identity() == identity)
    })
}

/// The idle analysis `account_id` owns, grouped by the `RecommendationSourceType` a summary of
/// it is reported under ([`source_type_of_idle_resource_type`]) and keyed by it, so the summary
/// reader walks the idle groups in the SAME order it walks the findings catalog's
/// ([`ComAmazonawsComputeoptimizerComputeoptimizerserviceState::analysed_resources_by_type`])
/// and the two agree on which group a resource belongs to.
///
/// `analyses` is the whole analysis one endpoint holds ([`analysed_idle_resources`]), so a group
/// the account holds no idle resource of is absent rather than summarised, and a record of a
/// resource kind the idle vocabulary does not cover is in no group at all.
pub fn idle_analyses_by_source_type<'a>(
    analyses: &'a [IdleResourceAnalysis],
    account_id: &str,
) -> BTreeMap<&'static str, Vec<&'a IdleResourceAnalysis>> {
    let mut grouped: BTreeMap<&'static str, Vec<&IdleResourceAnalysis>> = BTreeMap::new();
    for analysis in analyses {
        if analysis.account_id != account_id {
            continue;
        }
        let Some(source_type) = analysis
            .resource_type()
            .and_then(source_type_of_idle_resource_type)
        else {
            continue;
        };
        grouped.entry(source_type).or_default().push(analysis);
    }
    grouped
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The metric names each resource type's own analysis observes a capacity share under, so a
    /// case below states the utilization in the vocabulary of the analysis it is read from.
    const OBSERVED_CPU: &str = METRIC_CPU;
    const OBSERVED_MEMORY: &str = METRIC_MEMORY;

    fn observed_metrics(observed: &[(&str, f64)]) -> Vec<IdleUtilizationMetric> {
        idle_utilization_metrics(
            observed
                .iter()
                .map(|(name, value)| (Some(*name), Some(METRIC_STATISTIC_MAXIMUM), *value)),
        )
    }

    /// One row of the idle table below: what the case is, the peaks one analysis observed as
    /// `(metric name, value)` pairs in its own vocabulary, and whether that leaves the resource
    /// idle.
    type ObservedCase = (&'static str, &'static [(&'static str, f64)], bool);

    #[test]
    fn a_resource_is_idle_when_every_capacity_share_observed_stayed_under_the_ceiling() {
        // Each case: what it is, the peaks one analysis observed, and whether that leaves the
        // resource idle. The rows differ along what the rule generalises over — which metrics
        // were measured, how far under or over the ceiling they peaked, and whether a
        // measurement of the workload's own traffic is beside them.
        let cases: &[ObservedCase] = &[
            ("nothing observed at all", &[], false),
            ("processor alone, flat", &[(OBSERVED_CPU, 0.0)], true),
            (
                "processor alone, just under the ceiling",
                &[(OBSERVED_CPU, IDLE_UTILIZATION_CEILING - 0.01)],
                true,
            ),
            (
                "processor alone, at the ceiling",
                &[(OBSERVED_CPU, IDLE_UTILIZATION_CEILING)],
                true,
            ),
            (
                "processor alone, just over the ceiling",
                &[(OBSERVED_CPU, IDLE_UTILIZATION_CEILING + 0.01)],
                false,
            ),
            (
                "processor and memory both flat",
                &[(OBSERVED_CPU, 0.2), (OBSERVED_MEMORY, 0.4)],
                true,
            ),
            (
                "an idle processor beside memory that is in use",
                &[(OBSERVED_CPU, 0.2), (OBSERVED_MEMORY, 42.0)],
                false,
            ),
            (
                "memory that is in use beside an idle processor",
                &[(OBSERVED_MEMORY, 0.4), (OBSERVED_CPU, 60.0)],
                false,
            ),
            (
                "a database's own spelling of the processor",
                &[(RDS_METRIC_CPU, 0.5), (IDLE_METRIC_DATABASE_CONNECTIONS, 0.0)],
                true,
            ),
            (
                "traffic observed beside an idle processor: the traffic decides nothing",
                &[
                    (OBSERVED_CPU, 0.5),
                    ("NETWORK_IN_BYTES_PER_SECOND", 4_096.0),
                    ("EBS_READ_OPS_PER_SECOND", 12.0),
                ],
                true,
            ),
            (
                "traffic alone, with no capacity share measured",
                &[("NETWORK_IN_BYTES_PER_SECOND", 0.0)],
                false,
            ),
            (
                "a figure that measures nothing",
                &[(OBSERVED_CPU, f64::NAN)],
                false,
            ),
        ];
        for (case, observed, expected) in cases {
            let metrics = observed_metrics(observed);
            let actual = observed_idle(&metrics);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected idle {expected}, got {actual} from {metrics:?}"
            );
        }
    }

    #[test]
    fn the_evidence_recorded_is_the_peaks_in_the_models_own_idle_vocabulary() {
        // Each case: the metric and statistic one analysis observed, and the `IdleMetricName`
        // the idle record carries it under — or none, for a measurement the idle vocabulary does
        // not name and for a statistic this API does not report.
        let cases: &[(&str, &str, Option<&str>)] = &[
            (METRIC_CPU, METRIC_STATISTIC_MAXIMUM, Some(IDLE_METRIC_CPU)),
            (
                RDS_METRIC_CPU,
                METRIC_STATISTIC_MAXIMUM,
                Some(IDLE_METRIC_CPU),
            ),
            (
                METRIC_MEMORY,
                METRIC_STATISTIC_MAXIMUM,
                Some(IDLE_METRIC_MEMORY),
            ),
            (
                "NETWORK_OUT_BYTES_PER_SECOND",
                METRIC_STATISTIC_MAXIMUM,
                Some(IDLE_METRIC_NETWORK_OUT_BYTES_PER_SECOND),
            ),
            (
                "EBS_WRITE_OPS_PER_SECOND",
                METRIC_STATISTIC_MAXIMUM,
                Some(IDLE_METRIC_EBS_VOLUME_WRITE_IOPS),
            ),
            // A measurement no `IdleMetricName` names: the instance's disk operations.
            ("DISK_READ_OPS_PER_SECOND", METRIC_STATISTIC_MAXIMUM, None),
            // "Return utilization metrics using only the `Maximum` statistic".
            (METRIC_CPU, METRIC_STATISTIC_AVERAGE, None),
        ];
        for (observed_name, statistic, expected) in cases {
            let metrics = idle_utilization_metrics([(
                Some(*observed_name),
                Some(*statistic),
                7.5_f64,
            )]);
            let recorded = metrics
                .first()
                .and_then(|metric| metric.name.clone())
                .map(|name| name.to_string());
            assert_eq!(
                recorded.as_deref(),
                *expected,
                "case {observed_name:?}/{statistic:?}: expected {expected:?}, got {recorded:?}"
            );
            assert!(
                metrics.len() <= 1,
                "case {observed_name:?}/{statistic:?}: one observation records one metric, got \
                 {metrics:?}"
            );
            if let Some(metric) = metrics.first() {
                assert_eq!(
                    metric.statistic.as_deref(),
                    Some(METRIC_STATISTIC_MAXIMUM),
                    "case {observed_name:?}: an idle record carries the peak, got {metric:?}"
                );
                assert!(
                    (metric.value - 7.5).abs() < f64::EPSILON,
                    "case {observed_name:?}: the figure observed is the figure recorded, got \
                     {metric:?}"
                );
            }
        }
    }

    #[test]
    fn an_auto_scaling_group_is_idle_exactly_when_its_observed_peaks_are() {
        // The rule reaches a group through its own analysis, so a group whose instances were
        // doing nothing is reported idle, priced at what its desired capacity costs, and a
        // group carrying a workload is not reported at all.
        let group = |cpu: f64, memory: f64| AnalyzedAutoScalingGroup {
            account_id: ::engine::emulator_account_id().to_string(),
            group_id: "6f3a7a2c-0d6c-4a3e-9c2b-0a1b2c3d4e59".to_string(),
            name: "idle-fleet-asg".to_string(),
            current: GroupConfiguration {
                instance_types: vec!["m5.large".to_string()],
                allocation_strategy: None,
                desired_capacity: 2,
                min_size: 1,
                max_size: 4,
                vcpus: 2.0,
                memory_gib: 8.0,
                hourly_price: 0.096,
                architecture: CPU_ARCHITECTURE_CURRENT.to_string(),
                performance_risk: 0.0,
            },
            utilization: vec![
                (METRIC_CPU.to_string(), cpu),
                (METRIC_MEMORY.to_string(), memory),
            ],
            current_performance_risk: PERFORMANCE_RISK_VERY_LOW.to_string(),
            inferred_workload_types: Vec::new(),
            candidates: Vec::new(),
            savings_plans_discount_rate: 0.0,
        };
        let cases: &[(&str, f64, f64, bool)] = &[
            ("a fleet nothing is using", 0.0, 0.3, true),
            ("a fleet whose processors are busy", 44.0, 0.3, false),
            ("a fleet whose memory is in use", 0.2, 61.0, false),
        ];
        for (case, cpu, memory, expected) in cases {
            let analysed = group(*cpu, *memory);
            let idle = idle_auto_scaling_group_analysis(&analysed, 14.0);
            assert_eq!(
                idle.is_some(),
                *expected,
                "case {case:?}: expected an idle record {expected}, got {idle:?}"
            );
            let Some(idle) = idle else { continue };
            assert_eq!(
                idle.resource_type(),
                Some("AutoScalingGroup"),
                "case {case:?}: a group is reported as its own idle resource type, got {idle:?}"
            );
            let expected_cost = analysed.current.monthly_cost();
            assert!(
                (idle.monthly_cost - expected_cost).abs() < 0.01,
                "case {case:?}: expected the group's own monthly cost {expected_cost}, got {}",
                idle.monthly_cost
            );
            assert_eq!(
                idle.finding, IDLE_FINDING_IDLE,
                "case {case:?}: a resource showing next to no utilization is Idle, got {idle:?}"
            );
        }
    }

    #[test]
    fn an_unattached_volume_is_idle_whatever_was_published_for_it() {
        // `Unattached` is a statement about the volume's ATTACHMENT, so the finding follows the
        // inventory rather than the demand: a volume no instance holds is reported however much
        // was published for it, and an attached volume is not reported at all.
        let volume = |attached: bool, read_ops: f64| ObservedVolume {
            volume_id: "vol-0a1b2c3d4e5f60021".to_string(),
            account_id: ::engine::emulator_account_id().to_string(),
            configuration: VolumeConfiguration {
                volume_type: Some(VOLUME_TYPE_GP3.to_string()),
                volume_size: 120,
                volume_baseline_iops: 3_000,
                volume_burst_iops: 0,
                volume_baseline_throughput: 125,
                volume_burst_throughput: 0,
                root_volume: Some(false),
            },
            attached,
            tags: vec![("Owner".to_string(), "TeamA".to_string())],
            samples: vec![VolumeSample {
                days_ago: 1.0,
                read_ops_per_second: read_ops,
                ..VolumeSample::default()
            }],
        };
        let cases: &[(&str, bool, f64, bool)] = &[
            ("a volume no instance holds", false, 0.0, true),
            (
                "a volume no instance holds, with demand published for it",
                false,
                42.0,
                true,
            ),
            ("a volume an instance is using", true, 42.0, false),
            ("a volume an instance holds but is not using", true, 0.0, false),
        ];
        for (case, attached, read_ops, expected) in cases {
            let observed = volume(*attached, *read_ops);
            let idle = idle_volume_analysis(&observed, 14.0);
            assert_eq!(
                idle.is_some(),
                *expected,
                "case {case:?}: expected an idle record {expected}, got {idle:?}"
            );
            let Some(idle) = idle else { continue };
            assert_eq!(
                idle.finding, IDLE_FINDING_UNATTACHED,
                "case {case:?}: a volume attached to nothing is Unattached, got {idle:?}"
            );
            assert_eq!(
                idle.resource_type(),
                Some("EBSVolume"),
                "case {case:?}: a volume is reported as its own idle resource type, got {idle:?}"
            );
            let peak = idle
                .utilization_metrics
                .iter()
                .find(|metric| metric.name.as_deref() == Some(EBS_METRIC_READ_OPS_PER_SECOND))
                .map(|metric| metric.value);
            assert_eq!(
                peak,
                Some(*read_ops),
                "case {case:?}: the evidence is the demand observed, got {:?}",
                idle.utilization_metrics
            );
        }
    }
}
