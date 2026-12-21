// SPDX-License-Identifier: CC0-1.0

//! The tag keys AWS keeps for itself: a call that asks this service to store one
//! is refused, and nothing it would have created exists afterwards.
//!
//! The rules under test:
//!
//! * a tag key in the `aws:` namespace is ASSIGNED BY AWS, so a caller may not
//!   state one: a create carrying such a key is refused 400
//!   `InvalidParameterValueException` and stores neither the resource nor the
//!   tag, and the name it asked for stays free;
//! * the refusal states which resource's tags it was refused for, the account the
//!   call was made in and where the tagging rules are published;
//! * the namespace is AWS's however the prefix is CASED, while a key that merely
//!   contains `aws:` later on is a caller's own key and is stored;
//! * the rule is the SERVICE's rather than one operation's: every call of this
//!   service that stores caller-stated tags applies it — the audit-framework
//!   create the recording cited, the three vault creates, the backup-plan and
//!   report-plan creates, the restore-testing-plan, legal-hold and
//!   tiering-configuration creates, the tags a backup job assigns to the recovery
//!   point it writes, and the tagging call itself;
//! * the SENTENCE depends on who validated the tags: AWS Backup states the
//!   tag-key rule itself, while the audit framework's create is validated by
//!   Backup Audit Manager, which states which framework's tags were refused, the
//!   account the call was made in and where the tagging rules are published;
//! * a backup job's recovery-point tags are held to the per-resource tag ceiling
//!   every other tag set of this service is (`state::MAX_TAGS_PER_RESOURCE`, the
//!   ceiling the tagging call applies), so a job cannot write a point carrying
//!   more tags than a tagging call may put on it.
//!
//! Every case drives real HTTP through the router; the harness is the shared one
//! in `vault_and_backup_job.rs`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backup_cryocontrollerusermanager::state::MAX_TAGS_PER_RESOURCE;

use crate::framework::{create_framework, describe_framework, text};
use crate::report_plan::{describe_plan, minimal_body, REPORT_TEMPLATES};
use crate::resource_tags::{list_tags, tag_resource};
use crate::restore_testing_plan::minimal_plan;
use crate::tiering_configuration::{create_body as tiering_body, selection as tiering_selection_of};
use crate::vault_and_backup_job::{
    call, create_vault, error_code, router, vault_arn, ACCOUNT, REGION,
};

/// The one tiering selection a row of this suite states: every resource of the
/// one type a tiering configuration may name, transitioning after a day count
/// inside the span the model declares.
fn tiering_selection() -> Value {
    tiering_selection_of(json!(["*"]), 90)
}

/// Where the tagging rules a refused key breaks are published, as Backup Audit
/// Manager's refusal points the caller at them.
const TAGGING_RULES_URL: &str = "https://docs.aws.amazon.com/general/latest/gr/aws_tagging.html";

/// How AWS states the tag-key rule itself — wholly fixed text, naming the
/// reserved prefix and nothing of the request.
const RESERVED_PREFIX_REFUSAL: &str =
    "Invalid tag key, tag keys must not contain reserved prefix \"aws:\"";

/// How Backup Audit Manager words the same refusal for an audit framework's
/// create: fixed text around the framework the tags were for and the account the
/// call was made in.
fn invalid_tags_message(name: &str) -> String {
    format!("Invalid tags for framework {name} on account {ACCOUNT}. Learn more ({TAGGING_RULES_URL}).")
}

/// The one control an audit framework in this suite is created with.
fn framework_controls() -> Value {
    json!([{"ControlName": "BACKUP_RECOVERY_POINT_ENCRYPTED"}])
}

/// `CreateFramework` carrying `tags`.
async fn create_framework_tagged(
    router: &MultiServiceRouter,
    name: &str,
    tags: Value,
) -> (u16, Value) {
    create_framework(
        router,
        &json!({
            "FrameworkName": name,
            "FrameworkControls": framework_controls(),
            "FrameworkTags": tags,
        }),
    )
    .await
}

