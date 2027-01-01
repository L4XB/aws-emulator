// SPDX-License-Identifier: CC0-1.0

//! The connectors the catalog publishes BY THE PROTOCOL they speak, and the stores a federated
//! catalog queries through a connector of this service's own.
//!
//! The rule under test: `DescribeConnectionType` is a read of the service's own catalog, so
//! every connection type that catalog publishes is ANSWERED with that connector's published
//! document, and the modelled `InvalidInputException` is the answer only for a name the catalog
//! publishes no connector under. A connector the catalog publishes as a REST INTEGRATION — an
//! application read by calling the provider's own API with the key that provider issues — is
//! published by its protocol: filed under the protocol token, reached with the credential key
//! its connector defines and sent in a request header, run by the one runtime that loads its
//! connector, and published with no vendor id, no page of this service's documentation and no
//! per-compute-environment configuration. A store a FEDERATED CATALOG queries is published
//! under this service's own vendor id with the spill the federated query hands its connector.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the kind of
//! connector (an application read over REST, a relational engine, a record stream, a graph
//! store, a key-value store), the spelling of its name (one carrying a hyphen, one whose
//! product is published under the token's own spelling) and, for the refusal, the spelling of a
//! name the catalog publishes nothing under. The document is read back through the service's
//! own reads and never out of the crate's own tables; the set of types is read off the modelled
//! value set the same reads admit.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// A read of one connection type.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// The keys of one map of the answered document.
fn keys(document: &Value, member: &str) -> Vec<String> {
    let mut keys: Vec<String> = document[member]
        .as_object()
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default();
    keys.sort_unstable();
    keys
}

/// The values of one list of the answered document.
fn list(document: &Value, member: &str) -> Vec<String> {
    document[member]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The REST integrations this suite reads: the one whose name carries a hyphen, the one whose
/// product is published under the token's own spelling, and connectors from across the rest of
/// the published set, so the table spans the class rather than one row of it. Every row is a
/// connector the catalog records no published detail of its own for, which is what makes the
/// shared credential key the one it answers; a connector whose own catalog the service records
/// is read in `connection_type_provider_api_connectors.rs` instead.
const REST_INTEGRATIONS: &[&str] = &[
    "LEMON-SQUEEZY",
    "CLOSE",
    "PADDLE",
    "TRELLO",
    "STATUSPAGE",
    "WEBEX",
    "ZUORA",
];

/// A read of a REST integration answers the document the catalog publishes for a connector of
/// that kind, and answers none of the three members such a connector carries no publication of.
#[tokio::test]
async fn a_read_of_a_rest_integration_answers_its_published_catalog() {
    let router = emulator();

    for connection_type in REST_INTEGRATIONS {
        let case = connection_type;
        let described = describe(&router, connection_type).await;
        assert_eq!(
            described["ConnectionType"].as_str(),
            Some(*connection_type),
            "case {case}: the answer names the type it was asked about, got {described}"
        );
        assert!(
            described["DisplayName"]
                .as_str()
                .is_some_and(|name| !name.is_empty()),
            "case {case}: the answer publishes the name the type is displayed under, got \
             {described}"
        );
        assert!(
            described["Description"]
                .as_str()
                .is_some_and(|description| !description.is_empty()),
            "case {case}: the answer says what the connection connects to, got {described}"
        );
        assert_eq!(
            list(&described, "Categories"),
            vec!["REST".to_string()],
            "case {case}: such a connector is filed under the token of the protocol it speaks, \
             got {described}"
        );

        // What the catalog publishes the connector as supporting: the one credential kind its
        // own key is, the one runtime that loads its connector, the read a job may run, and no
        // capability flag at all.
        let capabilities = &described["Capabilities"];
        assert_eq!(
            list(capabilities, "SupportedAuthenticationTypes"),
            vec!["CUSTOM".to_string()],
            "case {case}: expected the credential kind the connector's own key is, got \
             {capabilities}"
        );
        assert_eq!(
            list(capabilities, "SupportedComputeEnvironments"),
            vec!["SPARK".to_string()],
            "case {case}: expected the one runtime that loads the connector, got {capabilities}"
        );
        assert_eq!(
            list(capabilities, "SupportedDataOperations"),
            vec!["READ".to_string()],
            "case {case}: expected the one operation a job may run, got {capabilities}"
        );
        for flag in [
            "SupportsCatalogFederation",
            "SupportsCustomHttpProxy",
            "SupportsResourceRetrieval",
            "SupportsServiceManagedAuthorization",
        ] {
            assert_eq!(
                capabilities[flag].as_bool(),
                Some(false),
                "case {case}: expected {flag} published as false, got {capabilities}"
            );
        }

        // The credential the provider issues, as both the descriptors a create fills in and the
        // declaration those descriptors are composed from report it.
        let authentication = &described["AuthenticationConfiguration"];
        let admitted: Vec<&str> = authentication["AuthenticationType"]["AllowedValues"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case}: the authentication type admits its kinds, got {authentication}")
            })
            .iter()
            .filter_map(|value| value["Value"].as_str())
            .collect();
        assert_eq!(
            admitted,
            vec!["CUSTOM"],
            "case {case}: expected the one credential kind to be admitted, got {authentication}"
        );
        let credential = &authentication["CustomAuthenticationProperties"]["api_key"];
        assert_eq!(
            credential["PropertyType"].as_str(),
            Some("SECRET"),
            "case {case}: the provider's key is a credential, got {authentication}"
        );
        assert_eq!(
            credential["PropertyLocation"].as_str(),
            Some("HEADER"),
            "case {case}: the connector sends that key in a request header, got {authentication}"
        );
        assert_eq!(
            credential["Required"].as_bool(),
            Some(true),
            "case {case}: a connection of such a type is created with that key, got \
             {authentication}"
        );
        assert_eq!(
            credential["DisplayName"].as_str(),
            Some("api_key"),
            "case {case}: the provider's key is published under the key itself, got \
             {authentication}"
        );
        assert!(
            authentication["SecretArn"].is_object(),
            "case {case}: the credential may be held in a secret instead, got {authentication}"
        );
        let declared = &described["ConnectorAuthenticationConfiguration"];
        assert_eq!(
            list(declared, "AuthenticationTypes"),
            vec!["CUSTOM".to_string()],
            "case {case}: the connector declares the credential kind it accepts, got {described}"
        );
        let parameters = declared["CustomAuthenticationProperties"]["AuthenticationParameters"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let declared_keys: Vec<&str> = parameters
            .iter()
            .filter_map(|parameter| parameter["Name"].as_str())
            .collect();
        assert_eq!(
            declared_keys,
            vec!["api_key"],
            "case {case}: the declaration names the key the credential map is keyed by, got \
             {declared}"
        );

        // What a create of such a connection states, and what a job names the entity it reads
        // under.
        assert!(
            keys(&described, "ConnectionProperties").contains(&"ROLE_ARN".to_string()),
            "case {case}: a create of a REST-reached connection states the role it is reached \
             as, got {described}"
        );
        assert!(
            keys(&described, "ConnectionOptions").contains(&"ENTITY_NAME".to_string()),
            "case {case}: a job names the entity it reads, got {described}"
        );
        assert!(
            !keys(&described, "PhysicalConnectionRequirements").is_empty(),
            "case {case}: every connection may state where in a VPC it sits, got {described}"
        );

        // And the three members the catalog publishes nothing of for such a connector.
        for absent in ["Vendor", "DocumentationUrl", "ComputeEnvironmentConfigurations"] {
            assert!(
                described.get(absent).is_none(),
                "case {case}: a connector published by its protocol publishes no {absent}, got \
                 {described}"
            );
        }
        for absent in [
            "AthenaConnectionProperties",
            "PythonConnectionProperties",
            "SparkConnectionProperties",
        ] {
            assert!(
                described.get(absent).is_none(),
                "case {case}: no runtime addresses such a connector's properties by keys of its \
                 own, got {described}"
            );
        }
    }
}

