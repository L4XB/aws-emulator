// SPDX-License-Identifier: CC0-1.0

//! The SCHEME a provider takes its own credential under, and the create properties its API
//! takes beside it.
//!
//! The rule under test: a read of a connection type the catalog publishes as a REST integration
//! answers THAT CONNECTOR's own recorded descriptors — the key its provider issues the
//! credential under, where in the request the connector carries it, the key it is sent as and
//! the template the value is written into, each published under the provider's own key as the
//! descriptor's display name — together with the create properties the provider's API takes,
//! each with where its value travels, who supplies it and the value it carries when a create
//! states none. A connector the catalog records no detail of its own for is published with the
//! shared credential key instead, which `connection_type_rest_integration_catalog.rs` reads.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the spelling of
//! the credential key (underscored, camel-cased, a bare word), where in the request it travels
//! (a header, a parameter of the query), the key the provider takes it under (the one an
//! authorization scheme names, a header of the provider's own naming, the key's own name), the
//! template it is written into (a bearer token, basic credentials, a scheme the provider named
//! after itself, none at all), and the create properties beside it (a version header the
//! connector supplies, a parameter of the query, a segment of the address, a choice of regional
//! or environment endpoints).
//!
//! The document is read back through the service's own read and never out of the crate's own
//! tables. The members read (`Property$KeyOverride`, `$Format`, `$PropertyLocation`,
//! `$PropertyType`, `$Required`, `$DefaultValue`, `$DisplayName`, `$AllowedValues`,
//! `AuthConfiguration$CustomAuthenticationProperties` and
//! `DescribeConnectionTypeResponse$ConnectorAuthenticationConfiguration`) are the modelled ones
//! and the overlay's additions beside them
//! (`smithy_query(query="operation", operation="DescribeConnectionType")`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, string_list};

/// A read of one connection type, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// One create property such a connector publishes: the key a create states it under, where in
/// the request the connector carries the value, who supplies it (the modelled `PropertyType`)
/// and the value it carries when a create states none, where the catalog publishes one.
struct PublishedProperty {
    key: &'static str,
    location: &'static str,
    property_type: &'static str,
    default_value: Option<&'static str>,
}

/// One row: the connector, the key its credential map is keyed by, where that credential
/// travels, the key the provider takes it under and the template it is written into where the
/// catalog records either, and the create properties the connector publishes.
struct ProviderCredential {
    connection_type: &'static str,
    credential: &'static str,
    location: &'static str,
    key_override: Option<&'static str>,
    format: Option<&'static str>,
    properties: &'static [PublishedProperty],
}

/// Where in the request a value travels, as the modelled `PropertyLocation` spells it.
const HEADER: &str = "HEADER";
const QUERY_PARAM: &str = "QUERY_PARAM";
const PATH: &str = "PATH";

/// Who supplies a value, as the modelled `PropertyType` spells it.
const USER_INPUT: &str = "USER_INPUT";
const READ_ONLY: &str = "READ_ONLY";

/// The key a create of a REST-reached connection states the base address of the provider's API
/// under.
const BASE_ADDRESS: &str = "URL";

/// The label the catalog publishes that key under for a connector it publishes by the protocol
/// the connector speaks: what the value is, rather than the key as written.
const BASE_ADDRESS_LABEL: &str = "Url";

