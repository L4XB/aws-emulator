// SPDX-License-Identifier: CC0-1.0

//! The RUN of a protected job: the PySpark analysis its template holds, EXECUTED over the data
//! the configured tables of its collaboration really hold, with what it computed written where
//! the job's result configuration points.
//!
//! `StartProtectedJob` "creates a protected job that is started by Clean Rooms", and a
//! `PYSPARK` job's analysis is a PySpark program — the text an analysis template holds, or the
//! entry point object its artifacts name. So the program is RUN, and neither the engine that
//! runs it nor the containment around it is stood up here:
//!
//! * it is EXECUTED by the contained Python interpreter this workspace already embeds (the
//!   Lambda service crate's [`python`]), with the Spark runtime the workspace supplies to every
//!   service whose data plane runs a caller-supplied Spark program
//!   ([`::service_common::spark_runtime`]) on its import path — so `pyspark` resolves for an
//!   analysis here exactly as it does for a submitted application there;
//! * the SQL its session submits is planned and run against the collaboration's own relations
//!   ([`super::protected_job_sql`]): the configured tables the submitting membership
//!   associates, through the columns their analysis rules expose and over the objects at their
//!   catalog locations — the same resolution a protected query of that collaboration gets;
//! * and what the JOB reports is what that run produced: the datasets the analysis returned are
//!   written where the result configuration in effect points, through the object store's own
//!   write, so the location the job reports is an address a later `GetObject` or
//!   `ListObjectsV2` really serves. An analysis that raised FAILS carrying its own exception,
//!   and one a bound of this emulator cut short fails in the category that bound is — never a
//!   SUCCESS with results nothing computed.
//!
//! # Bounds
//!
//! An analysis is caller-supplied code, so every bound is this emulator's and none of them is
//! reachable from the code: how many analyses this process runs at once
//! ([`MAX_CONCURRENT_ANALYSIS_RUNS`], with a bounded wait for a permit), the span of the RUN's
//! own time it may last and the step, memory, recursion and output ceilings the interpreter is
//! given ([`analysis_budget`]), and the HOST time one run may take beside them
//! ([`ANALYSIS_HOST_CEILING`]). The containment — the native modules that are never registered,
//! the host surface that is compiled out and the stop no guest call can clear — is that
//! engine's, which is why nothing of it is stood up again here.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::package::PackageModule;
use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::python;
use ::service_common::sql_wire_planes::sql_engine::{Cell, Column, ResultSet};

use crate::ops::types::{
    AnalysisSource, ProtectedJob, ProtectedJobError, ProtectedJobOutput,
    ProtectedJobOutputConfigurationOutput, ProtectedJobResult, ProtectedJobS3Output,
    ProtectedJobS3OutputConfigurationOutput, ProtectedJobSingleMemberOutput, RetryInfo,
};

use super::protected_query_run::{
    encode_csv, encode_parquet, store_result_object, ResultObjectRefusal, FIRST_RESULT_PART,
    RESULT_FORMAT_PARQUET, RESULT_PART_NAME_PREFIX, RESULT_PART_NAME_SUFFIX,
};
use super::{ClaimedProtectedJob, CleanRoomsState};

/// The `ProtectedJobError.code` of a job whose analysis is not one that can be run: "the job
/// script or its execution environment is not valid (code, imports, entry point, virtual
/// environment, or dependencies)". The MESSAGE of such a failure is the analysis's own
/// exception, never a sentence written here.
pub const PROTECTED_JOB_ERROR_CODE_MALFORMED_SCRIPT: &str = "MALFORMED_SCRIPT";

/// The `ProtectedJobError.code` of a job that named a resource nothing holds: "a referenced
/// resource doesn't exist" — the analysis template its parameters point at, the object its
/// artifacts name, the bucket its results are written to.
pub const PROTECTED_JOB_ERROR_CODE_RESOURCE_NOT_FOUND: &str = "RESOURCE_NOT_FOUND";

/// The `ProtectedJobError.code` of a job whose resources are all there but cannot be used as
/// they stand: "a referenced resource exists, but you can't use it because its configuration,
/// state, or data is not valid" — a template holding a SQL analysis rather than a PySpark one,
/// results that cannot be written in the format asked for.
pub const PROTECTED_JOB_ERROR_CODE_INVALID_RESOURCE: &str = "INVALID_RESOURCE";

/// The `ProtectedJobError.code` of a job that was not allowed to reach what it reads: "a
/// required permission is missing for a data source or resource".
pub const PROTECTED_JOB_ERROR_CODE_RESOURCE_ACCESS_DENIED: &str = "RESOURCE_ACCESS_DENIED";

/// The `ProtectedJobError.code` of a job that asked for more than there was to run it with:
/// "the job exceeded the available compute (memory, disk, or time)" — which is what a run past
/// one of the bounds in this module went past.
pub const PROTECTED_JOB_ERROR_CODE_INSUFFICIENT_COMPUTE: &str = "INSUFFICIENT_COMPUTE";

/// The `ProtectedJobError.code` of a job that failed on a condition that has since passed: "a
/// temporary condition caused the failure, such as throttling or a network interruption".
pub const PROTECTED_JOB_ERROR_CODE_TRANSIENT_ERROR: &str = "TRANSIENT_ERROR";

/// The `ProtectedJobError.code` of a job the service itself could not carry out: "Clean Rooms
/// encountered an unexpected error" — which is what a store this emulator could not reach at
/// all, or a run nothing answered for, is.
pub const PROTECTED_JOB_ERROR_CODE_INTERNAL_ERROR: &str = "INTERNAL_ERROR";

