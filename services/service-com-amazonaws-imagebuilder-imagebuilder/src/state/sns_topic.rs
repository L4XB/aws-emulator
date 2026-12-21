// SPDX-License-Identifier: CC0-1.0

//! Whether the Amazon SNS topic a configuration names is one that exists.
//!
//! `snsTopicArn` is "the Amazon Resource Name (ARN) of the SNS topic to which Image Builder
//! sends image build event notifications", and the member's own modelled documentation states
//! when it is resolved: "Image Builder validates the topic when you create or update the
//! configuration"
//! (`smithy_query(query="doc",shape="CreateInfrastructureConfigurationRequest",\
//! member="snsTopicArn")`). The model says only what such an ARN LOOKS like
//! (`@pattern ^arn:aws[^:]*:sns:[^:]+:[0-9]{12}:[a-zA-Z0-9-_]{1,256}$`), so a well-formed ARN
//! naming a topic nobody created satisfies the model and whether it resolves is a question for
//! the service that OWNS topics.
//!
//! Amazon SNS is reached the way any emulated service reaches another: the ONE in-process SNS
//! client this tree builds that hop with ([`service_common::sns_client::sns_client`]), over the
//! operation callback, so this crate names no other service crate and no request leaves the
//! process. The question is put to the endpoint of the Region the ARN itself names — a topic
//! lives in the Region its ARN carries, and that endpoint serves no topic of another one.
//!
//! ## What grounds a refusal
//!
//! The ways the lookup fails to find a topic are different claims, and only one of them is
//! about the value the request carried:
//!
//! * Amazon SNS ANSWERED that no topic exists under that ARN (`NotFound`) — a fact about
//!   `snsTopicArn`, so the request is refused as that parameter's value, in the words that
//!   refusal is recorded in ([`missing_sns_topic_message`]), with nothing written;
//! * nothing answered the lookup at all — this emulator was assembled with no Amazon SNS to
//!   ask, or the ARN names no Region to address — so nothing about the topic is established
//!   and the request proceeds rather than refusing a value no answer placed.
//!
//! Nothing is cached: a topic created a moment ago resolves at once, and one that was deleted
//! stops resolving at once.

/// The member an SNS topic ARN arrives in, as the API addresses it — the parameter a refusal of
/// such a value names.
pub const SNS_TOPIC_ARN_MEMBER: &str = "snsTopicArn";

/// Why a create or an update naming a topic that does not exist is refused.
///
/// This class is recorded in the SENTENCE rendering of a refused parameter value, `The value
/// supplied for parameter '<member>' is not valid. <requirement>`
/// (`::service_common::validation_message::parameter_value_mismatch`). Which of the two
/// renderings a refusal takes follows the CLASS and not the service: the instance profile a
/// configuration names is a resource the account has to already hold too, and THAT class is
/// recorded in the colon rendering instead
/// ([`super::missing_instance_profile_message`]). The
/// member the value arrived in is the only variable part: the ARN the request carried is
/// WITHHELD.
#[must_use]
pub fn missing_sns_topic_message(member: &str) -> String {
    ::service_common::validation_message::parameter_value_mismatch(
        member,
        MISSING_SNS_TOPIC_REQUIREMENT,
    )
}

/// The requirement an ARN no topic exists under failed to satisfy: that such a topic exists.
const MISSING_SNS_TOPIC_REQUIREMENT: &str = "Topic does not exist";

/// What a lookup of the topic a request named established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnsTopicLookup {
    /// Amazon SNS holds a topic under that ARN.
    Held,
    /// Amazon SNS answered that no topic exists under that ARN.
    Absent,
    /// Nothing established whether the topic exists: no Amazon SNS answered the lookup, or the
    /// ARN names no Region whose endpoint could be asked.
    Unestablished,
}

