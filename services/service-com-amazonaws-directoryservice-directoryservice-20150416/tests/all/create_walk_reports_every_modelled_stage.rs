// SPDX-License-Identifier: CC0-1.0

//! EVERY STAGE THE CREATE WALK IS REPORTED IN, AND THE INSTANT THE WALK SETTLES.
//!
//! A directory create answers a `DirectoryId` and no status at all, so the only readiness
//! signal a client has is the `Stage` the reporting read projects off the lifecycle record.
//! The walk that record is reported in is the chain a build goes through — `Requested` while
//! the request is accepted, `Creating` while the directory is built, settling on `Active` once
//! it is in service — so this suite grades the walk as a SEQUENCE:
//!
//! RULE: the chain a create owes is reported in every stage of that walk, in that order, each
//! reported as reached at the instant its leg fell due; and the chain settles on `Active` at
//! the one instant the CHAIN owes, so how many stages the walk is reported in never moves the
//! instant a polling client reads the settled stage.
//!
//! Why the second half is a rule and not an implementation detail: a client that polls a
//! create waits for the chain, so a stage added to the walk must divide the span the chain
//! already owed rather than extend it — otherwise reporting the walk more faithfully makes
//! every Active-gated call land later, which is the opposite of what the walk is for.
//!
//! Why the clock is SUPPLIED rather than waited for: the materialisation seam every reporting
//! operation of this service calls takes the instant it materialises FOR
//! (`state::ComAmazonawsDirectoryserviceDirectoryservice20150416State::advance_clock`), so each
//! leg below is graded without a case sleeping for one and without any case depending on how
//! fast the host runs. Everything else is the client's own path: the create and the read are
//! the modelled operations, over the wire.
//!
//! Neighbours, so no rule is pinned twice: `stage_settles_at_a_clients_poll_cadence` owns what
//! ONE late look is told, `directory_build_stages` owns the spans and the refusals each stage
//! gates, `create_leaves_the_build_on_the_settled_stage` owns what the documented wait reads,
//! and `polled_lifecycles` owns what a waiter polling in real time observes. What is
//! this suite's own is that the walk omits no stage of the chain and that its legs add up to
//! the chain.

use std::time::{Duration, SystemTime};

use serde_json::json;
use service_com_amazonaws_directoryservice_directoryservice_20150416::state;

use crate::directory_lifecycle::{describe_one, string};
use crate::harness::{
    call, chain_runs_out, clock_reaches, creates, ok, reported_instant, service_with_its_store,
};

/// The stages a create's chain is reported in, in the order it goes through them: the request
/// being accepted, the directory being built, and the value it settles on once it is in
/// service. All three are values of the modelled `DirectoryStage` enum
/// (`smithy_query(query="shape",shape="DirectoryStage")` answers
/// `["Requested", "Creating", "Created", "Active", "Inoperable", "Impaired", "Restoring",
/// "RestoreFailed", "Deleting", "Deleted", "Failed", "Updating"]`; which of those values a
/// create is REPORTED in is what this suite grades, and a directory being built is reported
/// as being built until it is in service).
const CREATE_WALK: [&str; 3] = [
    state::STAGE_REQUESTED,
    state::STAGE_CREATING,
    state::STAGE_ACTIVE,
];

/// How far apart two instants the wire reports in seconds may be and still count as the same
/// instant: the wire carries a timestamp as seconds with a fraction, and the instants this
/// suite computes go through that same `f64`, so the comparison is made to the millisecond.
const SAME_INSTANT: f64 = 1e-3;

/// The slack a look computed from a reported instant is taken with: the wire carries an instant
/// truncated to the millisecond, so an offset added to the instant the record reports lands just
/// BEFORE the one it stands for. One millisecond later keeps a look that is meant to land ON a
/// leg's due instant on the due side of it, and is far inside every leg of the chain.
const WIRE_RESOLUTION: Duration = Duration::from_millis(1);

/// How long after the create each stage of [`CREATE_WALK`] falls due, read off the legs the
/// service itself publishes through the harness so a case states the rule and not a clock
/// reading.
fn due_at() -> [Duration; 3] {
    [
        Duration::ZERO,
        state::DIRECTORY_REQUESTED_SPAN,
        chain_runs_out(),
    ]
}

