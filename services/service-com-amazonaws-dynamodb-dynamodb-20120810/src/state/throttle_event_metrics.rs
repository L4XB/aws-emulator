// SPDX-License-Identifier: CC0-1.0

//! The throttled EVENTS a capacity ceiling turned down, counted into the CloudWatch series
//! DynamoDB publishes them under.
//!
//! Beside the requests a ceiling turned down ([`crate::service::throttled_request_metrics`],
//! which counts one per REQUEST under the `{TableName, Operation}` pair) Amazon DynamoDB
//! publishes what each ceiling turned down EVENT by event: "`ReadThrottleEvents` — requests
//! to DynamoDB that exceed the provisioned read capacity units for a table or a global
//! secondary index" and "`WriteThrottleEvents` — requests to DynamoDB that exceed the
//! provisioned write capacity units for a table or a global secondary index. A single
//! request can result in multiple events" (Amazon CloudWatch metrics for DynamoDB), each
//! dimensioned by the table and, for an index's own ceiling, by the index beside it — the
//! same two dimension sets the consumption series carry
//! ([`crate::state::consumed_capacity_metrics::Series`]), so a client can compare what a
//! table consumed with what it had turned down on the same series.
//!
//! The events are recorded WHERE the refusal is produced — inside the capacity admission
//! that answers a write or a read with its throttle ([`crate::state::Table`]) — so the Sum a
//! client reads is the count of refusals its callers observed rather than a second,
//! independent tally: one event per write or read a ceiling turned down, so a batch that had
//! ten of its writes turned down contributes ten and a single-item write one.
//!
//! The observations wait on the table they were refused on and are published with this
//! service's lock released, into the CloudWatch store, by the one seam every request of this
//! service passes through ([`publish_pending_throttle_events`]) — exactly as a charged
//! capacity is ([`crate::state::consumed_capacity_metrics::Pending`]). Nothing here fails a
//! request: a CloudWatch store this engine does not hold, or one at capacity, drops the
//! observation and the request is answered as it was.

use ::std::time::{SystemTime, UNIX_EPOCH};

use ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch;

use super::consumed_capacity_metrics::{Consumed, Series};

/// The namespace Amazon DynamoDB publishes a table's own metrics under.
const NAMESPACE: &str = "AWS/DynamoDB";

/// The metric that counts the read events a capacity ceiling turned down.
const READ_THROTTLE_EVENTS: &str = "ReadThrottleEvents";

/// The metric that counts the write events a capacity ceiling turned down.
const WRITE_THROTTLE_EVENTS: &str = "WriteThrottleEvents";

/// The unit a count is published in: the `StandardUnit` value for a plain tally, the same
/// one every other `AWS/DynamoDB` family of counts this service publishes carries.
const COUNT_UNIT: &str = "Count";

/// The storage resolution a standard-resolution metric is published at, in seconds — which
/// is what `PutMetricData` stores for a publisher that names no `StorageResolution`.
const STANDARD_STORAGE_RESOLUTION_SECONDS: i32 = 60;

/// What one refused write or read contributes: it was one event.
const ONE_EVENT: f64 = 1.0;

/// How many observations one table holds before the oldest is dropped.
///
/// The EMULATOR's own bound, so a store nobody publishes from cannot grow without end: the
/// observations are published by the service seam every request of this service passes
/// through ([`crate::service`]), so a table only holds what one request had turned down.
const MAX_PENDING_OBSERVATIONS: usize = 4_096;

/// One throttled event: which half of the throughput it was asking for, which series it
/// belongs to, and when the ceiling turned it down.
#[derive(Debug, Clone)]
pub struct Observation {
    /// The instant the ceiling turned it down at, which is the instant the datapoint
    /// carries.
    pub at: SystemTime,
    /// How many events this observation stands for.
    pub events: f64,
    /// Which half of the throughput was being asked for, and so which metric counts it.
    pub throttled: Consumed,
    /// The series the events are counted into.
    pub series: Series,
}

/// What a table has had turned down and this service has not published yet.
#[derive(Debug, Default)]
pub struct Pending(Vec<Observation>);

