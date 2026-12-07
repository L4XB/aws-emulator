// SPDX-License-Identifier: CC0-1.0

//! The PROTECTION a confirmation asks for with `AuthenticateOnUnsubscribe`, driven end to end
//! over the wire: what the protected subscription then reports, and what the self-service
//! unsubscribe link its notifications announce does for it.
//!
//! The RULE asserted here: a subscription whose confirmation asked that its unsubscribes be
//! authenticated — "disallows unauthenticated unsubscribes of the subscription. If the value of
//! this parameter is true and the request has an Amazon Web Services signature, then only the
//! topic owner and the subscription owner can unsubscribe the endpoint"
//! (`ConfirmSubscriptionInput$AuthenticateOnUnsubscribe` doc) — reports
//! `ConfirmationWasAuthenticated` `true` ("`true` if the subscription confirmation request was
//! authenticated", `GetSubscriptionAttributesResponse$Attributes` doc) and admits only an
//! authenticated requester's delete: the credential-less call the `UnsubscribeURL` of its own
//! delivered notification writes is REFUSED with the modelled `AuthorizationErrorException`
//! (HTTP 403, awsQuery code `AuthorizationError`), leaving the subscription listed under its own
//! ARN, still delivering, and POSTed no final cancellation; a subscription confirmed WITHOUT that
//! flag reports `false` and yields to that same credential-less visit, which is answered HTTP 200
//! with this API's own `UnsubscribeResponse` document, leaves the topic reporting the
//! subscription as deactivated, and POSTs exactly ONE `UnsubscribeConfirmation` to the endpoint
//! naming that topic. Either subscription is ended by the OWNER's own signed `Unsubscribe`, which
//! is the call the protection leaves as the only way to delete a protected subscription.
//!
//! The rows differ along what the rule generalises over: HOW the confirmation spelled the flag —
//! naming it neither way, both of the two words a flag takes, and a word in another case, since a
//! flag's value is a boolean carried as a string. Each row subscribes the SAME endpoint to a
//! topic of its own, so one capture queue holds every POST and the count of final cancellations
//! is read across every subscription of the endpoint: a POST made for a protected topic fails a
//! case just as a missing one does.
//!
//! The endpoint is served by another service of this same emulator — a Lambda function URL whose
//! handler records every request it was POSTed on an Amazon SQS queue
//! (`https_subscription_delivery::SINK_HANDLER`) — so every delivered document is read back from
//! outside the endpoint and every link is followed exactly as the client that was handed it dials
//! it (`sqs_subscription_delivery::anonymous_get`).
//!
//! `confirmation_token_identity.rs` spans what `ConfirmationWasAuthenticated` reports for every
//! way a subscription can be confirmed; `pushed_link_address_a_client_is_reached_on.rs` spans the
//! ADDRESS such a link names. What is asserted here is the protection differential itself, which
//! neither of those exercises.
//!
//! Nothing here waits a span out: every wait LOOKS for the POST or the listing it is about and
//! leaves the moment it is there.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::announced_link_address::listed;
use crate::https_subscription_delivery::{given_function_url, Recorded, SINK_HANDLER};
use crate::lambda_subscription_dead_letter::given_queue;
use crate::lambda_subscription_delivery::{
    emulator, fetch, given_function_running, publish, sns, Emulator,
};
use crate::pushed_link_address_a_client_is_reached_on::{member_of, root_element, Capture};
use crate::sqs_subscription_delivery::element;

/// The subscription protocol under test: the endpoint is a URL, POSTed to over HTTPS.
const HTTPS_PROTOCOL: &str = "https";

/// The kinds of document one subscription's endpoint is POSTed, as the `Type` member of each and
/// the `x-amz-sns-message-type` header name them.
const SUBSCRIPTION_CONFIRMATION: &str = "SubscriptionConfirmation";
const NOTIFICATION: &str = "Notification";
const UNSUBSCRIBE_CONFIRMATION: &str = "UnsubscribeConfirmation";

/// The XML namespace every answer of this API's own version carries, which is what a client
/// reading the answer to a followed link resolves its root element in.
const SNS_NAMESPACE: &str = "http://sns.amazonaws.com/doc/2010-03-31/";

/// The awsQuery error code the modelled `AuthorizationErrorException` is rendered under.
const AUTHORIZATION_ERROR: &str = "AuthorizationError";

