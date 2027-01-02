// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the CHARACTERS a tag key may carry, on every operation of this
//! service that takes a tag map.
//!
//! The rule pinned here, over a TABLE of keys rather than one recorded request: a tag key
//! outside the character class the model declares for it (`TagKey`'s
//! `@pattern "^[\p{L}\p{N}\p{Z}_.:/=+@-]+$"` — letters, numbers and separators plus
//! `_ . : / = + - @`) is refused `400` with the fixed sentence
//! [`TAG_CHARACTERS_MESSAGE`], named by the tag layer's own error shape
//! [`TAG_REFUSAL_SHAPE`], and NOTHING is written: the resource the refused request would
//! have created does not show up in its listing, and a tag write that is refused leaves the
//! resource's tags as they were. A key INSIDE that class is accepted on every one of those
//! operations.
//!
//! The class is the one constrained value the framework's boundary walk does not measure —
//! it treats a map key as a path segment rather than as a constrained leaf — so the rows
//! below are what pins that this service measures it anyway, wherever a request can carry a
//! tag map: `CreateWorkload`, `CreateProfile`, `CreateReviewTemplate`, `ImportLens` and
//! `TagResource` (`smithy_query(query="operation",
//! operation="CreateWorkload,CreateProfile,CreateReviewTemplate,ImportLens,TagResource")` —
//! every input that declares a `TagMap`).
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The request builders are the shared `super::workload_harness`, the lens
//! document and the import helper `super::custom_lens_import`'s, and the tag write
//! `super::resource_tagging`'s — a resource is created and tagged by exactly one request
//! each, and this suite must not spell either a second way.

use std::collections::BTreeMap;

use serde_json::Value;

use super::custom_lens_import::{import, lens_document};
use super::resource_tags::{list_tags, tag_map, tags_of};
use super::resource_tagging::tag;
use super::workload_harness::{
    created_id, every_required_answer, minimal_create, minimal_template, Answer, Client,
};

/// The whole `Message` a tag outside the allowed characters is refused with: FIXED text —
/// it names neither the member, nor the offending key, nor the character at fault — ending
/// in the punctuation the class admits. Spelled out here rather than read off the
/// implementation, so the suite pins the sentence itself.
const TAG_CHARACTERS_MESSAGE: &str = "Tags can only contain letters, numbers, spaces, and \
                                      the following special characters: _ . : / = + - @";

/// The error shape that refusal names: the shape of the layer in front of this service that
/// measures tags, which this service's model declares for no operation — the same reading
/// as its missing-resource refusal (`super::resource_tags::TAGGING_NOT_FOUND_CODE`).
/// Spelled out for the same reason as the sentence above.
const TAG_REFUSAL_SHAPE: &str = "BadRequestException";

/// Tag keys OUTSIDE the class `TagKey` declares. The rows differ along the CHARACTER that
/// puts them outside it and along where in the key it sits, which is what the rule
/// generalises over — not along one recorded example.
const UNADMITTED_KEYS: &[(&str, &str)] = &[
    ("a hash", "cost#centre"),
    ("a percent sign", "100%owned"),
    ("an exclamation mark", "team!"),
    ("a comma", "owner,team"),
    ("a semicolon", "a;b"),
    ("a parenthesis", "team(one)"),
    ("an ampersand", "r&d"),
    ("a backslash", "path\\to"),
    ("a quotation mark", "say\"what\""),
    ("an angle bracket", "<stack>"),
    ("a tab, which is a control character rather than a separator", "tab\tkey"),
    ("an emoji, which is a symbol rather than a letter", "launch\u{1F680}"),
    ("no characters at all, which the class admits nothing for", ""),
];

/// Tag keys INSIDE it: one row per kind of character the expression admits, so the rule is
/// pinned from both sides and a gate that refused too much would fail here.
const ADMITTED_KEYS: &[(&str, &str)] = &[
    ("ASCII letters", "Environment"),
    ("digits", "tier2"),
    ("a separator, which is what \\p{Z} admits", "Zone One"),
    (
        "every punctuation mark the class admits",
        "cost.center:team/1=2+3@4-5_6",
    ),
    ("letters outside ASCII", "\u{3A9}\u{3BC}\u{3AD}\u{3B3}\u{3B1}"),
    ("digits outside ASCII", "\u{661}\u{662}\u{663}"),
];

