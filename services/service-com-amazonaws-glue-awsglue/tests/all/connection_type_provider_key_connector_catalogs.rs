// SPDX-License-Identifier: CC0-1.0

//! The connectors the catalog publishes as REST integrations and reaches with the credential
//! THAT provider issues, read through `DescribeConnectionType`.
//!
//! The rules under test:
//!
//! * a read of such a type answers the credential keys the CONNECTOR defines — the key the
//!   provider takes the value under and the template it is written into, as that connector's own
//!   catalog records them — and never a credential key composed for the kind of connector, in
//!   the credential map and in the declaration the map is composed from alike;
//! * the requirement, the supplier and the values of every other published property — the header
//!   a connector states for itself, the base address its requests go to — are the ones that
//!   connector's own catalog records, so two connectors reached the same way answer differently
//!   wherever their catalogs differ.
//!
//! Each suite is a TABLE whose rows differ along what the rules generalise over: the spelling of
//! the credential key, the key the provider takes it under and whether a template wraps the value,
//! whether the catalog publishes one base address or a choice of them, whether the connector or
//! the caller supplies it, and which requirement a header the connector states for itself records.
//! The PHASE such a create property is due at is read in
//! `connection_type_tenant_address_catalog.rs`, whose table these connectors are rows of.
//!
//! The document is read back through the service's own read and never out of the crate's own
//! tables. The members read (`Property$PropertyType`, `$PropertyLocation`, `$KeyOverride`,
//! `$Format`, `$Required`, `$DefaultValue`, `$AllowedValues`, `$Phase`, `$Validations`,
//! `AuthConfiguration$CustomAuthenticationProperties`,
//! `DescribeConnectionTypeResponse$ConnectorAuthenticationConfiguration`) are the modelled ones
//! and the overlay's additions beside them
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,Validation")`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// A read of one connection type, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// The key a create of a REST-reached connection states the base address of the provider's API
/// under.
const BASE_ADDRESS: &str = "URL";

/// The phase a value the connection carries from its creation is published at.
const CONNECTION_CREATION: &str = "CONNECTION_CREATION";

/// One credential a connector's own catalog records: the key its credential map is keyed by, the
/// key the provider takes the value under, and the template the value is written into where the
/// catalog records one.
struct PublishedCredential {
    /// The key the credential map is keyed by.
    name: &'static str,
    /// The key the provider takes the value under.
    key_override: Option<&'static str>,
    /// The template the value is written into.
    format: Option<&'static str>,
}

/// One row of the credential table: the connector read and the credentials its own catalog
/// records, in the order the catalog records them.
struct KeyReachedConnector {
    /// The type read, which names the row in every assertion it makes.
    connection_type: &'static str,
    /// The credentials that connector's provider takes.
    credentials: &'static [PublishedCredential],
}

/// The scheme a provider that publishes none of its own presents a key it issued under.
const BEARER: Option<&str> = Some("Bearer {value}");

/// The one header an authorization scheme names.
const AUTHORIZATION: Option<&str> = Some("Authorization");

