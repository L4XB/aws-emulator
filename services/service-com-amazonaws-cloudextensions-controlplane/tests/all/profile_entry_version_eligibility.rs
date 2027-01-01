// SPDX-License-Identifier: CC0-1.0

//! Which release a profile entry RUNS, and which release it is told is the latest it has.
//!
//! The rules under test, each asserted over a table of inputs:
//!
//! * the release an entry runs is the highest its policy selects, and the `latestVersion` it
//!   reports is the newest release that policy leaves eligible — the top of the line the
//!   entry tracks, which is below the catalog's newest release whenever the selector excludes
//!   it;
//! * a create that states no `versionPolicy` is given the service's own — automatic updates
//!   inside the extension's earliest published major line — and runs that line's newest
//!   release;
//! * every entry-shaped answer reports the same thing: a create, the `GetProfileEntry` that
//!   reads it back, and an update that replaces the policy all answer from one projection.
//!
//! The catalog these cases are held against is the service's own: the release history each
//! expectation is written against is read over the wire (`ListExtensionVersions`) rather
//! than restated here.
//!
//! With a catalog whose history does not move, the two version members coincide for every
//! policy a request can state — an entry runs the newest release its policy leaves eligible —
//! so the one case that tells them apart is an entry PINNED below the catalog's newest
//! release, which is covered where the derivations live
//! (`src/state/views.rs::an_entry_runs_what_its_policy_selects_and_has_what_that_policy_leaves_eligible`).

use serde_json::{json, Value};

use crate::harness::{
    call, create_entry, create_profile, default_version_binding, emulator, id_of,
    published_extension_ids, released_versions, APPCONFIG_EXTENSION, PARAMETERS_EXTENSION,
    SECRETS_EXTENSION,
};

/// One entry's version policy, and the two version members the entry must report under it.
struct EligibilityCase {
    case: &'static str,
    extension: &'static str,
    /// The `versionPolicy` the create carries.
    policy: Value,
    /// The release the entry runs (`resolvedVersion`).
    resolved: &'static str,
    /// The newest release the policy leaves eligible (`latestVersion`).
    latest: &'static str,
}

/// Whether `release` carries every segment `selector` pins.
///
/// A `SemanticVersionSelector` is a version PREFIX: a segment it leaves out, or spells `x`,
/// `X` or `*`, matches any value (from the member's own documentation,
/// `smithy_query(query="shape",shape="VersionPolicy")`). Recomputed here so a case's
/// expectation is derived from the published history rather than taken from the answer under
/// test.
fn admits(selector: &str, release: &str) -> bool {
    let mut pinned = selector.split('.');
    release.split('.').all(|segment| match pinned.next() {
        None | Some("x" | "X" | "*") => true,
        Some(value) => value == segment,
    }) && pinned.next().is_none()
}

/// The versions `ListExtensionVersions` reports for `extension`, newest first.
async fn published_releases(
    router: &::smithy_server_runtime::MultiServiceRouter,
    extension: &str,
) -> Vec<String> {
    released_versions(router, extension)
        .await
        .iter()
        .filter_map(|item| item["version"].as_str().map(str::to_string))
        .collect()
}

