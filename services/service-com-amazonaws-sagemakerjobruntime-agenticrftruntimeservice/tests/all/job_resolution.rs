// SPDX-License-Identifier: CC0-1.0

//! The job a sampling call is routed to must be a job that EXISTS.
//!
//! RULE: a data-plane operation that routes a request to a resource named only by an
//! identifier in the request resolves that identifier against the resource the control
//! plane created, and refuses a well-formed identifier that resolves to nothing with its
//! own modelled client error rather than serving the call. Here that is `Sample` and
//! `SampleWithResponseStream` resolving `JobArn` (`@required`, `@length` 1..256, pattern
//! `^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:job/[a-zA-Z0-9_\-]+/[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`
//! — `smithy_query(query="operation",operation="Sample")`) against the jobs the SageMaker
//! control plane minted: this model binds no operation that creates, lists or deletes a
//! job, so the shared job directory the control plane writes is the only place an ARN can
//! be resolved, and an ARN no create ever minted is refused `400 ValidationException`
//! with a `Message` naming the ARN the request carried, with nothing written.
//!
//! RULE (which modelled error that refusal carries): not the member of an error set a
//! reader would pick, but the class the service answers the condition with. All four
//! operations of this model bind `ValidationException` (400) AND
//! `ResourceNotFoundException` (404) (`smithy_query(query="operation",
//! operation="Sample,SampleWithResponseStream,CompleteRollout,UpdateReward")`), so the
//! error set decides nothing: the recorded answer to a well-formed `JobArn` no job was
//! created for is the 400 naming that ARN, which is what the sampling pair reports, while
//! the 404 those same two operations declare is the class the rollout-lifecycle pair
//! reports the absence of the resource IT is served by, the trajectory
//! (`rollout_operations_resolve_the_job.rs`). The two families answer "the resource this
//! request names is not here" through different modelled errors because they are not
//! reporting the same resource, which is what
//! [`the_modelled_error_follows_the_absent_resource_not_the_error_set`] pins.
//!
//! The rows span what the rule generalises over rather than one request: the job's
//! category, the account the ARN was addressed through (an emulator
//! serving one account resolves a job however it is addressed), the job-name characters,
//! which of the two sampling operations serves the call, and — for the refusal — WHY the
//! ARN resolves to nothing: no job was ever created, another job was, the name is held
//! under another category, or the job was created and then deleted.
//!
//! The ARN's PARTITION and REGION are not among those dimensions: an endpoint answers for
//! the resources of its own partition and Region, so an ARN addressing another one is
//! refused for its scope before this resolution runs at all
//! (`job_arn_is_the_callers_job.rs`).
//!
//! Every answer goes over the wire through a [`MultiServiceRouter`], and the store is read
//! afterwards the way the NEXT request would read it, so what is pinned is the emulator's
//! HTTP behaviour and that the answer came from persisted state.

use serde_json::json;
use service_com_amazonaws_sagemakerjobruntime_agenticrftruntimeservice::state;
use service_com_amazonaws_sagemakerjobruntime_agenticrftruntimeservice::ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState as ServiceState;
use smithy_server_runtime::MultiServiceRouter;

// The shared harness: the wire-answer reduction and the job-directory setup every suite
// of this crate drives (`tests/all/harness.rs`).
use crate::harness::{
    create_job, delete_job, job_arn, mounted_service, send, Reply, ACCOUNT, COMPLETE_ROLLOUT_PATH,
    EVALUATION_CATEGORY, JOB_ARN_HEADER, REGION, ROLLOUT_CATEGORY, SAMPLE_PATH, SAMPLE_STREAM_PATH,
    TRAJECTORY_ID_HEADER, UPDATE_REWARD_PATH,
};

async fn sample(
    router: &MultiServiceRouter,
    path: &str,
    job_arn: &str,
    trajectory_id: &str,
    payload: &[u8],
) -> Reply {
    send(
        router,
        path,
        &[
            (JOB_ARN_HEADER, job_arn),
            (TRAJECTORY_ID_HEADER, trajectory_id),
            ("content-type", "application/json"),
        ],
        payload.to_vec(),
    )
    .await
}

