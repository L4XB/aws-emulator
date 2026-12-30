// SPDX-License-Identifier: CC0-1.0

//! Local-account Backup Audit Manager job reports. Snapshot rows at the start
//! of an on-demand run, then deliver through the mounted S3 service. Never
//! retain a service-state lock across an SDK call.

mod compliance;

use super::{ComAmazonawsBackupCryocontrollerusermanagerState as State, ReportJobRecord};
use serde_json::{json, Value};
use std::time::{Duration, SystemTime};

const BACKUP: &[&str] = &[
    "accountId",
    "region",
    "backupJobId",
    "jobStatus",
    "resourceType",
    "resourceArn",
    "recoveryPointArn",
    "backupVaultName",
    "backupVaultArn",
    "isEncrypted",
    "creationDate",
];
const RESTORE: &[&str] = &[
    "accountId",
    "region",
    "restoreJobId",
    "jobStatus",
    "sourceResourceArn",
    "recoveryPointArn",
    "backupVaultArn",
    "creationDate",
];

fn timestamp(time: SystemTime) -> String {
    chrono::DateTime::<chrono::Utc>::from(time).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn included(vault: &str, when: SystemTime, end: SystemTime, region: &str) -> bool {
    let mut parts = vault.split(':');
    parts.nth(3) == Some(region)
        && parts.next() == Some(::engine::emulator_account_id())
        && end
            .duration_since(when)
            .is_ok_and(|age| age < Duration::from_secs(86_400))
}

fn csv_cell(value: &Value) -> String {
    let text = match value {
        Value::Null => return String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    if text.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

fn encode_rows(format: &str, columns: &[&str], rows: &[Value]) -> Option<(&'static str, Vec<u8>)> {
    match format {
        "CSV" => {
            let mut out = columns.join(",");
            out.push_str("\r\n");
            for row in rows {
                let cells: Vec<_> = columns.iter().map(|name| csv_cell(&row[*name])).collect();
                out.push_str(&cells.join(","));
                out.push_str("\r\n");
            }
            Some(("text/csv", out.into_bytes()))
        }
        "JSON" => Some((
            "application/json",
            serde_json::to_vec(&json!({"reportItems":rows})).ok()?,
        )),
        _ => None,
    }
}

struct Upload {
    key: String,
    media: &'static str,
    bytes: Vec<u8>,
}

enum Prepared {
    Jobs(Vec<Upload>),
    Compliance(Box<compliance::Snapshot>),
}

pub(super) fn supports_delivery(template: &str) -> bool {
    matches!(
        template,
        "BACKUP_JOB_REPORT"
            | "RESTORE_JOB_REPORT"
            | "CONTROL_COMPLIANCE_REPORT"
            | "RESOURCE_COMPLIANCE_REPORT"
    )
}

async fn render(
    prepared: Option<Prepared>,
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> Option<Vec<Upload>> {
    match prepared? {
        Prepared::Jobs(objects) => Some(objects),
        Prepared::Compliance(snapshot) => snapshot.render(callback, region).await,
    }
}

fn compile(store: &State, job: &ReportJobRecord, region: &str) -> Option<Prepared> {
    let setting = &store
        .report_plans
        .get(&job.report_plan_name)?
        .report_setting;
    let account = ::engine::emulator_account_id();
    // An organization-wide report cannot be inferred from this engine.
    if setting.accounts.iter().flatten().any(|v| v != account)
        || setting.regions.iter().flatten().any(|v| v != region)
        || setting
            .organization_units
            .as_ref()
            .is_some_and(|v| !v.is_empty())
    {
        return None;
    }
    if matches!(
        job.report_template.as_str(),
        "CONTROL_COMPLIANCE_REPORT" | "RESOURCE_COMPLIANCE_REPORT"
    ) {
        let snapshot =
            compliance::Snapshot::take(store, job, region, setting.framework_arns.as_deref()?)?;
        return Some(Prepared::Compliance(Box::new(snapshot)));
    }
    let end = job.creation_time;
    let (columns, rows): (_, Vec<Value>) = match job.report_template.as_str() {
        "BACKUP_JOB_REPORT" => (BACKUP, store.backup_jobs.values()
            .filter(|b| included(&b.backup_vault_arn, b.creation_date, end, region))
            .map(|b| json!({
                "accountId":account, "region":region, "backupJobId":b.job_id,
                "jobStatus":b.state, "resourceType":b.resource_type, "resourceArn":b.resource_arn,
                "recoveryPointArn":b.recovery_point_arn, "backupVaultName":b.backup_vault_name,
                "backupVaultArn":b.backup_vault_arn, "isEncrypted":b.is_encrypted,
                "creationDate":timestamp(b.creation_date)
            })).collect()),
        "RESTORE_JOB_REPORT" => (RESTORE, store.restore_jobs.values()
            .filter(|r| included(&r.backup_vault_arn, r.creation_date, end, region))
            .map(|r| json!({
                "accountId":account, "region":region, "restoreJobId":r.restore_job_id,
                "jobStatus":r.status, "recoveryPointArn":r.recovery_point_arn,
                "sourceResourceArn":r.source_resource_arn, "backupVaultArn":r.backup_vault_arn,
                "creationDate":timestamp(r.creation_date)
            })).collect()),
        _ => return None,
    };
    uploads(job, columns, &rows).map(Prepared::Jobs)
}

fn uploads(job: &ReportJobRecord, columns: &[&str], rows: &[Value]) -> Option<Vec<Upload>> {
    job.destination_keys()
        .into_iter()
        .zip(&job.formats)
        .map(|(key, format)| {
            let (media, bytes) = encode_rows(format, columns, rows)?;
            Some(Upload { key, media, bytes })
        })
        .collect()
}

async fn deliver(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    bucket: &str,
    objects: Vec<Upload>,
) -> bool {
    let client = ::service_common::s3_client::s3_client(callback, region);
    if objects.is_empty() {
        return false;
    }
    for object in objects {
        if client
            .put_object()
            .bucket(bucket)
            .key(object.key)
            .expected_bucket_owner(::engine::emulator_account_id())
            .content_type(object.media)
            .body(object.bytes.into())
            .send()
            .await
            .is_err()
        {
            return false;
        }
    }
    true
}

pub(crate) fn schedule(
    store: &mut State,
    state: &::engine::ServiceState<State>,
    callback: &smithy_server_runtime::EmbeddedEmulator,
    id: &str,
) {
    store.settle_frameworks(store.report_jobs[id].creation_time);
    let job = &store.report_jobs[id];
    if !job.awaiting_delivery {
        return;
    }
    let region = job
        .report_plan_arn
        .split(':')
        .nth(3)
        .unwrap_or_default()
        .to_owned();
    let bucket = job.s3_bucket_name.clone();
    let due = job.completes_at;
    let id = id.to_owned();
    let arn = job.report_plan_arn.clone();
    let objects = compile(store, job, &region);
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        finish(store, &id, &arn, false, SystemTime::now());
        return;
    };
    let callback = callback.clone();
    let state = ::engine::ServiceState::clone(state);
    runtime.spawn(async move {
        let objects = render(objects, &callback, &region).await;
        ::tokio::time::sleep(due.duration_since(SystemTime::now()).unwrap_or_default()).await;
        let success = match objects {
            Some(data) => deliver(&callback, &region, &bucket, data).await,
            None => false,
        };
        finish(&mut state.lock(), &id, &arn, success, SystemTime::now());
    });
}

fn finish(store: &mut State, id: &str, arn: &str, success: bool, now: SystemTime) {
    let Some(job) = store.report_jobs.get_mut(id) else {
        return;
    };
    if !job.awaiting_delivery || job.report_plan_arn != arn {
        return;
    }
    job.awaiting_delivery = false;
    if success {
        job.completes_at = now;
        store.settle_report_jobs(now);
    } else {
        job.status = "FAILED".to_owned();
        job.completion_time = Some(now);
    }
}

// The service currently supplies a fixed daily UTC schedule. A manual run
// never consumes the scheduled slot. Claim it before releasing the store,
// so overlapping wakes cannot publish the same report twice.
fn slot(plan: &super::ReportPlanRecord, now: SystemTime) -> Option<SystemTime> {
    let timing = &plan.report_timing;
    if timing.report_frequency_hours != Some(24)
        || !supports_delivery(&plan.report_setting.report_template)
    {
        return None;
    }
    let hour = u64::try_from(timing.report_start_hour?)
        .ok()
        .filter(|h| *h < 24)?;
    let seconds = now.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs();
    let offset = hour * 3600;
    let cutoff = SystemTime::UNIX_EPOCH
        + Duration::from_secs(seconds.checked_sub(offset)? / 86_400 * 86_400 + offset);
    (cutoff >= plan.settles_at
        && cutoff > plan.creation_time
        && plan.last_scheduled.is_none_or(|previous| previous < cutoff))
    .then_some(cutoff)
}

/// Run the latest due daily job reports on this engine's clock. This is also
/// the clock seam for deterministic local tests. No report contents, target,
/// template or identifiers can be supplied by a caller.
pub async fn advance_report_clock(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    state: &::engine::ServiceState<State>,
    now: SystemTime,
) -> Vec<String> {
    let names = state
        .lock()
        .report_plans
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    let mut ids = Vec::new();
    for name in names {
        let work = {
            let mut store = state.lock();
            let Some(plan) = store.report_plans.get_mut(&name) else {
                continue;
            };
            let Some(cutoff) = slot(plan, now) else {
                continue;
            };
            plan.last_scheduled = Some(cutoff);
            let Some(id) = store.start_report_job(&name, None, cutoff) else {
                continue;
            };
            store.settle_frameworks(cutoff);
            let job = &store.report_jobs[&id];
            let arn = job.report_plan_arn.clone();
            let region = arn.split(':').nth(3).unwrap_or_default().to_owned();
            let bucket = job.s3_bucket_name.clone();
            let objects = compile(&store, job, &region);
            (id, arn, region, bucket, objects)
        };
        let (id, arn, region, bucket, objects) = work;
        let success = match render(objects, callback, &region).await {
            Some(data) => deliver(callback, &region, &bucket, data).await,
            None => false,
        };
        finish(&mut state.lock(), &id, &arn, success, now);
        ids.push(id);
    }
    ids
}

/// Use one native timer per store. The last deletion cancels its pending wake.
pub(crate) fn start_report_clock(
    store: &mut State,
    state: &::engine::ServiceState<State>,
    callback: &smithy_server_runtime::EmbeddedEmulator,
) {
    if store
        .report_timer
        .as_ref()
        .is_some_and(|handle| !handle.is_finished())
    {
        return;
    }
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        return;
    };
    let state = ::engine::ServiceState::clone(state);
    let callback = callback.clone();
    store.report_timer = Some(
        runtime
            .spawn(async move {
                loop {
                    let now = SystemTime::now();
                    let Ok(elapsed) = now.duration_since(SystemTime::UNIX_EPOCH) else {
                        return;
                    };
                    let next = Duration::from_secs((elapsed.as_secs() / 86_400 + 1) * 86_400);
                    ::tokio::time::sleep(next.saturating_sub(elapsed)).await;
                    advance_report_clock(&callback, &state, SystemTime::now()).await;
                }
            })
            .abort_handle(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_period_is_local_and_half_open() {
        let vault = ::engine::emulator_arn("backup", "us-east-1", "backup-vault:test");
        let end = SystemTime::now();
        assert!(included(&vault, end, end, "us-east-1"));
        assert!(!included(&vault, end, end, "us-west-2"));
        assert!(!included(
            &vault,
            end - Duration::from_secs(86_400),
            end,
            "us-east-1"
        ));
        assert!(!included(
            &vault,
            end + Duration::from_secs(1),
            end,
            "us-east-1"
        ));
    }

    #[test]
    fn rows_remain_distinct_and_csv_escapes_delimiters() {
        let rows = [json!({"a":"a,\"b\"\nc","b":true}), json!({"b":false})];
        let (_, bytes) = encode_rows("CSV", &["a", "b"], &rows).unwrap();
        assert_eq!(bytes, b"a,b\r\n\"a,\"\"b\"\"\nc\",true\r\n,false\r\n");
        let (_, bytes) = encode_rows("JSON", &["a", "b"], &rows).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap()["reportItems"],
            json!(rows)
        );
    }
}
