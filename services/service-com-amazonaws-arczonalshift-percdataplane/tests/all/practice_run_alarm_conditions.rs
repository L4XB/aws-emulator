// SPDX-License-Identifier: CC0-1.0

//! The ALARM a practice run's control condition names, driven end to end over the wire.
//!
//! RULE: a practice run configuration names the alarms ARC evaluates for a resource
//! (`ControlCondition.alarmIdentifier`: "The Amazon Resource Name (ARN) for an Amazon
//! CloudWatch alarm that you specify as a control condition for a practice run"), so every
//! write of one RESOLVES each condition against the plane that owns the alarm and is
//! refused 400 `ValidationException`, with nothing stored, when a condition names no alarm
//! ARC can evaluate: a `type` outside the one alarm source ARC resolves against leaves the
//! identifier with no resolver at all (`InvalidResourceIdentifier`, "Invalid resource
//! identifier."), and an identifier of that source CloudWatch holds no alarm for is an
//! invalid alarm condition (`InvalidAlarmCondition`). A write whose every condition
//! resolves is stored and reads back.
//!
//! The alarms belong to CloudWatch, not to ARC, so this suite mounts both services on ONE
//! shared engine — the way the router mounts them — and creates every alarm through
//! CloudWatch's own front door (`PutMetricAlarm`), never by reaching into a store.
//!
//! The rows differ along what the rule generalises over: WHICH list the condition sits in
//! (outcome, blocking), WHICH position in it, how many conditions the list holds, which of
//! them resolves, the form the identifier takes (an alarm ARN, an alarm name), the `type`
//! the condition carries, and WHICH operation writes the configuration (the create and the
//! change).

use serde_json::{json, Value};

use service_com_amazonaws_arczonalshift_percdataplane::state::{
    INVALID_ALARM_CONDITION_MESSAGE, INVALID_ALARM_CONDITION_REASON,
    INVALID_CONDITION_IDENTIFIER_MESSAGE, INVALID_CONDITION_IDENTIFIER_REASON,
};
use smithy_server_runtime::MultiServiceRouter;

use super::practice_run_alarm_blockers::{emulator_with_cloudwatch, given_alarm};
use super::practice_run_configuration::{alarm_arn, get_managed_resource};
use super::registered_managed_resources::register;
use super::zonal_shift_lifecycle::{call, encoded, error_code};

/// The Availability Zones every resource under test is deployed in.
const ZONES: &[&str] = &["use1-az1", "use1-az2"];

/// One control condition, as a request writes one.
fn condition(condition_type: &str, alarm_identifier: &str) -> Value {
    json!({ "type": condition_type, "alarmIdentifier": alarm_identifier })
}

/// `CreatePracticeRunConfiguration` over the wire, with the members the row names.
async fn create(router: &MultiServiceRouter, resource: &str, members: &[(&str, Value)]) -> (u16, Value) {
    let mut body = serde_json::Map::new();
    body.insert("resourceIdentifier".to_string(), json!(resource));
    for (member, value) in members {
        body.insert((*member).to_string(), value.clone());
    }
    call(
        router,
        "POST",
        "/configuration",
        &Value::Object(body).to_string(),
    )
    .await
}

/// `UpdatePracticeRunConfiguration` over the wire.
async fn update(router: &MultiServiceRouter, resource: &str, members: &[(&str, Value)]) -> (u16, Value) {
    let mut body = serde_json::Map::new();
    for (member, value) in members {
        body.insert((*member).to_string(), value.clone());
    }
    call(
        router,
        "PATCH",
        &format!("/configuration/{}", encoded(resource)),
        &Value::Object(body).to_string(),
    )
    .await
}

/// What one row writes and what ARC answers: the refusal's reason and sentence, or `None`
/// when the configuration is stored.
struct Row {
    case: &'static str,
    /// The alarms CREATED in CloudWatch before the write.
    alarms: &'static [&'static str],
    /// The configuration members the row writes.
    members: fn() -> Vec<(&'static str, Value)>,
    refusal: Option<(&'static str, &'static str)>,
}

/// The refusal a row expects, asserted as the status, the class, the reason and the
/// sentence together.
fn assert_answer(case: &str, status: u16, body: &Value, refusal: Option<(&str, &str)>) {
    match refusal {
        Some((reason, message)) => {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the condition refused 400, got {status} {body}"
            );
            assert_eq!(
                (
                    error_code(body).as_str(),
                    body["reason"].as_str(),
                    body["message"].as_str(),
                ),
                ("ValidationException", Some(reason), Some(message)),
                "case {case:?}: expected ARC's sentence for {reason}, got {body}"
            );
        }
        None => assert!(
            status == 200 || status == 201,
            "case {case:?}: expected the configuration stored, got {status} {body}"
        ),
    }
}

