// SPDX-License-Identifier: CC0-1.0

//! A local Backup Audit Manager evaluation for DynamoDB tables, Backup plans
//! and recovery points. Never infer that a scheduled copy has succeeded. See
//! https://docs.aws.amazon.com/aws-backup/latest/devguide/controls-and-remediation.html
//! Unsupported controls or selection syntax prevent publication of a result.

use super::{timestamp, uploads, State, Upload};
use crate::state::{
    backup_vault_arn_parts, dynamodb_client, BackupRule, BackupSelection, FrameworkControl,
    FrameworkRecord, ReportJobRecord,
};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

const PROTECTED: &str = "BACKUP_RESOURCES_PROTECTED_BY_BACKUP_PLAN";
const COPIES: &str = "BACKUP_RESOURCES_PROTECTED_BY_CROSS_REGION";
const PLAN: &str = "BACKUP_PLAN_MIN_FREQUENCY_AND_MIN_RETENTION_CHECK";
const RETENTION: &str = "BACKUP_RECOVERY_POINT_MINIMUM_RETENTION_CHECK";
const ENCRYPTION: &str = "BACKUP_RECOVERY_POINT_ENCRYPTED";

const CONTROLS: &[&str] = &[
    "accountId",
    "region",
    "frameworkName",
    "frameworkDescription",
    "controlName",
    "controlComplianceStatus",
    "lastEvaluationTime",
    "numResourcesCompliant",
    "numResourcesNonCompliant",
    "controlScope",
    "controlParameters",
];
const RESOURCES: &[&str] = &[
    "accountId",
    "region",
    "frameworkName",
    "frameworkDescription",
    "controlName",
    "resourceId",
    "resourceType",
    "resourceComplianceStatus",
    "lastEvaluationTime",
];

type Tags = BTreeMap<String, String>;

struct Plan {
    arn: String,
    tags: Tags,
    rules: Vec<BackupRule>,
    selections: Vec<BackupSelection>,
}

struct Point {
    arn: String,
    tags: Tags,
    retention: Option<i64>,
    encrypted: bool,
}

pub(super) struct Snapshot {
    job: ReportJobRecord,
    frameworks: Vec<FrameworkRecord>,
    plans: Vec<Plan>,
    points: Vec<Point>,
}

fn period(expr: &str) -> Option<i64> {
    // Limit this evaluator to daily UTC schedules with a fixed set of hours.
    // The largest gap must meet the threshold, including across midnight.
    let fields = expr
        .strip_prefix("cron(")?
        .strip_suffix(')')?
        .split_whitespace()
        .collect::<Vec<_>>();
    let [minute, hours, "*", "*", "?", "*"] = *fields.as_slice() else {
        return None;
    };
    if minute.parse::<u8>().ok()? >= 60 {
        return None;
    }
    let mut ticks = BTreeSet::new();
    for token in hours.split(',') {
        if token == "*" {
            ticks.extend(0..24);
        } else if let Some((start, step)) = token.split_once('/') {
            let start = if start == "*" {
                0
            } else {
                start.parse::<usize>().ok()?
            };
            let step = step.parse::<usize>().ok()?;
            if start >= 24 || !(1..=24).contains(&step) {
                return None;
            }
            ticks.extend((start..24).step_by(step));
        } else {
            let hour = token.parse::<usize>().ok()?;
            if hour >= 24 {
                return None;
            }
            ticks.insert(hour);
        }
    }
    let mut clock: Vec<usize> = ticks.into_iter().collect();
    clock.push(clock.first()? + 24);
    clock.windows(2).map(|w| (w[1] - w[0]) as i64).max()
}

fn sufficient(days: Option<i64>, required: i64) -> bool {
    days.is_none_or(|d| d == -1 || d >= required)
}

fn plan_meets(rules: &[BackupRule], hours: i64, days: i64) -> Option<bool> {
    for rule in rules {
        if rule.enable_continuous_backup == Some(true)
            || !matches!(
                rule.schedule_expression_timezone.as_deref(),
                None | Some("UTC" | "Etc/UTC")
            )
        {
            return None;
        }
        let gap = period(
            rule.schedule_expression
                .as_deref()
                .unwrap_or("cron(0 5 * * ? *)"),
        )?;
        let keep = rule.lifecycle.as_ref().and_then(|l| l.delete_after_days);
        if gap <= hours && sufficient(keep, days) {
            return Some(true);
        }
    }
    Some(false)
}

