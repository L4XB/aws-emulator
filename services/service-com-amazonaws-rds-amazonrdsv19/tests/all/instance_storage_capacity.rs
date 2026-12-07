// SPDX-License-Identifier: CC0-1.0

//! THE STORAGE A DB INSTANCE HAS, driven through the engine endpoint it publishes.
//!
//! THE RULE: `AllocatedStorage` is the storage a DB instance HAS — "the amount of storage in
//! gibibytes (GiB) to allocate for the DB instance" — so a client's writes fill that storage and
//! no more, and whatever moves the member gives the instance's databases the room it bought,
//! whether a `ModifyDBInstance` asked for it or Amazon RDS raised it by itself under
//! `MaxAllocatedStorage`. One quantity, which is what makes the published autoscaling condition
//! reachable: free space under a tenth of the allocated storage is a condition a client arrives
//! at by filling its database, it is a condition the client can SEE on the instance's own
//! `FreeStorageSpace` series, and the write that had nowhere to go is served once the storage
//! grows.
//!
//! The suite drives that through a real session on the instance's endpoint: the rows are written
//! by the engine behind it, the storage is that engine's own measurement, and what the instance
//! has is read back through `DescribeDBInstances` and through the series a client watches. The two
//! tests span what the rule generalises over — WHICH call moved the member (the raise Amazon RDS
//! makes itself, and a client's own `ModifyDBInstance`) and how full the instance is at each step
//! (empty, past the published threshold, and with room again on the storage the move bought) —
//! rather than one recorded request; a storage that were a constant of this process would fail
//! every one of those steps. The published five-minute window a raise waits out is handed to the
//! service's own decision at an instant of this suite's choosing, because no test may wait it out,
//! and each instance is filled in mebibyte-sized batches so the suite's own footprint stays small.

use crate::db_instance_engine_endpoint::{
    wire_login, Refusal, Session, Wire, DATABASE, MASTER_PASSWORD, MASTER_USER,
};
use crate::db_instances::{call, expect_ok, text, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::serverless_v2_capacity::{cloudwatch_call, emulator};
use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

/// The emulator every test here drives: Amazon RDS and CloudWatch on one engine, because the
/// storage an instance has left is published as a series of that service's own metric store.
type Emulator = (MultiServiceRouter, ::std::sync::Arc<::engine::InMemoryEngine>);

/// How many rows one batch of a fill writes. The statement draws them from the server's own
/// `generate_series` and gives each one a payload from `repeat`, so filling an instance sends one
/// short statement per batch rather than megabytes. Small beside any instance's storage, so a
/// fill ends with the instance nearly full rather than one batch short of it.
const ROWS_PER_BATCH: i64 = 16;

/// How wide one of those rows is, in characters.
const ROW_WIDTH: usize = 4_000;

/// How many batches one fill writes before this suite gives up on the instance ever running out
/// of room: more than the 64 MiB one database of this process's engine may grow to, so a fill
/// that never fills is a failure of the rule and not of this bound.
const MOST_BATCHES_ONE_FILL_WRITES: i64 = 1_200;

/// The SQLSTATE PostgreSQL reports a write it could find no room for under: its `disk_full`
/// condition, which is what a client branches on to tell "the instance is out of storage" from
/// every other refusal.
const DISK_FULL_SQLSTATE: &str = "53100";

/// Create a DB instance with `allocated` GiB of storage that may grow to `max`, wait until it
/// reports `available`, and answer the endpoint it published.
async fn available_instance(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    allocated: i32,
    max: i32,
) -> (String, u16) {
    let request: [(&str, String); 8] = [
        ("DBInstanceIdentifier", identifier.to_string()),
        ("Engine", "postgres".to_string()),
        ("DBInstanceClass", "db.t4g.micro".to_string()),
        ("AllocatedStorage", allocated.to_string()),
        ("MaxAllocatedStorage", max.to_string()),
        ("MasterUsername", MASTER_USER.to_string()),
        ("MasterUserPassword", MASTER_PASSWORD.to_string()),
        ("DBName", DATABASE.to_string()),
    ];
    expect_ok(case, call(router, "CreateDBInstance", &request).await);
    let read = [("DBInstanceIdentifier", identifier)];
    let (body, _polls) = poll_until(
        case,
        "the instance",
        || call(router, "DescribeDBInstances", &read),
        |status, body| status == 200 && text(body, "DBInstanceStatus") == "available",
    )
    .await;
    let port: u16 = text(&body, "Port")
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: expected the port the engine listens on"));
    (text(&body, "Address"), port)
}

/// The `AllocatedStorage` the instance reports now.
async fn reported_storage(router: &MultiServiceRouter, case: &str, identifier: &str) -> String {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", identifier)],
        )
        .await,
    );
    text(&body, "AllocatedStorage")
}

