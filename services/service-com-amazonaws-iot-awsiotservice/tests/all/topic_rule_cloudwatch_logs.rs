// SPDX-License-Identifier: CC0-1.0

//! Observe the actual Logs destination with a separate signed API request.
//! Control calls use the in-memory router. The device test uses the loopback MQTT endpoint.

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};
use std::sync::Arc;

const REGION: &str = "us-east-1";
const GROUP: &str = "/test/measurements";
const ROLE: &str = "SensorSink";

struct Fixture {
    router: MultiServiceRouter,
    local: EmbeddedEmulator,
}

impl Fixture {
    async fn new(omit: &str) -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(true);
        router.set_url_base(
            smithy_server_runtime::EndpointUrl::parse("https://127.0.0.1:41733").unwrap(),
        );
        router.register_service(
            service_com_amazonaws_iot_awsiotservice::EmulatedService::new(engine.clone()),
        );
        router.register_service(
            service_com_amazonaws_iotdataplane_iotmoonrakerservice::EmulatedService::new(
                engine.clone(),
            ),
        );
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(
                engine.clone(),
            ),
        );
        router.register_service(
            service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(engine.clone()),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
        );
        let local = EmbeddedEmulator::from_router(router.clone());
        let fx = Self { router, local };
        let resource =
            ::emulator_server::emulator_arn("logs", REGION, &format!("log-group:{GROUP}:*"));
        let actions: Vec<_> = [
            "logs:CreateLogStream",
            "logs:DescribeLogStreams",
            "logs:PutLogEvents",
        ]
        .into_iter()
        .filter(|a| *a != omit)
        .collect();
        let trust = json!({"Version":"2012-10-17","Statement":[{"Effect":"Allow",
                             "Principal":{"Service":"iot.amazonaws.com"},"Action":"sts:AssumeRole"}]});
        let policy = json!({"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":actions,"Resource":resource},
              {"Effect":"Allow","Action":"dynamodb:PutItem","Resource": ::emulator_server::emulator_arn("dynamodb", REGION, "table/measurements")} ]});
        fx.iam(
            "CreateRole",
            &[("AssumeRolePolicyDocument", trust.to_string())],
        )
        .await;
        fx.iam(
            "PutRolePolicy",
            &[
                ("PolicyName", "LogDelivery".to_string()),
                ("PolicyDocument", policy.to_string()),
            ],
        )
        .await;
        fx.logs("CreateLogGroup", json!({"logGroupName": GROUP}))
            .await;
        fx
    }

    async fn send(&self, service: &str, path: &str, target: &str, payload: Vec<u8>) -> Vec<u8> {
        let host = format!("{service}.{REGION}.amazonaws.com");
        let mime = match service {
            "iam" => "application/x-www-form-urlencoded",
            "logs" => "application/x-amz-json-1.1",
            "iotdata" => "application/octet-stream",
            "dynamodb" => "application/x-amz-json-1.0",
            _ => "application/json",
        };
        let mut builder = http::Request::builder()
            .method(if path.starts_with("/endpoint?") {
                "GET"
            } else {
                "POST"
            })
            .uri(format!("https://{host}{path}"))
            .header("host", &host)
            .header("content-type", mime);
        if !target.is_empty() {
            builder = builder.header("x-amz-target", target);
        }
        let mut request = builder.body(payload).unwrap();
        ::service_common::in_process_sigv4::sign_callback_request(
            &mut request,
            service,
            REGION,
            &self.local,
        )
        .await
        .expect("sign internal request");
        let response = self.router.dispatch(request.map(bytes::Bytes::from)).await;
        assert!(
            response.status().is_success(),
            "{service} {path} {target} {}",
            response.status()
        );
        response.into_body().to_vec()
    }

    async fn iam(&self, action: &str, fields: &[(&str, String)]) {
        let mut form = form_urlencoded::Serializer::new(String::new());
        form.append_pair("Action", action)
            .append_pair("RoleName", ROLE)
            .append_pair("Version", "2010-05-08");
        for (k, v) in fields {
            form.append_pair(k, v);
        }
        let body = form.finish().into_bytes();
        self.send("iam", "/", "", body).await;
    }

    async fn ddb(&self, op: &str, input: Value) -> Value {
        let bytes = self
            .send(
                "dynamodb",
                "/",
                &format!("DynamoDB_20120810.{op}"),
                input.to_string().into_bytes(),
            )
            .await;
        serde_json::from_slice(&bytes).unwrap()
    }

    async fn logs(&self, op: &str, input: Value) -> Value {
        let bytes = self
            .send(
                "logs",
                "/",
                &format!("Logs_20140328.{op}"),
                input.to_string().into_bytes(),
            )
            .await;
        if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        }
    }

    async fn rule(&self, name: &str, payload: Value) {
        self.send(
            "iot",
            &format!("/rules/{name}"),
            "",
            payload.to_string().into_bytes(),
        )
        .await;
    }

    async fn publish(&self, payload: Value) {
        self.send(
            "iotdata",
            "/topics/sensor?qos=1",
            "",
            payload.to_string().into_bytes(),
        )
        .await;
    }

    async fn messages(&self) -> Vec<Value> {
        let mut args = json!({"logGroupName": GROUP, "limit": 1});
        let mut seen = std::collections::HashSet::new();
        let mut messages = Vec::new();
        for _ in 0..16 {
            let result = self.logs("FilterLogEvents", args.clone()).await;
            for event in result["events"].as_array().unwrap() {
                let message = event["message"].as_str().unwrap();
                messages.push(serde_json::from_str(message).unwrap());
            }
            let Some(token) = result["nextToken"].as_str() else {
                return messages;
            };
            assert!(seen.insert(token.to_string()), "repeated page");
            args["nextToken"] = json!(token);
        }
        panic!("incomplete log scan");
    }
}

