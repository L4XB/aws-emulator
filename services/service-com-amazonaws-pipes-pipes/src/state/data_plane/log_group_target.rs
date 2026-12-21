// SPDX-License-Identifier: CC0-1.0

//! The CLOUDWATCH LOGS LOG GROUP target stage: what a pipe does with the events it is
//! delivering when its `Target` names a CloudWatch Logs log group.
//!
//! "The parameters for using an CloudWatch Logs log stream as a target" are two members
//! (`PipeTargetCloudWatchLogsParameters`, read with
//! `smithy_query(query="shape", shape="PipeTargetCloudWatchLogsParameters")`):
//! `LogStreamName`, "the name of the log stream", and `Timestamp`, "the time the event
//! occurred, expressed as the number of milliseconds after Jan 1, 1970 00:00:00 UTC". So a
//! log group target takes each event as ONE LOG EVENT whose `message` is the payload the
//! target stage was handed — the record envelope, or what the pipe's `InputTemplate`
//! rendered from it ([`super::input_template`]) — put into the stream `LogStreamName` names
//! at the instant `Timestamp` names. Each is used as configured unless it is a JSON path
//! into the event ([`super::resolved_parameter`]), which is resolved against the event being
//! delivered, so one pipe can put each record into the stream or at the instant the record
//! itself carries.
//!
//! An event carrying no `Timestamp` is stamped with the instant it is DELIVERED, which is
//! what every other log event this emulator delivers on an account's behalf carries
//! (`service_common::cloudwatch_logs`) and what keeps it inside CloudWatch Logs' own
//! ingestion window.
//!
//! How many CALLS a batch comes to is this target's own, as it is for every other kind
//! ([`super::deliver_batch`]): `PutLogEvents` bounds one request by the events it carries, by
//! what they weigh and by the span they cover, so the events of a batch are split into
//! requests by the ONE reading of those bounds in this tree
//! ([`::service_common::cloudwatch_logs::put_log_events_batches`]) rather than put in one call
//! of any size — and a batch whose events resolve to several streams is put stream by stream,
//! because one call names one stream.
//!
//! The GROUP and the STREAM are the ACCOUNT's, named by a pipe that was pointed at them, so
//! this stage creates neither: a destination nothing created takes no event, which is what
//! makes a misconfigured target observable. An event the group did not take is the target
//! stage FAILING, exactly as a refused `SendMessage` is — the records stay on their source
//! and the pipe hands them over again.
//!
//! The put is made over the in-process callback into THIS emulator ([`super::Clients`]), so
//! the only group a pipe can reach is one this emulator itself holds: no socket is opened
//! and no name is resolved for the ARN a pipe carries.

use ::aws_sdk_cloudwatchlogs::types::InputLogEvent;

use super::{resolved_parameter, CallFailure, Clients, Delivery};
use crate::ops::types::PipeTargetCloudWatchLogsParameters;

/// The IAM action the delivery into a log group is authorized under: the API call that PUTS
/// the events into it, in CloudWatch Logs' own namespace.
pub(super) const PUT_LOG_EVENTS_ACTION: &str = "logs:PutLogEvents";

/// The resource type a log group's ARN names:
/// `arn:…:logs:…:log-group:<name>`.
pub(super) const LOG_GROUP_RESOURCE: &str = "log-group";

/// The members of `PipeTargetCloudWatchLogsParameters` resolved per event, named as the model
/// names them — what a resolution failure of one of them is reported by, and the member a
/// write that configures a pipe refuses an unresolvable path at.
pub(crate) const LOG_STREAM_NAME: &str = "LogStreamName";
/// See [`LOG_STREAM_NAME`].
const TIMESTAMP: &str = "Timestamp";

