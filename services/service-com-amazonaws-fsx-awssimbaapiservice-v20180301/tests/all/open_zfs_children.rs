// SPDX-License-Identifier: CC0-1.0

//! Verify OpenZFS volume creation through the service router and an independent read.

use crate::file_system_lifecycle::{
    emulator, failure, ok, with_client_request_token, Emulator, PAST_TRANSITION,
};
use serde_json::{json, Value};

async fn new_root(router: &Emulator) -> String {
    let request = with_client_request_token(&json!({
        "FileSystemType":"OPENZFS","StorageCapacity":64,"StorageType":"SSD",
        "SubnetIds":[router.subnet_a()],
        "OpenZFSConfiguration":{"DeploymentType":"SINGLE_AZ_1","ThroughputCapacity":64}
    }));
    let response = ok(router, "CreateFileSystem", &request).await;
    tokio::time::sleep(PAST_TRANSITION).await;
    response["FileSystem"]["OpenZFSConfiguration"]["RootVolumeId"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn child(root: &str, name: &str) -> Value {
    with_client_request_token(&json!({
        "Name":name,"VolumeType":"OPENZFS",
        "OpenZFSConfiguration":{"ParentVolumeId":root}
    }))
}

async fn read(router: &Emulator, id: &Value) -> Value {
    let answer = ok(router, "DescribeVolumes", &json!({"VolumeIds":[id]})).await;
    assert_eq!(answer["Volumes"].as_array().unwrap().len(), 1);
    answer["Volumes"][0].clone()
}

#[tokio::test]
async fn children_keep_their_parent_exports_and_quota_on_replay() {
    let router = emulator().await;
    let root = new_root(&router).await;
    let mut request = child(&root, "projects");
    request["Tags"] = json!([{"Key":"owner","Value":"publishing"},{"Key":"team","Value":"layout"}]);
    request["OpenZFSConfiguration"] = json!({
        "ParentVolumeId":root,"ReadOnly":false,"RecordSizeKiB":128,
        "DataCompressionType":"LZ4","CopyTagsToSnapshots":true,
        "StorageCapacityQuotaGiB":16,
        "NfsExports":[{"ClientConfigurations":[
            {"Clients":"10.12.1.0/24","Options":["rw","root_squash"]},
            {"Clients":"10.12.2.0/24","Options":["ro","root_squash"]}
        ]}]
    });
    let answer = ok(&router, "CreateVolume", &request).await;
    let id = &answer["Volume"]["VolumeId"];
    assert_ne!(id, &json!(root));
    assert_eq!(answer["Volume"]["Lifecycle"], "CREATING");
    tokio::time::sleep(PAST_TRANSITION).await;
    let stored = read(&router, id).await;
    assert_eq!(stored["Lifecycle"], "AVAILABLE");
    assert_eq!(
        stored["FileSystemId"],
        read(&router, &json!(root)).await["FileSystemId"]
    );
    let mut expected = request["OpenZFSConfiguration"].clone();
    expected["VolumePath"] = json!("/fsx/projects");
    assert_eq!(stored["OpenZFSConfiguration"], expected);
    request["Tags"].as_array_mut().unwrap().reverse();
    assert_eq!(
        ok(&router, "CreateVolume", &request).await["Volume"],
        stored
    );
    request["OpenZFSConfiguration"]["ReadOnly"] = json!(true);
    assert_eq!(
        failure(&router, "CreateVolume", &request).await.1,
        "IncompatibleParameterError"
    );
    assert_eq!(
        failure(&router, "CreateVolume", &child(&root, "projects"))
            .await
            .1,
        "BadRequest"
    );
    let nested = ok(
        &router,
        "CreateVolume",
        &child(id.as_str().unwrap(), "projects"),
    )
    .await;
    assert_eq!(
        nested["Volume"]["OpenZFSConfiguration"]["VolumePath"],
        "/fsx/projects/projects"
    );
    assert_eq!(read(&router, id).await, stored);
}

#[tokio::test]
async fn rejected_children_do_not_consume_storage_or_a_request_token() {
    let router = emulator().await;
    let root = new_root(&router).await;
    let mut first = child(&root, "first");
    first["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(40);
    ok(&router, "CreateVolume", &first).await;
    let mut second = child(&root, "second");
    // A configured maximum may exceed physical storage. A reservation may not.
    second["OpenZFSConfiguration"]["StorageCapacityQuotaGiB"] = json!(100);
    second["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(25);
    assert_eq!(
        failure(&router, "CreateVolume", &second).await.1,
        "BadRequest"
    );
    second["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(24);
    let response = ok(&router, "CreateVolume", &second).await;
    assert_eq!(
        response["Volume"]["OpenZFSConfiguration"]["StorageCapacityQuotaGiB"],
        100
    );
    assert_eq!(
        failure(
            &router,
            "CreateVolume",
            &child("fsvol-fffffffffffffffff", "absent")
        )
        .await
        .1,
        "VolumeNotFound"
    );
    let mut bad = child(&root, "third");
    bad["OpenZFSConfiguration"]["RecordSizeKiB"] = json!(17);
    assert_eq!(failure(&router, "CreateVolume", &bad).await.0, 400);
    let mut grandchild = child(
        response["Volume"]["VolumeId"].as_str().unwrap(),
        "grandchild",
    );
    grandchild["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(1);
    assert_eq!(
        failure(&router, "CreateVolume", &grandchild).await.1,
        "BadRequest"
    );
    grandchild["OpenZFSConfiguration"]["StorageCapacityReservationGiB"] = json!(-1);
    grandchild["OpenZFSConfiguration"]["StorageCapacityQuotaGiB"] = json!(101);
    assert_eq!(
        failure(&router, "CreateVolume", &grandchild).await.1,
        "BadRequest"
    );
    let page = ok(&router, "DescribeVolumes", &json!({})).await;
    assert_eq!(page["Volumes"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn a_full_copy_and_a_clone_have_different_dependencies() {
    let router = emulator().await;
    let root = new_root(&router).await;
    let other_root = new_root(&router).await;
    for (name, strategy) in [("isolated", "FULL_COPY"), ("linked", "CLONE")] {
        let start = ok(
            &router,
            "CreateSnapshot",
            &with_client_request_token(&json!({
                "Name":name,"VolumeId":root
            })),
        )
        .await;
        let snap = &start["Snapshot"];
        tokio::time::sleep(PAST_TRANSITION).await;
        let mut request = child(&root, name);
        request["OpenZFSConfiguration"]["OriginSnapshot"] = json!({
            "SnapshotARN":snap["ResourceARN"], "CopyStrategy":strategy
        });
        request["OpenZFSConfiguration"]["UserAndGroupQuotas"] = json!([
            {"Id":1002,"StorageCapacityQuotaGiB":8,"Type":"USER"},
            {"Id":2012,"StorageCapacityQuotaGiB":32,"Type":"GROUP"}
        ]);
        // A live snapshot from another file system cannot be used with this parent.
        let mut foreign = request.clone();
        foreign["OpenZFSConfiguration"]["ParentVolumeId"] = json!(other_root);
        assert_eq!(
            failure(&router, "CreateVolume", &foreign).await.1,
            "BadRequest"
        );
        let answer = ok(&router, "CreateVolume", &request).await;
        tokio::time::sleep(PAST_TRANSITION).await;
        let stored = read(&router, &answer["Volume"]["VolumeId"]).await;
        for key in ["UserAndGroupQuotas", "OriginSnapshot"] {
            assert_eq!(
                stored["OpenZFSConfiguration"][key],
                request["OpenZFSConfiguration"][key]
            );
        }
        let delete = with_client_request_token(&json!({"SnapshotId":snap["SnapshotId"]}));
        if strategy == "CLONE" {
            assert_eq!(
                failure(&router, "DeleteSnapshot", &delete).await.1,
                "BadRequest"
            );
        } else {
            ok(&router, "DeleteSnapshot", &delete).await;
            assert_eq!(
                ok(&router, "CreateVolume", &request).await["Volume"]["VolumeId"],
                stored["VolumeId"]
            );
            let mut other = child(&root, "gone");
            other["OpenZFSConfiguration"]["OriginSnapshot"] =
                request["OpenZFSConfiguration"]["OriginSnapshot"].clone();
            assert_eq!(
                failure(&router, "CreateVolume", &other).await.1,
                "BadRequest"
            );
        }
    }
}
