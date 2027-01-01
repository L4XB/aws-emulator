// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the detail a `DescribeConnectionType` publishes about a connector the
//! catalog publishes BY THE PROTOCOL it speaks — one reached by calling the provider's own API.
//!
//! The rule under test: every part of such a descriptor is the part the catalog records for THAT
//! connector — the key the provider takes the value under, where in the request it travels, the
//! template it is written into, whether a create has to state it, the value it takes when a
//! create states none, and the prose the catalog publishes about the type — and nothing is
//! composed for it from the shape of its name or from another connector's row. A FORM is
//! published for a value only where the catalog records one, with one exception the catalog
//! itself states: the key the endpoints of the provider's own AUTHORIZATION SERVER are addressed
//! on is the TENANT that server authorizes an account of, so its value is read when the user is
//! sent to that server and what it admits is what one label of a host admits. A key only the
//! address of the API the connector CALLS is written over is the connection's own: it stays at
//! the create's phase and is matched against no form the catalog records none of.
//!
//! The rows differ along what the rule generalises over: which member of the answer the detail
//! lands in (a create property, a credential the connector's own map is keyed by, the published
//! prose of the type, the authentication types a connection is created with), which part of the
//! descriptor is published (the key sent, the place in the request, the template, the default,
//! the requirement, the phase, the published forms), and which kind of connector is read (a
//! provider-issued key under a scheme of the provider's own naming, an account's own user name
//! and password, and — as the contrasting row — a connector authorized through the provider's
//! own authorization server).
//!
//! The members read are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration,Capabilities")`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// The descriptor a read publishes at `path`, where `path` names the members to walk.
fn descriptor<'a>(read: &'a Value, path: &[&str], case: &str) -> &'a Value {
    let mut walked = read;
    for member in path {
        walked = walked.get(*member).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the read must publish {}, got {read}",
                path.join(".")
            )
        });
    }
    walked
}

/// One row of the published-descriptor table: the connector read, the descriptor read from its
/// answer, the members the catalog records for it, whether a create must state the value, and
/// how many forms the catalog publishes for it.
struct PublishedRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The members walked to reach the descriptor.
    path: &'static [&'static str],
    /// The members of the descriptor published as text, each with the recorded value.
    text: &'static [(&'static str, &'static str)],
    /// Whether a create of such a connection has to state the value.
    required: bool,
    /// How many forms the catalog publishes for the value.
    forms: usize,
}

