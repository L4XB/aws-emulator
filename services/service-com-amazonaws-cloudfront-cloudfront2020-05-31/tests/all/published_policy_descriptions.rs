// SPDX-License-Identifier: CC0-1.0

//! The DESCRIPTIONS and the PLACES the published policy catalogues state, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The rule under test: a policy Amazon Web Services published is AWS's own reference data, the
//! same in every account and region — its identifier, its name and the description it carries are
//! AWS's fixed text and its place in the catalogue is AWS's own — so a listing of the published
//! kind serves each entry under that text, at that place, and reports as many entries as it
//! serves, and a single-policy read answers with the same text. Nothing a caller does changes one,
//! so no read may rewrite, renumber or reorder the catalogue.
//!
//! The rows differ along what the rule generalises over: the family the entry belongs to (cache
//! policies and origin request policies, the two catalogues whose entries this report cited), the
//! form of the published description (a sentence ending in a full stop, one without, the terse
//! `Policy for <origin> Origin` form, and a description two entries share), the place the entry
//! holds (the head of the catalogue, its middle, and entries the catalogue states a description
//! for without this report stating a place), and the reader the description is read back through
//! (the listing of the whole catalogue and the single-policy read). Most rows are entries no
//! report cited.
//!
//! One shape the Amplify family's descriptions take is itself part of the rule: a revised (`-V2`)
//! entry states the SAME description as the entry it revises, because a description states the
//! kind of content a policy is for and a revision changes the cache key rather than that kind.
//!
//! Source of the tables: the catalogue a recorded managed listing answers with, which states each
//! entry's identifier, name, description and place; the model carries no list of them
//! (`smithy_query(query="shape",shape="CachePolicyType")` and
//! `smithy_query(query="shape",shape="OriginRequestPolicyType")` admit only the two type values,
//! and `CachePolicyConfig$Comment` / `OriginRequestPolicyConfig$Comment` constrain no text).
//!
//! The wire harness is the one [`crate::distribution_lifecycle`] builds, and the catalogue reader
//! is [`crate::published_policy_header_names`]'s.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    CACHE_POLICY_TYPE_MANAGED, MANAGED_CACHE_POLICIES, MANAGED_ORIGIN_REQUEST_POLICIES,
    ORIGIN_REQUEST_POLICY_TYPE_MANAGED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{emulator, Answer, Node};
use crate::published_policy_header_names::get_listing;

/// `(Id, Name, Comment)` as one published entry states them — the three pieces of AWS's own
/// text this suite holds a catalogue to.
type Entry = (String, String, String);

// ---------------------------------------------------------------------------
// One family, described so both can be driven by the same walk
// ---------------------------------------------------------------------------

/// What differs between the two published families: where their listing lives, how a page item
/// is named, the `Type` a published entry reports, and the catalogue the crate serves.
struct Family {
    /// The case name this family is reported under.
    case: &'static str,
    /// The path segment the family's operations live under.
    path: &'static str,
    /// The element one page item is wrapped in.
    summary: &'static str,
    /// The element inside a summary that carries the policy itself.
    policy: &'static str,
    /// The element inside a policy that carries its configuration.
    config: &'static str,
    /// The `Type` a policy Amazon Web Services published reports.
    managed: &'static str,
    /// The entries the crate publishes, in the order it publishes them.
    catalogue: Vec<Entry>,
}

/// The published cache-policy family.
fn cache_policy_family() -> Family {
    Family {
        case: "cache policies",
        path: "cache-policy",
        summary: "CachePolicySummary",
        policy: "CachePolicy",
        config: "CachePolicyConfig",
        managed: CACHE_POLICY_TYPE_MANAGED,
        catalogue: MANAGED_CACHE_POLICIES
            .iter()
            .map(|managed| {
                (
                    managed.id.to_string(),
                    managed.name.to_string(),
                    managed.comment.to_string(),
                )
            })
            .collect(),
    }
}

