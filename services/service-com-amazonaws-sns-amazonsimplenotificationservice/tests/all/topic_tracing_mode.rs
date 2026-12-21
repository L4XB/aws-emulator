// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the tracing mode a topic reports when NOBODY has configured one,
//! driven over the wire through the router the emulator serves in production.
//!
//! The RULE asserted here: an attribute the model documents a default for is an attribute the
//! topic HOLDS at that default, so the attribute read answers it whether or not anyone wrote a
//! value — for the tracing mode, "By default `TracingConfig` is set to `PassThrough`"
//! (`smithy_query(query="doc",shape="SetTopicAttributesInput",member="AttributeName")`). A
//! client indexing the reported map by the name therefore reads the mode the topic passes
//! headers through under rather than no key at all, and a write that CLEARS the attribute
//! leaves the topic reporting that same default again.
//!
//! What a topic does with a mode it was GIVEN — either kind taking either documented mode, and
//! a value outside them refused — is `topic_tracing_mode_on_either_kind.rs`; the rows here
//! differ along what this rule generalises over: the kind of topic reporting the default, how
//! the topic came to hold it (never written, written then cleared) and the call the topic was
//! created by.

use service_com_amazonaws_sns_amazonsimplenotificationservice::state::topic_attributes::{
    TRACING_CONFIG_ACTIVE, TRACING_CONFIG_ATTRIBUTE, TRACING_CONFIG_PASS_THROUGH,
};

use super::topics_subscriptions_publish::{attribute_map, Sns};

/// The attribute under test, the mode SNS documents as its default, and the other mode, in the
/// service's own spelling.
const TRACING_CONFIG: &str = TRACING_CONFIG_ATTRIBUTE;
const PASS_THROUGH: &str = TRACING_CONFIG_PASS_THROUGH;
const ACTIVE: &str = TRACING_CONFIG_ACTIVE;

/// The code SNS names a refusal of a parameter by.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// The sentence SNS refuses a re-create that asks for a topic the account already holds under
/// different attributes with: the member that conflicts and the condition, with neither the
/// attribute's name nor either value in it.
const TOPIC_ALREADY_EXISTS: &str =
    "Invalid parameter: Attributes Reason: Topic already exists with different attributes";

/// One topic the rows below are read from: the case, the topic's name, and whether that name
/// names a FIFO topic.
type Subject = (&'static str, &'static str, bool);

const SUBJECTS: &[Subject] = &[
    ("a standard topic", "default-tracing-standard", false),
    ("a FIFO topic", "default-tracing-ordered.fifo", true),
];

/// The mode `topic` reports right now, or `None` when its attribute map carries no such entry.
async fn reported_mode(sns: &Sns, case: &str, topic: &str) -> Option<String> {
    let answer = sns.call("GetTopicAttributes", &[("TopicArn", topic)]).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: GetTopicAttributes expected 200, got {} / {}",
        answer.status, answer.body
    );
    attribute_map(&answer).get(TRACING_CONFIG).cloned()
}

/// A topic of either kind reports the documented default before anyone writes a mode, and
/// reports it again once a written mode is cleared.
#[tokio::test]
async fn a_topic_nobody_configured_reports_the_documented_tracing_mode() {
    let sns = Sns::new();

    for (case, name, _) in SUBJECTS {
        let arn = sns.topic(name).await;
        let held = reported_mode(&sns, case, &arn).await;
        assert_eq!(
            held.as_deref(),
            Some(PASS_THROUGH),
            "case {case:?}: a topic with no tracing mode set must report the documented \
             default, got {held:?}"
        );

        // A written mode replaces the default, so the entry reports what the topic holds and
        // not a constant.
        let written = sns
            .call(
                "SetTopicAttributes",
                &[
                    ("TopicArn", &arn),
                    ("AttributeName", TRACING_CONFIG),
                    ("AttributeValue", ACTIVE),
                ],
            )
            .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: writing the mode expected 200, got {} / {}",
            written.status, written.body
        );
        let held = reported_mode(&sns, case, &arn).await;
        assert_eq!(
            held.as_deref(),
            Some(ACTIVE),
            "case {case:?}: the written mode must replace the default, got {held:?}"
        );

        // …and a write carrying NO value clears the attribute, which leaves the topic
        // reporting what a topic that was never given one reports.
        let cleared = sns
            .call(
                "SetTopicAttributes",
                &[("TopicArn", &arn), ("AttributeName", TRACING_CONFIG)],
            )
            .await;
        assert_eq!(
            cleared.status, 200,
            "case {case:?}: clearing the mode expected 200, got {} / {}",
            cleared.status, cleared.body
        );
        let held = reported_mode(&sns, case, &arn).await;
        assert_eq!(
            held.as_deref(),
            Some(PASS_THROUGH),
            "case {case:?}: a cleared mode must read back as the documented default, got \
             {held:?}"
        );
    }
}