/// One row of the federated-store table: the store, the category token it is filed under and
/// the credential kind a connection of it is reached with.
struct FederatedStore {
    connection_type: &'static str,
    category: &'static str,
    authentication_type: &'static str,
}

/// The stores a federated catalog queries through a connector of this service's own, one per
/// kind of store: a relational engine, a record stream, a graph store and a key-value store.
const FEDERATED_STORES: &[FederatedStore] = &[
    FederatedStore {
        connection_type: "HORTONWORKSHIVE",
        category: "DATABASE",
        authentication_type: "BASIC",
    },
    FederatedStore {
        connection_type: "MSK",
        category: "STREAM",
        authentication_type: "CUSTOM",
    },
    FederatedStore {
        connection_type: "NEPTUNE",
        category: "DATABASE",
        authentication_type: "IAM",
    },
    FederatedStore {
        connection_type: "REDIS",
        category: "DATABASE",
        authentication_type: "BASIC",
    },
];

/// A read of such a store answers the publication of a connector this service maintains, and
/// the configuration of the environment the federated query runs in: where a query spills the
/// rows it cannot hold and how that spill is encrypted.
#[tokio::test]
async fn a_read_of_a_federated_store_answers_its_spill_configuration() {
    let router = emulator();

    for row in FEDERATED_STORES {
        let case = row.connection_type;
        let described = describe(&router, row.connection_type).await;
        assert_eq!(
            described["ConnectionType"].as_str(),
            Some(row.connection_type),
            "case {case}: the answer names the type it was asked about, got {described}"
        );
        assert_eq!(
            described["Vendor"].as_str(),
            Some("AWS"),
            "case {case}: the connector of such a store is one this service maintains, got \
             {described}"
        );
        assert_eq!(
            list(&described, "Categories"),
            vec![row.category.to_string()],
            "case {case}: expected the token the store is filed under, got {described}"
        );
        let capabilities = &described["Capabilities"];
        assert!(
            list(capabilities, "SupportedAuthenticationTypes")
                .iter()
                .any(|kind| kind == row.authentication_type),
            "case {case}: expected {} among the published credential kinds, got {capabilities}",
            row.authentication_type
        );
        assert_eq!(
            capabilities["SupportsCatalogFederation"].as_bool(),
            Some(true),
            "case {case}: such a store is published as one a federated catalog can query, got \
             {capabilities}"
        );
        let environments = list(capabilities, "SupportedComputeEnvironments");
        assert!(
            environments.iter().any(|environment| environment == "ATHENA"),
            "case {case}: expected the federated catalog's own engine among the environments, \
             got {capabilities}"
        );
        assert_eq!(
            keys(&described, "ComputeEnvironmentConfigurations"),
            {
                let mut published = environments.clone();
                published.sort_unstable();
                published
            },
            "case {case}: one configuration per environment the store is published for, got \
             {described}"
        );

        // The spill the engine running the federated query hands the connector.
        let spill = &described["AthenaConnectionProperties"];
        assert_eq!(
            keys(&described, "AthenaConnectionProperties"),
            [
                "disable_spill_encryption",
                "spill_bucket",
                "spill_kms_key_id",
                "spill_prefix"
            ]
            .iter()
            .map(|key| (*key).to_string())
            .collect::<Vec<String>>(),
            "case {case}: expected the federated query's spill settings, got {described}"
        );
        assert_eq!(
            spill["spill_bucket"]["Required"].as_bool(),
            Some(true),
            "case {case}: a federated query is handed a bucket to spill to, got {spill}"
        );
        assert_eq!(
            spill["disable_spill_encryption"]["DefaultValue"].as_str(),
            Some("false"),
            "case {case}: spilled rows are encrypted unless the caller turns it off, got {spill}"
        );
    }
}

