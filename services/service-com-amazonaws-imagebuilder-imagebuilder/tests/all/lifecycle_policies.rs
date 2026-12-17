// SPDX-License-Identifier: CC0-1.0

//! Verify lifecycle policy requests through the same HTTP router as Image Builder.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

const REGION: &str = "us-east-1";
const WEST: &str = "us-west-2";

/// One emulator with an empty store, mounted exactly as the router mounts it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(engine),
    );
    router
}

/// A request signed for `imagebuilder` in `region` — the signal the router routes on and the
/// handlers read the Region from.
fn request(
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("imagebuilder.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{region}/imagebuilder/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    builder.body(payload).expect("a well-formed test request")
}

/// Status and parsed body of one call; the error code is folded into the body as `__type`, so
/// the header and the body are read as one.
async fn call_in(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let response = router.dispatch(request(region, method, uri, body)).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// Percent-encode one path segment, as an AWS SDK encodes a NON-greedy `@httpLabel`: the `:`
/// and `/` of an ARN travel as `%3A` and `%2F`, so the whole ARN stays ONE segment.
fn encode_label(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

fn definition(name: &str) -> Value {
    json!({
        "name": name, "description": "Review lifecycle configuration",
        "clientToken": name, "resourceType": "AMI_IMAGE",
        "executionRole": "arn:aws:iam::000000000000:role/image-lifecycle",
        "resourceSelection": {"tagMap": {"Track": "production", "Series": "release"}},
        "tags": {"Team": "Build", "Purpose": "Retirement"},
        "policyDetails": [
            {"action":{"type":"DEPRECATE","includeResources":{"amis":true}},
             "filter":{"type":"AGE","value":90,"unit":"DAYS"},
             "exclusionRules":{"tagMap":{"Hold":"true"}}},
            {"action":{"type":"DISABLE","includeResources":{"amis":true}},
             "filter":{"type":"AGE","value":120,"unit":"DAYS"}},
            {"action":{"type":"DELETE","includeResources":{"amis":true,"snapshots":true}},
             "filter":{"type":"AGE","value":180,"unit":"DAYS","retainAtLeast":3}}
        ]
    })
}

async fn create(router: &MultiServiceRouter, region: &str, data: &Value) -> String {
    let (status, body) = call_in(router, region, "PUT", "/CreateLifecyclePolicy", Some(data)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["clientToken"], data["clientToken"]);
    body["lifecyclePolicyArn"]
        .as_str()
        .expect("policy ARN")
        .to_owned()
}

async fn read(router: &MultiServiceRouter, region: &str, arn: &str) -> (u16, Value) {
    call_in(
        router,
        region,
        "GET",
        &format!(
            "/GetLifecyclePolicy?lifecyclePolicyArn={}",
            encode_label(arn)
        ),
        None,
    )
    .await
}

async fn list(router: &MultiServiceRouter, data: Value) -> (u16, Value) {
    call_in(
        router,
        REGION,
        "POST",
        "/ListLifecyclePolicies",
        Some(&data),
    )
    .await
}

#[tokio::test]
async fn readback_history_and_deletion_are_region_scoped() {
    let router = emulator();
    let data = definition("Image_Series");
    let arn = create(&router, REGION, &data).await;
    assert_eq!(
        arn,
        "arn:aws:imagebuilder:us-east-1:000000000000:lifecycle-policy/image-series"
    );
    assert_eq!(read(&router, WEST, &arn).await.0, 400);
    let western = create(&router, WEST, &data).await;
    assert_ne!(arn, western);
    let (status, res) = read(&router, REGION, &arn).await;
    assert_eq!(status, 200, "{res}");
    let policy = &res["lifecyclePolicy"];
    for field in [
        "name",
        "resourceType",
        "executionRole",
        "resourceSelection",
        "description",
        "tags",
    ] {
        assert_eq!(policy[field], data[field], "{field}");
    }
    assert_eq!(policy["status"], "ENABLED");
    assert!(policy["dateCreated"].is_number());
    assert!(policy["dateLastRun"].is_null());
    let rules = &policy["policyDetails"];
    assert_eq!(rules.as_array().unwrap().len(), 3);
    assert_eq!(rules[0]["exclusionRules"]["tagMap"]["Hold"], "true");
    assert_eq!(rules[2]["action"]["includeResources"]["snapshots"], true);
    assert_eq!(rules[2]["filter"]["retainAtLeast"], 3);
    let history = json!({"resourceArn":arn});
    let (code, executions) = call_in(
        &router,
        REGION,
        "POST",
        "/ListLifecycleExecutions",
        Some(&history),
    )
    .await;
    assert_eq!(code, 200, "{executions}");
    assert_eq!(executions["lifecycleExecutions"], json!([]));
    let path = format!(
        "/DeleteLifecyclePolicy?lifecyclePolicyArn={}",
        encode_label(&arn)
    );
    assert_eq!(call_in(&router, WEST, "DELETE", &path, None).await.0, 400);
    let (code, removed) = call_in(&router, REGION, "DELETE", &path, None).await;
    assert_eq!(code, 200, "{removed}");
    assert_eq!(removed["lifecyclePolicyArn"], arn);
    assert_eq!(read(&router, REGION, &arn).await.0, 400);
    assert_eq!(read(&router, WEST, &western).await.0, 200);
    assert_eq!(
        call_in(
            &router,
            REGION,
            "POST",
            "/ListLifecycleExecutions",
            Some(&history)
        )
        .await
        .0,
        400
    );
}

#[tokio::test]
async fn dry_run_replay_and_normalized_collisions() {
    let router = emulator();
    let data = definition("Case_Fold");
    let mut dry = data.clone();
    dry["dryRun"] = json!(true);
    let (code, res) = call_in(&router, REGION, "PUT", "/CreateLifecyclePolicy", Some(&dry)).await;
    assert!(code >= 400 && code < 500, "{code} {res}");
    assert!(
        res.to_string().contains("DryRunOperationException"),
        "{res}"
    );
    let arn = create(&router, REGION, &data).await;
    for _ in 0..5 {
        assert_eq!(create(&router, REGION, &data).await, arn);
    }
    let mut changed = data.clone();
    changed["policyDetails"][0]["exclusionRules"]["tagMap"]["Hold"] = json!("false");
    let (code, res) = call_in(
        &router,
        REGION,
        "PUT",
        "/CreateLifecyclePolicy",
        Some(&changed),
    )
    .await;
    assert_eq!(code, 400, "{res}");
    assert!(
        res.to_string()
            .contains("IdempotentParameterMismatchException"),
        "{res}"
    );
    let (code, res) = call_in(
        &router,
        REGION,
        "PUT",
        "/CreateLifecyclePolicy",
        Some(&definition("case-fold")),
    )
    .await;
    assert!(
        (400..500).contains(&code) && res.to_string().contains("ResourceAlreadyExistsException"),
        "{code} {res}"
    );
    let (_, items) = list(&router, json!({})).await;
    assert_eq!(
        items["lifecyclePolicySummaryList"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn replacement_preserves_identity_and_ignores_stale_retries() {
    let router = emulator();
    let mut data = definition("Rollout");
    let arn = create(&router, REGION, &data).await;
    let initial = read(&router, REGION, &arn).await.1;
    let fields = data.as_object_mut().unwrap();
    fields.remove("tags");
    fields.remove("name");
    fields.remove("description");
    data["lifecyclePolicyArn"] = json!(arn);
    data["status"] = json!("DISABLED");
    data["resourceSelection"] = json!({"recipes":[{"name":"Release","semanticVersion":"1.0.0"}]});
    data["policyDetails"] =
        json!([{"action":{"type":"DELETE"},"filter":{"type":"COUNT","value":4}}]);
    let path = "/UpdateLifecyclePolicy";
    let (status, body) = call_in(&router, REGION, "PUT", path, Some(&data)).await;
    assert_eq!(status, 200, "{body}");
    let readback = read(&router, REGION, &arn).await.1;
    let after = &readback["lifecyclePolicy"];
    assert_eq!(after["status"], "DISABLED");
    assert_eq!(after["resourceSelection"], data["resourceSelection"]);
    assert_eq!(after["policyDetails"].as_array().unwrap().len(), 1);
    assert_eq!(after["policyDetails"][0]["filter"]["value"], 4);
    assert!(after["description"].is_null());
    assert!(after["dateUpdated"].is_number());
    for name in ["name", "tags", "dateCreated", "arn"] {
        assert_eq!(after[name], initial["lifecyclePolicy"][name]);
    }
    let mut next = data.clone();
    next.as_object_mut().unwrap().remove("status");
    assert_eq!(
        call_in(&router, REGION, "PUT", path, Some(&next)).await.0,
        400
    );
    next["clientToken"] = json!("change2");
    next["resourceType"] = json!("CONTAINER_IMAGE");
    assert_eq!(
        call_in(&router, REGION, "PUT", path, Some(&next)).await.0,
        400
    );
    next["resourceType"] = json!("AMI_IMAGE");
    assert_eq!(
        call_in(&router, REGION, "PUT", path, Some(&next)).await.0,
        200
    );
    assert_eq!(
        call_in(&router, REGION, "PUT", path, Some(&data)).await.0,
        200
    );
    assert_eq!(
        read(&router, REGION, &arn).await.1["lifecyclePolicy"]["status"],
        "ENABLED"
    );
}

#[tokio::test]
async fn reject_ambiguous_rules_before_writing() {
    let router = emulator();
    for change in 0..7 {
        let mut data = definition("Validation");
        match change {
            0 => data["policyDetails"][0]["action"]["type"] = json!("DELETE"),
            1 => data["resourceSelection"] = json!({}),
            2 => {
                data["resourceSelection"]["recipes"] =
                    json!([{"name":"Release","semanticVersion":"1.0.0"}])
            }
            3 => data["resourceType"] = json!("CONTAINER_IMAGE"),
            4 => data["policyDetails"][0]["filter"] = json!({"type":"COUNT","value":5}),
            5 => data["policyDetails"][1]["action"]["includeResources"]["snapshots"] = json!(true),
            _ => data["policyDetails"][2]["filter"] = json!({"type":"AGE","value":5}),
        }
        let (status, res) = call_in(
            &router,
            REGION,
            "PUT",
            "/CreateLifecyclePolicy",
            Some(&data),
        )
        .await;
        assert_eq!(status, 400, "{change} {res}");
    }
    assert_eq!(
        list(&router, json!({})).await.1["lifecyclePolicySummaryList"],
        json!([])
    );
    create(&router, REGION, &definition("Validation")).await;
}

#[tokio::test]
async fn list_filters_and_scoped_pagination() {
    let router = emulator();
    for name in ["Beta", "Alpha", "Gamma"] {
        let mut v = definition(name);
        if name == "Gamma" {
            v["status"] = json!("DISABLED");
        }
        create(&router, REGION, &v).await;
    }
    let mut query = json!({"maxResults":1,"filters":[{"name":"status","values":["ENABLED"]},
        {"name":"resourceType","values":["AMI_IMAGE"]}]});
    let (code, p) = list(&router, query.clone()).await;
    assert_eq!(code, 200, "{p}");
    assert_eq!(p["lifecyclePolicySummaryList"][0]["name"], "Alpha");
    assert!(p["nextToken"].is_string());
    query["nextToken"] = p["nextToken"].clone();
    let (_, q) = list(&router, query.clone()).await;
    assert_eq!(q["lifecyclePolicySummaryList"][0]["name"], "Beta");
    assert!(q["nextToken"].is_null());
    assert_eq!(
        call_in(
            &router,
            WEST,
            "POST",
            "/ListLifecyclePolicies",
            Some(&query)
        )
        .await
        .0,
        400
    );
    query["filters"][0]["values"] = json!(["DISABLED"]);
    assert_eq!(list(&router, query).await.0, 400);
    assert_eq!(
        list(
            &router,
            json!({"filters":[{"name":"Status","values":["ENABLED"]}]})
        )
        .await
        .0,
        400
    );
    let (_, one) = list(
        &router,
        json!({"filters":[{"name":"name","values":["Gamma"]}]}),
    )
    .await;
    assert_eq!(one["lifecyclePolicySummaryList"][0]["status"], "DISABLED");
}
