// SPDX-License-Identifier: CC0-1.0

//! What `TestState` reports for the ITEM FILTERS of the one `Map` state it ran — driven
//! over this service's own wire protocol through the production router, so what is
//! asserted is what a signed AWS SDK request observes.
//!
//! The rules under test:
//!
//! 1. `inspectionData.afterItemsPointer` is "the effective input after the ItemsPointer
//!    filter is applied in a Map state"
//!    (`smithy_query(query="shape",shape="InspectionData")`): for a reader whose dataset
//!    is one JSON document, the stage is the ARRAY that pointer selected inside it, and a
//!    state passing its items through no such filter reports no stage;
//! 2. `inspectionData.afterItemBatcher` is "the effective input after the ItemBatcher
//!    filter is applied in a Map state": the batches the items were grouped into, each
//!    carrying the `Items` of that batch — stated as the TEXT each is carried as where
//!    the state's own `ItemSelector` rendered the document the iteration is handed, and as
//!    the documents themselves where the state batches the items it was given;
//! 3. a `Map` state's numeric members are resolved as the state is entered, from the
//!    member or from the `*Path` form that reads the figure out of the state's input, and
//!    held to the type and range that member carries: a path resolving to a value the
//!    member's whole number cannot be read from fails the state with `States.Runtime` and
//!    the service's own sentence naming the `*Path` member, the value it referred to and
//!    the path, while a figure that WAS read and sits outside the member's published range
//!    fails under the member's own rule;
//! 4. the items themselves are the state's own data flow rather than part of the
//!    invocation a `mock` stands in for, so a state whose items cannot be derived — a
//!    path that selects no array, data its reader cannot read — fails, under the error
//!    and the diagnosis that failure carries wherever it is reported (an execution's
//!    `Map` state reports the same ones);
//! 5. a `Map` state's mocked result stands in for its ITERATIONS, one element each, so a
//!    mocked result that is no array, and a mocked result array of another size, are each
//!    refused 400 in the service's fixed sentence for it.
//!
//! The harness (`Emulator`, `error_code`) is the one `state_machine_lifecycle` builds;
//! `tests/all/main.rs` is this binary's crate root, so it is reached through
//! `crate::state_machine_lifecycle`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{error_code, Emulator, ROLE_ARN};

/// The processor every `Map` state here iterates with, in the DISTRIBUTED mode a state
/// reading a dataset runs in: one state carrying its item through, since what is under
/// test is the state around it.
const DISTRIBUTED_PROCESSOR: &str = r#""ItemProcessor":{"ProcessorConfig":{"Mode":"DISTRIBUTED","ExecutionType":"STANDARD"},"StartAt":"P","States":{"P":{"Type":"Pass","End":true}}}"#;

/// And the same processor inline, which is the mode a state iterating its own input runs
/// in by default.
const INLINE_PROCESSOR: &str =
    r#""ItemProcessor":{"StartAt":"P","States":{"P":{"Type":"Pass","End":true}}}"#;

