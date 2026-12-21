// SPDX-License-Identifier: CC0-1.0

//! How `BatchPutDataQualityStatisticAnnotation` refuses a batch that spans more than one
//! statistic.
//!
//! RULE: "if there are multiple InclusionAnnotations, the list must refer to a single
//! statisticId across multiple profileIds"
//! (`BatchPutDataQualityStatisticAnnotationRequest$InclusionAnnotations`), so a batch naming
//! more than one statistic is refused with the operation's modelled `InvalidInputException`,
//! and the refusal states HOW MANY distinct statistics the batch named — the count over the
//! whole list, not the first disagreement — while a batch over one statistic and any number of
//! profiles is served.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: how many distinct statistics the batch
//! names (two, three, five), how many entries carry each of them, and where in the list the
//! second statistic first appears.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    messages, DATA_QUALITY_PROFILE_ID_PREFIX, DATA_QUALITY_STATISTIC_ID_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// A `ProfileId` of the grammar this service mints one in
/// ([`DATA_QUALITY_PROFILE_ID_PREFIX`]), so what a row is about is the STATISTICS it names and
/// not the form of its other id.
fn profile_id(nonce: usize) -> String {
    format!("{DATA_QUALITY_PROFILE_ID_PREFIX}{nonce:032x}")
}

/// A `StatisticId` of the grammar this service mints one in
/// ([`DATA_QUALITY_STATISTIC_ID_PREFIX`]).
fn statistic_id(nonce: usize) -> String {
    format!("{DATA_QUALITY_STATISTIC_ID_PREFIX}{nonce:032x}")
}

/// One entry of a batch, naming the datapoint it annotates in full.
fn entry(profile: &str, statistic: &str) -> Value {
    json!({
        "ProfileId": profile,
        "StatisticId": statistic,
        "InclusionAnnotation": "INCLUDE",
    })
}

/// Put `entries` through the batch.
async fn batch(router: &MultiServiceRouter, entries: Vec<Value>) -> (u16, Value) {
    call(
        router,
        "BatchPutDataQualityStatisticAnnotation",
        &json!({ "InclusionAnnotations": entries }),
    )
    .await
}

/// A batch spanning several statistics is refused, and the count the refusal states is the
/// number of DISTINCT statistics the whole list named.
#[tokio::test]
async fn a_batch_spanning_several_statistics_is_refused_with_the_count_it_named() {
    let router = emulator();

    // (case, the entries the batch carries, the distinct statistics they name)
    let rows: Vec<(&str, Vec<Value>, usize)> = vec![
        (
            "two statistics, one entry each",
            vec![
                entry(&profile_id(1), &statistic_id(1)),
                entry(&profile_id(1), &statistic_id(2)),
            ],
            2,
        ),
        (
            "two statistics, the second one last of many entries",
            vec![
                entry(&profile_id(1), &statistic_id(1)),
                entry(&profile_id(2), &statistic_id(1)),
                entry(&profile_id(3), &statistic_id(1)),
                entry(&profile_id(4), &statistic_id(2)),
            ],
            2,
        ),
        (
            "two statistics, the second one in the first entry",
            vec![
                entry(&profile_id(1), &statistic_id(2)),
                entry(&profile_id(1), &statistic_id(1)),
                entry(&profile_id(2), &statistic_id(1)),
            ],
            2,
        ),
        (
            "three statistics",
            vec![
                entry(&profile_id(1), &statistic_id(1)),
                entry(&profile_id(1), &statistic_id(2)),
                entry(&profile_id(1), &statistic_id(3)),
            ],
            3,
        ),
        (
            "five statistics, one repeated",
            vec![
                entry(&profile_id(1), &statistic_id(1)),
                entry(&profile_id(2), &statistic_id(1)),
                entry(&profile_id(1), &statistic_id(2)),
                entry(&profile_id(1), &statistic_id(3)),
                entry(&profile_id(1), &statistic_id(4)),
                entry(&profile_id(1), &statistic_id(5)),
            ],
            5,
        ),
    ];

    for (case, entries, named) in rows {
        let (status, answer) = batch(&router, entries).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the batch must be refused with 400, got {status} with {answer}"
        );
        assert!(
            error_code(&answer).ends_with("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {}",
            error_code(&answer)
        );
        assert_eq!(
            error_message(&answer),
            messages::inclusion_annotations_span_several_statistics(named),
            "case {case:?}: expected the service's own wording, got {:?}",
            error_message(&answer)
        );
    }
}

/// A batch over ONE statistic is not what this rule refuses, however many profiles it spans:
/// it is served, and each entry that resolves to no datapoint of this account is reported in
/// band rather than refusing the request.
#[tokio::test]
async fn a_batch_over_one_statistic_across_many_profiles_is_served() {
    let router = emulator();

    for entries in [1usize, 2, 5] {
        let case = format!("one statistic across {entries} profile(s)");
        let statistic = statistic_id(7);
        let batch_entries: Vec<Value> = (0..entries)
            .map(|index| entry(&profile_id(index), &statistic))
            .collect();
        let answer = ok(
            &router,
            "BatchPutDataQualityStatisticAnnotation",
            &json!({ "InclusionAnnotations": batch_entries }),
        )
        .await;
        let failed = answer
            .get("FailedInclusionAnnotations")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the batch reports its failures in band, got {answer}")
            });
        assert_eq!(
            failed.len(),
            entries,
            "case {case:?}: every entry addresses a datapoint this account does not hold, \
             got {answer}"
        );
    }
}
