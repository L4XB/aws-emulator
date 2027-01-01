// SPDX-License-Identifier: CC0-1.0

//! What a read answers for a connector the catalog publishes BY THE PROTOCOL it speaks — an
//! application reached by calling its provider's own API.
//!
//! The rule under test: such a connector is published with the catalog's own document for that
//! kind of connector, and every per-connector part of it is the connector's own recorded catalog
//! read over the shared descriptors — the credential the provider takes, published under the key
//! as the connector writes it, in the place that provider takes it and in the template the value
//! is written into; the halves of an account's own credential where the provider's API takes
//! those, under the keys a create states them under; the base address of that provider's API,
//! published under the catalog's own label for the key, with the address the connector reaches
//! when a create states none and whoever supplies it; and no FORM for the entity option, whose
//! values are the entities the provider's own API publishes rather than whatever a shared pattern
//! admits. A connector whose own catalog records no credential of its own is published with the
//! credential every connector of this kind is reached with, in the scheme an HTTP credential is
//! presented under.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: how the
//! credential key is spelled (underscored, camel-cased), the scheme the value is written into
//! (bearer, basic, the provider's own), the key the provider takes it under (the one the
//! authorization scheme names, a header the provider named itself), how many credentials the
//! provider's API takes (one, two), which credential kinds a connection may be created with
//! (a provider-issued key, an account's own credential, either of a key and an authorization),
//! and whether the catalog publishes one base address, a choice of them, one written over a value
//! a create states, or none at all.
//!
//! Every document is read back through the service's own `DescribeConnectionType` over the wire
//! and never out of the crate's own tables. The members read (`Property$KeyOverride`, `$Format`,
//! `$PropertyLocation`, `$PropertyType`, `$Required`, `$DefaultValue`, `$AllowedValues`,
//! `$DisplayName`, `$Description`, `$Validations`, `AuthConfiguration$CustomAuthenticationProperties`,
//! `$BasicAuthenticationProperties`, `$SecretArn`, `ConnectorProperty$Name`/`$KeyOverride`/`$Format`
//! and `DescribeConnectionTypeResponse$ConnectorAuthenticationConfiguration`) are the modelled ones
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

/// The key a create of such a connection states the base address of the provider's API under.
const BASE_ADDRESS: &str = "URL";

/// The label the catalog publishes that key under, and the text it publishes beside it.
const BASE_ADDRESS_LABEL: &str = "Url";
const BASE_ADDRESS_TEXT: &str = "Url to be used for connecting to the REST Connection type.";

/// The option a job names the entity it reads under.
const ENTITY_OPTION: &str = "ENTITY_NAME";

/// Where in the request such a connector carries a credential.
const HEADER: &str = "HEADER";

/// Who supplies a value, as the modelled `PropertyType` spells it.
const SECRET: &str = "SECRET";
const USER_INPUT: &str = "USER_INPUT";
const READ_ONLY: &str = "READ_ONLY";

/// One credential a provider's API takes: the key the connector's map is keyed by, the key that
/// provider takes the value under, and the template the value is written into.
struct Credential {
    key: &'static str,
    key_override: Option<&'static str>,
    format: Option<&'static str>,
}

/// One connector reached with a key its provider issued.
struct ProviderKeyed {
    /// What the row is a case of, named in every assertion it makes.
    case: &'static str,
    connection_type: &'static str,
    credentials: &'static [Credential],
}

