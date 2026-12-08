// SPDX-License-Identifier: CC0-1.0

//! A probe of the one rule every alarm WRITER of this service applies to the actions it is given:
//! an action is named by an ARN and by nothing else.
//!
//! The RULE asserted here: **"Each action is specified as an Amazon Resource Name (ARN)"
//! (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="AlarmActions")`) — the three
//! action lists of every writer (`OKActions`, `AlarmActions`, `InsufficientDataActions`, whose
//! documentation lists the same action values on `PutMetricAlarm`, `PutCompositeAlarm` and
//! `PutLogAlarm`) therefore carry ARNs, and a value that is not one names nothing the alarm could
//! ever execute: the write is refused 400 `ValidationException` naming the value, and no alarm of
//! that name is stored.**
//!
//! The rows differ along what the rule generalises over: the writer (all three kinds of alarm this
//! service stores), the action list the bad value sits in, and the form of the value (a bare name,
//! an ARN short of its fields) — beside the accepted row of each kind, which carries the same
//! action as an ARN and is stored.
//!
//! The METRIC writer's own table — the other members a write has to state, and what a refused
//! re-put leaves behind — is [`crate::refused_alarm_write_leaves_the_alarm`].

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    build_router, call, described_alarm, error_code, error_message, log_alarm_request, merged,
    metric_alarm_request, ok, AlarmKind,
};

/// An action ARN of this account, in the Region the harness serves: the accepted side of the rule.
const TOPIC_ARN: &str = "arn:aws:sns:us-east-1:000000000000:probe-action-alerts";

/// The action values that are no ARN, each with the list it is given in.
const MALFORMED: &[(&str, &str)] = &[
    ("AlarmActions", "probe-action-alerts"),
    ("OKActions", "arn:aws:sns"),
    ("InsufficientDataActions", "sns:probe-action-alerts"),
];

/// The three kinds of alarm, with the operation each one is written by.
const WRITERS: &[(AlarmKind, &str)] = &[
    (AlarmKind::Metric, "PutMetricAlarm"),
    (AlarmKind::Composite, "PutCompositeAlarm"),
    (AlarmKind::Log, "PutLogAlarm"),
];

/// A well-formed request of `kind` for `name`, with the child a composite alarm's rule needs
/// already created.
async fn request_of(router: &MultiServiceRouter, kind: AlarmKind, name: &str) -> Value {
    match kind {
        AlarmKind::Metric => metric_alarm_request(name),
        AlarmKind::Composite => {
            let child = format!("{name}-child");
            ok(router, "PutMetricAlarm", &metric_alarm_request(&child)).await;
            json!({"AlarmName": name, "AlarmRule": format!("ALARM(\"{child}\")")})
        }
        AlarmKind::Log => log_alarm_request(name),
    }
}

#[tokio::test]
async fn an_action_that_is_no_arn_is_refused_by_every_alarm_writer() {
    let router = build_router();

    for (kind, operation) in WRITERS {
        for (index, (list, value)) in MALFORMED.iter().enumerate() {
            let case = format!("{operation} with a {list} value {value:?}");
            let name = format!("probe-action-{operation}-{index}");
            let request = merged(
                request_of(&router, *kind, &name).await,
                &json!({*list: [*value]}),
            );
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected the write to be refused, got {status} with {body}"
            );
            assert_eq!(
                error_message(&body),
                format!("Invalid arn syntax: {value}"),
                "case {case:?}: expected the refusal to name the value, got {body}"
            );
            let stored = described_alarm(&router, *kind, &name).await;
            assert!(
                stored.is_none(),
                "case {case:?}: a refused write stores no alarm, got {stored:?}"
            );
        }

        // The accepted side: the same action, named by an ARN, is stored and read back.
        let name = format!("probe-action-{operation}-arn");
        let request = merged(
            request_of(&router, *kind, &name).await,
            &json!({"AlarmActions": [TOPIC_ARN]}),
        );
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 200,
            "case {operation:?}: expected an action named by an ARN to be stored, got {status} \
             with {body}"
        );
        let stored = described_alarm(&router, *kind, &name).await;
        assert_eq!(
            stored
                .as_ref()
                .and_then(|alarm| alarm.get("AlarmActions"))
                .and_then(Value::as_array)
                .map(|actions| actions.len()),
            Some(1),
            "case {operation:?}: expected the stored alarm to carry the action, got {stored:?}"
        );
    }
}
