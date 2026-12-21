// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `ImportHubContent` and the `DescribeHubContent` read that
//! replays what it stored.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! crate-shared harness from [`crate::inference_deployment_lifecycle`]. The hub is created
//! by `CreateHub`, the content imported by `ImportHubContent`, and every record read back
//! through `DescribeHubContent`, `ListHubContents` and `ListTags` — nothing is seeded into
//! the store except where a case asserts what the store holds at the instant of the call.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: the
//! members an import stores for every `HubContentType` and every shape of optional member
//! and document, the version an import that names none takes, the collision and
//! not-found refusals, and the import the clock finishes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    self, ComAmazonawsSagemakerSagemakerState,
};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// The region the harness signs for, and so the region every minted ARN names.
const REGION: &str = "us-east-1";

/// The hub every case imports into.
const HUB: &str = "import-hub";

/// A deadline far longer than the span this state gives an import's `Importing` status, so
/// a loaded runner cannot fail the wait: nothing here asserts on how long the transition
/// took, only that the version reaches the status the clock owes it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll below waits before looking again. It bounds how often the condition
/// is re-read, not how long the test waits for it.
const POLL_EVERY: Duration = Duration::from_millis(20);

/// One row of the import table.
struct Row<'a> {
    case: &'a str,
    /// A `HubContentType` member
    /// (`smithy_query(query="shape",shape="HubContentType")`).
    content_type: &'a str,
    /// The `HubContentVersion` the request names, or `None` to let the service mint one.
    version: Option<&'a str>,
    /// The version the record is expected to carry.
    expected_version: &'a str,
    display_name: Option<&'a str>,
    description: Option<&'a str>,
    markdown: Option<&'a str>,
    /// A `HubContentSupportStatus` member
    /// (`smithy_query(query="shape",shape="HubContentSupportStatus")`).
    support_status: Option<&'a str>,
    search_keywords: &'a [&'a str],
    tags: &'a [(&'a str, &'a str)],
    document: &'a str,
    /// The (origin, copy) pairs the document above declares, written out here rather than
    /// parsed, so the expectation does not come from the code under test.
    dependencies: &'a [(Option<&'a str>, Option<&'a str>)],
}

/// The ARN a hub content of `name` at `version` in [`HUB`] is minted with — the ARN of one
/// VERSION of the content.
fn content_arn(content_type: &str, name: &str, version: &str) -> String {
    format!(
        "arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/{HUB}/{content_type}/{name}/{version}"
    )
}

/// The ARN of the CONTENT itself, carrying no version segment — the ARN the tag operations
/// address, since a tag belongs to the content rather than to one revision of it.
fn content_tag_arn(content_type: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/{HUB}/{content_type}/{name}")
}

fn hub_arn(hub: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub/{hub}")
}

/// An emulator holding [`HUB`], created over the wire.
async fn emulator_with_hub() -> Emulator {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateHub",
            &json!({ "HubName": HUB, "HubDescription": "a hub to import into" }),
        )
        .await;
    emulator
}

/// An `ImportHubContent` body: the four required members, plus whatever `extra` carries.
fn import_request(hub: &str, name: &str, content_type: &str, document: &str, extra: Value) -> Value {
    let mut body = json!({
        "HubName": hub,
        "HubContentName": name,
        "HubContentType": content_type,
        "DocumentSchemaVersion": "1.0.0",
        "HubContentDocument": document,
    });
    for (member, value) in extra.as_object().expect("an object of extra members") {
        body[member.clone()] = value.clone();
    }
    body
}

/// The optional members of `row` as an `ImportHubContent` body carries them.
fn optional_members(row: &Row<'_>) -> Value {
    let mut extra = json!({});
    if let Some(version) = row.version {
        extra["HubContentVersion"] = json!(version);
    }
    if let Some(display_name) = row.display_name {
        extra["HubContentDisplayName"] = json!(display_name);
    }
    if let Some(description) = row.description {
        extra["HubContentDescription"] = json!(description);
    }
    if let Some(markdown) = row.markdown {
        extra["HubContentMarkdown"] = json!(markdown);
    }
    if let Some(support_status) = row.support_status {
        extra["SupportStatus"] = json!(support_status);
    }
    if !row.search_keywords.is_empty() {
        extra["HubContentSearchKeywords"] = json!(row.search_keywords);
    }
    if !row.tags.is_empty() {
        extra["Tags"] = Value::Array(
            row.tags
                .iter()
                .map(|(key, value)| json!({ "Key": key, "Value": value }))
                .collect(),
        );
    }
    extra
}

