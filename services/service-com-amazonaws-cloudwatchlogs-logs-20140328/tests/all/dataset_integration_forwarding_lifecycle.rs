// SPDX-License-Identifier: CC0-1.0

//! What the account's dataset integration FORWARDS as that integration changes, and what the
//! shape of its execution role's grant decides — the two halves of the same rule the suite
//! beside this one (`crate::dataset_integration_forwarding`) checks for one standing
//! integration.
//!
//! RULE: an event `PutLogEvents` stores reaches the account's default dataset exactly while the
//! account HOLDS a dataset integration whose CURRENT execution role is allowed the dataset
//! action on the log group the event was written to, decided over the documents in force on
//! that role; records that were already forwarded are a copy the dataset keeps, so a later
//! change to the integration neither adds nor withdraws any of them.
//!
//! The first test's rows differ along the integration's LIFECYCLE state at the instant of an
//! ingestion — none held yet, held under a role granting one group, repointed by an update to a
//! role granting the other, and retired by a delete — with the same two log groups written at
//! every stage, so each stage is read against both the group its role grants and the group it
//! does not.
//!
//! The second test's rows differ along the FORM of the role's grant: an allow over every
//! resource, an allow over every log group of the Region, an allow over every log group beside
//! an explicit deny on one of them, an allow of a different action altogether, and a role IAM
//! holds no record for at all. The grant naming ONE group, in either of its two published ARN
//! forms, is the sibling suite's row.
//!
//! Nothing here waits on the clock: the forwarding is part of the ingestion, so a query that
//! runs after `PutLogEvents` answered reads what that ingestion wrote.

use serde_json::{json, Value};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend::state::TELEMETRY_MESSAGE_FIELD;

use crate::dataset_integration_forwarding::{
    dataset_integration, execution_role, log_group, log_group_arn, put_event, readback_query,
    role_arn, Emulator, INTEGRATE_ACTION, MILLIS_PER_SECOND, SERVICE_PRINCIPAL,
};
use crate::delivery_role_trust_spellings::trust;
use crate::harness::{now_ms, REGION};

/// The two log groups every row writes into: one the row's role may be granted, one it may not.
const FIRST_GROUP: &str = "/aws/emulator/dataset-integration/lifecycle-first";
const SECOND_GROUP: &str = "/aws/emulator/dataset-integration/lifecycle-second";

/// The one stream inside each group; which stream an event went to is the sibling suite's row.
const STREAM: &str = "app";

/// How wide the window every readback query here covers: the whole second the suite's base
/// instant starts, which holds every event it writes.
const WINDOW_MS: i64 = MILLIS_PER_SECOND;

/// The base instant a test's events are written at: the start of the second the clock is in, so
/// every offset below is inside the one window the readback query covers.
fn base_instant() -> i64 {
    now_ms() / MILLIS_PER_SECOND * MILLIS_PER_SECOND
}

/// The messages the dataset holds for `group` in the window `base` starts, in the order the
/// records carry their instants.
///
/// The window is the caller's, taken once before the first write: a window read off the clock
/// again at read time would be a different one whenever the second turned over in between.
async fn forwarded_messages(
    aws: &Emulator,
    case: &str,
    session: &str,
    group: &str,
    base: i64,
) -> Vec<String> {
    aws.rows_of(case, session, &readback_query(group, base, base + WINDOW_MS))
        .await
        .iter()
        .map(|row| {
            row.get(TELEMETRY_MESSAGE_FIELD)
                .cloned()
                .unwrap_or_default()
        })
        .collect()
}

/// Write the execution role `name` through IAM's own API, trusted by this service and carrying
/// `statements` as its inline policy, and answer its ARN.
///
/// The sibling suite's `execution_role` writes the one document that allows the dataset action on
/// named resources; a row here states the whole statement list, which is what lets it span a
/// deny, a wildcard and another action.
async fn role_with_statements(
    aws: &Emulator,
    case: &str,
    name: &str,
    statements: &Value,
) -> String {
    aws.iam_ok(
        case,
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            (
                "AssumeRolePolicyDocument",
                trust(
                    "Allow",
                    "sts:AssumeRole",
                    &format!("\"{SERVICE_PRINCIPAL}\""),
                    "",
                ),
            ),
        ],
    )
    .await;
    aws.iam_ok(
        case,
        "PutRolePolicy",
        &[
            ("RoleName", name.to_string()),
            ("PolicyName", "dataset-integration".to_string()),
            (
                "PolicyDocument",
                json!({"Version": "2012-10-17", "Statement": statements}).to_string(),
            ),
        ],
    )
    .await;
    role_arn(name)
}