/// The published origin-request-policy family.
fn origin_request_family() -> Family {
    Family {
        case: "origin request policies",
        path: "origin-request-policy",
        summary: "OriginRequestPolicySummary",
        policy: "OriginRequestPolicy",
        config: "OriginRequestPolicyConfig",
        managed: ORIGIN_REQUEST_POLICY_TYPE_MANAGED,
        catalogue: MANAGED_ORIGIN_REQUEST_POLICIES
            .iter()
            .map(|managed| {
                (
                    managed.id.to_string(),
                    managed.name.to_string(),
                    managed.comment.to_string(),
                )
            })
            .collect(),
    }
}

impl Family {
    /// Every entry the family's managed listing reports, as `(Id, Name, Comment)`, in the order
    /// the page carries them.
    async fn listed(&self, router: &MultiServiceRouter) -> Vec<Entry> {
        let listed = self.listing(router).await;
        listed
            .root()
            .at("Items")
            .map(|items| {
                items
                    .children_named(self.summary)
                    .into_iter()
                    .map(|summary| self.summary_entry(summary))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `(Id, Name, Comment)` as ONE page item states them.
    fn summary_entry(&self, summary: &Node) -> Entry {
        let text = |path: String| summary.text_at(&path).unwrap_or_default().to_string();
        (
            text(format!("{}/Id", self.policy)),
            text(format!("{}/{}/Name", self.policy, self.config)),
            text(format!("{}/{}/Comment", self.policy, self.config)),
        )
    }

    /// The family's managed listing, asserted to have answered.
    async fn listing(&self, router: &MultiServiceRouter) -> Answer {
        let listed = get_listing(router, self.path, &format!("?Type={}", self.managed)).await;
        assert_eq!(
            listed.status,
            200,
            "case {}: expected HTTP 200 from the published listing, got {} with {}",
            self.case,
            listed.status,
            listed.raw
        );
        listed
    }

    /// `(Id, Name, Comment)` as the single-policy read of `id` reports them.
    async fn read(&self, router: &MultiServiceRouter, id: &str) -> Entry {
        let read = get_listing(router, &format!("{}/{id}", self.path), "").await;
        assert_eq!(
            read.status,
            200,
            "case {} ({id}): expected HTTP 200 from the single-policy read, got {} with {}",
            self.case,
            read.status,
            read.raw
        );
        let config = read.root().at(self.config).unwrap_or_else(|| {
            panic!(
                "case {} ({id}): the read carries no configuration: {}",
                self.case, read.raw
            )
        });
        (
            id.to_string(),
            config.text_at("Name").unwrap_or_default().to_string(),
            config.text_at("Comment").unwrap_or_default().to_string(),
        )
    }
}

// ---------------------------------------------------------------------------
// The published entries, written out from the catalogue AWS serves
// ---------------------------------------------------------------------------

/// One spelled-out row: `(Id, Name, Comment, place)` — the identifier, the name and the
/// description the published catalogue states for the entry, and the zero-based place the
/// published listing reports it at, for an entry whose place the catalogue states.
type PublishedEntry = (&'static str, &'static str, &'static str, Option<usize>);

/// The published CACHE policies whose description and place the catalogue states. Source: the
/// catalogue a recorded `ListCachePolicies(Type=managed)` answers with (see the module docs).
const PUBLISHED_CACHE_POLICIES: &[PublishedEntry] = &[
    (
        "658327ea-f89d-4fab-a63d-7e88639e58f6",
        "Managed-CachingOptimized",
        "Policy with caching enabled. Supports Gzip and Brotli compression.",
        Some(0),
    ),
    (
        "4135ea2d-6df8-44a3-9df3-4b5a84be39ad",
        "Managed-CachingDisabled",
        "Policy with caching disabled",
        Some(1),
    ),
    (
        "b2884449-e4de-46a7-ac36-70bc7f1ddd6d",
        "Managed-CachingOptimizedForUncompressedObjects",
        "Default policy when compression is disabled",
        Some(2),
    ),
    (
        "08627262-05a9-4f76-9ded-b50ca2e3a84f",
        "Managed-Elemental-MediaPackage",
        "Policy for Elemental MediaPackage Origin",
        Some(3),
    ),
    (
        "2e54312d-136d-493c-8eb9-b001f22f67d2",
        "Managed-Amplify",
        "Policy for Amplify Origin",
        Some(4),
    ),
    (
        "a6bad946-36c3-4c33-aa98-362c74a7fb13",
        "Managed-Amplify-DefaultNoCookies",
        "Default Amplify cache policy without cookies",
        Some(5),
    ),
    // The rest of the Amplify family. A revised (`-V2`) entry states the SAME description as
    // the entry it revises: the description states the kind of content the policy is for, and
    // a revision changes the cache key rather than that kind.
    (
        "4d1d2f1d-3a71-49ad-9e08-7ea5d843a556",
        "Managed-Amplify-Default",
        "Default Amplify cache policy",
        None,
    ),
    (
        "1b1c9610-973a-4fb9-9932-a6c274840887",
        "Managed-Amplify-Default-V2",
        "Default Amplify cache policy",
        None,
    ),
    (
        "17322e93-4707-445a-93bc-6c8c16621822",
        "Managed-Amplify-DefaultNoCookies-V2",
        "Default Amplify cache policy without cookies",
        None,
    ),
    (
        "1c6db51a-a33f-469a-8245-dae26771f530",
        "Managed-Amplify-ImageOptimization",
        "Amplify cache policy for image optimization",
        None,
    ),
    (
        "766eb028-1aff-4eb2-a5a4-2674e1538f26",
        "Managed-Amplify-ImageOptimization-V2",
        "Amplify cache policy for image optimization",
        None,
    ),
    (
        "7e5fad67-ee98-4ad0-b05a-394999eefc1a",
        "Managed-Amplify-StaticContent",
        "Amplify cache policy for static content",
        None,
    ),
    (
        "4c02794c-7c81-4ba1-8b5d-e05fb0f95ed8",
        "Managed-Amplify-StaticContent-V2",
        "Amplify cache policy for static content",
        None,
    ),
    // The first of the pair for an origin that states its own caching directives, published
    // WITHOUT the `Managed-` qualifier the entries above carry, and describing in a second
    // sentence whether the query string is in the cache key.
    //
    // Its `-QueryStrings` companion (4cc15a8a-d715-48a4-82b8-cc0b614638fe, the entry after it) is
    // deliberately NOT a row here: what the published listing reports for that entry's
    // description is not to hand, so a row stating one would hold the catalogue to a sentence no
    // listing states. Everything else that entry publishes — its name and its whole cache-key
    // configuration — is held by [`crate::published_cache_key_parameters`], and its place by the
    // whole-catalogue comparison below.
    (
        "83da9c7e-98b4-4e11-a168-04f0df8e2c65",
        "UseOriginCacheControlHeaders",
        "Policy for origins that return Cache-Control headers. Query strings are not included \
         in the cache key.",
        Some(13),
    ),
];

/// The published ORIGIN REQUEST policies whose description and place the catalogue states.
/// Source: the catalogue a recorded `ListOriginRequestPolicies(Type=managed)` answers with.
const PUBLISHED_ORIGIN_REQUEST_POLICIES: &[PublishedEntry] = &[
    (
        "acba4595-bd28-49b8-b9fe-13317c0390fa",
        "Managed-UserAgentRefererHeaders",
        "Policy to forward user-agent and referer headers to origin",
        Some(0),
    ),
    (
        "59781a5b-3903-41f3-afcb-af62929ccde1",
        "Managed-CORS-CustomOrigin",
        "Policy for custom origin with CORS",
        Some(1),
    ),
    (
        "88a5eaf4-2fd4-4709-b370-b4c650ea3fcf",
        "Managed-CORS-S3Origin",
        "Policy for S3 origin with CORS",
        Some(2),
    ),
    (
        "216adef6-5c7f-47e4-b989-5492eafa07d3",
        "Managed-AllViewer",
        "Policy to forward all parameters in viewer requests",
        Some(3),
    ),
    (
        "775133bc-15f2-49f9-abea-afb2e0bf67d2",
        "Managed-Elemental-MediaTailor-PersonalizedManifests",
        "Policy for Elemental MediaTailor Origin",
        Some(4),
    ),
    (
        "33f36d7e-f396-46d9-90e0-52428a34d9dc",
        "Managed-AllViewerAndCloudFrontHeaders-2022-06",
        "Policy to forward all parameters in viewer requests and all CloudFront headers as of \
         June 2022",
        Some(5),
    ),
    (
        "b689b0a8-53d0-40ab-baf2-68738e2966ac",
        "Managed-AllViewerExceptHostHeader",
        "Policy to forward all parameters in viewer requests except for the Host header",
        Some(6),
    ),
];

// ---------------------------------------------------------------------------
// The rules
// ---------------------------------------------------------------------------

/// Each spelled-out entry is served under the identifier, the name and the description the
/// published catalogue states for it, at the place the catalogue states, by the listing AND by
/// the single-policy read.
#[tokio::test]
async fn a_published_policy_is_served_with_the_description_the_catalogue_states() {
    for (family, rows) in [
        (cache_policy_family(), PUBLISHED_CACHE_POLICIES),
        (origin_request_family(), PUBLISHED_ORIGIN_REQUEST_POLICIES),
    ] {
        let router = emulator();
        let listed = family.listed(&router).await;

        for (id, name, comment, place) in rows {
            let case = format!("{} ({name})", family.case);
            let published = (
                (*id).to_string(),
                (*name).to_string(),
                (*comment).to_string(),
            );

            // Wherever the catalogue states the entry's place, the listing reports it there...
            if let Some(place) = place {
                let at = listed.get(*place).unwrap_or_else(|| {
                    panic!(
                        "case {case}: expected the published listing to report an entry at place \
                         {place}, got {listed:?}"
                    )
                });
                assert_eq!(
                    at, &published,
                    "case {case}: expected the published entry at place {place}, got {at:?}"
                );
            }

            // ...and the listing reports it under the published text wherever it stands.
            assert!(
                listed.contains(&published),
                "case {case}: expected the published entry {published:?} in the listing, got \
                 {listed:?}"
            );

            let read = family.read(&router, id).await;
            assert_eq!(
                read, published,
                "case {case}: expected the single-policy read to report the published name and \
                 description, got {read:?}"
            );
        }
    }
}

/// The published listing serves the WHOLE catalogue as it stands: every entry once, in the
/// catalogue's own order, each under the description its entry publishes, with `Quantity`
/// stating how many entries it served — so nothing renumbers, reorders or rewrites it.
#[tokio::test]
async fn the_published_listing_serves_the_catalogue_as_it_stands() {
    for family in [cache_policy_family(), origin_request_family()] {
        let router = emulator();
        let case = family.case;
        let listing = family.listing(&router).await;
        let listed = family.listed(&router).await;

        assert_eq!(
            listed, family.catalogue,
            "case {case}: expected the published catalogue entry for entry, in its own order, \
             got {listed:?}"
        );
        assert_eq!(
            listing.root().text_at("Quantity"),
            Some(listed.len().to_string().as_str()),
            "case {case}: expected Quantity to state the {} entries served, got {}",
            listed.len(),
            listing.raw
        );
        for (id, name, comment) in &listed {
            assert!(
                !comment.is_empty(),
                "case {case} ({name}): expected the published description, got none in {}",
                listing.raw
            );
            let read = family.read(&router, id).await;
            assert_eq!(
                &read,
                &(id.clone(), name.clone(), comment.clone()),
                "case {case} ({name}): expected both readers to report one published entry, got \
                 {read:?}"
            );
        }
    }
}
