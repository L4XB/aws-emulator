// SPDX-License-Identifier: CC0-1.0

//! A daily CSV must be written by S3, track current tags and obey destination policy.
use super::bucket_analytics_configuration::{configuration, put_analytics, DataExport, Filter};
use super::bucket_lifecycle::{
    create_bucket, put_bucket_policy, router_with_engine, send, send_bytes,
};
use service_com_amazonaws_s3_amazons3::state::ComAmazonawsS3Amazons3State as Store;
use smithy_server_runtime::MultiServiceRouter;
use std::time::Duration;

const SOURCE: &str = "camera-artifacts";
const TARGET: &str = "reports-daily";
const DAY: u64 = 86_400;

async fn configure(r: &MultiServiceRouter, owner: &str) {
    let filter = Filter::And {
        prefix: Some("parts/".into()),
        tags: vec![("Site".into(), "B".into())],
    };
    let export = DataExport::new(TARGET, Some(owner), Some("daily/"));
    let cfg = configuration("cameras", Some(filter), Some(export));
    let put = put_analytics(r, SOURCE, &cfg).await;
    assert_eq!(put.status, 204, "{:?}", put.body);
}

async fn keys(r: &MultiServiceRouter) -> Vec<String> {
    let list = send(r, "GET", &format!("/{TARGET}?list-type=2"), &[], "").await;
    assert_eq!(list.status, 200);
    list.elements("Key")
}

async fn grant(r: &MultiServiceRouter, service: &str) {
    let doc = serde_json::json!({"Version":"2012-10-17","Statement":[{
        "Effect":"Allow","Principal":{"Service":service},"Action":"s3:PutObject",
        "Resource":format!("arn:aws:s3:::{TARGET}/daily/*"),
        "Condition":{"ArnLike":{"aws:SourceArn":format!("arn:aws:s3:::{SOURCE}")},
                     "StringEquals":{"aws:SourceAccount":engine::emulator_account_id()}}
    }]});
    assert_eq!(
        put_bucket_policy(r, TARGET, &doc.to_string()).await.status,
        204
    );
}

#[tokio::test]
async fn one_file_accumulates_only_due_samples_and_stops_after_removal() {
    let (r, engine) = router_with_engine();
    for bucket in [SOURCE, TARGET] {
        assert_eq!(create_bucket(&r, bucket, None, None).await.status, 200);
    }
    let step = |seconds| {
        engine
            .state::<Store>()
            .lock()
            .advance_analytics_clock(Duration::from_secs(seconds))
            .unwrap()
    };
    grant(&r, "s3.amazonaws.com").await;
    configure(&r, engine::emulator_account_id()).await;
    let payload = vec![b'x'; 150_000];
    for (key, tag) in [
        ("parts/one", "B"),
        ("parts/sub/two", "B"),
        ("parts-new/a", "B"),
        ("parts/three", "C"),
    ] {
        let tagging = format!("Site={tag}");
        assert_eq!(
            send_bytes(
                &r,
                "PUT",
                &format!("/{SOURCE}/{key}"),
                &[("x-amz-tagging", &tagging)],
                &payload
            )
            .await
            .status,
            200
        );
    }
    step(DAY - 1);
    assert!(keys(&r).await.is_empty());
    step(1);
    let list = keys(&r).await;
    assert_eq!(list.len(), 1);
    assert!(list[0].starts_with("daily/") && list[0].ends_with(".csv"));
    let read = format!("/{TARGET}/{}", list[0]);
    let first = send(&r, "GET", &read, &[], "").await;
    assert_eq!(first.status, 200);
    let text = std::str::from_utf8(&first.body).unwrap();
    assert_eq!(text.lines().count(), 2);
    assert!(text.contains(",cameras,,STANDARD,ALL,2,"));
    assert_eq!(
        send(&r, "DELETE", &format!("/{SOURCE}/parts/one"), &[], "")
            .await
            .status,
        204
    );
    step(DAY);
    assert_eq!(keys(&r).await, list);
    let next = send(&r, "GET", &read, &[], "").await;
    let more = std::str::from_utf8(&next.body).unwrap();
    assert!(
        more.starts_with(text)
            && more.lines().count() == 3
            && more.contains(",cameras,,STANDARD,ALL,1,")
    );
    assert_eq!(
        send(
            &r,
            "DELETE",
            &format!("/{SOURCE}?analytics&id=cameras"),
            &[],
            ""
        )
        .await
        .status,
        204
    );
    step(DAY);
    assert_eq!(send(&r, "GET", &read, &[], "").await.body, next.body);
}

#[tokio::test]
async fn an_owner_mismatch_or_missing_service_grant_never_writes_a_report() {
    let (r, engine) = router_with_engine();
    for bucket in [SOURCE, TARGET] {
        assert_eq!(create_bucket(&r, bucket, None, None).await.status, 200);
    }
    let day = || {
        engine
            .state::<Store>()
            .lock()
            .advance_analytics_clock(Duration::from_secs(DAY))
            .unwrap()
    };
    assert_eq!(
        send_bytes(
            &r,
            "PUT",
            &format!("/{SOURCE}/parts/tagged"),
            &[("x-amz-tagging", "Site=B")],
            &vec![b'x'; 150_000]
        )
        .await
        .status,
        200
    );
    configure(&r, engine::emulator_account_id()).await;
    day();
    assert!(keys(&r).await.is_empty());
    grant(&r, "logging.s3.amazonaws.com").await;
    day();
    assert!(keys(&r).await.is_empty());
    grant(&r, "s3.amazonaws.com").await;
    configure(&r, "123456789012").await;
    day();
    assert!(keys(&r).await.is_empty());
    configure(&r, engine::emulator_account_id()).await;
    day();
    assert_eq!(keys(&r).await.len(), 1);
}
