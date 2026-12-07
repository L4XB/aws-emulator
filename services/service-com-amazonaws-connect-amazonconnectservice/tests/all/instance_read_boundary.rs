// SPDX-License-Identifier: CC0-1.0

//! The instance read's path label is judged by the HANDLER, not by the request boundary's
//! constraint walk.
//!
//! RULE: an operation that classifies a path label itself answers that label only with the
//! error shapes its own model declares for it — the request-boundary constraint walk never
//! answers for that member — so whatever the label's form or length, the reply carries one
//! of the operation's modelled error shapes, in the sentence this service states for that
//! class, and never the framework's own constraint envelope.
//!
//! Why this is a suite of its own. The withholding that makes the rule hold is a property
//! of the shape the boundary reads the request as, and the generated copy of that shape is
//! re-rendered from the model by every model update. Declared on the generated copy, the
//! withholding is dropped by the next refresh and the label is then refused before the
//! handler runs — with an error shape this operation models nowhere, whose prose quotes the
//! rejected label back to the caller. So the withholding is declared in a hand-written
//! module (`src/ops/types_local/mod.rs` -> `src/ops/types/instance_read_boundary.rs`), and
//! the rows below read the admissible error shapes OUT of the snapshot at run time, so a
//! refresh that puts the boundary back in front of the handler fails here rather than
//! passing with the wrong envelope.
//!
//! The rows differ along the FORM and LENGTH of the label: labels carrying no identifier at
//! all, both ends of the identifier's modelled `@length`, lengths past the maximum, and
//! labels inside the bound that look nothing like a minted identifier. The round trip at
//! the end drives the same operation on a label that does resolve, so the suite pins the
//! success path the withholding must not disturb.

use serde_json::Value;

use super::harness::{connect_managed, Connect};

/// The published model snapshot this crate is generated from, embedded at compile time so
/// the admissible error shapes and the label bound below are the model's rather than a copy
/// of them.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-connect-amazonconnectservice.json"
));

/// The namespace this model declares its shapes under, which a shape is addressed by.
const NAMESPACE: &str = "com.amazonaws.connect";

/// The parsed snapshot.
fn snapshot() -> Value {
    serde_json::from_str(SNAPSHOT).expect("the model snapshot parses")
}

/// The SHORT names of the error shapes the snapshot declares for `operation` — the names
/// `x-amzn-errortype` carries. An answer naming anything else is an envelope this operation
/// does not model.
fn declared_errors(model: &Value, operation: &str) -> Vec<String> {
    let shape_id = format!("{NAMESPACE}#{operation}");
    let declared = model["shapes"][shape_id.as_str()]["errors"]
        .as_array()
        .unwrap_or_else(|| panic!("{operation} declares errors in the snapshot"))
        .iter()
        .map(|error| {
            error["target"]
                .as_str()
                .unwrap_or_else(|| panic!("{operation}'s errors each target a shape"))
                .rsplit('#')
                .next()
                .expect("a shape id has a name")
                .to_string()
        })
        .collect::<Vec<String>>();
    assert!(
        !declared.is_empty(),
        "{operation} declares at least one error in the snapshot"
    );
    declared
}

/// The `@length` maximum the snapshot declares for the shape `shape`, as a count.
fn declared_length_maximum(model: &Value, shape: &str) -> usize {
    let shape_id = format!("{NAMESPACE}#{shape}");
    let maximum = model["shapes"][shape_id.as_str()]["traits"]["smithy.api#length"]["max"]
        .as_u64()
        .unwrap_or_else(|| panic!("{shape} declares a @length maximum in the snapshot"));
    usize::try_from(maximum).unwrap_or_else(|_| panic!("{shape}'s @length maximum is a count"))
}

/// The `Message` member of an answered error — the member name this model gives it.
fn message_of(body: &Value) -> String {
    body["Message"].as_str().unwrap_or_default().to_string()
}

/// Which class the handler places a label in, and so which of its sentences answers it.
#[derive(Debug, Clone, Copy)]
enum Class {
    /// The label carries no identifier at all.
    NoIdentifier,
    /// The label is longer than the identifier's modelled maximum.
    PastTheMaximum,
    /// The label is one to resolve, and resolves nothing this account was given.
    Resolved,
}

impl Class {
    /// The status and the sentence this class is answered with.
    fn answered_with(self) -> (u16, &'static str) {
        match self {
            // `InvalidRequestException` is modelled at 400 and
            // `ResourceNotFoundException` at 404
            // (`smithy_query(query="operation",operation="DescribeInstance")`).
            Class::NoIdentifier => (400, "Invalid request"),
            Class::PastTheMaximum => (400, "Instance id is not valid"),
            Class::Resolved => (404, "Resource not found"),
        }
    }
}

