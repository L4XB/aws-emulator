// SPDX-License-Identifier: CC0-1.0

//! The harness the device-facing suites of this test crate share.
//!
//! Every suite that drives this plane needs the same four things: an engine holding
//! the one command its executions are started from, an HTTP call through the
//! multi-service router (so what is asserted is the wire behaviour a device agent
//! sees), a way to put a stored execution into the state a row asks about, and a way
//! to read the SHARED record back the way the IoT control plane reading the same
//! record would. They live here once, and each suite keeps only its own table and
//! its own assertions.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::mqtt_jobs::notify_next_topic;
use service_com_amazonaws_iot_awsiotservice::state::{
    service_state as iot_registry, ThingConfiguration,
};
use service_common::error_type_locator::ERROR_TYPE_HEADER;
use service_common::iot_job_executions::JobExecutionStore;
use service_common::iot_job_rollout::{AbortCriterion, RetryCriterion, ABORT_ACTION_CANCEL};
use service_common::iot_jobs::{IotJob, IotJobStore};
use service_common::iot_mqtt_broker::commands::JSON_CONTENT_TYPE;
use service_common::iot_mqtt_broker::{broker_state, MqttSession};
use service_com_amazonaws_iotjobsdataplane_iotlaserthingjobmanagerexternalservice::state::{
    command_registry,
    iot_commands::{CommandFacts, CommandPayload},
    service_state, JobExecutionRecord,
};
use service_com_amazonaws_iotjobsdataplane_iotlaserthingjobmanagerexternalservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names this service's
/// signing name, which is how the router picks the service for a request.
const SIGV4: &str = "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/us-east-1/iot-jobs-data/aws4_request, SignedHeaders=host, Signature=0";

/// The command every execution these suites start runs: a control-plane resource, so
/// the shared index is seeded with it by [`Emulator::new`].
pub(crate) const COMMAND_ARN: &str = "arn:aws:iot:us-east-1:111122223333:command/reboot";

/// A terminal value of the model's `JobExecutionStatus` that a device reported
/// before any deadline passed, for the rows that prove an execution which finished
/// on its own is left exactly as it finished.
pub(crate) const STATUS_SUCCEEDED: &str = "SUCCEEDED";

