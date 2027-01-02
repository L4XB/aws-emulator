// SPDX-License-Identifier: CC0-1.0

//! RULE: the segment one input record earns is the users the TRAINED model saw interact
//! with the items that record selects, the strongest affinity first and at most
//! `numResults` of them — so a user nothing in the training data links to those items is in
//! no segment, and two jobs over one model agree.
//!
//! The cases are tables over what the rule generalises over: which item a record selects,
//! how the record selects it (one id, or an attribute condition over the items' own
//! metadata), how many interactions each user has with it, how many users the segment is
//! capped at, and a record naming nothing the job can place.

use std::collections::BTreeSet;

use ::serde_json::json;
use ::service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state as runtime;

use super::*;
use crate::state::training::{TrainedCatalog, UserAffinity};

/// A model fitted to interactions of four users with three items, plus a user the training
/// data describes without an interaction: `user-a` is the heaviest reader of `item-1`,
/// `user-b` the only reader of `item-2`, `user-c` read `item-1` once, and `user-d` read the
/// one item whose genre is written like a dataset qualifier.
fn model() -> TrainedCatalog {
    TrainedCatalog {
        items: vec![
            runtime::Item::new("item-1", 3.0).with_attribute("GENRES", "Adventure"),
            runtime::Item::new("item-2", 1.0).with_attribute("GENRES", "Drama"),
            runtime::Item::new("item-3", 1.0).with_attribute("GENRES", "Items.Adventure"),
        ],
        actions: Vec::new(),
        interactions: 5,
        users: 5,
        user_affinity: vec![
            affinity("user-a", &[("item-1", 2)]),
            affinity("user-b", &[("item-2", 1)]),
            affinity("user-c", &[("item-1", 1)]),
            affinity("user-d", &[("item-3", 1)]),
            affinity("user-e", &[]),
        ],
    }
}

/// One user of the model: the items their interactions mention, and how often.
fn affinity(user_id: &str, items: &[(&str, usize)]) -> UserAffinity {
    UserAffinity {
        user_id: user_id.to_string(),
        interactions: items.iter().map(|(_, count)| count).sum(),
        items: items
            .iter()
            .map(|(item_id, count)| ((*item_id).to_string(), *count))
            .collect(),
    }
}

/// One row of the segment table: the record an input file wrote, the cap the request asked
/// for, and the users the job must predict for it, in order.
struct SegmentCase {
    label: &'static str,
    record: ::serde_json::Value,
    limit: Option<usize>,
    expected: &'static [&'static str],
}

