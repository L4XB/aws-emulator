// SPDX-License-Identifier: CC0-1.0

//! Restore tests for explicit local S3 assignments. A run starts at the
//! beginning of its permitted window. Only service-issued object versions in
//! a newly created test bucket can be retired by this clock.
//! https://docs.aws.amazon.com/aws-backup/latest/devguide/restore-testing.html

use super::{ComAmazonawsBackupCryocontrollerusermanagerState as State, RestoreJobRecord};
use crate::ops::{
    get_backup_plan::next_executions,
    start_restore_job::StartRestoreJob,
    types::{RestoreJobCreator, StartRestoreJobInput},
};
use smithy_server_runtime::EmbeddedEmulator;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone)]
pub(crate) struct Test {
    plan: String,
    pub(super) window: Duration,
    versions: BTreeMap<String, String>,
    pub(crate) deletion: Option<String>,
    pub(crate) reason: Option<String>,
}

impl RestoreJobRecord {
    pub(crate) fn creator(&self) -> Option<RestoreJobCreator> {
        self.test.as_ref().map(|test| RestoreJobCreator {
            restore_testing_plan_arn: Some(test.plan.clone()),
        })
    }

    pub(crate) fn validation_open(&self, now: SystemTime) -> bool {
        self.test.as_ref().is_none_or(|t| {
            t.deletion.is_none()
                && self.completion_date.is_some_and(|at| {
                    self.status == super::RESTORE_JOB_STATUS_COMPLETED
                        && at.checked_add(t.window).is_some_and(|end| now < end)
                })
                && !matches!(
                    self.validation_status.as_deref(),
                    Some("FAILED" | "SUCCESSFUL" | "TIMED_OUT")
                )
        })
    }
}

pub(super) fn active(store: &State) -> bool {
    !store.restore_testing_selections.is_empty()
        || store.restore_jobs.values().any(|j| {
            j.status != super::RESTORE_JOB_STATUS_FAILED
                && j.test.as_ref().is_some_and(|t| t.deletion.is_none())
        })
}

#[derive(Clone, Debug)]
pub(super) struct Event {
    pub(super) at: SystemTime,
    name: String,
    plan: String,
    updated: SystemTime,
    key: (String, String),
    changed: SystemTime,
    resource: String,
    role: String,
    region: String,
}

impl Event {
    fn valid(&self, s: &State) -> bool {
        s.restore_testing_plans
            .get(&self.name)
            .is_some_and(|p| p.arn == self.plan && p.last_update_time == self.updated)
            && s.restore_testing_selections
                .get(&self.key)
                .is_some_and(|a| {
                    a.last_update_time == self.changed
                        && a.iam_role_arn == self.role
                        && a.protected_resource_arns.contains(&self.resource)
                })
    }
}

pub(super) fn collect(
    s: &State,
    cursor: Option<SystemTime>,
    until: SystemTime,
) -> Result<Vec<Event>, &'static str> {
    let mut due = Vec::new();
    let mut seen = BTreeSet::new();
    for (key, sel) in &s.restore_testing_selections {
        if sel.protected_resource_type != "S3"
            || !sel.restore_metadata_overrides.is_empty()
            || super::states_a_condition(Some(&sel.protected_resource_conditions))
        {
            continue;
        }
        let Some(plan) = s.restore_testing_plans.get(&sel.plan_name) else {
            continue;
        };
        let scope = &plan.recovery_point_selection;
        if !matches!(
            scope.algorithm.as_deref(),
            Some("LATEST_WITHIN_WINDOW" | "RANDOM_WITHIN_WINDOW")
        ) || !scope
            .recovery_point_types
            .as_ref()
            .is_some_and(|v| v.iter().any(|k| k == "SNAPSHOT"))
            || scope.selection_window_days < 1
        {
            continue;
        }
        let Some(region) = plan.arn.split(':').nth(3) else {
            continue;
        };
        let mut after = plan.last_update_time.max(sel.last_update_time);
        if let Some(t) = cursor {
            after = after.max(t);
        }
        let Some(zone) =
            super::schedule::schedule_timezone(Some(&plan.schedule_expression_timezone))
        else {
            continue;
        };
        let Some(cron) = super::schedule::parse_schedule_expression(&plan.schedule_expression)
        else {
            continue;
        };
        let resources: Vec<_> = sel
            .protected_resource_arns
            .iter()
            .filter(|a| a.starts_with("arn:aws:s3:::") && !a.contains(['*', '?', '/']))
            .collect();
        if resources.is_empty() {
            continue;
        }
        while let Some(&at) = next_executions(&cron, zone, after, 1).first() {
            if at > until {
                break;
            }
            if at <= after {
                return Err("non-advancing restore schedule");
            }
            after = at;
            for &resource in &resources {
                if !seen.insert((at, &plan.arn, resource)) {
                    continue;
                }
                if due.len() >= super::MAX_RESTORE_JOBS {
                    return Err("too many restore test events");
                }
                due.push(Event {
                    at,
                    name: plan.name.clone(),
                    plan: plan.arn.clone(),
                    updated: plan.last_update_time,
                    key: key.clone(),
                    changed: sel.last_update_time,
                    resource: resource.clone(),
                    role: sel.iam_role_arn.clone(),
                    region: region.to_owned(),
                });
            }
        }
    }
    due.sort_by_key(|e| e.at);
    Ok(due)
}

