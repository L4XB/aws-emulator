// SPDX-License-Identifier: CC0-1.0

//! A snapshot belongs to the Region where it was created, including after the source disk is gone.
use super::ec2_query::{call, element, elements, emulator, error_code};
use super::volume_lifecycle::{p, past_the_transition};
use smithy_server_runtime::MultiServiceRouter;

const WEST: &str = "us-west-2";
const EAST: &str = "us-east-1";
type Params = Vec<(String, String)>;

async fn ok(router: &MultiServiceRouter, region: &str, action: &str, params: Params) -> String {
    let (status, body) = call(router, region, action, &params).await;
    assert_eq!(status, 200, "{region} {action}: {body}");
    body
}

async fn missing(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: Params,
    code: &str,
) {
    let (status, body) = call(router, region, action, &params).await;
    assert_eq!(status, 400, "{region} {action}: {body}");
    assert_eq!(error_code(&body), code);
}

pub(super) async fn seed(router: &MultiServiceRouter, region: &str) -> (String, String) {
    let body = ok(
        router,
        region,
        "CreateVolume",
        vec![
            p("AvailabilityZone", format!("{region}a")),
            p("Size", "8"),
            p("VolumeType", "gp3"),
        ],
    )
    .await;
    let vol = element(&body, "volumeId").unwrap();
    past_the_transition().await;
    let body = ok(router, region, "CreateSnapshot", vec![p("VolumeId", &vol)]).await;
    let snap = element(&body, "snapshotId").unwrap();
    past_the_transition().await;
    (vol, snap)
}

async fn copy(router: &MultiServiceRouter, source: &str, destination: &str, id: &str) -> String {
    let body = ok(
        router,
        destination,
        "CopySnapshot",
        vec![p("SourceRegion", source), p("SourceSnapshotId", id)],
    )
    .await;
    element(&body, "snapshotId").unwrap()
}

async fn inventory(router: &MultiServiceRouter, region: &str) -> Vec<String> {
    let body = ok(
        router,
        region,
        "DescribeSnapshots",
        vec![p("Owner.1", "self")],
    )
    .await;
    elements(&body, "snapshotId")
}

#[tokio::test]
async fn inventories_and_direct_reads_do_not_expose_a_peer_regions_resources() {
    let (router, _) = emulator();
    let (vol, id) = seed(&router, WEST).await;
    assert_eq!(inventory(&router, WEST).await, vec![id.clone()]);
    assert!(inventory(&router, EAST).await.is_empty());
    let other = ok(&router, EAST, "DescribeVolumes", vec![]).await;
    assert!(elements(&other, "volumeId").is_empty());
    missing(
        &router,
        EAST,
        "DescribeSnapshots",
        vec![p("SnapshotId.1", &id)],
        "InvalidSnapshot.NotFound",
    )
    .await;
    missing(
        &router,
        EAST,
        "DescribeVolumes",
        vec![p("VolumeId.1", &vol)],
        "InvalidVolume.NotFound",
    )
    .await;
    let (east_vol, east_id) = seed(&router, EAST).await;
    missing(
        &router,
        EAST,
        "DescribeSnapshots",
        vec![p("SnapshotId.1", east_id), p("SnapshotId.2", id)],
        "InvalidSnapshot.NotFound",
    )
    .await;
    missing(
        &router,
        EAST,
        "DescribeVolumes",
        vec![p("VolumeId.1", east_vol), p("VolumeId.2", vol)],
        "InvalidVolume.NotFound",
    )
    .await;
}

#[tokio::test]
async fn the_same_source_id_in_a_different_region_cannot_supply_a_copy() {
    let (router, _) = emulator();
    let (_, source) = seed(&router, WEST).await;
    let good = copy(&router, WEST, EAST, &source).await;
    let bad = copy(&router, EAST, EAST, &source).await;
    past_the_transition().await;
    for (id, expected) in [(&good, "completed"), (&bad, "error")] {
        let body = ok(
            &router,
            EAST,
            "DescribeSnapshots",
            vec![p("SnapshotId.1", id)],
        )
        .await;
        assert_eq!(
            element(&body, "status").as_deref(),
            Some(expected),
            "{body}"
        );
    }
    assert_eq!(inventory(&router, WEST).await, vec![source]);
    let returned = copy(&router, EAST, WEST, &good).await;
    past_the_transition().await;
    let body = ok(
        &router,
        WEST,
        "DescribeSnapshots",
        vec![p("SnapshotId.1", &returned)],
    )
    .await;
    assert_eq!(element(&body, "status").as_deref(), Some("completed"));
    assert_eq!(element(&body, "volumeSize").as_deref(), Some("8"));
    assert!(!inventory(&router, EAST).await.contains(&returned));
}

#[tokio::test]
async fn regional_snapshot_writes_reject_a_foreign_source_and_keep_the_original() {
    let (router, _) = emulator();
    let (vol, id) = seed(&router, WEST).await;
    missing(
        &router,
        EAST,
        "CreateSnapshot",
        vec![p("VolumeId", &vol)],
        "InvalidVolume.NotFound",
    )
    .await;
    missing(
        &router,
        EAST,
        "DeleteSnapshot",
        vec![p("SnapshotId", &id)],
        "InvalidSnapshot.NotFound",
    )
    .await;
    missing(
        &router,
        EAST,
        "CreateVolume",
        vec![p("SnapshotId", &id), p("AvailabilityZone", "us-east-1a")],
        "InvalidSnapshot.NotFound",
    )
    .await;
    missing(
        &router,
        EAST,
        "DeleteVolume",
        vec![p("VolumeId", &vol)],
        "InvalidVolume.NotFound",
    )
    .await;
    assert!(inventory(&router, EAST).await.is_empty());
    assert_eq!(inventory(&router, WEST).await, vec![id.clone()]);
    ok(&router, WEST, "DeleteVolume", vec![p("VolumeId", vol)]).await;
    past_the_transition().await;
    assert_eq!(inventory(&router, WEST).await, vec![id]);
    assert!(inventory(&router, EAST).await.is_empty());
}
