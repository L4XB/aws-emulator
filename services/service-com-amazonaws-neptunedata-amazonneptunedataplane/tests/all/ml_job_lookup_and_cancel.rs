// SPDX-License-Identifier: CC0-1.0

//! The neptunedata Neptune ML per-id JOB endpoints, end to end over HTTP.
//!
//! RULE: every per-id Neptune ML job endpoint resolves the required `id` label against the
//! registry of the job KIND its own route names — `/ml/dataprocessing/{id}`,
//! `/ml/modeltraining/{id}` and `/ml/modeltransform/{id}`, each with a GET that reports the
//! job and a DELETE that cancels it. An id that registry does not hold is refused HTTP 404
//! `MLResourceNotFoundException` with the fixed message, whatever the id looks like and
//! whatever else the request carries, and the refusal writes nothing. An id it does hold is
//! answered from that record: the GET reports the job's own id, status and resource, and the
//! DELETE stops the job, which is reported as stopping until the span that stop takes has
//! passed and stopped afterwards.
//!
//! Every case goes through the router, so it exercises routing, deserialization, the
//! handler, the persisted state and serialization — the same path a client takes. The
//! registries are seeded the way the operations that MINT these jobs write them, which is
//! the only place such ids can come from; standing the emulator up and writing one job
//! record is the shared ML job harness's job (`crate::ml_job_list_harness`).