/// The rows: a camel-cased key sent as a bearer token, two underscored ones written into other
/// schemes, a token written into the scheme its provider named after itself, a provider taking
/// TWO keys under headers of its own naming, and a connector the catalog records no credential
/// of its own for, which is published with the credential every connector of this kind is
/// reached with.
const PROVIDER_KEYED: &[ProviderKeyed] = &[
    ProviderKeyed {
        case: "a camel-cased key its provider takes as a bearer token",
        connection_type: "CHECKOUT",
        credentials: &[Credential {
            key: "apiKey",
            key_override: Some("Authorization"),
            format: Some("Bearer {value}"),
        }],
    },
    ProviderKeyed {
        case: "an access token its provider takes as a bearer token",
        connection_type: "COALESCE",
        credentials: &[Credential {
            key: "accessToken",
            key_override: Some("Authorization"),
            format: Some("Bearer {value}"),
        }],
    },
    ProviderKeyed {
        case: "an underscored key its provider takes as a bearer token",
        connection_type: "CODA",
        credentials: &[Credential {
            key: "api_key",
            key_override: Some("Authorization"),
            format: Some("Bearer {value}"),
        }],
    },
    ProviderKeyed {
        case: "a key its provider takes under the basic scheme",
        connection_type: "BITBUCKET",
        credentials: &[Credential {
            key: "api_key",
            key_override: Some("Authorization"),
            format: Some("Basic {value}"),
        }],
    },
    ProviderKeyed {
        case: "a token written into the scheme its provider named after it",
        connection_type: "DBT",
        credentials: &[Credential {
            key: "api_key",
            key_override: Some("Authorization"),
            format: Some("Token {value}"),
        }],
    },
    ProviderKeyed {
        case: "two keys, each under a header the provider named itself",
        connection_type: "COPPER",
        credentials: &[
            Credential {
                key: "apiKey",
                key_override: Some("X-PW-AccessToken"),
                format: None,
            },
            Credential {
                key: "email",
                key_override: Some("X-PW-UserEmail"),
                format: None,
            },
        ],
    },
    ProviderKeyed {
        case: "a connector the catalog records no credential of its own for",
        connection_type: "CLOSE",
        credentials: &[Credential {
            key: "api_key",
            key_override: Some("Authorization"),
            format: Some("Bearer {value}"),
        }],
    },
];

/// A read of such a connector answers every credential its provider's API takes — as the
/// descriptors a create fills in and as the declaration those are composed from, which name the
/// same keys, in the same place, under the same key and in the same template.
#[tokio::test]
async fn a_rest_application_publishes_the_credential_its_provider_takes() {
    let router = emulator();

    for row in PROVIDER_KEYED {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let authentication = &read["AuthenticationConfiguration"];
        let published = &authentication["CustomAuthenticationProperties"];
        let mut keys: Vec<String> = published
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
            "case {case:?}: expected every key the provider issues its credentials under, got \
             {published}"
        );

        for credential in row.credentials {
            let key = credential.key;
            let descriptor = &published[key];
            assert_eq!(
                descriptor["PropertyType"].as_str(),
                Some(SECRET),
                "case {case:?}: {key} is a credential, got {descriptor}"
            );
            assert_eq!(
                descriptor["Required"].as_bool(),
                Some(true),
                "case {case:?}: a connection of such a type is created with {key}, got \
                 {descriptor}"
            );
            assert_eq!(
                descriptor["PropertyLocation"].as_str(),
                Some(HEADER),
                "case {case:?}: the connector sends {key} in a request header, got {descriptor}"
            );
            assert_eq!(
                descriptor["DisplayName"].as_str(),
                Some(key),
                "case {case:?}: {key} is published as the connector writes it, got {descriptor}"
            );
            assert_eq!(
                descriptor["KeyOverride"].as_str(),
                credential.key_override,
                "case {case:?}: expected the key the provider takes {key} under, got {descriptor}"
            );
            assert_eq!(
                descriptor["Format"].as_str(),
                credential.format,
                "case {case:?}: expected the template {key} is written into, got {descriptor}"
            );
        }

        // The declaration the descriptors are composed from names the same keys the same way.
        let declared = &read["ConnectorAuthenticationConfiguration"]
            ["CustomAuthenticationProperties"]["AuthenticationParameters"];
        let parameters = declared.as_array().cloned().unwrap_or_default();
        assert_eq!(
            parameters
                .iter()
                .filter_map(|parameter| parameter["Name"].as_str())
                .collect::<Vec<&str>>(),
            row.credentials
                .iter()
                .map(|credential| credential.key)
                .collect::<Vec<&str>>(),
            "case {case:?}: the declaration names the keys the credential map is keyed by, got \
             {declared}"
        );
        for (parameter, credential) in parameters.iter().zip(row.credentials) {
            assert_eq!(
                parameter["KeyOverride"].as_str(),
                credential.key_override,
                "case {case:?}: the declaration states the key {} is sent under, got {parameter}",
                credential.key
            );
            assert_eq!(
                parameter["Format"].as_str(),
                credential.format,
                "case {case:?}: the declaration states the template {} is written into, got \
                 {parameter}",
                credential.key
            );
            assert_eq!(
                parameter["PropertyLocation"].as_str(),
                Some(HEADER),
                "case {case:?}: the declaration states where the request carries {}, got \
                 {parameter}",
                credential.key
            );
        }
    }
}

/// The halves of an account's own credential, keyed as a create states them, beside the member
/// the connector's own declaration reports each half under (`BasicAuthenticationProperties` as
/// the model declares it).
const ACCOUNT_CREDENTIAL_HALVES: &[(&str, &str)] =
    &[("USERNAME", "Username"), ("PASSWORD", "Password")];

