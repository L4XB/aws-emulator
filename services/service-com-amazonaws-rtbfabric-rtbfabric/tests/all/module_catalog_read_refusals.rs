// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHAT the module catalog holds and HOW its reads refuse an
//! address it does not, driven over the wire through the router the production
//! emulator uses.
//!
//! Three rules are under test, none of them about one recorded request:
//!
//! * the catalog's `AWS_BUILT_IN` entries are the modules the service PUBLISHES and
//!   nothing else, so a client naming a published id — the only id it can know —
//!   resolves that module through every one of the four reads, the module lists the
//!   version the documentation publishes for it, and a walk of the listing to
//!   exhaustion reports no id a client could not have known;
//! * a catalog read refuses an address the catalog does not hold by NAMING the
//!   resource it was asked for: the two module-addressed reads name the module, and
//!   the version read names the version and the module it was addressed through, so
//!   a caller can tell which of the two path labels is wrong;
//! * a `SemanticVersion` path label whose component is above the bound the shape's
//!   documentation states ("Each number is at most 2,147,483,647",
//!   `smithy_query(query="shape", shape="SemanticVersion")`) is outside the shape
//!   even though its `@pattern` admits ten digits, so it is refused as INPUT, with
//!   the modelled `ValidationException` at HTTP 400, before any lookup — while the
//!   bound itself is a version like any other and is answered for out of the catalog.
//!
//! The tables span what those rules generalise over: every published built-in rather
//! than one of them, module ids and versions of several forms (a published id, the
//! shortest the patterns admit, one carrying every character class), both kinds of
//! missing address, and each side of the published bound in each of the version's
//! three components.
//!
//! The harness is [`super::module_catalog_harness`]'s, shared with
//! [`super::available_modules`], so both suites read the catalog and page its
//! listings exactly the same way.

use service_com_amazonaws_rtbfabric_rtbfabric::state::{
    module_not_found_message, module_version_not_found_message, MAX_VERSION_COMPONENT,
    SUBSCRIPTION_STATUS_ACTIVE, SUBSCRIPTION_TYPE_AWS_BUILT_IN,
};

use crate::module_catalog_harness::{entries, text, Fabric, REGION};

/// The built-in modules the service's module-discovery documentation publishes, each
/// with the version that documentation gives for it. These ids are the only ones a
/// client can name when it attaches a built-in.
const PUBLISHED_BUILT_INS: &[(&str, &str, &str)] = &[
    ("module-noBid", "NoBidModule", "1.0.0"),
    (
        "module-openrtbAttributeFilter",
        "OpenRtbAttributeModule",
        "2.0.0",
    ),
    ("module-rateLimiter", "RateLimiterModule", "1.0.0"),
];

/// Module ids no catalog entry carries, in the forms the modelled `ModuleId` pattern
/// admits: the shortest, one carrying every character class, and one of the length
/// the pattern bounds at.
const ABSENT_MODULE_IDS: &[&str] = &[
    "module-a",
    "module-aZ9",
    "module-absenta0b4e0b24036abcde",
];

