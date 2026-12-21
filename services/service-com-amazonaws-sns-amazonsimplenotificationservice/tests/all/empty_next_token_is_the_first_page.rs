// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for a pagination token of NO CHARACTERS, driven over the wire through the
//! router the emulator serves in production.
//!
//! The RULE asserted here: a `NextToken` carries the cursor of the page to serve, and an empty
//! one carries no cursor at all — so a listing reads it as the request having named none and
//! answers its FIRST page, exactly as the same call with no token at all does. That is what a
//! caller threading a possibly-empty cursor through its own paging loop sends on its first
//! call. Smithy: every listing below binds its token through `@paginated`
//! (`smithy_query(query="operation", operation="ListTopics")` and the same on the other
//! listings), which carries no page cursor when it carries no characters.
//!
//! The rows differ along what the rule generalises over: WHICH listing the token arrives at
//! — the topic, subscription, per-topic subscription, platform-application and opted-out-number
//! listings, which between them cover both token spellings this service mints and both of its
//! continuation policies — and whether the account holds nothing, one record or more than one.
//!
//! The control rows keep the refusal itself asserted: a token that has characters and is not
//! one the listing minted (a blank one included) is still bad input.

use super::topics_subscriptions_publish::{Answer, Sns};

/// The member every one of these listings carries its pagination token in.
const MEMBER: &str = "NextToken";

/// The code SNS names a refusal of a parameter by.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// One listing of the table: the action, the parameters it needs besides the token, the MEMBER
/// it carries its token in — the notification plane's listings name it `NextToken`, while
/// `ListPhoneNumbersOptedOut` names it `nextToken`
/// (`smithy_query(query="operation", operation="ListPhoneNumbersOptedOut")`) — and the element
/// its page reports one record per.
type Listing<'a> = (&'a str, Vec<(&'a str, &'a str)>, &'a str, &'a str);

/// The listings an empty token is read by, with the parameters each needs.
fn listings(topic: &str) -> Vec<Listing<'_>> {
    vec![
        ("ListTopics", Vec::new(), MEMBER, "TopicArn"),
        ("ListSubscriptions", Vec::new(), MEMBER, "SubscriptionArn"),
        (
            "ListSubscriptionsByTopic",
            vec![("TopicArn", topic)],
            MEMBER,
            "SubscriptionArn",
        ),
        (
            "ListPlatformApplications",
            Vec::new(),
            MEMBER,
            "PlatformApplicationArn",
        ),
        (
            "ListPhoneNumbersOptedOut",
            Vec::new(),
            "nextToken",
            "member",
        ),
    ]
}

/// Call `action` with the parameters it needs and, where `token` is `Some`, that token in the
/// member `member`.
async fn list(
    sns: &Sns,
    action: &str,
    extra: &[(&str, &str)],
    member: &str,
    token: Option<&str>,
) -> Answer {
    let mut params = extra.to_vec();
    if let Some(token) = token {
        params.push((member, token));
    }
    sns.call(action, &params).await
}

/// An empty `NextToken` names no page, so every listing answers the first page — the same page
/// the call with no token at all answers.
#[tokio::test]
async fn an_empty_next_token_is_read_as_the_first_page() {
    let sns = Sns::new();
    let topic = sns.topic("empty-token-topic").await;

    // Three states of the account, so the rule is asserted over an empty listing as well as
    // over listings holding records: nothing beyond the topic, one subscription, and two.
    for (case, endpoints) in [
        ("no subscription", 0usize),
        ("one subscription", 1),
        ("two subscriptions", 2),
    ] {
        for at in 0..endpoints {
            let endpoint = format!("arn:aws:sqs:us-east-1:000000000000:empty-token-{at}");
            let subscribed = sns
                .call(
                    "Subscribe",
                    &[
                        ("TopicArn", &topic),
                        ("Protocol", "sqs"),
                        ("Endpoint", &endpoint),
                    ],
                )
                .await;
            assert_eq!(
                subscribed.status, 200,
                "case {case:?}: Subscribe expected 200, got {} / {}",
                subscribed.status, subscribed.body
            );
        }

        for (action, extra, member, element) in listings(&topic) {
            let absent = list(&sns, action, &extra, member, None).await;
            assert_eq!(
                absent.status, 200,
                "case {case:?} / {action} with no token: expected 200, got {} / {}",
                absent.status, absent.body
            );
            let empty = list(&sns, action, &extra, member, Some("")).await;
            assert_eq!(
                empty.status, 200,
                "case {case:?} / {action} with an empty token: expected 200, got {} / {}",
                empty.status, empty.body
            );
            assert_eq!(
                empty.elements(element),
                absent.elements(element),
                "case {case:?} / {action}: an empty token must answer the first page, got {}",
                empty.body
            );
        }
    }
}

/// The CONTROL: a token that carries characters and is not one the listing minted is still bad
/// input, so the empty token is read as "no cursor" and not as "any cursor is fine".
#[tokio::test]
async fn a_token_with_characters_that_no_listing_minted_is_still_refused() {
    let sns = Sns::new();
    let topic = sns.topic("unminted-token-topic").await;

    // The forms a token that no listing minted takes: not a position at all, a blank one (which
    // HAS a character), a respelling of a position, and a negative one.
    for token in ["bogus", " ", "000", "-1"] {
        for (action, extra, member, _) in listings(&topic) {
            let answer = list(&sns, action, &extra, member, Some(token)).await;
            assert_eq!(
                answer.status, 400,
                "case {action} / {token:?}: expected 400, got {} / {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.code(),
                INVALID_PARAMETER,
                "case {action} / {token:?}: expected {INVALID_PARAMETER}, got {}",
                answer.body
            );
        }
    }
}

/// And the token a listing DOES mint still walks the pages: the empty token is the first page,
/// a minted token is the page after the one that handed it out, and the walk reports every
/// record once.
#[tokio::test]
async fn a_minted_token_still_walks_the_pages_after_an_empty_one() {
    let sns = Sns::new();
    // One topic more than a page holds, so the first page hands out a token.
    let page_size = 100;
    for at in 0..=page_size {
        sns.topic(&format!("paged-{at:03}")).await;
    }

    let first = list(&sns, "ListTopics", &[], MEMBER, Some("")).await;
    assert_eq!(
        first.status, 200,
        "the first page expected 200, got {} / {}",
        first.status, first.body
    );
    let listed = first.elements("TopicArn");
    assert_eq!(
        listed.len(),
        page_size,
        "a full page must report the page size, got {}",
        listed.len()
    );
    let token = first
        .element(MEMBER)
        .unwrap_or_else(|| panic!("a full page must carry a {MEMBER}, got {}", first.body));
    let second = list(&sns, "ListTopics", &[], MEMBER, Some(&token)).await;
    assert_eq!(
        second.status, 200,
        "the page after the first expected 200, got {} / {}",
        second.status, second.body
    );
    let rest = second.elements("TopicArn");
    assert_eq!(
        rest.len(),
        1,
        "the last page must report what the first did not, got {}",
        second.body
    );
    assert!(
        !listed.contains(&rest[0]),
        "the pages must not report one topic twice, got {}",
        second.body
    );
}