/// A secret of the ISOLATED partition, which the form published for such a connector's stored
/// secret admits beside the partitions every published form of this document names.
const ISOLATED_PARTITION_SECRET: &str =
    "arn:aws-iso-e:secretsmanager:eu-isoe-west-1:000000000000:secret:glue";

/// A read of a connector whose provider's API takes an ACCOUNT's own user name and password
/// answers that pair under the keys a create states them under, with no credential map of a key
/// the provider never issued — and publishes the stored secret under the label and form the
/// catalog records for a connector of this kind.
#[tokio::test]
async fn a_rest_application_reached_with_an_accounts_own_credential_publishes_that_pair() {
    let router = emulator();

    // One connector read with an account's own API key pair, and one read with the user name and
    // password of the account itself.
    for connection_type in ["AMPLITUDE", "CRISP"] {
        let case = connection_type;
        let read = describe(&router, connection_type).await;
        assert_eq!(
            string_list(&read["Capabilities"], "SupportedAuthenticationTypes"),
            vec!["BASIC".to_string()],
            "case {case}: such a connector is created with an account's own credential, got {read}"
        );
        let authentication = &read["AuthenticationConfiguration"];
        assert!(
            authentication["CustomAuthenticationProperties"].is_null(),
            "case {case}: such a connector is keyed by no credential key of its own, got \
             {authentication}"
        );
        let published = &authentication["BasicAuthenticationProperties"];
        let declared =
            &read["ConnectorAuthenticationConfiguration"]["BasicAuthenticationProperties"];
        for (half, member) in ACCOUNT_CREDENTIAL_HALVES {
            let credential = &published[*half];
            assert_eq!(
                credential["DisplayName"].as_str(),
                Some(*half),
                "case {case}: such a document writes {half} as the key spells it, got {credential}"
            );
            assert_eq!(
                credential["PropertyType"].as_str(),
                Some(SECRET),
                "case {case}: {half} is a credential, got {credential}"
            );
            assert_eq!(
                credential["Required"].as_bool(),
                Some(true),
                "case {case}: a connection of such a type is created with {half}, got {credential}"
            );
            assert_eq!(
                credential["PropertyLocation"].as_str(),
                Some(HEADER),
                "case {case}: the connector sends {half} in a request header, got {credential}"
            );
            assert_eq!(
                declared[*member]["Name"].as_str(),
                Some(*half),
                "case {case}: the declaration names {half} under {member}, got {declared}"
            );
        }

        let secret = &authentication["SecretArn"];
        assert_eq!(
            secret["DisplayName"].as_str(),
            Some("AWS Secret"),
            "case {case}: expected the label the catalog records for such a connector's stored \
             secret, got {secret}"
        );
        let validation = &secret["Validations"][0];
        assert_eq!(
            validation["Description"].as_str(),
            Some("Entry must be in IAM ARN format"),
            "case {case}: expected what the published form requires of the value, got {validation}"
        );
        let patterns = string_list(validation, "Patterns");
        let published_form = Regex::new(&patterns[0]).unwrap_or_else(|error| {
            panic!("case {case}: expected a pattern, got {patterns:?} ({error})")
        });
        assert!(
            published_form
                .is_match(ISOLATED_PARTITION_SECRET)
                .unwrap_or(false),
            "case {case}: the published form must admit {ISOLATED_PARTITION_SECRET:?}, got {:?}",
            patterns[0]
        );
    }
}

/// One create property such a connector publishes beside its base address.
struct PublishedProperty {
    key: &'static str,
    property_type: &'static str,
    default_value: Option<&'static str>,
    key_override: Option<&'static str>,
}

/// One connector's base address: the addresses the catalog publishes for it, who supplies the
/// value and whether a create carries it.
struct BaseAddress {
    /// What the row is a case of, named in every assertion it makes.
    case: &'static str,
    connection_type: &'static str,
    /// The addresses the catalog publishes, the first being the value a create that states none
    /// is served with; the empty list for a connector the catalog records no address of.
    addresses: &'static [&'static str],
    property_type: &'static str,
    properties: &'static [PublishedProperty],
}

