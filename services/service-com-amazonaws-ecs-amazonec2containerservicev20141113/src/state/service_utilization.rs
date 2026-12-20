// SPDX-License-Identifier: CC0-1.0

//! The `AWS/ECS` UTILIZATION series a SERVICE publishes while it holds a running task.
//!
//! # The rule this module implements
//!
//! Amazon ECS publishes the CPU and the memory a service's tasks use as the `AWS/ECS` metrics
//! [`METRIC_CPU_UTILIZATION`] and [`METRIC_MEMORY_UTILIZATION`] — each a PERCENTAGE
//! ([`PERCENT_UNIT`]) of what the service's tasks were GIVEN, which is why neither is ever
//! negative and neither passes 100 — dimensioned on exactly the service they measure: the
//! pair [`CLUSTER_DIMENSION`] + [`SERVICE_DIMENSION`] (the ECS developer guide's "Service
//! utilization", whose formula divides what the tasks of one service use by what that
//! service's task definition reserves; what stands for each of those two reservations here is
//! below). That pair is the whole series identity: it is what a per-service alarm and an
//! Application Auto Scaling target-tracking policy select, so a service that publishes nothing
//! leaves every such alarm without data.
//!
//! A SERVICE-level series therefore exists for a service and never for a cluster alone. The
//! cluster-wide UTILIZATION of the same namespace is a different measurement — it divides what
//! the cluster's tasks use by what its registered CONTAINER INSTANCES offer — and nothing here
//! measures a container instance's consumption, so no `ClusterName`-only utilization series is
//! published at all: a cluster running Fargate tasks has no container instance to measure, and
//! an alarm on that dimension alone receives no utilization data, which is what tells the two
//! dimension sets apart. What the cluster's registered container instances have been RESERVED
//! for is a figure the registrations themselves report, and that pair of cluster-wide series is
//! published on exactly that dimension ([`super::cluster_reservation_series`]).
//!
//! The series is the base namespace's, so it has nothing to do with the `containerInsights`
//! cluster setting: that setting decides whether the cluster publishes the Container Insights
//! namespace beside this one ([`super::container_insights`]), and a service of a cluster it is
//! off for publishes these two metrics all the same.
//!
//! The datapoints go into the CloudWatch emulator's OWN metric store — the same store
//! `PutMetricData` writes and `GetMetricStatistics` / `GetMetricData` / `ListMetrics` read —
//! reached through the shared engine, so one metric has one home and the publishers cannot
//! drift (the Container Insights counts beside it and the Elastic Load Balancing v2 host
//! counts take the same path).
//!
//! # What one datapoint SAYS
//!
//! Each of these two numbers is a MEASUREMENT taken on the containers of the service's
//! running tasks, and what this emulator performs for a container is its program inside this
//! process, over an in-memory filesystem and an in-memory session store
//! ([`super::container_shell`]). So each is read off the accounting that session keeps of
//! what it really consumed ([`super::container_consumption`]):
//!
//! * [`METRIC_CPU_UTILIZATION`] is the share of the collection interval the service's
//!   containers spent EXECUTING — the time they held the one in-process performer this
//!   emulator gives each of them, which is the CPU a container here is given, as against the
//!   time they spent waiting. A container whose program never stops working reads as the
//!   whole of it and one that sleeps as almost none, exactly as a busy and an idle container's
//!   utilization do.
//! * [`METRIC_MEMORY_UTILIZATION`] is the bytes those containers are OCCUPYING — their
//!   sessions' own stores beside their writable layers — over the memory their task
//!   definitions reserve for them. A service whose task definitions reserve no memory at all
//!   gives that percentage no denominator, so no memory datapoint is published for it, while
//!   the CPU series is published all the same.
//!
//! Neither is ever negative and neither passes 100, because each is a share of what the
//! container was given. Nothing is reported for work nothing performed: a container whose
//! program this emulator is no longer performing holds its performer for none of the interval
//! and its session holds nothing, so what it consumed is what the series then reports.
//!
//! # When a datapoint is published
//!
//! Only while the service HOLDS a running task: the metrics measure the tasks of the service,
//! so a service whose tasks have not started yet, one that wants none, and one that has been
//! deleted are measured by nothing and publish nothing — which is what makes the arrival of a
//! series the observable fact that a service is running.
//!
//! A service's datapoints are stamped one collection interval apart: [`PUBLISH_INTERVAL`] for a
//! service that states no monitoring configuration ("When not specified, Amazon ECS uses the
//! default resolution of `60` seconds"), and the resolution that configuration names for one
//! that states it ([`super::service_metric_resolution`]) — which is how a service comes to
//! publish the twenty-second metrics a high-resolution scaling policy is tracked on. Sixty
//! seconds is also the finest period an alarm over a regular-resolution metric can be evaluated
//! at, and a series collected finer than that is stored as the high-resolution series it is
//! ([`metric_storage_resolution`]). A series OPENS with [`METRIC_RUN_UP_PERIODS`] periods already behind it,
//! published [`ACCELERATED_PUBLISH_SPACING`] apart until its stamps reach the present and one
//! publish interval
//! apart from then on: the real series has been running for as long as the tasks have, so an
//! alarm created straight after the service converged sees as many periods of data as its
//! `EvaluationPeriods` asks for instead of waiting minutes for them. Those two spans are the
//! emulator's own, and they change the SCHEDULE alone: each datapoint measures the interval
//! that has just elapsed, whatever stamp the schedule gives it.
//!
//! The collection is owed by the clock, whether or not anybody calls: it is driven from the
//! same pass that materialises a task's own transitions and from the clock pump behind it
//! ([`settle_service_utilization`]), which
//! [`ComAmazonawsEcsAmazonec2containerservicev20141113State::next_service_utilization_due_at`]
//! keeps awake while a service is being metered. Nothing here is on a read path, and nothing
//! it publishes depends on who called.

