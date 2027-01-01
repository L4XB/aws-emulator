// SPDX-License-Identifier: CC0-1.0

//! A trajectory id belongs to the JOB that established it, account-wide.
//!
//! RULE: a `TrajectoryId` names one trajectory of the ACCOUNT, and the job whose call first
//! establishes a trajectory under it — a sampling call capturing the first turn, or the
//! `CompleteRollout` that marks a rollout failed — owns it from then on. To every other job
//! that id names nothing of its own: a call that can only be served by a record
//! (`UpdateReward`, and the `CompleteRollout` claiming the rollout completed successfully)
//! is answered `404 ResourceNotFoundException` with the trajectory-absent sentence, and the
//! `failed` mark — which is admitted whether or not it has anything to establish — answers
//! `200` with the empty output while establishing NOTHING: it neither moves the owner's
//! trajectory nor lays down a second record under that id. The non-owning job's OWN ids
//! resolve as ever.
//!
//! The ARN STRING a call spells its job with is not what owns anything: two ARNs that
//! resolve to one job own one set of trajectories, which is pinned in
//! `job_identity_keys_the_trajectory.rs`. Rows here differ along what makes the second job
//! ANOTHER job (its name, its category, both at once through another account), along how
//! the owner established the id (a captured turn, or the `failed` mark of a rollout nothing
//! sampled) and along the trajectory id's length (both modelled `@length` bounds of
//! `TrajectoryId` and an ordinary one).

use serde_json::json;
use service_com_amazonaws_sagemakerjobruntime_agenticrftruntimeservice::state;
use service_com_amazonaws_sagemakerjobruntime_agenticrftruntimeservice::ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState as ServiceState;
use smithy_server_runtime::MultiServiceRouter;

// The shared harness: the wire-answer reduction and the job-directory setup every suite
// of this crate drives (`tests/all/harness.rs`).
use crate::harness::{
    create_job_at_arn, job_arn, minted_job_arn, mounted_service, send, Reply, ACCOUNT,
    COMPLETE_ROLLOUT_PATH, EVALUATION_CATEGORY, JOB_ARN_HEADER, REGION, ROLLOUT_CATEGORY,
    SAMPLE_PATH, TRAJECTORY_ID_HEADER, UPDATE_REWARD_PATH,
};

/// One `Sample` call, which is what captures a turn on the trajectory.
async fn sample(router: &MultiServiceRouter, job: &str, trajectory_id: &str) -> Reply {
    send(
        router,
        SAMPLE_PATH,
        &[
            (JOB_ARN_HEADER, job),
            (TRAJECTORY_ID_HEADER, trajectory_id),
            ("content-type", "application/json"),
        ],
        serde_json::to_vec(&json!({ "messages": [{ "role": "user", "content": "go" }] }))
            .expect("a serializable payload"),
    )
    .await
}

/// One `CompleteRollout` call asking for `status`.
async fn complete_rollout(
    router: &MultiServiceRouter,
    job: &str,
    trajectory_id: &str,
    status: &str,
) -> Reply {
    send(
        router,
        COMPLETE_ROLLOUT_PATH,
        &[
            (JOB_ARN_HEADER, job),
            ("content-type", "application/json"),
        ],
        serde_json::to_vec(&json!({
            "TrajectoryId": trajectory_id,
            "Status": status,
            "ClientToken": "tok-complete",
        }))
        .expect("a serializable body"),
    )
    .await
}

/// One `UpdateReward` call carrying `rewards`.
async fn update_reward(
    router: &MultiServiceRouter,
    job: &str,
    trajectory_id: &str,
    rewards: &[f64],
) -> Reply {
    send(
        router,
        UPDATE_REWARD_PATH,
        &[
            (JOB_ARN_HEADER, job),
            ("content-type", "application/json"),
        ],
        serde_json::to_vec(&json!({
            "TrajectoryId": trajectory_id,
            "Rewards": rewards,
            "ClientToken": "tok-reward",
        }))
        .expect("a serializable body"),
    )
    .await
}

/// What the store holds for the trajectory `job` / `trajectory_id` — `None` when that job
/// has none under the id — read the way the next request would read it.
#[derive(Debug, PartialEq)]
struct Held {
    status: String,
    completion_status: Option<String>,
    turns: usize,
}

