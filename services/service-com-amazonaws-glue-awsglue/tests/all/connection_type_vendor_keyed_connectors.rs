// SPDX-License-Identifier: CC0-1.0

//! The connectors reached with a key or a token the VENDOR issues, as the connection-type
//! catalog publishes them.
//!
//! The rule under test: the connection types a `CreateConnection` may name are the connectors
//! the service's own catalog records, and a read of one answers that connector's own published
//! configuration — the base address its API is reached at and the keys its credential map is
//! keyed by. A connector reached with the account's own key pair publishes no credential key
//! of its own, because that credential kind IS keyed by the user name and the password the
//! model declares.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the connector,
//! the authentication type it is reached with, and whether it publishes credential keys of its
//! own. The catalog itself is read back through the service's own reads — the per-connector
//! keys from `DescribeConnectionType`, the set of types from `ListConnectionTypes` — never out
//! of the crate's own tables.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// One row: a connector the catalog records, the authentication type a connection of it is
/// reached with, and the keys its credential map is keyed by.
struct ConnectorRow {
    connection_type: &'static str,
    authentication_type: &'static str,
    credential_keys: &'static [&'static str],
}

/// The connectors this suite reads: the ones reached with a vendor-issued key or token, plus
/// one the same rule covers that was published before them (`DYNATRACE`), so the table spans
/// the class rather than one batch of rows.
const CONNECTORS: &[ConnectorRow] = &[
    ConnectorRow {
        connection_type: "ADYEN",
        authentication_type: "CUSTOM",
        credential_keys: &["api_key"],
    },
    ConnectorRow {
        connection_type: "AIRSHIP",
        authentication_type: "CUSTOM",
        credential_keys: &["access_token"],
    },
    ConnectorRow {
        connection_type: "AMPLITUDE",
        authentication_type: "BASIC",
        credential_keys: &[],
    },
    ConnectorRow {
        connection_type: "ANTHROPIC",
        authentication_type: "CUSTOM",
        credential_keys: &["apiKey"],
    },
    ConnectorRow {
        connection_type: "APOLLO",
        authentication_type: "CUSTOM",
        credential_keys: &["apiKey"],
    },
    ConnectorRow {
        connection_type: "DYNATRACE",
        authentication_type: "CUSTOM",
        credential_keys: &["apiToken"],
    },
];

/// A read of one connection type.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// A read of each connector answers its own published configuration: the authentication type a
/// connection of it is reached with, the keys its credential map is keyed by, and the base
/// address its API is reached at.
#[tokio::test]
async fn a_read_of_a_vendor_keyed_connector_publishes_its_own_catalog() {
    let router = emulator();

    for row in CONNECTORS {
        let case = row.connection_type;
        let described = describe(&router, case).await;
        assert_eq!(
            described["ConnectionType"].as_str(),
            Some(case),
            "case {case}: the answer names the type it was asked about, got {described}"
        );
        assert!(
            described["Description"]
                .as_str()
                .is_some_and(|description| !description.is_empty()),
            "case {case}: every type says what it connects to, got {described}"
        );

        // The authentication types the connector is reached with, as the capabilities publish
        // them.
        let supported: Vec<&str> = described["Capabilities"]["SupportedAuthenticationTypes"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: the capabilities publish the authentication types, got {described}"))
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(
            supported.contains(&row.authentication_type),
            "case {case}: expected {} among the published authentication types, got \
             {supported:?}",
            row.authentication_type
        );

        // The keys the connector's own credential map is keyed by, one descriptor each.
        let authentication = &described["AuthenticationConfiguration"];
        let mut published: Vec<&str> = authentication["CustomAuthenticationProperties"]
            .as_object()
            .map(|properties| properties.keys().map(String::as_str).collect())
            .unwrap_or_default();
        published.sort_unstable();
        let mut expected: Vec<&str> = row.credential_keys.to_vec();
        expected.sort_unstable();
        if expected.is_empty() {
            // A connector reached with an account's own key pair defines no credential map of
            // its own: what it publishes is the user name and the password that credential
            // kind IS keyed by.
            assert!(
                published.is_empty(),
                "case {case}: a connector reached with a user name and password publishes no \
                 credential map of its own, got {published:?}"
            );
            let basic = authentication["BasicAuthenticationProperties"]
                .as_object()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case}: such a connector publishes the basic credentials it is \
                         reached with, got {authentication}"
                    )
                });
            assert!(
                !basic.is_empty(),
                "case {case}: the basic credentials are published as descriptors, got \
                 {authentication}"
            );
        } else {
            assert_eq!(
                published, expected,
                "case {case}: expected the published credential keys {expected:?}, got \
                 {published:?} in {authentication}"
            );
        }

        // The base address the connector's API is reached at, published as the value its `URL`
        // property takes when a create states none.
        let url = &described["ConnectionProperties"]["URL"];
        if let Some(default_value) = url["DefaultValue"].as_str() {
            assert!(
                default_value.starts_with("https://"),
                "case {case}: the published base address is an HTTPS address, got \
                 {default_value:?}"
            );
        }
    }
}

/// Every connector the catalog records is a type a connection can be CREATED with, and the
/// listing of the connection types carries it.
#[tokio::test]
async fn every_vendor_keyed_connector_is_listed_and_can_be_created_with() {
    let router = emulator();

    // The listing, read page by page: the catalog is wider than one page can be.
    let mut listed: Vec<String> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut request = json!({ "MaxResults": 50 });
        if let Some(token) = next_token.as_ref() {
            request["NextToken"] = json!(token);
        }
        let page = ok(&router, "ListConnectionTypes", &request).await;
        for brief in page["ConnectionTypes"].as_array().unwrap_or(&Vec::new()) {
            if let Some(connection_type) = brief["ConnectionType"].as_str() {
                listed.push(connection_type.to_string());
            }
        }
        match page["NextToken"].as_str() {
            Some(token) => next_token = Some(token.to_string()),
            None => break,
        }
    }

    for row in CONNECTORS {
        let case = row.connection_type;
        assert!(
            listed.iter().any(|connection_type| connection_type == case),
            "case {case}: the listing must carry every connector the catalog records, got \
             {listed:?}"
        );

        // And a create may name it: the type resolves against the catalog, so a connection of
        // it is stored rather than refused on a value set. The row states no credentials, so
        // the create holds none of its own and this suite needs nothing mounted beside Glue
        // (`crate::connection_credentials_secret` is where the credentials go).
        let name = format!("created-{}", case.to_lowercase());
        let created = ok(
            &router,
            "CreateConnection",
            &json!({
                "ConnectionInput": {
                    "Name": name,
                    "ConnectionType": case,
                    "ConnectionProperties": {},
                }
            }),
        )
        .await;
        assert_eq!(
            created["CreateConnectionStatus"].as_str(),
            Some("READY"),
            "case {case}: the create must report the status the stored connection carries, got \
             {created}"
        );
        let read = ok(&router, "GetConnection", &json!({ "Name": name })).await;
        assert_eq!(
            read["Connection"]["ConnectionType"].as_str(),
            Some(case),
            "case {case}: the stored connection must be of the type the create named, got {read}"
        );
    }
}
