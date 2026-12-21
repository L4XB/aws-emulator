// SPDX-License-Identifier: CC0-1.0

//! One resource, whichever separator its ARN writes between the resource type and the id.
//!
//! RULE: an ARN's resource field writes the resource type and the resource id with either
//! separator AWS uses — `…:<type>/<id>` and `…:<type>:<id>` — so two entries that differ
//! only in that separator carry the same six fields, the same resource type and the same id
//! and therefore name ONE resource. Every rule this service states about a SET of resources
//! is answered on that reading: a resource one subscription covers is covered whichever
//! spelling a later request writes it in, so no second subscription is sold over it ("the
//! specified resource might already be associated with another subscription",
//! `smithy_query(query="shape", shape="ValidationException")`); a `resourceArns` list
//! carrying both spellings of a resource names it more than once; an association of a
//! resource the subscription already covers is already associated; and a disassociation
//! naming a covered resource takes it off. It is the same reading the service places a
//! resource by when it asks which KIND of resource an entry names, so the set rules and the
//! plan rules cannot come to disagree about which resource an entry is.
//!
//! The rows differ along what the rule generalises over: the kind of resource (a Route 53
//! hosted zone, a CloudFront distribution, a CloudFront KeyValueStore), which side carries
//! which separator (the stored set in one and the request in the other, and the reverse),
//! how many entries the request names and where the contested one sits, and the plan tier —
//! with, in every test, a resource of the same kind under a DIFFERENT id to show the
//! comparison refuses the same resource rather than the spelling.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

// The HTTP harness, the body builder and the ARN builders are the sibling suites' — the ONE
// harness of this crate's integration tests — so this suite adds no second copy of any of
// them, and only the colon spellings below are its own.
use super::subscription_lifecycle::{create_body_naming, distribution, hosted_zone};
use super::subscription_wire_form::{call, create, router, Answer};

/// The account every emulated ARN carries.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The plan family whose resources the model documents no composition for, which is what
/// lets a row name resources of any kind in any number.
const FAMILY: &str = "Route53";

/// The ARN of a Route 53 hosted zone written with the OTHER separator:
/// `arn:aws:route53:::hostedzone:<id>`. The slash spelling is the harness's `hosted_zone`.
fn hosted_zone_colon(id: &str) -> String {
    format!("arn:aws:route53:::hostedzone:{id}")
}

/// The ARN of a CloudFront distribution written with the other separator:
/// `arn:aws:cloudfront::<account>:distribution:<id>`.
fn distribution_colon(id: &str) -> String {
    format!("arn:aws:cloudfront::{ACCOUNT}:distribution:{id}")
}

/// The ARN of a CloudFront KeyValueStore, in each spelling.
fn key_value_store_slash(name: &str) -> String {
    format!("arn:aws:cloudfront::{ACCOUNT}:key-value-store/{name}")
}

fn key_value_store_colon(name: &str) -> String {
    format!("arn:aws:cloudfront::{ACCOUNT}:key-value-store:{name}")
}

/// The business-rule sentence `CreateSubscription` refuses a resource another subscription
/// already covers with, as AWS words it — written out here rather than taken from the
/// handler's own formatter, so a drift in that formatter is a failure.
fn already_subscribed(resource: &str) -> String {
    format!(
        "Cannot create subscription with {resource}: resource must belong to your account \
         and not be used in another subscription."
    )
}

/// The sentence the operations that ADD resources refuse a resource another subscription
/// covers with.
fn used_by_another_subscription(resource: &str, arn: &str) -> String {
    format!(
        "Cannot add {resource} to subscription {arn}: resource must belong to your account \
         and not be used in another subscription."
    )
}

/// The sentence those operations refuse a resource the subscription itself already covers
/// with.
fn already_associated(resource: &str, arn: &str) -> String {
    format!(
        "Cannot add {resource} to subscription {arn}: the resource is already associated \
         with this subscription."
    )
}

/// The fixed sentence a list naming one resource more than once is refused with.
const NAMED_MORE_THAN_ONCE: &str = "Cannot use the same resource more than once for the \
                                    subscription.";

/// `CreateSubscription` over `resources`, without asserting the answer.
async fn try_create(router: &MultiServiceRouter, tier: &str, resources: &[String]) -> Answer {
    call(
        router,
        "CreateSubscription",
        create_body_naming(FAMILY, tier, resources, Some("IMMEDIATE")),
        None,
    )
    .await
}

