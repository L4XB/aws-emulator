// SPDX-License-Identifier: CC0-1.0

//! How `PutBackupVaultNotifications` WORDS the two requests it refuses, and that
//! a refused request leaves the vault's subscription exactly as it was.
//!
//! The rules under test:
//!
//! * an event the service cannot notify of is refused 400
//!   `InvalidParameterValueException` worded over the events it CAN notify of:
//!   the fixed opening followed by those event names joined by `", "`, with no
//!   member path, no bracketed set and no echo of the value refused;
//! * the events it names are the ones a configuration may be stored with — every
//!   one of them is accepted by a later write, and the refused value is not among
//!   them;
//! * a topic that is not an ARN is refused with the wholly fixed sentence AWS
//!   states for that condition, whatever the value was;
//! * both are decided BEFORE anything is stored, so a vault already carrying a
//!   configuration still reports exactly that one afterwards, and a vault
//!   carrying none still has none to report.
//!
//! The rows span what the rules generalise over — where in the list the refused
//! event sits, how it is spelled, and each way a topic can fail to be an ARN.
//! Every case drives real HTTP through the router; the harness is the shared one
//! in `vault_and_backup_job.rs` and the notification helpers the ones in
//! `vault_notifications.rs`.

use crate::vault_and_backup_job::{create_vault, error_code, router, string_at};
use crate::vault_notifications::{get_notifications, put_notifications, topic_arn};

/// The opening AWS states a refused event with, before the events a vault MAY be
/// notified of.
const SELECT_FROM: &str = "Please select from the following list of notifications ";

/// The wholly fixed sentence AWS states for a topic that is not an ARN.
const TOPIC_INVALID: &str = "Provided SNS topic ARN is invalid";

/// Events the model lists that this suite asserts are among the selectable ones
/// (`smithy_query(query="shape", shape="BackupVaultEvent")`): the first and the
/// last of the set, the recovery-point INDEXING events, and one the issue never
/// cited.
const SELECTABLE_EVENTS: [&str; 6] = [
    "BACKUP_JOB_STARTED",
    "RECOVERY_POINT_INDEX_COMPLETED",
    "RECOVERY_POINT_INDEX_DELETED",
    "RECOVERY_POINT_INDEXING_FAILED",
    "LOG_BACKUP_PENDING",
    "ACCESS_POINT_DISASSOCIATED",
];

/// The event names a refusal lists, read off the sentence it states them in.
fn listed_events(message: &str) -> Vec<String> {
    message
        .strip_prefix(SELECT_FROM)
        .unwrap_or_default()
        .split(", ")
        .filter(|event| !event.is_empty())
        .map(str::to_string)
        .collect()
}

/// An event list carrying a value no vault can be notified of is refused over
/// the events it CAN be notified of, and nothing is configured.
#[tokio::test]
async fn an_unselectable_event_is_refused_over_the_selectable_events() {
    // (case, the event list the write states, the value that is not an event)
    let cases: Vec<(&str, Vec<&str>, &str)> = vec![
        (
            "a value shaped like an indexing event, alone",
            vec!["RECOVERY_POINT_INDEX_STARTED"],
            "RECOVERY_POINT_INDEX_STARTED",
        ),
        (
            "the same value after an event the service lists",
            vec!["BACKUP_JOB_STARTED", "RECOVERY_POINT_INDEX_STARTED"],
            "RECOVERY_POINT_INDEX_STARTED",
        ),
        (
            "a value before an event the service lists",
            vec!["NOT_AN_EVENT", "BACKUP_JOB_COMPLETED"],
            "NOT_AN_EVENT",
        ),
        (
            "the lower-case spelling of an event it lists",
            vec!["backup_job_started"],
            "backup_job_started",
        ),
        (
            "an event name carrying a suffix",
            vec!["BACKUP_JOB_STARTED_V2"],
            "BACKUP_JOB_STARTED_V2",
        ),
        (
            "a value last among three",
            vec!["BACKUP_JOB_STARTED", "COPY_JOB_FAILED", "COPY_JOB_RETRIED"],
            "COPY_JOB_RETRIED",
        ),
    ];

    for (case, events, refused_value) in cases {
        // One router per row, with a vault already carrying a configuration, so
        // the row also shows the refusal replaced nothing.
        let router = router();
        let (status, created) = create_vault(&router, "notified-vault", "{}").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateBackupVault 200, got {status} {created:?}"
        );
        let stored_topic = topic_arn("StoredTopic");
        let (status, configured) = put_notifications(
            &router,
            "notified-vault",
            &stored_topic,
            &["BACKUP_JOB_FAILED"],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the first write to be accepted, got {status} {configured:?}"
        );

        let (status, refused) = put_notifications(
            &router,
            "notified-vault",
            &topic_arn("RefusedTopic"),
            &events,
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "InvalidParameterValueException"),
            "case {case:?}: expected 400 InvalidParameterValueException, got {status} {refused:?}"
        );

        let message = string_at(&refused, "Message");
        assert!(
            message.starts_with(SELECT_FROM),
            "case {case:?}: expected AWS's opening, got {message:?}"
        );
        assert!(
            !message.contains("member") && !message.contains('[') && !message.contains('\''),
            "case {case:?}: the sentence states no member path and no bracketed set, got \
             {message:?}"
        );
        assert!(
            !message.contains(refused_value),
            "case {case:?}: the sentence does not echo the refused value, got {message:?}"
        );

        let listed = listed_events(&message);
        for selectable in SELECTABLE_EVENTS {
            assert!(
                listed.iter().any(|event| event == selectable),
                "case {case:?}: expected {selectable:?} among the selectable events, got {listed:?}"
            );
        }

        // Every event the sentence lists is one a write may state, and the
        // refused request left the stored configuration exactly as it was.
        let (status, read) = get_notifications(&router, "notified-vault").await;
        assert_eq!(
            (
                status,
                string_at(&read, "SNSTopicArn").as_str(),
                read.get("BackupVaultEvents"),
            ),
            (
                200,
                stored_topic.as_str(),
                Some(&serde_json::json!(["BACKUP_JOB_FAILED"])),
            ),
            "case {case:?}: a refused write must configure nothing, got {status} {read:?}"
        );
    }
}

