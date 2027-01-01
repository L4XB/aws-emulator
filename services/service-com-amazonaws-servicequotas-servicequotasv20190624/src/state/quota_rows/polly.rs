// SPDX-License-Identifier: CC0-1.0

//! Amazon Polly's published default-quota catalog.

use super::*;

/// The name `AWS/Usage` publishes this service's call counts under, which is the `Service`
/// dimension of its metered rate rows.
///
/// SOURCE: the `Service` dimension of the `AWS/Usage` `CallCount` metric the recorded
/// default-quota listing of `polly` carries on the standard task rate and on the task reads. It
/// is the service's `AWS/Usage` DISPLAY name (see [`aws_usage_metric`]), which for this service
/// is the product name alone.
const POLLY_USAGE_SERVICE: &str = "Polly";

/// The requests per second Amazon Polly publishes for a rate of its task plane.
///
/// SOURCE: the recorded default-quota listing of `polly`, which publishes the standard
/// synthesis-task rate at this figure. It is held once here so a rate row whose own figure that
/// evidence does not state carries the rate this service publishes for its stated rate row
/// rather than a number chosen per row, and such a row is replaced the moment its own figure can
/// be sourced.
const POLLY_TASK_REQUEST_RATE: f64 = 10.0;

/// The sentence Amazon Polly publishes for a BILLED-CHARACTER size: the operation whose input
/// text is billed, that SSML markup is not billed with it, and that the size applies whichever
/// engine synthesises the speech.
///
/// SOURCE: the recorded default-quota listing of `polly`, whose synchronous-synthesis row is
/// published with exactly this sentence around that operation's own name. It is the wording of
/// the class — the two rows of this catalog that publish a size word the same fact — so one
/// constructor fills it and the two cannot drift apart.
fn polly_billed_characters_description(api_name: &str) -> String {
    format!(
        "Maximum size of the {api_name} input text in billed characters. SSML tags are not \
         counted as billed characters. Applies to all engines."
    )
}

/// The sentence Amazon Polly publishes for one of its RATE rows: the calls it serves per second,
/// in the `Maximum ...` voice this service's sourced rows are published in —
/// [`maximum_number_per_second`], the form it shares with the other catalog that opens its
/// sentences with the maximum itself.
///
/// The text AWS publishes under the rate codes is not among the data available here, so this is
/// the sentence of the CLASS as this service words a maximum ([`polly_billed_characters_description`]
/// opens the same way) rather than a wording chosen per row; it is marked here, and a row is
/// replaced the moment its own sentence can be sourced.
fn polly_rate_description(throttled_plane: &str) -> String {
    maximum_number_per_second(throttled_plane)
}

/// Amazon Polly's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `polly` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code polly` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with, its limit, its `None` unit, that these planes are
/// published as adjustable, the one-second window of its rate rows, the `AWS/Usage` call counts
/// the standard task rate and the task reads are metered by, and the sentence the synchronous
/// synthesis size is published with.
///
/// Every row is published under the `L-` code AWS mints for it, in code order.
///
/// This service's catalog runs past these rows, and the rest of it names no code this catalog
/// can cite for the quota it publishes, so those rows are left to the default-quota-set gap
/// rather than published under a guessed binding.
pub(in crate::state) fn polly_quotas() -> Vec<QuotaRow> {
    vec![
        // The BILLED CHARACTERS of one asynchronous synthesis task, counted far above the
        // characters a single synchronous call is billed for.
        // UNSOURCED MEMBER: the sentence published under this code is not among the data
        // available here, so it carries the sentence of its own class — the one the synchronous
        // size below is published with — around this row's own operation.
        quota("StartSpeechSynthesisTask billed characters count", 100_000.0)
            .code("L-4F5CB3F8")
            .describe(&polly_billed_characters_description(
                "StartSpeechSynthesisTask",
            )),
        // The combined rate of the two TASK READS — the single read and the listing — which this
        // catalog publishes under one code, metered by the call count CloudWatch publishes the
        // TASK series under rather than by either operation's own name, and with no usage class
        // on that series at all.
        // UNSOURCED MEMBER: its own figure is not among the data available here, so it carries
        // the rate this service publishes for its stated task rate ([`POLLY_TASK_REQUEST_RATE`]).
        quota(
            "Rate of GetSpeechSynthesisTask and ListSpeechSynthesisTasks requests",
            POLLY_TASK_REQUEST_RATE,
        )
        .code("L-5C825113")
        .period(1, "SECOND")
        .metric(aws_usage_metric(
            "CallCount",
            "Sum",
            POLLY_USAGE_SERVICE,
            &[("Resource", "SpeechSynthesisTasks"), ("Type", "API")],
        ))
        .describe(&polly_rate_description(
            "GetSpeechSynthesisTask and ListSpeechSynthesisTasks requests",
        )),
        // The rate of the STANDARD synthesis task, metered by the call-count series CloudWatch
        // publishes that engine's task calls under rather than by the operation's own name.
        quota(
            "Rate of StartSpeechSynthesisTask (standard) requests",
            POLLY_TASK_REQUEST_RATE,
        )
        .code("L-BE18DBC0")
        .period(1, "SECOND")
        .metric(call_count_metric(
            POLLY_USAGE_SERVICE,
            "StartSpeechSynthesisTaskStandard",
        ))
        .describe(&polly_rate_description(
            "StartSpeechSynthesisTask (standard) requests",
        )),
        // The BILLED CHARACTERS of one synchronous synthesis call, the one row of this catalog
        // whose own sentence is sourced.
        quota("SynthesizeSpeech billed character count", 3000.0)
            .code("L-E5FC9343")
            .describe(&polly_billed_characters_description("SynthesizeSpeech")),
        // The rate of the GENERATIVE synthesis task.
        // UNSOURCED MEMBERS: the recorded listing states this code's engine and operation but no
        // figure of its own for it, so the row carries the rate this service publishes for its
        // stated task rate; and the `AWS/Usage` series that engine's task calls are counted under
        // is not among the data available here, so the row publishes none rather than naming a
        // series CloudWatch may not publish.
        quota(
            "Rate of StartSpeechSynthesisTask (generative) requests",
            POLLY_TASK_REQUEST_RATE,
        )
        .code("L-F041F337")
        .period(1, "SECOND")
        .describe(&polly_rate_description(
            "StartSpeechSynthesisTask (generative) requests",
        )),
    ]
}
