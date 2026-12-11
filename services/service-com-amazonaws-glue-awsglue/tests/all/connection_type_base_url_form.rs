// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the published FORM of a REST-reached connection's base URL.
//!
//! RULE under test: the value form the catalog publishes for a property is the catalog's own
//! published pattern for that property — the expression a caller compiles to validate its value
//! before creating a connection — and not an expression of this emulator's own with the same
//! intent. For the base URL of a REST-reached type that pattern is published under one key
//! (`URL`) with one `REGEX` validation, whatever the registration called its declaration and
//! however it declared it: the registration states whether the value is required, how it is
//! supplied and the label it is rendered under, and the catalog states what form the value
//! takes.
//!
//! The rows of the first suite are registrations differing in what the declaration says — the
//! name it gives the property, whether the value is required, how it is supplied and whether it
//! carries a default — so the published form is shown to be the catalog's and not the
//! declaration's. The rows of the second are the forms a base URL is and is not written in,
//! each matched against the pattern the answer itself published, so what is asserted is the
//! published form rather than a copy of it.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler.
//!
//! Members read: `DescribeConnectionType`'s `ConnectionProperties` (a `PropertiesMap` of
//! `glue#Property`, `smithy_query shape=Property`) and the `Validations` this crate's overlay
//! model declares on that shape (`smithy-model/LOCAL-ADDITIONS.md`), filled from the
//! registration's `ConnectionPropertiesConfiguration$Url`
//! (`smithy_query operation=RegisterConnectionType`).

// The published pattern carries negative lookaheads, which the `regex` crate does not support,
// so the suite compiles it with an engine that does.
use fancy_regex::Regex;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, string_list};

/// The key a create of a REST-reached connection states its base URL under, whatever the
/// registration called the declaration.
const BASE_URL_KEY: &str = "URL";

/// What the catalog publishes as the prose of that key.
const BASE_URL_DESCRIPTION: &str = "baseUrl to be used for connecting to the REST Connection \
                                    type.";

/// What the catalog publishes as the requirement the value satisfies.
const BASE_URL_VALIDATION_DESCRIPTION: &str = "Entry must be in valid url format";

/// The kind of check the catalog declares for a value that has to be written in one form.
const VALIDATION_TYPE_REGEX: &str = "REGEX";

/// The pattern the catalog publishes as the form of a base URL, written out here as the
/// recorded answer carries it: HTTPS only, no credentials in the authority, no carriage return
/// or line feed anywhere (written out or percent-encoded), a labelled host with an optional
/// top-level domain or a template placeholder, a port drawn from the ports an HTTPS endpoint is
/// served on, and separately enumerated path, query and fragment character sets.
///
/// Written in parts for reading; the published value is their concatenation.
const PUBLISHED_BASE_URL_PATTERN: &str = concat!(
    r"^https:\/\/",
    r"(?![^\n\r?#]*@)",
    r"(?!.*(?:\r|\n|%0[dD]|%0[aA]))",
    r"(?:(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?|\{[A-Za-z_][A-Za-z0-9_]*\})\.)*",
    r"(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?|\{[A-Za-z_][A-Za-z0-9_]*\})",
    r"(?:\.(?:[A-Za-z]{2,63}|[Xx][Nn]--[A-Za-z0-9-]{2,59}|\{[A-Za-z_][A-Za-z0-9_]*\}))?",
    r"(?::(?:443|8443|9443))?",
    r"(?:\/[A-Za-z0-9._~!$&'()*+,;=:@%\-\/{}]*)?",
    r"(?:\?[A-Za-z0-9._~!$&'()*+,;=:@%\/?\-{}]*)?",
    r"(?:#[A-Za-z0-9._~!$&'()*+,;=:@%\/?\-{}]*)?$",
);

