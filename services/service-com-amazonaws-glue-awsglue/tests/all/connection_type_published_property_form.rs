// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the per-member detail a `DescribeConnectionType` publishes about a
//! connector's own properties: the position each is presented at, the form its value has to
//! take, the page it is documented on, the label each value it admits is published under, and
//! the case each property of a client application is due in.
//!
//! The rule under test: every descriptor of a connection type is answered from THAT
//! connector's own catalog entry — its enumerated values, each labelled by what it names, its
//! default, the position it is presented at, the page documenting it and the form its value
//! takes — and the phase, the property type and the requiredness of a member follow who
//! supplies that member's value for that connector: an address the connector publishes is
//! read by the caller in the authorization exchange, an address or a tenant key only the
//! caller knows is stated on the create (and, where no token can be obtained without it,
//! required, with the form its value takes published beside it), a property the authorization
//! exchange itself consumes is due in that exchange whoever supplies it, and a property of a
//! client application is due only of the create that authorizes through THAT application.
//!
//! The rows of each suite differ along what the rule generalises over: which connector is read
//! (two SaaS products of the same vendor, a product reached through one provider endpoint, one
//! reached through one endpoint per API version, an Amazon Web Services service), which member
//! of the answer the detail lands in (a create property, a script option, an OAuth2 endpoint,
//! a client-application property), how many values a property admits, and whether the catalog
//! records a position, a form, a page or a label for it at all.
//!
//! The members read (`Property$Order`, `$DocumentationUrl`, `$Validations`, `$Phase`,
//! `$PropertyTypes`, `$Required`, `$ConditionallyRequired`, `$AllowedValues`, `$DefaultValue`,
//! `AllowedValue$DisplayName`) are the modelled ones and the overlay's additions beside them
//! (`smithy_query(query="shape", shape="Property,AllowedValue")`, and
//! `smithy-model/LOCAL-ADDITIONS.md` for the overlay).

// The published form of an address carries the pattern the model declares for the one address
// of an OAuth2 configuration it binds, which this engine compiles.
use fancy_regex::Regex;
use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::types::CONNECTION_TYPE_VALUES;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, string_list};

/// The phase a value the caller states on the create is supplied at.
const CONNECTION_CREATION: &str = "CONNECTION_CREATION";

/// The phase a value the connector's authorization exchange itself consumes is supplied at.
const AUTHENTICATION: &str = "AUTHENTICATION";

/// The kind of validation the catalog publishes for a value that has a FORM, one of the
/// recorded `Validation$ValidationType` values.
const REGEX: &str = "REGEX";

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// One row of the create-property table: the connector, the property, and the detail its
/// catalog publishes about it.
struct PropertyRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The property read.
    property: &'static str,
    /// The position the connector's catalog presents it at, or `None` for a property the
    /// catalog records no position for — one every connector reached the same way carries.
    order: Option<i64>,
    /// Whether its value has a published form.
    has_form: bool,
    /// Whether the catalog publishes a page documenting it.
    documented: bool,
    /// The phase its value is supplied at.
    phase: &'static str,
}

/// One row per shape of published detail: the three keys one commerce product addresses a
/// realm, an organization and a site by (the realm addressing the provider's own endpoints),
/// the instance address and environment selector of another product of the same vendor, the
/// subdomain of a third, and two properties every connector reached the same way carries.
const PROPERTY_ROWS: &[PropertyRow] = &[
    PropertyRow {
        case: "the realm a commerce product's provider endpoints are addressed by",
        connection_type: "SALESFORCECOMMERCECLOUD",
        property: "SHORT_CODE",
        order: Some(1),
        has_form: true,
        documented: false,
        phase: AUTHENTICATION,
    },
    PropertyRow {
        case: "the organization of the same product",
        connection_type: "SALESFORCECOMMERCECLOUD",
        property: "ORGANIZATION_ID",
        order: Some(2),
        has_form: true,
        documented: false,
        phase: CONNECTION_CREATION,
    },
    PropertyRow {
        case: "the site of the same product",
        connection_type: "SALESFORCECOMMERCECLOUD",
        property: "SITE_ID",
        order: Some(3),
        has_form: true,
        documented: false,
        phase: CONNECTION_CREATION,
    },
    PropertyRow {
        case: "the instance address of another product of the same vendor",
        connection_type: "SALESFORCE",
        property: "INSTANCE_URL",
        order: Some(1),
        has_form: true,
        documented: true,
        phase: CONNECTION_CREATION,
    },
    PropertyRow {
        case: "the environment that product's authorization server is chosen by",
        connection_type: "SALESFORCE",
        property: "SALESFORCE_ENVIRONMENT",
        order: Some(2),
        has_form: false,
        documented: true,
        phase: AUTHENTICATION,
    },
    PropertyRow {
        case: "the subdomain of a third product of the same vendor",
        connection_type: "SALESFORCEMARKETINGCLOUD",
        property: "SUBDOMAIN",
        order: Some(1),
        has_form: false,
        documented: false,
        phase: CONNECTION_CREATION,
    },
    PropertyRow {
        case: "a property every connector reached the same way carries",
        connection_type: "SALESFORCE",
        property: "ENDPOINT",
        order: None,
        has_form: false,
        documented: false,
        phase: CONNECTION_CREATION,
    },
    PropertyRow {
        case: "the role an Amazon Web Services service is reached as",
        connection_type: "DYNAMODB",
        property: "ROLE_ARN",
        order: None,
        has_form: true,
        documented: false,
        phase: CONNECTION_CREATION,
    },
];