/// A `DescribeHubContent` body for `name`, at `version` when one is named.
fn describe_request(hub: &str, content_type: &str, name: &str, version: Option<&str>) -> Value {
    let mut body = json!({
        "HubName": hub,
        "HubContentType": content_type,
        "HubContentName": name,
    });
    if let Some(version) = version {
        body["HubContentVersion"] = json!(version);
    }
    body
}

/// An optional string member of a response, absent when the response omits it.
fn optional_field(body: &Value, member: &str) -> Option<String> {
    body.get(member)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Read the content again until `DescribeHubContent` reports the `Available` status the
/// clock owes the import, or a generous deadline passes: the wait is on the CONDITION,
/// never on a fixed time.
async fn poll_until_available(
    emulator: &Emulator,
    case: &str,
    content_type: &str,
    name: &str,
    version: Option<&str>,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator
            .ok(
                "DescribeHubContent",
                &describe_request(HUB, content_type, name, version),
            )
            .await;
        let status = str_field(&described, "HubContentStatus");
        if status == "Available" {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: expected {name} to reach Available before the deadline, \
             last reported {status:?}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The `HubContentSummaries` row `ListHubContents` reports for `name`, or a panic naming
/// the case.
async fn listed(emulator: &Emulator, case: &str, content_type: &str, name: &str) -> Value {
    let body = emulator
        .ok(
            "ListHubContents",
            &json!({ "HubName": HUB, "HubContentType": content_type }),
        )
        .await;
    let rows = body
        .get("HubContentSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    rows.iter()
        .find(|row| str_field(row, "HubContentName") == name)
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: no listed content named {name}, got {rows:?}"))
}

/// The tags `ListTags` reports for `arn`, as (key, value) pairs.
async fn listed_tags(emulator: &Emulator, arn: &str) -> Vec<(String, String)> {
    let body = emulator.ok("ListTags", &json!({ "ResourceArn": arn })).await;
    body.get("Tags")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a Tags list in {body}"))
        .iter()
        .map(|tag| (str_field(tag, "Key"), str_field(tag, "Value")))
        .collect()
}

/// The table every member-level assertion below runs over. Rows differ along what the rule
/// generalises over: the `HubContentType` (every modelled member), which optional members
/// the request carries (all of them, none, and in between), and the shape of the document
/// (declaring several dependencies, one, none, and a document that is not JSON at all).
fn rows() -> Vec<Row<'static>> {
    vec![
        Row {
            case: "model-with-every-member",
            content_type: "Model",
            version: Some("1.2.3"),
            expected_version: "1.2.3",
            display_name: Some("A demo model"),
            description: Some("the model this hub serves"),
            markdown: Some("# Demo model\n\nA table and a [link](https://example.invalid)."),
            support_status: Some("Supported"),
            search_keywords: &["demo", "model"],
            tags: &[("team", "ml"), ("env", "test")],
            document: r#"{"Dependencies":[
                {"DependencyOriginPath":"s3://artifacts/model.tar.gz",
                 "DependencyCopyPath":"model/"},
                {"DependencyOriginPath":"s3://artifacts/inference.py"}
            ],"Url":"https://example.invalid/model"}"#,
            dependencies: &[
                (
                    Some("s3://artifacts/model.tar.gz"),
                    Some("model/"),
                ),
                (Some("s3://artifacts/inference.py"), None),
            ],
        },
        Row {
            case: "notebook-with-nothing-optional",
            content_type: "Notebook",
            version: None,
            expected_version: "1.0.0",
            display_name: None,
            description: None,
            markdown: None,
            support_status: None,
            search_keywords: &[],
            tags: &[],
            document: r#"{"Notebook":"intro.ipynb"}"#,
            dependencies: &[],
        },
        Row {
            case: "dataset-with-keywords",
            content_type: "DataSet",
            version: Some("2.0.0"),
            expected_version: "2.0.0",
            display_name: None,
            description: Some("a dataset"),
            markdown: None,
            support_status: Some("Deprecated"),
            search_keywords: &["tabular"],
            tags: &[("owner", "a")],
            document: r#"{"Dependencies":[{"DependencyCopyPath":"data/"}]}"#,
            dependencies: &[(None, Some("data/"))],
        },
        Row {
            case: "jsondoc-with-a-document-that-is-not-json",
            content_type: "JsonDoc",
            version: Some("10.0.0"),
            expected_version: "10.0.0",
            display_name: Some("not a document"),
            description: None,
            markdown: Some("plain markdown"),
            support_status: Some("Restricted"),
            search_keywords: &[],
            tags: &[],
            document: "this document is not JSON at all",
            dependencies: &[],
        },
        Row {
            case: "modelreference-imported-rather-than-referenced",
            content_type: "ModelReference",
            version: Some("3.4.5"),
            expected_version: "3.4.5",
            display_name: None,
            description: None,
            markdown: None,
            support_status: Some("Supported"),
            search_keywords: &["reference"],
            tags: &[],
            document: r#"{"Dependencies":[]}"#,
            dependencies: &[],
        },
    ]
}

/// RULE: an import records ONE version of the named content in the named hub — the
/// document it carried, its markdown, the dependencies that document declares and the
/// metadata beside them — answers the hub's ARN with the content ARN minted at that
/// version, and every reader replays exactly what was stored.
#[tokio::test]
async fn an_import_stores_the_document_and_every_reader_replays_it() {
    for row in rows() {
        let emulator = emulator_with_hub().await;
        let name = format!("content-{}", row.content_type.to_lowercase());
        let body = import_request(
            HUB,
            &name,
            row.content_type,
            row.document,
            optional_members(&row),
        );

        let imported = emulator.ok("ImportHubContent", &body).await;
        let expected_arn = content_arn(row.content_type, &name, row.expected_version);
        assert_eq!(
            str_field(&imported, "HubArn"),
            hub_arn(HUB),
            "case {}: HubArn must name the hub imported into, got {imported:?}",
            row.case
        );
        assert_eq!(
            str_field(&imported, "HubContentArn"),
            expected_arn,
            "case {}: HubContentArn must carry the stored version, got {imported:?}",
            row.case
        );

        // Read back over the wire, once the import the clock owed is finished.
        let described =
            poll_until_available(&emulator, row.case, row.content_type, &name, None).await;
        let expected: Vec<(&str, Option<String>)> = vec![
            ("HubContentName", Some(name.clone())),
            ("HubContentArn", Some(expected_arn.clone())),
            ("HubContentVersion", Some(row.expected_version.to_string())),
            ("HubContentType", Some(row.content_type.to_string())),
            ("DocumentSchemaVersion", Some("1.0.0".to_string())),
            ("HubName", Some(HUB.to_string())),
            ("HubArn", Some(hub_arn(HUB))),
            ("HubContentDocument", Some(row.document.to_string())),
            (
                "HubContentDisplayName",
                row.display_name.map(str::to_string),
            ),
            (
                "HubContentDescription",
                row.description.map(str::to_string),
            ),
            ("HubContentMarkdown", row.markdown.map(str::to_string)),
            ("SupportStatus", row.support_status.map(str::to_string)),
            // An import carries its own document, so it points at no public content and
            // accepts no referenced version: both members belong to a reference.
            ("SageMakerPublicHubContentArn", None),
            ("ReferenceMinVersion", None),
            ("FailureReason", None),
        ];
        for (member, want) in expected {
            assert_eq!(
                optional_field(&described, member),
                want,
                "case {}: {member}, got {described:?}",
                row.case
            );
        }
        let keywords: Vec<String> = described
            .get("HubContentSearchKeywords")
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            keywords,
            row.search_keywords
                .iter()
                .map(|keyword| (*keyword).to_string())
                .collect::<Vec<String>>(),
            "case {}: HubContentSearchKeywords, got {described:?}",
            row.case
        );
        let reported: Vec<(Option<String>, Option<String>)> = described
            .get("HubContentDependencies")
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .map(|entry| {
                        (
                            optional_field(entry, "DependencyOriginPath"),
                            optional_field(entry, "DependencyCopyPath"),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            reported,
            row.dependencies
                .iter()
                .map(|(origin, copy)| (origin.map(str::to_string), copy.map(str::to_string)))
                .collect::<Vec<(Option<String>, Option<String>)>>(),
            "case {}: the dependencies the document declares, got {described:?}",
            row.case
        );
        assert!(
            described.get("CreationTime").is_some()
                && described.get("LastModifiedTime").is_some()
                && described.get("CreatedBy").is_some(),
            "case {}: the record's own timestamps and provenance, got {described:?}",
            row.case
        );

        // The listing and the tag reader resolve the same record.
        let row_listed = listed(&emulator, row.case, row.content_type, &name).await;
        assert_eq!(
            str_field(&row_listed, "HubContentArn"),
            expected_arn,
            "case {}: the listed ARN must be the imported one, got {row_listed:?}",
            row.case
        );
        assert_eq!(
            str_field(&row_listed, "HubContentVersion"),
            row.expected_version,
            "case {}: the listed version, got {row_listed:?}",
            row.case
        );
        let mut tags = listed_tags(&emulator, &content_tag_arn(row.content_type, &name)).await;
        tags.sort();
        let mut want: Vec<(String, String)> = row
            .tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        want.sort();
        assert_eq!(
            tags, want,
            "case {}: ListTags must report the tags the import carried",
            row.case
        );
    }
}

/// RULE: an import that names no `HubContentVersion` takes the content's first version,
/// and a later one the next revision above the greatest version that content is held at.
#[tokio::test]
async fn an_unversioned_import_takes_the_next_revision() {
    // Rows: the versions already held of one content, and the version an import that names
    // none then takes. They differ along how many versions are held and where they sit —
    // including a pair whose dotted components order differently from their text
    // (`1.9.0` is BELOW `1.10.0`) and a component at its four-digit ceiling.
    let cases: [(&str, &[&str], &str); 6] = [
        ("none-held", &[], "1.0.0"),
        ("one-held", &["1.0.0"], "1.0.1"),
        ("several-held", &["1.0.0", "2.5.0"], "2.5.1"),
        ("text-order-differs", &["1.9.0", "1.10.0"], "1.10.1"),
        ("patch-at-the-ceiling", &["1.0.9999"], "1.1.0"),
        ("minor-at-the-ceiling", &["1.9999.9999"], "2.0.0"),
    ];

    for (case, held, expected) in cases {
        let emulator = emulator_with_hub().await;
        let name = "versioned-content";
        for version in held {
            emulator
                .ok(
                    "ImportHubContent",
                    &import_request(
                        HUB,
                        name,
                        "Model",
                        "{}",
                        json!({ "HubContentVersion": version }),
                    ),
                )
                .await;
        }

        let imported = emulator
            .ok(
                "ImportHubContent",
                &import_request(HUB, name, "Model", "{}", json!({})),
            )
            .await;
        assert_eq!(
            str_field(&imported, "HubContentArn"),
            content_arn("Model", name, expected),
            "case {case}: the minted version, got {imported:?}"
        );

        // A describe that names no version reports the content's current revision, which
        // is the version this import just minted.
        let described = poll_until_available(&emulator, case, "Model", name, None).await;
        assert_eq!(
            str_field(&described, "HubContentVersion"),
            expected,
            "case {case}: a describe naming no version reports the greatest one, \
             got {described:?}"
        );
        // Every version the hub holds stays readable at its own version.
        for version in held {
            let earlier = emulator
                .ok(
                    "DescribeHubContent",
                    &describe_request(HUB, "Model", name, Some(version)),
                )
                .await;
            assert_eq!(
                str_field(&earlier, "HubContentVersion"),
                *version,
                "case {case}: the earlier version {version} must still be readable, \
                 got {earlier:?}"
            );
        }
    }
}

/// RULE: `OriginalCreationTime` is the creation instant of the content's FIRST version —
/// its own `CreationTime` while the hub holds one version of it, and the first version's
/// creation once later revisions are imported.
#[tokio::test]
async fn the_original_creation_time_is_the_contents_first_version() {
    // Rows differ along how many versions of one content the hub holds, and in which order
    // the versions are imported — including a revision whose dotted components order
    // differently from its text.
    let cases: [(&str, &str, &[&str]); 3] = [
        ("one-version", "singly", &["1.0.0"]),
        ("two-versions", "revised", &["1.0.0", "1.1.0"]),
        ("three-versions", "thrice", &["1.9.0", "1.10.0", "2.0.0"]),
    ];

    for (case, name, versions) in cases {
        let emulator = emulator_with_hub().await;
        let mut first_created: Option<f64> = None;
        for version in versions {
            emulator
                .ok(
                    "ImportHubContent",
                    &import_request(
                        HUB,
                        name,
                        "Model",
                        "{}",
                        json!({ "HubContentVersion": version }),
                    ),
                )
                .await;
            let row = listed(&emulator, case, "Model", name).await;
            let created = row
                .get("CreationTime")
                .and_then(Value::as_f64)
                .unwrap_or_else(|| panic!("case {case}: a CreationTime, got {row:?}"));
            let original = row
                .get("OriginalCreationTime")
                .and_then(Value::as_f64)
                .unwrap_or_else(|| panic!("case {case}: an OriginalCreationTime, got {row:?}"));
            let first = *first_created.get_or_insert(created);
            assert_eq!(
                original, first,
                "case {case}/{version}: OriginalCreationTime must be the first version's \
                 creation {first}, got {original}"
            );
            assert!(
                created >= original,
                "case {case}/{version}: this version was created at or after the content, \
                 got {created} and {original}"
            );
        }
    }
}

/// RULE: a version the hub already holds of a content is refused with the modelled
/// `ResourceInUse` and the service's sentence for it, and the stored version is left
/// exactly as it was; a version that differs in the hub, the type or the version itself is
/// not that collision.
#[tokio::test]
async fn a_version_the_hub_already_holds_is_refused_and_left_untouched() {
    let emulator = emulator_with_hub().await;
    emulator
        .ok(
            "CreateHub",
            &json!({ "HubName": "other-hub", "HubDescription": "another hub" }),
        )
        .await;
    let first = import_request(
        HUB,
        "collided",
        "Model",
        r#"{"Url":"the first document"}"#,
        json!({ "HubContentVersion": "1.0.0" }),
    );
    emulator.ok("ImportHubContent", &first).await;

    // Rows: the colliding import differs from the first in every member it may differ in,
    // so the refusal follows from the hub, the type, the name and the version alone.
    let collisions: Vec<(&str, Value)> = vec![
        ("identical", first.clone()),
        (
            "another-document",
            import_request(
                HUB,
                "collided",
                "Model",
                r#"{"Url":"a second document"}"#,
                json!({ "HubContentVersion": "1.0.0", "HubContentDescription": "other" }),
            ),
        ),
        (
            "hub-named-by-arn",
            import_request(
                &hub_arn(HUB),
                "collided",
                "Model",
                "{}",
                json!({ "HubContentVersion": "1.0.0" }),
            ),
        ),
    ];
    for (case, body) in collisions {
        let (status, refused) = emulator.call("ImportHubContent", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceInUse",
            "case {case}: error code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            "Hub content with version 1.0.0 already exists.",
            "case {case}: refusal message, got {refused:?}"
        );
        let described = emulator
            .ok(
                "DescribeHubContent",
                &describe_request(HUB, "Model", "collided", Some("1.0.0")),
            )
            .await;
        assert_eq!(
            str_field(&described, "HubContentDocument"),
            r#"{"Url":"the first document"}"#,
            "case {case}: a refused import must not overwrite the stored document, \
             got {described:?}"
        );
    }

    // Rows that are NOT the collision: the same name at another version, under another
    // type, and in another hub.
    let accepted: Vec<(&str, Value, String)> = vec![
        (
            "another-version",
            import_request(
                HUB,
                "collided",
                "Model",
                "{}",
                json!({ "HubContentVersion": "1.0.1" }),
            ),
            content_arn("Model", "collided", "1.0.1"),
        ),
        (
            "another-type",
            import_request(
                HUB,
                "collided",
                "Notebook",
                "{}",
                json!({ "HubContentVersion": "1.0.0" }),
            ),
            content_arn("Notebook", "collided", "1.0.0"),
        ),
        (
            "another-hub",
            import_request(
                "other-hub",
                "collided",
                "Model",
                "{}",
                json!({ "HubContentVersion": "1.0.0" }),
            ),
            format!(
                "arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/other-hub/Model/collided/1.0.0"
            ),
        ),
    ];
    for (case, body, expected_arn) in accepted {
        let imported = emulator.ok("ImportHubContent", &body).await;
        assert_eq!(
            str_field(&imported, "HubContentArn"),
            expected_arn,
            "case {case}: this import is not the collision, got {imported:?}"
        );
    }
}

/// RULE: a hub, a content or a content version this account holds none of is refused with
/// the modelled `ResourceNotFound` and the family's own sentence, and nothing is recorded.
#[tokio::test]
async fn an_unresolvable_hub_or_content_is_refused_with_resource_not_found() {
    let emulator = emulator_with_hub().await;
    emulator
        .ok(
            "ImportHubContent",
            &import_request(
                HUB,
                "present",
                "Model",
                "{}",
                json!({ "HubContentVersion": "1.0.0" }),
            ),
        )
        .await;

    // Rows differ along WHICH identifier resolves to nothing — the hub (by name and by
    // ARN, both forms of the modelled `HubNameOrArn`), the content name, the content type
    // and the version — and across both the write and the read.
    let cases: Vec<(&str, &str, Value, String)> = vec![
        (
            "import-into-a-hub-never-created",
            "ImportHubContent",
            import_request("no-such-hub", "any", "Model", "{}", json!({})),
            "Hub with name no-such-hub does not exist.".to_string(),
        ),
        (
            "import-into-a-hub-never-created-named-by-arn",
            "ImportHubContent",
            import_request(&hub_arn("no-such-hub"), "any", "Model", "{}", json!({})),
            "Hub with name no-such-hub does not exist.".to_string(),
        ),
        (
            "describe-in-a-hub-never-created",
            "DescribeHubContent",
            describe_request("no-such-hub", "Model", "present", None),
            "Hub with name no-such-hub does not exist.".to_string(),
        ),
        (
            "describe-a-content-never-imported",
            "DescribeHubContent",
            describe_request(HUB, "Model", "absent", None),
            "Hub content with name absent does not exist.".to_string(),
        ),
        (
            "describe-a-content-under-another-type",
            "DescribeHubContent",
            describe_request(HUB, "Notebook", "present", None),
            "Hub content with name present does not exist.".to_string(),
        ),
        (
            "describe-a-version-never-imported",
            "DescribeHubContent",
            describe_request(HUB, "Model", "present", Some("9.9.9")),
            "Hub content with name present does not exist.".to_string(),
        ),
    ];

    for (case, target, body, expected) in cases {
        let (status, refused) = emulator.call(target, &body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFound",
            "case {case}: error code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            expected,
            "case {case}: refusal message, got {refused:?}"
        );
    }

    // The one import that succeeded is still the only record the hub holds.
    let body = emulator
        .ok(
            "ListHubContents",
            &json!({ "HubName": HUB, "HubContentType": "Model" }),
        )
        .await;
    let rows = body
        .get("HubContentSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        rows.len(),
        1,
        "a refused call must record nothing, got {rows:?}"
    );
}

/// RULE: an import is not complete at the call that starts it — the version is recorded in
/// the non-terminal `Importing` status with the `Available` transition the clock owes it —
/// and once that transition is materialised it is stable: a later read reports the same
/// status and the same instants.
#[tokio::test]
async fn an_import_is_importing_until_the_transition_is_due() {
    let emulator = emulator_with_hub().await;
    let imported = emulator
        .ok(
            "ImportHubContent",
            &import_request(
                HUB,
                "settling",
                "Model",
                "{}",
                json!({ "HubContentVersion": "1.0.0" }),
            ),
        )
        .await;
    let arn = str_field(&imported, "HubContentArn");

    // What the store holds at the instant the import returned, read directly so the
    // assertion does not depend on how fast this runner answers a second call: the
    // transient status, and the instant the clock owes the transition at.
    {
        let store = emulator
            .engine
            .state::<ComAmazonawsSagemakerSagemakerState>();
        let store = store.lock();
        let stored = store
            .hub_content_versions(HUB, "Model", "settling")
            .first()
            .map(|content| (*content).clone())
            .expect("the imported version is stored");
        assert_eq!(
            stored.status, "Importing",
            "case straight-after-the-import: the version must carry the transient status, \
             got {stored:?}"
        );
        assert!(
            stored.available_at > stored.creation_time,
            "case straight-after-the-import: the transition must fall due after the call, \
             got {stored:?}"
        );
        assert_eq!(
            stored.available_at,
            stored.creation_time + state::HUB_CONTENT_AVAILABLE_AFTER,
            "case straight-after-the-import: the span the clock owes, got {stored:?}"
        );
    }

    let settled = poll_until_available(&emulator, "settled", "Model", "settling", None).await;
    let again = emulator
        .ok(
            "DescribeHubContent",
            &describe_request(HUB, "Model", "settling", Some("1.0.0")),
        )
        .await;
    assert_eq!(
        again, settled,
        "case stable-after-settling: a read must not keep changing the version"
    );
    assert_eq!(
        str_field(&again, "HubContentArn"),
        arn,
        "case stable-after-settling: the ARN the import answered, got {again:?}"
    );
    // The listing reports the settled status too, so the two readers agree.
    let row_listed = listed(&emulator, "settled", "Model", "settling").await;
    assert_eq!(
        str_field(&row_listed, "HubContentStatus"),
        "Available",
        "case settled: the listing must report the status the describe reports, \
         got {row_listed:?}"
    );
}

/// RULE: an off-enum `HubContentType` or `SupportStatus` is refused with HTTP 400
/// `ValidationException` naming the value that failed, rather than stored.
#[tokio::test]
async fn an_off_enum_member_is_refused() {
    let emulator = emulator_with_hub().await;

    // Rows: each enum member the request carries, with a value outside its modelled set —
    // including one that differs from a member only in case.
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "unknown-type",
            import_request(HUB, "typed", "Container", "{}", json!({})),
            "Container",
        ),
        (
            "type-differing-in-case",
            import_request(HUB, "typed", "model", "{}", json!({})),
            "model",
        ),
        (
            "unknown-support-status",
            import_request(
                HUB,
                "typed",
                "Model",
                "{}",
                json!({ "SupportStatus": "Unsupported" }),
            ),
            "Unsupported",
        ),
    ];

    for (case, body, rejected) in cases {
        let (status, refused) = emulator.call("ImportHubContent", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case}: error code, got {refused:?}"
        );
        assert!(
            message(&refused).contains(rejected),
            "case {case}: the refusal must name the value that failed, got {refused:?}"
        );
    }

    // Nothing was stored under any of the refused calls.
    let (status, refused) = emulator
        .call(
            "DescribeHubContent",
            &describe_request(HUB, "Model", "typed", None),
        )
        .await;
    assert_eq!(
        status, 400,
        "a refused import must record nothing, got {status} {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceNotFound",
        "a refused import must record nothing, got {refused:?}"
    );
}