use ::std::collections::{BTreeMap, HashSet};

use ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;

use super::container_insights::epoch_seconds;
use super::*;

/// The namespace Amazon ECS publishes a service's own utilization into — the BASE namespace of
/// the service, as against the Container Insights one
/// ([`super::container_insights::CONTAINER_INSIGHTS_NAMESPACE`]).
pub const SERVICE_METRIC_NAMESPACE: &str = "AWS/ECS";

/// The percentage of the CPU the service's containers are given that they are using: the
/// share of the collection interval their programs spent EXECUTING (the ECS developer guide's
/// service `CPUUtilization`, measured as [`super::container_consumption`] describes).
pub const METRIC_CPU_UTILIZATION: &str = "CPUUtilization";

/// The percentage of the memory the service's task definition reserves that its containers
/// are occupying (service `MemoryUtilization`).
pub const METRIC_MEMORY_UTILIZATION: &str = "MemoryUtilization";

/// The `StandardUnit` a percentage is published in.
pub const PERCENT_UNIT: &str = "Percent";

/// The `StorageResolution` these datapoints are stored at, in seconds: the standard resolution
/// every metric a service publishes about itself takes ("standard resolution, with data having
/// a one-minute granularity", `PutMetricData`).
///
/// Shared by every `AWS/ECS` series this crate publishes about itself — this one and the two
/// RESERVATION series beside it ([`super::capacity_provider_reservation_series`],
/// [`super::cluster_reservation_series`]) — so the publishers cannot drift.
pub const METRIC_STORAGE_RESOLUTION_SECS: i32 = 60;

/// How far apart the datapoints of one series are STAMPED by default: Amazon ECS reports a
/// service's utilization per minute, which is also the finest period an alarm over a
/// regular-resolution metric can be evaluated at.
///
/// A service that states a monitoring configuration is collected at the resolution that
/// configuration names instead ([`super::service_metric_resolution`]), which is this span for
/// every service that states none.
pub const PUBLISH_INTERVAL: Duration = Duration::from_secs(60);

/// The `StorageResolution` a series collected at `resolution_seconds` is stored at.
///
/// `PutMetricData` offers exactly two: "standard resolution, with data having a one-minute
/// granularity" and "high resolution, with data at a granularity of one second". So a series
/// collected finer than one minute is stored as the high-resolution series it is, and a
/// per-minute one as a standard-resolution series.
pub fn metric_storage_resolution(resolution_seconds: i32) -> i32 {
    if resolution_seconds < METRIC_STORAGE_RESOLUTION_SECS {
        1
    } else {
        METRIC_STORAGE_RESOLUTION_SECS
    }
}

/// How many periods a series OPENS with, stamped one [`PUBLISH_INTERVAL`] apart ahead of the
/// instant the service began being metered.
///
/// THE EMULATOR'S OWN FIGURE, not an AWS one: the real series has been running for as long as
/// the service's tasks have, so an alarm created straight after the service converged sees as
/// many periods of data as its `EvaluationPeriods` asks for. Five periods is the run-up the
/// longest evaluation an `EvaluationPeriods` of one to five asks for needs.
///
/// Shared by the series beside this one, for the same reason and so the three cannot drift.
pub const METRIC_RUN_UP_PERIODS: u32 = 5;