/// The `ProtectedJobError.code` of a failure none of the categories above describes: "the
/// failure couldn't be classified".
pub const PROTECTED_JOB_ERROR_CODE_UNKNOWN_ERROR: &str = "UNKNOWN_ERROR";

/// Every failure category the model declares for a protected job, with whether running the same
/// job again might succeed.
///
/// The categories are the valid values the model documents for `ProtectedJobError$code`, and
/// the second column is what `RetryInfo$retryable` says of each: `true` where the category IS a
/// temporary condition, `false` where the failure is decided by the request or by state that
/// running it again does not change, and nothing at all for the category that stands for a
/// failure the service could not classify — whose transience is, by that definition, not known,
/// so the member is left off rather than guessed.
pub const PROTECTED_JOB_ERROR_CODE_RETRYABILITY: &[(&str, Option<bool>)] = &[
    (PROTECTED_JOB_ERROR_CODE_MALFORMED_SCRIPT, Some(false)),
    (PROTECTED_JOB_ERROR_CODE_RESOURCE_NOT_FOUND, Some(false)),
    (PROTECTED_JOB_ERROR_CODE_INVALID_RESOURCE, Some(false)),
    (PROTECTED_JOB_ERROR_CODE_RESOURCE_ACCESS_DENIED, Some(false)),
    (PROTECTED_JOB_ERROR_CODE_INSUFFICIENT_COMPUTE, Some(false)),
    (PROTECTED_JOB_ERROR_CODE_TRANSIENT_ERROR, Some(true)),
    (PROTECTED_JOB_ERROR_CODE_INTERNAL_ERROR, Some(true)),
    (PROTECTED_JOB_ERROR_CODE_UNKNOWN_ERROR, None),
];

/// What a failure of category `code` reports about running the same job again, as `RetryInfo`
/// carries it — `None` where that is not known, so nothing is reported.
#[must_use]
pub fn protected_job_error_retry(code: &str) -> Option<RetryInfo> {
    let retryable = PROTECTED_JOB_ERROR_CODE_RETRYABILITY
        .iter()
        .find(|(category, _)| *category == code)
        .and_then(|(_, retryable)| *retryable)?;
    Some(RetryInfo {
        retryable: Some(retryable),
    })
}

/// The error a failed protected job reports: the category it failed in, the sentence saying
/// why, and the retry advice that category carries.
#[must_use]
pub fn protected_job_error(code: &str, message: String) -> ProtectedJobError {
    ProtectedJobError {
        code: code.to_string(),
        message,
        retry: protected_job_error_retry(code),
    }
}

/// What one run of a protected job produced.
#[derive(Debug, Clone)]
pub enum JobRun {
    /// The analysis ran, and this is where what it returned was written (`None` where it
    /// returned nothing, or where the result configuration in effect names no location an
    /// object can be written at).
    Succeeded(Option<ProtectedJobResult>),
    /// The run did not happen, or the analysis raised, and this is why — the error the job
    /// reports.
    Failed(ProtectedJobError),
}

/// The longest ONE run of an analysis may last, in the RUN's own time.
///
/// CHOSEN, not an AWS duration: an analysis runs for as long as the job's compute gives it, so
/// this is the span one gets here. It is a span of the RUN's own time rather than of this
/// host's — spent by the waits the code asks for and by one tick per traced event it delivers
/// ([`ANALYSIS_CLOCK_TICK`]) — so what a job comes to rest in is the same on an idle host and
/// on a loaded one.
pub const ANALYSIS_RUN_CEILING: Duration = Duration::from_secs(120);

/// How far ONE reading of an analysis run's clock moves it: sized so the whole step budget
/// ([`MAX_ANALYSIS_STEPS`]) spends well under the span above, which leaves an analysis that
/// computes without end to be answered by that budget — a count of its OWN work — and leaves
/// the span itself for the waits an analysis asks for.
const ANALYSIS_CLOCK_TICK: Duration = Duration::from_nanos(2_500);

/// How much of THIS HOST's own time the WORK of one run may take, which is what the host
/// ceiling below is built from.
const ANALYSIS_HOST_RUN_SPAN: Duration = Duration::from_secs(30);

/// How much of THIS HOST's own time ONE run may take, past which the engine stops it whatever
/// its own clock reads.
///
/// CHOSEN: the span above is the RUN's own time, so it bounds no CPU of this host. This is the
/// bound that does: the engine reads it from this host's own clock at every traced event and
/// from the host's own watch over the run ([`python::Clock::within`]), so a run of
/// caller-supplied code is bounded on this host however its own time is read.
pub const ANALYSIS_HOST_CEILING: Duration =
    ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::INIT_PHASE_LIMIT
        .saturating_add(ANALYSIS_HOST_RUN_SPAN)
        .saturating_mul(HOST_CEILING_OVER_THE_ENGINE_SPAN);

/// How many times the engine's own spans the host ceiling allows for
/// ([`ANALYSIS_HOST_CEILING`]).
const HOST_CEILING_OVER_THE_ENGINE_SPAN: u32 = 2;

/// How long past the host time one run may take this emulator still waits for its thread: the
/// engine's stop is latched by the host and raised at the next traced event the interpreter
/// delivers, so a thread it has stopped answers a moment after the ceiling rather than at it.
const ANALYSIS_ABANDON_GRACE: Duration = Duration::from_secs(5);

/// How many analyses this process runs AT ONCE.
///
/// CHOSEN: a run is an interpreter, a thread and the memory the two hold, so the number of them
/// this process carries is bounded rather than following from how many jobs a caller starts.
/// The permit is held by the run's own thread and given back when that thread ends — including
/// a run nobody is waiting for any more.
pub const MAX_CONCURRENT_ANALYSIS_RUNS: usize = 4;

