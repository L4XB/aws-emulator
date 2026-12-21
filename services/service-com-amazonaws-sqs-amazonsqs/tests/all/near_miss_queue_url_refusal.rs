// SPDX-License-Identifier: CC0-1.0

//! The refusal an address that is ONE CHARACTER away from a live queue's earns.
//!
//! The rule under test: **a queue address this account holds no queue under is refused
//! `QueueDoesNotExist` with the fixed sentence of the wire surface the request arrived on,
//! however SMALL the difference between that address and one a queue does answer to — and
//! the queue it nearly names is left exactly as it was.** Resolution is by the whole
//! address: the owner account and the queue name are matched entire, so a single replaced,
//! dropped or appended character names a different queue, and "a different queue" and "a
//! queue that was never created" are one condition with one answer.
//!
//! That is the shape a deletion-verification client probes with: a CloudFormation or CDK
//! suite reads a queue's physical id, mutates one character of it, and asserts the refusal
//! sentence — so a near miss that answered a different sentence from the one an absent
//! queue answers, or that touched the live queue beside it, would be read as a delete that
//! did not take effect.
//!
//! The rows span WHERE in the address the one-character edit lands (the name's last
//! character, its first, an interior character's case, an interior separator, a character
//! dropped and a character appended), WHICH operation
//! resolves the address (reads, a write, a receive and the delete that would destroy the
//! live queue if resolution were loose) and WHICH of this API's two wire surfaces the
//! request arrived on, each with its own fixed sentence. The live queue answering before
//! and after the whole table is the positive control: every probe is refused, and none of
//! them disturbs it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    account, call, create_ok, error_code, message_of, query_call, query_document, query_member,
    QueryField, HOST,
};

/// AWS's own sentence for a queue the account does not hold, on the `awsJson1_0` surface
/// every current SDK sends — written out here, rather than read off the service, so the
/// text a near-miss probe reads is pinned to what AWS serves.
///
/// RECORDED: the message carries no value of the request; the error CODE
/// (`AWS.SimpleQueueService.NonExistentQueue` / `QueueDoesNotExist`, the model's
/// `awsQueryError` for the shape) is what identifies the condition.
const AWS_SENTENCE: &str = "The specified queue does not exist.";

/// The sentence the WSDL-versioned AWS Query surface words the same class with, so neither
/// surface's wording can drift into the other's.
const QUERY_SURFACE_SENTENCE: &str = "The specified queue does not exist for this wsdl version.";

/// The legacy query code this class is named by, from the model's `awsQueryError.code`
/// (`smithy_query(query="shape", shape="QueueDoesNotExist",
/// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`).
const NON_EXISTENT_QUEUE_CODE: &str = "AWS.SimpleQueueService.NonExistentQueue";

/// The fault side a refusal the caller caused is reported under on that surface.
const SENDER_FAULT: &str = "Sender";

/// The queue that EXISTS, whose address every row of the table is one character away from.
///
/// Its name uses only characters `CreateQueueRequest$QueueName` admits — alphanumerics,
/// hyphens and underscores (`smithy_query(query="shape", shape="CreateQueueRequest",
/// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`)
/// — and so does every edit of it below, so each probe is a well-formed queue ADDRESS whose
/// queue is simply absent rather than a value that is no address at all.
const LIVE_QUEUE_NAME: &str = "near-miss-live-queue";

/// `value` with the character at `index` replaced by `replacement`: one of the three
/// one-character edits the rows are built from.
fn replacing(value: &str, index: usize, replacement: char) -> String {
    let mut characters: Vec<char> = value.chars().collect();
    characters[index] = replacement;
    characters.into_iter().collect()
}

/// `value` with the character at `index` dropped.
fn without(value: &str, index: usize) -> String {
    let mut characters: Vec<char> = value.chars().collect();
    characters.remove(index);
    characters.into_iter().collect()
}

/// The owner account id of the live queue with its LAST digit moved on by one: an account
/// that is not this emulator's, reached by editing one character of an address that
/// resolves. Derived from the account the emulator presents rather than written out, so the
/// row stays a one-character edit whatever that account is.
fn neighbouring_account() -> String {
    let account = account();
    let last = account.chars().count() - 1;
    let digit = account
        .chars()
        .next_back()
        .and_then(|character| character.to_digit(10))
        .expect("an account id ends in a digit");
    let shifted = char::from_digit((digit + 1) % 10, 10).expect("a digit shifts to a digit");
    replacing(account, last, shifted)
}

/// Every one-character edit of the LIVE queue's NAME, as `(case, name)`.
fn edited_names() -> Vec<(&'static str, String)> {
    let live = LIVE_QUEUE_NAME;
    let last = live.chars().count() - 1;
    vec![
        ("its final character replaced", replacing(live, last, 'x')),
        ("its first character replaced", replacing(live, 0, 'f')),
        (
            "an interior character upper-cased",
            replacing(live, 5, 'M'),
        ),
        (
            "an interior separator replaced by an underscore",
            replacing(live, 4, '_'),
        ),
        ("its final character dropped", without(live, last)),
        ("one character appended", format!("{live}x")),
    ]
}

