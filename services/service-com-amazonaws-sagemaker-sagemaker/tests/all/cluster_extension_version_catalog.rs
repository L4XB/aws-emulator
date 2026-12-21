// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `ListClusterExtensionVersions`: the catalogue of versions
//! SageMaker HyperPod offers an extension for installation under.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses.
//!
//! The rules asserted here are:
//!
//! * the listing reports the versions the service offers the named extension under, from the
//!   highest version to the lowest, each in the modelled `ExtensionVersion` form;
//! * a name the service offers no extension under is answered with an empty list rather than
//!   with a failure, whatever shape that name has;
//! * one page carries at most the `MaxResults` the request asked for and a `NextToken` only
//!   where a further page exists, so a paginating client walks the catalogue exactly once;
//! * a `NextToken` that names no boundary of the result set is refused 400
//!   `ValidationException`, and a `MaxResults` outside the modelled range never reaches the
//!   handler.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};

/// An extension name the service offers versions under.
///
/// Catalog source: `smithy_query(query="doc", shape="ListClusterExtensionVersionsRequest",
/// member="ExtensionName")` — "for example `sagemaker-observability`".
const OFFERED_EXTENSION: &str = "sagemaker-observability";

/// The versions one `ListClusterExtensionVersions` answer reports.
fn listed_versions(answer: &Value) -> Vec<String> {
    answer["ExtensionVersions"]
        .as_array()
        .unwrap_or_else(|| panic!("expected an ExtensionVersions list, got {answer}"))
        .iter()
        .map(|summary| str_field(summary, "ExtensionVersion"))
        .collect()
}

/// `version` read as the MAJOR.MINOR.PATCH numbers the modelled `ExtensionVersion` form
/// (`^[0-9]+\.[0-9]+\.[0-9]+$`, len 1..64) carries, or `None` where it has no such form.
fn extension_version_rank(version: &str) -> Option<(u64, u64, u64)> {
    let parts: Vec<&str> = version.split('.').collect();
    if !(1..=64).contains(&version.len()) || parts.len() != 3 {
        return None;
    }
    let numbers: Vec<u64> = parts
        .iter()
        .filter_map(|part| part.parse::<u64>().ok())
        .collect();
    match numbers[..] {
        [major, minor, patch] => Some((major, minor, patch)),
        _ => None,
    }
}

/// RULE: the listing reports the versions the service offers the named extension under, from
/// the highest version to the lowest, each one in the modelled `ExtensionVersion` form.
#[tokio::test]
async fn offered_versions_are_reported_highest_first() {
    let emulator = Emulator::new();

    let listed = listed_versions(
        &emulator
            .ok(
                "ListClusterExtensionVersions",
                &json!({ "ExtensionName": OFFERED_EXTENSION }),
            )
            .await,
    );
    assert!(
        !listed.is_empty(),
        "case {OFFERED_EXTENSION:?}: expected at least one offered version, got {listed:?}"
    );
    assert!(
        listed.len() <= 100,
        "case {OFFERED_EXTENSION:?}: expected at most the modelled 100 summaries, \
         got {listed:?}"
    );
    let ranks: Vec<(u64, u64, u64)> = listed
        .iter()
        .map(|version| {
            extension_version_rank(version).unwrap_or_else(|| {
                panic!("case {OFFERED_EXTENSION:?}: expected an ExtensionVersion, got {version:?}")
            })
        })
        .collect();
    for (pair, versions) in ranks.windows(2).zip(listed.windows(2)) {
        assert!(
            pair[0] > pair[1],
            "case {OFFERED_EXTENSION:?}: expected the higher version first, got {versions:?} \
             in {listed:?}"
        );
    }

    // The catalogue is a fact about the service, not about the caller: the same request
    // signed for another Region reports the same versions.
    let (status, elsewhere) = emulator
        .call_in(
            "eu-west-1",
            "ListClusterExtensionVersions",
            &json!({ "ExtensionName": OFFERED_EXTENSION }),
        )
        .await;
    assert_eq!(
        (status, listed_versions(&elsewhere)),
        (200, listed.clone()),
        "case {OFFERED_EXTENSION:?} in eu-west-1: expected the same catalogue, got {elsewhere}"
    );
}

/// RULE: a name the service offers no extension under is answered with an empty list rather
/// than with a failure.
#[tokio::test]
async fn a_name_the_service_offers_nothing_under_is_answered_with_an_empty_list() {
    let emulator = Emulator::new();

    // Rows differ along the shape of a name the catalogue does not carry: a name in another
    // extension family, an unknown name within the offered family, a near-miss of an offered
    // name, a one-character name and a name at the modelled 128-character length bound.
    let long_name: String = format!("a{}", "-b".repeat(63));
    let cases = [
        ("another family", "eks-pod-identity-agent".to_string()),
        ("unknown in the family", "sagemaker-nothing-like-it".to_string()),
        ("a near miss", "sagemaker-observabilit".to_string()),
        ("the shortest name", "a".to_string()),
        ("the longest name", long_name),
    ];
    for (case, name) in cases {
        let (status, answer) = emulator
            .call(
                "ListClusterExtensionVersions",
                &json!({ "ExtensionName": name }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?} ({name:?}): expected HTTP 200, got {status} with {answer}"
        );
        assert_eq!(
            listed_versions(&answer),
            Vec::<String>::new(),
            "case {case:?} ({name:?}): expected an empty list, got {answer}"
        );
        assert!(
            answer.get("NextToken").is_none(),
            "case {case:?} ({name:?}): expected no token on an empty list, got {answer}"
        );
    }
}

