// SPDX-License-Identifier: CC0-1.0

//! The DAEMON a worker-tier environment runs beside its application: the process
//! that takes each task off the environment's work queue and hands it to that
//! application.
//!
//! RECORDED BEHAVIOUR. A worker environment is "an environment that pulls tasks
//! from an Amazon SQS queue": the daemon on each of its instances reads the
//! environment's work queue, POSTS the body of every message it takes to the
//! application over HTTP — at the path its own configuration names
//! (`aws:elasticbeanstalk:sqsd` / `HttpPath`), with the media type that
//! configuration states and the `X-Aws-Sqsd-*` headers that describe the message —
//! and then decides the message's fate from what the application ANSWERED:
//!
//! * an acknowledgement (a 2xx) means the task was carried out, so the message is
//!   DELETED from the queue and no consumer sees it again;
//! * anything else is a refusal, so the message is RETURNED to the queue — made
//!   visible again after the daemon's own `ErrorVisibilityTimeout` — and offered
//!   once more. Each of those deliveries counts against the work queue's own
//!   redrive policy, so a task the application keeps refusing ends up in the
//!   dead-letter queue that policy names once it has been delivered as often as
//!   `MaxRetries` allows, which is Amazon SQS's own doing rather than this
//!   module's.
//!
//! Nothing here is synthesised. The queue is read through Amazon SQS itself
//! ([`::service_common::sqs_client`], over this emulator's in-process callback),
//! so a delivery the daemon makes counts exactly as a client's own
//! `ReceiveMessage` does; the application is RUN
//! ([`DeployedApplication::serve`]), so the status that decides the message's
//! fate is the one the deployed code answered; and the delete and the release are
//! made with the receipt that read handed over.
//!
//! # How a pass is driven
//!
//! Nothing sleeps inside a request, and no request waits for a pass. One pass over
//! the environments of a store is [`deliver_worker_tasks`], and the TASK each store
//! is polled by makes it ([`drive_worker_daemons`], claimed once per store and
//! armed by every answered call of this service): it settles what the CLOCK has
//! already made due, makes a pass, hands the runtime back for [`POLL_INTERVAL`]
//! and makes another — so an environment's queue is drained with no client action
//! at all, which is the whole of what a worker tier is, and a client watching the
//! queue the application writes its results to sees what the daemon did without
//! calling this service again.
//!
//! That the CLOCK's own work comes first is part of the same rule: the launch an
//! environment settles in is owed at its due instant whether or not anybody reads
//! the environment ([`super::PendingStatus`]), and it is the launch that puts the
//! daemon on the instances — so an environment nobody has read since its launch is
//! one whose daemon is polling all the same, rather than one left in `Launching`
//! until some caller happens to look.
//!
//! At most one pass of a store runs at a time ([`claim_pass`]), and a pass is
//! bounded in what it takes on ([`MAX_ENVIRONMENTS_PER_PASS`],
//! [`MAX_TASKS_PER_PASS`]).

use super::*;

use ::std::sync::Arc;

/// The `User-Agent` the daemon identifies itself to the application by.
pub const SQSD_USER_AGENT: &str = "aws-sqsd/3.0";

/// The id of the message this request carries the body of.
pub const HEADER_SQSD_MESSAGE_ID: &str = "x-aws-sqsd-msgid";

/// The queue the daemon took it from.
pub const HEADER_SQSD_QUEUE: &str = "x-aws-sqsd-queue";

/// When the daemon first received that message, as an instant.
pub const HEADER_SQSD_FIRST_RECEIVED_AT: &str = "x-aws-sqsd-first-received-at";

/// How many times the message has been delivered, this delivery included.
pub const HEADER_SQSD_RECEIVE_COUNT: &str = "x-aws-sqsd-receive-count";

/// Who sent the message, as Amazon SQS reports the sender of it.
pub const HEADER_SQSD_SENDER_ID: &str = "x-aws-sqsd-sender-id";

/// The prefix each of the message's own ATTRIBUTES is carried under:
/// `X-Aws-Sqsd-Attr-<attribute name>`.
pub const HEADER_SQSD_ATTRIBUTE_PREFIX: &str = "x-aws-sqsd-attr-";

/// The message attribute Amazon SQS reports the number of deliveries in.
const ATTRIBUTE_RECEIVE_COUNT: &str = "ApproximateReceiveCount";