/// How long a settling call waits for one of those permits before nothing is run for it.
///
/// CHOSEN: long enough that a job whose turn comes while the permits are taken is RUN rather
/// than left, and bounded, so a flood of jobs holds no request for ever.
const ANALYSIS_PERMIT_WAIT: Duration = Duration::from_secs(30);

/// The stack an analysis's thread is given: well above the interpreter's clamped recursion
/// limit, so deep recursion ends the run with the interpreter's own `RecursionError` rather
/// than touching the thread's guard page.
const ANALYSIS_STACK_BYTES: usize = 16 * 1024 * 1024;

/// How many traced events one analysis may execute. CHOSEN, like every other bound here.
const MAX_ANALYSIS_STEPS: u64 = 2_000_000;

/// How much memory one analysis may add to this process.
const MAX_ANALYSIS_MEMORY_BYTES: u64 = 256 * 1024 * 1024;

/// How much one analysis may write to the `/tmp` of the environment it runs in.
const MAX_ANALYSIS_SCRATCH_BYTES: u64 = 256 * 1024 * 1024;

/// How deep one analysis may recurse. The interpreter's own default is below what the frozen
/// standard library's import chain needs, so this is the limit a run is given.
const MAX_ANALYSIS_RECURSION: usize = 2_000;

/// How much of what the interpreter's own runtime writes is kept.
const MAX_ANALYSIS_LOG_BYTES: usize = 64 * 1024;

/// How large a value one run may answer with: the datasets the analysis returned travel back in
/// that answer, which is what this ceiling admits.
const MAX_ANALYSIS_ANSWER_BYTES: usize = 8 * 1024 * 1024;

/// How many characters of EACH console stream one analysis keeps.
const ANALYSIS_STREAM_CHARACTERS: usize = 64 * 1024;

/// The permits [`MAX_CONCURRENT_ANALYSIS_RUNS`] hands out, for the whole process.
///
/// Held as an owned permit MOVED INTO the thread that runs the analysis, so it is given back
/// when that thread really ends — including a run the caller has already given up waiting for.
static ANALYSIS_RUN_PERMITS: ::std::sync::LazyLock<Arc<::tokio::sync::Semaphore>> =
    ::std::sync::LazyLock::new(|| Arc::new(::tokio::sync::Semaphore::new(MAX_CONCURRENT_ANALYSIS_RUNS)));

/// What one run of an analysis may spend, as the engine takes it.
#[must_use]
pub fn analysis_budget() -> python::Budget {
    python::Budget {
        wall_clock: ANALYSIS_RUN_CEILING,
        steps: MAX_ANALYSIS_STEPS,
        memory_bytes: MAX_ANALYSIS_MEMORY_BYTES,
        ephemeral_bytes: MAX_ANALYSIS_SCRATCH_BYTES,
        log_bytes: MAX_ANALYSIS_LOG_BYTES,
        response_bytes: MAX_ANALYSIS_ANSWER_BYTES,
        recursion_limit: MAX_ANALYSIS_RECURSION,
    }
}

/// Run `claimed`'s analysis and report what it produced.
///
/// `ctx` is the calling request's own context, which is what the run reaches the rest of this
/// emulator through: the engine the statements its session submits are planned and run on, and
/// the SDK seam a read or write the analysis makes itself travels over, signed as the role the
/// job runs as.
///
/// The interpreter is synchronous and CPU-bound, so the analysis runs on a thread with a stack
/// of its own rather than on the async runtime, and NO guard of this service is held while it
/// runs: the store is read once, before the run, for the analysis and the names it may read.
pub async fn run_protected_job<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    claimed: &ClaimedProtectedJob,
) -> JobRun {
    let job = &claimed.job;
    // The RESOLUTION phase, under this service's guard: the analysis the job runs, and the
    // relations it may name.
    let analysis = {
        let Some(state) = super::service_state(&**engine) else {
            return JobRun::Failed(protected_job_error(
                PROTECTED_JOB_ERROR_CODE_INTERNAL_ERROR,
                "The collaboration this protected job runs in could not be read.".to_string(),
            ));
        };
        let store = state.lock();
        analysis_of(&store, job)
    };
    let mut analysis = match analysis {
        Ok(analysis) => analysis,
        Err(error) => return JobRun::Failed(error),
    };
    // An analysis held as ARTIFACTS is an object of this emulator's own store, read with no
    // guard of this service held.
    if let Some(location) = analysis.entry_point.take() {
        analysis.source = match artifact_source(&**engine, &location) {
            Ok(source) => source,
            Err(error) => return JobRun::Failed(error),
        };
    }
    let computed = run_analysis(engine, ctx, claimed, &analysis).await;
    let computed = match computed {
        Ok(computed) => computed,
        Err(error) => return JobRun::Failed(error),
    };
    match write_results(
        &**engine,
        job,
        claimed.result_format.as_deref(),
        claimed.result_target.as_ref(),
        &computed,
    ) {
        Ok(result) => JobRun::Succeeded(result),
        Err(error) => JobRun::Failed(error),
    }
}

/// The analysis one job runs: the program, where it is reported to run from, and the relations
/// it may name.
#[derive(Debug, Clone)]
struct Analysis {
    /// The PySpark program itself — empty until an artifact's object has been read.
    source: String,
    /// The `s3://bucket/key` of the entry point object the program is still to be read from,
    /// and `None` for an analysis whose template holds the program as text.
    entry_point: Option<(String, String)>,
    /// Where the program is reported to run FROM, which is what its own traceback frames name.
    path: String,
    /// The relations the analysis may read, as a statement of it must spell them.
    referenced_tables: Vec<String>,
}

