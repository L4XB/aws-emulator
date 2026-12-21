// SPDX-License-Identifier: CC0-1.0

//! Which of the two modelled faults a `QueueUrl` that resolves no queue earns, driven over
//! the wire through the shared harness in [`super::support`].
//!
//! The rule under test: **this endpoint answers for exactly ONE account, so a value supplied
//! for a `QueueUrl` is one of its own addresses when its path names THAT account's id — the
//! queue being the one segment that follows — or when it carries no path at all and is
//! shaped like a `QueueName`. One of its own addresses that names no queue this region holds
//! is refused `QueueDoesNotExist` (HTTP 400, legacy code
//! `AWS.SimpleQueueService.NonExistentQueue`) with AWS's fixed sentence, whatever else its
//! path carries. Anything else is no address this endpoint serves — a path naming another
//! account's id or no account id at all, a url naming an endpoint with no queue path under
//! it, a lone value shaped like no queue name — and is refused `InvalidAddress` (HTTP 404,
//! legacy code `InvalidAddress`) reading "The address <where the value points> is not valid
//! for this endpoint."**
//!
//! The two classes carry different statuses (404 against 400) and opposite remediations: a
//! caller told its queue is gone goes looking for a deleted or recreatable queue, while a
//! caller told its address is unusable fixes the string it sent. A client that keys retries
//! or create-on-absence logic on one when the service means the other takes the wrong branch
//! every time.
//!
//! The rows span what the rule generalises over: WHOSE account the path names (this one,
//! another one, none at all), WHAT follows the account id (the queue's name, a further
//! segment, nothing), whether the value carries an authority of its own, a path alone or
//! neither (a queue ARN, a lone value shaped like no name), and WHICH queue the row is built
//! from — a LIVE queue, so that nothing but the address form makes the call fail. They span
//! the OPERATION as well (the queue's attributes read and written, which is where a client
//! meets this refusal first) and both WIRE SURFACES this one API is published over, each
//! naming the class by its own code.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    account, call_with_headers, create_ok_in, emulator, error_shape, expected_arn_in,
    expected_url_in, header_of, host_in, message_of, query_call, query_document, query_member,
    QueryField, OTHER_ACCOUNT, QUERY_ERROR_HEADER, REGION,
};

/// AWS's fixed sentence for a queue this endpoint does not hold, written out rather than
/// read off the service: the message carries no value of the request, so it has no variable
/// part at all.
const ABSENT_QUEUE_SENTENCE: &str = "The specified queue does not exist.";

/// The sentence the WSDL-versioned AWS Query surface words that same class with.
const ABSENT_QUEUE_QUERY_SENTENCE: &str =
    "The specified queue does not exist for this wsdl version.";

/// The modelled shape ids the two classes are named by on the JSON surface, from the model
/// (`smithy_query(query="operation", operation="GetQueueAttributes",
/// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`,
/// which binds `InvalidAddress` with `httpError` 404 and `QueueDoesNotExist` with 400).
const INVALID_ADDRESS_SHAPE: &str = "com.amazonaws.sqs#InvalidAddress";
const ABSENT_QUEUE_SHAPE: &str = "com.amazonaws.sqs#QueueDoesNotExist";

/// The legacy query codes the model's `awsQueryError` binds to those two shapes, beside the
/// fault side a refusal the caller caused is reported under.
const INVALID_ADDRESS_REPORT: &str = "InvalidAddress;Sender";
const ABSENT_QUEUE_REPORT: &str = "AWS.SimpleQueueService.NonExistentQueue;Sender";

/// How Amazon SQS words the refusal of a value that is no queue address this endpoint
/// serves, for the `address` that value points at.
fn invalid_address_sentence(address: &str) -> String {
    format!("The address {address} is not valid for this endpoint.")
}

/// What a row expects the service to answer.
enum Fault {
    /// `QueueDoesNotExist`: an address of this endpoint whose queue is not here.
    AbsentQueue,
    /// `InvalidAddress`, naming this address: no address this endpoint serves.
    NotAnAddress(String),
}

/// One row: a value supplied for a `QueueUrl` and the fault it earns.
struct Row {
    /// What the row is about, for the assertion messages.
    case: &'static str,
    /// The value the request carries where its `QueueUrl` goes.
    value: String,
    /// The fault it must be refused with.
    fault: Fault,
}

/// The queue every row is built around: it EXISTS, so nothing but the form of the address
/// can make a call about it fail. Its name holds only characters
/// `CreateQueueRequest$QueueName` admits.
const LIVE_QUEUE_NAME: &str = "url-fault-live-queue";