/// `AssociateResourcesToSubscription(arn, resources)` under `if_match`.
async fn associate(
    router: &MultiServiceRouter,
    arn: &str,
    resources: &[String],
    if_match: &str,
) -> Answer {
    call(
        router,
        "AssociateResourcesToSubscription",
        json!({"arn": arn, "resourceArns": resources}),
        Some(if_match),
    )
    .await
}

/// `DisassociateResourcesFromSubscription(arn, resources)` under `if_match`.
async fn disassociate(
    router: &MultiServiceRouter,
    arn: &str,
    resources: &[String],
    if_match: &str,
) -> Answer {
    call(
        router,
        "DisassociateResourcesFromSubscription",
        json!({"arn": arn, "resourceArns": resources}),
        Some(if_match),
    )
    .await
}

/// How many subscriptions the store holds.
async fn subscription_count(router: &MultiServiceRouter, case: &str) -> usize {
    let listed = call(router, "ListSubscriptions", json!({}), None).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListSubscriptions must answer, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["subscriptionSummaries"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: subscriptionSummaries missing from {:?}",
                listed.body
            )
        })
}

/// The resource set `GetSubscription` reports for `arn`.
async fn stored_set(router: &MultiServiceRouter, arn: &str, case: &str) -> Answer {
    let fetched = call(router, "GetSubscription", json!({"arn": arn}), None).await;
    assert_eq!(
        fetched.status, 200,
        "case {case:?}: the subscription must be readable, got {} {:?}",
        fetched.status, fetched.body
    );
    fetched
}

/// A second subscription naming a resource the first one covers in the OTHER separator is
/// refused as the resource already sold that it is, and the refusal quotes the entry THIS
/// request named; a resource of the same kind under another id is still free.
#[tokio::test]
async fn a_covered_resource_is_covered_in_either_separator() {
    struct Case {
        label: &'static str,
        tier: &'static str,
        /// The resources the first subscription is created over.
        first: Vec<String>,
        /// What the second request names, the contested resource spelled the other way.
        second: Vec<String>,
        /// The entry of `second` the refusal must name.
        contested: String,
        /// Resources of the same kinds under other ids, which no subscription covers.
        free: Vec<String>,
    }

    let cases = vec![
        Case {
            label: "a hosted zone stored with the slash, named with the colon",
            tier: "PRO",
            first: vec![hosted_zone("Z1D633PJN98FT9")],
            second: vec![hosted_zone_colon("Z1D633PJN98FT9")],
            contested: hosted_zone_colon("Z1D633PJN98FT9"),
            free: vec![hosted_zone_colon("Z2D633PJN98FT9")],
        },
        Case {
            label: "a hosted zone stored with the colon, named with the slash",
            tier: "FREE",
            first: vec![hosted_zone_colon("Z3D633PJN98FT9")],
            second: vec![hosted_zone("Z3D633PJN98FT9")],
            contested: hosted_zone("Z3D633PJN98FT9"),
            free: vec![hosted_zone("Z4D633PJN98FT9")],
        },
        Case {
            label: "a distribution contested behind a resource of the caller's own",
            tier: "BUSINESS",
            first: vec![distribution("E1EXAMPLE")],
            second: vec![hosted_zone("Z5D633PJN98FT9"), distribution_colon("E1EXAMPLE")],
            contested: distribution_colon("E1EXAMPLE"),
            free: vec![distribution_colon("E2EXAMPLE")],
        },
        Case {
            label: "a KeyValueStore stored with the colon among several resources",
            tier: "PREMIUM",
            first: vec![
                hosted_zone("Z6D633PJN98FT9"),
                key_value_store_colon("kvs-shared"),
            ],
            second: vec![
                key_value_store_slash("kvs-shared"),
                hosted_zone("Z7D633PJN98FT9"),
            ],
            contested: key_value_store_slash("kvs-shared"),
            free: vec![key_value_store_slash("kvs-other")],
        },
    ];

    for case in &cases {
        // A router of its own per row: a resource is covered by at most one subscription, so
        // rows naming the same resources are independent accounts rather than one.
        let router = router();
        let label = case.label;
        let created = create(
            &router,
            create_body_naming(FAMILY, case.tier, &case.first, Some("IMMEDIATE")),
        )
        .await;
        let arn = created.string("arn");

        let refused = try_create(&router, case.tier, &case.second).await;
        assert_eq!(
            refused.status, 400,
            "case {label:?}: the second subscription must be refused 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("ValidationException"),
            "case {label:?}: unexpected error class for {:?}",
            refused.body
        );
        let expected = already_subscribed(&case.contested);
        let message = refused.message(label);
        assert_eq!(
            message, expected,
            "case {label:?}: expected {expected:?}, got {message:?}"
        );
        assert_eq!(
            refused.opt_string("resourceId"),
            Some(case.contested.clone()),
            "case {label:?}: the refusal identifies the entry the request named, got {:?}",
            refused.body
        );

        // Nothing was minted: one subscription covers the resource, and it is the first one.
        assert_eq!(
            subscription_count(&router, label).await,
            1,
            "case {label:?}: the refused create must leave one subscription behind"
        );
        let stored = stored_set(&router, &arn, label).await;
        assert_eq!(
            stored.body["resourceArns"],
            json!(case.first),
            "case {label:?}: the stored set must be the one the first call named, got {:?}",
            stored.body["resourceArns"]
        );

        // ...and the refusal is about the RESOURCE rather than about the spelling: the same
        // kind under another id, written in the spelling the refused call used, is free.
        let free = create(
            &router,
            create_body_naming(FAMILY, case.tier, &case.free, Some("IMMEDIATE")),
        )
        .await;
        assert_eq!(
            free.body["resourceArns"],
            json!(case.free),
            "case {label:?}: an uncovered resource must be sold, got {:?}",
            free.body
        );
        assert_eq!(
            subscription_count(&router, label).await,
            2,
            "case {label:?}: the uncontested create must have been minted"
        );
    }
}