/// The analysis template `job` names, read as the PySpark analysis it holds.
///
/// Reads THIS service's store and nothing else, so the guard it is called under is released
/// before the program is read and before anything runs.
fn analysis_of(store: &CleanRoomsState, job: &ProtectedJob) -> Result<Analysis, ProtectedJobError> {
    let Some(parameters) = job.job_parameters.as_ref() else {
        return Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_MALFORMED_SCRIPT,
            "The protected job names no analysis template, so it carries no analysis to run."
                .to_string(),
        ));
    };
    let arn = parameters.analysis_template_arn.as_str();
    let Some(template) = store
        .analysis_templates
        .values()
        .find(|template| template.arn == arn)
    else {
        return Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_RESOURCE_NOT_FOUND,
            format!("The analysis template {arn} does not exist."),
        ));
    };
    // `AnalysisFormat` is SQL | PYSPARK_1_0 | PYSPARK_2_0, and `ProtectedJobType`'s one value
    // is PYSPARK: a template holding a SQL analysis carries a statement, which is what a
    // protected query runs, and not a program a job runs.
    if !template.format.starts_with(super::ANALYSIS_FORMAT_PYSPARK_PREFIX) {
        return Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_INVALID_RESOURCE,
            format!(
                "The analysis template {arn} holds a {} analysis rather than a PySpark one, so \
                 it is not an analysis a protected job runs.",
                template.format
            ),
        ));
    }
    let (source, entry_point) = match &template.source {
        AnalysisSource::Text(text) => (text.clone(), None),
        AnalysisSource::Artifacts(artifacts) => {
            let location = &artifacts.entry_point.location;
            (
                String::new(),
                Some((location.bucket.clone(), location.key.clone())),
            )
        }
    };
    // Where a traceback of the program says it ran from: the object the program was read from,
    // and for an analysis held as text the template it is held in.
    let path = match &entry_point {
        Some((bucket, key)) => format!(
            "{scheme}://{bucket}/{key}",
            scheme = ::service_common::s3_uri::S3_SCHEME
        ),
        None => format!("{}.py", template.id),
    };
    let declared_relations = template
        .schema
        .referenced_tables
        .clone()
        .filter(|named| !named.is_empty());
    // Where a declaration names none, the relations are every configured table the submitting
    // membership has associated: an association's name is what "is used to query the
    // underlying configured table" (`CreateConfiguredTableAssociationInput$name`), so those
    // names are what a statement of this collaboration can spell at all.
    let associated = || -> Vec<String> {
        store
            .configured_table_association_order
            .iter()
            .filter_map(|id| store.configured_table_associations.get(id))
            .filter(|association| association.membership_id == job.membership_id)
            .map(|association| association.name.clone())
            .collect()
    };
    Ok(Analysis {
        source,
        entry_point,
        path,
        // The relations the analysis reads are the ones its own schema declares
        // (`AnalysisTemplate$schema.referencedTables`), and where it declares none, every
        // configured table the submitting membership has associated — which is what a
        // statement of this collaboration can name at all.
        referenced_tables: declared_relations.unwrap_or_else(associated),
    })
}

/// The program held in the object `location` names, read out of this emulator's object store.
fn artifact_source<Eng: Send + Sync + 'static>(
    engine: &Eng,
    location: &(String, String),
) -> Result<String, ProtectedJobError> {
    let (bucket_name, key) = location;
    let Some(objects) = ::service_com_amazonaws_s3_amazons3::state::service_state(engine) else {
        return Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_INTERNAL_ERROR,
            "There is no object store to read this protected job's analysis from.".to_string(),
        ));
    };
    let body = {
        let store = objects.lock();
        let Some(bucket) = store.bucket(bucket_name) else {
            return Err(protected_job_error(
                PROTECTED_JOB_ERROR_CODE_RESOURCE_NOT_FOUND,
                format!(
                    "The bucket {bucket_name} that holds this protected job's analysis does not \
                     exist."
                ),
            ));
        };
        let Some(object) = bucket.object(key) else {
            return Err(protected_job_error(
                PROTECTED_JOB_ERROR_CODE_RESOURCE_NOT_FOUND,
                format!(
                    "The object {key} of the bucket {bucket_name} that this protected job's \
                     analysis is held in does not exist."
                ),
            ));
        };
        if object.body.len() > MAX_ANALYSIS_SOURCE_BYTES {
            return Err(protected_job_error(
                PROTECTED_JOB_ERROR_CODE_INSUFFICIENT_COMPUTE,
                format!(
                    "The analysis of this protected job is larger than the \
                     {MAX_ANALYSIS_SOURCE_BYTES} bytes of program this emulator runs."
                ),
            ));
        }
        object.body.read_whole()
    };
    let Some(body) = body else {
        return Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_INSUFFICIENT_COMPUTE,
            format!(
                "The analysis of this protected job is larger than the \
                 {MAX_ANALYSIS_SOURCE_BYTES} bytes of program this emulator runs."
            ),
        ));
    };
    String::from_utf8(body).map_err(|_| {
        protected_job_error(
            PROTECTED_JOB_ERROR_CODE_INVALID_RESOURCE,
            format!(
                "The object {key} of the bucket {bucket_name} that this protected job's analysis \
                 is held in does not hold a program: its bytes are not text."
            ),
        )
    })
}

