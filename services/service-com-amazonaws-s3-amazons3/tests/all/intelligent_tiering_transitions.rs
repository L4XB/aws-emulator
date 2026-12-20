// SPDX-License-Identifier: CC0-1.0

//! Real router requests with an engine-local simulated inactivity clock.
use super::bucket_lifecycle::{create_bucket, router_with_engine, send, send_bytes};
use service_com_amazonaws_s3_amazons3::state::ComAmazonawsS3Amazons3State as Store;
use smithy_server_runtime::MultiServiceRouter;
use std::time::Duration;

const DAY: u64 = 86_400;
const BUCKET: &str = "tiering-test-objects";
const SIZE: usize = 128 * 1024;
const MATCH: &str = "type=maps&keep=yes";

fn step(engine: &engine::InMemoryEngine, seconds: u64) {
    engine
        .state::<Store>()
        .lock()
        .advance_tiering_clock(Duration::from_secs(seconds))
        .unwrap();
}

async fn configure(router: &MultiServiceRouter, id: &str, status: &str, filter: &str) {
    let xml = format!(
        "<IntelligentTieringConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
        <Id>{id}</Id>{filter}<Status>{status}</Status>\
        <Tiering><Days>103</Days><AccessTier>ARCHIVE_ACCESS</AccessTier></Tiering>\
        <Tiering><Days>201</Days><AccessTier>DEEP_ARCHIVE_ACCESS</AccessTier></Tiering>\
        </IntelligentTieringConfiguration>"
    );
    let response = send(
        router,
        "PUT",
        &format!("/{BUCKET}?intelligent-tiering&id={id}"),
        &[],
        &xml,
    )
    .await;
    assert_eq!(response.status, 204, "{:?}", response.body);
}

async fn upload(router: &MultiServiceRouter, key: &str, tags: &str, bytes: usize, class: &str) {
    let response = send_bytes(
        router,
        "PUT",
        &format!("/{BUCKET}/{key}"),
        &[("x-amz-tagging", tags), ("x-amz-storage-class", class)],
        &vec![42; bytes],
    )
    .await;
    assert_eq!(response.status, 200, "{:?}", response.body);
}

async fn check(router: &MultiServiceRouter, key: &str, tier: Option<&str>) {
    let response = send(router, "HEAD", &format!("/{BUCKET}/{key}"), &[], "").await;
    assert_eq!(response.status, 200);
    assert_eq!(
        response.header("x-amz-archive-status").as_deref(),
        tier,
        "{key}"
    );
}

#[tokio::test]
async fn age_is_per_object_and_only_successful_data_reads_reset_it() {
    let (router, engine) = router_with_engine();
    step(&engine, 0);
    assert_eq!(create_bucket(&router, BUCKET, None, None).await.status, 200);
    configure(
        &router,
        "maps",
        "Enabled",
        "<Filter><And><Prefix>map/</Prefix>\
        <Tag><Key>type</Key><Value>maps</Value></Tag>\
        <Tag><Key>keep</Key><Value>yes</Value></Tag></And></Filter>",
    )
    .await;
    for (key, tags, size) in [
        ("map/file", MATCH, SIZE),
        ("map/read", MATCH, SIZE),
        ("map/small", MATCH, SIZE - 1),
        ("map/missing", "keep=yes", SIZE),
        ("map/wrong", "keep=no&type=maps", SIZE),
        ("elsewhere", MATCH, SIZE),
    ] {
        upload(&router, key, tags, size, "INTELLIGENT_TIERING").await;
    }
    upload(&router, "map/standard", MATCH, SIZE, "STANDARD").await;
    step(&engine, 103 * DAY - 1);
    check(&router, "map/file", None).await;
    let url = format!("/{BUCKET}/map/file");
    assert_eq!(
        send(&router, "GET", &format!("{url}?tagging"), &[], "")
            .await
            .status,
        200
    );
    assert_eq!(
        send(&router, "GET", &url, &[("if-match", "\"wrong\"")], "")
            .await
            .status,
        412
    );
    assert_eq!(
        send(&router, "GET", &format!("/{BUCKET}/map/read"), &[], "")
            .await
            .status,
        200
    );
    step(&engine, 1);
    check(&router, "map/file", Some("ARCHIVE_ACCESS")).await;
    let denied = send(&router, "GET", &url, &[], "").await;
    assert_eq!(denied.status, 403);
    assert_eq!(denied.error_code(), "InvalidObjectState");
    step(&engine, 98 * DAY - 1);
    check(&router, "map/file", Some("ARCHIVE_ACCESS")).await;
    step(&engine, 1);
    check(&router, "map/file", Some("DEEP_ARCHIVE_ACCESS")).await;
    for key in [
        "map/small",
        "map/read",
        "map/standard",
        "map/missing",
        "map/wrong",
        "elsewhere",
    ] {
        check(&router, key, None).await;
    }
    upload(&router, "map/file", MATCH, SIZE, "INTELLIGENT_TIERING").await;
    step(&engine, 5 * DAY - 1);
    check(&router, "map/file", None).await;
    check(&router, "map/read", Some("ARCHIVE_ACCESS")).await;
}

#[tokio::test]
async fn independent_clocks_and_enabled_filters() {
    let (router, engine) = router_with_engine();
    let (other, second) = router_with_engine();
    for (r, e) in [(&router, &engine), (&other, &second)] {
        step(e, 0);
        assert_eq!(create_bucket(r, BUCKET, None, None).await.status, 200);
        configure(r, "all", "Disabled", "").await;
        configure(
            r,
            "one",
            "Enabled",
            "<Filter><Tag><Key>keep</Key><Value>yes</Value></Tag></Filter>",
        )
        .await;
        configure(
            r,
            "two",
            "Enabled",
            "<Filter><Prefix>cold/</Prefix></Filter>",
        )
        .await;
        for (key, tags) in [
            ("warm", "keep=no"),
            ("tagged", MATCH),
            ("cold/one", "keep=no"),
        ] {
            upload(r, key, tags, SIZE, "INTELLIGENT_TIERING").await;
        }
    }
    step(&engine, 201 * DAY);
    check(&router, "warm", None).await;
    for key in ["tagged", "cold/one"] {
        check(&router, key, Some("DEEP_ARCHIVE_ACCESS")).await;
        check(&other, key, None).await;
    }
}
