// SPDX-License-Identifier: CC0-1.0

//! The HEADER NAMES a published ORIGIN REQUEST policy lists, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The rule under test: a policy Amazon Web Services published is AWS's own configuration
//! document, served back as it stands, and every entry of the published origin-request-policy
//! catalogue states the headers it forwards OF THE VIEWER'S REQUEST in the NORMALISED form of an
//! HTTP field name — lowercase — so a client that compares a published policy's forwarded-header
//! list byte for byte reads the same spelling the service reports, whichever read answers it. The
//! names themselves are the ones the published catalogue states; what this suite holds them to is
//! their SPELLING, which is why it asserts over every entry of the catalogue rather than over a
//! chosen few. The headers CLOUDFRONT adds of its own are the other half of the rule: those are
//! stated in the canonical form CloudFront writes its namespace in, which is
//! [`crate::published_policy_header_names`]'s, as are the published CACHE policies whose Amplify
//! family states its cache-key headers in the canonical casing.
//!
//! The rows differ along what the rule generalises over: the header behaviour that carries a list
//! of viewer headers (`whitelist`, `allExcept`), the length of the list (one name, a few) and the
//! reader the list is read back through (the listing and the single-policy read). The spelled-out
//! table below covers entries the issue that prompted this suite did not cite.
//!
//! Source of the table: the CloudFront Developer Guide's list of managed origin request policies
//! ("Using the managed origin request policies") and the catalogue a recorded
//! `ListOriginRequestPolicies` answers with, which state each policy's name and the headers it
//! names; the model carries no list of them
//! (`smithy_query(query="shape",shape="OriginRequestPolicyType")` admits only the two type
//! values).
//!
//! The wire harness is the one [`crate::distribution_lifecycle`] builds, and the catalogue
//! readers are the ones [`crate::published_policy_header_names`] shares.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    is_cloudfront_header, MANAGED_ORIGIN_REQUEST_POLICIES,
};

use crate::distribution_lifecycle::emulator;
use crate::published_policy_header_names::{get_listing, header_names, is_field_name};

/// One spelled-out row: the published policy's name and the headers it names, in the order the
/// catalogue states them. Source: the Developer Guide's managed origin request policy list (see
/// the module docs). `Managed-UserAgentRefererHeaders`, `Managed-AllViewerExceptHostHeader` and
/// `Managed-CORS-CustomOrigin` are entries the issue behind this suite did not cite.
const PUBLISHED_HEADER_LISTS: &[(&str, &[&str])] = &[
    ("Managed-UserAgentRefererHeaders", &["referer", "user-agent"]),
    ("Managed-AllViewerExceptHostHeader", &["host"]),
    (
        "Managed-CORS-S3Origin",
        &[
            "origin",
            "access-control-request-headers",
            "access-control-request-method",
        ],
    ),
    ("Managed-CORS-CustomOrigin", &["origin"]),
];

/// Every header name the published origin-request-policy catalogue states is a well-formed HTTP
/// field name, and every one of them naming a header of the VIEWER's request is in the normalised
/// form, as the state the listings read reports it.
#[tokio::test]
async fn every_published_origin_request_policy_names_its_headers_in_the_normalised_form() {
    for managed in MANAGED_ORIGIN_REQUEST_POLICIES {
        for header in managed.headers {
            assert!(
                is_field_name(header),
                "case {}: expected a well-formed HTTP field name, got {header:?}",
                managed.name
            );
            if is_cloudfront_header(header) {
                // A header CloudFront adds of its own is stated in CloudFront's own casing, and
                // the exact list and spelling of those is asserted by
                // [`crate::published_policy_header_names`] — which is the check that replaces
                // this one for them, so the exemption cannot widen without coverage.
                continue;
            }
            assert_eq!(
                *header,
                header.to_ascii_lowercase(),
                "case {}: expected the normalised form of the field name, got {header:?}",
                managed.name
            );
        }
    }
}

/// The listing that serves the published catalogue reports every viewer-header name in that same
/// normalised form, over the wire.
#[tokio::test]
async fn a_published_catalogue_listing_reports_normalised_header_names() {
    let router = emulator();

    let listed = get_listing(&router, "origin-request-policy", "?Type=managed").await;
    assert_eq!(
        listed.status, 200,
        "case the published origin request policies: expected HTTP 200 from the listing, got {} \
         with {}",
        listed.status, listed.raw
    );
    let names = header_names(&listed);
    assert!(
        !names.is_empty(),
        "case the published origin request policies: expected the catalogue to name headers, got {}",
        listed.raw
    );
    for name in names.iter().filter(|name| !is_cloudfront_header(name)) {
        assert_eq!(
            name,
            &name.to_ascii_lowercase(),
            "case the published origin request policies: expected the normalised form of the \
             field name, got {name:?} in {}",
            listed.raw
        );
    }
}

/// Each spelled-out published policy is served with exactly the headers the published
/// catalogue states for it, in the catalogue's order, through the single-policy read.
#[tokio::test]
async fn a_published_policy_is_served_with_the_headers_the_catalogue_states() {
    let router = emulator();

    for (name, headers) in PUBLISHED_HEADER_LISTS {
        // The entry is located by NAME, so the row states what the catalogue publishes
        // rather than restating an identifier the crate already holds.
        let id = MANAGED_ORIGIN_REQUEST_POLICIES
            .iter()
            .find(|managed| managed.name == *name)
            .map(|managed| managed.id)
            .unwrap_or_else(|| panic!("case {name}: the published catalogue holds no such entry"));

        let read = get_listing(&router, &format!("origin-request-policy/{id}"), "").await;
        assert_eq!(
            read.status, 200,
            "case {name}: expected HTTP 200 from the read of {id}, got {} with {}",
            read.status, read.raw
        );
        let served = header_names(&read);
        let published: Vec<String> = headers.iter().map(|header| (*header).to_string()).collect();
        assert_eq!(
            served, published,
            "case {name}: expected the published header list {published:?}, got {served:?} in {}",
            read.raw
        );
    }
}
