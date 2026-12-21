// SPDX-License-Identifier: CC0-1.0

//! The call a subscriber whose target is an AWS Step Functions STATE MACHINE
//! delivers with: one EXECUTION of that machine per BATCH of accepted events.
//!
//! "Values are forwarded to the Step Functions StartExecution or
//! StartSyncExecution API" (`StepFunctionsParameters`), and
//! `StepFunctionsParameters$InvocationType` "Selects StartExecution (EVENT) or
//! StartSyncExecution (REQUEST_RESPONSE) at delivery", so those are the two
//! calls made here and that member chooses between them — `EVENT` "invokes
//! asynchronously and returns once the target has accepted the request",
//! `REQUEST_RESPONSE` "waits for the target to finish" (`InvocationType`). What
//! the machine then DOES with the input is that service's own: the execution it
//! starts is interpreted by its own handlers, so what a client reads off
//! `DescribeExecution` is what Step Functions wrote.
//!
//! A state machine is handed a BATCH per call rather than one event per entry,
//! because one execution takes one `input`: the events of a batch travel as the
//! JSON ARRAY of what the subscriber's `Transformer` produced for each of them,
//! in publication order, and `BatchConfiguration$MaxBatchSize` — "the maximum
//! number of events to include in a single batch delivered to the target" — is
//! how many one batch holds. So a subscriber batching at one starts one
//! execution per published event, each over the one-element array holding that
//! event.
//!
//! The members one execution carries are the subscriber's configured values
//! resolved ONCE PER BATCH, against the first event of that batch: `Name`
//! ("name for the execution. Must be unique per account/region/state machine.
//! Accepts JSONata expression") and `TraceHeader` ("X-Ray trace header for
//! distributed tracing"), each "a literal or a JSONata expression" read over the
//! EVENT as it was published rather than over the text the transformer produced
//! ([`super::configured`]), which is what makes an expression naming the
//! execution read the event's own values.
//!
//! The sibling of the queue, topic and bus calls in [`super`], and held to the
//! same two rules: the role decides the call before it is made
//! ([`super::delivery_authorization`]) and a batch the machine did not take is
//! recorded as a failed delivery of every event in it ([`super::dead_letter`]).
//!
//! The call is made over the IN-PROCESS callback into this same emulator
//! ([`sfn_client`]): no socket is opened and nothing leaves the host. The
//! endpoint it is addressed to is built from the Region alone, so the target ARN
//! a subscriber carries selects a state machine OF THIS EMULATOR and can never
//! be an address.

use super::dead_letter::Failure;
use super::{Delivery, Subscriber};

/// The `InvocationType` that selects the asynchronous start, as
/// [`crate::ops::types::INVOCATION_TYPE_VALUES`] spells it.
const INVOCATION_TYPE_EVENT: &str = "EVENT";

/// The `InvocationType` that selects the synchronous one.
const INVOCATION_TYPE_REQUEST_RESPONSE: &str = "REQUEST_RESPONSE";

/// The IAM action the asynchronous start performs, as AWS Step Functions
/// publishes its actions.
pub(super) const START_EXECUTION_ACTION: &str = "states:StartExecution";

/// The IAM action the synchronous one performs.
pub(super) const START_SYNC_EXECUTION_ACTION: &str = "states:StartSyncExecution";

/// The IAM action the call this subscriber's deliveries make performs: each of
/// the two APIs `InvocationType` selects between is its own action, so the role
/// is asked about the call the subscriber actually configured.
pub(super) fn invoked_action(subscriber: &Subscriber) -> &'static str {
    if starts_synchronously(subscriber) {
        START_SYNC_EXECUTION_ACTION
    } else {
        START_EXECUTION_ACTION
    }
}

/// Whether this subscriber's deliveries WAIT for the machine to finish:
/// `REQUEST_RESPONSE` selects `StartSyncExecution`, and every other value —
/// `EVENT`, and a subscriber naming no invocation type at all — starts the
/// execution asynchronously, which is how an event-driven target is invoked.
fn starts_synchronously(subscriber: &Subscriber) -> bool {
    let named = subscriber
        .invoke_configuration
        .step_functions_parameters
        .as_ref()
        .and_then(|parameters| parameters.invocation_type.as_deref())
        .unwrap_or(INVOCATION_TYPE_EVENT);
    named == INVOCATION_TYPE_REQUEST_RESPONSE
}

