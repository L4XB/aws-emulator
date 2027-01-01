// SPDX-License-Identifier: CC0-1.0

//! What the published catalog makes bindable: every extension this service publishes can be
//! bound to a profile, and a version selector binds the highest release it admits.
//!
//! The rules under test:
//!
//! * an `extensionIdentifier` the catalog publishes RESOLVES — `ResourceNotFoundException`
//!   is for an id the catalog publishes no extension for, so no published id is ever
//!   refused as missing, including the extension whose runtime interface this emulator
//!   itself serves;
//! * what a created entry reports about its extension is read from the catalog record: its
//!   display name, the release the entry's policy selects, the specification of each
//!   capability it approves, and one served interface per interface the release declares;
//! * an entry that states no version policy is given the service's own — automatic updates
//!   inside the extension's earliest published major line — and runs the newest release of
//!   that line;
//! * a `versionSelector` is a version PREFIX, so it binds the highest release it admits and
//!   a selector no release satisfies is the modelled `ValidationException` naming
//!   `versionPolicy.versionSelector`.
//!
//! The first case walks the catalog over the wire — `ListExtensions` for the ids,
//! `GetExtension` for each one's declared schema — so it covers every extension the service
//! publishes rather than a list repeated here.

use serde_json::{json, Value};

use crate::harness::{
    call, create_entry, create_profile, default_version_binding, emulator, error_code,
    field_constraint, id_of, APPCONFIG_EXTENSION, SECRETS_EXTENSION,
};

/// The name part of an `ExtensionId` — "its namespace and name joined by a colon" — which
/// is both the entry's default name and the base path the service serves that extension's
/// interfaces under.
fn extension_name(extension_id: &str) -> &str {
    extension_id
        .split_once(':')
        .map_or(extension_id, |(_, name)| name)
}