/// How large a program this emulator runs. CHOSEN, like every other bound here: the source is
/// held in this process's memory and compiled before anything runs. It is also the ceiling on
/// the bytes of one artifact this service hashes
/// ([`super::analysis_artifacts::MAX_ANALYSIS_ARTIFACT_BYTES`]), because that is the same
/// object.
pub(crate) const MAX_ANALYSIS_SOURCE_BYTES: usize = 1024 * 1024;

/// One dataset the analysis returned: the name it gave it, and the rows it holds.
#[derive(Debug, Clone)]
struct NamedResult {
    name: String,
    rows: ResultSet,
}

/// Execute `analysis` and read back the datasets it returned.
async fn run_analysis<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    claimed: &ClaimedProtectedJob,
    analysis: &Analysis,
) -> Result<Vec<NamedResult>, ProtectedJobError> {
    let job = &claimed.job;
    let Ok(Some(permit)) = ::tokio::time::timeout(
        ANALYSIS_PERMIT_WAIT,
        Arc::clone(&ANALYSIS_RUN_PERMITS).acquire_owned(),
    )
    .await
    .map(Result::ok) else {
        // No interpreter was free inside the bounded wait, so nothing of the analysis ran.
        return Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_TRANSIENT_ERROR,
            NOT_RUN_MESSAGE.to_string(),
        ));
    };
    // The relations the analysis may name, each under the name a statement spells it by: a
    // Clean Rooms analysis reads a configured table through the association its membership
    // holds, so the name it is given here is the name the engine resolves.
    let referenced: Vec<::serde_json::Value> = analysis
        .referenced_tables
        .iter()
        .map(|name| ::serde_json::Value::String(name.clone()))
        .collect();
    let event = ::serde_json::json!({
        "path": analysis.path,
        "source": analysis.source,
        "job": job.id,
        "referencedTables": referenced,
        // "The job parameters" the start call carried, which the analysis reads off its own
        // context (`ProtectedJobParameters$parameters`).
        "parameters": job
            .job_parameters
            .as_ref()
            .and_then(|parameters| parameters.parameters.clone())
            .unwrap_or_default(),
        "streamCharacters": ANALYSIS_STREAM_CHARACTERS,
    })
    .to_string();
    // What the run reaches of the rest of this emulator: the engine the statements its session
    // submits are planned and run on — the collaboration's own configured tables and the data
    // behind them (`super::protected_job_sql`) — and the SDK seam a read or write the analysis
    // makes itself travels over, signed as the role the job runs as.
    let access = ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::function_sdk_access(
        &**engine,
        ctx,
        &super::request_region(ctx.parts()),
        claimed.run_as_role_arn.as_deref().unwrap_or_default(),
        &job.id,
    )
    .map(|access| {
        access.running_statements_on(Some(Arc::new(super::protected_job_session_sql(
            Arc::clone(engine),
            &job.membership_id,
        ))))
    });
    let modules: Vec<PackageModule> = ::service_common::spark_runtime::pyspark_modules(None)
        .into_iter()
        .chain(::std::iter::once((
            format!("{ANALYSIS_ENTRY_MODULE}.py"),
            ANALYSIS_ENTRY_SOURCE.to_string(),
        )))
        .map(|(path, source)| PackageModule { path, source })
        .collect();
    let handler = format!("{ANALYSIS_ENTRY_MODULE}.{ANALYSIS_ENTRY_FUNCTION}");
    let run_id = job.id.clone();
    let (sender, receiver) = ::tokio::sync::oneshot::channel();
    let spawned = ::std::thread::Builder::new()
        .name("cleanrooms-protected-job".to_string())
        .stack_size(ANALYSIS_STACK_BYTES)
        .spawn(move || {
            // Held for as long as the analysis runs, whoever is still waiting for it.
            let _permit = permit;
            let finished = python::run_against(
                &python::Run {
                    modules: &modules,
                    handler: &handler,
                    // An analysis reads no environment of its own: what it is given is its
                    // context and nothing besides.
                    environment: &BTreeMap::new(),
                    architecture:
                        ::service_com_amazonaws_lambda_awsgirapiservice::state::DEFAULT_ARCHITECTURE,
                    event: Some(&event),
                    request_id: &run_id,
                    invoked_function_arn: "",
                    client_context: None,
                    tenant_id: None,
                    // Nor an Amazon Cognito identity: a protected job is this service's own
                    // run, made by no identity a pool vended credentials to.
                    cognito_identity: None,
                    budget: analysis_budget(),
                    aws: access.as_ref(),
                    // It is no Lambda durable execution's run, so it takes no step of one.
                    durable: None,
                    // And it mounts no file system: what the analysis reads is the
                    // collaboration's own data, which it reaches through its session.
                    file_systems: &[],
                },
                // The clock the run's own span is read against: one the RUN drives, a tick per
                // traced event it delivers and the waits it asks for — stating what the run may
                // take of THIS host besides, which is the bound the engine stops it on whatever
                // its own clock reads.
                &python::Clock::driven(ANALYSIS_CLOCK_TICK)
                    .waiting()
                    .within(ANALYSIS_HOST_CEILING),
            );
            let _ = sender.send(finished);
        });
    if spawned.is_err() {
        return Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_TRANSIENT_ERROR,
            NOT_RUN_MESSAGE.to_string(),
        ));
    }
    let waited = ANALYSIS_HOST_CEILING.saturating_add(ANALYSIS_ABANDON_GRACE);
    match ::tokio::time::timeout(waited, receiver).await {
        Ok(Ok(finished)) => read_run(&finished.completion),
        // The thread ended without reporting, or is still going: nothing answered for the
        // analysis, which is this emulator's own failure rather than anything the code did.
        _ => Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_INTERNAL_ERROR,
            NOT_RUN_MESSAGE.to_string(),
        )),
    }
}

