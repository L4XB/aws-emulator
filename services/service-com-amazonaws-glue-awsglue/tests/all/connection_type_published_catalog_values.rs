// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PUBLICATION of a connection type: the values the catalog publishes
//! about one type, as against what the way that type reaches its source would say.
//!
//! RULE under test: every publication member of a connection type — its vendor id, its
//! categories, the description published for it, the address of its documentation and every
//! member of its `Capabilities` document (the authentication types, the data operations, the
//! compute environments and the three capability flags) — is the value the catalog records for
//! THAT type. None of them is computed from the connectivity family the type is reached by, from
//! the type's own name or from a simplified form of its own: two types the service reaches the
//! same way are published with whatever each of them supports, and a listing's brief and a read
//! of the one type publish one set of values, both being composed from that one catalog row.
//!
//! The first suite is the proof that nothing follows the way a source is reached: its rows are
//! PAIRS of types whose reads answer the same property and option descriptors — which is what
//! says the service reaches them the same way — while their publications differ in named
//! members. The second is a table of whole published briefs, spanning the types the recorded
//! listing discloses (`ADOBEANALYTICS`, `ASANA`, `AZURECOSMOS`, `AZURESQL`, `BIGQUERY`,
//! `CLOUDERAHIVE`) and types it did not cite (`DATADOG`, `MYSQL`, `TIMESTREAM`, `NETWORK`,
//! `VIEW_VALIDATION_ATHENA`), each read twice, from the listing and from the read of that type.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler.
//!
//! Members read: `ConnectionTypeBrief$Vendor`, `$Categories`, `$Description`, `$DisplayName`
//! and `$Capabilities` (`smithy_query shape=ConnectionTypeBrief,Capabilities`), the same
//! members of a `DescribeConnectionType` answer, and the `DocumentationUrl` and capability
//! flags this crate's overlay model declares beside them
//! (`smithy-model/LOCAL-ADDITIONS.md`).

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::connector_profile;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, string_list};

/// The vendor id the catalog publishes for a connector the SERVICE maintains.
const CONNECTOR_VENDOR_SELF: &str = "AWS";

/// The publication members a read of ONE type answers beside the listing's brief: the address
/// of the type's documentation is published by the brief alone, which is the surface the
/// catalog publishes it on.
const READ_PUBLISHES: &[&str] = &["Vendor", "Categories", "Capabilities", "Description"];

/// The capability member a LISTING's brief publishes for every type it lists and a READ of one
/// type publishes only where a REST configuration drives the connector, so it is left out when
/// the two capability documents are compared.
const READ_ONLY_CAPABILITY: &str = "SupportsResourceRetrieval";

/// The key a create names the role a FEDERATED CATALOG assumes to reach the source under, which
/// the types published as queryable that way name and no other.
const FEDERATION_ROLE_KEY: &str = "ROLE_ARN";

/// One row of the first table: two connection types the service reaches the SAME way, and the
/// publication members their catalog rows differ in.
struct SameWayPair {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// One of the two types.
    left: &'static str,
    /// The other, reached the same way.
    right: &'static str,
    /// The publication members whose values must differ between the two.
    differing_members: &'static [&'static str],
}

/// The pairs: both types of each pair are read through the vendor's own REST API, so the
/// descriptors of a create of either are the same keys — and the catalog still publishes them
/// under different vendor ids, categories, capabilities and documentation addresses.
const SAME_WAY_PAIRS: &[SameWayPair] = &[
    SameWayPair {
        case: "a source published as a database of its own beside a SaaS application",
        left: "BIGQUERY",
        right: "ZENDESK",
        differing_members: &["Vendor", "Categories", "Capabilities", "DocumentationUrl"],
    },
    SameWayPair {
        case: "two relational engines, one published for the Spark runtime and one as a \
               federated-catalog connector",
        left: "AZURESQL",
        right: "CLOUDERAHIVE",
        differing_members: &["Capabilities"],
    },
    SameWayPair {
        case: "two SaaS applications whose connectors take different credentials",
        left: "ASANA",
        right: "ADOBEANALYTICS",
        differing_members: &["Capabilities", "Description"],
    },
];

