// SPDX-License-Identifier: CC0-1.0

//! WHAT a restore-metadata refusal SAYS about the keys a `StartRestoreJob` left out.
//!
//! The RULE under test: the refusal of a start whose `Metadata` omits a key the resource
//! type's restore requires is worded by the validation that took it — AWS Backup's own
//! required-key check names every omitted key, lower-cased, inside the one fixed sentence
//! "Invalid restore metadata. Required metadata key(s) '<keys>' are missing." and nothing
//! else (no resource type, no recovery point), while a resource type whose restore validates
//! its own metadata states that validation's own sentence and frame. The class is the same
//! either way: HTTP 400 `InvalidParameterValueException`, with nothing persisted.
//!
//! The table spans what the rule generalises over: WHICH key of a two-key type is missing,
//! how MANY are missing at once, the key carried empty rather than absent, the key carried in
//! another casing (accepted, since the metadata of a recovery point is reported in the
//! spelling the owning service uses), whether the start names the `ResourceType` itself or
//! leaves the point's own type to decide, and a type that words the refusal the other way.
//!
//! Every case drives real HTTP through the router; the harness is the shared one in
//! `vault_and_backup_job.rs`, with the engine-keeping router of `recovery_point_deletion.rs`
//! so a case can see that a refused start wrote nothing. The message itself is asserted
//! WHOLE: it is the only place the service states which key a client has to add.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::recovery_point_deletion::{completed_point, router_with_engine};
use crate::restore_job::stored_restore_jobs;
use crate::vault_and_backup_job::{call, create_vault, error_code, string_at, ACCOUNT, REGION};

/// The vault every recovery point of this suite is backed up into.
const VAULT: &str = "restore-metadata-wording";

/// One row: what resource the point was taken of, what the start names as its type and
/// carries as its metadata, and the message the service answers with (`None` for a start it
/// accepts).
struct Case {
    name: &'static str,
    /// The protected resource the recovery point is taken of, which is what gives the point
    /// its own resource type.
    resource: &'static str,
    /// The `ResourceType` the start names, or `None` to leave the point's own type to decide.
    resource_type: Option<&'static str>,
    /// The `Metadata` the start carries.
    metadata: Value,
    /// What the service answers it.
    expected: Expected,
}

/// What a row expects of the start it makes.
enum Expected {
    /// The start is accepted and answers with the job it stored.
    Accepted,
    /// The start is refused, and this is the WHOLE message it is refused with.
    Refused(&'static str),
    /// The start is refused by the resource type's OWN restore validation, whose message
    /// names the type and the recovery point it was validating, so the row cannot write it
    /// out as fixed text.
    RefusedByTheTypesOwnValidation,
}

/// A stack the recovery points of this suite are taken of. Nothing holds it — a backup of a
/// resource whose owning service answers nothing is taken all the same — so what matters here
/// is the resource TYPE its ARN gives the point.
const STACK: &str = "stack/restore-wording/0123";

/// A table, for the row whose type words the refusal the other way.
const TABLE: &str = "table/orders";

/// The table.
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "a template restore carrying no change set",
            resource: STACK,
            resource_type: Some("CloudFormation"),
            metadata: json!({"StackName": "restored-stack"}),
            expected: Expected::Refused(
                "Invalid restore metadata. Required metadata key(s) 'changesetname' are missing.",
            ),
        },
        Case {
            name: "a template restore carrying no stack",
            resource: STACK,
            resource_type: Some("CloudFormation"),
            metadata: json!({"ChangeSetName": "restored-change-set"}),
            expected: Expected::Refused(
                "Invalid restore metadata. Required metadata key(s) 'stackname' are missing.",
            ),
        },
        Case {
            name: "a template restore carrying neither, the type left to the point",
            resource: STACK,
            resource_type: None,
            metadata: json!({"NotARealKey": "x"}),
            expected: Expected::Refused(
                "Invalid restore metadata. Required metadata key(s) 'changesetname, stackname' \
                 are missing.",
            ),
        },
        Case {
            name: "a template restore carrying no metadata at all",
            resource: STACK,
            resource_type: Some("CloudFormation"),
            metadata: json!({}),
            expected: Expected::Refused(
                "Invalid restore metadata. Required metadata key(s) 'changesetname, stackname' \
                 are missing.",
            ),
        },
        Case {
            name: "a template restore whose change set name is empty",
            resource: STACK,
            resource_type: Some("CloudFormation"),
            metadata: json!({"StackName": "restored-stack", "ChangeSetName": ""}),
            expected: Expected::Refused(
                "Invalid restore metadata. Required metadata key(s) 'changesetname' are missing.",
            ),
        },
        Case {
            name: "a template restore carrying both keys",
            resource: STACK,
            resource_type: Some("CloudFormation"),
            metadata: json!({"StackName": "restored-stack", "ChangeSetName": "restored-set"}),
            expected: Expected::Accepted,
        },
        Case {
            name: "a template restore carrying both keys in another casing",
            resource: STACK,
            resource_type: Some("CloudFormation"),
            metadata: json!({"stackname": "restored-stack", "changesetname": "restored-set"}),
            expected: Expected::Accepted,
        },
        Case {
            name: "a table restore, whose type words the refusal its own way",
            resource: TABLE,
            resource_type: Some("DynamoDB"),
            metadata: json!({"NotARealKey": "x"}),
            expected: Expected::RefusedByTheTypesOwnValidation,
        },
    ]
}

