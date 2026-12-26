// SPDX-License-Identifier: CC0-1.0

//! How a QUEUE operation words the refusal of a request it cannot serve, end to end over the
//! wire: a `QueueARN` this account and Region hold no queue under, a `QueueARN` that is no
//! well-formed queue ARN at all, and a batch entry whose receipt handle the queue never issued.
//!
//! RULE: what a queue refusal SAYS follows the operation the request reached and the fault it
//! carries, and every sentence is built from the request and this account alone:
//!
//! * the queue RECORD surface — the five batch operations and the two receives
//!   (`smithy_query(query="operation",operation="AcknowledgeQueueRecords,AcknowledgeDeadLetterQueueRecords,UpdateQueueRecordsVisibility,UpdateDeadLetterQueueRecordsVisibility,RestoreDeadLetterQueueRecords,ReceiveQueueRecords,ReceiveDeadLetterQueueRecords")`
//!   -> a required `QueueARN` and `ResourceNotFoundException` on every one) answers a lookup that
//!   finds no queue with HTTP 400, `ResourceNotFoundException` and ONE FIXED sentence carrying no
//!   part of the request and no part of this emulator's state: neither the resource identifier
//!   the ARN named nor the account serving it;
//! * the queue CONTROL plane (`DescribeQueue`, `UpdateQueue`, `DeleteQueue`) answers the same miss
//!   in the sentence this service words a missing resource of its own with, which names the
//!   resource the ARN addressed and the account that holds none under it;
//! * a `QueueARN` the member's own expression admits and this request cannot address a queue by
//!   — one the queue ARN grammar does not admit, or one of another Region, which is the
//!   requirement held to once the value reads as a queue ARN at all — is refused by a HANDLER on
//!   its FORM, as `InvalidArgumentException`, naming the part of the grammar it breaks and
//!   quoting no part of the value;
//! * a batch entry whose receipt handle is not one the queue holds a record under is reported
//!   inside a 200 under `Failed`, with the `ErrorCode` of the four its own member documents that
//!   is about the value the entry carried (`InvalidArgumentException`) and the sentence that
//!   surface words the fault with — selected by how the value is WRITTEN and by which record path
//!   the operation addresses, with the handle the entry carried reported beside the message in its
//!   own member.
//!
//! The rows differ along what the rules generalise over: which operation the request reached
//! (every queue operation taking a `QueueARN`), HOW the queue fails to exist — never created,
//! created and removed, named by a `QueueName` rather than by the identifier a create minted, and
//! addressed in another Region, under another account or in another partition — the shape of the
//! identifier, from a short name to one at the longest a name of this service may be, which part
//! of the ARN grammar a malformed identifier breaks, and which batch operation reports an entry.
//!
//! Every case drives the real awsJson1_1 request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the statuses, codes
//! and messages asserted here are the ones a client sees.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::state::RegionalName;

use crate::stream_tags::{error_code, error_message, poll_until_active, Emulator, REGION};

/// The modelled error a queue operation refuses an absent queue with
/// (`smithy_query(query="operation",operation="ReceiveQueueRecords")` lists
/// `ResourceNotFoundException` with `httpError` 400).
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The modelled parameter error the record surface refuses a value it cannot use with, and the
/// `ErrorCode` a batch entry carries for a handle it cannot act on.
const INVALID_ARGUMENT_EXCEPTION: &str = "InvalidArgumentException";

/// AWS's sentence for a `QueueARN` naming a queue that does not exist on the record surface —
/// spelled out here, rather than borrowed from the crate, so the case pins the WORDING a client
/// matches on. Entirely fixed text: it quotes no identifier and no account.
const ABSENT_QUEUE_MESSAGE: &str = "The specified queue does not exist.";

/// The sentence a batch entry of the record surface carries for a receipt handle the queue holds
/// no record under and never issued, where the value is written as no handle of this service at
/// all and the operation addresses the queue's DEAD-LETTER records: the fault's CLASS and nothing
/// of the request. Spelled out here rather than borrowed from the crate, so the case pins the
/// WORDING a client matches on.
const UNISSUED_HANDLE_MESSAGE: &str = "The receipt handle is not valid.";