/// The rows: a choice of regional addresses, one address the service itself supplies, one
/// written over a value a create states, one published beside a header the connector states for
/// itself, and one the catalog records no address of at all.
const BASE_ADDRESSES: &[BaseAddress] = &[
    BaseAddress {
        case: "a choice of the regions the provider serves an account in",
        connection_type: "AMPLITUDE",
        addresses: &["https://amplitude.com", "https://analytics.eu.amplitude.com"],
        property_type: USER_INPUT,
        properties: &[],
    },
    BaseAddress {
        case: "another choice of regions, of a connector read with a provider-issued key",
        connection_type: "COALESCE",
        addresses: &[
            "https://app.coalescesoftware.io",
            "https://app.eu.coalescesoftware.io",
        ],
        property_type: USER_INPUT,
        properties: &[],
    },
    BaseAddress {
        case: "the one address the service itself supplies",
        connection_type: "CODA",
        addresses: &["https://coda.io/apis/v1"],
        property_type: READ_ONLY,
        properties: &[],
    },
    BaseAddress {
        case: "an address written over the subdomain a create names",
        connection_type: "CHECKOUT",
        addresses: &["https://{SUBDOMAIN}.api.checkout.com"],
        property_type: READ_ONLY,
        properties: &[PublishedProperty {
            key: "SUBDOMAIN",
            property_type: USER_INPUT,
            default_value: None,
            key_override: None,
        }],
    },
    BaseAddress {
        case: "an address published beside the application the connector reads through",
        connection_type: "COPPER",
        addresses: &["https://api.copper.com/developer_api/v1"],
        property_type: READ_ONLY,
        properties: &[PublishedProperty {
            key: "application",
            property_type: READ_ONLY,
            default_value: Some("developer_api"),
            key_override: Some("X-PW-Application"),
        }],
    },
    BaseAddress {
        case: "a connector the catalog records no address of",
        connection_type: "CLOSE",
        addresses: &[],
        property_type: USER_INPUT,
        properties: &[],
    },
];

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

/// The base address of the provider's API is published under the key a create states it under,
/// with the catalog's own label and text for that key, the address the connector reaches when a
/// create states none, the addresses it admits and the form such an address is written in.
#[tokio::test]
async fn a_rest_applications_base_address_is_published_as_its_row_records_it() {
    let router = emulator();

    for row in BASE_ADDRESSES {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let published = &read["ConnectionProperties"];
        let address = &published[BASE_ADDRESS];
        assert_eq!(
            address["DisplayName"].as_str(),
            Some(BASE_ADDRESS_LABEL),
            "case {case:?}: expected the label the catalog publishes the key under, got {address}"
        );
        assert_eq!(
            address["Description"].as_str(),
            Some(BASE_ADDRESS_TEXT),
            "case {case:?}: expected the catalog's own text for the key, got {address}"
        );
        assert_eq!(
            address["DefaultValue"].as_str(),
            row.addresses.first().copied(),
            "case {case:?}: expected the address the connector reaches when a create states none, \
             got {address}"
        );
        assert_eq!(
            admitted(address),
            match row.addresses.len() {
                0 | 1 => Vec::new(),
                _ => row
                    .addresses
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect(),
            },
            "case {case:?}: expected the addresses the provider serves its API at, got {address}"
        );
        assert_eq!(
            address["PropertyType"].as_str(),
            Some(row.property_type),
            "case {case:?}: expected who supplies the base address, got {address}"
        );
        assert_eq!(
            address["Required"].as_bool(),
            Some(true),
            "case {case:?}: every create of such a connection carries the base address, got \
             {address}"
        );
        assert_eq!(
            address["Validations"][0]["ValidationType"].as_str(),
            Some("REGEX"),
            "case {case:?}: the base address is published with the form it is written in, got \
             {address}"
        );

        for property in row.properties {
            let key = property.key;
            let descriptor = &published[key];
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
                descriptor["KeyOverride"].as_str(),
                property.key_override,
                "case {case:?}: expected the key the connector sends {key} under, got {descriptor}"
            );
            assert_eq!(
                descriptor["DisplayName"].as_str(),
                Some(key),
                "case {case:?}: {key} is published under the provider's own key, got {descriptor}"
            );
            assert!(
                descriptor["PropertyLocation"].as_str().is_some(),
                "case {case:?}: {key} states where in the request its value travels, got \
                 {descriptor}"
            );
        }
    }
}

