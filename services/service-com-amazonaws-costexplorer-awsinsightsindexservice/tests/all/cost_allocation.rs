// SPDX-License-Identifier: CC0-1.0

//! Cost allocation from a tagged queue through both Cost Explorer operations.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::harness::{error_code, Emulator};
use serde_json::{json, Value};
use service_com_amazonaws_costexplorer_awsinsightsindexservice::{
    ops::types::{CostAllocationTagStatusEntry, ListCostAllocationTagsInput},
    state::allocation::Allocation,
};
use service_com_amazonaws_sqs_amazonsqs::EmulatedService as Queues;
use smithy_server_runtime::MultiServiceRouter;

const LIST: &str = "ListCostAllocationTags";
const UPDATE: &str = "UpdateCostAllocationTagsStatus";

async fn fixture() -> Emulator {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut queues = MultiServiceRouter::new();
    queues.set_request_authentication(false);
    queues.register_service(Queues::new(Arc::clone(&engine)));
    let explorer = Emulator::over_engine(engine);
    assert_eq!(
        explorer.ok(LIST, &json!({})).await["CostAllocationTags"],
        json!([])
    );
    for (name, value) in [("alpha", "red"), ("beta", "blue")] {
        let body =
            json!({"QueueName":name, "tags":{"Team":value, "team":"alpha", "Owner":"platform"}});
        let request = http::Request::builder()
            .method("POST").uri("/")
            .header("host","sqs.us-east-1.amazonaws.com")
            .header("content-type","application/x-amz-json-1.0")
            .header("x-amz-target","AmazonSQS.CreateQueue")
            .header("authorization","AWS4-HMAC-SHA256 Credential=TEST/20260101/us-east-1/sqs/aws4_request, SignedHeaders=host;x-amz-target, Signature=0")
            .body(bytes::Bytes::from(body.to_string())).unwrap();
        let response = queues.dispatch(request).await;
        assert_eq!(response.status(), 200, "{response:?}");
    }
    explorer
}

fn batch(keys: &[(&str, &str)]) -> Value {
    let rows: Vec<_> = keys
        .iter()
        .map(|(key, status)| json!({"TagKey":key,"Status":status}))
        .collect();
    json!({"CostAllocationTagsStatus": rows})
}

#[tokio::test]
async fn activates_a_discovered_key_for_all_values_and_keeps_case_distinct() {
    let service = fixture().await;
    let initial = service
        .ok(LIST, &json!({"Type":"UserDefined","Status":"Inactive"}))
        .await;
    assert_eq!(initial["CostAllocationTags"].as_array().unwrap().len(), 3);
    let change = batch(&[("Team", "Active")]);
    assert_eq!(service.ok(UPDATE, &change).await["Errors"], json!([]));
    let visible = json!({"TagKeys":["team","Team"],"Status":"Active"});
    let first = service.ok(LIST, &visible).await;
    let tags = first["CostAllocationTags"].as_array().unwrap();
    assert_eq!(tags.len(), 1);
    assert_eq!(tags[0]["TagKey"], "Team");
    assert_eq!(tags[0]["Status"], "Active");
    assert_eq!(tags[0]["Type"], "UserDefined");
    assert!(tags[0]["LastUpdatedDate"].is_string());
    assert!(tags[0]["LastUsedDate"].is_null());
    service.ok(UPDATE, &change).await;
    assert_eq!(service.ok(LIST, &visible).await, first);
    service.ok(UPDATE, &batch(&[("Team", "Inactive")])).await;
    assert_eq!(
        service.ok(LIST, &visible).await["CostAllocationTags"],
        json!([])
    );
    assert_eq!(
        service.ok(LIST, &json!({"TagKeys":["Team"]})).await["CostAllocationTags"][0]["Status"],
        "Inactive"
    );
}

