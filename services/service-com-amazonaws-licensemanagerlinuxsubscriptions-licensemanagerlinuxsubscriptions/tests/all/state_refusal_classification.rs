// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule about every operation of this service that reaches into
//! the store, driven over the real wire path: a refusal the store states is classified in
//! exactly one place, so the same kind of refusal is answered with the same class of
//! modelled error whichever operation was being served.
//!
//! The rule the shared classification states
//! (`crate::state::refusal`, reached as `crate::state::modelled_refusal`):
//!
//! * a request the store refuses as malformed in a way the model cannot express — a
//!   pagination cursor this endpoint never issued, a filter naming no member of the listed
//!   resource — is the served operation's `ValidationException`;
//! * a lookup that addressed no resource is the served operation's
//!   `ResourceNotFoundException` where its model declares one, and its
//!   `InternalServerException` where it does not;
//! * and the sentence the store worded travels unchanged, so where a refusal is turned
//!   into a modelled error does not change what it says.
//!
//! Every operation that used to carry its own copy of that classification is driven here:
//! the three paged lists (`ListLinuxSubscriptionInstances`, `ListLinuxSubscriptions` and
//! `ListRegisteredSubscriptionProviders`), which reach the store's cursor and filter
//! refusals, and the two operations that address ONE registration
//! (`GetRegisteredSubscriptionProvider` and `DeregisterSubscriptionProvider`), which reach
//! its lookup refusal. The rows span what the rule generalises over: the operation served,
//! the kind of refusal, and the shape of the refused value.

use serde_json::{json, Value};

use crate::harness::{
    call, deregister, enable_discovery, get_provider, harness, provider_arn_for, seed_provider,
    Harness, Reply,
};
use service_com_amazonaws_licensemanagerlinuxsubscriptions_licensemanagerlinuxsubscriptions::state::{
    provider_id, DiscoveredInstanceRecord,
};

/// `POST /subscription/ListLinuxSubscriptionInstances` (`OPERATIONS.md`).
const INSTANCES: &str = "/subscription/ListLinuxSubscriptionInstances";
/// `POST /subscription/ListLinuxSubscriptions` (`OPERATIONS.md`).
const SUBSCRIPTIONS: &str = "/subscription/ListLinuxSubscriptions";
/// `POST /subscription/ListRegisteredSubscriptionProviders` (`OPERATIONS.md`).
const PROVIDERS: &str = "/subscription/ListRegisteredSubscriptionProviders";

/// The Region the fixture records were found in, and the Region the account's settings
/// discover, so the seeded records are the inventory the two discovery lists project.
const REGION: &str = "us-west-2";

/// HTTP 400 `ValidationException`, and the sentence the store words a refused cursor with.
const CURSOR_REFUSAL: (u16, &str, &str) = (
    400,
    "ValidationException",
    "NextToken is not a valid pagination token",
);

/// HTTP 400 `ResourceNotFoundException`, and the fixed sentence the store words a
/// registration it does not hold with.
const LOOKUP_REFUSAL: (u16, &str, &str) = (
    400,
    "ResourceNotFoundException",
    "Registered Subscription Provider not found",
);

/// A `Filters` refusal is answered with the same class as a cursor refusal; its sentence
/// names the rejected filter name, so a row compares the prefix every one of them shares
/// (`crate::state::validate_filters`).
const FILTER_NAME_REFUSAL_PREFIX: &str = "Invalid Filter name";
/// The same for a filter carrying no value to compare against.
const FILTER_VALUES_REFUSAL_PREFIX: &str = "Filters.Values must carry at least one value";

/// Cursor values no page of this service ever handed out, spanning what a cursor can be
/// wrong in: not hex at all, hex this store did not mint, hex too short to carry an
/// authenticator, and an odd number of hex digits. Each is inside the modelled `NextToken`
/// bounds, so each reaches the handler rather than the request boundary.
const NEVER_MINTED: &[(&str, &str)] = &[
    ("not hex", "not-a-cursor-this-endpoint-minted"),
    ("hex this store did not mint", "deadbeefdeadbeefdeadbeefdeadbeef"),
    ("too short for an authenticator", "ab"),
    ("an odd number of hex digits", "abc"),
];

/// An emulator holding what all three lists page over: three discovered instances carrying
/// three subscription names, and two registrations.
async fn seeded() -> Harness {
    let h = harness();
    enable_discovery(&h, &[REGION]).await;
    for (index, (instance_id, subscription_name)) in [
        ("i-0a1", "RHEL"),
        ("i-0b2", "SUSE Linux Enterprise Server"),
        ("i-0c3", "Ubuntu Pro"),
    ]
    .iter()
    .enumerate()
    {
        seed_discovered_instance_record(&h, instance_id, subscription_name, index);
    }
    for index in 0..2 {
        seed_provider(
            &h,
            &seeded_id(index),
            &format!("arn:aws:secretsmanager:{REGION}:000000000000:secret:rhel-{index}"),
            &[],
        );
    }
    h
}

/// One discovered instance, as a discovery pass would have left it.
fn seed_discovered_instance_record(
    h: &Harness,
    instance_id: &str,
    subscription_name: &str,
    index: usize,
) {
    crate::harness::seed_discovered_instance(
        h,
        DiscoveredInstanceRecord {
            instance_id: instance_id.to_string(),
            account_id: "000000000000".to_string(),
            ami_id: format!("ami-000{index}"),
            instance_type: "t3.micro".to_string(),
            status: "running".to_string(),
            region: REGION.to_string(),
            usage_operation: "RunInstances:0010".to_string(),
            product_codes: vec!["pc-linux".to_string()],
            subscription_name: subscription_name.to_string(),
            subscription_type: "Subscription-included (Amazon EC2)".to_string(),
            ..DiscoveredInstanceRecord::default()
        },
    );
}

