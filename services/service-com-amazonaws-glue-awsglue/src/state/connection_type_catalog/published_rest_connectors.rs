// SPDX-License-Identifier: CC0-1.0

//! The connectors the service publishes as REST-REACHED APPLICATIONS, read by calling the
//! provider's own API.
//!
//! These are the other half of the published catalog: a connector the service ships for an
//! application that has no driver of its own, reached by CALLING the provider's API with the
//! credential that provider takes, which is the same way a connector an account REGISTERS reaches
//! its source ([`crate::state::RegisteredConnectionTypeEntry`]). The catalog publishes them
//! by the protocol they speak rather than by a vendor of their own, so a read of one answers:
//!
//! * the protocol token as its one CATEGORY, the token a REST integration is filed under
//!   ([`CATEGORY_REST`]);
//! * capabilities naming the authentication type its credentials are keyed by, the one
//!   runtime that loads its connector and the read it supports, with every capability flag
//!   published as `false`;
//! * the credential the provider takes, sent in a request HEADER — the key that provider ISSUED
//!   ([`rest_connector_credential_descriptors`]) for nearly every one of them, and the halves of
//!   an ACCOUNT's own credential for the connectors whose provider's API takes those
//!   ([`REST_CONNECTORS_TAKING_ACCOUNT_CREDENTIALS`]) — beside the secret it may be held in
//!   instead;
//! * the BASE ADDRESS of the provider's API those calls go to, under the key a create states it
//!   under ([`with_rest_connector_base_address`]), because a connector reached by calling an API
//!   has to be told where to call;
//! * the entity option a job names what it reads under, the create properties every
//!   REST-reached type carries and the placement a connection may state;
//! * the authentication its CONNECTOR declares
//!   ([`published_rest_connector_authentication`]), which is the declaration those credential
//!   descriptors are composed from — the member a read of a registered connector answers from
//!   its registration;
//!
//! and NO vendor id, no page of this service's own documentation and no per-compute-environment
//! configuration, none of which the catalog publishes for a connector of this kind.
//!
//! RECORDED catalog data, keyed by the type: WHICH connectors the service publishes this way, and
//! which credential each provider's API takes, is published by the catalog and derivable from
//! nothing else. Source: the recorded
//! connection-type walk (`glue-catalog-describe-connection-type-01` and `-02`), which reads
//! every type the catalog publishes in turn and is answered, for each of the types below, with
//! the connector catalog described above.
//!
//! INCOMPLETE per connector, deliberately: what a row records is the type's own name, and the
//! per-connector detail the catalog publishes beside the shared document — the key a provider takes
//! its credential under, the template the value is written into and the REST configuration its
//! requests and responses are interpreted by — is recorded in the connector's own profile
//! ([`PROVIDER_API_CONNECTORS`](super::provider_api_connectors::PROVIDER_API_CONNECTORS)) for the
//! connectors the corpus discloses it for, and for no other. A connector whose own published detail
//! becomes available records it as a profile of its own there rather than having one written for
//! it.

use std::collections::HashMap;

use super::*;
use crate::ops::types::{
    BasicAuthenticationProperties, ConnectorAuthorizationCodeProperties, ConnectorOAuth2Properties,
    ConnectorProperty, CustomAuthenticationProperties,
};