/// A connector published by its protocol publishes NO form for the entity option, while one the
/// catalog publishes under a vendor id of its own publishes the form its entity names take.
#[tokio::test]
async fn a_rest_application_publishes_no_form_for_the_entity_option() {
    let router = emulator();

    for connection_type in ["AMPLITUDE", "CODA", "CLOSE", "COPPER"] {
        let case = connection_type;
        let read = describe(&router, connection_type).await;
        let option = &read["ConnectionOptions"][ENTITY_OPTION];
        assert_eq!(
            option["Validations"].as_array().map(Vec::len),
            Some(0),
            "case {case}: such a connector publishes the option with no check at all, got {option}"
        );
    }
    for connection_type in ["DATADOG", "ADOBEANALYTICS"] {
        let case = connection_type;
        let read = describe(&router, connection_type).await;
        let option = &read["ConnectionOptions"][ENTITY_OPTION];
        assert_eq!(
            option["Validations"][0]["ValidationType"].as_str(),
            Some("REGEX"),
            "case {case}: a connector published under its own vendor id states the form its \
             entity names take, got {option}"
        );
    }
}

/// One connector authorized through its provider's own authorization server: the credential
/// kinds a connection of it may be created with, and the address its users are sent to for an
/// authorization code.
struct AuthorizedConnector {
    /// What the row is a case of, named in every assertion it makes.
    case: &'static str,
    connection_type: &'static str,
    authentication_types: &'static [&'static str],
    authorization_code_url: Option<&'static str>,
}

/// The rows: two connectors whose providers take EITHER an authorization or a key they issued,
/// and one whose provider takes the authorization alone.
const AUTHORIZED_CONNECTORS: &[AuthorizedConnector] = &[
    AuthorizedConnector {
        case: "a provider taking either an authorization or the key it issued",
        connection_type: "BITBUCKET",
        authentication_types: &["OAUTH2", "CUSTOM"],
        authorization_code_url: Some("https://bitbucket.org/site/oauth2/authorize"),
    },
    AuthorizedConnector {
        case: "another provider taking either of the two",
        connection_type: "CONTENTFUL",
        authentication_types: &["OAUTH2", "CUSTOM"],
        authorization_code_url: Some("https://be.contentful.com/oauth/authorize"),
    },
    AuthorizedConnector {
        case: "a provider taking the authorization alone",
        connection_type: "GUSTO",
        authentication_types: &["OAUTH2"],
        authorization_code_url: None,
    },
];

/// A connector authorized through its provider's own server publishes that authorization beside
/// every other credential kind its provider's API takes — in the descriptors a create fills in
/// and in the declaration those are composed from.
#[tokio::test]
async fn a_rest_application_publishes_every_credential_kind_its_provider_takes() {
    let router = emulator();

    for row in AUTHORIZED_CONNECTORS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let expected: Vec<String> = row
            .authentication_types
            .iter()
            .map(|kind| (*kind).to_string())
            .collect();
        assert_eq!(
            string_list(&read["Capabilities"], "SupportedAuthenticationTypes"),
            expected,
            "case {case:?}: expected the credential kinds the provider's API takes, got {read}"
        );
        let declared = &read["ConnectorAuthenticationConfiguration"];
        assert_eq!(
            string_list(declared, "AuthenticationTypes"),
            expected,
            "case {case:?}: the connector declares every kind it takes, got {declared}"
        );
        let authentication = &read["AuthenticationConfiguration"];
        assert_eq!(
            admitted(&authentication["AuthenticationType"]),
            expected,
            "case {case:?}: a create may state any kind the provider takes, got {authentication}"
        );
        let takes_a_provider_issued_key = row.authentication_types.contains(&"CUSTOM");
        assert_eq!(
            authentication["CustomAuthenticationProperties"].is_object(),
            takes_a_provider_issued_key,
            "case {case:?}: the credential map is published exactly where the provider issues a \
             key, got {authentication}"
        );
        assert_eq!(
            declared["CustomAuthenticationProperties"].is_object(),
            takes_a_provider_issued_key,
            "case {case:?}: the declaration states that key exactly where the provider issues \
             one, got {declared}"
        );
        assert!(
            authentication["OAuth2Properties"].is_object(),
            "case {case:?}: such a connector publishes the exchange it is authorized by, got \
             {authentication}"
        );
        assert!(
            declared["OAuth2Properties"].is_object(),
            "case {case:?}: the declaration states that exchange, got {declared}"
        );
        if let Some(address) = row.authorization_code_url {
            let endpoint = &authentication["OAuth2Properties"]["AuthorizationCodeUrl"];
            assert_eq!(
                endpoint["DefaultValue"].as_str(),
                Some(address),
                "case {case:?}: expected the address the user is sent to for a code, got \
                 {endpoint}"
            );
            assert_eq!(
                declared["OAuth2Properties"]["AuthorizationCodeProperties"]
                    ["AuthorizationCodeUrl"]["DefaultValue"]
                    .as_str(),
                Some(address),
                "case {case:?}: the declaration states that same address, got {declared}"
            );
        }
    }
}
