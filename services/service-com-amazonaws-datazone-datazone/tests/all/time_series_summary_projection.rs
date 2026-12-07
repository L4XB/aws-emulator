// SPDX-License-Identifier: CC0-1.0

//! How a time series data point's stored `content` is RENDERED by each operation that
//! reports the point.
//!
//! The rule under test: the summary of a data point is its stored content projected onto
//! the members the form type the point names marks as summarised — the members that type's
//! `model.smithy` annotates `@amazon.datazone#timeSeriesSummary` — and that projection is
//! what `PostTimeSeriesDataPoints` answers as each form's `content`, what
//! `ListTimeSeriesDataPoints` reports as each item's `contentSummary` and what an asset
//! read reports for the latest point of every form; the COMPLETE document is served only by
//! `GetTimeSeriesDataPoint`.
//!
//! The rows differ along what the rule generalises over: which form type the point names
//! (one the service defines and three a caller registers), how its model writes the
//! annotation (on a line of its own, beside another trait, inline ahead of the member, or
//! not at all), how many of its members are summarised (two, one, none), which of those the
//! posted document actually carries (all, some, none), and whether the content is a
//! document of members at all.
//!
//! A second case pins the projection to the form type REVISION the point was imported at:
//! a later revision that marks another member leaves the points imported before it
//! summarised the way their own revision marks.

use crate::harness::Emulator;
use serde_json::{json, Value};

/// The data quality form type the SERVICE defines: a time series form whose model marks
/// `passingPercentage` and `evaluationsCount` as summarised and leaves `evaluations`
/// unmarked (the model a `GetFormType` of it reports).
const DATA_QUALITY_TYPE: &str = "amazon.datazone.DataQualityResultFormType";

/// A form type the CALLER registers whose model marks two of its three members, one of them
/// beside another trait.
const OWN_SUMMARY_TYPE: &str = "ShipmentQualityForm";

/// A caller's form type that marks ONE member, written inline ahead of it.
const OWN_INLINE_TYPE: &str = "InlineSummaryFormType";

/// A caller's form type that marks NONE of its members, so a form of it summarises to the
/// empty document.
const OWN_PLAIN_TYPE: &str = "PlainMetricsForm";

/// The form type the revision case registers, re-created with a second revision that marks
/// another member.
const REVISED_TYPE: &str = "RevisedMetricsForm";

/// The instant the first point of every form carries.
const BASE_INSTANT: i64 = 1_767_225_600;

/// The models the caller's form types are registered with.
fn own_form_types() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            OWN_SUMMARY_TYPE,
            "structure ShipmentQualityForm {\n    @amazon.datazone#timeSeriesSummary\n    rowCount: Integer\n\n    @amazon.datazone#searchable\n    @amazon.datazone#timeSeriesSummary\n    freshnessHours: Double\n\n    details: String\n}",
        ),
        (
            OWN_INLINE_TYPE,
            "structure InlineSummaryFormType {\n    @amazon.datazone#timeSeriesSummary score: Double\n\n    note: String\n}",
        ),
        (
            OWN_PLAIN_TYPE,
            "structure PlainMetricsForm {\n    score: Double\n\n    note: String\n}",
        ),
    ]
}

/// A settled domain with a project, an asset and the caller's own form types registered.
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

