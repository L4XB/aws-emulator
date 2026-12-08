// SPDX-License-Identifier: CC0-1.0

//! WHICH Reserved Instances offerings a Region has at all — the membership of the catalog
//! `DescribeReservedInstancesOfferings` publishes, and what the operations that resolve one of
//! its ids do with an id the catalog does not hold.
//!
//! The rule under test: a Reserved Instance is the right "to launch instances for a period of
//! time" of the instance type it covers in the place it covers, so a Region publishes an
//! offering only where that place OFFERS that type — the same fact
//! `DescribeInstanceTypeOfferings` reports and a launch into the place is held to. Membership
//! therefore follows from where the type is offered and from nothing else: not from the
//! family, the generation or the processor architecture of the type. Two consequences, both
//! asserted here:
//!
//! 1. For every instance type a Region offers, a query filtered to it reports the whole
//!    published product for it — each place that offers it, on each payment option, for each
//!    term — with each offering echoing what the request named.
//! 2. For an instance type the Region offers in NO location, the identical query answers HTTP
//!    200 with an EMPTY list rather than a catalog the Region does not have, and an offering
//!    id carrying such terms names no offering: `DescribeReservedInstancesOfferings`,
//!    `PurchaseReservedInstancesOffering`, `GetReservedInstancesExchangeQuote` and
//!    `AcceptReservedInstancesExchangeQuote` all answer the one refusal an id this service
//!    publishes no offering under gets, and the two writers mint nothing.
//!
//! Every call goes over the wire the service actually speaks (`ec2Query`: an
//! `application/x-www-form-urlencoded` POST answered with XML) through the crate's shared
//! [`super::ec2_query`] harness, and WHICH types a Region offers is read from
//! `DescribeInstanceTypeOfferings` rather than from a list written here, so the two operations
//! are held to one answer.

use std::collections::BTreeSet;
use std::time::SystemTime;

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, INVALID_RESERVED_INSTANCES_OFFERING_ID,
    RESERVED_INSTANCE_STATE_ACTIVE, ReservedInstancesOfferingTerms, ReservedInstancesSpec,
    echoed_resource_id, encode_reserved_instances_offering_id,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, elements, error_code, error_message, filters};
use super::wire::{Param, child_text, document, param, set_items};

/// The Region every call here is signed for: an offering is published for the Region the
/// request reached, in that Region's own places.
const REGION: &str = "us-east-1";

/// The offering class the catalog rows below are read for: a member of the modelled
/// `OfferingClassType` enum.
const STANDARD: &str = "standard";

/// The other member of that enum — the one an exchange can act on.
const CONVERTIBLE: &str = "convertible";

/// The product description the rows below are read for: a member of the modelled
/// `RIProductDescription` enum.
const LINUX_UNIX: &str = "Linux/UNIX";

/// The payment options Reserved Instances are sold on, as the modelled `OfferingTypeValues`
/// enum spells them (`smithy_query(query="shape",shape="OfferingTypeValues")`; the enum's
/// three `… Utilization` members are the offering types of the API versions before
/// `2011-11-01`, which no current offering is published on).
const PAYMENT_OPTIONS: [&str; 3] = ["All Upfront", "Partial Upfront", "No Upfront"];

/// The terms Reserved Instances are offered for, in seconds: the two values the `duration`
/// filter documents — "the duration of the Reserved Instance (for example, one year or three
/// years), in seconds (31536000 | 94608000)"
/// (`smithy_query(query="doc",shape="DescribeReservedInstancesOfferingsRequest",member="Filters")`).
const TERMS: [i64; 2] = [31_536_000, 94_608_000];

/// The purchase price the hand-built offering ids of the refusal test carry; the prices are
/// derived by the catalog itself, so a value here only has to be one a term can be written
/// with.
const PRICE: f32 = 100.0;

/// The instance types the catalog's membership is read for, spanning what the rule
/// generalises over: the family, the generation (AWS's "Previous generation instances" list)
/// and the processor architecture. Only the first two are cited by the issue this suite
/// closes.
const CATALOG_TYPES: [&str; 6] = [
    // A previous-generation AWS Graviton type.
    "a1.large",
    // A current-generation x86 type.
    "m5.large",
    // A current-generation Graviton type, at the smallest size its family has.
    "m6g.medium",
    // A whole-host size of a current-generation x86 family.
    "c5.metal",
    // The oldest previous generation there is, which every zone of a Region offers.
    "m1.small",
    // A burstable type.
    "t3.micro",
];

