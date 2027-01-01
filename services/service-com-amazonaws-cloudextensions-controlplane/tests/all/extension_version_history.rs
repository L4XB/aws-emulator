// SPDX-License-Identifier: CC0-1.0

//! An extension's version history over the wire: what `ListExtensionVersions` reports, how a
//! version selector limits it, and how it pages.
//!
//! The rules under test: the listing reports every release the catalog publishes for ONE
//! extension, newest first by the version each release SPELLS rather than as text; a
//! `versionSelector` is a version PREFIX, so it limits the page to the releases whose pinned
//! segments it matches; every item is the same record `GetExtension` answers that release
//! from; an identifier the published set does not hold lists nothing and is not found; and a
//! `nextToken` this listing did not issue for this very sequence names no position in it.

use serde_json::{json, Value};

use crate::harness::{
    call, create_profile, error_code, error_message, field_constraint, semantic_error, emulator,
    uri_label, APPCONFIG_EXTENSION, CACHE_EXTENSION, PARAMETERS_EXTENSION, SECRETS_EXTENSION,
};

/// Every release the seeded catalog publishes, per extension, NEWEST FIRST.
///
/// Written out here from the catalog the store seeds (`state::catalog::seeded_catalog`), so a
/// case asserts against a stated expectation rather than against whatever the service
/// answered. `aws:secretsmanager` is the row that pins the NUMERIC ordering: `1.10.1` is a
/// later release than `1.2.0`, which a text comparison gets backwards. `community:localcache`
/// is a row published in ONE release, and in a `0.x` version at that, and
/// `aws:parameterstore` is published in one release too.
const HISTORY: &[(&str, &[&str])] = &[
    (APPCONFIG_EXTENSION, &["2.0.0", "1.3.0", "1.0.0"]),
    (PARAMETERS_EXTENSION, &["1.0.0"]),
    (SECRETS_EXTENSION, &["2.0.0", "1.10.1", "1.2.0", "1.0.0"]),
    (CACHE_EXTENSION, &["0.9.0"]),
];

/// The URI of a version listing of `extension`, with the query `query` appended as given.
fn versions_uri(extension: &str, query: &[String]) -> String {
    let base = format!("/extensions/{}/versions", uri_label(extension));
    match query.is_empty() {
        true => base,
        false => format!("{base}?{}", query.join("&")),
    }
}