async fn fixture(dz: &Emulator, name: &str, form_types: Vec<(&str, &str)>) -> Fixture {
    let domain = dz.available_domain(name).await;
    let project = dz.project(&domain, "summary projection owner").await;
    for (type_name, model) in form_types {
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
                "name": "summarised readings",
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

/// The single form a post answered with.
fn only_form(body: &Value) -> Value {
    body.get("forms")
        .and_then(Value::as_array)
        .and_then(|forms| forms.first())
        .cloned()
        .unwrap_or(Value::Null)
}

/// One posted point: the form type it names, the document it carries and the summary that
/// type's model is due to project it onto.
struct ProjectionCase {
    label: &'static str,
    form_name: &'static str,
    type_identifier: &'static str,
    /// The content as posted — the COMPLETE document, which only a read of the point serves.
    content: String,
    /// The content the post and every summary of the point must answer with.
    expected_summary: String,
}

fn projection_cases() -> Vec<ProjectionCase> {
    vec![
        ProjectionCase {
            label: "a service-defined type, document carrying every member",
            form_name: "quality_full",
            type_identifier: DATA_QUALITY_TYPE,
            content: json!({
                "evaluations": [{
                    "types": ["Completeness"],
                    "applicableFields": ["order_id"],
                    "status": "PASS",
                }],
                "passingPercentage": 98.5,
                "evaluationsCount": 3,
            })
            .to_string(),
            expected_summary: json!({ "passingPercentage": 98.5, "evaluationsCount": 3 })
                .to_string(),
        },
        ProjectionCase {
            label: "a service-defined type, document carrying one summarised member",
            form_name: "quality_partial",
            type_identifier: DATA_QUALITY_TYPE,
            content: json!({ "evaluationsCount": 1 }).to_string(),
            expected_summary: json!({ "evaluationsCount": 1 }).to_string(),
        },
        ProjectionCase {
            label: "a service-defined type, document carrying no summarised member",
            form_name: "quality_unsummarised",
            type_identifier: DATA_QUALITY_TYPE,
            content: json!({ "evaluations": [] }).to_string(),
            expected_summary: json!({}).to_string(),
        },
        ProjectionCase {
            label: "a service-defined type, an empty document",
            form_name: "quality_empty",
            type_identifier: DATA_QUALITY_TYPE,
            content: json!({}).to_string(),
            expected_summary: json!({}).to_string(),
        },
        ProjectionCase {
            label: "a caller's type marking two of its three members",
            form_name: "shipment_quality",
            type_identifier: OWN_SUMMARY_TYPE,
            content: json!({
                "rowCount": 1024,
                "details": "nightly load",
                "freshnessHours": 1.5,
            })
            .to_string(),
            expected_summary: json!({ "rowCount": 1024, "freshnessHours": 1.5 }).to_string(),
        },
        ProjectionCase {
            label: "a caller's type marking one member inline",
            form_name: "inline_summary",
            type_identifier: OWN_INLINE_TYPE,
            content: json!({ "score": 0.25, "note": "within tolerance" }).to_string(),
            expected_summary: json!({ "score": 0.25 }).to_string(),
        },
        ProjectionCase {
            label: "a caller's type marking none of its members",
            form_name: "plain_metrics",
            type_identifier: OWN_PLAIN_TYPE,
            content: json!({ "score": 0.75, "note": "no summary declared" }).to_string(),
            expected_summary: json!({}).to_string(),
        },
        ProjectionCase {
            label: "content that is not a document of members, so nothing to project onto",
            form_name: "free_text",
            type_identifier: DATA_QUALITY_TYPE,
            content: "a free-text note".to_string(),
            expected_summary: "a free-text note".to_string(),
        },
    ]
}

#[tokio::test]
async fn a_post_and_a_listing_serve_the_summary_while_a_read_serves_the_whole_document() {
    let dz = Emulator::new();
    let fx = fixture(&dz, "time-series-summary-domain", own_form_types()).await;
    let points = fx.points();

    for case in projection_cases() {
        let posted = dz
            .call(
                "POST",
                &points,
                Some(json!({
                    "forms": [{
                        "formName": case.form_name,
                        "typeIdentifier": case.type_identifier,
                        "timestamp": BASE_INSTANT,
                        "content": case.content,
                    }],
                })),
            )
            .await;
        assert_eq!(
            posted.status, 201,
            "case {:?}: posting: expected 201, got {} {:?}",
            case.label, posted.status, posted.body
        );
        let answered = only_form(&posted.body);
        assert_eq!(
            member(&answered, "content"),
            case.expected_summary,
            "case {:?}: the post must answer the point's summary, got {answered:?}",
            case.label
        );
        let id = member(&answered, "id");

        // The COMPLETE document is what a read of the data point serves: the summary above
        // is a projection of what was stored, not what was stored.
        let got = dz
            .call(
                "GET",
                &format!("{points}/{id}?formName={}", case.form_name),
                None,
            )
            .await;
        assert_eq!(
            got.status, 200,
            "case {:?}: reading point {id}: expected 200, got {} {:?}",
            case.label, got.status, got.body
        );
        let read_form = got.body.get("form").cloned().unwrap_or(Value::Null);
        assert_eq!(
            member(&read_form, "content"),
            case.content,
            "case {:?}: the read must serve the whole posted document, got {read_form:?}",
            case.label
        );

        // The listing of the form summarises the same point the same way.
        let listed = dz
            .call("GET", &format!("{points}?formName={}", case.form_name), None)
            .await;
        assert_eq!(
            listed.status, 200,
            "case {:?}: listing: expected 200, got {} {:?}",
            case.label, listed.status, listed.body
        );
        let item = listed
            .body
            .get("items")
            .and_then(Value::as_array)
            .and_then(|items| items.first())
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            (member(&item, "id"), member(&item, "contentSummary")),
            (id.clone(), case.expected_summary.clone()),
            "case {:?}: the listing must summarise the point the same way, got {item:?}",
            case.label
        );
    }

    // And the asset's own read, which reports the LATEST point of every form, summarises
    // each of them the same way too.
    let asset = dz
        .call(
            "GET",
            &format!("/v2/domains/{}/assets/{}", fx.domain, fx.asset),
            None,
        )
        .await;
    assert_eq!(
        asset.status, 200,
        "reading the asset: expected 200, got {} {:?}",
        asset.status, asset.body
    );
    let latest = asset
        .body
        .get("latestTimeSeriesDataPointFormsOutput")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for case in projection_cases() {
        let form = latest
            .iter()
            .find(|form| member(form, "formName") == case.form_name)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the asset read must report form {}, got {latest:?}",
                    case.label, case.form_name
                )
            });
        assert_eq!(
            member(form, "contentSummary"),
            case.expected_summary,
            "case {:?}: the asset read must summarise the latest point the same way, got {form:?}",
            case.label
        );
    }
}