/// The one it reports the first delivery's instant in, as epoch milliseconds.
const ATTRIBUTE_FIRST_RECEIVE_TIMESTAMP: &str = "ApproximateFirstReceiveTimestamp";

/// The one it reports the sender in.
const ATTRIBUTE_SENDER_ID: &str = "SenderId";

/// How long the task between two passes hands the runtime back for.
///
/// An EMULATOR cadence, not a span the service documents: the daemon polls its
/// queue continuously, and this is how often this process looks. Short enough
/// that a task sent to the queue is handed to the application at once, and long
/// enough that an idle environment costs one queue read per interval.
const POLL_INTERVAL: Duration = Duration::from_millis(200);

/// How many environments ONE pass drains, and how many tasks it takes from each
/// of their queues: bounds on the work one pass does. The pass is the polling
/// TASK's own, so the environment bound is as wide as the environments one store
/// holds daemons for rather than as narrow as a request could afford.
const MAX_ENVIRONMENTS_PER_PASS: usize = 64;
/// See [`MAX_ENVIRONMENTS_PER_PASS`]. Ten is the most messages one Amazon SQS
/// read may ask for.
const MAX_TASKS_PER_PASS: i32 = 10;

/// What the daemon of ONE worker environment needs to make a pass, read off the
/// stored environment: the queue it reads, where and how it hands a task to the
/// application, and the spans its configuration states.
#[derive(Debug, Clone)]
pub struct WorkerDaemon {
    /// The environment whose instances run the daemon.
    pub environment_id: String,
    /// The Region its queue lives in, which is the environment's own.
    pub region: String,
    /// "The URL of the queue used to hold messages": the work queue, as the
    /// environment's own inventory reports it ([`QUEUE_ROLE_WORKER`]).
    pub queue_url: String,
    /// The NAME of that queue, which is what the daemon tells the application it
    /// took the task from.
    pub queue_name: String,
    /// `aws:elasticbeanstalk:sqsd` / `HttpPath`: the path each task is posted to.
    pub http_path: String,
    /// `aws:elasticbeanstalk:sqsd` / `MimeType`: the media type the posted body
    /// is declared with.
    pub mime_type: String,
    /// `aws:elasticbeanstalk:sqsd` / `VisibilityTimeout`: how long a task the
    /// daemon has taken stays invisible to every other reader while it is being
    /// handed to the application.
    pub visibility_timeout: i32,
    /// `aws:elasticbeanstalk:sqsd` / `ErrorVisibilityTimeout`: how long a task the
    /// application REFUSED waits before it is offered again.
    pub error_visibility_timeout: i32,
}

impl ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState {
    /// The daemons this store's environments run, at most `limit` of them.
    ///
    /// A worker environment runs one as soon as its LAUNCH has completed — the
    /// daemon runs on the instances that launch provisioned — and a terminated
    /// environment runs none, since it runs nothing at all. An environment whose
    /// inventory holds no work queue has nothing to read, and so is not one.
    ///
    /// The spans and the path come from the environment's RESOLVED configuration
    /// ([`Self::resolved_configuration_settings`]), so an option the caller left
    /// out is the value the published catalog states for it — the same value
    /// `DescribeConfigurationSettings` reads back.
    pub(super) fn worker_daemons(&self, limit: usize) -> Vec<WorkerDaemon> {
        self.environments
            .values()
            .filter(|environment| !environment.is_terminated())
            .filter(|environment| environment.initial_launch_phase().is_none())
            .filter_map(|environment| self.worker_daemon_of(environment))
            .take(limit)
            .collect()
    }

    /// The daemon `environment` runs, or `None` for an environment that runs
    /// none.
    fn worker_daemon_of(&self, environment: &Environment) -> Option<WorkerDaemon> {
        let queue = environment
            .resources
            .as_ref()?
            .queues
            .iter()
            .find(|queue| queue.role == QUEUE_ROLE_WORKER)?;
        let settings = self.resolved_configuration_settings(
            &environment.region,
            environment.solution_stack_name.as_deref(),
            environment.platform_arn.as_deref(),
            &environment.option_settings,
            ConfigurationSetStack::Environment,
        );
        Some(WorkerDaemon {
            environment_id: environment.environment_id.clone(),
            region: environment.region.clone(),
            queue_url: queue.url.clone(),
            queue_name: queue.queue_name.clone(),
            http_path: sqsd_text(&settings, OPTION_HTTP_PATH),
            mime_type: sqsd_text(&settings, OPTION_MIME_TYPE),
            visibility_timeout: sqsd_seconds(&settings, OPTION_VISIBILITY_TIMEOUT),
            error_visibility_timeout: sqsd_seconds(&settings, OPTION_ERROR_VISIBILITY_TIMEOUT),
        })
    }
}

