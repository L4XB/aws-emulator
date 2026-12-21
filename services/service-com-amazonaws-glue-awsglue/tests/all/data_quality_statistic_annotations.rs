// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Glue data quality statistic ANNOTATION surface:
//! `BatchPutDataQualityStatisticAnnotation` and `ListDataQualityStatisticAnnotations`.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler. The profiles are staged the
//! way the rest of this surface stages them ([`crate::data_quality_profiles`]), because the
//! datapoints a batch annotates are the measurements a finished evaluation run took over the
//! objects behind its table.
//!
//! RULE under test: an inclusion annotation belongs to ONE datapoint — the statistic's
//! datapoint under one profile, which is the address every entry of a batch states in full —
//! so what a batch writes is reported by every later read of that datapoint and of no other,
//! the last write to a datapoint is the annotation it carries, and the annotated datapoint
//! leaves the set a model over that statistic's history is trained on. A batch naming a
//! datapoint no address could resolve to, leaving out one of the two ids, naming no value to
//! apply, or spanning two statistics, is a malformed request that annotates nothing; an entry
//! addressing a datapoint this account does not hold is reported per entry.
//!
//! The rows of each table differ along what the rule generalises over: the annotation value
//! written, which of a profile's datapoints is annotated, how many profiles one batch spans,
//! and which part of an entry is missing or unresolvable.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::batch_put_data_quality_statistic_annotation::MAX_BATCH_INCLUSION_ANNOTATIONS;
use service_com_amazonaws_glue_awsglue::state::{
    messages, DATA_QUALITY_PROFILE_ID_PREFIX, DATA_QUALITY_STATISTIC_ID_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::data_quality_profiles::{
    emulator_with_s3, given_profile, make_owed_transitions_due, stage_rows, store_ruleset,
    store_table,
};
use crate::wire::{call, error_code, error_message, ok};

/// The rows every table of this suite holds unless a test replaces them.
const ROWS: &str = "1,ACTIVE\n2,ACTIVE\n3,INACTIVE\n";

/// The rules whose types MEASURE something, so a run of them records several datapoints: one
/// over the whole dataset and one over a column.
const MEASURING_RULES: [&str; 2] = ["RowCount > 0", "IsComplete \"id\""];

/// How close two doubles have to be to count as the same: a measured value and a prediction are
/// doubles, so they are compared with a tolerance rather than bit for bit.
const TOLERANCE: f64 = 1e-9;

/// The `StatisticId`s the profile `profile_id` holds datapoints of, as the statistics listing
/// reports them — the ids a client has to annotate by.
async fn statistics_of(router: &MultiServiceRouter, profile_id: &str) -> Vec<String> {
    let page = ok(
        router,
        "ListDataQualityStatistics",
        &json!({ "ProfileId": profile_id }),
    )
    .await;
    page.get("Statistics")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the listing must report a Statistics list, got {page}"))
        .iter()
        .map(|summary| {
            summary
                .get("StatisticId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("every summary names its statistic, got {summary}"))
                .to_string()
        })
        .collect()
}

/// The `Annotations` `ListDataQualityStatisticAnnotations` reports for `body`.
async fn annotations(router: &MultiServiceRouter, body: &Value) -> Vec<Value> {
    let answer = ok(router, "ListDataQualityStatisticAnnotations", body).await;
    answer
        .get("Annotations")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the listing must report an Annotations list, got {answer}"))
        .clone()
}

/// Write `entries` through the batch and answer the `FailedInclusionAnnotations` it reports.
async fn batch_put(router: &MultiServiceRouter, entries: &Value) -> Vec<Value> {
    let answer = ok(
        router,
        "BatchPutDataQualityStatisticAnnotation",
        &json!({ "InclusionAnnotations": entries }),
    )
    .await;
    answer
        .get("FailedInclusionAnnotations")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("the batch must report a FailedInclusionAnnotations list, got {answer}")
        })
        .clone()
}

/// One entry of a batch, naming the datapoint it annotates in full.
fn entry(profile_id: &str, statistic_id: &str, annotation: &str) -> Value {
    json!({
        "ProfileId": profile_id,
        "StatisticId": statistic_id,
        "InclusionAnnotation": annotation,
    })
}

/// The `InclusionAnnotation` value one reported statistic summary or annotation carries, if it
/// carries one.
fn annotation_value(reported: &Value) -> Option<String> {
    reported
        .pointer("/InclusionAnnotation/Value")
        .and_then(Value::as_str)
        .map(str::to_string)
}

