// SPDX-License-Identifier: CC0-1.0

//! The parallel-`Scan` partition over DRAWN tables: any set of partition keys, holding any
//! number of rows each, divided into any number of segments.
//!
//! RULE: a parallel `Scan` divides the key space it walks into one block of PARTITIONS per
//! segment — "TotalSegments represents the total number of segments into which the Scan
//! operation will be divided ... Segment identifies an individual segment to be scanned by an
//! application worker" (`smithy_query(query="operation",operation="Scan")`, members
//! `TotalSegments` and `Segment`) — so for any `TotalSegments` the model admits
//! (`ScanTotalSegments`, range 1..1000000) the per-segment result sets are pairwise disjoint,
//! every row sharing a partition key is read by ONE segment, the segments in segment order
//! read exactly the unsegmented scan, the `ScannedCount`s of the segments sum to the rows the
//! table holds, and reading the same fan-out again answers the same rows. WHERE a given key
//! lands — which segment NUMBER reads it — is the service's own internal placement, which the
//! model does not state and no caller can derive, so no case here asserts a key's segment.
//!
//! The written suites beside this one read that rule over tables somebody wrote down:
//! partitions of EQUAL size over a handful of fan-outs (`scan_segment_partitions`), each
//! attribute type a key may be declared with and a 4096-way and million-way fan-out
//! (`scan_segment_key_types_and_fan_out`), and a worker paging its own segment
//! (`scan_parallel_paging_contract`). This one DRAWS the table instead: which of the key
//! values the pool holds it is seeded with, how many rows sit in each of those partitions —
//! independently, so a drawn table is UNEVEN, one partition holding several rows beside one
//! holding a single row — and how many segments the scan is divided into, including the
//! sequential scan and fan-outs wider than the table has partitions. The invariant is read
//! over compositions nobody wrote down, which is what a parallel-scan client depends on: a
//! division that is exhaustive as well as disjoint, whatever the table holds.
//!
//! The generator draws from a fixed seed, named in every case, so a failure is reproduced by
//! re-running the suite; the case count is bounded and nothing is written to disk.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{describe_when_active, emulator, ok};
// The reader of the keys a page reports, in the order it reported them, the partition
// component of one of them, and the typed value a key is written as are the ones the suites
// beside this one state for this test binary.
use crate::scan_segment_key_types_and_fan_out::typed;
use crate::scan_segment_partitions::{item_keys, partition_of};

/// One table the drawn cases are seeded into: the attribute type its partition key is
/// declared with, the member a value of that type is carried in on the wire
/// (`AttributeValue`), and the pool of key values a case draws its partitions from.
struct Drawn {
    case: &'static str,
    table: &'static str,
    wire: &'static str,
    pool: &'static [&'static str],
}

/// The tables every drawn case is read over — one per key type a drawn partition can be
/// addressed by, with pools spanning each type's own range of values.
const DRAWN: [Drawn; 2] = [
    Drawn {
        case: "string partition keys",
        table: "SegDrawnString",
        wire: "S",
        pool: &[
            "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf",
        ],
    },
    Drawn {
        case: "number partition keys",
        table: "SegDrawnNumber",
        wire: "N",
        pool: &["0", "-4.5", "17", "1024", "250000", "123456789", "-2"],
    },
];

/// The seed the cases below are drawn from, named in every case so a failure is reproduced by
/// re-running the suite. 32 bytes, as the generator's RNG takes.
const DRAWN_SEED: &str = "dynamodb-scan-segment-drawn-part";

/// How many tables are drawn: bounded, so the suite covers a spread of shapes without turning
/// into a long run.
const DRAWN_CASES: usize = 10;

/// The most partitions a drawn table holds — the pool is longer, so a case draws a SUBSET of
/// it and no two cases need hold the same keys.
const MAX_PARTITIONS: usize = 5;

/// The most rows a drawn partition holds. Drawn per partition, so a drawn table is uneven.
const MAX_ROWS: usize = 3;

/// The widest fan-out a drawn case divides the table into — above [`MAX_PARTITIONS`], so a
/// drawn division can have more blocks than the table has partitions, which leaves segments
/// with nothing of their own to read.
const MAX_TOTAL: usize = 9;

/// One drawn case: which key values of the pool the table holds (as positions in it), how
/// many rows sit in each of them, and how many segments the scan is divided into.
#[derive(Debug, Clone)]
struct Case {
    keys: Vec<usize>,
    rows: Vec<usize>,
    total: usize,
}

