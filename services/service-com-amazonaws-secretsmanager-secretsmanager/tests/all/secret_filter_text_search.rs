// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH secrets a `ListSecrets` filter selects, driven over
//! the wire through the multi-service router.
//!
//! The rules under test, both from `Filter$Key` (this service's Smithy model, which
//! states the matching rule of every key a filter may carry):
//!
//! * the two keys that search TEXT — `description` ("Prefix match, not
//!   case-sensitive") and `all` ("Breaks the filter value string into words and then
//!   searches all attributes for matches. Not case-sensitive.") — read the value as
//!   words and have to find every one of them: `description` selects a secret whose
//!   description carries each word as a prefix of the whole or of any WORD of it,
//!   whatever character separates those words, and `all` selects one carrying each
//!   word anywhere in any of the attributes it searches;
//! * `name`, `tag-key` and `tag-value` are case-sensitive prefix matches, so a value
//!   differing from the stored attribute only in case selects nothing — while the
//!   same substitution leaves a `description` or `all` selection unchanged.
//!
//! Each selection is asserted to be the WHOLE answer of a paginated walk, at no page
//! size and at each published bound of `MaxResultsType` (range 1..100), and to be the
//! same answer when the identical query is repeated: a filtered listing is a read, so
//! a client that polls one — the pattern the documentation's eventual consistency
//! invites — converges on the documented set rather than waiting on a walk that never
//! ends or an answer that keeps changing.
//!
//! Every test is a TABLE over the class its rule generalises: the filter key, which
//! attribute carries the match, the position of the matched word and the character
//! that separates it from its neighbours, the case each side is written in, how many
//! words one value carries, and how many secrets the answer holds.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The harness is the crate's own: the emulator and the request path from
// `secret_client_request_token`, and the paginated `ListSecrets` walk from
// `secret_delete_metadata_and_filters`, so both filter suites agree on what a walk
// to the end of a selection is.
use crate::secret_client_request_token::{emulator, ok, with_staked_version};
use crate::secret_delete_metadata_and_filters::walked;

/// The name prefix every secret below carries, which is what a scoping `name` filter
/// selects them all by.
const SCOPE: &str = "search/";

/// The published bounds of `MaxResultsType` (range 1..100, this service's Smithy
/// model): the smallest page a caller may ask for, and the largest.
const PAGE_SIZE_MIN: usize = 1;
const PAGE_SIZE_MAX: usize = 100;

/// The secrets every table below searches.
///
/// Their names, descriptions and tags carry the searched words in several positions,
/// in several cases and after several kinds of separator — a space, an underscore, a
/// comma, a dot, a hyphen and a slash — so a row selecting one of them exercises the
/// WORD as the unit a text filter matches a prefix of. One carries no description at
/// all, so a key searching an attribute a secret does not have is exercised too.
const SECRETS: &[Seed] = &[
    (
        "search/alpha-one",
        Some("Payment_gateway,credentials.v2"),
        Some(("search-tier", "web")),
    ),
    ("search/beta-two", Some("reporting Database login"), None),
    (
        "search/delta.four",
        Some("ARCHIVE snapshot-key"),
        Some(("owner", "Team_Platform")),
    ),
    ("search/gamma-db", None, Some(("search-tier", "data"))),
];

/// One secret of [`SECRETS`]: its name, the description it was created with when it
/// has one, and its one tag when it carries one.
type Seed = (
    &'static str,
    Option<&'static str>,
    Option<(&'static str, &'static str)>,
);

/// One row of the case-sensitivity table: the case's label, the filter key, the
/// value as the attribute stores it, the same value re-cased, and what each of the
/// two values must select.
type CaseRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);

/// An emulator holding [`SECRETS`], each with one stored value.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    for (name, description, tag) in SECRETS {
        let mut create = json!({"Name": name, "SecretString": "stored"});
        if let Some(description) = description {
            create["Description"] = json!(description);
        }
        if let Some((key, value)) = tag {
            create["Tags"] = json!([{"Key": key, "Value": value}]);
        }
        // A write that stores a value creates a version the caller has to name; see
        // `secret_client_request_token::with_staked_version`.
        let create = with_staked_version("CreateSecret", &create);
        ok(&router, "CreateSecret", &create, name).await;
    }
    router
}

/// Assert that one filter set selects exactly `expected`, in that order, however the
/// page is sized and however often the query is repeated.
///
/// The whole selection comes back in one page when the caller sizes none and when it
/// asks for the largest page the model allows, one secret at a time when it asks for
/// the smallest, and the identical query repeated answers the identical set.
async fn selects(router: &MultiServiceRouter, filters: &Value, expected: &[&str], case: &str) {
    let expected: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
    for page_size in [None, Some(PAGE_SIZE_MIN), Some(PAGE_SIZE_MAX)] {
        let (selected, pages) = walked(router, filters, page_size, case).await;
        assert_eq!(
            selected, expected,
            "case {case:?}: with page size {page_size:?} the filters {filters} selected \
             {selected:?}, expected {expected:?}"
        );
        // One page holds the whole selection unless the caller asked for one secret
        // at a time, and an empty selection is one page either way — a page beside a
        // NextToken that never clears is what a paginator cannot escape.
        let expected_pages = if page_size == Some(PAGE_SIZE_MIN) {
            expected.len().max(1)
        } else {
            1
        };
        assert_eq!(
            pages, expected_pages,
            "case {case:?}: with page size {page_size:?} expected the walk to take \
             {expected_pages} page(s) with no NextToken outstanding, took {pages}"
        );
    }
    // The listing is a read, so asking again answers the same thing: this is what
    // lets a client that polls a filtered listing converge.
    let (again, _) = walked(router, filters, None, case).await;
    assert_eq!(
        again, expected,
        "case {case:?}: repeating the identical query answered {again:?}, expected the same \
         {expected:?}"
    );
}