/// The connection types the service publishes as REST-reached applications, in the order the
/// catalog declares them. Each is a type a create may name and a type a read describes; the
/// name each is DISPLAYED under is recorded beside every other type's
/// ([`CONNECTION_TYPE_DISPLAY_NAMES`](super::CONNECTION_TYPE_DISPLAY_NAMES)).
pub const PUBLISHED_REST_CONNECTORS: &[&str] = &[
    "AMPLITUDE-EXPERIMENT",
    "ATTIO",
    "AVALARA",
    "BAMBOOHR",
    "BITBUCKET",
    "BREVO",
    "BREX",
    "BUGSNAG",
    "CALENDLY",
    "CHARGEBEE",
    "CHECKOUT",
    "CLICKUP",
    "CLOSE",
    "COALESCE",
    "CODA",
    "CONSTANTCONTACT",
    "CONTENTFUL",
    "COPPER",
    "CRISP",
    "DBT",
    "DEVREV",
    "FINCH",
    "FIREHYDRANT",
    "FIVETRAN",
    "FOLK",
    "FRONT",
    "FULLSTORY",
    "GETRESPONSE",
    "GHOST",
    "GOCARDLESS",
    "GORGIAS",
    "GRAFANA",
    "GUSTO",
    "HARNESS",
    "HEX",
    "HONEYCOMB",
    "INSIGHTLY",
    "JENKINS",
    "KAMELEOON",
    "KLAVIYO",
    "KOMMO",
    "LAUNCHDARKLY",
    "LEMON-SQUEEZY",
    "LIVECHATAI",
    "LOGROCKET",
    "MABL",
    "MAXIO",
    "MIRO",
    "MOLLIE",
    "NEWRELIC",
    "NIMBLE",
    "NUCLINO",
    "OCTOPUS",
    "OMNISEND",
    "ONTRAPORT",
    "PADDLE",
    "PAGERDUTY",
    "PERSONA",
    "PINECONE",
    "PIPELINER",
    "PORT",
    "POSTMAN",
    "REAMAZE",
    "RECURLY",
    "RHO",
    "ROLLBAR",
    "ROOTLY",
    "RUDDERSTACK",
    "SENDER",
    "SENTRY",
    "SHIPBOB",
    "SHORTCUT",
    "SMARTLOOK",
    "SONARCLOUD",
    "SQUARE",
    "STATUSPAGE",
    "STREAK",
    "TABLEAU",
    "TEAMWORK",
    "TESTRAIL",
    "TODOIST",
    "TRELLO",
    "TWENTY",
    "TYPEFORM",
    "VERCEL",
    "VONAGE",
    "VWO",
    "WEAVIATE",
    "WEBEX",
    "WEBFLOW",
    "XERO",
    "ZOHOBOOKS",
    "ZOHODESK",
    "ZOHOINVOICE",
    "ZUORA",
];

/// Whether the catalog publishes `connection_type` as a REST-reached application of the kind
/// this module records, which is what decides the shape of the document a read of it answers.
#[must_use]
pub fn is_published_rest_connector(connection_type: &str) -> bool {
    PUBLISHED_REST_CONNECTORS.contains(&connection_type)
}

/// The connectors of [`PUBLISHED_REST_CONNECTORS`] whose provider's API takes an ACCOUNT's OWN
/// user name and password rather than a key that provider issued.
///
/// RECORDED catalog data, keyed by the type, for the same reason the set of REST-reached
/// connectors is: which credential a provider's API takes is published per connector and follows
/// neither the protocol it speaks nor its name. Source: the recorded connection-type walk, whose
/// answer for each type below publishes `BASIC` as the one authentication type a connection of it
/// is created with, with the halves of an account's own credential beside it.
///
/// INCOMPLETE for the same reason every other per-connector row is: a type the corpus does not
/// disclose the credential of is published with the key its provider issues, which is what every
/// connector of this kind is reached with; a row belongs here once a recorded read shows that type
/// answering an account's own credential.
///
/// Recorded here rather than read off the connector's own row, as the authorization-server case is
/// ([`authorized_through_the_providers_server`](super::provider_api_connectors::authorized_through_the_providers_server)
/// reads that off the endpoints the row records): the halves of an account's own credential are
/// keyed by the two keys every such connection states them under
/// ([`USERNAME_PROPERTY`](super::USERNAME_PROPERTY), [`PASSWORD_PROPERTY`](super::PASSWORD_PROPERTY)),
/// so such a row records no credential key of its own — and neither does a connector the catalog
/// records nothing about at all, which is reached with the key its provider issued. An absent
/// credential key therefore cannot tell the two apart, and which of them a type is must be recorded.
pub const REST_CONNECTORS_TAKING_ACCOUNT_CREDENTIALS: &[&str] = &[
    "BAMBOOHR",
    "CHARGEBEE",
    "CRISP",
    "GORGIAS",
    "JENKINS",
    "MABL",
    "MAXIO",
    "PIPELINER",
    "REAMAZE",
    "RECURLY",
    "TEAMWORK",
    "TESTRAIL",
];

/// Whether the provider's API of `connection_type` takes an account's own user name and password;
/// see [`REST_CONNECTORS_TAKING_ACCOUNT_CREDENTIALS`]. A `const` lookup, because the catalog rows
/// of these connectors are built at compile time.
#[must_use]
pub const fn rest_connector_takes_account_credentials(connection_type: &str) -> bool {
    let mut row = 0;
    while row < REST_CONNECTORS_TAKING_ACCOUNT_CREDENTIALS.len() {
        if super::provider_api_connectors::same_name(
            REST_CONNECTORS_TAKING_ACCOUNT_CREDENTIALS[row],
            connection_type,
        ) {
            return true;
        }
        row += 1;
    }
    false
}

/// The category token such a connector is filed under: the PROTOCOL its connector speaks,
/// which is the token a REST integration an account registered is filed under too
/// (`RegisterConnectionTypeRequest$IntegrationType`), so one kind of connector is filed one
/// way however it came to be published.
pub const CATEGORY_REST: &str = "REST";

