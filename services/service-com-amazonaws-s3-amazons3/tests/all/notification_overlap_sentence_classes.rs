// SPDX-License-Identifier: CC0-1.0

//! WHICH sentence S3 refuses a notification configuration whose rules collide with — and what
//! a bucket may fan out.
//!
//! The rule under test: **two of the rules a `NotificationConfiguration` describes collide
//! when both are notified of one event AND their key filters admit a common key, and WHICH
//! field the refusal is about follows from whether those filters are part of it.** Where
//! either rule restricts the keys it matches, what the caller has to change is the rules
//! themselves — "Configuration is ambiguously defined. Cannot have overlapping suffixes in two
//! rules if the prefixes are overlapping for the same event type" — and the refusal names the
//! `FilterRule`. Where NEITHER restricts them, there is no rule to narrow: the two
//! configurations simply share an event type over the whole bucket, which is what
//! "Configurations overlap. Configurations on the same bucket cannot share a common event
//! type" states, and that refusal names the `Event` values they overlap in.
//!
//! What a bucket may therefore still do is FAN OUT: configurations that are notified of
//! different events are all kept, however they filter and whichever destination each publishes
//! to, which is what lets one prefix be split by event type across two destinations.
//!
//! The rows span what the rule generalises over: whether either configuration carries a key
//! filter (neither, both, one of them, and one configuration whose own `Events` list overlaps
//! itself), whether the two name the same event value or a type's wildcard beside one of its
//! events, and which destination each publishes to (two queues, a queue and a topic).
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire document and the configuration a later read reports.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::object_and_tagging_roundtrip::text;

/// The XML namespace a client's S3 payload carries.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The destinations the configurations below publish to, in this emulator's account.
const QUEUE_ARN: &str = "arn:aws:sqs:us-east-1:123456789012:object-events-one";
const SECOND_QUEUE_ARN: &str = "arn:aws:sqs:us-east-1:123456789012:object-events-two";
const TOPIC_ARN: &str = "arn:aws:sns:us-east-1:123456789012:object-events";

/// The code both refusals carry, and the status they are rendered with.
const INVALID_ARGUMENT: &str = "InvalidArgument";
const INVALID_ARGUMENT_STATUS: u16 = 400;

/// The fixed sentence of each class, and the `<ArgumentName>` each names.
const AMBIGUOUS: &str = "Configuration is ambiguously defined. Cannot have overlapping \
                         suffixes in two rules if the prefixes are overlapping for the same \
                         event type.";
const OVERLAPPING_EVENTS: &str = "Configurations overlap. Configurations on the same bucket \
                                  cannot share a common event type.";
const FILTER_RULE_ARGUMENT: &str = "FilterRule";
const EVENT_ARGUMENT: &str = "Event";

/// One configuration of a document: which element carries it, the destination reference, the
/// events it is notified of and the key-name filter rules it carries.
struct Configuration {
    element: &'static str,
    member: &'static str,
    reference: &'static str,
    events: Vec<&'static str>,
    filter_rules: Vec<(&'static str, &'static str)>,
}