// ---------------------------------------------------------------------------
// What a batch writes, and what reads it back
// ---------------------------------------------------------------------------

/// An annotated datapoint reads back on the profile it was written for and on no other, through
/// both reads of it, and a second annotation of the same datapoint replaces the first.
///
/// The rows are the values the annotation takes (`EXCLUDE`, then `INCLUDE`), which is what the
/// modelled `InclusionAnnotationValue` admits; two profiles hold datapoints of the SAME
/// statistic, so what the write names is the datapoint and not the statistic.
#[tokio::test]
async fn an_annotated_datapoint_reads_back_on_the_profile_it_was_written_for() {
    let (router, engine) = emulator_with_s3();
    store_ruleset(&router, "annotation-ruleset", &MEASURING_RULES).await;
    store_table(&router, "annotation", ROWS).await;
    let annotated = given_profile(&router, &engine, "annotation", &["annotation-ruleset"]).await;
    let untouched = given_profile(&router, &engine, "annotation", &["annotation-ruleset"]).await;
    make_owed_transitions_due(&engine);

    let statistics = statistics_of(&router, &annotated).await;
    assert!(
        statistics.len() > 1,
        "a run of the measuring rules records several datapoints, got {statistics:?}"
    );
    let (annotated_statistic, other_statistic) = (&statistics[0], &statistics[1]);

    for annotation in ["EXCLUDE", "INCLUDE"] {
        let failed = batch_put(
            &router,
            &json!([entry(&annotated, annotated_statistic, annotation)]),
        )
        .await;
        assert!(
            failed.is_empty(),
            "case {annotation}: a datapoint this account holds is annotated, got {failed:?}"
        );

        // The annotations listing reports the datapoint that was annotated, and only it.
        let listed = annotations(
            &router,
            &json!({ "StatisticId": annotated_statistic }),
        )
        .await;
        assert_eq!(
            listed.len(),
            1,
            "case {annotation}: one datapoint of this statistic is annotated, got {listed:?}"
        );
        assert_eq!(
            listed[0].get("ProfileId").and_then(Value::as_str),
            Some(annotated.as_str()),
            "case {annotation}: the annotation is the annotated profile's, got {:?}",
            listed[0]
        );
        assert_eq!(
            listed[0].get("StatisticId").and_then(Value::as_str),
            Some(annotated_statistic.as_str()),
            "case {annotation}: the annotation names its statistic, got {:?}",
            listed[0]
        );
        assert_eq!(
            annotation_value(&listed[0]).as_deref(),
            Some(annotation),
            "case {annotation}: the last write is the annotation carried, got {:?}",
            listed[0]
        );
        assert!(
            listed[0]
                .pointer("/InclusionAnnotation/LastModifiedOn")
                .is_some(),
            "case {annotation}: the annotation states when it was last written, got {:?}",
            listed[0]
        );
        assert!(
            listed[0].get("StatisticRecordedOn").is_some(),
            "case {annotation}: the annotation states when its statistic was recorded, got {:?}",
            listed[0]
        );

        // The other profile holds a datapoint of the same statistic and nothing annotated it.
        let others = annotations(&router, &json!({ "ProfileId": &untouched })).await;
        assert!(
            others.is_empty(),
            "case {annotation}: another profile's datapoints are not annotated, got {others:?}"
        );

        // The statistics listing reports the same annotation on the same datapoint, so one
        // write is not visible through one read and missing from the other.
        let summaries = ok(
            &router,
            "ListDataQualityStatistics",
            &json!({ "ProfileId": &annotated }),
        )
        .await;
        for summary in summaries
            .get("Statistics")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("the listing reports its statistics, got {summaries}"))
        {
            let statistic = summary.get("StatisticId").and_then(Value::as_str);
            let expected = if statistic == Some(annotated_statistic.as_str()) {
                Some(annotation.to_string())
            } else {
                None
            };
            assert_eq!(
                annotation_value(summary),
                expected,
                "case {annotation}: expected {expected:?} on {statistic:?}, got {summary}"
            );
        }
        assert!(
            annotations(&router, &json!({ "StatisticId": other_statistic }))
                .await
                .is_empty(),
            "case {annotation}: the profile's other datapoint is not annotated"
        );
    }
}