/// RULE: every label the instance read is sent is answered with an error shape the snapshot
/// declares for that operation, in this service's own sentence for the label's class — so
/// the bound on the label is applied by the handler and never by the request boundary,
/// whose envelope this operation models nowhere.
#[tokio::test]
async fn the_instance_read_answers_its_label_only_with_the_errors_it_models() {
    let model = snapshot();
    let admissible = declared_errors(&model, "DescribeInstance");
    // The label bound is the modelled `@length` of the identifier the label targets
    // (`smithy_query(query="operation",operation="DescribeInstance")` -> `InstanceId`,
    // len 1..100).
    let maximum = declared_length_maximum(&model, "InstanceId");
    let connect = Connect::new();
    // A live instance stands beside every refused label, so no row passes merely because
    // the store is empty.
    let (live_id, _) = connect.create_instance(connect_managed("neighbour")).await;

    // (case, the label as the request carries it, the label after decoding, the class)
    let rows: Vec<(&str, String, String, Class)> = vec![
        (
            "one space",
            "%20".to_string(),
            " ".to_string(),
            Class::NoIdentifier,
        ),
        (
            "a tab",
            "%09".to_string(),
            "\t".to_string(),
            Class::NoIdentifier,
        ),
        (
            "a newline between spaces",
            "%20%0A%20".to_string(),
            " \n ".to_string(),
            Class::NoIdentifier,
        ),
        (
            "one character, the modelled minimum length",
            "q".to_string(),
            "q".to_string(),
            Class::Resolved,
        ),
        (
            "a label at the modelled maximum length",
            "q".repeat(maximum),
            "q".repeat(maximum),
            Class::Resolved,
        ),
        (
            "one character past the modelled maximum",
            "q".repeat(maximum + 1),
            "q".repeat(maximum + 1),
            Class::PastTheMaximum,
        ),
        (
            "far past the modelled maximum",
            "q".repeat(maximum * 7),
            "q".repeat(maximum * 7),
            Class::PastTheMaximum,
        ),
        (
            "a word, not an identifier",
            "billing".to_string(),
            "billing".to_string(),
            Class::Resolved,
        ),
        (
            "the minted form, holding nothing",
            "0a1b2c3d-4e5f-4a6b-8c9d-0e1f2a3b4c5d".to_string(),
            "0a1b2c3d-4e5f-4a6b-8c9d-0e1f2a3b4c5d".to_string(),
            Class::Resolved,
        ),
        (
            "an escaped character inside the bound",
            "a%2Fb".to_string(),
            "a/b".to_string(),
            Class::Resolved,
        ),
    ];

    for (case, sent, label, class) in rows {
        assert_ne!(
            label, live_id,
            "case {case:?}: the row has to name an instance the store does not hold"
        );
        let (status, sentence) = class.answered_with();
        let answer = connect
            .send_answer("GET", &format!("/instance/{sent}"), None)
            .await;
        assert!(
            admissible.contains(&answer.error_code),
            "case {case:?}: expected one of the modelled error shapes {admissible:?}, got \
             {:?} ({} {})",
            answer.error_code,
            answer.status,
            answer.body
        );
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status, answer.body
        );
        let actual = message_of(&answer.body);
        assert_eq!(
            actual, sentence,
            "case {case:?}: expected message {sentence:?}, got {actual:?}"
        );
        // Every sentence of this class is fixed, so no reply quotes the label. Only a
        // label long enough not to occur in a sentence by accident is checked.
        if label.trim().len() >= 4 {
            assert!(
                !answer.body.to_string().contains(label.trim()),
                "case {case:?}: the refusal must not quote the label, got {}",
                answer.body
            );
        }
    }

    // The round trip the withholding must not disturb: the label that does resolve is
    // still served, and reports the instance it names.
    let read = connect
        .send_answer("GET", &format!("/instance/{live_id}"), None)
        .await;
    assert_eq!(
        read.status, 200,
        "case \"the live instance\": expected HTTP 200, got {} {}",
        read.status, read.body
    );
    assert_eq!(
        read.body["Instance"]["Id"].as_str(),
        Some(live_id.as_str()),
        "case \"the live instance\": expected the created identifier, got {}",
        read.body
    );
    assert_eq!(
        read.body["Instance"]["InstanceAlias"].as_str(),
        Some("neighbour"),
        "case \"the live instance\": expected the alias the create sent, got {}",
        read.body
    );
}
