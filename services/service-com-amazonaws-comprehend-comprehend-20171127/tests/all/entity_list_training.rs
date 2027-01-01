// SPDX-License-Identifier: CC0-1.0

//! Real in-process S3 and Comprehend calls for entity-list training.

use crate::comprehend_client::{create_bucket_payload, error_code, Comprehend};
use serde_json::{json, Value};
use std::time::Duration;

const BUCKET: &str = "versioned-entity-test";
const CREATE: &str = "CreateEntityRecognizer";
const DESCRIBE: &str = "DescribeEntityRecognizer";

fn request(version: &str) -> Value {
    json!({
        "RecognizerName": "assets",
        "VersionName": version,
        "DataAccessRoleArn": "arn:aws:iam::000000000000:role/annotated-data",
        "LanguageCode": "en",
        "Tags": [{"Key": "project","Value": "archive"}],
        "InputDataConfig": {
            "EntityTypes": [{"Type":"PART"}, {"Type":"ROOM"}],
            "Documents": {"S3Uri":format!("s3://{BUCKET}/text/")},
            "EntityList": {"S3Uri":format!("s3://{BUCKET}/dictionary.csv")}
        }
    })
}

async fn object(c: &Comprehend, key: &str, body: &str) {
    assert_eq!(
        c.s3("PUT", &format!("/{BUCKET}/{key}"), body.as_bytes())
            .await
            .0,
        200
    );
}

async fn fixture() -> Comprehend {
    let c = Comprehend::with_object_storage();
    assert_eq!(
        c.s3(
            "PUT",
            &format!("/{BUCKET}"),
            create_bucket_payload().as_bytes()
        )
        .await
        .0,
        200
    );
    let list = (0..25)
        .map(|i| format!("PART,\"P.{i}\"\r\nROOM,R{i}\r\n"))
        .collect::<String>();
    object(
        &c,
        "dictionary.csv",
        &format!("Type,Text\r\n{list}ROOM,R1\r\nOTHER,noise\r\n"),
    )
    .await;
    for (name, range) in [("first", 0..12), ("second", 12..25)] {
        let docs = range
            .map(|i| format!("Received P.{i} at R{i}. noise R{i}suffix Pz{i}\n"))
            .collect::<String>();
        object(&c, &format!("text/{name}"), &docs).await;
    }
    c
}

fn target(result: &Value) -> Value {
    json!({"EntityRecognizerArn": result["EntityRecognizerArn"]})
}

#[tokio::test]
async fn metadata_depends_on_both_objects_and_the_submitted_snapshot() {
    let c = fixture().await;
    let good = c.ok(CREATE, &request("first")).await;
    let submitted = c.ok(DESCRIBE, &target(&good)).await;
    assert_eq!(
        submitted["EntityRecognizerProperties"]["Status"],
        "SUBMITTED"
    );
    assert!(submitted["EntityRecognizerProperties"]
        .get("RecognizerMetadata")
        .is_none());
    object(
        &c,
        "text/second",
        &(12..25)
            .map(|i| format!("P.{i} R{i}suffix\n"))
            .collect::<String>(),
    )
    .await;
    let bad = c.ok(CREATE, &request("second")).await;
    let mut missing = request("missing");
    missing["InputDataConfig"]["EntityList"]["S3Uri"] = json!(format!("s3://{BUCKET}/absent"));
    let absent = c.ok(CREATE, &missing).await;
    tokio::time::sleep(Duration::from_millis(6150)).await;
    let reported = c.ok(DESCRIBE, &target(&good)).await;
    let p = &reported["EntityRecognizerProperties"];
    assert_eq!(p["Status"], "TRAINED", "{p}");
    assert_eq!(p["RecognizerMetadata"]["NumberOfTrainedDocuments"], 25);
    for kind in p["RecognizerMetadata"]["EntityTypes"].as_array().unwrap() {
        assert_eq!(kind["NumberOfTrainMentions"], 25);
    }
    assert!(p["RecognizerMetadata"].get("EvaluationMetrics").is_none());
    for model in [bad, absent] {
        let report = c.ok(DESCRIBE, &target(&model)).await;
        let item = &report["EntityRecognizerProperties"];
        assert_eq!(item["Status"], "IN_ERROR");
        assert!(item.get("RecognizerMetadata").is_none());
        assert!(item["Message"].is_string());
    }
}