/// One batch annotates "a single statisticId across multiple profileIds": every entry's
/// datapoint carries the value its own entry stated, and the listing of that statistic reports
/// them all.
///
/// The rows differ along the value each profile's datapoint is annotated with, so a batch is
/// not one value applied to everything it names.
#[tokio::test]
async fn one_batch_annotates_one_statistic_across_several_profiles() {
    let (router, engine) = emulator_with_s3();
    store_ruleset(&router, "spread-ruleset", &MEASURING_RULES).await;
    store_table(&router, "spread", ROWS).await;
    let first = given_profile(&router, &engine, "spread", &["spread-ruleset"]).await;
    let second = given_profile(&router, &engine, "spread", &["spread-ruleset"]).await;
    let third = given_profile(&router, &engine, "spread", &["spread-ruleset"]).await;
    make_owed_transitions_due(&engine);
    let statistic = statistics_of(&router, &first).await[0].clone();

    let written = [
        (first.clone(), "EXCLUDE"),
        (second.clone(), "INCLUDE"),
        (third.clone(), "EXCLUDE"),
    ];
    let failed = batch_put(
        &router,
        &json!(written
            .iter()
            .map(|(profile, annotation)| entry(profile, &statistic, annotation))
            .collect::<Vec<Value>>()),
    )
    .await;
    assert!(
        failed.is_empty(),
        "every datapoint this batch names is one this account holds, got {failed:?}"
    );

    let listed = annotations(&router, &json!({ "StatisticId": &statistic })).await;
    assert_eq!(
        listed.len(),
        written.len(),
        "the listing reports every annotated datapoint of the statistic, got {listed:?}"
    );
    for (profile, annotation) in &written {
        let reported = listed
            .iter()
            .find(|reported| reported.get("ProfileId").and_then(Value::as_str) == Some(profile))
            .unwrap_or_else(|| {
                panic!("case {profile}: the listing reports its annotation, got {listed:?}")
            });
        assert_eq!(
            annotation_value(reported).as_deref(),
            Some(*annotation),
            "case {profile}: expected the value this entry stated, got {reported}"
        );
    }

    // Narrowing by a profile reports that profile's annotated datapoint alone.
    for (profile, annotation) in &written {
        let page = annotations(&router, &json!({ "ProfileId": profile })).await;
        assert_eq!(
            page.len(),
            1,
            "case {profile}: one datapoint of this profile is annotated, got {page:?}"
        );
        assert_eq!(
            annotation_value(&page[0]).as_deref(),
            Some(*annotation),
            "case {profile}: expected the value this entry stated, got {:?}",
            page[0]
        );
    }
}

/// Annotating a datapoint out of the training set moves what the model over that statistic's
/// history predicts: that is what the annotation is for, so the write has to reach the model
/// and not only the listings.
#[tokio::test]
async fn an_annotated_datapoint_leaves_the_model_training_set() {
    let (router, engine) = emulator_with_s3();
    store_ruleset(&router, "model-ruleset", &["RowCount > 0"]).await;
    store_table(&router, "model", "1,ACTIVE\n2,ACTIVE\n3,INACTIVE\n").await;
    let narrow = given_profile(&router, &engine, "model", &["model-ruleset"]).await;
    // The second run measures the SAME statistic over different data, so the statistic has two
    // datapoints with different values.
    stage_rows(&router, "model", "1,ACTIVE\n2,ACTIVE\n3,ACTIVE\n4,ACTIVE\n5,ACTIVE\n").await;
    let wide = given_profile(&router, &engine, "model", &["model-ruleset"]).await;
    make_owed_transitions_due(&engine);
    let statistic = statistics_of(&router, &narrow).await[0].clone();

    /// The value the model predicts for a statistic, read through the profile `profile_id`.
    async fn predicted(router: &MultiServiceRouter, profile_id: &str, statistic: &str) -> f64 {
        let read = ok(
            router,
            "GetDataQualityModelResult",
            &json!({ "ProfileId": profile_id, "StatisticId": statistic }),
        )
        .await;
        read.pointer("/Model/0/PredictedValue")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("the read reports a PredictedValue, got {read}"))
    }

    // Both datapoints are trained on, so the prediction is their mean.
    let mean = predicted(&router, &narrow, &statistic).await;
    assert!(
        (mean - 4.0).abs() < TOLERANCE,
        "expected the mean of the two datapoints (3 and 5), got {mean}"
    );

    let failed = batch_put(&router, &json!([entry(&wide, &statistic, "EXCLUDE")])).await;
    assert!(failed.is_empty(), "the datapoint is annotated, got {failed:?}");
    let trained = predicted(&router, &narrow, &statistic).await;
    assert!(
        (trained - 3.0).abs() < TOLERANCE,
        "expected the annotated datapoint out of the training set, so 3, got {trained}"
    );

    // Putting it back IN restores the training set: the annotation a datapoint carries is the
    // last one written to it.
    let failed = batch_put(&router, &json!([entry(&wide, &statistic, "INCLUDE")])).await;
    assert!(failed.is_empty(), "the datapoint is annotated, got {failed:?}");
    let restored = predicted(&router, &narrow, &statistic).await;
    assert!(
        (restored - 4.0).abs() < TOLERANCE,
        "expected both datapoints back in the training set, so 4, got {restored}"
    );
}

