// SPDX-License-Identifier: CC0-1.0

//! How a revision LISTING names an inline revision, driven over the wire.
//!
//! RULE: an inline revision carries the whole AppSpec document, and what identifies it is "the
//! SHA256 hash value of the revision content"
//! (`smithy_query(query="shape",shape="AppSpecContent")`) — so a listing names it by that
//! digest alone, with no second copy of the document beside it, and the location it hands back
//! is one that resolves to the very revision it was listed for: a client round-trips the
//! listed location through `GetApplicationRevision` and `BatchGetApplicationRevisions` without
//! sending back a document AWS never answered. Every other revision form names an artifact
//! elsewhere, so it is listed exactly as it was registered.
//!
//! The harness is `codedeploy_lifecycle`'s, the one every suite of this target drives the
//! service through.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{content_digest, error_code, s3_revision, Emulator};

/// The application every case registers its revisions against.
const APPLICATION: &str = "listed-inline";

/// An inline revision of `form` (`appSpecContent` or the deprecated `string`) carrying
/// `content`, as a client registers one.
fn inline(form: &str, content: &str) -> Value {
    let revision_type = if form == "string" {
        "String"
    } else {
        "AppSpecContent"
    };
    json!({"revisionType": revision_type, form: {"content": content}})
}

/// The same revision as a LISTING names it: the digest of that content and nothing else.
fn named_by_digest(form: &str, content: &str) -> Value {
    let revision_type = if form == "string" {
        "String"
    } else {
        "AppSpecContent"
    };
    json!({"revisionType": revision_type, form: {"sha256": content_digest(content)}})
}

/// Register `revision` against the application.
async fn register(emulator: &Emulator, revision: &Value) {
    emulator
        .ok(
            "RegisterApplicationRevision",
            json!({"applicationName": APPLICATION, "revision": revision}),
        )
        .await;
}

/// The revisions `ListApplicationRevisions` answers for the application.
async fn listed(emulator: &Emulator) -> Vec<Value> {
    emulator
        .ok(
            "ListApplicationRevisions",
            json!({"applicationName": APPLICATION}),
        )
        .await["revisions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// RULE: see the module docs — a listing names an inline revision by its digest alone, and
/// that location resolves to the registered revision through both readers.
#[tokio::test]
async fn a_listing_names_an_inline_revision_by_its_digest_alone() {
    // Rows differ along what the rule generalises over: which inline form carries the
    // document, and what that document is — a YAML AppSpec, a JSON one, one that is no
    // AppSpec at all, and one carrying the characters a listing would have to escape.
    let documents: &[(&str, &str, &str)] = &[
        ("an appSpecContent YAML revision", "appSpecContent", "version: 0.0\nResources: []\n"),
        (
            "an appSpecContent JSON revision",
            "appSpecContent",
            "{\"version\":\"0.0\",\"Resources\":[]}",
        ),
        (
            "an appSpecContent revision that is no AppSpec",
            "appSpecContent",
            "not-an-appspec",
        ),
        (
            "an appSpecContent revision carrying quotes and newlines",
            "appSpecContent",
            "version: 0.0\nhooks:\n  - \"after\": 'install'\n",
        ),
        ("a string revision", "string", "version: 0.0\nResources:\n  - web: {}\n"),
    ];

    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": APPLICATION, "computePlatform": "Lambda"}),
        )
        .await;
    // One revision that names an artifact ELSEWHERE, so the rule is read against a form that
    // carries no document to leave out.
    let s3 = s3_revision("my-bucket", "app.zip");
    register(&emulator, &s3).await;
    for (_, form, content) in documents {
        register(&emulator, &inline(form, content)).await;
    }

    let page = listed(&emulator).await;
    assert!(
        page.contains(&s3),
        "expected the S3 revision to be listed exactly as it was registered, got {page:?}"
    );
    for (case, form, content) in documents {
        let expected = named_by_digest(form, content);
        assert!(
            page.contains(&expected),
            "case {case:?}: expected the listing to name it {expected:?}, got {page:?}"
        );
        // Nothing of the document is in the listing at all, whichever member it would sit in.
        assert!(
            !serde_json::to_string(&page)
                .unwrap_or_default()
                .contains(&content[..content.len().min(16)]),
            "case {case:?}: expected the listing to carry none of the document, got {page:?}"
        );

        // And the listed location resolves to the revision it was listed for, through both
        // readers a client feeds it to.
        let read = emulator
            .ok(
                "GetApplicationRevision",
                json!({"applicationName": APPLICATION, "revision": expected}),
            )
            .await;
        assert_eq!(
            read["revision"][*form]["sha256"].as_str(),
            Some(content_digest(content).as_str()),
            "case {case:?}: expected the listed location to resolve, got {read:?}"
        );
        assert!(
            read["revisionInfo"]["registerTime"].as_f64().is_some(),
            "case {case:?}: expected the registration the listing was answered from, got {read:?}"
        );
        let batched = emulator
            .ok(
                "BatchGetApplicationRevisions",
                json!({"applicationName": APPLICATION, "revisions": [expected]}),
            )
            .await;
        assert_eq!(
            batched["revisions"][0]["revisionLocation"][*form]["sha256"].as_str(),
            Some(content_digest(content).as_str()),
            "case {case:?}: expected the batch reader to resolve it too, got {batched:?}"
        );
    }
}

/// RULE: the digest IS the identity, so a location naming a digest no revision of the
/// application was registered under resolves to nothing — the listing hands out no key that
/// resolves by accident.
#[tokio::test]
async fn a_digest_no_revision_was_registered_under_resolves_to_nothing() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": APPLICATION, "computePlatform": "Lambda"}),
        )
        .await;
    register(&emulator, &inline("appSpecContent", "version: 0.0\n")).await;
    // Rows differ along WHICH digest is asked for: one of another document, and one of the
    // registered document under the OTHER inline form, which is a different revision.
    let rows: &[(&str, Value)] = &[
        (
            "the digest of a document nothing registered",
            named_by_digest("appSpecContent", "version: 0.0\nResources: []\n"),
        ),
        (
            "the registered document under the other inline form",
            named_by_digest("string", "version: 0.0\n"),
        ),
    ];
    for (case, revision) in rows {
        let (status, body) = emulator
            .call(
                "GetApplicationRevision",
                json!({"applicationName": APPLICATION, "revision": revision}),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "RevisionDoesNotExistException"),
            "case {case:?}: expected the unregistered revision to be refused, got {status} \
             with {body:?}"
        );
    }
}
