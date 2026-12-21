// SPDX-License-Identifier: CC0-1.0

//! Local snapshot dispatch for explicit regional resource assignments. The daemon
//! and the deterministic clock use the same stored rules, job path and lifecycle.
//! https://docs.aws.amazon.com/aws-backup/latest/devguide/plan-options-and-configuration.html

use super::{
    BackupJob, BackupPlanRecord, BackupSelectionRecord,
    ComAmazonawsBackupCryocontrollerusermanagerState as State,
};
use crate::ops::get_backup_plan::next_executions;
use crate::ops::start_backup_job::StartBackupJob;
use crate::ops::types::{BackupRule, RecoveryPointCreator, StartBackupJobInput};
use smithy_server_runtime::{EmbeddedEmulator, OperationContext, ServiceIdentity};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

#[derive(Default, Debug)]
pub(crate) struct Clock {
    sweep: Arc<tokio::sync::Mutex<()>>,
    cursor: Option<SystemTime>,
    pub(super) controlled: bool,
    timer: Option<tokio::task::AbortHandle>,
    // The ARN is reserved even for a failed job. Preserve its provenance after
    // the point expires. The job store bounds the number of these entries.
    creators: BTreeMap<String, RecoveryPointCreator>,
    live: BTreeSet<String>,
}

impl Clock {
    pub(crate) fn now(&self) -> SystemTime {
        self.cursor
            .filter(|_| self.controlled)
            .unwrap_or_else(SystemTime::now)
    }

    pub(crate) fn controls(&self, arn: &str) -> bool {
        self.controlled && self.creators.contains_key(arn)
    }

    pub(crate) fn creator(&self, arn: &str) -> Option<RecoveryPointCreator> {
        self.creators.get(arn).cloned()
    }
}

pub(crate) struct Origin {
    pub(crate) due: SystemTime,
    selection: (String, String),
    creator: RecoveryPointCreator,
}

impl Origin {
    pub(crate) fn current(&self, store: &State) -> bool {
        store.backup_selections.contains_key(&self.selection)
            && store.live_backup_plan(&self.selection.0).is_some_and(|p| {
                Some(&p.current.version_id) == self.creator.backup_plan_version.as_ref()
            })
    }

    pub(crate) fn record(self, store: &mut State, job: &BackupJob) {
        if let Some(plan) = store.live_backup_plan_mut(&self.selection.0) {
            plan.last_execution_date = Some(self.due);
        }
        let arn = job.recovery_point_arn.clone();
        store.plan_clock.creators.insert(arn, self.creator);
        store.plan_clock.live.insert(job.job_id.clone());
    }
}

struct Pending {
    origin: Origin,
    region: String,
    request: StartBackupJobInput,
}

fn targets<'a>(selection: &'a BackupSelectionRecord, region: &str) -> Vec<&'a str> {
    let doc = &selection.selection;
    // Never approximate an unsupported selector by backing up its superset.
    if doc.list_of_tags.as_ref().is_some_and(|v| !v.is_empty())
        || doc.conditions.as_ref().is_some_and(|c| {
            [
                &c.string_equals,
                &c.string_like,
                &c.string_not_equals,
                &c.string_not_like,
            ]
            .iter()
            .any(|v| v.as_ref().is_some_and(|items| !items.is_empty()))
        })
    {
        return Vec::new();
    }
    let excluded = doc.not_resources.as_deref().unwrap_or_default();
    let resources = doc.resources.as_deref().unwrap_or_default();
    if resources
        .iter()
        .chain(excluded)
        .any(|s| s.contains(['*', '?']))
    {
        return Vec::new();
    }
    resources
        .iter()
        .filter(|arn| {
            // The S3 ARN itself carries neither Region nor owner. The S3
            // capture checks both against the mounted versioned source.
            if let Some(bucket) = arn.strip_prefix("arn:aws:s3:::") {
                return !bucket.is_empty()
                    && !bucket.contains(['/', ':'])
                    && !excluded.contains(arn);
            }
            let mut parts = arn.split(':');
            parts.nth(3) == Some(region)
                && parts.next() == Some(engine::emulator_account_id())
                && super::resource_type_of(arn).is_some()
                && !excluded.contains(arn)
        })
        .map(String::as_str)
        .collect()
}