fn scope(control: &FrameworkControl) -> Option<Tags> {
    let Some(s) = control.control_scope.as_ref() else {
        return Some(Tags::new());
    };
    if s.compliance_resource_types
        .iter()
        .flatten()
        .next()
        .is_some()
        || s.compliance_resource_ids.iter().flatten().next().is_some()
    {
        return None;
    }
    Some(
        s.tags
            .iter()
            .flatten()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    )
}

fn selected(tags: &Tags, requested: &Tags) -> bool {
    requested
        .iter()
        .all(|(k, v)| tags.get(k).is_some_and(|got| v.is_empty() || got == v))
}

fn listed(patterns: &[String], arn: &str) -> Option<bool> {
    let mut found = false;
    for pattern in patterns {
        let prefix = pattern.strip_suffix('*').unwrap_or(pattern);
        if prefix.contains(['*', '?']) {
            return None;
        }
        found |= pattern == arn || (prefix != pattern && arn.starts_with(prefix));
    }
    Some(found)
}

fn member(s: &BackupSelection, arn: &str) -> Option<bool> {
    if s.list_of_tags.iter().flatten().next().is_some()
        || s.conditions.as_ref().is_some_and(|c| {
            [
                &c.string_equals,
                &c.string_not_equals,
                &c.string_like,
                &c.string_not_like,
            ]
            .into_iter()
            .any(|v| v.as_ref().is_some_and(|l| !l.is_empty()))
        })
    {
        return None;
    }
    let resources = s.resources.as_ref().filter(|v| !v.is_empty())?;
    Some(listed(resources, arn)? && !listed(s.not_resources.as_deref().unwrap_or_default(), arn)?)
}

fn protects(plans: &[Plan], arn: &str, local: &str, target: Option<&str>) -> Option<bool> {
    let mut protected = false;
    let mut destinations = BTreeSet::new();
    for plan in plans {
        let mut applies = false;
        for selection in &plan.selections {
            applies |= member(selection, arn)?;
        }
        if !applies {
            continue;
        }
        protected = true;
        for action in plan
            .rules
            .iter()
            .flat_map(|r| r.copy_actions.iter().flatten())
        {
            let region = backup_vault_arn_parts(&action.destination_backup_vault_arn)?.region;
            if region != local {
                destinations.insert(region);
            }
        }
    }
    Some(match target {
        None => protected,
        Some("") => !destinations.is_empty(),
        Some(regions) => regions.split(',').all(|r| destinations.contains(r.trim())),
    })
}

async fn inventory(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> Option<BTreeMap<String, Tags>> {
    let client = dynamodb_client(callback, region);
    let account = ::engine::emulator_account_id();
    let mut tables = BTreeMap::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = client
            .list_tables()
            .set_exclusive_start_table_name(cursor.clone())
            .send()
            .await
            .ok()?;
        for name in page.table_names() {
            let table = client.describe_table().table_name(name).send().await.ok()?;
            let record = table.table()?;
            if record.table_status()?.as_str() != "ACTIVE" {
                continue;
            }
            let arn = record.table_arn()?;
            if arn != format!("arn:aws:dynamodb:{region}:{account}:table/{name}") {
                return None;
            }
            let response = client
                .list_tags_of_resource()
                .resource_arn(arn)
                .send()
                .await
                .ok()?;
            if response.next_token().is_some() {
                return None;
            }
            let tags = response
                .tags()
                .iter()
                .map(|t| (t.key().to_owned(), t.value().to_owned()))
                .collect();
            if tables.insert(arn.to_owned(), tags).is_some() {
                return None;
            }
        }
        let Some(next) = page.last_evaluated_table_name() else {
            break;
        };
        if cursor.as_deref().is_some_and(|old| old >= next) {
            return None;
        }
        cursor = Some(next.to_owned());
    }
    Some(tables)
}

fn positive(values: &Tags, key: &str) -> Option<i64> {
    values.get(key)?.parse::<i64>().ok().filter(|n| *n > 0)
}

