// SPDX-License-Identifier: CC0-1.0

//! What a write OWES when several replication rules cover it: one copy per destination, all
//! of them made by the write, and ONE asynchronous span for the whole fan-out.
//!
//! "Amazon S3 can replicate objects to one or more destination buckets"
//! (`smithy_query(query="doc",shape="PutBucketReplication")`), which a configuration asks for
//! by carrying several rules whose filters select the same keys and whose `Destination`s
//! differ: `Priority` orders rules only "whenever two or more replication rules conflict"
//! (`smithy_query(query="doc",shape="ReplicationRule",member="Priority")`), so rules naming
//! DIFFERENT destinations each make their own copy rather than one winning over the others.
//!
//! The rule under test, which is what a client's wait for a replicated write depends on:
//!
//! > Every copy a bucket's configuration calls for is made by the write that records the
//! > version, so the replica is readable at each destination its rules name from the moment
//! > the write is answered — on the FIRST read, with no retry — and the version's
//! > `ReplicationStatus` (`GetObjectOutput$ReplicationStatus`) settles at ONE due instant,
//! > one asynchronous span past that write, however many rules covered it: reading it reports
//! > `PENDING` strictly before that instant and the settled outcome from it on, so the first
//! > read taken once the span is due reports the outcome and nothing is owed a second span.
//!
//! The rows differ along what the rule generalises over: HOW MANY rules cover one key (one
//! destination, two, three, five), the bytes the write carries, and a key no rule selects at
//! all, which is copied nowhere and reports no status. The clock half is asserted over a table
//! of reading instants through the store's own pure reading of a settled replication, so no
//! row waits a fixed span or asserts how long one took; the wire half waits for the settled
//! CONDITION ([`super::replication_settling`]).
//!
//! What a configuration of DISJOINT prefixes routes is [`super::replication_prefix_routing`]'s
//! rule, and the readiness of the role a configuration names is pinned on the assembled
//! emulator by the router suite `zzz_probe_replication_provisioning`; this suite states the
//! fan-out and the settling of one write.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_s3_amazons3::state::{
    ObjectReplication, REPLICATION_SETTLES_AFTER, REPLICATION_STATUS_COMPLETED,
    REPLICATION_STATUS_FAILED, REPLICATION_STATUS_PENDING, REPLICATION_STATUS_REPLICA,
};

use super::bucket_lifecycle::{router, send, send_bytes};
use super::bucket_replication::versioned_bucket;
use super::object_and_tagging_roundtrip::text;
use super::replication_settling::settled_replication_status;

/// "The Amazon Resource Name (ARN) of the Identity and Access Management (IAM) role that
/// Amazon S3 assumes when replicating objects" (`ReplicationConfiguration$Role`). This suite
/// mounts S3 alone, so no IAM answers about it and nothing is withheld.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/s3-fan-out-role";

/// The `x-amz-replication-status` header both halves of a replication are read through.
const STATUS_HEADER: &str = "x-amz-replication-status";

/// The version id header a versioned write and a replica of it report.
const VERSION_HEADER: &str = "x-amz-version-id";

/// The prefix every rule of a row filters on, and so the keys the fan-out covers.
const FEED_PREFIX: &str = "feed/";

/// A key outside that prefix: no rule selects it, so it is copied nowhere.
const UNSELECTED_KEY: &str = "ledger/first.txt";

/// One V2 `<Rule>` of a fan-out: the same `Filter` `Prefix` every rule of the row carries, a
/// `Priority` of its own, and the destination bucket this rule copies to.
///
/// "When you add the Filter element in the configuration, you must also add the following
/// elements: DeleteMarkerReplication, Status, and Priority" (`PutBucketReplication`'s own
/// documentation), so every rule names all three.
fn fan_out_rule(index: usize, destination: &str) -> String {
    format!(
        "<Rule><ID>feed-{index}</ID><Priority>{index}</Priority>\
         <Filter><Prefix>{FEED_PREFIX}</Prefix></Filter><Status>Enabled</Status>\
         <DeleteMarkerReplication><Status>Disabled</Status></DeleteMarkerReplication>\
         <Destination><Bucket>arn:aws:s3:::{destination}</Bucket></Destination></Rule>"
    )
}

/// One row of the fan-out table: how many destinations the one key is copied into, and the
/// bytes the write carries.
struct FanOut {
    case: &'static str,
    destinations: usize,
    key: &'static str,
    body: &'static [u8],
}