/// The statement that writes the `batch`-th batch of rows into `table`.
///
/// Written the way a client generating rows writes it: the series the rows are drawn from and
/// the payload each of them carries are the server's own `generate_series` and `repeat`, so the
/// test sends one short statement rather than megabytes.
///
/// Kept as a value rather than run here, so the very statement an instance with no room left
/// refused is the statement run again once its storage has grown.
fn one_batch_of_rows(table: &str, batch: i64) -> String {
    let first = batch * ROWS_PER_BATCH + 1;
    let last = first + ROWS_PER_BATCH - 1;
    format!(
        "INSERT INTO {table} (id, pad) \
         SELECT *, repeat('x', {ROW_WIDTH}) FROM generate_series({first}, {last})"
    )
}

/// What the SERVICE observes about the DB instance `identifier`: the storage it has and what it
/// is using of it, as the pass that decides storage autoscaling reads it.
fn observed_storage(
    engine: &::std::sync::Arc<::engine::InMemoryEngine>,
    case: &str,
    identifier: &str,
) -> st::storage_autoscaling::ObservedStorage {
    let state = st::service_state(&**engine).expect("this service's store");
    let store = state.lock();
    store
        .observed_storage(REGION)
        .into_iter()
        .find(|instance| instance.key == (REGION.to_string(), identifier.to_string()))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the service must observe the storage of an instance that keeps \
                 autoscaling on"
            )
        })
}

/// Write batch after batch into a fresh table until the instance is past the published
/// low-storage condition AND one of those writes has been refused for want of room, and answer
/// the statement that was refused with the refusal itself.
///
/// The condition is read off the SERVICE's own observation rather than off a byte count of this
/// test's, so what ends the fill is the state the service acts on. Only a refusal under the
/// disk-full condition counts as the write that had nowhere to go, and a refusal while the
/// instance still has room does not end the fill: the next batch is written instead, so a fill is
/// not ended by anything but the instance being full.
async fn fill_until_full(
    engine: &::std::sync::Arc<::engine::InMemoryEngine>,
    case: &str,
    session: &mut Session,
    identifier: &str,
    table: &str,
) -> (String, Refusal) {
    session
        .run(
            case,
            &format!("CREATE TABLE {table} (id integer PRIMARY KEY, pad text NOT NULL)"),
        )
        .await;
    let mut refused: Option<(String, Refusal)> = None;
    let mut last: Option<Refusal> = None;
    for batch in 0..MOST_BATCHES_ONE_FILL_WRITES {
        let statement = one_batch_of_rows(table, batch);
        if let Err(refusal) = session.query(&statement).await {
            if refusal.code == DISK_FULL_SQLSTATE {
                refused = Some((statement, refusal));
            } else {
                last = Some(refusal);
            }
        }
        let observed = observed_storage(engine, case, identifier);
        if st::storage_autoscaling::is_low_on_storage(observed.allocated, observed.used_bytes) {
            if let Some(refused) = refused {
                return refused;
            }
        }
    }
    let observed = observed_storage(engine, case, identifier);
    panic!(
        "case {case:?}: an instance's storage is finite, so a client writing \
         {MOST_BATCHES_ONE_FILL_WRITES} batches into it must both fill it and have a write \
         refused under the disk-full condition — the instance reports {} GiB with {} bytes of \
         it in use, free share {}, and the last refusal that was not the disk-full condition \
         was {last:?}",
        observed.allocated,
        observed.used_bytes,
        st::storage_autoscaling::free_storage_share(observed.allocated, observed.used_bytes)
    );
}

/// How many rows `table` holds, as the engine answers it.
async fn rows_held(case: &str, session: &mut Session, table: &str) -> i64 {
    let count = session
        .value(case, &format!("SELECT count(*) FROM {table}"))
        .await;
    count.parse().unwrap_or_else(|error| {
        panic!("case {case:?}: expected a row count, got {error} for {count:?}")
    })
}

