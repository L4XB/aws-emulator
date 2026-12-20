// SPDX-License-Identifier: CC0-1.0

//! How the SSM documents version layer REFUSES a selector it cannot serve: the two version
//! selectors of a read are mutually exclusive, a version number a delete freed names a
//! version that no longer exists, the default version of a document that holds others
//! cannot go, an update is based only on the latest version, and a version name another
//! version carries cannot name a new one.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` ([`router`], [`call`], [`error_code`], [`error_message`])
//! dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`. Nothing reaches into the
//! state struct: what a delete or an update did is read back only through `GetDocument`,
//! `DescribeDocument` and `ListDocumentVersions`.
//!
//! Each suite is a table whose rows differ along what its rule generalises over — which
//! selector spelling the request names a version by, which version name it carries, which
//! operation reads it, how many versions the document holds and which of them was deleted —
//! rather than the one document a recorded run happened to use. The sentences asserted here
//! are written out, not read off the production helper, so a change of wording is caught.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router};

/// A JSON `Command` document, parameterised by the description its content declares, so
/// two versions of one document differ in content without differing in anything else.
fn command_json(description: &str) -> String {
    format!(
        r#"{{
  "schemaVersion": "2.2",
  "description": "{description}",
  "mainSteps": [
    {{
      "action": "aws:runShellScript",
      "name": "runShell",
      "inputs": {{ "runCommand": ["echo hi"] }}
    }}
  ]
}}"#
    )
}

/// `CreateDocument`, asserting it succeeded.
///
/// A body in a 2.x schema has to state the document's TYPE — the documented default is the
/// legacy generation's — so a case that does not state one is served the type its content is
/// written for.
async fn create_ok(router: &MultiServiceRouter, case: &str, body: &Value) -> Value {
    let mut body = body.clone();
    if body.get("DocumentType").is_none() {
        body["DocumentType"] = json!("Command");
    }
    let (status, response) = call(router, "CreateDocument", &body).await;
    assert_eq!(
        status, 200,
        "case {case}: CreateDocument must succeed, got {status} {response}"
    );
    response["DocumentDescription"].clone()
}