/// The sentence the same kind of value earns where the operation addresses the queue's OWN
/// records. Fixed text as well, spelled out for the same reason.
const UNISSUED_HANDLE_ON_THE_QUEUE_MESSAGE: &str = "The input receipt handle is invalid.";

/// The sentence a value WRITTEN as one of the opaque tokens a receive hands a handle out as earns
/// on either record path: that value quoted back, its one variable part.
fn not_a_valid_handle_message(value: &str) -> String {
    format!("The input receipt handle \"{value}\" is not a valid receipt handle.")
}

/// Whether `value` is written as one of those tokens — non-empty and entirely in the alphabet the
/// base64 encoding a handle is handed out under draws on — written out from the encoding itself
/// rather than taken from the producer under test.
fn written_as_a_handle_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|at| at.is_ascii_alphanumeric() || matches!(at, '+' | '/' | '='))
}

/// The whole sentence the entry of `operation` carrying `value` is reported in, by the rule the
/// surface states: the two ACKNOWLEDGEMENT batches word every handle the queue holds no record
/// under in one fixed sentence, whatever the value looks like, while the visibility updates and the
/// restore quote a value written as a token back and otherwise state the fixed sentence the record
/// path that operation addresses words the fault with — the dead-letter operations are the four
/// whose names say so.
fn unissued_handle_message(operation: &str, value: &str) -> String {
    if operation.starts_with("Acknowledge") {
        return UNISSUED_HANDLE_MESSAGE.to_string();
    }
    if written_as_a_handle_token(value) {
        return not_a_valid_handle_message(value);
    }
    if operation.contains("DeadLetter") {
        UNISSUED_HANDLE_MESSAGE.to_string()
    } else {
        UNISSUED_HANDLE_ON_THE_QUEUE_MESSAGE.to_string()
    }
}

/// The `@length` maximum of `QueueName` (`smithy_query(query="shape",shape="QueueName")` -> len
/// 1..128, pattern `^[a-zA-Z0-9_.-]+$`), which is the longest resource identifier a queue ARN of
/// this service carries.
const MAX_QUEUE_NAME_LENGTH: usize = 128;

/// An account id that is not this emulator's, in the `\d{12}` form every ARN member's modelled
/// pattern requires in that position.
const ANOTHER_ACCOUNT: &str = "210987654321";

/// A Region that is not the one the requests below are signed for.
const ANOTHER_REGION: &str = "us-west-2";

/// A queue ARN of `region` and `account` in `partition` naming the resource `resource`, which is
/// the form `QueueARN`'s own expression admits (`^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`).
fn queue_arn_of(partition: &str, region: &str, account: &str, resource: &str) -> String {
    format!("arn:{partition}:kinesis:{region}:{account}:queue/{resource}")
}

/// A queue ARN of this emulator's account in this Region, naming `resource`.
fn queue_arn(resource: &str) -> String {
    queue_arn_of("aws", REGION, engine::EMULATOR_ACCOUNT_ID, resource)
}

/// The queue RECORD operations: the five that carry a batch of `Entries` and the two receives,
/// each with the rest of a request its own input shape requires
/// (`smithy_query(query="operation",…)`: `Entries` of 1..10, each entry a `ReceiptHandle` and,
/// for the visibility updates, a `VisibilityTimeoutSeconds`).
///
/// The receives name the shortest wait their `WaitTimeSeconds` admits (`@range 1..20`), so a case
/// that expects no record never waits a long poll out.
fn record_operations() -> Vec<(&'static str, Value)> {
    vec![
        ("ReceiveQueueRecords", json!({ "WaitTimeSeconds": 1 })),
        (
            "ReceiveDeadLetterQueueRecords",
            json!({ "WaitTimeSeconds": 1 }),
        ),
        (
            "AcknowledgeQueueRecords",
            json!({ "Entries": [{ "ReceiptHandle": "receipt-handle-1" }] }),
        ),
        (
            "AcknowledgeDeadLetterQueueRecords",
            json!({ "Entries": [{ "ReceiptHandle": "receipt-handle-1" }] }),
        ),
        (
            "UpdateQueueRecordsVisibility",
            json!({
                "Entries": [{ "ReceiptHandle": "receipt-handle-1", "VisibilityTimeoutSeconds": 0 }]
            }),
        ),
        (
            "UpdateDeadLetterQueueRecordsVisibility",
            json!({
                "Entries": [{ "ReceiptHandle": "receipt-handle-1", "VisibilityTimeoutSeconds": 0 }]
            }),
        ),
        (
            "RestoreDeadLetterQueueRecords",
            json!({ "Entries": [{ "ReceiptHandle": "receipt-handle-1" }] }),
        ),
    ]
}