/// RULE: a client that fills its database crosses the published low-storage condition, the raise
/// Amazon RDS then owes it is written with no `ModifyDBInstance` call at all, and the write that
/// had nowhere to go is served on the storage the raise bought.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn filling_the_storage_crosses_the_threshold_and_the_raise_serves_the_refused_write() {
    let (router, engine): Emulator = emulator();
    let case = "an instance a client filled to its storage";
    let identifier = "emu-storcap-raised";
    // The smallest allocation Amazon RDS provisions for this engine, so the fill that crosses the
    // published threshold is the smallest one that can: the rule is about the allocation, not
    // about its size.
    let allocated: i32 = 5;
    let max: i32 = 100;
    let (address, port) = available_instance(&router, case, identifier, allocated, max).await;
    let mut session = wire_login(case, Wire::Postgres, &address, port, DATABASE).await;
    let (refused, refusal) = fill_until_full(&engine, case, &mut session, identifier, "fill").await;
    let held_before = rows_held(case, &mut session, "fill").await;

    // What the client was told when the instance had no room for its write: PostgreSQL's own
    // condition and sentence for a write the server could find no space for, so a client reading
    // it branches on "the instance is out of storage" rather than on an internal failure.
    assert_eq!(
        (refusal.code.as_str(), refusal.message.as_str()),
        (DISK_FULL_SQLSTATE, st::data_plane::sql_engine::NO_SPACE_LEFT),
        "case {case:?}: expected the disk-full condition, got {refusal:?}"
    );

    // The condition, as the SERVICE itself observes it rather than as this test computes it: the
    // instance is past the published threshold because its own client filled it.
    let observed = observed_storage(&engine, case, identifier);
    assert!(
        st::storage_autoscaling::is_low_on_storage(observed.allocated, observed.used_bytes),
        "case {case:?}: a client filled the instance's {allocated} GiB, so less than a tenth of \
         it is free — got a free share of {}",
        st::storage_autoscaling::free_storage_share(observed.allocated, observed.used_bytes)
    );

    // The raise waits out the published window, so the decision is driven at two instants of
    // this suite's own: nothing is owed when the condition has just begun, and the raise is owed
    // once it has lasted.
    let started = ::std::time::Instant::now();
    let (before, after) = {
        let state = st::service_state(&*engine).expect("this service's store");
        let mut store = state.lock();
        let stored = |store: &st::ComAmazonawsRdsAmazonrdsv19State| {
            store
                .db_instances
                .get(&(REGION.to_string(), identifier.to_string()))
                .and_then(|instance| instance.allocated_storage)
                .unwrap_or_default()
        };
        store.apply_storage_autoscaling(REGION, ::std::slice::from_ref(&observed), started);
        let before = stored(&store);
        store.apply_storage_autoscaling(
            REGION,
            ::std::slice::from_ref(&observed),
            started + st::storage_autoscaling::LOW_STORAGE_WINDOW,
        );
        (before, stored(&store))
    };
    assert_eq!(
        before, allocated,
        "case {case:?}: the window has not passed, so the storage is still what the create asked \
         for"
    );
    assert!(
        after > allocated && after <= max,
        "case {case:?}: expected the storage raised past {allocated} GiB and inside the {max} \
         GiB limit, got {after}"
    );
    let reported = reported_storage(&router, case, identifier).await;
    assert_eq!(
        reported,
        after.to_string(),
        "case {case:?}: expected the raised storage to be reported, got {reported}"
    );

    // And the whole point of the raise: the very write the instance had no room for is served
    // now, and its rows are there.
    session.query(&refused).await.unwrap_or_else(|refusal| {
        panic!(
            "case {case:?}: the write refused for want of storage must be served once the storage \
             was raised to {after} GiB, got {refusal:?}"
        )
    });
    let held_after = rows_held(case, &mut session, "fill").await;
    assert_eq!(
        held_after,
        held_before + ROWS_PER_BATCH,
        "case {case:?}: expected the batch that was refused to be held too, so {} rows, got \
         {held_after}",
        held_before + ROWS_PER_BATCH
    );
    // The raise bought REAL room, which is what makes the storage a function of the allocation:
    // the instance that was past the published threshold on {allocated} GiB has space again on
    // {after} GiB, holding the very rows it held before. An instance whose storage were a
    // constant of this process would still be full.
    let grown = observed_storage(&engine, case, identifier);
    assert!(
        !st::storage_autoscaling::is_low_on_storage(grown.allocated, grown.used_bytes),
        "case {case:?}: expected room again on {after} GiB holding the same {held_after} rows, \
         got a free share of {}",
        st::storage_autoscaling::free_storage_share(grown.allocated, grown.used_bytes)
    );
}