/// Every event a refusal lists is one a write is accepted with, so the sentence
/// names the set a caller may choose from rather than an arbitrary list.
#[tokio::test]
async fn every_event_the_refusal_lists_is_one_a_write_accepts() {
    let router = router();
    let (status, created) = create_vault(&router, "notified-vault", "{}").await;
    assert_eq!(
        status, 200,
        "setup: expected CreateBackupVault 200, got {status} {created:?}"
    );

    let (_status, refused) = put_notifications(
        &router,
        "notified-vault",
        &topic_arn("MyVaultTopic"),
        &["NOT_AN_EVENT"],
    )
    .await;
    let listed = listed_events(&string_at(&refused, "Message"));
    assert!(
        listed.len() > 1,
        "case \"the refusal's list\": expected the selectable events, got {listed:?}"
    );

    let events: Vec<&str> = listed.iter().map(String::as_str).collect();
    let topic = topic_arn("MyVaultTopic");
    let (status, accepted) = put_notifications(&router, "notified-vault", &topic, &events).await;
    assert_eq!(
        status, 200,
        "case \"every listed event at once\": expected the write to be accepted, got {status} \
         {accepted:?}"
    );
    let (status, read) = get_notifications(&router, "notified-vault").await;
    assert_eq!(
        (status, read.get("BackupVaultEvents")),
        (200, Some(&serde_json::json!(events))),
        "case \"every listed event at once\": expected the stored events back, got {status} \
         {read:?}"
    );
}

/// A topic that is not an ARN is refused with one wholly fixed sentence, and the
/// vault keeps the configuration it carried.
#[tokio::test]
async fn a_malformed_topic_is_refused_with_one_fixed_sentence() {
    // One row per way a value can fail to be an ARN.
    let cases: [(&str, &str); 7] = [
        ("the topic name alone", "MyVaultTopic"),
        ("an ARN with too few fields", "arn:aws:sns:us-west-2:000000000000"),
        ("no partition", "arn::sns:us-west-2:000000000000:MyVaultTopic"),
        ("no service", "arn:aws::us-west-2:000000000000:MyVaultTopic"),
        ("no resource", "arn:aws:sns:us-west-2:000000000000:"),
        ("an empty value", ""),
        (
            "a URL rather than an ARN",
            "https://sns.us-west-2.amazonaws.com/MyVaultTopic",
        ),
    ];

    let router = router();
    let (status, created) = create_vault(&router, "notified-vault", "{}").await;
    assert_eq!(
        status, 200,
        "setup: expected CreateBackupVault 200, got {status} {created:?}"
    );
    let stored_topic = topic_arn("StoredTopic");
    let (status, configured) = put_notifications(
        &router,
        "notified-vault",
        &stored_topic,
        &["BACKUP_JOB_FAILED"],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected the first write to be accepted, got {status} {configured:?}"
    );

    for (case, topic) in cases {
        let (status, refused) =
            put_notifications(&router, "notified-vault", topic, &["BACKUP_JOB_FAILED"]).await;
        assert_eq!(
            (
                status,
                error_code(&refused).as_str(),
                string_at(&refused, "Message").as_str(),
            ),
            (400, "InvalidParameterValueException", TOPIC_INVALID),
            "case {case:?} ({topic:?}): expected AWS's fixed sentence, got {status} {refused:?}"
        );
        let (status, read) = get_notifications(&router, "notified-vault").await;
        assert_eq!(
            (status, string_at(&read, "SNSTopicArn").as_str()),
            (200, stored_topic.as_str()),
            "case {case:?}: a refused write must replace nothing, got {status} {read:?}"
        );
    }
}