#[tokio::test]
async fn unknown_and_duplicate_keys_never_manufacture_inventory() {
    let service = fixture().await;
    let before = service.ok(LIST, &json!({})).await;
    for (op, body) in [
        (UPDATE, batch(&[("absent", "Active")])),
        (UPDATE, batch(&[("Owner", "Active"), ("Owner", "Inactive")])),
        (UPDATE, batch(&[("Team", "Active"), ("Owner", "invalid")])),
        (LIST, json!({"TagKeys":["Owner","Owner"]})),
    ] {
        let (status, error) = service.call(op, &body).await;
        assert_eq!(status, 400, "{error}");
        assert_eq!(error_code(&error), "ValidationException");
        assert_eq!(service.ok(LIST, &json!({})).await, before);
    }
    let partial = service
        .ok(UPDATE, &batch(&[("Team", "Active"), ("absent", "Active")]))
        .await;
    assert_eq!(
        partial["Errors"],
        json!([{"TagKey":"absent","Code":"404","Message":"tag key missing"}])
    );
    let active = service.ok(LIST, &json!({"Status":"Active"})).await;
    assert_eq!(active["CostAllocationTags"].as_array().unwrap().len(), 1);
    assert_eq!(active["CostAllocationTags"][0]["TagKey"], "Team");
    assert_eq!(
        service.ok(LIST, &json!({"TagKeys":["absent"]})).await["CostAllocationTags"],
        json!([])
    );
}

#[tokio::test]
async fn filtering_precedes_pagination_and_cursors_do_not_duplicate_keys() {
    let service = fixture().await;
    service.ok(UPDATE, &batch(&[("Team", "Active")])).await;
    let mut filter = json!({"MaxResults":1,"Status":"Inactive"});
    let first = service.ok(LIST, &filter).await;
    assert_eq!(first["CostAllocationTags"][0]["TagKey"], "Owner");
    assert!(first["NextToken"].is_string());
    filter["NextToken"] = first["NextToken"].clone();
    let last = service.ok(LIST, &filter).await;
    assert_eq!(last["CostAllocationTags"][0]["TagKey"], "team");
    assert!(last["NextToken"].is_null());
    let (status, error) = service
        .call(LIST, &json!({"NextToken":"not-a-cursor"}))
        .await;
    assert_eq!(status, 400);
    assert_eq!(error_code(&error), "InvalidNextTokenException");
}

fn entry(key: &str, status: &str) -> CostAllocationTagStatusEntry {
    CostAllocationTagStatusEntry {
        tag_key: key.into(),
        status: status.into(),
    }
}

#[test]
fn quota_is_atomic_and_uses_the_net_change_excluding_application() {
    let mut allocation = Allocation::default();
    let keys: Vec<_> = (0..501).map(|i| format!("key-{i:03}")).collect();
    let mut inventory: BTreeSet<_> = keys.iter().cloned().collect();
    inventory.insert("awsApplication".into());
    inventory.insert("aws:createdBy".into());
    for block in keys[..500].chunks(20) {
        allocation
            .update(
                &inventory,
                block.iter().map(|k| entry(k, "Active")).collect(),
            )
            .unwrap();
    }
    let status = |registry: &Allocation, key: &str| {
        let list = registry
            .list(
                inventory.clone(),
                ListCostAllocationTagsInput {
                    tag_keys: Some(vec![key.into()]),
                    ..Default::default()
                },
                None,
            )
            .unwrap();
        list.cost_allocation_tags.unwrap().remove(0)
    };
    assert_eq!(status(&allocation, "awsApplication").status, "Active");
    assert_eq!(status(&allocation, "aws:createdBy").r#type, "AWSGenerated");
    assert!(allocation
        .update(
            &inventory,
            vec![
                entry("awsApplication", "Inactive"),
                entry("key-500", "Active")
            ]
        )
        .is_err());
    assert_eq!(status(&allocation, "awsApplication").status, "Active");
    assert_eq!(status(&allocation, "key-500").status, "Inactive");
    allocation
        .update(
            &inventory,
            vec![entry("key-500", "Active"), entry("key-001", "Inactive")],
        )
        .unwrap();
    assert_eq!(status(&allocation, "key-500").status, "Active");
    assert_eq!(status(&allocation, "key-001").status, "Inactive");
    allocation
        .update(&inventory, vec![entry("awsApplication", "Inactive")])
        .unwrap();
    assert_eq!(status(&allocation, "awsApplication").status, "Inactive");
}
