// SPDX-License-Identifier: CC0-1.0

//! The lifecycle events a transformer job PUBLISHES onto the account's default event bus.
//!
//! A job is not only a record `GetTransformerJob` reports: each document it transforms, each
//! transformation it could not perform and each acknowledgment it generated is announced on
//! the account's default event bus, with no opt-in and no subscription, under the `source`
//! this service owns ([`EVENT_SOURCE`]) and the `detail-type` of what happened — so a rule
//! whose pattern pins that pair is delivered the job's outcome and a workflow reacting to
//! EDI processing (picking the transformed output up, routing a failure, collecting the
//! acknowledgments) fires without polling the control plane.
//!
//! One envelope per OUTCOME, not per call: a transformer that splits its input by
//! transaction set writes one output document per transaction set, so it announces one
//! completion per transaction set, each naming the file it wrote; a job that could not
//! transform its input announces the FAILURE and no completion at all; and a job that
//! generated an acknowledgment announces that file too. Every value an envelope carries is
//! read off the job record this service persisted and the files it really wrote, so an
//! announcement cannot describe work that did not happen.
//!
//! The publication is made by the call that ran the job, with NO store guard held: it
//! reaches EventBridge's own handler, which matches the event against the account's rules
//! and delivers it to each of their targets, and a target may call back into this service.
//! EventBridge is reached the way every emulated service reaches another — the AWS SDK over
//! the framework's in-process callback, through the ONE client construction
//! [`service_common::eventbridge_client`] — so nothing here opens a socket, and the only
//! thing the address is built from is the Region the job ran in, so no part of a caller's
//! request is a destination.
//!
//! Publication is BEST EFFORT: an emulator with no EventBridge mounted has nowhere to
//! publish, so a failure is traced and the job's own answer stands.

use crate::ops::types::S3Location;

/// The `source` of every event Amazon Web Services B2B Data Interchange publishes.
///
/// EventBridge names the publishing service in an event's `source` as `aws.<service>`, and
/// this service's namespace is the one its ARNs carry (`smithy_query(query="service_info")`:
/// `arnNamespace` `b2bi`).
pub(crate) const EVENT_SOURCE: &str = "aws.b2bi";

/// The event bus this service publishes onto: the events an AWS service generates go to the
/// account's default event bus, which is the bus a rule carrying no `EventBusName` is
/// created on.
pub(crate) const DEFAULT_EVENT_BUS: &str = "default";

/// The `detail-type` of one document a job TRANSFORMED, and of a transformation it could not
/// perform.
///
/// The family this service publishes under is `<Noun> <PastParticiple>`, which is how AWS's
/// own schema registry carries this service's acknowledgment event
/// ([`ACKNOWLEDGEMENT_COMPLETED`]); these two name the other outcome a run reaches, the
/// transformation itself, and are the pair a rule written for this service's completions and
/// failures matches.
pub(crate) const TRANSFORMATION_COMPLETED: &str = "Transformation Completed";
pub(crate) const TRANSFORMATION_FAILED: &str = "Transformation Failed";

/// The `detail-type` of one acknowledgment a job GENERATED.
///
/// The one spelling with a source: AWS's schema registry publishes this service's
/// acknowledgment event as `aws.b2bi@AcknowledgementCompleted`, and a registry schema is named
/// after the `detail-type` with its spaces taken out — note that the event spells
/// "Acknowledgement" where the API model spells the member "acknowledgment".
pub(crate) const ACKNOWLEDGEMENT_COMPLETED: &str = "Acknowledgement Completed";

/// The `detail.validationStatus` of a document that was transformed with no validation
/// finding against it, and of one the configured validation rules reported a finding for.
pub(crate) const VALIDATION_SUCCEEDED: &str = "SUCCEEDED";
pub(crate) const VALIDATION_FAILED: &str = "FAILED";

/// How many entries one `PutEvents` request carries.
///
/// The bound the service this publishes to declares: its `PutEventsRequestEntryList` is
/// `@length(min: 1, max: 10)`, so a job owing more envelopes than that — a split file
/// announcing one completion per transaction set — is published in several requests rather
/// than in one the bus would refuse whole.
const MAX_PUT_EVENTS_ENTRIES: usize = 10;

/// One announcement a job owes: what happened, and the `detail` describing it.
#[derive(Debug, Clone)]
#[must_use = "an outcome a job reached is published onto the default event bus"]
pub(crate) struct JobEvent {
    detail_type: &'static str,
    detail: ::serde_json::Value,
}