/// The tag-key spellings the table walks: (case, the key, whether AWS keeps it
/// for itself).
///
/// The rows differ in the CASE of the prefix and in where the prefix sits, which
/// is what the rule generalises over.
fn key_cases() -> Vec<(&'static str, &'static str, bool)> {
    vec![
        ("a caller's own key", "sim2real", false),
        ("a key naming aws without the colon", "awsteam", false),
        ("the prefix later in the key", "team:aws:owner", false),
        ("a key the prefix is a suffix of", "my-aws:", false),
        ("the reserved namespace", "aws:team", true),
        ("the upper-case spelling", "AWS:team", true),
        ("a mixed-case spelling", "Aws:Team", true),
        ("an AWS-assigned key", "aws:cloudformation:stack-name", true),
        ("the namespace with nothing after it", "aws:", true),
    ]
}

/// A create carrying a reserved key is refused and stores nothing; a create
/// carrying a key AWS does not keep for itself is accepted and reads that key
/// back.
#[tokio::test]
async fn a_reserved_tag_key_is_refused_and_every_other_key_is_stored() {
    for (case, key, reserved) in key_cases() {
        // One router per row: the row's account holds only what the row stored.
        let router = router();
        let name = "TaggedFramework";
        let (status, answer) =
            create_framework_tagged(&router, name, json!({key: "stated-by-the-caller"})).await;

        if reserved {
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "InvalidParameterValueException"),
                "case {case:?} ({key:?}): expected 400 InvalidParameterValueException, got \
                 {status} {answer:?}"
            );
            assert_eq!(
                text(&answer, "Message"),
                invalid_tags_message(name),
                "case {case:?} ({key:?}): expected Backup Audit Manager's invalid-tags sentence, \
                 got {answer:?}"
            );

            // Nothing was created, so the name is still free for a create whose
            // tags are the caller's own.
            let (status, missing) = describe_framework(&router, name).await;
            assert_eq!(
                (status, error_code(&missing).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case:?}: a refused create must store nothing, got {status} {missing:?}"
            );
            let (status, accepted) =
                create_framework_tagged(&router, name, json!({"sim2real": "kept"})).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the refused name must stay free, got {status} {accepted:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?} ({key:?}): expected the create to be accepted, got {status} \
                 {answer:?}"
            );
            let (status, tags) = list_tags(&router, &text(&answer, "FrameworkArn"), "").await;
            assert_eq!(
                (status, tags.get("Tags")),
                (200, Some(&json!({key: "stated-by-the-caller"}))),
                "case {case:?} ({key:?}): expected the stated tag back, got {status} {tags:?}"
            );
        }
    }
}

/// Which call a row drives, and the sentence its refusal must state.
struct TaggedCall {
    /// What the row is about.
    case: &'static str,
    /// The identifier the row's resource is created under.
    name: &'static str,
    /// The sentence the refusal states: the tag-key rule for every call AWS
    /// Backup validates itself, and Backup Audit Manager's own sentence for the
    /// audit framework's create.
    refusal: String,
}

/// The calls of this service that store caller-stated tags.
fn tagged_calls() -> Vec<TaggedCall> {
    vec![
        TaggedCall {
            case: "CreateFramework",
            name: "TaggedFramework",
            refusal: invalid_tags_message("TaggedFramework"),
        },
        TaggedCall {
            case: "CreateBackupVault",
            name: "tagged-vault",
            refusal: RESERVED_PREFIX_REFUSAL.to_string(),
        },
        TaggedCall {
            case: "CreateBackupPlan",
            name: "tagged-plan",
            refusal: RESERVED_PREFIX_REFUSAL.to_string(),
        },
        TaggedCall {
            case: "CreateReportPlan",
            name: "tagged_report_plan",
            refusal: RESERVED_PREFIX_REFUSAL.to_string(),
        },
        TaggedCall {
            case: "CreateLegalHold",
            name: "a tagged hold",
            refusal: RESERVED_PREFIX_REFUSAL.to_string(),
        },
        TaggedCall {
            case: "CreateRestoreTestingPlan",
            name: "tagged_drill",
            refusal: RESERVED_PREFIX_REFUSAL.to_string(),
        },
        TaggedCall {
            case: "CreateTieringConfiguration",
            name: "tagged_tiers",
            refusal: RESERVED_PREFIX_REFUSAL.to_string(),
        },
        TaggedCall {
            case: "StartBackupJob",
            name: "a-target-vault",
            refusal: RESERVED_PREFIX_REFUSAL.to_string(),
        },
    ]
}

