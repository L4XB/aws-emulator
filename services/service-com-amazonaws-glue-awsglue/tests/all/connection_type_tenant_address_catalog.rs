// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the create property a connector's own published addresses are
//! ADDRESSED BY.
//!
//! The rule under test: a create property whose key one of the endpoints of the provider's own
//! AUTHORIZATION SERVER writes as one LABEL of that provider's host names the TENANT the server
//! authorizes that account of, so the exchange is addressed by it: its value is read when the
//! user is sent to that server rather than when the connection is created (`Phase` is the
//! authentication phase), and what it admits is what one label of a host admits (the published
//! `Validations` are that form). A key those endpoints write as a whole address, or as a segment
//! of a request's path, or do not write at all — including one only the address of the API the
//! connector CALLS is written over — is the connection's own and stays at the create's phase with
//! whatever form its own row records.
//!
//! The rows differ along what the rule generalises over: the shape of the key (a subdomain, a
//! whole instance address, a tenant written into a path), which of the connector's published
//! addresses names it (an authorization endpoint, a token endpoint, the base address of the API
//! it calls), and whether it is named at all.
//!
//! The members read are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,Validation")`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// The phase a value the authorization exchange itself consumes is published at.
const AUTHENTICATION: &str = "AUTHENTICATION";

/// The phase a value the connection carries from its creation is published at.
const CONNECTION_CREATION: &str = "CONNECTION_CREATION";

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// One row of the tenant-key table: the connector read, the create property read from its
/// answer, whether the connector's own published addresses write that key as a label of the
/// provider's host, and the phase the key is published at.
struct TenantRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The create property read.
    property: &'static str,
    /// Whether the connector's published addresses write that key as one label of its host.
    addresses_a_tenant: bool,
    /// The phase the key's value is published as due at.
    phase: &'static str,
}

/// One row per shape of key: a subdomain an authorization endpoint is addressed on, a subdomain
/// the address of the tenant's instance is addressed on, a subdomain no published address names,
/// a whole instance address, and a tenant key written into the path of a request.
const TENANT_ROWS: &[TenantRow] = &[
    TenantRow {
        case: "a subdomain the provider's own endpoints are addressed on",
        connection_type: "ZENDESK",
        property: "SUBDOMAIN",
        addresses_a_tenant: true,
        phase: AUTHENTICATION,
    },
    TenantRow {
        case: "a subdomain a second provider's endpoints are addressed on",
        connection_type: "SALESFORCEMARKETINGCLOUD",
        property: "SUBDOMAIN",
        addresses_a_tenant: true,
        phase: AUTHENTICATION,
    },
    TenantRow {
        case: "a subdomain only the address of the tenant's own instance is written over",
        connection_type: "SERVICENOW",
        property: "SUBDOMAIN",
        addresses_a_tenant: true,
        phase: AUTHENTICATION,
    },
    TenantRow {
        case: "a subdomain written under the provider's own key for it",
        connection_type: "OKTA",
        property: "yourOktaSubdomain",
        addresses_a_tenant: true,
        phase: AUTHENTICATION,
    },
    TenantRow {
        case: "a subdomain no published address of the connector names",
        connection_type: "FRESHDESK",
        property: "SUBDOMAIN",
        addresses_a_tenant: false,
        phase: CONNECTION_CREATION,
    },
    TenantRow {
        case: "the whole address an instance is reached at, which an endpoint is written over",
        connection_type: "SERVICENOW",
        property: "INSTANCE_URL",
        addresses_a_tenant: false,
        phase: CONNECTION_CREATION,
    },
    TenantRow {
        case: "an address no endpoint of the provider is written over",
        connection_type: "SALESFORCE",
        property: "INSTANCE_URL",
        addresses_a_tenant: false,
        phase: CONNECTION_CREATION,
    },
    TenantRow {
        // Written into the PATH of the endpoints rather than as a label of their host, so no
        // form of a label is published for it; the phase is the one its own row records.
        case: "a tenant written into the path of the provider's own endpoints",
        connection_type: "MICROSOFTTEAMS",
        property: "TENANT_ID",
        addresses_a_tenant: false,
        phase: AUTHENTICATION,
    },
    TenantRow {
        // Only the base address of the API this connector CALLS is written over the subdomain:
        // no authorization server is addressed by it, so the key is the connection's own.
        case: "a subdomain only the address of the API the connector calls is written over",
        connection_type: "HEX",
        property: "SUBDOMAIN",
        addresses_a_tenant: false,
        phase: CONNECTION_CREATION,
    },
    TenantRow {
        // The same, for a connector whose row records no phase of its own: the key is still the
        // connection's, because the credential it is reached with is one the provider ISSUED and
        // no exchange of an authorization server is addressed on the account's subdomain.
        case: "a subdomain of a connector reached with a key its provider issued",
        connection_type: "CHECKOUT",
        property: "SUBDOMAIN",
        addresses_a_tenant: false,
        phase: CONNECTION_CREATION,
    },
    TenantRow {
        // And for a connector called with an ACCOUNT's own user name and password, which no
        // authorization server issues either.
        case: "a subdomain of a connector called with an account's own credentials",
        connection_type: "CHARGEBEE",
        property: "SUBDOMAIN",
        addresses_a_tenant: false,
        phase: CONNECTION_CREATION,
    },
    TenantRow {
        case: "a subdomain of a second connector called with those credentials",
        connection_type: "TESTRAIL",
        property: "SUBDOMAIN",
        addresses_a_tenant: false,
        phase: CONNECTION_CREATION,
    },
];

