// SPDX-License-Identifier: CC0-1.0

//! A DMS Serverless operator can inspect new configurations before the first start.
use crate::migration_task_slice::{error_code, text, Emulator};
use serde_json::json;

#[tokio::test]
async fn initial_inventory_tracks_config_identity_and_removal() {
    let emulator = Emulator::new();
    let op = "DescribeReplications";
    let empty = emulator.ok("initial inventory", op, &json!({})).await;
    assert_eq!(empty["Replications"], json!([]));
    let source = emulator
        .endpoint("inventory-source", "source", "postgres")
        .await;
    let target = emulator
        .endpoint("inventory-target", "target", "postgres")
        .await;
    let mut arns = Vec::new();
    for index in 0..21 {
        let created = emulator.ok("register config","CreateReplicationConfig",&json!({
            "ReplicationConfigIdentifier":format!("snapshot-{index}"),
            "SourceEndpointArn":source,"TargetEndpointArn":target,"ReplicationType":"full-load",
            "TableMappings":"{\"rules\":[]}","ComputeConfig":{"MaxCapacityUnits":4}
        })).await;
        arns.push(text(&created, "/ReplicationConfig/ReplicationConfigArn"));
    }
    let first = emulator
        .ok("first page", op, &json!({"MaxRecords":20}))
        .await;
    assert_eq!(first["Replications"].as_array().unwrap().len(), 20);
    let next = emulator
        .ok(
            "remaining inventory",
            op,
            &json!({"MaxRecords":20,"Marker":first["Marker"]}),
        )
        .await;
    assert_eq!(next["Replications"].as_array().unwrap().len(), 1);
    assert_eq!(next["Replications"][0]["ReplicationConfigArn"], arns[20]);
    assert!(next.get("Marker").is_none());
    let by_name = json!({"Name":"replication-config-id","Values":["snapshot-2","snapshot-4"]});
    let by_arn = json!({"Name":"replication-config-arn","Values":[arns[4]]});
    let filter = json!({"Filters":[by_name,by_arn]});
    let response = emulator.ok("both filters", op, &filter).await;
    assert_eq!(response["Replications"].as_array().unwrap().len(), 1);
    let row = &response["Replications"][0];
    assert_eq!(row["ReplicationConfigArn"], arns[4]);
    assert_eq!(row["ReplicationConfigIdentifier"], "snapshot-4");
    assert_eq!(row["SourceEndpointArn"], source);
    assert_eq!(row["TargetEndpointArn"], target);
    assert_eq!(row["ReplicationType"], "full-load");
    assert_eq!(row["Status"], "ready");
    for absent in [
        "ReplicationStats",
        "StartReplicationType",
        "ProvisionData",
        "RecoveryCheckpoint",
        "ReplicationLastStopTime",
    ] {
        assert!(row.get(absent).is_none());
    }
    emulator
        .ok(
            "remove staged configuration",
            "DeleteReplicationConfig",
            &json!({"ReplicationConfigArn":arns[4]}),
        )
        .await;
    let (status, error) = emulator.call(op, &filter).await;
    assert_eq!(status, 400);
    assert!(error_code(&error).contains("ResourceNotFoundFault"));
    let rest = emulator
        .ok("second id remains", op, &json!({"Filters":[by_name]}))
        .await;
    assert_eq!(rest["Replications"][0]["ReplicationConfigArn"], arns[2]);
    for invalid in [
        json!({"MaxRecords":0}),
        json!({"Marker":"malformed"}),
        json!({"Filters":[{"Name":"unknown","Values":["snapshot-2"]}]}),
    ] {
        assert_eq!(emulator.call(op, &invalid).await.0, 400);
    }
}