/// RULE: one page carries at most the page size the request asked for, and the `NextToken`
/// resumes after it — so walking the token reports every offered version exactly once,
/// whatever page size the caller asked for.
#[tokio::test]
async fn walking_the_token_reports_every_offered_version_once() {
    let emulator = Emulator::new();
    let whole = listed_versions(
        &emulator
            .ok(
                "ListClusterExtensionVersions",
                &json!({ "ExtensionName": OFFERED_EXTENSION }),
            )
            .await,
    );

    // Rows differ along the page size asked for: absent (the documented "up to 100"), each
    // bound of `MaxResults`' modelled 1..100 range, and a size between them.
    for max_results in [None, Some(1), Some(2), Some(100)] {
        let case = format!("max_results={max_results:?}");
        let expected_page = max_results.map_or(100, |max| {
            usize::try_from(max).expect("a positive page size")
        });
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0_usize;
        loop {
            let mut body = json!({ "ExtensionName": OFFERED_EXTENSION });
            if let Some(max) = max_results {
                body["MaxResults"] = json!(max);
            }
            if let Some(ref token) = token {
                body["NextToken"] = json!(token);
            }
            let answer = emulator.ok("ListClusterExtensionVersions", &body).await;
            let page = listed_versions(&answer);
            assert!(
                page.len() <= expected_page,
                "case {case:?}: expected at most {expected_page} per page, got {page:?}"
            );
            seen.extend(page);
            pages += 1;
            assert!(
                pages <= whole.len() + 1,
                "case {case:?}: expected the walk to stop, got {pages} pages and {seen:?}"
            );
            match answer.get("NextToken").and_then(Value::as_str) {
                None => break,
                Some(next) => {
                    assert!(
                        seen.len() < whole.len(),
                        "case {case:?}: expected no token on the last page, got {next:?} \
                         after {seen:?}"
                    );
                    token = Some(next.to_string());
                }
            }
        }
        assert_eq!(
            seen, whole,
            "case {case:?}: expected the whole catalogue in order, got {seen:?}"
        );
    }
}

/// RULE: a `NextToken` that names no boundary of the result set is refused 400
/// `ValidationException`, and a `MaxResults` outside the modelled range never reaches the
/// listing at all.
#[tokio::test]
async fn an_unusable_request_is_refused_rather_than_answered() {
    let emulator = Emulator::new();

    // (case, the token offered) — a token this service never minted, in each form a client
    // could offer one.
    let tokens = [
        ("not hex at all", "not-a-token"),
        ("hex of a version the service does not offer", "392e392e39"),
        (
            "hex of something that is no version",
            "73616765206d616b6572",
        ),
    ];
    for (case, token) in tokens {
        let (status, refused) = emulator
            .call(
                "ListClusterExtensionVersions",
                &json!({ "ExtensionName": OFFERED_EXTENSION, "NextToken": token }),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            "Invalid or expired next token",
            "case {case:?}: expected the stale-token sentence, got {refused}"
        );
    }

    // `MaxResults` is modelled `range 1..100`: each bound is served, one past either bound is
    // refused before the handler runs.
    for (case, max_results, expected) in [
        ("the low bound", 1, 200),
        ("the high bound", 100, 200),
        ("below the low bound", 0, 400),
        ("past the high bound", 101, 400),
    ] {
        let (status, answer) = emulator
            .call(
                "ListClusterExtensionVersions",
                &json!({ "ExtensionName": OFFERED_EXTENSION, "MaxResults": max_results }),
            )
            .await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected}, got {status} with {answer}"
        );
    }

    // `ExtensionName` is modelled required, `len 1..128` and
    // `pattern ^[a-z]([a-z0-9]|-[a-z0-9])*$`: a request outside any of those never reaches
    // the catalogue.
    for (case, body) in [
        ("no ExtensionName", json!({})),
        ("an empty ExtensionName", json!({ "ExtensionName": "" })),
        (
            "an ExtensionName past the length bound",
            json!({ "ExtensionName": format!("a{}", "b".repeat(128)) }),
        ),
        (
            "an ExtensionName outside the pattern",
            json!({ "ExtensionName": "SageMaker_Observability" }),
        ),
    ] {
        let (status, answer) = emulator
            .call("ListClusterExtensionVersions", &body)
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answer}"
        );
    }
}
