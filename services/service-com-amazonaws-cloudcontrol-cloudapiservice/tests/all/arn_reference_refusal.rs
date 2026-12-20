// SPDX-License-Identifier: CC0-1.0

//! A reference that is an Amazon Resource Name where the resource type's primary identifier is
//! a NAME.
//!
//! The rule every case here holds the service to: **`AWS::Logs::LogGroup` is identified by the
//! group's name, and its read handler builds the group's own `resourceArn` from the reference it
//! was handed — so a reference that is ALREADY an ARN yields no `resourceArn` the owning service
//! will take, and the operation is refused with the modelled `InvalidRequestException` carrying
//! that service's own refusal of the member ("Invalid resourceArn") inside its client's account
//! of the relayed call: which service answered, with what status, that call's own request id and
//! the attempts its SDK made. The name filter of the downstream read is never built, so no
//! refusal names a member the caller did not send.**
//!
//! A caller that passed an ARN where the name belongs has to be told THAT: a message blaming
//! `logGroupNamePrefix` names a member the request never carried, leaks the internal call's
//! shape and leaves out the service, status and request id a caller correlates a downstream
//! failure by.
//!
//! The rows differ along which ARN the reference is: the group's own `Arn` (the one the owning
//! service scopes a group's events with, ending `:*`), the same ARN without that suffix
//! (`LogGroupArn`), the ARN of a group nothing created, and the ARN of another service's
//! resource entirely. The controls are the references that are not ARNs: the group's NAME, which
//! reads, and a name outside the owning service's own class, which keeps the refusal that call
//! states (`unreadable_identifier_refusal` is the suite that states it).

use serde_json::{json, Value};

use super::emulator::{code, message, Emulator};

/// The type whose primary identifier is the log group's name.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The status this service answers a refusal with.
const REFUSAL_STATUS: u16 = 400;

/// The fixed text a handler verdict is bracketed by, around the diagnostic it carries.
const WRAPPER_OPENING: &str = " Handler returned status FAILED: ";

/// The owning service's own refusal of a `resourceArn` it will not take, as that service words
/// it (`service_com_amazonaws_cloudwatchlogs_logs_20140328::service`).
const INVALID_RESOURCE_ARN: &str = "Invalid resourceArn";

/// The service the relayed call was made to, as its SDK client's rendering of an exception names
/// it.
const RELAYED_SERVICE: &str = "CloudWatchLogs";

/// A patch that changes nothing: every case here is about the reference, not the patch.
fn inert_patch() -> Value {
    json!([{ "op": "add", "path": "/Tags", "value": [] }])
}

/// Check `body` is the handler's invalid-ARN verdict, and answer the request id and request
/// token it reported, so a case can assert they belong to THIS call.
fn invalid_arn_parts(status: u16, body: &Value, case: &str) -> (String, String) {
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body:?}"
    );
    assert!(
        code(body).contains("InvalidRequestException"),
        "case {case:?}: expected InvalidRequestException, got {:?}",
        code(body)
    );
    let stated = message(body);
    let opening = format!(
        "{LOG_GROUP}{WRAPPER_OPENING}{INVALID_RESOURCE_ARN} (Service: {RELAYED_SERVICE}, Status \
         Code: {REFUSAL_STATUS}, Request ID: "
    );
    let rest = stated.strip_prefix(&opening).unwrap_or_else(|| {
        panic!("case {case:?}: expected a message opening {opening:?}, got {stated:?}")
    });
    let (request_id, rest) = rest.split_once(RELAYED_TAIL).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the relayed call's attempt count and the handler verdict, \
             got {stated:?}"
        )
    });
    let request_token = rest.strip_suffix(')').unwrap_or_else(|| {
        panic!("case {case:?}: expected the message to close on the failing token, got {stated:?}")
    });
    assert!(
        !request_id.is_empty() && !request_token.is_empty(),
        "case {case:?}: expected the relayed call and the handler invocation to be identified, \
         got {stated:?}"
    );
    // Nothing of the downstream name filter is in it: the member the caller never sent must not
    // be blamed.
    assert!(
        !stated.contains("logGroupNamePrefix"),
        "case {case:?}: expected no member the caller did not send, got {stated:?}"
    );
    (request_id.to_string(), request_token.to_string())
}

/// The fixed text between the relayed call's request id and the handler invocation's token: the
/// attempt count of a call that was made once — a refusal of the caller's own input is not
/// retried — and then the handler verdict.
const RELAYED_TAIL: &str = ") (SDK Attempt Count: 1) (HandlerErrorCode: InvalidRequest, RequestToken: ";

#[tokio::test]
async fn an_arn_where_the_name_belongs_is_refused_as_the_arn_it_could_not_use() {
    let emulator = Emulator::with_cloudwatch_logs();
    let group = "orders-v1";
    let identifier = emulator
        .provision(LOG_GROUP, &json!({ "LogGroupName": group }))
        .await;
    let model = emulator.properties(LOG_GROUP, &identifier).await;
    let arn = model["Arn"].as_str().unwrap_or_default().to_string();
    let log_group_arn = model["LogGroupArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        arn.starts_with("arn:") && log_group_arn.starts_with("arn:"),
        "the group the rows are about must report its ARNs, got {model:?}"
    );

    let rows: Vec<(&str, String)> = vec![
        ("the group's own Arn, scoping its events", arn.clone()),
        ("the same ARN without that suffix", log_group_arn),
        (
            "the ARN of a group nothing created",
            arn.replace(group, "absent-orders-v9"),
        ),
        (
            "the ARN of another service's resource",
            "arn:aws:sqs:us-east-1:000000000000:orders-v1".to_string(),
        ),
    ];

    let mut seen: Vec<(String, String)> = Vec::new();
    for (row, reference) in rows {
        // Both operations that resolve a reference through the type's read handler answer the
        // refusal inline.
        let answers = [
            ("GetResource", emulator.get(LOG_GROUP, &reference).await),
            (
                "UpdateResource",
                emulator
                    .update(LOG_GROUP, &reference, &inert_patch(), None)
                    .await,
            ),
        ];
        for (operation, (status, body)) in answers {
            let case = format!("{row} ({operation})");
            let parts = invalid_arn_parts(status, &body, &case);
            // The request id belongs to the relayed CALL and the token to the handler
            // invocation this refusal reports, so no two refusals report either.
            assert!(
                !seen.contains(&parts),
                "case {case:?}: expected each refusal its own relayed call and invocation, got \
                 {parts:?} twice"
            );
            seen.push(parts);
        }
    }

    // The controls: the NAME still reads the group it names, and a reference that is no ARN but
    // outside the owning service's own class keeps that call's own refusal, which names the
    // member the read submitted it on.
    let reported = emulator.properties(LOG_GROUP, &identifier).await;
    assert_eq!(
        reported["LogGroupName"].as_str(),
        Some(group),
        "case \"the group's name\": expected the read to report the group, got {reported:?}"
    );
    let (status, body) = emulator.get(LOG_GROUP, "orders v1").await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case \"a name outside the class\": expected HTTP {REFUSAL_STATUS}, got {status} with \
         body {body:?}"
    );
    let stated = message(&body);
    assert!(
        stated.contains("logGroupNamePrefix") && !stated.contains(INVALID_RESOURCE_ARN),
        "case \"a name outside the class\": expected the refusal of the call the handler made, \
         got {stated:?}"
    );
}
