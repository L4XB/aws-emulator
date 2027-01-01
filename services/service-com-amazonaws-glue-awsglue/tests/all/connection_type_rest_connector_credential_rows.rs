// SPDX-License-Identifier: CC0-1.0

//! What a read answers for a connector the catalog publishes as a REST-reached application whose
//! own published catalog the service records.
//!
//! The rule under test: a read of a connection type answers the authentication THAT CONNECTOR'S
//! provider takes and the create properties its own catalog records, over the shared descriptors
//! of the way its source is reached — so a connector whose provider's API takes a key it issued
//! answers that key, under the key the provider takes it in and in the template the value is
//! written into, and one whose provider's API takes an ACCOUNT's own user name and password is
//! published as created with those, with the halves of that credential, rather than as one
//! reached with a key the provider never issued.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: how many
//! credentials the provider's API takes (one, two), how the key is spelled (underscored,
//! camel-cased, hyphenated), the key the provider takes it under (the one the bearer scheme
//! names, the descriptor's own name, none at all), whether a template wraps the value, where in
//! the request a create's own value travels (a header, the query, a path segment), whether the
//! catalog publishes one base address or a choice of them, and whether a published property
//! admits a closed set of values.
//!
//! The document is read back through the service's own read and never out of the crate's own
//! tables. The members read (`Property$KeyOverride`, `$Format`, `$PropertyLocation`,
//! `$PropertyType`, `$Required`, `$DefaultValue`, `$AllowedValues`, `$DisplayName`,
//! `$Validations`, `AuthConfiguration$CustomAuthenticationProperties`,
//! `$BasicAuthenticationProperties`, `$SecretArn`,
//! `DescribeConnectionTypeResponse$ConnectorAuthenticationConfiguration`) are the modelled ones
//! and the overlay's additions beside them
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy-model/LOCAL-ADDITIONS.md` for the overlay).

use fancy_regex::Regex;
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

/// One credential a provider's API takes: the key the connector's map is keyed by, the key that
/// provider takes the value under where the catalog records one, and the template the value is
/// written into where it records one.
struct PublishedCredential {
    key: &'static str,
    key_override: Option<&'static str>,
    format: Option<&'static str>,
}

/// One create property the connector publishes: the key a create states it under, where in the
/// request the connector carries the value, the key the connector sends it under where the
/// catalog records one, and the values the property admits — the empty list for one admitting any
/// value.
struct PublishedProperty {
    key: &'static str,
    location: &'static str,
    key_override: Option<&'static str>,
    allowed_values: &'static [&'static str],
}

/// One connector whose provider's API takes a key that provider issued.
struct ProviderKeyedConnector {
    connection_type: &'static str,
    credentials: &'static [PublishedCredential],
    properties: &'static [PublishedProperty],
    /// The addresses the base address admits: one for a provider serving its API at a single
    /// address, several for one serving a region or an environment of its own.
    addresses: &'static [&'static str],
}

/// One connector whose provider's API takes an ACCOUNT's own user name and password.
struct AccountCredentialedConnector {
    connection_type: &'static str,
    properties: &'static [PublishedProperty],
    addresses: &'static [&'static str],
}

/// The connectors read with the key their provider issues, one per way such a key is taken and
/// per shape of create property published beside it.
const PROVIDER_KEYED_CONNECTORS: &[ProviderKeyedConnector] = &[
    ProviderKeyedConnector {
        connection_type: "ONTRAPORT",
        credentials: &[
            PublishedCredential {
                key: "Api-Appid",
                key_override: None,
                format: None,
            },
            PublishedCredential {
                key: "Api-Key",
                key_override: None,
                format: None,
            },
        ],
        properties: &[],
        addresses: &["https://api.ontraport.com/1"],
    },
    ProviderKeyedConnector {
        connection_type: "PERSONA",
        credentials: &[PublishedCredential {
            key: "api_key",
            key_override: Some("Authorization"),
            format: Some("Bearer {value}"),
        }],
        properties: &[
            PublishedProperty {
                key: "Key-Inflection",
                location: "HEADER",
                key_override: None,
                allowed_values: &["camel", "kebab", "snake"],
            },
            PublishedProperty {
                key: "Persona-Version",
                location: "HEADER",
                key_override: None,
                allowed_values: &[],
            },
        ],
        addresses: &["https://api.withpersona.com"],
    },
    ProviderKeyedConnector {
        connection_type: "ROOTLY",
        credentials: &[PublishedCredential {
            key: "api_key",
            key_override: Some("Authorization"),
            format: Some("Bearer {value}"),
        }],
        properties: &[PublishedProperty {
            key: "Content-Type",
            location: "HEADER",
            key_override: None,
            allowed_values: &[],
        }],
        addresses: &["https://api.rootly.com"],
    },
    ProviderKeyedConnector {
        connection_type: "SENTRY",
        credentials: &[PublishedCredential {
            key: "auth_token",
            key_override: Some("Authorization"),
            format: Some("Bearer {value}"),
        }],
        properties: &[],
        addresses: &["https://sentry.io", "https://de.sentry.io"],
    },
    ProviderKeyedConnector {
        connection_type: "SHORTCUT",
        credentials: &[PublishedCredential {
            key: "Shortcut-Token",
            key_override: Some("Shortcut-Token"),
            format: None,
        }],
        properties: &[],
        addresses: &["https://api.app.shortcut.com/api/v3"],
    },
    ProviderKeyedConnector {
        connection_type: "SMARTLOOK",
        credentials: &[PublishedCredential {
            key: "apiToken",
            key_override: Some("Authorization"),
            format: Some("Bearer {value}"),
        }],
        properties: &[],
        addresses: &["https://api.smartlook.cloud"],
    },
];

/// The connectors whose provider's API takes an account's own credential, one per way such a
/// connector addresses the account whose records it reads: in the query of the request, through a
/// segment of the address, and over the subdomain its host is published under.
const ACCOUNT_CREDENTIALED_CONNECTORS: &[AccountCredentialedConnector] = &[
    AccountCredentialedConnector {
        connection_type: "MABL",
        properties: &[PublishedProperty {
            key: "workspace_id",
            location: "QUERY_PARAM",
            key_override: Some("workspace_id"),
            allowed_values: &[],
        }],
        addresses: &["https://api.mabl.com"],
    },
    AccountCredentialedConnector {
        connection_type: "PIPELINER",
        properties: &[
            PublishedProperty {
                key: "SPACE_ID",
                location: "PATH",
                key_override: None,
                allowed_values: &[],
            },
            PublishedProperty {
                key: "INSTANCE_HOST",
                location: "PATH",
                key_override: None,
                allowed_values: &[],
            },
        ],
        addresses: &["https://{INSTANCE_HOST}"],
    },
    AccountCredentialedConnector {
        connection_type: "REAMAZE",
        properties: &[
            PublishedProperty {
                key: "accept",
                location: "HEADER",
                key_override: None,
                allowed_values: &[],
            },
            PublishedProperty {
                key: "SUBDOMAIN",
                location: "PATH",
                key_override: None,
                allowed_values: &[],
            },
        ],
        addresses: &["https://{SUBDOMAIN}.reamaze.io/api/v1"],
    },
];

/// The key a create of a REST-reached connection states the base address of the provider's API
/// under.
const BASE_ADDRESS: &str = "URL";

/// The halves of an account's own credential, keyed as a create states them, beside the member
/// the connector's own DECLARATION of that half is reported under (`BasicAuthenticationProperties`
/// as the model declares it).
const ACCOUNT_CREDENTIAL_HALVES: &[(&str, &str)] = &[("USERNAME", "Username"), ("PASSWORD", "Password")];

/// The label the catalog publishes the stored secret of such a connector under.
const STORED_SECRET_LABEL: &str = "AWS Secret";

/// What the form published for that secret requires of the value.
const STORED_SECRET_FORM: &str = "Entry must be in IAM ARN format";

/// A secret of the ISOLATED partition, which the form published for such a connector's secret
/// admits beside the partitions every published form of this document names.
const ISOLATED_PARTITION_SECRET: &str =
    "arn:aws-iso-e:secretsmanager:eu-isoe-west-1:000000000000:secret:glue";

/// The values a property admits, as the answered descriptor lists them.
fn admitted(descriptor: &Value) -> Vec<String> {
    descriptor["AllowedValues"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value["Value"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// What a read answers for each create property the row records, and for the base address of the
/// provider's API.
fn assert_published_properties(
    case: &str,
    read: &Value,
    properties: &[PublishedProperty],
    addresses: &[&str],
) {
    let published = &read["ConnectionProperties"];
    for property in properties {
        let key = property.key;
        let descriptor = &published[key];
        assert!(
            descriptor.is_object(),
            "case {case}: expected the create property {key} the connector publishes, got \
             {published}"
        );
        assert_eq!(
            descriptor["PropertyLocation"].as_str(),
            Some(property.location),
            "case {case}: expected {key} carried in the {} of the connector's request, got \
             {descriptor}",
            property.location
        );
        assert_eq!(
            descriptor["Required"].as_bool(),
            Some(true),
            "case {case}: a create of such a connection states {key}, got {descriptor}"
        );
        assert_eq!(
            descriptor["DisplayName"].as_str(),
            Some(key),
            "case {case}: {key} is published under the provider's own key, got {descriptor}"
        );
        assert_eq!(
            descriptor["KeyOverride"].as_str(),
            property.key_override,
            "case {case}: expected the key the connector sends {key} under, got {descriptor}"
        );
        assert_eq!(
            admitted(descriptor),
            property
                .allowed_values
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<String>>(),
            "case {case}: expected the values {key} admits, got {descriptor}"
        );
    }

    let address = &published[BASE_ADDRESS];
    assert_eq!(
        address["DefaultValue"].as_str(),
        addresses.first().copied(),
        "case {case}: expected the address the connector reaches when a create states none, got \
         {address}"
    );
    let expected: Vec<String> = match addresses.len() {
        0 | 1 => Vec::new(),
        _ => addresses.iter().map(|value| (*value).to_string()).collect(),
    };
    assert_eq!(
        admitted(address),
        expected,
        "case {case}: expected the addresses the provider serves its API at, got {address}"
    );
    // An address the provider serves its API at and no account overrides is one the SERVICE
    // supplies and every create of such a connection carries; an address the caller PICKS from a
    // choice of them, or one written over a value the create states, is the caller's to supply.
    let written_over_a_create_property = addresses.iter().any(|address| address.contains('{'));
    let supplied_by_the_service = addresses.len() == 1 && !written_over_a_create_property;
    assert_eq!(
        address["PropertyType"].as_str(),
        Some(if supplied_by_the_service {
            "READ_ONLY"
        } else {
            "USER_INPUT"
        }),
        "case {case}: expected who supplies the base address, got {address}"
    );
    assert_eq!(
        address["Required"].as_bool(),
        Some(supplied_by_the_service || addresses.len() > 1),
        "case {case}: a create carries the base address unless the connector writes it over a \
         value of its own, got {address}"
    );
    assert_eq!(
        address["Validations"][0]["ValidationType"].as_str(),
        Some("REGEX"),
        "case {case}: the base address is published with the form such an address is written in, \
         got {address}"
    );
}

/// The stored secret such a connector's credentials may be held in instead: published under the
/// label the catalog records for that kind of connector, with the form it records beside it,
/// which admits the isolated partition such a connector's form names.
fn assert_stored_secret(case: &str, read: &Value) {
    let secret = &read["AuthenticationConfiguration"]["SecretArn"];
    assert_eq!(
        secret["DisplayName"].as_str(),
        Some(STORED_SECRET_LABEL),
        "case {case}: expected the label {STORED_SECRET_LABEL:?}, got {secret}"
    );
    let validation = &secret["Validations"][0];
    assert_eq!(
        validation["Description"].as_str(),
        Some(STORED_SECRET_FORM),
        "case {case}: expected the form stated as {STORED_SECRET_FORM:?}, got {validation}"
    );
    let patterns = string_list(validation, "Patterns");
    let published = Regex::new(&patterns[0]).unwrap_or_else(|error| {
        panic!("case {case}: expected a pattern, got {patterns:?} ({error})")
    });
    assert!(
        published.is_match(ISOLATED_PARTITION_SECRET).unwrap_or(false),
        "case {case}: the published form must admit {ISOLATED_PARTITION_SECRET:?}, got {:?}",
        patterns[0]
    );
}

/// A read of a connector reached with the key its provider issues answers that key: every
/// credential the provider's API takes, each published as a credential sent in a request header
/// under the provider's own key, with the key the provider takes it in and the template the value
/// is written into — and the declaration those descriptors are composed from names the same keys
/// the same way.
#[tokio::test]
async fn a_read_of_a_provider_keyed_connector_answers_every_credential_its_api_takes() {
    let router = emulator();

    for row in PROVIDER_KEYED_CONNECTORS {
        let case = row.connection_type;
        let read = describe(&router, case).await;
        assert_eq!(
            read["ConnectionType"].as_str(),
            Some(case),
            "case {case}: the answer names the type it was asked about, got {read}"
        );
        assert_eq!(
            string_list(&read["Capabilities"], "SupportedAuthenticationTypes"),
            vec!["CUSTOM".to_string()],
            "case {case}: such a connector is reached with the credential its own connector \
             defines the keys of, got {read}"
        );

        let authentication = &read["AuthenticationConfiguration"];
        let credentials = &authentication["CustomAuthenticationProperties"];
        let mut keys: Vec<String> = credentials
            .as_object()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        keys.sort();
        let mut expected: Vec<String> = row
            .credentials
            .iter()
            .map(|credential| credential.key.to_string())
            .collect();
        expected.sort();
        assert_eq!(
            keys, expected,
            "case {case}: expected every key the provider issues its credentials under, got \
             {credentials}"
        );

        for published in row.credentials {
            let key = published.key;
            let credential = &credentials[key];
            assert_eq!(
                credential["PropertyType"].as_str(),
                Some("SECRET"),
                "case {case}: {key} is a credential, got {credential}"
            );
            assert_eq!(
                credential["Required"].as_bool(),
                Some(true),
                "case {case}: a connection of such a type is created with {key}, got {credential}"
            );
            assert_eq!(
                credential["PropertyLocation"].as_str(),
                Some("HEADER"),
                "case {case}: the connector sends {key} in a request header, got {credential}"
            );
            assert_eq!(
                credential["DisplayName"].as_str(),
                Some(key),
                "case {case}: {key} is published under the provider's own key, got {credential}"
            );
            assert_eq!(
                credential["KeyOverride"].as_str(),
                published.key_override,
                "case {case}: expected the key the provider takes {key} under, got {credential}"
            );
            assert_eq!(
                credential["Format"].as_str(),
                published.format,
                "case {case}: expected the template {key} is written into, got {credential}"
            );
        }

        // The declaration the descriptors are composed from names the same keys, in the same
        // place, under the same key and template.
        let declared = &read["ConnectorAuthenticationConfiguration"];
        assert_eq!(
            string_list(declared, "AuthenticationTypes"),
            vec!["CUSTOM".to_string()],
            "case {case}: the connector declares the credential kind it takes, got {declared}"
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
            row.credentials
                .iter()
                .map(|credential| credential.key)
                .collect::<Vec<&str>>(),
            "case {case}: the declaration names the keys the credential map is keyed by, got \
             {declared}"
        );
        for (parameter, published) in parameters.iter().zip(row.credentials) {
            assert_eq!(
                parameter["KeyOverride"].as_str(),
                published.key_override,
                "case {case}: the declaration states the key the provider takes {} under, got \
                 {parameter}",
                published.key
            );
            assert_eq!(
                parameter["Format"].as_str(),
                published.format,
                "case {case}: the declaration states the template {} is written into, got \
                 {parameter}",
                published.key
            );
        }

        assert_published_properties(case, &read, row.properties, row.addresses);
        assert_stored_secret(case, &read);
        assert!(
            authentication["BasicAuthenticationProperties"].is_null(),
            "case {case}: a connector reached with a provider-issued key takes no account's own \
             credential, got {authentication}"
        );
    }
}

/// A read of a connector whose provider's API takes an account's own user name and password
/// answers THAT authentication: the one type a connection of it is created with, the halves of
/// that credential, and the create properties the connector's own catalog records — and no
/// credential map of a key the provider never issued.
#[tokio::test]
async fn a_read_of_an_account_credentialed_connector_answers_the_accounts_own_credential() {
    let router = emulator();

    for row in ACCOUNT_CREDENTIALED_CONNECTORS {
        let case = row.connection_type;
        let read = describe(&router, case).await;
        assert_eq!(
            string_list(&read["Capabilities"], "SupportedAuthenticationTypes"),
            vec!["BASIC".to_string()],
            "case {case}: such a connector is created with an account's own credential, got {read}"
        );

        let authentication = &read["AuthenticationConfiguration"];
        let kind = &authentication["AuthenticationType"];
        assert_eq!(
            admitted(kind),
            vec!["BASIC".to_string()],
            "case {case}: the one authentication type a create may state, got {kind}"
        );
        let admitted_value = &kind["AllowedValues"][0];
        assert_eq!(
            admitted_value["DisplayName"].as_str(),
            Some("BASIC"),
            "case {case}: such a document writes the mechanism as the value spells it, got \
             {admitted_value}"
        );
        assert_eq!(
            admitted_value["Description"].as_str(),
            Some("BASIC Authentication"),
            "case {case}: expected what the admitted type is, got {admitted_value}"
        );
        assert_eq!(
            kind["DefaultValue"].as_str(),
            Some("BASIC"),
            "case {case}: a type published with one authentication type is created with it, got \
             {kind}"
        );

        let credentials = &authentication["BasicAuthenticationProperties"];
        for (half, _) in ACCOUNT_CREDENTIAL_HALVES {
            let credential = &credentials[*half];
            assert_eq!(
                credential["PropertyType"].as_str(),
                Some("SECRET"),
                "case {case}: {half} is a credential, got {credential}"
            );
            assert_eq!(
                credential["PropertyLocation"].as_str(),
                Some("HEADER"),
                "case {case}: the connector sends {half} in a request header, got {credential}"
            );
            assert_eq!(
                credential["Required"].as_bool(),
                Some(true),
                "case {case}: a connection of such a type is created with {half}, got {credential}"
            );
            assert_eq!(
                credential["DisplayName"].as_str(),
                Some(*half),
                "case {case}: such a document writes {half} as the key spells it, got {credential}"
            );
        }
        assert!(
            authentication["CustomAuthenticationProperties"].is_null(),
            "case {case}: such a connector is keyed by no credential key of its own, got \
             {authentication}"
        );

        // The declaration the descriptors are composed from names the same halves.
        let declared = &read["ConnectorAuthenticationConfiguration"];
        assert_eq!(
            string_list(declared, "AuthenticationTypes"),
            vec!["BASIC".to_string()],
            "case {case}: the connector declares the credential kind it takes, got {declared}"
        );
        let declaration = &declared["BasicAuthenticationProperties"];
        for (half, member) in ACCOUNT_CREDENTIAL_HALVES {
            assert_eq!(
                declaration[*member]["Name"].as_str(),
                Some(*half),
                "case {case}: the declaration names {half} under {member}, got {declaration}"
            );
        }

        assert_published_properties(case, &read, row.properties, row.addresses);
        assert_stored_secret(case, &read);
    }
}