/// The log group a pipe's events are put into: the group itself and the stream and instant
/// its `CloudWatchLogsParameters` configure.
///
/// Both members are held AS THE PIPE CONFIGURED THEM, because either may be a JSON path into
/// the event and is then resolved for every delivery rather than once for the pipe.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct LogGroup {
    /// The group's ARN as the pipe configured it: the resource the delivery is authorized on.
    arn: String,
    /// The group's NAME, which is what the puts address — read off the ARN, both published
    /// forms of which name the one group
    /// ([`::service_common::cloudwatch_logs::log_group_of_arn`]).
    group: String,
    /// The Region the ARN names — an event is put into the group in its own Region.
    region: String,
    /// `LogStreamName`: "the name of the log stream".
    log_stream_name: String,
    /// `Timestamp`: "the time the event occurred, expressed as the number of milliseconds
    /// after Jan 1, 1970 00:00:00 UTC". Absent for an event stamped as it is delivered.
    timestamp: Option<String>,
}

impl LogGroup {
    /// The ARN the pipe named this group by: the resource the delivery is authorized on.
    pub(super) fn arn(&self) -> &str {
        &self.arn
    }
}

/// Every member of `parameters` this stage RESOLVES per event, by the name the model gives
/// it: what [`super::resolved_parameters`] collects for a log group target, so the write that
/// configures a pipe judges exactly the values a delivery reads.
///
/// `Timestamp` is deliberately absent: the model types it as a `JsonPath`, whose own
/// `@pattern` the boundary already holds every value of that member to, so a write needs no
/// rule of this service's for it.
pub(super) fn resolved_parameters(
    parameters: &PipeTargetCloudWatchLogsParameters,
) -> Vec<(&'static str, &str)> {
    parameters
        .log_stream_name
        .as_deref()
        .map(|stream| (LOG_STREAM_NAME, stream))
        .into_iter()
        .collect()
}

/// The log group the `Target` ARN `arn` names, carrying the stream and instant `parameters`
/// configure, or why this data plane does not deliver to it.
///
/// A `logs` ARN naming anything else of that service's — a log anomaly detector, a delivery
/// destination — names no group for events to go into. A configuration carrying no
/// `LogStreamName` names no stream either, and `PutLogEvents` writes into one stream
/// (`PutLogEventsRequest$logStreamName`, `@required`), so such a pipe polls nothing rather
/// than putting its events into a stream the pipe never named.
pub(super) fn resolve(
    arn: &str,
    region: &str,
    parameters: Option<&PipeTargetCloudWatchLogsParameters>,
) -> Result<LogGroup, String> {
    let group = ::service_common::cloudwatch_logs::log_group_of_arn(arn)
        .ok_or_else(|| format!("its Target {arn} names no log group"))?;
    let log_stream_name = parameters
        .and_then(|parameters| parameters.log_stream_name.clone())
        .filter(|stream| !stream.is_empty())
        .ok_or_else(|| {
            "it carries no CloudWatchLogsParameters.LogStreamName, so there is no log stream \
             for its events to go into"
                .to_string()
        })?;
    Ok(LogGroup {
        arn: arn.to_string(),
        group: group.to_string(),
        region: region.to_string(),
        log_stream_name,
        timestamp: parameters
            .and_then(|parameters| parameters.timestamp.clone())
            .filter(|at| !at.is_empty()),
    })
}

