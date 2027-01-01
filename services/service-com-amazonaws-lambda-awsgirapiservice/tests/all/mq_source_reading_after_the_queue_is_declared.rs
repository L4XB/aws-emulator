// SPDX-License-Identifier: CC0-1.0

//! What a READ of an event source mapping on an Amazon MQ broker reports once the queue it
//! consumes IS there.
//!
//! RULE: `LastProcessingResult` is "the result of the event source mapping's last processing
//! attempt", so the reading a mapping reports is owed by its SOURCE as it stands rather than by
//! whichever pass of its poller happens to come next — and that holds in both directions: a
//! client that makes the source consumable and reads the mapping straight afterwards is answered
//! the pass that was already due over it, which over a queue that is there and holds nothing is
//! a pass that processed no record, without waiting for anything.
//!
//! `crate::mq_source_reading_after_the_queue_goes` asserts the other direction of the same rule
//! — the read that FOLLOWS the queue going away. This suite is the recovery half: the reading a
//! client diagnoses its source off must stop saying the source could not be reached as soon as
//! it CAN be, because a client that declares the queue and polls the mapping is waiting for
//! exactly that and has nothing else to wait on.
//!
//! Two crates have to agree for it to hold, so this suite stands both of them up: Amazon MQ owns
//! the broker, its management API and its queues, and AWS Lambda owns the mapping and the poller
//! that reads them. The queue is declared and removed the way a client does it — over the address
//! the broker's control plane published for its console — and the mapping is read back through
//! both operations that report one (`GetEventSourceMapping` and `ListEventSourceMappings`).
//!
//! Nothing here is decided by how fast the host runs: the spans the chain takes (the broker
//! coming up, the function going `Active`, the mapping settling, the first pass of its poller)
//! are waited for as the CONDITIONS they end in, on a budget far longer than the spans
//! themselves, and the reading the rule is about is read ONCE — the point of the rule is that it
//! needs no waiting at all.

use serde_json::json;

use crate::event_source_mappings::{
    create_request, create_running_function, get_mapping, given_enabled_mapping, list_mappings,
    router_with_queues, Answer, LOOK_AGAIN, NO_RECORDS_PROCESSED, STATE_ENABLED,
};
use crate::mq_management_declared_queue_delivery::{
    management, running_broker, ENCODED_VIRTUAL_HOST,
};
use service_com_amazonaws_lambda_awsgirapiservice::state::LAST_PROCESSING_RESULT_BROKER_CONNECT_FAILED;
use smithy_server_runtime::MultiServiceRouter;
use tokio::time::Instant;

/// The function the mappings of this suite invoke. Nothing is ever published to their queues, so
/// it is never invoked: what the suite asserts is what a mapping REPORTS, not what it delivers.
const FUNCTION: &str = "rmq-recovery-consumer";

/// The handler that function carries: it is never run, so it only has to be a module the runtime
/// accepts.
const IDLE_HANDLER: &str = "def lambda_handler(event, context):\n    return {}\n";

/// The `Timeout` the function is created with, in seconds. Generous, and asserted on by nothing.
const FUNCTION_TIMEOUT: i64 = 60;

/// How long this suite waits for the work no caller controls — the broker coming up, the function
/// going `Active`, the mapping settling and the first pass of its poller. Generous: it fails only
/// when that work did not happen at all.
const BUDGET: std::time::Duration = std::time::Duration::from_secs(120);

/// One row: the queue the mapping consumes, and how that queue came to be there at the instant
/// the reading the rule is about is taken.
struct Row {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The queue the mapping names, this row's own.
    queue: &'static str,
    /// Whether the queue is already DECLARED when the mapping is made, rather than being declared
    /// after the mapping has recorded that it could not reach it.
    declared_first: bool,
    /// Whether the queue is then removed and declared AGAIN, so the reading swings back a second
    /// time over one mapping.
    redeclared: bool,
}

/// The rows, which differ along the one thing the rule generalises over: how the mapping's source
/// came to be consumable at the instant it is read.
const ROWS: &[Row] = &[
    // The case a client hits: the mapping is wired to a queue nobody declared, records that it
    // could not reach it, and the queue is declared afterwards.
    Row {
        case: "a queue declared after the mapping recorded that it could not reach it",
        queue: "rmq-recovery-declared-after",
        declared_first: true,
        redeclared: false,
    },
    // The same reading owed to a mapping whose queue was there from the start: nothing about the
    // reading turns on the mapping having failed first.
    Row {
        case: "a queue the broker already held when the mapping was made",
        queue: "rmq-recovery-declared-before",
        declared_first: false,
        redeclared: false,
    },
    // And the reading swings back: the queue goes away and is declared again under one mapping.
    Row {
        case: "a queue removed and then declared again",
        queue: "rmq-recovery-redeclared",
        declared_first: true,
        redeclared: true,
    },
];

/// Declare `queue` on the broker over the address its control plane published, as a management
/// client does.
async fn declare(case: &str, port: u16, queue: &str) {
    let declared = management(
        case,
        port,
        "PUT",
        &format!("/api/queues/{ENCODED_VIRTUAL_HOST}/{queue}"),
        Some(&json!({ "durable": true })),
    )
    .await;
    assert_eq!(
        declared.status, 201,
        "case {case:?}: declaring the queue must create it, got {} {:?}",
        declared.status, declared.body
    );
}

