// SPDX-License-Identifier: CC0-1.0

//! What `CompleteSnapshot`'s `Accepted` answer reports: the status the snapshot was in when
//! the seal that answer acknowledges was taken.
//!
//! Every test drives real HTTP through the same `MultiServiceRouter` the production router
//! uses, over the harness `snapshot_block_loop` owns.
//!
//! RULE: `CompleteSnapshot` is modelled `@http(method: POST, uri:
//! "/snapshots/completion/{SnapshotId}", code: 202)` with a single output member, `Status`
//! targeting the modelled `Status` enum — "The status of the snapshot"
//! (`smithy_query(query="operation",operation="CompleteSnapshot")`,
//! `smithy_query(query="shape",shape="com.amazonaws.ebs#Status")`) — and `Accepted` is the
//! point: the seal is TAKEN for processing and the status move it makes follows the answer,
//! so the answer reports the status the snapshot was in when that seal was taken. A snapshot
//! is asked to complete more than once — a producer retries the call — and every such call
//! acknowledges the ONE completion the snapshot took, so they all report what that completion
//! was answered and none of them reports the terminal status the seal produced. That status is
//! what the operations that READ the snapshot report.
//!
//! Why it matters: a producer driving a write-then-seal loop reads `Status` off the 202 to
//! decide whether the seal is still in flight; an answer carrying the terminal status tells it
//! the seal has landed at the instant the request was only accepted, so its completion-polling
//! and retry paths never run.
//!
//! Rows differ along what the rule generalises over: how many blocks were written, what the
//! completion declares about them (a count that matches, one that does not, the aggregate the
//! content produces, an aggregate it does not, no aggregate at all), the status the record
//! therefore finalises to, and whether the completion is the first the snapshot has taken or
//! a second one arriving after the record is already final — including a second one declaring
//! a different account from the first, which changes nothing.

use smithy_server_runtime::MultiServiceRouter;

use crate::aggregate_checksum_of_a_completion::linear_aggregate;
use crate::changed_blocks_count_decides_the_terminal_status::{
    assert_finalised_completed, assert_finalised_error,
};
use crate::snapshot_block_loop::{
    block_bytes, checksum, member, put_block, router, send, start_snapshot, Reply, BLOCK_SIZE,
};

/// `CompleteSnapshot` with the count the row declares and, where it declares one, the
/// aggregate beside the algorithm and the aggregation method that name how it was computed.
async fn complete(
    router: &MultiServiceRouter,
    snapshot_id: &str,
    changed_blocks_count: i32,
    aggregate: Option<&str>,
) -> Reply {
    let mut headers = vec![(
        "x-amz-ChangedBlocksCount",
        changed_blocks_count.to_string(),
    )];
    if let Some(value) = aggregate {
        headers.push(("x-amz-Checksum", value.to_string()));
        headers.push(("x-amz-Checksum-Algorithm", "SHA256".to_string()));
        headers.push(("x-amz-Checksum-Aggregation-Method", "LINEAR".to_string()));
    }
    send(
        router,
        "POST",
        &format!("/snapshots/completion/{snapshot_id}"),
        &headers,
        Vec::new(),
    )
    .await
}

/// Assert `reply` is the answer of an accepted completion: the modelled 202, no error of any
/// kind, and the `expected_status` the snapshot was in when the seal it acknowledges was
/// taken.
fn assert_reports_status(case: &str, reply: &Reply, expected_status: &str) {
    assert_eq!(
        reply.status, 202,
        "case {case:?}: an accepted completion must answer the modelled 202, got {} with body {}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    assert!(
        reply.error_code().is_empty(),
        "case {case:?}: an accepted completion carries no error code, got {:?}",
        reply.error_code()
    );
    assert_eq!(
        member(reply, "Status"),
        expected_status,
        "case {case:?}: the answer must report the status the snapshot was in when the seal it \
         acknowledges was taken, expected {expected_status:?}, got {}",
        reply.json()
    );
}

/// What a row declares about the content it wrote.
enum Declared {
    /// Just the count — the member the model requires.
    Count(i32),
    /// The count, beside the aggregate the blocks WRITTEN really produce.
    CountAndOwnAggregate(i32),
    /// The count, beside a well-formed aggregate the content does not produce.
    CountAndOtherAggregate(i32),
}

