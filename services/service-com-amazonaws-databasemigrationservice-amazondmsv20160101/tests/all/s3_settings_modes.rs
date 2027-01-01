// SPDX-License-Identifier: CC0-1.0

//! Round-trip both documented spellings of S3 encryption in DMS endpoint operations.
use crate::migration_task_slice::{error_code, text, Emulator};
use serde_json::json;

#[tokio::test]
async fn s3_endpoint_encryption_uses_documented_modes_only() {
    let emulator = Emulator::new();
    let modes = ["sse-kms", "SSE_KMS", "sse-s3", "SSE_S3"];
    for (i, mode) in modes.iter().enumerate() {
        let create = json!({
            "EndpointIdentifier":format!("archive-{i}"),
            "EndpointType":"target", "EngineName":"s3",
            "S3Settings":{"EncryptionMode":mode, "BucketName":"local-archive"}
        });
        let created = emulator.ok(mode, "CreateEndpoint", &create).await;
        let arn = text(&created, "/Endpoint/EndpointArn");
        assert_eq!(text(&created, "/Endpoint/S3Settings/EncryptionMode"), *mode);
        let change =
            json!({"EndpointArn":arn, "S3Settings":{"EncryptionMode":mode,"BucketFolder":"new"}});
        let modified = emulator.ok(mode, "ModifyEndpoint", &change).await;
        assert_eq!(
            text(&modified, "/Endpoint/S3Settings/EncryptionMode"),
            *mode
        );
        for bad in ["SSE_KSM", "sse_kms", "SSE-KMS", " SSE_KMS", ""] {
            let update = json!({"EndpointArn":arn,"S3Settings":{"EncryptionMode":bad}});
            let (code, err) = emulator.call("ModifyEndpoint", &update).await;
            assert_eq!(code, 400, "{bad:?} {err}");
            assert!(error_code(&err).contains("InvalidParameterValueException"));
        }
        let query = json!({"Filters":[{"Name":"endpoint-arn","Values":[arn]}]});
        let read = emulator.ok(mode, "DescribeEndpoints", &query).await;
        assert_eq!(text(&read, "/Endpoints/0/S3Settings/EncryptionMode"), *mode);
        assert_eq!(text(&read, "/Endpoints/0/S3Settings/BucketFolder"), "new");
    }
}

#[tokio::test]
async fn invalid_settings_still_fail_without_creating_an_endpoint() {
    let emulator = Emulator::new();
    for settings in [
        json!({"EncryptionMode":"kms"}),
        json!({"EncryptionMode":"SSE_KMS","DatePartitionSequence":"YYYY"}),
        json!({"EncryptionMode":"SSE_KMS","DatePartitionDelimiter":"BAD"}),
    ] {
        let request = json!({"EndpointIdentifier":"bad-settings","EndpointType":"target",
                             "EngineName":"s3","S3Settings":settings});
        let (code, err) = emulator.call("CreateEndpoint", &request).await;
        assert_eq!(code, 400, "{err}");
        assert!(error_code(&err).contains("InvalidParameterValueException"));
    }
    let request = json!({"EndpointIdentifier":"bad-settings","EndpointType":"target",
                         "EngineName":"s3","S3Settings":{"EncryptionMode":"SSE_KMS"}});
    emulator
        .ok("not persisted", "CreateEndpoint", &request)
        .await;
}
