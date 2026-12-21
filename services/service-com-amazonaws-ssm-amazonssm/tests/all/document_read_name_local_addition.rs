// SPDX-License-Identifier: CC0-1.0

//! The `Name` a document READ addresses its document by, as this crate declares it LOCALLY —
//! checked against the published snapshot it restates, and on the wire.
//!
//! The rule asserted here: **a `Name` that addresses a document is held to the expression the
//! live service publishes for one, `^[a-zA-Z0-9_\-.:/]{3,200}$`; a name inside it reaches the
//! lookup, so a name naming no document of the Region is answered about the DOCUMENT — the
//! modelled `InvalidDocument` carrying `Document with name <name> does not exist.` — and a name
//! outside it is refused with that expression quoted.** The snapshot's `DocumentARN` stops at
//! 128 characters, which refuses names the service admits and answers a name the service
//! answers about the document with a complaint about the name, so the overlay beside it
//! (`smithy-model/local-additions.json`, see `smithy-model/LOCAL-ADDITIONS.md`) declares the
//! two reads' inputs over the wider expression; everything else of those inputs is restated
//! EXACTLY as the snapshot declares it, so nothing of the restatement — a member, a target, a
//! bound, a trait — may drift from the snapshot unnoticed.
//!
//! The rows span what the rule generalises over: WHICH read addresses the document (the
//! description and the version listing, the two operations whose `Name` targets that shape),
//! the LENGTH of the name on either side of both bounds the expression spells, the SPELLING of
//! it (a bare name and the ARN form), and a character the expression does not admit.
//!
//! Every wire case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — and the document a read serves was created here through
//! `CreateDocument`, so every answer is computed from persisted state.
//!
//! When a refreshed snapshot declares the wider expression itself, this suite fails and the
//! local declaration should give way to the modelled shape — which is the point: the overlay
//! exists only for what the snapshot does not carry.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router, ACCOUNT, REGION};

/// The published model snapshot this crate is generated from, embedded at compile time so the
/// local declaration is checked against the model rather than against a copy of it.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-ssm-amazonssm.json"
));

/// The overlay model the local declaration is generated from, embedded for the same reason:
/// what it restates of the snapshot must still match it.
const OVERLAY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

/// The two input shapes this suite pins: the inputs of the two reads whose `Name` addresses a
/// document. The shapes their members target are pinned by
/// `all/document_requires_local_addition.rs`, which owns the expression itself.
const RESTATED_HERE: &[&str] = &[
    "com.amazonaws.ssm#DescribeDocumentRequest",
    "com.amazonaws.ssm#ListDocumentVersionsRequest",
];

/// The shape whose expression the overlay widens, and which both inputs' `Name` targets.
const ADDRESSED_NAME_SHAPE: &str = "com.amazonaws.ssm#DocumentARN";

/// The expression the live service publishes for a document a request ADDRESSES.
const PUBLISHED_EXPRESSION: &str = r"^[a-zA-Z0-9_\-.:/]{3,200}$";

/// The least and the most characters that expression admits a name of.
const MIN_NAME: usize = 3;

/// See [`MIN_NAME`].
const MAX_NAME: usize = 200;

/// The bound the SNAPSHOT's own expression stops at, which the rows cross.
const SNAPSHOT_MAX_NAME: usize = 128;

/// The two operations whose `Name` addresses a document at that width
/// (`smithy_query(query="operation",operation="DescribeDocument,ListDocumentVersions")`).
const READS: &[&str] = &["DescribeDocument", "ListDocumentVersions"];

/// The `shapes` object of one model document.
fn model_shapes(document: &str) -> Value {
    serde_json::from_str::<Value>(document)
        .expect("the model is JSON")
        .get("shapes")
        .expect("the model carries a shapes object")
        .clone()
}

/// The traits one declaration states that codegen reads, as a map: the `smithy.api` namespace
/// the validating walk and the codec read, with prose documentation dropped from both sides
/// because nothing reads it off the overlay.
fn read_traits(declaration: &Value) -> Map<String, Value> {
    declaration["traits"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(trait_id, _)| trait_id.starts_with("smithy.api#"))
        .filter(|(trait_id, _)| trait_id.as_str() != "smithy.api#documentation")
        .map(|(trait_id, value)| (trait_id.clone(), value.clone()))
        .collect()
}

