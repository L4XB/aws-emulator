// SPDX-License-Identifier: CC0-1.0

//! The GRAMMAR of the `Path` a hierarchy read names, which is the parameter-name grammar
//! applied to a prefix.
//!
//! RULE under test: **a parameter path is a hierarchy of NAMED levels, so a value carrying a
//! level with nothing in it — two separators in a row — does not meet the parameter name
//! requirements and is refused `ValidationException` with the paragraph the service states
//! those requirements in, however the read asks (recursively or not) and wherever the path is
//! named, while a path whose levels all carry a name is served.**
//!
//! Why it matters: a caller that builds a path by concatenation (`prefix + "/" + leaf`, where
//! the prefix already ends in a separator) gets a silent empty result instead of the
//! validation error that says the path is malformed, so the caller concludes the hierarchy is
//! empty and the bug in it stays hidden.
//!
//! The rows differ along what the rule generalises over: where in the path the empty level
//! lies (leading, in the middle, more than one), whether the read is recursive, whether the
//! path is named by `GetParametersByPath` or by a `DescribeParameters` `Path` filter, and —
//! for the paths that ARE served — the separator forms that name the same hierarchy.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ssm_amazonssm::state::PARAMETER_NAME_REQUIREMENTS;

use crate::parameter_store::{call, error_code, error_message, router};

/// The parameter every case reads for: one leaf in a two-level hierarchy, put through the
/// front door.
async fn given_a_hierarchy(router: &MultiServiceRouter) {
    for name in ["/top/tier/item", "/top/other"] {
        let (status, put) = call(
            router,
            "PutParameter",
            &json!({"Name": name, "Value": "held", "Type": "String"}),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: {name} must be stored first, got {status} with {put}"
        );
    }
}

/// Read a hierarchy by path.
async fn by_path(router: &MultiServiceRouter, path: &str, recursive: bool) -> (u16, Value) {
    call(
        router,
        "GetParametersByPath",
        &json!({"Path": path, "Recursive": recursive}),
    )
    .await
}

/// RULE: a path carrying a level with no name in it is refused with the parameter-name
/// requirements, and a path whose levels all carry a name is served.
#[tokio::test]
async fn a_path_with_an_empty_level_does_not_meet_the_name_requirements() {
    let router = router();
    given_a_hierarchy(&router).await;

    // (case, the path, whether the read is recursive, whether it is refused)
    let rows: Vec<(&str, &str, bool, bool)> = vec![
        ("an empty level in the middle", "/top//tier", false, true),
        (
            "the same path read recursively",
            "/top//tier",
            true,
            true,
        ),
        ("an empty level at the front", "//top", false, true),
        ("nothing but two separators", "//", false, true),
        ("an empty level at the end", "/top//", false, true),
        ("two empty levels", "/a//b//c", true, true),
        (
            "an empty level under a level that exists",
            "/top//other",
            false,
            true,
        ),
        ("the hierarchy itself", "/top/tier", false, false),
        ("the level above it", "/top", false, false),
        ("the same level with a trailing separator", "/top/", false, false),
        ("the root", "/", true, false),
    ];

    for (case, path, recursive, refused) in rows {
        let (status, answered) = by_path(&router, path, recursive).await;
        if refused {
            assert_eq!(
                (status, error_code(&answered)),
                (400, "ValidationException".to_string()),
                "case {case:?}: expected {path:?} to be refused, got {status} with {answered}"
            );
            let stated = error_message(&answered);
            assert!(
                stated.starts_with("The parameter doesn't meet the parameter name requirements."),
                "case {case:?}: expected the requirements paragraph, got {stated:?}"
            );
            assert_eq!(
                stated, PARAMETER_NAME_REQUIREMENTS,
                "case {case:?}: expected the one paragraph the service states the name \
                 requirements in, got {stated:?}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected {path:?} to be served, got {status} with {answered}"
        );
    }

    // The hierarchy really is there, so the refusals above are about the path and not about
    // what the store holds.
    let (status, served) = by_path(&router, "/top", true).await;
    let names: Vec<String> = served["Parameters"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|parameter| parameter["Name"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        (status, names),
        (
            200,
            vec!["/top/other".to_string(), "/top/tier/item".to_string()]
        ),
        "the recursive read of the hierarchy must report what was stored, got {served}"
    );
}

/// RULE: the same grammar holds wherever a path is named — a `DescribeParameters` `Path`
/// filter carrying an empty level is refused too.
#[tokio::test]
async fn a_path_filter_is_held_to_the_same_grammar() {
    let router = router();
    given_a_hierarchy(&router).await;

    // (case, the filter's value, whether it is refused)
    let rows: Vec<(&str, &str, bool)> = vec![
        ("an empty level in the middle", "/top//tier", true),
        ("an empty level at the front", "//top", true),
        ("an empty level at the end", "/top//", true),
        ("a path whose levels all carry a name", "/top/tier", false),
    ];

    for (case, path, refused) in rows {
        let (status, answered) = call(
            &router,
            "DescribeParameters",
            &json!({"ParameterFilters": [{"Key": "Path", "Values": [path]}]}),
        )
        .await;
        if refused {
            assert_eq!(
                (status, error_code(&answered)),
                (400, "InvalidFilterValue".to_string()),
                "case {case:?}: expected the filter value {path:?} to be refused, got {status} \
                 with {answered}"
            );
            assert_eq!(
                error_message(&answered),
                PARAMETER_NAME_REQUIREMENTS,
                "case {case:?}: expected the name-requirements paragraph, got {answered}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the filter value {path:?} to be served, got {status} with \
             {answered}"
        );
    }
}