/// How wide a window a read of the free-storage series asks for, in seconds: generous at both
/// ends, because the series opens with datapoints stamped before the instance became available
/// and an advance of the emulator's clock stamps the ones it makes due ahead of the wall clock.
const READ_WINDOW_SECS: f64 = 10_800.0;

/// How long a wait for a free-storage datapoint may take. Generous beside the publisher's own
/// wake-up span: what is waited for is the datapoint, never a span.
const DATAPOINT_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(60);

/// The gap between two reads of the same series while waiting.
const LOOK_AGAIN: ::std::time::Duration = ::std::time::Duration::from_millis(100);

/// One gibibyte in bytes, the unit `AllocatedStorage` counts in.
const BYTES_PER_GIB: f64 = 1_073_741_824.0;

/// The free-storage datapoints of the DB instance `identifier` as `(Timestamp, Minimum, Unit)`,
/// oldest first.
async fn free_storage_datapoints(
    router: &MultiServiceRouter,
    identifier: &str,
) -> Vec<(f64, f64, String)> {
    let now = ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map(|since| since.as_secs_f64())
        .unwrap_or_default();
    let (status, body) = cloudwatch_call(
        router,
        "GetMetricStatistics",
        &::serde_json::json!({
            "Namespace": st::instance_metrics::METRIC_NAMESPACE,
            "MetricName": st::instance_metrics::FREE_STORAGE_SPACE_METRIC,
            "Dimensions": [{
                "Name": st::instance_metrics::DB_INSTANCE_IDENTIFIER_DIMENSION,
                "Value": identifier,
            }],
            "StartTime": now - READ_WINDOW_SECS,
            "EndTime": now + READ_WINDOW_SECS,
            "Period": 60,
            "Statistics": ["Minimum"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "GetMetricStatistics for {identifier}: expected HTTP 200, got {status} with {body}"
    );
    let mut points: Vec<(f64, f64, String)> = body["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|point| {
            (
                point["Timestamp"].as_f64().unwrap_or_default(),
                point["Minimum"].as_f64().unwrap_or_default(),
                point["Unit"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    points.sort_by(|left, right| left.0.total_cmp(&right.0));
    points
}

/// The newest stamp the free-storage series of `identifier` carries, or zero for a series nothing
/// has published into yet.
///
/// What a test takes BEFORE it waits for the next datapoint: a datapoint the publisher wrote
/// while the test was still writing rows is older than this, so waiting for one stamped later is
/// waiting for an observation of the state the test has finished making.
async fn newest_stamp(router: &MultiServiceRouter, identifier: &str) -> f64 {
    free_storage_datapoints(router, identifier)
        .await
        .last()
        .map_or(0.0, |point| point.0)
}

/// Wait until the free-storage series of `identifier` carries a datapoint stamped after `after`,
/// and answer it.
///
/// The CONDITION is waited for, never a span: the emulator's own clock is moved on by one publish
/// interval — which is what brings the next datapoint of a caught-up series due — and the series
/// is read again until that datapoint is there or a generous deadline passes.
async fn free_storage_after(
    router: &MultiServiceRouter,
    engine: &::std::sync::Arc<::engine::InMemoryEngine>,
    case: &str,
    identifier: &str,
    after: f64,
) -> (f64, f64, String) {
    let deadline = ::std::time::Instant::now() + DATAPOINT_DEADLINE;
    loop {
        ::service_common::clock::advance(&**engine, st::instance_metrics::PUBLISH_INTERVAL);
        let arrived = free_storage_datapoints(router, identifier)
            .await
            .into_iter()
            .rfind(|point| point.0 > after);
        if let Some(point) = arrived {
            return point;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: expected {identifier} to publish a FreeStorageSpace datapoint after \
             {after} within {DATAPOINT_DEADLINE:?}"
        );
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE: a DB instance publishes the storage it has LEFT out of the storage it allocated — the
/// one series a client watching an instance fill up reads — so the rows a client writes are what
/// the series falls by, the published threshold is a condition that client can see, and the
/// storage a `ModifyDBInstance` grows it to is what the series rises by and what serves the write
/// the full instance refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_free_storage_series_falls_with_what_a_client_wrote_and_rises_with_the_storage() {
    let (router, engine): Emulator = emulator();
    let case = "the free storage an instance reports";
    let identifier = "emu-storcap-series";
    let allocated: i32 = 5;
    let grown: i32 = 20;
    let (address, port) =
        available_instance(&router, case, identifier, allocated, 100).await;

    // An instance nothing has written to has very nearly all of its storage free, reported in the
    // unit the series carries.
    let allocation = f64::from(allocated) * BYTES_PER_GIB;
    let (stamp, free_when_empty, unit) =
        free_storage_after(&router, &engine, case, identifier, 0.0).await;
    assert_eq!(
        unit,
        st::instance_metrics::FREE_STORAGE_SPACE_UNIT,
        "case {case:?}: expected the series in bytes, got {unit:?}"
    );
    assert!(
        free_when_empty > allocation * 0.9 && free_when_empty <= allocation,
        "case {case:?}: an empty instance of {allocated} GiB has nearly all of its {allocation} \
         bytes free, got {free_when_empty}"
    );

    // Filled to its storage, the series reports less than the published tenth free — which is the
    // condition storage autoscaling answers, now visible to the client that caused it.
    let mut session = wire_login(case, Wire::Postgres, &address, port, DATABASE).await;
    let (refused, _refusal) =
        fill_until_full(&engine, case, &mut session, identifier, "fill").await;
    let held_before = rows_held(case, &mut session, "fill").await;
    let filled_at = newest_stamp(&router, identifier).await.max(stamp);
    let (_stamp, free_when_full, _unit) =
        free_storage_after(&router, &engine, case, identifier, filled_at).await;
    assert!(
        free_when_full < allocation * st::storage_autoscaling::LOW_STORAGE_FREE_SHARE,
        "case {case:?}: a client that filled the instance leaves less than a tenth of its \
         {allocation} bytes free, got {free_when_full}"
    );

    // And the storage a modification asks for is storage the instance HAS: the series rises with
    // it, and the write that had nowhere to go is served.
    let modification: [(&str, String); 3] = [
        ("DBInstanceIdentifier", identifier.to_string()),
        ("AllocatedStorage", grown.to_string()),
        ("ApplyImmediately", "true".to_string()),
    ];
    expect_ok(case, call(&router, "ModifyDBInstance", &modification).await);
    let read = [("DBInstanceIdentifier", identifier)];
    let _settled = poll_until(
        case,
        "the grown storage",
        || call(&router, "DescribeDBInstances", &read),
        |status, body| {
            status == 200
                && text(body, "DBInstanceStatus") == "available"
                && text(body, "AllocatedStorage") == grown.to_string()
        },
    )
    .await;
    let grown_at = newest_stamp(&router, identifier).await;
    let (_stamp, free_when_grown, _unit) =
        free_storage_after(&router, &engine, case, identifier, grown_at).await;
    let threshold = f64::from(grown) * BYTES_PER_GIB * st::storage_autoscaling::LOW_STORAGE_FREE_SHARE;
    assert!(
        free_when_grown > free_when_full && free_when_grown > threshold,
        "case {case:?}: expected the free storage to rise past {threshold} bytes once the \
         instance has {grown} GiB, got {free_when_grown} after {free_when_full}"
    );
    session.query(&refused).await.unwrap_or_else(|refusal| {
        panic!(
            "case {case:?}: the write refused on {allocated} GiB must be served once the instance \
             has {grown} GiB, got {refusal:?}"
        )
    });
    let held_after = rows_held(case, &mut session, "fill").await;
    assert_eq!(
        held_after,
        held_before + ROWS_PER_BATCH,
        "case {case:?}: expected the refused batch to be held too, so {} rows, got {held_after}",
        held_before + ROWS_PER_BATCH
    );
}