fn parameters(control: &FrameworkControl) -> Option<Tags> {
    let mut values = Tags::new();
    for field in control.control_input_parameters.iter().flatten() {
        let key = field.parameter_name.clone()?;
        if values.insert(key, field.parameter_value.clone()?).is_some() {
            return None;
        }
    }
    let valid: &[&str] = match control.control_name.as_str() {
        PROTECTED | ENCRYPTION => &[],
        COPIES => &["crossRegionList"],
        RETENTION => &["requiredRetentionDays"],
        PLAN => &[
            "requiredFrequencyUnit",
            "requiredFrequencyValue",
            "requiredRetentionDays",
        ],
        _ => return None,
    };
    values
        .keys()
        .all(|k| valid.contains(&k.as_str()))
        .then_some(values)
}

impl Snapshot {
    pub(super) fn take(
        store: &State,
        job: &ReportJobRecord,
        region: &str,
        arns: &[String],
    ) -> Option<Self> {
        let account = ::engine::emulator_account_id();
        let local = format!("arn:aws:backup:{region}:{account}:");
        if arns.is_empty() || arns.iter().collect::<BTreeSet<_>>().len() != arns.len() {
            return None;
        }
        let mut frameworks = Vec::new();
        for arn in arns {
            let framework = store
                .frameworks
                .values()
                .find(|f| f.arn == *arn && arn.starts_with(&local))?;
            if framework.deployment_in_flight() || framework.creation_time > job.creation_time {
                return None;
            }
            frameworks.push(framework.clone());
        }
        let plans = store
            .backup_plans
            .values()
            .filter(|p| {
                p.deletion_date.is_none()
                    && p.arn.starts_with(&local)
                    && p.current.creation_date <= job.creation_time
            })
            .map(|p| Plan {
                arn: p.arn.clone(),
                tags: p.tags.clone(),
                rules: p.current.rules.clone(),
                selections: store
                    .backup_selections
                    .values()
                    .filter(|s| s.plan_id == p.plan_id && s.creation_date <= job.creation_time)
                    .map(|s| s.selection.clone())
                    .collect(),
            })
            .collect();
        let points = store
            .recovery_points
            .values()
            .filter(|p| {
                p.backup_vault_arn.starts_with(&local)
                    && ((p.status == "COMPLETED"
                        && p.completion_date.is_some_and(|t| t <= job.creation_time))
                        || (p.status == "CREATING" && p.settles_at <= job.creation_time))
            })
            .map(|p| Point {
                arn: p.arn.clone(),
                tags: p.tags.clone(),
                retention: p.lifecycle.as_ref().and_then(|l| l.delete_after_days),
                encrypted: p.is_encrypted,
            })
            .collect();
        Some(Self {
            job: job.clone(),
            frameworks,
            plans,
            points,
        })
    }

    fn evaluate(
        &self,
        control: &str,
        filter: &Tags,
        params: &Tags,
        region: &str,
        tables: &BTreeMap<String, Tags>,
    ) -> Option<(&'static str, Vec<(String, bool)>)> {
        let mut results = Vec::new();
        let kind = match control {
            PROTECTED | COPIES => {
                let target = (control == COPIES)
                    .then(|| params.get("crossRegionList").map_or("", String::as_str));
                for (arn, tags) in tables {
                    if selected(tags, filter) {
                        results.push((arn.clone(), protects(&self.plans, arn, region, target)?));
                    }
                }
                "AWS::DynamoDB::Table"
            }
            PLAN => {
                let frequency = positive(params, "requiredFrequencyValue")?;
                let hours = match params.get("requiredFrequencyUnit")?.as_str() {
                    "hours" if frequency <= 24 => frequency,
                    "days" if frequency <= 31 => frequency * 24,
                    _ => return None,
                };
                let days = positive(params, "requiredRetentionDays")?;
                for plan in self.plans.iter().filter(|p| selected(&p.tags, filter)) {
                    results.push((plan.arn.clone(), plan_meets(&plan.rules, hours, days)?));
                }
                "AWS::Backup::BackupPlan"
            }
            RETENTION | ENCRYPTION => {
                let floor = if control == RETENTION {
                    Some(positive(params, "requiredRetentionDays")?)
                } else {
                    None
                };
                for p in self.points.iter().filter(|p| selected(&p.tags, filter)) {
                    results.push((
                        p.arn.clone(),
                        floor.map_or(p.encrypted, |d| sufficient(p.retention, d)),
                    ));
                }
                "AWS::Backup::RecoveryPoint"
            }
            _ => return None,
        };
        Some((kind, results))
    }

