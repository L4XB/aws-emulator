// SPDX-License-Identifier: CC0-1.0

//! Whether the resource an event destination publishes to EXISTS, asked of the service that
//! OWNS it — the pre-flight every operation that STORES an event destination runs before it
//! persists anything.
//!
//! An event destination names "the Amazon Web Services service to which Amazon SES publishes
//! the email sending events associated with a configuration set"
//! (`CreateConfigurationSetEventDestination`), so the destination's target is another
//! service's resource and that service is the ONE answer to "is it there". A destination
//! whose target does not exist could never carry one event, so it is refused when it is
//! written rather than being accepted and then publishing every matching event into nothing —
//! and the refusal is the one the addressed member carries: `InvalidSNSDestination` for the
//! topic an `SNSDestination` names, `InvalidFirehoseDestination` for the stream a
//! `KinesisFirehoseDestination` names.
//!
//! A destination Amazon SES reaches UNDER A ROLE is read in the order Amazon SES reaches it
//! in: `KinesisFirehoseDestination$IAMRoleARN` is "the ARN of the IAM role under which Amazon
//! SES publishes email sending events to the Amazon Kinesis Firehose stream", so the role is
//! taken on FIRST and only then does the stream resolve. A role this service cannot act as
//! therefore refuses the destination whatever the stream turns out to be, and the two faults
//! are never confused for one another.
//!
//! The question is put the way the framework documents a handler reaching another emulated
//! service ([`smithy_server_runtime::OperationContext::callback`]), exactly as the receipt
//! rule's destination pre-flight beside this one does ([`super::receipt_destinations`]): the
//! AWS SDK over the emulator's own in-process transport, so nothing here opens a socket or
//! leaves the host. The call made is a READ, so a refused write leaves the target exactly as
//! the caller left it.
//!
//! A refusal is GROUNDED in what the owning service stated: only that service's own "no such
//! resource" is evidence the target is missing. An answer that is not that service stating
//! the target's facts — an emulator with no Amazon SNS mounted beside this one, a transport
//! that carried nothing, any failure to ask — establishes nothing, so it refuses nothing.
//!
//! Nothing is cached: a topic created a moment ago resolves at once, and one that was deleted
//! stops resolving at once.
//!
//! This reads only what [`super::check_event_destination`] has already held to the published
//! form of the member that names it, so a value reaching here is an ARN of this account, this
//! partition and the Region the request is signed for.

/// How Amazon SES words the refusal of an `SNSDestination` whose topic Amazon SNS holds
/// nothing under: the topic is named, in angle brackets, as not found.
///
/// Everything but the ARN is FIXED text, and the one variable part is the
/// `SNSDestination.TopicARN` the request carried. The caller answers it with the modelled
/// `InvalidSNSDestinationException`, whose Query API code is `InvalidSNSDestination` and
/// whose status is 400.
#[must_use]
pub fn sns_topic_not_found_message(topic_arn: &str) -> String {
    format!("SNS topic <{topic_arn}> not found.")
}

/// How Amazon SES words the refusal of a `KinesisFirehoseDestination` whose role it cannot
/// act as: the role is named, in angle brackets, as one that could not be assumed.
///
/// Everything but the ARN is FIXED text, and the one variable part is the
/// `KinesisFirehoseDestination.IAMRoleARN` the request carried. The caller answers it with the
/// modelled `InvalidFirehoseDestinationException`, whose Query API code is
/// `InvalidFirehoseDestination` and whose status is 400.
#[must_use]
pub fn unassumable_role_message(role_arn: &str) -> String {
    format!("Could not assume IAM role <{role_arn}>.")
}

/// How Amazon SES words the refusal of a `KinesisFirehoseDestination` whose delivery stream
/// Amazon Data Firehose holds nothing under: the stream is named, in angle brackets, as not
/// found.
///
/// Fixed text around the one variable part, the `KinesisFirehoseDestination.DeliveryStreamARN`
/// the request carried, and reported with the same modelled error
/// [`unassumable_role_message`] is.
#[must_use]
pub fn delivery_stream_not_found_message(delivery_stream_arn: &str) -> String {
    format!("Kinesis Firehose Stream <{delivery_stream_arn}> not found.")
}

/// The resource type a delivery stream ARN names the stream under
/// (`arn:<partition>:firehose:<region>:<account>:deliverystream/<name>`), which the stream's
/// own name — the name Amazon Data Firehose's API addresses it by — is read out of.
///
/// Shared with the publication that PUTS an event on that stream ([`super::sending_events`]), so
/// the pre-flight and the publish address one stream.
pub(crate) const DELIVERY_STREAM_RESOURCE_TYPE: &str = "deliverystream";