/// What Amazon SNS answers about the topic `topic_arn`, asked at the endpoint of the Region
/// that ARN names.
pub async fn sns_topic_named(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    topic_arn: &str,
) -> SnsTopicLookup {
    // The Region is read off the ARN as a Region LABEL (`service_common::arn::region_of`, the
    // one place this tree states that grammar), because it ends up in the endpoint URL's
    // authority: a value outside the grammar names no Region to ask, so nothing is established
    // and nothing is refused.
    let Some(region) = ::service_common::arn::region_of(topic_arn, SNS_ARN_VENDOR) else {
        return SnsTopicLookup::Unestablished;
    };
    let answer = ::service_common::sns_client::sns_client(ctx.callback(), region)
        .get_topic_attributes()
        .topic_arn(topic_arn)
        .send()
        .await;
    match answer {
        Ok(_) => SnsTopicLookup::Held,
        // Amazon SNS itself says no topic exists under that ARN: the refusal is grounded in
        // its answer.
        Err(error) if topic_is_absent(&error) => SnsTopicLookup::Absent,
        // Any other answer is this emulator failing to ask Amazon SNS rather than Amazon SNS
        // reporting an unresolvable topic, so it refuses nothing — and it is worth a warning,
        // because a deployment with no Amazon SNS to ask is one where this resolution does not
        // happen. The caller's own value is rendered in its escaped `Debug` form, so an ARN
        // carrying a newline cannot forge a log line.
        Err(error) => {
            ::tracing::warn!(
                sns_topic_arn = ?topic_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "an SNS topic could not be resolved against the emulator's Amazon SNS"
            );
            SnsTopicLookup::Unestablished
        }
    }
}

/// The ARN vendor field a topic ARN carries, which the member's own `@pattern` fixes.
const SNS_ARN_VENDOR: &str = "sns";

/// Whether an Amazon SNS `GetTopicAttributes` failure is Amazon SNS reporting that no topic
/// exists under that ARN, as opposed to the call not reaching Amazon SNS at all.
fn topic_is_absent(
    error: &::aws_sdk_sns::error::SdkError<
        ::aws_sdk_sns::operation::get_topic_attributes::GetTopicAttributesError,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
) -> bool {
    error.as_service_error().is_some_and(
        ::aws_sdk_sns::operation::get_topic_attributes::GetTopicAttributesError::is_not_found_exception,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal of an ARN no topic exists under states the member the value arrived in
    /// QUOTED inside the sentence this service states a refused parameter value in, then the
    /// requirement that value had to satisfy — the member being the only variable part.
    #[test]
    fn the_member_is_the_only_variable_part_of_the_refusal() {
        // The member a request carries such a value in is read from the request, so the
        // rendering holds for any of them, not only the one this service asks Amazon SNS
        // about.
        let rows: &[(&str, &str)] = &[
            ("the member this service resolves", SNS_TOPIC_ARN_MEMBER),
            ("a member of a nested shape", "logging.snsTopicArn"),
            ("another member entirely", "topicArn"),
        ];
        for (case, member) in rows {
            let stated = missing_sns_topic_message(member);
            let expected = format!(
                "The value supplied for parameter '{member}' is not valid. \
                 {MISSING_SNS_TOPIC_REQUIREMENT}"
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            // A client recovers the refused member by splitting the fixed opening off the
            // front and the requirement off the back.
            let named = stated
                .strip_prefix("The value supplied for parameter '")
                .and_then(|rest| rest.split_once("' is not valid. "))
                .map(|(named, _)| named);
            assert_eq!(
                named,
                Some(*member),
                "case {case:?}: expected the refusal to name {member:?}, got {named:?} from \
                 {stated:?}"
            );
        }
    }

    /// RULE: the Region the lookup is addressed to is the one the topic ARN itself names, and
    /// an ARN naming no Region label at all establishes nothing.
    #[test]
    fn the_region_asked_is_the_one_the_topic_arn_names() {
        // (case, the ARN, the Region its lookup is addressed to)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a topic of the Region the request names",
                "arn:aws:sns:us-west-2:000000000000:build-events",
                Some("us-west-2"),
            ),
            (
                "a topic of another Region, served by that Region's endpoint",
                "arn:aws:sns:eu-central-1:000000000000:build-events",
                Some("eu-central-1"),
            ),
            (
                "a topic of another partition",
                "arn:aws-us-gov:sns:us-gov-west-1:000000000000:build-events",
                Some("us-gov-west-1"),
            ),
            (
                "an ARN of another vendor entirely",
                "arn:aws:sqs:us-west-2:000000000000:build-events",
                None,
            ),
            (
                "a Region field that would re-point an endpoint authority",
                "arn:aws:sns:us-west-2/evil:000000000000:build-events",
                None,
            ),
            ("a value that is no ARN at all", "build-events", None),
        ];
        for (case, arn, expected) in rows {
            let actual = ::service_common::arn::region_of(arn, SNS_ARN_VENDOR);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
