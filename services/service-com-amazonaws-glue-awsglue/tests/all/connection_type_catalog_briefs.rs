// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the BRIEF a listing of the connection types publishes for one type.
//!
//! The rule under test: every member of a connection-type brief is the catalog's own record of
//! that type, published as the catalog holds it — the vendor id its connector is published
//! under, the categories it is filed in, the description the catalog publishes for it and every
//! capability it supports, each keyed by that type and none of them composed from the type's
//! name or from the way it reaches its source. The catalog describes a type either in text of
//! its own, which it records per type, or under its own entry line over the name the type is
//! displayed under; and it names a section of this service's documentation exactly for the
//! types it publishes under its own vendor id, which are the connectors it maintains.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: who publishes the connector, the kind
//! of source it reaches (a SaaS application, a document store, a relational engine, a record
//! stream, a file transfer endpoint, an Amazon Web Services service, a VPC path that reaches no
//! source, a subscribed connector, a view validation), whether the catalog holds text of its own
//! for the type, and how many authentication types it records for it. Three rows are types the
//! recorded listing was filed about; the rest are types it did not cite. The publication rules
//! then run over EVERY type the service serves, where a type with a hand-written row of its own
//! cannot hide.
//!
//! Members read: `ConnectionTypeBrief$DisplayName`, `$Vendor`, `$Description`, `$Categories`,
//! `$Capabilities` and the `DocumentationUrl` this crate's overlay model declares beside them
//! (`smithy_query shape=ConnectionTypeBrief`, `smithy-model/LOCAL-ADDITIONS.md`).

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::types::CONNECTION_TYPE_VALUES;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, string_list};

/// The vendor id the catalog publishes for a connector the SERVICE maintains.
const CONNECTOR_VENDOR_SELF: &str = "AWS";

/// The category token of a source read through its own vendor's API.
const CATEGORY_SAAS: &str = "SAAS";

/// The page whose sections describe what a connection of a type the service maintains is
/// configured with.
const CONNECTION_PROPERTIES_PAGE: &str = "/glue/latest/dg/connection-properties.html";

/// The connection types the catalog documents on a PAGE of its own rather than in a section of
/// the connection-properties page, with that page — which is published per type, like every
/// other member of a brief.
const DOCUMENTATION_PAGES: &[(&str, &str)] =
    &[("BIGQUERY", "/glue/latest/dg/connecting-to-data-bigquery.html")];

/// What the catalog publishes as the `Description` of a type.
enum PublishedText {
    /// The catalog's own entry line over the name the type is displayed under, which is what it
    /// publishes for a type it holds no text of its own for.
    CatalogEntry,
    /// The catalog's own published account of the product, which it records per type.
    VendorText(&'static str),
}

/// One row of the publication table: a connection type and what a brief of it must carry.
struct Row {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type listed.
    connection_type: &'static str,
    /// The name the catalog publishes it under.
    display_name: &'static str,
    /// The vendor id the catalog publishes its connector under.
    vendor: &'static str,
    /// The one category token the catalog files it under.
    category: &'static str,
    /// The description the catalog publishes for it.
    description: PublishedText,
    /// The authentication types the catalog records for it, in the order they are published.
    authentication_types: &'static [&'static str],
    /// The data operations a job may run against its source.
    data_operations: &'static [&'static str],
    /// The compute environments a connection of it can be used from.
    compute_environments: &'static [&'static str],
}