/// The default is a property of the TOPIC, not of the call that created it: a topic created
/// with other attributes, and one created with the default spelled out, both report it.
#[tokio::test]
async fn a_created_topic_reports_the_documented_tracing_mode() {
    let sns = Sns::new();
    // (case, the attribute the create carries beside the kind, its value)
    let created_with: &[(&str, &str, &str)] = &[
        ("a display name", "DisplayName", "default tracing probe"),
        ("an encryption key id", "KmsMasterKeyId", "alias/aws/sns"),
        // The default spelled out: the topic reports the same mode either way.
        ("the default mode itself", TRACING_CONFIG, PASS_THROUGH),
    ];

    for (index, (case, attribute, value)) in created_with.iter().enumerate() {
        for (kind, _, is_fifo) in SUBJECTS {
            let case = format!("{case} on {kind}");
            let name = format!("created-default-{index:02}-{}", if *is_fifo { "ordered.fifo" } else { "plain" });
            let mut params: Vec<(&str, &str)> = vec![("Name", &name)];
            if *is_fifo {
                params.push(("Attributes.entry.1.key", "FifoTopic"));
                params.push(("Attributes.entry.1.value", "true"));
            }
            params.push(("Attributes.entry.2.key", attribute));
            params.push(("Attributes.entry.2.value", value));
            let created = sns.call("CreateTopic", &params).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: CreateTopic expected 200, got {} / {}",
                created.status, created.body
            );
            let arn = created
                .element("TopicArn")
                .unwrap_or_else(|| panic!("case {case:?}: no TopicArn in {}", created.body));
            let held = reported_mode(&sns, &case, &arn).await;
            assert_eq!(
                held.as_deref(),
                Some(PASS_THROUGH),
                "case {case:?}: the created topic must report the documented default mode, \
                 got {held:?}"
            );
        }
    }
}

/// A re-create asks for what the topic already IS, and the mode a topic IS run under is the one
/// it reports — the written mode, or the documented default — so a re-create naming that mode is
/// idempotent and one naming the other mode conflicts, with the topic keeping what it held.
///
/// The rows differ in the kind of topic and in how it came to hold its mode (the default nobody
/// wrote, against a mode its owner wrote).
#[tokio::test]
async fn a_re_create_is_judged_against_the_mode_the_topic_reports() {
    let sns = Sns::new();
    // (case, the mode the topic holds, whether its owner wrote it)
    let holdings: &[(&str, &str, bool)] = &[
        ("the default nobody wrote", PASS_THROUGH, false),
        ("the default its owner wrote", PASS_THROUGH, true),
        ("the other mode, written", ACTIVE, true),
    ];

    for (index, (case, holds, written)) in holdings.iter().enumerate() {
        for (kind, _, is_fifo) in SUBJECTS {
            let case = format!("{case} on {kind}");
            let stem = format!("re-created-{index:02}");
            let name = if *is_fifo {
                format!("{stem}.fifo")
            } else {
                stem
            };
            let arn = sns.topic(&name).await;
            if *written {
                let answer = sns
                    .call(
                        "SetTopicAttributes",
                        &[
                            ("TopicArn", &arn),
                            ("AttributeName", TRACING_CONFIG),
                            ("AttributeValue", holds),
                        ],
                    )
                    .await;
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: writing the mode expected 200, got {} / {}",
                    answer.status, answer.body
                );
            }

            // A re-create asking for the mode the topic reports is the idempotent one: the
            // same ARN comes back.
            let again = sns
                .call("CreateTopic", &re_create_params(&name, *is_fifo, holds))
                .await;
            assert_eq!(
                again.status, 200,
                "case {case:?}: a re-create asking for the mode the topic holds expected 200, \
                 got {} / {}",
                again.status, again.body
            );
            assert_eq!(
                again.element("TopicArn").as_deref(),
                Some(arn.as_str()),
                "case {case:?}: the idempotent re-create must answer the same ARN, got {}",
                again.body
            );

            // …and one asking for the other mode asks for a topic this one is not.
            let other = if *holds == ACTIVE { PASS_THROUGH } else { ACTIVE };
            let conflicting = sns
                .call("CreateTopic", &re_create_params(&name, *is_fifo, other))
                .await;
            assert_eq!(
                conflicting.status, 400,
                "case {case:?}: a re-create asking for {other} expected 400, got {} / {}",
                conflicting.status, conflicting.body
            );
            assert_eq!(
                conflicting.code(),
                INVALID_PARAMETER,
                "case {case:?}: expected {INVALID_PARAMETER}, got {}",
                conflicting.body
            );
            assert_eq!(
                conflicting.element("Message").as_deref(),
                Some(TOPIC_ALREADY_EXISTS),
                "case {case:?}: unexpected sentence, got {}",
                conflicting.body
            );
            let held = reported_mode(&sns, &case, &arn).await;
            assert_eq!(
                held.as_deref(),
                Some(*holds),
                "case {case:?}: the refused re-create must leave the mode as it was, got \
                 {held:?}"
            );
        }
    }
}

/// The `CreateTopic` form parameters of a re-create of `name` asking for the tracing mode
/// `value`, carrying the kind the topic was created under.
fn re_create_params<'a>(name: &'a str, is_fifo: bool, value: &'a str) -> Vec<(&'a str, &'a str)> {
    let mut params: Vec<(&str, &str)> = vec![("Name", name)];
    if is_fifo {
        params.push(("Attributes.entry.1.key", "FifoTopic"));
        params.push(("Attributes.entry.1.value", "true"));
    }
    params.push(("Attributes.entry.2.key", TRACING_CONFIG));
    params.push(("Attributes.entry.2.value", value));
    params
}