fn scheduled(plan: &BackupPlanRecord, rule: &BackupRule) -> RecoveryPointCreator {
    RecoveryPointCreator {
        backup_plan_id: Some(plan.plan_id.clone()),
        backup_plan_arn: Some(plan.arn.clone()),
        backup_plan_name: Some(plan.current.name.clone()),
        backup_plan_version: Some(plan.current.version_id.clone()),
        backup_rule_id: rule.rule_id.clone(),
        backup_rule_name: Some(rule.rule_name.clone()),
        backup_rule_cron: rule.schedule_expression.clone(),
        backup_rule_timezone: rule.schedule_expression_timezone.clone(),
    }
}

fn supported(rule: &BackupRule) -> bool {
    !rule.enable_continuous_backup.unwrap_or(false)
        && rule.copy_actions.as_ref().is_none_or(Vec::is_empty)
        && rule.index_actions.as_ref().is_none_or(Vec::is_empty)
        && rule.scan_actions.as_ref().is_none_or(Vec::is_empty)
        && rule.target_logically_air_gapped_backup_vault_arn.is_none()
        && rule.local_backup_configuration.is_none()
}

fn window(rule: &BackupRule) -> Duration {
    Duration::from_secs(
        rule.start_window_minutes
            .unwrap_or(super::DEFAULT_START_WINDOW_MINUTES) as u64
            * 60,
    )
}

fn retention(rule: &BackupRule) -> i64 {
    match rule.lifecycle.as_ref().and_then(|l| l.delete_after_days) {
        Some(days) if days >= 0 => days,
        _ => i64::MAX,
    }
}

// Compare whole start windows even when the caller advances the clock in
// several smaller steps. Adjacent half-open intervals are not an overlap.
fn covered(plan: &BackupPlanRecord, index: usize, first: SystemTime, at: SystemTime) -> bool {
    let candidate = &plan.current.rules[index];
    let end = at.checked_add(window(candidate)).unwrap_or(at);
    plan.current.rules.iter().enumerate().any(|(i, other)| {
        if i == index
            || !supported(other)
            || retention(other) < retention(candidate)
            || (retention(other) == retention(candidate) && i > index)
        {
            return false;
        }
        let after = first.max(at.checked_sub(window(other)).unwrap_or(first));
        let Some(zone) =
            super::schedule::schedule_timezone(other.schedule_expression_timezone.as_deref())
        else {
            return false;
        };
        let Some(cron) = super::schedule::parse_schedule_expression(
            other
                .schedule_expression
                .as_deref()
                .unwrap_or(super::schedule::DEFAULT_SCHEDULE_EXPRESSION),
        ) else {
            return false;
        };
        next_executions(&cron, zone, after, 1)
            .first()
            .is_some_and(|t| *t < end)
    })
}