/// One row of the second table: a connection type and the whole publication the catalog holds
/// for it.
struct PublishedBrief {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type published.
    connection_type: &'static str,
    /// The name it is displayed under.
    display_name: &'static str,
    /// The vendor id its connector is published under.
    vendor: &'static str,
    /// The categories it is filed in.
    categories: &'static [&'static str],
    /// The description published for it.
    description: &'static str,
    /// The address in this service's documentation published for it, where one is.
    documentation_url: Option<&'static str>,
    /// The authentication types a connection of it may be created with.
    authentication_types: &'static [&'static str],
    /// The data operations a job may run against its source.
    data_operations: &'static [&'static str],
    /// The compute environments a connection of it can be used from.
    compute_environments: &'static [&'static str],
    /// Whether a federated catalog can query it.
    catalog_federation: bool,
    /// Whether the service authorizes a connection of it itself.
    service_managed_authorization: bool,
}

/// The published briefs: the five types the recorded listing discloses the publication of, and
/// five it does not cite — a SaaS application reached with a vendor token, a relational engine,
/// an Amazon Web Services service, a VPC path that reaches no source, and the engine a view's
/// Athena dialect is validated against.
const PUBLISHED_BRIEFS: &[PublishedBrief] = &[
    PublishedBrief {
        case: "a SaaS application the catalog publishes text of its own for",
        connection_type: "ADOBEANALYTICS",
        display_name: "Adobe Analytics",
        vendor: "ADOBEANALYTICS",
        categories: &["SAAS"],
        description: "Adobe Analytics is a business intelligence solution for combining and \
                      analyzing data from any digital point in the customer journey.",
        documentation_url: None,
        authentication_types: &["OAUTH2"],
        data_operations: &["READ"],
        compute_environments: &["SPARK"],
        catalog_federation: false,
        service_managed_authorization: false,
    },
    PublishedBrief {
        case: "a SaaS application reached either by OAuth2 or by a vendor token",
        connection_type: "ASANA",
        display_name: "Asana",
        vendor: "ASANA",
        categories: &["SAAS"],
        description: "Asana is a work management platform used by individuals and teams to \
                      track tasks and deliverables in one place.",
        documentation_url: None,
        authentication_types: &["OAUTH2", "CUSTOM"],
        data_operations: &["READ"],
        compute_environments: &["SPARK"],
        catalog_federation: false,
        service_managed_authorization: false,
    },
    PublishedBrief {
        case: "a document store the service maintains the connector of",
        connection_type: "AZURECOSMOS",
        display_name: "Azure Cosmos",
        vendor: CONNECTOR_VENDOR_SELF,
        categories: &["DATABASE"],
        description: "Connection Type for Azure Cosmos",
        documentation_url: Some(
            "/glue/latest/dg/connection-properties.html\
             #connection-properties-azurecosmos",
        ),
        authentication_types: &["CUSTOM"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK"],
        catalog_federation: false,
        service_managed_authorization: false,
    },
    PublishedBrief {
        case: "a relational engine published for the Spark runtime alone",
        connection_type: "AZURESQL",
        display_name: "Azure SQL",
        vendor: CONNECTOR_VENDOR_SELF,
        categories: &["DATABASE"],
        description: "Connection Type for Azure SQL",
        documentation_url: Some(
            "/glue/latest/dg/connection-properties.html\
             #connection-properties-azuresql",
        ),
        authentication_types: &["BASIC"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK"],
        catalog_federation: false,
        service_managed_authorization: false,
    },
    PublishedBrief {
        case: "a source read over its vendor's API, published as a database queryable through \
               a federated catalog",
        connection_type: "BIGQUERY",
        display_name: "Google BigQuery",
        vendor: CONNECTOR_VENDOR_SELF,
        categories: &["DATABASE"],
        description: "Connect to Google BigQuery.",
        documentation_url: Some(
            "/glue/latest/dg/connection-properties.html#connection-properties-bigquery",
        ),
        authentication_types: &["CUSTOM"],
        data_operations: &["READ", "WRITE"],
        compute_environments: &["SPARK", "ATHENA"],
        catalog_federation: true,
        service_managed_authorization: false,
    },
    PublishedBrief {
        case: "a relational engine published as a federated-catalog connector rather than a \
               Spark one",
        connection_type: "CLOUDERAHIVE",
        display_name: "Cloudera Hive",
        vendor: CONNECTOR_VENDOR_SELF,
        categories: &["DATABASE"],
        description: "Connection Type for Cloudera Hive",
        documentation_url: Some(
            "/glue/latest/dg/connection-properties.html\
             #connection-properties-clouderahive",
        ),
        authentication_types: &["BASIC"],
        data_operations: &["READ"],
        compute_environments: &["ATHENA"],
        catalog_federation: true,
        service_managed_authorization: false,
    },
    PublishedBrief {
        case: "a SaaS application the catalog holds no text of its own for",
        connection_type: "DATADOG",
        display_name: "Datadog",
        vendor: "DATADOG",
        categories: &["SAAS"],
        description: "Connection Type for Datadog",
        documentation_url: None,
        authentication_types: &["CUSTOM"],
        data_operations: &["READ"],
        compute_environments: &["SPARK"],
        catalog_federation: false,
        service_managed_authorization: false,
    },
    PublishedBrief {
        case: "another relational engine, reached over JDBC by host and port",
        connection_type: "MYSQL",
        display_name: "MySQL",
        vendor: CONNECTOR_VENDOR_SELF,
        categories: &["DATABASE"],
        description: "Connection Type for MySQL",
        documentation_url: Some(
            "/glue/latest/dg/connection-properties.html\
             #connection-properties-mysql",
        ),
        authentication_types: &["BASIC"],
        data_operations: &["READ", "WRITE"],
        // Published for a federated catalog beside the Spark runtime, which is its own
        // recorded row.
        compute_environments: &["SPARK", "ATHENA"],
        catalog_federation: true,
        service_managed_authorization: false,
    },
    PublishedBrief {
        case: "an Amazon Web Services service, authorized by the service itself",
        connection_type: "TIMESTREAM",
        display_name: "Amazon Timestream",
        vendor: CONNECTOR_VENDOR_SELF,
        categories: &["AWS"],
        description: "Connection Type for Amazon Timestream",
        documentation_url: Some(
            "/glue/latest/dg/connection-properties.html\
             #connection-properties-timestream",
        ),
        authentication_types: &["IAM"],
        data_operations: &["READ", "WRITE"],
        // Published for a federated catalog beside the Spark runtime, as the services of this
        // cloud the catalog ships a federated connector for are.
        compute_environments: &["SPARK", "ATHENA"],
        catalog_federation: true,
        service_managed_authorization: true,
    },
    PublishedBrief {
        case: "a VPC path that reaches no data source at all",
        connection_type: "NETWORK",
        display_name: "Network",
        vendor: CONNECTOR_VENDOR_SELF,
        categories: &["NETWORK"],
        description: "Connection Type for Network",
        documentation_url: Some(
            "/glue/latest/dg/connection-properties.html\
             #connection-properties-network",
        ),
        authentication_types: &[],
        data_operations: &[],
        compute_environments: &["SPARK"],
        catalog_federation: false,
        service_managed_authorization: false,
    },
    PublishedBrief {
        case: "the engine a view's Athena dialect is validated against",
        connection_type: "VIEW_VALIDATION_ATHENA",
        display_name: "Amazon Athena",
        vendor: CONNECTOR_VENDOR_SELF,
        categories: &["VIEW_VALIDATION"],
        description: "Connection Type for Amazon Athena",
        documentation_url: Some(
            "/glue/latest/dg/connection-properties.html\
             #connection-properties-view_validation_athena",
        ),
        authentication_types: &["IAM"],
        data_operations: &["READ"],
        compute_environments: &["ATHENA"],
        catalog_federation: true,
        service_managed_authorization: true,
    },
];

/// Read one connection type, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// Every brief the listing publishes, keyed by the type it is about: the listing pages, so the
/// pages are walked to exhaustion rather than one page being asked for and trusted.
///
/// The walk is BOUNDED: a listing that handed back a continuation token for ever would hang the
/// suite instead of failing it, so it takes a fixed number of calls at most.
async fn briefs_of(router: &MultiServiceRouter) -> BTreeMap<String, Value> {
    let mut briefs: BTreeMap<String, Value> = BTreeMap::new();
    let mut token: Option<String> = None;
    let mut calls_allowed = 256;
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
        calls_allowed -= 1;
        assert!(
            calls_allowed > 0,
            "the listing must come to an end: it handed back a continuation token on every one \
             of the calls this walk allows, after {} brief(s)",
            briefs.len()
        );
    }
}

/// The keys of one descriptor map of a read, which say what a create of that type is configured
/// with — and so how the service reaches that type's source.
fn descriptor_keys(read: &Value, member: &str) -> BTreeSet<String> {
    read.get(member)
        .and_then(Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

/// The keys `connection_type`'s OWN connector publishes in `member`, which a read of that type
/// answers beside the keys the way its source is reached states.
fn own_published_keys(connection_type: &str, member: &str) -> BTreeSet<String> {
    let Some(profile) = connector_profile(connection_type) else {
        return BTreeSet::new();
    };
    let published = match member {
        "ConnectionProperties" => profile.connection_properties,
        "ConnectionOptions" => profile.connection_options,
        _ => &[],
    };
    published
        .iter()
        .map(|spec| spec.name.to_string())
        .collect()
}

/// The keys of `member` that `connection_type`'s own connector REPLACES with a key of its own:
/// it publishes that value under its own key instead, so a read of it answers the replaced key
/// for neither type reached the same way.
fn replaced_family_keys(connection_type: &str, member: &str) -> BTreeSet<String> {
    if member != "ConnectionProperties" {
        return BTreeSet::new();
    }
    connector_profile(connection_type)
        .map(|profile| {
            profile
                .replaced_family_properties
                .iter()
                .map(|property| (*property).to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Two types the service reaches the SAME way answer the same descriptors for the keys that WAY
/// states, each over the keys its own connector publishes: the keys left when each type's own
/// published keys are taken away are the same keys, every key a connector publishes is answered
/// for that type, and the publication members their catalog rows differ in come back different.
#[tokio::test]
async fn types_reached_the_same_way_publish_their_own_catalog_values() {
    let router = emulator();
    let briefs = briefs_of(&router).await;

    for pair in SAME_WAY_PAIRS {
        let case = pair.case;
        let left = describe(&router, pair.left).await;
        let right = describe(&router, pair.right).await;
        for member in ["ConnectionProperties", "ConnectionOptions"] {
            for (connection_type, read) in [(pair.left, &left), (pair.right, &right)] {
                let answered = descriptor_keys(read, member);
                for key in own_published_keys(connection_type, member) {
                    assert!(
                        answered.contains(&key),
                        "case {case:?}: {connection_type} publishes {key} in {member}, so a read \
                         of it must answer that descriptor, got {read}"
                    );
                }
            }
            // The keys set aside are the ones EITHER connector publishes a descriptor of its
            // own for: a connector may publish its own descriptor for a key the way its source
            // is reached also states (its own API version, say), so a key one of the two
            // publishes is set aside for both — what is left is the keys that WAY states. Each
            // connector still has to ANSWER every key it publishes (the loop above), so setting
            // one aside cannot hide a descriptor a connector dropped of its own.
            let own_keys: BTreeSet<String> = own_published_keys(pair.left, member)
                .union(&own_published_keys(pair.right, member))
                .cloned()
                // A key one of the two REPLACES with a key of its own is set aside for the same
                // reason: that connector publishes the value under its own key, so the key the
                // way of reaching the source states is answered by neither read.
                .chain(replaced_family_keys(pair.left, member))
                .chain(replaced_family_keys(pair.right, member))
                .chain(
                    // The ROLE a FEDERATED CATALOG assumes to reach the source is named by the
                    // types published as queryable that way and by no other, so it follows the
                    // capability the catalog records rather than the way the source is reached:
                    // it is set aside here for the same reason each connector's own keys are,
                    // and the suite that reads the federation's own descriptors asserts it.
                    (member == "ConnectionProperties").then(|| FEDERATION_ROLE_KEY.to_string()),
                )
                .collect();
            let shared = |read: &Value| {
                descriptor_keys(read, member)
                    .difference(&own_keys)
                    .cloned()
                    .collect::<BTreeSet<String>>()
            };
            assert_eq!(
                shared(&left),
                shared(&right),
                "case {case:?}: {} and {} are reached the same way, so a create of either is \
                 configured with the same {member} beside each connector's own keys, got {left} \
                 and {right}",
                pair.left,
                pair.right
            );
        }
        for member in pair.differing_members {
            let left_brief = briefs.get(pair.left).unwrap_or_else(|| {
                panic!("case {case:?}: {} must be listed, got {briefs:?}", pair.left)
            });
            let right_brief = briefs.get(pair.right).unwrap_or_else(|| {
                panic!("case {case:?}: {} must be listed, got {briefs:?}", pair.right)
            });
            assert_ne!(
                left_brief.get(member),
                right_brief.get(member),
                "case {case:?}: the catalog publishes a different {member} for {} than for {}, \
                 so neither may follow the way the source is reached, got {left_brief} and \
                 {right_brief}",
                pair.left,
                pair.right
            );
            // And the read of each type publishes what its own brief does, for the members both
            // surfaces carry: the documentation address is published by the LISTING's brief
            // alone, and the resource-retrieval capability by the brief for every type and by
            // the read for a REST-driven connector alone, so neither is compared here.
            if !READ_PUBLISHES.contains(member) {
                continue;
            }
            for (connection_type, brief, read) in [
                (pair.left, left_brief, &left),
                (pair.right, right_brief, &right),
            ] {
                let mut published = read.get(member).cloned();
                let mut listed = brief.get(member).cloned();
                for document in [&mut published, &mut listed] {
                    if let Some(members) = document.as_mut().and_then(Value::as_object_mut) {
                        members.remove(READ_ONLY_CAPABILITY);
                    }
                }
                assert_eq!(
                    listed, published,
                    "case {case:?}: the listing and the read must publish one {member} for \
                     {connection_type}, got {brief} and {read}"
                );
            }
        }
    }
}

/// Each row's brief is the catalog row of its type, member for member — and the read of that one
/// type publishes the same values.
#[tokio::test]
async fn every_published_brief_is_the_catalog_row_of_its_type() {
    let router = emulator();
    let briefs = briefs_of(&router).await;

    for row in PUBLISHED_BRIEFS {
        let case = row.case;
        let brief = briefs.get(row.connection_type).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a brief for {}, got {:?}",
                row.connection_type,
                briefs.keys().collect::<Vec<&String>>()
            )
        });
        let read = describe(&router, row.connection_type).await;
        for (surface, body) in [("the listing", brief), ("the read", &read)] {
            assert_eq!(
                body.get("DisplayName").and_then(Value::as_str),
                Some(row.display_name),
                "case {case:?}: {surface} must publish the display name {:?}, got {body}",
                row.display_name
            );
            assert_eq!(
                body.get("Vendor").and_then(Value::as_str),
                Some(row.vendor),
                "case {case:?}: {surface} must publish the vendor id {:?}, got {body}",
                row.vendor
            );
            assert_eq!(
                string_list(body, "Categories"),
                expected_list(row.categories),
                "case {case:?}: {surface} must publish the categories {:?}, got {body}",
                row.categories
            );
            assert_eq!(
                body.get("Description").and_then(Value::as_str),
                Some(row.description),
                "case {case:?}: {surface} must publish the description {:?}, got {body}",
                row.description
            );
            let capabilities = body
                .get("Capabilities")
                .unwrap_or_else(|| panic!("case {case:?}: {surface} must publish the capabilities, got {body}"));
            for (member, expected) in [
                ("SupportedAuthenticationTypes", row.authentication_types),
                ("SupportedDataOperations", row.data_operations),
                ("SupportedComputeEnvironments", row.compute_environments),
            ] {
                assert_eq!(
                    string_list(capabilities, member),
                    expected_list(expected),
                    "case {case:?}: {surface} must publish {member} {expected:?}, got \
                     {capabilities}"
                );
            }
            for (member, expected) in [
                ("SupportsCatalogFederation", row.catalog_federation),
                ("SupportsCustomHttpProxy", false),
                (
                    "SupportsServiceManagedAuthorization",
                    row.service_managed_authorization,
                ),
            ] {
                assert_eq!(
                    capabilities.get(member).and_then(Value::as_bool),
                    Some(expected),
                    "case {case:?}: {surface} must publish {member} as {expected}, got \
                     {capabilities}"
                );
            }
        }
        // The documentation address is published by the LISTING's brief, which is the surface
        // the catalog publishes it on.
        assert_eq!(
            brief.get("DocumentationUrl").and_then(Value::as_str),
            row.documentation_url,
            "case {case:?}: the brief must publish the documentation address {:?}, got {brief}",
            row.documentation_url
        );
    }
}

/// The published values of one expected list, as a reported document carries them.
fn expected_list(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}
