// SPDX-License-Identifier: CC0-1.0

//! The claim a build's run is performed under is a LEASE, not a permanent hold.
//!
//! RULE under test: **a build is a terminal-state resource. `Build$buildComplete` is "whether
//! the build is complete", `Build$buildStatus` takes one of `StatusType`'s terminal values and
//! `Build$endTime` is "when the build process ended", so every build this service accepts leaves
//! its `QUEUED` phase and reaches one of those outcomes — whatever becomes of the work this
//! process performs for it. No bookkeeping of the service may hold a build `IN_PROGRESS`
//! indefinitely: the run of a build is CLAIMED out of the store before it is performed, and a
//! claim nothing resolves is a run the clock goes on owing the build, not a build that is for
//! ever being run.**
//!
//! So a claim standing longer than the run it covers may take to answer is read as a run that was
//! LOST: the build is owed its run again and admitted onto capacity once more, and a build whose
//! runs keep being lost is ENDED on the build's own `FAULT` rather than admitted again — while a
//! claim still inside that window is left exactly as it is, so one build still has one run.
//!
//! The rows differ along what the rule generalises over: how long the claim on a build's run has
//! stood, how many of its runs were already lost, and whether the build reports a record at all
//! once the store has dealt with it. The suite then drives the whole recorded shape — a build
//! whose report group exports its raw data to Amazon S3 under a customer CMK — over a claim that
//! was lost, to show that such a build still settles and still writes its export.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state::{
    self, ComAmazonawsCodebuildCodebuild20161006State as CodeBuildState, CLAIM_LEASE_MILLIS,
    MAX_LOST_RUNS,
};
use smithy_server_runtime::MultiServiceRouter;

use super::artifact_upload_authorization::{create_bucket, keys_held, s3};
use super::build_log_delivery::{codebuild, json_call, project_body, role_stating, LOG_ACTIONS};
use super::report_group_lifecycle::create_report_group_body;

/// KMS' `X-Amz-Target` prefix, from that service's own OPERATIONS.md.
const KMS_TARGET: &str = "TrentService";

/// The path the destination below exports under.
const EXPORT_PATH: &str = "exports";

/// The `ServerSideEncryption` an object sealed with a KMS key reports (`ServerSideEncryption`:
/// AES256 | aws:kms | aws:kms:dsse).
const SSE_KMS: &str = "aws:kms";

/// The `BuildPhaseType` a build that has ended reports last, and the `StatusType` a build this
/// service could not carry through ends on (`smithy_query(query="shape",shape="StatusType")`:
/// SUCCEEDED | FAILED | FAULT | TIMED_OUT | IN_PROGRESS | STOPPED).
const COMPLETED_PHASE: &str = "COMPLETED";
/// See [`COMPLETED_PHASE`].
const FAULT_STATUS: &str = "FAULT";
/// See [`COMPLETED_PHASE`].
const IN_PROGRESS_STATUS: &str = "IN_PROGRESS";
/// The phase a build waits for a machine in.
const QUEUED_PHASE: &str = "QUEUED";

/// One emulator carrying IAM, CloudWatch Logs, Amazon S3, KMS and CodeBuild over ONE engine, the
/// way the assembled emulator mounts them.
fn emulator(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(engine),
    ));
    router.register_service(
        service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(engine)),
    );
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(Arc::clone(
            engine,
        )),
    );
    router
}

/// This service's own store, as the handlers reach it.
fn store(engine: &Arc<engine::InMemoryEngine>) -> ::engine::ServiceState<CodeBuildState> {
    state::service_state(&**engine).expect("the engine carries this service's store")
}

/// A customer key of this account, answering its ARN.
async fn customer_key(router: &MultiServiceRouter) -> String {
    let (status, created) = json_call(router, "kms", KMS_TARGET, "CreateKey", &json!({})).await;
    assert_eq!(
        status, 200,
        "setup: kms CreateKey must answer 200, got {status} with {created}"
    );
    created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a key ARN, got {created}"))
        .to_string()
}

