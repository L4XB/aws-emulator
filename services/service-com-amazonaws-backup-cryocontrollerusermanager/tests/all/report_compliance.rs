// SPDX-License-Identifier: CC0-1.0

//! Verify that two reporting templates use native Backup state and live
//! DynamoDB tags, and that later inventory changes affect the next report.

use crate::restore_job::{dynamodb, source_table};
use crate::vault_and_backup_job::{
    call, create_vault, create_vault_in, settled_backup_job, start_job, string_at, vault_arn,
    POLL_DEADLINE, POLL_WAIT, REGION,
};
use serde_json::{json, Value};
use service_com_amazonaws_backup_cryocontrollerusermanager as backup;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

async fn write(router: &MultiServiceRouter, method: &str, path: &str, data: Value) -> Value {
    let (status, response) = call(router, method, path, Some(&data.to_string())).await;
    assert_eq!(status, 200, "{method} {path}: {response:?}");
    response
}

async fn table(router: &MultiServiceRouter, name: &str, class: &str) -> String {
    let arn = source_table(router, name, false).await;
    let end = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let (_, read) = dynamodb(router, "DescribeTable", json!({"TableName":name})).await;
        if read["Table"]["TableStatus"] == "ACTIVE" {
            break;
        }
        assert!(std::time::Instant::now() < end, "{read:?}");
        tokio::time::sleep(POLL_WAIT).await;
    }
    let (code, data) = dynamodb(
        router,
        "TagResource",
        json!({"ResourceArn":arn,"Tags":[{"Key":"Class","Value":class}]}),
    )
    .await;
    assert_eq!(code, 200, "tag failed: {data:?}");
    arn
}

async fn bucket(router: &MultiServiceRouter, callback: &EmbeddedEmulator) {
    let mut request=http::Request::builder()
        .method("PUT")
        .uri("https://s3.us-west-2.amazonaws.com/compliance-results")
        .header("host","s3.us-west-2.amazonaws.com")
        .header("content-type","application/xml")
        .body(b"<CreateBucketConfiguration><LocationConstraint>us-west-2</LocationConstraint></CreateBucketConfiguration>".to_vec()).unwrap();
    service_common::in_process_sigv4::sign_callback_request(&mut request, "s3", REGION, callback)
        .await
        .unwrap();
    let response = router.dispatch(request.map(bytes::Bytes::from)).await;
    assert_eq!(response.status(), 200, "{:?}", response.body());
}

async fn collect(
    router: &MultiServiceRouter,
    callback: &EmbeddedEmulator,
    ids: &[String],
) -> (Value, Value) {
    let client = service_common::s3_client::s3_client(callback, REGION);
    let mut controls = Value::Null;
    let mut resources = Value::Null;
    let mut files = std::collections::BTreeSet::new();
    for id in ids {
        let (_, response) = call(router, "GET", &format!("/audit/report-jobs/{id}"), None).await;
        let job = &response["ReportJob"];
        assert_eq!(job["Status"], "COMPLETED", "{job:?}");
        for key in job["ReportDestination"]["S3Keys"].as_array().unwrap() {
            let key = key.as_str().unwrap();
            assert!(files.insert(key.to_owned()));
            let object = client
                .get_object()
                .bucket("compliance-results")
                .key(key)
                .send()
                .await
                .unwrap();
            let body = object.body.collect().await.unwrap().into_bytes();
            if key.ends_with(".csv") {
                let text = std::str::from_utf8(&body).unwrap();
                assert!(text.starts_with("accountId,region,frameworkName,"));
                assert!(text.contains("NON_COMPLIANT"));
            } else {
                let report: Value = serde_json::from_slice(&body).unwrap();
                if key.starts_with("controls/") {
                    controls = report["reportItems"].clone();
                } else {
                    assert!(key.starts_with("resources/"));
                    resources = report["reportItems"].clone();
                }
            }
        }
    }
    assert_eq!(files.len(), 4);
    (controls, resources)
}

fn counts(items: &Value, name: &str) -> (u64, u64) {
    let mut rows = items
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["controlName"] == name);
    let row = rows.next().unwrap();
    assert!(rows.next().is_none());
    let passed = row["numResourcesCompliant"].as_u64().unwrap();
    let failed = row["numResourcesNonCompliant"].as_u64().unwrap();
    assert_eq!(
        row["controlComplianceStatus"],
        if failed > 0 {
            "NON_COMPLIANT"
        } else {
            "COMPLIANT"
        }
    );
    (passed, failed)
}