/// The queue CONTROL plane operations that address a queue by its `QueueARN`: the read, the
/// update (whose `QueueAttributes` is `@required`) and the delete.
fn control_plane_operations() -> Vec<(&'static str, Value)> {
    vec![
        ("DescribeQueue", json!({})),
        (
            "UpdateQueue",
            json!({ "QueueAttributes": { "VisibilityTimeoutSeconds": 45 } }),
        ),
        ("DeleteQueue", json!({})),
    ]
}

/// The five batch operations of the record surface, each with one entry of the shape its own
/// request-entry list declares.
fn batch_operations() -> Vec<(&'static str, Value)> {
    record_operations()
        .into_iter()
        .filter(|(_, template)| template.get("Entries").is_some())
        .collect()
}

/// One request for an operation against `arn`: the operation's own required members, with the ARN
/// the case addresses filled in.
fn request(template: &Value, arn: &str) -> Value {
    let mut body = template.clone();
    body["QueueARN"] = json!(arn);
    body
}

/// One data stream in the on-demand capacity mode queues are supported on, waited for until the
/// service reports it `ACTIVE`; answers its `StreamARN`.
async fn on_demand_stream(emulator: &Emulator, case: &str, name: &str) -> String {
    emulator
        .ok(
            case,
            "CreateStream",
            &json!({
                "StreamName": name,
                "StreamModeDetails": { "StreamMode": "ON_DEMAND" },
            }),
        )
        .await;
    poll_until_active(emulator, case, name).await;
    crate::stream_tags::stream_arn(REGION, name)
}

/// One queue on `stream_arn`, created over the wire and made `ACTIVE` in the STORE rather than
/// waited for: the instant its create armed the transition for is brought forward, which is what
/// the clock does for it on its own, so a case never waits a span out.
async fn active_queue(emulator: &Emulator, case: &str, name: &str, stream_arn: &str) -> String {
    let created = emulator
        .ok(
            case,
            "CreateQueue",
            &json!({
                "QueueName": name,
                "StreamConfigurationList": [{ "StreamARN": stream_arn }],
            }),
        )
        .await;
    let arn = created["QueueDescription"]["QueueARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a create reports the queue's ARN, got {created}"))
        .to_string();
    {
        let store = emulator.store();
        let mut held = store.lock();
        let queue = held
            .queues
            .get_mut(&RegionalName::new(REGION, name))
            .unwrap_or_else(|| panic!("case {case}: the create stored the queue {name}"));
        queue.active_at = SystemTime::now();
    }
    arn
}

/// Make the removal a delete armed for the queue `name` fall due AT ONCE — what the clock does for
/// it once the removal span has passed — so a case can address a queue that no longer exists
/// without waiting that span out.
fn settle_removal(emulator: &Emulator, case: &str, name: &str) {
    let store = emulator.store();
    let mut held = store.lock();
    let queue = held
        .queues
        .get_mut(&RegionalName::new(REGION, name))
        .unwrap_or_else(|| panic!("case {case}: the create stored the queue {name}"));
    queue.deleted_at = Some(SystemTime::now());
}