/// The declaration of one member, as codegen reads it: its target and the traits above.
fn as_read(declaration: &Value) -> Value {
    match declaration {
        Value::Null => Value::Null,
        _ => {
            let mut read = Map::new();
            read.insert("target".to_string(), declaration["target"].clone());
            read.insert("traits".to_string(), Value::Object(read_traits(declaration)));
            Value::Object(read)
        }
    }
}

/// A name of `length` characters the published expression admits every character of.
fn name_of_length(length: usize) -> String {
    "d".repeat(length)
}

/// The sentence a read answers a name naming no document with.
fn document_missing(name: &str) -> String {
    format!("Document with name {name} does not exist.")
}

/// The clause a refusal of an addressed name states: the member and the published expression,
/// with nothing of the value.
fn name_clause() -> String {
    format!(
        "Value at 'name' failed to satisfy constraint: Member must satisfy regular expression \
         pattern: {PUBLISHED_EXPRESSION}"
    )
}

/// One read of `name` at [`REGION`]'s endpoint.
async fn read(router: &MultiServiceRouter, operation: &str, name: &str) -> (u16, Value) {
    call(router, operation, &json!({ "Name": name })).await
}

/// RULE: the overlay restates the snapshot input for input, member for member, and diverges
/// from it only in the one target shape whose expression it widens.
#[test]
fn the_overlay_restates_the_two_reads_as_the_snapshot_declares_them() {
    let snapshot = model_shapes(SNAPSHOT);
    let overlay = model_shapes(OVERLAY);

    for case in RESTATED_HERE {
        let declared = &overlay[*case];
        assert!(
            !declared.is_null(),
            "case {case}: the overlay must declare the shape this suite pins"
        );
        let modelled = &snapshot[*case];
        assert!(
            !modelled.is_null(),
            "case {case}: the overlay restates a shape the snapshot does not declare"
        );
        assert_eq!(
            declared["type"], modelled["type"],
            "case {case}: expected the type the snapshot gives it, got {}",
            declared["type"]
        );
        assert_eq!(
            Value::Object(read_traits(declared)),
            Value::Object(read_traits(modelled)),
            "case {case}: expected the traits the snapshot states for it, got {}",
            declared["traits"]
        );

        let modelled_members = modelled["members"].as_object().cloned().unwrap_or_default();
        let declared_members = declared["members"].as_object().cloned().unwrap_or_default();
        for (member, restated_member) in &declared_members {
            let modelled_member = modelled_members.get(member).cloned().unwrap_or(Value::Null);
            assert_eq!(
                as_read(restated_member),
                as_read(&modelled_member),
                "case {case}: member {member} must be restated as the snapshot declares it, got \
                 {restated_member}"
            );
        }
        // Nothing the snapshot declares may be dropped, and nothing added: either would change
        // what the wire carries.
        let dropped: Vec<&String> = modelled_members
            .keys()
            .filter(|member| !declared_members.contains_key(*member))
            .collect();
        assert!(
            dropped.is_empty(),
            "case {case}: every modelled member must be restated, dropped {dropped:?}"
        );
        let added: Vec<&str> = declared_members
            .keys()
            .filter(|member| !modelled_members.contains_key(*member))
            .map(String::as_str)
            .collect();
        assert!(
            added.is_empty(),
            "case {case}: the overlay adds no member here, added {added:?}"
        );
        // And the `Name` of each read targets the shape whose expression the overlay widens:
        // that target is what carries the wider expression into the read.
        assert_eq!(
            declared_members["Name"]["target"].as_str(),
            Some(ADDRESSED_NAME_SHAPE),
            "case {case}: the read's Name must target the addressed-document shape, got {}",
            declared_members["Name"]
        );
    }

    // The overlay states the expression the service publishes, and the snapshot still states
    // the narrower one: when it states the wider one, the local declaration should give way.
    assert_eq!(
        overlay[ADDRESSED_NAME_SHAPE]["traits"]["smithy.api#pattern"].as_str(),
        Some(PUBLISHED_EXPRESSION),
        "case {ADDRESSED_NAME_SHAPE}: the overlay must state the expression the service \
         publishes"
    );
    assert_eq!(
        snapshot[ADDRESSED_NAME_SHAPE]["traits"]["smithy.api#pattern"].as_str(),
        Some(r"^[a-zA-Z0-9_\-.:/]{3,128}$"),
        "case {ADDRESSED_NAME_SHAPE}: the snapshot's expression has changed, so the local \
         declaration should give way to the modelled one"
    );
}