/// How far apart the DATAPOINTS of one series come due while that series is still catching up
/// with the present.
///
/// THE EMULATOR'S OWN SPAN, and the publish schedule's alone: it is deliberately non-zero, so
/// a caller that reads the instant a service starts running still finds the series opening
/// rather than complete.
///
/// Shared by the series beside this one, for the same reason and so the three cannot drift.
pub const ACCELERATED_PUBLISH_SPACING: Duration = Duration::from_millis(250);

/// One service's place in its publish schedule: the stamp its next datapoint carries, when
/// that datapoint comes due, and the reading its last one was measured against.
#[derive(Debug)]
pub struct UtilizationSeries {
    /// The resolutions this service's two metrics are collected at, as its released service
    /// revision states them ([`super::service_metric_resolution`]). Re-read on every datapoint,
    /// so a release that changes the configuration changes what is collected from then on.
    resolutions: MetricResolutions,
    /// How many datapoints this series has published, which is what says whether a metric
    /// collected more coarsely than the series' own spacing is due
    /// ([`Self::collects`]).
    tick: u64,
    /// The time stamp the next datapoint carries. Advances by one collection interval per
    /// datapoint, so the series keeps the spacing the real one has.
    next_stamp: SystemTime,
    /// The instant the next datapoint comes due. Stored, never slept on.
    next_datapoint_at: SystemTime,
    /// How long the service's containers had spent EXECUTING when the previous datapoint was
    /// published, so the next one measures the interval between the two
    /// ([`super::container_consumption`]).
    executing_nanos: u128,
    /// When that reading was taken: the start of the interval the next datapoint measures.
    measured_at: SystemTime,
}

impl UtilizationSeries {
    /// How far apart this series' datapoints are stamped: the FINEST resolution its metrics
    /// are collected at, which is how often the service owes a datapoint at all.
    fn spacing(&self) -> Duration {
        Duration::from_secs(u64::from(self.resolutions.finest_seconds().unsigned_abs()))
    }

    /// Whether the datapoint numbered `tick` carries `metric_name`.
    ///
    /// A metric collected at the series' own spacing is carried by every datapoint; one
    /// collected more coarsely is carried by every n-th, where n is its own resolution over
    /// that spacing — so a service collecting CPU every twenty seconds and memory every minute
    /// publishes three CPU datapoints per memory datapoint, as its configuration asks.
    fn collects(&self, metric_name: &str, tick: u64) -> bool {
        let spacing = self.resolutions.finest_seconds().max(1);
        let every = (self.resolutions.of_metric(metric_name) / spacing).max(1);
        tick.is_multiple_of(u64::from(every.unsigned_abs()))
    }

    /// Take the time stamp of the datapoint that is due, and schedule the next one.
    ///
    /// While the series is still behind the present the next datapoint is due one
    /// [`ACCELERATED_PUBLISH_SPACING`] later; once its stamps have caught up, it is due when
    /// the clock reaches the stamp it carries. Never longer than one publish interval — that is
    /// the most
    /// the schedule can owe, so a clock that stepped backwards costs one slow datapoint rather
    /// than an unbounded wait — and never shorter than the accelerated spacing, so a catch-up
    /// cannot become a spin.
    fn advance(&mut self, now: SystemTime) -> SystemTime {
        let stamp = self.next_stamp;
        let spacing = self.spacing();
        self.tick = self.tick.wrapping_add(1);
        self.next_stamp = stamp.checked_add(spacing).unwrap_or(stamp);
        let wait = self
            .next_stamp
            .duration_since(now)
            .unwrap_or(ACCELERATED_PUBLISH_SPACING)
            .clamp(ACCELERATED_PUBLISH_SPACING, spacing.max(ACCELERATED_PUBLISH_SPACING));
        self.next_datapoint_at = now.checked_add(wait).unwrap_or(now);
        stamp
    }

