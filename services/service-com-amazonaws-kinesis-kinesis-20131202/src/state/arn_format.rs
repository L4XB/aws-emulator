// SPDX-License-Identifier: CC0-1.0

//! The ARN GRAMMAR this service resolves an identifier against, and how an identifier that
//! is no ARN of the kind the member addresses is refused.
//!
//! The modelled `@pattern` of an ARN member is not the grammar: `ChannelARN` is
//! `^arn:aws.*:kinesis:.*:\d{12}:channel/\S+$` and `ConsumerARN` is
//! `^(arn):aws.*:kinesis:.*:\d{12}:.*stream\/[a-zA-Z0-9_.-]+\/consumer\/[a-zA-Z0-9_.-]+:[0-9]+$`
//! (`smithy_query(query="shape",shape="ChannelARN,ConsumerARN")`), and both admit strings
//! that address no resource at all — a `\S+` tail carries further `/` separators, and a
//! leading `.*` carries anything at all ahead of the resource type. So a member whose model
//! fixes the resource KIND it addresses is resolved only once the value is a well-formed
//! Kinesis ARN of that kind: `arn`, a partition, this service, a region token, a 12-digit
//! account, and a resource segment that is exactly that kind's resource
//! (`channel/<channel name>`, `stream/<stream name>/consumer/<consumer name>:<registration
//! instant>`), with the names inside the charset their own members are modelled with
//! (`^[a-zA-Z0-9_.-]+$`).
//!
//! Anything else is refused by its FORMAT, ahead of every lookup: the caller built a bad
//! ARN, which is a different answer from "no such resource" — an idempotent deleter treats a
//! lookup miss as success and stops retrying — and the sentence that states it names no
//! resource, no account and nothing from the request, so no slice of a submitted value is
//! reflected back and no stored state is leaked.

use super::is_region_name;

/// The resource type a channel's ARN carries, which is also how a sentence spells the kind.
const CHANNEL_RESOURCE_TYPE: &str = "channel";

/// The resource type a stream's ARN carries, which a consumer's ARN extends.
const STREAM_RESOURCE_TYPE: &str = "stream";

/// The resource type the segment a consumer's ARN extends its stream's with carries.
const CONSUMER_RESOURCE_TYPE: &str = "consumer";

/// The resource type a queue's ARN carries, which is also how a sentence spells the kind.
const QUEUE_RESOURCE_TYPE: &str = "queue";

/// How a sentence spells the kind a `ResourceARN` addresses: "the Kinesis resource" rather
/// than one kind of it.
const ANY_RESOURCE_TYPE: &str = "resource";

/// How many characters an AWS account id carries: `\d{12}`, as every ARN member's modelled
/// pattern spells the account segment.
const ACCOUNT_ID_DIGITS: usize = 12;

/// The partition every ARN this service serves belongs to begins with (`arn:aws.*`, as the
/// modelled patterns spell it).
const PARTITION_PREFIX: &str = "aws";

/// The most characters the NAME inside a resource segment carries: the `@length` maximum of
/// every name a resource of this service is addressed by — `ChannelName`, `StreamName` and
/// `ConsumerName` are each `@length 1..128`
/// (`smithy_query(query="shape",shape="ChannelName,StreamName,ConsumerName")`) — so an ARN
/// whose resource segment carries a longer one names no resource this service can hold.
const MAX_RESOURCE_NAME_LENGTH: usize = 128;

/// How a refusal states that the ARN a request named is no ARN of the kind the member it
/// arrived in addresses. FIXED text apart from the resource kind the member addresses: the
/// submitted value, the resource it was taken to name, and the account are all absent, since
/// the fault is the format of the identifier and nothing was looked up under it.
fn arn_format_invalid_message(resource_type: &str) -> String {
    format!("The format of the {resource_type} ARN is invalid.")
}

/// Whether `arn` is a well-formed ARN of a resource of this service whose resource segment is
/// the single segment `<resource type>/<name>` — the shape every kind but a consumer is
/// addressed by.
///
/// The one reading of that grammar, so the kinds that share it cannot drift apart: the five
/// segments ahead of the resource ([`kinesis_arn_resource`]), the resource type the member's
/// own model fixes, and a name inside the charset and the length the resource's own name member
/// is modelled with ([`is_resource_name`]).
fn names_single_segment_resource(arn: &str, resource_type: &str) -> bool {
    kinesis_arn_resource(arn).is_some_and(|resource| {
        resource
            .split_once('/')
            .is_some_and(|(segment_type, name)| {
                segment_type == resource_type && is_resource_name(name)
            })
    })
}

