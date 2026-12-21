// SPDX-License-Identifier: CC0-1.0

//! Which refusals the queue record surface states as its own modelled parameter error, and the
//! sentence each class gets — over a table spanning the surface rather than the operations one
//! report cited. The wire answers themselves are driven through real requests in
//! `tests/all/queue_parameter_refusals.rs`.

use super::*;

use ::aws_smithy_schema_server::constraints::ViolationKind;

/// This service's Smithy model, as it ships beside this crate. Read at test time rather than
/// embedded: it is megabytes of JSON no non-test build needs.
const MODEL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json"
);

/// The engine type the operation types are instantiated at for their associated constants: no
/// instance is built and no request is served here, so the choice is immaterial.
type Eng = engine::InMemoryEngine;

/// [`refusal`] for one operation, as a table row can hold it.
type Stated = fn(&[Violation]) -> Option<Refused>;

/// One violation of `kind` at `path`, carrying `value` as the walk's echo.
fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
    Violation {
        path: path.to_string(),
        kind,
        value: value.map(str::to_string),
        sensitive: false,
    }
}

/// Every operation the model declares, with the members of its input shape and the error shapes
/// it declares — the names reduced to shape names, as a routing key and an error code spell
/// them.
fn modelled_operations() -> Vec<(String, Vec<String>, Vec<String>)> {
    let model = std::fs::read_to_string(MODEL_PATH)
        .expect("the model that generated this crate ships beside it");
    let model: serde_json::Value =
        serde_json::from_str(&model).expect("the model that generated this crate is JSON");
    let shapes = model["shapes"]
        .as_object()
        .expect("a Smithy model declares shapes")
        .clone();
    let name_of = |id: &str| -> String {
        id.rsplit('#')
            .next()
            .expect("a shape id names a shape")
            .to_string()
    };
    let mut operations: Vec<(String, Vec<String>, Vec<String>)> = shapes
        .iter()
        .filter(|(_, shape)| shape["type"] == "operation")
        .map(|(id, shape)| {
            let input = shape["input"]["target"].as_str().unwrap_or_default();
            let members: Vec<String> = shapes
                .get(input)
                .and_then(|input| input["members"].as_object())
                .map(|members| members.keys().cloned().collect())
                .unwrap_or_default();
            let errors: Vec<String> = shape["errors"]
                .as_array()
                .map(|errors| {
                    errors
                        .iter()
                        .filter_map(|error| error["target"].as_str())
                        .map(name_of)
                        .collect()
                })
                .unwrap_or_default();
            (name_of(id), members, errors)
        })
        .collect();
    operations.sort();
    assert!(
        operations.len() >= 57,
        "case the model's surface: expected this service's operations, got {}",
        operations.len()
    );
    operations
}

/// RULE over the whole MODEL: the operations stated as the modelled parameter error are exactly
/// this service's queue RECORD operations — those whose input names the queue by `QueueARN` and
/// carries either a batch of entries or a receive's `Limit` — and every one of them declares
/// `InvalidArgumentException` while declaring no `ValidationException` at all. The DEAD-LETTER
/// family of that surface is exactly those of them whose request shape is the dead-letter one.
///
/// Derived from the model rather than from a second hand list, so an operation that joins the
/// surface, or one whose declared errors change, fails here instead of silently answering an
/// error class its callers cannot deserialize.
#[test]
fn the_surface_is_the_queue_record_operations_that_declare_no_validation_exception() {
    for (operation, members, errors) in modelled_operations() {
        let acts_on_queue_records = members.iter().any(|member| member == "QueueARN")
            && members
                .iter()
                .any(|member| member == ENTRIES || member == "Limit");
        let stated = QUEUE_RECORD_OPERATIONS.contains(&operation.as_str());
        assert_eq!(
            stated, acts_on_queue_records,
            "case {operation}: expected the queue record surface to be stated as the modelled \
             parameter error and nothing else, got stated={stated} for an operation whose input \
             members are {members:?}"
        );
        let dead_letter = DEAD_LETTER_RECORD_OPERATIONS.contains(&operation.as_str());
        assert_eq!(
            dead_letter,
            stated && operation.contains("DeadLetter"),
            "case {operation}: expected the dead-letter family to be the queue record operations \
             acting on dead-letter records, got dead_letter={dead_letter}"
        );
        if !stated {
            continue;
        }
        assert!(
            errors.iter().any(|error| error == INVALID_ARGUMENT_EXCEPTION),
            "case {operation}: expected {INVALID_ARGUMENT_EXCEPTION} among its declared errors, \
             got {errors:?}"
        );
        assert!(
            !errors.iter().any(|error| error == "ValidationException"),
            "case {operation}: expected no ValidationException among its declared errors, got \
             {errors:?}"
        );
    }
}

