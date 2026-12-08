// SPDX-License-Identifier: CC0-1.0

//! Every `Action`/`NotAction` value of a queue `Policy` is held to this service's published
//! policy action NAMES at the moment the document is written, wherever a `Policy` attribute is
//! written.
//!
//! The rule under test: a statement may state `sqs:*`, the whole-service wildcard, or
//! `sqs:<name>` where `<name>` is one of this service's published policy action names compared
//! case-insensitively the way IAM compares action names; any other value — a partial wildcard,
//! the bare wildcard of IAM's grammar, a batch name (which its single-message sibling grants),
//! an unknown name, a name under another service's prefix, a name with no prefix at all —
//! refuses the WHOLE call with `InvalidParameterValue` at HTTP 400, naming the offending value
//! back, and the call has no effect: the attribute keeps the document it held, which keeps
//! being enforced, and a create refused that way leaves no queue behind.
//!
//! The table spans what the rule generalises over: the FORM of the value (a name, the service
//! wildcard, a partial wildcard at either end, the bare wildcard, an unprefixed name, another
//! service's prefix, an empty name), its CASE, the element it is stated under (`Action` or
//! `NotAction`), the number of values in that element (one string or a list), which statement
//! of the document carries it, and the operation the document is written through
//! (`SetQueueAttributes` and `CreateQueue`).
//!
//! Nothing is seeded by hand: the grantee is an IAM role assumed through STS's own
//! `AssumeRole`, so the enforcement legs take the path a client takes.

use serde_json::{json, Value};

use super::queue_policy_authorization::{policy, Emulator, OWNER_KEY};
use super::support::{error_code, expected_arn, message_of};

/// The reason clause a refusal of an action-name value carries, the one Amazon SQS words for a
/// value supplied where an action name was expected.
const WSDL_REASON: &str =
    "Please refer to the appropriate WSDL for a list of valid actions.";

/// The refusal a queue policy naming `named` where an action name belongs earns: the fixed
/// sentence, with the offending value copied back verbatim as the only variable part.
fn action_name_refusal(named: &str) -> String {
    format!("Value {named} for parameter ActionName is invalid. Reason: {WSDL_REASON}")
}

/// A statement granting `action` on `resource` to `principal`.
fn grant(principal: &str, action: Value, resource: &str) -> Value {
    policy(json!([{
        "Sid": "grant",
        "Effect": "Allow",
        "Principal": {"AWS": principal},
        "Action": action,
        "Resource": resource,
    }]))
}

/// The action-name values a queue policy may NOT state, each with the value the refusal names
/// back. Drawn from the published policy action names — the operations
/// `smithy_query(query="list_operations")` reports, minus the three batch names
/// `AddPermissionRequest$Actions` documents as granted by their single-message siblings — so a
/// value outside that list, however an evaluator would later match it, is not a name.
///
/// `(case, the Action element as written, the value the refusal names)`
fn unacceptable_values() -> Vec<(&'static str, Value, String)> {
    vec![
        (
            "a wildcard over the tail of a name",
            json!("sqs:Send*"),
            "sqs:Send*".to_string(),
        ),
        (
            "a wildcard over the head of a name",
            json!("sqs:*Message"),
            "sqs:*Message".to_string(),
        ),
        (
            "a wildcard inside a name",
            json!("sqs:Send*age"),
            "sqs:Send*age".to_string(),
        ),
        (
            "the bare wildcard of IAM's grammar",
            json!("*"),
            "*".to_string(),
        ),
        (
            // A batch name is granted by its single-message sibling, so no statement states it.
            "a batch name whose sibling grants it",
            json!("sqs:SendMessageBatch"),
            "sqs:SendMessageBatch".to_string(),
        ),
        (
            "another batch name",
            json!("sqs:DeleteMessageBatch"),
            "sqs:DeleteMessageBatch".to_string(),
        ),
        (
            "the third batch name",
            json!("sqs:ChangeMessageVisibilityBatch"),
            "sqs:ChangeMessageVisibilityBatch".to_string(),
        ),
        (
            "a name no operation of this service has",
            json!("sqs:Bogus"),
            "sqs:Bogus".to_string(),
        ),
        (
            "a published name with no service prefix",
            json!("SendMessage"),
            "SendMessage".to_string(),
        ),
        (
            "a name under another service's prefix",
            json!("s3:GetObject"),
            "s3:GetObject".to_string(),
        ),
        (
            "this service's prefix and no name",
            json!("sqs:"),
            "sqs:".to_string(),
        ),
        (
            // The element is a list, and ONE bad value in it refuses the whole document; the
            // refusal names that value, not the list.
            "one unacceptable value among acceptable ones",
            json!(["sqs:SendMessage", "sqs:ReceiveMessage", "sqs:Peek"]),
            "sqs:Peek".to_string(),
        ),
    ]
}

