// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch alarm a health check is monitoring, as a reported health check
//! carries it.
//!
//! `HealthCheck$CloudWatchAlarmConfiguration` is "information about the CloudWatch
//! alarm that Amazon Route 53 is monitoring for this health check", and the check
//! that monitors one is the alarm-reading type
//! ([`super::HEALTH_CHECK_TYPE_CLOUDWATCH_METRIC`]): its whole input is the
//! `AlarmIdentifier` naming that alarm, which is what the evaluator in
//! [`super::health_check_status`] reads the alarm's STATE through. This module is
//! the other half of that read — the alarm's own CONFIGURATION, which is what the
//! reported health check carries: the metric the alarm watches, the statistic and
//! period it watches it over, and the comparison its evaluation makes.
//!
//! The alarm belongs to CloudWatch, so its configuration is read out of the
//! CloudWatch emulator's OWN alarm store through the shared engine — the same
//! store `PutMetricAlarm` writes and `DescribeAlarms` reads, and the same one the
//! evaluator reads an alarm's state from.
//!
//! What the health check carries is a COPY of those settings, taken when the check
//! was configured with that alarm: Route 53 copies the alarm's comparison operator,
//! threshold, evaluation periods, period, statistic, metric name and namespace at
//! that moment and keeps the copy when the alarm is later retuned, so a health
//! check's behaviour is stable while an alarm is being changed. Only configuring
//! the check with the alarm again — an `UpdateHealthCheck` naming it — takes the
//! alarm's settings as they are then. So this module is read on those two write
//! paths and the copy it returns is stored ON the health check
//! ([`super::health_check::StoredHealthCheck::monitored_alarm`]); a READ of a
//! health check reports the copy and reaches no other service's store at all.
//!
//! An alarm this service holds no reading of carries no configuration to report,
//! which is the absent member: a check of another type, a check whose alarm the
//! account never created (or has deleted), a CloudWatch that is not mounted beside
//! this service, and an alarm whose evaluation this API cannot describe —
//! `CloudWatchAlarmConfiguration` requires the metric, statistic, period,
//! evaluation periods, threshold and comparison operator of a single-metric alarm,
//! and its `Statistic` and `ComparisonOperator` carry fewer values than
//! CloudWatch's own, so an alarm over a metric-math expression, over an extended
//! statistic, or comparing by an operator this model does not carry has no such
//! configuration to report.

use ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch;

use super::HEALTH_CHECK_TYPE_CLOUDWATCH_METRIC;
use crate::ops::types::shared_types::{
    CloudWatchAlarmConfiguration, Dimension, HealthCheckConfig, COMPARISON_OPERATOR_VALUES,
    STATISTIC_VALUES,
};

/// Whether `value` is one of the values a modelled enum carries.
fn modelled(values: &[&str], value: &str) -> bool {
    values.contains(&value)
}

/// The alarm `config` is monitoring, or `None` when it monitors none.
pub fn monitored_alarm_name(config: &HealthCheckConfig) -> Option<&str> {
    if config.r#type != HEALTH_CHECK_TYPE_CLOUDWATCH_METRIC {
        return None;
    }
    config
        .alarm_identifier
        .as_ref()
        .map(|identifier| identifier.name.as_str())
}

/// The settings of the alarm named `alarm_name` as a health check configured with it
/// copies them, or `None` when the account holds no such alarm — or holds one this API
/// cannot describe.
///
/// Call it with this service's own store guard already released: the two stores are never
/// locked at once.
pub fn snapshot_of<Eng: Send + Sync + 'static>(
    engine: &Eng,
    alarm_name: &str,
) -> Option<CloudWatchAlarmConfiguration> {
    let state = cloudwatch::state::service_state(engine)?;
    let store = state.lock();
    alarm_configuration(&store.alarms.get(alarm_name)?.alarm)
}

/// The copy of its alarm's settings a health check configured with `config` takes, or
/// `None` when the configuration monitors no alarm this store can describe.
pub fn configuration<Eng: Send + Sync + 'static>(
    engine: &Eng,
    config: &HealthCheckConfig,
) -> Option<CloudWatchAlarmConfiguration> {
    snapshot_of(engine, monitored_alarm_name(config)?)
}

/// `alarm` as the `CloudWatchAlarmConfiguration` a health check monitoring it
/// copies, or `None` when the alarm has no such configuration to report.
///
/// Every member but `Dimensions` is required, and each is the alarm's own: the
/// metric it watches (`MetricName` / `Namespace` / `Dimensions`), the `Statistic`
/// and `Period` it watches it over, and the `EvaluationPeriods`, `Threshold` and
/// `ComparisonOperator` its evaluation compares by. An alarm that carries none of
/// them is not one a single metric and a standard statistic describe, so nothing is
/// reported for it rather than a configuration filled in with values the alarm does
/// not hold.
///
/// The statistic and the comparison are held to the value lists this service's own
/// model carries ([`STATISTIC_VALUES`], [`COMPARISON_OPERATOR_VALUES`]), which are
/// SMALLER than CloudWatch's: an alarm on a percentile or on an anomaly-detection
/// band compares by something `CloudWatchAlarmConfiguration` cannot express, so it
/// is reported as no configuration rather than as a value outside the enum.
fn alarm_configuration(
    alarm: &cloudwatch::ops::types::MetricAlarm,
) -> Option<CloudWatchAlarmConfiguration> {
    let statistic = alarm.statistic.clone()?;
    let comparison_operator = alarm.comparison_operator.clone()?;
    if !modelled(STATISTIC_VALUES, &statistic)
        || !modelled(COMPARISON_OPERATOR_VALUES, &comparison_operator)
    {
        return None;
    }
    Some(CloudWatchAlarmConfiguration {
        evaluation_periods: alarm.evaluation_periods?,
        threshold: alarm.threshold?,
        comparison_operator,
        period: alarm.period?,
        metric_name: alarm.metric_name.clone()?,
        namespace: alarm.namespace.clone()?,
        statistic,
        // The dimension set the alarm's metric is identified by, in the order
        // CloudWatch holds it; an alarm on an undimensioned metric reports no
        // dimension list at all.
        dimensions: alarm
            .dimensions
            .as_ref()
            .filter(|dimensions| !dimensions.is_empty())
            .map(|dimensions| {
                dimensions
                    .iter()
                    .map(|dimension| Dimension {
                        name: dimension.name.clone(),
                        value: dimension.value.clone(),
                    })
                    .collect()
            }),
    })
}