/// A role CodeBuild may assume for a build, allowing the actions a build of these suites
/// performs.
async fn build_role(router: &MultiServiceRouter, name: &str) -> String {
    role_stating(
        router,
        name,
        json!([
            {"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"},
            {"Effect": "Allow", "Action": "s3:PutObject", "Resource": "*"},
            // Sealing an object under a customer-managed key is a use of that key by whoever
            // writes it ("you must also have the kms:GenerateDataKey and kms:Decrypt
            // permissions", `PutObject`'s own documentation of SSE-KMS).
            {
                "Effect": "Allow",
                "Action": ["kms:GenerateDataKey", "kms:Encrypt", "kms:Decrypt"],
                "Resource": "*",
            },
        ]),
    )
    .await
}

/// A buildspec writing one JUnit document and declaring it as `group_arn`'s raw data.
fn reporting_buildspec(group_arn: &str) -> String {
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      - printf '%s' '{RESULT_XML}' > \
         {RESULT_FILE}\nreports:\n  \"{group_arn}\":\n    files:\n      - {RESULT_FILE}\n    \
         file-format: JUNITXML\n"
    )
}

/// The result file the reporting build writes, and the document it holds.
const RESULT_FILE: &str = "junit.xml";
/// See [`RESULT_FILE`].
const RESULT_XML: &str = "<testsuite name=\"unit\" tests=\"1\"><testcase name=\"one\"/></testsuite>";

/// Start a build of `project` and answer the id it was minted under.
async fn started_build(router: &MultiServiceRouter, case: &str, project: &str) -> String {
    let started = codebuild(router, case, "StartBuild", &json!({"projectName": project})).await;
    started["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the start must mint a build, got {started}"))
        .to_string()
}

/// Put the build `id` in the state a LOST run leaves it in: its run claimed, the claim taken at
/// `claimed_at_millis`, and `lost_runs` of its runs already lost.
///
/// This is the one state no request can produce on purpose — it is what a run that was never
/// recorded leaves behind — so the row plants it in the store the handlers write, exactly as the
/// suite that drives an abandoned settling call reads that store.
fn plant_claim(
    engine: &Arc<engine::InMemoryEngine>,
    id: &str,
    claimed_at_millis: i64,
    lost_runs: u32,
) {
    let held = store(engine);
    let mut guard = held.lock();
    let stored = guard
        .builds
        .get_mut(id)
        .unwrap_or_else(|| panic!("the store holds the build {id}"));
    stored.run_claimed = true;
    stored.run_claimed_millis = Some(claimed_at_millis);
    stored.lost_runs = lost_runs;
}

