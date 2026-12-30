// SPDX-License-Identifier: CC0-1.0

//! Infrastructure Performance subscriptions feed the CloudWatch metric store. EC2's
//! historical query is independent of subscriptions and remains the source of the
//! latency model. A late timer skips missed periods instead of inventing a backlog.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;
use tokio::time::{Instant, MissedTickBehavior};

use super::{subscription_key, ComAmazonawsEc2Amazonec2State, SUBSCRIPTION_PERIOD};
use crate::ops::get_aws_network_performance_data::round_trip_sample;

const WINDOW: Duration = Duration::from_secs(300);

/// One cancellable worker per active key, bounded by the subscription quota.
/// Dropping the store or removing the entry stops future windows.
#[derive(Debug)]
pub(crate) struct Publisher(tokio::task::JoinHandle<()>);

impl Drop for Publisher {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl ComAmazonawsEc2Amazonec2State {
    /// Called after validation and admission under the subscription store lock.
    /// A retry must preserve the first deadline. A new runtime can resume an
    /// existing subscription if its former task was shut down.
    pub(crate) fn start_performance_metrics<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Arc<Eng>,
        source: &str,
        destination: &str,
        metric: &str,
        statistic: &str,
        scope: &str,
    ) {
        let id = subscription_key(source, destination, metric, statistic);
        if self
            .performance_publishers
            .get(&id)
            .is_some_and(|job| !job.0.is_finished())
        {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let key = cloudwatch::MetricKey {
            namespace: "AWS/EC2/InfrastructurePerformance".into(),
            metric_name: "AggregateAWSNetworkPerformance".into(),
            dimensions: [
                ("Source", source),
                ("Destination", destination),
                ("Statistic", statistic),
                ("Scope", scope),
                ("Period", SUBSCRIPTION_PERIOD),
                ("MetricType", metric),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
        };
        let latency = f64::from(round_trip_sample(source, destination));
        let weak = Arc::downgrade(engine);
        let first = Instant::now() + WINDOW;
        let worker = runtime.spawn(async move {
            let mut clock = tokio::time::interval_at(first, WINDOW);
            clock.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                clock.tick().await;
                let Some(engine) = weak.upgrade() else { return };
                let Some(state) = cloudwatch::service_state(&*engine) else {
                    return;
                };
                let timestamp_secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs_f64();
                let datum = cloudwatch::StoredDatum {
                    timestamp_secs,
                    sample_count: 1.0,
                    sum: latency,
                    minimum: latency,
                    maximum: latency,
                    unit: Some("Milliseconds".into()),
                    storage_resolution: 60,
                };
                let mut store = state.lock();
                if store.append_datapoints(key.clone(), vec![datum]).is_err() {
                    tracing::warn!(
                        "CloudWatch could not store an Infrastructure Performance sample"
                    );
                    continue;
                }
                store.make_alarms_due(
                    &[cloudwatch::WrittenSeries {
                        key: key.clone(),
                        units: vec!["Milliseconds".into()],
                    }],
                    timestamp_secs,
                );
            }
        });
        self.performance_publishers.insert(id, Publisher(worker));
    }
}