/// The resource identifier `arn` addresses: the segment after the last `/`.
fn resource_in(arn: &str) -> &str {
    arn.rsplit_once('/').map_or(arn, |(_, resource)| resource)
}

/// Every well-formed `QueueARN` this account and Region hold no queue under, each with the case it
/// stands for: `held` is the ARN of a queue the account DOES hold, `removed` one whose removal has
/// fallen due.
fn absent_queue_arns(held: &str, removed: &str) -> Vec<(&'static str, String)> {
    let held_resource = resource_in(held).to_string();
    vec![
        ("a queue that was never created", queue_arn("never-created")),
        (
            "a queue whose removal has fallen due",
            removed.to_string(),
        ),
        (
            "the held queue's name rather than the identifier its create minted",
            queue_arn("held"),
        ),
        (
            "the held queue's identifier under another account",
            queue_arn_of("aws", REGION, ANOTHER_ACCOUNT, &held_resource),
        ),
        (
            "the held queue's identifier in another partition",
            queue_arn_of(
                "aws-us-gov",
                REGION,
                engine::EMULATOR_ACCOUNT_ID,
                &held_resource,
            ),
        ),
        (
            "a resource identifier at the longest a name of this service may be",
            queue_arn(&"q".repeat(MAX_QUEUE_NAME_LENGTH)),
        ),
    ]
}

/// The two queues every case below is set up against: one this account and Region hold, and one
/// whose removal has fallen due. Answers both ARNs.
async fn held_and_removed_queues(emulator: &Emulator, stream: &str) -> (String, String) {
    let held = active_queue(emulator, "setup", "held", stream).await;
    let removed = active_queue(emulator, "setup", "removed", stream).await;
    emulator
        .ok("setup", "DeleteQueue", &json!({ "QueueARN": &removed }))
        .await;
    settle_removal(emulator, "setup", "removed");
    (held, removed)
}

/// Every operation of the queue RECORD surface refuses a `QueueARN` naming no queue of this
/// account and Region with the one fixed sentence, whatever operation it reached and however the
/// queue fails to exist.
#[tokio::test]
async fn the_record_surface_refuses_an_absent_queue_with_one_fixed_sentence() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "queue-absence").await;
    let (held, removed) = held_and_removed_queues(&emulator, &stream).await;

    for (row, arn) in absent_queue_arns(&held, &removed) {
        for (operation, template) in record_operations() {
            let case = format!("{operation}/{row}");
            let (status, response) = emulator.call(operation, &request(&template, &arn)).await;
            assert_eq!(
                status, 400,
                "case {case}: expected the not-found refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, RESOURCE_NOT_FOUND_EXCEPTION,
                "case {case}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {code:?} in {response}"
            );
            let message = error_message(&response);
            assert_eq!(
                message, ABSENT_QUEUE_MESSAGE,
                "case {case}: expected {ABSENT_QUEUE_MESSAGE:?}, got {message:?}"
            );
            // The same requirement read the other way: the sentence quotes nothing of the request
            // and nothing of this account.
            assert!(
                !message.contains(engine::EMULATOR_ACCOUNT_ID),
                "case {case}: expected the account id to be withheld, got {message:?}"
            );
            let resource = resource_in(&arn);
            assert!(
                !message.contains(resource),
                "case {case}: expected the identifier {resource:?} to be withheld, got {message:?}"
            );
        }
    }
}