/// A connector's own create property is published with the position its catalog presents it
/// at, the form its value takes, the page documenting it and the phase its value is due at —
/// and a property the catalog records none of those for carries none of them.
#[tokio::test]
async fn a_connectors_own_create_property_publishes_the_detail_its_catalog_records() {
    let router = emulator();

    for row in PROPERTY_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["ConnectionProperties"][row.property];
        assert_eq!(
            descriptor.get("Name").and_then(Value::as_str),
            Some(row.property),
            "case {case:?}: {} must publish {}, got {}",
            row.connection_type,
            row.property,
            read["ConnectionProperties"]
        );
        assert_eq!(
            descriptor.get("Order").and_then(Value::as_i64),
            row.order,
            "case {case:?}: expected the position {:?}, got {descriptor}",
            row.order
        );
        assert_eq!(
            descriptor.get("Phase").and_then(Value::as_str),
            Some(row.phase),
            "case {case:?}: expected the phase {}, got {descriptor}",
            row.phase
        );
        let validations = descriptor["Validations"].as_array().unwrap_or_else(|| {
            panic!("case {case:?}: every descriptor carries its validations, got {descriptor}")
        });
        assert_eq!(
            !validations.is_empty(),
            row.has_form,
            "case {case:?}: a value with a published form carries it and one without carries \
             none, got {descriptor}"
        );
        if row.has_form {
            let form = &validations[0];
            assert_eq!(
                form["ValidationType"].as_str(),
                Some(REGEX),
                "case {case:?}: a published form is a pattern the value is matched against, \
                 got {form}"
            );
            let pattern = form["Patterns"][0].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a published form states its pattern, got {form}")
            });
            Regex::new(pattern).unwrap_or_else(|error| {
                panic!("case {case:?}: the published pattern must compile, got {pattern:?}: {error}")
            });
            assert!(
                form["Description"]
                    .as_str()
                    .is_some_and(|description| description.starts_with("Entry must be")),
                "case {case:?}: a published form says what it requires of the value, got {form}"
            );
        }
        assert_eq!(
            descriptor.get("DocumentationUrl").is_some(),
            row.documented,
            "case {case:?}: a property the catalog documents names the page and one it does \
             not names none, got {descriptor}"
        );
        if row.documented {
            let page = descriptor["DocumentationUrl"].as_str().unwrap_or_default();
            assert!(
                page.starts_with("https://"),
                "case {case:?}: a documentation page is published as an absolute address, got \
                 {page:?}"
            );
        }
    }
}

/// One row of the endpoint table: the connector, and what its catalog publishes about the
/// addresses of its provider's authorization server.
struct EndpointRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The labels the catalog publishes the token endpoints under, in order, or the empty
    /// list for a connector whose token endpoint only the caller knows.
    token_url_labels: &'static [&'static str],
    /// The labels of its authorization endpoints, under the same rule.
    authorization_url_labels: &'static [&'static str],
}