impl JobEvent {
    /// One document the job TRANSFORMED: the file it read, the file it wrote, and what the
    /// configured validation rules reported about the input.
    pub(crate) fn completed(
        job_id: &str,
        transformer_id: &str,
        input_file: &S3Location,
        output_file: &S3Location,
        validation_messages: &[String],
    ) -> Self {
        let mut detail = identity(job_id, transformer_id, input_file);
        detail["outputFile"] = located(output_file);
        detail["validationStatus"] = ::serde_json::json!(if validation_messages.is_empty() {
            VALIDATION_SUCCEEDED
        } else {
            VALIDATION_FAILED
        });
        if !validation_messages.is_empty() {
            detail["validationMessages"] = ::serde_json::json!(validation_messages);
        }
        Self {
            detail_type: TRANSFORMATION_COMPLETED,
            detail,
        }
    }

    /// A transformation the job could not perform, carrying the reason the job record itself
    /// reports (`GetTransformerJob$message`).
    pub(crate) fn failed(
        job_id: &str,
        transformer_id: &str,
        input_file: &S3Location,
        message: &str,
    ) -> Self {
        let mut detail = identity(job_id, transformer_id, input_file);
        detail["errorMessage"] = ::serde_json::json!(message);
        Self {
            detail_type: TRANSFORMATION_FAILED,
            detail,
        }
    }

    /// One acknowledgment the job GENERATED for the file it read: `acknowledgment_type` is
    /// the document it is (`997`, `TA1`) and `output_file` the file it was written to.
    pub(crate) fn acknowledged(
        job_id: &str,
        transformer_id: &str,
        input_file: &S3Location,
        acknowledgment_type: &str,
        output_file: &S3Location,
    ) -> Self {
        let mut detail = identity(job_id, transformer_id, input_file);
        detail["acknowledgmentType"] = ::serde_json::json!(acknowledgment_type);
        detail["outputFile"] = located(output_file);
        Self {
            detail_type: ACKNOWLEDGEMENT_COMPLETED,
            detail,
        }
    }

    /// The `detail-type` this event is published under.
    pub(crate) fn detail_type(&self) -> &'static str {
        self.detail_type
    }

    /// The rendered `detail` a rule's pattern matches on and its targets receive.
    pub(crate) fn detail(&self) -> &::serde_json::Value {
        &self.detail
    }
}

/// The members every one of this service's job events carries: the job the announcement is
/// about, the transformer that ran it and the file it read.
fn identity(job_id: &str, transformer_id: &str, input_file: &S3Location) -> ::serde_json::Value {
    ::serde_json::json!({
        "jobId": job_id,
        "transformerId": transformer_id,
        "inputFile": located(input_file),
    })
}

/// One Amazon S3 location, as an event names a file: the members
/// `smithy_query(query="shape",shape="S3Location")` declares.
fn located(location: &S3Location) -> ::serde_json::Value {
    ::serde_json::json!({
        "bucketName": location.bucket_name.clone().unwrap_or_default(),
        "key": location.key.clone().unwrap_or_default(),
    })
}

