// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the four reads over the catalog of modules a flow can
//! attach: `ListAvailableModules`, `GetAvailableModule`,
//! `ListAvailableModuleVersions` and `GetAvailableModuleVersion`.
//!
//! The rules under test are about the catalog, not about one recorded request.
//! The four reads answer from ONE catalog, so every module a listing reports
//! resolves through its own reader with the same members, and so does every
//! version; a listing reports the modules newest first by `createdAt` and a
//! module's versions highest version first counted NUMERICALLY rather than
//! lexically; only `ACTIVE` and `DEPRECATED` versions are reported, so a status
//! filter naming any other member of the modelled `ModuleVersionStatus` reports
//! none; a module or a version the catalog does not hold is not found, in a
//! refusal naming what was asked for; and both listings page by the shared page
//! walk, reporting every entry exactly once.
//!
//! The tables span what those rules generalise over: every entry of the catalog
//! rather than one of them, every member of the modelled `SubscriptionType` and
//! of `ModuleVersionStatus` as a filter, each published bound of the modelled
//! `maxResults` range and a value above it, and both kinds of missing address.
//!
//! The harness is [`super::module_catalog_harness`]'s, shared with
//! [`super::module_catalog_read_refusals`].

use service_com_amazonaws_rtbfabric_rtbfabric::state::{
    listed_modules, module_not_found_message, module_version_not_found_message, AvailableModule,
    MODULE_VERSION_STATUS_ACTIVE, MODULE_VERSION_STATUS_DEPRECATED, SUBSCRIPTION_TYPE_AWS_BUILT_IN,
};

use crate::module_catalog_harness::{entries, text, Fabric, REGION};

/// The members of the modelled `ModuleVersionStatus`
/// (`smithy_query(query="shape", shape="ModuleVersionStatus")`), which is what a
/// status filter may name.
const MODULE_VERSION_STATUS_VALUES: &[&str] =
    &["CREATING", "CREATE_FAILED", "ACTIVE", "DEPRECATED"];

/// The members of the modelled `SubscriptionType`
/// (`smithy_query(query="shape", shape="SubscriptionType")`).
const SUBSCRIPTION_TYPE_VALUES: &[&str] = &["MARKETPLACE", "PRIVATE", "AWS_BUILT_IN"];

/// The ARN the modelled `ModuleArn` pattern spells for a catalog module in the
/// Region the caller addressed: no account field, since a catalog module belongs
/// to no account.
fn module_arn(module: &AvailableModule) -> String {
    format!("arn:aws:rtbfabric:{REGION}::modules/{}", module.module_id)
}

/// The ARN the modelled `ModuleVersionArn` pattern spells for one version.
fn module_version_arn(module: &AvailableModule, version: &str) -> String {
    format!(
        "arn:aws:rtbfabric:{REGION}::modules/{}/versions/{version}",
        module.module_id
    )
}

