// SPDX-License-Identifier: CC0-1.0

//! ONTAP storage and volume lifecycle through local EC2 and FSx routing.
use crate::file_system_lifecycle::{
    emulator, failure, ok, with_client_request_token, Emulator, PAST_TRANSITION,
};
use serde_json::{json, Value};

async fn server() -> (Emulator, Value) {
    let api = emulator().await;
    let request = with_client_request_token(&json!({
        "FileSystemType":"ONTAP","StorageCapacity":1024,"StorageType":"SSD","SubnetIds":[api.subnet_a()],
        "OntapConfiguration":{"DeploymentType":"SINGLE_AZ_2","PreferredSubnetId":api.subnet_a(),
        "HAPairs":1,"ThroughputCapacityPerHAPair":384}
    }));
    let fs = ok(&api, "CreateFileSystem", &request).await;
    tokio::time::sleep(PAST_TRANSITION).await;
    (api, fs["FileSystem"]["FileSystemId"].clone())
}

fn request(fs: &Value, name: &str) -> Value {
    with_client_request_token(
        &json!({"FileSystemId":fs,"Name":name,"RootVolumeSecurityStyle":"UNIX",
        "Tags":[{"Key":"Lab","Value":"cold"}]}),
    )
}

async fn machine(api: &Emulator, fs: &Value, name: &str) -> Value {
    let response = ok(api, "CreateStorageVirtualMachine", &request(fs, name)).await;
    assert_eq!(response["StorageVirtualMachine"]["Lifecycle"], "CREATING");
    response["StorageVirtualMachine"]["StorageVirtualMachineId"].clone()
}

fn volume(svm: &Value, name: &str) -> Value {
    with_client_request_token(&json!({"VolumeType":"ONTAP","Name":name,
        "OntapConfiguration":{"StorageVirtualMachineId":svm,"SizeInMegabytes":1024,
            "JunctionPath":format!("/{name}"),"StorageEfficiencyEnabled":true,
            "TieringPolicy":{"Name":"SNAPSHOT_ONLY","CoolingPeriod":21}}}))
}

async fn list(api: &Emulator, svm: &Value) -> Vec<Value> {
    ok(
        api,
        "DescribeVolumes",
        &json!({"Filters":[{"Name":"storage-virtual-machine-id","Values":[svm]}]}),
    )
    .await["Volumes"]
        .as_array()
        .unwrap()
        .clone()
}

#[tokio::test]
async fn scoped_roots_paging_and_idempotency() {
    let (api, fs) = server().await;
    let body = request(&fs, "a-store");
    let r = ok(&api, "CreateStorageVirtualMachine", &body).await;
    let id = r["StorageVirtualMachine"]["StorageVirtualMachineId"].clone();
    assert_eq!(ok(&api, "CreateStorageVirtualMachine", &body).await, r);
    let mut changed = body.clone();
    changed["Name"] = json!("new-store");
    assert_eq!(
        failure(&api, "CreateStorageVirtualMachine", &changed)
            .await
            .1,
        "IncompatibleParameterError"
    );
    let other = machine(&api, &fs, "b-store").await;
    assert_eq!(
        failure(&api, "CreateVolume", &volume(&id, "early")).await.1,
        "BadRequest"
    );
    tokio::time::sleep(PAST_TRANSITION).await;
    let filter = json!([{"Name":"file-system-id","Values":[fs]}]);
    let page = ok(
        &api,
        "DescribeStorageVirtualMachines",
        &json!({"Filters":filter,"MaxResults":1}),
    )
    .await;
    let record = &page["StorageVirtualMachines"][0];
    assert_eq!(record["StorageVirtualMachineId"], id);
    assert_eq!(record["Lifecycle"], "CREATED");
    let next = ok(
        &api,
        "DescribeStorageVirtualMachines",
        &json!({"Filters":filter,"NextToken":page["NextToken"]}),
    )
    .await;
    assert_eq!(
        next["StorageVirtualMachines"][0]["StorageVirtualMachineId"],
        other
    );
    assert_eq!(
        failure(
            &api,
            "DescribeStorageVirtualMachines",
            &json!({"NextToken":page["NextToken"]})
        )
        .await
        .1,
        "BadRequest"
    );
    assert_eq!(list(&api, &id).await.len(), 1);
    let tags = ok(
        &api,
        "ListTagsForResource",
        &json!({"ResourceARN":record["ResourceARN"]}),
    )
    .await;
    assert_eq!(tags["Tags"], body["Tags"]);
    let mut missing = volume(&json!("svm-fffffffffffffffff"), "none");
    assert_eq!(
        failure(&api, "CreateVolume", &missing).await.1,
        "StorageVirtualMachineNotFound"
    );
    missing["OntapConfiguration"]["StorageVirtualMachineId"] = id;
    let created = ok(&api, "CreateVolume", &missing).await;
    assert_eq!(created["Volume"]["FileSystemId"], fs);
}

