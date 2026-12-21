// SPDX-License-Identifier: CC0-1.0

//! A clock tick takes no job input. Every job must be attributable to the
//! active plan version and resource assignment seen over the public API.

use crate::vault_and_backup_job::{call, create_vault, start_job, string_at, ACCOUNT, REGION};
use serde_json::{json, Value};
use service_com_amazonaws_backup_cryocontrollerusermanager::{state::plan_clock, EmulatedService};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

const SUNDAY: u64 = 1_956_182_400;
const DAY: u64 = 86_400;
const HOUR: u64 = 3600;

struct Guest {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Guest {
    async fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine.clone()));
        let callback = EmbeddedEmulator::from_router(router.clone());
        let guest = Self {
            engine,
            router,
            callback,
        };
        guest.tick(0).await;
        assert_eq!(create_vault(&guest.router, "protected", "{}").await.0, 200);
        guest
    }

    async fn tick(&self, n: u64) {
        plan_clock::advance(
            &self.engine,
            &self.callback,
            UNIX_EPOCH + Duration::from_secs(SUNDAY + n),
        )
        .await
        .unwrap();
    }

    async fn api(&self, method: &str, path: &str, body: Option<Value>) -> Value {
        let raw = body.map(|v| v.to_string());
        let (code, data) = call(&self.router, method, path, raw.as_deref()).await;
        assert!(
            (200..300).contains(&code),
            "{method} {path}: {code} {data:?}"
        );
        data
    }

    async fn plan(&self, rules: Value) -> String {
        let result = self.api("PUT", "/backup/plans", Some(body(rules))).await;
        string_at(&result, "BackupPlanId")
    }

    async fn assign(&self, plan: &str, resources: Value) -> String {
        let result=self.api("PUT",&format!("/backup/plans/{plan}/selections"),
             Some(json!({"BackupSelection":{"SelectionName":"daily","IamRoleArn":role(),"Resources":resources}}))).await;
        format!(
            "/backup/plans/{plan}/selections/{}",
            string_at(&result, "SelectionId")
        )
    }

    async fn jobs(&self) -> Vec<Value> {
        self.api("GET", "/backup-jobs", None).await["BackupJobs"]
            .as_array()
            .unwrap()
            .clone()
    }

    async fn points(&self) -> Vec<Value> {
        self.api("GET", "/backup-vaults/protected/recovery-points", None)
            .await["RecoveryPoints"]
            .as_array()
            .unwrap()
            .clone()
    }
}

fn role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole")
}

fn resource() -> String {
    engine::emulator_arn("dynamodb", REGION, "table/orders")
}

fn rule(name: &str, cron: &str, days: i64) -> Value {
    json!({"RuleName":name,"ScheduleExpression":cron,"TargetBackupVaultName":"protected",
           "StartWindowMinutes":60,"CompletionWindowMinutes":180,"Lifecycle":{"DeleteAfterDays":days}})
}

fn body(rules: Value) -> Value {
    json!({"BackupPlan":{"BackupPlanName":"workspace","Rules":rules}})
}

#[tokio::test]
async fn cron_and_absence_drive_creation_then_expiry_without_manual_backups() {
    let g = Guest::new().await;
    let id = g
        .plan(json!([
            rule("daily", "cron(0 2 * * ? *)", 14),
            rule("weekly", "cron(0 6 ? * SUN *)", 42)
        ]))
        .await;
    let sel = g.assign(&id, json!([resource()])).await;
    g.tick(2 * HOUR - 1).await;
    assert!(g.jobs().await.is_empty());
    g.tick(2 * HOUR).await;
    assert_eq!(g.jobs().await[0]["State"], "CREATED");
    g.tick(2 * HOUR + 1).await;
    g.tick(2 * HOUR + 1).await;
    let jobs = g.jobs().await;
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0]["State"], "COMPLETED");
    assert_eq!(jobs[0]["CreatedBy"]["BackupPlanId"], id);
    assert_eq!(jobs[0]["CreatedBy"]["BackupRuleName"], "daily");
    assert_eq!(g.points().await[0]["CreatedBy"], jobs[0]["CreatedBy"]);
    g.tick(6 * HOUR + 1).await;
    assert_eq!(g.points().await.len(), 2);
    g.api("DELETE", &sel, None).await;
    g.tick(14 * DAY + 2 * HOUR - 1).await;
    assert_eq!(g.points().await.len(), 2);
    g.tick(14 * DAY + 2 * HOUR).await;
    let points = g.points().await;
    assert_eq!(points.len(), 1);
    assert_eq!(points[0]["CreatedBy"]["BackupRuleName"], "weekly");
    // Job listing has a separate 30-day horizon. The two jobs leave it
    // four hours apart, independently of the 14- and 42-day point lifetimes.
    g.tick(30 * DAY + 2 * HOUR).await;
    let history = g.jobs().await;
    assert_eq!(history.len(), 2);
    g.tick(30 * DAY + 2 * HOUR + 1).await;
    let recent = g.jobs().await;
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0]["CreatedBy"]["BackupRuleName"], "weekly");
    g.tick(30 * DAY + 6 * HOUR + 1).await;
    assert!(g.jobs().await.is_empty());
    assert_eq!(g.points().await.len(), 1);
    g.tick(42 * DAY + 6 * HOUR).await;
    assert!(g.points().await.is_empty());
    for past in history {
        let path = format!("/backup-jobs/{}", string_at(&past, "BackupJobId"));
        let record = g.api("GET", &path, None).await;
        assert_eq!(record["State"], "COMPLETED");
        assert_eq!(record["CreatedBy"], past["CreatedBy"]);
    }
    assert!(plan_clock::advance(
        &g.engine,
        &g.callback,
        UNIX_EPOCH + Duration::from_secs(SUNDAY)
    )
    .await
    .is_err());
}

