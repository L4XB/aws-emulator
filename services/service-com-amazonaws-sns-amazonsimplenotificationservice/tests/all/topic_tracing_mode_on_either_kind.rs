// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the tracing mode of a topic, driven over the wire through the router
//! the emulator serves in production.
//!
//! The RULE asserted here: the tracing mode is an attribute of ANY topic — a topic's kind
//! withholds only the attributes SNS defines for the other kind — so a write of
//! `TracingConfig` is judged by the value's own domain and by nothing about the topic that
//! carries it, and the topic reports the mode it was given. Recorded evidence: a
//! `SetTopicAttributes` writing `TracingConfig` of `Active` on a FIFO topic is accepted and the
//! topic reports that mode afterwards.
//!
//! The rows differ along what the rule generalises over: the KIND of topic the write lands on,
//! the MEMBER it arrives in (`CreateTopic`'s `Attributes` map against `SetTopicAttributes`'
//! `AttributeName`) and the mode written — each of the two
//! (`smithy_query(query="doc",shape="SetTopicAttributesInput",member="AttributeName")`: "By
//! default TracingConfig is set to PassThrough … If set to Active") and one outside them.
//!
//! The control rows keep the kind-scoping rule itself asserted: an attribute SNS defines for
//! FIFO topics alone is still refused on a standard topic.

use super::topics_subscriptions_publish::{attribute_map, Sns};

/// The attribute under test, and the two modes SNS defines for it, in the service's own
/// spelling.
const TRACING_CONFIG: &str = "TracingConfig";
const PASS_THROUGH: &str = "PassThrough";
const ACTIVE: &str = "Active";

/// The code SNS names a refusal of a parameter by.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// One topic the rows below are written on: the case, the topic's name, and whether that name
/// names a FIFO topic.
type Subject = (&'static str, &'static str, bool);

const SUBJECTS: &[Subject] = &[
    ("a standard topic", "tracing-standard", false),
    ("a FIFO topic", "tracing-ordered.fifo", true),
];

/// The tracing mode is written, read back and changed on a topic of either kind, through either
/// member it arrives in.
#[tokio::test]
async fn a_tracing_mode_is_written_and_reported_on_a_topic_of_either_kind() {
    let sns = Sns::new();

    for (case, name, is_fifo) in SUBJECTS {
        // Through `SetTopicAttributes`, which is given the attribute BY NAME: each mode in
        // turn, so the second write is also a CHANGE of the mode the topic already holds.
        let arn = sns.topic(name).await;
        for mode in [ACTIVE, PASS_THROUGH, ACTIVE] {
            let written = sns
                .call(
                    "SetTopicAttributes",
                    &[
                        ("TopicArn", &arn),
                        ("AttributeName", TRACING_CONFIG),
                        ("AttributeValue", mode),
                    ],
                )
                .await;
            assert_eq!(
                written.status, 200,
                "case {case:?} / {mode}: expected 200, got {} / {}",
                written.status, written.body
            );
            let held = attribute_map(&sns.call("GetTopicAttributes", &[("TopicArn", &arn)]).await);
            assert_eq!(
                held.get(TRACING_CONFIG).map(String::as_str),
                Some(mode),
                "case {case:?} / {mode}: the topic must report the mode it was given, got {held:?}"
            );
            // The topic's own kind is unchanged by a tracing write, whichever kind it is.
            assert_eq!(
                held.get("FifoTopic").map(String::as_str) == Some("true"),
                *is_fifo,
                "case {case:?} / {mode}: the topic must keep its kind, got {held:?}"
            );
        }

        // And through `CreateTopic`, which reads the attribute out of its `Attributes` MAP.
        let created_name = format!("created-{name}");
        let mut params: Vec<(&str, &str)> = vec![("Name", &created_name)];
        if *is_fifo {
            params.push(("Attributes.entry.1.key", "FifoTopic"));
            params.push(("Attributes.entry.1.value", "true"));
        }
        params.push(("Attributes.entry.2.key", TRACING_CONFIG));
        params.push(("Attributes.entry.2.value", ACTIVE));
        let created = sns.call("CreateTopic", &params).await;
        assert_eq!(
            created.status, 200,
            "case {case:?} through CreateTopic: expected 200, got {} / {}",
            created.status, created.body
        );
        let created_arn = created
            .element("TopicArn")
            .unwrap_or_else(|| panic!("case {case:?}: no TopicArn in {}", created.body));
        let held = attribute_map(
            &sns.call("GetTopicAttributes", &[("TopicArn", &created_arn)])
                .await,
        );
        assert_eq!(
            held.get(TRACING_CONFIG).map(String::as_str),
            Some(ACTIVE),
            "case {case:?} through CreateTopic: the topic must report the mode it was \
             created with, got {held:?}"
        );
    }
}

