// SPDX-License-Identifier: CC0-1.0

//! The ORDER a refusal of a value outside an enumerated type lists that type's admissible
//! values in.
//!
//! RULE: the bracketed value set a constraint refusal advertises is listed in the order the
//! layer in front of this service enumerates its own table of those values in — ascending
//! bucket of the value's own string hash, and, for two values that share a bucket, the later
//! declared first — so the order belongs to the enumerated TYPE and is the same for every
//! member, every operation and every submitted value. It is part of the message a client reads,
//! so it is pinned here, on the type whose recorded refusal states all 23 of its values:
//! `com.amazonaws.glue#WorkerType`.
//!
//! The order is NOT the model's declaration order and NOT alphabetical; what the service's
//! own statement of the set has to keep is the model's DECLARATION order, because that is the
//! order the enumerating table's chains are built from
//! (`crate::state::DECLARED_WORKER_TYPES`).
//!
//! [`crate::worker_type_value_set`] is the home of this type's membership and multiplicity:
//! which values a request may name, that a value outside them is refused, and that the stated
//! set holds each value exactly once. This suite adds the one thing those do not assert — the
//! ORDER — and asserts it across the operations and the submitted values it cannot vary with.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};

use crate::wire::{call, constraint_message, emulator, ok};

/// The admissible set as a refusal lists it, in order.
///
/// Source: the recorded refusal of an unknown worker type (corpus `simparity-wire-aws-v1`,
/// fixture `glue-gjwr-traj-hand-written-job-definition-refusals` step `task#4`), whose
/// bracketed list is exactly these 23 values in this order.
const STATED_ORDER: [&str; 23] = [
    "R.4X",
    "R.2X",
    "R.1X",
    "G.8X",
    "G.12X.GRAVITON",
    "G.1X.GRAVITON",
    "G.2X.GRAVITON",
    "G.4X",
    "G.16X.GRAVITON",
    "G.16X",
    "G.025X",
    "G.4X.GRAVITON",
    "G.2X",
    "G.1X",
    "G.12X",
    "G.8X.GRAVITON",
    "R.1X.GRAVITON",
    "R.2X.GRAVITON",
    "R.4X.GRAVITON",
    "Z.2X",
    "R.8X.GRAVITON",
    "R.8X",
    "Standard",
];

/// The IAM role every definition staged here names.
const ROLE: &str = "arn:aws:iam::000000000000:role/sim2real-glue-stated-set-order";

/// The whole message a refusal of `value` at `member_path` must carry: the constraint clause,
/// with the admissible set listed in [`STATED_ORDER`].
fn expected_clause(value: &str, member_path: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member_path}' failed to satisfy \
         constraint: Member must satisfy enum value set: [{}]",
        STATED_ORDER.join(", ")
    )
}

/// Every refusal of a worker type outside the set states that set in the one order, whichever
/// operation carries the member and whatever value was submitted.
///
/// The rows differ along what the order cannot vary with: the operation (a job create, a job
/// run, a session create), the member path the clause names, and how the submitted value
/// misses the set (a case variant, an unknown family, the empty string).
#[tokio::test]
async fn the_stated_value_set_is_listed_in_one_order() {
    let router = emulator();
    ok(
        &router,
        "CreateJob",
        &json!({
            "Name": "stated-set-order",
            "Role": ROLE,
            "Command": { "Name": "glueetl", "ScriptLocation": "s3://etl/x.py" },
        }),
    )
    .await;

    // (case, the operation, the request, the member path a clause about its worker type names)
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a case variant, at the job create",
            "CreateJob",
            json!({
                "Name": "refused-case-variant",
                "Role": ROLE,
                "Command": { "Name": "glueetl", "ScriptLocation": "s3://etl/x.py" },
                "WorkerType": "G.1x",
                "NumberOfWorkers": 2,
            }),
            "workerType",
        ),
        (
            "an unknown family, at the job run",
            "StartJobRun",
            json!({
                "JobName": "stated-set-order",
                "WorkerType": "P.1X",
                "NumberOfWorkers": 2,
            }),
            "workerType",
        ),
        (
            "the empty string, at the session create",
            "CreateSession",
            json!({
                "Id": "stated-set-order-session",
                "Role": ROLE,
                "Command": { "Name": "glueetl" },
                "WorkerType": "",
                "NumberOfWorkers": 2,
            }),
            "workerType",
        ),
        (
            "a case variant, inside a job definition the update carries",
            "UpdateJob",
            json!({
                "JobName": "stated-set-order",
                "JobUpdate": {
                    "Role": ROLE,
                    "Command": { "Name": "glueetl", "ScriptLocation": "s3://etl/x.py" },
                    "WorkerType": "standard",
                    "NumberOfWorkers": 2,
                },
            }),
            "jobUpdate.workerType",
        ),
    ];

    for (case, operation, request, member_path) in &rows {
        let value = match operation {
            &"UpdateJob" => request["JobUpdate"]["WorkerType"].as_str().unwrap_or_default(),
            _ => request["WorkerType"].as_str().unwrap_or_default(),
        };
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: {operation} must refuse {value:?}, got {status} with {body}"
        );
        let message = constraint_message(&body);
        assert_eq!(
            message,
            expected_clause(value, member_path),
            "case {case:?}: expected the set in one order, got {message:?}"
        );
    }
}
