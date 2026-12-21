// SPDX-License-Identifier: CC0-1.0

//! RULE: a listing positioned at a DNS NAME judges that name against the domain-name format
//! before it reports anything, because the modelled `@length` on a `DNSName` member bounds
//! the request FIELD (`DNSName`, `len 0..1024`) and not the names DNS itself admits — a
//! label of at most 63 octets and a whole name of at most 255, the format every `DNSName`
//! member's documentation points at. A value inside the field bound that is no domain name
//! positions nothing, so it is refused (`InvalidInput`, HTTP 400) rather than read as "start
//! from the beginning".
//!
//! The listings this suite drives are the two positioned at a `StartRecordName`:
//! `ListResourceRecordSets` and `ListResourceRecordSetProtections`. Each words the refusal
//! the way this API words it for that operation — the record-set listing states the rule that
//! was broken and the part that broke it (`FATAL problem: <rule> encountered with '<part>'`,
//! the vocabulary every path of this service that judges a submitted name states), and the
//! protections listing states the name it could not use (`Invalid DNS name: <name>`) — and a
//! refusal's text belongs to the operation that answers it.
//!
//! The rows span what the rule generalises over: each rule of the format (a label past its
//! own bound, a whole name past its bound, an empty label), names at and past each published
//! bound, and the control of names the format admits — which are served.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a Route 53
//! client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::record_set_protection::invalid_dns_name_message;
use service_com_amazonaws_route53_awsdnsv20130401::state::{
    invalid_domain_name_message, MAX_DNS_LABEL_OCTETS, MAX_DNS_NAME_OCTETS,
};

use crate::hosted_zone_records::{call, create_zone_ok, router, Reply};

/// The one input error this service's model declares for an input it cannot use.
const INVALID_INPUT: &str = "InvalidInput";

/// The zone every listing below is read on.
const APEX: &str = "start-name.example.com";

/// A name of `labels` labels of `octets` characters each — the shape of a name that tests a
/// published bound, whichever bound it is about.
fn name_of(labels: usize, octets: usize) -> String {
    let label = "a".repeat(octets);
    (0..labels).map(|_| label.clone()).collect::<Vec<String>>().join(".")
}

/// `name` as a query parameter spells it: the one character of these fixtures that a URI
/// may not carry raw, percent-encoded the way a client encodes it.
fn encoded(name: &str) -> String {
    name.replace(' ', "%20")
}

/// `ListResourceRecordSets` for `zone`, positioned at `name`.
async fn list_record_sets(router: &MultiServiceRouter, zone: &str, name: &str) -> Reply {
    call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone}/rrset?name={}", encoded(name)),
        "",
    )
    .await
}

/// `ListResourceRecordSetProtections` for `zone`, positioned at `name`.
async fn list_protections(router: &MultiServiceRouter, zone: &str, name: &str) -> Reply {
    call(
        router,
        "GET",
        &format!(
            "/2013-04-01/hostedzone/{zone}/rrsetprotection?name={}",
            encoded(name)
        ),
        "",
    )
    .await
}

/// The names the format does NOT admit, each with the rule it breaks.
///
/// The rows are read off the published format, one per rule and one past each bound: the
/// whole-name bound ([`MAX_DNS_NAME_OCTETS`], counted with the dot that ends each label), the
/// label bound ([`MAX_DNS_LABEL_OCTETS`]) and a label with no octets at all.
fn malformed_names() -> Vec<(&'static str, String)> {
    vec![
        (
            "sixteen full labels, which is past the whole-name bound",
            name_of(16, MAX_DNS_LABEL_OCTETS),
        ),
        (
            "one label past every bound at once",
            name_of(1, MAX_DNS_NAME_OCTETS),
        ),
        (
            "a label one octet past the label bound",
            format!("{}.example.com", "a".repeat(MAX_DNS_LABEL_OCTETS + 1)),
        ),
        (
            "fifteen full labels and one past the label bound",
            format!(
                "{}.{}",
                name_of(15, MAX_DNS_LABEL_OCTETS),
                "a".repeat(MAX_DNS_LABEL_OCTETS + 1)
            ),
        ),
        ("an empty label in the middle", "a..example.com".to_string()),
        (
            "an empty label past the root dot",
            "a.example.com..".to_string(),
        ),
    ]
}