fn collect(store: &State, until: SystemTime) -> Result<Vec<Pending>, &'static str> {
    let mut due = Vec::new();
    let mut seen = BTreeSet::new();
    for (id, sel) in &store.backup_selections {
        let Some(plan) = store.live_backup_plan(&sel.plan_id) else {
            continue;
        };
        let Some(region) = plan.arn.split(':').nth(3) else {
            continue;
        };
        let resources = targets(sel, region);
        if resources.is_empty() {
            continue;
        }
        let first = sel.creation_date.max(plan.current.creation_date);
        let cursor = first.max(store.plan_clock.cursor.unwrap_or(first));
        for (index, rule) in plan
            .current
            .rules
            .iter()
            .enumerate()
            .filter(|(_, r)| supported(r))
        {
            let expression = rule
                .schedule_expression
                .as_deref()
                .unwrap_or(super::schedule::DEFAULT_SCHEDULE_EXPRESSION);
            let schedule = super::schedule::parse_schedule_expression(expression)
                .ok_or("invalid stored cron")?;
            let zone =
                super::schedule::schedule_timezone(rule.schedule_expression_timezone.as_deref())
                    .ok_or("invalid stored zone")?;
            let mut after = cursor;
            while let Some(&at) = next_executions(&schedule, zone, after, 1).first() {
                if at > until {
                    break;
                }
                if at <= after {
                    return Err("non-advancing schedule");
                }
                after = at;
                if covered(plan, index, first, at) {
                    continue;
                }
                for &resource in &resources {
                    if !seen.insert((at, &plan.plan_id, &rule.rule_id, resource)) {
                        continue;
                    }
                    if due.len() >= super::MAX_BACKUP_JOBS {
                        return Err("clock range too large");
                    }
                    due.push(Pending {
                        region: region.to_string(),
                        origin: Origin {
                            due: at,
                            selection: id.clone(),
                            creator: scheduled(plan, rule),
                        },
                        request: StartBackupJobInput {
                            backup_vault_name: rule.target_backup_vault_name.clone(),
                            resource_arn: resource.to_string(),
                            iam_role_arn: sel.selection.iam_role_arn.clone(),
                            start_window_minutes: rule.start_window_minutes,
                            complete_window_minutes: rule.completion_window_minutes,
                            lifecycle: rule.lifecycle.clone(),
                            recovery_point_tags: rule.recovery_point_tags.clone(),
                            ..Default::default()
                        },
                    });
                }
            }
        }
    }
    due.sort_by_key(|item| item.origin.due);
    Ok(due)
}

impl State {
    pub(crate) fn stop_idle_plan_clock(&mut self) {
        if self.backup_selections.is_empty()
            && self.plan_clock.live.is_empty()
            && !super::restore_clock::active(self)
        {
            if let Some(timer) = self.plan_clock.timer.take() {
                timer.abort();
            }
        }
    }

    // Only advance the jobs this clock actually scheduled. Manual requests and
    // unrelated services retain their own elapsed-time semantics.
    fn settle_scheduled(&mut self, now: SystemTime) {
        for id in std::mem::take(&mut self.plan_clock.live) {
            self.settle_backup_at(&id, now);
            let Some(job) = self.backup_jobs.get(&id) else {
                continue;
            };
            let arn = &job.recovery_point_arn;
            let Some(point) = self.recovery_points.get_mut(arn) else {
                // A failed job never writes a point, but it still transitions
                // from CREATED to FAILED after its settle interval.
                if job.completion_date.is_none() {
                    self.plan_clock.live.insert(id);
                }
                continue;
            };
            if point.status == super::RECOVERY_POINT_STATUS_CREATING && point.settles_at <= now {
                point.status = super::RECOVERY_POINT_STATUS_COMPLETED.to_string();
                point.completion_date = Some(point.settles_at);
            }
            let point = &self.recovery_points[arn];
            if point.status == super::RECOVERY_POINT_STATUS_COMPLETED
                && point
                    .calculated_lifecycle()
                    .and_then(|v| v.1)
                    .is_some_and(|end| end <= now)
                && !self.legal_hold_restrains_recovery_point(point)
            {
                let name = point.backup_vault_name.clone();
                let arn = arn.clone();
                if let Some(vault) = super::backup_vault_arn_parts(&point.backup_vault_arn) {
                    self.remove_recovery_point(&vault.region, &name, &arn);
                }
            } else if point.status == super::RECOVERY_POINT_STATUS_CREATING
                || point.calculated_lifecycle().and_then(|v| v.1).is_some()
            {
                self.plan_clock.live.insert(id);
            }
        }
        self.record_job_state_changes();
    }
}

/// Move only the plan scheduler forward, in local embedded use. The caller
/// supplies no job data, resource name, plan, outcome or callback payload.
pub async fn advance<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &EmbeddedEmulator,
    until: SystemTime,
) -> Result<(), &'static str> {
    sweep(engine, callback, until, true).await
}

