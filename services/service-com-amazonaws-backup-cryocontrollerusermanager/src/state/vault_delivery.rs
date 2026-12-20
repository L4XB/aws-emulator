// SPDX-License-Identifier: CC0-1.0

//! Deliver terminal backup, copy and restore job transitions through the source
//! vault's selected standard topic. Snapshot the destination on transition,
//! then evaluate the live topic policy after dropping the Backup store lock.
//! https://docs.aws.amazon.com/aws-backup/latest/devguide/backup-notifications.html

use super::{
    BackupVault, JobStateChange, BACKUP_JOB_STATE_CHANGE, COPY_JOB_STATE_CHANGE,
    RESTORE_JOB_STATE_CHANGE,
};
use service_common::iam_authorization::{resource_decision, Decision, Request};
use std::collections::BTreeMap;

struct Notice<'a> {
    kind: &'static str,
    label: &'static str,
    state: &'a str,
    id: &'a str,
    vault: &'a str,
    resource: &'a str,
    started: &'a str,
}

impl<'a> Notice<'a> {
    fn read(change: &'a JobStateChange) -> Option<Self> {
        let (kind, label, state, id, vault, resource) = match change.detail_type {
            BACKUP_JOB_STATE_CHANGE => (
                "BACKUP_JOB",
                "Backup",
                "state",
                "backupJobId",
                "backupVaultArn",
                "resourceArn",
            ),
            COPY_JOB_STATE_CHANGE => (
                "COPY_JOB",
                "Copy",
                "state",
                "copyJobId",
                "sourceBackupVaultArn",
                "resourceArn",
            ),
            RESTORE_JOB_STATE_CHANGE => (
                "RESTORE_JOB",
                "Restore",
                "status",
                "restoreJobId",
                "backupVaultArn",
                "sourceResourceArn",
            ),
            _ => return None,
        };
        let field = |key: &str| change.detail.get(key)?.as_str();
        Some(Self {
            kind,
            label,
            state: field(state)?,
            id: field(id)?,
            vault: field(vault)?,
            resource: field(resource)?,
            started: field("creationDate")?,
        })
    }

    fn selected(&self, events: &[String]) -> bool {
        let outcome = match self.state {
            "COMPLETED" => "SUCCESSFUL",
            "FAILED" => "FAILED",
            "EXPIRED" if self.kind == "BACKUP_JOB" => "EXPIRED",
            _ => return false,
        };
        events.iter().any(|e| {
            e.strip_prefix(self.kind)
                .and_then(|s| s.strip_prefix('_'))
                .is_some_and(|suffix| {
                    suffix == outcome || (suffix == "COMPLETED" && self.kind != "COPY_JOB")
                })
        })
    }
}

pub(super) fn record(
    vaults: &BTreeMap<(String, String), BackupVault>,
    change: &mut JobStateChange,
) {
    let Some(notice) = Notice::read(change) else {
        return;
    };
    let Some(parts) = super::backup_vault_arn_parts(notice.vault) else {
        return;
    };
    if parts.region != change.region || parts.account_id != engine::emulator_account_id() {
        return;
    }
    let Some(vault) = vaults.get(&(parts.region, parts.name)) else {
        return;
    };
    if vault.arn != notice.vault {
        return;
    }
    let Some(config) = &vault.notifications else {
        return;
    };
    if !notice.selected(&config.events) {
        return;
    }
    let Some(arn) = service_common::arn::parse(&config.sns_topic_arn) else {
        return;
    };
    if arn.vendor == "sns"
        && arn.region == change.region
        && arn.account == engine::emulator_account_id()
        && !arn.resource.contains(':')
        && !arn.resource.ends_with(".fifo")
    {
        change.notification_topic = Some(config.sns_topic_arn.clone());
    }
}

fn permitted(policy: &str, topic: &str, vault: &str) -> bool {
    let owner = engine::emulator_account_id();
    let principals = ["backup.amazonaws.com".to_owned()];
    let context = [
        ("aws:SourceArn".to_owned(), vault.to_owned()),
        ("aws:SourceAccount".to_owned(), owner.to_owned()),
        ("aws:SourceOwner".to_owned(), owner.to_owned()),
    ];
    let keys = ["aws:SourceArn", "aws:SourceAccount", "aws:SourceOwner"];
    let request = Request::new("sns:Publish", topic, &principals)
        .with_context(&context)
        .with_published_keys(&keys);
    resource_decision(policy, &request) == Decision::Allowed
}

/// Best-effort notification over the native local SNS service. A missing
/// subscriber or unavailable topic does not change the job outcome.
pub(super) async fn publish(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    change: &JobStateChange,
) {
    let Some(topic) = change.notification_topic.as_deref() else {
        return;
    };
    let Some(n) = Notice::read(change) else {
        return;
    };
    let sns = service_common::sns_client::sns_client(callback, &change.region);
    let Ok(result) = sns.get_topic_attributes().topic_arn(topic).send().await else {
        return;
    };
    let Some(attrs) = result.attributes() else {
        return;
    };
    // Encrypted destinations need a separate KMS decision.
    if attrs.get("KmsMasterKeyId").is_some_and(|k| !k.is_empty())
        || !attrs
            .get("Policy")
            .is_some_and(|p| permitted(p, topic, n.vault))
    {
        return;
    }
    let status = match n.state {
        "FAILED" => "failed",
        "EXPIRED" => "expired",
        "COMPLETED" => "was completed successfully",
        _ => return,
    };
    let point = if n.kind == "BACKUP_JOB" && n.state == "COMPLETED" {
        format!(" Recovery point ARN: {}.", change.resource)
    } else {
        String::new()
    };
    let body = format!(
        "An AWS {} job {status}.{point} Resource ARN : {}. {}Job ID : {}",
        n.label, n.resource, n.label, n.id
    );
    let mut request = sns
        .publish()
        .topic_arn(topic)
        .subject("Notification from AWS Backup")
        .message(body);
    for (name, value) in [
        ("EventType", n.kind),
        ("State", n.state),
        ("Id", n.id),
        ("AccountId", engine::emulator_account_id()),
        ("StartTime", n.started),
    ] {
        let Ok(attr) = aws_sdk_sns::types::MessageAttributeValue::builder()
            .data_type("String")
            .string_value(value)
            .build()
        else {
            return;
        };
        request = request.message_attributes(name, attr);
    }
    if let Err(error) = request.send().await {
        tracing::warn!(error = %error,"Backup vault job notification was not delivered");
    }
}
