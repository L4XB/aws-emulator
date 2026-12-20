// SPDX-License-Identifier: CC0-1.0

//! OpenZFS volume creation through the same FSx and EC2 routes as the root-volume tests.

use crate::file_system_lifecycle::{
    emulator, failure, ok, tag_pairs, with_client_request_token, Emulator, PAST_TRANSITION,
};
use serde_json::{json, Value};

async fn root(router: &Emulator) -> String {
    let request = with_client_request_token(&json!({
        "FileSystemType":"OPENZFS", "StorageCapacity":64, "StorageType":"SSD",
        "SubnetIds":[router.subnet_a()],
        "Tags":[{"Key":"Team","Value":"shared"}],
        "OpenZFSConfiguration":{"DeploymentType":"SINGLE_AZ_1","ThroughputCapacity":64,
                                "CopyTagsToVolumes":true}
    }));
    let fs = ok(router, "CreateFileSystem", &request).await;
    tokio::time::sleep(PAST_TRANSITION).await;
    fs["FileSystem"]["OpenZFSConfiguration"]["RootVolumeId"]
        .as_str()
        .unwrap()
        .to_string()
}

fn child(root: &str, name: &str) -> Value {
    with_client_request_token(&json!({"VolumeType":"OPENZFS", "Name":name,
        "OpenZFSConfiguration":{"ParentVolumeId":root}}))
}

async fn read(router: &Emulator, id: &Value) -> Value {
    let page = ok(router, "DescribeVolumes", &json!({"VolumeIds":[id]})).await;
    assert_eq!(page["Volumes"].as_array().unwrap().len(), 1);
    page["Volumes"][0].clone()
}

async fn rejected(router: &Emulator, request: &Value, code: &str) {
    assert_eq!(
        failure(router, "CreateVolume", request).await,
        (400, code.to_string())
    );
}

#[tokio::test]
async fn child_volume_preserves_exports_quotas_and_ancestry() {
    let api = emulator().await;
    let parent = root(&api).await;
    let mut request = child(&parent, "editions");
    let cfg = &mut request["OpenZFSConfiguration"];
    cfg["CopyTagsToSnapshots"] = json!(true);
    cfg["DataCompressionType"] = json!("LZ4");
    cfg["StorageCapacityQuotaGiB"] = json!(16);
    cfg["StorageCapacityReservationGiB"] = json!(8);
    cfg["UserAndGroupQuotas"] = json!([
        {"Type":"USER","Id":100,"StorageCapacityQuotaGiB":4},
        {"Type":"GROUP","Id":100,"StorageCapacityQuotaGiB":12}
    ]);
    cfg["NfsExports"] = json!([{"ClientConfigurations":[
        {"Clients":"10.0.1.0/24","Options":["rw","no_root_squash"]},
        {"Clients":"10.0.2.0/24","Options":["ro","root_squash"]}
    ]}]);
    let first = &ok(&api, "CreateVolume", &request).await["Volume"];
    assert_eq!(first["Lifecycle"], "CREATING");
    assert_ne!(first["VolumeId"], parent);
    assert_eq!(
        tag_pairs(first.get("Tags")),
        vec![("Team".to_string(), "shared".to_string())]
    );
    tokio::time::sleep(PAST_TRANSITION).await;
    let live = read(&api, &first["VolumeId"]).await;
    assert_eq!(live["Lifecycle"], "AVAILABLE");
    let readback = &live["OpenZFSConfiguration"];
    for (field, value) in request["OpenZFSConfiguration"].as_object().unwrap() {
        assert_eq!(&readback[field], value, "{field}");
    }
    assert_eq!(readback["VolumePath"], "/fsx/editions");
    assert_eq!(readback["RecordSizeKiB"], 128);
    assert_eq!(readback["ReadOnly"], false);
    let nested = child(first["VolumeId"].as_str().unwrap(), "editions");
    let nested = ok(&api, "CreateVolume", &nested).await;
    assert_eq!(
        nested["Volume"]["OpenZFSConfiguration"]["VolumePath"],
        "/fsx/editions/editions"
    );
    assert_eq!(nested["Volume"]["FileSystemId"], first["FileSystemId"]);
    let snapshot = ok(
        &api,
        "CreateSnapshot",
        &with_client_request_token(&json!({
            "VolumeId": first["VolumeId"],"Name":"release"
        })),
    )
    .await;
    assert_eq!(snapshot["Snapshot"]["VolumeId"], first["VolumeId"]);
    assert_eq!(
        tag_pairs(snapshot["Snapshot"].get("Tags")),
        tag_pairs(first.get("Tags"))
    );
}

