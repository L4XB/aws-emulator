// SPDX-License-Identifier: CC0-1.0

//! A profile's entries over the wire: what `ListProfileEntries` reports, and how it pages.
//!
//! The rules under test:
//!
//! * a listing reports the entries the ADDRESSED profile persisted, each as the same view
//!   `GetProfileEntry` answers from, reduced to the members `ProfileEntrySummary` declares;
//! * a page is the server's own size, walks the profile's entries in entry-id order and
//!   visits every entry exactly once, and only a page that is not the last carries a
//!   `nextToken`;
//! * a `nextToken` this listing did not issue names no position in it, so it is refused
//!   rather than served from — including one another profile's entry listing issued;
//! * the entries of a profile are reachable only through that profile, in the region the
//!   profile's ARN names; an identifier naming no profile of that region is the modelled
//!   `ResourceNotFoundException`.

use serde_json::{json, Value};

use crate::harness::{
    call, call_in, create_entry, create_profile, create_profile_in, emulator, error_code,
    error_message, id_of, required_capability_paths, semantic_error, CACHE_EXTENSION,
    PARAMETERS_EXTENSION, REGION, SECRETS_EXTENSION,
};

/// Every member `ProfileEntrySummary` declares, from the model (`smithy_query(query="shape",
/// shape="ProfileEntrySummary")`): the first six are required, the rest are reported only
/// when the entry and its extension have a value for them.
const SUMMARY_MEMBERS: &[&str] = &[
    "id",
    "name",
    "arn",
    "profileId",
    "profileName",
    "extensionId",
    "extensionDisplayName",
    "versionPolicy",
    "resolvedVersion",
    "latestVersion",
    "createdAt",
    "updatedAt",
];

/// The members of `ProfileEntrySummary` the model marks required, so every item carries
/// them.
const REQUIRED_SUMMARY_MEMBERS: &[&str] = &[
    "id",
    "name",
    "arn",
    "profileId",
    "profileName",
    "extensionId",
    "extensionDisplayName",
    "createdAt",
    "updatedAt",
];

/// One entry a listing case stores in its profile.
struct EntryCase {
    case: &'static str,
    extension: &'static str,
    /// The create request's members beside `extensionIdentifier`.
    request: Value,
}

/// The entries every case of this suite stores: one per extension the catalog publishes
/// (a profile holds at most one entry per extension), differing in the members they set —
/// nothing, a description, a name of the caller's own, and a version policy that pins a
/// release other than the latest.
fn entry_cases() -> Vec<EntryCase> {
    vec![
        EntryCase {
            case: "an entry that sets nothing of its own",
            extension: PARAMETERS_EXTENSION,
            request: json!({}),
        },
        EntryCase {
            case: "an entry pinned to a release that is not the latest",
            extension: SECRETS_EXTENSION,
            request: json!({
                "description": "reads the application's secrets",
                "versionPolicy": { "updateStrategy": "MANUAL", "versionSelector": "1.2.0" },
            }),
        },
        EntryCase {
            case: "an entry named by the caller",
            extension: CACHE_EXTENSION,
            request: json!({ "name": "cache-binding", "approve": ["cacheFiles"] }),
        },
    ]
}

/// Store [`entry_cases`] in `profile` and answer the created bodies, in creation order.
async fn create_every_entry(
    router: &smithy_server_runtime::MultiServiceRouter,
    profile: &str,
) -> Vec<Value> {
    let mut created = Vec::new();
    for EntryCase {
        case,
        extension,
        request,
    } in entry_cases()
    {
        let (status, entry) = create_entry(router, profile, extension, request).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from the create, got {status} {entry}"
        );
        created.push(entry);
    }
    created
}

