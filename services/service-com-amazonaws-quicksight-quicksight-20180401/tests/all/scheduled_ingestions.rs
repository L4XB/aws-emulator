// SPDX-License-Identifier: CC0-1.0

//! Exercise ingestion history from requests to readback without real calendar delays.

use super::data_source_data_set_lifecycle::Harness;
use super::refresh_schedule_lifecycle::{create_schedule_in, data_set_fixture_in};
use serde_json::json;
use service_com_amazonaws_quicksight_quicksight_20180401::state::service_state;
use std::time::{Duration, SystemTime};

const ACCOUNT: &str = "000000000000";
const REGION: &str = "us-east-1";
const ROOT: &str = "/accounts/000000000000/data-sets/test";

#[tokio::test]
async fn recurring_jobs_are_scoped_paged_and_never_duplicated() {
    let h = Harness::new();
    let state = service_state(&*h.engine).unwrap();
    let epoch = SystemTime::UNIX_EPOCH + Duration::from_secs(1704067200); // Jan 1 2024 UTC
    let at = |s| epoch + Duration::from_secs(s);
    state.lock().advance_ingestion_clock(epoch).unwrap();
    for name in ["test", "peer"] {
        data_set_fixture_in(&h, REGION, ACCOUNT, name).await;
    }
    let schedule = json!({"ScheduleId":"load","RefreshType":"FULL_REFRESH",
        "StartAfterDateTime":1704074400,
        "ScheduleFrequency":{"Interval":"DAILY","Timezone":"UTC","TimeOfTheDay":"01:00"}});
    let (status, body) = create_schedule_in(&h, REGION, ACCOUNT, "test", schedule).await;
    assert_eq!(status, 200, "{body}");
    let jobs = format!("{ROOT}/ingestions");
    state.lock().advance_ingestion_clock(at(89999)).unwrap();
    let (_, before) = h.call("GET", &jobs, None).await;
    assert_eq!(before["Ingestions"].as_array().unwrap().len(), 1);
    state.lock().advance_ingestion_clock(at(90000)).unwrap();
    let (status, page) = h.call("GET", &format!("{jobs}?max-results=1"), None).await;
    assert_eq!(status, 200, "{page}");
    let job = &page["Ingestions"][0];
    assert_eq!(job["IngestionStatus"], "INITIALIZED");
    assert_eq!(job["RequestSource"], "SCHEDULED");
    assert_eq!(job["RequestType"], "FULL_REFRESH");
    let token = page["NextToken"].as_str().unwrap();
    assert!(state.lock().advance_ingestion_clock(epoch).is_err());
    state.lock().advance_ingestion_clock(at(90001)).unwrap();
    let (_, info) = h
        .call(
            "GET",
            &format!("{jobs}/{}", job["IngestionId"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(info["Ingestion"]["IngestionStatus"], "COMPLETED");
    let tail = format!("{jobs}?next-token={token}");
    let (status, rest) = h.call("GET", &tail, None).await;
    assert_eq!(status, 200, "{rest}");
    assert_eq!(rest["Ingestions"], before["Ingestions"]);
    assert_eq!(
        h.call("GET", &tail.replace("/test/", "/peer/"), None)
            .await
            .0,
        400
    );
    assert_eq!(
        h.call("DELETE", &format!("{ROOT}/refresh-schedules/load"), None)
            .await
            .0,
        200
    );
    state.lock().advance_ingestion_clock(at(300000)).unwrap();
    assert_eq!(
        h.call("GET", &jobs, None).await.1["Ingestions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn lookback_rejects_non_dates_and_preserves_existing_settings() {
    let h = Harness::new();
    data_set_fixture_in(&h, REGION, ACCOUNT, "test").await;
    let path = format!("{ROOT}/refresh-properties");
    let props = json!({"FailureConfiguration":{"EmailAlert":{"AlertStatus":"ENABLED"}}});
    let (status, body) = h
        .call(
            "PUT",
            &path,
            Some(json!({"DataSetRefreshProperties":props})),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let wrong = json!({"DataSetRefreshProperties":{"RefreshConfiguration":{"IncrementalRefresh":{
        "LookbackWindow":{"ColumnName":"order_id","Size":1,"SizeUnit":"DAY"}}}}});
    assert_eq!(h.call("PUT", &path, Some(wrong)).await.0, 400);
    assert_eq!(
        h.call("GET", &path, None).await.1["DataSetRefreshProperties"],
        props
    );
    assert_eq!(h.call("DELETE", &path, None).await.0, 200);
    assert_eq!(h.call("GET", &path, None).await.0, 404);
}