/// One batch of a window: the deliveries one execution carries, beside the
/// values that execution is started with.
///
/// The two are held TOGETHER for the reason [`super::Prepared`] holds a call
/// beside its delivery: what the machine is handed and what a record of a batch
/// that did not start names cannot come apart.
#[derive(Debug)]
pub(super) struct Batch {
    /// The deliveries this batch carries, in publication order.
    deliveries: Vec<Delivery>,
    /// The `Name` the execution is started under, resolved from the
    /// subscriber's `StepFunctionsParameters$Name`; `None` leaves the name to
    /// Step Functions, which mints one for a start that names none.
    name: Option<String>,
    /// The `TraceHeader` the execution is started with, resolved from
    /// `StepFunctionsParameters$TraceHeader`.
    trace_header: Option<String>,
}

impl Batch {
    /// The deliveries this batch carries, in publication order.
    pub(super) fn deliveries(&self) -> impl Iterator<Item = &Delivery> {
        self.deliveries.iter()
    }
}

/// Place `delivery` in the batch of this window it belongs to: the batch still
/// filling, or a new one where that one is full.
///
/// A batch holds up to the subscriber's `MaxBatchSize` events
/// ([`max_batch_size`]), so the events of one window are divided into as many
/// batches as that size needs — and each batch is one execution. Opening a batch
/// is what resolves the values its execution carries, which is why they are
/// resolved once per batch and against its FIRST event.
pub(super) fn batch(
    subscriber: &Subscriber,
    delivery: Delivery,
    batches: &mut Vec<Batch>,
    budget: &mut crate::state::EvaluationBudget,
) {
    let size = max_batch_size(subscriber);
    if let Some(filling) = batches
        .last_mut()
        .filter(|batch| batch.deliveries.len() < size)
    {
        filling.deliveries.push(delivery);
        return;
    }
    let parameters = subscriber
        .invoke_configuration
        .step_functions_parameters
        .as_ref();
    let name = super::configured(
        subscriber,
        &delivery,
        parameters.and_then(|parameters| parameters.name.as_deref()),
        budget,
    );
    let trace_header = super::configured(
        subscriber,
        &delivery,
        parameters.and_then(|parameters| parameters.trace_header.as_deref()),
        budget,
    );
    batches.push(Batch {
        deliveries: vec![delivery],
        name,
        trace_header,
    });
}

/// How many events one batch delivered to this subscriber's target carries at
/// most: the `MaxBatchSize` the subscriber delivers under, which the service
/// settles onto every stored subscriber
/// ([`crate::state::effective_batch_configuration`]), so a subscriber whose
/// record is missing it is batched at the same default a read reports.
fn max_batch_size(subscriber: &Subscriber) -> usize {
    subscriber
        .batch_configuration
        .as_ref()
        .and_then(|batching| batching.max_batch_size)
        .and_then(|size| usize::try_from(size).ok())
        .filter(|size| *size > 0)
        .unwrap_or_else(|| {
            usize::try_from(crate::state::DEFAULT_MAX_BATCH_SIZE)
                .unwrap_or(1)
                .max(1)
        })
}

/// Start one execution of `state_machine_arn` per prepared batch, and report the
/// deliveries of the batches it did not take.
pub(super) async fn start<'a>(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    subscriber: &Subscriber,
    region: &str,
    state_machine_arn: &str,
    prepared: &'a [Batch],
) -> Vec<(&'a Delivery, Failure)> {
    let client = sfn_client(callback, region);
    let synchronous = starts_synchronously(subscriber);
    let mut undelivered = Vec::new();
    for batch in prepared {
        let input = execution_input(&batch.deliveries);
        // The two calls differ in what they ANSWER — the synchronous one waits
        // for the machine's own result — and in nothing this delivery carries,
        // so each is built from the same resolved values.
        let refused = if synchronous {
            let mut call = client
                .start_sync_execution()
                .state_machine_arn(state_machine_arn)
                .input(input);
            if let Some(name) = batch.name.as_deref() {
                call = call.name(name);
            }
            if let Some(trace_header) = batch.trace_header.as_deref() {
                call = call.trace_header(trace_header);
            }
            match call.send().await {
                Ok(_) => None,
                Err(error) => refusal(subscriber, state_machine_arn, &error),
            }
        } else {
            let mut call = client
                .start_execution()
                .state_machine_arn(state_machine_arn)
                .input(input);
            if let Some(name) = batch.name.as_deref() {
                call = call.name(name);
            }
            if let Some(trace_header) = batch.trace_header.as_deref() {
                call = call.trace_header(trace_header);
            }
            match call.send().await {
                Ok(_) => None,
                Err(error) => refusal(subscriber, state_machine_arn, &error),
            }
        };
        if let Some(failure) = refused {
            // One call carries the whole batch, so a batch the machine did not
            // take is every one of its events undelivered.
            undelivered.extend(
                batch
                    .deliveries
                    .iter()
                    .map(|delivery| (delivery, failure.clone())),
            );
        }
    }
    undelivered
}