/// One stage of the lifecycle: what a failing assertion calls it, the offset in milliseconds from
/// the base instant the stage's two events are written at, and whether each group's event is
/// expected in the dataset afterwards.
struct Stage {
    case: &'static str,
    offset_ms: i64,
    first_forwarded: bool,
    second_forwarded: bool,
}

/// The message the stage `case` writes into `group`, which is what a readback compares.
fn message(case: &str, group: &str) -> String {
    let named = if group == FIRST_GROUP { "first" } else { "second" };
    format!("event {case} {named}")
}

#[tokio::test]
async fn forwarding_follows_the_accounts_current_dataset_integration() {
    let aws = Emulator::new();
    let setup = "the account's integration";
    log_group(&aws, setup, FIRST_GROUP, &[STREAM]).await;
    log_group(&aws, setup, SECOND_GROUP, &[STREAM]).await;
    let first_role = execution_role(
        &aws,
        setup,
        "DatasetIntegrationLifecycleFirst",
        &[log_group_arn(FIRST_GROUP, true)],
    )
    .await;
    let second_role = execution_role(
        &aws,
        setup,
        "DatasetIntegrationLifecycleSecond",
        &[log_group_arn(SECOND_GROUP, true)],
    )
    .await;

    // Rows differ along the integration's state at the instant of the ingestion. Each stage's
    // two events carry their own instant, so the readback below reports them in the order they
    // were written whatever the stage did.
    let stages: &[Stage] = &[
        Stage {
            case: "before any integration exists",
            offset_ms: 0,
            first_forwarded: false,
            second_forwarded: false,
        },
        Stage {
            case: "under a role granting the first group",
            offset_ms: 10,
            first_forwarded: true,
            second_forwarded: false,
        },
        Stage {
            case: "after an update repoints the integration at a role granting the second group",
            offset_ms: 20,
            first_forwarded: false,
            second_forwarded: true,
        },
        Stage {
            case: "after a delete retires the integration",
            offset_ms: 30,
            first_forwarded: false,
            second_forwarded: false,
        },
    ];

    let base = base_instant();
    let mut integration_arn = String::new();
    for (index, stage) in stages.iter().enumerate() {
        match index {
            // The account holds nothing yet: the first stage writes before any create.
            0 => {}
            1 => integration_arn = dataset_integration(&aws, stage.case, &first_role).await,
            2 => {
                let (status, updated) = aws
                    .observability_admin(
                        "UpdateDatasetIntegration",
                        &json!({"Arn": integration_arn, "RoleArn": second_role}),
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {:?}: the update must succeed, got {status} {updated}",
                    stage.case
                );
                assert_eq!(
                    updated["RoleArn"].as_str(),
                    Some(second_role.as_str()),
                    "case {:?}: the update answers the role it now holds, got {updated}",
                    stage.case
                );
            }
            _ => {
                let (status, deleted) = aws
                    .observability_admin(
                        "DeleteDatasetIntegration",
                        &json!({"Arn": integration_arn}),
                    )
                    .await;
                // The delete's own success status, which its model declares as a body-less 204.
                assert_eq!(
                    status, 204,
                    "case {:?}: the delete must succeed, got {status} {deleted}",
                    stage.case
                );
                let (status, read) = aws
                    .observability_admin(
                        "GetDatasetIntegration",
                        &json!({"Arn": integration_arn}),
                    )
                    .await;
                assert_eq!(
                    status, 404,
                    "case {:?}: the retired integration is gone, got {status} {read}",
                    stage.case
                );
            }
        }
        put_event(
            &aws,
            stage.case,
            FIRST_GROUP,
            STREAM,
            base + stage.offset_ms,
            &message(stage.case, FIRST_GROUP),
        )
        .await;
        put_event(
            &aws,
            stage.case,
            SECOND_GROUP,
            STREAM,
            base + stage.offset_ms + 1,
            &message(stage.case, SECOND_GROUP),
        )
        .await;
    }

    // One read per group AFTER the whole lifecycle ran: what it reports is every event the
    // integration forwarded while it was in force, and nothing the stages around it wrote — so
    // it is also what shows a record the dataset already held outliving the update and the
    // delete that came after it.
    let session = aws.query_session().await;
    for (group, expected) in [
        (
            FIRST_GROUP,
            stages
                .iter()
                .filter(|stage| stage.first_forwarded)
                .map(|stage| message(stage.case, FIRST_GROUP))
                .collect::<Vec<String>>(),
        ),
        (
            SECOND_GROUP,
            stages
                .iter()
                .filter(|stage| stage.second_forwarded)
                .map(|stage| message(stage.case, SECOND_GROUP))
                .collect::<Vec<String>>(),
        ),
    ] {
        let case = format!("every stage, read back for {group}");
        let read = forwarded_messages(&aws, &case, &session, group, base).await;
        assert_eq!(
            read, expected,
            "case {case:?}: expected {expected:?} in the dataset, got {read:?}"
        );
    }
}