/// RULE: a create's chain is reported in every stage the walk goes through, in that order,
/// each as reached at the instant its leg fell due.
///
/// The rows differ along what the rule generalises over: which create answered the directory
/// early (every directory type whose create answers before its servers exist), and which leg of
/// the chain the look is taken at — one per stage of the walk, each taken at that stage's own
/// due instant.
#[tokio::test]
async fn a_create_is_reported_in_every_stage_of_the_walk() {
    for (index, (kind, operation, body)) in creates("walk.sim2real.test").into_iter().enumerate() {
        let case = &format!("{kind}, the walk a create owes");
        let (router, engine) = service_with_its_store();
        let mut body = body;
        body["Name"] = json!(format!("walk{index}.sim2real.test"));

        let answered = ok(&router, operation, body, case).await;
        let directory_id = string(&answered, "DirectoryId", case);

        // The create's own instant, as the record itself reports it: every look below is
        // computed from it, so the case states an offset from the create rather than a reading
        // of this test's clock.
        let described = describe_one(&router, &directory_id, case).await;
        let launched = reported_instant(&described, "LaunchTime", case);
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs_f64(launched);

        let mut reported: Vec<String> = Vec::new();
        let mut instants: Vec<f64> = Vec::new();
        for (stage, due) in CREATE_WALK.into_iter().zip(due_at()) {
            clock_reaches(&engine, created_at + due + WIRE_RESOLUTION);
            let described = describe_one(&router, &directory_id, case).await;
            assert_eq!(
                described["Stage"],
                json!(stage),
                "case {case:?}: expected {stage} {due:?} after the create, got {described} \
                 (after reading {reported:?})"
            );
            let updated = reported_instant(&described, "StageLastUpdatedDateTime", case);
            let expected = launched + due.as_secs_f64();
            assert!(
                (updated - expected).abs() < SAME_INSTANT,
                "case {case:?}: expected {stage} to be reported as reached {due:?} after the \
                 create ({expected}), got {updated}"
            );
            reported.push(stage.to_string());
            instants.push(updated);
        }

        let walked: Vec<&str> = reported.iter().map(String::as_str).collect();
        assert_eq!(
            walked,
            CREATE_WALK.to_vec(),
            "case {case:?}: expected the chain to be reported in every stage of the modelled \
             walk, got {walked:?}"
        );
        for pair in instants.windows(2) {
            assert!(
                pair[1] >= pair[0],
                "case {case:?}: expected the instant each stage was reached at to move forwards \
                 with the walk, got {instants:?}"
            );
        }
    }
}

/// The modelled refusal a tag write gets while a directory is not in service, and the class it
/// is stated under: `ClientException`, "The operation is not supported for directories in this
/// state. Directory Status: <stage>" — the one variable part being the stage the store holds
/// (`smithy_query(query="operation",operation="AddTagsToResource")` declares the class).
const NOT_SUPPORTED_IN_THIS_STATE: &str = "ClientException";

/// The separator this service puts between a diagnostic and the request id it appends.
const REQUEST_ID_SEPARATOR: &str = " : RequestId: ";