/// Every published built-in is discoverable under the built-in subscription type and
/// resolves through all four catalog reads, with the version its documentation
/// publishes.
#[tokio::test]
async fn every_published_built_in_is_served_by_all_four_catalog_reads() {
    let fabric = Fabric::new();

    let (status, _, body) = fabric
        .get("/available-modules?subscriptionType=AWS_BUILT_IN")
        .await;
    assert_eq!(
        status, 200,
        "expected ListAvailableModules to answer 200, got {status} {body:?}"
    );
    let discovered: Vec<String> = entries(&body, "modules")
        .iter()
        .map(|module| text(module, "moduleId"))
        .collect();

    for (module_id, module_name, version) in PUBLISHED_BUILT_INS {
        let case = module_id;
        assert!(
            discovered.contains(&(*module_id).to_string()),
            "case {case:?}: expected the built-in listing to report the published module, got \
             {discovered:?}"
        );

        let (status, _, read) = fabric.get(&format!("/available-modules/{module_id}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetAvailableModule to answer 200, got {status} {read:?}"
        );
        assert_eq!(
            text(&read, "moduleName"),
            *module_name,
            "case {case:?}: expected the published name, got {read:?}"
        );
        assert_eq!(
            text(&read, "moduleArn"),
            format!("arn:aws:rtbfabric:{REGION}::modules/{module_id}"),
            "case {case:?}: expected the modelled ModuleArn spelling, got {read:?}"
        );
        assert_eq!(
            text(&read, "subscriptionType"),
            SUBSCRIPTION_TYPE_AWS_BUILT_IN,
            "case {case:?}: expected a built-in, got {read:?}"
        );
        assert_eq!(
            text(&read, "subscriptionStatus"),
            SUBSCRIPTION_STATUS_ACTIVE,
            "case {case:?}: expected the access to be current, got {read:?}"
        );
        assert!(
            !text(&read, "description").is_empty() && read["createdAt"].is_number(),
            "case {case:?}: expected a description and a createdAt, got {read:?}"
        );

        let (status, _, listed) = fabric
            .get(&format!("/available-modules/{module_id}/versions"))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListAvailableModuleVersions to answer 200, got {status} \
             {listed:?}"
        );
        assert_eq!(
            text(&listed, "moduleId"),
            *module_id,
            "case {case:?}: expected the listing to report the module it was addressed to, got \
             {listed:?}"
        );
        let versions: Vec<String> = entries(&listed, "versions")
            .iter()
            .map(|entry| text(entry, "version"))
            .collect();
        assert!(
            versions.contains(&(*version).to_string()),
            "case {case:?}: expected the published version {version:?} to be listed, got \
             {versions:?}"
        );

        let path = format!("/available-modules/{module_id}/versions/{version}");
        let (status, _, version_read) = fabric.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetAvailableModuleVersion to answer 200, got {status} \
             {version_read:?}"
        );
        assert_eq!(
            text(&version_read, "status"),
            "ACTIVE",
            "case {case:?}: expected the published version to be attachable, got {version_read:?}"
        );
        assert_eq!(
            text(&version_read, "moduleVersionArn"),
            format!("arn:aws:rtbfabric:{REGION}::modules/{module_id}/versions/{version}"),
            "case {case:?}: expected the modelled ModuleVersionArn spelling, got {version_read:?}"
        );
    }
}

/// The built-in catalog, walked to exhaustion, is EXACTLY the set the service
/// publishes: every published id is in it and nothing else is, whatever page size the
/// caller walks it with, so a client that only knows the published ids sees no module
/// it cannot name and no published module is missing.
#[tokio::test]
async fn the_built_in_listing_walked_to_exhaustion_is_exactly_the_published_set() {
    let fabric = Fabric::new();
    let published: Vec<String> = PUBLISHED_BUILT_INS
        .iter()
        .map(|(module_id, _, _)| (*module_id).to_string())
        .collect();

    // The rows are page sizes spanning the modelled `maxResults` range (1..10): its
    // minimum, so the walk takes one entry per page, a value inside it, and its
    // maximum, which takes the whole catalog in one page.
    for per_page in [1usize, 2, 10] {
        let case = format!("maxResults={per_page}");
        let walked = fabric
            .walk(
                &case,
                "/available-modules?subscriptionType=AWS_BUILT_IN",
                "modules",
                per_page,
            )
            .await;
        let mut reported: Vec<String> = walked
            .iter()
            .map(|module| text(module, "moduleId"))
            .collect();
        let seen = reported.len();
        reported.sort();
        reported.dedup();
        assert_eq!(
            reported.len(),
            seen,
            "case {case:?}: expected the walk to report each module once, got {reported:?}"
        );
        let mut expected = published.clone();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the built-in listing to hold exactly the published modules, \
             got {reported:?}"
        );

        for module in &walked {
            let case = format!("{case}/{}", text(module, "moduleId"));
            assert_eq!(
                text(module, "subscriptionStatus"),
                SUBSCRIPTION_STATUS_ACTIVE,
                "case {case:?}: expected a built-in's access to be current, got {module:?}"
            );
            assert!(
                module["marketplaceProductId"].is_null(),
                "case {case:?}: a marketplaceProductId belongs to a MARKETPLACE module alone, got \
                 {module:?}"
            );
        }
    }

    // Each published module's own version listing, walked the same way, carries the
    // version the documentation publishes for it, with the ARN the model spells.
    for (module_id, _, version) in PUBLISHED_BUILT_INS {
        let case = *module_id;
        let walked = fabric
            .walk(
                case,
                &format!("/available-modules/{module_id}/versions"),
                "versions",
                1,
            )
            .await;
        let published = walked
            .iter()
            .find(|entry| text(entry, "version") == *version)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the walk to report the published version {version:?}, got {walked:?}")
            });
        assert_eq!(
            text(published, "moduleVersionArn"),
            format!("arn:aws:rtbfabric:{REGION}::modules/{module_id}/versions/{version}"),
            "case {case:?}: expected the modelled ModuleVersionArn spelling, got {published:?}"
        );
    }
}