/// The document is judged, not just the first statement: a value outside the list in the
/// SECOND statement, or under `NotAction`, refuses the call just the same.
fn unacceptable_documents(principal: &str, resource: &str) -> Vec<(&'static str, Value, String)> {
    vec![
        (
            "an unacceptable value in a later statement",
            policy(json!([
                {
                    "Effect": "Allow",
                    "Principal": {"AWS": principal},
                    "Action": "sqs:SendMessage",
                    "Resource": resource,
                },
                {
                    "Effect": "Allow",
                    "Principal": {"AWS": principal},
                    "Action": "sqs:Receive*",
                    "Resource": resource,
                },
            ])),
            "sqs:Receive*".to_string(),
        ),
        (
            "an unacceptable value stated under NotAction",
            policy(json!([{
                "Effect": "Deny",
                "Principal": {"AWS": principal},
                "NotAction": "sqs:Nope",
                "Resource": resource,
            }])),
            "sqs:Nope".to_string(),
        ),
    ]
}

/// The action-name values a queue policy MAY state, with whether a statement allowing only that
/// value grants `sqs:SendMessage`.
///
/// `(case, the Action element as written, whether it grants a send)`
fn acceptable_values() -> Vec<(&'static str, Value, bool)> {
    vec![
        ("a published name", json!("sqs:SendMessage"), true),
        // IAM compares action names case-insensitively, so a case-folded spelling names the
        // same action — and the document is stored as WRITTEN, not canonicalised.
        ("a published name case-folded", json!("sqs:sendmessage"), true),
        ("a published name upper-cased", json!("sqs:SENDMESSAGE"), true),
        ("the service prefix upper-cased", json!("SQS:SendMessage"), true),
        // The one pattern a statement may state: it names this service's actions as a SET
        // rather than by matching their spellings.
        ("the whole-service wildcard", json!("sqs:*"), true),
        // Every published name is one a policy may state; how far the grant REACHES is the
        // evaluator's question at call time, so a statement about another action grants no send.
        (
            "a published name that is not the one being charged",
            json!("sqs:ReceiveMessage"),
            false,
        ),
        (
            "a published name of an account-level action",
            json!("sqs:ListQueues"),
            false,
        ),
        (
            "a list of published names",
            json!(["sqs:ReceiveMessage", "sqs:SendMessage"]),
            true,
        ),
    ]
}

/// A write of a queue `Policy` whose `Action` is not a published policy action name is refused
/// `InvalidParameterValue` naming that value, and leaves the queue exactly as it stood: the
/// document it held is still reported byte for byte and still grants what it granted.
#[tokio::test]
async fn an_action_outside_the_published_names_refuses_the_whole_write() {
    let emulator = Emulator::new();
    let (role_arn, session_key) = emulator.assumed_role("the grantee", "grantee", &[]).await;
    let name = "action-names";
    let url = emulator.queue("the judged queue", name).await;
    let arn = expected_arn(name);

    // The document in force before every refused write, written in the case the caller chose:
    // a refused write must leave it in force, byte for byte.
    let held = grant(&role_arn, json!("sqs:sendmessage"), &arn);
    emulator.set_policy("the held grant", &url, &held).await;
    assert_send(&emulator, "the held grant", &session_key, &url, true).await;

    let mut rows = unacceptable_values()
        .into_iter()
        .map(|(case, action, named)| (case, grant(&role_arn, action, &arn), named))
        .collect::<Vec<_>>();
    rows.extend(unacceptable_documents(&role_arn, &arn));

    for (case, document, named) in &rows {
        let (status, body) = emulator
            .sqs(
                OWNER_KEY,
                "SetQueueAttributes",
                &json!({"QueueUrl": url, "Attributes": {"Policy": document.to_string()}}),
            )
            .await;
        let expected = action_name_refusal(named);
        assert_eq!(
            (status, error_code(&body), message_of(&body)),
            (400, "InvalidParameterValue".to_string(), expected.clone()),
            "case {case:?}: expected a 400 InvalidParameterValue reading {expected:?}, \
             got {status} with {body}"
        );
        let attributes = emulator.attributes(case, &url).await;
        assert_eq!(
            attributes.get("Policy").map(String::as_str),
            Some(held.to_string().as_str()),
            "case {case:?}: a refused write must leave the stored document alone, \
             got {:?}",
            attributes.get("Policy")
        );
    }

    // The refusals changed nothing, so the grant the queue held is still the one in force.
    assert_send(&emulator, "after the refused writes", &session_key, &url, true).await;
}

