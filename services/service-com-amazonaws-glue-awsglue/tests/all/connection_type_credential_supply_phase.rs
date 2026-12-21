// SPDX-License-Identifier: CC0-1.0

//! `DescribeConnectionType`: the phase each credential descriptor is supplied at, and the
//! conditions that make one required.
//!
//! RULE: in the authentication configuration a connection-type read answers, a descriptor
//! reports the phase its own value is SUPPLIED at — the connector's AUTHORIZATION exchange
//! (`AUTHENTICATION`) for a value that exchange itself consumes, which is every value the
//! service publishes for the connector and the choices the exchange is made with, and the
//! create (`CONNECTION_CREATION`) for a value the caller states on it — and a credential that
//! only ONE grant's leg, or only one of the two client applications, calls for reports the
//! cases it is required in as conditions rather than being reported required of every create
//! of the type.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: which credential kinds the type
//! takes (an authorization server alone, an account's user name and password beside one, a
//! vendor token, the caller's own identity), the way the source is reached (a SaaS source
//! read over the vendor's API, a record stream reached by a driver), and which KIND of type
//! carries the descriptor — a connector the service ships, and one an account REGISTERED
//! whose declaration states the property type itself.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, string_list};

/// The phase a value the CALLER states on the create is supplied at.
const CONNECTION_CREATION: &str = "CONNECTION_CREATION";

/// The phase a value the SERVICE supplies is supplied at: the authentication exchange it is
/// read in.
const AUTHENTICATION: &str = "AUTHENTICATION";

/// The property type of a value the service supplies and the caller only reads, one of the
/// modelled `PropertyType` values (`smithy_query shape=PropertyType`).
const READ_ONLY: &str = "READ_ONLY";

/// The grant whose leg sends the user to the provider's authorization server, one of the
/// modelled `OAuth2GrantType` values (`smithy_query shape=OAuth2Properties`, member
/// `OAuth2GrantType`).
const AUTHORIZATION_CODE: &str = "AUTHORIZATION_CODE";

/// The member of the OAuth2 configuration a condition names the grant under
/// (`OAuth2Properties$OAuth2GrantType`).
const GRANT_CONDITION: &str = "OAuth2GrantType";

/// The three maps of the authentication configuration that carry credential descriptors.
const CREDENTIAL_MAPS: [&str; 3] = [
    "OAuth2Properties",
    "BasicAuthenticationProperties",
    "CustomAuthenticationProperties",
];

/// The prefix a custom connection type's name must carry
/// (`RegisterConnectionTypeRequest$ConnectionType`).
const REGISTERED_TYPE: &str = "REST-credential-phase";

/// Read one connection type's options, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// Register the custom type the registered row reads back: an OAuth2 connector whose
/// declaration states, itself, which of its properties the service supplies.
async fn given_registration(router: &MultiServiceRouter) {
    ok(
        router,
        "RegisterConnectionType",
        &json!({
            "ConnectionType": REGISTERED_TYPE,
            "IntegrationType": "REST",
            "ConnectionProperties": {
                "Url": { "Name": "BaseUrl", "Required": true, "PropertyType": "USER_INPUT" }
            },
            "ConnectorAuthenticationConfiguration": {
                "AuthenticationTypes": ["OAUTH2"],
                "OAuth2Properties": {
                    "OAuth2GrantType": AUTHORIZATION_CODE,
                    "AuthorizationCodeProperties": {
                        // The service supplies this one, so the read reports it at the
                        // phase such a value is supplied at.
                        "AuthorizationCodeUrl": {
                            "Name": "AuthorizationCodeUrl",
                            "Required": false,
                            "PropertyType": "READ_ONLY"
                        },
                        // And the caller states these two on the create.
                        "AuthorizationCode": {
                            "Name": "AuthorizationCode",
                            "Required": false,
                            "PropertyType": "USER_INPUT"
                        },
                        "ClientSecret": {
                            "Name": "ClientSecret",
                            "Required": true,
                            "PropertyType": "SECRET"
                        }
                    }
                }
            },
            "RestConfiguration": {
                "GlobalSourceConfiguration": { "RequestMethod": "GET", "RequestPath": "/v1" }
            }
        }),
    )
    .await;
}