/// One `resourceArns` list naming a resource in both separators names it more than once, so
/// it is refused for the set — and the same list over distinct resources is admitted.
#[tokio::test]
async fn a_list_naming_one_resource_in_both_separators_names_it_more_than_once() {
    struct Case {
        label: &'static str,
        tier: &'static str,
        /// The list one request names, carrying both spellings of one resource.
        named: Vec<String>,
        /// The same shape of list over distinct resources.
        distinct: Vec<String>,
    }

    let cases = vec![
        Case {
            label: "a hosted zone in both separators",
            tier: "PRO",
            named: vec![
                hosted_zone("Z1SETEXAMPLE"),
                hosted_zone_colon("Z1SETEXAMPLE"),
            ],
            distinct: vec![
                hosted_zone("Z1SETEXAMPLE"),
                hosted_zone_colon("Z2SETEXAMPLE"),
            ],
        },
        Case {
            label: "a distribution in both separators around another resource",
            tier: "FREE",
            named: vec![
                distribution_colon("E1SETEXAMPLE"),
                hosted_zone("Z3SETEXAMPLE"),
                distribution("E1SETEXAMPLE"),
            ],
            distinct: vec![
                distribution_colon("E1SETEXAMPLE"),
                hosted_zone("Z3SETEXAMPLE"),
                distribution("E2SETEXAMPLE"),
            ],
        },
        Case {
            label: "a KeyValueStore in both separators at the end of a longer list",
            tier: "PREMIUM",
            named: vec![
                hosted_zone("Z4SETEXAMPLE"),
                key_value_store_slash("kvs-set"),
                distribution("E3SETEXAMPLE"),
                key_value_store_colon("kvs-set"),
            ],
            distinct: vec![
                hosted_zone("Z4SETEXAMPLE"),
                key_value_store_slash("kvs-set"),
                distribution("E3SETEXAMPLE"),
                key_value_store_colon("kvs-set-2"),
            ],
        },
    ];

    for case in &cases {
        let router = router();
        let label = case.label;

        let refused = try_create(&router, case.tier, &case.named).await;
        assert_eq!(
            refused.status, 400,
            "case {label:?}: a list naming one resource twice must be refused 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("ValidationException"),
            "case {label:?}: unexpected error class for {:?}",
            refused.body
        );
        let message = refused.message(label);
        assert_eq!(
            message, NAMED_MORE_THAN_ONCE,
            "case {label:?}: expected {NAMED_MORE_THAN_ONCE:?}, got {message:?}"
        );
        assert_eq!(
            refused.opt_string("resourceId"),
            None,
            "case {label:?}: a refusal about the list identifies no resource, got {:?}",
            refused.body
        );
        assert_eq!(
            subscription_count(&router, label).await,
            0,
            "case {label:?}: the refused create must mint nothing"
        );

        // The same list over distinct resources, spellings mixed, is one set and is admitted.
        let created = create(
            &router,
            create_body_naming(FAMILY, case.tier, &case.distinct, Some("IMMEDIATE")),
        )
        .await;
        assert_eq!(
            created.body["resourceArns"],
            json!(case.distinct),
            "case {label:?}: a list of distinct resources must be stored as named, got {:?}",
            created.body
        );
    }
}