#[tokio::test]
async fn the_projection_follows_the_form_type_revision_the_point_was_imported_at() {
    let dz = Emulator::new();
    let first_model = "structure RevisedMetricsForm {\n    @amazon.datazone#timeSeriesSummary\n    rowCount: Integer\n\n    freshnessHours: Double\n}";
    let fx = fixture(
        &dz,
        "time-series-summary-revision-domain",
        vec![(REVISED_TYPE, first_model)],
    )
    .await;
    let points = fx.points();
    let project = dz
        .call(
            "GET",
            &format!("/v2/domains/{}/assets/{}", fx.domain, fx.asset),
            None,
        )
        .await
        .s("owningProjectId");
    let content = json!({ "rowCount": 10, "freshnessHours": 2.5 }).to_string();
    let form_name = "revised_metrics";

    // One point at the first revision, which marks `rowCount`.
    let first = dz
        .call(
            "POST",
            &points,
            Some(json!({
                "forms": [{
                    "formName": form_name,
                    "typeIdentifier": REVISED_TYPE,
                    "timestamp": BASE_INSTANT,
                    "content": content,
                }],
            })),
        )
        .await;
    assert_eq!(
        first.status, 201,
        "posting at the first revision: expected 201, got {} {:?}",
        first.status, first.body
    );
    let first_form = only_form(&first.body);
    assert_eq!(
        (
            member(&first_form, "typeRevision"),
            member(&first_form, "content")
        ),
        ("1".to_string(), json!({ "rowCount": 10 }).to_string()),
        "the first revision marks rowCount, got {first_form:?}"
    );

    // A SECOND revision of the same form type marks the other member instead.
    let revised = dz
        .call(
            "POST",
            &format!("/v2/domains/{}/form-types", fx.domain),
            Some(json!({
                "name": REVISED_TYPE,
                "model": { "smithy": "structure RevisedMetricsForm {\n    rowCount: Integer\n\n    @amazon.datazone#timeSeriesSummary\n    freshnessHours: Double\n}" },
                "owningProjectIdentifier": project,
            })),
        )
        .await;
    assert_eq!(
        (revised.status, revised.s("revision")),
        (201, "2".to_string()),
        "re-creating the form type must append a second revision, got {} {:?}",
        revised.status,
        revised.body
    );

    // A point imported now takes the stored revision, so it is summarised the way THAT
    // revision marks its members.
    let second = dz
        .call(
            "POST",
            &points,
            Some(json!({
                "forms": [{
                    "formName": form_name,
                    "typeIdentifier": REVISED_TYPE,
                    "timestamp": BASE_INSTANT + 60,
                    "content": content,
                }],
            })),
        )
        .await;
    assert_eq!(
        second.status, 201,
        "posting at the second revision: expected 201, got {} {:?}",
        second.status, second.body
    );
    let second_form = only_form(&second.body);
    assert_eq!(
        (
            member(&second_form, "typeRevision"),
            member(&second_form, "content")
        ),
        (
            "2".to_string(),
            json!({ "freshnessHours": 2.5 }).to_string()
        ),
        "the second revision marks freshnessHours, got {second_form:?}"
    );

    // A point PINNED to the first revision is summarised the way that revision marks, and
    // so is the point imported before the second revision existed: the listing summarises
    // each point by its own revision.
    let pinned = dz
        .call(
            "POST",
            &points,
            Some(json!({
                "forms": [{
                    "formName": form_name,
                    "typeIdentifier": REVISED_TYPE,
                    "typeRevision": "1",
                    "timestamp": BASE_INSTANT + 120,
                    "content": content,
                }],
            })),
        )
        .await;
    assert_eq!(
        pinned.status, 201,
        "posting pinned to the first revision: expected 201, got {} {:?}",
        pinned.status, pinned.body
    );
    assert_eq!(
        member(&only_form(&pinned.body), "content"),
        json!({ "rowCount": 10 }).to_string(),
        "a point pinned to the first revision must be summarised by it, got {:?}",
        pinned.body
    );

    let listed = dz
        .call("GET", &format!("{points}?formName={form_name}"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the form: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    let summaries: Vec<(String, String)> = listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| (member(item, "typeRevision"), member(item, "contentSummary")))
        .collect();
    assert_eq!(
        summaries,
        vec![
            ("1".to_string(), json!({ "rowCount": 10 }).to_string()),
            (
                "2".to_string(),
                json!({ "freshnessHours": 2.5 }).to_string()
            ),
            ("1".to_string(), json!({ "rowCount": 10 }).to_string()),
        ],
        "each point must be summarised by the revision it was imported at, got {:?}",
        listed.body
    );
}