/// One row per shape of endpoint publication: a product that runs one authorization server
/// per environment, one reached through a single endpoint, one with an endpoint per version
/// of its API, and one whose token endpoint belongs to the caller's own realm.
const ENDPOINT_ROWS: &[EndpointRow] = &[
    EndpointRow {
        case: "a product that runs one authorization server per environment",
        connection_type: "SALESFORCE",
        token_url_labels: &["Production", "Sandbox"],
        authorization_url_labels: &["Production", "Sandbox"],
    },
    EndpointRow {
        case: "a product reached through a single endpoint",
        connection_type: "HUBSPOT",
        token_url_labels: &["https://api.hubapi.com/oauth/v1/token"],
        authorization_url_labels: &["https://app.hubspot.com/oauth/authorize"],
    },
    EndpointRow {
        case: "a product with one endpoint per version of its API",
        connection_type: "FACEBOOKADS",
        token_url_labels: &[
            "https://graph.facebook.com/v17.0/oauth/access_token",
            "https://graph.facebook.com/v18.0/oauth/access_token",
            "https://graph.facebook.com/v19.0/oauth/access_token",
            "https://graph.facebook.com/v20.0/oauth/access_token",
            "https://graph.facebook.com/v21.0/oauth/access_token",
        ],
        authorization_url_labels: &[
            "https://www.facebook.com/v17.0/dialog/oauth",
            "https://www.facebook.com/v18.0/dialog/oauth",
            "https://www.facebook.com/v19.0/dialog/oauth",
            "https://www.facebook.com/v20.0/dialog/oauth",
            "https://www.facebook.com/v21.0/dialog/oauth",
        ],
    },
    EndpointRow {
        case: "a product whose token endpoint belongs to the caller's own realm",
        connection_type: "SALESFORCECOMMERCECLOUD",
        token_url_labels: &[],
        authorization_url_labels: &["Production"],
    },
];