/// The operations whose input can carry a tag map — the five the module docs name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Writer {
    CreateWorkload,
    CreateProfile,
    CreateReviewTemplate,
    ImportLens,
    TagResource,
}

const WRITERS: [Writer; 5] = [
    Writer::CreateWorkload,
    Writer::CreateProfile,
    Writer::CreateReviewTemplate,
    Writer::ImportLens,
    Writer::TagResource,
];

/// One request of `writer` carrying exactly the tag `key` (with a value the model admits),
/// named apart from every other row by `slug`.
///
/// `tagged_arn` is the resource `TagResource` writes to, created once by the caller: a tag
/// write names a resource that already exists, so the refusal under test is about the tag
/// rather than about the ARN.
async fn write_one_tag(
    client: &Client,
    writer: Writer,
    slug: &str,
    key: &str,
    tagged_arn: &str,
) -> Answer {
    let tags: BTreeMap<String, String> = tags_of(&[(key, "a-value")]);
    match writer {
        Writer::CreateWorkload => {
            let mut body = minimal_create(&format!("workload-{slug}"), &format!("tok-wl-{slug}"));
            body["Tags"] = tag_map(&tags);
            client.create(body).await
        }
        Writer::CreateProfile => {
            let mut body = serde_json::json!({
                "ProfileName": format!("profile-{slug}"),
                "ProfileDescription": "a profile under test",
                "ProfileQuestions": every_required_answer(),
                "ClientRequestToken": format!("tok-pr-{slug}"),
            });
            body["Tags"] = tag_map(&tags);
            client.create_profile(body).await
        }
        Writer::CreateReviewTemplate => {
            let mut body = minimal_template(&format!("template-{slug}"), &format!("tok-rt-{slug}"));
            body["Tags"] = tag_map(&tags);
            client.create_review_template(body).await
        }
        Writer::ImportLens => {
            let document =
                lens_document(&format!("Lens {slug}"), None, &[("governance", 1, 2)]).to_string();
            import(
                client,
                &document,
                None,
                &format!("tok-lens-{slug}"),
                Some(tag_map(&tags)),
            )
            .await
        }
        Writer::TagResource => tag(client, tagged_arn, &tags).await,
    }
}

/// Whether the resource `writer` would have created under `slug` is there NOW — read
/// through that resource's own listing, so the check is what a later caller would see
/// rather than a peek into the store.
///
/// `TagResource` creates nothing, so for it the question is whether the refused tag landed
/// on the resource it named.
async fn wrote_something(client: &Client, writer: Writer, slug: &str, tagged_arn: &str) -> bool {
    match writer {
        Writer::CreateWorkload => {
            let answer = client.list(serde_json::json!({})).await;
            named(&answer, "WorkloadSummaries", "WorkloadName", &format!("workload-{slug}"))
        }
        Writer::CreateProfile => {
            let answer = client.list_profiles("").await;
            named(&answer, "ProfileSummaries", "ProfileName", &format!("profile-{slug}"))
        }
        Writer::CreateReviewTemplate => {
            let answer = client.list_review_templates("").await;
            named(
                &answer,
                "ReviewTemplates",
                "TemplateName",
                &format!("template-{slug}"),
            )
        }
        Writer::ImportLens => {
            let answer = client.send("GET", "/lenses", None).await;
            named(&answer, "LensSummaries", "LensName", &format!("Lens {slug}"))
        }
        Writer::TagResource => {
            let answer = list_tags(client, tagged_arn).await;
            answer
                .body
                .get("Tags")
                .and_then(Value::as_object)
                .is_some_and(|tags| !tags.is_empty())
        }
    }
}