/// Every batch operation of the surface, by the entry list it carries.
fn batch_operations() -> Vec<(&'static str, Stated)> {
    use crate::ops::{
        acknowledge_dead_letter_queue_records::AcknowledgeDeadLetterQueueRecords,
        acknowledge_queue_records::AcknowledgeQueueRecords,
        restore_dead_letter_queue_records::RestoreDeadLetterQueueRecords,
        update_dead_letter_queue_records_visibility::UpdateDeadLetterQueueRecordsVisibility,
        update_queue_records_visibility::UpdateQueueRecordsVisibility,
    };
    vec![
        (
            "AcknowledgeQueueRecords",
            refusal::<AcknowledgeQueueRecords<Eng>> as Stated,
        ),
        (
            "AcknowledgeDeadLetterQueueRecords",
            refusal::<AcknowledgeDeadLetterQueueRecords<Eng>> as Stated,
        ),
        (
            "UpdateQueueRecordsVisibility",
            refusal::<UpdateQueueRecordsVisibility<Eng>> as Stated,
        ),
        (
            "UpdateDeadLetterQueueRecordsVisibility",
            refusal::<UpdateDeadLetterQueueRecordsVisibility<Eng>> as Stated,
        ),
        (
            "RestoreDeadLetterQueueRecords",
            refusal::<RestoreDeadLetterQueueRecords<Eng>> as Stated,
        ),
    ]
}

/// Both receive operations of the surface.
fn receive_operations() -> Vec<(&'static str, Stated)> {
    use crate::ops::{
        receive_dead_letter_queue_records::ReceiveDeadLetterQueueRecords,
        receive_queue_records::ReceiveQueueRecords,
    };
    vec![
        (
            "ReceiveQueueRecords",
            refusal::<ReceiveQueueRecords<Eng>> as Stated,
        ),
        (
            "ReceiveDeadLetterQueueRecords",
            refusal::<ReceiveDeadLetterQueueRecords<Eng>> as Stated,
        ),
    ]
}

/// The `@length` maximum every batch member of the surface declares
/// (`smithy_query(query="operation",operation="AcknowledgeQueueRecords,…")` -> `Entries`
/// len 1..10).
const MAX_ENTRIES: usize = 10;