/// The labels the values of one descriptor are published under, in the order the answer
/// carries them.
fn value_labels(descriptor: &Value) -> Vec<String> {
    descriptor["AllowedValues"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value["DisplayName"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Each address of a provider's authorization server the connector publishes is answered
/// under the label the catalog publishes it under — the environment it authorizes against
/// where the product runs several, and the address itself where the catalog publishes no
/// other name — and an address the catalog publishes none of is the one the caller states,
/// required, with the form such an address takes.
#[tokio::test]
async fn a_published_provider_endpoint_names_what_it_addresses() {
    let router = emulator();

    for row in ENDPOINT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        for (key, labels) in [
            ("TokenUrl", row.token_url_labels),
            ("AuthorizationCodeUrl", row.authorization_url_labels),
        ] {
            let descriptor = &oauth2[key];
            assert_eq!(
                value_labels(descriptor),
                labels
                    .iter()
                    .map(|label| (*label).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected {key} to publish the labels {labels:?}, got {descriptor}"
            );
            if labels.is_empty() {
                // An address the catalog publishes none of is the caller's to state, so the
                // read reports it as the caller's, with the form its value takes.
                assert_eq!(
                    string_list(descriptor, "PropertyTypes"),
                    vec!["USER_INPUT".to_string()],
                    "case {case:?}: an unpublished {key} is stated by the caller, got {descriptor}"
                );
                assert_eq!(
                    descriptor["Phase"].as_str(),
                    Some(CONNECTION_CREATION),
                    "case {case:?}: an unpublished {key} is stated on the create, got {descriptor}"
                );
                assert_eq!(
                    descriptor["Validations"][0]["ValidationType"].as_str(),
                    Some(REGEX),
                    "case {case:?}: an unpublished {key} publishes the form it takes, got \
                     {descriptor}"
                );
                continue;
            }
            // An address the connector publishes is one the caller reads, in the exchange it
            // is read in, and the first of them is what a create that picks none reaches.
            assert_eq!(
                string_list(descriptor, "PropertyTypes"),
                vec!["READ_ONLY".to_string()],
                "case {case:?}: a published {key} is supplied by the service, got {descriptor}"
            );
            assert_eq!(
                descriptor["Phase"].as_str(),
                Some(AUTHENTICATION),
                "case {case:?}: a published {key} is read in the authorization exchange, got \
                 {descriptor}"
            );
            let published: Vec<String> = descriptor["AllowedValues"]
                .as_array()
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|value| value["Value"].as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                descriptor["DefaultValue"].as_str().map(str::to_string),
                published.first().cloned(),
                "case {case:?}: the default {key} is the first address published, got \
                 {descriptor}"
            );
        }
    }
}

/// A value the caller must pick between is published with what that value is and the label it
/// is rendered under: an option whose values name the API the records travel through, and one
/// whose values are the two boolean literals.
#[tokio::test]
async fn an_option_a_connector_publishes_names_each_value_it_admits() {
    let router = emulator();
    let read = describe(&router, "SALESFORCE").await;
    let options = &read["ConnectionOptions"];

    for (option, expected) in [
        ("TRANSFER_MODE", vec!["AUTOMATIC", "BULKV2", "REST_SYNC"]),
        ("ALLOW_SKIP_COMPOUND_FIELDS", vec!["true", "false"]),
        ("FAIL_ON_FIRST_ERROR", vec!["true", "false"]),
    ] {
        let descriptor = &options[option];
        let values: Vec<String> = descriptor["AllowedValues"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| value["Value"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            values,
            expected
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<String>>(),
            "case {option}: expected the values {expected:?}, got {descriptor}"
        );
        for value in descriptor["AllowedValues"].as_array().unwrap_or(&Vec::new()) {
            assert!(
                value["Description"]
                    .as_str()
                    .is_some_and(|description| !description.is_empty()),
                "case {option}: every value it admits says what it is, got {value}"
            );
            assert!(
                value["DisplayName"]
                    .as_str()
                    .is_some_and(|label| !label.is_empty()),
                "case {option}: every value it admits carries a label, got {value}"
            );
        }
        assert!(
            descriptor["DefaultValue"].as_str().is_some(),
            "case {option}: an option the connector publishes values for publishes the one it \
             takes when a job states none, got {descriptor}"
        );
        assert_eq!(
            string_list(descriptor, "DataOperationScopes"),
            vec!["READ".to_string()],
            "case {option}: an option of a connector published as read-only applies to its \
             reads, got {descriptor}"
        );
        // The values a job writes in its options map are text, whatever they spell.
        assert_eq!(
            descriptor["DataType"].as_str(),
            Some("STRING"),
            "case {option}: a script option takes a text value, got {descriptor}"
        );
    }
}

/// Two products of one vendor publish the SAME environment selector: the environments their
/// provider runs, each under its own account, with the production one as the value a create
/// that picks none takes — so a client collecting that field offers the same choice for
/// either product, and the default is one of the choices.
#[tokio::test]
async fn the_environment_selector_of_a_product_publishes_its_environments_and_default() {
    let router = emulator();

    for connection_type in ["SALESFORCE", "SALESFORCEPARDOT"] {
        let read = describe(&router, connection_type).await;
        let descriptor = &read["ConnectionProperties"]["SALESFORCE_ENVIRONMENT"];
        let admitted: Vec<(&str, &str)> = descriptor["AllowedValues"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| {
                        Some((value["Value"].as_str()?, value["DisplayName"].as_str()?))
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            admitted,
            vec![("Production", "Production"), ("Sandbox", "Sandbox")],
            "case {connection_type}: the environment selector admits the environments the \
             provider runs, got {descriptor}"
        );
        assert_eq!(
            descriptor["DefaultValue"].as_str(),
            Some("Production"),
            "case {connection_type}: a create that picks no environment reaches the production \
             one, got {descriptor}"
        );
        for value in descriptor["AllowedValues"].as_array().unwrap_or(&Vec::new()) {
            assert!(
                value["Description"]
                    .as_str()
                    .is_some_and(|description| !description.is_empty()),
                "case {connection_type}: every environment it admits says what it is, got {value}"
            );
        }
    }
}

/// Across the WHOLE catalog, a descriptor that both enumerates the values it admits and
/// publishes the value a request takes when it states none publishes a default that is one of
/// those values: a default outside its own enumeration is a descriptor no client can satisfy.
#[tokio::test]
async fn every_published_default_is_one_of_the_values_its_descriptor_admits() {
    let router = emulator();

    for connection_type in CONNECTION_TYPE_VALUES {
        let read = describe(&router, connection_type).await;
        let authentication = &read["AuthenticationConfiguration"];
        let maps = [
            &read["ConnectionProperties"],
            &read["ConnectionOptions"],
            &authentication["OAuth2Properties"],
            &authentication["BasicAuthenticationProperties"],
            &authentication["CustomAuthenticationProperties"],
        ];
        for map in maps {
            for (key, descriptor) in map.as_object().map(|map| map.iter().collect()).unwrap_or(
                Vec::<(&String, &Value)>::new(),
            ) {
                let Some(default_value) = descriptor["DefaultValue"].as_str() else {
                    continue;
                };
                let Some(admitted) = descriptor["AllowedValues"].as_array() else {
                    continue;
                };
                let values: Vec<&str> = admitted
                    .iter()
                    .filter_map(|value| value["Value"].as_str())
                    .collect();
                assert!(
                    values.contains(&default_value),
                    "case {connection_type}/{key}: the default {default_value:?} must be one of \
                     the values the descriptor admits {values:?}, got {descriptor}"
                );
            }
        }
    }
}

/// The type of a value follows WHOSE descriptor states it: a script option a connector
/// publishes takes the text a job writes into its options map, whatever its values spell,
/// while a shared descriptor of the catalog's own that admits the two boolean literals alone
/// takes a boolean.
#[tokio::test]
async fn the_type_of_a_value_is_the_one_its_own_descriptor_states() {
    let router = emulator();

    // Two connectors' own boolean-valued options, one of a SaaS product and one of an Amazon
    // Web Services service client.
    for (connection_type, option) in [
        ("SALESFORCE", "ALLOW_SKIP_COMPOUND_FIELDS"),
        ("DYNAMODB", "dynamodb.use.dataframe"),
    ] {
        let read = describe(&router, connection_type).await;
        let descriptor = &read["ConnectionOptions"][option];
        assert_eq!(
            descriptor["DataType"].as_str(),
            Some("STRING"),
            "case {connection_type}/{option}: an option a connector publishes takes the text a \
             job writes, got {descriptor}"
        );
    }

    // And the catalog's own shared descriptors, for two ways of reaching a source.
    for (connection_type, property) in [
        ("JDBC", "JDBC_ENFORCE_SSL"),
        ("MYSQL", "JDBC_ENFORCE_SSL"),
    ] {
        let read = describe(&router, connection_type).await;
        let descriptor = &read["ConnectionProperties"][property];
        assert_eq!(
            descriptor["DataType"].as_str(),
            Some("BOOLEAN"),
            "case {connection_type}/{property}: a shared descriptor admitting the boolean \
             literals alone takes a boolean, got {descriptor}"
        );
    }
}

/// A property of a client application is due only of the create that authorizes through THAT
/// application: the caller's own id and secret of the create that manages its own, the
/// reference to the one this service registered of the create that authorizes through it —
/// and each states the grant whose leg presents it beside the application it belongs to.
#[tokio::test]
async fn a_client_applications_own_property_is_due_of_the_create_that_authorizes_through_it() {
    let router = emulator();

    // Two OAuth2 connectors reached through different providers, so the condition follows the
    // client application and not the connector.
    for connection_type in ["SALESFORCE", "JIRACLOUD"] {
        let case = connection_type;
        let read = describe(&router, connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        for (key, service_managed) in [
            ("UserManagedClientApplicationClientId", false),
            ("UserManagedClientApplicationClientSecret", false),
            ("USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET", false),
            ("AWSManagedClientApplicationReference", true),
        ] {
            let descriptor = &oauth2[key];
            let conditions = descriptor["ConditionallyRequired"]
                .as_array()
                .unwrap_or_else(|| {
                    panic!("case {case}: {key} must state the case it is due in, got {descriptor}")
                });
            assert_eq!(
                conditions.len(),
                1,
                "case {case}: {key} is due in one case, got {descriptor}"
            );
            assert_eq!(
                conditions[0]["UseAWSManagedClientApplication"].as_str(),
                Some(if service_managed { "true" } else { "false" }),
                "case {case}: {key} belongs to one of the two client applications, got \
                 {descriptor}"
            );
            assert_eq!(
                conditions[0]["OAuth2GrantType"].as_str(),
                Some("AUTHORIZATION_CODE"),
                "case {case}: {key} is presented in the authorization-code leg, got {descriptor}"
            );
            assert_eq!(
                descriptor["Required"].as_bool(),
                Some(false),
                "case {case}: {key} is conditional rather than required of every create, got \
                 {descriptor}"
            );
        }
        // And a credential is published as a SECRET and as nothing else: where it may be held
        // instead of on the connection is the secret the configuration's own `SecretArn`
        // names.
        for key in [
            "USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET",
            "ACCESS_TOKEN",
            "REFRESH_TOKEN",
            "JWT_TOKEN",
        ] {
            assert_eq!(
                string_list(&oauth2[key], "PropertyTypes"),
                vec!["SECRET".to_string()],
                "case {case}: {key} is published as a credential and as nothing else, got {}",
                oauth2[key]
            );
        }
    }
}
