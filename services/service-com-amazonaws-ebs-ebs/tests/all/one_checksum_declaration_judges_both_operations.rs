// SPDX-License-Identifier: CC0-1.0

//! The shared `Checksum` header member is judged by ONE declaration of its modelled form,
//! whichever operation carries it.
//!
//! RULE: a header member that several operations bind to the SAME target shape is judged
//! against one declaration of that shape's modelled constraints, so the same header value
//! earns the same clause — the same requirement, the same echoed value and the same
//! lower-camelled path — from every operation that binds it. `PutSnapshotBlockRequest$Checksum`
//! and `CompleteSnapshotRequest$Checksum` both target `com.amazonaws.ebs#Checksum`
//! (`smithy_query(query="shape",shape="com.amazonaws.ebs#Checksum")`: `@length` 0..64 and
//! the pattern [`CHECKSUM_PATTERN`] states) and both take the member off the request
//! boundary, so both read that form from the one module that declares it.
//!
//! Why it matters: a producer computes one `x-amz-Checksum` and sends it to whichever of the
//! two operations it is writing or sealing with. A value one operation admits and the other
//! refuses — or refuses naming a different requirement — tells that producer its checksum is
//! malformed only on some calls.
//!
//! Rows differ along what the rule generalises over: which modelled constraint the value
//! breaks (the pattern, the length maximum, both at once), which character class puts it
//! outside the pattern (including the two characters of the URL-safe alphabet that
//! `BLOCK_TOKEN_PATTERN` admits for a different member and this shape does not), how far past
//! the length maximum it is (one character, far past the ceiling a clause echoes), and — for
//! the in-form rows — where inside the modelled length the value sits (its shortest admitted
//! value, its maximum, every admitted character class at once).
//!
//! Each operation is asserted in the envelope its own refusals travel in — `PutSnapshotBlock`
//! classifies what it refuses with a `Reason`, `CompleteSnapshot` reports the constraint walk
//! alone — and the two `Message`s are then asserted equal to each other, which is the rule
//! itself: one form, one sentence about it.

use smithy_server_runtime::MultiServiceRouter;

use crate::aggregate_checksum_of_a_completion::linear_aggregate;
use crate::declared_block_inputs::assert_validation;
// The clause, the envelope it travels in, the ceiling on how much of a rejected value it
// echoes and the modelled pattern of the shared shape are the ones the rest of this
// service's suites already state: one encoding per test binary, so no two suites can
// disagree about what the report looks like.
use crate::response_bodies_and_refusals::{
    assert_constraint_refusal, clause, constraint_report, echoed, max_length_requirement,
    pattern_requirement, CHECKSUM_PATTERN, CONSTRAINT_REFUSAL_REASON, MAX_ECHOED_VALUE,
    SUPPORTED_ALGORITHM,
};
use crate::snapshot_block_loop::{
    block_bytes, checksum, complete_snapshot, member, put_block, router, send, start_snapshot,
    Reply, BLOCK_SIZE,
};

/// The modelled `@length` maximum of `com.amazonaws.ebs#Checksum`
/// (`smithy_query(query="shape",shape="com.amazonaws.ebs#Checksum")` reports `@length`
/// 0..64).
const CHECKSUM_MAX_LENGTH: usize = 64;

/// The one aggregation method the modelled `ChecksumAggregationMethod` enum declares
/// (`smithy_query(query="shape",shape="com.amazonaws.ebs#ChecksumAggregationMethod")`).
const SUPPORTED_AGGREGATION_METHOD: &str = "LINEAR";

/// The path a clause states for either operation's `Checksum` member: its Smithy name,
/// lower-camelled, which is the member NAME and so the same for both input shapes.
const CHECKSUM_PATH: &str = "checksum";