/// What a job reports when nothing ran its analysis at all. Fixed text of this emulator's: it
/// says what did not happen rather than inventing an outcome for it.
const NOT_RUN_MESSAGE: &str =
    "this emulator did not run the analysis of this protected job, so it has no outcome for it";

/// What the analysis produced, given what the interpreter answered.
fn read_run(completion: &python::Completion) -> Result<Vec<NamedResult>, ProtectedJobError> {
    match completion {
        // The entry module REPORTS what the run came to: the datasets the analysis returned,
        // its two console streams, and the exception it ended on when it ended on one.
        python::Completion::Returned(answered) => reported_run(answered),
        // A streaming answer is one nothing here asks for, so a run that produced one is a run
        // this service can say nothing about.
        python::Completion::Streamed { .. } => Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_INTERNAL_ERROR,
            NOT_RUN_MESSAGE.to_string(),
        )),
        // The entry module itself raised, which is not the analysis's own failure.
        python::Completion::Raised {
            error_type,
            error_message,
            ..
        } => Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_INTERNAL_ERROR,
            format!("{error_type}: {error_message}"),
        )),
        // A BOUND of this emulator stopped the run: the analysis asked for more compute than
        // there was to run it with, which is the category that names.
        python::Completion::Stopped(stop) => Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_INSUFFICIENT_COMPUTE,
            stop.reason().to_string(),
        )),
        // The interpreter could not be built or driven, which says nothing about the analysis.
        python::Completion::Internal(_) => Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_INTERNAL_ERROR,
            NOT_RUN_MESSAGE.to_string(),
        )),
    }
}

/// The run as the entry module reported it: the datasets it returned, or the exception the
/// analysis ended on.
///
/// A document this emulator's own entry module wrote, so a document that does not parse is this
/// emulator's failure rather than the analysis's.
fn reported_run(answered: &str) -> Result<Vec<NamedResult>, ProtectedJobError> {
    let Ok(reported) = ::serde_json::from_str::<::serde_json::Value>(answered) else {
        return Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_INTERNAL_ERROR,
            NOT_RUN_MESSAGE.to_string(),
        ));
    };
    let text = |member: &str| {
        reported
            .get(member)
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let error_type = text("errorType");
    if !error_type.is_empty() {
        // The ANALYSIS's own exception, as the class it was raised as and the sentence it
        // carried — the script was not one that could be run to its end, which is the category
        // the model documents for a script or an execution environment that is not valid.
        return Err(protected_job_error(
            PROTECTED_JOB_ERROR_CODE_MALFORMED_SCRIPT,
            format!("{error_type}: {}", text("errorMessage")),
        ));
    }
    let mut results = Vec::new();
    for held in reported
        .get("results")
        .and_then(::serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let columns: Vec<Column> = held
            .get("columns")
            .and_then(::serde_json::Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|name| Column {
                name: name.as_str().unwrap_or_default().to_string(),
                // A dataset the analysis computed declares no type of its own: the values it
                // answered are what each column holds.
                declared_type: None,
            })
            .collect();
        let rows: Vec<Vec<Cell>> = held
            .get("rows")
            .and_then(::serde_json::Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|row| {
                row.as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter()
                    .map(answered_cell)
                    .collect()
            })
            .collect();
        results.push(NamedResult {
            name: held
                .get("name")
                .and_then(::serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            rows: ResultSet {
                columns,
                rows,
                affected: 0,
                last_insert_id: 0,
            },
        });
    }
    Ok(results)
}

/// One value the analysis answered, in the storage class it answered it in.
fn answered_cell(held: &::serde_json::Value) -> Cell {
    match held {
        ::serde_json::Value::Null => Cell::Null,
        ::serde_json::Value::Bool(held) => Cell::Text(held.to_string()),
        ::serde_json::Value::Number(number) => match number.as_i64() {
            Some(whole) => Cell::Integer(whole),
            None => Cell::Real(number.as_f64().unwrap_or_default()),
        },
        ::serde_json::Value::String(text) => Cell::Text(text.clone()),
        // A structured value reaches a result file as the document it is, which is how a
        // columnar or delimited file carries one.
        other => Cell::Text(other.to_string()),
    }
}

/// Write what the analysis returned where the job's results GO, and report the
/// `ProtectedJobResult` the job carries for it.
///
/// `target` is the Amazon S3 location the rows are written at
/// ([`ClaimedProtectedJob::result_target`]), which the reported configuration does not always
/// spell: a destination naming the receiving MEMBER is written to the location that member's
/// own membership configured, and reported as the member that received the results.
fn write_results<Eng: Send + Sync + 'static>(
    engine: &Eng,
    job: &ProtectedJob,
    result_format: Option<&str>,
    target: Option<&ProtectedJobS3OutputConfigurationOutput>,
    results: &[NamedResult],
) -> Result<Option<ProtectedJobResult>, ProtectedJobError> {
    let Some(configuration) = job.result_configuration.as_ref() else {
        // Nothing names a destination for the results, so none was written and the job reports
        // no result rather than one nothing holds.
        return Ok(None);
    };
    // The rows go to the Amazon S3 location in effect, whichever way the destination was named:
    // an analysis that returned no dataset wrote nothing, and so did a destination no location
    // could be resolved for.
    let written = match (target, results.is_empty()) {
        (Some(target), false) => Some(write_objects(engine, job, result_format, results, target)?),
        _ => None,
    };
    let output = match &configuration.output_configuration {
        ProtectedJobOutputConfigurationOutput::S3(_) => {
            let Some(written) = written else {
                // There is nothing at the location, so there is no location to report one at.
                return Ok(None);
            };
            ProtectedJobOutput::S3(written)
        }
        // A `member` output configuration delivers the results to that member — written to the
        // location that member's own membership configured — which is what the `memberList`
        // output reports: "the list of member Amazon Web Services account(s) that received the
        // results of the job".
        ProtectedJobOutputConfigurationOutput::Member(member) => {
            ProtectedJobOutput::memberList(vec![ProtectedJobSingleMemberOutput {
                account_id: member.account_id.clone(),
            }])
        }
        // An intermediate-table output writes the rows into a collaboration resource this slice
        // holds no data plane for.
        ProtectedJobOutputConfigurationOutput::intermediateTable(_) => {
            return Err(protected_job_error(
                PROTECTED_JOB_ERROR_CODE_INVALID_RESOURCE,
                "The results of this protected job cannot be written to an intermediate table."
                    .to_string(),
            ))
        }
    };
    Ok(Some(ProtectedJobResult { output }))
}

