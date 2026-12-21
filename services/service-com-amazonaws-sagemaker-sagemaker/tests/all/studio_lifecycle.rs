// SPDX-License-Identifier: CC0-1.0

//! Studio registration via the same router used by SDK clients.

use super::inference_deployment_lifecycle::{error_code, Emulator, ACCOUNT};
use serde_json::{json, Value};

const CREATE: &str = "CreateStudioLifecycleConfig";
const READ: &str = "DescribeStudioLifecycleConfig";
const LIST: &str = "ListStudioLifecycleConfigs";
const DELETE: &str = "DeleteStudioLifecycleConfig";

fn request(name: &str, app: &str) -> Value {
    json!({
        "StudioLifecycleConfigName": name,
        "StudioLifecycleConfigAppType": app,
        "StudioLifecycleConfigContent": "ZWNobyByZWFkeQo=",
        "Tags": [{"Key":"Purpose","Value":"study"}]
    })
}

#[tokio::test]
async fn immutable_per_region_with_tags_and_no_implicit_domain() {
    let em = Emulator::new();
    let body = request("daily-1", "JupyterLab");
    let name = json!({"StudioLifecycleConfigName":"daily-1"});
    let arn = format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:studio-lifecycle-config/daily-1");
    assert_eq!(em.ok(CREATE, &body).await["StudioLifecycleConfigArn"], arn);
    let mut revision = body.clone();
    revision["StudioLifecycleConfigContent"] = json!("dHdvCg==");
    let (status, error) = em.call(CREATE, &revision).await;
    assert_eq!(
        (status, error_code(&error)),
        (400, "ResourceInUse".to_owned())
    );
    let read = em.ok(READ, &name).await;
    for key in [
        "StudioLifecycleConfigName",
        "StudioLifecycleConfigAppType",
        "StudioLifecycleConfigContent",
    ] {
        assert_eq!(read[key], body[key]);
    }
    assert!(read["CreationTime"].is_number());
    assert_eq!(read["CreationTime"], read["LastModifiedTime"]);
    assert_eq!(
        em.ok("ListTags", &json!({"ResourceArn":arn})).await["Tags"],
        body["Tags"]
    );
    assert_eq!(em.ok("ListDomains", &json!({})).await["Domains"], json!([]));
    let west = "us-west-2";
    assert_eq!(em.call_in(west, CREATE, &revision).await.0, 200);
    assert_eq!(
        em.call_in(west, LIST, &json!({})).await.1["StudioLifecycleConfigs"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    em.ok(DELETE, &name).await;
    for op in [READ, DELETE] {
        let (status, error) = em.call(op, &name).await;
        assert_eq!(
            (status, error_code(&error)),
            (400, "ResourceNotFound".to_owned())
        );
    }
    assert_eq!(
        em.call_in(west, READ, &name).await.1["StudioLifecycleConfigContent"],
        revision["StudioLifecycleConfigContent"]
    );
}

#[tokio::test]
async fn filter_before_pagination_and_reject_stale_token() {
    let em = Emulator::new();
    for n in 0..12 {
        let app = ["JupyterLab", "CodeEditor", "KernelGateway", "JupyterServer"][n % 4];
        em.ok(CREATE, &request(&format!("lab-{n:02}"), app)).await;
    }
    let page = em.ok(LIST, &json!({})).await;
    assert_eq!(page["StudioLifecycleConfigs"].as_array().unwrap().len(), 10);
    assert_eq!(
        em.ok(LIST, &json!({"NextToken":page["NextToken"]})).await["StudioLifecycleConfigs"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let mut filters = json!({"AppTypeEquals":"JupyterLab","NameContains":"ab-0","SortBy":"Name","SortOrder":"Ascending","MaxResults":2});
    let first = em.ok(LIST, &filters).await;
    for (idx, expected) in ["lab-00", "lab-04"].iter().enumerate() {
        let row = &first["StudioLifecycleConfigs"][idx];
        assert_eq!(row["StudioLifecycleConfigName"], *expected);
        assert!(row.get("StudioLifecycleConfigContent").is_none());
        assert_eq!(row["StudioLifecycleConfigAppType"], "JupyterLab");
    }
    filters["NextToken"] = first["NextToken"].clone();
    let last = em.ok(LIST, &filters).await;
    assert_eq!(
        last["StudioLifecycleConfigs"][0]["StudioLifecycleConfigName"],
        "lab-08"
    );
    assert!(last.get("NextToken").is_none());
    em.ok(DELETE, &json!({"StudioLifecycleConfigName":"lab-04"}))
        .await;
    assert_eq!(em.call(LIST, &filters).await.0, 400);
    for bound in ["CreationTimeBefore", "ModifiedTimeBefore"] {
        assert_eq!(
            em.ok(LIST, &json!({(bound):1})).await["StudioLifecycleConfigs"],
            json!([])
        );
    }
}

#[tokio::test]
async fn reject_invalid_entries_without_allocating_a_name() {
    let em = Emulator::new();
    for (key, value) in [
        ("StudioLifecycleConfigContent", json!("invalid%")),
        ("StudioLifecycleConfigAppType", json!("Unknown")),
        (
            "Tags",
            json!([{"Key":"same","Value":"first"},{"Key":"same","Value":"second"}]),
        ),
    ] {
        let mut bad = request("registered", "CodeEditor");
        bad[key] = value;
        assert_eq!(em.call(CREATE, &bad).await.0, 400);
    }
    assert_eq!(
        em.ok(LIST, &json!({})).await["StudioLifecycleConfigs"],
        json!([])
    );
}

#[tokio::test]
async fn domain_user_settings_keep_the_selected_config_in_use() {
    let em = Emulator::new();
    let created = em.ok(CREATE, &request("attached", "JupyterLab")).await;
    let arn = &created["StudioLifecycleConfigArn"];
    em.ok(
        "CreateDomain",
        &json!({
            "DomainName":"test-lifecycle",
            "AuthMode":"IAM","VpcId":"vpc-0a1b2c3d","SubnetIds":["subnet-0a1b2c3d"],
            "DefaultUserSettings":{
                "ExecutionRole":format!("arn:aws:iam::{ACCOUNT}:role/lab"),
                "JupyterLabAppSettings":{"LifecycleConfigArns":[arn]}
            }
        }),
    )
    .await;
    let name = json!({"StudioLifecycleConfigName":"attached"});
    let (status, error) = em.call(DELETE, &name).await;
    assert_eq!(
        (status, error_code(&error)),
        (400, "ResourceInUse".to_owned())
    );
    assert_eq!(&em.ok(READ, &name).await["StudioLifecycleConfigArn"], arn);
}