/// The value the configuration `settings` puts in force for the sqsd option
/// `option_name`, as the text it is used as.
fn sqsd_text(settings: &[ConfigurationOptionSetting], option_name: &str) -> String {
    option_value(settings, NAMESPACE_SQSD, option_name)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| published_sqsd_default(option_name))
        .to_string()
}

/// The same value as a count of SECONDS, and the option's published default for
/// a value that is not a number at all — validating one option's syntax belongs
/// to the operations that TAKE option settings, not to the daemon that reads the
/// configuration they stored.
fn sqsd_seconds(settings: &[ConfigurationOptionSetting], option_name: &str) -> i32 {
    sqsd_text(settings, option_name)
        .parse::<i32>()
        .unwrap_or_else(|_| {
            published_sqsd_default(option_name)
                .parse::<i32>()
                .unwrap_or_default()
        })
}

/// Make ONE pass of this store's worker daemons: take what each environment's
/// work queue holds and hand it to that environment's application.
///
/// The CLOCK's own work comes first: a launch the clock has already completed is
/// what puts the daemon on the environment's instances, and it was due whether or
/// not anybody called — so a pass settles what the clock owes before it reads any
/// queue, rather than leaving an environment whose launch nothing has observed
/// with no daemon at all. That is the whole reason the pass is also made by a task
/// of its own: a client watching the queues calls Amazon SQS and nothing else.
///
/// The store's lock is taken in short critical sections and NEVER held across an
/// await: the queue reads are in-process calls into Amazon SQS and the application
/// is RUN, neither of which may happen under this service's lock. Call it with no
/// state guard held.
pub async fn deliver_worker_tasks<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
) {
    let Some(state) = service_state(engine) else {
        // No store: the handler that answered this request has already reported
        // the store's absence with its own modelled server fault.
        return;
    };
    // At most one pass of a store at a time: a pass READS a queue, and that read
    // asks this service for what it owes again ([the module docs](self)).
    let Some(_pass) = claim_pass(engine) else {
        return;
    };
    state.lock().materialize_due_transitions();
    let daemons = state.lock().worker_daemons(MAX_ENVIRONMENTS_PER_PASS);
    for daemon in daemons {
        let application = state.lock().deployed_application(&daemon.environment_id);
        let Some(application) = application else {
            // The environment runs no application this emulator can start, so
            // there is nothing to hand a task to: the tasks stay in the queue.
            continue;
        };
        // The application makes its own AWS calls as the role the environment's
        // instances run as, exactly as it does when its address is dialled
        // ([`super::application_identity`]).
        let application = application.running_as(application_aws_access(
            engine,
            callback,
            // The pass belongs to the environment rather than to a call, so it
            // holds no credential store of its own: the session last minted for
            // the environment is the one its application presents.
            None,
            &daemon.region,
            &daemon.environment_id,
        ));
        deliver_one_queue(callback, &daemon, &application).await;
    }
}