/// Poll `BatchGetBuilds` for `id` until the build reports itself complete, answering the record
/// it settled on.
///
/// What is waited for is the CONDITION — the build reporting itself complete — and the deadline is
/// only there so a build that never settles fails the test instead of hanging it.
async fn settled(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let deadline = ::tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = codebuild(router, case, "BatchGetBuilds", &json!({"ids": [id]})).await;
        let build = read["builds"][0].clone();
        if build["buildComplete"] == json!(true) {
            return build;
        }
        assert!(
            ::tokio::time::Instant::now() < deadline,
            "case {case:?}: the build {id} must settle, last read {build}"
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// How long [`settled`] waits for the build to report itself complete. Generous on purpose: the
/// wait ends on the condition, never on an elapsed time.
const SETTLE_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(60);

/// How long [`settled`] leaves before it looks again.
const LOOK_AGAIN_AFTER: ::std::time::Duration = ::std::time::Duration::from_millis(25);

/// One row: how old the claim standing on a build's run is and how many of its runs were already
/// lost, against what the store then does with it.
struct Row {
    /// What every assertion of the row reports.
    case: &'static str,
    /// How long before the pass below the claim on the build's run was taken.
    claim_age_millis: i64,
    /// How many runs of the build were lost before this claim.
    lost_runs: u32,
    /// Whether the pass admits the build onto capacity again.
    admitted_again: bool,
    /// Whether the pass ENDS the build on the outcome a build the service could not carry
    /// through reports.
    ended: bool,
}

/// RULE: a claim on a build's run counts for as long as the run may take to answer; past that the
/// run was lost and the build is owed it again, and a build whose runs keep being lost is ended
/// rather than left in flight.
#[tokio::test]
async fn a_claim_nothing_resolves_does_not_park_a_build() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator(&engine);
    let role = build_role(&router, "claim-lease-role").await;
    let rows = [
        Row {
            case: "a claim just taken, which is the run being performed",
            claim_age_millis: 0,
            lost_runs: 0,
            admitted_again: false,
            ended: false,
        },
        Row {
            case: "a claim as old as a run may take to answer",
            claim_age_millis: CLAIM_LEASE_MILLIS,
            lost_runs: 0,
            admitted_again: false,
            ended: false,
        },
        Row {
            case: "a claim older than a run may take to answer",
            claim_age_millis: CLAIM_LEASE_MILLIS + 1,
            lost_runs: 0,
            admitted_again: true,
            ended: false,
        },
        Row {
            case: "a claim far older than that, on a build whose run was never lost",
            claim_age_millis: CLAIM_LEASE_MILLIS * 10,
            lost_runs: 0,
            admitted_again: true,
            ended: false,
        },
        Row {
            case: "a claim that ran out on a build that has already lost the runs it is owed",
            claim_age_millis: CLAIM_LEASE_MILLIS + 1,
            lost_runs: MAX_LOST_RUNS,
            admitted_again: false,
            ended: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let project = format!("claim-lease-{index:02}");
        codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(
                &project,
                &role,
                "version: 0.2\nphases:\n  build:\n    commands:\n      - echo leased\n",
                json!({}),
            ),
        )
        .await;
        let id = started_build(&router, case, &project).await;
        // The instant the pass below is made at: a provisioning span after the start, which is
        // where the build's own run falls due.
        let now = state::now_millis() + state::BUILD_SETTLE_MILLIS;
        plant_claim(&engine, &id, now - row.claim_age_millis, row.lost_runs);

        // The pass every reader of a build makes, taken here directly so the row reads what the
        // STORE did with the claim rather than what a run performed afterwards.
        let due = {
            let held = store(&engine);
            let mut guard = held.lock();
            guard.due_builds(now)
        };
        let admitted = due.runs.iter().any(|run| run.id == id);
        assert_eq!(
            admitted, row.admitted_again,
            "case {case:?}: expected the build to be admitted again={}, got {admitted}",
            row.admitted_again
        );

        let held = store(&engine);
        let guard = held.lock();
        let stored = guard
            .builds
            .get(&id)
            .unwrap_or_else(|| panic!("case {case:?}: the store holds the build {id}"));
        let reported = (
            stored.build.build_status.as_deref(),
            stored.build.current_phase.as_deref(),
            stored.build.build_complete,
            stored.build.end_time.is_some(),
        );
        if row.ended {
            assert_eq!(
                reported,
                (Some(FAULT_STATUS), Some(COMPLETED_PHASE), true, true),
                "case {case:?}: a build the service could not carry through ends on its own \
                 fault, got {reported:?}"
            );
            continue;
        }
        assert_eq!(
            reported,
            (Some(IN_PROGRESS_STATUS), Some(QUEUED_PHASE), false, false),
            "case {case:?}: a build whose run is still owed is in flight, got {reported:?}"
        );
        // A build admitted again holds the claim THIS pass took, and one whose claim still counts
        // holds the one it was planted with: either way exactly one claim stands on it.
        assert!(
            stored.run_claimed,
            "case {case:?}: the build must carry one claim, got {stored:?}"
        );
    }
}

/// RULE: a claim GIVEN BACK without a run is a lost run too — the build is owed another, and a
/// build whose runs keep being lost is ended rather than admitted again.
#[tokio::test]
async fn a_claim_given_back_without_a_run_is_owed_again_and_then_ended() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator(&engine);
    let role = build_role(&router, "claim-given-back-role").await;
    let project = "claim-given-back";
    let case = "a claim given back without a run";
    codebuild(
        &router,
        case,
        "CreateProject",
        &project_body(
            project,
            &role,
            "version: 0.2\nphases:\n  build:\n    commands:\n      - echo given back\n",
            json!({}),
        ),
    )
    .await;
    let id = started_build(&router, case, project).await;
    let now = state::now_millis() + state::BUILD_SETTLE_MILLIS;
    let held = store(&engine);

    // The first claim is given back: the build is owed its run again, and the next pass admits
    // it — for as many losses as a build is owed another run for.
    plant_claim(&engine, &id, now, 0);
    for loss in 0..=MAX_LOST_RUNS {
        held.lock().release_claimed_run(&id);
        let admitted = held.lock().due_builds(now);
        let admitted_again = admitted.runs.iter().any(|run| run.id == id);
        assert_eq!(
            admitted_again,
            loss < MAX_LOST_RUNS,
            "case {case:?}: after {loss} losses the build must be admitted again={}, got \
             {admitted_again}",
            loss < MAX_LOST_RUNS
        );
    }

    let guard = held.lock();
    let stored = guard
        .builds
        .get(&id)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the build {id}"));
    let reported = (
        stored.build.build_status.as_deref(),
        stored.build.current_phase.as_deref(),
        stored.build.build_complete,
        stored.build.end_time.is_some(),
    );
    assert_eq!(
        reported,
        (Some(FAULT_STATUS), Some(COMPLETED_PHASE), true, true),
        "case {case:?}: the build must end on its own fault, got {reported:?}"
    );
}