fn action(group: &str) -> Value {
    json!({"cloudwatchLogs":{"roleArn":role_arn(), "logGroupName":group}})
}

fn role_arn() -> String {
    format!("arn:aws:iam::{}:role/{ROLE}", engine::emulator_account_id())
}

#[tokio::test]
async fn writes_only_filtered_selections_and_distinguishes_null() {
    let fixture = Fixture::new("").await;
    fixture
        .rule(
            "Readings",
            json!({
                "sql":"SELECT reading FROM 'sensor' WHERE isUndefined(reading) = false",
                "awsIotSqlVersion":"2016-03-23", "actions":[action(GROUP)]
            }),
        )
        .await;
    fixture.publish(json!({"extra":42})).await;
    assert!(fixture.messages().await.is_empty());
    fixture.publish(json!({"reading":null,"extra":42})).await;
    fixture.publish(json!({"reading":"ready","extra":43})).await;
    let observed = fixture.messages().await;
    assert_eq!(observed.len(), 2);
    assert!(observed.contains(&json!({"reading":null})));
    assert!(observed.contains(&json!({"reading":"ready"})));
}

#[tokio::test]
async fn a_failed_write_creates_one_scoped_error_report() {
    let fixture = Fixture::new("").await;
    fixture
        .rule(
            "Measurements",
            json!({
                "sql":"SELECT * FROM 'sensor'", "awsIotSqlVersion":"2016-03-23",
                "actions":[{"dynamoDBv2":{"roleArn":role_arn(),"putItem":{"tableName":"measurements"}}}],
                "errorAction":action(GROUP)
            }),
        )
        .await;
    fixture.publish(json!({"reading":4})).await;
    let observed = fixture.messages().await;
    assert_eq!(observed.len(), 1);
    let error = &observed[0];
    assert_eq!(error["ruleName"], "Measurements");
    assert_eq!(error["topic"], "sensor");
    assert_eq!(error["failures"][0]["failedResource"], "measurements");
    assert_eq!(error["failures"].as_array().unwrap().len(), 1);
    assert!(error["base64OriginalPayload"].is_string());
}

#[tokio::test]
async fn no_delivery_with_an_incomplete_role() {
    for omitted in [
        "logs:DescribeLogStreams",
        "logs:CreateLogStream",
        "logs:PutLogEvents",
    ] {
        let fixture = Fixture::new(omitted).await;
        fixture
            .rule(
                "Incomplete",
                json!({"sql":"SELECT * FROM 'sensor'","actions":[action(GROUP)]}),
            )
            .await;
        fixture.publish(json!({"reading":1})).await;
        assert!(fixture.messages().await.is_empty(), "{omitted}");
    }
}