async fn sweep<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &EmbeddedEmulator,
    until: SystemTime,
    controlled: bool,
) -> Result<(), &'static str> {
    let state = super::service_state(&**engine).ok_or("no store")?;
    let gate = state.lock().plan_clock.sweep.clone();
    let _guard = gate.lock().await;
    let (pending, tests) = {
        let mut store = state.lock();
        if store.plan_clock.controlled && !controlled {
            return Ok(());
        }
        if store.plan_clock.cursor.is_some_and(|last| last > until) {
            return Err("clock cannot go backwards");
        }
        let pending = collect(&store, until)?;
        let tests = super::restore_clock::collect(&store, store.plan_clock.cursor, until)?;
        store.plan_clock.cursor = Some(until);
        if controlled {
            store.plan_clock.controlled = true;
            if let Some(timer) = store.plan_clock.timer.take() {
                timer.abort();
            }
        }
        (pending, tests)
    };
    let identity = ServiceIdentity::new("com.amazonaws.backup#CryoControllerUserManager", "backup");
    let (parts, _) = http::Request::new(()).into_parts();
    let ctx = OperationContext::new(&parts, &identity, callback.clone());
    let start = StartBackupJob::new(engine.clone());
    let mut refused = false;
    let mut tests = tests.into_iter().peekable();
    for item in pending {
        while tests.peek().is_some_and(|e| e.at < item.origin.due) {
            let test = tests.next().unwrap();
            state.lock().settle_scheduled(test.at);
            super::restore_clock::advance(&state, callback, test.at).await;
            if super::restore_clock::run::<Eng>(&state, callback, test)
                .await
                .is_err()
            {
                refused = true;
            }
        }
        if start
            .perform(item.request, item.region, &ctx, Some(item.origin))
            .await
            .is_err()
        {
            refused = true;
        }
    }
    for test in tests {
        state.lock().settle_scheduled(test.at);
        super::restore_clock::advance(&state, callback, test.at).await;
        if super::restore_clock::run::<Eng>(&state, callback, test)
            .await
            .is_err()
        {
            refused = true;
        }
    }
    state.lock().settle_scheduled(until);
    super::restore_clock::advance(&state, callback, until).await;
    super::publish_queued(callback, &state).await;
    if !controlled {
        super::drive_clock(callback, &state);
    }
    if refused {
        Err("scheduled start refused")
    } else {
        Ok(())
    }
}

/// A single minute timer per live store. A controlled clock replaces this
/// timer for the lifetime of an embedded deterministic experiment.
pub(crate) fn arm<Eng: Send + Sync + 'static>(
    store: &mut State,
    engine: &Arc<Eng>,
    callback: &EmbeddedEmulator,
) {
    if store.plan_clock.controlled
        || store
            .plan_clock
            .timer
            .as_ref()
            .is_some_and(|t| !t.is_finished())
    {
        return;
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let weak = Arc::downgrade(engine);
    let callback = callback.clone();
    store.plan_clock.timer = Some(
        runtime
            .spawn(async move {
                loop {
                    let elapsed = SystemTime::now()
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .unwrap_or_default();
                    let next = Duration::from_secs((elapsed.as_secs() / 60 + 1) * 60);
                    tokio::time::sleep(next.saturating_sub(elapsed)).await;
                    let Some(engine) = weak.upgrade() else {
                        return;
                    };
                    if sweep(&engine, &callback, SystemTime::now(), false)
                        .await
                        .is_err()
                    {
                        tracing::warn!("Backup plan tick could not dispatch all stored rules");
                    }
                    let Some(state) = super::service_state(&*engine) else {
                        return;
                    };
                    let store = state.lock();
                    if store.plan_clock.controlled
                        || (store.backup_selections.is_empty()
                            && store.plan_clock.live.is_empty()
                            && !super::restore_clock::active(&store))
                    {
                        return;
                    }
                }
            })
            .abort_handle(),
    );
}