/// The id of the `index`th seeded registration, inside the modelled
/// `SubscriptionProviderArn` grammar.
///
/// Rendered by the crate's own statement of the minted id shape, offset past the sequence a
/// wire registration in the same store would mint, so a seeded row carries an id the
/// service really mints and no row collides with one.
fn seeded_id(index: usize) -> String {
    provider_id(SEEDED_SEQUENCE_BASE + index as u64)
}

/// The sequence the seeded registrations start at.
const SEEDED_SEQUENCE_BASE: u64 = 0x5000;

/// The message a refusal carries, for a row that compares a prefix rather than the whole
/// sentence.
fn refused_with_prefix(reply: &Reply, case: &str, prefix: &str) {
    reply.error(case, 400, "ValidationException");
    assert!(
        reply.message().starts_with(prefix),
        "case {case:?}: expected a message starting {prefix:?}, got {:?}",
        reply.message()
    );
}

/// Every paged list answers a cursor it never minted with its own `ValidationException`,
/// carrying the one sentence the store words that refusal with.
#[tokio::test]
async fn a_cursor_this_service_never_minted_is_the_operations_validation_exception() {
    let h = seeded().await;
    for path in [INSTANCES, SUBSCRIPTIONS, PROVIDERS] {
        for (shape, token) in NEVER_MINTED {
            let case = format!("{path}: a NextToken that is {shape}");
            let reply = call(&h, path, &json!({ "NextToken": token })).await;
            reply.refused(&case, CURSOR_REFUSAL);
            // The other branch of the one classification must not answer here: a cursor is
            // a request the caller can fix, not a resource that is absent.
            assert_ne!(
                reply.error_type.as_deref().unwrap_or("<none>"),
                LOOKUP_REFUSAL.1,
                "case {case:?}: a cursor refusal must not be answered as a lookup failure"
            );
        }
        // The list still serves a request that carries no cursor, so the refusal above is
        // about the value and not about the list.
        let case = format!("{path}: no NextToken at all");
        call(&h, path, &json!({})).await.ok(&case);
    }
}

/// Both `Filters`-driven lists answer a filter they cannot apply with their own
/// `ValidationException`, whichever way the filter is unusable.
#[tokio::test]
async fn a_filter_a_list_cannot_apply_is_the_operations_validation_exception() {
    let h = seeded().await;
    for (path, addressed) in [(INSTANCES, "Region"), (SUBSCRIPTIONS, "SubscriptionName")] {
        let unknown_name = format!("{path}: a Filters entry naming no member of the list");
        refused_with_prefix(
            &call(
                &h,
                path,
                &json!({ "Filters": [{ "Name": "NoSuchMember", "Values": ["any"] }] }),
            )
            .await,
            &unknown_name,
            FILTER_NAME_REFUSAL_PREFIX,
        );

        // `addressed` is a name the list DOES address (the subscription list addresses
        // `SubscriptionName`, the instance list eight names, among them `Region`), so the
        // row below is refused for carrying no value rather than for its name. The `Values`
        // member is ABSENT rather than empty: `StringList` is `@length(min: 1)`, so an empty
        // list is refused by the modelled constraints before any handler runs
        // (`smithy_query(query="shape",shape="Filter")`).
        let no_values = format!("{path}: a Filters entry on {addressed} carrying no value");
        refused_with_prefix(
            &call(&h, path, &json!({ "Filters": [{ "Name": addressed }] })).await,
            &no_values,
            FILTER_VALUES_REFUSAL_PREFIX,
        );
    }
}

/// The two operations that address ONE registration answer a lookup that found none with
/// their own `ResourceNotFoundException` — the other branch of the same classification —
/// and the sentence the store words it with.
#[tokio::test]
async fn a_lookup_that_found_no_registration_is_the_operations_resource_not_found() {
    let h = seeded().await;
    // The rule generalises over which operation is served and over how the registration
    // came to be absent: never registered at all, and removed by a deregistration that
    // succeeded.
    let absent = provider_arn_for("00000000-0000-4000-8000-00000000aaaa");
    let removed = provider_arn_for(&seeded_id(0));
    deregister(&h, &removed)
        .await
        .ok("the seeded registration is removed first");

    for arn in [&absent, &removed] {
        let read = format!("GetRegisteredSubscriptionProvider for {arn}");
        get_provider(&h, arn).await.refused(&read, LOOKUP_REFUSAL);
        let remove = format!("DeregisterSubscriptionProvider for {arn}");
        deregister(&h, arn).await.refused(&remove, LOOKUP_REFUSAL);
    }

    // A registration the store DOES hold is still served by both the read and the listing,
    // so the refusal above is about the lookup and not about the operations.
    let held = provider_arn_for(&seeded_id(1));
    let case = "GetRegisteredSubscriptionProvider for a registration the store holds";
    assert_eq!(
        get_provider(&h, &held)
            .await
            .ok(case)
            .get("SubscriptionProviderArn")
            .and_then(Value::as_str),
        Some(held.as_str()),
        "case {case:?}: the held registration must be reported"
    );
}