/// The categories published for a connector of this kind.
pub const REST_INTEGRATION: &[&str] = &[CATEGORY_REST];

/// Where such a connector's credential travels in the requests it makes: in a request HEADER,
/// one of the modelled `PropertyLocation` values.
const PROPERTY_LOCATION_HEADER: &str = "HEADER";

/// The key the credential map of such a connector is keyed by — the key
/// `AuthenticationConfigurationInput$CustomAuthenticationCredentials` is addressed with for
/// these types, which is what "the connector itself defines" means for a connector reached
/// with the key its provider issues.
const REST_CONNECTOR_CREDENTIAL_KEY: &str = "api_key";

/// What that credential IS, as the catalog publishes the descriptor.
const REST_CONNECTOR_CREDENTIAL_DESCRIPTION: &str =
    "The API key the provider issues for its own API, which the connector sends with every \
     request it makes.";

/// The credential such a connector is reached with, as ONE recorded descriptor: the key the
/// provider issues, published under the key AS THE CONNECTOR WRITES IT, sent in a request header
/// under the key the authorization scheme names and written into that scheme's own template.
///
/// RECORDED catalog data for the KIND of connector, like the key itself
/// ([`REST_CONNECTOR_CREDENTIAL_KEY`]): a provider that publishes no scheme of its own takes the
/// key it issued as a BEARER token, which is the scheme an HTTP credential is presented under
/// unless the provider named another — so a connector whose own row records a scheme is published
/// with that scheme instead
/// ([`PROVIDER_API_CONNECTORS`](super::provider_api_connectors::PROVIDER_API_CONNECTORS)) and no
/// row's credential is composed from this one.
///
/// Held ONCE and read by both documents a read of such a connector answers — the descriptors a
/// create fills in ([`rest_connector_credential_descriptors`]) and the declaration those are
/// composed from ([`declared_credentials`]) — so the two cannot publish one credential two ways.
const REST_CONNECTOR_CREDENTIAL: PropertySpec = super::provider_api_connectors::bearer_credential(
    REST_CONNECTOR_CREDENTIAL_KEY,
    REST_CONNECTOR_CREDENTIAL_DESCRIPTION,
);

/// The credentials a connection of such a type is created with, keyed as a create states them:
/// the key the provider issues, supplied as a secret and sent in a request header, published
/// under the key AS THE CONNECTOR WRITES IT — the connector's own name for the credential,
/// which the catalog publishes unchanged rather than as a label composed from the key's words,
/// the same way a connector whose own catalog the service records publishes its key
/// ([`provider_api_connectors`](super::provider_api_connectors)).
#[must_use]
pub fn rest_connector_credential_descriptors() -> HashMap<String, Property> {
    // The descriptor records no page of this service's own documentation, so the report names
    // none and the address a documented property would name is not read.
    property_map(vec![REST_CONNECTOR_CREDENTIAL.property("")])
}

/// `properties` with the BASE ADDRESS of the provider's API among them, under the key a create
/// states it under ([`BASE_URL_PROPERTY`](super::BASE_URL_PROPERTY)).
///
/// A connector published BY THE PROTOCOL its connector speaks is reached by CALLING that
/// provider's API, so the address those calls go to is a property of every create of such a
/// connection — the same key, the same account of the value and the same form a read of a type an
/// account REGISTERED answers it under ([`published_base_url`](super::published_base_url)). A
/// connector whose own row records that address publishes it from that row
/// ([`published_base_address`](super::published_base_address), which states the address the
/// connector reaches when a create states none and who supplies it); for one the catalog records
/// no address of, the address is the caller's to write, matched against the form such an address
/// is written in.
#[must_use]
pub fn with_rest_connector_base_address(
    mut properties: HashMap<String, Property>,
) -> HashMap<String, Property> {
    properties
        .entry(BASE_URL_PROPERTY.to_string())
        .or_insert_with(rest_connector_base_address);
    properties
}

/// The base-address descriptor such a connector publishes where its own row records no address;
/// see [`with_rest_connector_base_address`].
fn rest_connector_base_address() -> Property {
    let mut address = labelled(
        property(
            BASE_URL_PROPERTY,
            REST_CONNECTOR_BASE_URL_DESCRIPTION,
            true,
            PROPERTY_TYPE_USER_INPUT,
        ),
        REST_CONNECTOR_BASE_URL_DISPLAY_NAME,
    );
    address.validations = Some(vec![regex_validation(
        BASE_URL_PATTERN,
        URL_VALIDATION_DESCRIPTION,
    )]);
    address
}