#[tokio::test]
async fn volume_membership_inheritance_and_tier() {
    let (api, fs) = server().await;
    let first = machine(&api, &fs, "rendercache").await;
    let second = machine(&api, &fs, "other").await;
    tokio::time::sleep(PAST_TRANSITION).await;
    let req = volume(&first, "frames");
    let created = ok(&api, "CreateVolume", &req).await;
    let id = &created["Volume"]["VolumeId"];
    assert_eq!(ok(&api, "CreateVolume", &req).await, created);
    let mut conflict = req.clone();
    conflict["OntapConfiguration"]["SizeInMegabytes"] = json!(4096);
    assert_eq!(
        failure(&api, "CreateVolume", &conflict).await.1,
        "IncompatibleParameterError"
    );
    let mut duplicate = volume(&first, "more");
    duplicate["OntapConfiguration"]["JunctionPath"] = json!("/frames");
    assert_eq!(
        failure(&api, "CreateVolume", &duplicate).await.1,
        "BadRequest"
    );
    let mut bad = volume(&first, "incorrect");
    bad["OntapConfiguration"]["TieringPolicy"]["Name"] = json!("NONE");
    assert_eq!(failure(&api, "CreateVolume", &bad).await.1, "BadRequest");
    ok(&api, "CreateVolume", &volume(&second, "frames")).await;
    tokio::time::sleep(PAST_TRANSITION).await;
    let volumes = list(&api, &first).await;
    assert_eq!(volumes.len(), 2);
    assert_eq!(
        volumes[0]["OntapConfiguration"]["StorageVirtualMachineRoot"],
        true
    );
    assert_eq!(volumes[1]["VolumeId"], *id);
    assert_eq!(volumes[1]["Lifecycle"], "AVAILABLE");
    let config = &volumes[1]["OntapConfiguration"];
    assert_eq!(config["SecurityStyle"], "UNIX");
    assert_eq!(config["SizeInBytes"], 1073741824);
    assert_eq!(
        config["TieringPolicy"],
        req["OntapConfiguration"]["TieringPolicy"]
    );
    let snapshot = ok(
        &api,
        "CreateSnapshot",
        &with_client_request_token(&json!({"Name":"client-read","VolumeId":id})),
    )
    .await;
    assert_eq!(snapshot["Snapshot"]["VolumeId"], *id);
    assert_eq!(snapshot["Snapshot"]["SnapshotType"], "ONTAP");
}

#[tokio::test]
async fn retention_units_and_no_partial_write() {
    let (api, fs) = server().await;
    let id = machine(&api, &fs, "inspection").await;
    tokio::time::sleep(PAST_TRANSITION).await;
    let mut request = volume(&id, "inspection_hold");
    request["Tags"] = json!([{"Key":"Purpose","Value":"InspectionEvidence"}]);
    let c = &mut request["OntapConfiguration"];
    c["TieringPolicy"] = json!({"Name":"NONE"});
    c["SizeInMegabytes"] = json!(204800);
    c["SnaplockConfiguration"] = json!({
        "SnaplockType":"COMPLIANCE","VolumeAppendModeEnabled":false,"AutocommitPeriod":{"Type":"HOURS","Value":2},
        "RetentionPeriod":{"MinimumRetention":{"Type":"DAYS","Value":30},"DefaultRetention":{"Type":"DAYS","Value":365},
        "MaximumRetention":{"Type":"YEARS","Value":2}}});
    for invalid in [
        json!({"Type":"DAYS","Value":730}),
        json!({"Type":"DAYS","Value":1}),
        json!({"Type":"MONTHS","Value":13}),
        json!({"Type":"INFINITE","Value":1}),
    ] {
        let mut bad = request.clone();
        bad["OntapConfiguration"]["SnaplockConfiguration"]["RetentionPeriod"]["MaximumRetention"] =
            invalid;
        assert_eq!(failure(&api, "CreateVolume", &bad).await.1, "BadRequest");
    }
    assert_eq!(list(&api, &id).await.len(), 1);
    let v = ok(&api, "CreateVolume", &request).await;
    let read = ok(
        &api,
        "DescribeVolumes",
        &json!({"VolumeIds":[v["Volume"]["VolumeId"]]}),
    )
    .await;
    let volume = &read["Volumes"][0];
    assert_eq!(
        volume["OntapConfiguration"]["SnaplockConfiguration"]["RetentionPeriod"],
        request["OntapConfiguration"]["SnaplockConfiguration"]["RetentionPeriod"]
    );
    assert_eq!(volume["OntapConfiguration"]["SizeInBytes"], 214748364800u64);
    assert_eq!(
        ok(
            &api,
            "ListTagsForResource",
            &json!({"ResourceARN":volume["ResourceARN"]})
        )
        .await["Tags"],
        request["Tags"]
    );
}

#[tokio::test]
async fn svm_policy_scope_is_stored_under_the_owning_file_system() {
    let (api, fs) = server().await;
    let id = machine(&api, &fs, "render").await;
    tokio::time::sleep(PAST_TRANSITION).await;
    for kind in ["SnapshotPolicy", "SnapmirrorPolicy"] {
        let mut policy = json!({"Name":"daily-copy","StorageVirtualMachineId":id});
        if kind == "SnapshotPolicy" {
            policy["Schedules"] = json!([{"Name":"daily","Count":7}]);
        }
        let result = ok(
            &api,
            &format!("Create{kind}"),
            &with_client_request_token(&policy),
        )
        .await;
        assert_eq!(result[kind]["Scope"], "SVM");
        assert_eq!(result[kind]["StorageVirtualMachineId"], id);
        assert_eq!(result[kind]["FileSystemId"], fs);
        let collection = format!("{}ies", kind.strip_suffix('y').unwrap());
        let reply = ok(
            &api,
            &format!("Describe{collection}"),
            &json!({"Filters":[{"Name":"storage-virtual-machine-id","Values":[id]}]}),
        )
        .await;
        assert_eq!(reply[&collection].as_array().unwrap().len(), 1);
        assert_eq!(reply[&collection][0]["Scope"], "SVM");
        assert_eq!(reply[&collection][0]["StorageVirtualMachineId"], id);
    }
}