// ---------------------------------------------------------------------------
// Entries this service cannot apply
// ---------------------------------------------------------------------------

/// An entry addressing a datapoint this account does not hold leaves that entry unapplied and
/// is reported in `FailedInclusionAnnotations` beside its own two ids, while the entries beside
/// it are written.
///
/// The rows span the addresses that resolve to no datapoint: a well-formed `ProfileId` no run
/// minted, and a well-formed `StatisticId` the addressed profile holds no datapoint of — one
/// wording for both, because an entry addresses one datapoint and it is the datapoint that was
/// not found.
#[tokio::test]
async fn an_entry_naming_a_datapoint_this_account_does_not_hold_fails_alone() {
    let (router, engine) = emulator_with_s3();
    store_ruleset(&router, "failure-ruleset", &MEASURING_RULES).await;
    store_table(&router, "failure", ROWS).await;
    let held = given_profile(&router, &engine, "failure", &["failure-ruleset"]).await;
    make_owed_transitions_due(&engine);
    let statistic = statistics_of(&router, &held).await[0].clone();
    let unheld_profile = format!("{DATA_QUALITY_PROFILE_ID_PREFIX}0123456789abcdef");
    let unheld_statistic = format!("{DATA_QUALITY_STATISTIC_ID_PREFIX}0123456789abcdef");

    // A batch names ONE statistic, so the profile that resolves to nothing is sent beside the
    // entry that does resolve: the batch applies one and reports the other.
    let failed = batch_put(
        &router,
        &json!([
            entry(&held, &statistic, "INCLUDE"),
            entry(&unheld_profile, &statistic, "INCLUDE"),
        ]),
    )
    .await;
    assert_eq!(
        failed.len(),
        1,
        "only the entry naming no datapoint fails, got {failed:?}"
    );
    assert_eq!(
        failed[0].get("ProfileId").and_then(Value::as_str),
        Some(unheld_profile.as_str()),
        "the failure names the profile its entry sent, got {:?}",
        failed[0]
    );
    assert_eq!(
        failed[0].get("StatisticId").and_then(Value::as_str),
        Some(statistic.as_str()),
        "the failure names the statistic its entry sent, got {:?}",
        failed[0]
    );
    assert_eq!(
        failed[0].get("FailureReason").and_then(Value::as_str),
        Some(
            messages::data_quality_statistic_datapoint_not_found(&statistic, &unheld_profile)
                .as_str()
        ),
        "the failure states the datapoint it could not resolve, got {:?}",
        failed[0]
    );
    // The entry beside it was applied.
    let listed = annotations(&router, &json!({ "ProfileId": &held })).await;
    assert_eq!(
        listed.len(),
        1,
        "the entry this account holds a datapoint for is written, got {listed:?}"
    );

    // A statistic the profile holds no datapoint of fails on the statistic instead.
    let failed = batch_put(
        &router,
        &json!([entry(&held, &unheld_statistic, "INCLUDE")]),
    )
    .await;
    assert_eq!(
        failed.len(),
        1,
        "the entry names a statistic this profile does not hold, got {failed:?}"
    );
    assert_eq!(
        failed[0].get("FailureReason").and_then(Value::as_str),
        Some(
            messages::data_quality_statistic_datapoint_not_found(&unheld_statistic, &held).as_str()
        ),
        "the failure states the datapoint it could not resolve, got {:?}",
        failed[0]
    );
    assert_eq!(
        annotations(&router, &json!({ "ProfileId": &held }))
            .await
            .len(),
        1,
        "an entry that failed annotated nothing"
    );
}