/// An OpenAI-compatible chat-completions request body.
fn chat_payload(text: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({ "messages": [{ "role": "user", "content": text }] }))
        .expect("a serializable payload")
}

/// RULE (the refused half): a well-formed `JobArn` that resolves to no created job is
/// refused `400 ValidationException` naming the ARN the request carried, on both sampling
/// operations, and nothing is written.
#[tokio::test]
async fn a_sampling_call_for_a_job_that_was_never_created_is_refused() {
    // Rows differ along WHY the ARN resolves to nothing: the directory is empty, it holds
    // another job of the same category, it holds the same name under the other category,
    // or it held this very job and the job was deleted.
    enum Setup {
        /// Nothing was ever created.
        Empty,
        /// `category`/`name` was created, and the request names something else.
        Created(&'static str, &'static str),
        /// `category`/`name` was created and then deleted.
        Deleted(&'static str, &'static str),
    }

    let rows: [(&str, Setup, String); 5] = [
        (
            "no job was ever created",
            Setup::Empty,
            job_arn("aws", "us-east-1", "000000000000", "AgentRFT", "ghost-run"),
        ),
        (
            "another job of the same category exists",
            Setup::Created("AgentRFT", "rollout-1"),
            job_arn("aws", "us-east-1", "000000000000", "AgentRFT", "rollout-2"),
        ),
        (
            "the name is held under the other category",
            Setup::Created("AgentRFTEvaluation", "rollout-1"),
            job_arn("aws", "us-east-1", "000000000000", "AgentRFT", "rollout-1"),
        ),
        (
            "the job was created and then deleted",
            Setup::Deleted("AgentRFT", "finished-run"),
            job_arn("aws", "us-east-1", "000000000000", "AgentRFT", "finished-run"),
        ),
        (
            "a job of another account that was never created",
            Setup::Empty,
            job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "ghost-run-2"),
        ),
    ];

    for (case, setup, arn) in rows {
        for path in [SAMPLE_PATH, SAMPLE_STREAM_PATH] {
            let (engine, router) = mounted_service();
            match setup {
                Setup::Empty => {}
                Setup::Created(category, name) => create_job(&engine, category, name),
                Setup::Deleted(category, name) => {
                    create_job(&engine, category, name);
                    delete_job(&engine, category, name);
                }
            }

            let reply = sample(&router, path, &arn, "traj-1", &chat_payload("go")).await;
            assert_eq!(
                (reply.status, reply.error_code().as_str()),
                (400, "ValidationException"),
                "case {case:?} on {path}: expected 400 ValidationException for an ARN that \
                 resolves to no job, got {} {:?} / {}",
                reply.status,
                reply.error_type,
                reply.text()
            );
            assert_eq!(
                reply.content_type.as_deref(),
                Some("application/json"),
                "case {case:?} on {path}: expected a restJson1 error document, got {:?}",
                reply.content_type
            );
            assert!(
                reply.message().contains(&arn),
                "case {case:?} on {path}: expected the refusal to name the requested jobArn \
                 {arn:?}, got {:?}",
                reply.message()
            );
            let held = engine.state::<ServiceState>().lock().trajectories.len();
            assert_eq!(
                held, 0,
                "case {case:?} on {path}: expected a refused call to capture no turn, got \
                 {held} trajectory/ies"
            );
        }
    }

    // The requirement is the status, the error code and that the `Message` names the
    // request's own JobArn; this one row also pins the whole sentence the recording shows,
    // so the rows above cannot pass on a message that merely happens to quote the ARN.
    let (_engine, router) = mounted_service();
    let arn = job_arn("aws", "us-east-1", "000000000000", "AgentRFT", "ghost-run");
    let reply = sample(&router, SAMPLE_PATH, &arn, "traj-1", &chat_payload("go")).await;
    assert_eq!(
        reply.message(),
        format!("Could not find job with jobArn {arn}"),
        "case \"the whole refusal sentence\": got {:?}",
        reply.message()
    );
}