/// Remove `queue` from the broker the same way.
async fn remove(case: &str, port: u16, queue: &str) {
    let removed = management(
        case,
        port,
        "DELETE",
        &format!("/api/queues/{ENCODED_VIRTUAL_HOST}/{queue}"),
        None,
    )
    .await;
    assert_eq!(
        removed.status, 204,
        "case {case:?}: deleting the declared queue must remove it, got {} {:?}",
        removed.status, removed.body
    );
}

/// The `LastProcessingResult` `GetEventSourceMapping` reports for `uuid` right now, read ONCE.
async fn reported_now(router: &MultiServiceRouter, case: &str, uuid: &str) -> Option<String> {
    let reading = get_mapping(router, uuid).await;
    assert_eq!(
        reading.status,
        200,
        "case {case:?}: expected GetEventSourceMapping to answer 200, got {} {}",
        reading.status,
        reading.text()
    );
    assert_eq!(
        reading.string("State").as_deref(),
        Some(STATE_ENABLED),
        "case {case:?}: nothing disables a mapping whose queue has just been declared, got {}",
        reading.text()
    );
    reading.string("LastProcessingResult")
}

/// The same reading as `ListEventSourceMappings` reports it for `uuid`, read ONCE.
async fn listed_now(router: &MultiServiceRouter, case: &str, uuid: &str) -> Option<String> {
    let listed: Answer = list_mappings(router, "").await;
    assert_eq!(
        listed.status,
        200,
        "case {case:?}: expected ListEventSourceMappings to answer 200, got {} {}",
        listed.status,
        listed.text()
    );
    listed
        .mappings()
        .into_iter()
        .find(|mapping| mapping["UUID"].as_str() == Some(uuid))
        .and_then(|mapping| {
            mapping["LastProcessingResult"]
                .as_str()
                .map(ToString::to_string)
        })
}

/// Look at the mapping until it reports `wanted`, which is the span its poller's own first pass
/// takes; answers what was last read either way.
async fn reading_until(
    router: &MultiServiceRouter,
    case: &str,
    uuid: &str,
    wanted: &str,
) -> Option<String> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let reported = reported_now(router, case, uuid).await;
        if reported.as_deref() == Some(wanted) || Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE: the reading a mapping reports of its Amazon MQ source is owed by that source as it
/// stands, so the read that FOLLOWS the queue being declared is answered the pass already due
/// over it — over a queue that is there and empty, a pass that processed no record — with no
/// waiting at all, and never the failure to reach a source the mapping can now reach.
#[tokio::test]
async fn a_read_after_the_queue_is_declared_reports_the_pass_already_due_over_it() {
    let router = router_with_queues();
    let (broker_arn, console, port) = running_broker(&router, "the broker these rows read").await;
    assert!(
        !console.is_empty(),
        "the broker must publish the console address its queues are declared over"
    );
    create_running_function(
        &router,
        "the function these mappings name",
        FUNCTION,
        IDLE_HANDLER,
        FUNCTION_TIMEOUT,
        &json!({}),
    )
    .await;

    for row in ROWS {
        let case = row.case;
        if !row.declared_first {
            declare(case, port, row.queue).await;
        }

        // The mapping, polling as its `Enabled` setting asks once the clock has settled it.
        let uuid = given_enabled_mapping(
            &router,
            case,
            &create_request(
                FUNCTION,
                Some(&broker_arn),
                &json!({ "Queues": [row.queue], "BatchSize": 1 }),
            ),
        )
        .await;

        if row.declared_first {
            // The queue is not there yet, so the mapping records that it could not reach its
            // source — the reading the declare below has to replace.
            let failed = reading_until(
                &router,
                case,
                &uuid,
                LAST_PROCESSING_RESULT_BROKER_CONNECT_FAILED,
            )
            .await;
            assert_eq!(
                failed.as_deref(),
                Some(LAST_PROCESSING_RESULT_BROKER_CONNECT_FAILED),
                "case {case:?}: a mapping whose broker holds no such queue must record that it \
                 could not reach its source, got {failed:?}"
            );
            declare(case, port, row.queue).await;
        }

        if row.redeclared {
            // The reading swings back and forth over one mapping: the queue goes away, which the
            // next read owes, and is declared again, which the read after that owes.
            let declared = reported_now(&router, case, &uuid).await;
            assert_eq!(
                declared.as_deref(),
                Some(NO_RECORDS_PROCESSED),
                "case {case:?}: the read that follows the declare must report the pass already \
                 due over the queue, got {declared:?}"
            );
            remove(case, port, row.queue).await;
            let gone = reported_now(&router, case, &uuid).await;
            assert_eq!(
                gone.as_deref(),
                Some(LAST_PROCESSING_RESULT_BROKER_CONNECT_FAILED),
                "case {case:?}: the read that follows the removal must report that the source \
                 could not be reached, got {gone:?}"
            );
            declare(case, port, row.queue).await;
        }

        // THE READING THE RULE IS ABOUT, taken ONCE: the queue is there and holds nothing, so the
        // pass already due over it took nothing and processed no record — through both operations
        // that report a mapping.
        let reported = reported_now(&router, case, &uuid).await;
        assert_eq!(
            reported.as_deref(),
            Some(NO_RECORDS_PROCESSED),
            "case {case:?}: the read that follows the queue being declared must report the pass \
             already due over it, got {reported:?}"
        );
        let listed = listed_now(&router, case, &uuid).await;
        assert_eq!(
            listed.as_deref(),
            Some(NO_RECORDS_PROCESSED),
            "case {case:?}: the listing reports the same reading as the read of one mapping, got \
             {listed:?}"
        );
    }
}
