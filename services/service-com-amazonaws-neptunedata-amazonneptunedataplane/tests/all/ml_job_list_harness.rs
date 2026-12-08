// SPDX-License-Identifier: CC0-1.0

//! The shared harness the Neptune ML JOB LIST suites drive the emulator through.
//!
//! Each ML job list — data-processing, model-training, model-transform — is the same
//! endpoint over its own registry: one GET route, one `maxItems` page, one
//! `neptuneIamRoleArn`, and ids read from the registry its own jobs live in. So the way a
//! suite stands the emulator up, seeds a registry, calls a route and reads the answer lives
//! here ONCE, parameterised by the route and the registry, and each suite states only the
//! rows and the rule it is about.
//!
//! `tests/all/*.rs` are modules of ONE test target, so a suite reaches these items as
//! `use crate::ml_job_list_harness::*;`.

#![allow(dead_code)]

use std::sync::Arc;
use std::time::SystemTime;

use bytes::Bytes;
use serde_json::Value;
use service_com_amazonaws_neptunedata_amazonneptunedataplane::state::{
    ComAmazonawsNeptunedataAmazonneptunedataplaneState, MlJobRecord,
};
use service_com_amazonaws_neptunedata_amazonneptunedataplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service. `neptune-db` is neptunedata's sigv4
/// signing name, and it is what routes a request to this service.
pub const SIGNED_FOR_NEPTUNE_DB: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/neptune-db/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The Region the credential scope above names, which is the Region the seeded ARNs carry.
pub const REGION: &str = "us-east-1";

/// The published bounds of `maxItems` on an ML list endpoint.
/// Source: smithy_query(query="operation", operation="ListMLModelTrainingJobs") — `maxItems`
/// targets PositiveInteger with range {min: 1, max: 1024}, and the member's own
/// documentation reads "the maximum number of items to return (from 1 to 1024; the default
/// is 10)". Every ML list declares the member the same way.
pub const MAX_ITEMS_BOUNDS: (i32, i32) = (1, 1024);

/// An IAM role ARN a request may name, which a list of ids this engine already holds reads
/// nothing of SageMaker or Amazon S3 for.
pub const NEPTUNE_ROLE_ARN: &str = "arn:aws:iam::000000000001:role/NeptuneMLRole";

/// One emulator: a router carrying only this service, over one shared engine. The engine is
/// handed back so a test can seed the registry the handler reports from.
pub struct Emulator {
    pub router: MultiServiceRouter,
    pub engine: Arc<engine::InMemoryEngine>,
}

pub fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    Emulator { router, engine }
}

/// What the emulator answered: the HTTP status and the JSON body.
pub struct Answer {
    pub status: u16,
    pub body: Value,
}

impl Answer {
    /// The wire error code (`__type`) without its shape namespace, or the empty string when
    /// the body is not a modelled error.
    pub fn error_code(&self) -> &str {
        self.body["__type"]
            .as_str()
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
    }

    /// The job ids this answer carries, in the order it carries them.
    pub fn listed_ids(&self) -> Vec<String> {
        self.body["ids"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .map(|id| id.as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// The message a modelled refusal states, whichever member the envelope carries it in.
    pub fn message(&self) -> &str {
        self.body["message"]
            .as_str()
            .or_else(|| self.body["detailedMessage"].as_str())
            .unwrap_or_default()
    }
}

/// Call one ML list route with `query` appended, the way a client does.
pub async fn list_jobs(router: &MultiServiceRouter, path: &str, query: &str) -> Answer {
    let request = ::http::Request::builder()
        .method("GET")
        .uri(format!("{path}{query}"))
        .header("host", "neptune-db.us-east-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_NEPTUNE_DB)
        .body(Bytes::new())
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "GET {path}{query} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// Which ML registry a seeded job lives in — the three the ML job lists report from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobRegistry {
    DataProcessing,
    ModelTraining,
    ModelTransform,
}

impl JobRegistry {
    /// The SageMaker resource path a job of this kind carries in its ARN.
    fn arn_resource(self) -> &'static str {
        match self {
            Self::DataProcessing => "processing-job",
            Self::ModelTraining => "training-job",
            Self::ModelTransform => "transform-job",
        }
    }
}

/// One seeded ML job: its id, how long before "now" it was created, and the status it
/// carries.
#[derive(Debug, Clone, Copy)]
pub struct Job {
    pub id: &'static str,
    pub created_secs_ago: u64,
    pub status: &'static str,
}

/// Put `jobs` in `registry`, the way the operation that MINTS such a job writes them:
/// created `created_secs_ago` before this instant, each with the status it carries.
pub fn seed(engine: &engine::InMemoryEngine, registry: JobRegistry, jobs: &[Job]) {
    let now = SystemTime::now();
    let state = engine.state::<ComAmazonawsNeptunedataAmazonneptunedataplaneState>();
    let mut store = state.lock();
    let held = match registry {
        JobRegistry::DataProcessing => &mut store.ml.data_processing_jobs,
        JobRegistry::ModelTraining => &mut store.ml.model_training_jobs,
        JobRegistry::ModelTransform => &mut store.ml.model_transform_jobs,
    };
    for job in jobs {
        let created_at = now - std::time::Duration::from_secs(job.created_secs_ago);
        held.insert(
            job.id.to_string(),
            record(registry, job.id, created_at, job.status),
        );
    }
}

/// One job record as the operation that mints a job of this kind writes it.
pub fn record(
    registry: JobRegistry,
    id: &str,
    created_at: SystemTime,
    status: &str,
) -> MlJobRecord {
    MlJobRecord {
        id: id.to_string(),
        arn: ::engine::emulator_arn(
            "sagemaker",
            REGION,
            &format!("{}/{id}", registry.arn_resource()),
        ),
        created_at,
        status: status.to_string(),
        output_location: Some(format!("s3://neptune-ml/{id}/")),
        // A freshly minted job has had no cancel accepted for it.
        cancel: None,
    }
}

/// The seeded ids in the order an ML list must report them: newest first, ties broken by
/// job id.
pub fn newest_first(jobs: &[Job]) -> Vec<&'static str> {
    let mut listed: Vec<&Job> = jobs.iter().collect();
    listed.sort_by_key(|job| (job.created_secs_ago, job.id));
    listed.into_iter().map(|job| job.id).collect()
}