/// One row per spelling of a credential key and per scheme its provider presents it under: a
/// bearer token, a key under a header the provider named itself, a key sent as the provider
/// issued it, a key under a scheme the provider named after its own token, and a pair of
/// credentials one provider takes together.
const KEY_REACHED_CONNECTORS: &[KeyReachedConnector] = &[
    KeyReachedConnector {
        connection_type: "CHECKOUT",
        credentials: &[PublishedCredential {
            name: "apiKey",
            key_override: AUTHORIZATION,
            format: BEARER,
        }],
    },
    KeyReachedConnector {
        connection_type: "COPPER",
        credentials: &[
            PublishedCredential {
                name: "apiKey",
                key_override: Some("X-PW-AccessToken"),
                format: None,
            },
            PublishedCredential {
                name: "email",
                key_override: Some("X-PW-UserEmail"),
                format: None,
            },
        ],
    },
    KeyReachedConnector {
        connection_type: "FINCH",
        credentials: &[PublishedCredential {
            name: "accessToken",
            key_override: AUTHORIZATION,
            format: BEARER,
        }],
    },
    KeyReachedConnector {
        connection_type: "FIREHYDRANT",
        credentials: &[PublishedCredential {
            name: "apiKey",
            key_override: AUTHORIZATION,
            format: BEARER,
        }],
    },
    KeyReachedConnector {
        connection_type: "FULLSTORY",
        credentials: &[PublishedCredential {
            name: "apiKey",
            key_override: AUTHORIZATION,
            format: Some("Basic {value}"),
        }],
    },
    KeyReachedConnector {
        connection_type: "LOGROCKET",
        credentials: &[PublishedCredential {
            name: "apiKey",
            key_override: AUTHORIZATION,
            format: Some("token {value}"),
        }],
    },
    KeyReachedConnector {
        connection_type: "MOLLIE",
        credentials: &[PublishedCredential {
            name: "apiKey",
            key_override: AUTHORIZATION,
            format: BEARER,
        }],
    },
    KeyReachedConnector {
        connection_type: "NEWRELIC",
        credentials: &[PublishedCredential {
            name: "apiKey",
            key_override: Some("Api-Key"),
            format: None,
        }],
    },
    KeyReachedConnector {
        connection_type: "NUCLINO",
        credentials: &[PublishedCredential {
            name: "apiKey",
            key_override: AUTHORIZATION,
            format: None,
        }],
    },
    KeyReachedConnector {
        connection_type: "PAGERDUTY",
        credentials: &[PublishedCredential {
            name: "apiKey",
            key_override: AUTHORIZATION,
            format: Some("Token token={value}"),
        }],
    },
    KeyReachedConnector {
        connection_type: "RHO",
        credentials: &[PublishedCredential {
            name: "accessToken",
            key_override: AUTHORIZATION,
            format: BEARER,
        }],
    },
    KeyReachedConnector {
        connection_type: "RUDDERSTACK",
        credentials: &[PublishedCredential {
            name: "accessToken",
            key_override: AUTHORIZATION,
            format: BEARER,
        }],
    },
    KeyReachedConnector {
        connection_type: "WEBFLOW",
        credentials: &[PublishedCredential {
            name: "accessToken",
            key_override: AUTHORIZATION,
            format: BEARER,
        }],
    },
];

/// A read of a connector reached with the key its provider issues answers the keys THAT
/// connector's catalog records — in the credential map and in the declaration the map is composed
/// from — and no key composed for the kind of connector.
#[tokio::test]
async fn a_key_reached_connector_publishes_the_credential_keys_its_own_catalog_records() {
    let router = emulator();

    for row in KEY_REACHED_CONNECTORS {
        let case = row.connection_type;
        let read = describe(&router, case).await;
        let credentials = &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"];
        let expected: Vec<String> = row
            .credentials
            .iter()
            .map(|credential| credential.name.to_string())
            .collect();
        let mut published: Vec<String> = credentials
            .as_object()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        published.sort();
        let mut wanted = expected.clone();
        wanted.sort();
        assert_eq!(
            published, wanted,
            "case {case:?}: expected the credential keys the connector defines, got {credentials}"
        );

        for credential in row.credentials {
            let descriptor = &credentials[credential.name];
            let name = credential.name;
            assert_eq!(
                descriptor["PropertyType"].as_str(),
                Some("SECRET"),
                "case {case:?}: {name} is a credential, got {descriptor}"
            );
            assert_eq!(
                descriptor["PropertyLocation"].as_str(),
                Some("HEADER"),
                "case {case:?}: the connector sends {name} in a request header, got {descriptor}"
            );
            assert_eq!(
                descriptor["Required"].as_bool(),
                Some(true),
                "case {case:?}: a connection of such a type is created with {name}, got \
                 {descriptor}"
            );
            assert_eq!(
                descriptor["KeyOverride"].as_str(),
                credential.key_override,
                "case {case:?}: expected the key the provider takes {name} under, got {descriptor}"
            );
            assert_eq!(
                descriptor["Format"].as_str(),
                credential.format,
                "case {case:?}: expected the template {name} is written into, got {descriptor}"
            );
        }

        // The declaration those descriptors are composed from names the same keys, under the same
        // keys and templates.
        let declared = &read["ConnectorAuthenticationConfiguration"]
            ["CustomAuthenticationProperties"]["AuthenticationParameters"];
        let parameters = declared.as_array().cloned().unwrap_or_default();
        let named: Vec<String> = parameters
            .iter()
            .filter_map(|parameter| parameter["Name"].as_str().map(str::to_string))
            .collect();
        assert_eq!(
            named, expected,
            "case {case:?}: the declaration names the keys the credential map is keyed by, got \
             {declared}"
        );
        for (parameter, credential) in parameters.iter().zip(row.credentials) {
            let name = credential.name;
            assert_eq!(
                parameter["KeyOverride"].as_str(),
                credential.key_override,
                "case {case:?}: the declaration states the key {name} is sent under, got \
                 {parameter}"
            );
            assert_eq!(
                parameter["Format"].as_str(),
                credential.format,
                "case {case:?}: the declaration states the template {name} is written into, got \
                 {parameter}"
            );
        }
    }
}

