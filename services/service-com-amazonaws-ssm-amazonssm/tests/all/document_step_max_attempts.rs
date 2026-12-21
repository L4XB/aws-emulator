// SPDX-License-Identifier: CC0-1.0

//! The COUNT an Automation step declares its tries as, and what a write of a document does
//! with one that is no count.
//!
//! RULE under test: **a step's `maxAttempts` is the number of tries the service makes of that
//! step's action, so it is a POSITIVE integer — a body declaring a zero, a negative number or
//! a value that is no integer at all is refused `InvalidDocumentContent` stating which member
//! is not a positive integer and where it lies, and nothing is stored under the name, while a
//! body declaring a positive one is stored and reads back.**
//!
//! Why it matters: a runbook AWS rejects would otherwise be accepted here, so the divergence
//! surfaces later as an execution that behaves differently from the real service — and the
//! document name is consumed by a version AWS never created.
//!
//! The rows differ along what the rule generalises over: the value declared (zero, negative,
//! fractional, text, and the smallest and a larger positive one), where in the body the step
//! lies, and whether the body is written as JSON on one line or over several. The refusal is
//! asserted together with the absence of the document, read back through `DescribeDocument`,
//! so a case cannot pass on the status alone.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router};

/// The sentence a step declaring a count that is no positive integer is refused with, up to
/// the position suffix that follows it.
const NOT_A_POSITIVE_INTEGER: &str = "\"maxAttempts\" is not a positive integer in step detail.";

/// An Automation body whose single step declares `attempts` as its `maxAttempts`, written as
/// the raw JSON text a client sends (so a value that is no number can be declared at all).
fn runbook_with_attempts(attempts: &str) -> String {
    format!(
        "{{\"schemaVersion\":\"0.3\",\"description\":\"tries\",\"mainSteps\":[{{\"name\":\"hold\",\
         \"action\":\"aws:sleep\",\"maxAttempts\":{attempts},\"inputs\":{{\"Duration\":\"PT0S\"}}\
         }}]}}"
    )
}

/// `CreateDocument` for an Automation runbook of `name` carrying `content`.
async fn create(router: &MultiServiceRouter, name: &str, content: &str) -> (u16, Value) {
    call(
        router,
        "CreateDocument",
        &json!({"Name": name, "DocumentType": "Automation", "Content": content}),
    )
    .await
}

/// `DescribeDocument` for `name`.
async fn describe(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    call(router, "DescribeDocument", &json!({"Name": name})).await
}

/// RULE: a step's try count is a positive integer, and a body declaring anything else stores
/// no document at all.
#[tokio::test]
async fn an_automation_steps_max_attempts_is_a_positive_integer() {
    let router = router();

    // (case, the name the body is written under, the raw value declared, whether it is stored)
    let rows: Vec<(&str, &str, &str, bool)> = vec![
        ("no tries at all", "Attempts-Zero", "0", false),
        ("a negative count", "Attempts-Negative", "-1", false),
        ("a count with a fraction", "Attempts-Fraction", "1.5", false),
        ("a count written as prose", "Attempts-Prose", "\"many\"", false),
        ("the smallest count there is", "Attempts-One", "1", true),
        ("a larger count", "Attempts-Five", "5", true),
    ];

    for (case, name, declared, stored) in rows {
        let content = runbook_with_attempts(declared);
        let (status, answered) = create(&router, name, &content).await;
        if stored {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the runbook declaring {declared} tries to be stored, got \
                 {status} with {answered}"
            );
            let (status, described) = describe(&router, name).await;
            assert_eq!(
                (status, described["Document"]["Name"].as_str()),
                (200, Some(name)),
                "case {case:?}: expected the stored runbook to read back, got {status} with \
                 {described}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answered)),
            (400, "InvalidDocumentContent".to_string()),
            "case {case:?}: expected the runbook declaring {declared} tries to be refused, got \
             {status} with {answered}"
        );
        let stated = error_message(&answered);
        assert!(
            stated.starts_with(NOT_A_POSITIVE_INTEGER),
            "case {case:?}: expected the refusal to open with {NOT_A_POSITIVE_INTEGER:?}, got \
             {stated:?}"
        );
        // Nothing was stored under that name: the refusal did not consume it.
        let (status, described) = describe(&router, name).await;
        assert_eq!(
            (status, error_code(&described)),
            (400, "InvalidDocument".to_string()),
            "case {case:?}: expected no document under {name:?}, got {status} with {described}"
        );
        assert_eq!(
            error_message(&described),
            format!("Document with name {name} does not exist."),
            "case {case:?}: expected the not-found sentence naming {name:?}, got {described}"
        );
    }
}

/// RULE: the same reading holds wherever the step lies in the body and however the body is
/// written, and the position the refusal states is the one the offending value lies at.
#[tokio::test]
async fn the_refusal_states_where_the_count_lies() {
    let router = router();

    // A body whose SECOND step carries the fault, written over several lines: the refusal
    // names the line that value is on.
    let content = "{\n \"schemaVersion\": \"0.3\",\n \"mainSteps\": [\n  {\n   \"name\": \"first\",\
                   \n   \"action\": \"aws:sleep\",\n   \"maxAttempts\": 2,\n   \"inputs\": \
                   {\"Duration\": \"PT0S\"}\n  },\n  {\n   \"name\": \"second\",\n   \"action\": \
                   \"aws:sleep\",\n   \"maxAttempts\": 0,\n   \"inputs\": {\"Duration\": \"PT0S\"}\
                   \n  }\n ]\n}";
    let (status, answered) = create(&router, "Attempts-SecondStep", content).await;
    let stated = error_message(&answered);
    assert_eq!(
        (status, error_code(&answered)),
        (400, "InvalidDocumentContent".to_string()),
        "case \"the second step's count\": expected the body to be refused, got {status} with \
         {answered}"
    );
    assert!(
        stated.starts_with(NOT_A_POSITIVE_INTEGER),
        "case \"the second step's count\": expected the refusal to open with \
         {NOT_A_POSITIVE_INTEGER:?}, got {stated:?}"
    );
    // The faulty value is the one on the body's thirteenth line, and the refusal points there
    // rather than at the body's start.
    assert!(
        stated.contains("at Line: 13"),
        "case \"the second step's count\": expected the refusal to point at the line the value \
         lies on, got {stated:?}"
    );

    // A step of a COMMAND document is read the same way: the rule is about the member, not
    // about the schema generation that declares the step.
    let command = "{\"schemaVersion\":\"2.2\",\"mainSteps\":[{\"name\":\"run\",\"action\":\
                   \"aws:runShellScript\",\"maxAttempts\":0,\"inputs\":{\"runCommand\":[\"echo\"]}\
                   }]}";
    let (status, refused) = call(
        &router,
        "CreateDocument",
        &json!({"Name": "Attempts-Command", "DocumentType": "Command", "Content": command}),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused)),
        (400, "InvalidDocumentContent".to_string()),
        "case \"a command document's step\": expected the body to be refused, got {status} with \
         {refused}"
    );
    assert!(
        error_message(&refused).starts_with(NOT_A_POSITIVE_INTEGER),
        "case \"a command document's step\": expected the refusal to open with \
         {NOT_A_POSITIVE_INTEGER:?}, got {}",
        error_message(&refused)
    );
}
