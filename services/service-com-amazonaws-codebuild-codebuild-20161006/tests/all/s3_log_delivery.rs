// SPDX-License-Identifier: CC0-1.0

//! Verify S3 log delivery independently of artifacts and the CloudWatch channel.

use super::artifact_upload_authorization::{create_bucket, emulator, keys_held, s3};
use super::build_log_delivery::{
    codebuild, project_body, role_stating, settled_build, LOG_ACTIONS,
};
use serde_json::json;
use std::io::Read;

#[tokio::test]
async fn only_enabled_and_authorized_log_destinations_receive_the_build_output() {
    let router = emulator();
    let bucket = "codebuild-s3-output-check";
    create_bucket("log delivery", &router, bucket).await;
    for (name, location, status, allow, cloud) in [
        (
            "raw-log",
            format!("{bucket}/worker/logs"),
            "ENABLED",
            true,
            false,
        ),
        (
            "arn-log",
            format!("arn:aws:s3:::{bucket}/worker/logs/"),
            "ENABLED",
            true,
            true,
        ),
        (
            "off-log",
            format!("{bucket}/worker/logs"),
            "DISABLED",
            true,
            false,
        ),
        (
            "other-path",
            format!("{bucket}/unrelated"),
            "ENABLED",
            false,
            false,
        ),
        (
            "missing-bucket",
            "no-such-build-bucket/worker/logs".into(),
            "ENABLED",
            false,
            false,
        ),
    ] {
        let before = keys_held(name, &router, bucket).await;
        let role = role_stating(&router, &format!("role-{name}"), json!([
            {"Effect":"Allow", "Action": LOG_ACTIONS, "Resource":"*"},
            {"Effect":"Allow", "Action":"s3:PutObject",
             "Resource":[format!("arn:aws:s3:::{bucket}/worker/logs/*"), "arn:aws:s3:::no-such-build-bucket/*"]}
        ])).await;
        let config = json!({"logsConfig":{
            "cloudWatchLogs":{"status": if cloud {"ENABLED"} else {"DISABLED"}},
            "s3Logs":{"location": location, "status":status, "encryptionDisabled":false}
        }});
        let spec =
            format!("version: 0.2\nphases:\n  build:\n    commands:\n      - echo output-{name}\n");
        codebuild(
            &router,
            name,
            "CreateProject",
            &project_body(name, &role, &spec, config),
        )
        .await;
        let build = settled_build(&router, name, name).await;
        let logs = &build["logs"];
        assert_eq!(logs["streamName"].is_string(), cloud);
        let after = keys_held(name, &router, bucket).await;
        if !allow || status == "DISABLED" {
            assert_eq!(before, after, "{name}");
            assert!(logs["s3LogsArn"].is_null() && logs["s3DeepLink"].is_null());
            continue;
        }
        let created: Vec<_> = after.iter().filter(|key| !before.contains(key)).collect();
        assert_eq!(
            created.len(),
            1,
            "{name}: expected exactly one uploaded log"
        );
        let key = created[0];
        assert!(key.starts_with("worker/logs/") && !key.contains("//"));
        assert_eq!(logs["s3LogsArn"], format!("arn:aws:s3:::{bucket}/{key}"));
        assert!(logs["s3DeepLink"]
            .as_str()
            .is_some_and(|link| link.contains(bucket)));
        let object = s3(&router)
            .get_object()
            .bucket(bucket)
            .key(key)
            .send()
            .await
            .unwrap();
        assert!(object.server_side_encryption().is_some());
        let data = object.body.collect().await.unwrap().into_bytes();
        let mut contents = String::new();
        flate2::read::GzDecoder::new(&data[..])
            .read_to_string(&mut contents)
            .unwrap();
        assert_eq!(
            contents
                .lines()
                .filter(|line| *line == format!("output-{name}"))
                .count(),
            1
        );
        assert!(contents.contains("Phase complete: BUILD State: SUCCEEDED"));
    }
}