/// The sentence a `ChannelARN` is refused with when it is no channel ARN, or `None` when it
/// is one this service resolves a channel by.
pub fn channel_arn_format_refusal(arn: &str) -> Option<String> {
    let well_formed = names_single_segment_resource(arn, CHANNEL_RESOURCE_TYPE);
    (!well_formed).then(|| arn_format_invalid_message(CHANNEL_RESOURCE_TYPE))
}

/// The sentence a `StreamARN` is refused with when it is no stream ARN, or `None` when it is
/// one this service resolves a stream by.
///
/// `StreamARN` fixes the resource KIND it addresses — it is modelled
/// `^arn:aws.*:kinesis:.*:\d{12}:stream/\S+$` — so the grammar admitted here is a stream's own
/// resource segment, `stream/<stream name>`, with the name inside the charset and the length
/// `StreamName` is modelled with. A value that passes the member's own `@length` and
/// `@pattern` and still addresses no stream — a name longer than a stream name may be, an
/// extra path segment, a name carrying a separator — is a malformed identifier rather than a
/// lookup miss.
pub fn stream_arn_format_refusal(arn: &str) -> Option<String> {
    let well_formed = names_single_segment_resource(arn, STREAM_RESOURCE_TYPE);
    (!well_formed).then(|| arn_format_invalid_message(STREAM_RESOURCE_TYPE))
}

/// The sentence a `ConsumerARN` is refused with when it is no consumer ARN, or `None` when it
/// is one this service resolves a consumer by.
pub fn consumer_arn_format_refusal(arn: &str) -> Option<String> {
    let well_formed = kinesis_arn_resource(arn).is_some_and(consumer_resource_is_well_formed);
    (!well_formed).then(|| arn_format_invalid_message(CONSUMER_RESOURCE_TYPE))
}

/// The sentence a `ResourceARN` is refused with when it is no ARN of any resource this
/// service holds, or `None` when it is one a tagging call resolves a resource by.
///
/// A `ResourceARN` fixes no single KIND — it is modelled
/// `^arn:aws.*:kinesis:.*:\d{12}:.*(stream|channel|queue)/\S+$`, and the ARN of a consumer
/// registered with a stream satisfies it too — so the grammar admitted here is the UNION of
/// the kinds this service holds, each with the resource segment that kind is addressed by and
/// the name inside the charset and the length its own member is modelled with. An identifier
/// that passes the member's own `@length` and `@pattern` and still names no resource of any
/// kind (a stream segment longer than a stream name may be, an extra path segment, a name
/// carrying a separator) is a malformed identifier rather than a lookup miss, so it is refused
/// by its FORMAT ahead of every lookup: a client branches on that difference, since only a
/// well-formed ARN naming nothing becomes a resource once that resource is created.
pub fn resource_arn_format_refusal(arn: &str) -> Option<String> {
    let well_formed = [
        STREAM_RESOURCE_TYPE,
        CHANNEL_RESOURCE_TYPE,
        QUEUE_RESOURCE_TYPE,
    ]
    .iter()
    .any(|resource_type| names_single_segment_resource(arn, resource_type))
        || kinesis_arn_resource(arn).is_some_and(consumer_resource_is_well_formed);
    (!well_formed).then(|| arn_format_invalid_message(ANY_RESOURCE_TYPE))
}

/// The RESOURCE segment of `arn` — everything after the account — when the five segments
/// ahead of it are the ones every ARN of this service carries: `arn`, a partition of the AWS
/// partitions, this service, a region token ([`is_region_name`]) and a 12-digit account.
/// `None` for anything else, whose resource segment names nothing.
///
/// Split into exactly six, so a resource segment that carries `:` of its own — a consumer's
/// ARN ends in `:<registration instant>` — keeps it.
fn kinesis_arn_resource(arn: &str) -> Option<&str> {
    let mut segments = arn.splitn(6, ':');
    let scheme = segments.next()?;
    let partition = segments.next()?;
    let service = segments.next()?;
    let region = segments.next()?;
    let account = segments.next()?;
    let resource = segments.next()?;
    (scheme == ARN_SCHEME
        && is_partition(partition)
        && service == super::SERVICE_ARN_NAMESPACE
        && is_region_name(region)
        && is_account_id(account))
        .then_some(resource)
}

