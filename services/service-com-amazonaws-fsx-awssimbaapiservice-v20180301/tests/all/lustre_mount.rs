// SPDX-License-Identifier: CC0-1.0

//! Exercise Lustre identity and metadata constraints through the shared EC2 and FSx router.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::file_system_lifecycle::{
    emulator, failure, ok, with_client_request_token, PAST_TRANSITION,
};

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
async fn invalid_metadata_does_not_create_a_file_system_or_reserve_its_token() {
    let router = emulator().await;
    for (deployment, storage, version, mode, iops) in [
        ("PERSISTENT_2", "SSD", "2.15", "USER_PROVISIONED", 9000),
        ("PERSISTENT_2", "SSD", "2.15", "USER_PROVISIONED", 18000),
        ("PERSISTENT_2", "SSD", "2.15", "AUTOMATIC", 6000),
        ("PERSISTENT_1", "SSD", "2.15", "USER_PROVISIONED", 6000),
        ("PERSISTENT_2", "SSD", "2.12", "USER_PROVISIONED", 6000),
        ("PERSISTENT_2", "SSD", "2.15", "USER_PROVISIONED", 15000),
    ] {
        let mut bad = with_client_request_token(&request(router.subnet_a(), deployment));
        bad["FileSystemTypeVersion"] = json!(version);
        bad["StorageType"] = json!(storage);
        bad["LustreConfiguration"]["MetadataConfiguration"] = json!({"Mode":mode,"Iops":iops});
        let before = ok(&router, "DescribeFileSystems", &json!({})).await;
        assert_eq!(
            failure(&router, "CreateFileSystem", &bad).await,
            (400, "BadRequest".to_owned())
        );
        assert_eq!(
            ok(&router, "DescribeFileSystems", &json!({})).await["FileSystems"]
                .as_array()
                .unwrap()
                .len(),
            before["FileSystems"].as_array().unwrap().len()
        );
        let mut good = request(router.subnet_a(), "PERSISTENT_2");
        good["ClientRequestToken"] = bad["ClientRequestToken"].clone();
        ok(&router, "CreateFileSystem", &good).await;
    }
}

#[tokio::test]
async fn metadata_increases_retain_the_mount_and_refused_changes_are_atomic() {
    let router = emulator().await;
    let body = request(router.subnet_a(), "PERSISTENT_2");
    let fs = &ok(
        &router,
        "CreateFileSystem",
        &with_client_request_token(&body),
    )
    .await["FileSystem"];
    let id = &fs["FileSystemId"];
    tokio::time::sleep(PAST_TRANSITION).await;
    let old = read(&router, id).await;
    for iops in [3000, 9000, 18000] {
        let change = json!({"FileSystemId":id,"LustreConfiguration":{"AutomaticBackupRetentionDays":8,
            "MetadataConfiguration":{"Mode":"USER_PROVISIONED","Iops":iops}}});
        assert_eq!(
            failure(&router, "UpdateFileSystem", &change).await,
            (400, "BadRequest".to_owned())
        );
        assert_eq!(read(&router, id).await, old);
    }
    let change = json!({"FileSystemId":id,"LustreConfiguration":{"MetadataConfiguration":{"Mode":"USER_PROVISIONED","Iops":24000}}});
    ok(&router, "UpdateFileSystem", &change).await;
    tokio::time::sleep(PAST_TRANSITION).await;
    let observed = read(&router, id).await;
    assert_eq!(mount(&observed), mount(fs));
    assert_eq!(
        observed["LustreConfiguration"]["MetadataConfiguration"]["Iops"],
        24000
    );
}

#[tokio::test]
async fn automatic_ssd_metadata_uses_the_capacity_of_each_file_system() {
    let router = emulator().await;
    for (gib, iops) in [
        (1200, 1500),
        (2400, 3000),
        (4800, 6000),
        (9600, 6000),
        (12000, 12000),
        (45600, 12000),
        (48000, 24000),
        (72000, 36000),
    ] {
        let mut create = request(router.subnet_a(), "PERSISTENT_2");
        create["StorageCapacity"] = json!(gib);
        create["LustreConfiguration"]["MetadataConfiguration"] = json!({"Mode":"AUTOMATIC"});
        let fs = &ok(
            &router,
            "CreateFileSystem",
            &with_client_request_token(&create),
        )
        .await["FileSystem"];
        let stored = read(&router, &fs["FileSystemId"]).await;
        for data in [fs, &stored] {
            assert_eq!(
                data["LustreConfiguration"]["MetadataConfiguration"],
                json!({"Mode":"AUTOMATIC","Iops":iops})
            );
        }
    }
}