/// Every module the catalog reports resolves through its own reader with the same
/// members, newest first, and the subscription-type filter reports exactly the
/// modules held that way.
#[tokio::test]
async fn every_listed_module_resolves_through_its_own_reader() {
    let fabric = Fabric::new();
    let catalog = listed_modules();
    assert!(
        !catalog.is_empty(),
        "expected the catalog to hold at least one module"
    );

    let (status, _, body) = fabric.get("/available-modules").await;
    assert_eq!(status, 200, "ListAvailableModules: {status} {body:?}");
    let listed = entries(&body, "modules");
    assert_eq!(
        listed.len(),
        catalog.len(),
        "expected the listing to report every module of the catalog, got {listed:?}"
    );

    for (reported, module) in listed.iter().zip(catalog.iter()) {
        let case = module.module_id;
        assert_eq!(
            text(reported, "moduleId"),
            module.module_id,
            "case {case:?}: expected the listing to report the modules newest first, got {listed:?}"
        );
        assert_eq!(
            text(reported, "moduleArn"),
            module_arn(module),
            "case {case:?}: expected the modelled ModuleArn spelling, got {reported:?}"
        );
        assert_eq!(
            text(reported, "subscriptionType"),
            module.subscription_type,
            "case {case:?}: expected the listing to report the module's subscription type"
        );

        // The same module through its own reader: one catalog, so the members
        // agree, and the single-module reader adds the ones the summary leaves
        // out.
        let path = format!("/available-modules/{}", module.module_id);
        let (status, _, read) = fabric.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetAvailableModule on {path:?} to answer 200, got {status} {read:?}"
        );
        for member in [
            "moduleId",
            "moduleArn",
            "moduleName",
            "subscriptionType",
            "subscriptionStatus",
        ] {
            assert_eq!(
                read[member], reported[member],
                "case {case:?}: expected {member:?} to agree between the listing and the reader"
            );
        }
        assert!(
            read["createdAt"].is_number(),
            "case {case:?}: expected the reader to report a createdAt, got {read:?}"
        );
        assert_eq!(
            read["marketplaceProductId"].is_null(),
            module.marketplace_product_id.is_none(),
            "case {case:?}: a marketplaceProductId belongs to a MARKETPLACE module alone"
        );
        // A read reports the same catalog however often it is taken.
        let (_, _, again) = fabric.get(&path).await;
        assert_eq!(
            again, read,
            "case {case:?}: expected a second read of {path:?} to report the same module"
        );
    }

    for wanted in SUBSCRIPTION_TYPE_VALUES {
        let path = format!("/available-modules?subscriptionType={wanted}");
        let (status, _, body) = fabric.get(&path).await;
        assert_eq!(
            status, 200,
            "case {wanted:?}: expected {path:?} to answer 200, got {status} {body:?}"
        );
        let expected: Vec<String> = catalog
            .iter()
            .filter(|module| module.subscription_type == *wanted)
            .map(|module| module.module_id.to_string())
            .collect();
        let reported: Vec<String> = entries(&body, "modules")
            .iter()
            .map(|module| text(module, "moduleId"))
            .collect();
        assert_eq!(
            reported, expected,
            "case {wanted:?}: expected the filter to report exactly the modules held that way"
        );
        if *wanted != SUBSCRIPTION_TYPE_AWS_BUILT_IN {
            assert!(
                reported.is_empty(),
                "case {wanted:?}: this emulator holds no module of that subscription type, got {reported:?}"
            );
        }
    }
}

/// A module's versions are reported highest version first counted numerically,
/// each resolves through its own reader, and a status filter reports exactly the
/// versions in that status — none at all for a status the readers do not report.
#[tokio::test]
async fn every_listed_version_resolves_through_its_own_reader() {
    let fabric = Fabric::new();

    for module in listed_modules() {
        let case = module.module_id;
        let path = format!("/available-modules/{}/versions", module.module_id);
        let (status, _, body) = fabric.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {path:?} to answer 200, got {status} {body:?}"
        );
        assert_eq!(
            text(&body, "moduleId"),
            module.module_id,
            "case {case:?}: expected the listing to report the module it was addressed to"
        );
        let expected: Vec<String> = module
            .listed_versions()
            .iter()
            .map(|version| version.version.to_string())
            .collect();
        let reported: Vec<String> = entries(&body, "versions")
            .iter()
            .map(|version| text(version, "version"))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the versions highest first, counted numerically"
        );

        for version in module.listed_versions() {
            let case = format!("{case}@{}", version.version);
            let path = format!(
                "/available-modules/{}/versions/{}",
                module.module_id, version.version
            );
            let (status, _, read) = fabric.get(&path).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected {path:?} to answer 200, got {status} {read:?}"
            );
            assert_eq!(
                text(&read, "moduleVersionArn"),
                module_version_arn(module, version.version),
                "case {case:?}: expected the modelled ModuleVersionArn spelling, got {read:?}"
            );
            assert_eq!(
                text(&read, "status"),
                version.status,
                "case {case:?}: expected the reader to report the version's status"
            );
            assert!(
                text(&read, "status") == MODULE_VERSION_STATUS_ACTIVE
                    || text(&read, "status") == MODULE_VERSION_STATUS_DEPRECATED,
                "case {case:?}: only an attachable or deprecated version is reported, got {read:?}"
            );
            let permissions = entries(&read, "permissions");
            let actions = entries(&read, "configurableActions");
            assert!(
                (1..=16).contains(&permissions.len()) && (1..=16).contains(&actions.len()),
                "case {case:?}: expected the modelled 1..16 permissions and actions, got {read:?}"
            );
            assert!(
                read["createdAt"].is_number() && read["updatedAt"].is_number(),
                "case {case:?}: expected both instants to be reported, got {read:?}"
            );
        }

        for wanted in MODULE_VERSION_STATUS_VALUES {
            let path = format!(
                "/available-modules/{}/versions?status={wanted}",
                module.module_id
            );
            let (status, _, body) = fabric.get(&path).await;
            assert_eq!(
                status, 200,
                "case {case:?}/{wanted:?}: expected {path:?} to answer 200, got {status} {body:?}"
            );
            let reported = entries(&body, "versions");
            let expected = module
                .listed_versions()
                .iter()
                .filter(|version| version.status == *wanted)
                .count();
            assert_eq!(
                reported.len(),
                expected,
                "case {case:?}/{wanted:?}: expected the filter to report the versions in that status, got {reported:?}"
            );
            for version in &reported {
                assert_eq!(
                    text(version, "status"),
                    *wanted,
                    "case {case:?}/{wanted:?}: expected every reported version to be in that status"
                );
            }
            if *wanted != MODULE_VERSION_STATUS_ACTIVE
                && *wanted != MODULE_VERSION_STATUS_DEPRECATED
            {
                assert!(
                    reported.is_empty(),
                    "case {case:?}/{wanted:?}: a status the readers do not report has no versions, got {reported:?}"
                );
            }
        }
    }
}