/// Every address one character away from the live queue's url, as `(case, url, probed)`:
/// the name edits above. `probed` is the value the caller supplied that the refusal may not
/// report back.
///
/// An edit landing in the OWNER ACCOUNT id is deliberately not among them: this endpoint
/// answers for one account's addresses, so such an edit makes the value no address it serves
/// at all rather than one naming an absent queue, and that class belongs to the addressing
/// suite (`tests/all/queue_url_endpoint_form.rs`).
fn near_miss_urls() -> Vec<(String, String, String)> {
    edited_names()
        .into_iter()
        .map(|(case, name)| {
            (
                format!("a url with {case}"),
                format!("https://{HOST}/{}/{name}", account()),
                name,
            )
        })
        .collect()
}

/// The operations each address is driven through on the JSON surface: two reads, a write,
/// a receive, a tag read — and the DELETE, which is what would destroy the live queue if a
/// near miss resolved to it. Everything beside the `QueueUrl` is well formed, so the only
/// thing the answer can be about is the queue.
fn url_requests(url: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "GetQueueAttributes",
            json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
        ),
        (
            "SetQueueAttributes",
            json!({"QueueUrl": url, "Attributes": {"VisibilityTimeout": "10"}}),
        ),
        ("SendMessage", json!({"QueueUrl": url, "MessageBody": "probe"})),
        ("ReceiveMessage", json!({"QueueUrl": url})),
        ("ListQueueTags", json!({"QueueUrl": url})),
        ("DeleteQueue", json!({"QueueUrl": url})),
    ]
}