#[tokio::test]
async fn compliance_follows_the_framework_and_current_inventory() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let state = backup::state::service_state(&*engine).unwrap();
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(backup::EmulatedService::new(engine.clone()));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
            engine.clone(),
        ),
    );
    router.register_service(
        service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(engine.clone()),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    let callback = EmbeddedEmulator::from_router(router.clone());
    bucket(&router, &callback).await;
    let role = crate::plan_and_selection_refusals::given_backup_job_role(
        &router,
        "/",
        "CopyAudit",
        "dynamodb:CreateBackup",
    )
    .await;
    let source = table(&router, "source", "daily").await;
    let other = table(&router, "other", "daily").await;
    let ignored = table(&router, "excluded", "weekly").await;
    assert_eq!(create_vault(&router, "Local", "{}").await.0, 200);
    assert_eq!(
        create_vault_in(&router, "us-east-1", "Remote", "{}")
            .await
            .0,
        200
    );
    let plan = write(
        &router,
        "PUT",
        "/backup/plans",
        json!({
            "BackupPlanTags":{"Class":"daily"},
            "BackupPlan":{"BackupPlanName":"Schedule","Rules":[{
               "RuleName":"CopyRule","ScheduleExpression":"cron(0 6,18 * * ? *)",
               "TargetBackupVaultName":"Local","Lifecycle":{"DeleteAfterDays":60},
               "CopyActions":[{"DestinationBackupVaultArn":vault_arn("us-east-1","Remote")}]
            }]}
        }),
    )
    .await;
    let path = format!(
        "/backup/plans/{}/selections",
        string_at(&plan, "BackupPlanId")
    );
    write(
        &router,
        "PUT",
        &path,
        json!({"BackupSelection":{"SelectionName":"Chosen",
        "IamRoleArn":role,"Resources":[source]}}),
    )
    .await;
    let (code, job) = start_job(
        &router,
        &json!({"ResourceArn":source,"BackupVaultName":"Local",
        "IamRoleArn":role,"Lifecycle":{"DeleteAfterDays":59}})
        .to_string(),
    )
    .await;
    assert_eq!(code, 200, "{job:?}");
    let settled = settled_backup_job(&router, "audit", &string_at(&job, "BackupJobId")).await;
    assert_eq!(settled["State"], "COMPLETED", "{settled:?}");
    let tag = json!({"Tags":{"Class":"daily"}});
    let protected = "BACKUP_RESOURCES_PROTECTED_BY_BACKUP_PLAN";
    let cross = "BACKUP_RESOURCES_PROTECTED_BY_CROSS_REGION";
    let period = "BACKUP_PLAN_MIN_FREQUENCY_AND_MIN_RETENTION_CHECK";
    let retention = "BACKUP_RECOVERY_POINT_MINIMUM_RETENTION_CHECK";
    let encryption = "BACKUP_RECOVERY_POINT_ENCRYPTED";
    let framework=write(&router,"POST","/audit/frameworks",json!({"FrameworkName":"Review","FrameworkControls":[
        {"ControlName":protected,"ControlScope":tag},
        {"ControlName":cross,"ControlScope":tag,"ControlInputParameters":[
          {"ParameterName":"crossRegionList","ParameterValue":"us-east-1"}]},
        {"ControlName":period,"ControlScope":tag,"ControlInputParameters":[
          {"ParameterName":"requiredFrequencyUnit","ParameterValue":"hours"},
          {"ParameterName":"requiredFrequencyValue","ParameterValue":"12"},
          {"ParameterName":"requiredRetentionDays","ParameterValue":"60"}]},
        {"ControlName":retention,"ControlInputParameters":[{"ParameterName":"requiredRetentionDays","ParameterValue":"60"}]},
        {"ControlName":encryption}]})).await;
    for (name, template) in [
        ("controls", "CONTROL_COMPLIANCE_REPORT"),
        ("resources", "RESOURCE_COMPLIANCE_REPORT"),
    ] {
        write(&router,"POST","/audit/report-plans",json!({
            "ReportPlanName":name,"ReportSetting":{"ReportTemplate":template,"FrameworkArns":[framework["FrameworkArn"]]},
            "ReportDeliveryChannel":{"Formats":["CSV","JSON"],"S3BucketName":"compliance-results","S3KeyPrefix":name}
        })).await;
    }
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
    let due = std::time::UNIX_EPOCH + std::time::Duration::from_secs((now / 86400 + 2) * 86400);
    let ids = backup::state::advance_report_clock(&callback, &state, due).await;
    let (controls, resources) = collect(&router, &callback, &ids).await;
    assert_eq!(controls.as_array().unwrap().len(), 5);
    assert_eq!(counts(&controls, protected), (1, 1));
    assert_eq!(counts(&controls, cross), (1, 1));
    assert_eq!(counts(&controls, period), (1, 0));
    assert_eq!(counts(&controls, retention), (0, 1));
    let encrypted = counts(&controls, encryption);
    // The control evaluates the recovery point. A job without an explicitly
    // named vault key can omit that key while its stored point is encrypted.
    let (status, points) = call(&router, "GET", "/backup-vaults/Local/recovery-points", None).await;
    assert_eq!(status, 200, "{points:?}");
    let point = &points["RecoveryPoints"][0];
    assert_eq!(point["RecoveryPointArn"], job["RecoveryPointArn"]);
    let expected = point["IsEncrypted"]
        .as_bool()
        .expect("point encryption missing");
    assert_eq!(encrypted, if expected { (1, 0) } else { (0, 1) });
    let rows = resources.as_array().unwrap();
    assert_eq!(rows.len(), 7);
    assert!(rows
        .iter()
        .all(|v| v["frameworkName"] == "Review" && v["resourceId"] != ignored));
    assert!(rows.iter().any(|v| v["resourceId"] == other
        && v["controlName"] == cross
        && v["resourceComplianceStatus"] == "NON_COMPLIANT"));
    assert!(rows
        .iter()
        .any(|v| v["resourceId"] == job["RecoveryPointArn"] && v["controlName"] == retention));
    write(
        &router,
        "PUT",
        &path,
        json!({"BackupSelection":{"SelectionName":"Added",
        "IamRoleArn":role,"Resources":[other]}}),
    )
    .await;
    let later = due + std::time::Duration::from_secs(86400);
    let second = backup::state::advance_report_clock(&callback, &state, later).await;
    let (controls, resources) = collect(&router, &callback, &second).await;
    assert_eq!(counts(&controls, protected), (2, 0));
    assert_eq!(counts(&controls, cross), (2, 0));
    assert_eq!(counts(&controls, retention), (0, 1));
    assert!(resources
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["resourceId"] == other
            && v["controlName"] == cross
            && v["resourceComplianceStatus"] == "COMPLIANT"));
}