/// The names the format DOES admit, which both listings serve.
fn usable_names() -> Vec<(&'static str, String)> {
    vec![
        ("a name of the zone", format!("www.{APEX}")),
        ("a label AT the label bound", format!("{}.{APEX}", "a".repeat(MAX_DNS_LABEL_OCTETS))),
        (
            "a whole name at the whole-name bound",
            // Each label costs its own octets plus the dot that ends it, so four labels of
            // 62 characters plus the root dot is exactly the bound.
            name_of(4, (MAX_DNS_NAME_OCTETS / 4) - 1),
        ),
    ]
}

#[tokio::test]
async fn the_record_set_listing_refuses_a_start_name_that_is_no_domain_name() {
    let router = router();
    let zone = create_zone_ok(&router, APEX, "start-name-record-sets").await;

    // The sentence this API states for the whole-name rule, written out here rather than
    // taken from the implementation, so the wording is pinned independently of the helper
    // that builds it.
    let over_the_name_bound = name_of(16, MAX_DNS_LABEL_OCTETS);
    let refused = list_record_sets(&router, &zone, &over_the_name_bound).await;
    assert_eq!(
        refused.first("Error/Message").unwrap_or_default(),
        format!(
            "FATAL problem: DomainNameTooLong (Domain name is too long) encountered with \
             '{over_the_name_bound}'"
        ),
        "case \"the whole-name rule\": expected the sentence this API states for it; body {}",
        refused.body
    );
    // And the label rule's own, which names a different rule and quotes the LABEL that broke
    // it rather than the whole name.
    let over_the_label_bound = format!("{}.example.com", "a".repeat(MAX_DNS_LABEL_OCTETS + 1));
    let refused = list_record_sets(&router, &zone, &over_the_label_bound).await;
    assert_eq!(
        refused.first("Error/Message").unwrap_or_default(),
        format!(
            "FATAL problem: DomainLabelTooLong (Domain label is too long) encountered with \
             '{}'",
            "a".repeat(MAX_DNS_LABEL_OCTETS + 1)
        ),
        "case \"the label rule\": expected the sentence this API states for it; body {}",
        refused.body
    );

    for (case, name) in malformed_names() {
        let refused = list_record_sets(&router, &zone, &name).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, INVALID_INPUT),
            "case {case:?}: expected 400 {INVALID_INPUT}, got {} with body {}",
            refused.status,
            refused.body
        );
        let expected = invalid_domain_name_message(&name)
            .unwrap_or_else(|| panic!("case {case:?}: the fixture name must break the format"));
        assert_eq!(
            refused.first("Error/Message").unwrap_or_default(),
            expected,
            "case {case:?}: expected the refusal naming the rule and what broke it; body {}",
            refused.body
        );
        assert!(
            refused.first("ResourceRecordSets").is_none(),
            "case {case:?}: a refused listing must report no record set; body {}",
            refused.body
        );
    }

    for (case, name) in usable_names() {
        let served = list_record_sets(&router, &zone, &name).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: a name the format admits must be served, got {} with body {}",
            served.status, served.body
        );
    }
}

#[tokio::test]
async fn the_protection_listing_refuses_the_same_names_in_its_own_words() {
    let router = router();
    let zone = create_zone_ok(&router, APEX, "start-name-protections").await;

    for (case, name) in malformed_names() {
        let refused = list_protections(&router, &zone, &name).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, INVALID_INPUT),
            "case {case:?}: expected 400 {INVALID_INPUT}, got {} with body {}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.first("Error/Message").unwrap_or_default(),
            invalid_dns_name_message(&name),
            "case {case:?}: expected the refusal naming the name it could not use; body {}",
            refused.body
        );
        assert!(
            refused.first("ResourceRecordSetProtections/member").is_none(),
            "case {case:?}: a refused listing must report no protection; body {}",
            refused.body
        );
    }

    for (case, name) in usable_names() {
        let served = list_protections(&router, &zone, &name).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: a name the format admits must be served, got {} with body {}",
            served.status, served.body
        );
    }
}