/// The ids of a `ListExtensions` answer, in the order it returned them.
fn published_ids(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| item["id"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// RULE: every extension the catalog publishes is bindable, and the entry it creates
/// reports that extension's published identity, release, capabilities and interfaces.
///
/// Driven from the catalog itself, so a published extension cannot be left out of the case
/// table: each id `ListExtensions` reports is bound in its own profile, approving every
/// capability its release declares.
#[tokio::test]
async fn every_published_extension_can_be_bound_to_a_profile() {
    let router = emulator();
    let (status, listed) = call(&router, "GET", "/extensions", None).await;
    assert_eq!(status, 200, "list extensions: unexpected answer {listed}");
    let ids = published_ids(&listed);
    assert!(
        ids.len() > 1,
        "the seeded catalog publishes more than one extension, got {listed}"
    );
    // The extension this emulator serves a runtime interface for: its own AppConfig cloud
    // extension answers `GetConfiguration` and `GetFlag`, so a client that follows the
    // documented setup has to be able to bind it.
    assert!(
        ids.iter().any(|id| id == APPCONFIG_EXTENSION),
        "case {APPCONFIG_EXTENSION:?}: the catalog publishes the extension whose runtime \
         interface this emulator serves, got {listed}"
    );

    for (row, id) in ids.iter().enumerate() {
        let (status, published) = call(&router, "GET", &format!("/extensions/{id}"), None).await;
        assert_eq!(
            status, 200,
            "case {id:?}: read the published extension, got {published}"
        );
        let declared_capabilities: Vec<String> = published["configuration"]["capabilities"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|capability| capability["id"].as_str().unwrap_or_default().to_string())
            .collect();
        let declared_interfaces: Vec<String> = published["configuration"]["interfaces"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|interface| interface["id"].as_str().unwrap_or_default().to_string())
            .collect();

        let profile = format!("published-binding-{row:02}");
        create_profile(&router, &profile).await;
        let (status, entry) = create_entry(
            &router,
            &profile,
            id,
            json!({ "approve": declared_capabilities }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {id:?}: a published extension binds, got {status} {entry}"
        );
        assert_eq!(
            entry["extensionId"],
            json!(id),
            "case {id:?}: the entry stores the catalog's own id, got {entry}"
        );
        assert_eq!(
            entry["extensionDisplayName"], published["displayName"],
            "case {id:?}: the display name is read from the catalog, got {entry}"
        );
        let (default_policy, running) = default_version_binding(&router, id).await;
        assert_eq!(
            entry["versionPolicy"], default_policy,
            "case {id:?}: an entry that states no policy is given the service's own, got {entry}"
        );
        assert_eq!(
            entry["resolvedVersion"],
            json!(running),
            "case {id:?}: an entry that constrains nothing runs the newest release of the \
             line the service put it on, got {entry}"
        );
        assert_eq!(
            entry["latestVersion"],
            json!(running),
            "case {id:?}: the latest release the line the entry tracks has, got {entry}"
        );
        assert_eq!(
            entry["name"],
            json!(extension_name(id)),
            "case {id:?}: the entry's name defaults to the name in the extension's id, got \
             {entry}"
        );

        let mut approved: Vec<String> = entry["approvedCapabilities"]
            .as_object()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        approved.sort_unstable();
        let mut expected_capabilities = declared_capabilities.clone();
        expected_capabilities.sort_unstable();
        assert_eq!(
            approved, expected_capabilities,
            "case {id:?}: every capability the release declares is approvable, got {entry}"
        );

        let mut served: Vec<String> = entry["interfaces"]
            .as_object()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        served.sort_unstable();
        let mut expected_interfaces = declared_interfaces.clone();
        expected_interfaces.sort_unstable();
        assert_eq!(
            served, expected_interfaces,
            "case {id:?}: one served interface per interface the release declares, got {entry}"
        );
        for interface in &declared_interfaces {
            assert_eq!(
                entry["interfaces"][interface]["http"]["basePath"],
                json!(extension_name(id)),
                "case {id:?}: the service sets the interface's base path, got {entry}"
            );
        }

        let (status, read) = call(
            &router,
            "GET",
            &format!("/profiles/{profile}/entries/{}", id_of(&entry)),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {id:?}: read the entry back, got {read}");
        assert_eq!(
            read, entry,
            "case {id:?}: a read reports the entry the create did"
        );
    }
}

/// One version policy an entry is created with, and the release it must bind.
struct SelectorCase {
    case: &'static str,
    extension: &'static str,
    /// The `versionPolicy.versionSelector` the request carries.
    selector: &'static str,
    /// The `versionPolicy.updateStrategy` it carries.
    strategy: &'static str,
    /// The release the entry must resolve to, or `None` when the selector admits no
    /// released version and the create is refused.
    resolved: Option<&'static str>,
}

/// RULE: a `versionSelector` is a version prefix — the segments it leaves out or spells as
/// a wildcard match any value — so an entry binds the HIGHEST released version the prefix
/// admits, ordered numerically; a prefix no release satisfies leaves nothing to run and is
/// the modelled `ValidationException` naming the selector.
///
/// The rows differ along the FORM of the selector (major only, a wildcard minor and patch,
/// a pinned minor, an exact release) and along the extension, including the release lists
/// published either side of the `1.x` row the issue cited and one major past the highest
/// release published.
#[tokio::test]
async fn a_version_selector_binds_the_highest_release_it_admits() {
    for (row, SelectorCase {
        case,
        extension,
        selector,
        strategy,
        resolved,
    }) in [
        SelectorCase {
            case: "a wildcard minor and patch of the AppConfig extension",
            extension: APPCONFIG_EXTENSION,
            selector: "1.x.x",
            strategy: "AUTOMATIC",
            resolved: Some("1.3.0"),
        },
        SelectorCase {
            case: "a major with nothing after it",
            extension: APPCONFIG_EXTENSION,
            selector: "1",
            strategy: "AUTOMATIC",
            resolved: Some("1.3.0"),
        },
        SelectorCase {
            case: "a pinned minor",
            extension: APPCONFIG_EXTENSION,
            selector: "1.0",
            strategy: "AUTOMATIC",
            resolved: Some("1.0.0"),
        },
        SelectorCase {
            case: "an exact release under the manual strategy",
            extension: APPCONFIG_EXTENSION,
            selector: "1.3.0",
            strategy: "MANUAL",
            resolved: Some("1.3.0"),
        },
        SelectorCase {
            case: "the highest major published",
            extension: APPCONFIG_EXTENSION,
            selector: "2.x.x",
            strategy: "AUTOMATIC",
            resolved: Some("2.0.0"),
        },
        SelectorCase {
            case: "one major past the highest release published",
            extension: APPCONFIG_EXTENSION,
            selector: "3.x.x",
            strategy: "AUTOMATIC",
            resolved: None,
        },
        SelectorCase {
            case: "another extension's 1.x releases, ordered numerically",
            extension: SECRETS_EXTENSION,
            selector: "1.x.x",
            strategy: "AUTOMATIC",
            resolved: Some("1.10.1"),
        },
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let profile = format!("selector-case-{row:02}");
        create_profile(&router, &profile).await;
        let (status, entry) = create_entry(
            &router,
            &profile,
            extension,
            json!({
                "versionPolicy": { "updateStrategy": strategy, "versionSelector": selector },
            }),
        )
        .await;
        match resolved {
            Some(resolved) => {
                assert_eq!(
                    status, 201,
                    "case {case:?}: expected 201, got {status} {entry}"
                );
                assert_eq!(
                    entry["resolvedVersion"],
                    json!(resolved),
                    "case {case:?}: the highest release {selector:?} admits, got {entry}"
                );
            }
            None => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected 400, got {status} {entry}"
                );
                assert_eq!(
                    error_code(&entry),
                    "ValidationException",
                    "case {case:?}: got {entry}"
                );
                let (field, constraint) = field_constraint(&entry).unwrap_or_else(|| {
                    panic!("case {case:?}: no fieldConstraint in {entry}")
                });
                assert_eq!(
                    field, "versionPolicy.versionSelector",
                    "case {case:?}: got {entry}"
                );
                assert!(
                    !constraint.is_empty(),
                    "case {case:?}: the refusal states the requirement, got {entry}"
                );
            }
        }
    }
}

/// RULE: an entry reports the specification of each capability its release declares and the
/// base path the service serves each declared interface under — read from the catalog, so
/// the address a client is told to call the extension at is the one this emulator serves it
/// at.
///
/// The AppConfig extension's binding is the one the documented setup makes: the data-plane
/// capability approved and nothing else submitted, so the settings in force are exactly the
/// defaults its release declares.
#[tokio::test]
async fn the_appconfig_entry_reports_its_approved_capability_and_served_interface() {
    let router = emulator();
    create_profile(&router, "appconfig-runtime").await;
    let (status, entry) = create_entry(
        &router,
        "appconfig-runtime",
        APPCONFIG_EXTENSION,
        json!({
            "versionPolicy": { "updateStrategy": "AUTOMATIC", "versionSelector": "1.x.x" },
            "approve": ["appconfigdata"],
        }),
    )
    .await;
    assert_eq!(status, 201, "expected 201, got {status} {entry}");
    assert_eq!(
        entry["extensionId"],
        json!(APPCONFIG_EXTENSION),
        "the entry binds the AppConfig extension, got {entry}"
    );
    assert_eq!(
        entry["effectiveSettings"],
        json!({ "pollIntervalSeconds": 45 }),
        "nothing submitted, so the release's declared defaults are in force, got {entry}"
    );
    assert_eq!(
        entry["approvedCapabilities"],
        json!({
            "appconfigdata": {
                "aws": {
                    "services": {
                        "appconfigdata": ["StartConfigurationSession", "GetLatestConfiguration"],
                    },
                },
            },
        }),
        "the approved specification is the release's own declaration, got {entry}"
    );
    assert_eq!(
        entry["interfaces"],
        json!({ "httpApi": { "http": { "basePath": "appconfig" } } }),
        "the served interface carries the base path the service assigns, got {entry}"
    );

    // The profile now has exactly that one entry, reported by the listing as well as by the
    // create.
    let (status, listed) = call(
        &router,
        "GET",
        "/profiles/appconfig-runtime/entries",
        None,
    )
    .await;
    assert_eq!(status, 200, "list the profile's entries, got {listed}");
    let items = listed["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(items.len(), 1, "exactly one entry, got {listed}");
    assert_eq!(
        items[0]["extensionId"],
        json!(APPCONFIG_EXTENSION),
        "the listed entry is the AppConfig one, got {listed}"
    );
    assert_eq!(
        items[0]["id"],
        json!(id_of(&entry)),
        "the listing reports the entry the create made, got {listed}"
    );
}
