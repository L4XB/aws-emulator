// SPDX-License-Identifier: CC0-1.0

//! The sample-policy catalog as it reaches the WIRE: which request shape selects the
//! catalog form of `DescribeLoadBalancerPolicies`, and whether everything the handler
//! projects survives the awsQuery response document whole.
//!
//! `super::sample_policy_catalog` asserts WHAT the catalog describes — the published
//! policies, their attribute set and each attribute's value. This suite asserts the two
//! things that sit on either side of that projection, which is where a catalog can be
//! served correctly and still never be seen by a client:
//!
//! * the catalog form is chosen by the ABSENCE of `LoadBalancerName` alone, never by
//!   anything else the envelope carries. The Query front door this model shares with the
//!   ELBv2 model routes on the `Version` field (`src/service/api_version.rs`), and both
//!   forms that resolve to THIS model — an envelope naming its API version and an envelope
//!   naming no version at all — must answer the same whole catalog.
//! * every description reaches the wire whole: the answer carries the `PolicyDescriptions`
//!   list ONCE, with one `member` element per published sample policy, each carrying
//!   `PolicyName`, `PolicyTypeName` and one `PolicyAttributeDescriptions` `member` per
//!   attribute of the policy type. The counts are taken from the RAW body, so a list
//!   written without its `member` wrapping — which would land every entry outside the
//!   modelled path a client reads — or one the writer truncated, is caught where a parsed
//!   read of the first element would not notice.
//!
//! The expected counts are the PUBLISHED tables the sibling suite writes out
//! independently of the service's own catalog, so this suite cannot grade the data against
//! itself. Every request goes through the awsQuery protocol on the multi-service router
//! (see `super::wire`), so what is asserted is the emulator's HTTP behaviour.

use super::sample_policy_catalog::{PUBLISHED_ATTRIBUTE_NAMES, PUBLISHED_SAMPLE_POLICY_NAMES};
use super::wire::{
    describe_samples_at, emulator, members, parse, reported, Reported, Wire, API_VERSION,
};
use service_com_amazonaws_elasticloadbalancing_elasticloadbalancing_v7::state::{
    SAMPLE_POLICY_NAME_PREFIX, SSL_NEGOTIATION_POLICY_TYPE,
};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for. A sample policy belongs to no load
/// balancer and no region, so the region only has to be one a request can be signed for.
const REGION: &str = "us-east-1";

/// The forms of a Classic envelope that resolve to THIS model, as
/// `src/service/api_version.rs` states them: one naming this model's API version, and one
/// naming no version at all (a request that states no version has stated nothing to
/// disagree with).
const CLASSIC_ENVELOPE_FORMS: &[(&str, Option<&str>)] = &[
    (
        "the envelope names this model's API version",
        Some(API_VERSION),
    ),
    ("the envelope names no version at all", None),
];

/// The catalog form of the call, in an envelope naming `version`.
async fn catalog_form(
    router: &MultiServiceRouter,
    version: Option<&str>,
    policy_names: &[&str],
) -> Wire {
    describe_samples_at(router, REGION, version, policy_names).await
}