/// One emulator holding one shared engine, driven over HTTP.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        // An execution starts only for a command that EXISTS; commands are the
        // control plane's resource (`iot:CreateCommand`, a scaffold in its own crate
        // under its own issue), so the shared index is seeded with the one command
        // these suites start — the same write that create makes. The refusal an
        // unregistered command gets is asserted in `command_execution_validation.rs`.
        Self::with_commands(&[(COMMAND_ARN, CommandFacts::default())])
    }

    /// An emulator whose shared IoT command index holds exactly `commands`, each
    /// with the facts its create decided — for a suite whose rows need a command in
    /// a particular form (a static payload, a deprecation) or need none at all.
    pub(crate) fn with_commands(commands: &[(&str, CommandFacts)]) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        {
            let index = command_registry(&*engine).expect("the shared IoT command index");
            let mut index = index.lock();
            for (command_arn, facts) in commands {
                index
                    .register(command_arn, *facts)
                    .unwrap_or_else(|refusal| panic!("register {command_arn}: {refusal}"));
            }
        }
        let mut router = MultiServiceRouter::new();
        // These tests exercise handler behaviour, not request signing.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// `StartCommandExecution` exactly as a row asks for it — any `targetArn`, any
    /// `commandArn`, and `parameters` when the row supplies them — answering the
    /// status and body the wire carried, so a suite can assert on a REFUSAL as well
    /// as on an accept.
    pub(crate) async fn start_command(
        &self,
        target_arn: &str,
        command_arn: &str,
        parameters: Option<&Value>,
    ) -> (u16, Value) {
        let mut body = json!({"targetArn": target_arn, "commandArn": command_arn});
        if let Some(parameters) = parameters {
            body["parameters"] = parameters.clone();
        }
        self.call("POST", "/command-executions", Some(body)).await
    }

    /// `StartCommandExecution` carrying exactly `body` — for a suite whose rows vary
    /// members the helpers above do not take (`clientToken`,
    /// `executionTimeoutSeconds`, a deliberately malformed document).
    pub(crate) async fn start_command_body(&self, body: Value) -> (u16, Value) {
        self.call("POST", "/command-executions", Some(body)).await
    }

    /// One request of this plane on the wire, answered as its status and its body —
    /// the call every helper above is built from, and the one a suite reaches for
    /// when its row names a method and path none of them covers.
    pub(crate) async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let answered = self.answer(method, path, body).await;
        (answered.status, answered.body)
    }

    /// One call answered as the wire carried it: the status, the body, AND the header a
    /// restJson1 client resolves a failure's error shape from — for a suite that asserts
    /// on how a refusal is NAMED as well as on how it is worded.
    pub(crate) async fn answer(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Answered {
        let payload = body.map_or_else(Bytes::new, |body| Bytes::from(body.to_string()));
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://data.jobs.iot.us-east-1.amazonaws.com{path}"))
            .header("authorization", SIGV4)
            .header("content-type", "application/json")
            .body(payload)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get(ERROR_TYPE_HEADER)
            .and_then(|named| named.to_str().ok())
            .map(str::to_string);
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Answered {
            status,
            error_type,
            body,
        }
    }

    /// Record the literal payload the command `command_arn` hands its device — the second
    /// half of the write `iot:CreateCommand` makes for a command created with a static
    /// `payload`.
    ///
    /// A command carrying no payload has no bytes to hand a device, so a start publishes
    /// nothing on the device's request topic; a suite that asserts on that delivery
    /// records one first.
    pub(crate) fn with_static_command_payload(&self, command_arn: &str) {
        let index = command_registry(&*self.engine).expect("the shared IoT command index");
        assert!(
            index.lock().set_payload(
                command_arn,
                Some(CommandPayload {
                    content: br#"{"operation":"reboot"}"#.to_vec(),
                    content_type: Some(JSON_CONTENT_TYPE.to_string()),
                }),
            ),
            "recording a payload must find {command_arn} registered"
        );
    }

    /// Register `thing` in the IoT control plane's thing registry — the write
    /// `iot:CreateThing` makes.
    ///
    /// A command execution is started only on a device the account HOLDS, so a suite
    /// whose rows expect a start to be SERVED puts the device in the registry first,
    /// exactly as it seeds the command the execution runs. Registering twice is the
    /// create's own idempotence and writes nothing new.
    pub(crate) fn register_thing(&self, thing: &str) {
        let registry = iot_registry(&*self.engine).expect("the IoT thing registry");
        let mut registry = registry.lock();
        registry
            .register_thing("us-east-1", thing.to_string(), ThingConfiguration::default())
            .unwrap_or_else(|refusal| panic!("register the thing {thing}: {refusal:?}"));
    }

    /// Start a command execution on `thing`, optionally with the
    /// `executionTimeoutSeconds` timer the start arms, and answer the minted id —
    /// the `jobId` the device's own operations name the execution by.
    ///
    /// The device is REGISTERED first ([`Emulator::register_thing`]): this helper
    /// asserts the start was served, and a start is served only for a device the
    /// registry holds. A suite about that gate itself drives the wire directly.
    pub(crate) async fn start_command_on(
        &self,
        thing: &str,
        timeout_seconds: Option<i64>,
    ) -> String {
        self.register_thing(thing);
        let mut body = json!({
            "targetArn": format!("arn:aws:iot:us-east-1:111122223333:thing/{thing}"),
            "commandArn": COMMAND_ARN,
        });
        if let Some(seconds) = timeout_seconds {
            body["executionTimeoutSeconds"] = json!(seconds);
        }
        let (status, answered) = self.call("POST", "/command-executions", Some(body)).await;
        assert_eq!(
            status, 200,
            "starting a command on {thing} must answer 200, got {status} {answered}"
        );
        answered["executionId"]
            .as_str()
            .unwrap_or_else(|| panic!("expected an executionId, got {answered}"))
            .to_string()
    }

    /// `StartCommandExecution` on `thing` carrying `parameters`, answered as it came
    /// off the wire — for a suite whose rows are starts the service may REFUSE, so the
    /// status and the body are the assertion rather than a minted id.
    pub(crate) async fn start_command_with_parameters(
        &self,
        thing: &str,
        parameters: &Value,
    ) -> (u16, Value) {
        self.register_thing(thing);
        self.call(
            "POST",
            "/command-executions",
            Some(json!({
                "targetArn": format!("arn:aws:iot:us-east-1:111122223333:thing/{thing}"),
                "commandArn": COMMAND_ARN,
                "parameters": parameters,
            })),
        )
        .await
    }

    pub(crate) async fn pending(&self, thing: &str) -> (u16, Value) {
        self.call("GET", &format!("/things/{thing}/jobs"), None).await
    }

    /// `DescribeJobExecution` on `job_id` (which may be the `$next` label), with
    /// `query` carrying this read's `includeJobDocument` / `executionNumber` or
    /// empty for a request that sends neither.
    pub(crate) async fn describe(&self, thing: &str, job_id: &str, query: &str) -> (u16, Value) {
        self.call("GET", &format!("/things/{thing}/jobs/{job_id}{query}"), None)
            .await
    }

    pub(crate) async fn start_next(&self, thing: &str, body: Value) -> (u16, Value) {
        self.call("PUT", &format!("/things/{thing}/jobs/$next"), Some(body))
            .await
    }

    pub(crate) async fn update(&self, thing: &str, job_id: &str, body: Value) -> (u16, Value) {
        self.call("POST", &format!("/things/{thing}/jobs/{job_id}"), Some(body))
            .await
    }

    /// Put one stored execution into the state a row asks about: the status a device
    /// drove it to and the deadlines its timers were armed with. This is the state a
    /// live service reaches by waiting, without a test that sleeps for it.
    pub(crate) fn with_stored_execution<F>(&self, thing: &str, job_id: &str, mutate: F)
    where
        F: FnOnce(&mut JobExecutionRecord),
    {
        let store = service_state(&*self.engine).expect("the shared job-execution store");
        let mut store = store.lock();
        let index = store
            .execution_index(thing, job_id, None)
            .unwrap_or_else(|| panic!("{thing} must hold the execution {job_id}"));
        mutate(
            store
                .record_mut(thing, index)
                .expect("the index came from this store"),
        );
    }

    /// The shared engine this emulator was built from — for a suite that has to seed a
    /// store ANOTHER service owns (the IoT jobs store a job's rollout criteria live in)
    /// the way that service's own create writes it.
    pub(crate) fn engine(&self) -> &Arc<engine::InMemoryEngine> {
        &self.engine
    }

    /// Put a device's MQTT session in the shared broker, subscribed to the one topic its
    /// jobs announcements arrive on and OFFLINE — a persistent session, so what the
    /// service published for it is readable from the session itself instead of over a
    /// socket a suite would have to hold open.
    pub(crate) fn subscribe_to_announcements(&self, thing: &str) {
        self.subscribe_to(thing, &[notify_next_topic(thing)]);
    }

    /// The same for a suite whose rows wait on OTHER topics of the device's own reserved
    /// space: the session subscribes to exactly `filters`, each at QoS 1 — the QoS the
    /// broker's own publications on the reserved topics are made at, so an offline session
    /// keeps them.
    pub(crate) fn subscribe_to(&self, thing: &str, filters: &[String]) {
        let session = MqttSession {
            client_id: thing.to_string(),
            subscriptions: filters
                .iter()
                .map(|filter| (filter.clone(), 1))
                .collect(),
            ..MqttSession::default()
        };
        broker_state(&*self.engine)
            .expect("the shared MQTT broker store")
            .lock()
            .sessions
            .insert(thing.to_string(), session);
    }

    /// What the service has published to that device's session since this was last asked,
    /// each message as its topic and its parsed body, oldest first.
    pub(crate) fn announcements(&self, thing: &str) -> Vec<(String, Value)> {
        let broker = broker_state(&*self.engine).expect("the shared MQTT broker store");
        let mut broker = broker.lock();
        let session = broker
            .sessions
            .get_mut(thing)
            .unwrap_or_else(|| panic!("{thing} must hold an MQTT session"));
        session
            .queued_messages
            .drain(..)
            .map(|message| {
                let body: Value = serde_json::from_slice(&message.payload).unwrap_or_else(|error| {
                    panic!(
                        "the message on {} is not JSON ({error}): {:?}",
                        message.topic,
                        String::from_utf8_lossy(&message.payload)
                    )
                });
                (message.topic, body)
            })
            .collect()
    }

    /// The status and `lastUpdatedAt` the SHARED store holds — what the IoT control
    /// plane, reading the same record, would report.
    pub(crate) fn stored(&self, thing: &str, job_id: &str) -> (String, i64) {
        let record = self.stored_execution(thing, job_id);
        (record.status, record.last_updated_at)
    }

    /// The whole of the SHARED record — the one the IoT control plane reads too — for
    /// a suite that asserts on more of it than the status: the version a device sees,
    /// the stamps, and the deadlines the record's timers still carry.
    pub(crate) fn stored_execution(&self, thing: &str, job_id: &str) -> StoredExecution {
        let store = service_state(&*self.engine).expect("the shared job-execution store");
        let store = store.lock();
        store
            .execution_index(thing, job_id, None)
            .and_then(|index| store.record(thing, index))
            .map(|record| StoredExecution {
                status: record.status.clone(),
                version_number: record.version_number,
                started_at: record.started_at,
                last_updated_at: record.last_updated_at,
                step_timeout_expires_at: record.step_timeout_expires_at,
                execution_timeout_expires_at: record.execution_timeout_expires_at,
            })
            .unwrap_or_else(|| panic!("{thing} must hold the execution {job_id}"))
    }
}