/// Whether `partition` names an AWS partition: `aws`, and the partitions whose names extend
/// it (`aws-cn`, `aws-us-gov`), which is the `aws.*` the modelled patterns admit — read as a
/// token, so a partition segment carrying a separator of another segment names none.
fn is_partition(partition: &str) -> bool {
    partition.starts_with(PARTITION_PREFIX)
        && partition
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// Whether `account` is shaped like an AWS account id: the `\d{12}` every ARN member's
/// modelled pattern carries in that position. The id's VALUE is not judged here — an ARN of
/// another account is a resource this account does not hold, which is a lookup miss and not a
/// malformed identifier.
fn is_account_id(account: &str) -> bool {
    account.len() == ACCOUNT_ID_DIGITS && account.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `name` is shaped like the name of a resource of this service: the charset
/// `^[a-zA-Z0-9_.-]+$` that `ChannelName`, `StreamName` and `ConsumerName` are all modelled
/// with, which admits no separator of an ARN — so a resource segment carrying an extra path
/// segment, a `:` or a space is no resource of this service — inside the length those members
/// are modelled with ([`MAX_RESOURCE_NAME_LENGTH`]), which an ARN padded out to the ARN
/// member's own far larger `@length` breaks.
fn is_resource_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_RESOURCE_NAME_LENGTH
        && name.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.' || byte == b'-'
        })
}

/// How a HANDLER of the queue record surface refuses a `QueueARN` it cannot address a queue of
/// this request by: the parameter the value arrived in and the part of the queue ARN grammar it
/// breaks ([`queue_arn_reason`]) — and `None` for an ARN this request can resolve a queue
/// by, which is resolved against the store instead.
///
/// A handler knows the region the request was signed for, so it states the one part of the
/// grammar that is about the REQUEST rather than about the value alone: the ARN has to name the
/// region the request reached.
///
/// The VALUE is echoed back only where the defect is in the resource NAME the ARN carries
/// (`service_common::validation_message::parameter_value_refusal`), the one segment the service
/// has already read the ARN down to; every other defect is in a segment it needs to tell what the
/// value even addresses, and is answered without quoting it
/// (`service_common::validation_message::withheld_parameter_value_refusal`), which is the form
/// every refusal the request BOUNDARY states takes ([`queue_arn_value_refusal`]).
pub fn queue_arn_form_refusal(request_region: &str, arn: &str) -> Option<String> {
    let reason = queue_arn_reason(Some(request_region), arn)?;
    Some(if reason == QUEUE_NAME_CHARACTERS_REASON {
        ::service_common::validation_message::parameter_value_refusal(
            QUEUE_ARN_PARAMETER,
            arn,
            &reason,
        )
    } else {
        ::service_common::validation_message::withheld_parameter_value_refusal(
            QUEUE_ARN_PARAMETER,
            &reason,
        )
    })
}

/// How the request BOUNDARY refuses a `QueueARN` the member's own `@pattern` excludes, where the
/// operation it arrived at names the whole grammar: the parameter the value arrived in and the
/// FIRST part of the queue ARN grammar it breaks ([`queue_arn_reason`]), with the value WITHHELD.
///
/// `None` for a value this layer cannot READ as an ARN of this service naming a resource
/// ([`names_a_resource_of_this_service`]) — such a value breaks the member's expression and no
/// requirement this service can name, so it keeps the shared constraint envelope — and for one
/// that breaks no part of the grammar at all.
///
/// The same grammar the HANDLER reads ([`queue_arn_form_refusal`]), less the one requirement that
/// is about the REQUEST rather than the value alone: this layer holds the violations the
/// framework's walk found and not the region the request was signed for, so an ARN naming another
/// region is left to the handler, which knows it. Nothing of the value is quoted here — the
/// boundary refuses before an input is built, and the one thing already known about the value is
/// that a caller chose every byte of it.
pub fn queue_arn_value_refusal(arn: &str) -> Option<String> {
    if !names_a_resource_of_this_service(arn) {
        return None;
    }
    let reason = queue_arn_reason(None, arn)?;
    Some(
        ::service_common::validation_message::withheld_parameter_value_refusal(
            QUEUE_ARN_PARAMETER,
            &reason,
        ),
    )
}