/// The descriptors of one map of a read's authentication configuration, as pairs of key and
/// descriptor.
fn descriptors(configuration: &Value, member: &str) -> Vec<(String, Value)> {
    configuration
        .get(member)
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(key, descriptor)| (key.clone(), descriptor.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The types a type's own row expects to be described with.
struct Row {
    case: &'static str,
    connection_type: &'static str,
    /// Whether the type's credentials include an OAuth2 authorization server, i.e. whether
    /// the read must carry OAuth2 descriptors at all — which is also where a value the
    /// SERVICE supplies is reported, the authorization-code leg being the one that has any.
    oauth2: bool,
    /// Whether the type takes credentials of its own at all, i.e. whether the read carries
    /// any credential map: a type reached with the caller's own identity takes none.
    credentials: bool,
}

/// One row per shape of credential set, over types reached in different ways.
const ROWS: &[Row] = &[
    Row {
        case: "a shipped SaaS connector reached over the vendor's API, OAuth2 alone",
        connection_type: "ADOBEANALYTICS",
        oauth2: true,
        credentials: true,
    },
    Row {
        case: "a shipped SaaS connector taking an account's credentials beside OAuth2",
        connection_type: "SERVICENOW",
        oauth2: true,
        credentials: true,
    },
    Row {
        case: "a record stream reached by a driver, three credential kinds and no OAuth2",
        connection_type: "KAFKA",
        oauth2: false,
        credentials: true,
    },
    Row {
        case: "a vendor token, one credential kind of its own",
        connection_type: "DATADOG",
        oauth2: false,
        credentials: true,
    },
    Row {
        case: "an Amazon Web Services service reached as the caller",
        connection_type: "TIMESTREAM",
        oauth2: false,
        credentials: false,
    },
];

/// Every credential descriptor of every row reports the phase its own value is supplied at,
/// which follows who supplies it.
#[tokio::test]async fn a_credential_descriptor_reports_the_phase_its_value_is_supplied_at() {
    let router = emulator();
    given_registration(&router).await;

    let mut cases: Vec<(&str, &str, bool, bool)> = ROWS
        .iter()
        .map(|row| (row.case, row.connection_type, row.oauth2, row.credentials))
        .collect();
    cases.push((
        "a registered connector whose declaration states the property type",
        REGISTERED_TYPE,
        true,
        true,
    ));

    for (case, connection_type, supplies_a_value, credentials) in cases {
        let read = describe(&router, connection_type).await;
        let configuration = &read["AuthenticationConfiguration"];
        let mut seen = 0_usize;
        let mut read_only_seen = 0_usize;
        // The type's own property and the secret its credentials may be held in are stated
        // by the caller when the connection is created.
        for key in ["AuthenticationType", "SecretArn"] {
            if let Some(descriptor) = configuration.get(key) {
                assert_eq!(
                    descriptor.get("Phase").and_then(Value::as_str),
                    Some(CONNECTION_CREATION),
                    "case {case:?}: {key} is stated on the create, got {descriptor}"
                );
            }
        }
        for member in CREDENTIAL_MAPS {
            for (key, descriptor) in descriptors(configuration, member) {
                seen += 1;
                let supplied_by_the_service = string_list(&descriptor, "PropertyTypes")
                    .iter()
                    .any(|property_type| property_type == READ_ONLY);
                if supplied_by_the_service {
                    read_only_seen += 1;
                }
                // The phase a descriptor of a connector the service SHIPS reports is the one
                // the catalog records for that member ([`EXPECTED_OAUTH2`]), because a member
                // the authorization exchange itself consumes is due before the connection
                // exists whoever supplies its value. A descriptor the catalog records no
                // phase for — every credential of a REGISTERED connector, and the account's
                // own credentials of a shipped one — reports the phase that follows who
                // supplies the value.
                let expected = EXPECTED_OAUTH2
                    .iter()
                    .find(|expected| {
                        expected.key == key
                            && member == "OAuth2Properties"
                            // An endpoint of the provider's follows who supplies it: the
                            // service where the connector publishes the addresses, and the
                            // caller where it publishes none.
                            && !["TokenUrl", "AuthorizationCodeUrl"].contains(&key.as_str())
                    })
                    .map_or(
                        if supplied_by_the_service {
                            AUTHENTICATION
                        } else {
                            CONNECTION_CREATION
                        },
                        |expected| expected.phase,
                    );
                assert_eq!(
                    descriptor.get("Phase").and_then(Value::as_str),
                    Some(expected),
                    "case {case:?}: {member}.{key} is supplied at {expected}, got {descriptor}"
                );
            }
        }
        assert_eq!(
            seen > 0,
            credentials,
            "case {case:?}: a type that takes credentials of its own describes them and one \
             reached as the caller describes none, got {read}"
        );
        // A credential value the SERVICE supplies is one only an authorization server's own
        // leg has; a type whose credentials are all the caller's has none to report.
        assert_eq!(
            read_only_seen > 0,
            supplies_a_value,
            "case {case:?}: a type whose service supplies a credential value reports one at \
             {AUTHENTICATION} and a type whose credentials are all the caller's reports none, \
             got {configuration}"
        );
    }
}

/// The grants a conditional credential is required for, as the descriptor states them.
fn required_for_grants(descriptor: &Value) -> Vec<String> {
    descriptor
        .get("ConditionallyRequired")
        .and_then(Value::as_array)
        .map(|conditions| {
            conditions
                .iter()
                .filter_map(|condition| {
                    condition
                        .get(GRANT_CONDITION)
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The authorization-code leg's own properties are required of the creates that state that
/// grant and of no other, and nothing else of the configuration states a condition.
#[tokio::test]
async fn a_credential_one_grant_calls_for_names_the_grants_it_is_required_for() {
    let router = emulator();

    for row in ROWS.iter().filter(|row| row.oauth2) {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let configuration = &read["AuthenticationConfiguration"];
        let oauth2 = &configuration["OAuth2Properties"];

        // The four properties of the AUTHORIZATION_CODE leg alone.
        for key in ["AuthorizationCodeUrl", "AuthorizationCode", "Scope", "Prompt"] {
            let descriptor = &oauth2[key];
            let grants = required_for_grants(descriptor);
            assert_eq!(
                grants,
                vec![AUTHORIZATION_CODE.to_string()],
                "case {case:?}: {key} is required of the {AUTHORIZATION_CODE} grant alone, got \
                 {descriptor}"
            );
            assert_eq!(
                descriptor.get("Required").and_then(Value::as_bool),
                Some(false),
                "case {case:?}: {key} is conditional rather than required of every create, got \
                 {descriptor}"
            );
        }

        // A property every create of the type states carries no condition at all.
        let grant = &oauth2["OAuth2GrantType"];
        assert!(
            grant.get("ConditionallyRequired").is_none(),
            "case {case:?}: the grant is required of every create, so it states no condition, \
             got {grant}"
        );
        assert_eq!(
            grant.get("Required").and_then(Value::as_bool),
            Some(true),
            "case {case:?}: the grant is required of every create, got {grant}"
        );
        // A client application's own properties are due of the create that authorizes through
        // THAT application, so each states both the application and the grant whose leg
        // presents it.
        for (key, client_application) in [
            ("USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET", "false"),
            ("UserManagedClientApplicationClientId", "false"),
            ("AWSManagedClientApplicationReference", "true"),
        ] {
            let descriptor = &oauth2[key];
            let conditions = descriptor["ConditionallyRequired"]
                .as_array()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {key} must state the cases it is due in, got {descriptor}")
                });
            assert_eq!(
                conditions.len(),
                1,
                "case {case:?}: {key} is due in one case, got {descriptor}"
            );
            assert_eq!(
                conditions[0][CLIENT_APPLICATION_CONDITION].as_str(),
                Some(client_application),
                "case {case:?}: {key} is due of the create that authorizes through its own \
                 client application, got {descriptor}"
            );
            assert_eq!(
                conditions[0][GRANT_CONDITION].as_str(),
                Some(AUTHORIZATION_CODE),
                "case {case:?}: {key} is presented in the {AUTHORIZATION_CODE} leg, got \
                 {descriptor}"
            );
        }
        // The address of the provider's token endpoint is one the SERVICE publishes wherever
        // the connector's catalog records the addresses, and then the create states none of
        // its own and the descriptor states no condition either.
        let token_url = &oauth2["TokenUrl"];
        assert!(
            token_url.get("ConditionallyRequired").is_none(),
            "case {case:?}: the token URL states no condition, got {token_url}"
        );
        let published_endpoints = !token_url["AllowedValues"].is_null();
        assert_eq!(
            token_url.get("Required").and_then(Value::as_bool),
            Some(!published_endpoints),
            "case {case:?}: the token URL has to be stated only where the connector publishes \
             no address of its own, got {token_url}"
        );
        if published_endpoints {
            // An address the connector publishes is one the caller reads; one it publishes
            // none for is the tenant's own, so the caller states it and its form is published
            // instead.
            assert_eq!(
                string_list(token_url, "PropertyTypes"),
                vec![READ_ONLY.to_string()],
                "case {case:?}: a published token URL is supplied by the service, got {oauth2}"
            );
        } else {
            assert_eq!(
                string_list(token_url, "PropertyTypes"),
                vec!["USER_INPUT".to_string()],
                "case {case:?}: an unpublished token URL is stated by the caller, got {oauth2}"
            );
            assert_eq!(
                token_url["Validations"][0]["ValidationType"].as_str(),
                Some("REGEX"),
                "case {case:?}: a token URL the caller states publishes the form it takes, got \
                 {token_url}"
            );
        }

        // The code the caller carries back is a value the caller supplies; the scopes asked
        // for are the service's own.
        assert_eq!(
            string_list(&oauth2["AuthorizationCode"], "PropertyTypes"),
            vec!["USER_INPUT".to_string()],
            "case {case:?}: AuthorizationCode is a value the caller states, got {oauth2}"
        );
        assert_eq!(
            string_list(&oauth2["Scope"], "PropertyTypes"),
            vec![READ_ONLY.to_string()],
            "case {case:?}: the scopes asked for are supplied by the service, got {oauth2}"
        );
        assert_eq!(
            oauth2["AuthorizationCode"]
                .get("Description")
                .and_then(Value::as_str),
            Some("Authorization Code"),
            "case {case:?}: the published prose of the authorization code, got {oauth2}"
        );
    }
}

/// The member of the OAuth2 configuration a condition names the client application under.
const CLIENT_APPLICATION_CONDITION: &str = "UseAWSManagedClientApplication";

/// One expected OAuth2 descriptor of a shipped connector: the key it is reported under, how
/// its value is supplied and the phase that makes it due.
struct Expected {
    key: &'static str,
    property_type: &'static str,
    phase: &'static str,
}

/// The whole OAuth2 descriptor set of a shipped OAuth2 connector, written out per key so a
/// descriptor typed the wrong way is caught here and not only inferred from the answer's own
/// `PropertyTypes`: the grant, the authorization-code leg's code, the redirect it comes back
/// to and the client application the caller manages are the caller's; the provider's
/// endpoints, the scopes asked for, the prompt the user is shown and the client application
/// this service registered are the service's own. The PHASE is the one the catalog records
/// per member: every value the authorization exchange itself consumes — the provider's
/// endpoints, the scopes, the prompt and the choice of client application — is due in that
/// exchange, and the rest when the connection is created.
const EXPECTED_OAUTH2: &[Expected] = &[
    Expected {
        key: "OAuth2GrantType",
        property_type: "USER_INPUT",
        phase: CONNECTION_CREATION,
    },
    Expected {
        key: "TokenUrl",
        property_type: READ_ONLY,
        phase: AUTHENTICATION,
    },
    Expected {
        key: "AuthorizationCodeUrl",
        property_type: READ_ONLY,
        phase: AUTHENTICATION,
    },
    Expected {
        key: "AuthorizationCode",
        property_type: "USER_INPUT",
        phase: CONNECTION_CREATION,
    },
    Expected {
        key: "RedirectUri",
        property_type: "USER_INPUT",
        phase: CONNECTION_CREATION,
    },
    Expected {
        key: "Scope",
        property_type: READ_ONLY,
        phase: AUTHENTICATION,
    },
    Expected {
        key: "Prompt",
        property_type: READ_ONLY,
        phase: AUTHENTICATION,
    },
    Expected {
        key: "UserManagedClientApplicationClientId",
        property_type: "USER_INPUT",
        phase: CONNECTION_CREATION,
    },
    Expected {
        key: "UserManagedClientApplicationClientSecret",
        property_type: "SECRET",
        phase: CONNECTION_CREATION,
    },
    // The reference to the client application this service registered is stated on the
    // create of a connection that authorizes through it.
    Expected {
        key: "AWSManagedClientApplicationReference",
        property_type: READ_ONLY,
        phase: CONNECTION_CREATION,
    },
    // The keys a CREATE states each of the same values under.
    Expected {
        key: "UseAWSManagedClientApplication",
        property_type: "USER_INPUT",
        phase: AUTHENTICATION,
    },
    Expected {
        key: "AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID",
        property_type: READ_ONLY,
        phase: AUTHENTICATION,
    },
    Expected {
        key: "USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET",
        property_type: "SECRET",
        phase: CONNECTION_CREATION,
    },
    Expected {
        key: "OAuthScopes",
        property_type: "USER_INPUT",
        phase: AUTHENTICATION,
    },
    Expected {
        key: "ACCESS_TOKEN",
        property_type: "SECRET",
        phase: CONNECTION_CREATION,
    },
    Expected {
        key: "REFRESH_TOKEN",
        property_type: "SECRET",
        phase: CONNECTION_CREATION,
    },
    Expected {
        key: "JWT_TOKEN",
        property_type: "SECRET",
        phase: CONNECTION_CREATION,
    },
];

/// Every OAuth2 descriptor of a shipped OAuth2 connector is the expected one, key by key, and
/// every credential of one is published as a SECRET and as nothing else: the place a
/// credential may be held instead of on the connection is the secret the configuration's own
/// `SecretArn` names, not a second type on the credential.
#[tokio::test]
async fn the_oauth2_descriptors_of_a_shipped_connector_are_the_expected_set() {
    let router = emulator();
    // A connector whose provider's endpoints the catalog publishes, and one it records none
    // for, whose caller states them instead.
    for connection_type in ["SERVICENOW", "ADOBEANALYTICS"] {
        let case = connection_type;
        let read = describe(&router, connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        let publishes_endpoints = !oauth2["TokenUrl"]["AllowedValues"].is_null();
        for Expected {
            key,
            property_type,
            phase,
        } in EXPECTED_OAUTH2
        {
            // An address the connector publishes none of is the one the caller states.
            let endpoint = ["TokenUrl", "AuthorizationCodeUrl"].contains(key);
            let (property_type, phase) = if endpoint && !publishes_endpoints {
                ("USER_INPUT", CONNECTION_CREATION)
            } else {
                (*property_type, *phase)
            };
            let descriptor = &oauth2[key];
            assert_eq!(
                descriptor.get("PropertyType").and_then(Value::as_str),
                Some(property_type),
                "case {case:?}: {key} is supplied as {property_type}, got {descriptor}"
            );
            assert_eq!(
                descriptor.get("Phase").and_then(Value::as_str),
                Some(phase),
                "case {case:?}: {key} is supplied at {phase}, got {descriptor}"
            );
            assert_eq!(
                string_list(descriptor, "PropertyTypes"),
                vec![property_type.to_string()],
                "case {case:?}: {key} states the one type it is supplied as, got {descriptor}"
            );
        }
    }
}