/// EVERY connection type a connection can be created with is answered, including every one of
/// the connectors published by their protocol: a published type is a type this read describes.
#[tokio::test]
async fn every_published_connection_type_is_answered() {
    let router = emulator();

    for connection_type in service_com_amazonaws_glue_awsglue::ops::types::CONNECTION_TYPE_VALUES {
        let (status, body) = call(
            &router,
            "DescribeConnectionType",
            &json!({ "ConnectionType": connection_type }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {connection_type}: a published connection type is described rather than \
             refused, got {status} {body}"
        );
        assert_eq!(
            body["ConnectionType"].as_str(),
            Some(*connection_type),
            "case {connection_type}: the answer names the type it was asked about, got {body}"
        );
    }
}

/// And the refusal is untouched: a name the catalog publishes no connector under is still
/// refused with the modelled `InvalidInputException`, however it is spelled — the rows differ
/// along the kind of near miss (a lower-case spelling of a published type, a published name
/// with its hyphen dropped, a name of a product the catalog publishes nothing for, and a name
/// at the modelled length ceiling).
#[tokio::test]
async fn a_name_no_connector_is_published_under_is_still_refused() {
    let router = emulator();
    let at_the_ceiling = "A".repeat(255);
    let unpublished: &[&str] = &[
        "klaviyo",
        "AMPLITUDEEXPERIMENT",
        "NOTAPUBLISHEDCONNECTOR",
        at_the_ceiling.as_str(),
    ];

    for connection_type in unpublished {
        let (status, body) = call(
            &router,
            "DescribeConnectionType",
            &json!({ "ConnectionType": connection_type }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {connection_type}: a name no connector is published under is refused, got \
             {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {connection_type}: expected the modelled refusal, got {body}"
        );
        assert_eq!(
            error_message(&body),
            "The connection type is not available.",
            "case {connection_type}: expected the recorded sentence, got {body}"
        );
    }
}

/// A connection can be CREATED with one of these published types and read back as one: the
/// catalog the read answers is the catalog a create is held to, so the two cannot disagree
/// about which types the service serves.
#[tokio::test]
async fn a_connection_is_created_with_a_published_type_and_read_back() {
    let router = emulator();

    for connection_type in ["KLAVIYO", "NEPTUNE"] {
        let case = connection_type;
        let name = format!("published-{}", connection_type.to_ascii_lowercase());
        let (status, body) = call(
            &router,
            "CreateConnection",
            &json!({
                "ConnectionInput": {
                    "Name": name,
                    "ConnectionType": connection_type,
                    "ConnectionProperties": {},
                }
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: a published connection type is one a create may name, got {status} \
             {body}"
        );
        let read = ok(&router, "GetConnection", &json!({ "Name": name })).await;
        assert_eq!(
            read["Connection"]["ConnectionType"].as_str(),
            Some(connection_type),
            "case {case}: the connection reads back as the type it was created with, got {read}"
        );
    }
}