/// The failure a start the machine did not take is recorded as, reported to the
/// log as well — or `None` for an answer that is no refusal of the events at all
/// ([`Failure::answered`]).
fn refusal<E>(subscriber: &Subscriber, state_machine_arn: &str, error: &E) -> Option<Failure>
where
    E: ::aws_smithy_types::error::metadata::ProvideErrorMetadata + ::std::error::Error,
{
    ::tracing::warn!(
        subscriber = %subscriber.arn,
        state_machine = %state_machine_arn,
        error = ?error,
        "an EventBridge subscriber's delivery did not start an execution of its state-machine \
         target"
    );
    Failure::answered(error, state_machine_arn)
}

/// The `input` one execution is started with: the JSON ARRAY of what the
/// subscriber's `Transformer` produced for each event of the batch, in
/// publication order.
///
/// A batch is one call, and an execution takes one input, so the events of a
/// batch are the ELEMENTS of that input — which is what makes a subscriber
/// batching at one start an execution over the one-element array holding its
/// event.
fn execution_input(deliveries: &[Delivery]) -> String {
    ::serde_json::Value::Array(deliveries.iter().map(element).collect()).to_string()
}

/// One element of that array: the text the delivery carries read AS the document
/// it is, and as a JSON string for a delivery whose text is no document — a raw
/// event's payload is the publisher's own bytes, and an execution's input is one
/// JSON value, so such a payload travels as the text it is rather than costing
/// the batch its execution.
fn element(delivery: &Delivery) -> ::serde_json::Value {
    ::serde_json::from_str(&delivery.body)
        .unwrap_or_else(|_| ::serde_json::Value::String(delivery.body.clone()))
}