/// The instance types the publication rule is read over, as a CLASS: each is either offered by
/// this Region or offered by none of its locations, and whichever it is decides whether the
/// catalog holds offerings of it. Which side a row falls on is read from
/// `DescribeInstanceTypeOfferings` rather than asserted here, and the test refuses a table
/// that covers only one side.
const PUBLICATION_TYPES: [&str; 5] = [
    "a1.large",
    "m5.large",
    "m1.small",
    // Whole-host sizes no published offering set of this emulator names.
    "i3.metal",
    "u-6tb1.metal",
];

/// One offering as a response carries it, reduced to what membership is about.
#[derive(Debug, Clone, PartialEq)]
struct Offering {
    offering_id: String,
    instance_type: String,
    availability_zone: Option<String>,
    duration: i64,
    product_description: String,
    offering_class: String,
    offering_type: String,
}

impl Offering {
    /// What identifies this offering within one search: the place it can be used — the empty
    /// string for an offering of Regional scope, which names no zone — its payment option and
    /// its term.
    fn key(&self) -> (String, String, i64) {
        (
            self.availability_zone.clone().unwrap_or_default(),
            self.offering_type.clone(),
            self.duration,
        )
    }
}

/// One `DescribeReservedInstancesOfferings` call carrying `params`, as its status and body.
async fn describe(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    call(
        router,
        REGION,
        "DescribeReservedInstancesOfferings",
        params,
    )
    .await
}

/// Every offering a response reports, read off the document so a nested member is never taken
/// for one of the offering's own.
fn offerings(case: &str, body: &str) -> Vec<Offering> {
    let parsed = document(case, body);
    set_items(parsed.root_element(), "reservedInstancesOfferingsSet")
        .into_iter()
        .map(|item| {
            let required = |name: &str| {
                child_text(item, name)
                    .unwrap_or_else(|| panic!("case {case:?}: an offering must carry {name}: {body}"))
            };
            let duration = required("duration");
            Offering {
                offering_id: required("reservedInstancesOfferingId"),
                instance_type: required("instanceType"),
                availability_zone: child_text(item, "availabilityZone"),
                duration: duration.parse::<i64>().unwrap_or_else(|_| {
                    panic!("case {case:?}: duration must be a whole number of seconds, got {duration:?}")
                }),
                product_description: required("productDescription"),
                offering_class: required("offeringClass"),
                offering_type: required("offeringType"),
            }
        })
        .collect()
}

/// The form fields selecting one instance type, one offering class and one product
/// description: the query the issue's check makes, which fits one page.
fn one_type(instance_type: &str, offering_class: &str) -> Vec<Param> {
    let mut params = filters(&[("instance-type", &[instance_type])]);
    params.push(param("OfferingClass", offering_class));
    params.push(param("ProductDescription", LINUX_UNIX));
    params
}

/// The offerings one served call reports, with its own answer asserted to be a whole page: a
/// 200 carrying no `NextToken`, so a comparison against an expected set is never comparing
/// only the first page of it.
async fn reported(router: &MultiServiceRouter, case: &str, params: &[Param]) -> Vec<Offering> {
    let (status, body) = describe(router, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        super::ec2_query::element(&body, "nextToken"),
        None,
        "case {case:?}: this search fits one page, so no token may follow it: {body}"
    );
    offerings(case, &body)
}

/// The locations of `location_type` this Region offers `instance_type` in, as
/// `DescribeInstanceTypeOfferings` reports them — the other operation that publishes what a
/// place offers, so the places this suite expects offerings for are read from it rather than
/// from a list written here.
async fn locations_offering(
    router: &MultiServiceRouter,
    case: &str,
    location_type: &str,
    instance_type: &str,
) -> BTreeSet<String> {
    let mut params = vec![param("LocationType", location_type)];
    params.extend(filters(&[("instance-type", &[instance_type])]));
    let (status, body) = call(router, REGION, "DescribeInstanceTypeOfferings", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstanceTypeOfferings must report where {instance_type} is \
         offered, got {status} with body {body}"
    );
    elements(&body, "location").into_iter().collect()
}