/// The rows, one per way a provider takes the key it issues and per kind of create property its
/// API takes beside that key.
const PROVIDER_CREDENTIALS: &[ProviderCredential] = &[
    ProviderCredential {
        connection_type: "AMPLITUDE-EXPERIMENT",
        credential: "management_api_key",
        location: HEADER,
        key_override: Some("Authorization"),
        format: Some("Bearer {value}"),
        properties: &[PublishedProperty {
            key: BASE_ADDRESS,
            location: "",
            property_type: USER_INPUT,
            default_value: Some("https://experiment.amplitude.com"),
        }],
    },
    ProviderCredential {
        connection_type: "ATTIO",
        credential: "api_key",
        location: HEADER,
        key_override: Some("Authorization"),
        format: Some("Bearer {value}"),
        properties: &[PublishedProperty {
            key: "Accept",
            location: HEADER,
            property_type: READ_ONLY,
            default_value: Some("application/json"),
        }],
    },
    ProviderCredential {
        connection_type: "AVALARA",
        credential: "api_key",
        location: HEADER,
        key_override: Some("Authorization"),
        format: Some("Basic {value}"),
        properties: &[PublishedProperty {
            key: BASE_ADDRESS,
            location: "",
            property_type: USER_INPUT,
            default_value: Some("https://rest.avatax.com"),
        }],
    },
    ProviderCredential {
        connection_type: "GHOST",
        credential: "key",
        location: QUERY_PARAM,
        key_override: Some("key"),
        format: None,
        properties: &[PublishedProperty {
            key: "limit",
            location: QUERY_PARAM,
            property_type: READ_ONLY,
            default_value: Some("all"),
        }],
    },
    ProviderCredential {
        connection_type: "GOCARDLESS",
        credential: "accessToken",
        location: HEADER,
        key_override: Some("Authorization"),
        format: Some("Bearer {value}"),
        properties: &[
            PublishedProperty {
                key: "GoCardless-Version",
                location: HEADER,
                property_type: READ_ONLY,
                default_value: Some("2015-07-06"),
            },
            PublishedProperty {
                key: BASE_ADDRESS,
                location: "",
                property_type: READ_ONLY,
                default_value: Some("https://api.gocardless.com"),
            },
        ],
    },
    ProviderCredential {
        connection_type: "HARNESS",
        credential: "apiKey",
        location: HEADER,
        key_override: Some("x-api-key"),
        format: None,
        properties: &[PublishedProperty {
            key: "accountIdentifier",
            location: QUERY_PARAM,
            property_type: USER_INPUT,
            default_value: None,
        }],
    },
    ProviderCredential {
        connection_type: "HEX",
        credential: "accessToken",
        location: HEADER,
        key_override: Some("Authorization"),
        format: Some("Bearer {value}"),
        properties: &[
            PublishedProperty {
                key: "SUBDOMAIN",
                location: PATH,
                property_type: USER_INPUT,
                // The tenant the provider serves a workspace of its own product on, which the
                // catalog records as the value a create that states none is served with.
                default_value: Some("app"),
            },
            PublishedProperty {
                key: BASE_ADDRESS,
                location: "",
                property_type: READ_ONLY,
                default_value: Some("https://{SUBDOMAIN}.hex.tech"),
            },
        ],
    },
    ProviderCredential {
        connection_type: "HONEYCOMB",
        credential: "apiKey",
        location: HEADER,
        key_override: Some("Authorization"),
        format: Some("Bearer {value}"),
        properties: &[PublishedProperty {
            key: "team",
            location: PATH,
            property_type: USER_INPUT,
            default_value: None,
        }],
    },
    ProviderCredential {
        connection_type: "INSIGHTLY",
        credential: "api_key",
        location: HEADER,
        key_override: Some("Authorization"),
        format: Some("Basic {value}"),
        properties: &[PublishedProperty {
            key: "POD",
            location: PATH,
            property_type: USER_INPUT,
            // The pod the provider serves an account on when its catalog names no other.
            default_value: Some("na1"),
        }],
    },
    ProviderCredential {
        connection_type: "KLAVIYO",
        credential: "api_key",
        location: HEADER,
        key_override: Some("Authorization"),
        format: Some("Klaviyo-API-Key {value}"),
        properties: &[
            PublishedProperty {
                key: "revision",
                location: HEADER,
                property_type: READ_ONLY,
                default_value: Some("2024-10-15"),
            },
            PublishedProperty {
                key: BASE_ADDRESS,
                location: "",
                property_type: USER_INPUT,
                default_value: Some("https://a.klaviyo.com"),
            },
        ],
    },
];

/// A read of such a connector answers the credential its provider issues under that provider's
/// own key: the one key its credential map is keyed by, carried where the connector carries it,
/// sent under the key the provider takes it in and written into the template that provider's
/// scheme names.
#[tokio::test]
async fn a_read_answers_the_scheme_the_provider_takes_its_credential_under() {
    let router = emulator();

    for row in PROVIDER_CREDENTIALS {
        let case = row.connection_type;
        let read = describe(&router, case).await;
        assert_eq!(
            read["ConnectionType"].as_str(),
            Some(case),
            "case {case:?}: expected the answer to name the type it was asked about, got {read}"
        );
        assert_eq!(
            string_list(&read["Capabilities"], "SupportedAuthenticationTypes"),
            vec!["CUSTOM".to_string()],
            "case {case:?}: expected the credential kind the connector's own key is, got {read}"
        );

        let credentials = &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"];
        let keys: Vec<String> = credentials
            .as_object()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        assert_eq!(
            keys,
            vec![row.credential.to_string()],
            "case {case:?}: expected the one key the provider issues its credential under, got \
             {credentials}"
        );
        let credential = &credentials[row.credential];
        assert_eq!(
            credential["PropertyType"].as_str(),
            Some("SECRET"),
            "case {case:?}: expected the provider's key published as a credential, got \
             {credential}"
        );
        assert_eq!(
            credential["Required"].as_bool(),
            Some(true),
            "case {case:?}: expected a create of such a connection to state that key, got \
             {credential}"
        );
        assert_eq!(
            credential["PropertyLocation"].as_str(),
            Some(row.location),
            "case {case:?}: expected the part of the request the credential travels in, got \
             {credential}"
        );
        assert_eq!(
            credential["DisplayName"].as_str(),
            Some(row.credential),
            "case {case:?}: expected the credential published under the provider's own key, got \
             {credential}"
        );
        assert_eq!(
            credential["KeyOverride"].as_str(),
            row.key_override,
            "case {case:?}: expected the key the provider takes the credential under, got \
             {credential}"
        );
        assert_eq!(
            credential["Format"].as_str(),
            row.format,
            "case {case:?}: expected the template the value is written into, got {credential}"
        );
    }
}