/// `UpdateDocument`, asserting it succeeded, and reporting the version it appended.
async fn update_ok(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    let (status, response) = call(router, "UpdateDocument", body).await;
    assert_eq!(
        status, 200,
        "case {case}: UpdateDocument must succeed, got {status} {response}"
    );
    response["DocumentDescription"]["DocumentVersion"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// A document holding `versions` versions, each with its own content.
async fn document_with_versions(router: &MultiServiceRouter, name: &str, versions: u64) {
    create_ok(
        router,
        name,
        &json!({ "Name": name, "Content": command_json("version 1") }),
    )
    .await;
    for version in 2..=versions {
        let appended = update_ok(
            router,
            name,
            &json!({ "Name": name, "Content": command_json(&format!("version {version}")) }),
        )
        .await;
        assert_eq!(
            appended,
            version.to_string(),
            "case {name}: the update must append version {version}, got {appended}"
        );
    }
}

/// RULE: `DocumentVersion` and `VersionName` each SELECT the version a document read
/// serves, and the two are mutually exclusive — a read carrying both names one version
/// twice and is refused, whether the pair agrees on a version or names two different ones,
/// instead of being served the version either member points at.
#[tokio::test]
async fn a_read_naming_a_version_by_both_selectors_is_refused() {
    let router = router();
    let name = "BothSelectorsDocument";
    create_ok(
        &router,
        "the first version",
        &json!({
            "Name": name,
            "Content": command_json("one"),
            "VersionName": "build-a",
        }),
    )
    .await;
    let appended = update_ok(
        &router,
        "the second version",
        &json!({
            "Name": name,
            "Content": command_json("two"),
            "DocumentVersion": "$LATEST",
            "VersionName": "build-b",
        }),
    )
    .await;
    assert_eq!(appended, "2", "the update must append version 2");

    // Rows span the selector spellings the modelled `DocumentVersion` pattern admits and
    // both ways a pair can be wrong: agreeing on one version, and naming two different
    // ones. Both reads that take the pair are driven, so neither is served one selector
    // while the other refuses.
    for (case, document_version, version_name) in [
        ("an agreeing pair, by number", "2", "build-b"),
        ("a crossed pair, by number", "1", "build-b"),
        ("a crossed pair the other way", "2", "build-a"),
        ("an agreeing pair, by $LATEST", "$LATEST", "build-b"),
        ("a crossed pair, by $LATEST", "$LATEST", "build-a"),
        ("an agreeing pair, by $DEFAULT", "$DEFAULT", "build-a"),
        ("a crossed pair, by $DEFAULT", "$DEFAULT", "build-b"),
        ("a pair naming a version nothing holds", "9", "build-b"),
        ("a pair naming a version name nothing carries", "2", "build-z"),
    ] {
        for operation in ["GetDocument", "DescribeDocument"] {
            let (status, response) = call(
                &router,
                operation,
                &json!({
                    "Name": name,
                    "DocumentVersion": document_version,
                    "VersionName": version_name,
                }),
            )
            .await;
            assert_eq!(
                (status, error_code(&response), error_message(&response)),
                (
                    400,
                    "InvalidParameterCombinationException".to_string(),
                    format!(
                        "Either Document Version: {document_version} or Version Name: \
                         {version_name} must be specified but not both"
                    )
                ),
                "case {case} through {operation}: the pair must be refused, got \
                 {status} {response}"
            );
        }
    }

    // One selector at a time is served: the refusal is of the PAIR, not of either member.
    for (case, body) in [
        ("the version number alone", json!({ "Name": name, "DocumentVersion": "1" })),
        ("the $LATEST selector alone", json!({ "Name": name, "DocumentVersion": "$LATEST" })),
        ("the version name alone", json!({ "Name": name, "VersionName": "build-a" })),
        ("neither selector", json!({ "Name": name })),
    ] {
        for operation in ["GetDocument", "DescribeDocument"] {
            let (status, response) = call(&router, operation, &body).await;
            assert_eq!(
                status, 200,
                "case {case} through {operation}: one selector is served, got \
                 {status} {response}"
            );
        }
    }
}

/// RULE: a version number a delete freed counted a version the document DID mint, so a read
/// that names it is answered with the document at that version being absent — not with the
/// number being out of range, which is the answer for a number the document never minted.
/// The number is never minted again either: the next update counts on from the highest
/// number the document ever held.
#[tokio::test]
async fn a_deleted_version_number_names_a_version_that_no_longer_exists() {
    let router = router();
    // Rows differ in how many versions the document held and WHICH of them the delete took:
    // one in the middle, the newest (so the latest version number moves back), and one of a
    // two-version document. The default version is version 1 throughout, so none of these
    // deletes is the default-version refusal's case.
    for (case, held, deleted, next_minted) in [
        ("the middle version of three", 3, 2, 4),
        ("the newest version of three", 3, 3, 4),
        ("the newest version of two", 2, 2, 3),
        ("the middle version of four", 4, 3, 5),
    ] {
        let name = format!("DeletedVersion{held}Of{deleted}");
        document_with_versions(&router, &name, held).await;
        let (status, response) = call(
            &router,
            "DeleteDocument",
            &json!({ "Name": name, "DocumentVersion": deleted.to_string() }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: the delete of version {deleted} must be served, got \
             {status} {response}"
        );

        // The deleted number, read back through both reads that resolve a version.
        for operation in ["GetDocument", "DescribeDocument"] {
            let (status, response) = call(
                &router,
                operation,
                &json!({ "Name": name, "DocumentVersion": deleted.to_string() }),
            )
            .await;
            assert_eq!(
                (status, error_code(&response), error_message(&response)),
                (
                    400,
                    "InvalidDocument".to_string(),
                    format!("Document with name {name} with version {deleted} does not exist.")
                ),
                "case {case} through {operation}: the deleted version is gone, got \
                 {status} {response}"
            );
        }

        // Making it the default version is refused the same way: the version it counted is
        // no longer there to become one.
        let (status, response) = call(
            &router,
            "UpdateDocumentDefaultVersion",
            &json!({ "Name": name, "DocumentVersion": deleted.to_string() }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response), error_message(&response)),
            (
                400,
                "InvalidDocument".to_string(),
                format!("Document with name {name} with version {deleted} does not exist.")
            ),
            "case {case}: the deleted version cannot become the default, got \
             {status} {response}"
        );

        // A number this document NEVER minted is the other miss: an invalid version, named
        // beside the version the document actually holds.
        let never = held + 40;
        let (status, response) = call(
            &router,
            "GetDocument",
            &json!({ "Name": name, "DocumentVersion": never.to_string() }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidDocumentVersion"),
            "case {case}: a version nothing ever minted is an invalid version, got \
             {status} {response}"
        );

        // Every version the delete did not name is still served, and the versions listing
        // reports exactly those.
        let mut surviving: Vec<String> = Vec::new();
        for version in 1..=held {
            if version == deleted {
                continue;
            }
            surviving.push(version.to_string());
            let (status, response) = call(
                &router,
                "GetDocument",
                &json!({ "Name": name, "DocumentVersion": version.to_string() }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: version {version} is still held, got {status} {response}"
            );
        }
        let (status, response) =
            call(&router, "ListDocumentVersions", &json!({ "Name": name })).await;
        assert_eq!(
            status, 200,
            "case {case}: ListDocumentVersions must succeed, got {status} {response}"
        );
        let listed: Vec<String> = response["DocumentVersions"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| entry["DocumentVersion"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        let mut sorted = listed.clone();
        sorted.sort();
        assert_eq!(
            sorted, surviving,
            "case {case}: the listing reports the surviving versions, got {response}"
        );

        // The number the delete freed is not reissued: the next update counts on from the
        // highest number this document ever minted.
        let appended = update_ok(
            &router,
            case,
            &json!({ "Name": name, "Content": command_json("after the delete") }),
        )
        .await;
        assert_eq!(
            appended,
            next_minted.to_string(),
            "case {case}: the next version must be {next_minted}, got {appended}"
        );
    }
}

/// RULE: the default version is the version every read that names none resolves to, so a
/// document that still holds other versions cannot be left without one — and the sentence
/// that refusal states is FIXED: it names neither the version nor the document.
#[tokio::test]
async fn the_default_version_of_a_document_holding_others_cannot_be_deleted() {
    let router = router();
    // Rows differ in how many versions the document holds and which of them is its default,
    // so the fixed sentence is seen for a default that is the first version, a middle one
    // and the newest.
    for (case, held, default) in [
        ("two versions, the first the default", 2, 1),
        ("three versions, the first the default", 3, 1),
        ("three versions, the middle one the default", 3, 2),
        ("three versions, the newest the default", 3, 3),
    ] {
        let name = format!("DefaultVersion{held}Of{default}");
        document_with_versions(&router, &name, held).await;
        if default != 1 {
            let (status, response) = call(
                &router,
                "UpdateDocumentDefaultVersion",
                &json!({ "Name": name, "DocumentVersion": default.to_string() }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: the default must move to {default}, got {status} {response}"
            );
        }
        for selector in [default.to_string(), "$DEFAULT".to_string()] {
            let (status, response) = call(
                &router,
                "DeleteDocument",
                &json!({ "Name": name, "DocumentVersion": selector }),
            )
            .await;
            assert_eq!(
                (status, error_code(&response), error_message(&response)),
                (
                    400,
                    "InvalidDocumentOperation".to_string(),
                    "Default version of the document can't be deleted.".to_string()
                ),
                "case {case} by {selector}: the default version cannot go, got \
                 {status} {response}"
            );
        }
        // The refusal left every version where it was.
        for version in 1..=held {
            let (status, response) = call(
                &router,
                "DescribeDocument",
                &json!({ "Name": name, "DocumentVersion": version.to_string() }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: version {version} survives the refusal, got {status} {response}"
            );
        }
    }
}

/// RULE: "Systems Manager supports updating only the latest version of the document", so a
/// base that is not the latest is a fault of the VERSION the request named — refused as an
/// invalid document version, in a sentence that states the document's name and no version
/// number at all.
#[tokio::test]
async fn an_update_based_on_a_superseded_version_is_refused_as_an_invalid_version() {
    let router = router();
    // Rows differ in how many versions the document holds and which superseded version the
    // update names, including the spellings a selector has for one.
    for (case, held, selector) in [
        ("the first of two, by number", 2, "1".to_string()),
        ("the first of three, by number", 3, "1".to_string()),
        ("the middle of three, by number", 3, "2".to_string()),
        ("the default, which is not the latest", 3, "$DEFAULT".to_string()),
    ] {
        let name = format!("SupersededBase{held}{}", selector.trim_start_matches('$'));
        document_with_versions(&router, &name, held).await;
        let (status, response) = call(
            &router,
            "UpdateDocument",
            &json!({
                "Name": name,
                "DocumentVersion": selector,
                "Content": command_json("a base that is not the latest"),
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response), error_message(&response)),
            (
                400,
                "InvalidDocumentVersion".to_string(),
                format!(
                    "Version provided for document {name} is not latest. Please provide the \
                     latest version to update document {name}"
                )
            ),
            "case {case}: the superseded base is refused, got {status} {response}"
        );
        // Nothing was appended: the document still reports the versions it held.
        let (status, response) = call(
            &router,
            "DescribeDocument",
            &json!({ "Name": name, "DocumentVersion": "$LATEST" }),
        )
        .await;
        assert_eq!(
            (status, response["Document"]["LatestVersion"].clone()),
            (200, json!(held.to_string())),
            "case {case}: a refused update appends no version, got {response}"
        );
    }
}

/// RULE: a `VersionName` is "unique across all versions of a document", so one another
/// version of the same document already carries cannot name a new one — and the refusal
/// states the name that collided, which is what the caller has to change.
#[tokio::test]
async fn an_update_reusing_a_version_name_is_refused_naming_that_name() {
    let router = router();
    // Version names spanning what the modelled `DocumentVersionName` pattern admits: a
    // dotted release number, a dashed build label, the shortest it allows and a long one.
    for (case, version_name) in [
        ("a dotted release number", "release-1.0"),
        ("a dashed build label", "build-a"),
        ("the shortest name the pattern admits", "1"),
        (
            "a long name well within the modelled length",
            "AVeryLongVersionNameThatIsStillWithinTheModelledLengthLimit",
        ),
    ] {
        let name = format!("VersionName{}", version_name.replace(['-', '.'], ""));
        create_ok(
            &router,
            case,
            &json!({
                "Name": name,
                "Content": command_json("one"),
                "VersionName": version_name,
            }),
        )
        .await;
        let (status, response) = call(
            &router,
            "UpdateDocument",
            &json!({
                "Name": name,
                "DocumentVersion": "$LATEST",
                "VersionName": version_name,
                "Content": command_json("two"),
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response), error_message(&response)),
            (
                400,
                "DuplicateDocumentVersionName".to_string(),
                format!(
                    "Document version name {version_name} has already been used for another \
                     version of this document"
                )
            ),
            "case {case}: the reused version name is refused, got {status} {response}"
        );
        // A name no version carries is accepted, and the document still holds one version
        // under the name that collided.
        let appended = update_ok(
            &router,
            case,
            &json!({
                "Name": name,
                "VersionName": format!("{version_name}-next"),
                "Content": command_json("two"),
            }),
        )
        .await;
        assert_eq!(
            appended, "2",
            "case {case}: a fresh version name is accepted, got {appended}"
        );
        let (status, response) = call(
            &router,
            "GetDocument",
            &json!({ "Name": name, "VersionName": version_name }),
        )
        .await;
        assert_eq!(
            (status, response["DocumentVersion"].clone()),
            (200, json!("1")),
            "case {case}: the name still resolves the version that carries it, got {response}"
        );
    }
}
