// SPDX-License-Identifier: CC0-1.0

//! Real five-minute windows on the same pair in both directions.

use service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cw;
use smithy_server_runtime::MultiServiceRouter;
use std::time::Duration;

async fn change(router: &MultiServiceRouter, action: &str, from: &str, to: &str) {
    let params = [
        ("Source", from),
        ("Destination", to),
        ("Metric", "aggregate-latency"),
        ("Statistic", "p50"),
    ]
    .map(|(n, v)| (n.to_owned(), v.to_owned()));
    let (status, body) = super::ec2_query::call(router, "us-east-1", action, &params).await;
    assert_eq!(status, 200, "{body}");
}

#[tokio::test]
#[ignore = "observes two consecutive five-minute periods in real time"]
async fn subscription_publishes_once_per_period_and_unsubscribe_only_stops_that_direction() {
    let (mut router, engine) = super::ec2_query::emulator();
    router.register_service(cw::EmulatedService::new(engine.clone()));
    let state = cw::state::service_state(&*engine).unwrap();
    let east = "us-east-1";
    let west = "us-west-2";
    let enable = "EnableAwsNetworkPerformanceMetricSubscription";
    let disable = "DisableAwsNetworkPerformanceMetricSubscription";
    let counts = || {
        let store = state.lock();
        let mut result = [0_usize; 2];
        for (key, samples) in &store.metrics {
            if key.namespace != "AWS/EC2/InfrastructurePerformance"
                || key.metric_name != "AggregateAWSNetworkPerformance"
            {
                continue;
            }
            assert_eq!(key.dimensions.len(), 6);
            let index = if key.dimensions["Source"] == east {
                0
            } else {
                1
            };
            assert_eq!(key.dimensions["Destination"], [west, east][index]);
            assert_eq!(key.dimensions["Statistic"], "p50");
            for sample in samples {
                assert!(sample.sum > 0.0);
                assert_eq!(sample.sample_count, 1.0);
                assert_eq!(sample.unit.as_deref(), Some("Milliseconds"));
            }
            result[index] += samples.len();
        }
        result
    };
    change(&router, enable, east, west).await;
    change(&router, enable, east, west).await;
    change(&router, enable, west, east).await;
    assert_eq!(counts(), [0, 0]);
    tokio::time::sleep(Duration::from_secs(302)).await;
    assert_eq!(counts(), [1, 1]);
    change(&router, disable, east, west).await;
    tokio::time::sleep(Duration::from_secs(300)).await;
    assert_eq!(counts(), [1, 2]);
}
