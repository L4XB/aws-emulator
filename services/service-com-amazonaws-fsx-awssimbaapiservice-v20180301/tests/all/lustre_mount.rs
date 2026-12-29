// SPDX-License-Identifier: CC0-1.0

//! Exercise Lustre mount identity across create, read, update and restore through the shared EC2 and FSx router.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::file_system_lifecycle::{emulator, ok, with_client_request_token, PAST_TRANSITION};

fn request(subnet: &str, deployment: &str) -> Value {
    let mut body = json!({
        "FileSystemType":"LUSTRE","StorageCapacity":1200,"StorageType":"SSD","SubnetIds":[subnet],
        "LustreConfiguration":{"DeploymentType":deployment}
    });
    let config = &mut body["LustreConfiguration"];
    if deployment == "PERSISTENT_2" {
        config["PerUnitStorageThroughput"] = json!(250);
        config["MetadataConfiguration"] = json!({"Mode":"USER_PROVISIONED","Iops":6000});
    } else if deployment == "PERSISTENT_1" {
        config["PerUnitStorageThroughput"] = json!(50);
    }
    body
}

async fn read(router: &MultiServiceRouter, id: &Value) -> Value {
    let data = ok(
        router,
        "DescribeFileSystems",
        &json!({"FileSystemIds":[id]}),
    )
    .await;
    assert_eq!(data["FileSystems"].as_array().unwrap().len(), 1);
    data["FileSystems"][0].clone()
}

fn mount(fs: &Value) -> &str {
    let name = fs["LustreConfiguration"]["MountName"]
        .as_str()
        .expect("Lustre mount name");
    assert!((1..=8).contains(&name.len()));
    assert!(name
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')));
    name
}

#[tokio::test]
async fn mount_names_are_stable_across_retry_and_unique_for_persistent_and_scratch_2() {
    let router = emulator().await;
    let mut used = BTreeSet::new();
    for deployment in [
        "DEFAULT",
        "SCRATCH_1",
        "SCRATCH_2",
        "PERSISTENT_1",
        "PERSISTENT_2",
        "PERSISTENT_2",
    ] {
        let mut body = request(router.subnet_a(), deployment);
        if deployment == "DEFAULT" {
            body.as_object_mut().unwrap().remove("LustreConfiguration");
        }
        let call = with_client_request_token(&body);
        let first = ok(&router, "CreateFileSystem", &call).await;
        let fs = &first["FileSystem"];
        let name = mount(fs);
        if matches!(deployment, "DEFAULT" | "SCRATCH_1") {
            assert_eq!(name, "fsx");
        } else {
            assert_ne!(name, "fsx");
            assert!(used.insert(name.to_owned()));
        }
        let retry = ok(&router, "CreateFileSystem", &call).await;
        assert_eq!(retry["FileSystem"]["FileSystemId"], fs["FileSystemId"]);
        assert_eq!(mount(&retry["FileSystem"]), name);
        let stored = read(&router, &fs["FileSystemId"]).await;
        assert_eq!(mount(&stored), name);
        if deployment == "PERSISTENT_2" {
            assert_eq!(
                stored["LustreConfiguration"]["MetadataConfiguration"],
                body["LustreConfiguration"]["MetadataConfiguration"]
            );
        }
    }
}

#[tokio::test]
async fn restore_replaces_the_source_mount_and_preserves_metadata() {
    let router = emulator().await;
    let body = request(router.subnet_a(), "PERSISTENT_2");
    let fs = &ok(
        &router,
        "CreateFileSystem",
        &with_client_request_token(&body),
    )
    .await["FileSystem"];
    tokio::time::sleep(PAST_TRANSITION).await;
    let backup = ok(
        &router,
        "CreateBackup",
        &with_client_request_token(&json!({"FileSystemId":fs["FileSystemId"]})),
    )
    .await;
    tokio::time::sleep(PAST_TRANSITION).await;
    let request = with_client_request_token(
        &json!({"BackupId":backup["Backup"]["BackupId"],"SubnetIds":[router.subnet_b()]}),
    );
    let new_fs = &ok(&router, "CreateFileSystemFromBackup", &request).await["FileSystem"];
    assert_ne!(mount(fs), mount(new_fs));
    let observed = read(&router, &new_fs["FileSystemId"]).await;
    assert_eq!(mount(&observed), mount(new_fs));
    assert_eq!(
        observed["LustreConfiguration"]["MetadataConfiguration"],
        body["LustreConfiguration"]["MetadataConfiguration"]
    );
    assert_eq!(mount(&read(&router, &fs["FileSystemId"]).await), mount(fs));
}

#[tokio::test]
async fn maintenance_update_keeps_the_mount_on_the_same_file_system() {
    let router = emulator().await;
    let input = with_client_request_token(&request(router.subnet_a(), "PERSISTENT_2"));
    let created = ok(&router, "CreateFileSystem", &input).await;
    let fs = &created["FileSystem"];
    let name = mount(fs);
    tokio::time::sleep(PAST_TRANSITION).await;
    let updated = ok(
        &router,
        "UpdateFileSystem",
        &json!({
            "FileSystemId": fs["FileSystemId"],
            "LustreConfiguration": {"WeeklyMaintenanceStartTime": "2:03:00"},
        }),
    )
    .await;
    assert_eq!(mount(&updated["FileSystem"]), name);
    let observed = read(&router, &fs["FileSystemId"]).await;
    assert_eq!(mount(&observed), name);
    assert_eq!(
        observed["LustreConfiguration"]["WeeklyMaintenanceStartTime"],
        "2:03:00"
    );
}
