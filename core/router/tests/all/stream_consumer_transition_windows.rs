// SPDX-License-Identifier: CC0-1.0

//! The WINDOWS a client pays for to stand a DynamoDB-stream consumer up, pause it, resume it
//! and take it down again — one per phase, each the owning service's own chosen span.
//!
//! RULE under test: **a transition one of this emulator's clocks owes is a WINDOW the client
//! that opened it can both SEE and GET PAST — the call that opens it answers the transient
//! state the model enumerates for that phase, and the resource then reaches the terminal state
//! that phase settles in on the CLOCK ALONE, with nothing else called and no later write
//! needed to move it — so a client driving a consumer through its whole lifecycle pays exactly
//! one such window per phase it asks for, and never waits on one that is either invisible or
//! endless.**
//!
//! Which makes the windows a lifecycle costs COUNTABLE, and that is what the rule is for: the
//! phases below are the ones a deployed stream consumer is driven through, and each of them
//! costs its owning service's one span — the table's
//! (`service_com_amazonaws_dynamodb_dynamodb_20120810::state::STATUS_TRANSITION`, the span
//! `CreateTable` and `DeleteTable` hold a table in `CREATING`/`DELETING` for) and the mapping's
//! (`EVENT_SOURCE_MAPPING_SETTLE_DELAY` and `EVENT_SOURCE_MAPPING_DELETE_DELAY`, the spans an
//! accepted create, change or delete of a mapping is in flight for) — and never a second one
//! on top, nor one that only ends when somebody reads it.
//!
//! Two crates have to agree for that to hold, so no single-service suite can ask it: Amazon
//! DynamoDB mints the table and the stream of it a consumer is pointed at, DynamoDB Streams
//! serves that stream, and AWS Lambda holds the mapping whose own clock moves it through
//! `Creating`, `Disabling`, `Enabling` and `Deleting`. What the neighbours own and this suite
//! does not repeat: [`crate::ddb_stream_lambda_esm_provisioning`] owns what a stream-sourced
//! mapping is ACCEPTED with, [`crate::cfn_independent_resources_come_up_together`] owns that a
//! stack starts the resources of one dependency level together, and
//! [`crate::ddb_latest_stream_estate_reaped_log_lifecycle`] owns the DELIVERY such an estate
//! makes. Pinned here is the shape of each WINDOW between those: answered transient, then
//! terminal with nothing else called.
//!
//! The rows differ along what the rule generalises over — the consumer's own configuration, so
//! that no window turns on it: which `StreamViewType` the table captures
//! (`com.amazonaws.dynamodb#StreamViewType`), which `StartingPosition` the mapping reads from
//! (`com.amazonaws.lambda#EventSourcePosition`) and what `BatchSize` it takes
//! (`@range(min: 1, max: 10000)`), including both ends of that range.
//!
//! Nothing here asserts on elapsed time or on how fast the host runs: every transient state is
//! read off the ANSWER of the call that opened the window, and every terminal state is waited
//! for as a CONDITION, looked at again until it holds or one generous deadline passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::{
    EVENT_SOURCE_MAPPING_STATE_CREATING, EVENT_SOURCE_MAPPING_STATE_DELETING,
    EVENT_SOURCE_MAPPING_STATE_DISABLED, EVENT_SOURCE_MAPPING_STATE_DISABLING,
    EVENT_SOURCE_MAPPING_STATE_ENABLED, EVENT_SOURCE_MAPPING_STATE_ENABLING,
};
use smithy_server_runtime::MultiServiceRouter;

// Every wire caller and the assembled router come from the suites that own them rather than
// from second copies here, so this suite cannot drift from them.
use crate::cloudformation_dynamodb_table_in_place_update::{described_table, dynamodb};
use crate::cloudformation_provisions_lambda_event_source_mappings::MAPPINGS_URI;
use crate::cloudwatch_alarm_action_reaches_its_subscribed_queue::router as emulator;
use crate::logs_subscription_filter_to_lambda::{iam, lambda};
use crate::query_wire::element;

