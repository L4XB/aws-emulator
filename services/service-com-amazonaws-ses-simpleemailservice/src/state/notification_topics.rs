// SPDX-License-Identifier: CC0-1.0

//! Whether the Amazon SNS topic an identity's notifications are to be published to is one Amazon
//! SES could really publish them to — the admission check `SetIdentityNotificationTopic` runs
//! before it binds one.
//!
//! `SetIdentityNotificationTopicRequest$SnsTopic` is "the Amazon Resource Name (ARN) of the
//! Amazon SNS topic", and the topic is Amazon SNS's resource, so Amazon SNS is the ONE answer
//! to "is it there". A value naming no topic of this account names nothing Amazon SES could
//! ever publish a bounce, complaint or delivery notification to, so it is refused when it is
//! written rather than bound to a destination no notification can reach — the same reading the
//! destination pre-flights beside this one make
//! ([`super::event_destination_targets`], [`super::receipt_destinations`]), and the same
//! question, asked once there ([`super::receipt_destinations::topic_answer`]).
//!
//! A topic that IS there is a destination only while Amazon SES may publish to it, and TWO
//! documents decide that. The topic's OWN access policy is the first
//! ([`super::receipt_destinations::access_policy_withholds_publish`]): a topic whose policy
//! denies this service principal the publish takes no notification at all. A topic standing on a
//! customer managed key publishes nothing Amazon SES may not seal under that key, so the key's
//! own policy is the second, read once for every pre-flight of this service
//! ([`super::topic_encryption_key`]). A topic either document withholds the publish from is one
//! no notification could ever reach, so it is refused in the same member, with the same
//! sentence, as a value naming no topic: to the caller all of them are the one fault that the
//! value names no topic notifications could reach.
//!
//! The question is put the way the framework documents a handler reaching another emulated
//! service ([`smithy_server_runtime::OperationContext::callback`]): the AWS SDK over the
//! emulator's own in-process transport, so nothing here opens a socket or leaves the host. The
//! call made is a READ, so a refused write leaves both the identity and the topic exactly as
//! the caller left them.
//!
//! A refusal is GROUNDED in what Amazon SNS stated: only its own "no such topic" is evidence
//! the topic is missing. An answer that is not Amazon SNS stating the topic's facts — an
//! emulator with no Amazon SNS mounted beside this one, a transport that carried nothing, any
//! failure to ask — establishes nothing, so it refuses nothing.
//!
//! A topic that IS bound is VALIDATED as it is bound, and Amazon SES says so on the topic itself:
//! the notice a subscriber receives ([`TOPIC_VALIDATED_NOTIFICATION_TYPE`]) is published to the
//! topic the write stored, so a subscriber can tell a topic that really takes this account's
//! notifications from one nothing reaches. What that topic then receives is the identity's own
//! notifications for the class it was bound for ([`super::sending_events`]).
//!
//! Nothing is cached: a topic created a moment ago resolves at once, and one that was deleted
//! stops resolving at once.

/// What a topic an identity's notifications are published to is called in a log line.
const NOTIFICATION_TOPIC: &str = "the identity's Amazon SNS notification topic";

/// The sentence Amazon SES refuses an `SnsTopic` with when the value names no Amazon SNS topic
/// it could publish to: fixed text around the value the request supplied.
///
/// `SNS topic ` and ` is invalid.` are the FIXED text and the one variable part is the
/// `SnsTopic` the request carried. It is the sentence for the whole class — a value that is no
/// topic ARN of this account at all, and one that is well formed but names no topic Amazon SNS
/// holds — because to the caller both are the same fault in the same member: the value names no
/// topic. The refusal carries it with the query API's `InvalidParameterValue` at HTTP 400.
#[must_use]
pub fn invalid_sns_topic_message(sns_topic: &str) -> String {
    format!("SNS topic {sns_topic} is invalid.")
}