/// RULE: the whole recorded shape — a build whose report group exports its raw data to Amazon S3
/// under a customer CMK — still settles and still writes its export when the first run claimed for
/// it is lost.
#[tokio::test]
async fn a_build_whose_first_run_is_lost_still_exports_under_the_group_key() {
    let case = "a report-exporting build whose first claimed run is lost";
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator(&engine);
    let key_arn = customer_key(&router).await;
    let bucket = "claim-lease-export";
    create_bucket(case, &router, bucket).await;
    let role = build_role(&router, "claim-lease-export-role").await;
    // The arrangement the recording puts in force: every principal whose `aws:PrincipalArn` is
    // not the build's service role is denied the write, so only the build's own export lands.
    s3(&router)
        .put_bucket_policy()
        .bucket(bucket)
        .policy(
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": "s3:PutObject",
                    "Resource": format!("arn:aws:s3:::{bucket}/*"),
                    "Condition": {"StringNotEquals": {"aws:PrincipalArn": role.clone()}},
                }],
            })
            .to_string(),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the policy must be stored, got {error:?}"));

    let group = codebuild(
        &router,
        case,
        "CreateReportGroup",
        &create_report_group_body(
            "claim-lease-group",
            "TEST",
            json!({
                "exportConfigType": "S3",
                "s3Destination": {
                    "bucket": bucket,
                    "path": EXPORT_PATH,
                    "packaging": "NONE",
                    "encryptionKey": key_arn.clone(),
                    "encryptionDisabled": false,
                },
            }),
            None,
        ),
    )
    .await;
    let group_arn = group["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the group must carry an ARN, got {group}"))
        .to_string();

    let project = "claim-lease-export-project";
    codebuild(
        &router,
        case,
        "CreateProject",
        &project_body(project, &role, &reporting_buildspec(&group_arn), json!({})),
    )
    .await;
    let id = started_build(&router, case, project).await;
    // The run this build was owed is LOST: the claim stands, nothing recorded what it answered,
    // and the lease on it has run out.
    plant_claim(
        &engine,
        &id,
        state::now_millis() - CLAIM_LEASE_MILLIS - 1,
        0,
    );

    let settled = settled(&router, case, &id).await;
    assert_eq!(
        (
            settled["buildStatus"].as_str(),
            settled["currentPhase"].as_str(),
            settled["endTime"].is_number(),
            settled["reportArns"].as_array().map(Vec::len),
        ),
        (Some("SUCCEEDED"), Some(COMPLETED_PHASE), true, Some(1)),
        "case {case:?}: the build must settle with the one report run it minted, got {settled}"
    );
    let keys = keys_held(case, &router, bucket).await;
    assert_eq!(
        keys.len(),
        1,
        "case {case:?}: expected the one exported raw file, got {keys:?}"
    );
    let headed = s3(&router)
        .head_object()
        .bucket(bucket)
        .key(&keys[0])
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the export must be readable, {error:?}"));
    assert_eq!(
        (
            headed
                .server_side_encryption()
                .map(|algorithm| algorithm.as_str()),
            headed.ssekms_key_id(),
        ),
        (Some(SSE_KMS), Some(key_arn.as_str())),
        "case {case:?}: the export must be sealed under the group's key, got {headed:?}"
    );
}
