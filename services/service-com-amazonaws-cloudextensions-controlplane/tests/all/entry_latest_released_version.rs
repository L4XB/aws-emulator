// SPDX-License-Identifier: CC0-1.0

//! What a profile entry is told about the releases it HAS, as against the release it runs.
//!
//! The rules under test, both asserted over every extension the catalog publishes:
//!
//! * the `latestVersion` an entry reports is the newest release its version policy leaves
//!   eligible — the top of the line the entry tracks — so an entry whose selector names an
//!   older line is told that line's newest release and not the catalog's;
//! * an entry whose create states no `versionPolicy` is given the service's own: automatic
//!   updates inside the extension's EARLIEST published major line, whose newest release it
//!   then runs and reports.
//!
//! Every expectation is read off the catalog over the wire (`GetExtension`,
//! `ListExtensionVersions`) rather than restated here, so the cases are the extensions the
//! service actually publishes, including the ones with one release only and the ones whose
//! newest release sits in a later major line.

use serde_json::json;

use crate::harness::{
    call, create_entry, create_profile, default_version_binding, emulator, id_of,
    published_extension_ids, released_versions, uri_label,
};

/// The version `GetExtension` reports for `extension` — the extension's own latest released
/// version, as the catalog's read of it publishes it.
async fn published_version(
    router: &::smithy_server_runtime::MultiServiceRouter,
    extension: &str,
) -> String {
    let (status, read) = call(
        router,
        "GET",
        &format!("/extensions/{}", uri_label(extension)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {extension:?}: read the published extension, got {status} {read}"
    );
    read["version"]
        .as_str()
        .unwrap_or_else(|| panic!("case {extension:?}: no version in {read}"))
        .to_string()
}

/// The releases `ListExtensionVersions` reports for `extension`, in the order it reports
/// them (newest first).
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

/// RULE: an entry reports as its `latestVersion` the newest release its version policy leaves
/// eligible, and an entry that states no policy is created under the service's own —
/// automatic updates inside the extension's earliest published major line — and runs that
/// line's newest release.
///
/// Two rows per extension — one entry pinned by an exact selector to the OLDEST release the
/// extension published, one stating no policy at all — so the cases differ along the number
/// of releases published (one, three, four), the distance between the pinned release and the
/// newest one (none, one major, three releases), and the form of the policy (an exact
/// selector, and none).
#[tokio::test]
async fn an_entry_is_told_the_newest_release_its_policy_leaves_eligible() {
    let router = emulator();
    let published_ids = published_extension_ids(&router).await;
    assert!(
        published_ids.len() > 1,
        "the catalog publishes more than one extension, got {published_ids:?}"
    );

    for (row, extension) in published_ids.iter().enumerate() {
        let releases = published_releases(&router, extension).await;
        let newest = releases
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {extension:?}: the catalog publishes no release"));
        let oldest = releases
            .last()
            .cloned()
            .unwrap_or_else(|| panic!("case {extension:?}: the catalog publishes no release"));
        // The catalog's own read of the extension is where its latest released version is
        // published, so the two readers must agree about it.
        assert_eq!(
            published_version(&router, extension).await,
            newest,
            "case {extension:?}: the catalog's read publishes its newest release"
        );

        // An entry pinned to the oldest release: it runs that release, and that release is
        // also the newest one its selector leaves eligible.
        let pinned_profile = format!("pinned-{row:02}");
        create_profile(&router, &pinned_profile).await;
        let (status, pinned) = create_entry(
            &router,
            &pinned_profile,
            extension,
            json!({
                "versionPolicy": { "updateStrategy": "MANUAL", "versionSelector": oldest },
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {extension:?}: an entry pinned to {oldest}, got {status} {pinned}"
        );
        assert_eq!(
            pinned["resolvedVersion"],
            json!(oldest),
            "case {extension:?}: the entry runs the release its selector names, got {pinned}"
        );
        assert_eq!(
            pinned["latestVersion"],
            json!(oldest),
            "case {extension:?}: an exact selector leaves one release eligible, so that is \
             the latest the entry has, got {pinned}"
        );
        if oldest != newest {
            assert_ne!(
                pinned["latestVersion"],
                json!(newest),
                "case {extension:?}: a release the entry's policy excludes is not the latest \
                 it has, got {pinned}"
            );
        }

        // An entry that constrains nothing: it is created under the service's own policy and
        // runs the newest release of the line that policy puts it on.
        let open_profile = format!("unconstrained-{row:02}");
        create_profile(&router, &open_profile).await;
        let (status, open) = create_entry(&router, &open_profile, extension, json!({})).await;
        assert_eq!(
            status, 201,
            "case {extension:?}: an entry that states no policy, got {status} {open}"
        );
        let (default_policy, running) = default_version_binding(&router, extension).await;
        assert_eq!(
            open["versionPolicy"], default_policy,
            "case {extension:?}: an entry that states no policy is created under the \
             service's own, got {open}"
        );
        assert_eq!(
            (&open["resolvedVersion"], &open["latestVersion"]),
            (&json!(running), &json!(running)),
            "case {extension:?}: an unconstrained entry runs the newest release of the line \
             it was put on and is told that is the latest it has, got {open}"
        );
        assert!(
            releases.contains(&running),
            "case {extension:?}: the release the entry runs is one the catalog publishes, \
             got {running} against {releases:?}"
        );

        // Both entries read back exactly as they were reported.
        for (case, profile, entry) in [
            ("pinned", &pinned_profile, &pinned),
            ("unconstrained", &open_profile, &open),
        ] {
            let (status, read) = call(
                &router,
                "GET",
                &format!("/profiles/{profile}/entries/{}", id_of(entry)),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {extension:?} ({case}): read the entry back, got {status} {read}"
            );
            assert_eq!(
                &read, entry,
                "case {extension:?} ({case}): a read reports the entry the create reported"
            );
        }
    }
}