/// Whether `arn` can be READ as an ARN of this service naming a resource: the three fixed
/// segments every one of them carries — `arn`, a partition of the AWS partitions, this service —
/// a region and an account segment, and a resource segment that names a resource at all
/// (`<resource type>/<name>`).
///
/// The reading a refusal at the request BOUNDARY needs, and weaker than
/// [`kinesis_arn_resource`]'s on purpose: the region and the account are READ rather than judged,
/// so a value whose account is no account id is still an ARN of this service whose account
/// segment can be named, while a value that is no ARN of this service, one missing a segment and
/// one whose resource segment names nothing are values this service can say no more about than
/// that they break the member's own expression.
fn names_a_resource_of_this_service(arn: &str) -> bool {
    let mut segments = arn.splitn(6, ':');
    segments.next() == Some(ARN_SCHEME)
        && segments.next().is_some_and(is_partition)
        && segments.next() == Some(super::SERVICE_ARN_NAMESPACE)
        && segments.next().is_some()
        && segments.next().is_some()
        && segments
            .next()
            .is_some_and(|resource| resource.contains('/'))
}

/// The parameter a queue operation addresses its queue by, as the API spells it — the model's
/// own member name (`QueueARN`), which is how a sentence naming a parameter names it rather
/// than the lowerCamel a constraint clause's path carries. `pub` because the layer that states
/// this refusal at the request BOUNDARY recognises the member by it too ([`crate::service`]), so
/// the name lives in one place.
pub const QUEUE_ARN_PARAMETER: &str = "QueueARN";

/// The reason the `QueueARN` `arn` is refused as an identifier this request cannot address a
/// queue by, or `None` when it is one a queue can be resolved by.
///
/// The OTHER rendering of an ARN this service refuses on its form, beside
/// [`arn_format_invalid_message`]: where the operation the ARN arrived at declares no validation
/// error of its own, the refusal names the PARAMETER and the part of the grammar the value broke
/// ([`queue_arn_form_refusal`]).
///
/// The ARN is read from the left and the FIRST part that is wrong is the one stated, so one
/// sentence answers one defect however many a value carries. The grammar is the same one
/// [`kinesis_arn_resource`] reads — `arn`, a partition, this service, a region token, a 12-digit
/// account, and `queue/<name>` with the name inside the charset and the length a name of this
/// service is modelled with — so what resolves a queue and what this admits cannot drift apart.
///
/// `request_region` adds the one requirement that is about the REQUEST rather than the value
/// alone: a queue "is scoped to the Amazon Web Services account and Region used by the request"
/// (`CreateQueueInput$QueueName`), so an ARN naming another region addresses no queue this
/// request could reach, and is refused for that region rather than resolved. It is read right
/// after the region segment is there at all, so an ARN of another region is answered for its
/// region however its remaining segments read. `None` is the reading of a layer that does not
/// HOLD the region the request was signed for ([`queue_arn_value_refusal`]): every other part of
/// the grammar is about the value alone and is read the same way there.
fn queue_arn_reason(request_region: Option<&str>, arn: &str) -> Option<String> {
    let mut segments = arn.splitn(6, ':');
    let kinesis = segments.next() == Some(ARN_SCHEME)
        && segments.next().is_some_and(is_partition)
        && segments.next() == Some(super::SERVICE_ARN_NAMESPACE);
    if !kinesis {
        return Some(NOT_A_QUEUE_ARN_REASON.to_string());
    }
    let (Some(region), Some(account), Some(resource)) =
        (segments.next(), segments.next(), segments.next())
    else {
        return Some(NOT_A_QUEUE_ARN_REASON.to_string());
    };
    if region.is_empty() {
        return Some(MISSING_REGION_REASON.to_string());
    }
    if let Some(request_region) =
        request_region.filter(|request_region| region != *request_region)
    {
        return Some(region_reason(request_region));
    }
    if !is_account_id(account) {
        return Some(ACCOUNT_ID_REASON.to_string());
    }
    let Some((resource_type, name)) = resource.split_once('/') else {
        return Some(QUEUE_RESOURCE_REASON.to_string());
    };
    if resource_type != QUEUE_RESOURCE_TYPE {
        return Some(QUEUE_RESOURCE_REASON.to_string());
    }
    if name.is_empty() {
        return Some(MISSING_QUEUE_NAME_REASON.to_string());
    }
    if !is_resource_name(name) {
        return Some(QUEUE_NAME_CHARACTERS_REASON.to_string());
    }
    None
}