    pub(super) async fn render(
        &self,
        callback: &smithy_server_runtime::EmbeddedEmulator,
        region: &str,
    ) -> Option<Vec<Upload>> {
        let tables = if self.frameworks.iter().any(|f| {
            f.controls
                .iter()
                .any(|c| matches!(c.control_name.as_str(), PROTECTED | COPIES))
        }) {
            inventory(callback, region).await?
        } else {
            BTreeMap::new()
        };
        let mut rows = Vec::new();
        let controls = self.job.report_template == "CONTROL_COMPLIANCE_REPORT";
        for framework in &self.frameworks {
            for c in &framework.controls {
                let filter = scope(c)?;
                let params = parameters(c)?;
                let (kind, results) =
                    self.evaluate(&c.control_name, &filter, &params, region, &tables)?;
                let mut row = json!({"accountId": ::engine::emulator_account_id(),"region":region,
                    "frameworkName":framework.name,"frameworkDescription":framework.description.as_deref().unwrap_or_default(),
                    "controlName":c.control_name,"lastEvaluationTime":timestamp(self.job.creation_time)});
                if controls {
                    let passed = results.iter().filter(|(_, ok)| *ok).count();
                    let failed = results.len() - passed;
                    let status = if failed > 0 {
                        "NON_COMPLIANT"
                    } else if passed > 0 {
                        "COMPLIANT"
                    } else {
                        "INSUFFICIENT_DATA"
                    };
                    row["controlComplianceStatus"] = json!(status);
                    row["numResourcesCompliant"] = json!(passed);
                    row["numResourcesNonCompliant"] = json!(failed);
                    row["controlScope"] = json!(if filter.is_empty() {
                        String::new()
                    } else {
                        json!({"Tags":filter}).to_string()
                    });
                    row["controlParameters"] = json!(if params.is_empty() {
                        String::new()
                    } else {
                        json!(params).to_string()
                    });
                    rows.push(row);
                } else {
                    for (id, ok) in results {
                        let mut detail = row.clone();
                        detail["resourceId"] = json!(id);
                        detail["resourceType"] = json!(kind);
                        detail["resourceComplianceStatus"] =
                            json!(if ok { "COMPLIANT" } else { "NON_COMPLIANT" });
                        rows.push(detail);
                    }
                }
            }
        }
        uploads(
            &self.job,
            if controls { CONTROLS } else { RESOURCES },
            &rows,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_the_longest_gap_and_retention_on_the_same_rule() {
        assert_eq!(period("cron(5 0/12 * * ? *)"), Some(12));
        assert_eq!(period("cron(0 6,18 * * ? *)"), Some(12));
        assert_eq!(period("cron(0 6,17 * * ? *)"), Some(13));
        assert_eq!(period("cron(0 6 * * ? *)"), Some(24));
        assert_eq!(period("cron(0 6 ? * MON *)"), None);
        assert_eq!(period("cron(0 6/0 * * ? *)"), None);
        let mut a = BackupRule::default();
        a.schedule_expression = Some("cron(0 0/12 * * ? *)".into());
        a.lifecycle = Some(crate::state::Lifecycle {
            delete_after_days: Some(59),
            ..Default::default()
        });
        let mut b = BackupRule::default();
        b.schedule_expression = Some("cron(0 5 * * ? *)".into());
        assert_eq!(plan_meets(&[a.clone(), b], 12, 60), Some(false));
        a.lifecycle.as_mut().unwrap().delete_after_days = Some(60);
        assert_eq!(plan_meets(&[a], 12, 60), Some(true));
    }

    #[test]
    fn unsupported_selectors_never_grant_protection() {
        let mut s = BackupSelection::default();
        assert_eq!(member(&s, "table/one"), None);
        s.resources = Some(vec!["table/*".into()]);
        s.not_resources = Some(vec!["table/two".into()]);
        assert_eq!(member(&s, "table/one"), Some(true));
        assert_eq!(member(&s, "table/two"), Some(false));
        s.resources = Some(vec!["*/one".into()]);
        assert_eq!(member(&s, "table/one"), None);
    }
}
