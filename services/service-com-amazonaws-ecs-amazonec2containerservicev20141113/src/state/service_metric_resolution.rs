// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION a service's own `AWS/ECS` utilization metrics are collected at.
//!
//! # The rule this module implements
//!
//! A service may state an optional monitoring configuration
//! (`CreateServiceRequest$monitoring` / `UpdateServiceRequest$monitoring`), "which defines the
//! resolution for the service-level `CPUUtilization` and `MemoryUtilization` Amazon CloudWatch
//! metrics. When not specified, Amazon ECS uses the default resolution of
//! [60][`DEFAULT_METRIC_RESOLUTION_SECONDS`] seconds." Each entry of its
//! `metricConfigurations` names the metrics it configures (`MetricConfiguration$metricNames`:
//! "The supported metric names are `CPUUtilization` and `MemoryUtilization`") and the
//! resolution they are collected at (`MetricConfiguration$resolutionSeconds`: "The resolution,
//! in seconds, at which to collect the metrics. The valid values are 20 and 60").
//!
//! The configuration is part of the workload configuration a release CAPTURES, so what a
//! service is COLLECTED at is what the service revision it has released states
//! (`ServiceRevision$monitoring`) rather than what a request happens to carry: a call that
//! changes it releases a new revision, and until that release the service goes on being
//! collected at the resolution the deployed revision states.
//!
//! This is the one place that reading is made, so every reader of it agrees: the publisher that
//! stamps the datapoints ([`super::service_utilization`]) and anything outside this crate that
//! depends on the resolution a service publishes at — an Application Auto Scaling
//! target-tracking policy over a high-resolution predefined metric is only supported on a
//! service whose metrics are collected at that resolution.

use super::*;

/// The resolution, in seconds, a service with no monitoring configuration collects its metrics
/// at: "When not specified, Amazon ECS uses the default resolution of `60` seconds."
pub const DEFAULT_METRIC_RESOLUTION_SECONDS: i32 = 60;

/// The resolutions ONE service collects its two utilization metrics at, in seconds.
///
/// Both members default to [`DEFAULT_METRIC_RESOLUTION_SECONDS`], so a service that configured
/// one metric alone leaves the other at the default, exactly as a service that configured
/// neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetricResolutions {
    /// The resolution `CPUUtilization` is collected at.
    pub cpu_seconds: i32,
    /// The resolution `MemoryUtilization` is collected at.
    pub memory_seconds: i32,
}

impl Default for MetricResolutions {
    fn default() -> Self {
        Self {
            cpu_seconds: DEFAULT_METRIC_RESOLUTION_SECONDS,
            memory_seconds: DEFAULT_METRIC_RESOLUTION_SECONDS,
        }
    }
}

impl MetricResolutions {
    /// The resolutions `monitoring` states, with every metric it does not name left at the
    /// default.
    ///
    /// A later entry that names a metric an earlier one already named states the resolution of
    /// that metric: the list is read in order, so the configuration as a whole has one
    /// resolution per metric.
    pub fn of_configuration(monitoring: Option<&MonitoringConfiguration>) -> Self {
        let mut resolutions = Self::default();
        let Some(configurations) = monitoring.and_then(|monitoring| {
            monitoring
                .metric_configurations
                .as_ref()
                .filter(|entries| !entries.is_empty())
        }) else {
            return resolutions;
        };
        for configuration in configurations {
            for metric_name in &configuration.metric_names {
                match metric_name.as_str() {
                    METRIC_CPU_UTILIZATION => {
                        resolutions.cpu_seconds = configuration.resolution_seconds;
                    }
                    METRIC_MEMORY_UTILIZATION => {
                        resolutions.memory_seconds = configuration.resolution_seconds;
                    }
                    // A metric name outside the two the member documents configures neither of
                    // them, so it leaves both at the resolution they already hold.
                    _ => {}
                }
            }
        }
        resolutions
    }

    /// The resolution `metric_name` is collected at, for one of the two metrics a monitoring
    /// configuration covers, and the default for any other series.
    pub fn of_metric(&self, metric_name: &str) -> i32 {
        match metric_name {
            METRIC_CPU_UTILIZATION => self.cpu_seconds,
            METRIC_MEMORY_UTILIZATION => self.memory_seconds,
            _ => DEFAULT_METRIC_RESOLUTION_SECONDS,
        }
    }

    /// The FINEST of the resolutions, which is how often this service owes a datapoint at all.
    pub fn finest_seconds(&self) -> i32 {
        self.cpu_seconds
            .min(self.memory_seconds)
            .clamp(1, DEFAULT_METRIC_RESOLUTION_SECONDS)
    }
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// The resolutions the service `(cluster_name, service_name)` collects its utilization
    /// metrics at, read off the service revision it has RELEASED, or `None` when this store
    /// holds no such active service.
    ///
    /// The revision is where a released configuration is read, as it is for everything else a
    /// release captured; a service whose release captured no revision of its own is read from
    /// the configuration it holds, which is what such a release was deploying.
    pub fn service_metric_resolutions(
        &self,
        cluster_name: &str,
        service_name: &str,
    ) -> Option<MetricResolutions> {
        let service = self
            .services
            .get(&(cluster_name.to_string(), service_name.to_string()))
            .filter(|service| service.is_active())?;
        let released = self
            .service_revisions
            .get(&service.service_revision_arn)
            .map_or(service.monitoring.as_ref(), |revision| {
                revision.monitoring.as_ref()
            });
        Some(MetricResolutions::of_configuration(released))
    }

    /// The resolution, in seconds, the service `(cluster_name, service_name)` collects
    /// `metric_name` at, or `None` when this store holds no such active service.
    pub fn service_metric_resolution_seconds(
        &self,
        cluster_name: &str,
        service_name: &str,
        metric_name: &str,
    ) -> Option<i32> {
        self.service_metric_resolutions(cluster_name, service_name)
            .map(|resolutions| resolutions.of_metric(metric_name))
    }
}

/// The resolutions the service `(cluster_name, service_name)` of the ECS store on `engine`
/// collects its utilization metrics at, or `None` when that engine holds no such active
/// service.
///
/// The way ANOTHER service reads this: it takes the ECS store's lock for the read and releases
/// it before answering, so no caller holds two stores at once.
pub fn service_metric_resolutions<Eng: Send + Sync + 'static>(
    engine: &Eng,
    cluster_name: &str,
    service_name: &str,
) -> Option<MetricResolutions> {
    let store = service_state(engine)?;
    let resolutions = store
        .lock()
        .service_metric_resolutions(cluster_name, service_name);
    resolutions
}