/// Take what one environment's work queue holds and hand each task to its
/// application.
async fn deliver_one_queue(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    daemon: &WorkerDaemon,
    application: &DeployedApplication,
) {
    let client = ::service_common::sqs_client::sqs_client_over_callback(callback, &daemon.region);
    let read = client
        .receive_message()
        .queue_url(&daemon.queue_url)
        .max_number_of_messages(MAX_TASKS_PER_PASS)
        .visibility_timeout(daemon.visibility_timeout)
        .message_system_attribute_names(::aws_sdk_sqs::types::MessageSystemAttributeName::All)
        .message_attribute_names("All")
        .send()
        .await;
    let answered = match read {
        Ok(answered) => answered,
        Err(failure) => {
            ::tracing::debug!(
                queue = %daemon.queue_url,
                detail = %::aws_smithy_types::error::display::DisplayErrorContext(&failure),
                "the work queue of this worker environment did not answer the daemon's read",
            );
            return;
        }
    };
    for message in answered.messages() {
        let Some(receipt) = message.receipt_handle() else {
            continue;
        };
        let request = posted_task(daemon, message);
        let served = application.serve(&request).await;
        let acknowledged = served
            .response
            .as_ref()
            .is_some_and(|response| (200..300).contains(&response.status));
        if acknowledged {
            // The application carried the task out, so the task is OFF the queue:
            // no consumer of it sees the message again.
            if let Err(failure) = client
                .delete_message()
                .queue_url(&daemon.queue_url)
                .receipt_handle(receipt)
                .send()
                .await
            {
                ::tracing::debug!(
                    queue = %daemon.queue_url,
                    detail = %::aws_smithy_types::error::display::DisplayErrorContext(&failure),
                    "the acknowledged task could not be taken off this environment's work queue",
                );
            }
            continue;
        }
        // The application REFUSED the task, so it goes back to the queue: it
        // becomes visible again after the daemon's own error visibility timeout
        // and is offered once more, each delivery counting against the queue's
        // redrive policy.
        if let Err(failure) = client
            .change_message_visibility()
            .queue_url(&daemon.queue_url)
            .receipt_handle(receipt)
            .visibility_timeout(daemon.error_visibility_timeout)
            .send()
            .await
        {
            ::tracing::debug!(
                queue = %daemon.queue_url,
                detail = %::aws_smithy_types::error::display::DisplayErrorContext(&failure),
                "the refused task could not be returned to this environment's work queue",
            );
        }
    }
}

/// The request the daemon POSTS one message to the application as: its body, at
/// the path the configuration names, with the media type that configuration
/// states and the headers that describe the message.
fn posted_task(daemon: &WorkerDaemon, message: &::aws_sdk_sqs::types::Message) -> GuestRequest {
    let attribute = |name: &str| {
        message
            .attributes()
            .and_then(|attributes| {
                attributes.get(&::aws_sdk_sqs::types::MessageSystemAttributeName::from(name))
            })
            .cloned()
    };
    let mut headers = vec![
        ("user-agent".to_string(), SQSD_USER_AGENT.to_string()),
        ("content-type".to_string(), daemon.mime_type.clone()),
        (
            HEADER_SQSD_QUEUE.to_string(),
            daemon.queue_name.clone(),
        ),
    ];
    if let Some(message_id) = message.message_id() {
        headers.push((HEADER_SQSD_MESSAGE_ID.to_string(), message_id.to_string()));
    }
    if let Some(count) = attribute(ATTRIBUTE_RECEIVE_COUNT) {
        headers.push((HEADER_SQSD_RECEIVE_COUNT.to_string(), count));
    }
    if let Some(sender) = attribute(ATTRIBUTE_SENDER_ID) {
        headers.push((HEADER_SQSD_SENDER_ID.to_string(), sender));
    }
    if let Some(first) = attribute(ATTRIBUTE_FIRST_RECEIVE_TIMESTAMP)
        .and_then(|millis| millis.parse::<i64>().ok())
        .map(received_at)
    {
        headers.push((HEADER_SQSD_FIRST_RECEIVED_AT.to_string(), first));
    }
    // "X-Aws-Sqsd-Attr-<name>": each of the message's OWN attributes, under the
    // name its sender gave it.
    for (name, value) in message.message_attributes().into_iter().flatten() {
        if let Some(value) = value.string_value() {
            headers.push((
                format!("{HEADER_SQSD_ATTRIBUTE_PREFIX}{name}"),
                value.to_string(),
            ));
        }
    }
    GuestRequest {
        method: "POST".to_string(),
        path: daemon.http_path.clone(),
        headers,
        body: message.body().unwrap_or_default().as_bytes().to_vec(),
    }
}

/// The instant `millis` epoch milliseconds names, as the daemon states it to the
/// application: the `date-time` rendering every instant this service reports
/// carries.
fn received_at(millis: i64) -> String {
    let at = ::aws_smithy_types::DateTime::from_millis(millis);
    at.fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default()
}

/// Whether a pass of this store's daemons is already running, and the claim on it
/// while it is not.
#[derive(Debug, Default)]
pub struct WorkerDaemonPasses {
    /// Whether a pass is in flight.
    running: bool,
    /// Whether the TASK that polls this store's queues has been claimed
    /// ([`drive_worker_daemons`]), so one store is polled by one task however
    /// many calls it serves.
    polled: bool,
}

/// The claim one pass holds, which is given up when that pass is over.
struct PassClaim(::engine::ServiceState<WorkerDaemonPasses>);

impl Drop for PassClaim {
    fn drop(&mut self) {
        self.0.lock().running = false;
    }
}