/// The drawn cases, generated up front from [`DRAWN_SEED`] so the async rows below drive them
/// rather than the generator.
///
/// The partitions are drawn as a SUBSEQUENCE of the pool, so a drawn table holds distinct keys
/// in any combination; the row counts are drawn independently of them, so the partitions of one
/// table differ in size; and the fan-out is drawn over the whole span from the sequential scan
/// to one wider than the table has partitions. Nothing is written to disk: failure persistence
/// is off and a case is a plain record.
fn drawn_cases(pool_size: usize) -> Vec<Case> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        DRAWN_SEED.len(),
        32,
        "seed {DRAWN_SEED:?}: the generator's seed is 32 bytes, got {}",
        DRAWN_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            // The case count is this function's own, which draws one value tree per case;
            // what this configuration contributes is that no failure is persisted to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, DRAWN_SEED.as_bytes()),
    );

    let strategy = (
        proptest::sample::subsequence((0..pool_size).collect::<Vec<usize>>(), 1..=MAX_PARTITIONS),
        proptest::collection::vec(1usize..=MAX_ROWS, MAX_PARTITIONS),
        1usize..=MAX_TOTAL,
    );
    (0..DRAWN_CASES)
        .map(|case| {
            let (keys, rows, total) = strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {DRAWN_SEED:?}: case {case} could not be generated: {error}")
                })
                .current();
            Case { keys, rows, total }
        })
        .collect()
}

impl Case {
    /// The partitions this case seeds, as `(key value, rows)` pairs read off `row`'s pool.
    fn partitions(&self, row: &Drawn) -> Vec<(&'static str, usize)> {
        self.keys
            .iter()
            .enumerate()
            .map(|(position, key)| {
                (
                    row.pool[*key],
                    self.rows.get(position).copied().unwrap_or(1),
                )
            })
            .collect()
    }

    /// How many rows this case seeds in total.
    fn total_rows(&self, row: &Drawn) -> usize {
        self.partitions(row).iter().map(|(_, rows)| rows).sum()
    }
}

/// Create both [`DRAWN`] tables. The creates are issued together and awaited afterwards, so
/// the suite waits out ONE clock-owed `CREATING` -> `ACTIVE` span rather than one per table.
async fn create_tables(router: &MultiServiceRouter) {
    for row in &DRAWN {
        ok(
            router,
            "CreateTable",
            json!({
                "TableName": row.table,
                "KeySchema": [
                    {"AttributeName": "pk", "KeyType": "HASH"},
                    {"AttributeName": "sk", "KeyType": "RANGE"},
                ],
                "AttributeDefinitions": [
                    {"AttributeName": "pk", "AttributeType": row.wire},
                    {"AttributeName": "sk", "AttributeType": "N"},
                ],
                "BillingMode": "PAY_PER_REQUEST",
            }),
        )
        .await;
    }
    for row in &DRAWN {
        describe_when_active(router, row.case, row.table).await;
    }
}

/// Seed one drawn case's rows into `row`'s table.
async fn seed_case(router: &MultiServiceRouter, row: &Drawn, case: &Case) {
    for (key, rows) in case.partitions(row) {
        for sort in 0..rows {
            let mut item = json!({"probe": {"S": format!("{key}-{sort}")}});
            item["pk"] = typed(row.wire, key);
            item["sk"] = json!({"N": sort.to_string()});
            ok(
                router,
                "PutItem",
                json!({"TableName": row.table, "Item": item}),
            )
            .await;
        }
    }
}

/// Take every row of `row`'s table out again, so the next drawn case finds it empty. The keys
/// are the ones an unsegmented scan reports, which is what the table actually holds.
async fn empty_table(router: &MultiServiceRouter, row: &Drawn) {
    let page = ok(router, "Scan", json!({"TableName": row.table})).await;
    for item in page["Items"].as_array().cloned().unwrap_or_default() {
        ok(
            router,
            "DeleteItem",
            json!({
                "TableName": row.table,
                "Key": {"pk": item["pk"].clone(), "sk": item["sk"].clone()},
            }),
        )
        .await;
    }
}

/// What one sweep of a fan-out read: the keys each segment answered, in segment order, and
/// what the segments reported having evaluated in total.
struct Swept {
    by_segment: Vec<Vec<String>>,
    scanned: usize,
}

