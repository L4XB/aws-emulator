// SPDX-License-Identifier: CC0-1.0

//! What `PostTimeSeriesDataPoints` answers as each form's `content`, on a fresh import and
//! on the idempotent replay of one.
//!
//! The rule under test: `TimeSeriesDataPointFormOutput.content` is "the content of the time
//! series data points form" (smithy_query query="doc"
//! shape="TimeSeriesDataPointFormOutput" member="content") — the stored document itself,
//! unprojected, wherever the model declares `content`. A post reports what it stored, a
//! replay of the same `clientToken` (`@idempotencyToken`) reports the forms the first post
//! stored, and a read of the point reports the same document again. Only the model's own
//! `contentSummary` member carries the projection onto the members the form type marks as
//! summarised.
//!
//! The rows differ along what the rule generalises over: which form type the point names
//! (one the service defines, a caller's that marks one member, a caller's that marks none),
//! how much of the document the type marks as summarised (so the summary is the whole
//! document, part of it, or empty), and whether the content is a document of members at all
//! — crossed with how many forms the one post carries.

use crate::harness::Emulator;
use serde_json::{json, Value};

/// A time series form type the SERVICE defines: its model marks `passingPercentage` and
/// `evaluationsCount` as summarised and leaves `evaluations` unmarked.
const SERVICE_TYPE: &str = "amazon.datazone.DataQualityResultFormType";

/// A form type the caller registers that marks ONE of its two members, so a point of it has
/// a summary that is neither the whole document nor empty.
const PARTLY_SUMMARISED_TYPE: &str = "SensorReadingForm";

/// A form type the caller registers that marks NONE of its members, so every point of it
/// summarises to the empty document while its `content` is the document that was posted.
const UNSUMMARISED_TYPE: &str = "OperatorNoteForm";

/// The instant the points of this suite carry.
const BASE_INSTANT: i64 = 1_767_225_600;

/// The models the caller's form types are registered with.
fn own_form_types() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            PARTLY_SUMMARISED_TYPE,
            "structure SensorReadingForm {\n    @amazon.datazone#timeSeriesSummary\n    reading: Double\n\n    note: String\n}",
        ),
        (
            UNSUMMARISED_TYPE,
            "structure OperatorNoteForm {\n    note: String\n\n    shift: String\n}",
        ),
    ]
}

/// A settled domain with a project, an asset and the caller's form types registered.
struct Fixture {
    domain: String,
    asset: String,
}

impl Fixture {
    fn points(&self) -> String {
        format!(
            "/v2/domains/{}/entities/ASSET/{}/time-series-data-points",
            self.domain, self.asset
        )
    }
}

async fn fixture(dz: &Emulator, name: &str) -> Fixture {
    let domain = dz.available_domain(name).await;
    let project = dz.project(&domain, "posted content owner").await;
    for (type_name, model) in own_form_types() {
        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/form-types"),
                Some(json!({
                    "name": type_name,
                    "model": { "smithy": model },
                    "owningProjectIdentifier": project,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "the fixture's form type {type_name:?}: expected 201, got {} {:?}",
            created.status, created.body
        );
    }
    let asset = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/assets"),
            Some(json!({
                "name": "instrumented table",
                "typeIdentifier": "amazon.datazone.RelationalTable",
                "owningProjectIdentifier": project,
            })),
        )
        .await;
    assert_eq!(
        asset.status, 201,
        "the fixture's asset: expected 201, got {} {:?}",
        asset.status, asset.body
    );
    Fixture {
        domain,
        asset: asset.s("id"),
    }
}

/// A member of one reported form as an owned string, or `"<absent>"` so an assertion says
/// which member was missing.
fn member(form: &Value, name: &str) -> String {
    form.get(name)
        .and_then(Value::as_str)
        .unwrap_or("<absent>")
        .to_string()
}

/// The `forms` a post answered with.
fn forms_of(body: &Value) -> Vec<Value> {
    body.get("forms")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// One form of one posted point: what the request carried, and the summary its form type is
/// due to project the content onto.
struct PostedForm {
    form_name: &'static str,
    type_identifier: &'static str,
    /// The content as posted — the document every `content` member must serve.
    content: Option<String>,
    /// The document every `contentSummary` member must serve instead.
    expected_summary: String,
}

/// One row: the forms of one post, and the case it stands for.
struct Row {
    case: &'static str,
    forms: Vec<PostedForm>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a type marking none of its members, so the summary drops every member",
            forms: vec![PostedForm {
                form_name: "notes",
                type_identifier: UNSUMMARISED_TYPE,
                content: Some(json!({ "note": "calibrated" }).to_string()),
                expected_summary: json!({}).to_string(),
            }],
        },
        Row {
            case: "a type marking one of its members, so the summary is part of the document",
            forms: vec![PostedForm {
                form_name: "readings",
                type_identifier: PARTLY_SUMMARISED_TYPE,
                content: Some(json!({ "reading": 21.5, "note": "within tolerance" }).to_string()),
                expected_summary: json!({ "reading": 21.5 }).to_string(),
            }],
        },
        Row {
            case: "a service-defined type whose marked members are the whole document",
            forms: vec![PostedForm {
                form_name: "quality",
                type_identifier: SERVICE_TYPE,
                content: Some(
                    json!({ "passingPercentage": 98.5, "evaluationsCount": 3 }).to_string(),
                ),
                expected_summary: json!({ "passingPercentage": 98.5, "evaluationsCount": 3 })
                    .to_string(),
            }],
        },
        Row {
            case: "content that is not a document of members, so there is nothing to project",
            forms: vec![PostedForm {
                form_name: "free_text",
                type_identifier: UNSUMMARISED_TYPE,
                content: Some("an operator's free-text note".to_string()),
                expected_summary: "an operator's free-text note".to_string(),
            }],
        },
        Row {
            case: "a form carrying no content at all",
            forms: vec![PostedForm {
                form_name: "empty",
                type_identifier: UNSUMMARISED_TYPE,
                content: None,
                expected_summary: "<absent>".to_string(),
            }],
        },
        Row {
            case: "one post carrying three forms of three different types",
            forms: vec![
                PostedForm {
                    form_name: "batch_notes",
                    type_identifier: UNSUMMARISED_TYPE,
                    content: Some(json!({ "note": "restarted", "shift": "night" }).to_string()),
                    expected_summary: json!({}).to_string(),
                },
                PostedForm {
                    form_name: "batch_readings",
                    type_identifier: PARTLY_SUMMARISED_TYPE,
                    content: Some(json!({ "reading": 3.25, "note": "drifting" }).to_string()),
                    expected_summary: json!({ "reading": 3.25 }).to_string(),
                },
                PostedForm {
                    form_name: "batch_quality",
                    type_identifier: SERVICE_TYPE,
                    content: Some(json!({ "evaluationsCount": 7 }).to_string()),
                    expected_summary: json!({ "evaluationsCount": 7 }).to_string(),
                },
            ],
        },
    ]
}

