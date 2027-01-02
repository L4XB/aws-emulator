// SPDX-License-Identifier: CC0-1.0

//! The CACHE-KEY PARAMETERS the published cache-policy catalogue states, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The rule under test: a policy Amazon Web Services published is AWS's OWN configuration
//! document, reference data every account holds under the identifier AWS publishes for it, so
//! every read of that identifier serves the document as it stands — the name, the spans an object
//! is held for, whether the encodings are negotiated, and which headers, cookies and query
//! strings the cache key carries — and never a name or a setting this service composed for it. A
//! client that attaches a published identifier to a cache behaviour therefore caches on exactly
//! what AWS says that policy caches on.
//!
//! The rows differ along what the rule generalises over: the behaviour each part of the key takes
//! (`none`, `all`, `whitelist`), whether a list travels with it, the length of that list (one
//! name, four, five, six), whether the encodings are negotiated, the span the entry holds an
//! object for (none at all, a day, a year), the shape of the published name (the `Managed-`
//! qualifier and an entry published without one) and the reader the configuration is read back
//! through (the listing of the whole catalogue and the single-policy read). Most rows are entries
//! no report cited.
//!
//! Source of the table: the catalogue a recorded `ListCachePolicies(Type=managed)` answers with,
//! which states each entry's name and its whole configuration; the model carries no list of them
//! (`smithy_query(query="shape",shape="CachePolicyType")` admits only the two type values, and
//! `ParametersInCacheKeyAndForwardedToOrigin` constrains no value). Written out HERE rather than
//! read from the crate, so a catalogue that drifts from what AWS publishes fails this suite.
//!
//! The wire harness is the one [`crate::distribution_lifecycle`] builds, and the catalogue reader
//! is [`crate::published_policy_header_names`]'s.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::MANAGED_CACHE_POLICIES;
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{emulator, Node};
use crate::published_policy_header_names::get_listing;