fn held(engine: &engine::InMemoryEngine, job: &str, trajectory_id: &str) -> Option<Held> {
    let store = engine.state::<ServiceState>();
    let guard = store.lock();
    let trajectory = guard.trajectory(job, trajectory_id)?;
    Some(Held {
        status: trajectory.status.as_str().to_string(),
        completion_status: trajectory
            .completion_status
            .map(|status| status.as_str().to_string()),
        turns: trajectory.turns.len(),
    })
}

/// The sentence this service reports an id it holds no trajectory of the calling job under
/// with.
///
/// Written out here rather than taken from the service, so the suite pins the wording: the
/// fixed text is "Trajectory " / " not found for account ", with the trajectory id taken
/// from the request and the account the call is served for.
fn not_found_sentence(trajectory_id: &str) -> String {
    format!("Trajectory {trajectory_id} not found for account {ACCOUNT}")
}

/// The sentence a rollout-lifecycle call is refused with when the trajectory's current
/// status does not admit the transition it asks for, written out for the same reason.
fn transition_sentence(trajectory_id: &str, target: &str, current: &str) -> String {
    format!("Cannot transition trajectory {trajectory_id} to {target} from current status: {current}")
}

/// How the owning job establishes the trajectory under the shared id.
#[derive(Debug, Clone, Copy)]
enum Established {
    /// A sampling call captured the rollout's first turn, leaving it in progress.
    BySampling,
    /// The `failed` mark of a rollout nothing sampled, which establishes the record and its
    /// terminal status in one step.
    ByFailedMark,
}

/// One row: the job that owns the id, the job that then names it, and how the id came to be.
struct Row {
    case: &'static str,
    /// The ARN of the job that establishes the shared id.
    owner: String,
    /// The ARN of the job that then names it — another job in every row.
    other: String,
    /// The id the owner establishes and the other job names.
    shared: String,
    /// An id of the other job's own, which it establishes itself.
    own: &'static str,
    established: Established,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "another job name, the id established by a failed mark",
            owner: minted_job_arn(ROLLOUT_CATEGORY, "owner-run"),
            other: minted_job_arn(ROLLOUT_CATEGORY, "other-run"),
            shared: "shared-id".to_string(),
            own: "other-own-id",
            established: Established::ByFailedMark,
        },
        Row {
            case: "another job category, the id established by a captured turn",
            owner: minted_job_arn(ROLLOUT_CATEGORY, "rollout-run"),
            other: minted_job_arn(EVALUATION_CATEGORY, "rollout-run"),
            // `TrajectoryId` is `@length` 1..256.
            shared: "s".to_string(),
            own: "e",
            established: Established::BySampling,
        },
        Row {
            case: "another job name through another account, the id at the modelled maximum",
            owner: minted_job_arn(ROLLOUT_CATEGORY, "long-id-run"),
            other: job_arn("aws", REGION, "210987654321", ROLLOUT_CATEGORY, "far-run"),
            shared: "s".repeat(256),
            own: "far-own-id",
            established: Established::ByFailedMark,
        },
        Row {
            case: "another evaluation job, the id established by a captured turn",
            owner: minted_job_arn(EVALUATION_CATEGORY, "eval-owner"),
            other: minted_job_arn(EVALUATION_CATEGORY, "eval-other"),
            shared: "eval-shared".to_string(),
            own: "eval-own",
            established: Established::BySampling,
        },
    ]
}