/// Whether this Region offers `instance_type` anywhere at all.
async fn region_offers(router: &MultiServiceRouter, case: &str, instance_type: &str) -> bool {
    !locations_offering(router, case, "region", instance_type)
        .await
        .is_empty()
}

/// Every key the catalog is expected to hold for one instance type: each place that offers the
/// type — the Region itself, written as the empty string, beside each Availability Zone of it
/// that offers the type — on each payment option, for each term.
async fn expected_keys(
    router: &MultiServiceRouter,
    case: &str,
    instance_type: &str,
) -> BTreeSet<(String, String, i64)> {
    let mut places = locations_offering(router, case, "availability-zone", instance_type).await;
    places.insert(String::new());
    let mut keys = BTreeSet::new();
    for place in &places {
        for payment_option in PAYMENT_OPTIONS {
            for duration in TERMS {
                keys.insert((place.clone(), payment_option.to_string(), duration));
            }
        }
    }
    keys
}

// ---------------------------------------------------------------------------
// What the catalog holds for a type the Region offers
// ---------------------------------------------------------------------------

/// A query filtered to an instance type the Region OFFERS reports the whole published product
/// for it, whatever family, generation or architecture that type belongs to: each place that
/// offers the type, on each payment option, for each term, every offering echoing the type,
/// the class and the product description the request named and carrying an id of its own.
#[tokio::test]
async fn every_instance_type_the_region_offers_has_its_published_offerings() {
    let (router, _engine) = super::ec2_query::emulator();

    for instance_type in CATALOG_TYPES {
        let case = format!("the catalog for {instance_type}");
        assert!(
            region_offers(&router, &case, instance_type).await,
            "case {case:?}: this row is about a type the Region offers, and \
             DescribeInstanceTypeOfferings reports none"
        );
        let reported_offerings = reported(&router, &case, &one_type(instance_type, STANDARD)).await;
        assert!(
            !reported_offerings.is_empty(),
            "case {case:?}: a type the Region offers has offerings, got none"
        );
        let keys: BTreeSet<(String, String, i64)> =
            reported_offerings.iter().map(Offering::key).collect();
        let expected = expected_keys(&router, &case, instance_type).await;
        assert_eq!(
            keys.len(),
            reported_offerings.len(),
            "case {case:?}: each place, payment option and term is offered once, got {} \
             offerings for {} keys",
            reported_offerings.len(),
            keys.len()
        );
        assert_eq!(
            keys, expected,
            "case {case:?}: expected exactly the published product; missing {:?}, unexpected {:?}",
            expected.difference(&keys).collect::<Vec<_>>(),
            keys.difference(&expected).collect::<Vec<_>>()
        );
        for offering in &reported_offerings {
            assert_eq!(
                (
                    offering.instance_type.as_str(),
                    offering.offering_class.as_str(),
                    offering.product_description.as_str()
                ),
                (instance_type, STANDARD, LINUX_UNIX),
                "case {case:?}: expected the type, class and product the request named, got \
                 {offering:?}"
            );
            assert!(
                !offering.offering_id.is_empty(),
                "case {case:?}: every offering carries an id, got {offering:?}"
            );
            assert!(
                TERMS.contains(&offering.duration),
                "case {case:?}: a term is one of {TERMS:?} seconds, got {offering:?}"
            );
        }
    }
}

/// The catalog holds offerings of an instance type EXACTLY when the Region offers that type:
/// the same query that reports the published product for an offered type reports an empty list
/// — a 200, not a refusal — for a type the Region offers in no location.
#[tokio::test]
async fn offerings_exist_exactly_where_the_region_offers_the_instance_type() {
    let (router, _engine) = super::ec2_query::emulator();

    let mut offered_rows = 0usize;
    let mut unoffered_rows = 0usize;
    for instance_type in PUBLICATION_TYPES {
        let case = format!("the catalog for {instance_type}");
        let offered = region_offers(&router, &case, instance_type).await;
        let reported_offerings = reported(&router, &case, &one_type(instance_type, STANDARD)).await;
        assert_eq!(
            !reported_offerings.is_empty(),
            offered,
            "case {case:?}: DescribeInstanceTypeOfferings reports this type offered: {offered}, \
             so the catalog must hold offerings of it: {offered} — got {} offering(s)",
            reported_offerings.len()
        );
        if offered {
            offered_rows += 1;
        } else {
            unoffered_rows += 1;
        }
    }
    assert!(
        offered_rows > 0 && unoffered_rows > 0,
        "the rule has two sides, so the table must cover both: {offered_rows} offered row(s) \
         and {unoffered_rows} unoffered one(s)"
    );
}