/// One `Map` state, from the members a row varies and the processor it iterates with.
fn map_state(members: &str, processor: &str) -> String {
    format!(r#"{{"Type":"Map",{members},{processor},"End":true}}"#)
}

/// The `ItemReader` of ONE object, with `config` as its `ReaderConfig`.
fn object_reader(config: &str) -> String {
    format!(
        r#""ItemReader":{{"Resource":"arn:aws:states:::s3:getObject","ReaderConfig":{{{config}}},"Parameters":{{"Bucket":"source-bucket","Key":"items"}}}}"#
    )
}

/// `TestState`'s request body at the level that reports the data flow.
///
/// The mocked result is an array of `iterations` elements, which is what a `Map` state's
/// mock stands in for — one per iteration (rule 5).
fn request(definition: &str, input: &str, data: Option<&str>, iterations: usize) -> Value {
    let mocked = Value::Array(vec![Value::Null; iterations]).to_string();
    let mut body = json!({
        "definition": definition,
        "input": input,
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

/// One row of the `afterItemsPointer` table.
struct PointerCase {
    case: &'static str,
    /// The `ReaderConfig` the state's `ItemReader` declares.
    config: &'static str,
    /// The data the request supplies for that reader.
    data: &'static str,
    /// `afterItemsPointer`, the array the pointer selected.
    after_items_pointer: Option<&'static str>,
    /// `afterItemSelector`, the inputs the iterations are handed, which the same items
    /// make.
    after_item_selector: Option<&'static str>,
    /// How many iterations those items make.
    iterations: usize,
}

/// `afterItemsPointer` carries the array a reader's `ItemsPointer` selected inside the
/// document its dataset is, and no stage at all for a state that passes its items through
/// no such filter.
///
/// Rows vary along where the pointer points (a nested member, a deeper one, the whole
/// document, a position of an array), how many items the selected array holds, how
/// `MaxItems` bounds what is DELIVERED out of that selection, and the readers that declare
/// no such filter — a JSON dataset without the member, and the `JSONL` and `CSV` input
/// types, whose items are lines and rows rather than a document to point into
/// (`ReaderConfig.ItemsPointer`, "a valid, RFC 6901 compliant JSON pointer", read for
/// `InputType` `JSON` alone).
#[tokio::test]
async fn after_items_pointer_reports_the_array_the_pointer_selected() {
    let cases = [
        PointerCase {
            case: "a pointer into a nested member selects the array it holds",
            config: r#""InputType":"JSON","ItemsPointer":"/warehouse/skus""#,
            data: r#"{"warehouse":{"skus":[{"sku":"x1"},{"sku":"x2"}]}}"#,
            after_items_pointer: Some(r#"[{"sku":"x1"},{"sku":"x2"}]"#),
            after_item_selector: Some(r#"[{"sku":"x1"}, {"sku":"x2"}]"#),
            iterations: 2,
        },
        PointerCase {
            case: "a deeper pointer selects the array at its own depth",
            config: r#""InputType":"JSON","ItemsPointer":"/a/b/c""#,
            data: r#"{"a":{"b":{"c":[1,2,3]},"d":[9]}}"#,
            after_items_pointer: Some("[1,2,3]"),
            after_item_selector: Some("[1, 2, 3]"),
            iterations: 3,
        },
        PointerCase {
            case: "the empty pointer is the whole document",
            config: r#""InputType":"JSON","ItemsPointer":"""#,
            data: r#"[{"sku":"x1"}]"#,
            after_items_pointer: Some(r#"[{"sku":"x1"}]"#),
            after_item_selector: Some(r#"[{"sku":"x1"}]"#),
            iterations: 1,
        },
        PointerCase {
            // "each prefixed by a '/' character": a reference token that is a decimal
            // number steps into a POSITION of an array.
            case: "a pointer through an array position selects the array it reaches",
            config: r#""InputType":"JSON","ItemsPointer":"/pages/1/rows""#,
            data: r#"{"pages":[{"rows":[1]},{"rows":[2,3]}]}"#,
            after_items_pointer: Some("[2,3]"),
            after_item_selector: Some("[2, 3]"),
            iterations: 2,
        },
        PointerCase {
            case: "a pointer selecting an empty array reports that array",
            config: r#""InputType":"JSON","ItemsPointer":"/rows""#,
            data: r#"{"rows":[]}"#,
            after_items_pointer: Some("[]"),
            after_item_selector: Some("[]"),
            iterations: 0,
        },
        PointerCase {
            // "MaxItems — limits the number of data items passed" bounds the DELIVERY of
            // the selected items rather than the selection, so the stage states the array
            // the pointer selected whole while the state iterates the items delivered.
            case: "MaxItems bounds the items delivered, not the array the pointer selected",
            config: r#""InputType":"JSON","ItemsPointer":"/rows","MaxItems":2"#,
            data: r#"{"rows":[1,2,3]}"#,
            after_items_pointer: Some("[1,2,3]"),
            after_item_selector: Some("[1, 2]"),
            iterations: 2,
        },
        PointerCase {
            case: "a JSON reader declaring no pointer passes its items through no such filter",
            config: r#""InputType":"JSON""#,
            data: r#"[{"sku":"x1"}]"#,
            after_items_pointer: None,
            after_item_selector: Some(r#"[{"sku":"x1"}]"#),
            iterations: 1,
        },
        PointerCase {
            case: "a JSONL dataset's lines carry no document to point into",
            config: r#""InputType":"JSONL","ItemsPointer":"/rows""#,
            data: "{\"sku\":\"x1\"}\n{\"sku\":\"x2\"}",
            after_items_pointer: None,
            after_item_selector: Some(r#"[{"sku":"x1"}, {"sku":"x2"}]"#),
            iterations: 2,
        },
        PointerCase {
            case: "a CSV dataset's rows carry none either",
            config: r#""InputType":"CSV","ItemsPointer":"/rows""#,
            data: "sku\nx1\nx2",
            after_items_pointer: None,
            after_item_selector: Some(r#"[{"sku":"x1"}, {"sku":"x2"}]"#),
            iterations: 2,
        },
    ];

    let emulator = Emulator::new();
    for case in cases {
        let label = case.case;
        let definition = map_state(&object_reader(case.config), DISTRIBUTED_PROCESSOR);
        let answered = emulator
            .ok(
                "TestState",
                &request(&definition, "{}", Some(case.data), case.iterations),
            )
            .await;
        assert_eq!(
            answered.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {label:?}: expected the mocked state to produce its output, got {answered:?}"
        );
        assert_eq!(
            stage(&answered, "afterItemsPointer"),
            case.after_items_pointer,
            "case {label:?}: expected inspectionData.afterItemsPointer to carry {:?}, got \
             {answered:?}",
            case.after_items_pointer
        );
        assert_eq!(
            stage(&answered, "afterItemSelector"),
            case.after_item_selector,
            "case {label:?}: expected inspectionData.afterItemSelector to carry {:?}, got \
             {answered:?}",
            case.after_item_selector
        );
    }
}

/// A state of another type, and a `Map` state iterating its own input, report no
/// `afterItemsPointer` at all: nothing passes their items through that filter.
#[tokio::test]
async fn a_state_with_no_item_reader_reports_no_items_pointer_stage() {
    // (case, the state under test, the input it is tested on, how many iterations it
    // makes)
    let cases: [(&str, String, &str, usize); 3] = [
        (
            "a Map state iterating its own input",
            map_state(r#""ItemsPath":"$.rows""#, INLINE_PROCESSOR),
            r#"{"rows":[1,2]}"#,
            2,
        ),
        (
            "a Map state iterating the Items member it declares",
            map_state(r#""Items":[{"sku":"x1"}]"#, INLINE_PROCESSOR),
            "{}",
            1,
        ),
        (
            "a Parallel state, which iterates nothing",
            r#"{"Type":"Parallel","Branches":[{"StartAt":"B","States":{"B":{"Type":"Pass","End":true}}}],"End":true}"#.to_string(),
            "{}",
            1,
        ),
    ];

    let emulator = Emulator::new();
    for (case, definition, input, iterations) in cases {
        let answered = emulator
            .ok("TestState", &request(&definition, input, None, iterations))
            .await;
        assert_eq!(
            stage(&answered, "afterItemsPointer"),
            None,
            "case {case:?}: expected no inspectionData.afterItemsPointer, got {answered:?}"
        );
    }
}

/// One row of the `afterItemBatcher` table.
struct BatchCase {
    case: &'static str,
    /// The members the state declares beside its batcher and its processor.
    members: &'static str,
    /// The `ItemBatcher` it groups its items with.
    batcher: &'static str,
    /// The processor its iterations run in, which the encoding does NOT turn on.
    processor: &'static str,
    /// The input the state is tested on.
    input: &'static str,
    /// `afterItemBatcher`, the batches the items were grouped into.
    after_item_batcher: &'static str,
    /// How many batches those are, which is what the state's iterations are.
    batches: usize,
}

/// `afterItemBatcher` carries the batches a declared `ItemBatcher` grouped the state's
/// items into, each item stated as the text it is carried as where the state's
/// `ItemSelector` rendered it, and as the document it is where the state batched the item
/// it was given.
///
/// Rows vary along whether the state renders each item (`ItemSelector` or not), the JSON
/// type of the items (objects, numbers, strings), the bound that closes a batch
/// (`MaxItemsPerBatch`, `MaxInputBytesPerBatch`, neither), how many items divide into how
/// many batches, the `BatchInput` every batch carries a copy of, and the PROCESSOR MODE —
/// which the encoding does not turn on: a state's template decides it, so an inline `Map`
/// and a distributed one that render their items state them the same way.
#[tokio::test]
async fn after_item_batcher_reports_the_batches_the_items_were_grouped_into() {
    let selector = r#""ItemSelector":{"code.$":"$$.Map.Item.Value.code","at.$":"$$.Map.Item.Index"}"#;
    let cases = [
        BatchCase {
            case: "a rendered item is stated as the text the batch carries it as",
            members: selector,
            batcher: r#"{"MaxItemsPerBatch":4}"#,
            processor: DISTRIBUTED_PROCESSOR,
            input: r#"[{"code":"a"},{"code":"b"},{"code":"c"},{"code":"d"},{"code":"e"}]"#,
            after_item_batcher: r#"[{"Items":["{\"code\":\"a\",\"at\":0}","{\"code\":\"b\",\"at\":1}","{\"code\":\"c\",\"at\":2}","{\"code\":\"d\",\"at\":3}"]}, {"Items":["{\"code\":\"e\",\"at\":4}"]}]"#,
            batches: 2,
        },
        BatchCase {
            // The same state inline: the template decides the encoding, so the mode the
            // processor declares changes nothing about it.
            case: "an inline Map renders and states its items the same way",
            members: selector,
            batcher: r#"{"MaxItemsPerBatch":4}"#,
            processor: INLINE_PROCESSOR,
            input: r#"[{"code":"a"},{"code":"b"}]"#,
            after_item_batcher: r#"[{"Items":["{\"code\":\"a\",\"at\":0}","{\"code\":\"b\",\"at\":1}"]}]"#,
            batches: 1,
        },
        BatchCase {
            case: "one item per batch makes a batch of each rendered document",
            members: selector,
            batcher: r#"{"MaxItemsPerBatch":1}"#,
            processor: DISTRIBUTED_PROCESSOR,
            input: r#"[{"code":"a"},{"code":"b"}]"#,
            after_item_batcher: r#"[{"Items":["{\"code\":\"a\",\"at\":0}"]}, {"Items":["{\"code\":\"b\",\"at\":1}"]}]"#,
            batches: 2,
        },
        BatchCase {
            case: "a state rendering nothing batches the documents it was given",
            members: r#""Comment":"no template""#,
            batcher: r#"{"MaxItemsPerBatch":2}"#,
            processor: DISTRIBUTED_PROCESSOR,
            input: r#"[{"code":"a"},{"code":"b"},{"code":"c"}]"#,
            after_item_batcher: r#"[{"Items":[{"code":"a"},{"code":"b"}]}, {"Items":[{"code":"c"}]}]"#,
            batches: 2,
        },
        BatchCase {
            // And inline, likewise: the items it was given stay the documents they are.
            case: "an inline Map rendering nothing batches those documents too",
            members: r#""Comment":"no template""#,
            batcher: r#"{"MaxItemsPerBatch":2}"#,
            processor: INLINE_PROCESSOR,
            input: r#"[{"code":"a"},{"code":"b"}]"#,
            after_item_batcher: r#"[{"Items":[{"code":"a"},{"code":"b"}]}]"#,
            batches: 1,
        },
        BatchCase {
            case: "numbers batched without a template are the numbers they are",
            members: r#""Comment":"no template""#,
            batcher: r#"{"MaxItemsPerBatch":2}"#,
            processor: DISTRIBUTED_PROCESSOR,
            input: "[1,2,3]",
            after_item_batcher: r#"[{"Items":[1,2]}, {"Items":[3]}]"#,
            batches: 2,
        },
        BatchCase {
            case: "a rendered text item is the text it already is, quoted no second time",
            members: r#""ItemSelector":{"name.$":"$$.Map.Item.Value"}"#,
            batcher: r#"{"MaxItemsPerBatch":2}"#,
            processor: DISTRIBUTED_PROCESSOR,
            input: r#"["a","b"]"#,
            after_item_batcher: r#"[{"Items":["{\"name\":\"a\"}","{\"name\":\"b\"}"]}]"#,
            batches: 1,
        },
        BatchCase {
            // "MaxInputBytesPerBatch ... the maximum size of a batch": the bound closes a
            // batch on the bytes its items hold rather than on their count.
            case: "a byte bound closes each batch on what its items hold",
            members: r#""Comment":"no template""#,
            batcher: r#"{"MaxInputBytesPerBatch":9}"#,
            processor: DISTRIBUTED_PROCESSOR,
            input: "[1111,2222,3333]",
            after_item_batcher: r#"[{"Items":[1111,2222]}, {"Items":[3333]}]"#,
            batches: 2,
        },
        BatchCase {
            case: "a batcher declaring no bound puts every item in one batch",
            members: r#""Comment":"no template""#,
            batcher: "{}",
            processor: DISTRIBUTED_PROCESSOR,
            input: "[1,2,3]",
            after_item_batcher: r#"[{"Items":[1,2,3]}]"#,
            batches: 1,
        },
        BatchCase {
            case: "the BatchInput the state built is carried by every batch",
            members: r#""Comment":"no template""#,
            batcher: r#"{"MaxItemsPerBatch":1,"BatchInput":{"run":"nightly"}}"#,
            processor: DISTRIBUTED_PROCESSOR,
            input: "[1,2]",
            after_item_batcher: r#"[{"BatchInput":{"run":"nightly"},"Items":[1]}, {"BatchInput":{"run":"nightly"},"Items":[2]}]"#,
            batches: 2,
        },
    ];

    let emulator = Emulator::new();
    for case in cases {
        let label = case.case;
        let members = format!(r#"{},"ItemBatcher":{}"#, case.members, case.batcher);
        let definition = map_state(&members, case.processor);
        let answered = emulator
            .ok(
                "TestState",
                &request(&definition, case.input, None, case.batches),
            )
            .await;
        assert_eq!(
            answered.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {label:?}: expected the mocked state to produce its output, got {answered:?}"
        );
        assert_eq!(
            stage(&answered, "afterItemBatcher"),
            Some(case.after_item_batcher),
            "case {label:?}: expected inspectionData.afterItemBatcher to carry {:?}, got \
             {answered:?}",
            case.after_item_batcher
        );
    }
}

/// The error a state fails with for a member it could not be configured from, and the
/// one a dataset it could not read fails with.
const RUNTIME_ERROR: &str = "States.Runtime";
/// See [`RUNTIME_ERROR`].
const ITEM_READER_ERROR: &str = "States.ItemReaderFailed";

/// One row of the `*Path` table.
struct PathFieldCase {
    case: &'static str,
    /// The members the state declares, carrying the `*Path` field under test.
    members: String,
    /// The input its paths read their figures out of.
    input: &'static str,
    /// The cause the state fails with, or `None` for a figure the member carries.
    cause: Option<String>,
    /// How many iterations the state makes where it does not fail.
    iterations: usize,
}

/// The sentence a `*Path` member whose path resolved to a value the member's whole number
/// cannot be read from fails with: the member, the value it referred to and the path.
fn refers_to_value(member: &str, value: &str, path: &str) -> String {
    format!("The {member} field refers to value \"{value}\" which is not a valid integer: {path}")
}

/// A `Map` state's numeric member resolved through its `*Path` form is held to the whole
/// number that member carries and to the range it publishes: a value no such figure can be
/// read from fails the state, and a figure inside the member's range configures it.
///
/// Rows span the `*Path` members a `Map` state and the objects it carries declare — the
/// batcher's two bounds, the reader's `MaxItems`, the two tolerated-failure thresholds and
/// the concurrency bound — and, for each, the kinds of value a path can reach: text no
/// number reads, a fraction, a negative figure, a figure past the member's published
/// maximum, and the whole number the member takes.
#[tokio::test]
async fn a_path_typed_map_member_is_held_to_the_figure_it_carries() {
    let reader = object_reader(r#""InputType":"JSON","MaxItemsPath":"$.cap""#);
    let cases = vec![
        PathFieldCase {
            case: "MaxItemsPerBatchPath reaching text no integer reads",
            members: r#""ItemBatcher":{"MaxItemsPerBatchPath":"$.per"}"#.to_string(),
            input: r#"{"per":"two","items":[1,2]}"#,
            cause: Some(refers_to_value("MaxItemsPerBatchPath", "two", "$.per")),
            iterations: 0,
        },
        PathFieldCase {
            case: "MaxItemsPerBatchPath reaching a fraction",
            members: r#""ItemBatcher":{"MaxItemsPerBatchPath":"$.per"}"#.to_string(),
            input: r#"{"per":2.5,"items":[1,2]}"#,
            cause: Some(refers_to_value("MaxItemsPerBatchPath", "2.5", "$.per")),
            iterations: 0,
        },
        PathFieldCase {
            case: "MaxItemsPerBatchPath reaching a negative figure",
            members: r#""ItemBatcher":{"MaxItemsPerBatchPath":"$.per"}"#.to_string(),
            input: r#"{"per":-1,"items":[1,2]}"#,
            cause: Some(refers_to_value("MaxItemsPerBatchPath", "-1", "$.per")),
            iterations: 0,
        },
        PathFieldCase {
            case: "MaxItemsPerBatchPath reaching the whole number it carries",
            members: r#""ItemBatcher":{"MaxItemsPerBatchPath":"$.per"}"#.to_string(),
            input: r#"{"per":1,"items":[1,2]}"#,
            cause: None,
            iterations: 2,
        },
        PathFieldCase {
            case: "MaxInputBytesPerBatchPath reaching an object",
            members: r#""ItemBatcher":{"MaxInputBytesPerBatchPath":"$.cap"}"#.to_string(),
            input: r#"{"cap":{"bytes":8},"items":[1,2]}"#,
            cause: Some(refers_to_value(
                "MaxInputBytesPerBatchPath",
                r#"{"bytes":8}"#,
                "$.cap",
            )),
            iterations: 0,
        },
        PathFieldCase {
            case: "ToleratedFailureCountPath reaching text",
            members: r#""ToleratedFailureCountPath":"$.budget""#.to_string(),
            input: r#"{"budget":"none","items":[1,2]}"#,
            cause: Some(refers_to_value("ToleratedFailureCountPath", "none", "$.budget")),
            iterations: 0,
        },
        PathFieldCase {
            case: "ToleratedFailureCountPath reaching the figure it carries",
            members: r#""ToleratedFailureCountPath":"$.budget""#.to_string(),
            input: r#"{"budget":1,"items":[1,2]}"#,
            cause: None,
            iterations: 2,
        },
        PathFieldCase {
            // `InspectionData$toleratedFailurePercentage` is a percentage, which the model
            // bounds at 100: a figure past it is no threshold a run can be weighed
            // against.
            case: "ToleratedFailurePercentagePath reaching a figure past the published maximum",
            members: r#""ToleratedFailurePercentagePath":"$.share""#.to_string(),
            input: r#"{"share":150,"items":[1,2]}"#,
            cause: Some("ToleratedFailurePercentage must be between 0 and 100.".to_string()),
            iterations: 0,
        },
        PathFieldCase {
            case: "ToleratedFailurePercentagePath reaching the maximum itself",
            members: r#""ToleratedFailurePercentagePath":"$.share""#.to_string(),
            input: r#"{"share":100,"items":[1,2]}"#,
            cause: None,
            iterations: 2,
        },
        PathFieldCase {
            case: "ToleratedFailurePercentagePath reaching a figure below none at all",
            members: r#""ToleratedFailurePercentagePath":"$.share""#.to_string(),
            input: r#"{"share":-1,"items":[1,2]}"#,
            cause: Some("ToleratedFailurePercentage cannot be negative.".to_string()),
            iterations: 0,
        },
        PathFieldCase {
            case: "MaxConcurrencyPath reaching text",
            members: r#""MaxConcurrencyPath":"$.lanes""#.to_string(),
            input: r#"{"lanes":"many","items":[1,2]}"#,
            cause: Some(refers_to_value("MaxConcurrencyPath", "many", "$.lanes")),
            iterations: 0,
        },
        PathFieldCase {
            case: "MaxConcurrencyPath reaching the figure it carries",
            members: r#""MaxConcurrencyPath":"$.lanes""#.to_string(),
            input: r#"{"lanes":4,"items":[1,2]}"#,
            cause: None,
            iterations: 2,
        },
    ];

    let emulator = Emulator::new();
    for case in &cases {
        let label = case.case;
        let members = format!(r#"{},"ItemsPath":"$.items""#, case.members);
        let definition = map_state(&members, INLINE_PROCESSOR);
        let answered = emulator
            .ok(
                "TestState",
                &request(&definition, case.input, None, case.iterations),
            )
            .await;
        let expected = match &case.cause {
            Some(_) => "FAILED",
            None => "SUCCEEDED",
        };
        assert_eq!(
            answered.get("status").and_then(Value::as_str),
            Some(expected),
            "case {label:?}: expected the state to end {expected:?}, got {answered:?}"
        );
        assert_eq!(
            answered.get("error").and_then(Value::as_str),
            case.cause.as_ref().map(|_| RUNTIME_ERROR),
            "case {label:?}: expected the error {:?}, got {answered:?}",
            case.cause.as_ref().map(|_| RUNTIME_ERROR)
        );
        assert_eq!(
            answered.get("cause").and_then(Value::as_str),
            case.cause.as_deref(),
            "case {label:?}: expected the cause {:?}, got {answered:?}",
            case.cause
        );
    }

    // The same rule over the `MaxItems` of an `ItemReader`'s own `ReaderConfig`, whose
    // figure is read the same two ways.
    let definition = map_state(&reader, DISTRIBUTED_PROCESSOR);
    let answered = emulator
        .ok(
            "TestState",
            &request(&definition, r#"{"cap":"all"}"#, Some("[1,2]"), 0),
        )
        .await;
    let expected = refers_to_value("MaxItemsPath", "all", "$.cap");
    assert_eq!(
        (
            answered.get("status").and_then(Value::as_str),
            answered.get("error").and_then(Value::as_str),
            answered.get("cause").and_then(Value::as_str)
        ),
        (Some("FAILED"), Some(RUNTIME_ERROR), Some(expected.as_str())),
        "case \"MaxItemsPath reaching text\": expected the failure {expected:?}, got {answered:?}"
    );
}

/// One row of the underivable-items table.
struct UnderivedCase {
    case: &'static str,
    /// The state under test, as the whole `definition` the request carries.
    definition: String,
    /// The input it is tested on.
    input: &'static str,
    /// The data the request supplies for its reader, where the row declares one.
    data: Option<&'static str>,
    /// The error the state fails under.
    error: &'static str,
    /// The cause it carries, or its opening where a maintained parser's own diagnostic
    /// follows ([`UnderivedCase::whole`]).
    cause: &'static str,
    /// Whether `cause` is the whole of the sentence.
    whole: bool,
}

/// The items are the state's own data flow: a `Map` state whose items cannot be derived
/// fails, whatever its `mock` stands in for.
///
/// Rows vary along what could not be derived — a reference path that points at no array,
/// the whole input that is no array, a reader's data its declared input type cannot read,
/// and a pointer that selects nothing inside the document it is — and the error and the
/// cause each fails under. The state tested here is the definition ALONE, which carries no
/// name, so each cause names it as the state under test rather than quoting a name
/// nothing gave it.
#[tokio::test]
async fn a_map_state_whose_items_cannot_be_derived_fails() {
    let cases = [
        UnderivedCase {
            case: "an ItemsPath that points at no array",
            definition: map_state(r#""ItemsPath":"$.rows""#, INLINE_PROCESSOR),
            input: r#"{"rows":{"not":"an array"}}"#,
            data: None,
            error: RUNTIME_ERROR,
            cause: r#"Reference path "$.rows" must point to array."#,
            whole: true,
        },
        UnderivedCase {
            case: "a whole input that is no array",
            definition: map_state(r#""Comment":"every member defaulted""#, INLINE_PROCESSOR),
            input: r#"{"rows":[1,2]}"#,
            data: None,
            error: RUNTIME_ERROR,
            cause: r#"Reference path "$" must point to array."#,
            whole: true,
        },
        UnderivedCase {
            // The dataset could not be read, so what the cause says is what about it
            // stopped the read — the same sentence an EXECUTION's `Map` state reports for
            // the same failed read (`crate::state::item_reader`), since one failure is
            // described one way wherever it is reported. The parse diagnostic after it is
            // the maintained JSON reader's own, so only the sentence is asserted.
            case: "data the declared input type cannot read",
            definition: map_state(&object_reader(r#""InputType":"JSON""#), DISTRIBUTED_PROCESSOR),
            input: "{}",
            data: Some("not the JSON array this reader was written for"),
            error: ITEM_READER_ERROR,
            cause: "the 'ItemReader' of the state under test could not be read: the dataset is \
                    not JSON: ",
            whole: false,
        },
        UnderivedCase {
            case: "a pointer that selects nothing inside the document the data is",
            definition: map_state(
                &object_reader(r#""InputType":"JSON","ItemsPointer":"/rows""#),
                DISTRIBUTED_PROCESSOR,
            ),
            input: "{}",
            data: Some(r#"{"other":[1,2]}"#),
            error: ITEM_READER_ERROR,
            cause: "the 'ItemReader' of the state under test could not be read: the \
                    'ItemsPointer' '/rows' selects nothing in the dataset",
            whole: true,
        },
    ];

    let emulator = Emulator::new();
    for UnderivedCase {
        case,
        definition,
        input,
        data,
        error,
        cause,
        whole,
    } in cases
    {
        let answered = emulator
            .ok("TestState", &request(&definition, input, data, 0))
            .await;
        assert_eq!(
            (
                answered.get("status").and_then(Value::as_str),
                answered.get("error").and_then(Value::as_str)
            ),
            (Some("FAILED"), Some(error)),
            "case {case:?}: expected the state to fail with {error}, got {answered:?}"
        );
        let reported = answered.get("cause").and_then(Value::as_str);
        match whole {
            true => assert_eq!(
                reported,
                Some(cause),
                "case {case:?}: expected the cause {cause:?}, got {answered:?}"
            ),
            false => assert!(
                reported.is_some_and(|reported| reported.starts_with(cause)),
                "case {case:?}: expected a cause opening {cause:?}, got {answered:?}"
            ),
        }
    }
}

/// The fixed sentence a mocked result array that is not one result per iteration is
/// refused with.
const MOCK_RESULTS_NOT_ONE_PER_ITERATION: &str =
    "Input array does not equal the mocked result array's size";

/// The fixed sentence a mocked result that is no array at all is refused with.
const MOCK_RESULT_NOT_AN_ARRAY: &str = "Mocked result must be an array.";

/// A `Map` state's mocked result stands in for its ITERATIONS, one element each: a result
/// that is no array stands in for no iteration, an array of another size is refused, and
/// one that fits is served.
///
/// Rows span the iteration count the state's own input makes (two items, three, none, a
/// batched state whose iterations are its batches) against mocked arrays below it, at it
/// and past it, and the JSON types a mocked result that is no array can be (an object, a
/// string, a number, a flag, `null`).
#[tokio::test]
async fn a_mocked_map_result_must_carry_one_result_per_iteration() {
    // (case, the members the state declares, the input, the mocked result, the sentence it
    // is refused with — `None` where it is served)
    let cases: [(&str, &str, &str, &str, Option<&str>); 12] = [
        (
            "two items, two results",
            r#""ItemsPath":"$.rows""#,
            r#"{"rows":[1,2]}"#,
            "[1,2]",
            None,
        ),
        (
            "two items, one result",
            r#""ItemsPath":"$.rows""#,
            r#"{"rows":[1,2]}"#,
            "[1]",
            Some(MOCK_RESULTS_NOT_ONE_PER_ITERATION),
        ),
        (
            "two items, three results",
            r#""ItemsPath":"$.rows""#,
            r#"{"rows":[1,2]}"#,
            "[1,2,3]",
            Some(MOCK_RESULTS_NOT_ONE_PER_ITERATION),
        ),
        (
            "three items, three results",
            r#""ItemsPath":"$.rows""#,
            r#"{"rows":[1,2,3]}"#,
            "[1,2,3]",
            None,
        ),
        (
            "no item, no result",
            r#""ItemsPath":"$.rows""#,
            r#"{"rows":[]}"#,
            "[]",
            None,
        ),
        (
            "three items in two batches, two results",
            r#""ItemsPath":"$.rows","ItemBatcher":{"MaxItemsPerBatch":2}"#,
            r#"{"rows":[1,2,3]}"#,
            "[1,2]",
            None,
        ),
        (
            "three items in two batches, three results",
            r#""ItemsPath":"$.rows","ItemBatcher":{"MaxItemsPerBatch":2}"#,
            r#"{"rows":[1,2,3]}"#,
            "[1,2,3]",
            Some(MOCK_RESULTS_NOT_ONE_PER_ITERATION),
        ),
        // A result that is no array at all: the outcome of no iteration, whichever JSON
        // type it is and however many iterations the state's items make.
        (
            "an object for a result",
            r#""ItemsPath":"$.rows""#,
            r#"{"rows":[1,2]}"#,
            r#"{"ok":true}"#,
            Some(MOCK_RESULT_NOT_AN_ARRAY),
        ),
        (
            "a string for a result",
            r#""ItemsPath":"$.rows""#,
            r#"{"rows":[1]}"#,
            r#""one""#,
            Some(MOCK_RESULT_NOT_AN_ARRAY),
        ),
        (
            "a number for a result",
            r#""ItemsPath":"$.rows""#,
            r#"{"rows":[1]}"#,
            "1",
            Some(MOCK_RESULT_NOT_AN_ARRAY),
        ),
        (
            "a flag for a result",
            r#""ItemsPath":"$.rows""#,
            r#"{"rows":[]}"#,
            "true",
            Some(MOCK_RESULT_NOT_AN_ARRAY),
        ),
        (
            "null for a result",
            r#""ItemsPath":"$.rows""#,
            r#"{"rows":[1]}"#,
            "null",
            Some(MOCK_RESULT_NOT_AN_ARRAY),
        ),
    ];

    let emulator = Emulator::new();
    for (case, members, input, result, refused) in cases {
        let definition = map_state(members, INLINE_PROCESSOR);
        let body = json!({
            "definition": definition,
            "input": input,
            "roleArn": ROLE_ARN,
            "inspectionLevel": "DEBUG",
            "mock": { "result": result },
        });
        let (status, answered) = emulator.call("TestState", &body).await;
        let Some(sentence) = refused else {
            assert_eq!(
                (status, answered.get("status").and_then(Value::as_str)),
                (200, Some("SUCCEEDED")),
                "case {case:?}: expected the mocked iterations to be tested, got {status} with \
                 {answered:?}"
            );
            continue;
        };
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                answered.get("message").and_then(Value::as_str)
            ),
            (400, "ValidationException", Some(sentence)),
            "case {case:?}: expected the refusal {sentence:?}, got {status} with {answered:?}"
        );
    }
}
