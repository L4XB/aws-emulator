// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule about every paged list of this service, driven over the
//! real wire path: a continuation cursor is honoured only in the exact SPELLING the page
//! that minted it handed out, so a value re-spelled into another rendering of the same
//! bytes is a value this service never issued and is refused with a `ValidationException`,
//! not served as the next page.
//!
//! The rendering a page hands out is hex with lower-case digits, so the re-spellings below
//! span where an upper-case digit can sit in a cursor: every digit of it, only the first
//! letter, only the last letter, and every other digit. Each row asserts the re-spelled
//! value really is another rendering of the SAME bytes — otherwise it would be refused for
//! carrying other bytes rather than for its spelling — and that the cursor the page did
//! hand out still resumes the walk after every refusal.
//!
//! All three paged lists of this service share ONE cursor path (`crate::state::paginate`),
//! so every row drives each of them: `ListLinuxSubscriptionInstances` and
//! `ListLinuxSubscriptions`, which page the discovered inventory, and
//! `ListRegisteredSubscriptionProviders`, which pages the registrations.

use serde_json::{json, Value};

use crate::harness::{
    call, enable_discovery, harness, seed_discovered_instance, seed_provider, Harness, Reply,
    INSTANCES_SMALLEST_PAGE, SUBSCRIPTIONS_SMALLEST_PAGE,
};
use service_com_amazonaws_licensemanagerlinuxsubscriptions_licensemanagerlinuxsubscriptions::state::{
    provider_id, DiscoveredInstanceRecord,
};

/// The Region the fixture records were found in, and the Region the account's settings
/// discover, so the seeded records are the inventory the two discovery lists project.
const REGION: &str = "us-west-2";

/// How many discovered instances the walks below page over, each using a subscription of its
/// own: one more than the largest page size any row asks for, so the first page of either
/// discovery list is truncated whichever size that list admits.
const DISCOVERED: usize = SUBSCRIPTIONS_SMALLEST_PAGE + 1;

/// How many registrations they page over, on the same rule.
const REGISTERED: usize = INSTANCES_SMALLEST_PAGE + 1;

/// One paged list, as a case drives it: its path, the member its page reports and the
/// member that identifies an element of it (which is what a cursor of this list names).
struct Listing {
    /// What the case prints for this list.
    label: &'static str,
    path: &'static str,
    items: &'static str,
    identity: &'static str,
    /// The page size every row asks this list for: the smallest it admits, which its own
    /// `MaxResults` rule states.
    page_size: i32,
}

/// The three paged lists of this service, each a call site of the one cursor path.
const LISTINGS: &[Listing] = &[
    Listing {
        label: "ListLinuxSubscriptionInstances",
        path: "/subscription/ListLinuxSubscriptionInstances",
        items: "Instances",
        identity: "InstanceID",
        page_size: INSTANCES_SMALLEST_PAGE as i32,
    },
    Listing {
        label: "ListLinuxSubscriptions",
        path: "/subscription/ListLinuxSubscriptions",
        items: "Subscriptions",
        identity: "Name",
        page_size: SUBSCRIPTIONS_SMALLEST_PAGE as i32,
    },
    Listing {
        label: "ListRegisteredSubscriptionProviders",
        path: "/subscription/ListRegisteredSubscriptionProviders",
        items: "RegisteredSubscriptionProviders",
        identity: "SubscriptionProviderArn",
        page_size: 1,
    },
];

/// An emulator holding what all three lists page over.
async fn seeded() -> Harness {
    let h = harness();
    enable_discovery(&h, &[REGION]).await;
    for index in 0..DISCOVERED {
        seed_discovered_instance(
            &h,
            DiscoveredInstanceRecord {
                instance_id: format!("i-{index:03}"),
                account_id: "000000000000".to_string(),
                ami_id: "ami-0001".to_string(),
                instance_type: "t3.micro".to_string(),
                status: "running".to_string(),
                region: REGION.to_string(),
                usage_operation: "RunInstances:0010".to_string(),
                product_codes: vec!["pc-linux".to_string()],
                subscription_name: format!("Subscription {index:03}"),
                subscription_type: "Subscription-included (Amazon EC2)".to_string(),
                ..DiscoveredInstanceRecord::default()
            },
        );
    }
    for index in 0..REGISTERED {
        seed_provider(
            &h,
            &provider_id(0x4000 + index as u64),
            &format!("arn:aws:secretsmanager:{REGION}:000000000000:secret:rhel-{index}"),
            &[],
        );
    }
    h
}

/// One page of `listing`, with `max_results` as the page size and `token` as the
/// continuation, if any.
async fn page(h: &Harness, listing: &Listing, max_results: i32, token: Option<&str>) -> Reply {
    let mut body = json!({ "MaxResults": max_results });
    if let Some(token) = token {
        body["NextToken"] = json!(token);
    }
    call(h, listing.path, &body).await
}