/// One row per kind of detail a connector of this kind publishes.
const PUBLISHED_ROWS: &[PublishedRow] = &[
    PublishedRow {
        // The page size the provider takes under the key the descriptor is named by, which the
        // connector reads through when a create states none — so a create may leave it unstated.
        case: "a paging parameter the connector states for itself",
        connection_type: "GHOST",
        path: &["ConnectionProperties", "limit"],
        text: &[
            ("KeyOverride", "limit"),
            ("DefaultValue", "all"),
            ("PropertyLocation", "QUERY_PARAM"),
            ("PropertyType", "READ_ONLY"),
        ],
        required: false,
        forms: 0,
    },
    PublishedRow {
        // The tenant the provider serves a workspace on: only the address of the API the
        // connector calls is written over it, so it carries the default its row records and no
        // form at all.
        case: "a tenant only the address of the provider's API is written over",
        connection_type: "HEX",
        path: &["ConnectionProperties", "SUBDOMAIN"],
        text: &[
            ("DefaultValue", "app"),
            ("PropertyLocation", "PATH"),
            ("PropertyType", "USER_INPUT"),
            ("Phase", "CONNECTION_CREATION"),
        ],
        required: true,
        forms: 0,
    },
    PublishedRow {
        // The same rule for a tenant key the provider names after the pod an account lives on.
        case: "a second such tenant, named after the provider's own pod",
        connection_type: "INSIGHTLY",
        path: &["ConnectionProperties", "POD"],
        text: &[
            ("DefaultValue", "na1"),
            ("PropertyLocation", "PATH"),
            ("Phase", "CONNECTION_CREATION"),
        ],
        required: true,
        forms: 0,
    },
    PublishedRow {
        // The whole host an account's own instance answers on, which a create of such a
        // connection has to name.
        case: "the host of an account's own instance",
        connection_type: "JENKINS",
        path: &["ConnectionProperties", "INSTANCE_HOST"],
        text: &[
            ("PropertyLocation", "PATH"),
            ("PropertyType", "USER_INPUT"),
            ("Phase", "CONNECTION_CREATION"),
        ],
        required: true,
        forms: 0,
    },
    PublishedRow {
        // The release of the provider's API the connector reads through, stated under that
        // provider's own header on every request it makes.
        case: "an API version the connector states under the provider's own header",
        connection_type: "FINCH",
        path: &["ConnectionProperties", "Finch-API-Version"],
        text: &[
            ("DefaultValue", "2020-09-17"),
            ("PropertyLocation", "HEADER"),
            ("PropertyType", "READ_ONLY"),
        ],
        required: true,
        forms: 0,
    },
    PublishedRow {
        // The same value where the provider takes it under a key that is not the descriptor's
        // own name.
        case: "an API version sent under a key of the provider's own naming",
        connection_type: "FOLK",
        path: &["ConnectionProperties", "api_version"],
        text: &[
            ("KeyOverride", "X-API-Version"),
            ("DefaultValue", "2025-06-09"),
            ("PropertyLocation", "HEADER"),
            ("PropertyType", "READ_ONLY"),
        ],
        required: true,
        forms: 0,
    },
    PublishedRow {
        // A provider-issued key presented as a bearer token: the one header that scheme names,
        // and the template the value is written into.
        case: "a credential the provider takes as a bearer token",
        connection_type: "FINCH",
        path: &[
            "AuthenticationConfiguration",
            "CustomAuthenticationProperties",
            "accessToken",
        ],
        text: &[
            ("KeyOverride", "Authorization"),
            ("Format", "Bearer {value}"),
            ("PropertyLocation", "HEADER"),
            ("PropertyType", "SECRET"),
        ],
        required: true,
        forms: 0,
    },
    PublishedRow {
        // The same credential where the provider takes it under a header of its own naming and
        // under the scheme it named after its own key.
        case: "a credential under the provider's own header and scheme",
        connection_type: "GETRESPONSE",
        path: &[
            "AuthenticationConfiguration",
            "CustomAuthenticationProperties",
            "api_key",
        ],
        text: &[
            ("KeyOverride", "X-Auth-Token"),
            ("Format", "api-key {value}"),
            ("PropertyLocation", "HEADER"),
            ("PropertyType", "SECRET"),
        ],
        required: true,
        forms: 0,
    },
    PublishedRow {
        // The contrasting row: the endpoints of this provider's own authorization server ARE
        // addressed on the tenant's host, so the key is read at the authentication phase and
        // matched against the form one label of a host takes.
        case: "a tenant the provider's own authorization endpoints are addressed on",
        connection_type: "ZENDESK",
        path: &["ConnectionProperties", "SUBDOMAIN"],
        text: &[("Phase", "AUTHENTICATION")],
        required: true,
        forms: 1,
    },
];

/// Every part of a descriptor such a connector publishes is the part its own catalog records.
#[tokio::test]
async fn a_rest_connectors_descriptor_is_published_from_its_own_catalog() {
    let router = emulator();

    for row in PUBLISHED_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let published = descriptor(&read, row.path, case);
        for (member, expected) in row.text {
            assert_eq!(
                published.get(*member).and_then(Value::as_str),
                Some(*expected),
                "case {case:?}: {member} is the value the catalog records, expected \
                 {expected:?}, got {published}"
            );
        }
        assert_eq!(
            published.get("Required").and_then(Value::as_bool),
            Some(row.required),
            "case {case:?}: expected Required {}, got {published}",
            row.required
        );
        let forms = published
            .get("Validations")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        assert_eq!(
            forms, row.forms,
            "case {case:?}: expected {} published form(s), got {published}",
            row.forms
        );
    }
}