/// RULE (above), over the table this suite's module documentation describes, for the
/// operation that CREATES a configuration.
#[tokio::test]
async fn a_created_configuration_names_alarms_arc_can_evaluate() {
    let rows: &[Row] = &[
        Row {
            case: "the one outcome alarm the model requires exists",
            alarms: &["conditions-present"],
            members: || {
                vec![(
                    "outcomeAlarms",
                    json!([condition("CLOUDWATCH", &alarm_arn("conditions-present"))]),
                )]
            },
            refusal: None,
        },
        Row {
            case: "the outcome alarm is named by its alarm name rather than its ARN",
            alarms: &["conditions-by-name"],
            members: || {
                vec![(
                    "outcomeAlarms",
                    json!([condition("CLOUDWATCH", "conditions-by-name")]),
                )]
            },
            refusal: None,
        },
        Row {
            case: "every alarm of both lists exists",
            alarms: &[
                "conditions-both-outcome",
                "conditions-both-first",
                "conditions-both-second",
            ],
            members: || {
                vec![
                    (
                        "outcomeAlarms",
                        json!([condition("CLOUDWATCH", &alarm_arn("conditions-both-outcome"))]),
                    ),
                    (
                        "blockingAlarms",
                        json!([
                            condition("CLOUDWATCH", &alarm_arn("conditions-both-first")),
                            condition("CLOUDWATCH", &alarm_arn("conditions-both-second")),
                        ]),
                    ),
                ]
            },
            refusal: None,
        },
        Row {
            case: "the only outcome alarm names no alarm CloudWatch holds",
            alarms: &[],
            members: || {
                vec![(
                    "outcomeAlarms",
                    json!([condition("CLOUDWATCH", &alarm_arn("conditions-absent"))]),
                )]
            },
            refusal: Some((
                INVALID_ALARM_CONDITION_REASON,
                INVALID_ALARM_CONDITION_MESSAGE,
            )),
        },
        Row {
            case: "the second of three outcome alarms names no alarm CloudWatch holds",
            alarms: &["conditions-third-first", "conditions-third-third"],
            members: || {
                vec![(
                    "outcomeAlarms",
                    json!([
                        condition("CLOUDWATCH", &alarm_arn("conditions-third-first")),
                        condition("CLOUDWATCH", &alarm_arn("conditions-third-absent")),
                        condition("CLOUDWATCH", &alarm_arn("conditions-third-third")),
                    ]),
                )]
            },
            refusal: Some((
                INVALID_ALARM_CONDITION_REASON,
                INVALID_ALARM_CONDITION_MESSAGE,
            )),
        },
        Row {
            case: "a blocking alarm names no alarm CloudWatch holds while the outcome alarm does",
            alarms: &["conditions-blocking-outcome"],
            members: || {
                vec![
                    (
                        "outcomeAlarms",
                        json!([condition(
                            "CLOUDWATCH",
                            &alarm_arn("conditions-blocking-outcome")
                        )]),
                    ),
                    (
                        "blockingAlarms",
                        json!([condition("CLOUDWATCH", &alarm_arn("conditions-blocking-absent"))]),
                    ),
                ]
            },
            refusal: Some((
                INVALID_ALARM_CONDITION_REASON,
                INVALID_ALARM_CONDITION_MESSAGE,
            )),
        },
        Row {
            case: "an outcome alarm of a source ARC resolves no identifier against",
            alarms: &["conditions-typed-outcome"],
            members: || {
                vec![(
                    "outcomeAlarms",
                    json!([condition("CARNAVAL", &alarm_arn("conditions-typed-outcome"))]),
                )]
            },
            refusal: Some((
                INVALID_CONDITION_IDENTIFIER_REASON,
                INVALID_CONDITION_IDENTIFIER_MESSAGE,
            )),
        },
        Row {
            case: "the second of two outcome alarms carries that source",
            alarms: &["conditions-typed-first", "conditions-typed-second"],
            members: || {
                vec![(
                    "outcomeAlarms",
                    json!([
                        condition("CLOUDWATCH", &alarm_arn("conditions-typed-first")),
                        condition("CARNAVAL", &alarm_arn("conditions-typed-second")),
                    ]),
                )]
            },
            refusal: Some((
                INVALID_CONDITION_IDENTIFIER_REASON,
                INVALID_CONDITION_IDENTIFIER_MESSAGE,
            )),
        },
        Row {
            case: "a blocking alarm carries that source while the outcome alarm resolves",
            alarms: &["conditions-typed-blocking"],
            members: || {
                vec![
                    (
                        "outcomeAlarms",
                        json!([condition(
                            "CLOUDWATCH",
                            &alarm_arn("conditions-typed-blocking")
                        )]),
                    ),
                    (
                        "blockingAlarms",
                        json!([condition("CARNAVAL", &alarm_arn("conditions-typed-blocking"))]),
                    ),
                ]
            },
            refusal: Some((
                INVALID_CONDITION_IDENTIFIER_REASON,
                INVALID_CONDITION_IDENTIFIER_MESSAGE,
            )),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let (router, engine) = emulator_with_cloudwatch();
        let resource = format!("arn:aws:eks:us-east-1:000000000000:cluster/conditions-{index}");
        register(&engine, &resource, &format!("conditions-{index}"), ZONES);
        for alarm in row.alarms {
            given_alarm(&router, alarm, "OK").await;
        }

        let (status, answered) = create(&router, &resource, &(row.members)()).await;
        assert_answer(row.case, status, &answered, row.refusal);

        // A refused write leaves NOTHING behind: the resource holds no practice run
        // configuration at all, and an accepted one reads back.
        let (status, read_back) = get_managed_resource(&router, &resource).await;
        assert_eq!(
            status, 200,
            "case {:?}: the resource reads back, got {status} {read_back}",
            row.case
        );
        match row.refusal {
            Some(_) => assert!(
                read_back["practiceRunConfiguration"].is_null(),
                "case {:?}: a refused write stores nothing, got {read_back}",
                row.case
            ),
            None => assert_eq!(
                read_back["practiceRunConfiguration"]["outcomeAlarms"],
                answered["practiceRunConfiguration"]["outcomeAlarms"],
                "case {:?}: the stored configuration reads back, got {read_back}",
                row.case
            ),
        }
    }
}

/// RULE (above) for the operation that CHANGES a configuration: a change is refused the
/// same way, the resource keeps the configuration it held, and a change that leaves the
/// alarm lists alone is not refused for alarms it never named.
#[tokio::test]
async fn a_changed_configuration_names_alarms_arc_can_evaluate() {
    let held = alarm_arn("conditions-change-held");
    let rows: &[Row] = &[
        Row {
            case: "an outcome alarm that resolves replaces the held one",
            alarms: &["conditions-change-next"],
            members: || {
                vec![(
                    "outcomeAlarms",
                    json!([condition("CLOUDWATCH", &alarm_arn("conditions-change-next"))]),
                )]
            },
            refusal: None,
        },
        Row {
            case: "a change that names no alarm at all leaves the held alarms alone",
            alarms: &[],
            members: || vec![("blockedDates", json!(["2026-05-01"]))],
            refusal: None,
        },
        Row {
            case: "an outcome alarm CloudWatch holds none for",
            alarms: &[],
            members: || {
                vec![(
                    "outcomeAlarms",
                    json!([condition("CLOUDWATCH", &alarm_arn("conditions-change-absent"))]),
                )]
            },
            refusal: Some((
                INVALID_ALARM_CONDITION_REASON,
                INVALID_ALARM_CONDITION_MESSAGE,
            )),
        },
        Row {
            case: "a blocking alarm CloudWatch holds none for",
            alarms: &[],
            members: || {
                vec![(
                    "blockingAlarms",
                    json!([condition(
                        "CLOUDWATCH",
                        &alarm_arn("conditions-change-blocking")
                    )]),
                )]
            },
            refusal: Some((
                INVALID_ALARM_CONDITION_REASON,
                INVALID_ALARM_CONDITION_MESSAGE,
            )),
        },
        Row {
            case: "an outcome alarm of a source ARC resolves no identifier against",
            alarms: &["conditions-change-typed"],
            members: || {
                vec![(
                    "outcomeAlarms",
                    json!([condition("CARNAVAL", &alarm_arn("conditions-change-typed"))]),
                )]
            },
            refusal: Some((
                INVALID_CONDITION_IDENTIFIER_REASON,
                INVALID_CONDITION_IDENTIFIER_MESSAGE,
            )),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let (router, engine) = emulator_with_cloudwatch();
        let resource =
            format!("arn:aws:eks:us-east-1:000000000000:cluster/conditions-change-{index}");
        register(
            &engine,
            &resource,
            &format!("conditions-change-{index}"),
            ZONES,
        );
        // The configuration the change starts from, held with an alarm that resolves.
        given_alarm(&router, "conditions-change-held", "OK").await;
        let (status, created) = create(
            &router,
            &resource,
            &[("outcomeAlarms", json!([condition("CLOUDWATCH", &held)]))],
        )
        .await;
        assert_eq!(
            status, 201,
            "case {:?}: the held configuration is created first, got {status} {created}",
            row.case
        );
        for alarm in row.alarms {
            given_alarm(&router, alarm, "OK").await;
        }

        let (status, answered) = update(&router, &resource, &(row.members)()).await;
        assert_answer(row.case, status, &answered, row.refusal);

        let (status, read_back) = get_managed_resource(&router, &resource).await;
        assert_eq!(
            status, 200,
            "case {:?}: the resource reads back, got {status} {read_back}",
            row.case
        );
        if row.refusal.is_some() {
            assert_eq!(
                read_back["practiceRunConfiguration"]["outcomeAlarms"],
                json!([condition("CLOUDWATCH", &held)]),
                "case {:?}: a refused change leaves the held configuration, got {read_back}",
                row.case
            );
        }
    }
}