/// Why the notification topic `topic_arn` is not one Amazon SES could publish to, and `None`
/// when Amazon SNS holds it and neither the topic's own access policy nor the key it seals its
/// messages under withholds the publish — or when nothing establishes otherwise.
///
/// `region` is the Region the REQUEST is signed for, which is the Region the topic belongs to:
/// no text of a request chooses which endpoint is asked. `identity_arn` names the identity whose
/// notifications the topic would take, which is the resource the publish would be made on behalf
/// of and therefore what a grant to this service principal is scoped by.
pub async fn unreachable_notification_topic(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    topic_arn: &str,
    identity_arn: &str,
) -> Option<String> {
    let attributes =
        match super::receipt_destinations::topic_answer(ctx, region, topic_arn, NOTIFICATION_TOPIC)
            .await
        {
            // Amazon SNS stated it holds no topic the value names: there is nowhere for a
            // notification to be published.
            super::receipt_destinations::TopicAnswer::NoSuchTopic => {
                return Some(invalid_sns_topic_message(topic_arn))
            }
            super::receipt_destinations::TopicAnswer::Unanswered => return None,
            super::receipt_destinations::TopicAnswer::Held(attributes) => attributes,
        };
    // The topic's own access policy, read exactly as it is read for every other topic this
    // service binds a publish to.
    if super::receipt_destinations::access_policy_withholds_publish(
        &attributes,
        topic_arn,
        identity_arn,
    ) {
        return Some(invalid_sns_topic_message(topic_arn));
    }
    super::topic_encryption_key::key_withholds_publish(ctx, region, &attributes, identity_arn)
        .await
        .then(|| invalid_sns_topic_message(topic_arn))
}

/// The notice Amazon SES publishes to a topic as it BINDS that topic to an identity's
/// notifications: the message a subscriber of the topic receives telling it the topic is wired up
/// and really takes this account's Amazon SES notifications.
///
/// A subscriber of such a topic reads every message of it as an Amazon SES notification document
/// and tells the kinds apart by the `notificationType` each carries, so this notice is one too:
/// the type below, and the sentence Amazon SES words the successful validation with
/// ([`topic_validated_message`]).
pub const TOPIC_VALIDATED_NOTIFICATION_TYPE: &str = "AmazonSnsSubscriptionSucceeded";

/// The sentence that notice carries: the fixed sentence Amazon SES words a successful validation
/// with, and then the three values the validated binding is OF — the topic that was validated, the
/// identity whose notifications it now takes, and the class of notification it was bound for, each
/// quoted the way the notice names a value.
///
/// Those three are what the notice tells a subscriber it has been wired up for, and each is taken
/// from the call that bound the topic: a topic bound for two classes of one identity's
/// notifications is validated once per binding, and each notice names the class it was bound for.
#[must_use]
pub fn topic_validated_message(topic_arn: &str, identity: &str, notification_type: &str) -> String {
    format!(
        "Successfully validated SNS topic for Amazon SES! Topic: '{topic_arn}'. Identity: \
         '{identity}'. Notification type: '{notification_type}'."
    )
}

/// The notice itself, as the document a subscriber parses
/// ([`TOPIC_VALIDATED_NOTIFICATION_TYPE`]).
#[must_use]
pub fn topic_validated_notice_document(
    topic_arn: &str,
    identity: &str,
    notification_type: &str,
) -> String {
    ::serde_json::json!({
        "notificationType": TOPIC_VALIDATED_NOTIFICATION_TYPE,
        "message": topic_validated_message(topic_arn, identity, notification_type),
    })
    .to_string()
}

/// The publication of that notice to `topic_arn`, for a call that BOUND it.
///
/// A topic is validated as it is bound, so the notice goes to the topic the write stored and to
/// nothing else; a call that CLEARED the topic ("if the parameter is omitted from the request or
/// a null value is passed, `SnsTopic` is cleared and publishing is disabled") binds nothing and
/// so publishes nothing. Carried out by the ONE publication path of this service's outbound
/// notifications ([`super::sending_events::publish`]).
#[must_use]
pub fn topic_validated_notice(
    topic_arn: &str,
    identity: &str,
    notification_type: &str,
) -> super::sending_events::Publication {
    super::sending_events::Publication::Topic {
        topic_arn: topic_arn.to_string(),
        message: topic_validated_notice_document(topic_arn, identity, notification_type),
    }
}