/// Publish `events` onto the account's default event bus in `region`, naming
/// `transformer_arn` as the resource each of them is about.
///
/// Call it with NO store guard held, for the reason the module docs give. Nothing about the
/// outcome changes what the caller of the job that reached these outcomes is told.
pub(crate) async fn publish(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    transformer_arn: &str,
    events: &[JobEvent],
) {
    if events.is_empty() {
        return;
    }
    let client = ::service_common::eventbridge_client::eventbridge_client(ctx.callback(), region);
    // The instant the job reached these outcomes, which is this call:
    // `PutEventsRequestEntry$Time` is "the time stamp of the event, per RFC3339. If no time
    // stamp is provided, the time stamp of the PutEvents call is used."
    for batch in events.chunks(MAX_PUT_EVENTS_ENTRIES) {
        let mut request = client.put_events();
        for event in batch {
            request = request.entries(
                ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
                    .event_bus_name(DEFAULT_EVENT_BUS)
                    .source(EVENT_SOURCE)
                    .detail_type(event.detail_type())
                    // The one resource the event is about, which is what a rule filtering on
                    // `resources` reads.
                    .resources(transformer_arn)
                    .detail(event.detail().to_string())
                    .build(),
            );
        }
        match request.send().await {
            Ok(answer) if answer.failed_entry_count() > 0 => {
                ::tracing::warn!(
                    transformer = %transformer_arn,
                    "a transformer job event was not accepted by the default event bus"
                );
            }
            Ok(_) => {}
            Err(error) => {
                ::tracing::warn!(
                    transformer = %transformer_arn,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "a transformer job event could not be published to the default event bus"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The locations every row below names.
    fn location(bucket: &str, key: &str) -> S3Location {
        S3Location {
            bucket_name: Some(bucket.to_string()),
            key: Some(key.to_string()),
        }
    }

    /// RULE: every job event names the job, the transformer and the file the job read, and
    /// the `detail-type` says WHICH outcome it announces.
    ///
    /// The rows span the outcomes a job reaches: a document it transformed with no finding
    /// against it, one a configured validation rule reported a finding for, a transformation
    /// it could not perform, and each of the two acknowledgments it can generate.
    #[test]
    fn every_job_event_names_its_job_its_transformer_and_the_file_it_read() {
        let input = location("edi-in", "in/850.edi");
        let output = location("edi-out", "out/job.json");
        let rows: [(&str, JobEvent, &str); 5] = [
            (
                "a transformed document",
                JobEvent::completed("job-1", "tr-1", &input, &output, &[]),
                TRANSFORMATION_COMPLETED,
            ),
            (
                "a document a validation rule reported on",
                JobEvent::completed(
                    "job-2",
                    "tr-1",
                    &input,
                    &output,
                    &["BEG-02 is required".to_string()],
                ),
                TRANSFORMATION_COMPLETED,
            ),
            (
                "a transformation that could not be performed",
                JobEvent::failed("job-3", "tr-1", &input, "the input file could not be parsed"),
                TRANSFORMATION_FAILED,
            ),
            (
                "a generated functional acknowledgment",
                JobEvent::acknowledged("job-4", "tr-1", &input, "997", &output),
                ACKNOWLEDGEMENT_COMPLETED,
            ),
            (
                "a generated technical acknowledgment",
                JobEvent::acknowledged("job-5", "tr-1", &input, "TA1", &output),
                ACKNOWLEDGEMENT_COMPLETED,
            ),
        ];
        for (case, event, detail_type) in rows {
            assert_eq!(
                event.detail_type(),
                detail_type,
                "case {case:?}: expected the detail-type {detail_type:?}, got {:?}",
                event.detail_type()
            );
            let detail = event.detail();
            assert_eq!(
                detail["transformerId"],
                ::serde_json::json!("tr-1"),
                "case {case:?}: expected the transformer that ran the job, got {detail}"
            );
            assert_eq!(
                detail["inputFile"],
                ::serde_json::json!({"bucketName": "edi-in", "key": "in/850.edi"}),
                "case {case:?}: expected the file the job read, got {detail}"
            );
            assert!(
                detail["jobId"].as_str().is_some_and(|id| !id.is_empty()),
                "case {case:?}: expected the job the event is about, got {detail}"
            );
        }
    }

    /// RULE: a completion reports the file it wrote and the validation verdict on the input;
    /// a failure reports the reason and names no output file at all.
    #[test]
    fn a_completion_names_its_output_file_and_a_failure_names_the_reason() {
        let input = location("edi-in", "in/850.edi");
        let output = location("edi-out", "out/job.json");

        let clean = JobEvent::completed("job-1", "tr-1", &input, &output, &[]);
        assert_eq!(
            clean.detail()["outputFile"],
            ::serde_json::json!({"bucketName": "edi-out", "key": "out/job.json"}),
            "a completion names the file it wrote, got {}",
            clean.detail()
        );
        assert_eq!(
            clean.detail()["validationStatus"],
            ::serde_json::json!(VALIDATION_SUCCEEDED),
            "a document with no finding against it validates, got {}",
            clean.detail()
        );
        assert!(
            clean.detail().get("validationMessages").is_none(),
            "a document with no finding carries no messages, got {}",
            clean.detail()
        );

        let reported = JobEvent::completed(
            "job-2",
            "tr-1",
            &input,
            &output,
            &["BEG-02 is required".to_string()],
        );
        assert_eq!(
            reported.detail()["validationStatus"],
            ::serde_json::json!(VALIDATION_FAILED),
            "a reported finding fails validation, got {}",
            reported.detail()
        );
        assert_eq!(
            reported.detail()["validationMessages"],
            ::serde_json::json!(["BEG-02 is required"]),
            "the findings travel with the event, got {}",
            reported.detail()
        );

        let failed = JobEvent::failed("job-3", "tr-1", &input, "no output file was written");
        assert_eq!(
            failed.detail()["errorMessage"],
            ::serde_json::json!("no output file was written"),
            "a failure names why, got {}",
            failed.detail()
        );
        assert!(
            failed.detail().get("outputFile").is_none(),
            "a failure wrote no file to name, got {}",
            failed.detail()
        );
    }
}