    /// What the datapoints due at `now` REPORT, given what the service's containers consume
    /// (`reading`): the CPU utilization, and the memory utilization of a service whose task
    /// definitions reserve memory to express it as a percentage of.
    ///
    /// The interval measured is the one since this series' previous CPU datapoint, so the two
    /// readings an interval is the difference of are both this series' own. A datapoint that
    /// closes an interval of NO LENGTH — a series' first, published the instant the service
    /// became metered — reports no CPU utilization and leaves the reading open, so the work
    /// its containers have done is reported by the datapoint that does close an interval.
    ///
    /// A datapoint that carries no CPU sample (`cpu_due` false, for a service whose CPU is
    /// collected more coarsely than its memory) leaves the reading open for the same reason:
    /// the work done since it was taken belongs to the CPU datapoint that does close the
    /// interval.
    fn measure(
        &mut self,
        reading: &ServiceConsumption,
        now: SystemTime,
        cpu_due: bool,
    ) -> (Option<f64>, Option<f64>) {
        let memory = reading.memory_share();
        if !cpu_due {
            return (None, memory);
        }
        let span = now.duration_since(self.measured_at).unwrap_or_default();
        if span.is_zero() {
            return (Some(0.0), memory);
        }
        let cpu = reading.executing_share(self.executing_nanos, span);
        self.executing_nanos = reading.executing_nanos;
        self.measured_at = now;
        (Some(cpu), memory)
    }
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Every service this store is METERING: the `(cluster, service)` pair of each ACTIVE
    /// service that holds at least one running task.
    ///
    /// The tasks are what the two metrics measure, so a service holding none is measured by
    /// nothing — read off the very task records `DescribeServices` reports `runningCount` from
    /// ([`Self::service_tally`]), so the services that publish are exactly the ones a client
    /// reads as running.
    fn metered_services(&self) -> HashSet<(String, String)> {
        self.services
            .values()
            .filter(|service| service.is_active())
            .filter(|service| self.service_tally(&service.cluster_name, &service.name).running > 0)
            .map(|service| (service.cluster_name.clone(), service.name.clone()))
            .collect()
    }

    /// The `AWS/ECS` datapoints the services this store holds owe as of `now`, with each
    /// metered service's series advanced to its next datapoint.
    ///
    /// A service that is no longer metered has its series CLOSED, so a service that stopped
    /// publishes nothing more and one that runs again opens a new series with its own run-up.
    fn due_service_utilization(
        &mut self,
        now: SystemTime,
    ) -> Vec<(cloudwatch::MetricKey, cloudwatch::StoredDatum)> {
        let metered = self.metered_services();
        self.service_utilization
            .retain(|service, _| metered.contains(service));
        let run_up = PUBLISH_INTERVAL.saturating_mul(METRIC_RUN_UP_PERIODS);
        // The resolutions each metered service is collected at, read off this store BEFORE the
        // series are touched, since that read walks the services and the revisions they have
        // released ([`super::service_metric_resolution`]).
        let collected_at: Vec<((String, String), MetricResolutions)> = metered
            .iter()
            .map(|service| {
                let resolutions = self
                    .service_metric_resolutions(&service.0, &service.1)
                    .unwrap_or_default();
                (service.clone(), resolutions)
            })
            .collect();
        for (service, resolutions) in collected_at {
            self.service_utilization
                .entry(service)
                .or_insert_with(|| UtilizationSeries {
                    resolutions,
                    // The first datapoint of a series carries every metric the service is
                    // collected for.
                    tick: 0,
                    next_stamp: now.checked_sub(run_up).unwrap_or(now),
                    // The first datapoint of a series is due at once: the service has been
                    // running for as long as its tasks have.
                    next_datapoint_at: now,
                    executing_nanos: 0,
                    measured_at: now,
                })
                // A release that changed the configuration changes what the service is
                // collected at from then on, so the resolutions are brought up to date rather
                // than fixed when the series opened.
                .resolutions = resolutions;
        }
        // What each service that owes a datapoint CONSUMES, read before any series is
        // advanced: the reading is taken off the whole store (the service's running tasks and
        // the runs behind their containers), so it cannot be taken while one series is held.
        let due: Vec<(String, String)> = self
            .service_utilization
            .iter()
            .filter(|(_, series)| series.next_datapoint_at <= now)
            .map(|(service, _)| service.clone())
            .collect();
        let readings: Vec<((String, String), ServiceConsumption)> = due
            .into_iter()
            .map(|service| {
                let reading = self.service_consumption(&service.0, &service.1);
                (service, reading)
            })
            .collect();
        let mut published = Vec::new();
        for ((cluster_name, service_name), reading) in readings {
            let Some(series) = self
                .service_utilization
                .get_mut(&(cluster_name.clone(), service_name.clone()))
            else {
                continue;
            };
            // WHICH metrics this datapoint carries: one collected at the series' own spacing is
            // carried by every datapoint, one collected more coarsely by every n-th
            // ([`UtilizationSeries::collects`]).
            let tick = series.tick;
            let cpu_due = series.collects(METRIC_CPU_UTILIZATION, tick);
            let memory_due = series.collects(METRIC_MEMORY_UTILIZATION, tick);
            let resolutions = series.resolutions;
            let stamp = series.advance(now);
            let (cpu, memory) = series.measure(&reading, now, cpu_due);
            let dimensions: BTreeMap<String, String> = [
                (CLUSTER_DIMENSION.to_string(), cluster_name),
                (SERVICE_DIMENSION.to_string(), service_name),
            ]
            .into_iter()
            .collect();
            let timestamp_secs = epoch_seconds(stamp);
            let samples = [
                (METRIC_CPU_UTILIZATION, cpu),
                (
                    METRIC_MEMORY_UTILIZATION,
                    memory.filter(|_| memory_due),
                ),
            ];
            for (metric_name, sample) in samples {
                // A metric this collection measured nothing for publishes nothing: there is
                // no percentage of a reservation a task definition does not state, and a
                // metric this datapoint does not carry at all has nothing to report.
                let Some(sample) = sample else {
                    continue;
                };
                published.push((
                    cloudwatch::MetricKey {
                        namespace: SERVICE_METRIC_NAMESPACE.to_string(),
                        metric_name: metric_name.to_string(),
                        dimensions: dimensions.clone(),
                    },
                    cloudwatch::StoredDatum {
                        timestamp_secs,
                        // One observation: this collection's own reading of the service.
                        sample_count: 1.0,
                        sum: sample,
                        minimum: sample,
                        maximum: sample,
                        unit: Some(PERCENT_UNIT.to_string()),
                        // A series collected finer than one minute is stored as the
                        // high-resolution series it is ([`metric_storage_resolution`]).
                        storage_resolution: metric_storage_resolution(
                            resolutions.of_metric(metric_name),
                        ),
                    },
                ));
            }
        }
        published
    }