#[tokio::test]
async fn token_replays_return_one_volume_and_preserve_explicit_tags() {
    let api = emulator().await;
    let parent = root(&api).await;
    let mut request = child(&parent, "archive");
    request["Tags"] = json!([{"Key":"B","Value":"second"},{"Key":"A","Value":"first"}]);
    let first = ok(&api, "CreateVolume", &request).await;
    request["Tags"].as_array_mut().unwrap().reverse();
    let replay = ok(&api, "CreateVolume", &request).await;
    assert_eq!(first["Volume"]["VolumeId"], replay["Volume"]["VolumeId"]);
    assert_eq!(
        tag_pairs(replay["Volume"].get("Tags")),
        tag_pairs(request.get("Tags"))
    );
    request["OpenZFSConfiguration"]["ReadOnly"] = json!(true);
    rejected(&api, &request, "IncompatibleParameterError").await;
    rejected(&api, &child(&parent, "archive"), "BadRequest").await;
    let page = ok(&api, "DescribeVolumes", &json!({})).await;
    assert_eq!(page["Volumes"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn invalid_creates_leave_no_child_or_replay() {
    let api = emulator().await;
    let parent = root(&api).await;
    let mut request = child(&parent, "trial");
    for cfg in [
        json!({"RecordSizeKiB":7}),
        json!({"RecordSizeKiB":2048}),
        json!({"StorageCapacityQuotaGiB":8,"StorageCapacityReservationGiB":9}),
        json!({"StorageCapacityReservationGiB":65}),
        json!({"UserAndGroupQuotas":[{"Id":42,"Type":"USER","StorageCapacityQuotaGiB":4},
                                     {"Id":42,"Type":"USER","StorageCapacityQuotaGiB":8}]}),
    ] {
        let mut bad = request.clone();
        bad["OpenZFSConfiguration"]
            .as_object_mut()
            .unwrap()
            .extend(cfg.as_object().unwrap().clone());
        rejected(&api, &bad, "BadRequest").await;
    }
    for name in [".", "..", "nested/name"] {
        rejected(&api, &child(&parent, name), "BadRequest").await;
    }
    let missing = json!({"VolumeType":"OPENZFS","Name":"unattached"});
    rejected(&api, &missing, "MissingVolumeConfiguration").await;
    rejected(
        &api,
        &child("fsvol-fffffffffffffffff", "missing"),
        "VolumeNotFound",
    )
    .await;
    request["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(40);
    ok(&api, "CreateVolume", &request).await;
    let mut sibling = child(&parent, "other");
    sibling["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(25);
    rejected(&api, &sibling, "BadRequest").await;
    sibling["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(24);
    ok(&api, "CreateVolume", &sibling).await;
    let page = ok(&api, "DescribeVolumes", &json!({})).await;
    assert_eq!(page["Volumes"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn clones_pin_origins_and_full_copies_do_not() {
    let api = emulator().await;
    let parent = root(&api).await;
    for strategy in ["FULL_COPY", "CLONE"] {
        let snap = ok(
            &api,
            "CreateSnapshot",
            &with_client_request_token(&json!({
                "Name":strategy,"VolumeId":parent
            })),
        )
        .await;
        let snap = &snap["Snapshot"];
        tokio::time::sleep(PAST_TRANSITION).await;
        let mut request = child(&parent, strategy);
        let source = json!({"CopyStrategy":strategy, "SnapshotARN":snap["ResourceARN"]});
        request["OpenZFSConfiguration"]["OriginSnapshot"] = source.clone();
        let mut wrong = request.clone();
        wrong["OpenZFSConfiguration"]["OriginSnapshot"]["SnapshotARN"] = json!(snap["ResourceARN"]
            .as_str()
            .unwrap()
            .replace(&parent, "fsvol-fffffffffffffffff"));
        rejected(&api, &wrong, "BadRequest").await;
        let mut update = request.clone();
        update["OpenZFSConfiguration"]["OriginSnapshot"]["CopyStrategy"] =
            json!("INCREMENTAL_COPY");
        rejected(&api, &update, "BadRequest").await;
        let created = ok(&api, "CreateVolume", &request).await;
        let id = &created["Volume"]["VolumeId"];
        tokio::time::sleep(PAST_TRANSITION).await;
        let live = read(&api, id).await;
        assert_eq!(live["OpenZFSConfiguration"]["OriginSnapshot"], source);
        let delete = with_client_request_token(&json!({"SnapshotId":snap["SnapshotId"]}));
        if strategy == "CLONE" {
            assert_eq!(
                failure(&api, "DeleteSnapshot", &delete).await,
                (400, "BadRequest".to_string())
            );
        } else {
            ok(&api, "DeleteSnapshot", &delete).await;
            tokio::time::sleep(PAST_TRANSITION).await;
            assert_eq!(read(&api, id).await["Lifecycle"], "AVAILABLE");
            let mut gone = child(&parent, "after_deletion");
            gone["OpenZFSConfiguration"]["OriginSnapshot"] = source;
            rejected(&api, &gone, "BadRequest").await;
        }
    }
}

#[tokio::test]
async fn nested_reservations_consume_capacity_once_and_respect_ancestor_limits() {
    let api = emulator().await;
    let parent = root(&api).await;
    let mut branch = child(&parent, "branch");
    branch["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(40);
    branch["OpenZFSConfiguration"]["StorageCapacityQuotaGiB"] = json!(48);
    let response = ok(&api, "CreateVolume", &branch).await;
    let id = response["Volume"]["VolumeId"].as_str().unwrap();
    let mut sibling = child(&parent, "other");
    sibling["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(20);
    ok(&api, "CreateVolume", &sibling).await;
    tokio::time::sleep(PAST_TRANSITION).await;
    let mut leaf = child(id, "leaf");
    leaf["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(49);
    rejected(&api, &leaf, "BadRequest").await;
    leaf["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(45);
    rejected(&api, &leaf, "BadRequest").await;
    leaf["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(44);
    ok(&api, "CreateVolume", &leaf).await;
    let mut extra = child(&parent, "extra");
    extra["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(1);
    rejected(&api, &extra, "BadRequest").await;
}