/// Every row of the table, as a function of the live queue's own name and ARN.
///
/// The `InvalidAddress` rows carry the address each refusal must name: the endpoint root the
/// value's own url points at, the endpoint the REQUEST reached for a value carrying only a
/// path, and the value itself for one that points at no endpoint at all.
fn rows(live_arn: &str) -> Vec<Row> {
    let endpoint = host_in(REGION);
    let root = format!("https://{endpoint}/");
    let live = expected_url_in(REGION, LIVE_QUEUE_NAME);
    vec![
        // This account's addresses, naming no queue this region holds.
        Row {
            case: "this account's url of a name no queue carries",
            value: expected_url_in(REGION, "url-fault-never-created"),
            fault: Fault::AbsentQueue,
        },
        Row {
            case: "a bare name no queue of this account carries",
            value: "url-fault-never-created".to_string(),
            fault: Fault::AbsentQueue,
        },
        Row {
            case: "the live queue's url with one further path segment",
            value: format!("{live}/inbound"),
            fault: Fault::AbsentQueue,
        },
        Row {
            case: "the live queue's account-and-name path with one further segment",
            value: format!("{}/{LIVE_QUEUE_NAME}/inbound", account()),
            fault: Fault::AbsentQueue,
        },
        Row {
            case: "this account's id with no queue name after it",
            value: format!("https://{endpoint}/{}/", account()),
            fault: Fault::AbsentQueue,
        },
        Row {
            case: "a value carrying no text at all",
            value: String::new(),
            fault: Fault::AbsentQueue,
        },
        // Values that are no address this endpoint serves.
        Row {
            case: "another account's url of the live queue's name",
            value: format!("https://{endpoint}/{OTHER_ACCOUNT}/{LIVE_QUEUE_NAME}"),
            fault: Fault::NotAnAddress(root.clone()),
        },
        Row {
            case: "another account's url on another endpoint this emulator answers on",
            value: format!("http://127.0.0.1:40193/{OTHER_ACCOUNT}/{LIVE_QUEUE_NAME}"),
            fault: Fault::NotAnAddress("http://127.0.0.1:40193/".to_string()),
        },
        Row {
            case: "another account's path with no endpoint before it",
            value: format!("{OTHER_ACCOUNT}/{LIVE_QUEUE_NAME}"),
            fault: Fault::NotAnAddress(root.clone()),
        },
        Row {
            case: "a url naming no account id at all",
            value: format!("https://{endpoint}/{LIVE_QUEUE_NAME}"),
            fault: Fault::NotAnAddress(root.clone()),
        },
        Row {
            case: "a path whose first segment is a word, not an account id",
            value: format!("/queue-owner/{LIVE_QUEUE_NAME}"),
            fault: Fault::NotAnAddress(root.clone()),
        },
        Row {
            case: "an endpoint root with no queue path under it",
            value: root.clone(),
            fault: Fault::NotAnAddress(root),
        },
        Row {
            case: "the live queue's own ARN",
            value: live_arn.to_string(),
            fault: Fault::NotAnAddress(live_arn.to_string()),
        },
        Row {
            case: "a lone value holding characters no queue name admits",
            value: "url fault!".to_string(),
            fault: Fault::NotAnAddress("url fault!".to_string()),
        },
    ]
}

/// The JSON-surface request each operation is driven with, carrying `value` where its
/// `QueueUrl` goes and everything else well formed — so the only thing the answer can be
/// about is the address.
fn request(operation: &str, value: &str) -> Value {
    match operation {
        "SetQueueAttributes" => {
            json!({"QueueUrl": value, "Attributes": {"VisibilityTimeout": "10"}})
        }
        _ => json!({"QueueUrl": value, "AttributeNames": ["QueueArn"]}),
    }
}

/// The SAME request in the form the AWS Query surface carries it.
fn query_fields(operation: &str, value: &str) -> Vec<QueryField> {
    let mut fields: Vec<QueryField> = vec![("QueueUrl", value.to_string())];
    match operation {
        "SetQueueAttributes" => fields.extend([
            ("Attribute.1.Name", "VisibilityTimeout".to_string()),
            ("Attribute.1.Value", "10".to_string()),
        ]),
        _ => fields.push(("AttributeName.1", "QueueArn".to_string())),
    }
    fields
}

/// The operations the table is driven through: the attribute read and the attribute write,
/// which are the two the recorded probes used.
const OPERATIONS: &[&str] = &["GetQueueAttributes", "SetQueueAttributes"];

/// What the JSON surface must answer for `fault`: the status, the shape id, the sentence and
/// the legacy report.
fn expected_json(fault: &Fault) -> (u16, &'static str, String, &'static str) {
    match fault {
        Fault::AbsentQueue => (
            400,
            ABSENT_QUEUE_SHAPE,
            ABSENT_QUEUE_SENTENCE.to_string(),
            ABSENT_QUEUE_REPORT,
        ),
        Fault::NotAnAddress(address) => (
            404,
            INVALID_ADDRESS_SHAPE,
            invalid_address_sentence(address),
            INVALID_ADDRESS_REPORT,
        ),
    }
}