impl Configuration {
    /// A queue configuration of the first queue.
    fn queue(events: &[&'static str]) -> Self {
        Self {
            element: "QueueConfiguration",
            member: "Queue",
            reference: QUEUE_ARN,
            events: events.to_vec(),
            filter_rules: Vec::new(),
        }
    }

    /// A queue configuration of the SECOND queue, so a pair can name two destinations of one
    /// kind.
    fn second_queue(events: &[&'static str]) -> Self {
        Self {
            reference: SECOND_QUEUE_ARN,
            ..Self::queue(events)
        }
    }

    /// A topic configuration, so a pair can name destinations of two kinds.
    fn topic(events: &[&'static str]) -> Self {
        Self {
            element: "TopicConfiguration",
            member: "Topic",
            reference: TOPIC_ARN,
            events: events.to_vec(),
            filter_rules: Vec::new(),
        }
    }

    fn filtering(mut self, rules: &[(&'static str, &'static str)]) -> Self {
        self.filter_rules = rules.to_vec();
        self
    }

    /// This configuration as the XML element a client sends.
    fn xml(&self) -> String {
        let mut body = format!("<{}><{}>{}</{}>", self.element, self.member, self.reference, self.member);
        for event in &self.events {
            body.push_str(&format!("<Event>{event}</Event>"));
        }
        if !self.filter_rules.is_empty() {
            body.push_str("<Filter><S3Key>");
            for (name, value) in &self.filter_rules {
                body.push_str(&format!(
                    "<FilterRule><Name>{name}</Name><Value>{value}</Value></FilterRule>"
                ));
            }
            body.push_str("</S3Key></Filter>");
        }
        body.push_str(&format!("</{}>", self.element));
        body
    }
}

/// `PUT /<bucket>?notification` carrying `configurations`.
async fn put_notification(
    router: &MultiServiceRouter,
    bucket: &str,
    configurations: &[Configuration],
) -> Answer {
    let mut body = format!("<NotificationConfiguration xmlns=\"{XMLNS}\">");
    for configuration in configurations {
        body.push_str(&configuration.xml());
    }
    body.push_str("</NotificationConfiguration>");
    send(
        router,
        "PUT",
        &format!("/{bucket}?notification"),
        &[],
        &body,
    )
    .await
}

/// `GET /<bucket>?notification` — what the bucket carries afterwards.
async fn get_notification(router: &MultiServiceRouter, bucket: &str) -> Answer {
    send(router, "GET", &format!("/{bucket}?notification"), &[], "").await
}

/// What a row expects of the document: it is stored, or refused with one of the two sentences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    Stored,
    /// The filters are part of the collision, so the refusal is about the rules.
    AmbiguousFilters,
    /// Nothing narrows a key, so the refusal is about the event type the two share.
    SharedEventType,
}

/// RULE: which sentence a colliding document is refused with follows from whether the key
/// filters are part of the collision; a document whose rules cannot collide is stored.
#[tokio::test]
async fn a_colliding_notification_document_is_refused_about_the_field_the_collision_is_in() {
    let router = router();
    let rows: Vec<(&str, Vec<Configuration>, Expected)> = vec![
        (
            // Neither configuration narrows a key, so the two share the event type outright —
            // and a queue beside a topic is no more distinguishable than two queues are.
            "one event to a queue and a topic, neither filtering",
            vec![
                Configuration::queue(&["s3:ObjectCreated:Put"]),
                Configuration::topic(&["s3:ObjectCreated:Put"]),
            ],
            Expected::SharedEventType,
        ),
        (
            "one event to two queues, neither filtering",
            vec![
                Configuration::queue(&["s3:ObjectRemoved:Delete"]),
                Configuration::second_queue(&["s3:ObjectRemoved:Delete"]),
            ],
            Expected::SharedEventType,
        ),
        (
            // A type's wildcard beside one event of that type, neither filtering: the two are
            // notified of one event and nothing narrows a key.
            "a wildcard and an event of its type, neither filtering",
            vec![
                Configuration::queue(&["s3:ObjectTagging:*"]),
                Configuration::topic(&["s3:ObjectTagging:Put"]),
            ],
            Expected::SharedEventType,
        ),
        (
            // The same pair under ONE prefix: the filters are part of the collision, so the
            // rules are what the caller has to change.
            "nested event types under one prefix",
            vec![
                Configuration::queue(&["s3:ObjectCreated:*"]).filtering(&[("prefix", "incoming/")]),
                Configuration::topic(&["s3:ObjectCreated:Put"])
                    .filtering(&[("prefix", "incoming/")]),
            ],
            Expected::AmbiguousFilters,
        ),
        (
            "one event over nested prefixes",
            vec![
                Configuration::queue(&["s3:ObjectCreated:Put"]).filtering(&[("prefix", "a/")]),
                Configuration::second_queue(&["s3:ObjectCreated:Put"])
                    .filtering(&[("prefix", "a/deep/")]),
            ],
            Expected::AmbiguousFilters,
        ),
        (
            // ONE side filters and the other does not: the one that does admits a subset of
            // the keys the other admits, so they still collide — and a rule is there to
            // change.
            "one event where only one side filters",
            vec![
                Configuration::queue(&["s3:ObjectRestore:Post"]).filtering(&[("suffix", ".csv")]),
                Configuration::topic(&["s3:ObjectRestore:Post"]),
            ],
            Expected::AmbiguousFilters,
        ),
        (
            // ONE configuration whose own `Events` list overlaps itself, under a filter: both
            // entries carry that filter, so nothing tells the two rules apart.
            "one filtering configuration naming a wildcard and an event of its type",
            vec![Configuration::queue(&["s3:ObjectCreated:*", "s3:ObjectCreated:Put"])
                .filtering(&[("prefix", "self/")])],
            Expected::AmbiguousFilters,
        ),
        (
            // ...and the same list with no filter at all: there is no rule to narrow.
            "one unfiltered configuration naming a wildcard and an event of its type",
            vec![Configuration::queue(&[
                "s3:ObjectCreated:*",
                "s3:ObjectCreated:Put",
            ])],
            Expected::SharedEventType,
        ),
        (
            // The FAN-OUT a bucket may have: one prefix split by event type, each event
            // routed to a destination of its own.
            "one prefix split by event type across two destinations",
            vec![
                Configuration::queue(&["s3:ObjectCreated:Put"]).filtering(&[("prefix", "data/")]),
                Configuration::topic(&["s3:ObjectRemoved:Delete"])
                    .filtering(&[("prefix", "data/")]),
            ],
            Expected::Stored,
        ),
        (
            "two different events of one type, neither filtering",
            vec![
                Configuration::queue(&["s3:ObjectRemoved:Delete"]),
                Configuration::topic(&["s3:ObjectRemoved:DeleteMarkerCreated"]),
            ],
            Expected::Stored,
        ),
        (
            "one event over disjoint prefixes",
            vec![
                Configuration::queue(&["s3:ObjectCreated:Put"]).filtering(&[("prefix", "one/")]),
                Configuration::topic(&["s3:ObjectCreated:Put"]).filtering(&[("prefix", "two/")]),
            ],
            Expected::Stored,
        ),
    ];

    for (index, (case, configurations, expected)) in rows.into_iter().enumerate() {
        let bucket = format!("overlap-sentence-{index}");
        let created = create_bucket(&router, &bucket, None, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the bucket must exist, got {} with body {:?}",
            created.status,
            text(&created)
        );

        let answer = put_notification(&router, &bucket, &configurations).await;
        let (sentence, argument) = match expected {
            Expected::Stored => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: the document must be applied as given, got {} with body {:?}",
                    answer.status,
                    text(&answer)
                );
                // Every event the document named is reported back, so the fan-out really is
                // stored rather than silently narrowed.
                let read = get_notification(&router, &bucket).await;
                let events = read.elements("Event");
                for configuration in &configurations {
                    for event in &configuration.events {
                        assert!(
                            events.contains(&(*event).to_string()),
                            "case {case:?}: the stored configuration must report {event:?}, got \
                             {events:?}"
                        );
                    }
                }
                continue;
            }
            Expected::AmbiguousFilters => (AMBIGUOUS, FILTER_RULE_ARGUMENT),
            Expected::SharedEventType => (OVERLAPPING_EVENTS, EVENT_ARGUMENT),
        };
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (
                INVALID_ARGUMENT_STATUS,
                INVALID_ARGUMENT.to_string(),
                sentence.to_string()
            ),
            "case {case:?}: expected the refusal of that class, got {:?} with body {:?}",
            (answer.status, answer.error_code(), answer.error_message()),
            text(&answer)
        );
        assert_eq!(
            answer.element("ArgumentName").as_deref(),
            Some(argument),
            "case {case:?}: expected the refusal to name the {argument:?} argument, got body \
             {:?}",
            text(&answer)
        );
        // "Amazon S3 will not add the configuration to your bucket": the refused document
        // left the bucket with none.
        let read = get_notification(&router, &bucket).await;
        assert!(
            read.elements("Event").is_empty(),
            "case {case:?}: a refused document must store nothing, got body {:?}",
            text(&read)
        );
    }
}