impl Swept {
    /// The keys the segments answered, concatenated in segment order.
    fn concatenated(&self) -> Vec<String> {
        self.by_segment.iter().flatten().cloned().collect()
    }
}

/// Read every segment of a `total`-way fan-out over `row`'s table, asserting what one page
/// answers on its own: with no filter, `Count` and `ScannedCount` are both that segment's own
/// share.
async fn sweep(router: &MultiServiceRouter, case: &str, row: &Drawn, total: usize) -> Swept {
    let mut swept = Swept {
        by_segment: Vec::with_capacity(total),
        scanned: 0,
    };
    for segment in 0..total {
        let page = ok(
            router,
            "Scan",
            json!({"TableName": row.table, "Segment": segment, "TotalSegments": total}),
        )
        .await;
        let keys = item_keys(&page, row.wire);
        assert_eq!(
            (page["Count"].clone(), page["ScannedCount"].clone()),
            (json!(keys.len()), json!(keys.len())),
            "case {case} segment {segment}: with no filter both counts are this segment's own \
             share of {} row(s), got {page}",
            keys.len()
        );
        swept.scanned += keys.len();
        swept.by_segment.push(keys);
    }
    swept
}

#[tokio::test]
async fn a_drawn_table_is_partitioned_by_whatever_fan_out_is_drawn_for_it() {
    let router = emulator();
    create_tables(&router).await;

    for row in &DRAWN {
        for (index, drawn) in drawn_cases(row.pool.len()).into_iter().enumerate() {
            let case = format!(
                "seed {DRAWN_SEED:?} case {index} over {:?}: partitions {:?} in {} segment(s)",
                row.case,
                drawn.partitions(row),
                drawn.total
            );
            seed_case(&router, row, &drawn).await;

            // What the table holds, read the way a client with no fan-out reads it: the
            // yardstick the segments together have to equal.
            let walk = item_keys(
                &ok(&router, "Scan", json!({"TableName": row.table})).await,
                row.wire,
            );
            assert_eq!(
                walk.len(),
                drawn.total_rows(row),
                "case {case}: the unsegmented scan reads every seeded row, got {walk:?}"
            );

            let swept = sweep(&router, &case, row, drawn.total).await;
            let concatenated = swept.concatenated();

            // Disjoint: no row is read by two segments.
            let distinct: BTreeSet<&String> = concatenated.iter().collect();
            assert_eq!(
                distinct.len(),
                concatenated.len(),
                "case {case}: no row is read by two segments, got {concatenated:?}"
            );
            // Exhaustive: the segments in segment order read exactly the unsegmented scan —
            // the division is of the KEY SPACE the walk is laid out in, so a segment reads a
            // run of that walk.
            assert_eq!(
                concatenated, walk,
                "case {case}: the segments in segment order read exactly the unsegmented \
                 scan, got {concatenated:?} against {walk:?}"
            );
            assert_eq!(
                swept.scanned,
                drawn.total_rows(row),
                "case {case}: the segments together evaluate every row exactly once, got {} \
                 across {:?}",
                swept.scanned,
                swept
                    .by_segment
                    .iter()
                    .map(Vec::len)
                    .collect::<Vec<usize>>()
            );
            // Whole partitions: every row sharing a partition key is read by ONE segment,
            // however many rows that partition holds beside its neighbours.
            let mut owners: BTreeMap<String, usize> = BTreeMap::new();
            for (segment, keys) in swept.by_segment.iter().enumerate() {
                for key in keys {
                    let partition = partition_of(key);
                    let owner = *owners.entry(partition.clone()).or_insert(segment);
                    assert_eq!(
                        owner, segment,
                        "case {case}: every row of partition {partition:?} is read by ONE \
                         segment, but {owner} and {segment} both read it"
                    );
                }
            }
            assert_eq!(
                owners.len(),
                drawn.partitions(row).len(),
                "case {case}: every partition is read by some segment, got {owners:?}"
            );
            // Stable: the same fan-out read again answers the same rows in the same segments,
            // because a segment's share follows the key values alone.
            let again = sweep(&router, &case, row, drawn.total).await;
            assert_eq!(
                again.by_segment, swept.by_segment,
                "case {case}: the fan-out read again answers the same rows in the same \
                 segments, got {:?} against {:?}",
                again.by_segment, swept.by_segment
            );

            empty_table(&router, row).await;
        }
    }
}