/// A pending snapshot of one GiB, which takes a write and can be completed.
async fn pending_snapshot(router: &MultiServiceRouter) -> String {
    let started = start_snapshot(router, &serde_json::json!({ "VolumeSize": 1 })).await;
    assert_eq!(
        started.status, 201,
        "the fixture snapshot must start, got {} with body {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    member(&started, "SnapshotId")
}

/// `CompleteSnapshot` carrying `checksum_value` as its aggregate, beside the algorithm and
/// the aggregation method that name how such an aggregate is computed.
async fn complete_with_checksum(
    router: &MultiServiceRouter,
    snapshot_id: &str,
    changed_blocks_count: i32,
    checksum_value: &str,
) -> Reply {
    send(
        router,
        "POST",
        &format!("/snapshots/completion/{snapshot_id}"),
        &[
            (
                "x-amz-ChangedBlocksCount",
                changed_blocks_count.to_string(),
            ),
            ("x-amz-Checksum", checksum_value.to_string()),
            ("x-amz-Checksum-Algorithm", SUPPORTED_ALGORITHM.to_string()),
            (
                "x-amz-Checksum-Aggregation-Method",
                SUPPORTED_AGGREGATION_METHOD.to_string(),
            ),
        ],
        Vec::new(),
    )
    .await
}

/// `PutSnapshotBlock` carrying `checksum_value` over a full block of data, so nothing but
/// the checksum can be refused.
async fn put_with_checksum(
    router: &MultiServiceRouter,
    snapshot_id: &str,
    checksum_value: &str,
) -> Reply {
    put_block(
        router,
        snapshot_id,
        0,
        block_bytes(23),
        BLOCK_SIZE,
        checksum_value,
    )
    .await
}

/// One row of the out-of-form table: the header value, and the clauses the report must state
/// for it — which the rule says are the same for both operations.
struct OutsideTheForm {
    case: &'static str,
    value: String,
    clauses: Vec<String>,
}

/// The clause a value outside the shared shape's `@pattern` earns.
fn pattern_clause(value: &str) -> String {
    clause(
        &echoed(value),
        CHECKSUM_PATH,
        &pattern_requirement(CHECKSUM_PATTERN),
    )
}

/// The clause a value past the shared shape's `@length` maximum earns.
fn length_clause(value: &str) -> String {
    clause(
        &echoed(value),
        CHECKSUM_PATH,
        &max_length_requirement(CHECKSUM_MAX_LENGTH),
    )
}

/// What a constraint clause about this member looks like regardless of the requirement it
/// names, so an in-form row can assert that NO such clause was stated.
fn checksum_clause_marker() -> String {
    format!("at '{CHECKSUM_PATH}' failed to satisfy constraint")
}

#[tokio::test]
async fn the_same_checksum_value_earns_the_same_clause_from_both_operations() {
    let router = router();
    let snapshot_id = pending_snapshot(&router).await;

    let one_past = "A".repeat(CHECKSUM_MAX_LENGTH + 1);
    let far_past = "A".repeat(MAX_ECHOED_VALUE + 13);
    let long_and_malformed = format!("{}*", "A".repeat(CHECKSUM_MAX_LENGTH));

    let rows: Vec<OutsideTheForm> = vec![
        OutsideTheForm {
            case: "a checksum carrying characters the modelled alphabet excludes",
            value: "not*a*checksum".to_string(),
            clauses: vec![pattern_clause("not*a*checksum")],
        },
        OutsideTheForm {
            // `crate::state`'s `BLOCK_TOKEN_PATTERN` admits `-` and `_` for a DIFFERENT
            // member; this shape's alphabet is the standard Base64 one, so neither is
            // admitted here, on either operation.
            case: "a checksum carrying the URL-safe alphabet's hyphen",
            value: "AAAA-BBBB".to_string(),
            clauses: vec![pattern_clause("AAAA-BBBB")],
        },
        OutsideTheForm {
            case: "a checksum carrying the URL-safe alphabet's underscore",
            value: "AAAA_BBBB".to_string(),
            clauses: vec![pattern_clause("AAAA_BBBB")],
        },
        OutsideTheForm {
            case: "a checksum carrying a space",
            value: "AAAA BBBB".to_string(),
            clauses: vec![pattern_clause("AAAA BBBB")],
        },
        OutsideTheForm {
            case: "an empty checksum, which the modelled pattern admits no value of",
            value: String::new(),
            clauses: vec![pattern_clause("")],
        },
        OutsideTheForm {
            case: "a checksum one character past the modelled maximum length",
            value: one_past.clone(),
            clauses: vec![length_clause(&one_past)],
        },
        OutsideTheForm {
            case: "a checksum far past the modelled maximum length, echoed to the ceiling",
            value: far_past.clone(),
            clauses: vec![length_clause(&far_past)],
        },
        OutsideTheForm {
            case: "a checksum past the modelled maximum length AND outside the pattern",
            value: long_and_malformed.clone(),
            clauses: vec![
                length_clause(&long_and_malformed),
                pattern_clause(&long_and_malformed),
            ],
        },
    ];

    for row in &rows {
        let report = constraint_report(&row.clauses);

        // `PutSnapshotBlock` refuses the member's form and classifies what it refused.
        let put = put_with_checksum(&router, &snapshot_id, &row.value).await;
        let put_case = format!("PutSnapshotBlock with {}", row.case);
        assert_validation(&put_case, &put, CONSTRAINT_REFUSAL_REASON, &report);

        // `CompleteSnapshot` reports the constraint walk and nothing else.
        let completed = complete_with_checksum(&router, &snapshot_id, 0, &row.value).await;
        let complete_case = format!("CompleteSnapshot with {}", row.case);
        assert_constraint_refusal(&complete_case, &completed, &report);

        // The rule itself: one declaration of the form, so one sentence about it.
        assert_eq!(
            member(&put, "Message"),
            member(&completed, "Message"),
            "case {:?}: both operations bind this member to the same shape, so they must word \
             the same report; PutSnapshotBlock said {:?} and CompleteSnapshot said {:?}",
            row.case,
            member(&put, "Message"),
            member(&completed, "Message")
        );
    }
}

#[tokio::test]
async fn a_checksum_inside_the_modelled_form_is_refused_by_neither_operations_form_walk() {
    let router = router();
    let snapshot_id = pending_snapshot(&router).await;

    // Inside the modelled form on every axis the shape constrains, and matching neither the
    // block's digest nor the snapshot's aggregate: what each operation then says about the
    // value is its own business, and all the rule claims is that the FORM admitted it.
    let inside: Vec<(&str, String)> = vec![
        (
            "the shortest value the modelled pattern admits",
            "A".to_string(),
        ),
        (
            "a value at the modelled maximum length",
            "A".repeat(CHECKSUM_MAX_LENGTH),
        ),
        (
            "every character class the modelled alphabet admits",
            "azAZ09+/=".to_string(),
        ),
    ];

    for (case, value) in &inside {
        let put = put_with_checksum(&router, &snapshot_id, value).await;
        let completed = complete_with_checksum(&router, &snapshot_id, 0, value).await;
        for (operation, reply) in [("PutSnapshotBlock", &put), ("CompleteSnapshot", &completed)] {
            let message = member(reply, "Message");
            assert!(
                !message.contains(&checksum_clause_marker()),
                "case {case:?}: {operation} must admit a value inside the member's modelled \
                 form, got {message:?}"
            );
        }
    }

    // And the control that makes those rows mean something: with the digest of the bytes it
    // sends, the write is accepted, and with the aggregate of the blocks the snapshot then
    // holds, the completion is too — so the one declaration above admits the real values of
    // both operations and the refusals changed nothing.
    let data = block_bytes(23);
    let digest = checksum(&data);
    let written = put_block(&router, &snapshot_id, 0, data, BLOCK_SIZE, &digest).await;
    assert_eq!(
        written.status, 201,
        "case \"the digest of the written bytes\": PutSnapshotBlock must answer 201, got {} with \
         body {}",
        written.status,
        String::from_utf8_lossy(&written.body)
    );

    let aggregate = linear_aggregate(&[digest]);
    let accepted = complete_with_checksum(&router, &snapshot_id, 1, &aggregate).await;
    assert_eq!(
        accepted.status, 202,
        "case \"the aggregate of the blocks the snapshot holds\": CompleteSnapshot must answer \
         202, got {} with body {}",
        accepted.status,
        String::from_utf8_lossy(&accepted.body)
    );

    // Read back through the operation itself: the seal that completion applied is what a
    // later call reports.
    let repeated = complete_snapshot(&router, &snapshot_id, 1).await;
    assert_eq!(
        member(&repeated, "Status"),
        "completed",
        "case \"the snapshot read back after it was sealed\": the stored snapshot must read back \
         completed, got {}",
        repeated.json()
    );
}