/// One row per kind of catalog entry. `ASANA`, `AZURECOSMOS` and `BIGQUERY` are types the
/// recorded listing was filed about; every other row is a type it did not cite.
const ROWS: &[Row] = &[
    Row {
        case: "a SaaS application reached either by OAuth2 or by a vendor token",
        connection_type: "ASANA",
        display_name: "Asana",
        vendor: "ASANA",
        category: CATEGORY_SAAS,
        description: PublishedText::VendorText(
            "Asana is a work management platform used by individuals and teams to track tasks \
             and deliverables in one place.",
        ),
        authentication_types: &["OAUTH2", "CUSTOM"],
        data_operations: &["READ"],
        compute_environments: &["SPARK"],
    },
    Row {
        case: "a document store the service maintains the connector of",
        connection_type: "AZURECOSMOS",
        display_name: "Azure Cosmos",
        vendor: CONNECTOR_VENDOR_SELF,
        category: "DATABASE",
        description: PublishedText::CatalogEntry,
        authentication_types: &["CUSTOM"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK"],
    },
    Row {
        case: "a source read over its vendor's own API that the catalog publishes as a database \
               of its own, under the service's vendor id, queryable through a federated catalog",
        connection_type: "BIGQUERY",
        display_name: "Google BigQuery",
        vendor: CONNECTOR_VENDOR_SELF,
        category: "DATABASE",
        description: PublishedText::VendorText("Connect to Google BigQuery."),
        authentication_types: &["CUSTOM"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK", "ATHENA"],
    },
    Row {
        case: "a SaaS application whose published text the catalog records",
        connection_type: "ADOBEANALYTICS",
        display_name: "Adobe Analytics",
        vendor: "ADOBEANALYTICS",
        category: CATEGORY_SAAS,
        description: PublishedText::VendorText(
            "Adobe Analytics is a business intelligence solution for combining and analyzing \
             data from any digital point in the customer journey.",
        ),
        authentication_types: &["OAUTH2"],
        data_operations: &["READ"],
        compute_environments: &["SPARK"],
    },
    Row {
        case: "another SaaS application, reached with a vendor token alone",
        connection_type: "DATADOG",
        display_name: "Datadog",
        vendor: "DATADOG",
        category: CATEGORY_SAAS,
        description: PublishedText::CatalogEntry,
        authentication_types: &["CUSTOM"],
        data_operations: &["READ"],
        compute_environments: &["SPARK"],
    },
    Row {
        case: "a relational engine reached over JDBC",
        connection_type: "POSTGRESQL",
        display_name: "PostgreSQL",
        vendor: CONNECTOR_VENDOR_SELF,
        category: "DATABASE",
        description: PublishedText::CatalogEntry,
        authentication_types: &["BASIC"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK"],
    },
    Row {
        case: "a record stream reached by its bootstrap servers",
        connection_type: "KAFKA",
        display_name: "Apache Kafka",
        vendor: CONNECTOR_VENDOR_SELF,
        category: "STREAM",
        description: PublishedText::CatalogEntry,
        authentication_types: &["BASIC", "CUSTOM", "IAM"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK"],
    },
    Row {
        case: "a file transfer endpoint, displayed under the same name as its type",
        connection_type: "SFTP",
        display_name: "SFTP",
        vendor: CONNECTOR_VENDOR_SELF,
        category: "FILE_TRANSFER",
        description: PublishedText::CatalogEntry,
        authentication_types: &["BASIC"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK"],
    },
    Row {
        case: "an Amazon Web Services service reached with the caller's own identity",
        connection_type: "TIMESTREAM",
        display_name: "Amazon Timestream",
        vendor: CONNECTOR_VENDOR_SELF,
        category: "AWS",
        description: PublishedText::CatalogEntry,
        authentication_types: &["IAM"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK"],
    },
    Row {
        case: "a VPC path that reaches no data source at all",
        connection_type: "NETWORK",
        display_name: "Network",
        vendor: CONNECTOR_VENDOR_SELF,
        category: "NETWORK",
        description: PublishedText::CatalogEntry,
        authentication_types: &[],
        data_operations: &[],
        compute_environments: &["SPARK"],
    },
    Row {
        case: "a connector the customer subscribes to, which brings its own driver",
        connection_type: "MARKETPLACE",
        display_name: "AWS Marketplace",
        vendor: CONNECTOR_VENDOR_SELF,
        category: "CUSTOM",
        description: PublishedText::CatalogEntry,
        authentication_types: &["BASIC", "CUSTOM", "IAM"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK"],
    },
    Row {
        case: "the engine a view's Athena dialect is validated against",
        connection_type: "VIEW_VALIDATION_ATHENA",
        display_name: "Amazon Athena",
        vendor: CONNECTOR_VENDOR_SELF,
        category: "VIEW_VALIDATION",
        description: PublishedText::CatalogEntry,
        authentication_types: &["IAM"],
        data_operations: &["READ"],
        compute_environments: &["ATHENA"],
    },
];

/// Every brief the listing publishes, keyed by the type it is about: the listing pages, so the
/// pages are walked to exhaustion rather than one page being asked for and trusted.
///
/// The walk is BOUNDED: a listing that handed back a continuation token for ever would hang the
/// suite instead of failing it, so it takes at most one call per type the service can serve
/// plus a handful of pages.
async fn briefs_of(router: &MultiServiceRouter) -> BTreeMap<String, Value> {
    let mut briefs: BTreeMap<String, Value> = BTreeMap::new();
    let mut token: Option<String> = None;
    let mut calls_allowed = CONNECTION_TYPE_VALUES.len() + 16;
    loop {
        let request = match token {
            Some(ref next) => json!({ "NextToken": next }),
            None => json!({}),
        };
        let page = ok(router, "ListConnectionTypes", &request).await;
        for brief in page["ConnectionTypes"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let Some(connection_type) = brief["ConnectionType"].as_str() else {
                continue;
            };
            briefs.insert(connection_type.to_string(), brief.clone());
        }
        token = page
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            return briefs;
        }
        calls_allowed = calls_allowed.saturating_sub(1);
        assert!(
            calls_allowed > 0,
            "the listing must come to an end: it handed back a continuation token on every one \
             of the calls this walk allows, after {} brief(s)",
            briefs.len()
        );
    }
}

/// The brief of one type, which the listing must publish.
fn brief_of<'briefs>(
    briefs: &'briefs BTreeMap<String, Value>,
    case: &str,
    connection_type: &str,
) -> &'briefs Value {
    briefs.get(connection_type).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected a brief for {connection_type}, got {:?}",
            briefs.keys().collect::<Vec<&String>>()
        )
    })
}

/// Each row's brief carries the catalog's own publication of that type: the recorded display
/// name, the vendor id of whoever publishes its connector, the description the catalog publishes
/// for it, and its category token.
#[tokio::test]
async fn each_brief_publishes_the_catalogs_own_record_of_its_type() {
    let router = emulator();
    let briefs = briefs_of(&router).await;

    for row in ROWS {
        let case = row.case;
        let brief = brief_of(&briefs, case, row.connection_type);
        assert_eq!(
            brief.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case:?}: expected the display name {:?}, got {brief}",
            row.display_name
        );
        let expected_vendor = row.vendor;
        assert_eq!(
            brief.get("Vendor").and_then(Value::as_str),
            Some(expected_vendor),
            "case {case:?}: expected the vendor id {expected_vendor:?}, got {brief}"
        );
        assert_eq!(
            string_list(brief, "Categories"),
            vec![row.category.to_string()],
            "case {case:?}: expected the category token {:?}, got {brief}",
            row.category
        );
        let published = brief
            .get("Description")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match row.description {
            PublishedText::CatalogEntry => {
                let expected = format!("Connection Type for {}", row.display_name);
                assert_eq!(
                    published, expected,
                    "case {case:?}: expected the catalog's own entry {expected:?}, got \
                     {published:?}"
                );
            }
            PublishedText::VendorText(expected) => assert_eq!(
                published, expected,
                "case {case:?}: expected the catalog's published text {expected:?}, got \
                 {published:?}"
            ),
        }
    }
}