/// The queue CONTROL plane states the same miss in this service's own missing-resource sentence,
/// which names the resource the ARN addressed and the account holding none under it — so the
/// wording follows the OPERATION the request reached, not the word "queue".
#[tokio::test]
async fn the_control_plane_refuses_an_absent_queue_naming_the_resource_it_addressed() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "queue-absence-control").await;
    let (held, removed) = held_and_removed_queues(&emulator, &stream).await;

    for (row, arn) in absent_queue_arns(&held, &removed) {
        for (operation, template) in control_plane_operations() {
            let case = format!("{operation}/{row}");
            let (status, response) = emulator.call(operation, &request(&template, &arn)).await;
            assert_eq!(
                status, 400,
                "case {case}: expected the not-found refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, RESOURCE_NOT_FOUND_EXCEPTION,
                "case {case}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {code:?} in {response}"
            );
            let expected = format!(
                "Queue {} under account {} not found.",
                resource_in(&arn),
                engine::EMULATOR_ACCOUNT_ID
            );
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// The contrast: a queue this account and Region DO hold earns no not-found refusal from any of
/// the same operations, so the sentences above report the LOOKUP and not the operation.
///
/// The destructive one is last, and its own answer is the proof that the ARN resolved.
#[tokio::test]
async fn a_held_queue_earns_no_not_found_refusal_from_any_queue_operation() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "queue-presence").await;
    let held = active_queue(&emulator, "setup", "held", &stream).await;

    let mut operations = record_operations();
    operations.extend(control_plane_operations());
    // The delete removes the queue every other row addresses, so it runs once the rest have.
    operations.sort_by_key(|(operation, _)| *operation == "DeleteQueue");
    for (operation, template) in operations {
        let (status, response) = emulator.call(operation, &request(&template, &held)).await;
        assert_eq!(
            status, 200,
            "case {operation}: expected a held queue to be served, got {status} with body \
             {response}"
        );
        let message = error_message(&response);
        assert_ne!(
            message, ABSENT_QUEUE_MESSAGE,
            "case {operation}: expected no not-found refusal for a held queue, got {response}"
        );
    }
}

/// A `QueueARN` the member's own expression admits and this request cannot address a queue by
/// never reaches a lookup: a handler of the record surface refuses it on its FORM, naming the
/// part of the grammar it breaks — reproducing the submitted identifier for the clause that faults
/// the queue NAME it carries, and quoting no part of it for every clause that faults a segment of
/// the ARN's structure, where the value could not be read as an identifier at all, or where the
/// name it carries is past the length a name of this service may be and so is no name to quote.
///
/// The rows include an identifier that is malformed AND of another Region, which is answered for
/// the identifier: the Region the request reached is a requirement on the REQUEST, held to once
/// the value reads as a queue ARN at all.
#[tokio::test]
async fn a_malformed_queue_arn_is_refused_on_its_form() {
    let emulator = Emulator::new();

    // Each row: the case, an ARN inside `QueueARN`'s own `@length` and `@pattern` that names no
    // queue this request could reach, and the part of the grammar it breaks.
    let cases: Vec<(&str, String, String)> = vec![
        (
            "an extra path segment after the queue's identifier",
            format!("{}/extra", queue_arn("0123456789abcdef")),
            "queue name contains invalid characters.".to_string(),
        ),
        (
            "a resource identifier longer than a name of this service may be",
            queue_arn(&"q".repeat(MAX_QUEUE_NAME_LENGTH + 1)),
            "queue name contains invalid characters.".to_string(),
        ),
        (
            "an identifier longer than a name may be, in another Region",
            queue_arn_of(
                "aws",
                ANOTHER_REGION,
                engine::EMULATOR_ACCOUNT_ID,
                &"q".repeat(MAX_QUEUE_NAME_LENGTH + 1),
            ),
            "queue name contains invalid characters.".to_string(),
        ),
        (
            "no Region at all",
            queue_arn_of("aws", "", engine::EMULATOR_ACCOUNT_ID, "a-queue"),
            "missing region.".to_string(),
        ),
        (
            "another Region than the one the request was signed for",
            queue_arn_of(
                "aws",
                ANOTHER_REGION,
                engine::EMULATOR_ACCOUNT_ID,
                "0123456789abcdef",
            ),
            format!("region must be '{REGION}'."),
        ),
        (
            "a resource that is not a queue's",
            format!(
                "arn:aws:kinesis:{REGION}:{account}:stream/s:{account}:queue/x",
                account = engine::EMULATOR_ACCOUNT_ID
            ),
            "resource must start with 'queue/'.".to_string(),
        ),
    ];
    for (row, arn, reason) in cases {
        for (operation, template) in record_operations() {
            let case = format!("{operation}/{row}");
            let (status, response) = emulator.call(operation, &request(&template, &arn)).await;
            assert_eq!(
                status, 400,
                "case {case}: expected the form refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, INVALID_ARGUMENT_EXCEPTION,
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
            );
            // The queue-name clause reproduces the submitted identifier, and withholds it where
            // the name it carries is past the length a name of this service may be.
            let quotes_value = reason == "queue name contains invalid characters."
                && !row.contains("longer than a name");
            let expected = if quotes_value {
                format!("Value {arn} for parameter QueueARN is invalid. Reason: {reason}")
            } else {
                format!("Value for parameter QueueARN is invalid. Reason: {reason}")
            };
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
            // The same requirement read the other way: a clause faulting the ARN's structure
            // reflects no part of the submitted identifier back, and the clause faulting the queue
            // name reproduces the whole of it.
            assert_eq!(
                message.contains(&arn),
                quotes_value,
                "case {case}: expected the submitted value {}, got {message:?}",
                if quotes_value { "reproduced" } else { "withheld" }
            );
        }
    }
}