/// Write each dataset the analysis returned as ONE object under `<keyPrefix>/<job id>/<result
/// name>/`, and report the folder every one of them is under.
///
/// The LOCATION the job reports is that folder — the address every object of this one job is
/// under — and each object's own name inside it is the part-file name of the write that
/// produced it ([`RESULT_PART_NAME_PREFIX`]), carrying the extension of the format the result
/// configuration asked for.
fn write_objects<Eng: Send + Sync + 'static>(
    engine: &Eng,
    job: &ProtectedJob,
    result_format: Option<&str>,
    results: &[NamedResult],
    target: &ProtectedJobS3OutputConfigurationOutput,
) -> Result<ProtectedJobS3Output, ProtectedJobError> {
    // "If you don't specify a format, results are written as CSV"
    // (`ProtectedJobS3OutputConfigurationInput$resultFormat`).
    let parquet = result_format.is_some_and(|format| format.eq_ignore_ascii_case(RESULT_FORMAT_PARQUET));
    let extension = if parquet { "parquet" } else { "csv" };
    let folder = result_folder(target.key_prefix.as_deref(), &job.id);
    for result in results {
        let body = if parquet {
            encode_parquet(&result.rows)
        } else {
            encode_csv(&result.rows)
        }
        .ok_or_else(|| {
            protected_job_error(
                PROTECTED_JOB_ERROR_CODE_INVALID_RESOURCE,
                format!(
                    "The results of this protected job could not be written in the {} format.",
                    result_format.unwrap_or(RESULT_FORMAT_CSV)
                ),
            )
        })?;
        let key = format!(
            "{folder}{name}{RESULT_PART_NAME_PREFIX}{task:05}-{write}{RESULT_PART_NAME_SUFFIX}\
             .{extension}",
            name = result_segment(&result.name),
            task = FIRST_RESULT_PART,
            write = super::new_uuid(),
        );
        store_result_object(engine, &target.bucket, &key, body).map_err(|refusal| {
            match refusal {
                ResultObjectRefusal::NoObjectStore => protected_job_error(
                    PROTECTED_JOB_ERROR_CODE_INTERNAL_ERROR,
                    "There is no object store to write the results of this protected job to."
                        .to_string(),
                ),
                // A bucket the result configuration names that nothing holds is a resource the
                // job referenced and that does not exist, rather than a write this emulator
                // refused.
                ResultObjectRefusal::NoSuchBucket => protected_job_error(
                    PROTECTED_JOB_ERROR_CODE_RESOURCE_NOT_FOUND,
                    format!(
                        "The bucket {} that the results of this protected job are written to \
                         does not exist.",
                        target.bucket
                    ),
                ),
                // The bucket is there, so what refused the write is a ceiling of the object
                // store: the results went past the room there was to hold them.
                ResultObjectRefusal::PastTheRoomItHad => protected_job_error(
                    PROTECTED_JOB_ERROR_CODE_INSUFFICIENT_COMPUTE,
                    format!(
                        "The results of this protected job could not be written to the bucket \
                         {}.",
                        target.bucket
                    ),
                ),
            }
        })?;
    }
    Ok(ProtectedJobS3Output {
        // The `s3://` spelling of the folder, through the scheme this workspace names an S3
        // location by (`service_common::s3_uri`).
        location: format!(
            "{scheme}://{bucket}/{folder}",
            scheme = ::service_common::s3_uri::S3_SCHEME,
            bucket = target.bucket
        ),
    })
}

/// The `ResultFormat` a configuration that names none is written in, which a refusal about the
/// format names.
const RESULT_FORMAT_CSV: &str = "CSV";

/// The folder every object of ONE job's results is written under: the configured key prefix,
/// then the job's own id. Always ends in `/`, so a key is the folder followed by an object name
/// and the location is the folder itself.
fn result_folder(key_prefix: Option<&str>, job_id: &str) -> String {
    match key_prefix.map(|prefix| prefix.trim_end_matches('/')) {
        Some(prefix) if !prefix.is_empty() => format!("{prefix}/{job_id}/"),
        _ => format!("{job_id}/"),
    }
}

/// The segment of a key that names WHICH result of the job an object holds: the name the
/// analysis gave that dataset, followed by `/`. A dataset the analysis named nothing is written
/// directly under the job's own folder.
fn result_segment(name: &str) -> String {
    let trimmed: String = name
        .chars()
        .filter(|held| held.is_ascii_alphanumeric() || matches!(held, '_' | '-' | '.'))
        .collect();
    if trimmed.is_empty() {
        return String::new();
    }
    format!("{trimmed}/")
}

