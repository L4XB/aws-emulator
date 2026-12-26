// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what this service's paginated reads make of a cursor a client sends.
//!
//! The rules under test:
//!
//! * a `Marker` names a POSITION in the listing's own order and is judged by the identifier
//!   grammar this service states for it — "begin with a letter; … only ASCII letters, digits,
//!   and hyphens; … not end with a hyphen or contain two consecutive hyphens" — so a value
//!   inside that grammar resumes the listing BEYOND the record it names ("the response
//!   includes only records beyond the marker", `DescribeReplicationGroups$Marker`) whether or
//!   not this service minted it, and a value outside it is refused HTTP 400
//!   `InvalidParameterValue` with that rule as its whole message: `The parameter Marker is
//!   not a valid identifier. …`;
//! * a `NextToken`, the cursor the newer reads carry, is opaque: only a token the service
//!   ITSELF issued resumes a listing, and any other — identifier-shaped or not — is refused
//!   HTTP 400 `InvalidParameterValue` with the same rule worded over the cursor's own prose
//!   subject: `Next Token specified is not a valid identifier. …`.
//!
//! Neither sentence carries anything from the request. That matters because the code is
//! shared with every other parameter rejection of these reads, which leaves the sentence as
//! the only thing a client can branch on to tell a malformed cursor from a page size it
//! cannot have; a message that echoed the value back would differ for every caller.
//!
//! The tables span what the rules generalise over: the operation and the cursor member it
//! publishes, each way a value can miss the identifier grammar, a value that satisfies it but
//! was never minted, and tokens in the codecs these reads mint their own cursors with. Each
//! rule carries its control — a cursor the service DID answer with resumes the listing it
//! came from, and an accepted position reports the records beyond it and not the one it
//! names.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts. The expected sentences are written out here on purpose: a test that built them
//! from the same helper the handlers read would pass whatever that helper said.

use crate::harness::{assert_refusal, params, settle_pending_changes, Emulator};

/// The awsQuery error code ElastiCache names a bad parameter value with — shared by every
/// parameter rejection of these reads, which is why the sentence is what a client branches
/// on.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// How the service refuses a `Marker` that names no position: the identifier rule over the
/// parameter itself.
const MARKER_RULE: &str = "The parameter Marker is not a valid identifier. Identifiers must \
                           begin with a letter; must contain only ASCII letters, digits, and \
                           hyphens; and must not end with a hyphen or contain two consecutive \
                           hyphens.";

/// How it refuses a `NextToken` it did not issue: the same rule over the cursor's own prose
/// subject.
const NEXT_TOKEN_RULE: &str = "Next Token specified is not a valid identifier. Identifiers must \
                               begin with a letter; must contain only ASCII letters, digits, \
                               and hyphens; and must not end with a hyphen or contain two \
                               consecutive hyphens.";

/// One paginated read: the operation, the cursor member it resumes from, the sentence that
/// member's refusal carries, and whatever the operation requires beside the cursor.
struct CursorRead {
    action: &'static str,
    cursor: &'static str,
    sentence: &'static str,
    required: &'static [(&'static str, &'static str)],
}

/// The reads the tables drive: both cursor members, reads over stored resources and over
/// published catalogs, and the one read whose cursor names a record of a catalog the request
/// itself selects (`DescribeCacheParameters`), so the sentence is shown to belong to the
/// cursor member rather than to one listing or one token codec.
const CURSOR_READS: &[CursorRead] = &[
    CursorRead {
        action: "DescribeReplicationGroups",
        cursor: "Marker",
        sentence: MARKER_RULE,
        required: &[],
    },
    CursorRead {
        action: "DescribeCacheClusters",
        cursor: "Marker",
        sentence: MARKER_RULE,
        required: &[],
    },
    CursorRead {
        action: "DescribeCacheEngineVersions",
        cursor: "Marker",
        sentence: MARKER_RULE,
        required: &[],
    },
    CursorRead {
        action: "DescribeSnapshots",
        cursor: "Marker",
        sentence: MARKER_RULE,
        required: &[],
    },
    CursorRead {
        action: "DescribeUsers",
        cursor: "Marker",
        sentence: MARKER_RULE,
        required: &[],
    },
    CursorRead {
        action: "DescribeCacheParameters",
        cursor: "Marker",
        sentence: MARKER_RULE,
        required: &[("CacheParameterGroupName", "default.redis7")],
    },
    CursorRead {
        action: "DescribeServerlessCaches",
        cursor: "NextToken",
        sentence: NEXT_TOKEN_RULE,
        required: &[],
    },
    CursorRead {
        action: "DescribeServerlessCacheSnapshots",
        cursor: "NextToken",
        sentence: NEXT_TOKEN_RULE,
        required: &[],
    },
];