/// The authentication the CONNECTOR of such a type declares, reported beside the credential
/// descriptors composed from it: the authentication types the provider's own API takes, and the
/// parameters of the kind it takes them under.
///
/// A connector reached with the key its provider ISSUED declares that key and the place in the
/// request it is sent in — the key its own catalog records where the service records one
/// ([`CONNECTOR_PROFILES`](super::CONNECTOR_PROFILES)), and the key every connector reached that
/// way is published with where it does not. A connector authorized through the provider's own
/// AUTHORIZATION SERVER declares that server's own exchange instead: the grant its flow obtains
/// a token by, the endpoints of the provider the exchange addresses and the credentials of the
/// client application it is called with.
#[must_use]
pub fn published_rest_connector_authentication(
    authentication_types: &[&str],
    profile: Option<&ConnectorProfile>,
) -> ConnectorAuthenticationConfiguration {
    // Each kind of credential the provider's API takes is declared, and no other: a provider
    // that takes EITHER an authorization it issues or a key it issued declares both, exactly as
    // the descriptors composed from this declaration report both
    // ([`authentication_configuration`](super::authentication_configuration)).
    let takes = |kind: &str| authentication_types.contains(&kind);
    ConnectorAuthenticationConfiguration {
        __type: Some(CONNECTOR_AUTHENTICATION_CONFIGURATION_TYPE_TAG.to_string()),
        authentication_types: authentication_types
            .iter()
            .map(|kind| (*kind).to_string())
            .collect(),
        o_auth2_properties: takes(AUTHENTICATION_TYPE_OAUTH2)
            .then(|| declared_oauth2_exchange(profile)),
        basic_authentication_properties: takes(AUTHENTICATION_TYPE_BASIC)
            .then(|| declared_account_credentials(profile)),
        custom_authentication_properties: takes(AUTHENTICATION_TYPE_CUSTOM).then(|| {
            CustomAuthenticationProperties {
                authentication_parameters: declared_credentials(profile),
            }
        }),
    }
}

/// The halves of an ACCOUNT's own credential such a connector declares: the user name and the
/// password the provider's own API takes, each a credential of the request the connector writes
/// and each carried in a request header, which is where an HTTP credential travels.
///
/// The declaration names them by the keys a create states them under
/// ([`USERNAME_PROPERTY`](super::USERNAME_PROPERTY), [`PASSWORD_PROPERTY`](super::PASSWORD_PROPERTY)),
/// so the declaration and the credential descriptors composed from it name one value — and it
/// states each half as DUE of a create exactly where the descriptors do, reading that from the
/// connector's own row ([`ConnectorProfile::basic_authentication_properties`]), so the two cannot
/// publish one credential two ways.
fn declared_account_credentials(profile: Option<&ConnectorProfile>) -> BasicAuthenticationProperties {
    let recorded = |name: &str| {
        profile.and_then(|profile| {
            profile
                .basic_authentication_properties
                .iter()
                .find(|spec| spec.name == name)
        })
    };
    let declared = |name: &str| {
        Some(ConnectorProperty {
            name: name.to_string(),
            required: recorded(name).is_none_or(|spec| spec.required),
            property_type: PROPERTY_TYPE_SECRET.to_string(),
            property_location: Some(PROPERTY_LOCATION_HEADER.to_string()),
            ..ConnectorProperty::default()
        })
    };
    BasicAuthenticationProperties {
        username: declared(USERNAME_PROPERTY),
        password: declared(PASSWORD_PROPERTY),
    }
}

/// The credential parameters such a connector declares: the keys its own catalog records, each
/// with where the request carries it, the key it is sent under and the template it is written
/// into — and, for a connector the catalog records none of its own for, the key every connector
/// reached with a provider-issued key is published with ([`REST_CONNECTOR_CREDENTIAL`], the one
/// descriptor the credential's own map is published from too).
fn declared_credentials(profile: Option<&ConnectorProfile>) -> Vec<ConnectorProperty> {
    let declared = |credential: &PropertySpec| ConnectorProperty {
        name: credential.name.to_string(),
        required: credential.required,
        property_type: PROPERTY_TYPE_SECRET.to_string(),
        property_location: credential.property_location.map(ToString::to_string),
        key_override: credential.key_override.map(ToString::to_string),
        format: credential.format.map(ToString::to_string),
        ..ConnectorProperty::default()
    };
    let recorded: Vec<ConnectorProperty> = profile
        .map(|profile| profile.credentials.iter().map(declared).collect())
        .unwrap_or_default();
    if recorded.is_empty() {
        return vec![declared(&REST_CONNECTOR_CREDENTIAL)];
    }
    recorded
}