/// RULE (the served half): once the control plane has created the job, every `JobArn` the
/// modelled constraints admit for it is served and captured on its own trajectory — the
/// refusals above are about the job existing, not about the ARN's spelling.
#[tokio::test]
async fn a_sampling_call_for_a_created_job_is_served_however_the_arn_addresses_it() {
    // The run segment at its 63-character maximum: `[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}`.
    let long_name = format!("r{}", "a".repeat(62));

    // Rows differ along the job's category and name characters and along the account the
    // ARN was addressed through: an emulator serves one account, so a job it created
    // resolves however a caller addresses it within the partition and Region it serves.
    let rows: Vec<(&str, &str, String, String)> = vec![
        (
            "the ARN the control plane minted",
            ROLLOUT_CATEGORY,
            "rollout-1".to_string(),
            job_arn("aws", "us-east-1", "000000000000", "AgentRFT", "rollout-1"),
        ),
        (
            "the evaluation category",
            EVALUATION_CATEGORY,
            "eval-1".to_string(),
            job_arn(
                "aws",
                "us-east-1",
                "000000000000",
                "AgentRFTEvaluation",
                "eval-1",
            ),
        ),
        (
            "addressed through a third account",
            ROLLOUT_CATEGORY,
            "rollout-2".to_string(),
            job_arn("aws", "us-east-1", "210987654321", "AgentRFT", "rollout-2"),
        ),
        (
            "addressed through another account",
            ROLLOUT_CATEGORY,
            "rollout-3".to_string(),
            job_arn("aws", "us-east-1", "123456789012", "AgentRFT", "rollout-3"),
        ),
        (
            "addressed through a third account",
            ROLLOUT_CATEGORY,
            "rollout-4".to_string(),
            job_arn("aws", "us-east-1", "000000000001", "AgentRFT", "rollout-4"),
        ),
        (
            "a name at its 63-character maximum",
            ROLLOUT_CATEGORY,
            long_name.clone(),
            job_arn("aws", "us-east-1", "000000000000", "AgentRFT", &long_name),
        ),
        (
            "a name of one character",
            ROLLOUT_CATEGORY,
            "r".to_string(),
            job_arn("aws", "us-east-1", "000000000000", "AgentRFT", "r"),
        ),
    ];

    for (case, category, name, arn) in rows {
        for (path, streamed, expected_content_type) in [
            (SAMPLE_PATH, false, state::JSON_CONTENT_TYPE),
            (SAMPLE_STREAM_PATH, true, state::EVENT_STREAM_CONTENT_TYPE),
        ] {
            let (engine, router) = mounted_service();
            create_job(&engine, category, &name);

            let served = sample(&router, path, &arn, "traj-1", &chat_payload("go")).await;
            assert_eq!(
                served.status,
                200,
                "case {case:?} on {path}: expected 200 for a job the control plane created, \
                 got {} {:?} / {}",
                served.status,
                served.error_type,
                served.text()
            );
            assert_eq!(
                served.content_type.as_deref(),
                Some(expected_content_type),
                "case {case:?} on {path}: expected Content-Type {expected_content_type:?}, got \
                 {:?}",
                served.content_type
            );

            // The turn the call served is the one the store holds, under THIS ARN.
            let store = engine.state::<ServiceState>();
            let guard = store.lock();
            let trajectory = guard.trajectory(&arn, "traj-1").unwrap_or_else(|| {
                panic!("case {case:?} on {path}: expected a trajectory under the ARN the call carried")
            });
            assert_eq!(
                (trajectory.turns.len(), trajectory.turns[0].streamed),
                (1, streamed),
                "case {case:?} on {path}: expected one captured turn with streamed={streamed}, \
                 got {:?}",
                trajectory.turns
            );
            assert_eq!(
                trajectory.turns[0].response_body, served.body,
                "case {case:?} on {path}: expected the served body to be the recorded one, got \
                 {} served vs {} recorded byte(s)",
                served.body.len(),
                trajectory.turns[0].response_body.len()
            );
        }
    }
}

