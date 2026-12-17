// SPDX-License-Identifier: CC0-1.0

//! The Hive metastore via awsJson, including reads from a second service instance.
use crate::wire::{call, call_in_region, emulator, emulator_on, error_code, ok, ACCOUNT_ID};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

const CREATE: &str = "CreateUserDefinedFunction";
const GET: &str = "GetUserDefinedFunction";
const LIST: &str = "GetUserDefinedFunctions";
const UPDATE: &str = "UpdateUserDefinedFunction";
const DELETE: &str = "DeleteUserDefinedFunction";

async fn database(router: &MultiServiceRouter, db: &str) {
    ok(
        router,
        "CreateDatabase",
        &json!({"DatabaseInput":{"Name":db}}),
    )
    .await;
}

fn request(db: &str, name: &str) -> Value {
    json!({"DatabaseName":db,"FunctionInput":{
        "FunctionName":name, "ClassName":"example.Normalize",
        "OwnerName":"readers","OwnerType":"ROLE",
        "ResourceUris":[{"ResourceType":"JAR","Uri":"s3://artifacts/lib-v1.jar"},
            {"ResourceType":"FILE","Uri":"s3://artifacts/labels.csv"}]
    }})
}

fn key(db: &str, name: &str) -> Value {
    json!({"DatabaseName":db,"FunctionName":name})
}

async fn refused(router: &MultiServiceRouter, op: &str, body: &Value, code: &str) {
    let (status, response) = call(router, op, body).await;
    assert!((400..500).contains(&status), "{op}: {status} {response}");
    assert!(error_code(&response).ends_with(code), "{op}: {response}");
}

#[tokio::test]
async fn metadata_round_trips_between_clients_and_replacement_preserves_creation_time() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let writer = emulator_on(engine.clone());
    let reader = emulator_on(engine);
    database(&writer, "lab").await;
    let input = request("LAB", "Normalize");
    let id = key("lab", "normalize");
    ok(&writer, CREATE, &input).await;
    let read = ok(&reader, GET, &id).await;
    let row = &read["UserDefinedFunction"];
    assert_eq!(row["CatalogId"], ACCOUNT_ID);
    assert_eq!(row["DatabaseName"], "lab");
    assert_eq!(row["FunctionName"], "normalize");
    assert!(row["CreateTime"].is_number());
    for name in ["ClassName", "OwnerType", "OwnerName", "ResourceUris"] {
        assert_eq!(row[name], input["FunctionInput"][name]);
    }
    refused(
        &writer,
        CREATE,
        &request("lab", "normalize"),
        "AlreadyExistsException",
    )
    .await;
    let mut update = id.clone();
    update["FunctionInput"] = json!({"FunctionName":"normalize","ClassName":"example.Next",
        "ResourceUris":[{"ResourceType":"JAR","Uri":"s3://artifacts/lib-v2.jar"}]});
    ok(&writer, UPDATE, &update).await;
    let changed = ok(&reader, GET, &id).await;
    let result = &changed["UserDefinedFunction"];
    assert_eq!(result["CreateTime"], row["CreateTime"]);
    assert_eq!(result["ClassName"], "example.Next");
    assert!(result.get("OwnerType").is_none());
    assert_eq!(
        result["ResourceUris"],
        update["FunctionInput"]["ResourceUris"]
    );
    ok(&writer, DELETE, &id).await;
    for op in [GET, DELETE, UPDATE] {
        refused(
            &reader,
            op,
            if op == UPDATE { &update } else { &id },
            "EntityNotFoundException",
        )
        .await;
    }
}

#[tokio::test]
async fn functions_stay_in_their_database_region_and_catalog() {
    let router = emulator();
    let query = key("lab", "label");
    refused(
        &router,
        CREATE,
        &request("lab", "label"),
        "EntityNotFoundException",
    )
    .await;
    for db in ["lab", "other"] {
        database(&router, db).await;
        ok(&router, CREATE, &request(db, "label")).await;
    }
    let (status, result) = call_in_region(&router, "us-west-2", GET, &query).await;
    assert_eq!(status, 400, "{result}");
    assert!(error_code(&result).ends_with("EntityNotFoundException"));
    let mut foreign = query.clone();
    foreign["CatalogId"] = json!("111122223333");
    refused(&router, GET, &foreign, "AccessDeniedException").await;
    ok(
        &router,
        "UpdateDatabase",
        &json!({"Name":"lab","DatabaseInput":{"Name":"lab","Description":"new"}}),
    )
    .await;
    ok(&router, GET, &query).await;
    ok(&router, "DeleteDatabase", &json!({"Name":"lab"})).await;
    database(&router, "lab").await;
    refused(&router, GET, &query, "EntityNotFoundException").await;
    ok(&router, GET, &key("other", "label")).await;
}

