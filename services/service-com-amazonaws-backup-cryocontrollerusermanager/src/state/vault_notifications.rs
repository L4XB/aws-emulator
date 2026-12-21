// SPDX-License-Identifier: CC0-1.0

//! The event notifications a backup vault is configured to publish.
//!
//! # The rule this module implements
//!
//! A vault's notification configuration is a STORED member of the vault, as its
//! resource policy is ([`super::BackupVault::access_policy`]): the call that
//! turns notifications on stores the topic and the events on the named vault,
//! the read reports them from that same stored vault, and the delete clears the
//! member — so the configuration a client attaches is the configuration the
//! vault carries, and nothing else can disagree with it.
//!
//! A vault carries at most ONE such configuration, so a later write replaces
//! the one before it rather than adding to it, and a vault carrying none has
//! none to report: the read refuses that vault, because there is no
//! configuration for it to answer with.
//!
//! One part of a configuration belongs to ONE vault type: the file-level error
//! reports delivered to an S3 bucket are "supported only for local backup
//! vaults" (model doc for `PutBackupVaultNotificationsInput$ReportsInS3`), so a
//! write that states them for a vault of any other type is refused as a member
//! value this service cannot accept, and no vault but a local one ever carries
//! them — which is why the read reports the block "only for local backup vaults
//! that have reports configured".

use super::InvalidParameterValueException;
use super::ReportsInS3Configuration;
use super::ResourceNotFoundException;

/// The notification configuration a vault carries: the topic a vault's events
/// are published to, and which of its events are published at all.
///
/// Both members are kept exactly as the write stated them — the topic it named
/// and the events it listed, in that order — because neither has a part this
/// service fills in, so the read reports what was stored.
#[derive(Debug, Clone)]
pub struct VaultNotifications {
    /// "The Amazon Resource Name (ARN) that specifies the topic for a backup
    /// vault's events" (model doc for `PutBackupVaultNotificationsInput$SNSTopicArn`).
    pub sns_topic_arn: String,
    /// "An array of events that indicate the status of jobs to back up
    /// resources to the backup vault" (model doc for
    /// `PutBackupVaultNotificationsInput$BackupVaultEvents`), each one a token of
    /// the model's `BackupVaultEvent` enum — which the framework's boundary
    /// validator has already held every entry to by the time one is stored.
    pub events: Vec<String>,
    /// Where the file-level error reports for this vault's jobs are delivered,
    /// when the write that stored this configuration stated it. `None` for a
    /// configuration that stated none, and for every vault that is not a local
    /// backup vault, the only type the member is accepted for.
    pub reports_in_s3: Option<ReportsInS3Configuration>,
}

/// `Code` for "the vault named carries no notification configuration to
/// report" — the token of that error class, constant for the condition and
/// taken from no part of the request, as every other token of this service is
/// ([`super::ERROR_CODE_BACKUP_JOB_NOT_FOUND`]).
pub const ERROR_CODE_VAULT_NOTIFICATIONS_NOT_FOUND: &str = "ERROR_2106";

/// The sentence AWS states for that condition — FIXED text: it names no part of
/// the request, so the vault asked about does not appear in it, and it states
/// the class of the refusal rather than anything about the account's vaults.
/// Worded as the other not-found conditions of this service are
/// ([`super::MESSAGE_BACKUP_JOB_NOT_FOUND`]).
pub const MESSAGE_VAULT_NOTIFICATIONS_NOT_FOUND: &str =
    "Failed reading notifications from database for Backup vault";

/// The modelled refusal for a notifications read of a vault that carries no
/// configuration — see [`MESSAGE_VAULT_NOTIFICATIONS_NOT_FOUND`], with the
/// condition's own token, so a client branching on the body's `Code` reads the
/// token for this class rather than nothing.
pub fn vault_notifications_not_found() -> ResourceNotFoundException {
    ResourceNotFoundException {
        code: Some(ERROR_CODE_VAULT_NOTIFICATIONS_NOT_FOUND.to_string()),
        message: Some(MESSAGE_VAULT_NOTIFICATIONS_NOT_FOUND.to_string()),
        ..Default::default()
    }
}