/// RULE: the release an entry runs is the highest its version policy selects, and the
/// `latestVersion` it reports is the newest release that policy leaves eligible — on the
/// create and on every read of it.
///
/// The rows differ along the FORM of the selector (a major, a wildcard minor and patch, a
/// pinned minor, an exact release, no selector at all), along the update strategy, and
/// along the extension — including extensions and lines the issue did not cite. The newest
/// published release each row is held against is read over the wire
/// (`ListExtensionVersions`) rather than restated here.
#[tokio::test]
async fn an_entry_reports_the_newest_release_its_policy_leaves_eligible() {
    for (row, EligibilityCase {
        case,
        extension,
        policy,
        resolved,
        latest,
    }) in [
        EligibilityCase {
            case: "a line with one release",
            extension: PARAMETERS_EXTENSION,
            policy: json!({ "updateStrategy": "AUTOMATIC", "versionSelector": "1.x.x" }),
            resolved: "1.0.0",
            latest: "1.0.0",
        },
        EligibilityCase {
            case: "a major line holding several releases, ordered numerically",
            extension: SECRETS_EXTENSION,
            policy: json!({ "updateStrategy": "AUTOMATIC", "versionSelector": "1" }),
            resolved: "1.10.1",
            latest: "1.10.1",
        },
        EligibilityCase {
            case: "a minor line inside a major that has later minors",
            extension: SECRETS_EXTENSION,
            policy: json!({ "versionSelector": "1.2.x" }),
            resolved: "1.2.0",
            latest: "1.2.0",
        },
        EligibilityCase {
            case: "an exact release the entry does not move off",
            extension: APPCONFIG_EXTENSION,
            policy: json!({ "updateStrategy": "MANUAL", "versionSelector": "1.0.0" }),
            resolved: "1.0.0",
            latest: "1.0.0",
        },
        EligibilityCase {
            case: "a selector inside the newest major",
            extension: APPCONFIG_EXTENSION,
            policy: json!({ "versionSelector": "2.x.x" }),
            resolved: "2.0.0",
            latest: "2.0.0",
        },
        EligibilityCase {
            case: "a policy that constrains nothing leaves every release eligible",
            extension: SECRETS_EXTENSION,
            policy: json!({ "updateStrategy": "AUTOMATIC" }),
            resolved: "2.0.0",
            latest: "2.0.0",
        },
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let profile = format!("eligibility-case-{row:02}");
        create_profile(&router, &profile).await;
        let (status, entry) = create_entry(
            &router,
            &profile,
            extension,
            json!({ "versionPolicy": policy.clone() }),
        )
        .await;
        assert_eq!(status, 201, "case {case:?}: got {status} {entry}");

        // The release history this row is judged against, newest first, read over the wire
        // rather than restated here.
        let published = published_releases(&router, extension).await;
        for expected in [resolved, latest] {
            assert!(
                published.contains(&expected.to_string()),
                "case {case:?}: the case names a published release, got {published:?}"
            );
        }
        assert_eq!(
            entry["resolvedVersion"],
            json!(resolved),
            "case {case:?}: the entry runs the release its policy selects, got {entry}"
        );
        assert_eq!(
            entry["latestVersion"],
            json!(latest),
            "case {case:?}: the newest release the policy leaves eligible, got {entry}"
        );
        assert_eq!(
            entry["versionPolicy"], policy,
            "case {case:?}: the stored policy is reported back, got {entry}"
        );

        // No release the row's selector excludes is ever reported as the latest the entry
        // has: the eligible set is recomputed here from the published history and the
        // selector, so the expectation is derived from the catalog rather than from the
        // answer under test.
        let selector = policy["versionSelector"].as_str();
        let eligible: Vec<&String> = published
            .iter()
            .filter(|release| selector.is_none_or(|selector| admits(selector, release)))
            .collect();
        assert!(
            eligible.iter().any(|release| release.as_str() == latest),
            "case {case:?}: the release the entry reports as its latest is one its policy \
             leaves eligible, got {eligible:?}"
        );
        for release in published
            .iter()
            .filter(|release| !eligible.contains(release))
        {
            assert_ne!(
                entry["latestVersion"],
                json!(release),
                "case {case:?}: a release the policy excludes is not the latest the entry \
                 has, got {entry}"
            );
        }

        let (status, read) = call(
            &router,
            "GET",
            &format!("/profiles/{profile}/entries/{}", id_of(&entry)),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: read the entry back, got {read}");
        assert_eq!(
            read, entry,
            "case {case:?}: a read reports the entry the create reported"
        );
    }
}

/// RULE: a create that states no version policy is given the service's own — automatic
/// updates inside the extension's earliest published major line — and runs the newest
/// release of that line.
///
/// Driven from the catalog, so every extension the service publishes is a case: the policy
/// the entry is given and the release it runs are computed from each extension's published
/// history.
#[tokio::test]
async fn an_entry_that_states_no_policy_tracks_the_earliest_published_line() {
    let router = emulator();
    let published_ids = published_extension_ids(&router).await;
    assert!(
        published_ids.len() > 1,
        "the catalog publishes more than one extension, got {published_ids:?}"
    );

    for (row, extension) in published_ids.iter().enumerate() {
        let profile = format!("defaulted-policy-{row:02}");
        create_profile(&router, &profile).await;
        let (status, entry) = create_entry(&router, &profile, extension, json!({})).await;
        assert_eq!(
            status, 201,
            "case {extension:?}: a create that states no policy, got {status} {entry}"
        );

        let (policy, running) = default_version_binding(&router, extension).await;
        assert_eq!(
            entry["versionPolicy"], policy,
            "case {extension:?}: an entry that states no policy is created under the \
             service's own, got {entry}"
        );
        assert_eq!(
            entry["resolvedVersion"],
            json!(running),
            "case {extension:?}: an entry that states no policy runs the newest release of \
             the line it was put on, got {entry}"
        );
        assert_eq!(
            entry["latestVersion"],
            json!(running),
            "case {extension:?}: the newest release that line has, got {entry}"
        );

        // The release the entry reports is one the catalog publishes, and it is the newest
        // inside the line the service put the entry on.
        let published = published_releases(&router, extension).await;
        let line = running.split('.').next().unwrap_or_default();
        assert_eq!(
            published
                .iter()
                .find(|release| release.starts_with(&format!("{line}."))),
            Some(&running),
            "case {extension:?}: the bound release is the newest of its line, got \
             {published:?}"
        );

        let (status, read) = call(
            &router,
            "GET",
            &format!("/profiles/{profile}/entries/{}", id_of(&entry)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {extension:?}: read the entry back, got {read}"
        );
        assert_eq!(
            read, entry,
            "case {extension:?}: a read reports the entry the create reported"
        );
    }
}

/// RULE: an update that replaces the version policy re-selects both the release the entry
/// runs and the newest release it has; the body it answers is the one a later read reports —
/// the update, the create and the read are one projection.
#[tokio::test]
async fn replacing_the_policy_re_selects_the_release_the_entry_runs() {
    let router = emulator();
    create_profile(&router, "policy-update").await;
    let (status, entry) = create_entry(
        &router,
        "policy-update",
        SECRETS_EXTENSION,
        json!({ "versionPolicy": { "updateStrategy": "AUTOMATIC", "versionSelector": "1.2" } }),
    )
    .await;
    assert_eq!(status, 201, "the entry the case starts from, got {entry}");
    assert_eq!(
        (&entry["resolvedVersion"], &entry["latestVersion"]),
        (&json!("1.2.0"), &json!("1.2.0")),
        "the minor line the entry starts on holds one release, so it runs it and has \
         nothing newer, got {entry}"
    );

    let uri = format!("/profiles/policy-update/entries/{}", id_of(&entry));
    let patch = json!({ "versionPolicy": { "updateStrategy": "AUTOMATIC", "versionSelector": "2" } });
    let (status, updated) = call(&router, "PATCH", &uri, Some(&patch)).await;
    assert_eq!(status, 200, "replace the policy, got {status} {updated}");
    assert_eq!(
        updated["versionPolicy"], patch["versionPolicy"],
        "the policy the update stated is the one in force, got {updated}"
    );
    assert_eq!(
        (&updated["resolvedVersion"], &updated["latestVersion"]),
        (&json!("2.0.0"), &json!("2.0.0")),
        "the release the new policy selects, and the newest release that line has, got \
         {updated}"
    );

    let (status, read) = call(&router, "GET", &uri, None).await;
    assert_eq!(status, 200, "read the updated entry back, got {read}");
    assert_eq!(
        read["versionPolicy"], updated["versionPolicy"],
        "a read reports the policy the update left, got {read}"
    );
    assert_eq!(
        read["resolvedVersion"], updated["resolvedVersion"],
        "a read reports the release the update left, got {read}"
    );
    assert_eq!(
        read["latestVersion"], updated["latestVersion"],
        "a read reports the latest release the update reported, got {read}"
    );
}