#[tokio::test]
async fn pages_cross_database_boundaries_without_reusing_a_token_for_another_query() {
    let router = emulator();
    for db in ["z", "a"] {
        database(&router, db).await;
        for name in ["sum", "clean_b", "clean_a"] {
            let mut item = request(db, name);
            if name == "sum" {
                item["FunctionInput"]["FunctionType"] = json!("AGGREGATE_FUNCTION");
            }
            ok(&router, CREATE, &item).await;
        }
    }
    let mut query = json!({"Pattern":"clean_*","MaxResults":2});
    let first = ok(&router, LIST, &query).await;
    let rows = first["UserDefinedFunctions"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["DatabaseName"], "a");
    assert_eq!(rows[0]["FunctionName"], "clean_a");
    assert_eq!(rows[1]["FunctionName"], "clean_b");
    assert!(first["NextToken"].is_string());
    query["NextToken"] = first["NextToken"].clone();
    for (field, change) in [
        ("DatabaseName", "a"),
        ("Pattern", "*"),
        ("FunctionType", "REGULAR_FUNCTION"),
        ("NextToken", "invalid"),
    ] {
        let mut wrong = query.clone();
        wrong[field] = json!(change);
        refused(&router, LIST, &wrong, "InvalidInputException").await;
    }
    ok(&router, DELETE, &key("a", "clean_b")).await;
    let second = ok(&router, LIST, &query).await;
    let rows = second["UserDefinedFunctions"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["DatabaseName"], "z");
    assert!(second.get("NextToken").is_none());
    let filtered = ok(
        &router,
        LIST,
        &json!({"DatabaseName":"Z","Pattern":"*","FunctionType":"AGGREGATE_FUNCTION"}),
    )
    .await;
    assert_eq!(
        filtered["UserDefinedFunctions"].as_array().unwrap().len(),
        1
    );
    assert_eq!(filtered["UserDefinedFunctions"][0]["FunctionName"], "sum");
    let empty = ok(&router, LIST, &json!({"Pattern":"unmatched"})).await;
    assert_eq!(empty["UserDefinedFunctions"], json!([]));
}

#[tokio::test]
async fn invalid_definitions_never_modify_existing_metadata() {
    let router = emulator();
    database(&router, "lab").await;
    let id = key("lab", "f");
    ok(&router, CREATE, &request("lab", "f")).await;
    let before = ok(&router, GET, &id).await;
    for input in [
        json!({"FunctionName":"rename","ClassName":"example.Other"}),
        json!({"FunctionName":"f"}),
        json!({"ClassName":"example.Other","ResourceUris":[{"ResourceType":"FILE"}]}),
        json!({"ClassName":"example.Other","GovernanceMode":"LAKE_FORMATION"}),
        json!({"ClassName":"example.Other","FunctionType":"STORED_PROCEDURE"}),
    ] {
        let mut change = id.clone();
        change["FunctionInput"] = input;
        refused(&router, UPDATE, &change, "InvalidInputException").await;
        assert_eq!(ok(&router, GET, &id).await, before);
    }
    refused(
        &router,
        CREATE,
        &json!({"DatabaseName":"lab","FunctionInput":{"ClassName":"example.Other"}}),
        "InvalidInputException",
    )
    .await;
    refused(
        &router,
        LIST,
        &json!({"Pattern":"["}),
        "InvalidInputException",
    )
    .await;
    for limit in [0, 101] {
        let (status, body) = call(&router, LIST, &json!({"Pattern":"*","MaxResults":limit})).await;
        assert_eq!(status, 400, "{body}");
    }
}