/// One row of the base-address table: the connector read, the addresses its catalog publishes —
/// one for a provider serving its API at a single address, several for one serving an environment
/// or a region of its own — and whether the caller picks which of them the connection reaches.
struct BaseAddressRow {
    /// The type read, which names the row in every assertion it makes.
    connection_type: &'static str,
    /// The addresses the catalog publishes, the first being the one a create that states none
    /// reaches.
    addresses: &'static [&'static str],
    /// Whether the caller supplies the value, as against reading the address the service
    /// publishes.
    written_by_the_caller: bool,
}

/// One row per way a provider serves its API: at one pinned address, at one address written over
/// the segments a create names, at a choice of regional addresses, and at a choice of the
/// environments of the product.
const BASE_ADDRESS_ROWS: &[BaseAddressRow] = &[
    BaseAddressRow {
        connection_type: "FINCH",
        addresses: &["https://api.tryfinch.com"],
        written_by_the_caller: false,
    },
    BaseAddressRow {
        connection_type: "MOLLIE",
        addresses: &["https://api.mollie.com/v2"],
        written_by_the_caller: false,
    },
    BaseAddressRow {
        connection_type: "WEBFLOW",
        addresses: &["https://api.webflow.com/v2"],
        written_by_the_caller: false,
    },
    BaseAddressRow {
        connection_type: "LOGROCKET",
        addresses: &["https://api.logrocket.com/v1/orgs/{ORGANIZATION_ID}/apps/{PROJECT_ID}"],
        written_by_the_caller: false,
    },
    BaseAddressRow {
        connection_type: "FIREHYDRANT",
        addresses: &[
            "https://api.firehydrant.io/v1",
            "https://api.eu.firehydrant.io/v1",
        ],
        written_by_the_caller: true,
    },
    BaseAddressRow {
        connection_type: "RHO",
        addresses: &["https://api.rho.co", "https://api.sandbox.rho.co"],
        written_by_the_caller: true,
    },
    BaseAddressRow {
        connection_type: "SENTRY",
        addresses: &["https://sentry.io", "https://de.sentry.io"],
        written_by_the_caller: true,
    },
];