/// A catalog read's not-found refusal names the resource it was asked for, whichever
/// module id and version the request carried.
#[tokio::test]
async fn a_catalog_refusal_names_the_module_and_the_version_it_was_asked_for() {
    let fabric = Fabric::new();
    let (held, _, held_version) = PUBLISHED_BUILT_INS[0];

    for absent in ABSENT_MODULE_IDS {
        // The two reads addressed to a MODULE name the module.
        for path in [
            format!("/available-modules/{absent}"),
            format!("/available-modules/{absent}/versions"),
        ] {
            let (status, code, body) = fabric.get(&path).await;
            assert_eq!(
                status, 404,
                "case {path:?}: expected HTTP 404, got {status} {body:?}"
            );
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {path:?}: expected the modelled not-found code, got {code:?}"
            );
            assert_eq!(
                text(&body, "message"),
                module_not_found_message(absent),
                "case {path:?}: expected the refusal to name the module, got {body:?}"
            );
        }
    }

    // The read addressed to a VERSION names the version and its module, whether the
    // module is absent or the version is one the module does not list — and the
    // largest value the published bound admits is a lookup like any other.
    // (case, the module addressed, the version addressed)
    let version_rows: Vec<(&str, &str, String)> = vec![
        (
            "a version of a module nothing published",
            ABSENT_MODULE_IDS[0],
            "1.0.0".to_string(),
        ),
        (
            "a version a published module does not list",
            held,
            "99.99.99".to_string(),
        ),
        (
            "the largest version the published bound admits",
            held,
            format!("{MAX_VERSION_COMPONENT}.0.0"),
        ),
    ];
    for (case, module_id, version) in version_rows {
        let path = format!("/available-modules/{module_id}/versions/{version}");
        let (status, code, body) = fabric.get(&path).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status} {body:?}"
        );
        assert_eq!(
            code, "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found code, got {code:?}"
        );
        assert_eq!(
            text(&body, "message"),
            module_version_not_found_message(module_id, &version),
            "case {case:?}: expected the refusal to name the version and its module, got {body:?}"
        );
    }

    // The counterpart of the rule: a version the catalog DOES list is served rather
    // than refused.
    let (status, _, served) = fabric
        .get(&format!("/available-modules/{held}/versions/{held_version}"))
        .await;
    assert_eq!(
        status, 200,
        "expected the published version to be served, got {status} {served:?}"
    );
}

/// A version component above the bound the shape documents is refused as input, with
/// the modelled client error; the bound itself is admitted and reaches the lookup.
#[tokio::test]
async fn a_version_component_above_the_published_bound_is_a_bad_request() {
    let fabric = Fabric::new();
    let (held, _, _) = PUBLISHED_BUILT_INS[0];
    let max = MAX_VERSION_COMPONENT;
    let past = max + 1;

    // The rows put the offending component in each of the version's three places,
    // and sit on each side of the bound; the largest value the `@pattern` admits is
    // the far end of the same class.
    let rows: Vec<(&str, String, bool)> = vec![
        ("the bound itself, in the major", format!("{max}.0.0"), false),
        (
            "the bound itself, in every component",
            format!("{max}.{max}.{max}"),
            false,
        ),
        ("one past the bound, in the major", format!("{past}.0.0"), true),
        ("one past the bound, in the minor", format!("0.{past}.0"), true),
        ("one past the bound, in the patch", format!("0.0.{past}"), true),
        (
            "the largest the pattern admits",
            "9999999999.9999999999.9999999999".to_string(),
            true,
        ),
    ];

    for (case, version, refused) in rows {
        let path = format!("/available-modules/{held}/versions/{version}");
        let (status, code, body) = fabric.get(&path).await;
        if refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the modelled ValidationException status, got {status} \
                 {body:?}"
            );
            assert_eq!(
                code, "ValidationException",
                "case {case:?}: expected the modelled client-input code, got {code:?}"
            );
            assert_eq!(
                text(&body, "message"),
                format!("Invalid version: {version}. Each number is at most {max}."),
                "case {case:?}: expected the refusal to name the version and the bound, got \
                 {body:?}"
            );
        } else {
            assert_eq!(
                status, 404,
                "case {case:?}: expected a version inside the bound to reach the lookup, got \
                 {status} {body:?}"
            );
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {case:?}: expected the modelled not-found code, got {code:?}"
            );
            assert_eq!(
                text(&body, "message"),
                module_version_not_found_message(held, &version),
                "case {case:?}: expected the not-found refusal to name the version, got {body:?}"
            );
        }
    }
}