/// Where `CreateFunction` is bound (`POST /2015-03-31/functions`).
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The two `TableStatus` values the phases below settle in, from `CreateTable`'s own
/// documentation: "Upon receiving a CreateTable request, DynamoDB immediately returns a
/// response with a TableStatus of CREATING. After the table is created, DynamoDB sets the
/// TableStatus to ACTIVE."
const TABLE_STATUS_CREATING: &str = "CREATING";
/// See [`TABLE_STATUS_CREATING`].
const TABLE_STATUS_ACTIVE: &str = "ACTIVE";
/// The `TableStatus` `DeleteTable` answers with, from its own documentation: "the table is in
/// the DELETING state until DynamoDB completes the deletion".
const TABLE_STATUS_DELETING: &str = "DELETING";

/// The error code DynamoDB refuses a request about a table it no longer holds with
/// (`ResourceNotFoundException`, HTTP 400).
const TABLE_NOT_FOUND: &str = "ResourceNotFoundException";

/// AWS's own published execution-role policy for a function that reads a DynamoDB stream,
/// which grants the stream reads Lambda's poller makes on the function's behalf.
const DYNAMODB_EXECUTION_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AWSLambdaDynamoDBExecutionRole";

/// The runtime the function asks for, and an opaque deployment package base64-encoded as
/// `FunctionCode$ZipFile` is on the wire. Its CONTENTS are never interpreted: this suite is
/// about the mapping's lifecycle windows and never claims a package ran.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const PACKAGE_ZIP_BASE64: &str = "cGFja2FnZQ==";

/// The attribute both tables are keyed by.
const KEY_ATTRIBUTE: &str = "pk";

/// How long one row waits, in all, for the work the clocks owe it. One deadline is taken per
/// phase and every wait looks again until its condition holds or that instant passes, so a row
/// that will fail is bounded by this span rather than by the sum of its waits.
///
/// A generous WALL-CLOCK deadline rather than a count of reads: the spans these services choose
/// take the time they take, so a loaded host cannot decide the outcome, and all the deadline is
/// for is that the wait TERMINATES. Nothing here asserts on elapsed time.
const WAIT: Duration = Duration::from_secs(60);
/// See [`WAIT`].
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// One row: the consumer's own configuration, which no window may turn on.
struct Row {
    case: &'static str,
    table: &'static str,
    function: &'static str,
    role: &'static str,
    view_type: &'static str,
    starting_position: &'static str,
    batch_size: u64,
}

/// The rows, differing along the three members the rule generalises over. The `BatchSize`
/// values include both ends of the modelled range (`@range(min: 1, max: 10000)`), and the
/// starting positions are the two of `EventSourcePosition` a stream source takes without a
/// timestamp beside them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "both images, read from LATEST, one record per batch",
            table: "xsvc-windows-both-images",
            function: "xsvc-windows-both-images-consumer",
            role: "xsvc-windows-both-images-role",
            view_type: "NEW_AND_OLD_IMAGES",
            starting_position: "LATEST",
            batch_size: 1,
        },
        Row {
            case: "the new image, read from TRIM_HORIZON, the widest batch",
            table: "xsvc-windows-new-image",
            function: "xsvc-windows-new-image-consumer",
            role: "xsvc-windows-new-image-role",
            view_type: "NEW_IMAGE",
            starting_position: "TRIM_HORIZON",
            batch_size: 10_000,
        },
        Row {
            case: "keys only, read from LATEST, a middling batch",
            table: "xsvc-windows-keys-only",
            function: "xsvc-windows-keys-only-consumer",
            role: "xsvc-windows-keys-only-role",
            view_type: "KEYS_ONLY",
            starting_position: "LATEST",
            batch_size: 100,
        },
    ]
}