/// The clause a queue ARN naming a region other than the one the request was signed for is
/// refused with: the region it had to name, which is the one this request reached.
fn region_reason(request_region: &str) -> String {
    format!("region must be '{request_region}'.")
}

/// The clause a queue ARN carrying no region at all is refused with: the segment the grammar
/// requires is simply not there, which is the one thing about a region this refusal states.
const MISSING_REGION_REASON: &str = "missing region.";

/// The clause a queue ARN whose account segment is not an account id is refused with: the
/// `\d{12}` every ARN member's modelled pattern carries in that position
/// ([`ACCOUNT_ID_DIGITS`]), stated as the requirement it is.
const ACCOUNT_ID_REASON: &str = "account ID must be 12 digits.";

/// The clause a queue ARN whose name segment is no name of this service is refused with: the
/// charset and the length a name is modelled with are ONE requirement on the name
/// ([`is_resource_name`]), so a name carrying a character no name may and one padded past the
/// length a name may be are refused alike.
const QUEUE_NAME_CHARACTERS_REASON: &str = "queue name contains invalid characters.";

/// The clause a queue ARN whose resource segment is not a queue's is refused with: a queue is
/// addressed by the resource `queue/<queue id>`, so a resource of another kind and one carrying
/// no type at all break the same requirement.
const QUEUE_RESOURCE_REASON: &str = "resource must start with 'queue/'.";

/// The clause a queue ARN whose resource segment names no queue at all is refused with.
const MISSING_QUEUE_NAME_REASON: &str = "missing queue name.";

/// The clause a value that is no ARN of this service at all is refused with: one whose fixed
/// segments — the scheme, the partition, this service — are not this service's, where no one
/// segment of the grammar is the thing to name.
const NOT_A_QUEUE_ARN_REASON: &str = "invalid ARN.";

/// The scheme every ARN begins with.
const ARN_SCHEME: &str = "arn";