#[tokio::test]
async fn compliance_with_no_usable_framework_never_advertises_a_file() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let state = backup::state::service_state(&*engine).unwrap();
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(backup::EmulatedService::new(engine.clone()));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    let callback = EmbeddedEmulator::from_router(router.clone());
    bucket(&router, &callback).await;
    let framework = write(
        &router,
        "POST",
        "/audit/frameworks",
        json!({
            "FrameworkName":"UnknownScope",
            "FrameworkControls":[{"ControlName":"BACKUP_LAST_RECOVERY_POINT_CREATED"}]
        }),
    )
    .await;
    let arn = string_at(&framework, "FrameworkArn");
    for (name, target) in [("Absent", format!("{arn}missing")), ("Unsupported", arn)] {
        write(&router,"POST","/audit/report-plans",json!({
            "ReportPlanName":name,
            "ReportSetting":{"ReportTemplate":"CONTROL_COMPLIANCE_REPORT","FrameworkArns":[target]},
            "ReportDeliveryChannel":{"Formats":["JSON"],"S3BucketName":"compliance-results"}
        })).await;
    }
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
    let due = std::time::UNIX_EPOCH + std::time::Duration::from_secs((now / 86400 + 2) * 86400);
    let ids = backup::state::advance_report_clock(&callback, &state, due).await;
    assert_eq!(ids.len(), 2);
    for id in ids {
        let (_, read) = call(&router, "GET", &format!("/audit/report-jobs/{id}"), None).await;
        assert_eq!(read["ReportJob"]["Status"], "FAILED");
        assert_eq!(read["ReportJob"]["ReportDestination"]["S3Keys"], json!([]));
    }
    let objects = service_common::s3_client::s3_client(&callback, REGION)
        .list_objects_v2()
        .bucket("compliance-results")
        .send()
        .await
        .unwrap();
    assert!(objects.contents().is_empty());
}