/// The base address of such a connector's API is published as its own catalog records it: the
/// address it reaches when a create states none, the addresses it admits where the catalog
/// publishes a choice of them — each under the value as written, which is the only name an
/// admitted address has — and the supplier the catalog records.
#[tokio::test]
async fn the_base_address_of_a_key_reached_connector_is_published_from_its_own_catalog() {
    let router = emulator();

    for row in BASE_ADDRESS_ROWS {
        let case = row.connection_type;
        let read = describe(&router, case).await;
        let descriptor = &read["ConnectionProperties"][BASE_ADDRESS];
        assert_eq!(
            descriptor["DefaultValue"].as_str(),
            row.addresses.first().copied(),
            "case {case:?}: expected the address the connector reaches when a create states \
             none, got {descriptor}"
        );
        assert_eq!(
            descriptor["PropertyType"].as_str(),
            Some(if row.written_by_the_caller {
                "USER_INPUT"
            } else {
                "READ_ONLY"
            }),
            "case {case:?}: expected the supplier the catalog records for the address, got \
             {descriptor}"
        );
        let admitted: Vec<(Option<&str>, Option<&str>)> = descriptor["AllowedValues"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .map(|value| (value["Value"].as_str(), value["DisplayName"].as_str()))
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<(Option<&str>, Option<&str>)> = if row.written_by_the_caller {
            row.addresses
                .iter()
                .map(|address| (Some(*address), Some(*address)))
                .collect()
        } else {
            Vec::new()
        };
        assert_eq!(
            admitted, expected,
            "case {case:?}: expected the addresses the provider serves its API at, each under the \
             value as written, got {descriptor}"
        );
    }
}

/// One row of the published-header table: the connector read, the header it states for itself, the
/// key the provider takes it under, the value the connector sends, and whether a create has to
/// state the value at all.
struct PublishedHeaderRow {
    /// The type read, which names the row in every assertion it makes.
    connection_type: &'static str,
    /// The key the create property is published under.
    property: &'static str,
    /// The key the connector sends the value under, where that is not the property's own name.
    key_override: Option<&'static str>,
    /// The value the connector sends when a create states none.
    default_value: &'static str,
    /// Whether a create of such a connection has to state the value.
    required: bool,
}

/// One row per requirement the catalog records for a header a connector states for itself: one a
/// create has to carry, and one it may leave unstated.
const PUBLISHED_HEADER_ROWS: &[PublishedHeaderRow] = &[
    PublishedHeaderRow {
        connection_type: "FINCH",
        property: "Finch-API-Version",
        key_override: None,
        default_value: "2020-09-17",
        required: true,
    },
    PublishedHeaderRow {
        connection_type: "COPPER",
        property: "application",
        key_override: Some("X-PW-Application"),
        default_value: "developer_api",
        required: false,
    },
];

/// A header a connector states for itself is published as that connector's catalog records it:
/// the value the connector sends, the key it sends it under, and the requirement recorded for that
/// property rather than one every such header carries.
#[tokio::test]
async fn a_header_a_connector_states_for_itself_carries_the_requirement_its_catalog_records() {
    let router = emulator();

    for row in PUBLISHED_HEADER_ROWS {
        let case = row.connection_type;
        let read = describe(&router, case).await;
        let descriptor = &read["ConnectionProperties"][row.property];
        let property = row.property;
        assert_eq!(
            descriptor["PropertyLocation"].as_str(),
            Some("HEADER"),
            "case {case:?}: the connector states {property} in a request header, got {descriptor}"
        );
        assert_eq!(
            descriptor["PropertyType"].as_str(),
            Some("READ_ONLY"),
            "case {case:?}: the service supplies {property} and the caller reads it, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor["DefaultValue"].as_str(),
            Some(row.default_value),
            "case {case:?}: expected the value the connector sends for {property}, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor["KeyOverride"].as_str(),
            row.key_override,
            "case {case:?}: expected the key {property} is sent under, got {descriptor}"
        );
        assert_eq!(
            descriptor["Required"].as_bool(),
            Some(row.required),
            "case {case:?}: expected the requirement the catalog records for {property}, got \
             {descriptor}"
        );
    }
}

/// The path segments a connector addresses an account's own records through are published as
/// create properties of their own, so a client learns every value the base address is written
/// over.
#[tokio::test]
async fn the_segments_a_connectors_address_is_written_over_are_published_as_properties() {
    let router = emulator();

    let read = describe(&router, "LOGROCKET").await;
    for property in ["ORGANIZATION_ID", "PROJECT_ID"] {
        let descriptor = read["ConnectionProperties"]
            .get(property)
            .unwrap_or_else(|| {
                panic!(
                    "case {property:?}: the read must publish the segment, got {}",
                    read["ConnectionProperties"]
                )
            });
        assert_eq!(
            descriptor["PropertyLocation"].as_str(),
            Some("PATH"),
            "case {property:?}: the connector writes the value into the address it calls, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor["PropertyType"].as_str(),
            Some("USER_INPUT"),
            "case {property:?}: the caller supplies the value, got {descriptor}"
        );
        assert_eq!(
            descriptor["Required"].as_bool(),
            Some(true),
            "case {property:?}: a create of such a connection states it, got {descriptor}"
        );
        assert_eq!(
            descriptor["Phase"].as_str(),
            Some(CONNECTION_CREATION),
            "case {property:?}: the connection carries the value from its creation, got \
             {descriptor}"
        );
    }
}