/// A disassociation naming a covered resource in the other separator takes it OFF the
/// stored set — which the reader reports and the resource's freedom proves — while a name
/// of another resource of the same kind takes nothing off.
#[tokio::test]
async fn a_disassociation_takes_off_the_resource_it_names_in_either_separator() {
    struct Case {
        label: &'static str,
        tier: &'static str,
        /// The resources the subscription is created over.
        held: Vec<String>,
        /// What the removal names: a covered resource in the other separator, plus a
        /// resource of the same kind the subscription never covered.
        removed: Vec<String>,
        /// The set the removal leaves behind, in the stored spelling and the stored order.
        retained: Vec<String>,
        /// The resource that came off, in the spelling a later subscription names it with.
        freed: String,
    }

    let cases = vec![
        Case {
            label: "a hosted zone stored with the slash, removed with the colon",
            tier: "PRO",
            held: vec![hosted_zone("Z1OFFEXAMPLE"), hosted_zone("Z2OFFEXAMPLE")],
            removed: vec![
                hosted_zone_colon("Z1OFFEXAMPLE"),
                hosted_zone_colon("Z9NEVERHELD"),
            ],
            retained: vec![hosted_zone("Z2OFFEXAMPLE")],
            freed: hosted_zone("Z1OFFEXAMPLE"),
        },
        Case {
            label: "a KeyValueStore stored with the colon, removed with the slash",
            tier: "PREMIUM",
            held: vec![
                key_value_store_colon("kvs-off"),
                hosted_zone("Z3OFFEXAMPLE"),
            ],
            removed: vec![key_value_store_slash("kvs-off")],
            retained: vec![hosted_zone("Z3OFFEXAMPLE")],
            freed: key_value_store_colon("kvs-off"),
        },
        Case {
            label: "a distribution removed with the colon beside an uncovered name",
            tier: "FREE",
            held: vec![distribution("E1OFFEXAMPLE"), hosted_zone("Z4OFFEXAMPLE")],
            removed: vec![
                distribution_colon("E9NEVERHELD"),
                distribution_colon("E1OFFEXAMPLE"),
            ],
            retained: vec![hosted_zone("Z4OFFEXAMPLE")],
            freed: distribution("E1OFFEXAMPLE"),
        },
    ];

    for case in &cases {
        let router = router();
        let label = case.label;
        let created = create(
            &router,
            create_body_naming(FAMILY, case.tier, &case.held, Some("IMMEDIATE")),
        )
        .await;
        let arn = created.string("arn");
        let etag = created.require_etag(label);

        let answered = disassociate(&router, &arn, &case.removed, &etag).await;
        assert_eq!(
            answered.status, 200,
            "case {label:?}: the removal must be answered 200, got {} {:?}",
            answered.status, answered.body
        );
        assert_eq!(
            answered.body["resourceArns"],
            json!(case.retained),
            "case {label:?}: expected the retained set {:?}, got {:?}",
            case.retained,
            answered.body["resourceArns"]
        );
        assert_ne!(
            answered.require_etag(label),
            etag,
            "case {label:?}: a removal that took a resource off must hand out a new token"
        );

        // The ROUND TRIP: the reader reports what the removal stored.
        let stored = stored_set(&router, &arn, label).await;
        assert_eq!(
            stored.body["resourceArns"],
            json!(case.retained),
            "case {label:?}: the reader must report the retained set, got {:?}",
            stored.body["resourceArns"]
        );

        // The resource really came off: it is no longer covered, so a subscription can be
        // sold over it.
        let resold = create(
            &router,
            create_body_naming(
                FAMILY,
                case.tier,
                std::slice::from_ref(&case.freed),
                Some("IMMEDIATE"),
            ),
        )
        .await;
        assert_eq!(
            resold.body["resourceArns"],
            json!([case.freed.clone()]),
            "case {label:?}: the freed resource must be sellable again, got {:?}",
            resold.body
        );
    }
}