/// One answer off the wire as a refusal suite asserts on it: the status, the error shape
/// the `x-amzn-errortype` header names (absent on a success), and the body.
#[derive(Debug, Clone)]
pub(crate) struct Answered {
    pub(crate) status: u16,
    pub(crate) error_type: Option<String>,
    pub(crate) body: Value,
}

/// A stored execution as these suites assert on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StoredExecution {
    pub(crate) status: String,
    pub(crate) version_number: i64,
    pub(crate) started_at: Option<i64>,
    pub(crate) last_updated_at: i64,
    pub(crate) step_timeout_expires_at: Option<i64>,
    pub(crate) execution_timeout_expires_at: Option<i64>,
}

impl StoredExecution {
    /// The instant this record would move to `TIMED_OUT` at: the SOONEST armed
    /// timer's deadline, or `None` while no timer is armed.
    pub(crate) fn deadline(&self) -> Option<i64> {
        [self.step_timeout_expires_at, self.execution_timeout_expires_at]
            .into_iter()
            .flatten()
            .min()
    }
}

/// The wire error code of a modeled failure (restJson1 carries it in `__type`).
pub(crate) fn error_code(body: &Value) -> &str {
    body["__type"].as_str().unwrap_or("")
}

/// The `message` of a modeled failure.
pub(crate) fn error_message(body: &Value) -> &str {
    body["message"].as_str().unwrap_or("")
}