/// The SAME operations in the form the AWS Query surface carries them, so one row is driven
/// on both surfaces of this one API.
fn url_query_requests(url: &str) -> Vec<(&'static str, Vec<QueryField>)> {
    let fields = |rest: &[(&'static str, &str)]| -> Vec<QueryField> {
        let mut fields: Vec<QueryField> = vec![("QueueUrl", url.to_string())];
        fields.extend(
            rest.iter()
                .map(|(name, value)| (*name, (*value).to_string())),
        );
        fields
    };
    vec![
        (
            "GetQueueAttributes",
            fields(&[("AttributeName.1", "QueueArn")]),
        ),
        (
            "SetQueueAttributes",
            fields(&[
                ("Attribute.1.Name", "VisibilityTimeout"),
                ("Attribute.1.Value", "10"),
            ]),
        ),
        ("SendMessage", fields(&[("MessageBody", "probe")])),
        ("ReceiveMessage", fields(&[])),
        ("ListQueueTags", fields(&[])),
        ("DeleteQueue", fields(&[])),
    ]
}

/// Assert one JSON-surface refusal: HTTP 400, the one class, AWS's fixed sentence, and
/// nothing of the probed address in it.
async fn refused_on_the_json_surface(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
    probed: &str,
) {
    let (status, parsed) = call(router, operation, request).await;
    let message = message_of(&parsed);
    assert_eq!(
        (status, error_code(&parsed).as_str(), message.as_str()),
        (400, "QueueDoesNotExist", AWS_SENTENCE),
        "case {operation} on {case} over the JSON surface: expected a 400 QueueDoesNotExist \
         reading {AWS_SENTENCE:?}, got {status} with {parsed}"
    );
    assert!(
        !message.contains(probed),
        "case {operation} on {case} over the JSON surface: the refusal must not report the \
         probed {probed:?} back, got {message:?}"
    );
}

/// Assert the same refusal on the AWS Query surface, which words this class with its own
/// fixed sentence and names it by the legacy code.
async fn refused_on_the_query_surface(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    fields: &[QueryField],
    probed: &str,
) {
    let answer = query_call(router, operation, fields).await;
    let document = query_document(&answer, &format!("{operation} on {case}"));
    let message = query_member(&document, "Message");
    assert_eq!(
        (
            answer.status,
            query_member(&document, "Code").as_deref(),
            message.as_deref(),
            query_member(&document, "Type").as_deref(),
        ),
        (
            400,
            Some(NON_EXISTENT_QUEUE_CODE),
            Some(QUERY_SURFACE_SENTENCE),
            Some(SENDER_FAULT),
        ),
        "case {operation} on {case} over the AWS Query surface: expected a 400 \
         {NON_EXISTENT_QUEUE_CODE} reading {QUERY_SURFACE_SENTENCE:?}, got {} with {}",
        answer.status,
        answer.body
    );
    assert!(
        message.as_deref().is_none_or(|message| !message.contains(probed)),
        "case {operation} on {case} over the AWS Query surface: the refusal must not report \
         the probed {probed:?} back, got {message:?}"
    );
}

/// The ARN the live queue reports, read through `GetQueueAttributes` — the positive control
/// that the queue the probes nearly named is served, both before the table runs and after
/// it.
async fn live_queue_arn(router: &MultiServiceRouter, case: &str, url: &str) -> String {
    let (status, parsed) = call(
        router,
        "GetQueueAttributes",
        &json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: expected the live queue at {url} to answer HTTP 200, got {status} with \
         {parsed}"
    );
    parsed
        .get("Attributes")
        .and_then(|attributes| attributes.get("QueueArn"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case}: expected a QueueArn, got {parsed}"))
        .to_string()
}

/// Every one-character edit of a live queue's address is refused as the absence it is, on
/// both wire surfaces, through every operation that resolves an address — and the live
/// queue is untouched by all of them.
#[tokio::test]
async fn a_one_character_edit_of_a_live_queues_url_is_refused_as_an_absent_queue() {
    let router = emulator_with_the_live_queue().await;
    let live = format!("https://{HOST}/{}/{LIVE_QUEUE_NAME}", account());
    let before = live_queue_arn(&router, "the live queue before the probes", &live).await;

    for (case, url, probed) in near_miss_urls() {
        assert_ne!(
            url, live,
            "case {case}: the probed address must differ from the live queue's, got {url}"
        );
        let json_rows = url_requests(&url);
        let query_rows = url_query_requests(&url);
        let json_operations: Vec<&str> = json_rows.iter().map(|(operation, _)| *operation).collect();
        let query_operations: Vec<&str> =
            query_rows.iter().map(|(operation, _)| *operation).collect();
        assert_eq!(
            json_operations, query_operations,
            "case {case}: every operation driven on one surface must be driven on the other, \
             got {json_operations:?} and {query_operations:?}"
        );

        for (operation, request) in &json_rows {
            refused_on_the_json_surface(&router, &case, operation, request, &probed).await;
        }
        for (operation, fields) in &query_rows {
            refused_on_the_query_surface(&router, &case, operation, fields, &probed).await;
        }
    }

    let after = live_queue_arn(&router, "the live queue after the probes", &live).await;
    assert_eq!(
        before, after,
        "case the live queue after the probes: expected it to report the ARN it reported \
         before, got {after:?}"
    );
}

/// `GetQueueUrl` resolves a queue by NAME, and the same holds there: a name one character
/// away from one this account holds resolves to nothing and is refused with the surface's
/// own sentence, while the name itself still resolves.
#[tokio::test]
async fn a_one_character_edit_of_a_live_queues_name_resolves_to_nothing() {
    let router = emulator_with_the_live_queue().await;

    for (case, name) in edited_names() {
        let case = format!("a name with {case}");
        refused_on_the_json_surface(
            &router,
            &case,
            "GetQueueUrl",
            &json!({"QueueName": &name}),
            &name,
        )
        .await;
        refused_on_the_query_surface(
            &router,
            &case,
            "GetQueueUrl",
            &[("QueueName", name.clone())],
            &name,
        )
        .await;
    }

    // An owner that is not this emulator's account is the same absence, reached by editing
    // one digit instead of one character of the name.
    let neighbour = neighbouring_account();
    refused_on_the_json_surface(
        &router,
        "a name owned by the neighbouring account id",
        "GetQueueUrl",
        &json!({"QueueName": LIVE_QUEUE_NAME, "QueueOwnerAWSAccountId": &neighbour}),
        &neighbour,
    )
    .await;

    let (status, parsed) = call(
        &router,
        "GetQueueUrl",
        &json!({"QueueName": LIVE_QUEUE_NAME}),
    )
    .await;
    assert_eq!(
        (status, parsed.get("QueueUrl").and_then(Value::as_str)),
        (
            200,
            Some(format!("https://{HOST}/{}/{LIVE_QUEUE_NAME}", account()).as_str())
        ),
        "case the live queue's own name: expected its url, got {status} with {parsed}"
    );
}

/// The emulator with the one queue every probe is an edit of, and nothing else.
async fn emulator_with_the_live_queue() -> MultiServiceRouter {
    let router = super::support::emulator();
    let url = create_ok(&router, LIVE_QUEUE_NAME, &json!({})).await;
    assert_eq!(
        url,
        format!("https://{HOST}/{}/{LIVE_QUEUE_NAME}", account()),
        "case creating the live queue: expected the url this account's endpoint mints, got {url}"
    );
    // The account the url edits move to must not be this one, or the row would address the
    // queue that exists.
    let neighbour = neighbouring_account();
    assert_ne!(
        neighbour,
        account(),
        "case the neighbouring account id: expected an account that is not this emulator's"
    );
    router
}