/// The versions a listing answered, in the order it returned them.
fn versions(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| item["version"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Every release of every published extension is reported, newest first, ordered by the
/// version each release spells.
#[tokio::test]
async fn a_version_listing_reports_every_release_newest_first() {
    let router = emulator();
    for (extension, releases) in HISTORY {
        let (status, listed) = call(&router, "GET", &versions_uri(extension, &[]), None).await;
        assert_eq!(
            status, 200,
            "case {extension:?}: expected 200, got {status} {listed}"
        );
        assert_eq!(
            versions(&listed),
            releases.to_vec(),
            "case {extension:?}: expected {releases:?} newest first, got {listed}"
        );
        assert!(
            listed["nextToken"].is_null(),
            "case {extension:?}: the whole history fits one page, so it carries no token, \
             got {listed}"
        );
        for item in listed["items"].as_array().cloned().unwrap_or_default() {
            assert_eq!(
                item["id"],
                json!(extension),
                "case {extension:?}: every item names the extension listed, got {item}"
            );
            assert_eq!(
                item["arn"],
                json!(format!("arn:aws:cloudextensions::aws:extensions/{extension}")),
                "case {extension:?}: a published extension's ARN carries no Region and no \
                 account, got {item}"
            );
        }
    }
}

/// Every item of a version listing is the record `GetExtension` answers that same release
/// from, so the two readers of one release cannot disagree.
#[tokio::test]
async fn a_listed_release_agrees_with_the_read_of_that_release() {
    let router = emulator();
    for (extension, releases) in HISTORY {
        let (status, listed) = call(&router, "GET", &versions_uri(extension, &[]), None).await;
        assert_eq!(status, 200, "case {extension:?}: got {listed}");
        for version in *releases {
            let item = listed["items"]
                .as_array()
                .and_then(|items| items.iter().find(|item| item["version"] == json!(version)))
                .cloned()
                .unwrap_or(Value::Null);
            let (status, read) = call(
                &router,
                "GET",
                &format!(
                    "/extensions/{}?version={version}",
                    uri_label(extension)
                ),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {extension:?} {version:?}: the catalog serves this release, got {read}"
            );
            for member in [
                "id",
                "displayName",
                "arn",
                "version",
                "overview",
                "documentationLink",
                "releaseNotes",
                "releasedAt",
            ] {
                assert_eq!(
                    item[member], read[member],
                    "case {extension:?} {version:?}: member {member:?} must agree, got \
                     {item} and {read}"
                );
            }
        }
    }
}

/// One `versionSelector` and the releases of `aws:secretsmanager` it admits.
struct SelectorCase {
    case: &'static str,
    /// The selector a request carries, or `None` to carry none at all.
    selector: Option<&'static str>,
    /// The releases the listing is expected to report, newest first.
    expected: &'static [&'static str],
}

/// RULE: a `SemanticVersionSelector` is a version PREFIX — the segments it leaves out, or
/// spells `x`, `X` or `*`, match any value — so the listing reports exactly the releases
/// whose pinned segments it matches, still newest first.
///
/// The rows span each width a selector can pin (none, major, major.minor, all three), each
/// wildcard spelling the modelled pattern admits, a prefix that matches one release, and
/// prefixes no release of the extension matches.
#[tokio::test]
async fn a_version_selector_limits_the_listing_to_the_releases_it_admits() {
    let router = emulator();
    for SelectorCase {
        case,
        selector,
        expected,
    } in [
        SelectorCase {
            case: "no selector at all",
            selector: None,
            expected: &["2.0.0", "1.10.1", "1.2.0", "1.0.0"],
        },
        SelectorCase {
            case: "a bare major",
            selector: Some("1"),
            expected: &["1.10.1", "1.2.0", "1.0.0"],
        },
        SelectorCase {
            case: "a major with a wildcard minor",
            selector: Some("1.x"),
            expected: &["1.10.1", "1.2.0", "1.0.0"],
        },
        SelectorCase {
            case: "a major with both segments wildcarded",
            selector: Some("1.x.x"),
            expected: &["1.10.1", "1.2.0", "1.0.0"],
        },
        SelectorCase {
            case: "an uppercase wildcard",
            selector: Some("1.X.X"),
            expected: &["1.10.1", "1.2.0", "1.0.0"],
        },
        SelectorCase {
            case: "a star wildcard",
            selector: Some("1.*.*"),
            expected: &["1.10.1", "1.2.0", "1.0.0"],
        },
        SelectorCase {
            case: "a pinned minor",
            selector: Some("1.10"),
            expected: &["1.10.1"],
        },
        SelectorCase {
            case: "a pinned minor whose number is a prefix of another's text",
            selector: Some("1.1"),
            expected: &[],
        },
        SelectorCase {
            case: "a pinned minor with a wildcard patch",
            selector: Some("1.2.x"),
            expected: &["1.2.0"],
        },
        SelectorCase {
            case: "an exact release",
            selector: Some("1.10.1"),
            expected: &["1.10.1"],
        },
        SelectorCase {
            case: "an exact release the extension never published",
            selector: Some("1.10.9"),
            expected: &[],
        },
        SelectorCase {
            case: "the next major",
            selector: Some("2"),
            expected: &["2.0.0"],
        },
        SelectorCase {
            case: "a major no release carries",
            selector: Some("9.x.x"),
            expected: &[],
        },
    ] {
        let query: Vec<String> = selector
            .map(|selector| format!("versionSelector={selector}"))
            .into_iter()
            .collect();
        let (status, listed) = call(
            &router,
            "GET",
            &versions_uri(SECRETS_EXTENSION, &query),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {listed}"
        );
        assert_eq!(
            versions(&listed),
            expected.to_vec(),
            "case {case:?}: expected {expected:?}, got {listed}"
        );
    }
}

/// A page carries at most as many items as the request asked for, the walk visits every
/// release exactly once newest first, and only a page that is not the last carries a
/// `nextToken`.
#[tokio::test]
async fn a_version_walk_visits_every_release_exactly_once() {
    let history: &[&str] = HISTORY
        .iter()
        .find(|(extension, _)| *extension == SECRETS_EXTENSION)
        .map(|(_, releases)| *releases)
        .expect("the seeded catalog publishes several releases of this extension");
    // (case, the `maxResults` the request asks for, how many items the first page carries)
    let rows: &[(&str, Option<usize>, usize)] = &[
        ("one at a time", Some(1), 1),
        ("two at a time", Some(2), 2),
        ("the whole history in one page", Some(history.len()), history.len()),
        ("a page larger than the history", Some(history.len() + 7), history.len()),
        ("no page size at all", None, history.len()),
    ];
    for (case, max_results, first_page) in rows {
        let router = emulator();
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut query: Vec<String> = Vec::new();
            if let Some(size) = max_results {
                query.push(format!("maxResults={size}"));
            }
            if let Some(token) = token.as_deref() {
                query.push(format!("nextToken={token}"));
            }
            let (status, page) = call(
                &router,
                "GET",
                &versions_uri(SECRETS_EXTENSION, &query),
                None,
            )
            .await;
            assert_eq!(status, 200, "case {case:?}: page {pages} got {page}");
            let page_versions = versions(&page);
            if pages == 0 {
                assert_eq!(
                    page_versions.len(),
                    *first_page,
                    "case {case:?}: the first page carries {first_page} items, got {page}"
                );
            }
            assert!(
                page_versions.len() <= max_results.unwrap_or(history.len()),
                "case {case:?}: a page never carries more than was asked for, got {page}"
            );
            seen.extend(page_versions);
            pages += 1;
            assert!(
                pages <= history.len() + 1,
                "case {case:?}: the walk must end, it has made {pages} pages"
            );
            match page["nextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            seen,
            history.to_vec(),
            "case {case:?}: the walk visits every release exactly once, newest first"
        );
    }
}

/// An identifier the published set does not hold names no extension whatever its spelling,
/// so it lists no releases and is answered the modelled `ResourceNotFoundException`.
#[tokio::test]
async fn an_extension_the_catalog_does_not_publish_lists_no_versions() {
    let router = emulator();
    // (case, the identifier a caller addressed)
    let rows: &[(&str, String)] = &[
        ("an identifier the catalog does not publish", "vendor:absent".to_string()),
        ("an identifier outside the identifier production", "NotAnExtensionId".to_string()),
        ("an identifier with no namespace at all", "secretsmanager".to_string()),
        ("an identifier past the length the model admits", "a".repeat(60)),
    ];
    for (case, identifier) in rows {
        let (status, refused) = call(
            &router,
            "GET",
            &format!("/extensions/{identifier}/versions"),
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
            error_message(&refused),
            "Resource cannot be found",
            "case {case:?}: got {refused}"
        );
        assert_eq!(
            refused["resourceType"],
            json!("Extension"),
            "case {case:?}: got {refused}"
        );
        assert_eq!(
            refused["identifier"],
            json!(identifier),
            "case {case:?}: the refusal names the identifier looked up, got {refused}"
        );
    }
}

/// A continuation token names a position in ONE sequence, so a token this listing did not
/// issue for THIS extension under THIS selector is refused with the modelled
/// `ValidationException` whose `semanticError` names the token as CORRUPTED — never served
/// as some other page.
#[tokio::test]
async fn a_next_token_of_another_sequence_is_refused() {
    let router = emulator();
    // A token this store issued for the unfiltered history of one extension: the first page
    // of one item is not the last, so it carries one.
    let issued_for = |extension: &str, selector: Option<&str>| {
        let mut query = vec!["maxResults=1".to_string()];
        if let Some(selector) = selector {
            query.push(format!("versionSelector={selector}"));
        }
        versions_uri(extension, &query)
    };
    let token_of = |page: &Value| {
        page["nextToken"]
            .as_str()
            .unwrap_or_else(|| panic!("a first page of one item carries a token: {page}"))
            .to_string()
    };

    let (_, first) = call(&router, "GET", &issued_for(SECRETS_EXTENSION, None), None).await;
    let secrets_token = token_of(&first);
    let (_, filtered) = call(
        &router,
        "GET",
        &issued_for(SECRETS_EXTENSION, Some("1.x.x")),
        None,
    )
    .await;
    let filtered_token = token_of(&filtered);
    let (_, appconfig) = call(&router, "GET", &issued_for(APPCONFIG_EXTENSION, None), None).await;
    let appconfig_token = token_of(&appconfig);
    // A token this store issued for a listing of another COLLECTION entirely.
    create_profile(&router, "token-donor").await;
    create_profile(&router, "token-donor-two").await;
    let (_, profiles) = call(&router, "GET", "/profiles?maxResults=1", None).await;
    let donated = token_of(&profiles);

    let mut tampered = secrets_token.clone();
    tampered.replace_range(
        0..1,
        if secrets_token.starts_with('a') { "b" } else { "a" },
    );

    // (case, the token a caller handed back, the query the listing was asked with)
    let rows: Vec<(String, String, Vec<String>)> = vec![
        (
            "a word a caller made up".to_string(),
            "nextplease".to_string(),
            Vec::new(),
        ),
        (
            "a version, spelled as the caller sees it".to_string(),
            "1_10_1".to_string(),
            Vec::new(),
        ),
        (
            "hexadecimal of the right alphabet but not this store's".to_string(),
            "0".repeat(74),
            Vec::new(),
        ),
        (
            "a token of this listing with a byte changed".to_string(),
            tampered,
            Vec::new(),
        ),
        (
            "a token issued for another extension's history".to_string(),
            appconfig_token,
            Vec::new(),
        ),
        (
            "a token issued for the same history under a selector".to_string(),
            filtered_token,
            Vec::new(),
        ),
        (
            "a token issued for the unfiltered history, replayed under a selector".to_string(),
            secrets_token.clone(),
            vec!["versionSelector=1.x.x".to_string()],
        ),
        (
            "a token another listing of this store issued".to_string(),
            donated,
            Vec::new(),
        ),
    ];
    for (case, token, extra) in rows {
        let mut query = extra;
        query.push(format!("nextToken={token}"));
        let (status, refused) = call(
            &router,
            "GET",
            &versions_uri(SECRETS_EXTENSION, &query),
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
        assert!(
            !refused.to_string().contains(&token),
            "case {case:?}: the refusal must not echo the token, got {refused}"
        );
    }

    // The token this listing DID issue still resumes it, at the release after the first.
    let (status, resumed) = call(
        &router,
        "GET",
        &versions_uri(
            SECRETS_EXTENSION,
            &[format!("nextToken={secrets_token}")],
        ),
        None,
    )
    .await;
    assert_eq!(status, 200, "the issued token resumes the walk, got {resumed}");
    assert_eq!(
        versions(&resumed),
        vec!["1.10.1", "1.2.0", "1.0.0"],
        "the issued token resumes at the release after the first, got {resumed}"
    );
}

/// One member of a version listing this service judges itself, and the refusal it earns.
struct FieldCase {
    case: &'static str,
    /// The query the request carries.
    query: &'static str,
    /// The member path the refusal names.
    field: &'static str,
    /// The constraint the refusal states.
    constraint: &'static str,
}

/// A member of the request this service judges itself earns the modelled
/// `ValidationException`, naming the member's path, the bound the model declares and the
/// value the constraint evaluated.
#[tokio::test]
async fn a_member_outside_its_modelled_bound_is_refused() {
    let router = emulator();
    for FieldCase {
        case,
        query,
        field,
        constraint,
    } in [
        FieldCase {
            case: "a selector that is no version prefix",
            query: "versionSelector=latest",
            field: "versionSelector",
            constraint: "regexp(^(0|[1-9]\\d{0,7})(\\.[xX*](\\.[xX*])?|\\.(0|[1-9]\\d{0,7})(\\.([xX*]|0|[1-9]\\d{0,7}))?)?$)",
        },
        FieldCase {
            case: "a selector of four segments",
            query: "versionSelector=1.2.3.4",
            field: "versionSelector",
            constraint: "regexp(^(0|[1-9]\\d{0,7})(\\.[xX*](\\.[xX*])?|\\.(0|[1-9]\\d{0,7})(\\.([xX*]|0|[1-9]\\d{0,7}))?)?$)",
        },
        FieldCase {
            case: "a page size below the modelled minimum",
            query: "maxResults=0",
            field: "maxResults",
            constraint: "between(1,100)",
        },
        FieldCase {
            case: "a page size past the modelled maximum",
            query: "maxResults=101",
            field: "maxResults",
            constraint: "between(1,100)",
        },
        FieldCase {
            case: "a token outside the token alphabet",
            query: "nextToken=not%20a%20token",
            field: "nextToken",
            // A token is DECODED rather than measured: a character its encoding does not
            // write is named as that character class, not as the length bound the value may
            // well satisfy.
            constraint: "base64Character",
        },
    ] {
        let (status, refused) = call(
            &router,
            "GET",
            &versions_uri(SECRETS_EXTENSION, &[query.to_string()]),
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
        let reported = field_constraint(&refused)
            .unwrap_or_else(|| panic!("case {case:?}: no fieldConstraint in {refused}"));
        assert_eq!(
            reported,
            (field.to_string(), constraint.to_string()),
            "case {case:?}: got {refused}"
        );
    }
}