/// Build the AWS Step Functions client over the IN-PROCESS callback into this
/// same emulator, against that service's endpoint in `region`.
///
/// Configured exactly as this crate's other delivery clients are
/// ([`super::sqs_client`]), and for the same reason: the transport is
/// in-process, so retries, timeouts, stalled-stream protection and identity
/// caching — each of which needs a sleep implementation the callback transport
/// is not given — are disabled, and there is nothing to retry behind it anyway.
fn sfn_client(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_sfn::Client {
    let config = ::aws_sdk_sfn::Config::builder()
        .behavior_version(::aws_sdk_sfn::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_sfn::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://states.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_sfn::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_sfn::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_sfn::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_sfn::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_sfn::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::{
        execution_input, invoked_action, max_batch_size, START_EXECUTION_ACTION,
        START_SYNC_EXECUTION_ACTION,
    };
    use crate::ops::types::{BatchConfiguration, StepFunctionsParameters};
    use crate::state::{test_subscriber, Subscriber};

    /// A subscriber on a state machine, batching at `size` where a row states
    /// one and invoking it as `invocation_type` names.
    fn subscriber(size: Option<i32>, invocation_type: Option<&str>) -> Subscriber {
        let mut subscriber = test_subscriber();
        subscriber.invoke_configuration.target_arn =
            "arn:aws:states:us-east-1:000000000000:stateMachine:orders".to_string();
        subscriber.invoke_configuration.step_functions_parameters =
            Some(StepFunctionsParameters {
                invocation_type: invocation_type.map(str::to_string),
                ..StepFunctionsParameters::default()
            });
        subscriber.batch_configuration = size.map(|size| BatchConfiguration {
            max_batch_size: Some(size),
            max_batch_window_in_seconds: Some(0),
        });
        subscriber
    }

    /// RULE: the API a state-machine delivery is made through is the one the
    /// subscriber's `InvocationType` selects, and each of the two is its own IAM
    /// action.
    ///
    /// The rows differ along the value the member carries, including the ones a
    /// subscriber may leave it at.
    #[test]
    fn the_action_is_the_call_the_invocation_type_selects() {
        // (case, the InvocationType the subscriber names, the action its call
        // performs)
        let rows: [(&str, Option<&str>, &str); 4] = [
            ("the asynchronous start", Some("EVENT"), START_EXECUTION_ACTION),
            (
                "the synchronous start",
                Some("REQUEST_RESPONSE"),
                START_SYNC_EXECUTION_ACTION,
            ),
            ("no invocation type at all", None, START_EXECUTION_ACTION),
            (
                "a value the enum does not declare",
                Some("SOMETHING_ELSE"),
                START_EXECUTION_ACTION,
            ),
        ];
        for (case, invocation_type, expected) in rows {
            let acted = invoked_action(&subscriber(Some(1), invocation_type));
            assert_eq!(
                acted, expected,
                "case {case:?}: expected {expected:?}, got {acted:?}"
            );
        }
    }

    /// RULE: how many events one batch carries is the subscriber's own
    /// `MaxBatchSize`, and a subscriber whose record states none is batched at
    /// the default the service settles.
    #[test]
    fn a_batch_holds_the_subscribers_own_max_batch_size() {
        // (case, the MaxBatchSize the subscriber holds, the size one batch is)
        let rows: [(&str, Option<i32>, usize); 5] = [
            ("one event per batch", Some(1), 1),
            ("the modelled floor's neighbour", Some(2), 2),
            ("a hundred, the state-machine maximum", Some(100), 100),
            ("no batching stored at all", None, 10),
            ("a size no range admits", Some(0), 10),
        ];
        for (case, size, expected) in rows {
            let read = max_batch_size(&subscriber(size, Some("EVENT")));
            assert_eq!(
                read, expected,
                "case {case:?}: expected a batch of {expected}, got {read}"
            );
        }
    }

    /// RULE: the execution's input is the JSON array of what the transformer
    /// produced for each event of the batch, in publication order — a document
    /// as the document it is, and text that is no document as a JSON string.
    #[test]
    fn an_executions_input_is_the_array_of_its_batch() {
        let mut subscriber = subscriber(Some(2), Some("EVENT"));
        subscriber.name = "orders".to_string();
        // (case, the bodies the batch's deliveries carry, the input it starts)
        let rows: [(&str, &[&str], &str); 4] = [
            (
                "one structured event",
                &[r#"{"source":"orders","detail":{"id":1}}"#],
                r#"[{"source":"orders","detail":{"id":1}}]"#,
            ),
            (
                "two events, in publication order",
                &[r#"{"id":1}"#, r#"{"id":2}"#],
                r#"[{"id":1},{"id":2}]"#,
            ),
            (
                "a payload that is no document",
                &["plain text"],
                r#"["plain text"]"#,
            ),
            ("an empty batch", &[], "[]"),
        ];
        for (case, bodies, expected) in rows {
            let deliveries: Vec<super::Delivery> = bodies
                .iter()
                .map(|body| delivery(&subscriber, body))
                .collect();
            let input = execution_input(&deliveries);
            assert_eq!(
                input, expected,
                "case {case:?}: expected {expected:?}, got {input:?}"
            );
        }
    }

    /// One delivery of `subscriber` carrying `body` as the text its target is
    /// handed.
    fn delivery(subscriber: &Subscriber, body: &str) -> super::Delivery {
        let stored = crate::state::StoredEvent {
            event_id: "e-1".to_string(),
            sequence_number: 0,
            payload: crate::state::EventPayload::Structured(crate::state::StructuredPayload {
                source: "orders.service".to_string(),
                detail_type: "order.created".to_string(),
                detail: Some(r#"{"orderId":"A-1"}"#.to_string()),
                resources: Vec::new(),
            }),
            time: ::std::time::SystemTime::UNIX_EPOCH,
            received_at: ::std::time::SystemTime::UNIX_EPOCH,
            deduplication_id: None,
            deduplication_key: None,
            event_group_id: None,
        };
        super::Delivery {
            event: crate::state::delivered_event(subscriber, &stored),
            body: body.to_string(),
        }
    }
}