/// A batch this service will not take annotates NOTHING: each row is refused with the modelled
/// `InvalidInputException` before anything is written, and the datapoint the batch also named
/// is still unannotated afterwards.
///
/// The rows span the ways a batch names no set of datapoints this service could annotate:
/// either id left out, no value to apply, an id outside the grammar the service mints one with,
/// a batch spanning two statistics, and a batch carrying more entries than one request may.
#[tokio::test]
async fn a_batch_this_service_will_not_take_annotates_nothing() {
    let (router, engine) = emulator_with_s3();
    store_ruleset(&router, "refusal-ruleset", &MEASURING_RULES).await;
    store_table(&router, "refusal", ROWS).await;
    let profile = given_profile(&router, &engine, "refusal", &["refusal-ruleset"]).await;
    make_owed_transitions_due(&engine);
    let statistics = statistics_of(&router, &profile).await;
    let (statistic, other) = (statistics[0].clone(), statistics[1].clone());
    // One entry past the bound a batch has to fit in, every one of them well formed: what the
    // row is about is the COUNT and nothing else.
    let over_the_bound: Vec<Value> = (0..=MAX_BATCH_INCLUSION_ANNOTATIONS)
        .map(|_| entry(&profile, &statistic, "INCLUDE"))
        .collect();

    let cases: [(&str, Value, String); 8] = [
        (
            "an entry without a ProfileId",
            json!([{ "StatisticId": &statistic, "InclusionAnnotation": "INCLUDE" }]),
            messages::INCLUSION_ANNOTATION_REQUIRES_BOTH_IDS.to_string(),
        ),
        (
            "an entry without a StatisticId",
            json!([{ "ProfileId": &profile, "InclusionAnnotation": "INCLUDE" }]),
            messages::INCLUSION_ANNOTATION_REQUIRES_BOTH_IDS.to_string(),
        ),
        (
            "an entry naming neither id",
            json!([{ "InclusionAnnotation": "INCLUDE" }]),
            messages::INCLUSION_ANNOTATION_REQUIRES_BOTH_IDS.to_string(),
        ),
        (
            "an entry naming no annotation to apply",
            json!([{ "ProfileId": &profile, "StatisticId": &statistic }]),
            messages::INCLUSION_ANNOTATION_REQUIRES_A_VALUE.to_string(),
        ),
        (
            "an entry whose ProfileId is outside the grammar",
            json!([entry("profile-1", &statistic, "INCLUDE")]),
            messages::invalid_data_quality_profile_id(),
        ),
        (
            "an entry whose StatisticId is outside the grammar",
            json!([entry(&profile, "statistic-1", "INCLUDE")]),
            messages::invalid_data_quality_statistic_id(),
        ),
        (
            "a batch spanning two statistics",
            json!([
                entry(&profile, &statistic, "INCLUDE"),
                entry(&profile, &other, "INCLUDE"),
            ]),
            messages::inclusion_annotations_span_several_statistics(2),
        ),
        (
            "a batch one entry past the bound",
            json!(over_the_bound),
            format!(
                "InclusionAnnotations may carry at most {MAX_BATCH_INCLUSION_ANNOTATIONS} entries"
            ),
        ),
    ];
    for (case, entries, expected) in cases {
        let (status, answer) = call(
            &router,
            "BatchPutDataQualityStatisticAnnotation",
            &json!({ "InclusionAnnotations": entries }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {answer}"
        );
        assert!(
            error_code(&answer).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {answer}"
        );
        assert_eq!(
            error_message(&answer),
            expected,
            "case {case:?}: expected the refusal naming what failed, got {answer}"
        );
        // Nothing the refused batch named was annotated, including the entry beside the one
        // that failed.
        let listed = annotations(&router, &json!({ "ProfileId": &profile })).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a refused batch annotates nothing, got {listed:?}"
        );
    }
}

/// A batch carrying no entry at all annotates nothing and reports no failure: the model states
/// no minimum length for the list, so a batch with nothing to apply is a batch that applied
/// everything it named.
#[tokio::test]
async fn a_batch_with_no_entries_annotates_nothing() {
    let (router, _engine) = emulator_with_s3();
    let failed = batch_put(&router, &json!([])).await;
    assert!(
        failed.is_empty(),
        "a batch with no entry has nothing to fail, got {failed:?}"
    );
    assert!(
        annotations(&router, &json!({}))
            .await
            .is_empty(),
        "an account nothing has annotated reports an empty listing"
    );
}