/// Why the event destination `destination` names a target Amazon SES could not publish to,
/// and `None` when every target it names is there — or when nothing establishes otherwise.
///
/// `region` is the Region the REQUEST is signed for, which is the Region the destination and
/// its target belong to: no text of a request chooses which endpoint is asked.
///
/// Two destination kinds name a target this emulator can ask the owner of: the topic an
/// `SNSDestination` names, which Amazon SNS states whether it holds ([`sns_topic_is_absent`]),
/// and the role plus delivery stream a `KinesisFirehoseDestination` names, read in the order
/// Amazon SES reaches them in ([`unpublishable_firehose_destination`]). A
/// `CloudWatchDestination` names no resource of another service, so there is nothing to
/// resolve for it.
pub async fn unreachable_event_destination(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    destination: &crate::ops::types::EventDestination,
) -> Option<super::EventDestinationFault> {
    if let Some(fault) = unpublishable_firehose_destination(ctx, region, destination).await {
        return Some(fault);
    }
    let topic_arn = destination.sns_destination.as_ref()?.topic_arn.trim();
    sns_topic_is_absent(ctx, region, topic_arn)
        .await
        .then(|| super::EventDestinationFault::Sns(sns_topic_not_found_message(topic_arn)))
}

/// Why the `KinesisFirehoseDestination` `destination` carries is one Amazon SES could not
/// publish to, and `None` when it is not — including a destination naming no Firehose stream
/// at all.
///
/// Amazon SES does not reach the stream as its owner: it ACTS AS the role the destination
/// names ("the ARN of the IAM role under which Amazon SES publishes email sending events to
/// the Amazon Kinesis Firehose stream"), and only a call made under that role resolves the
/// stream. So the two questions are asked in that ORDER, and a destination failing both
/// earns the refusal of the role:
///
/// * the role has to be one this service can act as, which is IAM's own answer about the
///   trust policy the stored role carries
///   ([`::service_common::iam_role::held_role_is_unassumable`]) — the one reading of a trust
///   document in this tree, so this crate neither keeps IAM records of its own nor re-derives
///   what such a document says. A role this emulator's IAM holds nothing under refuses
///   nothing: an event-publishing role is routinely provisioned out of band, so its absence
///   is evidence about this store rather than about the role the caller named;
/// * the stream has to BE there, which is Amazon Data Firehose's own answer
///   ([`::service_common::firehose_client::delivery_stream_is_absent`]).
///
/// Every other answer establishes nothing and so refuses nothing, exactly as for the topic
/// above.
async fn unpublishable_firehose_destination(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    destination: &crate::ops::types::EventDestination,
) -> Option<super::EventDestinationFault> {
    let firehose = destination.kinesis_firehose_destination.as_ref()?;
    let role_arn = firehose.iam_role_arn.trim();
    if ::service_common::iam_role::held_role_is_unassumable(
        ctx,
        region,
        role_arn,
        super::receipt_destinations::SES_SERVICE_PRINCIPAL,
    )
    .await
    {
        return Some(super::EventDestinationFault::Firehose(
            unassumable_role_message(role_arn),
        ));
    }
    let stream_arn = firehose.delivery_stream_arn.trim();
    // The stream NAME out of the ARN, which is what Amazon Data Firehose's own reader
    // addresses a stream by. A value naming no stream is refused on its form by
    // [`super::check_event_destination`] before this runs, so nothing here is refused for a
    // question that could not be put.
    let stream_name = ::service_common::arn::resource_id_of_type(
        stream_arn,
        DELIVERY_STREAM_RESOURCE_TYPE,
    )
    .filter(|name| !name.is_empty())?;
    ::service_common::firehose_client::delivery_stream_is_absent(ctx, region, stream_name)
        .await
        .then(|| {
            super::EventDestinationFault::Firehose(delivery_stream_not_found_message(stream_arn))
        })
}

/// Whether Amazon SNS ANSWERED that it holds no topic under the ARN `topic_arn`.
///
/// `false` for a topic it holds AND for a question it could not be asked, which is what makes
/// a refusal grounded in this answer one the owner of topics really gave. The answer is read
/// through the ONE reading of it this service makes
/// ([`super::receipt_destinations::topic_answer`]), so the two pre-flights cannot drift apart
/// on which Amazon SNS answers mean "no such topic".
async fn sns_topic_is_absent(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    topic_arn: &str,
) -> bool {
    matches!(
        super::receipt_destinations::topic_answer(
            ctx,
            region,
            topic_arn,
            "the event destination's Amazon SNS topic",
        )
        .await,
        super::receipt_destinations::TopicAnswer::NoSuchTopic
    )
}