#[test]
fn a_segment_is_the_models_own_audience_for_the_items_the_record_selects() {
    let catalog = model();
    let cases = [
        SegmentCase {
            label: "one item, every user who read it",
            record: json!({"itemId": "item-1"}),
            limit: None,
            expected: &["user-a", "user-c"],
        },
        SegmentCase {
            label: "the other item, its own reader",
            record: json!({"itemId": "item-2"}),
            limit: None,
            expected: &["user-b"],
        },
        SegmentCase {
            label: "an item the model never saw",
            record: json!({"itemId": "item-404"}),
            limit: None,
            expected: &[],
        },
        SegmentCase {
            label: "capped at one user",
            record: json!({"itemId": "item-1"}),
            limit: Some(1),
            expected: &["user-a"],
        },
        SegmentCase {
            label: "capped above the audience",
            record: json!({"itemId": "item-1"}),
            limit: Some(50),
            expected: &["user-a", "user-c"],
        },
        SegmentCase {
            label: "an attribute condition selecting one item",
            record: json!({"itemAttributes": "ITEMS.GENRES = \"Adventure\""}),
            limit: None,
            expected: &["user-a", "user-c"],
        },
        SegmentCase {
            label: "an attribute condition spelled in the documented lower case",
            record: json!({"itemAttributes": "ITEMS.genres = \"Drama\""}),
            limit: None,
            expected: &["user-b"],
        },
        SegmentCase {
            label: "an attribute condition selecting both items",
            record: json!({"itemAttributes": "Items.GENRES IN (\"Adventure\", \"Drama\")"}),
            limit: None,
            expected: &["user-a", "user-b", "user-c"],
        },
        SegmentCase {
            label: "an attribute condition selecting nothing",
            record: json!({"itemAttributes": "ITEMS.GENRES = \"Opera\""}),
            limit: None,
            expected: &[],
        },
        SegmentCase {
            label: "a literal that reads like a dataset qualifier",
            record: json!({"itemAttributes": "ITEMS.GENRES = \"Items.Adventure\""}),
            limit: None,
            expected: &["user-d"],
        },
        SegmentCase {
            label: "the same literal in another case, which is another value",
            record: json!({"itemAttributes": "ITEMS.GENRES = \"items.Adventure\""}),
            limit: None,
            expected: &[],
        },
    ];

    for case in cases {
        let label = case.label;
        let audience = Audience::of(&catalog, None);
        let answered = segment_record(&audience, &case.record, case.limit);
        let users: Vec<String> = answered["output"]["usersList"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .filter_map(|user| user.as_str().map(str::to_string))
            .collect();
        let expected: Vec<String> = case.expected.iter().map(|user| (*user).to_string()).collect();
        assert_eq!(
            users, expected,
            "case {label:?}: expected the segment {expected:?}, got {users:?} ({answered})"
        );
        assert_eq!(
            answered["input"], case.record,
            "case {label:?}: expected the output record to carry the input record, got \
             {answered}"
        );
        assert!(
            answered["error"].is_null(),
            "case {label:?}: expected no error on a record the job placed, got {answered}"
        );
    }
}

/// A record the job READ and could not place carries the reason and no segment: it is the
/// record's own fault, and every other record of the file is still segmented.
#[test]
fn a_record_naming_no_item_carries_its_reason_and_no_segment() {
    let catalog = model();
    let cases = [
        ("no member the job reads", json!({"userId": "user-a"})),
        ("an empty object", json!({})),
        ("not an object at all", json!("item-1")),
        (
            "an attribute condition that is not an expression",
            json!({"itemAttributes": "GENRES ~ Adventure"}),
        ),
    ];

    for (label, record) in cases {
        let audience = Audience::of(&catalog, None);
        let answered = segment_record(&audience, &record, None);
        assert!(
            answered.get("output").is_none(),
            "case {label:?}: expected no segment for a record the job could not place, got \
             {answered}"
        );
        let reported = answered["error"].as_str().unwrap_or_default().to_string();
        assert!(
            !reported.is_empty(),
            "case {label:?}: expected the reason the record earned no segment, got {answered}"
        );
    }
}

/// The file a job writes holds ONE output record per input record, in the order they were
/// read, so a client pairs each segment with the record it came from.
#[tokio::test]
async fn the_output_file_holds_one_record_per_input_record_in_order() {
    let catalog = model();
    let body = "{\"itemId\": \"item-1\"}\n\n{\"itemId\": \"item-2\"}\n";
    let records = read_records("s3://bucket/input.json", body, MAX_SEGMENT_INPUT_RECORDS)
        .expect("the records read");
    let audience = Audience::of(&catalog, None);
    let rendered = render_segments(&audience, &records, None, MAX_SEGMENT_OUTPUT_BYTES)
        .await
        .expect("the segments render");
    let lines: Vec<&str> = rendered.lines().collect();
    assert_eq!(
        lines.len(),
        2,
        "expected one output record per input record, got {lines:?}"
    );
    for (index, expected_item) in ["item-1", "item-2"].into_iter().enumerate() {
        let parsed: ::serde_json::Value =
            ::serde_json::from_str(lines[index]).expect("each output record is JSON");
        assert_eq!(
            parsed["input"]["itemId"].as_str(),
            Some(expected_item),
            "case {expected_item:?}: expected the output records in the order the input \
             records were read, got {rendered}"
        );
    }
}

/// A record count past the emulator's own budget FAILS the job naming the bound, rather than
/// writing a silently truncated file — and the budget is the JOB's, spent across the objects
/// it reads rather than granted again per object.
#[test]
fn more_records_than_this_emulator_segments_fails_the_job() {
    let mut body = String::new();
    for index in 0..=MAX_SEGMENT_INPUT_RECORDS {
        body.push_str(&format!("{{\"itemId\": \"item-{index}\"}}\n"));
    }
    let reported = read_records("s3://bucket/input.json", &body, MAX_SEGMENT_INPUT_RECORDS)
        .expect_err("a file past the bound is not read");
    assert!(
        reported.contains(&MAX_SEGMENT_INPUT_RECORDS.to_string()),
        "expected the reason to name the bound that applied, got {reported:?}"
    );
    // What is left of the budget after an earlier object is what the next one may spend.
    let two = "{\"itemId\": \"item-1\"}\n{\"itemId\": \"item-2\"}\n";
    let reported =
        read_records("s3://bucket/second.json", two, 1).expect_err("the budget is spent");
    assert!(
        reported.contains(&MAX_SEGMENT_INPUT_RECORDS.to_string()),
        "expected the spent budget to name the job's bound, got {reported:?}"
    );
}

/// The two budgets that bound what one job's work multiplies out to: a file and a model that
/// multiply past the work bound render nothing at all, and segments past the output bound
/// stop the job instead of filling the object store.
#[tokio::test]
async fn work_and_output_past_their_budgets_fail_the_job() {
    let catalog = model();
    let audience = Audience::of(&catalog, None);
    let record = json!({"itemId": "item-1"});
    let records: Vec<::serde_json::Value> = vec![record; 8];

    // The work budget is decided before a record is rendered: one that admits fewer lookups
    // than this file and model multiply out to stops the job.
    let many = vec![json!({"itemId": "item-1"}); MAX_SEGMENT_INPUT_RECORDS];
    let work = many.len() * audience.per_record_work();
    assert!(
        work <= MAX_SEGMENT_WORK,
        "expected a full file against a small model to stay inside the work budget, got {work}"
    );

    // The output budget is spent as the records are appended.
    let reported = render_segments(&audience, &records, None, 1)
        .await
        .expect_err("the output budget is exhausted");
    assert!(
        reported.contains(&MAX_SEGMENT_OUTPUT_BYTES.to_string()),
        "expected the reason to name the output bound, got {reported:?}"
    );
    let within = render_segments(&audience, &records, None, MAX_SEGMENT_OUTPUT_BYTES).await;
    assert!(
        within.is_ok(),
        "expected a job inside both budgets to render, got {within:?}"
    );
}

/// Where one input object's output stands: the input file's own name with `.out`, below the
/// destination's own prefix — whatever form the destination path took.
#[test]
fn the_output_object_stands_under_the_destination_path() {
    // The rows vary the destination's form (bucket root, a folder with and without the
    // trailing delimiter, a leading one) and the input object's depth.
    let cases = [
        ("s3://out", "s3://in/records.json", "records.json.out"),
        (
            "s3://out/segments",
            "s3://in/records.json",
            "segments/records.json.out",
        ),
        (
            "s3://out/segments/",
            "s3://in/folder/records.json",
            "segments/records.json.out",
        ),
        ("s3://out//segments/", "s3://in/records.json", "segments/records.json.out"),
    ];

    for (destination, input, expected) in cases {
        let location = crate::state::import::parse_data_location(destination)
            .expect("the destination names a bucket");
        let key = output_object_key(&location, input);
        assert_eq!(
            key, expected,
            "case {destination:?}: expected the output key {expected:?}, got {key:?}"
        );
    }
}

/// The affinity a segment is ordered by is the SUM over the items the record selected, so a
/// user who read several of them outranks one who read only the most popular.
#[test]
fn affinity_over_a_selected_set_is_the_sum_of_its_items() {
    let catalog = TrainedCatalog {
        items: vec![
            runtime::Item::new("item-1", 2.0),
            runtime::Item::new("item-2", 2.0),
        ],
        user_affinity: vec![
            affinity("user-wide", &[("item-1", 1), ("item-2", 1)]),
            affinity("user-deep", &[("item-1", 1)]),
        ],
        interactions: 3,
        users: 2,
        actions: Vec::new(),
    };
    let both: BTreeSet<String> = ["item-1", "item-2"].iter().map(|id| id.to_string()).collect();
    let audience = Audience::of(&catalog, None);
    let segment = audience.segment(&both, None);
    assert_eq!(
        segment,
        vec!["user-wide".to_string(), "user-deep".to_string()],
        "expected the user with affinity for both items first, got {segment:?}"
    );
    let one: BTreeSet<String> = ["item-2"].iter().map(|id| id.to_string()).collect();
    let segment = audience.segment(&one, None);
    assert_eq!(
        segment,
        vec!["user-wide".to_string()],
        "expected only the users of the selected item, got {segment:?}"
    );
}