/// RULE: a batch naming more entries than its member admits is stated as the modelled parameter
/// error, with the maximum and the number of entries the request named — over every batch
/// operation of the surface and over batches of every size past the bound.
#[test]
fn a_batch_past_its_maximum_is_stated_as_the_entry_count() {
    for (operation, stated) in batch_operations() {
        for sent in [MAX_ENTRIES + 1, MAX_ENTRIES + 2, 25, 500] {
            let violations = vec![violation(
                "entries",
                ViolationKind::MaxLength(MAX_ENTRIES as i64),
                Some(&format!("{sent} items")),
            )];
            let actual = stated(&violations);
            let expected = Refused {
                code: INVALID_ARGUMENT_EXCEPTION.to_owned(),
                message: format!(
                    "Maximum number of entries per request are {MAX_ENTRIES}. You have sent \
                     {sent}."
                ),
            };
            assert_eq!(
                actual,
                Some(expected.clone()),
                "case {operation}/{sent}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// RULE, the other end of the same bound: a batch naming NO entry is stated as the modelled
/// parameter error too, with what the request should have carried at least one of — over every
/// batch operation of the surface.
#[test]
fn an_empty_batch_is_stated_as_the_empty_batch_sentence() {
    for (operation, stated) in batch_operations() {
        let violations = vec![violation(
            "entries",
            ViolationKind::MinLength(1),
            Some("0 items"),
        )];
        let actual = stated(&violations);
        let expected = Refused {
            code: INVALID_ARGUMENT_EXCEPTION.to_owned(),
            message: "There should be at least one entry in the request.".to_owned(),
        };
        assert_eq!(
            actual,
            Some(expected.clone()),
            "case {operation}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: a value outside a receive parameter's `@range` is stated as the modelled parameter
/// error, naming the value as submitted, the member as the API spells it and the interval the
/// member admits — over every ranged member of both receives, under the minimum and over the
/// maximum alike.
///
/// The bounds are the model's
/// (`smithy_query(query="operation",operation="ReceiveQueueRecords")`: `Limit` range 1..10,
/// `WaitTimeSeconds` range 1..20, `VisibilityTimeoutSeconds` range 0..43200), and the cases walk
/// each published bound's neighbour rather than only the value one report cited.
#[test]
fn a_receive_parameter_outside_its_range_is_stated_with_the_interval() {
    // Each row: the member as the walk spells it, as the API spells it, and its declared bounds.
    let members: &[(&str, &str, i64, i64)] = &[
        ("limit", "Limit", 1, 10),
        ("waitTimeSeconds", "WaitTimeSeconds", 1, 20),
        (
            "visibilityTimeoutSeconds",
            "VisibilityTimeoutSeconds",
            0,
            43_200,
        ),
    ];
    for (operation, stated) in receive_operations() {
        for (path, parameter, min, max) in members {
            let outside: &[(i64, ViolationKind)] = &[
                (min - 1, ViolationKind::MinValue(min.to_string())),
                (max + 1, ViolationKind::MaxValue(max.to_string())),
            ];
            for (value, kind) in outside {
                let violations = vec![violation(path, kind.clone(), Some(&value.to_string()))];
                let actual = stated(&violations);
                let expected = Refused {
                    code: INVALID_ARGUMENT_EXCEPTION.to_owned(),
                    message: format!(
                        "Value {value} for parameter {parameter} is invalid. Reason: Must be \
                         between {min} and {max}, if provided."
                    ),
                };
                assert_eq!(
                    actual,
                    Some(expected.clone()),
                    "case {operation}/{parameter}={value}: expected {expected:?}, got {actual:?}"
                );
            }
        }
    }
}

/// RULE: a `QueueARN` the member's own `@pattern` excludes is stated as the modelled parameter
/// error naming the part of the queue ARN grammar it breaks on the DEAD-LETTER record operations,
/// whose own layer reads that grammar, as far as the value can be READ as an ARN of this service
/// naming a resource — and keeps the shared constraint envelope on the live-queue record
/// operations and for every value no such ARN can be read out of.
#[test]
fn a_queue_arn_outside_its_expression_is_stated_by_the_layer_that_reads_the_grammar() {
    // Each row: an ARN the member's `@pattern` excludes, and the part of the grammar a dead-letter
    // operation names for it — `None` where the value can be read as no ARN of this service naming
    // a resource, which keeps the shared constraint envelope on every operation of the surface.
    let cases: &[(&str, Option<&str>)] = &[
        ("not-an-arn", None),
        ("arn:aws:firehose:us-west-2:000000000000:queue/q", None),
        (
            // A resource segment naming no resource at all is as far as the value can be read.
            "arn:aws:kinesis:us-west-2:000000000000:a-queue",
            None,
        ),
        (
            "arn:aws:kinesis:us-west-2:0000000000000:queue/q",
            Some("account ID must be 12 digits."),
        ),
        (
            "arn:aws:kinesis:us-west-2:12345:queue/q",
            Some("account ID must be 12 digits."),
        ),
        (
            "arn:aws:kinesis:us-west-2:000000000000:stream/s",
            Some("resource must start with 'queue/'."),
        ),
        (
            "arn:aws:kinesis:us-west-2:000000000000:queue/",
            Some("missing queue name."),
        ),
        (
            "arn:aws:kinesis:us-west-2:000000000000:queue/a queue",
            Some("queue name contains invalid characters."),
        ),
    ];
    let operations: Vec<(&str, Stated)> = batch_operations()
        .into_iter()
        .chain(receive_operations())
        .collect();
    for (operation, stated) in operations {
        let dead_letter = DEAD_LETTER_RECORD_OPERATIONS.contains(&operation);
        for (arn, in_dead_letter) in cases {
            let violations = vec![violation(
                "queueARN",
                ViolationKind::Pattern(
                    r"^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$".to_string(),
                ),
                Some(arn),
            )];
            let actual = stated(&violations);
            let expected = in_dead_letter
                .filter(|_| dead_letter)
                .map(|reason| Refused {
                    code: INVALID_ARGUMENT_EXCEPTION.to_owned(),
                    message: format!("Value for parameter QueueARN is invalid. Reason: {reason}"),
                });
            assert_eq!(
                actual, expected,
                "case {operation}/{arn}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// RULE: a `QueueARN` outside the member's own `@length` is stated as the modelled parameter
/// error naming that LENGTH requirement — over both ends of the bound, over every operation of
/// the surface, and whether or not the value is otherwise a well-formed queue ARN, since the
/// member's length is its own bound rather than a part of the ARN grammar.
#[test]
fn a_queue_arn_outside_its_length_is_stated_with_that_length() {
    // Each row: the case, the violation the walk reported, and the requirement clause it earns.
    let cases: &[(&str, ViolationKind, &str, &str)] = &[
        (
            "a well-formed queue ARN past the maximum",
            ViolationKind::MaxLength(2048),
            "arn:aws:kinesis:us-east-1:000000000000:queue/q",
            "must have length less than or equal to 2048.",
        ),
        (
            "a malformed ARN past the maximum",
            ViolationKind::MaxLength(2048),
            "not-an-arn",
            "must have length less than or equal to 2048.",
        ),
        (
            "a value under the minimum",
            ViolationKind::MinLength(1),
            "",
            "must have length greater than or equal to 1.",
        ),
    ];
    let operations: Vec<(&str, Stated)> = batch_operations()
        .into_iter()
        .chain(receive_operations())
        .collect();
    for (operation, stated) in operations {
        for (case, kind, value, requirement) in cases {
            let violations = vec![violation("queueARN", kind.clone(), Some(value))];
            let actual = stated(&violations);
            let expected = Refused {
                code: INVALID_ARGUMENT_EXCEPTION.to_owned(),
                message: format!(
                    "Value for parameter QueueARN is invalid. Reason: {requirement}"
                ),
            };
            assert_eq!(
                actual,
                Some(expected.clone()),
                "case {operation}/{case}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// RULE: a batch entry's `ReceiptHandle` the request supplies no usable value for is stated as the
/// modelled parameter error, naming the member as the API reaches it through the batch
/// (`Entries.ReceiptHandle`): the sentence naming the parameter the request has to carry where it
/// carried no value at all, and the length requirement, with the value withheld, where it carried
/// one outside the member's own `@length` — over every position in the batch and every batch
/// operation of the surface.
///
/// The bound is the model's
/// (`smithy_query(query="shape",shape="AcknowledgeQueueRecordsRequestEntry")` -> `ReceiptHandle`
/// required, len 1..1024), and the violation's own path names the ELEMENT the value sat in, which
/// is why the sentence names the parameter instead.
#[test]
fn an_entry_receipt_handle_the_request_supplies_no_usable_value_for_is_stated_as_a_parameter() {
    // Each row: the case, the position the walk reported the violation at, the violation, the value
    // the request carried, and the sentence it earns.
    let cases: &[(&str, &str, ViolationKind, Option<&str>, String)] = &[
        (
            "a handle one character past the maximum",
            "entries.1.member.receiptHandle",
            ViolationKind::MaxLength(1024),
            Some("rr"),
            "Value for parameter Entries.ReceiptHandle is invalid. Reason: must have length less \
             than or equal to 1024."
                .to_string(),
        ),
        (
            "a handle past the maximum in a later entry of the batch",
            "entries.7.member.receiptHandle",
            ViolationKind::MaxLength(1024),
            Some("rr"),
            "Value for parameter Entries.ReceiptHandle is invalid. Reason: must have length less \
             than or equal to 1024."
                .to_string(),
        ),
        (
            "an empty handle, which supplies no value at all",
            "entries.1.member.receiptHandle",
            ViolationKind::MinLength(1),
            Some(""),
            "The request must contain the parameter Entries.ReceiptHandle.".to_string(),
        ),
        (
            "a handle absent from the entry, which supplies none either",
            "entries.1.member.receiptHandle",
            ViolationKind::MissingRequiredMember,
            None,
            "The request must contain the parameter Entries.ReceiptHandle.".to_string(),
        ),
    ];
    for (operation, stated) in batch_operations() {
        for (case, path, kind, value, message) in cases {
            let violations = vec![violation(path, kind.clone(), *value)];
            let actual = stated(&violations);
            let expected = Refused {
                code: INVALID_ARGUMENT_EXCEPTION.to_owned(),
                message: message.clone(),
            };
            assert_eq!(
                actual,
                Some(expected.clone()),
                "case {operation}/{case}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// RULE, the other half: a refusal about anything else keeps the shared constraint envelope —
/// a RANGED bound broken inside an entry, a batch under a minimum this model declares nowhere,
/// and every operation outside the surface, whose own model declares the validation error this
/// one answers under.
#[test]
fn a_refusal_outside_the_surfaces_parameter_bounds_is_not_stated_here() {
    use crate::ops::{
        acknowledge_queue_records::AcknowledgeQueueRecords, list_queues::ListQueues,
        put_records::PutRecords,
    };
    // Each row: the case, the operation's own `refusal`, and the violations a request earned.
    let cases: Vec<(&str, Stated, Vec<Violation>)> = vec![
        (
            // The one bound broken inside an entry that IS stated here is the entry's receipt
            // handle length, the test above this one.
            "a visibility timeout inside one entry of a batch",
            refusal::<crate::ops::update_queue_records_visibility::UpdateQueueRecordsVisibility<Eng>>
                as Stated,
            vec![violation(
                "entries.1.member.visibilityTimeoutSeconds",
                ViolationKind::MaxValue("43200".to_string()),
                Some("43201"),
            )],
        ),
        (
            "a batch of an operation outside the surface",
            refusal::<PutRecords<Eng>> as Stated,
            vec![violation(
                "records",
                ViolationKind::MaxLength(500),
                Some("501 items"),
            )],
        ),
        (
            "a batch under a minimum above one, which no batch member of this model declares",
            refusal::<AcknowledgeQueueRecords<Eng>> as Stated,
            vec![violation(
                "entries",
                ViolationKind::MinLength(2),
                Some("1 items"),
            )],
        ),
        (
            "a page size of an operation that declares the validation error itself",
            refusal::<ListQueues<Eng>> as Stated,
            vec![violation(
                "maxResults",
                ViolationKind::MaxValue("10000".to_string()),
                Some("10001"),
            )],
        ),
    ];
    for (case, stated, violations) in cases {
        let actual = stated(&violations);
        assert!(
            actual.is_none(),
            "case {case}: expected the shared constraint envelope, got {actual:?}"
        );
    }
}