/// The module this service RUNS a protected job's analysis FROM, and the function in it the
/// interpreter calls.
const ANALYSIS_ENTRY_MODULE: &str = "__cleanrooms_protected_job";

/// See [`ANALYSIS_ENTRY_MODULE`].
const ANALYSIS_ENTRY_FUNCTION: &str = "run";

/// The entry module: it runs the analysis the way Clean Rooms runs one — the program is
/// executed, the `entrypoint` function it defines is called with the job's context, and the
/// datasets it returns are read back — and reports what the run came to: those datasets, the
/// two console streams the program wrote, and the exception it ended on when it ended on one.
///
/// Reporting rather than raising is how the run's outcome reaches this service: the engine's own
/// bounds are unaffected, because a run whose budget was spent is reported as stopped whatever
/// the program answered.
const ANALYSIS_ENTRY_SOURCE: &str = r#"
"""Runs the PySpark analysis of one Clean Rooms protected job."""

import sys
import traceback


class _Console:
    """One console stream of the analysis, bounded by what one run keeps of it."""

    def __init__(self, limit):
        self._parts = []
        self._kept = 0
        self._limit = limit

    def write(self, text):
        if not isinstance(text, str):
            text = str(text)
        room = self._limit - self._kept
        if room > 0:
            kept = text[:room]
            self._parts.append(kept)
            self._kept += len(kept)
        return len(text)

    def writelines(self, lines):
        for line in lines:
            self.write(line)

    def flush(self):
        return None

    def isatty(self):
        return False

    def text(self):
        return "".join(self._parts)


def _value(held):
    """One cell as the answer document carries it: the value itself where it is one the
    document can hold, else the text it renders as."""
    if held is None or isinstance(held, (bool, int, float, str)):
        return held
    return str(held)


class _ReferencedTables(dict):
    """The relations the analysis may read, each as the DATASET its rows are.

    A Clean Rooms analysis reads a relation of its collaboration through the name the
    submitting membership associated the configured table under, and what it is handed for
    that name is the dataset of its rows. The dataset is read when the analysis asks for the
    name, so an analysis that reads one of its relations and not another reads only what it
    asked for.
    """

    def __init__(self, session, names):
        super().__init__((str(name), None) for name in names)
        self._session = session

    def _read(self, name):
        held = dict.get(self, name)
        if held is None:
            # The identifier as SQL: quoted, with an embedded quote doubled, so a name the
            # collaboration holds cannot be read as syntax.
            held = self._session.sql('SELECT * FROM "%s"' % (name.replace('"', '""'),))
            dict.__setitem__(self, name, held)
        return held

    def __getitem__(self, name):
        held = str(name)
        if held not in self.keys():
            raise KeyError(name)
        return self._read(held)

    def get(self, name, default=None):
        held = str(name)
        if held not in self.keys():
            return default
        return self._read(held)

    def values(self):
        return [self._read(name) for name in self.keys()]

    def items(self):
        return [(name, self._read(name)) for name in self.keys()]


def _returned_results(returned):
    """The datasets the analysis returned, as `(name, dataset)` pairs.

    An analysis answers its results under `results`, one dataset per name it gives it, and the
    dataset itself travels either directly under that name or under `result`.
    """
    if not isinstance(returned, dict):
        return []
    held = returned.get("results")
    if held is None:
        return []
    if isinstance(held, dict):
        pairs = list(held.items())
    else:
        pairs = [("", one) for one in held]
    results = []
    for name, one in pairs:
        dataset = one.get("result") if isinstance(one, dict) else one
        if dataset is None:
            raise TypeError("the analysis returned no dataset for the result %s" % (name,))
        results.append((str(name), dataset))
    return results


def run(event, context):
    out = _Console(event["streamCharacters"])
    err = _Console(event["streamCharacters"])
    held = (sys.stdout, sys.stderr)
    sys.stdout = out
    sys.stderr = err
    results = []
    error_type = ""
    error_message = ""
    try:
        from pyspark.sql import SparkSession

        session = SparkSession.builder.appName(event["job"]).getOrCreate()
        namespace = {"__name__": "__main__", "__file__": event["path"]}
        exec(compile(event["source"], event["path"], "exec"), namespace)
        entrypoint = namespace.get("entrypoint")
        if not callable(entrypoint):
            raise TypeError(
                "this analysis defines no entrypoint function, so there is nothing to run"
            )
        returned = entrypoint(
            {
                "sparkSession": session,
                "referencedTables": _ReferencedTables(session, event["referencedTables"]),
                "parameters": dict(event["parameters"]),
            }
        )
        for name, dataset in _returned_results(returned):
            results.append(
                {
                    "name": name,
                    "columns": [str(column) for column in dataset.columns],
                    "rows": [
                        [_value(cell) for cell in list(row)] for row in dataset.collect()
                    ],
                }
            )
    except BaseException as raised:
        error_type = type(raised).__name__
        error_message = str(raised)
        trace = sys.exc_info()[2]
        # This module's own frame is not part of the analysis's traceback.
        if trace is not None and trace.tb_next is not None:
            trace = trace.tb_next
        err.write("".join(traceback.format_exception(type(raised), raised, trace)))
    finally:
        sys.stdout, sys.stderr = held
    return {
        "results": results,
        "stdout": out.text(),
        "stderr": err.text(),
        "errorType": error_type,
        "errorMessage": error_message,
    }
"#;