#[tokio::test]
async fn batch_input_is_not_silently_recorded_as_one_log_message() {
    let fixture = Fixture::new("").await;
    let mut batch = action(GROUP);
    batch["cloudwatchLogs"]["batchMode"] = json!(true);
    fixture
        .rule(
            "Batched",
            json!({"sql":"SELECT * FROM 'sensor'", "actions":[batch]}),
        )
        .await;
    fixture.publish(json!({"reading":1})).await;
    assert!(fixture.messages().await.is_empty());
}

/// Direct ingestion must target a single named rule, even when another rule
/// selects exactly the same unprefixed topic. Use the actual MQTT endpoint.
#[tokio::test]
async fn basic_ingest_projects_rows_and_routes_only_the_failed_record_to_logs() {
    use super::data_endpoint_mqtt_transport::{Device, Transport};
    use ::base64::Engine as _;
    let fixture = Fixture::new("").await;
    let table = fixture.ddb("CreateTable", json!({
        "TableName":"measurements",
        "BillingMode":"PAY_PER_REQUEST",
        "AttributeDefinitions":[{"AttributeName":"device","AttributeType":"S"},{"AttributeName":"observed_at","AttributeType":"S"}],
        "KeySchema":[{"AttributeName":"device","KeyType":"HASH"},{"AttributeName":"observed_at","KeyType":"RANGE"}]
    })).await;
    assert_eq!(table["TableDescription"]["TableName"], "measurements");
    let mut ready = false;
    for _ in 0..40 {
        let t = fixture
            .ddb("DescribeTable", json!({"TableName":"measurements"}))
            .await;
        if t["Table"]["TableStatus"] == "ACTIVE" {
            ready = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(ready, "table did not become active");
    fixture.rule("OnlyThis", json!({
        "sql":"SELECT device, observed_at, reading FROM 'room/status' WHERE status = 'complete' AND isUndefined(device) = false AND isUndefined(observed_at) = false",
        "awsIotSqlVersion":"2016-03-23",
        "actions":[{"dynamoDBv2":{"roleArn":role_arn(), "putItem":{"tableName":"measurements"}}}],
        "errorAction":action(GROUP)
    })).await;
    fixture
        .rule(
            "Unrelated",
            json!({"sql":"SELECT * FROM 'room/status'","actions":[action(GROUP)]}),
        )
        .await;
    let response = fixture
        .send(
            "iot",
            "/endpoint?endpointType=iot%3AData-ATS",
            "",
            Vec::new(),
        )
        .await;
    let endpoint: Value = serde_json::from_slice(&response).unwrap();
    let address = endpoint["endpointAddress"].as_str().unwrap();
    let mut device = Device::connect(Transport::Clear, address, "room-measurements").await;
    let topic = "$aws/rules/OnlyThis/room/status";
    let good = json!({"status":"complete","device":"A","observed_at":"morning","reading":"ok","extra":false});
    for event in [
        json!({"status":"complete","device":"A","reading":"missing-time"}),
        json!({"status":"complete","observed_at":"evening","reading":"missing-device"}),
        json!({"status":"pending","device":"B","observed_at":"evening","reading":"later"}),
        good,
    ] {
        device
            .publish_at(topic, event.to_string().as_bytes(), 1, false)
            .await;
    }
    let scan = || {
        fixture.ddb(
            "Scan",
            json!({"TableName":"measurements","ConsistentRead":true}),
        )
    };
    let mut rows = scan().await;
    for _ in 0..40 {
        if rows["Count"] == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        rows = scan().await;
    }
    assert_eq!(
        rows["Items"],
        json!([{"device":{"S":"A"},"observed_at":{"S":"morning"},"reading":{"S":"ok"}}])
    );
    assert!(fixture.messages().await.is_empty());
    let bad = json!({"status":"complete","device":9,"observed_at":"afternoon","reading":"bad-key"})
        .to_string();
    device.publish_at(topic, bad.as_bytes(), 1, false).await;
    let mut observed = fixture.messages().await;
    for _ in 0..40 {
        if !observed.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        observed = fixture.messages().await;
    }
    assert_eq!(observed.len(), 1);
    let error = &observed[0];
    assert_eq!(error["ruleName"], "OnlyThis");
    assert_eq!(error["topic"], "room/status");
    assert_eq!(error["failures"][0]["failedResource"], "measurements");
    assert_eq!(
        error["base64OriginalPayload"],
        ::base64::engine::general_purpose::STANDARD.encode(bad.as_bytes())
    );
    assert_eq!(scan().await["Items"], rows["Items"]);
}