/// The rows: a single destination, a pair, three, and five — the same rule stated over a
/// fan-out that grows — each writing bytes of its own, including an empty body and bytes that
/// are not text.
const FAN_OUTS: [FanOut; 4] = [
    FanOut {
        case: "one rule covering the key",
        destinations: 1,
        key: "feed/first.txt",
        body: b"the only copy this configuration calls for",
    },
    FanOut {
        case: "two rules covering the key",
        destinations: 2,
        key: "feed/second.bin",
        body: &[0u8, 255, 7, 0, 255],
    },
    FanOut {
        case: "three rules covering the key",
        destinations: 3,
        key: "feed/nested/third.txt",
        body: b"",
    },
    FanOut {
        case: "five rules covering the key",
        destinations: 5,
        key: "feed/fifth.txt",
        body: b"the bytes every one of the five destinations must hold",
    },
];

/// The source bucket of every row.
const SOURCE: &str = "fan-out-source";

/// The destination bucket a rule at `index` names.
fn destination_of(index: usize) -> String {
    format!("fan-out-destination-{index}")
}

#[tokio::test]
async fn every_rule_that_covers_a_write_has_its_copy_made_by_that_write() {
    for row in FAN_OUTS {
        let case = row.case;
        let router = router();
        versioned_bucket(&router, SOURCE).await;
        let destinations: Vec<String> = (0..row.destinations).map(destination_of).collect();
        for destination in &destinations {
            versioned_bucket(&router, destination).await;
        }

        let rules: String = destinations
            .iter()
            .enumerate()
            .map(|(index, destination)| fan_out_rule(index, destination))
            .collect();
        let configured = send(
            &router,
            "PUT",
            &format!("/{SOURCE}?replication"),
            &[],
            &format!(
                "<ReplicationConfiguration><Role>{ROLE_ARN}</Role>{rules}\
                 </ReplicationConfiguration>"
            ),
        )
        .await;
        assert_eq!(
            configured.status,
            200,
            "case {case:?}: the configuration must be accepted, got {} with {:?}",
            configured.status,
            text(&configured)
        );

        let written = send_bytes(
            &router,
            "PUT",
            &format!("/{SOURCE}/{}", row.key),
            &[("content-type", "application/octet-stream")],
            row.body,
        )
        .await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: the write of {:?} must be accepted, got {} with {:?}",
            row.key,
            written.status,
            text(&written)
        );
        let version = written.header(VERSION_HEADER).unwrap_or_else(|| {
            panic!(
                "case {case:?}: a versioned write of {:?} must report a version id, got headers \
                 {:?}",
                row.key, written.headers
            )
        });

        // Every destination holds the copy on the FIRST read after the write: the copies are
        // made by the write, so none of them is something a client has to look for twice.
        for destination in &destinations {
            let replica = send(
                &router,
                "GET",
                &format!("/{destination}/{}", row.key),
                &[],
                "",
            )
            .await;
            assert_eq!(
                replica.status,
                200,
                "case {case:?}: expected {:?} in {destination:?} on the first read after the \
                 write, got {} with {:?}",
                row.key,
                replica.status,
                text(&replica)
            );
            assert_eq!(
                replica.body.as_ref(),
                row.body,
                "case {case:?}: expected the copy in {destination:?} to carry the source's \
                 bytes, got {:?}",
                replica.body
            );
            assert_eq!(
                replica.header(STATUS_HEADER).as_deref(),
                Some(REPLICATION_STATUS_REPLICA),
                "case {case:?}: expected the copy in {destination:?} to report \
                 {REPLICATION_STATUS_REPLICA:?}, got {:?}",
                replica.header(STATUS_HEADER)
            );
            assert_eq!(
                replica.header(VERSION_HEADER).as_deref(),
                Some(version.as_str()),
                "case {case:?}: expected the copy in {destination:?} under the source's version \
                 id {version:?}, got {:?}",
                replica.header(VERSION_HEADER)
            );
        }

        // And the source version settles ONCE for the whole fan-out, on the outcome of copies
        // that were all made.
        let settled = settled_replication_status(
            || async {
                send(&router, "HEAD", &format!("/{SOURCE}/{}", row.key), &[], "")
                    .await
                    .header(STATUS_HEADER)
            },
            &format!("case {case:?}: the source version of {:?}", row.key),
        )
        .await;
        assert_eq!(
            settled, REPLICATION_STATUS_COMPLETED,
            "case {case:?}: expected the fan-out of {:?} to {} destinations to settle on \
             {REPLICATION_STATUS_COMPLETED:?}, got {settled:?}",
            row.key, row.destinations
        );

        // A key no rule selects is copied nowhere, whatever the fan-out the covered keys get,
        // and its version reports no replication at all.
        let unselected = send_bytes(
            &router,
            "PUT",
            &format!("/{SOURCE}/{UNSELECTED_KEY}"),
            &[("content-type", "application/octet-stream")],
            b"outside every rule's filter",
        )
        .await;
        assert_eq!(
            unselected.status,
            200,
            "case {case:?}: the write of {UNSELECTED_KEY:?} must be accepted, got {} with {:?}",
            unselected.status,
            text(&unselected)
        );
        let source = send(
            &router,
            "HEAD",
            &format!("/{SOURCE}/{UNSELECTED_KEY}"),
            &[],
            "",
        )
        .await;
        assert_eq!(
            source.header(STATUS_HEADER),
            None,
            "case {case:?}: expected {UNSELECTED_KEY:?} to report no replication status, got {:?}",
            source.header(STATUS_HEADER)
        );
        for destination in &destinations {
            let absent = send(
                &router,
                "GET",
                &format!("/{destination}/{UNSELECTED_KEY}"),
                &[],
                "",
            )
            .await;
            assert_eq!(
                absent.status,
                404,
                "case {case:?}: expected {UNSELECTED_KEY:?} to be absent from {destination:?}, \
                 got {} with {:?}",
                absent.status,
                text(&absent)
            );
        }
    }
}