/// RULE (the suite's own, stated in full at the top of this file): the job that established
/// a trajectory id owns it account-wide, so another job's `failed` mark of that id is
/// admitted and establishes nothing, and every later call of that job naming it is answered
/// the trajectory-absent 404.
#[tokio::test]
async fn a_trajectory_id_is_owned_by_the_job_that_established_it() {
    for row in rows() {
        let case = row.case;
        let shared = row.shared.as_str();
        let (engine, router) = mounted_service();
        // Both jobs exist, so nothing here is refused for a job the control plane never
        // created: what a row varies is which job a call names.
        create_job_at_arn(&engine, &row.owner);
        create_job_at_arn(&engine, &row.other);

        // The owner establishes the id, by the creator the row names.
        let (owner_status, owner_turns) = match row.established {
            Established::BySampling => {
                let served = sample(&router, &row.owner, shared).await;
                assert_eq!(
                    served.status,
                    200,
                    "case {case:?}: expected the owner's turn to answer 200, got {} / {}",
                    served.status,
                    served.text()
                );
                ("in_progress", 1)
            }
            Established::ByFailedMark => {
                let marked = complete_rollout(&router, &row.owner, shared, "failed").await;
                assert_eq!(
                    (marked.status, marked.error_code()),
                    (200, String::new()),
                    "case {case:?}: expected the owner's mark to answer 200, got {} {:?} / {}",
                    marked.status,
                    marked.error_type,
                    marked.text()
                );
                ("failed", 0)
            }
        };
        let owned = held(&engine, &row.owner, shared);
        assert_eq!(
            owned,
            Some(Held {
                status: owner_status.to_string(),
                completion_status: (owner_status == "failed").then(|| "failed".to_string()),
                turns: owner_turns,
            }),
            "case {case:?}: expected the owner to hold the established trajectory, got {owned:?}"
        );

        // The other job's `failed` mark of the SAME id is admitted and establishes nothing.
        let marked = complete_rollout(&router, &row.other, shared, "failed").await;
        assert_eq!(
            (marked.status, marked.error_code(), marked.text()),
            (200, String::new(), "{}".to_string()),
            "case {case:?}: expected the other job's failed mark to answer 200 with the empty \
             output, got {} {:?} / {}",
            marked.status,
            marked.error_type,
            marked.text()
        );
        let for_other = held(&engine, &row.other, shared);
        assert_eq!(
            for_other, None,
            "case {case:?}: expected the other job's mark to establish nothing, got {for_other:?}"
        );

        // So every later call of that job naming the id is answered the trajectory-absent
        // 404 — the reward submission that can only score a record, and the seal that claims
        // a rollout ran.
        for (operation, reply) in [
            (
                "UpdateReward",
                update_reward(&router, &row.other, shared, &[1.0]).await,
            ),
            (
                "CompleteRollout ready",
                complete_rollout(&router, &row.other, shared, "ready").await,
            ),
        ] {
            assert_eq!(
                (reply.status, reply.error_code(), reply.message()),
                (
                    404,
                    "ResourceNotFoundException".to_string(),
                    not_found_sentence(shared)
                ),
                "case {case:?}/{operation}: expected the trajectory-absent 404, got {} {:?} / {}",
                reply.status,
                reply.error_type,
                reply.text()
            );
        }

        // The other job's OWN id resolves as ever: its mark establishes it and seals it, and
        // the reward submission that follows is answered by that seal.
        let own_mark = complete_rollout(&router, &row.other, row.own, "failed").await;
        assert_eq!(
            (own_mark.status, own_mark.error_code()),
            (200, String::new()),
            "case {case:?}: expected the other job's own mark to answer 200, got {} {:?} / {}",
            own_mark.status,
            own_mark.error_type,
            own_mark.text()
        );
        let own_reward = update_reward(&router, &row.other, row.own, &[1.0]).await;
        assert_eq!(
            (own_reward.status, own_reward.error_code(), own_reward.message()),
            (
                400,
                "ValidationException".to_string(),
                transition_sentence(row.own, "reward_received", "failed")
            ),
            "case {case:?}: expected the other job's own sealed rollout to refuse a reward, got \
             {} {:?} / {}",
            own_reward.status,
            own_reward.error_type,
            own_reward.text()
        );

        // And the owner still sees the shared id as its own trajectory, exactly as it left
        // it: the store holds one record for it and one for the other job's own id.
        let still = held(&engine, &row.owner, shared);
        assert_eq!(
            still, owned,
            "case {case:?}: expected the owner's trajectory to be untouched, got {still:?}"
        );
        let census = engine.state::<ServiceState>().lock().trajectories.len();
        assert_eq!(
            census, 2,
            "case {case:?}: expected the store to hold the shared id and the other job's own id, \
             got {census}"
        );
        // Which is what the store keys by: the id alone, with the owning job on the record.
        let store = engine.state::<ServiceState>();
        let guard = store.lock();
        let owner_of_shared = guard
            .trajectories
            .get(&state::trajectory_key(shared))
            .map(|trajectory| trajectory.job.clone());
        assert_eq!(
            owner_of_shared.as_deref(),
            Some(state::job_identity(&row.owner)),
            "case {case:?}: expected the record under the shared id to belong to the owning job \
             {:?}, got {owner_of_shared:?}",
            state::job_identity(&row.owner)
        );
    }
}