/// One row: the writes a producer makes, what its completion declares, and the status the
/// record therefore finalises to.
struct Row {
    case: &'static str,
    /// `(block index, byte seed)` writes, in write order.
    writes: &'static [(i32, u8)],
    declared: Declared,
    /// `true` when the declared account describes the content, so the record completes.
    completes: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a count of nothing against a snapshot nothing was written to",
        writes: &[],
        declared: Declared::Count(0),
        completes: true,
    },
    Row {
        case: "a count that matches two writes",
        writes: &[(0, 11), (1, 12)],
        declared: Declared::Count(2),
        completes: true,
    },
    Row {
        case: "a count one short of two writes",
        writes: &[(0, 13), (4, 14)],
        declared: Declared::Count(1),
        completes: false,
    },
    Row {
        case: "the aggregate the content produces beside a matching count",
        writes: &[(2, 15)],
        declared: Declared::CountAndOwnAggregate(1),
        completes: true,
    },
    Row {
        case: "an aggregate the content does not produce beside a matching count",
        writes: &[(2, 16), (9, 17)],
        declared: Declared::CountAndOtherAggregate(2),
        completes: false,
    },
    Row {
        case: "an aggregate the content does not produce against a snapshot with no block",
        writes: &[],
        declared: Declared::CountAndOtherAggregate(0),
        completes: false,
    },
    Row {
        case: "the aggregate of five sparse writes beside a matching count",
        writes: &[(0, 18), (3, 19), (7, 20), (11, 21), (2047, 22)],
        declared: Declared::CountAndOwnAggregate(5),
        completes: true,
    },
    Row {
        case: "a count far above the blocks written",
        writes: &[(5, 23)],
        declared: Declared::Count(9),
        completes: false,
    },
];

impl Row {
    /// The aggregate the blocks this row WROTE produce, computed here independently of the
    /// service (the composition `aggregate_checksum_of_a_completion.rs` owns).
    fn own_aggregate(&self) -> String {
        let mut by_index: std::collections::BTreeMap<i32, u8> = std::collections::BTreeMap::new();
        for (index, seed) in self.writes {
            by_index.insert(*index, *seed);
        }
        let checksums: Vec<String> = by_index
            .values()
            .map(|seed| checksum(&block_bytes(*seed)))
            .collect();
        linear_aggregate(&checksums)
    }

    /// A well-formed aggregate this row's content does not produce: the aggregate of one
    /// block that was never written.
    fn other_aggregate(&self) -> String {
        let absent = linear_aggregate(&[checksum(&block_bytes(199))]);
        assert_ne!(
            absent,
            self.own_aggregate(),
            "case {:?}: the row must name an aggregate its content does not produce",
            self.case
        );
        absent
    }

    /// The modelled `Status` value the seal this row asks for finalises the record to, which
    /// is the status the operations that READ the record then report it in — never the one an
    /// acknowledgement of a completion carries.
    fn finalised(&self) -> &'static str {
        if self.completes {
            "completed"
        } else {
            "error"
        }
    }

    /// The count this row's completion declares.
    fn count(&self) -> i32 {
        match self.declared {
            Declared::Count(count)
            | Declared::CountAndOwnAggregate(count)
            | Declared::CountAndOtherAggregate(count) => count,
        }
    }

    /// The aggregate this row's completion declares, where it declares one.
    fn aggregate(&self) -> Option<String> {
        match self.declared {
            Declared::Count(_) => None,
            Declared::CountAndOwnAggregate(_) => Some(self.own_aggregate()),
            Declared::CountAndOtherAggregate(_) => Some(self.other_aggregate()),
        }
    }
}