/// The identities a 200 page of `listing` reports.
fn reported(reply: &Reply, listing: &Listing, case: &str) -> Vec<String> {
    let body = reply.ok(case);
    body.get(listing.items)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no {} in {body:?}", listing.items))
        .iter()
        .map(|entry| {
            entry
                .get(listing.identity)
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: no {} in {entry:?}", listing.identity))
                .to_string()
        })
        .collect()
}

/// The cursor the FIRST page of `listing` hands out at the smallest page size it admits,
/// with the identity that page reported LAST — which is the element its cursor names.
async fn first_cursor(h: &Harness, listing: &Listing) -> (String, String) {
    let case = &format!("{}: the first page of a truncated walk", listing.label);
    let reply = page(h, listing, listing.page_size, None).await;
    let reported = reported(&reply, listing, case);
    let token = reply
        .ok(case)
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a NextToken on a truncated page, got {:?}",
                reply.body
            )
        })
        .to_string();
    let element = reported
        .last()
        .unwrap_or_else(|| panic!("case {case:?}: expected a non-empty page, got {reported:?}"))
        .clone();
    (token, element)
}

/// The positions of `token`'s letter digits, the only digits a re-spelling can change.
fn letter_positions(token: &str) -> Vec<usize> {
    token
        .char_indices()
        .filter(|(_, digit)| digit.is_ascii_alphabetic())
        .map(|(index, _)| index)
        .collect()
}

/// `token` with the digit at `position` upper-cased.
fn upper_cased_at(token: &str, position: usize) -> String {
    token
        .char_indices()
        .map(|(index, digit)| {
            if index == position {
                digit.to_ascii_uppercase()
            } else {
                digit
            }
        })
        .collect()
}

/// `token` with every other digit upper-cased: a mixed-case rendering of the same bytes.
fn alternately_upper_cased(token: &str) -> String {
    token
        .char_indices()
        .map(|(index, digit)| {
            if index % 2 == 0 {
                digit.to_ascii_uppercase()
            } else {
                digit
            }
        })
        .collect()
}

/// Every re-spelling of `token` a row sends: what the row varies, and the value.
fn respellings(token: &str, case: &str) -> Vec<(String, String)> {
    let letters = letter_positions(token);
    assert!(
        letters.len() >= 2,
        "case {case:?}: a cursor has to carry at least two letter digits for a re-spelling to \
         differ from it, got {token:?}"
    );
    let last = *letters
        .last()
        .expect("the assertion above holds two letter positions");
    vec![
        (
            "every digit of the cursor upper-cased".to_string(),
            token.to_uppercase(),
        ),
        (
            "the cursor's first letter digit upper-cased".to_string(),
            upper_cased_at(token, letters[0]),
        ),
        (
            "the cursor's last letter digit upper-cased".to_string(),
            upper_cased_at(token, last),
        ),
        (
            "every other digit of the cursor upper-cased".to_string(),
            alternately_upper_cased(token),
        ),
    ]
}

#[tokio::test]
async fn a_cursor_re_spelled_in_another_rendering_is_refused_by_every_paged_list() {
    let h = seeded().await;

    for listing in LISTINGS {
        let (cursor, element) = first_cursor(&h, listing).await;
        let minted_bytes = ::hex::decode(&cursor).unwrap_or_else(|error| {
            panic!(
                "{}: a minted cursor is this service's hex spelling, got {cursor:?}: {error}",
                listing.label
            )
        });

        for (variation, respelt) in respellings(&cursor, listing.label) {
            let case = &format!("{} sent {variation}", listing.label);

            // What makes the row about the SPELLING: another rendering, of the very bytes
            // the page handed out.
            assert_ne!(
                respelt, cursor,
                "case {case:?}: the row has to send a value other than the minted cursor, got \
                 {respelt:?}"
            );
            assert_eq!(
                ::hex::decode(&respelt).ok(),
                Some(minted_bytes.clone()),
                "case {case:?}: expected {respelt:?} to render the minted cursor's bytes, got \
                 {:?}",
                ::hex::decode(&respelt).ok()
            );

            page(&h, listing, listing.page_size, Some(&respelt))
                .await
                .error(case, 400, "ValidationException");
        }

        // The cursor the page DID hand out still resumes the walk, after every refusal
        // above: a refused value changes nothing about the walk the listing offered.
        let case = &format!("{}: the cursor its own page minted", listing.label);
        let reported = reported(
            &page(&h, listing, listing.page_size, Some(&cursor)).await,
            listing,
            case,
        );
        // The fixture holds one element more than a page of this list, so exactly one is
        // left for the continuation to report.
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected the next page to report the one element left of the \
             walk, got {reported:?}"
        );
        assert!(
            reported[0] > element,
            "case {case:?}: expected the page to resume after {element:?}, got {:?}",
            reported[0]
        );
    }
}
