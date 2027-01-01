// SPDX-License-Identifier: CC0-1.0

//! What `TestState` reports for a `Map` state whose items are the DATASET its
//! `ItemReader` names, when the request supplies that dataset itself — driven over this
//! service's own wire protocol through the production router, so what is asserted is what
//! a signed AWS SDK request observes.
//!
//! The rules under test:
//!
//! 1. `stateConfiguration.mapItemReaderData` is "the data read by ItemReader in
//!    Distributed Map states as found in its original source"
//!    (`smithy_query(query="shape",shape="TestStateConfiguration")`), so a `Map` state
//!    tested with it iterates the items that data holds: the per-iteration stages of the
//!    answer's `inspectionData` are derived from them — `afterItemSelector`, "an array
//!    containing the inputs for each Map iteration, transformed by the ItemSelector
//!    specified in a Map state", and `afterItemBatcher`, the batches a declared
//!    `ItemBatcher` groups them into — and HOW that data is read is what the reader's own
//!    `ReaderConfig` declares (`InputType`, its `CSV` default, `ItemsPointer`,
//!    `MaxItems`). A state whose dataset the request supplies none of reports no stage of
//!    its items, and data the declared input type cannot read FAILS the state;
//! 2. `inspectionData.maxConcurrency` is "the max concurrency of the Map state", which
//!    every `Map` state has: the figure the definition declares, and otherwise the
//!    language's own default — "MaxConcurrency … its default value is 0, which places no
//!    limit on parallelism";
//! 3. the items that data holds are the state's ITERATIONS, which is what a
//!    `stateConfiguration.mapIterationFailureCount` is weighed against: a count naming
//!    more failed iterations than the data holds items is refused.
//!
//! The harness (`Emulator`, `error_code`) is the one `state_machine_lifecycle` builds;
//! `tests/all/main.rs` is this binary's crate root, so it is reached through
//! `crate::state_machine_lifecycle`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{error_code, Emulator, ROLE_ARN};

/// The `ItemSelector` most rows transform each item with: the item's position and the
/// member the dataset's items carry, which is what a caller debugging the template reads
/// the stage for.
const SELECTOR: &str =
    r#""ItemSelector":{"index.$":"$$.Map.Item.Index","id.$":"$$.Map.Item.Value.id"}"#;

/// One `Map` state whose items are the dataset its `ItemReader` names, in DISTRIBUTED
/// mode — the mode the member supplies the data of.
fn reader_state(reader: &str, members: &[&str]) -> String {
    let declared: String = members.iter().map(|member| format!("{member},")).collect();
    format!(
        r#"{{"Type":"Map","ItemReader":{reader},{declared}"ItemProcessor":{{"ProcessorConfig":{{"Mode":"DISTRIBUTED","ExecutionType":"STANDARD"}},"StartAt":"P","States":{{"P":{{"Type":"Pass","End":true}}}}}},"End":true}}"#
    )
}

/// The `ItemReader` of ONE object, with `config` as its `ReaderConfig`.
fn object_reader(config: &str) -> String {
    format!(
        r#"{{"Resource":"arn:aws:states:::s3:getObject","ReaderConfig":{{{config}}},"Parameters":{{"Bucket":"source-bucket","Key":"items"}}}}"#
    )
}

/// The `ItemReader` of a bucket LISTING, whose items are "a JSON array of Amazon S3
/// object metadata items".
fn listing_reader() -> String {
    r#"{"Resource":"arn:aws:states:::s3:listObjectsV2","Parameters":{"Bucket":"source-bucket"}}"#
        .to_string()
}

/// `TestState`'s request body at the level that reports the data flow, carrying the
/// mocked outcome a `Map` state is tested with and, where the row supplies one, the data
/// its `ItemReader` read.
///
/// The mocked result is an array of `iterations` elements: a `Map` state's mocked result
/// stands in for its ITERATIONS, one element each, and a request whose array fits another
/// number of them is refused.
fn request(definition: &str, data: Option<&str>, iterations: usize) -> Value {
    let mocked = Value::Array(vec![Value::Null; iterations]).to_string();
    let mut body = json!({
        "definition": definition,
        "input": "{}",
        "roleArn": ROLE_ARN,
        "inspectionLevel": "TRACE",
        // "TestState only supports the following when a mock is specified: ... Map
        // states": the iterations themselves are the invocation this stands in for.
        "mock": { "result": mocked },
    });
    if let Some(data) = data {
        body["stateConfiguration"] = json!({ "mapItemReaderData": data });
    }
    body
}