use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::Value;
use service_com_amazonaws_neptunedata_amazonneptunedataplane::state::{
    ComAmazonawsNeptunedataAmazonneptunedataplaneState, MlJobRecord, CANCELLATION_ACCEPTED,
    ML_JOB_STATUS_COMPLETED, ML_JOB_STATUS_FAILED, ML_JOB_STATUS_STOPPED, ML_JOB_STATUS_STOPPING,
    ML_RESOURCE_NOT_FOUND_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::ml_job_list_harness::{
    emulator, record, Emulator, JobRegistry, NEPTUNE_ROLE_ARN, SIGNED_FOR_NEPTUNE_DB,
};

/// The error class every one of these endpoints refuses an unknown id with.
/// Source: smithy_query(query="operation", operation="GetMLDataProcessingJob,...") —
/// `MLResourceNotFoundException` with @httpError 404 on each of the six operations.
const NOT_FOUND_CODE: &str = "MLResourceNotFoundException";

/// How long a poll for a clock-owed transition waits before giving up: many times over the
/// span the transition is due in, so a loaded or slow host still reaches it. Only a
/// transition that never falls due spends it; one that does ends the poll as soon as it is
/// seen.
const POLL_DEADLINE: Duration = Duration::from_secs(180);

/// How long one poll waits before looking again. Short next to [`POLL_DEADLINE`], so the
/// test ends as soon as the condition holds rather than after a fixed wait.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// What the emulator answered: the HTTP status and the body, as JSON when it is JSON.
struct Answer {
    status: u16,
    body: Value,
    text: String,
}

impl Answer {
    /// The wire error code (`__type`) without its shape namespace, or the empty string when
    /// the body is not a modelled error.
    fn error_code(&self) -> &str {
        self.body["__type"]
            .as_str()
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
    }

    /// The member a client reads as the error's message.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    /// The modelled `detailedMessage` member.
    fn detailed_message(&self) -> &str {
        self.body["detailedMessage"].as_str().unwrap_or_default()
    }

    /// The `status` member of a job answer.
    fn status_member(&self) -> &str {
        self.body["status"].as_str().unwrap_or_default()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str) -> Answer {
    let request = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "neptune-db.us-east-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_NEPTUNE_DB)
        .body(Bytes::new())
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body().to_vec();
    Answer {
        status,
        body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        text: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

/// One kind of Neptune ML job: the route segment that names it, the registry that holds it
/// and the output member its GET reports the job's own resource under.
#[derive(Debug, Clone, Copy)]
struct Kind {
    path: &'static str,
    registry: JobRegistry,
    member: &'static str,
}

/// The three kinds, which is every per-id ML job route this service models.
/// Source: smithy_query(query="operation", ...) — GET/DELETE `/ml/dataprocessing/{id}`,
/// `/ml/modeltraining/{id}` and `/ml/modeltransform/{id}`, whose GET outputs carry the job's
/// own resource under `processingJob`, `hpoJob` and `remoteModelTransformJob`.
const KINDS: [Kind; 3] = [
    Kind {
        path: "dataprocessing",
        registry: JobRegistry::DataProcessing,
        member: "processingJob",
    },
    Kind {
        path: "modeltraining",
        registry: JobRegistry::ModelTraining,
        member: "hpoJob",
    },
    Kind {
        path: "modeltransform",
        registry: JobRegistry::ModelTransform,
        member: "remoteModelTransformJob",
    },
];

/// Put one job of `kind` in its registry, the way the operation that MINTS such a job writes
/// it, and hand the record back so a case can assert the answer against it.
fn seed(engine: &engine::InMemoryEngine, kind: &Kind, id: &str, status: &str) -> MlJobRecord {
    let seeded = record(kind.registry, id, SystemTime::now(), status);
    let state = engine.state::<ComAmazonawsNeptunedataAmazonneptunedataplaneState>();
    let mut store = state.lock();
    let registry = match kind.registry {
        JobRegistry::DataProcessing => &mut store.ml.data_processing_jobs,
        JobRegistry::ModelTraining => &mut store.ml.model_training_jobs,
        JobRegistry::ModelTransform => &mut store.ml.model_transform_jobs,
    };
    registry.insert(id.to_string(), seeded.clone());
    seeded
}

/// The job `id` names in the registry of `kind`, as the store holds it.
fn held(engine: &engine::InMemoryEngine, kind: &Kind, id: &str) -> Option<MlJobRecord> {
    let state = engine.state::<ComAmazonawsNeptunedataAmazonneptunedataplaneState>();
    let store = state.lock();
    let registry = match kind.registry {
        JobRegistry::DataProcessing => &store.ml.data_processing_jobs,
        JobRegistry::ModelTraining => &store.ml.model_training_jobs,
        JobRegistry::ModelTransform => &store.ml.model_transform_jobs,
    };
    registry.get(id).cloned()
}

/// How many jobs the registry of `kind` holds.
fn held_count(engine: &engine::InMemoryEngine, kind: &Kind) -> usize {
    let state = engine.state::<ComAmazonawsNeptunedataAmazonneptunedataplaneState>();
    let store = state.lock();
    match kind.registry {
        JobRegistry::DataProcessing => store.ml.data_processing_jobs.len(),
        JobRegistry::ModelTraining => store.ml.model_training_jobs.len(),
        JobRegistry::ModelTransform => store.ml.model_transform_jobs.len(),
    }
}

/// Look at the job's reported status until it is `wanted`, or [`POLL_DEADLINE`] passes.
/// Waits for the CONDITION rather than for a span, so a host of any speed reaches it.
async fn poll_until_status(
    router: &MultiServiceRouter,
    kind: &Kind,
    id: &str,
    wanted: &str,
) -> String {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let answer = call(router, "GET", &format!("/ml/{}/{id}", kind.path)).await;
        let seen = answer.status_member().to_string();
        if seen == wanted || Instant::now() >= deadline {
            return seen;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The ids no job has. The rows differ along the FORM of the id — a plain name, the uuid
/// form this plane mints ids in, one carrying the punctuation an opaque id may hold, the
/// shortest an id can be, a long one, and one differing from a seeded id only in case,
/// because an id is opaque and compared as presented.
fn unknown_ids() -> Vec<String> {
    vec![
        "sim2real-ml-ghost-7".to_string(),
        "00000000-0000-4000-8000-000000000000".to_string(),
        "job.with.dots_and-underscores".to_string(),
        "a".to_string(),
        "j".repeat(200),
        "SEEDED-JOB".to_string(),
    ]
}

/// The query strings a request may carry on top of the id: none, the IAM role Neptune
/// reaches SageMaker through, and both values of the cancel's own `clean` flag. None of them
/// decides whether the id names a job, so each must be refused the same way.
fn queries() -> Vec<String> {
    vec![
        String::new(),
        format!("?neptuneIamRoleArn={NEPTUNE_ROLE_ARN}"),
        "?clean=true".to_string(),
        "?clean=false".to_string(),
    ]
}

#[tokio::test]
async fn an_unknown_job_id_is_refused_404_by_every_per_id_ml_job_endpoint() {
    let Emulator { router, engine } = emulator();
    // One job IS held, so what the refusals below are refused for is the id they name rather
    // than an engine that holds nothing at all.
    seed(&engine, &KINDS[0], "seeded-job", "InProgress");

    for kind in &KINDS {
        for id in unknown_ids() {
            for query in queries() {
                for method in ["GET", "DELETE"] {
                    let uri = format!("/ml/{}/{id}{query}", kind.path);
                    let answer = call(&router, method, &uri).await;
                    assert_eq!(
                        answer.status, 404,
                        "case {method} {uri}: an id no job has must be refused 404, got {} \
                         with body {:?}",
                        answer.status, answer.text
                    );
                    assert_eq!(
                        answer.error_code(),
                        NOT_FOUND_CODE,
                        "case {method} {uri}: expected {NOT_FOUND_CODE}, got {:?}",
                        answer.text
                    );
                    // The message for this error class is fixed text: it names no id and
                    // carries nothing from the request or from state.
                    assert_eq!(
                        answer.message(),
                        ML_RESOURCE_NOT_FOUND_MESSAGE,
                        "case {method} {uri}: expected {ML_RESOURCE_NOT_FOUND_MESSAGE:?}, got \
                         {:?}",
                        answer.message()
                    );
                    assert_eq!(
                        answer.detailed_message(),
                        ML_RESOURCE_NOT_FOUND_MESSAGE,
                        "case {method} {uri}: expected detailedMessage \
                         {ML_RESOURCE_NOT_FOUND_MESSAGE:?}, got {:?}",
                        answer.detailed_message()
                    );
                }
                // A refused request wrote nothing: the id it named is still in no registry.
                assert!(
                    held(&engine, kind, &id).is_none(),
                    "case {} {id:?}: a refused request must add no job, the registry holds one",
                    kind.path
                );
            }
        }
    }

    // And the registries hold exactly the one seeded job: no refusal added, moved or
    // retired anything, so the list of data-processing jobs still reports only it.
    assert_eq!(
        held_count(&engine, &KINDS[0]),
        1,
        "the refusals must leave the one seeded job and nothing else"
    );
    assert_eq!(
        held_count(&engine, &KINDS[1]) + held_count(&engine, &KINDS[2]),
        0,
        "the refusals must write nothing into the other registries"
    );
    let listed = call(&router, "GET", "/ml/dataprocessing?maxItems=1024").await;
    assert_eq!(
        listed.body["ids"],
        serde_json::json!(["seeded-job"]),
        "a refused cancel must add no id to the list, got {:?}",
        listed.text
    );
}

#[tokio::test]
async fn a_job_id_one_registry_holds_is_unknown_to_the_other_kinds() {
    // The SAME id in one registry at a time, on an emulator of its own: the per-id endpoints
    // of the other two kinds must still refuse it, because each route resolves its id in its
    // own registry.
    const SHARED_ID: &str = "job-held-by-one-kind";

    for holder in &KINDS {
        let Emulator { router, engine } = emulator();
        seed(&engine, holder, SHARED_ID, "InProgress");

        for kind in &KINDS {
            let uri = format!("/ml/{}/{SHARED_ID}", kind.path);
            let answer = call(&router, "GET", &uri).await;
            if kind.path == holder.path {
                assert_eq!(
                    answer.status, 200,
                    "case GET {uri}: the registry that holds the job answers it, got {} with \
                     {:?}",
                    answer.status, answer.text
                );
            } else {
                assert_eq!(
                    answer.status, 404,
                    "case GET {uri}: a {} job is not a {} job, got {} with {:?}",
                    holder.path, kind.path, answer.status, answer.text
                );
                assert_eq!(
                    answer.error_code(),
                    NOT_FOUND_CODE,
                    "case GET {uri}: expected {NOT_FOUND_CODE}, got {:?}",
                    answer.text
                );
            }
        }
    }
}

/// The statuses a seeded job may carry, which the GET must report as the record holds them.
/// Source: the SageMaker job statuses a Neptune ML job reports under `status` — a job still
/// running, one still to start, and every way one can have ended.
const SEEDED_STATUSES: [&str; 5] = [
    "Pending",
    "InProgress",
    ML_JOB_STATUS_COMPLETED,
    ML_JOB_STATUS_FAILED,
    ML_JOB_STATUS_STOPPED,
];

#[tokio::test]
async fn a_job_the_registry_holds_is_reported_from_its_own_record() {
    let Emulator { router, engine } = emulator();

    for kind in &KINDS {
        for status in SEEDED_STATUSES {
            let id = format!("{}-{}", kind.path, status.to_lowercase());
            let record = seed(&engine, kind, &id, status);

            for query in [String::new(), format!("?neptuneIamRoleArn={NEPTUNE_ROLE_ARN}")] {
                let uri = format!("/ml/{}/{id}{query}", kind.path);
                let answer = call(&router, "GET", &uri).await;
                assert_eq!(
                    answer.status, 200,
                    "case GET {uri}: a job the registry holds is answered, got {} with {:?}",
                    answer.status, answer.text
                );
                assert_eq!(
                    answer.body["id"].as_str(),
                    Some(id.as_str()),
                    "case GET {uri}: expected id {id:?}, got {:?}",
                    answer.text
                );
                assert_eq!(
                    answer.status_member(),
                    status,
                    "case GET {uri}: expected status {status:?}, got {:?}",
                    answer.text
                );
                // The job's own resource comes from the record: its name, its ARN, its
                // status and where it wrote what it produced.
                let resource = &answer.body[kind.member];
                assert_eq!(
                    resource["name"].as_str(),
                    Some(id.as_str()),
                    "case GET {uri}: expected {} name {id:?}, got {:?}",
                    kind.member,
                    answer.text
                );
                assert_eq!(
                    resource["arn"].as_str(),
                    Some(record.arn.as_str()),
                    "case GET {uri}: expected {} arn {:?}, got {:?}",
                    kind.member,
                    record.arn,
                    answer.text
                );
                assert_eq!(
                    resource["status"].as_str(),
                    Some(status),
                    "case GET {uri}: expected {} status {status:?}, got {:?}",
                    kind.member,
                    answer.text
                );
                assert_eq!(
                    resource["outputLocation"].as_str(),
                    record.output_location.as_deref(),
                    "case GET {uri}: expected {} outputLocation {:?}, got {:?}",
                    kind.member,
                    record.output_location,
                    answer.text
                );
            }

            // A read changes nothing a later caller sees: the record still carries the
            // status it was seeded with, and a second read answers the same.
            let again = call(&router, "GET", &format!("/ml/{}/{id}", kind.path)).await;
            assert_eq!(
                again.status_member(),
                status,
                "case {id:?}: a read must not move the job on, got {:?}",
                again.text
            );
            let still = held(&engine, kind, &id).expect("the seeded job is still held");
            assert_eq!(
                still.status, status,
                "case {id:?}: expected the record to still carry {status:?}, got {:?}",
                still.status
            );
            assert!(
                still.cancel.is_none(),
                "case {id:?}: a read must not cancel the job, got {:?}",
                still.cancel
            );
        }
    }
}

#[tokio::test]
async fn a_cancel_stops_the_job_the_registry_holds() {
    let Emulator { router, engine } = emulator();

    for kind in &KINDS {
        // The rows differ along the status the job is running as, because a job that has not
        // ended is one a cancel stops whichever non-terminal status it carries.
        for status in ["Pending", "InProgress"] {
            let id = format!("cancel-{}-{}", kind.path, status.to_lowercase());
            seed(&engine, kind, &id, status);
            let uri = format!("/ml/{}/{id}", kind.path);

            let cancelled = call(&router, "DELETE", &uri).await;
            assert_eq!(
                cancelled.status, 200,
                "case DELETE {uri}: a job the registry holds is cancelled, got {} with {:?}",
                cancelled.status, cancelled.text
            );
            assert_eq!(
                cancelled.status_member(),
                CANCELLATION_ACCEPTED,
                "case DELETE {uri}: expected {CANCELLATION_ACCEPTED:?}, got {:?}",
                cancelled.text
            );

            // The stop is not instant: the job is reported as stopping until the span it
            // takes has passed, and the record remembers when that falls due rather than
            // anything sleeping for it.
            let stopping = call(&router, "GET", &uri).await;
            assert_eq!(
                stopping.status_member(),
                ML_JOB_STATUS_STOPPING,
                "case {uri}: a job a cancel just stopped is stopping, got {:?}",
                stopping.text
            );

            // A second cancel leaves the stop already in flight alone: the @idempotent
            // operation answers the retry exactly like the first call, and the instant the
            // stop falls due does not move.
            let due_before = held(&engine, kind, &id)
                .and_then(|job| job.cancel)
                .map(|cancel| cancel.stopped_at)
                .expect("the cancelled job carries the stop it started");
            let retried = call(&router, "DELETE", &uri).await;
            assert_eq!(
                retried.status_member(),
                CANCELLATION_ACCEPTED,
                "case DELETE {uri} (retry): expected {CANCELLATION_ACCEPTED:?}, got {:?}",
                retried.text
            );
            let due_after = held(&engine, kind, &id)
                .and_then(|job| job.cancel)
                .map(|cancel| cancel.stopped_at)
                .expect("the cancelled job still carries the stop it started");
            assert_eq!(
                due_before, due_after,
                "case DELETE {uri} (retry): a retry must not restart the stop in flight"
            );

            // The clock owes the job the rest of the way to stopped.
            let reached = poll_until_status(&router, kind, &id, ML_JOB_STATUS_STOPPED).await;
            assert_eq!(
                reached, ML_JOB_STATUS_STOPPED,
                "case {uri}: the stop the cancel started must fall due, got {reached:?}"
            );
            // The job is still the registry's: a cancel stops it, it does not forget it.
            assert!(
                held(&engine, kind, &id).is_some(),
                "case {uri}: a cancelled job is still held by its registry"
            );
        }
    }
}

#[tokio::test]
async fn a_cancel_that_cleans_drops_the_artifacts_the_job_wrote() {
    let Emulator { router, engine } = emulator();

    for kind in &KINDS {
        // "If set to TRUE, this flag specifies that all Neptune ML S3 artifacts should be
        // deleted when the job is stopped. The default is FALSE." The rows are the flag's
        // two values and its absence.
        for (query, keeps_artifacts) in [("", true), ("?clean=false", true), ("?clean=true", false)]
        {
            let id = format!("clean-{}-{}", kind.path, keeps_artifacts);
            let record = seed(&engine, kind, &id, "InProgress");
            let uri = format!("/ml/{}/{id}{query}", kind.path);

            let cancelled = call(&router, "DELETE", &uri).await;
            assert_eq!(
                cancelled.status, 200,
                "case DELETE {uri}: expected 200, got {} with {:?}",
                cancelled.status, cancelled.text
            );

            let read = call(&router, "GET", &format!("/ml/{}/{id}", kind.path)).await;
            let reported = read.body[kind.member]["outputLocation"].as_str();
            if keeps_artifacts {
                assert_eq!(
                    reported,
                    record.output_location.as_deref(),
                    "case DELETE {uri}: a stop that does not clean keeps the artifacts, got \
                     {:?}",
                    read.text
                );
            } else {
                assert_eq!(
                    reported, None,
                    "case DELETE {uri}: a stop that cleans deletes the artifacts, got {:?}",
                    read.text
                );
            }
        }
    }
}

#[tokio::test]
async fn a_cancel_of_a_job_that_has_already_ended_changes_nothing() {
    let Emulator { router, engine } = emulator();

    for kind in &KINDS {
        // A job that has reached a status it will not leave has nothing left to stop, so the
        // cancel is a no-op: the status it ended with stands and its artifacts stay.
        for status in [
            ML_JOB_STATUS_COMPLETED,
            ML_JOB_STATUS_FAILED,
            ML_JOB_STATUS_STOPPED,
        ] {
            let id = format!("ended-{}-{}", kind.path, status.to_lowercase());
            let record = seed(&engine, kind, &id, status);
            let uri = format!("/ml/{}/{id}?clean=true", kind.path);

            let cancelled = call(&router, "DELETE", &uri).await;
            assert_eq!(
                cancelled.status, 200,
                "case DELETE {uri}: expected 200, got {} with {:?}",
                cancelled.status, cancelled.text
            );

            let read = call(&router, "GET", &format!("/ml/{}/{id}", kind.path)).await;
            assert_eq!(
                read.status_member(),
                status,
                "case DELETE {uri}: a job that has ended keeps the status it ended with, got \
                 {:?}",
                read.text
            );
            assert_eq!(
                read.body[kind.member]["outputLocation"].as_str(),
                record.output_location.as_deref(),
                "case DELETE {uri}: nothing was stopped, so the artifacts stay, got {:?}",
                read.text
            );
        }
    }
}