/// The `id` of every item a listing answered, in the order it returned them.
fn listed_ids(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| item["id"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// A listing reports every entry of the profile it addresses, in entry-id order, and each
/// item agrees member for member with what `GetProfileEntry` answers for that entry —
/// carrying the members `ProfileEntrySummary` declares and no others.
#[tokio::test]
async fn a_listing_reports_every_entry_as_a_read_reports_it() {
    let router = emulator();
    create_profile(&router, "listing-source").await;
    let created = create_every_entry(&router, "listing-source").await;

    let (status, listed) = call(&router, "GET", "/profiles/listing-source/entries", None).await;
    assert_eq!(status, 200, "list the entries: unexpected answer {listed}");

    let mut expected: Vec<String> = created.iter().map(id_of).collect();
    expected.sort_unstable();
    assert_eq!(
        listed_ids(&listed),
        expected,
        "the entries are walked in id order, got {listed}"
    );
    assert!(
        listed["nextToken"].is_null(),
        "a page that ends the walk carries no token, got {listed}"
    );

    for item in listed["items"].as_array().cloned().unwrap_or_default() {
        let id = item["id"].as_str().unwrap_or_default().to_string();
        let (status, read) = call(
            &router,
            "GET",
            &format!("/profiles/listing-source/entries/{id}"),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {id:?}: read the entry back, got {read}");
        for member in SUMMARY_MEMBERS {
            assert_eq!(
                item[member], read[member],
                "case {id:?}: the listing and the read must agree on {member}, got {item} \
                 against {read}"
            );
        }
        for member in REQUIRED_SUMMARY_MEMBERS {
            assert!(
                !item[member].is_null(),
                "case {id:?}: a summary carries {member}, got {item}"
            );
        }
        let reported: Vec<String> = item
            .as_object()
            .map(|members| members.keys().cloned().collect())
            .unwrap_or_default();
        for member in &reported {
            assert!(
                SUMMARY_MEMBERS.contains(&member.as_str()),
                "case {id:?}: a summary reports only the members its shape declares, got \
                 {member:?} in {item}"
            );
        }
    }

    // The pinned entry is the row that proves a summary's derived members are computed and
    // not echoed: its policy names one release, which is the only one it leaves eligible.
    let pinned = listed["items"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item["extensionId"] == json!(SECRETS_EXTENSION))
        })
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        pinned["resolvedVersion"],
        json!("1.2.0"),
        "the entry's policy selects the release it names, got {pinned}"
    );
    assert_eq!(
        pinned["latestVersion"],
        json!("1.2.0"),
        "a summary reports the newest release the entry's exact selector leaves eligible, \
         got {pinned}"
    );

    // The entry that sets nothing of its own is the row that proves an unconstrained entry
    // is created under the service's own policy: automatic updates inside the extension's
    // earliest published major line, whose newest release it runs.
    let defaulted = listed["items"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item["extensionId"] == json!(PARAMETERS_EXTENSION))
        })
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        defaulted["versionPolicy"],
        json!({ "updateStrategy": "AUTOMATIC", "versionSelector": "1.x.x" }),
        "an entry that states no policy is created under the service's own, got {defaulted}"
    );
    assert_eq!(
        defaulted["resolvedVersion"],
        json!("1.0.0"),
        "an entry that states no policy runs the newest release of the line the service \
         put it on, got {defaulted}"
    );
    assert_eq!(
        defaulted["latestVersion"],
        json!("1.0.0"),
        "a summary reports the newest release that line has, got {defaulted}"
    );
}

/// One page size a walk of a profile's entries is driven at.
struct PagingCase {
    case: &'static str,
    /// The `maxResults` the request asks for, or `None` to ask for nothing.
    max_results: Option<usize>,
    /// How many items the first page is expected to carry.
    first_page: usize,
    /// Whether successive pages address the profile by its NAME rather than its id: one
    /// profile is ONE sequence however it is addressed, so a token issued for a page named
    /// one way resumes the walk named the other.
    alternate_address: bool,
}