/// The sentence is the PATH's and not one batch size's: a batch carrying one entry and one
/// carrying the ten its member admits report the same `ErrorCode` and the same sentence in every
/// slot, on every batch operation of the record surface.
///
/// The rows span what the rule generalises over: the operation, the number of entries the batch
/// carries (each bound its `@length` 1..10 publishes), and which slot of the batch is read back.
#[tokio::test]
async fn every_slot_of_a_batch_states_the_one_sentence_whatever_the_batch_carries() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "queue-entry-counts").await;
    let held = active_queue(&emulator, "setup", "counted", &stream).await;

    // The bounds `Entries` publishes (`smithy_query(query="shape",
    // shape="UpdateQueueRecordsVisibilityRequestEntries")` -> `@length` 1..10), so the rows sit at
    // each end of the range the member admits rather than at a count this corpus happened to send.
    for count in [1_usize, 10] {
        for (operation, template) in batch_operations() {
            let case = format!("{operation}/{count} unissued entries");
            let mut body = request(&template, &held);
            let entry = body["Entries"][0].clone();
            let entries: Vec<Value> = (1..=count)
                .map(|position| {
                    let mut built = entry.clone();
                    built["ReceiptHandle"] = json!(format!("unissued-handle-{position:02}"));
                    built
                })
                .collect();
            body["Entries"] = json!(entries);

            let response = emulator.ok(&case, operation, &body).await;
            assert_eq!(
                response["Successful"].as_array().map(Vec::len),
                Some(0),
                "case {case}: expected nothing to succeed, got {response}"
            );
            assert_eq!(
                response["Failed"].as_array().map(Vec::len),
                Some(count),
                "case {case}: expected one failed entry per entry sent, got {response}"
            );
            for position in 1..=count {
                let slot = &response["Failed"][position - 1];
                assert_eq!(
                    slot["ReceiptHandle"].as_str(),
                    Some(format!("unissued-handle-{position:02}").as_str()),
                    "case {case}: expected slot {position} to name the handle it carried, got \
                     {response}"
                );
                assert_eq!(
                    slot["ErrorCode"].as_str(),
                    Some(INVALID_ARGUMENT_EXCEPTION),
                    "case {case}: expected {INVALID_ARGUMENT_EXCEPTION} in slot {position}, got \
                     {response}"
                );
                let expected =
                    unissued_handle_message(operation, &format!("unissued-handle-{position:02}"));
                assert_eq!(
                    slot["ErrorMessage"].as_str(),
                    Some(expected.as_str()),
                    "case {case}: expected {expected:?} in slot {position}, got {response}"
                );
            }
        }
    }
}

