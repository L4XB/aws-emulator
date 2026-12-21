// SPDX-License-Identifier: CC0-1.0

//! `ListTypes` over the sources ONE registry is held in, on the awsQuery wire.
//!
//! The rule every case here holds the service to: **the extensions a Region's registry holds
//! are the records this account's registry writers persisted, the public catalogue the build
//! publishes for that Region — the same records whichever request asks for them, since each is
//! derived from the build's catalogues and the Region and from no account's state — and the
//! Hooks the live stacks of the Region activated; a listing reports exactly ONE record per
//! extension, the one a single read of that extension describes, in the order the records
//! identify themselves (by type name, and by kind where one name is held by two kinds).**
//!
//! The rows span the sources one name can be held in: a name only the Region's public
//! catalogue publishes, a name only this account's registry holds, and a name BOTH hold. The
//! published names are taken from the catalogue the registry itself answers from
//! (`state::registry::aws_published_resource_types`) rather than written out here, so the
//! suite and the registry cannot disagree about which extensions the build publishes.
//!
//! The registry's WRITERS (`RegisterType`, `ActivateType`) are scaffold stubs with their own
//! issues, so the account's record is seeded straight into the store, the same device
//! `extension_registry.rs` uses. Every READ goes through the real request path (form-encoded
//! body in, XML envelope out), so what is asserted is what a client sees.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_cloudformation_cloudformation::state::registry::{
    aws_published_resource_types, registry_type, visibility, StoredExtension, StoredTypeVersion,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::extension_registry::router_with_registry;
use crate::stack_lifecycle::{call, member, store, xml_blocks, xml_text, REGION};

/// The seeded private Hook of the registry fixture: a name only this account's registry
/// holds a record for.
const PRIVATE_HOOK: &str = "My::Sample::Hook";

/// The description the account's OWN record carries, which is what tells a summary built
/// from that record apart from one built from the catalogue's: a record of a resource type
/// Amazon Web Services provides carries no description at all.
const OWN_DESCRIPTION: &str = "The account's own record of this extension";

/// The version id the seeded record is registered at, in the `TypeVersionId` form
/// (`@pattern("^[A-Za-z0-9-]+$")`).
const OWN_VERSION_ID: &str = "00000001";

/// A record of THIS account's registry under `type_name`, at the one version it registered.
fn account_record(type_name: &str) -> StoredExtension {
    let mut extension = StoredExtension::new(REGION, registry_type::RESOURCE, type_name);
    let registered_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_420);
    let mut version = StoredTypeVersion::new(&extension.arn, OWN_VERSION_ID, registered_at);
    version.description = Some(OWN_DESCRIPTION.to_string());
    extension.default_version_id = Some(OWN_VERSION_ID.to_string());
    extension.versions = vec![version];
    extension
}

/// One `ListTypes` read.
async fn list_types(router: &MultiServiceRouter, members: &[(&str, &str)]) -> (u16, String) {
    let members: Vec<(String, String)> = members
        .iter()
        .map(|(key, value)| member(key, value))
        .collect();
    call(router, "ListTypes", &members).await
}

/// Every summary of a response that reports `type_name`, whichever scope the listing named.
fn summaries_of(body: &str, type_name: &str) -> Vec<String> {
    xml_blocks(body, "member")
        .into_iter()
        .filter(|summary| xml_text(summary, "TypeName").as_deref() == Some(type_name))
        .collect()
}

/// One row: a name, the kind of extension it names, the scope its one record is reported in,
/// and the `Description` that record carries.
struct Row {
    case: &'static str,
    type_kind: &'static str,
    type_name: String,
    visibility: &'static str,
    description: Option<String>,
}