impl Pending {
    /// Record that a ceiling turned ONE write of this table down at `at`.
    pub fn write_turned_down(&mut self, at: SystemTime) {
        self.record(Consumed::Write, Series::Table, ONE_EVENT, at);
    }

    /// Record that a ceiling turned ONE read down at `at`, counted into the series the read
    /// would have been billed to: a global secondary index's own where the read was served
    /// from one, and the table's otherwise
    /// ([`crate::state::consumed_capacity_metrics::Series`]).
    pub fn read_turned_down(&mut self, global_index: Option<&str>, at: SystemTime) {
        let series = match global_index {
            Some(index) => Series::GlobalSecondaryIndex(index.to_string()),
            None => Series::Table,
        };
        self.record(Consumed::Read, series, ONE_EVENT, at);
    }

    /// Record one observation.
    ///
    /// Past [`MAX_PENDING_OBSERVATIONS`] the oldest goes, which at worst loses an
    /// observation nothing has published in that long.
    fn record(&mut self, throttled: Consumed, series: Series, events: f64, at: SystemTime) {
        if !events.is_finite() || events <= 0.0 {
            return;
        }
        self.0.push(Observation {
            at,
            events,
            throttled,
            series,
        });
        let overflow = self.0.len().saturating_sub(MAX_PENDING_OBSERVATIONS);
        if overflow > 0 {
            self.0.drain(..overflow);
        }
    }

    /// Take everything recorded so far, leaving nothing behind: publishing is at-most-once.
    fn take(&mut self) -> Vec<Observation> {
        ::std::mem::take(&mut self.0)
    }
}

/// The metric one throttled half of the throughput is counted under.
fn metric_name(throttled: Consumed) -> &'static str {
    match throttled {
        Consumed::Read => READ_THROTTLE_EVENTS,
        Consumed::Write => WRITE_THROTTLE_EVENTS,
    }
}

/// Publish what the ceilings of this store turned down since the last publish, into the
/// CloudWatch series each table reports its throttled events under.
///
/// Call it with NO store lock held: this takes this service's lock to drain the
/// observations and CloudWatch's to append them, one after the other. It is called from the
/// one seam every request of this service passes through, so what a ceiling turned down is
/// published as part of serving the request — which is what makes the Sum a client alarms on
/// agree with the refusals its callers observed.
pub fn publish_pending_throttle_events<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(state) = crate::state::service_state(engine) else {
        return;
    };
    let turned_down: Vec<(String, Observation)> = {
        let mut store = state.lock();
        store
            .regions
            .values_mut()
            .flat_map(|tables| tables.values_mut())
            .flat_map(|table| {
                let name = table.name.clone();
                table
                    .pending_throttle_events
                    .take()
                    .into_iter()
                    .map(move |observation| (name.clone(), observation))
            })
            .collect()
    };
    if turned_down.is_empty() {
        return;
    }
    let Some(metrics) = cloudwatch::state::service_state(engine) else {
        return;
    };
    let mut store = metrics.lock();
    for (table_name, observation) in turned_down {
        let key = cloudwatch::state::MetricKey {
            namespace: NAMESPACE.to_string(),
            metric_name: metric_name(observation.throttled).to_string(),
            dimensions: observation.series.dimensions(&table_name),
        };
        let datum = cloudwatch::state::StoredDatum {
            // CloudWatch holds a datapoint's instant as epoch SECONDS, which is the unit its
            // own readers window by.
            timestamp_secs: observation
                .at
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs_f64(),
            sample_count: 1.0,
            sum: observation.events,
            minimum: observation.events,
            maximum: observation.events,
            unit: Some(COUNT_UNIT.to_string()),
            storage_resolution: STANDARD_STORAGE_RESOLUTION_SECONDS,
        };
        if store.append_datapoints(key, vec![datum]).is_err() {
            // The metric store holds no more series. The request itself was already
            // answered, so nothing is failed for it; the dropped observation is reported
            // where a developer can see it.
            ::tracing::warn!(
                table = %table_name,
                metric = %metric_name(observation.throttled),
                "the CloudWatch metric store is at capacity, so the event this ceiling turned \
                 down was not counted"
            );
        }
    }
}