/// RULE: an import is accepted only for a (`HubContentType`, `DocumentSchemaVersion`) pair
/// this service has a document validator registered for — the schema versions registered for
/// THAT content type, which differ per type; any other pair is refused with HTTP 400
/// `ValidationException` naming the content type and the schema version the request sent, and
/// records nothing.
#[tokio::test]
async fn a_schema_version_with_no_document_validator_is_refused() {
    let emulator = emulator_with_hub().await;

    // Rows differ along the content type and the schema version the request names: every
    // version registered for a content type (`state::HUB_CONTENT_DOCUMENT_VALIDATORS`, one
    // row per member of the modelled `HubContentType` enum) is accepted, and a version
    // below, just above, far above, and the second major revision are refused for every
    // content type whose own row does not register them.
    let unregistered = ["0.0.1", "1.0.1", "1.1.0", "2.0.0", "9999.9999.9999"];
    let mut index = 0;
    for (content_type, registered) in state::HUB_CONTENT_DOCUMENT_VALIDATORS {
        for schema_version in *registered {
            index += 1;
            let name = format!("validated-{index}");
            let accepted = emulator
                .ok(
                    "ImportHubContent",
                    &import_request(
                        HUB,
                        &name,
                        content_type,
                        "{}",
                        json!({ "DocumentSchemaVersion": schema_version }),
                    ),
                )
                .await;
            assert_eq!(
                str_field(&accepted, "HubContentArn"),
                content_arn(content_type, &name, "1.0.0"),
                "case {content_type}/{schema_version}: a registered pair must be imported, \
                 got {accepted:?}"
            );
        }

        for (unregistered_index, version) in unregistered
            .iter()
            .filter(|version| !registered.contains(version))
            .enumerate()
        {
            // `HubContentName`'s pattern admits no `.`, so the row's name is built from the
            // row's position rather than from the version it names.
            let refused_name = format!("unvalidated-{index}-{unregistered_index}");
            let (status, refused) = emulator
                .call(
                    "ImportHubContent",
                    &import_request(
                        HUB,
                        &refused_name,
                        content_type,
                        "{}",
                        json!({ "DocumentSchemaVersion": version }),
                    ),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {content_type}/{version}: expected HTTP 400, got {status} {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ValidationException",
                "case {content_type}/{version}: error code, got {refused:?}"
            );
            assert_eq!(
                message(&refused),
                format!(
                    "Document validator does not exist for content type {content_type} \
                     with version {version}."
                ),
                "case {content_type}/{version}: refusal message, got {refused:?}"
            );

            // The refused import recorded nothing: the content it named is not there.
            let (status, described) = emulator
                .call(
                    "DescribeHubContent",
                    &describe_request(HUB, content_type, &refused_name, None),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {content_type}/{version}: a refused import must record nothing, \
                 got {status} {described}"
            );
        }
    }
}

/// RULE: `DeleteHubContent` releases exactly the version its four members name, leaving the
/// content's other versions in place; a version the hub does not hold and a hub that does
/// not exist are refused with `ResourceNotFound` and release nothing.
#[tokio::test]
async fn deleting_a_version_releases_only_that_version() {
    // Rows differ along WHICH of the versions the hub holds is released: the first, a
    // middle one and the latest — including versions whose dotted components order
    // differently from their text.
    let held = ["1.0.0", "1.9.0", "1.10.0"];
    for released in held {
        let emulator = emulator_with_hub().await;
        let name = "versioned";
        for version in held {
            emulator
                .ok(
                    "ImportHubContent",
                    &import_request(
                        HUB,
                        name,
                        "Model",
                        "{}",
                        json!({ "HubContentVersion": version }),
                    ),
                )
                .await;
        }

        let body = json!({
            "HubName": HUB,
            "HubContentType": "Model",
            "HubContentName": name,
            "HubContentVersion": released,
        });
        let (status, answered) = emulator.call("DeleteHubContent", &body).await;
        assert_eq!(
            status, 200,
            "case {released}: expected HTTP 200, got {status} {answered}"
        );

        for version in held {
            let (status, described) = emulator
                .call(
                    "DescribeHubContent",
                    &describe_request(HUB, "Model", name, Some(version)),
                )
                .await;
            let expected = if version == released { 400 } else { 200 };
            assert_eq!(
                status, expected,
                "case {released}: version {version} must answer {expected}, \
                 got {status} {described}"
            );
            if version == released {
                assert_eq!(
                    error_code(&described),
                    "ResourceNotFound",
                    "case {released}: the released version's error code, got {described:?}"
                );
                assert_eq!(
                    message(&described),
                    format!("Hub content with name {name} does not exist."),
                    "case {released}: the released version's message, got {described:?}"
                );
            }
        }

        // Releasing it again is refused: the record is gone.
        let (again, refused) = emulator.call("DeleteHubContent", &body).await;
        assert_eq!(
            again, 400,
            "case {released}: a second delete must be refused, got {again} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFound",
            "case {released}: error code, got {refused:?}"
        );

        // A hub that was never created is refused too, and releases nothing.
        let (missing, refused) = emulator
            .call(
                "DeleteHubContent",
                &json!({
                    "HubName": "no-such-hub",
                    "HubContentType": "Model",
                    "HubContentName": name,
                    "HubContentVersion": held[0],
                }),
            )
            .await;
        assert_eq!(
            missing, 400,
            "case {released}: a hub that does not exist must be refused, \
             got {missing} {refused}"
        );
        assert_eq!(
            message(&refused),
            "Hub with name no-such-hub does not exist.",
            "case {released}: the hub refusal message, got {refused:?}"
        );
    }
}