#[tokio::test]
async fn versions_are_independent_and_retries_are_idempotent() {
    let c = fixture().await;
    let mut first = request("alpha");
    first["ClientRequestToken"] = json!("first-request");
    let made = c.ok(CREATE, &first).await;
    assert_eq!(made, c.ok(CREATE, &first).await);
    assert_eq!(
        error_code(&c.call(CREATE, &request("alpha")).await.1),
        "ResourceInUseException"
    );
    first["VersionName"] = json!("beta");
    assert_eq!(
        error_code(&c.call(CREATE, &first).await.1),
        "InvalidRequestException"
    );
    let second = c.ok(CREATE, &request("beta")).await;
    assert_ne!(made, second);
    let page = c
        .ok("ListEntityRecognizers", &json!({"MaxResults":1}))
        .await;
    let next = c
        .ok(
            "ListEntityRecognizers",
            &json!({"NextToken":page["NextToken"]}),
        )
        .await;
    let list = "EntityRecognizerPropertiesList";
    assert_eq!(page[list][0]["VersionName"], "alpha");
    assert_eq!(next[list][0]["VersionName"], "beta");
    assert!(next.get("NextToken").is_none());
    let summary = c.ok("ListEntityRecognizerSummaries", &json!({})).await;
    let latest = &summary["EntityRecognizerSummariesList"][0];
    assert_eq!(latest["NumberOfVersions"], 2);
    assert_eq!(latest["LatestVersionName"], "beta");
    let tags = c
        .ok(
            "ListTagsForResource",
            &json!({"ResourceArn":made["EntityRecognizerArn"]}),
        )
        .await;
    assert_eq!(tags["Tags"][0]["Key"], "project");
    let filter = json!({"Filter":{"RecognizerName":"unknown"}});
    assert_eq!(
        c.ok("ListEntityRecognizers", &filter).await[list],
        json!([])
    );
}

#[tokio::test]
async fn stop_and_delete_do_not_change_a_sibling() {
    let c = fixture().await;
    let first = target(&c.ok(CREATE, &request("current")).await);
    let second = target(&c.ok(CREATE, &request("next")).await);
    let delete = "DeleteEntityRecognizer";
    assert_eq!(c.call(delete, &first).await.0, 400);
    c.ok("StopTrainingEntityRecognizer", &first).await;
    let props = "EntityRecognizerProperties";
    assert_eq!(
        c.ok(DESCRIBE, &first).await[props]["Status"],
        "STOP_REQUESTED"
    );
    tokio::time::sleep(Duration::from_millis(3100)).await;
    assert_eq!(c.ok(DESCRIBE, &first).await[props]["Status"], "STOPPED");
    c.ok(delete, &first).await;
    assert_eq!(c.ok(DESCRIBE, &first).await[props]["Status"], "DELETING");
    tokio::time::sleep(Duration::from_millis(3100)).await;
    assert_eq!(
        error_code(&c.call(DESCRIBE, &first).await.1),
        "ResourceNotFoundException"
    );
    assert_eq!(c.ok(DESCRIBE, &second).await[props]["Status"], "TRAINED");
}

#[tokio::test]
async fn ambiguous_and_incomplete_inputs_never_allocate() {
    let c = fixture().await;
    let mut body = request("bad");
    body["InputDataConfig"]["EntityTypes"] = json!([{"Type":"ROOM"},{"Type":"ROOM"}]);
    assert_eq!(c.call(CREATE, &body).await.0, 400);
    for missing in ["EntityList", "Documents"] {
        let mut body = request("bad");
        body["InputDataConfig"]
            .as_object_mut()
            .unwrap()
            .remove(missing);
        assert_eq!(c.call(CREATE, &body).await.0, 400);
    }
    let list = c.ok("ListEntityRecognizers", &json!({})).await;
    assert_eq!(list["EntityRecognizerPropertiesList"], json!([]));
}

#[tokio::test]
async fn inference_needs_an_explicit_trained_endpoint_and_uses_character_offsets() {
    let c = fixture().await;
    let model = c.ok(CREATE, &request("live")).await;
    assert_eq!(
        c.ok("ListEndpoints", &json!({})).await["EndpointPropertiesList"],
        json!([])
    );
    tokio::time::sleep(Duration::from_millis(6150)).await;
    let target=c.ok("CreateEndpoint",&json!({"EndpointName":"archive","ModelArn":model["EntityRecognizerArn"],"DesiredInferenceUnits":1})).await;
    let input = json!({"EndpointArn":target["EndpointArn"],"Text":"É P.2 R11 R11x Px2 R100"});
    assert_ne!(c.call("DetectEntities", &input).await.0, 200);
    tokio::time::sleep(Duration::from_millis(3200)).await;
    let result = c.ok("DetectEntities", &input).await;
    assert_eq!(
        result["Entities"],
        json!([
            {"Text":"P.2","Type":"PART","BeginOffset":2,"EndOffset":5},
            {"Text":"R11","Type":"ROOM","BeginOffset":6,"EndOffset":9}
        ])
    );
    assert_eq!(
        error_code(&c.call("DeleteEntityRecognizer", &model).await.1),
        "ResourceInUseException"
    );
}