#[tokio::test]
async fn metadata_floor_follows_the_requested_ssd_capacity_and_preserves_retry() {
    let router = emulator().await;
    for (capacity, below, floor) in [
        (2400, 1500, 3000),
        (4800, 3000, 6000),
        (48000, 12000, 24000),
    ] {
        let mut create = with_client_request_token(&request(router.subnet_a(), "PERSISTENT_2"));
        create["StorageCapacity"] = json!(capacity);
        create["LustreConfiguration"]["MetadataConfiguration"]["Iops"] = json!(below);
        assert_eq!(
            failure(&router, "CreateFileSystem", &create).await,
            (400, "BadRequest".to_owned())
        );
        create["LustreConfiguration"]["MetadataConfiguration"]["Iops"] = json!(floor);
        let fs = &ok(&router, "CreateFileSystem", &create).await["FileSystem"];
        let stored = read(&router, &fs["FileSystemId"]).await;
        assert_eq!(
            stored["LustreConfiguration"]["MetadataConfiguration"],
            json!({"Mode":"USER_PROVISIONED","Iops":floor})
        );
    }
}

#[tokio::test]
async fn simultaneous_ssd_growth_and_metadata_increase_leave_every_field_intact() {
    let router = emulator().await;
    let create = with_client_request_token(&request(router.subnet_a(), "PERSISTENT_2"));
    let fs = &ok(&router, "CreateFileSystem", &create).await["FileSystem"];
    let id = &fs["FileSystemId"];
    tokio::time::sleep(PAST_TRANSITION).await;
    let old = read(&router, id).await;
    let mut grow = json!({"FileSystemId":id, "StorageCapacity":4800,
       "LustreConfiguration":{"AutomaticBackupRetentionDays":8,
       "MetadataConfiguration":{"Mode":"USER_PROVISIONED","Iops":12000}}});
    assert_eq!(
        failure(&router, "UpdateFileSystem", &grow).await,
        (400, "BadRequest".to_owned())
    );
    assert_eq!(read(&router, id).await, old);
    grow.as_object_mut().unwrap().remove("StorageCapacity");
    ok(&router, "UpdateFileSystem", &grow).await;
    tokio::time::sleep(PAST_TRANSITION).await;
    let changed = read(&router, id).await;
    assert_eq!(changed["StorageCapacity"], old["StorageCapacity"]);
    assert_eq!(
        changed["LustreConfiguration"]["AutomaticBackupRetentionDays"],
        8
    );
    assert_eq!(
        changed["LustreConfiguration"]["MetadataConfiguration"]["Iops"],
        12000
    );
}

#[tokio::test]
async fn mode_changes_respect_the_existing_budget_and_keep_the_same_mount() {
    let router = emulator().await;
    let mut create = with_client_request_token(&request(router.subnet_a(), "PERSISTENT_2"));
    create["StorageCapacity"] = json!(4800);
    let fs = &ok(&router, "CreateFileSystem", &create).await["FileSystem"];
    let id = &fs["FileSystemId"];
    tokio::time::sleep(PAST_TRANSITION).await;
    let auto = json!({"FileSystemId":id,"LustreConfiguration":{
        "MetadataConfiguration":{"Mode":"AUTOMATIC"}}});
    ok(&router, "UpdateFileSystem", &auto).await;
    tokio::time::sleep(PAST_TRANSITION).await;
    let changed = read(&router, id).await;
    assert_eq!(mount(&changed), mount(fs));
    assert_eq!(
        changed["LustreConfiguration"]["MetadataConfiguration"],
        json!({"Mode":"AUTOMATIC","Iops":6000})
    );
    let manual = json!({"FileSystemId":id,"LustreConfiguration":{
        "MetadataConfiguration":{"Mode":"USER_PROVISIONED","Iops":12000}}});
    ok(&router, "UpdateFileSystem", &manual).await;
    tokio::time::sleep(PAST_TRANSITION).await;
    let after = read(&router, id).await;
    assert_eq!(
        after["LustreConfiguration"]["MetadataConfiguration"]["Iops"],
        12000
    );
    assert_eq!(
        failure(&router, "UpdateFileSystem", &auto).await,
        (400, "BadRequest".to_owned())
    );
    assert_eq!(read(&router, id).await, after);
}