/// The TEXT one `inspectionData` member carries, or `None` when the answer reports no
/// such member. The stages are compared as TEXT: what is under test is which BYTES each
/// carries, which a parse would discard.
fn stage<'a>(body: &'a Value, member: &str) -> Option<&'a str> {
    body.get("inspectionData")?.get(member)?.as_str()
}

/// One numeric `inspectionData` member, as the JSON number it is reported as.
fn bound(body: &Value, member: &str) -> Option<f64> {
    body.get("inspectionData")?.get(member)?.as_f64()
}

/// One row of the supplied-dataset table.
struct ReaderDataCase {
    case: &'static str,
    /// The state under test, as the whole `definition` the request carries.
    definition: String,
    /// The data the request supplies for the state's `ItemReader`, as the caller wrote
    /// it; `None` for a row that supplies none.
    data: Option<&'static str>,
    /// `afterItemSelector`, the input each iteration is handed.
    after_item_selector: Option<&'static str>,
    /// `afterItemBatcher`, the batches a declared `ItemBatcher` grouped them into.
    after_item_batcher: Option<&'static str>,
    /// `maxConcurrency`, the concurrency the state runs under.
    max_concurrency: Option<f64>,
    /// How many ITERATIONS the data makes — the items it holds, or the batches a
    /// declared `ItemBatcher` groups them into — which the request's mocked result array
    /// carries one element each of.
    iterations: usize,
    /// The status the state ends in: a state whose items were derived produces the
    /// mocked outcome, and one whose supplied data the reader could not read fails for
    /// that read.
    status: &'static str,
}