/// A page carries at most as many items as the request asked for, the walk visits every
/// entry of the profile exactly once in id order, and only a page that is not the last
/// carries a `nextToken`.
#[tokio::test]
async fn a_walk_of_a_profile_s_entries_visits_each_exactly_once() {
    let held = entry_cases().len();
    for PagingCase {
        case,
        max_results,
        first_page,
        alternate_address,
    } in [
        PagingCase {
            case: "one at a time",
            max_results: Some(1),
            first_page: 1,
            alternate_address: false,
        },
        PagingCase {
            case: "two at a time",
            max_results: Some(2),
            first_page: 2,
            alternate_address: false,
        },
        PagingCase {
            case: "every entry in one page",
            max_results: Some(held),
            first_page: held,
            alternate_address: false,
        },
        PagingCase {
            case: "a page larger than the profile holds",
            max_results: Some(held + 5),
            first_page: held,
            alternate_address: false,
        },
        PagingCase {
            case: "no page size at all",
            max_results: None,
            first_page: held,
            alternate_address: false,
        },
        PagingCase {
            case: "one at a time, addressing the profile by name and by id in turn",
            max_results: Some(1),
            first_page: 1,
            alternate_address: true,
        },
    ] {
        let router = emulator();
        let profile = create_profile(&router, "paged-entries").await;
        let profile_id = id_of(&profile);
        let created = create_every_entry(&router, "paged-entries").await;

        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let identifier = match alternate_address && pages % 2 == 1 {
                true => profile_id.clone(),
                false => "paged-entries".to_string(),
            };
            let mut uri = format!("/profiles/{identifier}/entries");
            let mut query: Vec<String> = Vec::new();
            if let Some(size) = max_results {
                query.push(format!("maxResults={size}"));
            }
            if let Some(token) = token.as_deref() {
                query.push(format!("nextToken={token}"));
            }
            if !query.is_empty() {
                uri = format!("{uri}?{}", query.join("&"));
            }
            let (status, page) = call(&router, "GET", &uri, None).await;
            assert_eq!(status, 200, "case {case:?}: page {pages} got {page}");
            let page_ids = listed_ids(&page);
            if pages == 0 {
                assert_eq!(
                    page_ids.len(),
                    first_page,
                    "case {case:?}: the first page carries {first_page} items, got {page}"
                );
            }
            assert!(
                page_ids.len() <= max_results.unwrap_or(held),
                "case {case:?}: a page never carries more than was asked for, got {page}"
            );
            seen.extend(page_ids);
            pages += 1;
            assert!(
                pages <= held + 1,
                "case {case:?}: the walk must end, it has made {pages} pages"
            );
            match page["nextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }

        let mut expected: Vec<String> = created.iter().map(id_of).collect();
        expected.sort_unstable();
        assert_eq!(
            seen, expected,
            "case {case:?}: the walk visits every entry exactly once, in id order"
        );
    }
}

/// A continuation token is meaningful only to the listing that minted it, so one this
/// listing did not issue — including one the entry listing of ANOTHER profile issued — is
/// refused with the modelled `ValidationException` whose `semanticError` names the token as
/// CORRUPTED, never served as some
/// other page.
#[tokio::test]
async fn a_next_token_this_listing_did_not_issue_is_refused() {
    let router = emulator();
    create_profile(&router, "token-holder").await;
    create_every_entry(&router, "token-holder").await;
    // A second profile with entries of its own, so its listing issues a token this store
    // really minted — the case only a scoped cursor can tell from a token of the first.
    create_profile(&router, "token-donor").await;
    create_every_entry(&router, "token-donor").await;

    let (_, first_page) = call(
        &router,
        "GET",
        "/profiles/token-holder/entries?maxResults=1",
        None,
    )
    .await;
    let issued = first_page["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a first page of one item carries a token, got {first_page}"))
        .to_string();
    let mut tampered = issued.clone();
    tampered.replace_range(0..1, if issued.starts_with('a') { "b" } else { "a" });

    let (_, donor_page) = call(
        &router,
        "GET",
        "/profiles/token-donor/entries?maxResults=1",
        None,
    )
    .await;
    let donated = donor_page["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("the donor listing must carry a token, got {donor_page}"))
        .to_string();
    let (_, profiles_page) = call(&router, "GET", "/profiles?maxResults=1", None).await;
    let from_profiles = profiles_page["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("the profile listing must carry a token, got {profiles_page}"))
        .to_string();

    for (case, token) in [
        ("a word a caller made up", "nextplease".to_string()),
        (
            "hexadecimal of the right alphabet but not this store's",
            "0".repeat(74),
        ),
        (
            // Two characters, the shortest rendering that encodes a byte: a single character
            // encodes none and is no rendering at all, which is a different refusal
            // (`request_validation_envelope`).
            "two characters",
            "ab".to_string(),
        ),
        ("a token of this listing with a byte changed", tampered),
        (
            "a token the entry listing of another profile issued",
            donated,
        ),
        ("a token the profile listing issued", from_profiles),
    ] {
        let (status, refused) = call(
            &router,
            "GET",
            &format!("/profiles/token-holder/entries?nextToken={token}"),
            None,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: got {refused}"
        );
        assert_eq!(
            refused["reason"],
            json!("FIELD_VALIDATION_FAILED"),
            "case {case:?}: got {refused}"
        );
        let (problem, item) = semantic_error(&refused)
            .unwrap_or_else(|| panic!("case {case:?}: no semanticError in {refused}"));
        assert_eq!(
            (problem.as_str(), item.as_str()),
            ("CORRUPTED", "nextToken"),
            "case {case:?}: got {refused}"
        );
        // A token of one character is inside the refusal's own words by chance, so the echo
        // check applies to the values long enough for it to mean anything.
        assert!(
            token.len() <= 4 || !refused.to_string().contains(&token),
            "case {case:?}: the refusal must not echo the token, got {refused}"
        );
    }

    // The token this listing DID issue still resumes it.
    let (status, resumed) = call(
        &router,
        "GET",
        &format!("/profiles/token-holder/entries?nextToken={issued}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "the issued token resumes the walk, got {resumed}"
    );
    assert!(
        !listed_ids(&resumed).is_empty(),
        "the resumed page carries the rest of the walk, got {resumed}"
    );
}

/// An entry is listed only through the profile that owns it, in the region that profile
/// lives in: another profile's entries are not in this listing, a profile of another region
/// is not reachable here at all, and an identifier naming no profile of the region is the
/// modelled `ResourceNotFoundException` rather than an empty page.
#[tokio::test]
async fn entries_are_listed_only_through_the_profile_and_region_that_hold_them() {
    let router = emulator();
    create_profile(&router, "owner").await;
    let owned = create_every_entry(&router, "owner").await;
    // A second profile of the same region, with one entry of its own.
    create_profile(&router, "neighbour").await;
    let (_, neighbours) = create_entry(
        &router,
        "neighbour",
        SECRETS_EXTENSION,
        json!({ "name": "neighbours-secrets" }),
    )
    .await;
    // A profile that holds no entries at all.
    create_profile(&router, "empty-profile").await;
    // A profile of ANOTHER region, holding one entry.
    let elsewhere = "eu-west-1";
    create_profile_in(&router, elsewhere, "owner-elsewhere").await;
    let (status, distant) = call_in(
        &router,
        elsewhere,
        "POST",
        "/profiles/owner-elsewhere/entries",
        Some(&json!({
            "extensionIdentifier": CACHE_EXTENSION,
            // A binding approves what the extension declares as mandatory.
            "approve": required_capability_paths(&router, CACHE_EXTENSION).await,
        })),
    )
    .await;
    assert_eq!(status, 201, "create the distant entry, got {distant}");

    let mut owned_ids: Vec<String> = owned.iter().map(id_of).collect();
    owned_ids.sort_unstable();
    for (case, region, identifier, expected) in [
        ("the owning profile", REGION, "owner", owned_ids.clone()),
        (
            "a neighbouring profile of the same region",
            REGION,
            "neighbour",
            vec![id_of(&neighbours)],
        ),
        (
            "a profile that holds no entries",
            REGION,
            "empty-profile",
            Vec::new(),
        ),
        (
            "a profile of another region, listed in its own region",
            elsewhere,
            "owner-elsewhere",
            vec![id_of(&distant)],
        ),
    ] {
        let (status, listed) = call_in(
            &router,
            region,
            "GET",
            &format!("/profiles/{identifier}/entries"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {listed}"
        );
        assert_eq!(
            listed_ids(&listed),
            expected,
            "case {case:?}: a listing reports the entries of the profile it addresses, got \
             {listed}"
        );
        assert!(
            listed["nextToken"].is_null(),
            "case {case:?}: a page that ends the walk carries no token, got {listed}"
        );
    }

    for (case, region, identifier) in [
        ("an identifier naming no profile", REGION, "nosuchprofile"),
        (
            "a profile of another region, listed here",
            REGION,
            "owner-elsewhere",
        ),
        ("a profile of this region, listed there", elsewhere, "owner"),
    ] {
        let (status, refused) = call_in(
            &router,
            region,
            "GET",
            &format!("/profiles/{identifier}/entries"),
            None,
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: got {refused}"
        );
        assert_eq!(
            refused["resourceType"],
            json!("Profile"),
            "case {case:?}: got {refused}"
        );
        assert_eq!(
            refused["identifier"],
            json!(identifier),
            "case {case:?}: the refusal names the identifier the lookup used, got {refused}"
        );
        assert!(
            !error_message(&refused).is_empty(),
            "case {case:?}: the refusal carries the shape's summary, got {refused}"
        );
    }

    // A deleted entry leaves the listing, and the rest of the walk is unchanged.
    let removed = owned_ids.remove(0);
    let (status, deleted) = call(
        &router,
        "DELETE",
        &format!("/profiles/owner/entries/{removed}"),
        None,
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "delete one entry: unexpected answer {status} {deleted}"
    );
    let (_, listed) = call(&router, "GET", "/profiles/owner/entries", None).await;
    assert_eq!(
        listed_ids(&listed),
        owned_ids,
        "a deleted entry is no longer listed, got {listed}"
    );
    let (_, profile) = call(&router, "GET", "/profiles/owner", None).await;
    assert_eq!(
        profile["entryCount"],
        json!(owned_ids.len()),
        "the profile counts the entries its listing reports, got {profile}"
    );
}