/// One row of the settling table: how far past the write the version is read, and the status
/// that read reports.
struct Reading {
    case: &'static str,
    /// How long after the write the read is taken. `None` is a read taken at the write's own
    /// instant.
    after: Option<Duration>,
    reports: &'static str,
}

/// The rows span the reading instants the step at the due instant divides: the write itself,
/// inside the span, the last instant before it is due, the due instant exactly, and well past
/// it — the span this crate owes and one instant either side of it.
fn readings() -> Vec<Reading> {
    vec![
        Reading {
            case: "a read at the write's own instant",
            after: None,
            reports: REPLICATION_STATUS_PENDING,
        },
        Reading {
            case: "a read inside the span",
            after: Some(Duration::from_millis(1)),
            reports: REPLICATION_STATUS_PENDING,
        },
        Reading {
            case: "a read one nanosecond before the span is due",
            after: Some(REPLICATION_SETTLES_AFTER - Duration::from_nanos(1)),
            reports: REPLICATION_STATUS_PENDING,
        },
        Reading {
            case: "the first read taken once the span is due",
            after: Some(REPLICATION_SETTLES_AFTER),
            reports: REPLICATION_STATUS_COMPLETED,
        },
        Reading {
            case: "a read an hour past the span",
            after: Some(REPLICATION_SETTLES_AFTER + Duration::from_secs(3_600)),
            reports: REPLICATION_STATUS_COMPLETED,
        },
    ]
}

#[test]
fn a_settled_replication_is_reported_to_the_first_read_once_its_one_span_is_due() {
    let written = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let record = ObjectReplication::source(REPLICATION_STATUS_COMPLETED, written);

    for reading in readings() {
        let case = reading.case;
        let at = match reading.after {
            Some(span) => written + span,
            None => written,
        };
        assert_eq!(
            record.status_at(at),
            reading.reports,
            "case {case:?}: expected {:?} at {at:?}, got {:?}",
            reading.reports,
            record.status_at(at)
        );
    }

    // The same step for the other outcome a settled replication reports, so neither is
    // reported before it is due nor withheld after.
    let failed = ObjectReplication::source(REPLICATION_STATUS_FAILED, written);
    assert_eq!(
        failed.status_at(written),
        REPLICATION_STATUS_PENDING,
        "case \"a failed replication read inside its span\": expected \
         {REPLICATION_STATUS_PENDING:?}, got {:?}",
        failed.status_at(written)
    );
    assert_eq!(
        failed.status_at(written + REPLICATION_SETTLES_AFTER),
        REPLICATION_STATUS_FAILED,
        "case \"a failed replication read once due\": expected {REPLICATION_STATUS_FAILED:?}, \
         got {:?}",
        failed.status_at(written + REPLICATION_SETTLES_AFTER)
    );

    // And the COPY is finished from the instant it exists — "the object in the destination
    // bucket is a replica" (`HeadObjectOutput$ReplicationStatus`) — so a reader of a
    // destination never waits for one.
    let replica = ObjectReplication::replica(written);
    assert_eq!(
        replica.status_at(written),
        REPLICATION_STATUS_REPLICA,
        "case \"a replica read at the instant it is stored\": expected \
         {REPLICATION_STATUS_REPLICA:?}, got {:?}",
        replica.status_at(written)
    );
}
