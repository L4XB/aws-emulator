// SPDX-License-Identifier: CC0-1.0

//! The `PolicyStatus` every read of a parameter reports for a stored policy, against the
//! CLOCK: "Pending (the policy hasn't been enforced or applied yet)", "Finished (the policy
//! was applied)"
//! (`smithy_query(query="doc",shape="ParameterInlinePolicy",member="PolicyStatus")`).
//!
//! The rule under test, one level more general than any single policy document: the status
//! follows the instant the policy's OWN attributes state its action falls due at — the
//! `Timestamp` an expiration states, that timestamp less the lead an expiration notification
//! states, the last write plus the period a no-change notification states — because every
//! part of that instant is a span the CALLER asked for and keeps the value asked for. So a
//! policy whose stated instant the clock has not reached is reported as not yet enforced
//! however long ago the write that stored it was, and only one whose stated instant has
//! passed is reported as applied. Each policy of a document is resolved on its own instant,
//! so two notifications before one expiration can be read in two different statuses.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: the policy
//! type, the UNIT and the COUNT a span is stated in, the form the count is stated in (JSON
//! text and JSON number), how many policies one document carries, and WHERE the clock stands
//! relative to the stated instant — at the write, well past the write but before the stated
//! instant, and past the stated instant.
//!
//! Every call goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router (`OPERATIONS.md`, "Wire protocol") — and both reads that report a
//! version's policies are asserted on, so a listing and a history cannot disagree.
//!
//! The ONE thing reached through the engine is the CLOCK: the instant the write that stored
//! the document was made at is moved BACK through the store, the way this crate's other
//! clock-owed suites move an owed instant ([`crate::maintenance_window_schedule_runs`]),
//! rather than waiting for a span to pass on the host's own clock.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::ComAmazonawsSsmAmazonssmState;
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, router_with_engine, REGION};

/// "Pending (the policy hasn't been enforced or applied yet)".
const PENDING: &str = "Pending";

/// "Finished (the policy was applied)".
const FINISHED: &str = "Finished";

/// One hour, as the rows state a span of the clock.
const HOUR: Duration = Duration::from_secs(60 * 60);

/// One day.
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// An instant `ahead` of now, in the ISO-8601 Extended form a policy's `Timestamp` attribute
/// states ("Timestamp": the expiration date and time the caller asked for).
fn stated_instant(ahead: Duration) -> String {
    let at = SystemTime::now() + ahead;
    let seconds = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs();
    ::chrono::DateTime::from_timestamp(i64::try_from(seconds).expect("a representable instant"), 0)
        .expect("a representable instant")
        .to_rfc3339_opts(::chrono::SecondsFormat::Millis, true)
}