/// The execution role the function runs as, written through IAM's OWN `CreateRole` and
/// `AttachRolePolicy` so the role Lambda is handed is a role that service really holds.
/// Answers the ARN IAM minted for it.
async fn execution_role(router: &MultiServiceRouter, name: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "lambda.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let created = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", name),
            ("AssumeRolePolicyDocument", &trust),
        ],
    )
    .await;
    let arn = element(&created, "Arn");
    iam(
        router,
        "AttachRolePolicy",
        &[("RoleName", name), ("PolicyArn", DYNAMODB_EXECUTION_POLICY)],
    )
    .await;
    arn
}

/// The `State` one `GetEventSourceMapping` reports, or `None` for a mapping Lambda no longer
/// holds — which is how the removal phase's terminal condition is read.
async fn mapping_state(router: &MultiServiceRouter, uuid: &str) -> Option<String> {
    let answered = lambda(router, "GET", &format!("{MAPPINGS_URI}/{uuid}"), None).await;
    if answered.status != 200 {
        return None;
    }
    answered
        .json()
        .get("State")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Look at the mapping again until its `State` is `wanted`, and answer the configuration it
/// reported then — the states it went through on the way are named in the failure message, so a
/// row that never settles says what it did see.
async fn mapping_reaches(
    router: &MultiServiceRouter,
    case: &str,
    uuid: &str,
    wanted: &str,
) -> Value {
    let giving_up_at = Instant::now() + WAIT;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let answered = lambda(router, "GET", &format!("{MAPPINGS_URI}/{uuid}"), None).await;
        let read = (answered.status == 200).then(|| answered.json());
        let reported = read
            .as_ref()
            .and_then(|body| body.get("State"))
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(state) = reported.clone() {
            if seen.last() != Some(&state) {
                seen.push(state);
            }
        }
        if reported.as_deref() == Some(wanted) {
            return read.unwrap_or(Value::Null);
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the mapping {uuid:?} to reach {wanted:?} on its own clock, \
             saw {seen:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Look at the mapping again until Lambda no longer holds it at all.
async fn mapping_is_gone(router: &MultiServiceRouter, case: &str, uuid: &str) {
    let giving_up_at = Instant::now() + WAIT;
    loop {
        let reported = mapping_state(router, uuid).await;
        if reported.is_none() {
            return;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the deleted mapping {uuid:?} to be gone on its own clock, \
             it still reports {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Look at the table again until its `TableStatus` is `wanted`, and answer every distinct
/// status it reported on the way.
async fn table_reaches(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    wanted: &str,
) -> Vec<String> {
    let giving_up_at = Instant::now() + WAIT;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let (status, described) = described_table(router, table).await;
        let reported = (status == 200)
            .then(|| {
                described["Table"]["TableStatus"]
                    .as_str()
                    .map(str::to_string)
            })
            .flatten();
        if let Some(state) = reported.clone() {
            if seen.last() != Some(&state) {
                seen.push(state);
            }
        }
        if reported.as_deref() == Some(wanted) {
            return seen;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the table {table:?} to reach {wanted:?} on its own clock, \
             saw {seen:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Look at the table again until DynamoDB refuses it as a table it no longer holds, and answer
/// the refusal it last gave.
async fn table_is_gone(router: &MultiServiceRouter, case: &str, table: &str) -> Value {
    let giving_up_at = Instant::now() + WAIT;
    loop {
        let (status, answered) = described_table(router, table).await;
        if status == 400 {
            return answered;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the deleted table {table:?} to be gone on its own clock, \
             the read still answers {status} with {answered}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE: every window of a stream consumer's lifecycle is answered as the transient state the
/// model enumerates for its phase, and ends in that phase's terminal state on the clock alone.
#[tokio::test]
async fn every_window_of_a_stream_consumers_lifecycle_is_answered_and_ends_on_its_own_clock() {
    for row in rows() {
        let router = emulator();
        let case = row.case;

        // PHASE 1 — the table's creation window: the create answers CREATING, and the table
        // reaches ACTIVE with nothing else called.
        let (status, created) = dynamodb(
            &router,
            "CreateTable",
            &json!({
                "TableName": row.table,
                "AttributeDefinitions": [
                    {"AttributeName": KEY_ATTRIBUTE, "AttributeType": "S"},
                ],
                "KeySchema": [{"AttributeName": KEY_ATTRIBUTE, "KeyType": "HASH"}],
                "BillingMode": "PAY_PER_REQUEST",
                "StreamSpecification": {
                    "StreamEnabled": true,
                    "StreamViewType": row.view_type,
                },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateTable, got {status} with {created}"
        );
        assert_eq!(
            created["TableDescription"]["TableStatus"],
            json!(TABLE_STATUS_CREATING),
            "case {case:?}: expected the create to answer the table {TABLE_STATUS_CREATING}, got \
             {created}"
        );
        let stream = created["TableDescription"]["LatestStreamArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no LatestStreamArn in {created}"))
            .to_string();
        let seen = table_reaches(&router, case, row.table, TABLE_STATUS_ACTIVE).await;
        assert_eq!(
            seen.last().map(String::as_str),
            Some(TABLE_STATUS_ACTIVE),
            "case {case:?}: expected the table to settle {TABLE_STATUS_ACTIVE}, saw {seen:?}"
        );

        // The function the mapping invokes, running as a role IAM itself holds. No window of
        // its own is asserted here: what this suite is about is the windows the table and the
        // mapping owe.
        let role = execution_role(&router, row.role).await;
        let answered = lambda(
            &router,
            "POST",
            FUNCTIONS_URI,
            Some(json!({
                "FunctionName": row.function,
                "Role": role,
                "Runtime": RUNTIME,
                "Handler": "index.handler",
                "Code": {"ZipFile": PACKAGE_ZIP_BASE64},
            })),
        )
        .await;
        assert_eq!(
            answered.status,
            201,
            "case {case:?}: expected HTTP 201 from CreateFunction, got {} with {:?}",
            answered.status,
            answered.text()
        );

        // PHASE 2 — the mapping's creation window: the create answers Creating, and the mapping
        // reaches Enabled with nothing else called.
        let answered = lambda(
            &router,
            "POST",
            MAPPINGS_URI,
            Some(json!({
                "FunctionName": row.function,
                "EventSourceArn": stream,
                "StartingPosition": row.starting_position,
                "BatchSize": row.batch_size,
            })),
        )
        .await;
        assert_eq!(
            answered.status,
            202,
            "case {case:?}: expected HTTP 202 from CreateEventSourceMapping, got {} with {:?}",
            answered.status,
            answered.text()
        );
        let accepted = answered.json();
        assert_eq!(
            accepted.get("State").and_then(Value::as_str),
            Some(EVENT_SOURCE_MAPPING_STATE_CREATING),
            "case {case:?}: expected the create to answer the mapping \
             {EVENT_SOURCE_MAPPING_STATE_CREATING}, got {accepted}"
        );
        let uuid = accepted
            .get("UUID")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no UUID in {accepted}"))
            .to_string();
        // ...and the window ends in the configuration the create asked for, rather than losing
        // it on the way through: the mapping still polls the stream it was given, from the
        // position and in the batches the create stated.
        let settled = mapping_reaches(&router, case, &uuid, EVENT_SOURCE_MAPPING_STATE_ENABLED).await;
        assert_eq!(
            settled.get("EventSourceArn").and_then(Value::as_str),
            Some(stream.as_str()),
            "case {case:?}: expected the settled mapping to poll {stream:?}, got {settled}"
        );
        assert_eq!(
            settled.get("StartingPosition").and_then(Value::as_str),
            Some(row.starting_position),
            "case {case:?}: expected the settled mapping to read from {:?}, got {settled}",
            row.starting_position
        );
        assert_eq!(
            settled.get("BatchSize").and_then(Value::as_u64),
            Some(row.batch_size),
            "case {case:?}: expected the settled mapping to take batches of {}, got {settled}",
            row.batch_size
        );

        // PHASE 3 — the pause window: the accepted change answers Disabling, and the mapping
        // reaches Disabled with nothing else called.
        let answered = lambda(
            &router,
            "PUT",
            &format!("{MAPPINGS_URI}/{uuid}"),
            Some(json!({"Enabled": false})),
        )
        .await;
        assert_eq!(
            answered.status,
            202,
            "case {case:?}: expected HTTP 202 from UpdateEventSourceMapping(Enabled=false), got \
             {} with {:?}",
            answered.status,
            answered.text()
        );
        let paused = answered.json();
        assert_eq!(
            paused.get("State").and_then(Value::as_str),
            Some(EVENT_SOURCE_MAPPING_STATE_DISABLING),
            "case {case:?}: expected the pause to answer the mapping \
             {EVENT_SOURCE_MAPPING_STATE_DISABLING}, got {paused}"
        );
        let settled =
            mapping_reaches(&router, case, &uuid, EVENT_SOURCE_MAPPING_STATE_DISABLED).await;
        assert_eq!(
            settled.get("BatchSize").and_then(Value::as_u64),
            Some(row.batch_size),
            "case {case:?}: expected the paused mapping to keep the batch size it was created \
             with, got {settled}"
        );

        // PHASE 4 — and the same window in the other direction: the resume answers Enabling and
        // reaches Enabled, so the rule is not one about pausing alone.
        let answered = lambda(
            &router,
            "PUT",
            &format!("{MAPPINGS_URI}/{uuid}"),
            Some(json!({"Enabled": true})),
        )
        .await;
        assert_eq!(
            answered.status,
            202,
            "case {case:?}: expected HTTP 202 from UpdateEventSourceMapping(Enabled=true), got \
             {} with {:?}",
            answered.status,
            answered.text()
        );
        let resumed = answered.json();
        assert_eq!(
            resumed.get("State").and_then(Value::as_str),
            Some(EVENT_SOURCE_MAPPING_STATE_ENABLING),
            "case {case:?}: expected the resume to answer the mapping \
             {EVENT_SOURCE_MAPPING_STATE_ENABLING}, got {resumed}"
        );
        let settled =
            mapping_reaches(&router, case, &uuid, EVENT_SOURCE_MAPPING_STATE_ENABLED).await;
        assert_eq!(
            settled.get("EventSourceArn").and_then(Value::as_str),
            Some(stream.as_str()),
            "case {case:?}: expected the resumed mapping to poll {stream:?} again, got {settled}"
        );

        // PHASE 5 — the mapping's removal window: the delete answers Deleting, and the mapping
        // is gone with nothing else called.
        let answered = lambda(&router, "DELETE", &format!("{MAPPINGS_URI}/{uuid}"), None).await;
        assert_eq!(
            answered.status,
            202,
            "case {case:?}: expected HTTP 202 from DeleteEventSourceMapping, got {} with {:?}",
            answered.status,
            answered.text()
        );
        let deleting = answered.json();
        assert_eq!(
            deleting.get("State").and_then(Value::as_str),
            Some(EVENT_SOURCE_MAPPING_STATE_DELETING),
            "case {case:?}: expected the delete to answer the mapping \
             {EVENT_SOURCE_MAPPING_STATE_DELETING}, got {deleting}"
        );
        mapping_is_gone(&router, case, &uuid).await;

        // PHASE 6 — the table's removal window: the delete answers DELETING, and the table is
        // gone with nothing else called.
        let (status, removed) =
            dynamodb(&router, "DeleteTable", &json!({"TableName": row.table})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteTable, got {status} with {removed}"
        );
        assert_eq!(
            removed["TableDescription"]["TableStatus"],
            json!(TABLE_STATUS_DELETING),
            "case {case:?}: expected the delete to answer the table {TABLE_STATUS_DELETING}, got \
             {removed}"
        );
        let refused = table_is_gone(&router, case, row.table).await;
        assert!(
            refused["__type"]
                .as_str()
                .unwrap_or_default()
                .contains(TABLE_NOT_FOUND),
            "case {case:?}: expected the gone table to be refused {TABLE_NOT_FOUND}, got {refused}"
        );
    }
}