/// Start a snapshot of one GiB and make this row's writes into it.
async fn pending_snapshot(router: &MultiServiceRouter, row: &Row) -> String {
    let started = start_snapshot(router, &serde_json::json!({ "VolumeSize": 1 })).await;
    assert_eq!(
        started.status, 201,
        "case {:?}: StartSnapshot must answer 201, got {} with body {}",
        row.case,
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    let snapshot_id = member(&started, "SnapshotId");
    for (block_index, seed) in row.writes {
        let data = block_bytes(*seed);
        let digest = checksum(&data);
        let written = put_block(router, &snapshot_id, *block_index, data, BLOCK_SIZE, &digest).await;
        assert_eq!(
            written.status, 201,
            "case {:?}: PutSnapshotBlock at index {block_index} must answer 201, got {} with body \
             {}",
            row.case,
            written.status,
            String::from_utf8_lossy(&written.body)
        );
    }
    snapshot_id
}

/// RULE, applied to the FIRST completion a snapshot takes: the snapshot is still open for
/// writes when the seal is taken, so the 202 reports `pending` — and the status the seal
/// finalises that record to is what the calls that report the record then show.
#[tokio::test]
async fn the_first_completion_reports_the_open_record_it_was_taken_against() {
    for row in ROWS {
        // A fresh router per row: no row can pass on another's state.
        let router = router();
        let snapshot_id = pending_snapshot(&router, row).await;

        let accepted = complete(
            &router,
            &snapshot_id,
            row.count(),
            row.aggregate().as_deref(),
        )
        .await;
        assert_reports_status(row.case, &accepted, "pending");

        if row.completes {
            assert_finalised_completed(&router, row.case, &snapshot_id).await;
        } else {
            assert_finalised_error(&router, row.case, &snapshot_id).await;
        }
    }
}

/// RULE, applied to a completion that arrives once the record is already final: it
/// acknowledges the completion the snapshot has already taken, so the 202 reports what THAT
/// completion was answered — `pending`, whatever account this second request declares and
/// whatever status the seal finalised the record to — and it applies no second completion, so
/// the record stays as the accepted one left it.
#[tokio::test]
async fn a_completion_of_a_finalised_record_replays_the_accepted_answer_and_changes_nothing() {
    for row in ROWS {
        let router = router();
        let snapshot_id = pending_snapshot(&router, row).await;

        let first = complete(
            &router,
            &snapshot_id,
            row.count(),
            row.aggregate().as_deref(),
        )
        .await;
        assert_reports_status(row.case, &first, "pending");

        // The second completion declares a DIFFERENT account from the first: another count,
        // and an aggregate the content does not produce.
        let case = format!("{}, completed a second time", row.case);
        let again = complete(
            &router,
            &snapshot_id,
            row.count().saturating_add(7),
            Some(&row.other_aggregate()),
        )
        .await;
        assert_reports_status(&case, &again, "pending");

        // And the record is still the one the FIRST completion finalised: the second applied
        // nothing.
        if row.completes {
            assert_finalised_completed(&router, &case, &snapshot_id).await;
        } else {
            assert_finalised_error(&router, &case, &snapshot_id).await;
        }
    }
}

/// RULE, as a property of the RECORD rather than of a call's position in a sequence: each of
/// three completions in a row acknowledges the one completion the snapshot took, so all three
/// report the status the snapshot was in when that seal was taken and no call reports the
/// terminal status the seal produced — while the record itself, read through the operations
/// that report it, really did finalise (the read path resolving a snapshot that completed and
/// refusing one that finalised to `error`).
#[tokio::test]
async fn every_completion_of_one_snapshot_reports_the_status_its_seal_was_taken_against() {
    for row in ROWS {
        let router = router();
        let snapshot_id = pending_snapshot(&router, row).await;

        let mut reported: Vec<String> = Vec::new();
        for _ in 0..3 {
            let reply = complete(
                &router,
                &snapshot_id,
                row.count(),
                row.aggregate().as_deref(),
            )
            .await;
            reported.push(member(&reply, "Status"));
        }

        // `pending` is one of `com.amazonaws.ebs#Status`'s values
        // (`smithy_query(query="shape",shape="com.amazonaws.ebs#Status")`: completed | pending
        // | error) — the one a snapshot still open for writes is in, which is the state every
        // accepted seal was taken against.
        let expected: Vec<String> = std::iter::repeat_n("pending".to_string(), 3).collect();
        assert_eq!(
            reported, expected,
            "case {:?}: three completions in a row must each report the status their snapshot \
             was in when its seal was taken, got {reported:?}",
            row.case
        );

        // And the record itself, read through the calls that report it, holds the status the
        // accepted seal finalised it to — which no acknowledgement above reported.
        if row.finalised() == "completed" {
            assert_finalised_completed(&router, row.case, &snapshot_id).await;
        } else {
            assert_finalised_error(&router, row.case, &snapshot_id).await;
        }
    }
}

/// RULE, over what the REPEAT itself declares: the answer acknowledges the completion the
/// snapshot took, so it does not depend on the account the repeat carries — a count below,
/// at or above the blocks written, with the aggregate the content produces, one it does not,
/// or none at all, are all answered with the status the snapshot was in when its accepted
/// seal was taken.
///
/// This is the dimension the rule generalises over that the sequence tests above hold fixed:
/// there, every call declares the same thing; here, each repeat declares something else and
/// the answer is unmoved.
#[tokio::test]
async fn a_repeat_is_answered_the_same_whatever_account_it_declares() {
    // One row with blocks in it, so a repeat can declare a count and an aggregate on either
    // side of what was really written.
    let row = &Row {
        case: "two blocks written, repeated with other accounts",
        writes: &[(0, 61), (6, 62)],
        declared: Declared::CountAndOwnAggregate(2),
        completes: true,
    };
    let router = router();
    let snapshot_id = pending_snapshot(&router, row).await;

    let accepted = complete(
        &router,
        &snapshot_id,
        row.count(),
        row.aggregate().as_deref(),
    )
    .await;
    assert_reports_status(row.case, &accepted, "pending");

    let own = row.own_aggregate();
    let other = row.other_aggregate();
    // `(what this repeat declares, the count, the aggregate)`: `ChangedBlocksCount` is bounded
    // only by `range` min 0 and `Checksum` is optional
    // (`smithy_query(query="operation",operation="CompleteSnapshot")`), so every row here is a
    // request this operation accepts.
    let repeats: &[(&str, i32, Option<&str>)] = &[
        ("no aggregate and a count of zero", 0, None),
        ("no aggregate and the count written", 2, None),
        ("the aggregate the content produces", 2, Some(own.as_str())),
        (
            "an aggregate the content does not produce",
            2,
            Some(other.as_str()),
        ),
        ("a count one short", 1, Some(own.as_str())),
        ("a count far above the blocks written", 4_096, None),
    ];

    for (declared, count, aggregate) in repeats {
        let case = format!("{}: a repeat declaring {declared}", row.case);
        let again = complete(&router, &snapshot_id, *count, *aggregate).await;
        assert_reports_status(&case, &again, "pending");
    }

    // None of those repeats applied a second completion: the record is still the one the
    // accepted completion finalised, and its blocks are still served.
    assert_finalised_completed(&router, row.case, &snapshot_id).await;
}