/// The ways a cursor can name no position at all: each half of the identifier grammar in
/// turn, and a value carrying characters that grammar does not admit.
const MALFORMED_CURSORS: &[(&str, &str)] = &[
    ("two consecutive hyphens", "cursor--token-one"),
    ("a trailing hyphen", "cursor-token-"),
    ("a leading digit", "9cursor-token"),
    ("an underscore", "cursor_token"),
    ("padding and punctuation", "not/a+token=="),
];

/// Every paginated read refuses a cursor that names no position with the identifier rule for
/// its own cursor member, and interpolates nothing of the request into it.
#[tokio::test]
async fn a_malformed_cursor_is_refused_with_the_identifier_rule_for_its_member() {
    let emulator = Emulator::new();

    for read in CURSOR_READS {
        for (shape, cursor) in MALFORMED_CURSORS {
            let case = format!("{} / {} {cursor:?} ({shape})", read.action, read.cursor);
            let mut pairs = params(read.required);
            pairs.extend(params(&[(read.cursor, cursor)]));
            let refused = emulator.call(read.action, &pairs).await;
            assert_refusal(&case, &refused, 400, INVALID_PARAMETER_VALUE, read.sentence);
            // The sentence is the RULE, so the rejected value is nowhere in it: a client
            // branching on the message reads the same string whatever it sent.
            assert!(
                !refused.error_message().contains(cursor),
                "case {case}: the refusal must not echo the cursor back, got {:?}",
                refused.error_message()
            );
        }
    }
}

/// A `NextToken` is opaque, so one the service never issued is refused even when it is
/// identifier-shaped — the half of the rule that tells the two cursor members apart.
#[tokio::test]
async fn an_unissued_next_token_is_refused_whatever_form_it_has() {
    let emulator = Emulator::new();

    // The axis: a token satisfying the identifier grammar, one in the codec these reads mint
    // their own cursors with (hex of `cursor`), and one in the other codec of this service
    // (base64 of `cursor`) — none of them issued by this service.
    let unissued = [
        ("identifier-shaped", "cursor-token-never-issued"),
        ("hex of text", "637572736f72"),
        ("base64 of text", "Y3Vyc29y"),
    ];
    for read in CURSOR_READS.iter().filter(|read| read.cursor == "NextToken") {
        for (shape, token) in unissued {
            let case = format!("{} / NextToken {token:?} ({shape})", read.action);
            let refused = emulator
                .call(read.action, &params(&[("NextToken", token)]))
                .await;
            assert_refusal(&case, &refused, 400, INVALID_PARAMETER_VALUE, NEXT_TOKEN_RULE);
            assert!(
                !refused.error_message().contains(token),
                "case {case}: the refusal must not echo the token back, got {:?}",
                refused.error_message()
            );
        }
    }
}

/// The identifiers the positional table below stores, in the order this service keys them
/// by: one before the position a `Marker` names, the one it names, and one beyond it.
const BEFORE: &str = "alpha-position";
const AT: &str = "bravo-position";
const BEYOND: &str = "charlie-position";

/// Create the three users and the three replication groups the positional table reads.
async fn stand_up_positioned_records(emulator: &Emulator) {
    for id in [BEFORE, AT, BEYOND] {
        let created = emulator
            .call(
                "CreateUser",
                &params(&[
                    ("UserId", id),
                    ("UserName", id),
                    ("Engine", "redis"),
                    ("AccessString", "on ~* +@all"),
                    ("NoPasswordRequired", "true"),
                ]),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "setup {id}: CreateUser must answer 200, got {} {}",
            created.status, created.body
        );
        let created = emulator
            .call(
                "CreateReplicationGroup",
                &params(&[
                    ("ReplicationGroupId", id),
                    ("ReplicationGroupDescription", "a positioned group"),
                    ("Engine", "valkey"),
                    ("CacheNodeType", "cache.t3.micro"),
                    // This engine asks a create to state the setting rather than defaulting
                    // it, so the row says what it wants.
                    ("TransitEncryptionEnabled", "false"),
                ]),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "setup {id}: CreateReplicationGroup must answer 200, got {} {}",
            created.status, created.body
        );
    }
    settle_pending_changes(emulator);
}