/// One registration row: what the declaration of the base URL says, which the published form
/// must not depend on.
struct Declaration {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The name the type is registered under ("must be prefixed with "REST-"" —
    /// `RegisterConnectionTypeRequest$ConnectionType`).
    connection_type: &'static str,
    /// The name the declaration gives the property, which is the label it is rendered under.
    declared_name: &'static str,
    /// Whether the declaration makes the value required.
    required: bool,
    /// How the declaration says the value is supplied.
    property_type: &'static str,
    /// The value the declaration states for a connection that names none.
    default_value: Option<&'static str>,
}

/// The rows differ in every part of the declaration: the label, whether the value is required,
/// how it is supplied and whether a default is stated.
const DECLARATIONS: &[Declaration] = &[
    Declaration {
        case: "a required base URL the caller types in",
        connection_type: "REST-base-url-required",
        declared_name: "Instance URL",
        required: true,
        property_type: "USER_INPUT",
        default_value: None,
    },
    Declaration {
        case: "an optional base URL with a default and a credential-valued supply",
        connection_type: "REST-base-url-optional",
        declared_name: "endpointAddress",
        required: false,
        property_type: "SECRET_OR_USER_INPUT",
        default_value: Some("https://api.example.test/v1"),
    },
];

/// One form a base URL is written in, and whether the published pattern admits it.
struct FormRow {
    /// What the row is about, named in the assertion it makes.
    case: &'static str,
    /// The value matched against the published pattern.
    value: &'static str,
    /// Whether the form admits it.
    admitted: bool,
}

/// The forms: an endpoint reached over HTTPS with and without a port, a path, a query, a
/// fragment and a connector's own placeholders, beside the values the published guards exist
/// for — credentials in the authority, a carriage return and line feed written out and
/// percent-encoded, a port no HTTPS endpoint is served on, a host label no DNS label is, a
/// scheme that is not HTTPS, and an address carrying white space.
const FORMS: &[FormRow] = &[
    FormRow {
        case: "an endpoint reached over HTTPS",
        value: "https://orders.example.invalid",
        admitted: true,
    },
    FormRow {
        case: "an endpoint on each published port, with a path",
        value: "https://orders.example.invalid:9443/api/v2",
        admitted: true,
    },
    FormRow {
        case: "an endpoint whose host and path carry the connector's own placeholders",
        value: "https://{tenant}.orders.example.invalid/{entity}",
        admitted: true,
    },
    FormRow {
        case: "an endpoint carrying a query and a fragment",
        value: "https://orders.example.invalid/api?page=2#records",
        admitted: true,
    },
    FormRow {
        case: "an internationalised domain",
        value: "https://orders.xn--80akhbyknj4f",
        admitted: true,
    },
    FormRow {
        case: "an endpoint on a port no HTTPS endpoint is served on",
        value: "https://orders.example.invalid:8080",
        admitted: false,
    },
    FormRow {
        case: "an address carrying credentials of its own",
        value: "https://analyst:secret@orders.example.invalid",
        admitted: false,
    },
    FormRow {
        case: "an address carrying a line break",
        value: "https://orders.example.invalid/api\r\nHost: elsewhere.invalid",
        admitted: false,
    },
    FormRow {
        case: "an address carrying a percent-encoded line break",
        value: "https://orders.example.invalid/api%0d%0aHost:elsewhere.invalid",
        admitted: false,
    },
    FormRow {
        case: "a host label no DNS label is written as",
        value: "https://-orders.example.invalid",
        admitted: false,
    },
    FormRow {
        case: "an endpoint reached in the clear",
        value: "http://orders.example.invalid",
        admitted: false,
    },
    FormRow {
        case: "an address carrying a space",
        value: "https://orders example.invalid",
        admitted: false,
    },
    FormRow {
        case: "a bare host name",
        value: "orders.example.invalid",
        admitted: false,
    },
];

/// Register the type of one row, with the base URL it declares.
async fn given_registration(router: &MultiServiceRouter, row: &Declaration) {
    let mut url = json!({
        "Name": row.declared_name,
        "Required": row.required,
        "PropertyType": row.property_type,
    });
    if let Some(default_value) = row.default_value {
        url["DefaultValue"] = json!(default_value);
    }
    ok(
        router,
        "RegisterConnectionType",
        &json!({
            "ConnectionType": row.connection_type,
            "IntegrationType": "REST",
            "ConnectionProperties": { "Url": url },
            "ConnectorAuthenticationConfiguration": { "AuthenticationTypes": ["CUSTOM"] },
            "RestConfiguration": {
                "GlobalSourceConfiguration": {
                    "RequestMethod": "GET",
                    "RequestPath": "/v1",
                    "ResponseConfiguration": { "ResultPath": "$.records" },
                },
            },
        }),
    )
    .await;
}

/// The base URL descriptor a read of `connection_type` answers.
async fn base_url_descriptor(router: &MultiServiceRouter, connection_type: &str) -> Value {
    let read = ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await;
    read["ConnectionProperties"][BASE_URL_KEY].clone()
}

/// The base URL of a registered type is published with the catalog's own key, prose and value
/// form, whatever the registration declared — and the declaration is what states the label,
/// whether the value is required and how it is supplied.
#[tokio::test]
async fn the_published_base_url_form_is_the_catalogs_own_pattern() {
    let router = emulator();

    for row in DECLARATIONS {
        let case = row.case;
        given_registration(&router, row).await;
        let descriptor = base_url_descriptor(&router, row.connection_type).await;

        assert_eq!(
            descriptor.get("Name").and_then(Value::as_str),
            Some(BASE_URL_KEY),
            "case {case:?}: the base URL is published under the catalog's own key, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(BASE_URL_DESCRIPTION),
            "case {case:?}: the base URL carries the catalog's published prose, got {descriptor}"
        );
        assert_eq!(
            descriptor.get("DisplayName").and_then(Value::as_str),
            Some(row.declared_name),
            "case {case:?}: the label is the name the registration gave the property, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor.get("Required").and_then(Value::as_bool),
            Some(row.required),
            "case {case:?}: whether the value is required is what the registration declared, \
             got {descriptor}"
        );
        assert_eq!(
            descriptor.get("DefaultValue").and_then(Value::as_str),
            row.default_value,
            "case {case:?}: the default is what the registration declared, got {descriptor}"
        );

        let validations = descriptor
            .get("Validations")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            validations.len(),
            1,
            "case {case:?}: the value has one form to satisfy, got {descriptor}"
        );
        let validation = &validations[0];
        assert_eq!(
            validation.get("ValidationType").and_then(Value::as_str),
            Some(VALIDATION_TYPE_REGEX),
            "case {case:?}: the value is matched against a pattern, got {validation}"
        );
        assert_eq!(
            validation.get("Description").and_then(Value::as_str),
            Some(BASE_URL_VALIDATION_DESCRIPTION),
            "case {case:?}: the validation states what it requires of the value, got {validation}"
        );
        assert_eq!(
            string_list(validation, "Patterns"),
            vec![PUBLISHED_BASE_URL_PATTERN.to_string()],
            "case {case:?}: the published form must be the catalog's own pattern, got \
             {validation}"
        );
    }
}

/// And the pattern the answer publishes admits exactly the addresses that form is: it is read
/// off the answer and the rows are matched against it, so what is asserted is the published
/// form and not a copy of it.
#[tokio::test]
async fn the_published_base_url_form_admits_the_addresses_it_is() {
    let router = emulator();
    let row = &DECLARATIONS[0];
    given_registration(&router, row).await;
    let descriptor = base_url_descriptor(&router, row.connection_type).await;
    let published = string_list(&descriptor["Validations"][0], "Patterns")
        .first()
        .cloned()
        .unwrap_or_default();
    let pattern = Regex::new(&published).unwrap_or_else(|error| {
        panic!("the published form must be a pattern, got {published:?} ({error})")
    });

    for form in FORMS {
        let case = form.case;
        let admitted = pattern.is_match(form.value).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the published pattern must be matchable against {:?} ({error})",
                form.value
            )
        });
        assert_eq!(
            admitted,
            form.admitted,
            "case {case:?}: the published form {published:?} must {} {:?}, got {admitted}",
            if form.admitted { "admit" } else { "reject" },
            form.value
        );
    }
}
