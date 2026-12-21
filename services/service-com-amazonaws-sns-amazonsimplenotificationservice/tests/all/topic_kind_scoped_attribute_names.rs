// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for an attribute name SNS defines for ONE KIND of topic, carried against
//! the other kind, driven over the wire through the router the emulator serves in production.
//!
//! The RULE asserted here: an attribute whose meaning a topic's kind does not give it is no
//! attribute of that topic at all, so SNS refuses the name the way it refuses a name it
//! defines for nothing — `InvalidParameter` (HTTP 400), worded by the MEMBER the name arrived
//! in: a call carrying an `Attributes` MAP is told the member and WHICH key of it was not an
//! attribute (`Invalid parameter: Attributes Reason: Unknown attribute <name>`), while a call
//! given the attribute BY NAME takes the bare sentence naming that member (`Invalid parameter:
//! AttributeName`). The refused call changes nothing: no topic is created, and a topic that
//! exists keeps the attributes it held.
//!
//! The rows differ along what the rule generalises over: which attribute SNS scopes to a kind
//! (each of the three a FIFO topic alone has), which kind of topic the call addressed, and which
//! member the name arrived in (`CreateTopic`'s `Attributes` map against `SetTopicAttributes`'
//! `AttributeName`).
//!
//! Only the FIFO attributes are scoped this way: a FIFO topic withholds no attribute of a
//! standard one, tracing included (`topic_tracing_mode_on_either_kind.rs`).

use service_com_amazonaws_sns_amazonsimplenotificationservice::state::{
    unknown_attribute_refusal, ATTRIBUTES_MEMBER, INVALID_ATTRIBUTE_NAME_REFUSAL,
};

use super::topics_subscriptions_publish::{attribute_map, Sns};

/// The code SNS names a refusal of a parameter by, as the modelled
/// `InvalidParameterException`'s `awsQueryError` declares it.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// One scoped attribute: the case, the attribute's name, a value of its own domain, and
/// whether the topic it may be set on is a FIFO one.
///
/// Source: the attributes `SetTopicAttributesInput$AttributeName` documents for one kind of
/// topic — "the following attribute applies only to FIFO topics: ArchivePolicy …
/// ContentBasedDeduplication", and the deduplication scope only a FIFO topic orders by.
type Scoped = (&'static str, &'static str, &'static str, bool);

const SCOPED_ATTRIBUTES: &[Scoped] = &[
    (
        "an archive policy",
        "ArchivePolicy",
        r#"{"MessageRetentionPeriod":"1"}"#,
        true,
    ),
    (
        "content-based deduplication",
        "ContentBasedDeduplication",
        "true",
        true,
    ),
    (
        "a FIFO throughput scope",
        "FifoThroughputScope",
        "MessageGroup",
        true,
    ),
];

/// A topic of the kind the rows need as a CONTROL: the attribute is accepted there, so a
/// refusal on the other kind is the kind's doing and not the value's.
async fn control_topic(sns: &Sns, fifo_only: bool, name: &str) -> String {
    if fifo_only {
        let answer = sns
            .call(
                "CreateTopic",
                &[
                    ("Name", &format!("{name}.fifo")),
                    ("Attributes.entry.1.key", "FifoTopic"),
                    ("Attributes.entry.1.value", "true"),
                ],
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "CreateTopic {name}.fifo expected 200, got {} / {}",
            answer.status, answer.body
        );
        return answer
            .element("TopicArn")
            .unwrap_or_else(|| panic!("no TopicArn in {}", answer.body));
    }
    sns.topic(name).await
}

/// A name scoped to the other kind of topic is refused by the member it arrived in, whichever
/// of the two calls carried it, and the refused call writes nothing.
#[tokio::test]
async fn a_kind_scoped_attribute_name_is_refused_by_the_member_it_arrived_in() {
    let sns = Sns::new();

    for (index, (case, name, value, fifo_only)) in SCOPED_ATTRIBUTES.iter().enumerate() {
        // The attribute reaches a topic of the kind it belongs to: the control that makes the
        // refusals below a fact about the KIND rather than about the value.
        let control = control_topic(&sns, *fifo_only, &format!("kind-control-{index:02}")).await;
        let accepted = sns
            .call(
                "SetTopicAttributes",
                &[
                    ("TopicArn", &control),
                    ("AttributeName", *name),
                    ("AttributeValue", *value),
                ],
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: the kind that has {name} must accept it, got {} / {}",
            accepted.status, accepted.body
        );

        // The same name through `CreateTopic`'s `Attributes` MAP, on a topic of the other
        // kind: the refusal names the member and the key of it that was not an attribute.
        let refused_name = format!("kind-created-{index:02}");
        let fifo_created = !*fifo_only;
        let created_name = if fifo_created {
            format!("{refused_name}.fifo")
        } else {
            refused_name.clone()
        };
        let mut params: Vec<(&str, &str)> = vec![("Name", &created_name)];
        if fifo_created {
            params.push(("Attributes.entry.1.key", "FifoTopic"));
            params.push(("Attributes.entry.1.value", "true"));
        }
        params.push(("Attributes.entry.2.key", *name));
        params.push(("Attributes.entry.2.value", *value));
        let created = sns.call("CreateTopic", &params).await;
        assert_eq!(
            created.status, 400,
            "case {case:?} through CreateTopic: expected HTTP 400, got {} / {}",
            created.status, created.body
        );
        assert_eq!(
            created.code(),
            INVALID_PARAMETER,
            "case {case:?} through CreateTopic: expected {INVALID_PARAMETER}, got {}",
            created.body
        );
        let message = created.element("Message").unwrap_or_default();
        assert_eq!(
            message,
            unknown_attribute_refusal(ATTRIBUTES_MEMBER, name),
            "case {case:?} through CreateTopic: unexpected sentence, got {message:?}"
        );
        let listed = sns.call("ListTopics", &[]).await;
        assert!(
            !listed
                .elements("TopicArn")
                .iter()
                .any(|arn| arn.ends_with(&format!(":{created_name}"))),
            "case {case:?}: the refused CreateTopic must create no topic, got {}",
            listed.body
        );

        // And the same name given BY NAME to a topic of the other kind: one member, one
        // sentence, and the topic keeps the attributes it held.
        let other = control_topic(&sns, fifo_created, &format!("kind-other-{index:02}")).await;
        let held = attribute_map(&sns.call("GetTopicAttributes", &[("TopicArn", &other)]).await);
        let written = sns
            .call(
                "SetTopicAttributes",
                &[
                    ("TopicArn", &other),
                    ("AttributeName", *name),
                    ("AttributeValue", *value),
                ],
            )
            .await;
        assert_eq!(
            written.status, 400,
            "case {case:?} through SetTopicAttributes: expected HTTP 400, got {} / {}",
            written.status, written.body
        );
        let message = written.element("Message").unwrap_or_default();
        assert_eq!(
            message, INVALID_ATTRIBUTE_NAME_REFUSAL,
            "case {case:?} through SetTopicAttributes: unexpected sentence, got {message:?}"
        );
        let after = attribute_map(&sns.call("GetTopicAttributes", &[("TopicArn", &other)]).await);
        assert_eq!(
            after.get(*name),
            held.get(*name),
            "case {case:?}: the refused write must leave the topic as it was, got {after:?}"
        );
    }
}