/// The `jobId`s of one pending list, in the order the service returned them.
pub(crate) fn job_ids(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap_or_else(|| panic!("expected a list of summaries, got {list}"))
        .iter()
        .map(|summary| summary["jobId"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The job document a seeded job carries, so a further attempt can be read back with it.
pub(crate) const JOB_DOCUMENT: &str = r#"{"operation":"reboot"}"#;

/// An instant long past, used as the deadline a row's timer already reached.
pub(crate) const PASSED_DEADLINE: i64 = 1;

/// One stored attempt as the rollout suites assert on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Attempt {
    pub(crate) execution_number: i64,
    pub(crate) status: String,
    pub(crate) retry_attempt: i64,
}

/// Seed a job that is rolling out to `things` with the criteria a row configures, and
/// queue one execution of it on each of them — the write `iot:CreateJob` makes.
pub(crate) fn seed_job(
    emulator: &Emulator,
    job_id: &str,
    things: &[&str],
    abort: Vec<AbortCriterion>,
    retry: Vec<RetryCriterion>,
) {
    let engine = emulator.engine();
    {
        let jobs = engine.state::<IotJobStore>();
        let mut jobs = jobs.lock();
        let mut job = IotJob::in_progress(
            job_id.to_string(),
            format!("arn:aws:iot:us-east-1:111122223333:job/{job_id}"),
            10,
        );
        job.abort_criteria = abort;
        job.retry_criteria = retry;
        jobs.register(job).expect("the job registers");
    }
    let executions = engine.state::<JobExecutionStore>();
    let mut executions = executions.lock();
    for thing in things {
        executions
            .try_insert_execution(JobExecutionRecord::queued(
                job_id.to_string(),
                (*thing).to_string(),
                Some(JOB_DOCUMENT.to_string()),
                10,
            ))
            .expect("the execution is admitted");
    }
}

/// Every attempt the device holds of `job_id`, oldest first.
pub(crate) fn attempts(emulator: &Emulator, thing: &str, job_id: &str) -> Vec<Attempt> {
    let executions = emulator.engine().state::<JobExecutionStore>();
    let executions = executions.lock();
    executions
        .executions_for(thing)
        .iter()
        .filter(|record| record.job_id == job_id)
        .map(|record| Attempt {
            execution_number: record.execution_number,
            status: record.status.clone(),
            retry_attempt: record.retry_attempt,
        })
        .collect()
}

/// The status the shared jobs store holds for `job_id`.
pub(crate) fn job_status(emulator: &Emulator, job_id: &str) -> String {
    let jobs = emulator.engine().state::<IotJobStore>();
    let jobs = jobs.lock();
    jobs.job(job_id)
        .unwrap_or_else(|| panic!("the job {job_id} is stored"))
        .status
        .clone()
}

/// A retry criterion naming `failure_type`.
pub(crate) fn retry(failure_type: &str, number_of_retries: i64) -> RetryCriterion {
    RetryCriterion {
        failure_type: failure_type.to_string(),
        number_of_retries,
    }
}

/// An abort criterion naming `failure_type`, with the bounds a row needs.
pub(crate) fn abort(failure_type: &str, threshold: f64, minimum: i64) -> AbortCriterion {
    AbortCriterion {
        failure_type: failure_type.to_string(),
        action: ABORT_ACTION_CANCEL.to_string(),
        threshold_percentage: threshold,
        min_number_of_executed_things: minimum,
    }
}

/// The device takes the work up with a step timer, and that deadline is then put in the
/// past — the state a live service reaches once the timer expires, without a suite that
/// sleeps for it.
pub(crate) async fn take_up_and_let_the_deadline_pass(
    emulator: &Emulator,
    thing: &str,
    job_id: &str,
) {
    let (status, body) = emulator
        .start_next(thing, json!({"stepTimeoutInMinutes": 1}))
        .await;
    assert_eq!(
        status, 200,
        "{thing} must be able to take the work up, got {status} {body}"
    );
    emulator.with_stored_execution(thing, job_id, |record| {
        record.step_timeout_expires_at = Some(PASSED_DEADLINE);
    });
}