/// A `Map` state tested with the data its `ItemReader` read reports the per-iteration
/// stages of THAT data, read as the reader's own `ReaderConfig` says the dataset is
/// written, and the concurrency it runs under.
///
/// Rows vary along the form the dataset is written in (a JSON array, JSON Lines, CSV
/// rows, the CSV default of a reader declaring no input type, an array selected by an
/// `ItemsPointer`, the metadata of a bucket listing), how many items it holds, whether
/// the state transforms each item or groups them, what bounds how many items are
/// delivered, which concurrency the definition declares, and the two cases that derive no
/// items — data the input type cannot read, which FAILS the read, and no data at all,
/// which reads nothing.
#[tokio::test]
async fn a_map_states_supplied_item_reader_data_is_what_its_iterations_are_derived_from() {
    let cases = vec![
        ReaderDataCase {
            case: "a JSON dataset's array is the items read",
            definition: reader_state(&object_reader(r#""InputType":"JSON""#), &[SELECTOR]),
            data: Some(r#"[{"id":"k0"},{"id":"k1"}]"#),
            after_item_selector: Some(r#"[{"index":0,"id":"k0"}, {"index":1,"id":"k1"}]"#),
            after_item_batcher: None,
            max_concurrency: Some(0.0),
            iterations: 2,
            status: "SUCCEEDED",
        },
        ReaderDataCase {
            case: "a JSONL dataset's lines are the items read",
            definition: reader_state(&object_reader(r#""InputType":"JSONL""#), &[SELECTOR]),
            data: Some("{\"id\":\"k0\"}\n{\"id\":\"k1\"}\n{\"id\":\"k2\"}"),
            after_item_selector: Some(
                r#"[{"index":0,"id":"k0"}, {"index":1,"id":"k1"}, {"index":2,"id":"k2"}]"#,
            ),
            after_item_batcher: None,
            max_concurrency: Some(0.0),
            iterations: 3,
            status: "SUCCEEDED",
        },
        ReaderDataCase {
            case: "a CSV dataset's rows are the items read, its first row the header",
            definition: reader_state(&object_reader(r#""InputType":"CSV""#), &[SELECTOR]),
            data: Some("id\nk0\nk1"),
            after_item_selector: Some(r#"[{"index":0,"id":"k0"}, {"index":1,"id":"k1"}]"#),
            after_item_batcher: None,
            max_concurrency: Some(0.0),
            iterations: 2,
            status: "SUCCEEDED",
        },
        ReaderDataCase {
            // "If you don't specify ... CSV": the input type a reader declares none of.
            case: "a reader declaring no input type reads the data as CSV",
            definition: reader_state(&object_reader(""), &[SELECTOR]),
            data: Some("id\nk0"),
            after_item_selector: Some(r#"[{"index":0,"id":"k0"}]"#),
            after_item_batcher: None,
            max_concurrency: Some(0.0),
            iterations: 1,
            status: "SUCCEEDED",
        },
        ReaderDataCase {
            case: "an ItemsPointer selects the array of items inside the document the data is",
            definition: reader_state(
                &object_reader(r#""InputType":"JSON","ItemsPointer":"/payload/items""#),
                &[SELECTOR],
            ),
            data: Some(r#"{"payload":{"items":[{"id":"k0"},{"id":"k1"}]}}"#),
            after_item_selector: Some(r#"[{"index":0,"id":"k0"}, {"index":1,"id":"k1"}]"#),
            after_item_batcher: None,
            max_concurrency: Some(0.0),
            iterations: 2,
            status: "SUCCEEDED",
        },
        ReaderDataCase {
            case: "a state declaring no ItemSelector hands each iteration the item itself",
            definition: reader_state(&object_reader(r#""InputType":"JSON""#), &[]),
            data: Some(r#"[{"id":"k0"},{"id":"k1"}]"#),
            after_item_selector: Some(r#"[{"id":"k0"}, {"id":"k1"}]"#),
            after_item_batcher: None,
            max_concurrency: Some(0.0),
            iterations: 2,
            status: "SUCCEEDED",
        },
        ReaderDataCase {
            case: "an ItemBatcher groups the items read into the batches iterated",
            definition: reader_state(
                &object_reader(r#""InputType":"JSON""#),
                &[SELECTOR, r#""ItemBatcher":{"MaxItemsPerBatch":2}"#],
            ),
            data: Some(r#"[{"id":"k0"},{"id":"k1"},{"id":"k2"}]"#),
            after_item_selector: Some(
                r#"[{"index":0,"id":"k0"}, {"index":1,"id":"k1"}, {"index":2,"id":"k2"}]"#,
            ),
            // The state renders each item with its `ItemSelector`, so the batches of
            // those documents state each of them as the text it is carried as.
            after_item_batcher: Some(
                r#"[{"Items":["{\"index\":0,\"id\":\"k0\"}","{\"index\":1,\"id\":\"k1\"}"]}, {"Items":["{\"index\":2,\"id\":\"k2\"}"]}]"#,
            ),
            max_concurrency: Some(0.0),
            iterations: 2,
            status: "SUCCEEDED",
        },
        ReaderDataCase {
            // "MaxItems — limits the number of data items passed", which bounds the data
            // the request supplied exactly as it bounds a dataset that was read.
            case: "MaxItems bounds how many of the data's items are delivered",
            definition: reader_state(
                &object_reader(r#""InputType":"JSON","MaxItems":2"#),
                &[SELECTOR],
            ),
            data: Some(r#"[{"id":"k0"},{"id":"k1"},{"id":"k2"}]"#),
            after_item_selector: Some(r#"[{"index":0,"id":"k0"}, {"index":1,"id":"k1"}]"#),
            after_item_batcher: None,
            max_concurrency: Some(0.0),
            iterations: 2,
            status: "SUCCEEDED",
        },
        ReaderDataCase {
            case: "a listing's data is the object metadata it answers",
            definition: reader_state(&listing_reader(), &[]),
            data: Some(r#"[{"Key":"k0","Size":3},{"Key":"k1","Size":4}]"#),
            after_item_selector: Some(r#"[{"Key":"k0","Size":3}, {"Key":"k1","Size":4}]"#),
            after_item_batcher: None,
            max_concurrency: Some(0.0),
            iterations: 2,
            status: "SUCCEEDED",
        },
        ReaderDataCase {
            case: "a declared MaxConcurrency is the concurrency the state runs under",
            definition: reader_state(
                &object_reader(r#""InputType":"JSON""#),
                &[SELECTOR, r#""MaxConcurrency":7"#],
            ),
            data: Some(r#"[{"id":"k0"}]"#),
            after_item_selector: Some(r#"[{"index":0,"id":"k0"}]"#),
            after_item_batcher: None,
            max_concurrency: Some(7.0),
            iterations: 1,
            status: "SUCCEEDED",
        },
        ReaderDataCase {
            // The READ is the state's own data flow rather than part of the invocation
            // the mock stands in for, so data the reader cannot read fails the state and
            // reports no stage of items nothing delivered.
            case: "data the declared input type cannot read fails the state",
            definition: reader_state(&object_reader(r#""InputType":"JSON""#), &[SELECTOR]),
            data: Some("this is not the JSON array the reader was written for"),
            after_item_selector: None,
            after_item_batcher: None,
            max_concurrency: Some(0.0),
            iterations: 0,
            status: "FAILED",
        },
        ReaderDataCase {
            case: "a reader whose dataset the request supplies none of has no stage of its items",
            definition: reader_state(&object_reader(r#""InputType":"JSON""#), &[SELECTOR]),
            data: None,
            after_item_selector: None,
            after_item_batcher: None,
            max_concurrency: Some(0.0),
            iterations: 0,
            status: "SUCCEEDED",
        },
    ];

    let emulator = Emulator::new();
    for case in &cases {
        let label = case.case;
        let answered = emulator
            .ok(
                "TestState",
                &request(&case.definition, case.data, case.iterations),
            )
            .await;
        assert_eq!(
            answered.get("status").and_then(Value::as_str),
            Some(case.status),
            "case {label:?}: expected the state to end {:?}, got {answered:?}",
            case.status
        );
        assert_eq!(
            stage(&answered, "afterItemSelector"),
            case.after_item_selector,
            "case {label:?}: expected inspectionData.afterItemSelector to carry {:?}, got \
             {answered:?}",
            case.after_item_selector
        );
        assert_eq!(
            stage(&answered, "afterItemBatcher"),
            case.after_item_batcher,
            "case {label:?}: expected inspectionData.afterItemBatcher to carry {:?}, got \
             {answered:?}",
            case.after_item_batcher
        );
        assert_eq!(
            bound(&answered, "maxConcurrency"),
            case.max_concurrency,
            "case {label:?}: expected inspectionData.maxConcurrency to carry {:?}, got \
             {answered:?}",
            case.max_concurrency
        );
        // "The effective input after the ItemsPath filter is applied": a state whose
        // items are a dataset passes them through no such filter, so the stage is absent
        // however the dataset was read.
        assert_eq!(
            stage(&answered, "afterItemsPath"),
            None,
            "case {label:?}: expected no inspectionData.afterItemsPath for a state reading a \
             dataset, got {answered:?}"
        );
    }
}

/// The fixed sentence a `mapIterationFailureCount` naming more failed iterations than the
/// state HAS is refused with.
const FAILURES_PAST_ITERATIONS: &str =
    "Map iteration failure count must be less than or equal to the number of Map iterations";

/// The items the supplied data holds are the state's ITERATIONS: a failed-iteration count
/// the data's items cannot account for is refused, and one they can is served.
///
/// Rows span the count against the two items the data holds: below them, exactly as many,
/// and one past them.
#[tokio::test]
async fn a_failed_iteration_count_is_weighed_against_the_items_the_supplied_data_holds() {
    let emulator = Emulator::new();
    let definition = reader_state(&object_reader(r#""InputType":"JSON""#), &[SELECTOR]);
    let data = r#"[{"id":"k0"},{"id":"k1"}]"#;

    // (the failed-iteration count, whether the two items the data holds account for it)
    for (failures, accounted) in [(1, true), (2, true), (3, false)] {
        let case = format!("{failures} of the 2 iterations the data holds failed");
        let mut body = request(&definition, Some(data), 2);
        body["stateConfiguration"]["mapIterationFailureCount"] = json!(failures);
        let (status, answered) = emulator.call("TestState", &body).await;
        if accounted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the state to be tested, got {status} with {answered:?}"
            );
            continue;
        }
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                answered.get("message").and_then(Value::as_str)
            ),
            (400, "ValidationException", Some(FAILURES_PAST_ITERATIONS)),
            "case {case:?}: expected the refusal {FAILURES_PAST_ITERATIONS:?}, got {status} with \
             {answered:?}"
        );
    }
}