/// The published prose of such a type is the text the catalog records for it, and the catalog's
/// own entry line over the name it is displayed under for a type it records no text of.
#[tokio::test]
async fn a_rest_connectors_published_prose_is_the_text_the_catalog_records() {
    let router = emulator();

    for (case, connection_type, description) in [
        (
            "a publishing platform's content API",
            "GHOST",
            "A REST connector for the Ghost Content API, reading posts, pages, tags, authors, \
             and tiers.",
        ),
        (
            "a data workspace read over its own API",
            "HEX",
            "REST connector for the Hex data-workspace API.",
        ),
        (
            "an observability platform naming the resources it reads",
            "GRAFANA",
            "Grafana Cloud REST connector for data sources, dashboard tags, alerting \
             provisioning resources (alert rules, contact points, notification templates, mute \
             timings) and access-control roles.",
        ),
        (
            "a CRM naming the records it reads",
            "FOLK",
            "Read Folk people, companies, groups, notes, and tasks for focused CRM relationship \
             and follow-up reporting.",
        ),
        (
            "an email-marketing platform naming the records it reads",
            "GETRESPONSE",
            "Connects to GetResponse email marketing platform for contacts, campaigns, \
             newsletters, autoresponders, webinars, shops, landing pages, tags, and custom \
             fields.",
        ),
        (
            "a type the catalog records no text of its own for",
            "FIREHYDRANT",
            "Connection Type for FireHydrant",
        ),
    ] {
        let read = describe(&router, connection_type).await;
        assert_eq!(
            read.get("Description").and_then(Value::as_str),
            Some(description),
            "case {case:?}: expected the published text {description:?}, got {read}"
        );
    }
}

/// A connector whose provider's API takes an ACCOUNT's own user name and password is published
/// with that one authentication type and with both halves of the credential, wherever the answer
/// reports them.
#[tokio::test]
async fn a_connector_called_with_an_accounts_own_credential_publishes_that_scheme_alone() {
    let router = emulator();

    for (case, connection_type) in [
        ("an automation server on the account's own instance", "JENKINS"),
        ("a customer-messaging platform read through its tiers", "CRISP"),
    ] {
        let read = describe(&router, connection_type).await;
        assert_eq!(
            read["Capabilities"]["SupportedAuthenticationTypes"],
            json!(["BASIC"]),
            "case {case:?}: the one scheme the provider's API takes is published, got {read}"
        );
        let admitted = &read["AuthenticationConfiguration"]["AuthenticationType"]["AllowedValues"];
        assert_eq!(
            admitted[0]["Value"].as_str(),
            Some("BASIC"),
            "case {case:?}: a create states that same scheme, got {admitted}"
        );
        let halves = descriptor(
            &read,
            &["AuthenticationConfiguration", "BasicAuthenticationProperties"],
            case,
        );
        for half in ["USERNAME", "PASSWORD"] {
            assert!(
                halves.get(half).is_some(),
                "case {case:?}: both halves of the credential are published, {half} is missing \
                 from {halves}"
            );
        }
        let declared = descriptor(
            &read,
            &[
                "ConnectorAuthenticationConfiguration",
                "BasicAuthenticationProperties",
            ],
            case,
        );
        for half in ["Username", "Password"] {
            let parameter = declared.get(half).unwrap_or_else(|| {
                panic!("case {case:?}: the connector declares {half}, got {declared}")
            });
            assert_eq!(
                parameter.get("PropertyType").and_then(Value::as_str),
                Some("SECRET"),
                "case {case:?}: each half is a credential of the request, got {parameter}"
            );
        }
    }
}
