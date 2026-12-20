// SPDX-License-Identifier: CC0-1.0

//! WHICH INPUT MEMBER a refused topic-attribute value is reported under, driven end-to-end
//! over the awsQuery wire.
//!
//! The rule asserted here: the sentence Amazon SNS words for a refused topic-attribute value is
//! reported under the member the write arrived in — a value carried in the `Attributes` MAP of
//! `CreateTopic` is framed `Invalid parameter: Attributes Reason: <the sentence>`, telling the
//! caller which member of its request holds the value at fault, while the same condition reached
//! by naming the attribute to `SetTopicAttributes` carries no such frame, the name being the
//! whole input. Whether that sentence NAMES the attribute does not decide it: the frame says
//! where the value came from, which the sentence says either way — bar the one refusal the
//! attribute stage does not make at all, a `Policy` document the POLICY READER could not read,
//! which that reader states ahead of anything about the request's shape and so reads the same
//! through either member. Either way the refusal is
//! `400 InvalidParameter`, no topic is created for the refused `CreateTopic`, and the attribute
//! the topic already holds is left as it was.
//!
//! The rows differ along what the rule generalises over: the ATTRIBUTE refused (a length, a
//! numeric range, a closed value set, a document grammar, a percentage), the SHAPE of the
//! sentence SNS words for it (the attribute's name alone, with no reason clause at all; the
//! attribute and the range it left; a sentence naming no attribute), which end of a range the
//! value breaks and how (below the floor, past the ceiling, no number at all) — each beside a
//! value of the same attribute both calls accept.

use super::topics_subscriptions_publish::{attribute_map, Sns};

/// The attributes this suite refuses values of.
const DISPLAY_NAME: &str = "DisplayName";
const MAXIMUM_MESSAGE_SIZE: &str = "MaximumMessageSize";
const TRACING_CONFIG: &str = "TracingConfig";
const SIGNATURE_VERSION: &str = "SignatureVersion";
const POLICY: &str = "Policy";
const SAMPLE_RATE: &str = "SQSSuccessFeedbackSampleRate";

/// An access policy both write paths accept, so the refused document below is the
/// refusal's doing and not an attribute neither call writes.
const ACCEPTED_POLICY: &str = r#"{"Version":"2008-10-17","Statement":[{"Sid":"member-frame","Effect":"Allow","Principal":{"AWS":"*"},"Action":"SNS:Publish","Resource":"*"}]}"#;

/// The member `CreateTopic` carries a whole attribute map in, which its refusals name.
const ATTRIBUTES_MEMBER: &str = "Attributes";

/// One row: the attribute, a value it refuses, the SENTENCE SNS words for that condition, and a
/// value of the same attribute both write paths accept.
struct Row {
    case: &'static str,
    attribute: &'static str,
    refused: String,
    sentence: String,
    accepted: &'static str,
    /// Whether the `Attributes` MAP frames this sentence: it frames every refusal of an
    /// attribute VALUE's own domain, and none of a document the policy reader could not read at
    /// all.
    framed: bool,
}

/// The rows, in the order the test drives them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The sentence SNS words for this condition is the ATTRIBUTE'S OWN NAME: it states
            // no reason clause at all, and is framed exactly like the sentences that do.
            case: "a display name one character past its bound",
            attribute: DISPLAY_NAME,
            refused: "d".repeat(101),
            sentence: DISPLAY_NAME.to_string(),
            accepted: "retail operations",
            framed: true,
        },
        Row {
            case: "a display name far past its bound",
            attribute: DISPLAY_NAME,
            refused: "d".repeat(400),
            sentence: DISPLAY_NAME.to_string(),
            accepted: "d",
            framed: true,
        },
        Row {
            // A sentence that names the attribute AND the range it left.
            case: "a maximum message size one byte below its floor",
            attribute: MAXIMUM_MESSAGE_SIZE,
            refused: "1023".to_string(),
            sentence: format!(
                "{MAXIMUM_MESSAGE_SIZE}: 1023 is not an integer between 1024 and 1048576 bytes"
            ),
            accepted: "1024",
            framed: true,
        },
        Row {
            case: "a maximum message size one byte past its ceiling",
            attribute: MAXIMUM_MESSAGE_SIZE,
            refused: "1048577".to_string(),
            sentence: format!(
                "{MAXIMUM_MESSAGE_SIZE}: 1048577 is not an integer between 1024 and 1048576 \
                 bytes"
            ),
            accepted: "262144",
            framed: true,
        },
        Row {
            case: "a maximum message size that is no number",
            attribute: MAXIMUM_MESSAGE_SIZE,
            refused: "many".to_string(),
            sentence: format!(
                "{MAXIMUM_MESSAGE_SIZE}: many is not an integer between 1024 and 1048576 bytes"
            ),
            accepted: "2048",
            framed: true,
        },
        Row {
            // A sentence that names NO attribute: the condition as SNS states it.
            case: "a tracing mode SNS does not define",
            attribute: TRACING_CONFIG,
            refused: "Sampled".to_string(),
            sentence: "Invalid tracing config value: Sampled".to_string(),
            accepted: "Active",
            framed: true,
        },
        Row {
            // Another closed value set, whose sentence names the attribute and the values
            // it takes — framed by the member exactly as the sentences above are.
            case: "a signature version SNS does not publish",
            attribute: SIGNATURE_VERSION,
            refused: "3".to_string(),
            sentence: format!("{SIGNATURE_VERSION}: Invalid value '[3]'. Must be 1 or 2."),
            accepted: "2",
            framed: true,
        },
        Row {
            // A document GRAMMAR: the sentence SNS states for a value it cannot read as a
            // policy document at all.
            case: "an access policy that is no policy document",
            attribute: POLICY,
            refused: "[]".to_string(),
            sentence: format!("{POLICY} Error: null"),
            accepted: ACCEPTED_POLICY,
            framed: false,
        },
        Row {
            // A percentage, whose sentence names the attribute, the value and the range.
            case: "a delivery-status sample rate past its ceiling",
            attribute: SAMPLE_RATE,
            refused: "101".to_string(),
            sentence: format!(
                "{SAMPLE_RATE}: 101 value provided is not an integer between 0-100"
            ),
            accepted: "50",
            framed: true,
        },
    ]
}

