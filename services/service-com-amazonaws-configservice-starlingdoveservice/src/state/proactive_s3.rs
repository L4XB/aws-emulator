// SPDX-License-Identifier: CC0-1.0

//! Proactive S3 evaluations operate on a proposed CloudFormation resource.
//! https://docs.aws.amazon.com/config/latest/developerguide/s3-bucket-logging-enabled.html
//! No S3 object or bucket is read or changed.

use super::{
    execution_compliance, managed_rule_identifier, matching_rules, ConfigRuleEntry,
    EvaluationResultEntry, ResourceEvaluationEntry, COMPLIANCE_TYPE_COMPLIANT,
    COMPLIANCE_TYPE_NON_COMPLIANT, CONFIG_RULE_STATE_ACTIVE, EVALUATION_MODE_PROACTIVE,
    EVALUATION_TIMED_OUT_FAILURE_REASON, EXECUTION_SETTLES_AFTER,
    RESOURCE_EVALUATION_STATUS_FAILED, RESOURCE_EVALUATION_STATUS_IN_PROGRESS,
    RESOURCE_EVALUATION_STATUS_SUCCEEDED,
};
use crate::ops::types::EvaluationStatus;
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

const LOGGING: &str = "S3_BUCKET_LOGGING_ENABLED";

/// Keep proposal results out of the detective inventory. Two proposals can have
/// the same resource ID, even when their bucket destinations differ.
#[derive(Debug)]
pub struct Proposal {
    pub results: BTreeMap<String, EvaluationResultEntry>,
    pending: bool,
    visible_at: SystemTime,
}

impl Proposal {
    /// Capture the applicable rules when the request is accepted. Missing or
    /// unsupported implementations retain the normal timeout semantics.
    pub fn start<'a>(
        entry: &ResourceEvaluationEntry,
        rules: impl Iterator<Item = &'a ConfigRuleEntry>,
    ) -> Option<Self> {
        let details = &entry.resource_details;
        if entry.evaluation_mode != EVALUATION_MODE_PROACTIVE
            || details.resource_type != "AWS::S3::Bucket"
        {
            return None;
        }
        let covered = matching_rules(rules, &entry.evaluation_mode, details);
        if !covered
            .iter()
            .any(|r| managed_rule_identifier(&r.source) == Some(LOGGING))
        {
            return None;
        }
        let document: Value = serde_json::from_str(&details.resource_configuration).ok()?;
        let visible_at = entry.started_at + EXECUTION_SETTLES_AFTER;
        let mut results = BTreeMap::new();
        let mut pending = false;
        for rule in covered {
            let Some(answer) = logging(rule, &document) else {
                pending = true;
                continue;
            };
            let mut item = EvaluationResultEntry::new(
                &details.resource_type,
                &details.resource_id,
                &entry.evaluation_mode,
                if answer {
                    COMPLIANCE_TYPE_COMPLIANT
                } else {
                    COMPLIANCE_TYPE_NON_COMPLIANT
                },
                entry.started_at,
            );
            item.result_recorded_time = visible_at;
            item.resource_evaluation_id = Some(entry.id.clone());
            results.insert(rule.name.clone(), item);
        }
        Some(Self {
            results,
            pending,
            visible_at,
        })
    }

    /// The details and summary use the same clock boundary.
    pub fn visible(&self, now: SystemTime) -> bool {
        now >= self.visible_at
    }

    /// A known result never makes another rule that did not run successful.
    pub fn summary(
        &self,
        evaluation: &ResourceEvaluationEntry,
        now: SystemTime,
    ) -> (EvaluationStatus, Option<String>) {
        let timeout = Duration::from_secs(evaluation.evaluation_timeout_seconds.max(0) as u64);
        if !self.visible(now) || (self.pending && now < evaluation.started_at + timeout) {
            return (
                EvaluationStatus {
                    status: RESOURCE_EVALUATION_STATUS_IN_PROGRESS.to_string(),
                    failure_reason: None,
                },
                None,
            );
        }
        let results: Vec<_> = self
            .results
            .values()
            .map(|r| r.compliance_type.as_str())
            .collect();
        let compliance = execution_compliance(&results, self.pending);
        let status = if self.pending {
            RESOURCE_EVALUATION_STATUS_FAILED
        } else {
            RESOURCE_EVALUATION_STATUS_SUCCEEDED
        };
        (
            EvaluationStatus {
                status: status.to_string(),
                failure_reason: self
                    .pending
                    .then(|| EVALUATION_TIMED_OUT_FAILURE_REASON.to_string()),
            },
            Some(compliance.to_string()),
        )
    }
}

fn logging(rule: &ConfigRuleEntry, document: &Value) -> Option<bool> {
    if rule.state != CONFIG_RULE_STATE_ACTIVE
        || managed_rule_identifier(&rule.source) != Some(LOGGING)
    {
        return None;
    }
    let params: BTreeMap<String, String> =
        serde_json::from_str(rule.input_parameters.as_deref().unwrap_or("{}")).ok()?;
    if params
        .keys()
        .any(|key| !matches!(key.as_str(), "targetBucket" | "targetPrefix"))
    {
        return None;
    }
    let Some(settings) = document.as_object()?.get("LoggingConfiguration") else {
        return Some(false);
    };
    let config = settings.as_object()?;
    // CloudFormation defaults an omitted destination to the bucket itself.
    let destination = match config
        .get("DestinationBucketName")
        .or_else(|| document.get("BucketName"))
    {
        Some(name) => Some(name.as_str()?),
        None if params.contains_key("targetBucket") => return None,
        None => None,
    };
    let prefix = match config.get("LogFilePrefix") {
        None => "",
        Some(v) => v.as_str()?,
    };
    Some(
        destination.is_none_or(|name| !name.trim().is_empty())
            && params
                .get("targetBucket")
                .is_none_or(|value| Some(value.as_str()) == destination)
            && params
                .get("targetPrefix")
                .is_none_or(|value| value == prefix),
    )
}