#[tokio::test]
async fn a_text_filter_selects_by_a_prefix_of_a_word_however_the_words_are_separated() {
    let router = seeded().await;
    // The rows run over the two keys `Filter$Key` documents as searching text, over
    // which attribute carries the match (name, description, tag key, tag value), over
    // the character that separates the matched word from its neighbours, over the
    // case each side is written in, over how many words one value carries, and over
    // how many secrets the answer holds — none, one and two.
    //
    // (the case, the filter key, its value, the names it must select in name order)
    let rows: &[(&str, &str, &str, &[&str])] = &[
        (
            "description, a word after an underscore",
            "description",
            "gateway",
            &["search/alpha-one"],
        ),
        (
            "description, a word between a comma and a dot",
            "description",
            "credentials",
            &["search/alpha-one"],
        ),
        (
            "description, a word after a dot",
            "description",
            "v2",
            &["search/alpha-one"],
        ),
        (
            "description, a word after a hyphen",
            "description",
            "key",
            &["search/delta.four"],
        ),
        (
            "description, a prefix of a word after a space",
            "description",
            "snap",
            &["search/delta.four"],
        ),
        (
            "description, an upper-cased word searched in lower case",
            "description",
            "archive",
            &["search/delta.four"],
        ),
        (
            "description, a lower-cased attribute searched in upper case",
            "description",
            "REPORTING",
            &["search/beta-two"],
        ),
        (
            "description, a prefix of the attribute spanning two words",
            "description",
            "reporting Data",
            &["search/beta-two"],
        ),
        (
            "description, a word nothing describes",
            "description",
            "absent",
            &[],
        ),
        (
            "all, three words over the name, the description and a tag value",
            "all",
            "payment web alpha",
            &["search/alpha-one"],
        ),
        (
            "all, a word of a hyphenated tag key beside a word of a name",
            "all",
            "tier gamma",
            &["search/gamma-db"],
        ),
        (
            "all, an upper-cased description word in lower case",
            "all",
            "snapshot",
            &["search/delta.four"],
        ),
        (
            "all, a tag value written in another case",
            "all",
            "TEAM",
            &["search/delta.four"],
        ),
        (
            "all, a hyphenated value two secrets carry between their attributes",
            "all",
            "search-tier",
            &["search/alpha-one", "search/gamma-db"],
        ),
        (
            "all, two words no secret carries together",
            "all",
            "archive database",
            &[],
        ),
    ];

    for (case, key, value, expected) in rows {
        let filters = json!([{"Key": key, "Values": [value]}]);
        selects(&router, &filters, expected, case).await;

        // The same text filter beside a scoping `name` filter every one of these
        // secrets satisfies selects the same set, since separate filters are ANDed —
        // which is how a caller searches inside a prefix of its own.
        let scoped = json!([
            {"Key": "name", "Values": [SCOPE]},
            {"Key": key, "Values": [value]},
        ]);
        let scoped_case = format!("{case}, scoped by name");
        selects(&router, &scoped, expected, &scoped_case).await;
    }
}

#[tokio::test]
async fn only_the_two_text_filter_keys_ignore_the_case_of_what_they_search() {
    let router = seeded().await;
    // "description: Prefix match, not case-sensitive." / "name: Prefix match,
    // case-sensitive." / "tag-key: Prefix match, case-sensitive." / "tag-value:
    // Prefix match, case-sensitive." / "all: ... Not case-sensitive."
    // (`Filter$Key`, this service's Smithy model.) The rows run over every key a
    // caller can drive against the secrets above, each with a value in the case the
    // attribute is stored in and the same value in another case; only the two text
    // keys select the same secrets either way.
    //
    // (the case, the key, the value as stored, the same value re-cased,
    //  what the stored case selects, what the re-cased value selects)
    let rows: &[CaseRow] = &[
        (
            "name",
            "name",
            "search/alpha",
            "SEARCH/alpha",
            &["search/alpha-one"],
            &[],
        ),
        (
            "tag-key",
            "tag-key",
            "search-",
            "Search-",
            &["search/alpha-one", "search/gamma-db"],
            &[],
        ),
        (
            "tag-value",
            "tag-value",
            "Team",
            "team",
            &["search/delta.four"],
            &[],
        ),
        (
            "description",
            "description",
            "ARCHIVE",
            "archive",
            &["search/delta.four"],
            &["search/delta.four"],
        ),
        (
            "all",
            "all",
            "Team",
            "team",
            &["search/delta.four"],
            &["search/delta.four"],
        ),
    ];

    for (key_case, key, stored, recased, stored_selects, recased_selects) in rows {
        let case = format!("{key_case}, the value as the attribute stores it");
        selects(
            &router,
            &json!([{"Key": key, "Values": [stored]}]),
            stored_selects,
            &case,
        )
        .await;

        let case = format!("{key_case}, the same value in another case");
        selects(
            &router,
            &json!([{"Key": key, "Values": [recased]}]),
            recased_selects,
            &case,
        )
        .await;
    }
}
