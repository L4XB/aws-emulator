// SPDX-License-Identifier: CC0-1.0

//! The neptunedata Neptune ML MODEL-TRANSFORM job list, end to end over HTTP.
//!
//! RULE: `ListMLModelTransformJobs` reports the ids of the model-transform jobs this
//! engine's ML registry HOLDS — newest first, ties broken by job id so the order is total,
//! whatever status each job carries — at most `maxItems` of them (the member's documented
//! default when the request names none), and it changes nothing a later caller sees. A job
//! id another ML registry holds is not one this list reports, and an engine that holds no
//! model-transform job lists none. A `maxItems` above the published ceiling, and a
//! `neptuneIamRoleArn` that names no IAM role, are refused rather than served.
//!
//! This is the same rule the sibling ML job lists state over their own registries, which is
//! why the harness is shared ([`crate::ml_job_list_harness`]): what this suite states is
//! that the MODEL-TRANSFORM endpoint answers it over the model-transform registry, which is
//! the endpoint a client reads a transform job's ids back through.
//!
//! Every case goes through the router, so it exercises routing, deserialization, the
//! handler, the persisted state and serialization — the same path a client takes. The
//! registry is seeded the way the operation that MINTS a model-transform job writes it,
//! which is the only place these ids can come from.

use service_com_amazonaws_neptunedata_amazonneptunedataplane::state::{
    ComAmazonawsNeptunedataAmazonneptunedataplaneState, DEFAULT_ML_LIST_MAX_ITEMS,
};

use crate::ml_job_list_harness::{
    emulator, newest_first, record, seed, Answer, Emulator, Job, JobRegistry, MAX_ITEMS_BOUNDS,
    NEPTUNE_ROLE_ARN,
};

/// The route this list answers on.
/// Source: smithy_query(query="operation", operation="ListMLModelTransformJobs") — GET
/// /ml/modeltransform.
const ROUTE: &str = "/ml/modeltransform";

/// What Neptune answers a request whose `neptuneIamRoleArn` is not the ARN of an IAM role:
/// wholly fixed text, so the value the caller sent is not echoed back.
const INVALID_ROLE_ARN_MESSAGE: &str = "Invalid IAM Role ARN provided.";

async fn list_jobs(router: &smithy_server_runtime::MultiServiceRouter, query: &str) -> Answer {
    crate::ml_job_list_harness::list_jobs(router, ROUTE, query).await
}

/// The seeded rows. The rows differ along everything the rule generalises over: WHEN each
/// job was created — two of them in the SAME instant, so the order has to be total rather
/// than whatever the registry happens to iterate — and which status each carries, from a job
/// still running to every way one can have ended. There are MORE rows than the member's
/// documented default, so a request that names no `maxItems` is answered a page rather than
/// everything.
const JOBS: [Job; 12] = [
    Job {
        id: "transform-00000000-0000-4000-8000-000000000001",
        created_secs_ago: 4,
        status: "InProgress",
    },
    // Created in the same instant as the row above, and listed after it because the job id
    // breaks the tie.
    Job {
        id: "transform-00000000-0000-4000-8000-000000000002",
        created_secs_ago: 4,
        status: "Completed",
    },
    Job {
        id: "transform-00000000-0000-4000-8000-000000000003",
        created_secs_ago: 14,
        status: "Completed",
    },
    Job {
        id: "transform-00000000-0000-4000-8000-000000000004",
        created_secs_ago: 24,
        status: "Failed",
    },
    Job {
        id: "transform-00000000-0000-4000-8000-000000000005",
        created_secs_ago: 34,
        status: "Stopped",
    },
    Job {
        id: "transform-00000000-0000-4000-8000-000000000006",
        created_secs_ago: 44,
        status: "Pending",
    },
    Job {
        id: "transform-00000000-0000-4000-8000-000000000007",
        created_secs_ago: 54,
        status: "InProgress",
    },
    Job {
        id: "transform-00000000-0000-4000-8000-000000000008",
        created_secs_ago: 64,
        status: "Completed",
    },
    Job {
        id: "transform-00000000-0000-4000-8000-000000000009",
        created_secs_ago: 74,
        status: "Completed",
    },
    Job {
        id: "transform-00000000-0000-4000-8000-000000000010",
        created_secs_ago: 84,
        status: "Stopping",
    },
    Job {
        id: "transform-00000000-0000-4000-8000-000000000011",
        created_secs_ago: 94,
        status: "Completed",
    },
    Job {
        id: "transform-00000000-0000-4000-8000-000000000012",
        created_secs_ago: 104,
        status: "Failed",
    },
];