fn prepare(s: &mut State, event: &Event) -> Option<StartRestoreJobInput> {
    if !event.valid(s) {
        return None;
    }
    let plan = s.restore_testing_plans.get_mut(&event.name)?;
    plan.last_execution_time = Some(event.at);
    let scope = &plan.recovery_point_selection;
    let include = scope.include_vaults.as_deref()?;
    let excluded = scope.exclude_vaults.as_deref().unwrap_or_default();
    let first = event.at.checked_sub(Duration::from_secs(
        scope.selection_window_days as u64 * 86400,
    ))?;
    let mut candidates: Vec<_> = s
        .recovery_points
        .values()
        .filter(|p| {
            p.resource_type.as_deref() == Some("S3")
                && p.resource_arn == event.resource
                && p.status == super::RECOVERY_POINT_STATUS_COMPLETED
                && p.captured_contents.s3.is_some()
                && p.creation_date >= first
                && p.completion_date.is_some_and(|t| t <= event.at)
                && p.backup_vault_arn.split(':').nth(3) == Some(event.region.as_str())
                && (include.iter().any(|n| n == "*") || include.contains(&p.backup_vault_arn))
                && !excluded.contains(&p.backup_vault_arn)
                && p.calculated_lifecycle()
                    .and_then(|l| l.1)
                    .is_none_or(|t| event.at < t)
        })
        .collect();
    candidates.sort_by_key(|p| (p.creation_date, &p.arn));
    let point =
        if scope.algorithm.as_deref() == Some("RANDOM_WITHIN_WINDOW") && candidates.len() > 1 {
            candidates[uuid::Uuid::new_v4().as_u64_pair().1 as usize % candidates.len()]
        } else {
            candidates.pop()?
        };
    let metadata = super::s3_snapshot::inferred(s, point);
    Some(StartRestoreJobInput {
        recovery_point_arn: point.arn.clone(),
        iam_role_arn: Some(event.role.clone()),
        resource_type: Some("S3".to_owned()),
        metadata,
        ..Default::default()
    })
}