/// Drive `row`'s call with `tags`.
async fn drive(router: &MultiServiceRouter, row: &TaggedCall, tags: Value) -> (u16, Value) {
    let name = row.name;
    match row.case {
        "CreateFramework" => create_framework_tagged(router, name, tags).await,
        "CreateBackupVault" => {
            create_vault(router, name, &json!({"BackupVaultTags": tags}).to_string()).await
        }
        "CreateBackupPlan" => {
            call(
                router,
                "PUT",
                "/backup/plans",
                Some(
                    &json!({
                        "BackupPlan": {
                            "BackupPlanName": name,
                            "Rules": [{
                                "RuleName": "nightly",
                                "TargetBackupVaultName": "a-target-vault",
                            }],
                        },
                        "BackupPlanTags": tags,
                    })
                    .to_string(),
                ),
            )
            .await
        }
        "CreateReportPlan" => {
            let mut body = minimal_body(name, REPORT_TEMPLATES[0]);
            body["ReportPlanTags"] = tags;
            call(router, "POST", "/audit/report-plans", Some(&body.to_string())).await
        }
        "CreateLegalHold" => {
            call(
                router,
                "POST",
                "/legal-holds",
                Some(
                    &json!({
                        "Title": name,
                        "Description": "a hold carrying tags",
                        "RecoveryPointSelection": {"VaultNames": ["a-target-vault"]},
                        "Tags": tags,
                    })
                    .to_string(),
                ),
            )
            .await
        }
        "CreateRestoreTestingPlan" => {
            call(
                router,
                "PUT",
                "/restore-testing/plans",
                Some(
                    &json!({
                        "RestoreTestingPlan": minimal_plan(name),
                        "Tags": tags,
                    })
                    .to_string(),
                ),
            )
            .await
        }
        "CreateTieringConfiguration" => {
            let mut body = tiering_body(name, "a-target-vault", json!([tiering_selection()]));
            body["TieringConfigurationTags"] = tags;
            call(
                router,
                "PUT",
                "/tiering-configurations",
                Some(&body.to_string()),
            )
            .await
        }
        "StartBackupJob" => {
            call(
                router,
                "PUT",
                "/backup-jobs",
                Some(
                    &json!({
                        "BackupVaultName": name,
                        "ResourceArn": format!(
                            "arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/a-tagged-table"
                        ),
                        "IamRoleArn": format!(
                            "arn:aws:iam::{ACCOUNT}:role/service-role/\
                             AWSBackupDefaultServiceRole"
                        ),
                        "RecoveryPointTags": tags,
                    })
                    .to_string(),
                ),
            )
            .await
        }
        other => panic!("case {other:?}: this suite drives no such call"),
    }
}

/// EVERY call of this service that stores caller-stated tags refuses a reserved
/// key the same way, and accepts the caller's own keys.
#[tokio::test]
async fn every_tag_storing_call_refuses_the_reserved_namespace() {
    for row in tagged_calls() {
        // One router per row, with the vault a plan or a configuration targets
        // already there, so the only thing a row's refusal can be about is its
        // tags.
        let router = router();
        let (status, created) = create_vault(&router, "a-target-vault", "{}").await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the target vault to be created, got {status} {created:?}",
            row.case
        );

        let (status, refused) = drive(&router, &row, json!({"aws:assigned": "by-aws"})).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "InvalidParameterValueException"),
            "case {:?}: expected 400 InvalidParameterValueException, got {status} {refused:?}",
            row.case
        );
        assert_eq!(
            text(&refused, "Message"),
            row.refusal,
            "case {:?}: expected AWS's sentence for a reserved tag key, got {refused:?}",
            row.case
        );

        // The same call with the caller's own key is accepted, so the refusal is
        // about the namespace and not about the call. Each create answers its own
        // modelled success status, so what is asserted is that it SUCCEEDED.
        let (status, accepted) = drive(&router, &row, json!({"sim2real": "kept"})).await;
        assert!(
            (200..300).contains(&status),
            "case {:?}: expected the same call with a legal key to be accepted, got {status} \
             {accepted:?}",
            row.case
        );
    }
}