/// Job ids this list must never report, because the jobs they name live in the other ML
/// registries instead.
const DATA_PROCESSING_JOB_ID: &str = "dp-00000000-0000-4000-8000-0000000000fe";
const MODEL_TRAINING_JOB_ID: &str = "training-00000000-0000-4000-8000-0000000000fe";

/// Put [`JOBS`] in the model-transform registry, plus one job in each of the other two job
/// registries, the way the operations that mint those jobs write them.
fn seed_registries(engine: &engine::InMemoryEngine) {
    seed(engine, JobRegistry::ModelTransform, &JOBS);
    let now = std::time::SystemTime::now();
    let state = engine.state::<ComAmazonawsNeptunedataAmazonneptunedataplaneState>();
    let mut store = state.lock();
    store.ml.data_processing_jobs.insert(
        DATA_PROCESSING_JOB_ID.to_string(),
        record(
            JobRegistry::DataProcessing,
            DATA_PROCESSING_JOB_ID,
            now,
            "Completed",
        ),
    );
    store.ml.model_training_jobs.insert(
        MODEL_TRAINING_JOB_ID.to_string(),
        record(
            JobRegistry::ModelTraining,
            MODEL_TRAINING_JOB_ID,
            now,
            "Completed",
        ),
    );
}

#[tokio::test]
async fn an_engine_holding_no_model_transform_job_lists_none() {
    let Emulator { router, .. } = emulator();

    // The documented page size, the published bounds and no `maxItems` at all: an engine
    // whose registry is empty lists nothing for any of them, and never answers a 501.
    let (min_items, max_items) = MAX_ITEMS_BOUNDS;
    for query in [
        String::new(),
        format!("?maxItems={min_items}"),
        format!("?maxItems={DEFAULT_ML_LIST_MAX_ITEMS}"),
        format!("?maxItems={max_items}"),
    ] {
        let answer = list_jobs(&router, &query).await;
        assert_eq!(
            answer.status, 200,
            "case {query:?} on an empty registry: expected 200, got {} with body {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.listed_ids(),
            Vec::<String>::new(),
            "case {query:?} on an empty registry: expected no ids, got {:?}",
            answer.body
        );
    }
}

#[tokio::test]
async fn the_list_reports_the_jobs_the_registry_holds_newest_first() {
    let Emulator { router, engine } = emulator();
    seed_registries(&engine);

    let ordered = newest_first(&JOBS);
    let default_page: Vec<&str> = ordered
        .iter()
        .take(usize::try_from(DEFAULT_ML_LIST_MAX_ITEMS).unwrap_or(0))
        .copied()
        .collect();

    // The rows: how the request spells itself, and the ids that must come back. A request
    // naming no `maxItems` is answered the documented default; one naming the role Neptune
    // reaches SageMaker through is answered exactly the same page, because that role
    // decides nothing about which ids this engine holds.
    let role_query = format!("?neptuneIamRoleArn={NEPTUNE_ROLE_ARN}");
    let whole_query = format!("?maxItems={}", JOBS.len());
    let both_query = format!(
        "?maxItems={}&neptuneIamRoleArn={NEPTUNE_ROLE_ARN}",
        JOBS.len()
    );
    let cases: [(&str, Vec<&str>); 4] = [
        ("", default_page.clone()),
        (role_query.as_str(), default_page.clone()),
        (whole_query.as_str(), ordered.clone()),
        (both_query.as_str(), ordered.clone()),
    ];

    for (query, expected) in cases {
        let answer = list_jobs(&router, query).await;
        assert_eq!(
            answer.status, 200,
            "case {query:?}: expected 200, got {} with body {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.listed_ids(),
            expected,
            "case {query:?}: expected {expected:?}, got {:?}",
            answer.body
        );
    }

    // Whatever status a job carries, the registry holds it, so the list reports it.
    let listed = list_jobs(&router, &format!("?maxItems={}", JOBS.len()))
        .await
        .listed_ids();
    for job in &JOBS {
        assert!(
            listed.contains(&job.id.to_string()),
            "case {:?}: a {:?} job the registry holds must be listed, got {listed:?}",
            job.id,
            job.status
        );
    }

    // A job id another ML registry holds is not one this list reports: the lists report
    // their own registries.
    for other in [DATA_PROCESSING_JOB_ID, MODEL_TRAINING_JOB_ID] {
        assert!(
            !listed.contains(&other.to_string()),
            "case {other:?}: a job of another ML registry is not a model-transform job, got \
             {listed:?}"
        );
    }
}