/// The descriptor a read publishes for one create property, which must be published at all.
fn create_property<'a>(read: &'a Value, property: &str, case: &str) -> &'a Value {
    read["ConnectionProperties"]
        .get(property)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the read must publish {property}, got {}",
                read["ConnectionProperties"]
            )
        })
}

/// A create property the connector's own published addresses write as a label of the provider's
/// host is published at the authentication phase and with the form one label of a host takes;
/// every other key stays at the create's phase.
#[tokio::test]
async fn a_tenant_the_providers_endpoints_are_addressed_on_is_due_at_the_authentication_phase() {
    let router = emulator();

    for row in TENANT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = create_property(&read, row.property, case);
        assert_eq!(
            descriptor.get("Phase").and_then(Value::as_str),
            Some(row.phase),
            "case {case:?}: expected the phase {}, got {descriptor}",
            row.phase
        );
        let published: Vec<&str> = descriptor["Validations"]
            .as_array()
            .map(|forms| {
                forms
                    .iter()
                    .filter_map(|form| form["Description"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        let label_form = published.contains(&"Entry must be in valid subdomain format");
        assert_eq!(
            label_form, row.addresses_a_tenant,
            "case {case:?}: a key the provider's endpoints are addressed on publishes the form \
             one label of a host takes and no other key does, got {descriptor}"
        );
    }
}

/// The form published for such a key admits what one label of a host admits and nothing else: a
/// label of the letters, digits and hyphens a host name is written with, at most the characters
/// one label holds, and never a dotted host or a whole address.
#[tokio::test]
async fn the_form_published_for_a_tenant_admits_one_label_of_a_host() {
    let router = emulator();

    let read = describe(&router, "ZENDESK").await;
    let descriptor = create_property(&read, "SUBDOMAIN", "the form of a tenant");
    let pattern = descriptor["Validations"][0]["Patterns"][0]
        .as_str()
        .unwrap_or_else(|| panic!("the form must publish its pattern, got {descriptor}"));
    assert_eq!(
        descriptor["Validations"][0]["ValidationType"].as_str(),
        Some("REGEX"),
        "case \"the kind of check published for a tenant\": got {descriptor}"
    );
    let compiled = regex::Regex::new(pattern).unwrap_or_else(|error| {
        panic!("the published pattern must compile, got {pattern:?} ({error})")
    });
    for (case, value, matches) in [
        ("one label", "acme", true),
        ("a label carrying a hyphen and digits", "acme-01", true),
        ("the longest label one host holds", &"a".repeat(63), true),
        ("one character past that length", &"a".repeat(64), false),
        ("a dotted host", "acme.zendesk.com", false),
        ("a whole address", "https://acme.zendesk.com", false),
        ("nothing at all", "", false),
    ] {
        assert_eq!(
            compiled.is_match(value),
            matches,
            "case {case:?}: {value:?} must {} the published pattern {pattern:?}",
            if matches { "match" } else { "not match" }
        );
    }
}

/// Where the provider serves an account's own endpoints on the tenant's host, the address of
/// that host is the value the instance address takes when a create states none — written over
/// the same tenant key the endpoints are — and a connector whose endpoints are the provider's
/// own publishes no such default.
#[tokio::test]
async fn the_instance_address_defaults_to_the_host_the_providers_endpoints_are_served_on() {
    let router = emulator();

    for (case, connection_type, expected) in [
        (
            "a provider serving its endpoints on the tenant's own host",
            "ZENDESK",
            Some("https://{SUBDOMAIN}.zendesk.com"),
        ),
        (
            "a second provider serving them the same way",
            "SERVICENOW",
            Some("https://{SUBDOMAIN}.service-now.com"),
        ),
        (
            "a third provider serving a tenant's own API on that tenant's host",
            "SALESFORCEMARKETINGCLOUD",
            Some("https://{SUBDOMAIN}.rest.marketingcloudapis.com"),
        ),
        (
            "a provider serving its endpoints on hosts of its own",
            "SALESFORCE",
            None,
        ),
    ] {
        let read = describe(&router, connection_type).await;
        let descriptor = create_property(&read, "INSTANCE_URL", case);
        assert_eq!(
            descriptor.get("DefaultValue").and_then(Value::as_str),
            expected,
            "case {case:?}: expected the default {expected:?}, got {descriptor}"
        );
    }
}

/// A connector publishes the record identifier ITS product addresses an account's data by, with
/// the prose, the position and the form its own catalog records for it — and the address of the
/// instance that data is read at beside it.
#[tokio::test]
async fn a_marketing_products_own_record_identifier_is_published_from_its_catalog() {
    let router = emulator();

    let read = describe(&router, "SALESFORCEPARDOT").await;
    let case = "the business unit a marketing product reads";
    let descriptor = create_property(&read, "PARDOT_BUSINESS_UNIT_ID", case);
    for (member, expected) in [
        ("Description", "Enter your Pardot business unit ID."),
        // The catalog records no label of its own for this key, so the label is composed from
        // the key's own words, the abbreviation it spells in that abbreviation's capitals.
        ("DisplayName", "Pardot Business Unit ID"),
    ] {
        assert_eq!(
            descriptor.get(member).and_then(Value::as_str),
            Some(expected),
            "case {case:?}: {member} is the value that connector's catalog records, got \
             {descriptor}"
        );
    }
    assert_eq!(
        descriptor.get("Order").and_then(Value::as_i64),
        Some(3),
        "case {case:?}: it is presented at the position that connector's catalog lists it at, \
         got {descriptor}"
    );
    let pattern = descriptor["Validations"][0]["Patterns"][0]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the form must publish its pattern, got {descriptor}"));
    let compiled = regex::Regex::new(pattern).unwrap_or_else(|error| {
        panic!("the published pattern must compile, got {pattern:?} ({error})")
    });
    // The two forms that vendor documents a record identifier in, under the key prefix of the
    // object a business unit is: fifteen characters, and the eighteen-character form of the
    // same identifier.
    for (identifier, matches) in [
        ("0Uv000000000001", true),
        ("0Uv000000000001AAA", true),
        ("0Uv0000000001", false),
        ("001000000000001", false),
        ("not-an-identifier", false),
    ] {
        assert_eq!(
            compiled.is_match(identifier),
            matches,
            "case {case:?}: {identifier:?} must {} the published pattern {pattern:?}",
            if matches { "match" } else { "not match" }
        );
    }

    let instance = create_property(&read, "INSTANCE_URL", case);
    assert_eq!(
        instance.get("Order").and_then(Value::as_i64),
        Some(1),
        "case {case:?}: the address of the instance leads the properties of the product, got \
         {instance}"
    );
    assert_eq!(
        instance.get("Required").and_then(Value::as_bool),
        Some(true),
        "case {case:?}: a create of such a connection names the instance it reads, got {instance}"
    );
}

/// A connector's own tenant key carries the prose ITS catalog records for it, and the label
/// composed from the key where the catalog records none of its own — so two connectors addressed
/// by a subdomain are published with their own accounts of it.
#[tokio::test]
async fn a_connector_describes_its_tenant_key_as_its_catalog_records_it() {
    let router = emulator();

    for (case, connection_type, description) in [
        (
            "the tenant of a platform read over its own endpoints",
            "SERVICENOW",
            "The subdomain of the ServiceNow instance this connection reads.",
        ),
        (
            "the tenant of a second such platform",
            "ZENDESK",
            "The subdomain of the Zendesk account this connection reads.",
        ),
        (
            "the tenant of a connector no published address of its own names",
            "FRESHDESK",
            "The subdomain of the Freshdesk account this connection reads.",
        ),
    ] {
        let read = describe(&router, connection_type).await;
        let descriptor = create_property(&read, "SUBDOMAIN", case);
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(description),
            "case {case:?}: got {descriptor}"
        );
        assert_eq!(
            descriptor.get("DisplayName").and_then(Value::as_str),
            Some("Subdomain"),
            "case {case:?}: the label is composed from the key, got {descriptor}"
        );
    }
}