/// Both listings page by the shared walk: every entry is reported exactly once,
/// in the same order, whatever page size the caller asks for — at each published
/// bound of the modelled range and above it.
#[tokio::test]
async fn a_catalog_walk_reports_every_entry_once() {
    let fabric = Fabric::new();
    let catalog = listed_modules();
    let all_modules: Vec<String> = catalog
        .iter()
        .map(|module| module.module_id.to_string())
        .collect();
    let widest = catalog
        .iter()
        .max_by_key(|module| module.listed_versions().len())
        .expect("the catalog holds a module");
    let all_versions: Vec<String> = widest
        .listed_versions()
        .iter()
        .map(|version| version.version.to_string())
        .collect();

    // The modelled `maxResults` range is 1..10, so the rows are its minimum, a
    // value inside it and its maximum; one past that bound is refused before any
    // handler runs, which the row below the loop pins.
    for per_page in [1usize, 2, 10] {
        let case = format!("maxResults={per_page}");
        let reported: Vec<String> = fabric
            .walk(&case, "/available-modules", "modules", per_page)
            .await
            .iter()
            .map(|module| text(module, "moduleId"))
            .collect();
        assert_eq!(
            reported, all_modules,
            "case {case:?}: expected the walk to report every module once, in order"
        );

        let path = format!("/available-modules/{}/versions", widest.module_id);
        let reported: Vec<String> = fabric
            .walk(&case, &path, "versions", per_page)
            .await
            .iter()
            .map(|version| text(version, "version"))
            .collect();
        assert_eq!(
            reported, all_versions,
            "case {case:?}: expected the walk to report every version once, in order"
        );
    }

    // One past the modelled maximum is refused rather than paged, for both
    // listings, since the range is enforced before either handler runs.
    for path in [
        "/available-modules?maxResults=11".to_string(),
        format!(
            "/available-modules/{}/versions?maxResults=11",
            widest.module_id
        ),
    ] {
        let (status, code, body) = fabric.get(&path).await;
        assert_eq!(
            status, 400,
            "case {path:?}: expected a page size past the modelled maximum to be refused, got {status} {body:?}"
        );
        assert_eq!(
            code, "ValidationException",
            "case {path:?}: expected the modelled client-input code, got {code:?}"
        );
    }
}

/// A module or a version the catalog does not hold is not found, in a refusal that
/// NAMES what was asked for — and a version is addressed only through its own
/// module.
#[tokio::test]
async fn an_address_the_catalog_does_not_hold_is_not_found() {
    let fabric = Fabric::new();
    let held = listed_modules()[0];
    let version = held.listed_versions()[0].version;
    let absent = "module-nothingpublishedthis";

    let rows: Vec<(&str, String, String)> = vec![
        (
            "a module id nothing published",
            format!("/available-modules/{absent}"),
            module_not_found_message(absent),
        ),
        (
            "the versions of a module nothing published",
            format!("/available-modules/{absent}/versions"),
            module_not_found_message(absent),
        ),
        (
            "a version of a module nothing published",
            format!("/available-modules/{absent}/versions/{version}"),
            module_version_not_found_message(absent, version),
        ),
        (
            "a version the module does not hold",
            format!("/available-modules/{}/versions/99.99.99", held.module_id),
            module_version_not_found_message(held.module_id, "99.99.99"),
        ),
    ];

    for (case, path, expected) in rows {
        let (status, code, body) = fabric.get(&path).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected {path:?} to answer 404, got {status} {body:?}"
        );
        assert_eq!(
            code, "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found code, got {code:?}"
        );
        assert_eq!(
            text(&body, "message"),
            expected,
            "case {case:?}: expected the refusal to name what was asked for, got {body:?}"
        );
    }
}