/// RULE, on the wire: every name the published expression admits reaches the lookup, so a read
/// of one is answered about the DOCUMENT, and a name outside the expression is refused quoting
/// it — at both reads alike.
#[tokio::test]
async fn a_document_read_holds_its_name_to_the_published_expression() {
    let router = router();

    // (case, the name the read addresses) — every one inside the published expression, and
    // none of them a document this Region holds.
    let admitted: Vec<(&str, String)> = vec![
        ("a name at the expression's floor", name_of_length(MIN_NAME)),
        (
            "a name at the bound the snapshot stops at",
            name_of_length(SNAPSHOT_MAX_NAME),
        ),
        (
            "a name one past the bound the snapshot stops at",
            name_of_length(SNAPSHOT_MAX_NAME + 1),
        ),
        (
            "a name between the two bounds",
            name_of_length((SNAPSHOT_MAX_NAME + MAX_NAME) / 2),
        ),
        ("a name at the expression's ceiling", name_of_length(MAX_NAME)),
        (
            "the ARN spelling of a name",
            format!(
                "arn:aws:ssm:{REGION}:{ACCOUNT}:document/{}",
                name_of_length(SNAPSHOT_MAX_NAME + 1)
            ),
        ),
    ];
    for operation in READS {
        for (case, name) in &admitted {
            let (status, response) = read(&router, operation, name).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "InvalidDocument"),
                "case {case:?} at {operation}: a name the expression admits is answered about \
                 the document, got {status} {response}"
            );
            assert_eq!(
                error_message(&response),
                document_missing(name),
                "case {case:?} at {operation}: expected the sentence a read answers a miss \
                 with, got {response}"
            );
        }
    }

    // (case, the name the read addresses) — every one OUTSIDE the published expression.
    let refused: Vec<(&str, String)> = vec![
        (
            "a name one character short of the floor",
            name_of_length(MIN_NAME - 1),
        ),
        (
            "a name one character past the ceiling",
            name_of_length(MAX_NAME + 1),
        ),
        (
            "a name carrying a character the expression does not admit",
            format!("{}*", name_of_length(MIN_NAME)),
        ),
        (
            "a name carrying a space",
            format!("{} {}", name_of_length(MIN_NAME), name_of_length(MIN_NAME)),
        ),
    ];
    for operation in READS {
        for (case, name) in &refused {
            let (status, response) = read(&router, operation, name).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ValidationException"),
                "case {case:?} at {operation}: expected 400 ValidationException, got {status} \
                 {response}"
            );
            let stated = error_message(&response);
            assert!(
                stated.contains(&name_clause()),
                "case {case:?} at {operation}: expected a clause quoting the published \
                 expression, got {stated:?}"
            );
            assert!(
                !stated.contains("Value '"),
                "case {case:?} at {operation}: no clause of these reads quotes a value, got \
                 {stated:?}"
            );
        }
    }
}

/// RULE, the other side: the wider declaration changes nothing about a name a document IS held
/// under — both reads still serve the document a create persisted, read back through the front
/// door.
#[tokio::test]
async fn both_reads_still_serve_a_document_the_account_created() {
    let router = router();
    let name = "DocumentReadNameBand";
    let (status, created) = call(
        &router,
        "CreateDocument",
        &json!({
            "Name": name,
            "Content": r#"{"schemaVersion":"2.2","mainSteps":[]}"#,
            "DocumentType": "Command",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the document the reads answer about must be created first, got {status} {created}"
    );

    let (status, described) = read(&router, "DescribeDocument", name).await;
    assert_eq!(
        (status, described["Document"]["Name"].as_str()),
        (200, Some(name)),
        "case the created document: DescribeDocument must report it, got {status} {described}"
    );

    let (status, versions) = read(&router, "ListDocumentVersions", name).await;
    assert_eq!(
        (status, versions["DocumentVersions"][0]["Name"].as_str()),
        (200, Some(name)),
        "case the created document: ListDocumentVersions must report it, got {status} \
         {versions}"
    );
}