pub(super) async fn run<Eng: Send + Sync + 'static>(
    state: &engine::ServiceState<State>,
    callback: &EmbeddedEmulator,
    event: Event,
) -> Result<(), &'static str> {
    let Some(input) = prepare(&mut state.lock(), &event) else {
        return Ok(());
    };
    let iam = service_common::iam_client::iam_client_through(callback, &event.region);
    let name = event.role.rsplit('/').next().unwrap_or_default();
    let found = iam
        .get_role()
        .role_name(name)
        .send()
        .await
        .is_ok_and(|r| r.role().is_some_and(|role| role.arn() == event.role));
    let usable = found
        && !service_common::iam_role::role_is_unassumable_through(
            callback,
            &event.region,
            &event.role,
            "backup.amazonaws.com",
        )
        .await;
    let (id, job, contents) = {
        let mut s = state.lock();
        if !event.valid(&s) {
            return Ok(());
        }
        let window = Duration::from_secs(
            s.restore_testing_selections[&event.key]
                .validation_window_hours
                .max(0) as u64
                * 3600,
        );
        let contents = s
            .recovery_points
            .get(&input.recovery_point_arn)
            .ok_or("restore source removed")?
            .captured_contents
            .clone();
        let id = StartRestoreJob::<Eng>::scheduled(&mut s, &input, &event.region, event.at)?;
        let job = s.restore_jobs.get_mut(&id).ok_or("missing restore job")?;
        job.test = Some(Test {
            plan: event.plan,
            window,
            versions: BTreeMap::new(),
            deletion: None,
            reason: None,
        });
        (id, job.clone(), contents)
    };
    let mut versions = BTreeMap::new();
    let outcome = if usable {
        super::s3_snapshot::restore_tracked(
            callback,
            &super::RestoreRequest {
                region: &event.region,
                resource_type: Some("S3"),
                source_resource_arn: &event.resource,
                source_tags: &BTreeMap::new(),
                copy_source_tags: false,
                metadata: &job.metadata,
                contents: &contents,
            },
            &mut versions,
        )
        .await
    } else {
        super::RestoreOutcome::Failed(
            "The selected restore role is unavailable or not trusted".to_owned(),
        )
    };
    let mut s = state.lock();
    let job = s.restore_jobs.get_mut(&id).ok_or("lost restore job")?;
    match outcome {
        super::RestoreOutcome::Created(arn) => {
            job.created_resource_arn = Some(arn);
            job.test
                .as_mut()
                .ok_or("missing test attribution")?
                .versions = versions;
        }
        super::RestoreOutcome::Failed(msg) => {
            job.status = super::RESTORE_JOB_STATUS_FAILED.to_owned();
            job.status_message = Some(msg);
            job.completion_date = Some(event.at);
        }
    }
    s.record_job_state_changes();
    Ok(())
}

pub(super) async fn advance(
    state: &engine::ServiceState<State>,
    callback: &EmbeddedEmulator,
    now: SystemTime,
) {
    let mut cleanup = Vec::new();
    {
        let mut s = state.lock();
        let ids: Vec<_> = s
            .restore_jobs
            .values()
            .filter(|j| j.test.is_some())
            .map(|j| j.restore_job_id.clone())
            .collect();
        for id in ids {
            s.settle_restore_at(&id, now);
            let Some(job) = s.restore_jobs.get_mut(&id) else {
                continue;
            };
            if job.status != super::RESTORE_JOB_STATUS_COMPLETED {
                continue;
            }
            let Some(test) = job.test.as_mut() else {
                continue;
            };
            if test.deletion.is_some() {
                continue;
            }
            if test.window != Duration::ZERO {
                let status = job
                    .validation_status
                    .get_or_insert_with(|| "VALIDATING".to_owned());
                if status == "VALIDATING" {
                    if job
                        .completion_date
                        .and_then(|t| t.checked_add(test.window))
                        .is_some_and(|end| now < end)
                    {
                        continue;
                    }
                    *status = "TIMED_OUT".to_owned();
                }
            }
            if let Some(bucket) = job
                .created_resource_arn
                .as_deref()
                .and_then(|a| a.strip_prefix("arn:aws:s3:::"))
            {
                let region = test.plan.split(':').nth(3).unwrap_or_default().to_owned();
                test.deletion = Some("DELETING".to_owned());
                cleanup.push((
                    id,
                    bucket.to_owned(),
                    region,
                    std::mem::take(&mut test.versions),
                ));
            }
        }
        s.record_job_state_changes();
    }
    for (id, bucket, region, versions) in cleanup {
        let ok = super::s3_snapshot::retire(callback, &region, &bucket, &versions).await;
        if let Some(test) = state
            .lock()
            .restore_jobs
            .get_mut(&id)
            .and_then(|j| j.test.as_mut())
        {
            test.deletion = Some(if ok { "SUCCESSFUL" } else { "FAILED" }.to_owned());
            if !ok {
                test.reason =
                    Some("Could not verify or remove the original test versions".to_owned())
            }
        }
    }
}