// ---------------------------------------------------------------------------
// What an id the catalog does not hold names
// ---------------------------------------------------------------------------

/// An instance type this Region offers in no location, taken from [`PUBLICATION_TYPES`] by
/// asking `DescribeInstanceTypeOfferings` — so the refusal rows below are about a type the
/// Region really does not offer rather than one named here as if it did.
async fn unoffered_instance_type(router: &MultiServiceRouter, case: &str) -> String {
    for instance_type in PUBLICATION_TYPES {
        if !region_offers(router, case, instance_type).await {
            return instance_type.to_string();
        }
    }
    panic!("case {case:?}: this Region offers every type of {PUBLICATION_TYPES:?}, so there is no unpublished offering to name")
}

/// The terms of one offering of `instance_type`, of Regional scope: a place every Region has,
/// so what decides whether the offering exists is whether the Region offers the type.
fn regional_terms(instance_type: &str, offering_class: &str) -> ReservedInstancesOfferingTerms {
    ReservedInstancesOfferingTerms {
        instance_type: instance_type.to_string(),
        availability_zone: None,
        product_description: LINUX_UNIX.to_string(),
        offering_class: offering_class.to_string(),
        offering_type: PAYMENT_OPTIONS[0].to_string(),
        duration_seconds: TERMS[0],
        fixed_price: PRICE,
        usage_price: 0.0,
    }
}

/// The refusal an id this service publishes no offering under gets, as the code and the
/// message it carries.
fn expected_refusal(offering_id: &str) -> (String, String) {
    (
        INVALID_RESERVED_INSTANCES_OFFERING_ID.to_string(),
        format!(
            "The Reserved Instances offering ID '{id}' does not exist",
            id = echoed_resource_id(offering_id)
        ),
    )
}

/// Assert that `body` is that refusal, answered with HTTP 400.
fn assert_no_such_offering(case: &str, status: u16, body: &str, offering_id: &str) {
    let (code, message) = expected_refusal(offering_id);
    assert_eq!(
        (status, error_code(body), error_message(body)),
        (400, code, message),
        "case {case:?}: expected the refusal an id no offering is published under gets, got \
         {status} with body {body}"
    );
}

/// The `ReservedInstancesId`s the account holds, as `DescribeReservedInstances` reports them.
async fn held_reserved_instances(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(router, REGION, "DescribeReservedInstances", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeReservedInstances must report what the account holds, got \
         {status} with body {body}"
    );
    elements(&body, "reservedInstancesId")
}

/// Seed one Convertible Reserved Instance that is in effect and worth nothing to give up, and
/// answer its id: what the exchange operations need before they look at a target offering.
fn seed_convertible(engine: &engine::InMemoryEngine) -> String {
    engine
        .state::<Ec2State>()
        .lock()
        .insert_reserved_instances(ReservedInstancesSpec {
            instance_type: "m5.large".to_string(),
            availability_zone: None,
            region: REGION.to_string(),
            instance_count: 1,
            duration_seconds: TERMS[0],
            offering_class: CONVERTIBLE.to_string(),
            offering_type: PAYMENT_OPTIONS[0].to_string(),
            product_description: LINUX_UNIX.to_string(),
            state: RESERVED_INSTANCE_STATE_ACTIVE.to_string(),
            start: SystemTime::now(),
            fixed_price: 0.0,
            usage_price: 0.0,
        })
        .expect("the store has room for the one purchase this suite seeds")
}

/// The id of one offering the catalog really publishes for `offering_class`, taken from the
/// describe's own answer so the control rows name an offering this service reported.
async fn published_offering_id(
    router: &MultiServiceRouter,
    case: &str,
    offering_class: &str,
) -> String {
    let reported_offerings = reported(router, case, &one_type("m5.large", offering_class)).await;
    reported_offerings
        .into_iter()
        .find(|offering| offering.availability_zone.is_none())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the catalog publishes a Regional offering of m5.large")
        })
        .offering_id
}