// ---------------------------------------------------------------------------
// Reading the annotations back
// ---------------------------------------------------------------------------

/// The annotations listing refuses an id outside the grammar the service mints one with, pages
/// over what it reports, and narrows by the instant the statistic was recorded.
///
/// The rows of the refusal table span the forms such a value takes; the paging rows span the
/// page sizes a walk takes.
#[tokio::test]
async fn the_annotations_listing_refuses_malformed_ids_and_pages_over_what_it_reports() {
    let (router, engine) = emulator_with_s3();
    store_ruleset(&router, "paging-ruleset", &MEASURING_RULES).await;
    store_table(&router, "paging", ROWS).await;
    let first = given_profile(&router, &engine, "paging", &["paging-ruleset"]).await;
    let second = given_profile(&router, &engine, "paging", &["paging-ruleset"]).await;
    make_owed_transitions_due(&engine);
    let statistic = statistics_of(&router, &first).await[0].clone();

    for (case, body, expected) in [
        (
            "a malformed StatisticId",
            json!({ "StatisticId": "statistic-1" }),
            messages::invalid_data_quality_statistic_id(),
        ),
        (
            "a malformed ProfileId",
            json!({ "ProfileId": "profile-1" }),
            messages::invalid_data_quality_profile_id(),
        ),
        (
            "a pagination token this listing did not issue",
            json!({ "NextToken": "not-a-token" }),
            messages::INVALID_DATA_QUALITY_PAGINATION_TOKEN.to_string(),
        ),
    ] {
        let (status, answer) = call(&router, "ListDataQualityStatisticAnnotations", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {answer}"
        );
        assert!(
            error_code(&answer).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {answer}"
        );
        assert_eq!(
            error_message(&answer),
            expected,
            "case {case:?}: expected the refusal naming what failed, got {answer}"
        );
    }

    let failed = batch_put(
        &router,
        &json!([
            entry(&first, &statistic, "INCLUDE"),
            entry(&second, &statistic, "EXCLUDE"),
        ]),
    )
    .await;
    assert!(failed.is_empty(), "both datapoints are annotated, got {failed:?}");

    let whole: Vec<String> = annotations(&router, &json!({ "StatisticId": &statistic }))
        .await
        .iter()
        .filter_map(|annotation| {
            annotation
                .get("ProfileId")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    assert_eq!(
        whole.len(),
        2,
        "both annotated datapoints are reported, got {whole:?}"
    );
    for page_size in 1..=3 {
        let mut walked: Vec<String> = Vec::new();
        let mut next: Option<String> = None;
        loop {
            let mut body = json!({ "StatisticId": &statistic, "MaxResults": page_size });
            if let Some(token) = &next {
                body["NextToken"] = json!(token);
            }
            let answer = ok(&router, "ListDataQualityStatisticAnnotations", &body).await;
            let page = answer
                .get("Annotations")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("page size {page_size}: expected a page, got {answer}"))
                .clone();
            assert!(
                page.len() <= page_size,
                "page size {page_size}: a page is at most that long, got {page:?}"
            );
            walked.extend(page.iter().filter_map(|annotation| {
                annotation
                    .get("ProfileId")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            }));
            next = answer
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if next.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, whole,
            "page size {page_size}: a walk reports every annotation once, in the listing's order"
        );
    }

    // The filter narrows by the instant the STATISTIC was recorded, which is what the listing
    // reports beside each annotation.
    let far_future_seconds = 4_102_444_800_i64;
    for (case, filter, expected) in [
        (
            "a window reaching past every datapoint",
            json!({ "RecordedBefore": far_future_seconds }),
            2,
        ),
        (
            "a window before every datapoint",
            json!({ "RecordedBefore": 1_i64 }),
            0,
        ),
        (
            "a window after every datapoint",
            json!({ "RecordedAfter": far_future_seconds }),
            0,
        ),
    ] {
        let page = annotations(
            &router,
            &json!({ "StatisticId": &statistic, "TimestampFilter": filter }),
        )
        .await;
        assert_eq!(
            page.len(),
            expected,
            "case {case:?}: expected {expected} annotations, got {page:?}"
        );
    }
}