/// A batch entry whose receipt handle is not one the queue holds a record under is reported
/// inside the 200, under the `ErrorCode` of the four its own member documents that is about the
/// value the entry carried, and in the sentence the record surface words that fault with — over
/// every batch operation of the surface, every way a handle names no record, and every way a
/// handle can be written.
///
/// WHICH sentence depends on the operation family: the two acknowledgements word the whole class in
/// one fixed sentence, while the visibility updates and the restore quote a value written as one of
/// the opaque tokens a receive hands a handle out as and state the fixed sentence of the record path
/// they address for any other value. Which of several handles was rejected is read off the
/// `ReceiptHandle` the entry reports beside it either way.
#[tokio::test]
async fn a_receipt_handle_the_queue_never_issued_fails_its_entry_rather_than_the_request() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "setup", "queue-handles").await;
    let held = active_queue(&emulator, "setup", "held", &stream).await;
    // A second queue, so a handle of ANOTHER queue is one of the rows: a handle belongs to the
    // queue that issued it.
    let sibling = active_queue(&emulator, "setup", "sibling", &stream).await;

    // Each row: the case and a handle the held queue holds no record under. The rows span how the
    // value is WRITTEN — a word, a word carrying a character no encoded token does, a hex digest, a
    // complete encoded token, an unterminated group of the same alphabet, and a token of the very
    // form a receive mints. The sibling queue's identifier is a handle of neither queue, so it is
    // one of the rows too.
    let handles: Vec<(&str, String)> = vec![
        ("a handle the service never issued", "not-a-handle".to_string()),
        (
            "a handle carrying a character no encoded token does",
            "unissued_receipt_handle".to_string(),
        ),
        (
            "a hex digest of the length a handle folds one into",
            "0".repeat(64),
        ),
        (
            "another queue's identifier used as a handle",
            resource_in(&sibling).to_string(),
        ),
        (
            // Written the way this service hands a handle out: a complete encoded token, whose
            // payload here is the text `not-a-receipt-handle`.
            "an encoded token no receive handed out",
            "bm90LWEtcmVjZWlwdC1oYW5kbGU=".to_string(),
        ),
        (
            // The same alphabet and a payload that is text too, but the encoding is not
            // terminated.
            "an unterminated group of the same alphabet",
            "bm90LWlzc3VlZC1oZXJl".to_string(),
        ),
        (
            // A handle of the FORM this service mints: the encoding of a hex identifier, which a
            // receive hands out ([`crate::state::receipt_handle`]) — this one of a delivery no
            // queue made.
            "a handle of the form a receive hands out",
            aws_smithy_types::base64::encode("f".repeat(64)),
        ),
        (
            // A token's alphabet broken by a space, which no encoded token carries.
            "a token interrupted by a space",
            "AQEB not a token".to_string(),
        ),
    ];
    for (row, handle) in handles {
        for (operation, template) in batch_operations() {
            let expected = unissued_handle_message(operation, &handle);
            let case = format!("{operation}/{row}");
            let mut body = request(&template, &held);
            body["Entries"][0]["ReceiptHandle"] = json!(handle);
            let response = emulator.ok(&case, operation, &body).await;
            assert_eq!(
                response["Successful"].as_array().map(Vec::len),
                Some(0),
                "case {case}: expected nothing to succeed, got {response}"
            );
            let failed = &response["Failed"][0];
            assert_eq!(
                failed["ReceiptHandle"].as_str(),
                Some(handle.as_str()),
                "case {case}: expected the entry to name the handle it carried, got {response}"
            );
            assert_eq!(
                failed["ErrorCode"].as_str(),
                Some(INVALID_ARGUMENT_EXCEPTION),
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {response}"
            );
            assert_eq!(
                failed["ErrorMessage"].as_str(),
                Some(expected.as_str()),
                "case {case}: expected {expected:?}, got {response}"
            );
            // The same requirement read the other way: the sentence names the value the entry
            // presented exactly where the rule quotes it, and withholds it everywhere else — so an
            // acknowledgement entry never carries it, whatever the value looks like.
            assert_eq!(
                expected.contains(handle.as_str()),
                written_as_a_handle_token(&handle) && !operation.starts_with("Acknowledge"),
                "case {case}: expected the rejected value quoted only where it is written as a \
                 token and the operation quotes it, got {expected:?}"
            );
        }
    }
}