/// The sentence AWS states for "the topic this configuration names is not a
/// topic" — WHOLLY FIXED text: it names neither the member it was decided on nor
/// the value it refused, and it ends in no full stop.
///
/// The model types `SNSTopicArn` as `ARN` with no pattern
/// (`smithy_query(query="operation", operation="PutBackupVaultNotifications")`),
/// so the boundary cannot refuse a malformed one and the wording is this
/// condition's own rather than the member-naming sentence every other rejected
/// parameter of this service states ([`super::rejected_parameter`]).
pub const MESSAGE_SNS_TOPIC_ARN_INVALID: &str = "Provided SNS topic ARN is invalid";

/// The modelled refusal for a notification configuration whose topic is not an
/// ARN at all, or `None` when it is — see [`MESSAGE_SNS_TOPIC_ARN_INVALID`] and
/// [`super::is_arn`] for what being one means.
///
/// Decided BEFORE the vault is resolved and before anything is stored, so a
/// refused call leaves the vault's subscription exactly as it was.
#[must_use]
pub fn rejected_sns_topic_arn(value: &str) -> Option<InvalidParameterValueException> {
    if super::is_arn(value) {
        return None;
    }
    Some(InvalidParameterValueException {
        message: Some(MESSAGE_SNS_TOPIC_ARN_INVALID.to_string()),
        ..Default::default()
    })
}

/// The member a notification configuration lists its events in, spelled as the
/// model declares it — which is also the first segment of the path a violation of
/// that list reports ([`unselectable_backup_vault_event`] reads it there,
/// lowerCamel as the validation walk spells a member).
pub const BACKUP_VAULT_EVENTS_MEMBER: &str = "BackupVaultEvents";

/// The opening AWS states a refused notification event with, before the events a
/// vault MAY be subscribed to — fixed text, followed by those event names joined
/// by `", "`.
pub const MESSAGE_UNSELECTABLE_EVENT_PREFIX: &str =
    "Please select from the following list of notifications ";

/// The sentence AWS states for "one of the events this configuration lists is not
/// one a vault can be notified of", over the events that ARE selectable.
///
/// The set is the service's own and grows as Backup adds events, so it is never
/// spelled here: it is the set the model declares for the member
/// (`smithy_query(query="shape", shape="BackupVaultEvent")`), which the boundary
/// walk reports alongside the value it refused, stated in the model's own order.
#[must_use]
pub fn unselectable_event_message(selectable: &[String]) -> String {
    format!("{MESSAGE_UNSELECTABLE_EVENT_PREFIX}{}", selectable.join(", "))
}