/// A `ReservedInstancesOfferingId` carrying the terms of an offering the Region publishes no
/// offering for names nothing: the describe refuses it, and so does the purchase — which mints
/// no Reserved Instance for it — while the id of an offering the catalog really publishes is
/// served and bought.
#[tokio::test]
async fn an_id_for_a_type_the_region_does_not_offer_names_no_offering() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "an offering id for a type the Region does not offer";

    let instance_type = unoffered_instance_type(&router, case).await;
    let unpublished = encode_reserved_instances_offering_id(&regional_terms(&instance_type, STANDARD));

    // The describe resolves an id the same way it publishes the catalog, so an id it never
    // reported is refused rather than echoed back as an offering.
    let (status, body) = describe(&router, &[param("ReservedInstancesOfferingId.1", &unpublished)]).await;
    assert_no_such_offering(case, status, &body, &unpublished);

    // And the purchase buys nothing: a success here would hold a reservation for an offering
    // no describe can report.
    let (status, body) = call(
        &router,
        REGION,
        "PurchaseReservedInstancesOffering",
        &[
            param("ReservedInstancesOfferingId", &unpublished),
            param("InstanceCount", "1"),
        ],
    )
    .await;
    assert_no_such_offering(case, status, &body, &unpublished);
    assert_eq!(
        held_reserved_instances(&router, case).await,
        Vec::<String>::new(),
        "case {case:?}: a refused purchase must hold no Reserved Instance"
    );

    // The control: the id of an offering the catalog DOES publish is served and bought, so the
    // refusal above is about what the Region offers rather than about the form of an id.
    let control = "an offering id the catalog publishes";
    let published = published_offering_id(&router, control, STANDARD).await;
    let reported_offerings = reported(
        &router,
        control,
        &[param("ReservedInstancesOfferingId.1", &published)],
    )
    .await;
    assert_eq!(
        reported_offerings
            .iter()
            .map(|offering| offering.offering_id.clone())
            .collect::<Vec<_>>(),
        vec![published.clone()],
        "case {control:?}: expected the one offering the id names, got {reported_offerings:?}"
    );
    let (status, body) = call(
        &router,
        REGION,
        "PurchaseReservedInstancesOffering",
        &[
            param("ReservedInstancesOfferingId", &published),
            param("InstanceCount", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {control:?}: a published offering can be purchased, got {status} with body {body}"
    );
    assert_eq!(
        held_reserved_instances(&router, control).await.len(),
        1,
        "case {control:?}: the purchase holds one Reserved Instance"
    );
}

/// The exchange operations resolve a target offering id through the same catalog: a quote
/// cannot price an offering the Region publishes none of, and an accept mints nothing for one
/// — while the id of an offering the catalog really publishes is quoted and accepted.
#[tokio::test]
async fn an_exchange_into_a_type_the_region_does_not_offer_names_no_offering() {
    let (router, engine) = super::ec2_query::emulator();
    let case = "an exchange into a type the Region does not offer";

    let held = seed_convertible(&engine);
    let instance_type = unoffered_instance_type(&router, case).await;
    let unpublished =
        encode_reserved_instances_offering_id(&regional_terms(&instance_type, CONVERTIBLE));

    for action in [
        "GetReservedInstancesExchangeQuote",
        "AcceptReservedInstancesExchangeQuote",
    ] {
        let case = format!("{case}, through {action}");
        let (status, body) = call(
            &router,
            REGION,
            action,
            &[
                param("ReservedInstanceId.1", &held),
                param("TargetConfiguration.1.OfferingId", &unpublished),
            ],
        )
        .await;
        assert_no_such_offering(&case, status, &body, &unpublished);
        assert_eq!(
            held_reserved_instances(&router, &case).await,
            vec![held.clone()],
            "case {case:?}: a refused exchange leaves the account holding what it held"
        );
    }

    // The control: the same calls against an offering the catalog publishes are served, so the
    // refusals above are about what the Region offers rather than about the exchange itself.
    let control = "an exchange into an offering the catalog publishes";
    let published = published_offering_id(&router, control, CONVERTIBLE).await;
    for action in [
        "GetReservedInstancesExchangeQuote",
        "AcceptReservedInstancesExchangeQuote",
    ] {
        let control = format!("{control}, through {action}");
        let (status, body) = call(
            &router,
            REGION,
            action,
            &[
                param("ReservedInstanceId.1", &held),
                param("TargetConfiguration.1.OfferingId", &published),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {control:?}: a published Convertible offering can be exchanged into, got \
             {status} with body {body}"
        );
    }
}