/// Put every event of the batch into the group, or why the group did not take them.
///
/// Each log event carries ONE event's payload as its `message`, in the stream and at the
/// instant that event resolves to. A call the group refused is the whole attempt failing:
/// nothing of the batch is finished with its source, so the records are handed over again.
pub(super) async fn put(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    clients: &mut Clients,
    group: &LogGroup,
    payloads: &[Delivery<'_>],
) -> Result<(), CallFailure> {
    // The instant a delivery that resolves none of its own is stamped with: ONE instant for
    // the batch, read before any call is made, so the events of one batch are stamped as the
    // batch was delivered rather than drifting across the calls it comes to.
    let delivered_at =
        ::service_common::cloudwatch_logs::epoch_millis(::std::time::SystemTime::now());
    // The events by the STREAM each of them resolves to, in the order the batch holds them: a
    // `LogStreamName` that is a path into the event can name a stream per record, and one
    // call names one stream.
    let mut streams: Vec<(String, Vec<(i64, String)>)> = Vec::new();
    for delivery in payloads {
        let (stream, event) = delivered_event(group, delivery, delivered_at)?;
        match streams.iter_mut().find(|(held, _)| *held == stream) {
            Some((_, events)) => events.push(event),
            None => streams.push((stream, vec![event])),
        }
    }
    // Cloned once: the client is reached through the store of clients, and the events of a
    // call are held while the request that carries them is built.
    let client = clients.logs(callback, &group.region).clone();
    for (stream, mut events) in streams {
        // "The log events in the batch must be in chronological order by their timestamp"
        // (`PutLogEvents`), so the events are put oldest first — a pipe whose `Timestamp`
        // reads each record's own instant can be handed records in any other order. The sort
        // is stable, so events of one instant keep the order the batch held them in.
        events.sort_by_key(|(at, _)| *at);
        let ordered: Vec<(i64, &str)> = events
            .iter()
            .map(|(at, message)| (*at, message.as_str()))
            .collect();
        // Split into requests by the one reading of `PutLogEvents`' own batch bounds in this
        // tree, so a batch past any of them is DELIVERED over several calls rather than
        // refused whole and left on the source for ever.
        for batch in ::service_common::cloudwatch_logs::put_log_events_batches(&ordered) {
            let mut request = client
                .put_log_events()
                .log_group_name(&group.group)
                .log_stream_name(&stream);
            for (at, message) in batch {
                request = request.log_events(log_event(group, at, message)?);
            }
            request.send().await.map_err(|error| {
                super::called_service::call_failure(
                    format!(
                        "the target log group {} did not take the events ({})",
                        group.arn,
                        ::aws_smithy_types::error::display::DisplayErrorContext(&error)
                    ),
                    super::called_service::LOGS,
                    group.arn(),
                    &error,
                )
            })?;
        }
    }
    Ok(())
}

/// ONE event as the stream it goes into and what the log event putting it carries: the
/// payload the target stage was handed as the `message`, stamped with the instant THIS event
/// resolves to and `delivered_at` for an event that resolves none.
///
/// The `message` is the payload as the BODY it is — an event rendered through the target's
/// `InputTemplate` puts the bytes that render produced, so a reader of the stream reads the
/// payload the template's author spelled out.
fn delivered_event(
    group: &LogGroup,
    delivery: &Delivery<'_>,
    delivered_at: i64,
) -> Result<(String, (i64, String)), String> {
    let event = delivery.event();
    let stream = resolved_parameter(
        LOG_STREAM_NAME,
        Some(group.log_stream_name.as_str()),
        event,
    )?
    .ok_or_else(|| format!("the target parameter {LOG_STREAM_NAME} configures no value"))?;
    let at = match resolved_parameter(TIMESTAMP, group.timestamp.as_deref(), event)? {
        Some(at) => occurred_at(&at)?,
        None => delivered_at,
    };
    Ok((stream, (at, delivery.payload().body().into_owned())))
}

/// One event of a request: the stamp and the message [`delivered_event`] resolved, as the
/// shape `PutLogEvents` carries them in.
fn log_event(group: &LogGroup, at: i64, message: &str) -> Result<InputLogEvent, String> {
    InputLogEvent::builder()
        .timestamp(at)
        .message(message)
        .build()
        .map_err(|error| {
            format!(
                "the log event for the target log group {} could not be built ({error})",
                group.arn
            )
        })
}

/// The instant the text `at` spells, read as the time an event occurred: "the number of
/// milliseconds after Jan 1, 1970 00:00:00 UTC"
/// (`PipeTargetCloudWatchLogsParameters$Timestamp`).
///
/// Text spelling no such number is a FAILED delivery rather than an event stamped with
/// something else — the record stays on the source, exactly as for a target parameter whose
/// path named no value.
fn occurred_at(at: &str) -> Result<i64, String> {
    at.trim().parse::<i64>().map_err(|error| {
        format!(
            "the target parameter {TIMESTAMP} is no count of milliseconds after the epoch \
             ({error})"
        )
    })
}

#[cfg(test)]
mod tests {
    use ::serde_json::json;

    use super::super::{Delivery, Payload, Target};
    use super::{delivered_event, resolve};
    use crate::ops::types::PipeTargetCloudWatchLogsParameters;

    /// The group every row below puts into, and the Region it lives in.
    const GROUP: &str = "arn:aws:logs:us-east-1:000000000000:log-group:/aws/vendedlogs/orders";
    /// See [`GROUP`].
    const REGION: &str = "us-east-1";

    /// The instant a delivery that resolves none of its own is stamped with, for the rows
    /// below: a fixed value, so a row asserts the stamp the rule gives rather than the clock.
    const DELIVERED_AT: i64 = 1_700_000_000_000;

    /// The parameters a pipe configures, from the members the model carries.
    fn parameters(
        log_stream_name: Option<&str>,
        timestamp: Option<&str>,
    ) -> PipeTargetCloudWatchLogsParameters {
        PipeTargetCloudWatchLogsParameters {
            log_stream_name: log_stream_name.map(str::to_string),
            timestamp: timestamp.map(str::to_string),
        }
    }

    /// The event one record comes to, as the target stage reads it: a queue record whose body
    /// spells a JSON document.
    fn event() -> ::serde_json::Value {
        json!({
            "messageId": "a2f1c0e4-0000-4000-8000-000000000000",
            "body": { "tenant": "tenant-amber", "at": 1_600_000_000_000_i64 },
            "eventSource": "aws:sqs",
            "eventSourceARN": "arn:aws:sqs:us-east-1:000000000000:orders",
        })
    }

    /// RULE: a log group target puts each event the stage was handed as one log event whose
    /// `message` is that payload, into the stream `LogStreamName` configures and at the
    /// instant `Timestamp` configures — each used as configured unless it is a JSON path into
    /// the event, which is resolved against the event being put — and an event that configures
    /// no instant is stamped with the instant it is delivered.
    ///
    /// The rows differ along whether each member is a literal value, a path or absent, and
    /// along which member of the record a path names, which is what the rule generalises over.
    #[test]
    fn a_log_event_carries_the_payload_in_the_resolved_stream_at_the_resolved_instant() {
        // (case, the configured LogStreamName, the configured Timestamp, the stream the event
        // goes into, the instant it is stamped with)
        let rows: [(&str, &str, Option<&str>, &str, i64); 5] = [
            ("a literal stream and no timestamp", "orders", None, "orders", DELIVERED_AT),
            (
                "the instant the record carries",
                "orders",
                Some("$.body.at"),
                "orders",
                1_600_000_000_000,
            ),
            (
                "the stream the record names",
                "$.body.tenant",
                None,
                "tenant-amber",
                DELIVERED_AT,
            ),
            (
                "a stream named by the envelope",
                "$.messageId",
                None,
                "a2f1c0e4-0000-4000-8000-000000000000",
                DELIVERED_AT,
            ),
            (
                "a literal count of milliseconds",
                "orders",
                Some("1234567890123"),
                "orders",
                1_234_567_890_123,
            ),
        ];
        for (case, stream_name, timestamp, expected_stream, expected_at) in rows {
            let group = resolve(
                GROUP,
                REGION,
                Some(&parameters(Some(stream_name), timestamp)),
            )
            .unwrap_or_else(|reason| panic!("case {case:?}: no log group was resolved ({reason})"));
            let event = event();
            // A target the pipe configures no template for is handed the event itself, which
            // is what this table is about: the STREAM and the INSTANT the event goes in at.
            let delivery = Delivery::of(
                Payload::Event(&event),
                ::std::borrow::Cow::Borrowed(&event),
            );
            let (stream, (at, message)) = delivered_event(&group, &delivery, DELIVERED_AT)
                .unwrap_or_else(|reason| panic!("case {case:?}: no log event was built ({reason})"));
            assert_eq!(
                stream, expected_stream,
                "case {case:?}: expected the stream {expected_stream:?}, got {stream:?}"
            );
            assert_eq!(
                at, expected_at,
                "case {case:?}: expected the instant {expected_at}, got {at}"
            );
            assert_eq!(
                message,
                event.to_string(),
                "case {case:?}: expected the event as the log event's message, got {message:?}"
            );
        }
    }

    /// RULE: a member whose value is a path naming no one value of the event is a FAILED
    /// delivery, not a log event put under the path itself — and so is a `Timestamp` that
    /// spells no count of milliseconds.
    #[test]
    fn a_member_that_cannot_be_resolved_fails_the_delivery() {
        // (case, the configured LogStreamName, the configured Timestamp)
        let rows: [(&str, &str, Option<&str>); 4] = [
            ("a stream path naming nothing of the event", "$.body.missing", None),
            ("a stream path naming an object", "$.body", None),
            ("a timestamp path naming nothing", "orders", Some("$.body.when")),
            ("a timestamp that is no number", "orders", Some("$.body.tenant")),
        ];
        for (case, stream_name, timestamp) in rows {
            let group = resolve(
                GROUP,
                REGION,
                Some(&parameters(Some(stream_name), timestamp)),
            )
            .unwrap_or_else(|reason| panic!("case {case:?}: no log group was resolved ({reason})"));
            let event = event();
            let delivery = Delivery::of(
                Payload::Event(&event),
                ::std::borrow::Cow::Borrowed(&event),
            );
            let built = delivered_event(&group, &delivery, DELIVERED_AT);
            assert!(
                built.is_err(),
                "case {case:?}: expected the delivery to fail, got {built:?}"
            );
        }
    }

    /// RULE: a log group target is the group an ARN of the CloudWatch Logs namespace NAMES —
    /// in either published form of that ARN — carrying the stream its parameters configure;
    /// an ARN naming anything else of that service's, and a configuration naming no stream,
    /// are no destination this stage puts into.
    ///
    /// The rows differ along the form of the ARN and along what its resource field names,
    /// which is what the rule generalises over.
    #[test]
    fn only_a_log_group_with_a_configured_stream_is_put_into() {
        // (case, the configured Target, whether a stream is configured, whether this stage
        // puts into it)
        let rows: [(&str, &str, bool, bool); 6] = [
            ("the group on its own", GROUP, true, true),
            (
                "the group with everything under it",
                "arn:aws:logs:us-east-1:000000000000:log-group:/aws/vendedlogs/orders:*",
                true,
                true,
            ),
            (
                "a group in another partition and account",
                "arn:aws-us-gov:logs:us-gov-west-1:111111111111:log-group:orders",
                true,
                true,
            ),
            ("the group with no stream configured", GROUP, false, false),
            (
                "an anomaly detector rather than a group",
                "arn:aws:logs:us-east-1:000000000000:anomaly-detector:orders",
                true,
                false,
            ),
            (
                "a delivery destination rather than a group",
                "arn:aws:logs:us-east-1:000000000000:delivery-destination:orders",
                true,
                false,
            ),
        ];
        for (case, arn, stream_configured, served) in rows {
            let parsed = ::service_common::arn::parse(arn)
                .unwrap_or_else(|| panic!("case {case:?}: the row's Target is an ARN"));
            let configured = parameters(stream_configured.then_some("orders"), None);
            let resolved = resolve(arn, parsed.region, Some(&configured));
            assert_eq!(
                resolved.is_ok(),
                served,
                "case {case:?}: expected served={served}, got {resolved:?}"
            );
            if let Ok(group) = resolved {
                assert_eq!(
                    group.arn(),
                    arn,
                    "case {case:?}: a group is named by the ARN the pipe configured"
                );
            }
        }
    }

    /// RULE: the call a pipe's role is asked about for a delivery is the one the TARGET's own
    /// API takes its events by, so a log group target is authorized under the CloudWatch Logs
    /// API call that puts them, in that service's own namespace.
    ///
    /// Asserted through the target the pipe resolved, which is what the target stage asks
    /// ([`super::super::Target::delivery_action`]).
    #[test]
    fn a_log_group_target_delivery_is_authorized_under_put_log_events() {
        let group = resolve(GROUP, REGION, Some(&parameters(Some("orders"), None)))
            .unwrap_or_else(|reason| panic!("no log group was resolved ({reason})"));
        let action = Target::LogGroup(group).delivery_action();
        assert_eq!(
            action, "logs:PutLogEvents",
            "expected the action of the call that puts the events, got {action:?}"
        );
    }
}