/// One row's post body: the forms it carries, under `token`.
fn post_body(row: &Row, token: &str) -> Value {
    let forms: Vec<Value> = row
        .forms
        .iter()
        .enumerate()
        .map(|(index, form)| {
            let mut asked = json!({
                "formName": form.form_name,
                "typeIdentifier": form.type_identifier,
                "timestamp": BASE_INSTANT + index as i64 * 60,
            });
            if let Some(content) = &form.content {
                asked["content"] = json!(content);
            }
            asked
        })
        .collect();
    json!({ "forms": forms, "clientToken": token })
}

/// What the content of one posted form must read back as, in the terms an assertion compares.
fn expected_content(form: &PostedForm) -> String {
    form.content.clone().unwrap_or_else(|| "<absent>".to_string())
}

#[tokio::test]
async fn a_post_and_its_idempotent_replay_both_serve_the_document_that_was_posted() {
    let dz = Emulator::new();
    let fx = fixture(&dz, "time-series-posted-content").await;
    let points = fx.points();

    for (index, row) in rows().iter().enumerate() {
        let token = format!("posted-content-token-{index:04}");
        let body = post_body(row, &token);

        let posted = dz.call("POST", &points, Some(body.clone())).await;
        assert_eq!(
            posted.status, 201,
            "case {:?}: posting: expected 201, got {} {:?}",
            row.case, posted.status, posted.body
        );
        let answered = forms_of(&posted.body);
        assert_eq!(
            answered.len(),
            row.forms.len(),
            "case {:?}: expected one reported form per form posted, got {:?}",
            row.case,
            posted.body
        );

        // RULE: the post answers the document it stored, form by form, in the order the
        // request listed them.
        for (asked, got) in row.forms.iter().zip(answered.iter()) {
            assert_eq!(
                member(got, "content"),
                expected_content(asked),
                "case {:?}: form {}: the post must answer the document it stored, got {got:?}",
                row.case,
                asked.form_name
            );
        }

        // The SAME request again: a replay of the token answers the forms the first post
        // stored, with the same ids and the same documents — never a projection of them.
        let replayed = dz.call("POST", &points, Some(body)).await;
        assert_eq!(
            replayed.status, 201,
            "case {:?}: replaying the token: expected 201, got {} {:?}",
            row.case, replayed.status, replayed.body
        );
        assert_eq!(
            forms_of(&replayed.body),
            answered,
            "case {:?}: a replay must answer the forms the first post stored, got {:?}",
            row.case,
            replayed.body
        );

        for (asked, got) in row.forms.iter().zip(answered.iter()) {
            let id = member(got, "id");

            // A read of the point serves that same document: `content` is one rendering.
            let read = dz
                .call(
                    "GET",
                    &format!("{points}/{id}?formName={}", asked.form_name),
                    None,
                )
                .await;
            assert_eq!(
                read.status, 200,
                "case {:?}: reading point {id}: expected 200, got {} {:?}",
                row.case, read.status, read.body
            );
            let read_form = read.body.get("form").cloned().unwrap_or(Value::Null);
            assert_eq!(
                member(&read_form, "content"),
                expected_content(asked),
                "case {:?}: form {}: the read must serve the posted document, got {read_form:?}",
                row.case,
                asked.form_name
            );

            // And the PROJECTION is still what the model's own `contentSummary` carries: the
            // fix to `content` does not make a summary unprojected.
            let listed = dz
                .call(
                    "GET",
                    &format!("{points}?formName={}", asked.form_name),
                    None,
                )
                .await;
            assert_eq!(
                listed.status, 200,
                "case {:?}: listing form {}: expected 200, got {} {:?}",
                row.case, asked.form_name, listed.status, listed.body
            );
            let item = listed
                .body
                .get("items")
                .and_then(Value::as_array)
                .and_then(|items| items.iter().find(|item| member(item, "id") == id))
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                member(&item, "contentSummary"),
                asked.expected_summary,
                "case {:?}: form {}: the listing must summarise the point, got {item:?}",
                row.case,
                asked.form_name
            );
        }
    }
}