// ---------------------------------------------------------------------------
// WHICH modelled error an absent resource is reported through
// ---------------------------------------------------------------------------

/// What this service's OWN store holds for the pair a call names, which is the dimension
/// the job's absence is decided independently of.
#[derive(Debug, Clone, Copy)]
enum Held {
    /// Nothing at all.
    Nothing,
    /// A trajectory of the very pair the call names, holding one captured turn.
    ThisPair,
    /// A trajectory of ANOTHER trajectory id under the same ARN.
    AnotherPair,
}

/// One captured turn, for seeding a trajectory the store already holds.
fn seeded_turn(at: std::time::SystemTime) -> state::Turn {
    state::Turn {
        request_body: b"{}".to_vec(),
        request_content_type: Some(state::JSON_CONTENT_TYPE.to_string()),
        response_body: b"{}".to_vec(),
        response_content_type: Some(state::JSON_CONTENT_TYPE.to_string()),
        streamed: false,
        index: 0,
        at,
    }
}

/// Put `trajectory_id` in the store under `arn`, holding one turn and still in progress —
/// seeded directly rather than sampled, because the job the row addresses does not exist
/// and so no sampling call could establish it.
fn seed_trajectory(engine: &engine::InMemoryEngine, arn: &str, trajectory_id: &str) {
    let now = std::time::SystemTime::now();
    let mut trajectory = state::Trajectory::new(arn, trajectory_id, now);
    trajectory.turns.push(seeded_turn(now));
    engine
        .state::<ServiceState>()
        .lock()
        .trajectories
        .insert(state::trajectory_key(trajectory_id), trajectory);
}

/// One `CompleteRollout` call asking for `status`.
async fn complete_rollout(
    router: &MultiServiceRouter,
    arn: &str,
    trajectory_id: &str,
    status: &str,
) -> Reply {
    let body = json!({
        "TrajectoryId": trajectory_id,
        "Status": status,
        "ClientToken": "tok-complete",
    });
    send(
        router,
        COMPLETE_ROLLOUT_PATH,
        &[(JOB_ARN_HEADER, arn), ("content-type", "application/json")],
        serde_json::to_vec(&body).expect("a serializable body"),
    )
    .await
}

/// One `UpdateReward` call carrying one reward value.
async fn update_reward(router: &MultiServiceRouter, arn: &str, trajectory_id: &str) -> Reply {
    let body = json!({
        "TrajectoryId": trajectory_id,
        "Rewards": [1.0],
        "ClientToken": "tok-reward",
    });
    send(
        router,
        UPDATE_REWARD_PATH,
        &[(JOB_ARN_HEADER, arn), ("content-type", "application/json")],
        serde_json::to_vec(&body).expect("a serializable body"),
    )
    .await
}

/// The error code the model declares for an absent resource, which an error set alone
/// would suggest for every absence
/// (`smithy_query(query="operation",operation="Sample")`: `ResourceNotFoundException`,
/// `httpError` 404) — written out so a row can assert WHICH absence it answers.
const ABSENCE_CODE: &str = "ResourceNotFoundException";

