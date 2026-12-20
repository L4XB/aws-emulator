// SPDX-License-Identifier: CC0-1.0

//! What SNS answers a topic access `Policy` it cannot READ as a policy document at all,
//! driven end-to-end over the awsQuery wire.
//!
//! The RULE asserted here: **a `Policy` the policy reader could not read is refused by that
//! reader — `400 InvalidParameter` with `Invalid parameter: Policy Error: null`, the attribute
//! and the parse that failed and nothing else — whichever member of whichever call carried the
//! document, so the sentence carries no `Attributes` member frame even where the document
//! arrived in `CreateTopic`'s `Attributes` MAP.** The frame belongs to the refusals the
//! ATTRIBUTE stage makes about a value's own domain, which a document that parses is still held
//! to; a document the reader never read reaches no such stage.
//!
//! The rows differ along what the rule generalises over: WHAT the document is that is not a
//! policy (a JSON array, a bare scalar, a quoted string, the JSON null literal, and text that
//! is no JSON at all) and WHICH call carried it — the `Attributes` map of a create and the
//! `AttributeName`/`AttributeValue` pair of a write. The other side of the rule is asserted
//! too: a document that DOES parse and breaks a rule the service states keeps the member frame,
//! so the frameless sentence is not a blanket answer for the attribute.

use super::topics_subscriptions_publish::{attribute_map, Answer, Sns};

/// The status and awsQuery code every refusal here carries
/// (`smithy_query(query="operation",operation="CreateTopic,SetTopicAttributes")` declares
/// `InvalidParameterException`, HTTP 400, on both).
const REFUSAL_STATUS: u16 = 400;
const REFUSAL_CODE: &str = "InvalidParameter";

/// The whole sentence the policy reader states for a document it could not read, as a client
/// reads it — written out here rather than taken from the crate, so this suite pins SNS's
/// wording and not the implementation's.
const UNREADABLE_POLICY_SENTENCE: &str = "Invalid parameter: Policy Error: null";

/// The frame the ATTRIBUTE stage reports a refusal of a value's own domain under, when the
/// value arrived in an `Attributes` MAP.
const MAP_FRAME: &str = "Invalid parameter: Attributes Reason: ";

/// The documents that are no policy document at all: each parses to something that is not a
/// policy, or does not parse as JSON.
const UNREADABLE: &[(&str, &str)] = &[
    ("a JSON array", "[]"),
    ("a JSON array of statements with no document around them", r#"[{"Effect":"Allow"}]"#),
    ("a bare number", "7"),
    ("a quoted string", r#""not-a-policy""#),
    ("the JSON null literal", "null"),
    ("text that is no JSON at all", "{not json"),
];

/// Assert `answer` is the refusal, stating `message` and nothing else.
fn assert_refused(case: &str, answer: &Answer, message: &str) {
    assert_eq!(
        answer.status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {} with {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.code(),
        REFUSAL_CODE,
        "case {case:?}: expected {REFUSAL_CODE}, got {}",
        answer.body
    );
    assert_eq!(
        answer.element("Message").unwrap_or_default(),
        message,
        "case {case:?}: expected {message:?}, got {}",
        answer.body
    );
}

/// RULE: a `Policy` the reader could not read is refused with the reader's own frameless
/// sentence through either call, and nothing is written.
#[tokio::test]
async fn an_unreadable_policy_is_refused_without_the_member_frame() {
    let sns = Sns::new();
    let topic = sns.topic("policy-parse").await;
    let held_before = attribute_map(&sns.call("GetTopicAttributes", &[("TopicArn", &topic)]).await)
        .get("Policy")
        .cloned();

    for (index, (case, document)) in UNREADABLE.iter().enumerate() {
        // The named pair of a write: the attribute is the whole input.
        let answer = sns
            .call(
                "SetTopicAttributes",
                &[
                    ("TopicArn", &topic),
                    ("AttributeName", "Policy"),
                    ("AttributeValue", document),
                ],
            )
            .await;
        assert_refused(
            &format!("{case} through SetTopicAttributes"),
            &answer,
            UNREADABLE_POLICY_SENTENCE,
        );

        // ...and the `Attributes` MAP of a create, which frames no refusal of this class.
        let name = format!("policy-parse-created-{index:02}");
        let created = sns
            .call(
                "CreateTopic",
                &[
                    ("Name", &name),
                    ("Attributes.entry.1.key", "Policy"),
                    ("Attributes.entry.1.value", document),
                ],
            )
            .await;
        assert_refused(
            &format!("{case} through CreateTopic"),
            &created,
            UNREADABLE_POLICY_SENTENCE,
        );
        assert!(
            !created
                .element("Message")
                .unwrap_or_default()
                .starts_with(MAP_FRAME),
            "case {case:?}: the policy reader's sentence carries no member frame, got {}",
            created.body
        );

        // A refused write changes nothing, and a refused create leaves no topic.
        let held_after =
            attribute_map(&sns.call("GetTopicAttributes", &[("TopicArn", &topic)]).await)
                .get("Policy")
                .cloned();
        assert_eq!(
            held_after, held_before,
            "case {case:?}: a refused write must leave the policy as it was"
        );
        let listed = sns.call("ListTopics", &[]).await;
        assert!(
            !listed
                .elements("TopicArn")
                .iter()
                .any(|arn| arn.ends_with(&format!(":{name}"))),
            "case {case:?}: the refused create must create no topic, got {}",
            listed.body
        );
    }
}

/// RULE, the other side: a document that the reader DOES read and this service then refuses for
/// a rule of its own is framed by the member it arrived in, so the frameless sentence above is
/// not a blanket answer for the `Policy` attribute.
#[tokio::test]
async fn a_readable_policy_refused_for_a_stated_rule_keeps_the_member_frame() {
    let sns = Sns::new();
    let topic = sns.topic("policy-parse-framed").await;
    // Two statements sharing one `Sid`: a document that parses, and that SNS refuses because
    // each statement has to be addressable as itself.
    let document = format!(
        r#"{{"Version":"2008-10-17","Id":"framed","Statement":[{}]}}"#,
        [0, 1]
            .map(|_| format!(
                r#"{{"Sid":"same","Effect":"Allow","Principal":{{"AWS":"000000000000"}},"Action":"SNS:Publish","Resource":"{topic}"}}"#
            ))
            .join(",")
    );

    let case = "two statements sharing one Sid, through CreateTopic";
    let created = sns
        .call(
            "CreateTopic",
            &[
                ("Name", "policy-parse-framed-created"),
                ("Attributes.entry.1.key", "Policy"),
                ("Attributes.entry.1.value", &document),
            ],
        )
        .await;
    assert_eq!(
        created.status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {} with {}",
        created.status, created.body
    );
    let message = created.element("Message").unwrap_or_default();
    assert!(
        message.starts_with(MAP_FRAME),
        "case {case:?}: expected the member frame {MAP_FRAME:?}, got {message:?}"
    );
    assert_ne!(
        message, UNREADABLE_POLICY_SENTENCE,
        "case {case:?}: a document that parses is not refused as one that could not be read"
    );
}