/// What the AWS Query surface must answer for `fault`: the status, the legacy code and that
/// surface's own sentence for the class.
fn expected_query(fault: &Fault) -> (u16, &'static str, String) {
    match fault {
        Fault::AbsentQueue => (
            400,
            "AWS.SimpleQueueService.NonExistentQueue",
            ABSENT_QUEUE_QUERY_SENTENCE.to_string(),
        ),
        Fault::NotAnAddress(address) => {
            (404, "InvalidAddress", invalid_address_sentence(address))
        }
    }
}

/// Every form of value that resolves no queue is refused with the class its OWN fault has,
/// on the JSON surface every current SDK sends.
#[tokio::test]
async fn each_unresolved_queue_url_earns_the_class_of_its_own_fault() {
    let router = live_queue_emulator().await;
    let live_arn = expected_arn_in(REGION, LIVE_QUEUE_NAME);

    for row in rows(&live_arn) {
        let (status, shape, sentence, report) = expected_json(&row.fault);
        for operation in OPERATIONS.iter().copied() {
            let (answered, headers, parsed) =
                call_with_headers(&router, operation, &request(operation, &row.value)).await;
            assert_eq!(
                (
                    answered,
                    error_shape(&parsed),
                    message_of(&parsed),
                    header_of(&headers, QUERY_ERROR_HEADER),
                ),
                (
                    status,
                    shape.to_string(),
                    sentence.clone(),
                    Some(report.to_string()),
                ),
                "case {operation} on {} ({:?}): expected {status} {shape} reading \
                 {sentence:?} reported as {report:?}, got {answered} with {parsed}",
                row.case,
                row.value
            );
        }
    }
}

/// The same table on the AWS Query surface, which names each class by the legacy code the
/// model binds to it and words the absent-queue class with its own sentence — so neither
/// surface's wording or code can drift into the other's.
#[tokio::test]
async fn the_query_surface_names_each_class_by_its_legacy_code() {
    let router = live_queue_emulator().await;
    let live_arn = expected_arn_in(REGION, LIVE_QUEUE_NAME);

    for row in rows(&live_arn) {
        let (status, code, sentence) = expected_query(&row.fault);
        for operation in OPERATIONS.iter().copied() {
            let answer = query_call(&router, operation, &query_fields(operation, &row.value)).await;
            let document = query_document(&answer, row.case);
            assert_eq!(
                (
                    answer.status,
                    query_member(&document, "Code"),
                    query_member(&document, "Message"),
                    query_member(&document, "Type"),
                ),
                (
                    status,
                    Some(code.to_string()),
                    Some(sentence.clone()),
                    Some("Sender".to_string()),
                ),
                "case {operation} on {} ({:?}): expected {status} {code} reading \
                 {sentence:?}, got {} with {}",
                row.case,
                row.value,
                answer.status,
                answer.body
            );
        }
    }
}

/// None of those refusals touches the live queue the rows are built from: it answers its own
/// ARN before and after the whole table, through the url the create minted.
#[tokio::test]
async fn a_refused_address_leaves_the_queue_it_nearly_named_alone() {
    let router = live_queue_emulator().await;
    let live_arn = expected_arn_in(REGION, LIVE_QUEUE_NAME);
    let before = reported_arn(&router, "before the table").await;

    for row in rows(&live_arn) {
        for operation in OPERATIONS.iter().copied() {
            let (status, _, parsed) =
                call_with_headers(&router, operation, &request(operation, &row.value)).await;
            assert!(
                (400..500).contains(&status),
                "case {operation} on {}: expected a client refusal, got {status} with {parsed}",
                row.case
            );
        }
    }

    let after = reported_arn(&router, "after the table").await;
    assert_eq!(
        (before.as_str(), after.as_str()),
        (live_arn.as_str(), live_arn.as_str()),
        "case the live queue: expected it to report {live_arn:?} before and after the table, \
         got {before:?} and {after:?}"
    );
}

/// The ARN the live queue reports through the url the create minted.
async fn reported_arn(router: &MultiServiceRouter, case: &str) -> String {
    let url = expected_url_in(REGION, LIVE_QUEUE_NAME);
    let (status, _, parsed) = call_with_headers(
        router,
        "GetQueueAttributes",
        &json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the live queue {case}: expected HTTP 200, got {status} with {parsed}"
    );
    parsed["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case the live queue {case}: expected a QueueArn, got {parsed}"))
        .to_string()
}

/// The emulator with the one live queue every row is built around, and nothing else.
async fn live_queue_emulator() -> MultiServiceRouter {
    let router = emulator();
    let _ = create_ok_in(&router, REGION, LIVE_QUEUE_NAME, &json!({})).await;
    assert_ne!(
        OTHER_ACCOUNT,
        account(),
        "case the other account: the rows need an account that is not this emulator's"
    );
    router
}