/// A name the registry holds a record for is reported ONCE — in the scope its record is in,
/// from the record a single read of that name describes — whichever source holds it.
#[tokio::test]
async fn one_record_per_extension_whichever_source_holds_it() {
    let (router, engine) = router_with_registry();
    let published: Vec<&'static str> = aws_published_resource_types().collect();
    let catalogue_only = *published
        .first()
        .expect("the build publishes public extensions");
    let held_by_both = *published
        .last()
        .expect("the build publishes public extensions");
    // The account's registry holds a record of its own under one of the published names, so
    // one of the rows below is a name BOTH sources carry.
    store(&engine)
        .lock()
        .extensions
        .push(account_record(held_by_both));

    let rows = vec![
        Row {
            case: "a name only the Region's public catalogue publishes",
            type_kind: registry_type::RESOURCE,
            type_name: catalogue_only.to_string(),
            visibility: visibility::PUBLIC,
            description: None,
        },
        Row {
            case: "a name only this account's registry holds",
            type_kind: registry_type::HOOK,
            type_name: PRIVATE_HOOK.to_string(),
            visibility: visibility::PRIVATE,
            description: None,
        },
        Row {
            case: "a name both the catalogue and this account's registry hold",
            type_kind: registry_type::RESOURCE,
            type_name: held_by_both.to_string(),
            visibility: visibility::PRIVATE,
            description: Some(OWN_DESCRIPTION.to_string()),
        },
    ];

    for Row {
        case,
        type_kind,
        type_name,
        visibility: scope,
        description,
    } in rows
    {
        // Both scopes a record can be reported in, so a name reported in each would be
        // reported twice over the registry rather than once.
        let mut reported: Vec<(&str, String)> = Vec::new();
        for listed_scope in [visibility::PRIVATE, visibility::PUBLIC] {
            let (status, body) = list_types(
                &router,
                &[
                    ("Visibility", listed_scope),
                    ("Filters.TypeNamePrefix", &type_name),
                    ("MaxResults", "100"),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 for the {listed_scope} listing, got {status} \
                 with {body:?}"
            );
            reported.extend(
                summaries_of(&body, &type_name)
                    .into_iter()
                    .map(|summary| (listed_scope, summary)),
            );
        }
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected exactly one record of {type_name:?} across the registry, \
             got {reported:?}"
        );
        let (reported_scope, summary) = &reported[0];
        assert_eq!(
            *reported_scope, scope,
            "case {case:?}: expected {type_name:?} in the {scope} scope, got {summary:?}"
        );
        assert_eq!(
            xml_text(summary, "Type").as_deref(),
            Some(type_kind),
            "case {case:?}: expected the summary to report the extension's kind, got {summary:?}"
        );
        assert_eq!(
            xml_text(summary, "Description"),
            description,
            "case {case:?}: expected the record's own description, got {summary:?}"
        );

        // The listing and the single read are two views of ONE registry: the record reported
        // under the name is the record a read of that name describes.
        let type_arn = xml_text(summary, "TypeArn")
            .unwrap_or_else(|| panic!("case {case:?}: expected a <TypeArn>, got {summary:?}"));
        let (status, described) = call(
            &router,
            "DescribeType",
            &[member("Type", type_kind), member("TypeName", &type_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeType of {type_name:?} to answer HTTP 200, got \
             {status} with {described:?}"
        );
        // `DescribeType` reports the ARN of the VERSION it describes, which is the
        // extension's own ARN with the version id appended where the record carries one.
        let described_arn = xml_text(&described, "Arn")
            .unwrap_or_else(|| panic!("case {case:?}: expected an <Arn>, got {described:?}"));
        assert!(
            described_arn == type_arn || described_arn.starts_with(&format!("{type_arn}/")),
            "case {case:?}: expected DescribeType to describe the listed record {type_arn:?}, \
             got {described_arn:?}"
        );
        assert_eq!(
            xml_text(&described, "Description"),
            description,
            "case {case:?}: expected the read to report the same record's description, got \
             {described:?}"
        );
    }
}

/// A page of the listing carries the records of every source in the order they identify
/// themselves: ascending by type name, each name once.
#[tokio::test]
async fn a_page_of_the_listing_carries_its_records_in_ascending_name_order() {
    let (router, _engine) = router_with_registry();

    let (status, body) = list_types(
        &router,
        &[("Visibility", visibility::PUBLIC), ("MaxResults", "100")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the first page of the public listing\": expected HTTP 200, got {status} with \
         {body:?}"
    );
    let names: Vec<String> = xml_blocks(&body, "member")
        .iter()
        .filter_map(|summary| xml_text(summary, "TypeName"))
        .collect();
    assert!(
        names.len() > 1,
        "case \"the first page of the public listing\": expected a page of the registry's \
         public records, got {names:?}"
    );
    for pair in names.windows(2) {
        assert!(
            pair[0] < pair[1],
            "case \"the first page of the public listing\": expected ascending names, got \
             {:?} before {:?}",
            pair[0],
            pair[1]
        );
    }
}