/// A `Policy` whose `Action` names only published policy actions is stored as written and
/// enforced: the document reads back byte for byte, and the grant reaches exactly the action it
/// names.
#[tokio::test]
async fn a_published_action_name_is_stored_as_written_and_enforced() {
    let emulator = Emulator::new();
    let (role_arn, session_key) = emulator.assumed_role("the grantee", "grantee", &[]).await;
    let name = "accepted-action-names";
    let url = emulator.queue("the judged queue", name).await;
    let arn = expected_arn(name);

    for (case, action, grants_send) in acceptable_values() {
        let document = grant(&role_arn, action, &arn);
        let (status, body) = emulator
            .sqs(
                OWNER_KEY,
                "SetQueueAttributes",
                &json!({"QueueUrl": url, "Attributes": {"Policy": document.to_string()}}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the document to be stored, got {status} with {body}"
        );
        let attributes = emulator.attributes(case, &url).await;
        assert_eq!(
            attributes.get("Policy").map(String::as_str),
            Some(document.to_string().as_str()),
            "case {case:?}: the stored document must read back as written, got {:?}",
            attributes.get("Policy")
        );
        assert_send(&emulator, case, &session_key, &url, grants_send).await;
    }
}

/// The same rule holds for the other operation that WRITES a queue `Policy`: a `CreateQueue`
/// carrying an unacceptable `Action` is refused the same way and leaves no queue behind, while
/// the same create carrying a published name makes the queue and stores the document.
#[tokio::test]
async fn a_create_carrying_an_unacceptable_action_makes_no_queue() {
    let emulator = Emulator::new();
    let (role_arn, _) = emulator.assumed_role("the grantee", "grantee", &[]).await;

    for (index, (case, action, named)) in unacceptable_values().into_iter().enumerate() {
        let name = format!("created-{index}");
        let document = grant(&role_arn, action, &expected_arn(&name));
        let (status, body) = emulator
            .sqs(
                OWNER_KEY,
                "CreateQueue",
                &json!({"QueueName": name, "Attributes": {"Policy": document.to_string()}}),
            )
            .await;
        let expected = action_name_refusal(&named);
        assert_eq!(
            (status, error_code(&body), message_of(&body)),
            (400, "InvalidParameterValue".to_string(), expected.clone()),
            "case {case:?}: expected a 400 InvalidParameterValue reading {expected:?}, \
             got {status} with {body}"
        );
        assert!(
            !listed_queues(&emulator, case).await.iter().any(|listed| {
                listed
                    .rsplit('/')
                    .next()
                    .is_some_and(|last| last == name.as_str())
            }),
            "case {case:?}: a refused create must leave no queue, got {:?}",
            listed_queues(&emulator, case).await
        );
    }

    // The same create with a published name does make the queue, which is what keeps the
    // refusals above about the action name rather than about the create.
    let name = "created-accepted";
    let document = grant(&role_arn, json!("sqs:SendMessage"), &expected_arn(name));
    let url = emulator
        .sqs_ok(
            "an acceptable create",
            OWNER_KEY,
            "CreateQueue",
            json!({"QueueName": name, "Attributes": {"Policy": document.to_string()}}),
        )
        .await;
    let url = url["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateQueue answered {url}"))
        .to_string();
    let attributes = emulator.attributes("an acceptable create", &url).await;
    assert_eq!(
        attributes.get("Policy").map(String::as_str),
        Some(document.to_string().as_str()),
        "an acceptable create must store the document as written, got {:?}",
        attributes.get("Policy")
    );
    // And the listing the refusals above were judged against does report a queue that WAS
    // made, so an empty listing is never what made them pass.
    let listed = listed_queues(&emulator, "an acceptable create").await;
    assert!(
        listed.iter().any(|url| url.ends_with(name)),
        "an acceptable create must leave the queue listed, got {listed:?}"
    );
}

/// Whether the queue at `url` takes a send presenting `access_key_id`, asserted against what
/// the policy in force grants.
async fn assert_send(
    emulator: &Emulator,
    case: &str,
    access_key_id: &str,
    url: &str,
    allowed: bool,
) {
    let (status, body) = emulator
        .sqs(
            access_key_id,
            "SendMessage",
            &json!({"QueueUrl": url, "MessageBody": case}),
        )
        .await;
    if allowed {
        assert_eq!(
            status, 200,
            "case {case:?}: the grant in force must allow the send, got {status} with {body}"
        );
    } else {
        assert_eq!(
            (status, error_code(&body)),
            (403, "AccessDeniedException".to_string()),
            "case {case:?}: a grant naming another action must not allow the send, \
             got {status} with {body}"
        );
    }
}

/// Every queue url `ListQueues` reports for the account.
async fn listed_queues(emulator: &Emulator, case: &str) -> Vec<String> {
    let listed = emulator
        .sqs_ok(case, OWNER_KEY, "ListQueues", json!({}))
        .await;
    listed["QueueUrls"]
        .as_array()
        .map(|urls| {
            urls.iter()
                .filter_map(|url| url.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}