/// The modelled refusal for a notification configuration listing an event no
/// vault can be subscribed to, read off the violations the pre-handler walk
/// collected, or `None` when no event in that list is what refused the request.
///
/// The member's set is MODELLED, so the framework's own boundary would refuse a
/// value outside it with the constraint report it builds for any enumerated
/// type — which quotes the member's path inside the request, the value submitted
/// and the set in brackets. AWS Backup words this condition itself, naming the
/// events that ARE selectable and nothing of the request
/// ([`unselectable_event_message`]), so the decision is taken ahead of that
/// boundary (`crate::service::pre_handler`) and this is the ONE reading of it.
#[must_use]
pub fn unselectable_backup_vault_event(
    violations: &[::aws_smithy_schema_server::constraints::Violation],
) -> Option<InvalidParameterValueException> {
    use ::aws_smithy_schema_server::constraints::ViolationKind;

    let member = ::aws_smithy_schema_server::constraints::path::member(BACKUP_VAULT_EVENTS_MEMBER);
    violations
        .iter()
        .find_map(|violation| match &violation.kind {
            ViolationKind::EnumValue(selectable)
                if violation.path.split('.').next() == Some(member.as_str()) =>
            {
                Some(InvalidParameterValueException {
                    message: Some(unselectable_event_message(selectable)),
                    ..Default::default()
                })
            }
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};

    use super::*;

    /// RULE: a topic that is not an ARN is refused with AWS's wholly fixed
    /// sentence, and every value that IS an ARN is accepted whatever it names.
    #[test]
    fn a_topic_that_is_not_an_arn_is_refused_with_one_fixed_sentence() {
        // (case, SNSTopicArn, is it refused?)
        let cases: [(&str, &str, bool); 9] = [
            ("a topic ARN", "arn:aws:sns:us-west-2:111122223333:MyVaultTopic", false),
            ("another partition", "arn:aws-cn:sns:cn-north-1:111122223333:Topic", false),
            ("an ARN of another service", "arn:aws:sqs:us-west-2:111122223333:a-queue", false),
            ("the topic name alone", "MyVaultTopic", true),
            ("an empty value", "", true),
            ("the scheme alone", "arn:", true),
            ("too few fields", "arn:aws:sns:us-west-2:111122223333", true),
            ("an empty resource field", "arn:aws:sns:us-west-2:111122223333:", true),
            ("a URL", "https://sns.us-west-2.amazonaws.com/MyVaultTopic", true),
        ];
        for (case, value, refused) in cases {
            let answered = rejected_sns_topic_arn(value);
            assert_eq!(
                answered.is_some(),
                refused,
                "case {case:?}: expected refused={refused} for {value:?}, got {answered:?}"
            );
            if let Some(refusal) = answered {
                assert_eq!(
                    refusal.message.as_deref(),
                    Some(MESSAGE_SNS_TOPIC_ARN_INVALID),
                    "case {case:?}: expected AWS's fixed sentence for this condition"
                );
            }
        }
    }

    /// RULE: an event outside the set the model declares is answered with AWS's
    /// own sentence over the selectable events, taken from the set the walk
    /// reports, and nothing else about the request is stated.
    #[test]
    fn an_unselectable_event_is_answered_over_the_selectable_set() {
        let selectable: Vec<String> = ["BACKUP_JOB_STARTED", "RECOVERY_POINT_INDEX_COMPLETED"]
            .iter()
            .map(|event| (*event).to_string())
            .collect();
        // (case, the violations the walk collected, is it this condition?)
        let cases: Vec<(&str, Vec<Violation>, bool)> = vec![
            ("no violation at all", vec![], false),
            (
                "the first event of the list",
                vec![Violation {
                    path: "backupVaultEvents.1.member".to_string(),
                    kind: ViolationKind::EnumValue(selectable.clone()),
                    value: Some("RECOVERY_POINT_INDEX_STARTED".to_string()),
                    sensitive: false,
                }],
                true,
            ),
            (
                "a later event of the list",
                vec![Violation {
                    path: "backupVaultEvents.7.member".to_string(),
                    kind: ViolationKind::EnumValue(selectable.clone()),
                    value: Some("NOT_AN_EVENT".to_string()),
                    sensitive: false,
                }],
                true,
            ),
            (
                "an absent required member",
                vec![Violation {
                    path: "backupVaultEvents".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                }],
                false,
            ),
            (
                "an enumerated value of another member",
                vec![Violation {
                    path: "index".to_string(),
                    kind: ViolationKind::EnumValue(selectable.clone()),
                    value: Some("MAYBE".to_string()),
                    sensitive: false,
                }],
                false,
            ),
        ];
        for (case, violations, classified) in cases {
            let answered = unselectable_backup_vault_event(&violations);
            assert_eq!(
                answered.is_some(),
                classified,
                "case {case:?}: expected this condition={classified}, got {answered:?}"
            );
            if let Some(refusal) = answered {
                let message = refusal.message.unwrap_or_default();
                assert_eq!(
                    message,
                    "Please select from the following list of notifications BACKUP_JOB_STARTED, \
                     RECOVERY_POINT_INDEX_COMPLETED",
                    "case {case:?}: expected AWS's sentence over the selectable events"
                );
                assert!(
                    !message.contains("member") && !message.contains('['),
                    "case {case:?}: the sentence states no member path and no bracketed set, got \
                     {message:?}"
                );
            }
        }
    }
}