/// Every row: the same condition is reported under the `Attributes` map for a create and under
/// the attribute's own name for a write, and neither refusal leaves anything behind.
#[tokio::test]
async fn a_refused_attribute_value_is_reported_under_the_member_it_arrived_in() {
    let sns = Sns::new();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;

        // The write path that carries the attribute BY NAME: the sentence stands unframed.
        let topic = sns.topic(&format!("member-frame-{index:02}")).await;
        let held = attribute_map(&sns.call("GetTopicAttributes", &[("TopicArn", &topic)]).await);
        let named = sns
            .call(
                "SetTopicAttributes",
                &[
                    ("TopicArn", &topic),
                    ("AttributeName", row.attribute),
                    ("AttributeValue", &row.refused),
                ],
            )
            .await;
        assert_eq!(
            named.status, 400,
            "case {case:?}: SetTopicAttributes must refuse the value, got {} / {}",
            named.status, named.body
        );
        assert_eq!(
            named.code(),
            "InvalidParameter",
            "case {case:?}: expected the InvalidParameter code, got {}",
            named.body
        );
        assert_eq!(
            named.element("Message").as_deref(),
            Some(format!("Invalid parameter: {}", row.sentence).as_str()),
            "case {case:?}: expected the sentence under no member frame, got {}",
            named.body
        );
        let after = attribute_map(&sns.call("GetTopicAttributes", &[("TopicArn", &topic)]).await);
        assert_eq!(
            after.get(row.attribute),
            held.get(row.attribute),
            "case {case:?}: a refused write must leave the attribute as it was, got {after:?}"
        );

        // The write path that carries it in the `Attributes` MAP: the same sentence, framed by
        // that member — bar the refusal the attribute stage does not make, which reads the same
        // through either member.
        let fresh = format!("member-frame-created-{index:02}");
        let created = sns
            .call(
                "CreateTopic",
                &[
                    ("Name", &fresh),
                    ("Attributes.entry.1.key", row.attribute),
                    ("Attributes.entry.1.value", &row.refused),
                ],
            )
            .await;
        assert_eq!(
            created.status, 400,
            "case {case:?}: CreateTopic must refuse the same value, got {} / {}",
            created.status, created.body
        );
        assert_eq!(
            created.code(),
            "InvalidParameter",
            "case {case:?}: expected the InvalidParameter code, got {}",
            created.body
        );
        let expected_frame = if row.framed {
            format!(
                "Invalid parameter: {ATTRIBUTES_MEMBER} Reason: {}",
                row.sentence
            )
        } else {
            format!("Invalid parameter: {}", row.sentence)
        };
        assert_eq!(
            created.element("Message").as_deref(),
            Some(expected_frame.as_str()),
            "case {case:?}: expected {expected_frame:?}, got {}",
            created.body
        );
        let listed = sns.call("ListTopics", &[]).await;
        assert!(
            !listed
                .elements("TopicArn")
                .iter()
                .any(|arn| arn.ends_with(&format!(":{fresh}"))),
            "case {case:?}: the refused CreateTopic must create no topic, got {}",
            listed.body
        );

        // ...and a value the attribute accepts is taken by BOTH paths, so what the rows above
        // measure is the refusal's wording and not an attribute neither call would write.
        let accepted = sns
            .call(
                "SetTopicAttributes",
                &[
                    ("TopicArn", &topic),
                    ("AttributeName", row.attribute),
                    ("AttributeValue", row.accepted),
                ],
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: the accepted value expected 200, got {} / {}",
            accepted.status, accepted.body
        );
        let accepting_create = sns
            .call(
                "CreateTopic",
                &[
                    ("Name", &format!("member-frame-accepted-{index:02}")),
                    ("Attributes.entry.1.key", row.attribute),
                    ("Attributes.entry.1.value", row.accepted),
                ],
            )
            .await;
        assert_eq!(
            accepting_create.status, 200,
            "case {case:?}: CreateTopic must take the accepted value, got {} / {}",
            accepting_create.status, accepting_create.body
        );
    }
}