#[tokio::test]
async fn max_items_takes_the_newest_jobs_and_is_bounded_by_the_published_range() {
    let Emulator { router, engine } = emulator();
    seed_registries(&engine);

    let ordered = newest_first(&JOBS);
    let (min_items, max_items) = MAX_ITEMS_BOUNDS;

    // Inside the published range the answer is the first `maxItems` ids of the same order,
    // so the newest jobs are the ones a bounded request sees. Both published bounds are
    // among the cases, 2 and 3 straddle the two jobs created in the same instant so the
    // tie-break decides which of them a bounded request sees, and the top bound is far
    // past the rows, so a page larger than the registry is the whole registry.
    for items in [min_items, 2, 3, DEFAULT_ML_LIST_MAX_ITEMS, max_items] {
        let answer = list_jobs(&router, &format!("?maxItems={items}")).await;
        assert_eq!(
            answer.status, 200,
            "case maxItems={items}: expected 200, got {} with body {:?}",
            answer.status, answer.body
        );
        let wanted: Vec<&str> = ordered
            .iter()
            .take(usize::try_from(items).unwrap_or(0))
            .copied()
            .collect();
        assert_eq!(
            answer.listed_ids(),
            wanted,
            "case maxItems={items}: expected {wanted:?}, got {:?}",
            answer.body
        );
    }

    // One past each published bound is outside the range the member publishes, so the
    // request is refused rather than served a guess: the request walk refuses the value the
    // modelled target shape excludes, and the handler refuses the one past the published
    // maximum, naming the member and the ceiling it publishes so the caller can fix the
    // request from the message.
    for (items, expected_code) in [
        (min_items - 1, "ValidationException"),
        (max_items + 1, "InvalidParameterException"),
        // Far past the ceiling: the refusal states the ceiling either way, so the message
        // does not depend on how large the page asked for was.
        (max_items * 2, "InvalidParameterException"),
    ] {
        let answer = list_jobs(&router, &format!("?maxItems={items}")).await;
        assert_eq!(
            answer.status, 400,
            "case maxItems={items}: a value outside {min_items}..={max_items} must be \
             refused, got {} with body {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            expected_code,
            "case maxItems={items}: expected {expected_code}, got {:?}",
            answer.body
        );
        if expected_code == "InvalidParameterException" {
            // Neptune states the ceiling the endpoint publishes for the member, not the
            // value it was handed: the fixed text with the member's name and that maximum.
            let expected_message = format!("Max allowed value of maxItems is {max_items}");
            assert_eq!(
                answer.message(),
                expected_message,
                "case maxItems={items}: expected {expected_message:?}, got {:?}",
                answer.message()
            );
        }
    }

    // The refusals left the registry exactly as it was.
    let after = list_jobs(&router, &format!("?maxItems={}", JOBS.len())).await;
    assert_eq!(
        after.listed_ids(),
        ordered,
        "a refused maxItems must not change the jobs the list reports, got {:?}",
        after.body
    );
}