/// Whether `listing` reports an entry whose `member` is `value`.
fn named(answer: &Answer, listing: &str, member: &str, value: &str) -> bool {
    answer
        .body
        .get(listing)
        .and_then(Value::as_array)
        .is_some_and(|entries| {
            entries
                .iter()
                .any(|entry| entry.get(member).and_then(Value::as_str) == Some(value))
        })
}

/// A key outside the declared class is refused, by every operation that takes a tag map,
/// and nothing is written.
#[tokio::test]
async fn a_tag_key_outside_the_declared_characters_is_refused_and_writes_nothing() {
    let client = Client::new();
    // The resource `TagResource` writes to: created with no tags at all, so any tag the
    // checks below find on it came from a refused write.
    let tagged_arn = created_workload_arn(&client).await;

    for (index, (case, key)) in UNADMITTED_KEYS.iter().enumerate() {
        for writer in WRITERS {
            let slug = format!("bad-{index:02}-{writer:?}").to_lowercase();
            let answer = write_one_tag(&client, writer, &slug, key, &tagged_arn).await;
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (400, TAG_REFUSAL_SHAPE),
                "case {case:?} on {writer:?}: a tag key outside the declared characters must \
                 be refused, got {answer:?}"
            );
            assert_eq!(
                answer.body.get("Message").and_then(Value::as_str),
                Some(TAG_CHARACTERS_MESSAGE),
                "case {case:?} on {writer:?}: unexpected Message, got {answer:?}"
            );
            assert!(
                !wrote_something(&client, writer, &slug, &tagged_arn).await,
                "case {case:?} on {writer:?}: a refused request must write nothing"
            );
        }
    }
}

/// A key inside the declared class is accepted by every one of those operations, and a tag
/// map naming one is stored.
#[tokio::test]
async fn a_tag_key_inside_the_declared_characters_is_accepted() {
    let client = Client::new();
    let tagged_arn = created_workload_arn(&client).await;

    for (index, (case, key)) in ADMITTED_KEYS.iter().enumerate() {
        for writer in WRITERS {
            let slug = format!("ok-{index:02}-{writer:?}").to_lowercase();
            let answer = write_one_tag(&client, writer, &slug, key, &tagged_arn).await;
            assert_eq!(
                answer.status,
                accepted_status(writer),
                "case {case:?} on {writer:?}: a tag key the model admits must be accepted, \
                 got {answer:?}"
            );
            // The accepted write really landed, read back through the resource's own
            // listing — which is also what makes the same check a REFUSED row asserts
            // nothing about mean something.
            assert!(
                wrote_something(&client, writer, &slug, &tagged_arn).await,
                "case {case:?} on {writer:?}: an accepted request must be readable afterwards"
            );
        }
        // The key really reached the store, read back through the tag listing of the
        // resource the tag write named.
        let listed = list_tags(&client, &tagged_arn).await;
        assert_eq!(
            listed
                .body
                .get("Tags")
                .and_then(|tags| tags.get(*key))
                .and_then(Value::as_str),
            Some("a-value"),
            "case {case:?}: the accepted tag must be readable afterwards, got {listed:?}"
        );
    }
}

/// The status `writer` answers a request it accepts with: `TagResource` is modelled
/// `@http(code: 204)` with an empty output, every create 200
/// (`smithy_query(query="operation",
/// operation="CreateWorkload,CreateProfile,CreateReviewTemplate,ImportLens,TagResource")`).
fn accepted_status(writer: Writer) -> u16 {
    match writer {
        Writer::TagResource => 204,
        _ => 200,
    }
}

/// A workload carrying no tags, whose ARN the `TagResource` rows write to.
async fn created_workload_arn(client: &Client) -> String {
    let answer = client
        .create(minimal_create("tag-key-characters", "tok-wl-tag-key-characters"))
        .await;
    let workload_id = created_id(&answer, "the workload the tag writes name");
    let read = client.get(&workload_id).await;
    read.body
        .get("Workload")
        .and_then(|workload| workload.get("WorkloadArn"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the created workload must report its ARN, got {read:?}"))
        .to_string()
}