#[tokio::test]
async fn update_switches_versions_without_backfilling_or_losing_failed_jobs() {
    let g = Guest::new().await;
    g.api(
        "PUT",
        "/backup-vaults/protected/vault-lock",
        Some(json!({"MinRetentionDays":8,"MaxRetentionDays":20})),
    )
    .await;
    let id = g.plan(json!([rule("old", "cron(0 2 * * ? *)", 7)])).await;
    g.tick(3 * HOUR).await;
    g.assign(&id, json!([resource()])).await;
    g.tick(DAY + 2 * HOUR).await;
    g.tick(DAY + 2 * HOUR + 1).await;
    let old = g.jobs().await;
    assert_eq!(old.len(), 1);
    assert_eq!(old[0]["State"], "FAILED");
    assert_eq!(old[0]["MessageCategory"], "RETENTION_POLICY");
    assert!(g.points().await.is_empty());
    let path = format!("/backup/plans/{id}");
    let update = g
        .api(
            "POST",
            &path,
            Some(body(json!([rule("current", "cron(0 4 * * ? *)", 8)]))),
        )
        .await;
    g.tick(2 * DAY + 4 * HOUR + 1).await;
    let jobs = g.jobs().await;
    assert_eq!(jobs.len(), 3);
    assert_eq!(g.points().await.len(), 2);
    assert_eq!(
        jobs.iter()
            .filter(|j| j["CreatedBy"]["BackupPlanVersion"] == update["VersionId"])
            .count(),
        2
    );
    assert!(jobs.iter().any(|j| j["CreatedBy"] == old[0]["CreatedBy"]));
}

#[tokio::test]
async fn rolling_windows_choose_longer_retention_and_deduplicate_the_target() {
    let g = Guest::new().await;
    let id = g
        .plan(json!([
            rule("short", "cron(0 2 * * ? *)", 5),
            rule("long", "cron(30 2 * * ? *)", 9),
            rule("next", "cron(30 3 * * ? *)", 4)
        ]))
        .await;
    g.assign(&id, json!([resource(), resource()])).await;
    g.tick(2 * HOUR + 1).await;
    assert!(g.jobs().await.is_empty());
    g.tick(4 * HOUR).await;
    let points = g.points().await;
    assert_eq!(points.len(), 2);
    assert_eq!(points[0]["CreatedBy"]["BackupRuleName"], "long");
    assert_eq!(points[1]["CreatedBy"]["BackupRuleName"], "next");
}

#[tokio::test]
async fn an_unsupported_selector_never_expands_and_a_manual_job_has_no_plan() {
    let g = Guest::new().await;
    let id = g.plan(json!([rule("daily", "cron(0 2 * * ? *)", 1)])).await;
    g.assign(
        &id,
        json!([engine::emulator_arn("dynamodb", REGION, "table/*")]),
    )
    .await;
    let request = json!({"ResourceArn":resource(),"BackupVaultName":"protected","IamRoleArn":role(),"Lifecycle":{"DeleteAfterDays":1}});
    assert_eq!(start_job(&g.router, &request.to_string()).await.0, 200);
    g.tick(2 * DAY).await;
    let jobs = g.jobs().await;
    assert_eq!(jobs.len(), 1);
    assert!(jobs[0]["CreatedBy"].is_null());
    assert_eq!(g.points().await.len(), 1);
}