/// A `Marker` inside the identifier grammar names a position: the records it reports are the
/// ones BEYOND it, and the record it names is not among them.
#[tokio::test]
async fn a_marker_inside_the_identifier_form_positions_the_listing() {
    let emulator = Emulator::new();
    stand_up_positioned_records(&emulator).await;

    // The axis: the read, and the element each reports its records' identifiers under. Both
    // are listings this service keys by one of its own identifiers, which is what a position
    // names.
    let reads = [
        ("DescribeUsers", "UserId"),
        ("DescribeReplicationGroups", "ReplicationGroupId"),
    ];
    for (action, element) in reads {
        let positioned = emulator.call(action, &params(&[("Marker", AT)])).await;
        assert_eq!(
            positioned.status, 200,
            "case {action}: a Marker inside the identifier form must be served, got {} {}",
            positioned.status, positioned.body
        );
        let reported = positioned.all(element);
        assert!(
            reported.contains(&BEYOND),
            "case {action}: the records beyond the position must be reported, got {reported:?}"
        );
        assert!(
            !reported.contains(&AT) && !reported.contains(&BEFORE),
            "case {action}: the position itself and the records before it are behind the \
             page, got {reported:?}"
        );
        for id in &reported {
            assert!(
                *id > AT,
                "case {action}: every reported record must sort beyond the position, got \
                 {id:?} in {reported:?}"
            );
        }

        // A position beyond every record it could name reports nothing at all, rather than
        // starting the listing over.
        let exhausted = emulator
            .call(action, &params(&[("Marker", "zulu-position")]))
            .await;
        assert_eq!(
            exhausted.status, 200,
            "case {action} / a position past the last record: must be served, got {} {}",
            exhausted.status, exhausted.body
        );
        assert!(
            exhausted.all(element).is_empty(),
            "case {action} / a position past the last record: nothing lies beyond it, got {:?}",
            exhausted.all(element)
        );
    }
}

/// The control for the `Marker` half: a cursor the service ANSWERED with resumes the listing
/// it came from, which is what makes a bounded page walkable.
#[tokio::test]
async fn a_marker_this_service_issued_resumes_the_listing() {
    let emulator = Emulator::new();

    // The published engine-version catalog holds more versions than the smallest page this
    // service serves, so the first page carries the cursor the next one resumes from.
    let first = emulator
        .call(
            "DescribeCacheEngineVersions",
            &params(&[("MaxRecords", "20")]),
        )
        .await;
    assert_eq!(
        first.status, 200,
        "the first page must be served, got {} {}",
        first.status, first.body
    );
    let issued = first
        .marker()
        .unwrap_or_else(|| panic!("a partial page carries a Marker, got {}", first.body))
        .to_string();
    let resumed = emulator
        .call(
            "DescribeCacheEngineVersions",
            &params(&[("MaxRecords", "20"), ("Marker", &issued)]),
        )
        .await;
    assert_eq!(
        resumed.status, 200,
        "case the issued Marker: the next page must be served, got {} {}",
        resumed.status, resumed.body
    );
    let first_page = first.all("EngineVersion");
    let next_page = resumed.all("EngineVersion");
    assert!(
        !next_page.is_empty() && next_page[0] != first_page[0],
        "case the issued Marker: the next page must continue the catalog, got {next_page:?} \
         after {first_page:?}"
    );
}

/// The control for the `NextToken` half, over resources the account HOLDS: the token one
/// page answered with resumes the listing at the record that page did not report.
#[tokio::test]
async fn a_next_token_this_service_issued_resumes_the_listing() {
    let emulator = Emulator::new();
    let cache = "cursor-rule-cache";
    let created = emulator
        .call(
            "CreateServerlessCache",
            &params(&[("ServerlessCacheName", cache), ("Engine", "valkey")]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: the cache create must answer 200, got {} {}",
        created.status, created.body
    );
    // Only a settled cache takes a snapshot, and no call of this service waits out the span
    // the clock owes one, so the suite makes the outstanding change due instead of racing it.
    settle_pending_changes(&emulator);

    let snapshots = ["cursor-rule-snapshot-one", "cursor-rule-snapshot-two"];
    for name in snapshots {
        let taken = emulator
            .call(
                "CreateServerlessCacheSnapshot",
                &params(&[
                    ("ServerlessCacheSnapshotName", name),
                    ("ServerlessCacheName", cache),
                ]),
            )
            .await;
        assert_eq!(
            taken.status, 200,
            "setup {name}: the snapshot must answer 200, got {} {}",
            taken.status, taken.body
        );
    }

    let first = emulator
        .call(
            "DescribeServerlessCacheSnapshots",
            &params(&[("MaxResults", "1")]),
        )
        .await;
    assert_eq!(
        first.status, 200,
        "the first page must be served, got {} {}",
        first.status, first.body
    );
    assert_eq!(
        first.all("ServerlessCacheSnapshotName"),
        vec![snapshots[0]],
        "the first page must hold the one record it asked for, got {}",
        first.body
    );
    let issued = first
        .text("NextToken")
        .unwrap_or_else(|| panic!("a partial page carries a NextToken, got {}", first.body))
        .to_string();
    let resumed = emulator
        .call(
            "DescribeServerlessCacheSnapshots",
            &params(&[("NextToken", &issued)]),
        )
        .await;
    assert_eq!(
        resumed.status, 200,
        "case the issued NextToken: the next page must be served, got {} {}",
        resumed.status, resumed.body
    );
    assert_eq!(
        resumed.all("ServerlessCacheSnapshotName"),
        vec![snapshots[1]],
        "case the issued NextToken: the next page must report the record the first did not, \
         got {}",
        resumed.body
    );
}