/// And the declaration those descriptors are composed from names the same key, sent under the
/// same key and written into the same template — so the two members of one answer cannot
/// disagree about the credential.
#[tokio::test]
async fn the_declaration_states_the_same_scheme_as_the_descriptors() {
    let router = emulator();

    for row in PROVIDER_CREDENTIALS {
        let case = row.connection_type;
        let read = describe(&router, case).await;
        let declared = &read["ConnectorAuthenticationConfiguration"];
        assert_eq!(
            string_list(declared, "AuthenticationTypes"),
            vec!["CUSTOM".to_string()],
            "case {case:?}: expected the connector to declare the credential kind it takes, got \
             {declared}"
        );
        let parameters = declared["CustomAuthenticationProperties"]["AuthenticationParameters"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let named: Vec<&str> = parameters
            .iter()
            .filter_map(|parameter| parameter["Name"].as_str())
            .collect();
        assert_eq!(
            named,
            vec![row.credential],
            "case {case:?}: expected the declaration to name the key the map is keyed by, got \
             {declared}"
        );
        let parameter = &parameters[0];
        assert_eq!(
            parameter["PropertyLocation"].as_str(),
            Some(row.location),
            "case {case:?}: expected the declared part of the request the value travels in, got \
             {parameter}"
        );
        assert_eq!(
            parameter["KeyOverride"].as_str(),
            row.key_override,
            "case {case:?}: expected the declared key the provider takes it under, got \
             {parameter}"
        );
        assert_eq!(
            parameter["Format"].as_str(),
            row.format,
            "case {case:?}: expected the declared template the value is written into, got \
             {parameter}"
        );
    }
}

/// And the create properties the provider's API takes beside that credential are published as
/// the connector's own catalog records them: where each value travels, who supplies it, and the
/// value it carries when a create states none.
#[tokio::test]
async fn a_read_answers_the_create_properties_the_providers_api_takes() {
    let router = emulator();

    for row in PROVIDER_CREDENTIALS {
        let case = row.connection_type;
        let read = describe(&router, case).await;
        let published = &read["ConnectionProperties"];
        for property in row.properties {
            let key = property.key;
            let descriptor = &published[key];
            assert!(
                descriptor.is_object(),
                "case {case:?}: expected the create property {key} the connector publishes, got \
                 {published}"
            );
            assert_eq!(
                descriptor["PropertyType"].as_str(),
                Some(property.property_type),
                "case {case:?}: expected who supplies {key}, got {descriptor}"
            );
            assert_eq!(
                descriptor["DefaultValue"].as_str(),
                property.default_value,
                "case {case:?}: expected the value {key} carries when a create states none, got \
                 {descriptor}"
            );
            assert_eq!(
                descriptor["DisplayName"].as_str(),
                Some(match property.key {
                    // The base address is published under the label the catalog records for
                    // that key, which names what the value is rather than spelling the key.
                    BASE_ADDRESS => BASE_ADDRESS_LABEL,
                    key => key,
                }),
                "case {case:?}: expected the label {key} is published under, got {descriptor}"
            );
            // The base address of the provider's API is the address the requests go to rather
            // than a value carried in one of them, so the catalog publishes no place in the
            // request for it; every other property states where its value travels.
            if property.location.is_empty() {
                assert!(
                    descriptor["PropertyLocation"].is_null(),
                    "case {case:?}: the base address travels nowhere within a request, got \
                     {descriptor}"
                );
            } else {
                assert_eq!(
                    descriptor["PropertyLocation"].as_str(),
                    Some(property.location),
                    "case {case:?}: expected the part of the request {key} travels in, got \
                     {descriptor}"
                );
            }
        }
    }
}

/// The addresses a provider serves its API at are published as the values the base address
/// admits, so a caller picks the region or the environment its own account lives in rather than
/// writing the address itself.
#[tokio::test]
async fn a_choice_of_published_addresses_is_answered_as_the_values_it_admits() {
    let router = emulator();

    // The connector and the addresses its provider serves its API at, in the order the catalog
    // publishes them: a region of the provider's own, and an environment of the product.
    let choices: &[(&str, &[&str])] = &[
        (
            "AMPLITUDE-EXPERIMENT",
            &[
                "https://experiment.amplitude.com",
                "https://experiment.eu.amplitude.com",
            ],
        ),
        (
            "AVALARA",
            &["https://rest.avatax.com", "https://sandbox-rest.avatax.com"],
        ),
        (
            "HONEYCOMB",
            &["https://api.honeycomb.io", "https://api.eu1.honeycomb.io"],
        ),
    ];

    for (connection_type, addresses) in choices {
        let case = connection_type;
        let read = describe(&router, connection_type).await;
        let address = &read["ConnectionProperties"][BASE_ADDRESS];
        let admitted: Vec<String> = address["AllowedValues"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| value["Value"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            admitted,
            addresses
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the addresses the provider serves its API at, got {address}"
        );
        assert_eq!(
            address["DefaultValue"].as_str(),
            addresses.first().copied(),
            "case {case:?}: expected the address reached when a create states none, got {address}"
        );
        assert_eq!(
            address["Required"].as_bool(),
            Some(true),
            "case {case:?}: expected a create to state which of them it reaches, got {address}"
        );
    }
}