/// A backup job's recovery-point tags are held to the SAME per-resource ceiling
/// every other tag set of this service is: the ceiling itself is accepted and one
/// key past it is refused as the quota breach it is, with no job started.
#[tokio::test]
async fn a_job_start_keeps_the_per_resource_tag_ceiling() {
    let router = router();
    let (status, created) = create_vault(&router, "a-target-vault", "{}").await;
    assert_eq!(
        status, 200,
        "setup: expected CreateBackupVault 200, got {status} {created:?}"
    );

    // (case, how many tags the job states, is it refused?)
    for (case, count, refused) in [
        ("one tag", 1, false),
        ("one below the ceiling", MAX_TAGS_PER_RESOURCE - 1, false),
        ("exactly the ceiling", MAX_TAGS_PER_RESOURCE, false),
        ("one key past the ceiling", MAX_TAGS_PER_RESOURCE + 1, true),
        ("far past the ceiling", MAX_TAGS_PER_RESOURCE + 10, true),
    ] {
        let tags: serde_json::Map<String, Value> = (0..count)
            .map(|index| (format!("key-{index}"), json!("kept")))
            .collect();
        let (status, answer) = drive(
            &router,
            &TaggedCall {
                case: "StartBackupJob",
                name: "a-target-vault",
                refusal: RESERVED_PREFIX_REFUSAL.to_string(),
            },
            Value::Object(tags),
        )
        .await;
        if refused {
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "LimitExceededException"),
                "case {case:?} ({count} tags): expected the quota refusal, got {status} {answer:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?} ({count} tags): expected StartBackupJob 200, got {status} \
                 {answer:?}"
            );
        }
    }
}

/// The tagging call applies the same rule to the resource it addresses by ARN:
/// a reserved key is refused and the resource keeps exactly the tags it carried.
#[tokio::test]
async fn the_tagging_call_refuses_a_reserved_key_and_writes_nothing() {
    let router = router();
    let (status, created) = create_vault(
        &router,
        "tagged-vault",
        &json!({"BackupVaultTags": {"sim2real": "kept"}}).to_string(),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateBackupVault 200, got {status} {created:?}"
    );
    let arn = vault_arn(REGION, "tagged-vault");

    for (case, key) in [
        ("the reserved namespace", "aws:assigned"),
        ("the upper-case spelling", "AWS:assigned"),
    ] {
        let (status, refused) = tag_resource(&router, &arn, json!({key: "by-aws"})).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "InvalidParameterValueException"),
            "case {case:?}: expected 400 InvalidParameterValueException, got {status} {refused:?}"
        );
        assert_eq!(
            text(&refused, "Message"),
            RESERVED_PREFIX_REFUSAL,
            "case {case:?}: expected AWS's tag-key sentence, got {refused:?}"
        );

        let (status, tags) = list_tags(&router, &arn, "").await;
        assert_eq!(
            (status, tags.get("Tags")),
            (200, Some(&json!({"sim2real": "kept"}))),
            "case {case:?}: a refused tagging call must write nothing, got {status} {tags:?}"
        );
    }

    // A key the caller owns is written, so the refusal is about the namespace.
    let (status, written) = tag_resource(&router, &arn, json!({"owner": "ops"})).await;
    assert_eq!(
        status, 200,
        "case \"a key of the caller's own\": expected TagResource 200, got {status} {written:?}"
    );
    let (status, tags) = list_tags(&router, &arn, "").await;
    assert_eq!(
        (status, tags.get("Tags")),
        (200, Some(&json!({"owner": "ops", "sim2real": "kept"}))),
        "case \"a key of the caller's own\": expected both tags, got {status} {tags:?}"
    );
}

/// A report plan refused for its tags stores nothing either: the read of its
/// name is the refusal a name that was never created gets.
#[tokio::test]
async fn a_report_plan_refused_for_its_tags_is_not_stored() {
    let router = router();
    let name = "tagged_report_plan";
    let mut body = minimal_body(name, REPORT_TEMPLATES[0]);
    body["ReportPlanTags"] = json!({"aws:assigned": "by-aws"});
    let (status, refused) = call(&router, "POST", "/audit/report-plans", Some(&body.to_string())).await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "InvalidParameterValueException"),
        "case \"a report plan carrying a reserved key\": expected the refusal, got {status} \
         {refused:?}"
    );

    let (status, missing) = describe_plan(&router, name).await;
    assert_eq!(
        (status, error_code(&missing).as_str()),
        (400, "ResourceNotFoundException"),
        "case \"a report plan carrying a reserved key\": nothing must be stored, got {status} \
         {missing:?}"
    );
}