/// Each row's brief carries the capabilities recorded for that type: the authentication types,
/// the data operations and the compute environments its own catalog row records — so two types
/// read the same way, a SaaS application and the database the catalog publishes BIGQUERY as,
/// are published with the capabilities each of them supports.
#[tokio::test]
async fn each_brief_publishes_the_capabilities_recorded_for_its_type() {
    let router = emulator();
    let briefs = briefs_of(&router).await;

    for row in ROWS {
        let case = row.case;
        let brief = brief_of(&briefs, case, row.connection_type);
        let capabilities = &brief["Capabilities"];
        for (member, expected) in [
            ("SupportedAuthenticationTypes", row.authentication_types),
            ("SupportedDataOperations", row.data_operations),
            ("SupportedComputeEnvironments", row.compute_environments),
        ] {
            assert_eq!(
                string_list(capabilities, member),
                expected
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected {member} {expected:?}, got {capabilities}"
            );
        }
    }
}

/// Each row's brief names the address in this service's documentation that describes the type's
/// configuration exactly where the catalog publishes the connector under this service's own
/// vendor id, and names none where the connector is published by the source's own vendor.
#[tokio::test]
async fn the_documentation_section_is_published_for_the_types_the_service_maintains() {
    let router = emulator();
    let briefs = briefs_of(&router).await;

    for row in ROWS {
        let case = row.case;
        let brief = brief_of(&briefs, case, row.connection_type);
        let published = brief.get("DocumentationUrl").and_then(Value::as_str);
        let expected = published_documentation(row.connection_type, row.vendor);
        assert_eq!(
            published,
            expected.as_deref(),
            "case {case:?}: expected the documentation address {expected:?}, got {brief}"
        );
    }
}