/// The role a restore would run as.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole")
}

/// `PUT /restore-jobs`, as the model binds the start.
async fn start_restore(
    router: &MultiServiceRouter,
    recovery_point_arn: &str,
    resource_type: Option<&str>,
    metadata: &Value,
) -> (u16, Value) {
    let mut body = json!({
        "RecoveryPointArn": recovery_point_arn,
        "Metadata": metadata,
        "IamRoleArn": role_arn(),
    });
    if let Some(resource_type) = resource_type {
        body["ResourceType"] = json!(resource_type);
    }
    call(router, "PUT", "/restore-jobs", Some(&body.to_string())).await
}

/// The ARN of the protected resource a row is taken of.
fn resource_arn(resource: &str) -> String {
    let service = match resource.starts_with("table/") {
        true => "dynamodb",
        false => "cloudformation",
    };
    format!("arn:aws:{service}:{REGION}:{ACCOUNT}:{resource}")
}

/// RULE: a refused start states, as the whole of its message, the keys the request left out —
/// lower-cased, in the one fixed sentence AWS Backup's required-key check words — and persists
/// no restore job; a start carrying them is accepted.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refused_start_names_the_metadata_keys_the_request_left_out() {
    for case in cases() {
        let (router, engine) = router_with_engine();
        let (status, created) = create_vault(&router, VAULT, "{}").await;
        assert_eq!(
            status, 200,
            "case {:?}: setup CreateBackupVault should succeed, got {status} {created:?}",
            case.name
        );
        let point = completed_point(&router, VAULT, &resource_arn(case.resource)).await;

        let (status, answered) =
            start_restore(&router, &point, case.resource_type, &case.metadata).await;
        match case.expected {
            Expected::Accepted => {
                assert_eq!(
                    (status, error_code(&answered).as_str()),
                    (200, "<none>"),
                    "case {:?}: expected the start to be accepted, got {status} {answered:?}",
                    case.name
                );
                assert!(
                    !string_at(&answered, "RestoreJobId").is_empty(),
                    "case {:?}: an accepted start answers with the job it stored, got \
                     {answered:?}",
                    case.name
                );
            }
            Expected::Refused(_) | Expected::RefusedByTheTypesOwnValidation => {
                let expected = match case.expected {
                    Expected::Refused(message) => message.to_string(),
                    _ => format!(
                        "Invalid restore metadata. Target table name must be provided with \
                         restore metadata. Restore metadata validation failed for DynamoDB with \
                         recoveryPoint {point}."
                    ),
                };
                assert_eq!(
                    (
                        status,
                        error_code(&answered).as_str(),
                        string_at(&answered, "Message").as_str()
                    ),
                    (400, "InvalidParameterValueException", expected.as_str()),
                    "case {:?}: expected the restore-metadata refusal, got {status} {answered:?}",
                    case.name
                );
                assert_eq!(
                    stored_restore_jobs(&engine),
                    0,
                    "case {:?}: a refused start must persist no restore job",
                    case.name
                );
            }
        }
    }
}