/// The exchange a connector authorized through the provider's own authorization server declares:
/// the authorization-code grant, whose leg sends the user to that provider for a single-use code
/// and exchanges it at the provider's token endpoint, with the addresses the connector's own
/// catalog records for both endpoints, the credentials of the client application the exchange is
/// called with, and the access its token is asked for.
fn declared_oauth2_exchange(profile: Option<&ConnectorProfile>) -> ConnectorOAuth2Properties {
    let address = |published: &[PublishedValue]| {
        published
            .first()
            .map(|published| published.value.to_string())
    };
    ConnectorOAuth2Properties {
        o_auth2_grant_type: OAUTH2_GRANT_AUTHORIZATION_CODE.to_string(),
        client_credentials_properties: None,
        jwt_bearer_properties: None,
        authorization_code_properties: Some(ConnectorAuthorizationCodeProperties {
            authorization_code_url: Some(ConnectorProperty {
                name: AUTHORIZATION_CODE_URL_PARAMETER.to_string(),
                required: true,
                default_value: profile.and_then(|profile| address(profile.authorization_code_urls)),
                property_type: PROPERTY_TYPE_USER_INPUT.to_string(),
                ..ConnectorProperty::default()
            }),
            token_url: Some(ConnectorProperty {
                name: TOKEN_URL_PARAMETER.to_string(),
                required: true,
                default_value: profile.and_then(|profile| address(profile.token_urls)),
                property_type: PROPERTY_TYPE_USER_INPUT.to_string(),
                ..ConnectorProperty::default()
            }),
            authorization_code: Some(ConnectorProperty {
                name: AUTHORIZATION_CODE_PARAMETER.to_string(),
                required: true,
                property_type: PROPERTY_TYPE_USER_INPUT.to_string(),
                ..ConnectorProperty::default()
            }),
            redirect_uri: None,
            request_method: Some(TOKEN_EXCHANGE_METHOD.to_string()),
            content_type: Some(TOKEN_EXCHANGE_CONTENT_TYPE.to_string()),
            client_id: Some(ConnectorProperty {
                name: CLIENT_ID_PARAMETER.to_string(),
                required: true,
                property_type: PROPERTY_TYPE_USER_INPUT.to_string(),
                ..ConnectorProperty::default()
            }),
            client_secret: Some(ConnectorProperty {
                name: CLIENT_SECRET_PARAMETER.to_string(),
                required: true,
                property_type: PROPERTY_TYPE_SECRET.to_string(),
                ..ConnectorProperty::default()
            }),
            scope: Some(ConnectorProperty {
                name: SCOPE_PARAMETER.to_string(),
                required: false,
                default_value: profile
                    .and_then(|profile| profile.scope)
                    .map(ToString::to_string),
                property_type: PROPERTY_TYPE_READ_ONLY.to_string(),
                ..ConnectorProperty::default()
            }),
            prompt: None,
            token_url_parameters: None,
        }),
    }
}

/// The parameter such a declaration names the endpoint the USER is sent to under, which is the
/// member of the OAuth2 configuration the descriptor composed from it is reported under.
const AUTHORIZATION_CODE_URL_PARAMETER: &str = "AuthorizationCodeUrl";

/// The parameter it names the provider's token endpoint under; see
/// [`AUTHORIZATION_CODE_URL_PARAMETER`].
const TOKEN_URL_PARAMETER: &str = "TokenUrl";

/// The parameter it names the single-use code under; see [`AUTHORIZATION_CODE_URL_PARAMETER`].
const AUTHORIZATION_CODE_PARAMETER: &str = "AuthorizationCode";

/// The parameter it names the client application's identifier under; see
/// [`AUTHORIZATION_CODE_URL_PARAMETER`].
const CLIENT_ID_PARAMETER: &str = "CLIENT_ID";

/// The parameter it names that application's credential under; see
/// [`AUTHORIZATION_CODE_URL_PARAMETER`].
const CLIENT_SECRET_PARAMETER: &str = "CLIENT_SECRET";

/// The parameter it names the access the token is asked for under; see
/// [`AUTHORIZATION_CODE_URL_PARAMETER`].
const SCOPE_PARAMETER: &str = "Scope";

/// The method the exchange posts the code to the provider's token endpoint with.
const TOKEN_EXCHANGE_METHOD: &str = "POST";

/// The media type that exchange posts its parameters as, which is the one an OAuth2 token
/// endpoint takes them in.
const TOKEN_EXCHANGE_CONTENT_TYPE: &str = "application/x-www-form-urlencoded";