#[tokio::test]
async fn the_catalog_form_is_chosen_by_the_absent_load_balancer_name_at_either_served_version() {
    let router = emulator();

    // The rows differ along BOTH dimensions the form depends on: which Classic envelope the
    // request is in, and how many sample policies `PolicyNames` names (none, one, two). The
    // answer must be the same catalog, projected the same way, in every combination.
    let selections: &[(&str, &[&str])] = &[
        ("naming no policy", &[]),
        (
            "naming one policy",
            &["ELBSample-ELBSecurityPolicy-2011-08"],
        ),
        (
            "naming two policies",
            &[
                "ELBSample-OpenSSLDefaultCipherPolicy",
                "ELBSample-ELBSecurityPolicy-TLS-1-2-2017-01",
            ],
        ),
    ];

    for (selection, names) in selections {
        let mut answered: Option<Vec<Reported>> = None;
        for (form, version) in CLASSIC_ENVELOPE_FORMS {
            let case = format!("{selection}, {form}");
            let answer = catalog_form(&router, *version, names).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: a describe naming no load balancer is the catalog form and \
                 must succeed, got {}",
                answer.body
            );
            let described = reported(&answer);
            // The published catalog's size when the request names no policy, the named
            // subset otherwise.
            let expected_count = if names.is_empty() {
                PUBLISHED_SAMPLE_POLICY_NAMES.len()
            } else {
                names.len()
            };
            assert_eq!(
                described.len(),
                expected_count,
                "case {case:?}: the catalog form reports one description per selected sample \
                 policy, got {:?}",
                described
                    .iter()
                    .map(|policy| policy.policy_name.as_str())
                    .collect::<Vec<&str>>()
            );
            for policy in &described {
                assert!(
                    PUBLISHED_SAMPLE_POLICY_NAMES.contains(&policy.policy_name.as_str()),
                    "case {case:?}: every description names a published sample policy, got \
                     {:?}",
                    policy.policy_name
                );
                assert!(
                    policy.policy_name.starts_with(SAMPLE_POLICY_NAME_PREFIX),
                    "case {case:?}: a sample policy's name carries the documented prefix \
                     {SAMPLE_POLICY_NAME_PREFIX:?}, got {:?}",
                    policy.policy_name
                );
                assert_eq!(
                    policy.policy_type_name, SSL_NEGOTIATION_POLICY_TYPE,
                    "case {case:?}: a sample policy configures SSL negotiation, got {:?}",
                    policy.policy_type_name
                );
                assert_eq!(
                    policy.attribute_names, PUBLISHED_ATTRIBUTE_NAMES,
                    "case {case:?}: {:?} is described by the whole published attribute set of \
                     its policy type, got {:?}",
                    policy.policy_name, policy.attribute_names
                );
            }
            // The version the envelope names decides WHICH MODEL serves the request, never
            // what the catalog form answers, so both forms answer the same document content.
            match &answered {
                None => answered = Some(described),
                Some(first) => assert_eq!(
                    &described, first,
                    "case {case:?}: both Classic envelope forms are served out of this model, \
                     so they must answer the same catalog"
                ),
            }
        }
    }
}

#[tokio::test]
async fn every_projected_description_reaches_the_wire_whole() {
    let router = emulator();
    // The published tables, not the service's own catalog: one description per published
    // sample policy, each carrying one entry per published attribute of the policy type, so
    // the whole answer carries their product — which is what counting the raw elements
    // below checks.
    let descriptions = PUBLISHED_SAMPLE_POLICY_NAMES.len();
    let attributes_per_description = PUBLISHED_ATTRIBUTE_NAMES.len();

    for (form, version) in CLASSIC_ENVELOPE_FORMS {
        let answer = catalog_form(&router, *version, &[]).await;
        assert_eq!(
            answer.status, 200,
            "case {form:?}: the catalog form must succeed, got {}",
            answer.body
        );
        let body = &answer.body;

        // The LIST is written once, its entries inside it: a list written flattened would
        // repeat this element once per entry, putting every entry outside the
        // `PolicyDescriptions.member` path a client reads.
        for element in ["<PolicyDescriptions>", "</PolicyDescriptions>"] {
            assert_eq!(
                body.matches(element).count(),
                1,
                "case {form:?}: the answer opens the list once and writes its entries inside \
                 it, got {} {element} elements in {body}",
                body.matches(element).count()
            );
        }
        // One entry per published sample policy, each with its name, its policy type and its
        // own attribute list — counted on the raw body, so an entry the writer dropped after
        // the first is caught.
        for (element, expected) in [
            ("<PolicyName>", descriptions),
            ("<PolicyTypeName>", descriptions),
            ("<PolicyAttributeDescriptions>", descriptions),
            ("<AttributeName>", descriptions * attributes_per_description),
            ("<AttributeValue>", descriptions * attributes_per_description),
        ] {
            assert_eq!(
                body.matches(element).count(),
                expected,
                "case {form:?}: the answer carries {expected} {element} elements, got {} in \
                 {body}",
                body.matches(element).count()
            );
        }

        // And the same counts read through the modelled path, so the elements above are the
        // ones a client reaches rather than elements of some other list.
        let doc = parse(body);
        let described = members(answer.result(&doc), "PolicyDescriptions");
        assert_eq!(
            described.len(),
            descriptions,
            "case {form:?}: the modelled path carries one member per published sample policy, \
             got {body}"
        );
        for description in &described {
            assert_eq!(
                members(description, "PolicyAttributeDescriptions").len(),
                attributes_per_description,
                "case {form:?}: every description carries the whole published attribute set \
                 of its policy type, got {body}"
            );
        }
    }
}