/// The WHOLE sentence Amazon SNS refuses an unauthenticated unsubscribe of a protected
/// subscription with — fixed text with no variable part — stated here as the response words it
/// rather than read from the crate, so this suite pins the text and not just the constant.
const MAY_ONLY_BE_DELETED_BY_AN_AUTHORIZED_USER: &str =
    "This subscription may only be deleted by an authorized user.";

/// The subscription attribute reporting whether the request that confirmed the subscription was
/// an authenticated one.
const CONFIRMATION_WAS_AUTHENTICATED: &str = "ConfirmationWasAuthenticated";

/// The value a subscription LISTING carries in place of the ARN of a subscription a non-owner's
/// unsubscribe deactivated, which is what the topic reports after the endpoint's owner has
/// followed the link it was handed.
const DELETED_LISTED: &str = "Deleted";

/// How long a wait for the listing to report what a call did lasts before the case fails — the
/// span after which a wait reports that what it looked for never arrived, rather than a span
/// anything here waits out.
const SETTLE_DEADLINE: Duration = Duration::from_secs(180);

/// How often such a wait looks again.
const LOOK_INTERVAL: Duration = Duration::from_millis(25);

/// One row: how the confirmation of this row's subscription spells `AuthenticateOnUnsubscribe`,
/// and what that spelling makes of the subscription.
struct Row {
    case: &'static str,
    /// The value `ConfirmSubscription` is called with, or `None` where it names the flag neither
    /// way.
    asked: Option<&'static str>,
    /// What `ConfirmationWasAuthenticated` must then report.
    authenticated: &'static str,
    /// Whether the subscription is protected against a credential-less unsubscribe.
    protected: bool,
}

/// The rows: the flag named neither way, both of its two words, and one of them in another case —
/// a flag's value is a boolean carried as a string, so the word decides and its case does not.
const ROWS: &[Row] = &[
    Row {
        case: "a confirmation that named the flag neither way",
        asked: None,
        authenticated: "false",
        protected: false,
    },
    Row {
        case: "a confirmation that asked for authenticated unsubscribes",
        asked: Some("true"),
        authenticated: "true",
        protected: true,
    },
    Row {
        case: "a confirmation that declined them",
        asked: Some("false"),
        authenticated: "false",
        protected: false,
    },
    Row {
        case: "a confirmation that asked for them in another case",
        asked: Some("True"),
        authenticated: "true",
        protected: true,
    },
];

/// The `<Attributes>` map of a `GetSubscriptionAttributes` answer: each `<entry>`'s key paired
/// with its own value.
fn attribute_map(body: &str) -> HashMap<String, String> {
    let texts = |tag: &str| -> Vec<String> {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        body.split(&open)
            .skip(1)
            .filter_map(|rest| rest.split_once(close.as_str()))
            .map(|(text, _rest)| text.to_string())
            .collect()
    };
    texts("key").into_iter().zip(texts("value")).collect()
}