/// A mode outside the attribute's own value set is refused on a topic of EITHER kind, and the
/// topic keeps the mode it held: what judges the value is the domain, not the topic.
#[tokio::test]
async fn a_tracing_mode_sns_does_not_define_is_refused_on_either_kind() {
    let sns = Sns::new();

    for (case, name, _) in SUBJECTS {
        let arn = sns.topic(&format!("refused-{name}")).await;
        let accepted = sns
            .call(
                "SetTopicAttributes",
                &[
                    ("TopicArn", &arn),
                    ("AttributeName", TRACING_CONFIG),
                    ("AttributeValue", PASS_THROUGH),
                ],
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: expected 200, got {} / {}",
            accepted.status, accepted.body
        );

        for mode in ["Sampled", "active", "PASSTHROUGH"] {
            let refused = sns
                .call(
                    "SetTopicAttributes",
                    &[
                        ("TopicArn", &arn),
                        ("AttributeName", TRACING_CONFIG),
                        ("AttributeValue", mode),
                    ],
                )
                .await;
            assert_eq!(
                refused.status, 400,
                "case {case:?} / {mode:?}: expected 400, got {} / {}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.code(),
                INVALID_PARAMETER,
                "case {case:?} / {mode:?}: expected {INVALID_PARAMETER}, got {}",
                refused.body
            );
            assert_eq!(
                refused.element("Message").as_deref(),
                Some(format!("Invalid parameter: Invalid tracing config value: {mode}").as_str()),
                "case {case:?} / {mode:?}: unexpected sentence, got {}",
                refused.body
            );
            let held = attribute_map(&sns.call("GetTopicAttributes", &[("TopicArn", &arn)]).await);
            assert_eq!(
                held.get(TRACING_CONFIG).map(String::as_str),
                Some(PASS_THROUGH),
                "case {case:?} / {mode:?}: a refused write must leave the mode as it was, \
                 got {held:?}"
            );
        }
    }
}

/// The CONTROL: an attribute SNS defines for FIFO topics alone is still no attribute of a
/// standard topic, so the kind-scoping rule is asserted and not merely assumed.
#[tokio::test]
async fn a_fifo_only_attribute_is_still_refused_on_a_standard_topic() {
    let sns = Sns::new();
    let standard = sns.topic("kind-scoped-standard").await;

    // Source: the attributes `SetTopicAttributesInput$AttributeName` documents under "the
    // following attribute applies only to FIFO topics", and the deduplication scope only a
    // FIFO topic orders by.
    let fifo_only: &[(&str, &str, &str)] = &[
        (
            "an archive policy",
            "ArchivePolicy",
            r#"{"MessageRetentionPeriod":"1"}"#,
        ),
        (
            "content-based deduplication",
            "ContentBasedDeduplication",
            "true",
        ),
        (
            "a FIFO throughput scope",
            "FifoThroughputScope",
            "MessageGroup",
        ),
    ];

    for (case, name, value) in fifo_only {
        let refused = sns
            .call(
                "SetTopicAttributes",
                &[
                    ("TopicArn", &standard),
                    ("AttributeName", name),
                    ("AttributeValue", value),
                ],
            )
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400, got {} / {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.element("Message").as_deref(),
            Some("Invalid parameter: AttributeName"),
            "case {case:?}: unexpected sentence, got {}",
            refused.body
        );
    }
}