/// RULE: which modelled error a refusal carries follows the resource that is absent and
/// the operation reporting it, not the operation's error set. Both sampling operations
/// declare the 404 `ResourceNotFoundException` as well as the 400 `ValidationException`,
/// and a `JobArn` that resolves to no created job is answered the 400 naming that ARN —
/// the answer the service serves for a well-formed ARN no job was created for — whatever
/// this service's own store holds for the pair, because the job is what could not be
/// resolved. The 404 is the class the rollout-lifecycle pair reports the absence of the
/// resource IT is served by, the trajectory: a pair the store holds a record for is served
/// or refused on that record's own state, never reported absent.
///
/// Rows differ along what this service's store holds for the pair (nothing, the very pair,
/// another pair of the same ARN) and along the job's category, account and name length —
/// none of which changes which error either family answers with.
#[tokio::test]
async fn the_modelled_error_follows_the_absent_resource_not_the_error_set() {
    let long_name = format!("g{}", "h".repeat(62));
    // The trajectory id at its modelled maximum (`TrajectoryId`, `@length` 1..256).
    let at_max_id = "t".repeat(256);
    let rows: [(&str, Held, String, String); 4] = [
        (
            "the store holds nothing for the pair",
            Held::Nothing,
            job_arn("aws", REGION, ACCOUNT, ROLLOUT_CATEGORY, "absent-run"),
            "traj-1".to_string(),
        ),
        (
            "the store holds a trajectory of this very pair",
            Held::ThisPair,
            job_arn(
                "aws",
                REGION,
                "123456789012",
                EVALUATION_CATEGORY,
                "absent-eval",
            ),
            "traj-held".to_string(),
        ),
        (
            "the store holds another pair of the same ARN",
            Held::AnotherPair,
            job_arn("aws", REGION, "210987654321", ROLLOUT_CATEGORY, &long_name),
            "traj-other".to_string(),
        ),
        (
            "a trajectory id at the modelled 256 maximum",
            Held::Nothing,
            job_arn("aws", REGION, ACCOUNT, ROLLOUT_CATEGORY, "g"),
            at_max_id.clone(),
        ),
    ];

    for (case, held, arn, trajectory_id) in rows {
        let trajectory_id = trajectory_id.as_str();
        let (engine, router) = mounted_service();
        match held {
            Held::Nothing => {}
            Held::ThisPair => seed_trajectory(&engine, &arn, trajectory_id),
            Held::AnotherPair => seed_trajectory(&engine, &arn, "traj-elsewhere"),
        }

        // The sampling pair could not route the turn to a job, so the JOB is what it
        // reports — through the class the service answers that condition with, not through
        // the absence code its error set also declares.
        for path in [SAMPLE_PATH, SAMPLE_STREAM_PATH] {
            let reply = sample(&router, path, &arn, trajectory_id, &chat_payload("go")).await;
            assert_eq!(
                (reply.status, reply.error_code(), reply.message()),
                (
                    400,
                    "ValidationException".to_string(),
                    state::job_not_found_message(&arn)
                ),
                "case {case:?} on {path}: expected the job-not-found refusal naming the ARN \
                 rather than the {ABSENCE_CODE} the error set also declares, got {} {:?} / {}",
                reply.status,
                reply.error_type,
                reply.text()
            );
        }

        // The rollout-lifecycle pair reports the TRAJECTORY, so what it answers follows
        // from whether this store holds a record for the pair — and not from the job the
        // directory holds none for.
        let sealed = complete_rollout(&router, &arn, trajectory_id, "ready").await;
        if matches!(held, Held::ThisPair) {
            assert_eq!(
                sealed.status,
                200,
                "case {case:?}: expected a pair this store holds to be sealed from its own \
                 record, got {} {:?} / {}",
                sealed.status,
                sealed.error_type,
                sealed.text()
            );
            // A record that exists is never reported absent: the reward submission of the
            // sealed pair is answered on the record's state.
            let rewarded = update_reward(&router, &arn, trajectory_id).await;
            assert_ne!(
                rewarded.error_code(),
                ABSENCE_CODE,
                "case {case:?}: expected a held trajectory not to be reported absent, got {} \
                 {:?} / {}",
                rewarded.status,
                rewarded.error_type,
                rewarded.text()
            );
        } else {
            for (operation, reply) in [
                ("CompleteRollout", sealed),
                (
                    "UpdateReward",
                    update_reward(&router, &arn, trajectory_id).await,
                ),
            ] {
                assert_eq!(
                    (reply.status, reply.error_code(), reply.message()),
                    (
                        404,
                        ABSENCE_CODE.to_string(),
                        state::trajectory_not_found_message(trajectory_id)
                    ),
                    "case {case:?}/{operation}: expected the trajectory-absent refusal naming \
                     the trajectory and the account, got {} {:?} / {}",
                    reply.status,
                    reply.error_type,
                    reply.text()
                );
            }
        }
    }
}