    /// When the next datapoint any series this store is publishing comes due, if any.
    ///
    /// What keeps the clock pump awake while a service is being metered: a running service's
    /// series is published for as long as it runs, and no further call is made between one
    /// datapoint and the next ([`super::task_events::drive_task_clock`]).
    pub(super) fn next_service_utilization_due_at(&self) -> Option<SystemTime> {
        self.service_utilization
            .values()
            .map(|series| series.next_datapoint_at)
            .min()
    }
}

/// Publish the `AWS/ECS` utilization datapoints the clock owes the services this store holds —
/// the ONE call the clock pump makes for it.
///
/// Called with NO guard of this store held: it takes this store's lock to read what is due (and
/// to advance the series it read), releases it, and only then writes the CloudWatch store — the
/// one-directional, guard-free discipline every other cross-store access in this crate follows,
/// which is what keeps a cycle between the stores unreachable.
///
/// Nothing is published on an engine that holds no metric store to reach: a datapoint has one
/// home, and this path never makes a second one.
pub fn settle_service_utilization<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(state) = service_state(engine) else {
        return;
    };
    // The guard this statement takes is a TEMPORARY: it is released at the end of the
    // statement, so nothing below holds it.
    let published = state.lock().due_service_utilization(SystemTime::now());
    if published.is_empty() {
        return;
    }
    let now = SystemTime::now();
    let Some(metrics) = cloudwatch::service_state(engine) else {
        return;
    };
    let mut store = metrics.lock();
    let mut written: Vec<cloudwatch::WrittenSeries> = Vec::with_capacity(published.len());
    for (key, datum) in published {
        let watched = key.clone();
        let unit = datum.unit().to_string();
        if store.append_datapoints(key, vec![datum]).is_err() {
            // The metric store holds no more series. The records the reading was taken off are
            // already stored, so nothing is failed for it; the dropped datapoint is reported
            // where a developer can see it.
            ::tracing::warn!(
                metric = watched.metric_name.as_str(),
                "the CloudWatch metric store is at capacity, so this service utilization \
                 datapoint was dropped"
            );
            continue;
        }
        written.push(cloudwatch::WrittenSeries {
            key: watched,
            units: vec![unit],
        });
    }
    // An alarm is evaluated FROM these datapoints, so storing a series it watches is what makes
    // its evaluation due — an alarm cannot tell a service's own metric from one a client
    // published.
    store.make_alarms_due(&written, epoch_seconds(now));
}