/// Claim the one pass of this store's daemons, or `None` when one is already
/// running.
fn claim_pass<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<PassClaim> {
    let held = passes(engine)?;
    {
        let mut passes = held.lock();
        if passes.running {
            return None;
        }
        passes.running = true;
    }
    Some(PassClaim(held))
}

/// This store's record of the passes its daemons are making, in the SAME shared
/// engine the store itself lives in.
fn passes<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<WorkerDaemonPasses>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<WorkerDaemonPasses>)
}

/// Start the TASK that polls this store's worker queues.
///
/// Called from the one place every answered call of this service passes through
/// (`crate::service::query_error_envelope`), so the daemon of an environment this
/// service has just launched is polling from that call onwards. The task is
/// claimed ONCE per store: a second call finds the claim taken and starts no
/// second poller. It returns at once — no call waits for a pass.
///
/// With no async runtime to spawn onto there is no task, and the same pass can be
/// awaited directly instead ([`deliver_worker_tasks`]).
pub fn drive_worker_daemons<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
) {
    let Some(held) = passes(&**engine) else {
        return;
    };
    {
        let mut passes = held.lock();
        if passes.polled {
            return;
        }
        passes.polled = true;
    }
    let engine = Arc::downgrade(engine);
    let callback = callback.clone();
    if ::tokio::runtime::Handle::try_current().is_err() {
        // Nothing to spawn onto: the passes are the calls' own.
        held.lock().polled = false;
        return;
    }
    ::tokio::spawn(async move {
        // The engine is held WEAKLY, so the task stands down with the store it
        // polls rather than keeping it alive for the life of the process: an
        // engine that is gone has no environment to serve a daemon for.
        while let Some(engine) = engine.upgrade() {
            deliver_worker_tasks(&*engine, &callback).await;
            drop(engine);
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One sqsd option setting.
    fn sqsd(option_name: &str, value: &str) -> ConfigurationOptionSetting {
        ConfigurationOptionSetting {
            resource_name: None,
            namespace: Some(NAMESPACE_SQSD.to_string()),
            option_name: Some(option_name.to_string()),
            value: Some(value.to_string()),
        }
    }

    /// One configuration the daemon reads, and what it then reads out of it: a
    /// row of [`the_daemon_reads_its_own_configuration`].
    struct ConfiguredRow {
        case: &'static str,
        /// The settings the environment's configuration carries.
        settings: Vec<ConfigurationOptionSetting>,
        /// The path each task is posted to, and the media type it is declared
        /// with.
        path: &'static str,
        mime_type: &'static str,
        /// The spans a taken task and a refused task are held for.
        visibility: i32,
        error_visibility: i32,
    }

    /// RULE: what the daemon posts a task to, and the spans it holds a task for,
    /// are the values the environment's configuration puts in force — the
    /// published default where it states none, and the published default again
    /// for a span that is not a number at all.
    #[test]
    fn the_daemon_reads_its_own_configuration() {
        let rows = [
            ConfiguredRow {
                case: "a configuration that states none of them",
                settings: Vec::new(),
                path: published_sqsd_default(OPTION_HTTP_PATH),
                mime_type: published_sqsd_default(OPTION_MIME_TYPE),
                visibility: 300,
                error_visibility: 2,
            },
            ConfiguredRow {
                case: "a configuration that states every one of them",
                settings: vec![
                    sqsd(OPTION_HTTP_PATH, "/work"),
                    sqsd(OPTION_MIME_TYPE, "text/plain"),
                    sqsd(OPTION_VISIBILITY_TIMEOUT, "43200"),
                    sqsd(OPTION_ERROR_VISIBILITY_TIMEOUT, "0"),
                ],
                path: "/work",
                mime_type: "text/plain",
                visibility: 43200,
                error_visibility: 0,
            },
            ConfiguredRow {
                case: "a span that is not a number",
                settings: vec![sqsd(OPTION_VISIBILITY_TIMEOUT, "soon")],
                path: published_sqsd_default(OPTION_HTTP_PATH),
                mime_type: published_sqsd_default(OPTION_MIME_TYPE),
                visibility: 300,
                error_visibility: 2,
            },
        ];
        for row in &rows {
            let ConfiguredRow {
                case,
                settings,
                path,
                mime_type,
                visibility,
                error_visibility,
            } = row;
            let actual_path = sqsd_text(settings, OPTION_HTTP_PATH);
            assert_eq!(
                actual_path, *path,
                "case {case:?}: expected the path {path:?}, got {actual_path:?}"
            );
            let actual_mime = sqsd_text(settings, OPTION_MIME_TYPE);
            assert_eq!(
                actual_mime, *mime_type,
                "case {case:?}: expected the media type {mime_type:?}, got {actual_mime:?}"
            );
            let actual_visibility = sqsd_seconds(settings, OPTION_VISIBILITY_TIMEOUT);
            assert_eq!(
                actual_visibility, *visibility,
                "case {case:?}: expected the visibility timeout {visibility}, got \
                 {actual_visibility}"
            );
            let actual_error = sqsd_seconds(settings, OPTION_ERROR_VISIBILITY_TIMEOUT);
            assert_eq!(
                actual_error, *error_visibility,
                "case {case:?}: expected the error visibility timeout {error_visibility}, got \
                 {actual_error}"
            );
        }
    }

    /// RULE: the request the daemon posts carries the message's body and the
    /// headers that describe it — the queue it came from, its id, how often it
    /// has been delivered, who sent it, when it was first received, and each of
    /// the message's own attributes.
    #[test]
    fn the_posted_task_carries_the_message_and_what_describes_it() {
        let daemon = WorkerDaemon {
            environment_id: "e-worker1234".to_string(),
            region: "us-west-2".to_string(),
            queue_url: "https://sqs.us-west-2.amazonaws.com/000000000000/work".to_string(),
            queue_name: "work".to_string(),
            http_path: "/work".to_string(),
            mime_type: "application/json".to_string(),
            visibility_timeout: 300,
            error_visibility_timeout: 2,
        };
        let message = ::aws_sdk_sqs::types::Message::builder()
            .message_id("11112222-3333-4444-5555-666677778888")
            .receipt_handle("receipt")
            .body("{\"task\":\"one\"}")
            .attributes(
                ::aws_sdk_sqs::types::MessageSystemAttributeName::ApproximateReceiveCount,
                "2",
            )
            .attributes(
                ::aws_sdk_sqs::types::MessageSystemAttributeName::SenderId,
                "AIDASENDER",
            )
            .attributes(
                ::aws_sdk_sqs::types::MessageSystemAttributeName::ApproximateFirstReceiveTimestamp,
                "1764000000000",
            )
            .message_attributes(
                "kind",
                ::aws_sdk_sqs::types::MessageAttributeValue::builder()
                    .data_type("String")
                    .string_value("report")
                    .build()
                    .expect("a well-formed attribute"),
            )
            .build();
        let posted = posted_task(&daemon, &message);
        assert_eq!(
            posted.method, "POST",
            "a task is POSTed to the application, got {:?}",
            posted.method
        );
        assert_eq!(
            posted.path, daemon.http_path,
            "expected the configured path, got {:?}",
            posted.path
        );
        assert_eq!(
            posted.body,
            b"{\"task\":\"one\"}".to_vec(),
            "expected the message's own body, got {:?}",
            String::from_utf8_lossy(&posted.body)
        );
        // (the header, the value the message describes)
        let expected: &[(&str, &str)] = &[
            ("content-type", "application/json"),
            ("user-agent", SQSD_USER_AGENT),
            (HEADER_SQSD_QUEUE, "work"),
            (
                HEADER_SQSD_MESSAGE_ID,
                "11112222-3333-4444-5555-666677778888",
            ),
            (HEADER_SQSD_RECEIVE_COUNT, "2"),
            (HEADER_SQSD_SENDER_ID, "AIDASENDER"),
            ("x-aws-sqsd-attr-kind", "report"),
        ];
        for (name, value) in expected {
            let actual = posted
                .headers
                .iter()
                .find(|(header, _)| header == name)
                .map(|(_, value)| value.as_str());
            assert_eq!(
                actual,
                Some(*value),
                "case {name:?}: expected {value:?}, got {actual:?} in {:?}",
                posted.headers
            );
        }
        let first_received = posted
            .headers
            .iter()
            .find(|(header, _)| header == HEADER_SQSD_FIRST_RECEIVED_AT)
            .map(|(_, value)| value.clone())
            .expect("the daemon states when it first received the message");
        assert_eq!(
            first_received, "2025-11-24T16:00:00Z",
            "expected the instant the queue reported, got {first_received:?}"
        );
    }
}