/// One row of the grant-form table: what a failing assertion calls it, the statements IAM holds
/// for the integration's execution role (`None` for a role IAM holds no record for at all), and
/// whether each group's ingestion is expected in the dataset.
struct GrantForm {
    case: &'static str,
    statements: Option<Value>,
    first_forwarded: bool,
    second_forwarded: bool,
}

#[tokio::test]
async fn the_form_of_the_roles_grant_decides_which_group_is_forwarded() {
    // Rows differ along the FORM of the grant the integration's execution role carries. The
    // resource wildcards are IAM's own two (`*` for any run, `?` for one character), so a
    // document may name every log group of the Region without naming one.
    let every_log_group = format!(
        "arn:aws:logs:{REGION}:{}:log-group:*",
        engine::emulator_account_id()
    );
    let rows: Vec<GrantForm> = vec![
        GrantForm {
            case: "an allow over every resource",
            statements: Some(json!([
                {"Effect": "Allow", "Action": INTEGRATE_ACTION, "Resource": "*"},
            ])),
            first_forwarded: true,
            second_forwarded: true,
        },
        GrantForm {
            case: "an allow over every log group of the Region",
            statements: Some(json!([
                {"Effect": "Allow", "Action": INTEGRATE_ACTION, "Resource": every_log_group},
            ])),
            first_forwarded: true,
            second_forwarded: true,
        },
        GrantForm {
            case: "an allow over every log group beside an explicit deny on the first",
            statements: Some(json!([
                {"Effect": "Allow", "Action": INTEGRATE_ACTION, "Resource": "*"},
                {
                    "Effect": "Deny",
                    "Action": INTEGRATE_ACTION,
                    "Resource": [
                        log_group_arn(FIRST_GROUP, false),
                        log_group_arn(FIRST_GROUP, true),
                    ],
                },
            ])),
            first_forwarded: false,
            second_forwarded: true,
        },
        GrantForm {
            case: "an allow of another action over every resource",
            statements: Some(json!([
                {"Effect": "Allow", "Action": "logs:PutLogEvents", "Resource": "*"},
            ])),
            first_forwarded: false,
            second_forwarded: false,
        },
        GrantForm {
            case: "a role IAM holds no record for",
            statements: None,
            first_forwarded: false,
            second_forwarded: false,
        },
    ];

    for row in &rows {
        let aws = Emulator::new();
        log_group(&aws, row.case, FIRST_GROUP, &[STREAM]).await;
        log_group(&aws, row.case, SECOND_GROUP, &[STREAM]).await;
        let role = match &row.statements {
            Some(statements) => {
                role_with_statements(&aws, row.case, "DatasetIntegrationGrantForm", statements)
                    .await
            }
            None => role_arn("DatasetIntegrationRoleIamDoesNotHold"),
        };
        dataset_integration(&aws, row.case, &role).await;

        let base = base_instant();
        let first_message = message(row.case, FIRST_GROUP);
        let second_message = message(row.case, SECOND_GROUP);
        put_event(&aws, row.case, FIRST_GROUP, STREAM, base, &first_message).await;
        put_event(
            &aws,
            row.case,
            SECOND_GROUP,
            STREAM,
            base + 1,
            &second_message,
        )
        .await;

        let session = aws.query_session().await;
        for (group, message, forwarded) in [
            (FIRST_GROUP, &first_message, row.first_forwarded),
            (SECOND_GROUP, &second_message, row.second_forwarded),
        ] {
            let case = format!("{}, read back for {group}", row.case);
            let expected: Vec<String> = if forwarded {
                vec![message.clone()]
            } else {
                Vec::new()
            };
            let read = forwarded_messages(&aws, &case, &session, group, base).await;
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?} in the dataset, got {read:?}"
            );
        }
    }
}