/// One spelled-out published entry: the name the catalogue states and the whole configuration it
/// states under it.
struct Published {
    /// `CachePolicyConfig$Name`, which is how the row finds the entry — so the row states what
    /// the catalogue publishes rather than restating an identifier the crate already holds.
    name: &'static str,
    /// `MinTTL`, `DefaultTTL` and `MaxTTL`, in seconds.
    ttls: (&'static str, &'static str, &'static str),
    /// `EnableAcceptEncodingGzip` and `EnableAcceptEncodingBrotli`.
    encodings: (&'static str, &'static str),
    /// `CachePolicyHeadersConfig$HeaderBehavior` and the list it carries.
    headers: (&'static str, &'static [&'static str]),
    /// `CachePolicyCookiesConfig$CookieBehavior` and the list it carries.
    cookies: (&'static str, &'static [&'static str]),
    /// `CachePolicyQueryStringsConfig$QueryStringBehavior` and the list it carries.
    query_strings: (&'static str, &'static [&'static str]),
}

/// The published entries this suite holds the catalogue to.
const PUBLISHED: &[Published] = &[
    Published {
        name: "Managed-CachingOptimized",
        ttls: ("1", "86400", "31536000"),
        encodings: ("true", "true"),
        headers: ("none", &[]),
        cookies: ("none", &[]),
        query_strings: ("none", &[]),
    },
    Published {
        name: "Managed-CachingDisabled",
        ttls: ("0", "0", "0"),
        encodings: ("false", "false"),
        headers: ("none", &[]),
        cookies: ("none", &[]),
        query_strings: ("none", &[]),
    },
    Published {
        name: "Managed-Elemental-MediaPackage",
        ttls: ("0", "86400", "31536000"),
        encodings: ("true", "false"),
        headers: ("whitelist", &["origin"]),
        cookies: ("none", &[]),
        query_strings: (
            "whitelist",
            &["aws.manifestfilter", "start", "end", "m"],
        ),
    },
    Published {
        name: "Managed-Amplify-DefaultNoCookies-V2",
        ttls: ("0", "0", "31536000"),
        encodings: ("true", "true"),
        headers: (
            "whitelist",
            &[
                "Accept",
                "Authorization",
                "CloudFront-Viewer-Country",
                "Host",
                "RSC",
                "X-Amplify-Dpl",
            ],
        ),
        cookies: ("whitelist", &["__dpl"]),
        query_strings: ("all", &[]),
    },
    // The pair published without the `Managed-` qualifier, for an origin that states its own
    // caching directives: both key on every cookie and on the cross-origin and method-override
    // headers such a request varies on, and they differ only in whether the query string is in
    // the key.
    Published {
        name: "UseOriginCacheControlHeaders",
        ttls: ("0", "0", "31536000"),
        encodings: ("true", "true"),
        headers: (
            "whitelist",
            &[
                "x-method-override",
                "origin",
                "host",
                "x-http-method",
                "x-http-method-override",
            ],
        ),
        cookies: ("all", &[]),
        query_strings: ("none", &[]),
    },
    Published {
        name: "UseOriginCacheControlHeaders-QueryStrings",
        ttls: ("0", "0", "31536000"),
        encodings: ("true", "true"),
        headers: (
            "whitelist",
            &[
                "x-method-override",
                "origin",
                "host",
                "x-http-method",
                "x-http-method-override",
            ],
        ),
        cookies: ("all", &[]),
        query_strings: ("all", &[]),
    },
];

/// The identifier the published catalogue states for `name`.
fn published_id(name: &str) -> &'static str {
    MANAGED_CACHE_POLICIES
        .iter()
        .find(|managed| managed.name == name)
        .map(|managed| managed.id)
        .unwrap_or_else(|| panic!("case {name}: the published catalogue holds no such entry"))
}

/// The names one `(Quantity, Items/Name)` wrapper under `parent` carries, in document order, or
/// `None` when the configuration carries no wrapper at all.
///
/// A READER rather than an assertion, which is what this suite needs and what tells it apart from
/// [`crate::cache_policy_lifecycle`]'s `assert_list`: that one asserts a wrapper against the list
/// a request submitted, while each row here compares the names served, whichever reader served
/// them, against the catalogue's own spelling and order. The `Quantity` agreeing with the number
/// of names is a property of the wrapper itself, so it is checked here for every read.
fn name_list(config: &Node, parent: &str, wrapper: &str) -> Option<Vec<String>> {
    let list = config.at(&format!("{parent}/{wrapper}"))?;
    let items: Vec<String> = list
        .at("Items")
        .map(|items| {
            items
                .children_named("Name")
                .into_iter()
                .map(|name| name.text().to_string())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        list.text_at("Quantity").unwrap_or_default(),
        items.len().to_string(),
        "expected {parent}/{wrapper}/Quantity to state the {} names served, got the document \
         {list:?}",
        items.len()
    );
    Some(items)
}

/// Assert that `config`, a `CachePolicyConfig` read through `reader`, states exactly what `row`
/// publishes.
fn assert_published(config: &Node, row: &Published, reader: &str, raw: &str) {
    let case = row.name;
    let text = |path: &str| config.text_at(path).unwrap_or_default().to_string();

    assert_eq!(
        text("Name"),
        row.name,
        "case {case} ({reader}): expected the published name, got {raw}"
    );
    let (min, default, max) = row.ttls;
    for (member, published) in [
        ("MinTTL", min),
        ("DefaultTTL", default),
        ("MaxTTL", max),
    ] {
        assert_eq!(
            text(member),
            published,
            "case {case} ({reader}): expected {member} {published}, got {:?} in {raw}",
            text(member)
        );
    }

    let parameters = "ParametersInCacheKeyAndForwardedToOrigin";
    let (gzip, brotli) = row.encodings;
    for (member, published) in [
        ("EnableAcceptEncodingGzip", gzip),
        ("EnableAcceptEncodingBrotli", brotli),
    ] {
        let path = format!("{parameters}/{member}");
        assert_eq!(
            text(&path),
            published,
            "case {case} ({reader}): expected {member} {published}, got {:?} in {raw}",
            text(&path)
        );
    }

    // (the part of the key, the member that states its behaviour, the wrapper its list
    // travels in, the behaviour and the list the catalogue publishes)
    let parts = [
        (
            "HeadersConfig",
            "HeaderBehavior",
            "Headers",
            row.headers.0,
            row.headers.1,
        ),
        (
            "CookiesConfig",
            "CookieBehavior",
            "Cookies",
            row.cookies.0,
            row.cookies.1,
        ),
        (
            "QueryStringsConfig",
            "QueryStringBehavior",
            "QueryStrings",
            row.query_strings.0,
            row.query_strings.1,
        ),
    ];
    for (block, behavior_member, wrapper, behavior, names) in parts {
        let path = format!("{parameters}/{block}/{behavior_member}");
        assert_eq!(
            text(&path),
            behavior,
            "case {case} ({reader}): expected {block} {behavior}, got {:?} in {raw}",
            text(&path)
        );
        let served = name_list(config, &format!("{parameters}/{block}"), wrapper);
        let published: Option<Vec<String>> = (!names.is_empty())
            .then(|| names.iter().map(|name| (*name).to_string()).collect());
        assert_eq!(
            served, published,
            "case {case} ({reader}): expected the published {wrapper} {published:?}, got \
             {served:?} in {raw}"
        );
    }
}

/// The `CachePolicyConfig` the managed LISTING serves for the policy `id`.
async fn listed_config(router: &MultiServiceRouter, id: &str) -> (Node, String) {
    let listed = get_listing(router, "cache-policy", "?Type=managed").await;
    assert_eq!(
        listed.status, 200,
        "case the published cache policies: expected HTTP 200 from the listing, got {} with {}",
        listed.status, listed.raw
    );
    let config = listed
        .root()
        .at("Items")
        .map(|items| items.children_named("CachePolicySummary"))
        .unwrap_or_default()
        .into_iter()
        .find(|summary| summary.text_at("CachePolicy/Id") == Some(id))
        .and_then(|summary| summary.at("CachePolicy/CachePolicyConfig"))
        .unwrap_or_else(|| {
            panic!(
                "case {id}: expected the published listing to serve the entry, got {}",
                listed.raw
            )
        })
        .clone();
    (config, listed.raw.clone())
}

/// Every spelled-out published entry is served with the whole configuration the catalogue states
/// for its identifier, through the listing of the published catalogue and through the
/// single-policy read alike.
#[tokio::test]
async fn a_published_cache_policy_is_served_with_the_configuration_the_catalogue_states() {
    let router = emulator();

    for row in PUBLISHED {
        let id = published_id(row.name);

        let read = get_listing(&router, &format!("cache-policy/{id}"), "").await;
        assert_eq!(
            read.status, 200,
            "case {}: expected HTTP 200 from the read of {id}, got {} with {}",
            row.name, read.status, read.raw
        );
        let config = read.root().at("CachePolicyConfig").unwrap_or_else(|| {
            panic!(
                "case {}: the read carries no configuration: {}",
                row.name, read.raw
            )
        });
        assert_published(config, row, "the single-policy read", &read.raw);

        let (listed, raw) = listed_config(&router, id).await;
        assert_published(&listed, row, "the published listing", &raw);
    }
}