/// Store `document` as the `Policies` of a new advanced parameter named `name`.
///
/// "Standard parameters … can't be configured to use parameter policies"
/// (`smithy_query(query="doc",shape="PutParameterRequest",member="Tier")`), so every row's put
/// is an advanced one.
async fn put_with_policies(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    document: &Value,
) {
    let (status, response) = call(
        router,
        "PutParameter",
        &json!({
            "Name": name,
            "Value": "policy-status",
            "Type": "String",
            "Tier": "Advanced",
            "Policies": document.to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutParameter with {document} must succeed, got {status} {response}"
    );
}

/// Move the instant every version of `name` was written at BACK by `aged`, through the store.
///
/// This is the controllable clock the rows drive the policy statuses with: a policy's stated
/// instant is read against the clock, and the span a notification's announcement is compressed
/// into is measured from this very instant — so moving it back is how a case reads a stored
/// policy long after its write without waiting for that span to pass.
fn age_parameter(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
    aged: Duration,
) {
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    let record = store
        .parameter_mut(REGION, name)
        .unwrap_or_else(|| panic!("case {case:?}: the store must hold the parameter {name}"));
    for version in &mut record.versions {
        version.last_modified_date = version
            .last_modified_date
            .checked_sub(aged)
            .unwrap_or(version.last_modified_date);
    }
}

/// The `(PolicyType, PolicyStatus)` of every policy one read reports for `name`, in the order
/// the stored document states them.
fn reported_policies(case: &str, operation: &str, entry: &Value) -> Vec<(String, String)> {
    entry["Policies"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {operation} reports a Policies list, got {entry}")
        })
        .iter()
        .map(|policy| {
            (
                policy["PolicyType"].as_str().unwrap_or_default().to_string(),
                policy["PolicyStatus"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// The policies `DescribeParameters` reports for the one parameter `name`.
async fn described_policies(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Vec<(String, String)> {
    let (status, listed) = call(
        router,
        "DescribeParameters",
        &json!({ "ParameterFilters": [{ "Key": "Name", "Values": [name] }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeParameters must be served, got {status} {listed}"
    );
    let entries = listed["Parameters"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        entries.len(),
        1,
        "case {case:?}: the describe reports the one parameter, got {listed}"
    );
    reported_policies(case, "DescribeParameters", &entries[0])
}

/// The policies `GetParameterHistory` reports for the one version of `name`.
async fn history_policies(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Vec<(String, String)> {
    let (status, history) = call(router, "GetParameterHistory", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetParameterHistory must be served, got {status} {history}"
    );
    let entries = history["Parameters"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        entries.len(),
        1,
        "case {case:?}: the history reports the one version, got {history}"
    );
    reported_policies(case, "GetParameterHistory", &entries[0])
}

/// One row: the document a put stored, how far back the write is moved, and the
/// `(PolicyType, PolicyStatus)` every read must report, in document order.
struct Row {
    case: &'static str,
    name: &'static str,
    document: Value,
    aged: Duration,
    expected: Vec<(&'static str, &'static str)>,
}

/// RULE: the `PolicyStatus` a read reports follows the instant the policy itself STATES —
/// pending while the clock has not reached it, finished once it has — and not the span the
/// emulator compresses a notification's announcement into, so a policy whose lead or period is
/// stated in days or hours is still pending an hour, a day or two days after the write that
/// stored it.
#[tokio::test]
async fn a_policy_is_pending_until_the_instant_it_states_and_finished_after_it() {
    let (router, engine) = router_with_engine();

    let rows: Vec<Row> = vec![
        Row {
            case: "an expiration a hundred days out with a lead of one day, read at the write",
            name: "/PolicyStatus/far-at-the-write",
            document: json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": stated_instant(100 * DAY) } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": "1", "Unit": "Days" } },
            ]),
            aged: Duration::ZERO,
            expected: vec![
                ("Expiration", PENDING),
                ("ExpirationNotification", PENDING),
            ],
        },
        Row {
            // The row the compressed announcement span used to decide: an hour after the
            // write, a lead of a day before an expiration a hundred days out has NOT been
            // applied.
            case: "the same document read an hour after the write",
            name: "/PolicyStatus/far-an-hour-on",
            document: json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": stated_instant(100 * DAY) } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": "1", "Unit": "Days" } },
            ]),
            aged: HOUR,
            expected: vec![
                ("Expiration", PENDING),
                ("ExpirationNotification", PENDING),
            ],
        },
        Row {
            // The lead stated in HOURS and as a JSON number, read two days after the write.
            case: "a lead of six hours before an expiration ten days out, read two days on",
            name: "/PolicyStatus/hours-two-days-on",
            document: json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": stated_instant(10 * DAY) } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": 6, "Unit": "Hours" } },
            ]),
            aged: 2 * DAY,
            expected: vec![
                ("Expiration", PENDING),
                ("ExpirationNotification", PENDING),
            ],
        },
        Row {
            // A lead LONGER than what is left of the parameter's life: the instant it states
            // is already past, so that notification was applied while the expiration it warns
            // about is still ahead.
            case: "a lead whose own instant has passed while the expiration is still ahead",
            name: "/PolicyStatus/lead-already-passed",
            document: json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": stated_instant(HOUR) } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": "1", "Unit": "Days" } },
            ]),
            aged: Duration::ZERO,
            expected: vec![
                ("Expiration", PENDING),
                ("ExpirationNotification", FINISHED),
            ],
        },
        Row {
            // Two notifications about ONE expiration, each resolved on its own instant.
            case: "two leads before one expiration, one passed and one still ahead",
            name: "/PolicyStatus/two-leads",
            document: json!([
                { "Type": "Expiration", "Version": "1.0",
                  "Attributes": { "Timestamp": stated_instant(10 * DAY) } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": "1", "Unit": "Days" } },
                { "Type": "ExpirationNotification", "Version": "1.0",
                  "Attributes": { "Before": "20", "Unit": "Days" } },
            ]),
            aged: Duration::ZERO,
            expected: vec![
                ("Expiration", PENDING),
                ("ExpirationNotification", PENDING),
                ("ExpirationNotification", FINISHED),
            ],
        },
        Row {
            case: "a no-change period of two days, read an hour after the write",
            name: "/PolicyStatus/no-change-ahead",
            document: json!([
                { "Type": "NoChangeNotification", "Version": "1.0",
                  "Attributes": { "After": "2", "Unit": "Days" } },
            ]),
            aged: HOUR,
            expected: vec![("NoChangeNotification", PENDING)],
        },
        Row {
            // The period IS measured from the write, so moving the write back past it is what
            // brings this one's own instant due.
            case: "a no-change period of two days, read three days after the write",
            name: "/PolicyStatus/no-change-elapsed",
            document: json!([
                { "Type": "NoChangeNotification", "Version": "1.0",
                  "Attributes": { "After": "2", "Unit": "Days" } },
            ]),
            aged: 3 * DAY,
            expected: vec![("NoChangeNotification", FINISHED)],
        },
        Row {
            case: "a no-change period of six hours, read twelve hours after the write",
            name: "/PolicyStatus/no-change-hours",
            document: json!([
                { "Type": "NoChangeNotification", "Version": "1.0",
                  "Attributes": { "After": 6, "Unit": "Hours" } },
            ]),
            aged: 12 * HOUR,
            expected: vec![("NoChangeNotification", FINISHED)],
        },
    ];

    for row in &rows {
        let case = row.case;
        put_with_policies(&router, case, row.name, &row.document).await;
        age_parameter(&engine, case, row.name, row.aged);

        let wanted: Vec<(String, String)> = row
            .expected
            .iter()
            .map(|(policy_type, status)| ((*policy_type).to_string(), (*status).to_string()))
            .collect();

        let described = described_policies(&router, case, row.name).await;
        assert_eq!(
            described, wanted,
            "case {case:?}: DescribeParameters must report {wanted:?}, got {described:?}"
        );
        let history = history_policies(&router, case, row.name).await;
        assert_eq!(
            history, wanted,
            "case {case:?}: GetParameterHistory must report {wanted:?}, got {history:?}"
        );
    }
}