/// Where the catalog publishes the documentation of `connection_type`: nothing for a connector
/// published by the source's own vendor, the page recorded for the type where it has one of its
/// own, and otherwise the section of the connection-properties page named for the type.
fn published_documentation(connection_type: &str, vendor: &str) -> Option<String> {
    if vendor != CONNECTOR_VENDOR_SELF {
        return None;
    }
    DOCUMENTATION_PAGES
        .iter()
        .find_map(|(declared, page)| (*declared == connection_type).then(|| (*page).to_string()))
        .or_else(|| {
            Some(format!(
                "{CONNECTION_PROPERTIES_PAGE}#connection-properties-{}",
                connection_type.to_ascii_lowercase()
            ))
        })
}

/// And the publication rules hold for EVERY type the service serves: each brief publishes a
/// vendor id, names an address in this service's documentation exactly for the types published
/// under this service's own vendor id, and describes the type without quoting the token the
/// request addresses it by.
#[tokio::test]
async fn every_served_type_is_published_under_the_same_rules() {
    let router = emulator();
    let briefs = briefs_of(&router).await;
    assert_eq!(
        briefs.len(),
        CONNECTION_TYPE_VALUES.len(),
        "expected one brief per type a connection can be created with, got {:?}",
        briefs.keys().collect::<Vec<&String>>()
    );

    for (connection_type, brief) in &briefs {
        let case = connection_type;
        let vendor = brief
            .get("Vendor")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            !vendor.is_empty(),
            "case {case}: expected the vendor id the connector is published under, got {brief}"
        );
        // A connector the source's own vendor publishes is published under the id that vendor
        // publishes it as, which the catalog records per type; the only other id is this
        // service's own.
        assert!(
            vendor == CONNECTOR_VENDOR_SELF || vendor == connection_type.as_str(),
            "case {case}: expected the vendor id to be this service's own or the id the \
             connector is published under, got {vendor:?}"
        );
        let documentation = brief.get("DocumentationUrl").and_then(Value::as_str);
        let expected_documentation = published_documentation(connection_type, vendor);
        assert_eq!(
            documentation.map(str::to_string),
            expected_documentation,
            "case {case}: expected the documentation address {expected_documentation:?}, got \
             {brief}"
        );
        let display_name = brief
            .get("DisplayName")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            !display_name.is_empty(),
            "case {case}: expected the name the catalog displays the type under, got {brief}"
        );
        let published = brief
            .get("Description")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            !published.is_empty(),
            "case {case}: expected the catalog to describe the type, got {brief}"
        );
        // The description is published text about the product, so it names the product rather
        // than the token a request addresses the type by — except where the product IS what the
        // catalog displays the type as (`JDBC`, `SFTP`, `CMDB`).
        if !["JDBC", "SFTP", "CMDB"].contains(&connection_type.as_str()) {
            assert!(
                !published.contains(connection_type.as_str()),
                "case {case}: expected the description to name the product, got {published:?}"
            );
        }
    }
}