#[tokio::test]
async fn the_neptune_iam_role_arn_must_name_an_iam_role() {
    let Emulator { router, engine } = emulator();
    seed_registries(&engine);

    let ordered = newest_first(&JOBS);

    // The rows span what the rule generalises over: the forms an IAM role ARN takes — a
    // plain role, one under a path as a service-linked role is written, another partition,
    // the colon-separated resource form — are each a role Neptune could reach SageMaker
    // through, so the list answers them; a value that names no IAM ROLE — no ARN at all, an
    // ARN of another IAM resource, an ARN of another service, an assumed-role session —
    // names no role, so the request is refused.
    // Source: the form of an IAM role ARN, arn:<partition>:iam::<account>:role/<name>, as
    // smithy_query(query="doc", shape="ListMLModelTransformJobsInput",
    // member="neptuneIamRoleArn") documents the member ("The ARN of an IAM role that
    // provides Neptune access to SageMaker and Amazon S3 resources").
    let accepted: [(&str, &str); 4] = [
        ("a role of this account", NEPTUNE_ROLE_ARN),
        (
            "a role under a path",
            "arn:aws:iam::000000000001:role/service-role/NeptuneML",
        ),
        (
            "a role in another partition",
            "arn:aws-us-gov:iam::000000000001:role/NeptuneML",
        ),
        (
            "a role in the colon form",
            "arn:aws:iam::000000000001:role:NeptuneML",
        ),
    ];
    for (case, role_arn) in accepted {
        let answer = list_jobs(&router, &format!("?neptuneIamRoleArn={role_arn}")).await;
        assert_eq!(
            answer.status, 200,
            "case {case}: {role_arn} names an IAM role, so it must be served; got {} with \
             body {:?}",
            answer.status, answer.body
        );
    }

    let refused: [(&str, &str); 4] = [
        ("not an ARN at all", "role-without-arn-form"),
        ("an IAM user", "arn:aws:iam::000000000001:user/NeptuneML"),
        (
            "a resource of another service",
            "arn:aws:s3:::neptune-ml-artifacts",
        ),
        (
            "an assumed-role session",
            "arn:aws:sts::000000000001:assumed-role/NeptuneML/session",
        ),
    ];
    for (case, role_arn) in refused {
        let answer = list_jobs(&router, &format!("?neptuneIamRoleArn={role_arn}")).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: {role_arn} names no IAM role, so it must be refused; got {} with \
             body {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "InvalidParameterException",
            "case {case}: expected InvalidParameterException, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            INVALID_ROLE_ARN_MESSAGE,
            "case {case}: expected {INVALID_ROLE_ARN_MESSAGE:?}, got {:?}",
            answer.message()
        );
    }

    // A refused role ARN left the registry exactly as it was.
    let after = list_jobs(&router, &format!("?maxItems={}", JOBS.len())).await;
    assert_eq!(
        after.listed_ids(),
        ordered,
        "a refused neptuneIamRoleArn must not change the jobs the list reports, got {:?}",
        after.body
    );
}

#[tokio::test]
async fn listing_the_jobs_changes_nothing_a_later_caller_sees() {
    let Emulator { router, engine } = emulator();
    seed_registries(&engine);

    let whole = format!("?maxItems={}", JOBS.len());
    let first = list_jobs(&router, &whole).await;
    // Narrower reads in between must not consume, reorder or retire anything.
    let _ = list_jobs(&router, "?maxItems=1").await;
    let _ = list_jobs(&router, "").await;
    let again = list_jobs(&router, &whole).await;

    assert_eq!(
        again.listed_ids(),
        first.listed_ids(),
        "a read must not change what a later caller sees: {:?} then {:?}",
        first.body,
        again.body
    );

    // And the registry itself still holds every seeded job, with the status each was
    // seeded with: a read reports the jobs, it does not move them on.
    let state = engine.state::<ComAmazonawsNeptunedataAmazonneptunedataplaneState>();
    let store = state.lock();
    for job in &JOBS {
        let held = store
            .ml
            .model_transform_jobs
            .get(job.id)
            .unwrap_or_else(|| panic!("case {:?}: the seeded job must still be held", job.id));
        assert_eq!(
            held.status, job.status,
            "case {:?}: expected status {:?}, got {:?}",
            job.id, job.status, held.status
        );
    }
    // The other registries are untouched too: reading one list does not retire another's
    // jobs.
    assert!(
        store
            .ml
            .data_processing_jobs
            .contains_key(DATA_PROCESSING_JOB_ID)
            && store
                .ml
                .model_training_jobs
                .contains_key(MODEL_TRAINING_JOB_ID),
        "case other registries: the seeded jobs of the other ML registries must still be \
         held, got {:?} and {:?}",
        store.ml.data_processing_jobs.keys().collect::<Vec<_>>(),
        store.ml.model_training_jobs.keys().collect::<Vec<_>>()
    );
}