/// An association naming a resource in the other separator is answered by WHICH resource it
/// names: already associated when this subscription covers it, used by another subscription
/// when another one does — and nothing is written either way.
#[tokio::test]
async fn an_association_places_a_resource_by_the_resource_it_names() {
    /// Whether the contested resource is already on the subscription the request is
    /// addressed at, or on another one.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Held {
        ByThisSubscription,
        ByAnother,
    }

    struct Case {
        label: &'static str,
        tier: &'static str,
        held: Held,
        /// The resources the subscription that covers the contested one is created over.
        covering: Vec<String>,
        /// What the association names, the contested resource spelled the other way.
        added: Vec<String>,
        /// The entry of `added` the refusal must name.
        contested: String,
    }

    let cases = vec![
        Case {
            label: "a hosted zone this subscription covers, named with the colon",
            tier: "PRO",
            held: Held::ByThisSubscription,
            covering: vec![hosted_zone("Z1ADDEXAMPLE")],
            added: vec![hosted_zone_colon("Z1ADDEXAMPLE")],
            contested: hosted_zone_colon("Z1ADDEXAMPLE"),
        },
        Case {
            label: "a KeyValueStore this subscription covers with the colon, named with the \
                    slash behind a fresh resource",
            tier: "PREMIUM",
            held: Held::ByThisSubscription,
            covering: vec![key_value_store_colon("kvs-add")],
            added: vec![
                hosted_zone("Z2ADDEXAMPLE"),
                key_value_store_slash("kvs-add"),
            ],
            contested: key_value_store_slash("kvs-add"),
        },
        Case {
            label: "a distribution another subscription covers, named with the colon",
            tier: "BUSINESS",
            held: Held::ByAnother,
            covering: vec![distribution("E1ADDEXAMPLE")],
            added: vec![distribution_colon("E1ADDEXAMPLE")],
            contested: distribution_colon("E1ADDEXAMPLE"),
        },
        Case {
            label: "a hosted zone another subscription covers with the colon, named with the \
                    slash",
            tier: "FREE",
            held: Held::ByAnother,
            covering: vec![hosted_zone_colon("Z3ADDEXAMPLE")],
            added: vec![hosted_zone("Z3ADDEXAMPLE")],
            contested: hosted_zone("Z3ADDEXAMPLE"),
        },
    ];

    for case in &cases {
        let router = router();
        let label = case.label;
        let covering = create(
            &router,
            create_body_naming(FAMILY, case.tier, &case.covering, Some("IMMEDIATE")),
        )
        .await;

        // The subscription the request is ADDRESSED at: the one covering the contested
        // resource, or one of its own when another subscription covers it.
        let (arn, etag, held) = if case.held == Held::ByThisSubscription {
            (
                covering.string("arn"),
                covering.require_etag(label),
                case.covering.clone(),
            )
        } else {
            let own = vec![hosted_zone("Z8OWNEXAMPLE")];
            let mine = create(
                &router,
                create_body_naming(FAMILY, case.tier, &own, Some("IMMEDIATE")),
            )
            .await;
            (mine.string("arn"), mine.require_etag(label), own)
        };

        let refused = associate(&router, &arn, &case.added, &etag).await;
        assert_eq!(
            refused.status, 400,
            "case {label:?}: the association must be refused 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("ValidationException"),
            "case {label:?}: unexpected error class for {:?}",
            refused.body
        );
        let expected = match case.held {
            Held::ByThisSubscription => already_associated(&case.contested, &arn),
            Held::ByAnother => used_by_another_subscription(&case.contested, &arn),
        };
        let message = refused.message(label);
        assert_eq!(
            message, expected,
            "case {label:?}: expected {expected:?}, got {message:?}"
        );
        assert_eq!(
            refused.opt_string("resourceId"),
            Some(case.contested.clone()),
            "case {label:?}: the refusal identifies the entry the request named, got {:?}",
            refused.body
        );

        // INERT: the addressed subscription keeps its set and the tag the caller holds.
        let stored = stored_set(&router, &arn, label).await;
        assert_eq!(
            stored.body["resourceArns"],
            json!(held),
            "case {label:?}: a refused association must leave the set alone, got {:?}",
            stored.body["resourceArns"]
        );
        assert_eq!(
            stored.require_etag(label),
            etag,
            "case {label:?}: a refused association must not mint a new token"
        );
    }
}