/// Whether `resource` is the resource segment of a CONSUMER's ARN: its stream's resource
/// segment continued with the consumer's own —
/// `stream/<stream name>/consumer/<consumer name>:<registration instant>`, which
/// [`super::consumer_arn`] builds and which carries the registration instant in whole seconds
/// since the epoch, because "consumer ARNs contain the creation timestamp"
/// (`Consumer$ConsumerARN`).
fn consumer_resource_is_well_formed(resource: &str) -> bool {
    let Some((stream_type, stream_rest)) = resource.split_once('/') else {
        return false;
    };
    let Some((stream_name, consumer_rest)) = stream_rest.split_once('/') else {
        return false;
    };
    let Some((consumer_type, registration)) = consumer_rest.split_once('/') else {
        return false;
    };
    let Some((consumer_name, created_at)) = registration.split_once(':') else {
        return false;
    };
    stream_type == STREAM_RESOURCE_TYPE
        && consumer_type == CONSUMER_RESOURCE_TYPE
        && is_resource_name(stream_name)
        && is_resource_name(consumer_name)
        && !created_at.is_empty()
        && created_at.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A well-formed channel ARN of this emulator's account, which is what every malformed row
    /// below is a variation of.
    fn channel_arn() -> String {
        super::super::channel_arn("us-west-2", "a-channel")
    }

    /// A well-formed consumer ARN of this emulator's account: a stream's ARN continued with
    /// the consumer segment.
    fn consumer_arn() -> String {
        format!(
            "{}/consumer/a-consumer:1700000000",
            super::super::stream_arn("us-west-2", "a-stream")
        )
    }

    #[test]
    fn only_a_well_formed_channel_arn_resolves_a_channel() {
        let held = channel_arn();
        // The rows differ along which part of the grammar the identifier breaks: the resource
        // path, the resource type, the name's charset, each fixed segment, and the account and
        // region tokens — and the first row is the ARN this service itself builds.
        let cases: [(&str, String, bool); 14] = [
            ("the ARN this service builds", held.clone(), true),
            (
                "a name at the modelled maximum",
                super::super::channel_arn("us-west-2", &"a".repeat(128)),
                true,
            ),
            (
                "a name one past the modelled maximum",
                super::super::channel_arn("us-west-2", &"a".repeat(129)),
                false,
            ),
            ("another partition", held.replacen("arn:aws:", "arn:aws-cn:", 1), true),
            ("another account", held.replacen("000000000000", "123456789012", 1), true),
            ("an extra path segment", format!("{held}/x"), false),
            ("an empty name", held.replacen("a-channel", "", 1), false),
            ("a name carrying a separator", held.replacen("a-channel", "a channel", 1), false),
            ("a stream resource", super::super::stream_arn("us-west-2", "a-stream"), false),
            ("no resource type at all", held.replacen("channel/", "", 1), false),
            ("an account that is not 12 digits", held.replacen("000000000000", "0000000000000", 1), false),
            ("an account that is not digits", held.replacen("000000000000", "00000000000x", 1), false),
            ("another service", held.replacen(":kinesis:", ":firehose:", 1), false),
            ("no region token", held.replacen(":us-west-2:", "::", 1), false),
        ];
        for (case, arn, resolves) in cases {
            let refusal = channel_arn_format_refusal(&arn);
            let expected =
                (!resolves).then(|| "The format of the channel ARN is invalid.".to_string());
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    #[test]
    fn only_a_well_formed_consumer_arn_resolves_a_consumer() {
        let held = consumer_arn();
        let stream = super::super::stream_arn("us-west-2", "a-stream");
        // The rows differ along which part of the consumer grammar the identifier breaks: the
        // registration instant, each resource segment, the names' charset, and the ARN
        // segments ahead of them.
        let cases: [(&str, String, bool); 12] = [
            ("the ARN this service builds", held.clone(), true),
            (
                "a consumer name one past the modelled maximum",
                format!("{stream}/consumer/{}:1700000000", "a".repeat(129)),
                false,
            ),
            (
                "a consumer name at the modelled maximum",
                format!("{stream}/consumer/{}:1700000000", "a".repeat(128)),
                true,
            ),
            ("no registration instant", format!("{stream}/consumer/a-consumer"), false),
            (
                "a registration instant that is not digits",
                format!("{stream}/consumer/a-consumer:later"),
                false,
            ),
            ("the stream's ARN alone", stream.clone(), false),
            (
                "an extra segment ahead of the stream",
                held.replacen(":stream/", ":x/stream/", 1),
                false,
            ),
            (
                "a consumer name carrying a separator",
                format!("{stream}/consumer/a/consumer:1700000000"),
                false,
            ),
            ("a channel resource", super::super::channel_arn("us-west-2", "a-channel"), false),
            ("no ARN at all", "a".repeat(64), false),
            (
                "an account that is not 12 digits",
                held.replacen("000000000000", "0000000000000", 1),
                false,
            ),
            ("another partition", held.replacen("arn:aws:", "arn:aws-us-gov:", 1), true),
        ];
        for (case, arn, resolves) in cases {
            let refusal = consumer_arn_format_refusal(&arn);
            let expected =
                (!resolves).then(|| "The format of the consumer ARN is invalid.".to_string());
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// A `StreamARN` resolves a stream only when it is a well-formed ARN of a STREAM, and is
    /// refused by its FORMAT otherwise — whatever the member's own `@length` of 1..2048 and its
    /// `^arn:aws.*:kinesis:.*:\d{12}:stream/\S+$` admit.
    #[test]
    fn only_a_well_formed_stream_arn_resolves_a_stream() {
        let held = super::super::stream_arn("us-west-2", "a-stream");
        // The rows differ along which part of the grammar the identifier breaks: the name's
        // length, its charset, the resource path, the resource type, and each fixed segment
        // ahead of them — and the first row is the ARN this service itself builds.
        let cases: [(&str, String, bool); 13] = [
            ("the ARN this service builds", held.clone(), true),
            ("another partition", held.replacen("arn:aws:", "arn:aws-cn:", 1), true),
            ("another account", held.replacen("000000000000", "123456789012", 1), true),
            (
                "a name at the modelled maximum",
                super::super::stream_arn("us-west-2", &"s".repeat(128)),
                true,
            ),
            (
                "a name one past the modelled maximum",
                super::super::stream_arn("us-west-2", &"s".repeat(129)),
                false,
            ),
            (
                // The recorded case: an ARN padded out to the member's own `@length` of 2048.
                "a name padded to the member's own maximum",
                super::super::stream_arn("us-west-2", &"s".repeat(2048)),
                false,
            ),
            ("an extra path segment", format!("{held}/x"), false),
            ("an empty name", held.replacen("a-stream", "", 1), false),
            ("a name carrying a separator", held.replacen("a-stream", "a stream", 1), false),
            (
                "a consumer of the stream",
                format!("{held}/consumer/a-consumer:1700000000"),
                false,
            ),
            ("a channel resource", super::super::channel_arn("us-west-2", "a-channel"), false),
            ("another service", held.replacen(":kinesis:", ":firehose:", 1), false),
            ("no ARN at all", "a-stream".to_string(), false),
        ];
        for (case, arn, resolves) in cases {
            let refusal = stream_arn_format_refusal(&arn);
            let expected =
                (!resolves).then(|| "The format of the stream ARN is invalid.".to_string());
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// A `ResourceARN` resolves a resource only when it is a well-formed ARN of one of the
    /// kinds this service holds — a stream, a channel, a queue or a consumer — and is refused
    /// by its FORMAT otherwise, whatever the member's own `@length` and `@pattern` admit.
    #[test]
    fn only_a_well_formed_resource_arn_resolves_a_resource() {
        let stream = super::super::stream_arn("us-west-2", "a-stream");
        let channel = super::super::channel_arn("us-west-2", "a-channel");
        let queue = super::super::queue_arn(
            "us-west-2",
            "a-queue",
            ::std::time::SystemTime::UNIX_EPOCH,
        );
        // The rows differ along which kind the ARN names and which part of the grammar a
        // malformed one breaks: the name's length, its charset, the resource path, the
        // resource type and the segments ahead of them.
        let cases: [(&str, String, bool); 12] = [
            ("a stream", stream.clone(), true),
            ("a channel", channel.clone(), true),
            ("a queue", queue.clone(), true),
            (
                "a consumer of a stream",
                format!("{stream}/consumer/a-consumer:1700000000"),
                true,
            ),
            (
                "a stream name at the modelled maximum",
                super::super::stream_arn("us-west-2", &"q".repeat(128)),
                true,
            ),
            (
                // The recorded case: an ARN padded out to the member's own `@length` of 2048,
                // whose stream segment is longer than a stream name may be.
                "a stream name one past the modelled maximum",
                super::super::stream_arn("us-west-2", &"q".repeat(129)),
                false,
            ),
            (
                "a stream name padded to the member's own maximum",
                super::super::stream_arn("us-west-2", &"q".repeat(2048)),
                false,
            ),
            ("an extra path segment", format!("{stream}/x"), false),
            ("an empty name", stream.replacen("a-stream", "", 1), false),
            (
                "a name carrying a separator",
                stream.replacen("a-stream", "a stream", 1),
                false,
            ),
            (
                "a resource type this service does not hold",
                stream.replacen(":stream/", ":shard/", 1),
                false,
            ),
            ("another service", stream.replacen(":kinesis:", ":firehose:", 1), false),
        ];
        for (case, arn, resolves) in cases {
            let refusal = resource_arn_format_refusal(&arn);
            let expected =
                (!resolves).then(|| "The format of the resource ARN is invalid.".to_string());
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// A `QueueARN` the member's own expression ADMITS and no queue can be resolved by is refused
    /// by the part of the grammar it breaks, quoting the ARN only where the defect is the queue
    /// NAME it carries — every other defect is in a segment the service needs to tell what the
    /// value addresses, and is stated without the value.
    ///
    /// The rows span the grammar rather than the one defect a report cited: the fixed segments
    /// every ARN carries, the account id, the resource type, and the queue name's own charset
    /// and length, with the ARN this service itself builds as the row that breaks nothing.
    #[test]
    fn a_queue_arn_is_refused_by_the_part_of_the_grammar_it_breaks() {
        let held = super::super::queue_arn(
            "us-west-2",
            "a-queue",
            ::std::time::SystemTime::UNIX_EPOCH,
        );
        let cases: [(&str, String, Option<&str>); 14] = [
            ("the ARN this service builds", held.clone(), None),
            (
                "another partition",
                held.replacen("arn:aws:", "arn:aws-cn:", 1),
                None,
            ),
            (
                "another account",
                held.replacen("000000000000", "123456789012", 1),
                None,
            ),
            ("no ARN at all", "a-queue".to_string(), Some("invalid ARN.")),
            (
                "another service",
                held.replacen(":kinesis:", ":firehose:", 1),
                Some("invalid ARN."),
            ),
            (
                "a stream resource",
                super::super::stream_arn("us-west-2", "a-stream"),
                Some("resource must start with 'queue/'."),
            ),
            (
                "no resource type at all",
                held.replacen("queue/", "", 1),
                Some("resource must start with 'queue/'."),
            ),
            (
                "no region at all",
                held.replacen(":us-west-2:", "::", 1),
                Some("missing region."),
            ),
            (
                "an account of thirteen digits",
                held.replacen("000000000000", "0000000000000", 1),
                Some("account ID must be 12 digits."),
            ),
            (
                "an account that is not digits",
                held.replacen("000000000000", "00000000000x", 1),
                Some("account ID must be 12 digits."),
            ),
            (
                "an empty queue name",
                format!(
                    "arn:aws:kinesis:us-west-2:{}:queue/",
                    ::engine::emulator_account_id()
                ),
                Some("missing queue name."),
            ),
            (
                "an extra path segment",
                format!("{held}/extra"),
                Some("queue name contains invalid characters."),
            ),
            (
                "a queue name carrying a separator",
                format!(
                    "arn:aws:kinesis:us-west-2:{}:queue/a queue",
                    ::engine::emulator_account_id()
                ),
                Some("queue name contains invalid characters."),
            ),
            (
                // What an ARN padded out to the member's own `@length` of 2048 carries: the
                // charset and the length are one requirement on a name, so both read alike.
                "a queue name padded past the length a name may be",
                format!(
                    "arn:aws:kinesis:us-west-2:{}:queue/{}",
                    ::engine::emulator_account_id(),
                    "q".repeat(2048)
                ),
                Some("queue name contains invalid characters."),
            ),
        ];
        for (case, arn, reason) in cases {
            // The sentence quotes the ARN only for the queue NAME's own requirement.
            let refusal = queue_arn_form_refusal("us-west-2", &arn);
            let expected = reason.map(|reason| {
                if reason == QUEUE_NAME_CHARACTERS_REASON {
                    format!("Value {arn} for parameter QueueARN is invalid. Reason: {reason}")
                } else {
                    format!("Value for parameter QueueARN is invalid. Reason: {reason}")
                }
            });
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// A `QueueARN` naming a region other than the one the request was signed for addresses no
    /// queue that request could reach, so it is refused for the region it had to name — over
    /// every region a request may be signed for, and whatever else the ARN carries.
    #[test]
    fn a_queue_arn_of_another_region_is_refused_for_the_region_the_request_reached() {
        for request_region in ["us-east-1", "eu-west-3", "ap-southeast-2"] {
            let held = super::super::queue_arn(
                "us-west-2",
                "a-queue",
                ::std::time::SystemTime::UNIX_EPOCH,
            );
            // Each row: an ARN of `us-west-2`, which is another region for every row above.
            let cases: [(&str, String); 3] = [
                ("the ARN this service builds", held.clone()),
                ("an extra path segment", format!("{held}/extra")),
                (
                    "another account",
                    held.replacen("000000000000", "123456789012", 1),
                ),
            ];
            for (case, arn) in cases {
                let refusal = queue_arn_form_refusal(request_region, &arn);
                let expected = Some(format!(
                    "Value for parameter QueueARN is invalid. Reason: region must be \
                     '{request_region}'."
                ));
                assert_eq!(
                    refusal, expected,
                    "case {request_region}/{case:?}: expected {expected:?}, got {refusal:?}"
                );
                let in_region = queue_arn_form_refusal("us-west-2", &arn);
                assert_ne!(
                    in_region, expected,
                    "case {request_region}/{case:?}: expected no region refusal for an ARN of \
                     the region the request reached, got {in_region:?}"
                );
            }
        }
    }
}