/// RULE: a directory is not in service in ANY transient stage of the walk, so an operation whose
/// subject is a built directory is refused from every one of them, and the stage its sentence
/// names is the stage the store holds.
///
/// Why here and not beside the other stage-gate cases: this case reaches the LAST transient
/// stage, which a case that waits for it would have to wait two legs for. The clock is SUPPLIED
/// instead, so every stage of the walk is graded without the outcome depending on how fast the
/// host runs. The rows differ along which create answered the directory early and along which
/// transient stage the refused call lands in.
#[tokio::test]
async fn a_directory_is_refused_a_gated_write_from_every_transient_stage_of_the_walk() {
    for (index, (kind, operation, body)) in creates("gate.sim2real.test").into_iter().enumerate() {
        let (router, engine) = service_with_its_store();
        let mut body = body;
        body["Name"] = json!(format!("gate{index}.sim2real.test"));
        let case = &format!("{kind}, the gate every transient stage keeps shut");

        let answered = ok(&router, operation, body, case).await;
        let directory_id = string(&answered, "DirectoryId", case);
        let described = describe_one(&router, &directory_id, case).await;
        let created_at =
            SystemTime::UNIX_EPOCH + Duration::from_secs_f64(reported_instant(&described, "LaunchTime", case));

        // Every transient stage of the walk — the settled one is left out: from there the write
        // is served, which `crate::directory_build_stages` grades.
        for (stage, due) in CREATE_WALK[..CREATE_WALK.len() - 1]
            .iter()
            .zip(due_at())
        {
            clock_reaches(&engine, created_at + due + WIRE_RESOLUTION);
            let (status, parsed) = call(
                &router,
                "AddTagsToResource",
                json!({
                    "ResourceId": &directory_id,
                    "Tags": [{ "Key": "env", "Value": "dev" }]
                }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the write to be refused from {stage}, got {status} with \
                 {parsed}"
            );
            let class = parsed["__type"].as_str().unwrap_or_default();
            assert!(
                class.contains(NOT_SUPPORTED_IN_THIS_STATE),
                "case {case:?}: expected {NOT_SUPPORTED_IN_THIS_STATE} from {stage}, got {parsed}"
            );
            let message = parsed["Message"].as_str().unwrap_or_default();
            let sentence = message
                .split_once(REQUEST_ID_SEPARATOR)
                .map_or(message, |(text, _)| text);
            assert_eq!(
                sentence,
                format!(
                    "The operation is not supported for directories in this state. Directory \
                     Status: {stage}"
                ),
                "case {case:?}: expected the refusal to name the stage the store holds, got \
                 {sentence:?}"
            );
        }

        // And nothing the refused writes carried was stored: a gate that refused and wrote
        // would leave the tag behind once the chain has run out.
        clock_reaches(&engine, created_at + chain_runs_out() + WIRE_RESOLUTION);
        let listed = ok(
            &router,
            "ListTagsForResource",
            json!({ "ResourceId": &directory_id }),
            case,
        )
        .await;
        assert_eq!(
            listed["Tags"],
            json!([]),
            "case {case:?}: expected the refused writes to have stored nothing, got {listed}"
        );
    }
}

/// RULE: the chain settles on the stage a directory in service carries at the instant the CHAIN
/// owes — the legs of the walk add up to that span exactly — so a client polling a create reads
/// the settled stage no later for the walk being reported in more stages.
///
/// The rows differ along which create answered the directory early, and along where the look
/// falls relative to the end of the chain: one a wire tick BEFORE it, which must still read a
/// transient stage, and one AT it, which must read the settled one.
#[tokio::test]
async fn the_chain_settles_at_the_instant_the_chain_owes_whatever_stages_it_reports() {
    // The legs the walk divides the chain into add up to the chain itself: a stage added to the
    // walk takes its leg out of the span the chain already owed.
    let legs = due_at()[2];
    assert_eq!(
        legs,
        state::DIRECTORY_CREATE_CHAIN_SPAN,
        "expected the legs of the walk to add up to the span the chain owes \
         ({:?}), got {legs:?}",
        state::DIRECTORY_CREATE_CHAIN_SPAN
    );
    assert_eq!(
        chain_runs_out(),
        state::DIRECTORY_CREATE_CHAIN_SPAN,
        "expected the end of the chain to be the chain's own span, got {:?}",
        chain_runs_out()
    );

    for (index, (kind, operation, body)) in creates("settle.sim2real.test")
        .into_iter()
        .enumerate()
    {
        let (router, engine) = service_with_its_store();
        let mut body = body;
        body["Name"] = json!(format!("settle{index}.sim2real.test"));
        let case = &format!("{kind}, the instant the chain settles");

        let answered = ok(&router, operation, body, case).await;
        let directory_id = string(&answered, "DirectoryId", case);
        let described = describe_one(&router, &directory_id, case).await;
        let launched = reported_instant(&described, "LaunchTime", case);
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs_f64(launched);

        // A look a wire tick before the chain ends still reads a stage the chain passes
        // through: the create is still answered before the directory exists.
        clock_reaches(
            &engine,
            created_at + chain_runs_out() - WIRE_RESOLUTION - WIRE_RESOLUTION,
        );
        let before = describe_one(&router, &directory_id, case).await;
        let transient = before["Stage"].as_str().unwrap_or_default().to_string();
        assert!(
            CREATE_WALK[..CREATE_WALK.len() - 1].contains(&transient.as_str()),
            "case {case:?}: expected a stage the chain passes through just before it ends, got \
             {before}"
        );

        // And the look at the end of the chain reads the settled stage.
        clock_reaches(&engine, created_at + chain_runs_out() + WIRE_RESOLUTION);
        let settled = describe_one(&router, &directory_id, case).await;
        assert_eq!(
            settled["Stage"],
            json!(state::STAGE_ACTIVE),
            "case {case:?}: expected the settled stage at the end of the chain, got {settled}"
        );
        let updated = reported_instant(&settled, "StageLastUpdatedDateTime", case);
        let expected = launched + chain_runs_out().as_secs_f64();
        assert!(
            (updated - expected).abs() < SAME_INSTANT,
            "case {case:?}: expected the settled stage to be reported as reached at the end of \
             the chain ({expected}), got {updated}"
        );
    }
}