/// Wait until the endpoint has recorded `count` POSTs of `message_type` naming `topic`, and
/// answer them in the order they were recorded.
///
/// A COUNT rather than the first match, because one topic's endpoint is POSTed several
/// notifications over a row: the one that answers a publish is the one recorded after the POSTs
/// already in hand, so a phase asks for the count it expects by then and reads the last of them.
async fn until_posted_count(
    capture: &mut Capture,
    emulator: &Emulator,
    case: &str,
    message_type: &str,
    topic: &str,
    count: usize,
) -> Vec<Recorded> {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        capture.look(emulator).await;
        let posted = capture.posted(case, message_type, topic);
        if posted.len() >= count {
            return posted;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected {count} {message_type} POST(s) naming {topic:?}, got \
             {posted:?}"
        );
        ::tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Wait until the listing of `topic` reports exactly `expected`, which is the effect of the call
/// a phase just made, looked for as a client polling for it does.
async fn until_listed(emulator: &Emulator, case: &str, topic: &str, expected: &[&str]) {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = listed(emulator, topic).await;
        if reported == expected {
            return;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the listing of {topic:?} to report {expected:?}, got \
             {reported:?}"
        );
        ::tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// RULE: a subscription confirmed with `AuthenticateOnUnsubscribe` reports
/// `ConfirmationWasAuthenticated` true and refuses the credential-less call its own
/// `UnsubscribeURL` writes with HTTP 403 / `AuthorizationError` and that refusal's fixed sentence,
/// surviving it listed and delivering and drawing no final cancellation; one confirmed without it
/// reports false and is ended by that visit — answered 200 with this API's own
/// `UnsubscribeResponse` document, reported deactivated by its topic and POSTed exactly one
/// `UnsubscribeConfirmation` naming that topic. The owner's own signed `Unsubscribe` ends either.
#[tokio::test]
async fn only_an_authenticated_requester_may_end_a_protected_subscription() {
    let emulator = emulator();
    let (capture_url, _capture_arn) = given_queue(&emulator, "authenticated-unsubscribe").await;
    let function = "authenticated-unsubscribe-sink";
    given_function_running(
        &emulator,
        function,
        &SINK_HANDLER.replace("{queue_url}", &capture_url),
    )
    .await;
    let sink = given_function_url(&emulator, function).await;
    // ONE endpoint for every row, as a client subscribing one webhook to several topics has: the
    // POSTs of every subscription are recorded together, so the counts below span all of them.
    let path = "/take/protection";
    let endpoint = format!("{sink}{path}");
    let mut capture = Capture::new(&capture_url, path);

    // (the row, its topic, its subscription) for the rows whose subscription survived the visit,
    // kept for the owner's own signed delete below.
    let mut protected: Vec<(&Row, String, String)> = Vec::new();
    let mut yielded = 0usize;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let topic = element(
            &sns(
                &emulator,
                "CreateTopic",
                &[("Name", &format!("protection-{index}"))],
            )
            .await,
            "TopicArn",
        );
        let subscription = element(
            &sns(
                &emulator,
                "Subscribe",
                &[
                    ("TopicArn", &topic),
                    ("Protocol", HTTPS_PROTOCOL),
                    ("Endpoint", &endpoint),
                    ("ReturnSubscriptionArn", "true"),
                ],
            )
            .await,
            "SubscriptionArn",
        );

        // Confirmed the only way a subscription to a URL can be: with the token POSTed to its
        // endpoint, presented as this row spells the flag.
        let request = capture
            .until_posted(&emulator, case, SUBSCRIPTION_CONFIRMATION, &topic)
            .await;
        let token = member_of(case, &request.document(case), "Token");
        let mut confirming: Vec<(&str, &str)> =
            vec![("TopicArn", topic.as_str()), ("Token", token.as_str())];
        if let Some(asked) = row.asked {
            confirming.push(("AuthenticateOnUnsubscribe", asked));
        }
        let confirmed = sns(&emulator, "ConfirmSubscription", &confirming).await;
        assert_eq!(
            element(&confirmed, "SubscriptionArn"),
            subscription,
            "case {case:?}: the confirmation request's token must confirm {subscription:?}, got \
             {confirmed}"
        );

        // What the subscription REPORTS of that confirmation, which is the one place a client
        // reads whether the subscription is protected.
        let attributes = attribute_map(
            &sns(
                &emulator,
                "GetSubscriptionAttributes",
                &[("SubscriptionArn", &subscription)],
            )
            .await,
        );
        assert_eq!(
            attributes
                .get(CONFIRMATION_WAS_AUTHENTICATED)
                .map(String::as_str),
            Some(row.authenticated),
            "case {case:?}: expected {CONFIRMATION_WAS_AUTHENTICATED}={expected:?}, got \
             {attributes:?}",
            expected = row.authenticated
        );

        // The notification of a publish, and the self-service link it announces to the endpoint's
        // owner.
        let message = "the body whose notification announces the unsubscribe link";
        let message_id = publish(&emulator, &topic, &[("Message", message)]).await;
        let notification =
            until_posted_count(&mut capture, &emulator, case, NOTIFICATION, &topic, 1).await[0]
                .document(case);
        assert_eq!(
            (
                notification["MessageId"].as_str(),
                notification["Message"].as_str(),
            ),
            (Some(message_id.as_str()), Some(message)),
            "case {case:?}: expected the notification of {message_id:?}, got {notification}"
        );
        let unsubscribe_url = member_of(case, &notification, "UnsubscribeURL");
        assert!(
            unsubscribe_url.contains(&subscription),
            "case {case:?}: the link must write the call that ends {subscription:?}, got \
             {unsubscribe_url:?}"
        );

        // FOLLOWED as the endpoint's owner follows it: with no credential of any kind, which is
        // all that owner holds.
        let (status, answered) = fetch(&emulator, &unsubscribe_url).await;
        if row.protected {
            assert_eq!(
                (
                    status,
                    element(&answered, "Code").as_str(),
                    element(&answered, "Message").as_str(),
                ),
                (
                    403,
                    AUTHORIZATION_ERROR,
                    MAY_ONLY_BE_DELETED_BY_AN_AUTHORIZED_USER,
                ),
                "case {case:?}: following {unsubscribe_url:?} with no credential must be refused, \
                 got {status} / {answered}"
            );
            // A refused unsubscribe deletes nothing: the topic still lists the subscription under
            // its own ARN, and what is published next still reaches its endpoint.
            until_listed(&emulator, case, &topic, &[subscription.as_str()]).await;
            let survived = "the body after a refused unsubscribe";
            let message_id = publish(&emulator, &topic, &[("Message", survived)]).await;
            let delivered =
                until_posted_count(&mut capture, &emulator, case, NOTIFICATION, &topic, 2).await
                    [1]
                .document(case);
            assert_eq!(
                (
                    delivered["MessageId"].as_str(),
                    delivered["Message"].as_str(),
                ),
                (Some(message_id.as_str()), Some(survived)),
                "case {case:?}: a refused unsubscribe leaves the subscription delivering, so it \
                 must be POSTed the notification of {message_id:?}, got {delivered}"
            );
            protected.push((row, topic, subscription));
            continue;
        }

        assert_eq!(
            (status, root_element(&answered)),
            (200, format!("{{{SNS_NAMESPACE}}}UnsubscribeResponse")),
            "case {case:?}: following {unsubscribe_url:?} must answer this API's own unsubscribe \
             document, got {status} / {answered}"
        );
        // The subscription the visit ended is reported deactivated by its topic rather than under
        // its own ARN, and its endpoint is POSTed the final cancellation that can restore it.
        until_listed(&emulator, case, &topic, &[DELETED_LISTED]).await;
        let cancellation = capture
            .until_posted(&emulator, case, UNSUBSCRIBE_CONFIRMATION, &topic)
            .await;
        let document = cancellation.document(case);
        assert_eq!(
            (
                cancellation.header("x-amz-sns-message-type"),
                cancellation.header("x-amz-sns-topic-arn"),
                cancellation.header("x-amz-sns-subscription-arn"),
                document["TopicArn"].as_str(),
            ),
            (
                Some(UNSUBSCRIBE_CONFIRMATION),
                Some(topic.as_str()),
                Some(subscription.as_str()),
                Some(topic.as_str()),
            ),
            "case {case:?}: expected the cancellation to name that topic and subscription, got \
             {:?} with {document}",
            cancellation.headers
        );
        yielded += 1;
    }

    // Exactly ONE final cancellation per subscription that YIELDED to the visit, across every
    // subscription of this one endpoint: a protected topic's subscription draws none, so a POST
    // made for one fails here just as a missing one does.
    capture.look(&emulator).await;
    let every_cancellation = capture.of_type("every row", UNSUBSCRIBE_CONFIRMATION);
    assert_eq!(
        every_cancellation.len(),
        yielded,
        "expected one {UNSUBSCRIBE_CONFIRMATION} POST per subscription the credential-less visit \
         ended ({yielded}), got {every_cancellation:?}"
    );

    // And the call the protection leaves: the OWNER's own signed `Unsubscribe` ends the protected
    // subscription, after which its topic lists nothing at all — the owner asked for this, so no
    // cancellation is POSTed for it either.
    for (row, topic, subscription) in &protected {
        let case = row.case;
        sns(
            &emulator,
            "Unsubscribe",
            &[("SubscriptionArn", subscription)],
        )
        .await;
        until_listed(&emulator, case, topic, &[]).await;
    }
    capture.look(&emulator).await;
    let after_the_owners_calls = capture.of_type("every row", UNSUBSCRIBE_CONFIRMATION);
    assert_eq!(
        after_the_owners_calls.len(),
        yielded,
        "expected the owner's own signed deletes to POST no {UNSUBSCRIBE_CONFIRMATION}, got \
         {after_the_owners_calls:?}"
    );
}
