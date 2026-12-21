// SPDX-License-Identifier: CC0-1.0

//! Where the credentials a connection is created with are HELD, and what becomes of them when
//! the connection goes.
//!
//! The rule under test: the credentials a `CreateConnection` states INLINE are keyed by the
//! keys the connector of the connection's type publishes
//! (`DescribeConnectionType`'s `AuthenticationConfiguration`), a key outside that set is
//! refused `InvalidInputException` and stores nothing, and the credentials it accepts are put
//! into a Secrets Manager secret GLUE OWNS — reported as the connection's `SecretArn`, named
//! under the reserved `glue!` prefix, owned by this service, and scheduled for deletion with
//! the connection. A connection that NAMES a secret of the caller's own states no credentials
//! inline: that secret is read, never written, and outlives the connection.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the connector
//! the connection is of, the credential KIND it is reached with (a credential map the connector
//! keys itself, or a user name and password), the number of credentials stated, and which key
//! outside the published set the request states.
//!
//! Glue and Secrets Manager are mounted on ONE engine, the way `core/router/src/lib.rs` mounts
//! them, so the secret a connection reports is one that service really holds: every assertion
//! about it is read back through Secrets Manager's own `DescribeSecret` and `GetSecretValue`,
//! never out of Glue's own store.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, error_code, error_message, ok, ACCOUNT_ID, REGION};

/// The service id a secret this service owns reports as its `OwningService`, which is also the
/// prefix its name carries (`glue!…`): the first label of the `glue.amazonaws.com` service
/// principal the create is made as.
const OWNING_SERVICE: &str = "glue";

/// An emulator with Glue AND Secrets Manager mounted on one shared engine, with request
/// authentication off (these tests send no real signature).
fn emulator_with_secrets_manager() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(engine),
    );
    router
}

/// One Secrets Manager call, answering its status and parsed body.
async fn secrets_call(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDGLUETEST/20260101/{REGION}/secretsmanager/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=0000000000000000000000000000000000000000000\
         000000000000000000000"
    );
    let request = smithy_server_runtime::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("secretsmanager.{operation}"))
        .header("authorization", authorization)
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the Secrets Manager request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Secrets Manager call that must succeed.
async fn secrets_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, parsed) = secrets_call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case}: Secrets Manager {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// The `AuthenticationConfiguration` a read of the connection `name` reports.
async fn read_authentication(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let read = ok(router, "GetConnection", &json!({ "Name": name })).await;
    read["Connection"]["AuthenticationConfiguration"]
        .as_object()
        .unwrap_or_else(|| {
            panic!("case {case}: a read of the connection must report its authentication, got {read}")
        });
    read["Connection"]["AuthenticationConfiguration"].clone()
}

/// The `SecretArn` the connection `name` reports, which is the handle to its credentials.
async fn reported_secret(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let authentication = read_authentication(router, case, name).await;
    authentication["SecretArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the connection must report the secret holding its credentials, got \
                 {authentication}"
            )
        })
        .to_string()
}

/// The document the secret `secret_arn` names holds, read through Secrets Manager itself.
async fn held_document(router: &MultiServiceRouter, case: &str, secret_arn: &str) -> Value {
    let value = secrets_ok(
        router,
        case,
        "GetSecretValue",
        &json!({ "SecretId": secret_arn }),
    )
    .await;
    let text = value["SecretString"].as_str().unwrap_or_else(|| {
        panic!("case {case}: the secret must hold the credentials as a string, got {value}")
    });
    serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("case {case}: the document must be JSON, got {text:?} ({error})"))
}

/// The `ConnectionInput` of a connection of `connection_type` holding `authentication`, with
/// the base address the connector publishes as its one connection property.
fn connection_input(name: &str, connection_type: &str, authentication: Value) -> Value {
    json!({
        "Name": name,
        "ConnectionType": connection_type,
        "ConnectionProperties": {},
        "AuthenticationConfiguration": authentication,
    })
}

/// One row of the inline-credentials table: the connector, the authentication the create
/// states, and the keys the secret is expected to hold it under.
struct InlineRow {
    case: &'static str,
    connection_type: &'static str,
    authentication: fn() -> Value,
    held_keys: &'static [&'static str],
}

/// The credentials a create states INLINE land in a secret Glue owns, which the connection
/// reports and which holds them under the keys the request stated them by; deleting the
/// connection schedules that secret for deletion.
///
/// The rows differ along the connector, the credential KIND (a map the connector keys itself,
/// or a user name and password) and the number of credentials stated — `DATADOG` being a
/// connector the issue behind this suite does not cite, whose catalog publishes two keys.
#[tokio::test]
async fn inline_credentials_land_in_a_glue_owned_secret() {
    let rows: &[InlineRow] = &[
        InlineRow {
            case: "apollo, the connector's own credential key",
            connection_type: "APOLLO",
            authentication: || {
                json!({
                    "AuthenticationType": "CUSTOM",
                    "CustomAuthenticationCredentials": { "apiKey": "an-apollo-key" },
                })
            },
            held_keys: &["apiKey"],
        },
        InlineRow {
            case: "adyen, whose key is spelled another way",
            connection_type: "ADYEN",
            authentication: || {
                json!({
                    "AuthenticationType": "CUSTOM",
                    "CustomAuthenticationCredentials": { "api_key": "an-adyen-key" },
                })
            },
            held_keys: &["api_key"],
        },
        InlineRow {
            case: "airship, reached with a token",
            connection_type: "AIRSHIP",
            authentication: || {
                json!({
                    "AuthenticationType": "CUSTOM",
                    "CustomAuthenticationCredentials": { "access_token": "an-airship-token" },
                })
            },
            held_keys: &["access_token"],
        },
        InlineRow {
            case: "datadog, whose connector publishes two keys",
            connection_type: "DATADOG",
            authentication: || {
                json!({
                    "AuthenticationType": "CUSTOM",
                    "CustomAuthenticationCredentials": {
                        "API_KEY": "a-datadog-key",
                        "APPLICATION_KEY": "a-datadog-application-key",
                    },
                })
            },
            held_keys: &["API_KEY", "APPLICATION_KEY"],
        },
        InlineRow {
            case: "amplitude, reached with a user name and a password",
            connection_type: "AMPLITUDE",
            authentication: || {
                json!({
                    "AuthenticationType": "BASIC",
                    "BasicAuthenticationCredentials": {
                        "Username": "an-amplitude-key",
                        "Password": "an-amplitude-secret",
                    },
                })
            },
            held_keys: &["PASSWORD", "USERNAME"],
        },
    ];

    for row in rows {
        let case = row.case;
        let router = emulator_with_secrets_manager();
        let name = format!("credentials-{}", row.connection_type.to_lowercase());
        let authentication = (row.authentication)();
        ok(
            &router,
            "CreateConnection",
            &json!({
                "ConnectionInput": connection_input(&name, row.connection_type, authentication.clone())
            }),
        )
        .await;

        // The connection reports the secret its credentials went into, and that secret is one
        // Secrets Manager really holds.
        let secret_arn = reported_secret(&router, case, &name).await;
        let described = secrets_ok(
            &router,
            case,
            "DescribeSecret",
            &json!({ "SecretId": secret_arn }),
        )
        .await;
        assert_eq!(
            described["OwningService"].as_str(),
            Some(OWNING_SERVICE),
            "case {case}: the secret must be reported as this service's own, got {described}"
        );
        let held_name = described["Name"].as_str().unwrap_or_default();
        let expected_prefix = format!("glue!{ACCOUNT_ID}-{name}-");
        assert!(
            held_name.starts_with(&expected_prefix),
            "case {case}: expected a name under the reserved prefix beginning \
             {expected_prefix:?}, got {held_name:?}"
        );
        assert!(
            held_name[expected_prefix.len()..]
                .bytes()
                .all(|digit| digit.is_ascii_digit())
                && held_name.len() > expected_prefix.len(),
            "case {case}: expected the name to close with a number, got {held_name:?}"
        );

        // It holds exactly the credentials the request stated, under the keys it stated them
        // by — nothing more and nothing renamed.
        let document = held_document(&router, case, &secret_arn).await;
        let mut keys: Vec<&str> = document
            .as_object()
            .unwrap_or_else(|| panic!("case {case}: the document is an object, got {document}"))
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        let mut expected: Vec<&str> = row.held_keys.to_vec();
        expected.sort_unstable();
        assert_eq!(
            keys, expected,
            "case {case}: expected the secret to hold {expected:?}, got {keys:?} in {document}"
        );
        for key in row.held_keys {
            assert!(
                document[*key].as_str().is_some_and(|value| !value.is_empty()),
                "case {case}: the secret must hold the credential stated under {key}, got \
                 {document}"
            );
        }

        // Deleting the connection schedules that secret for deletion: it is still resolvable,
        // and now carries the instant it is deleted at.
        ok(&router, "DeleteConnection", &json!({ "ConnectionName": name })).await;
        let after = secrets_ok(
            &router,
            case,
            "DescribeSecret",
            &json!({ "SecretId": secret_arn }),
        )
        .await;
        assert!(
            after.get("DeletedDate").is_some_and(|deleted| !deleted.is_null()),
            "case {case}: the deleted connection's secret must be scheduled for deletion, got \
             {after}"
        );
    }
}

/// One row of the refusal table: the connector, the credential map the create states, and the
/// keys the refusal must name.
struct RefusedRow {
    case: &'static str,
    connection_type: &'static str,
    credentials: fn() -> Value,
    named: &'static str,
}

/// A credential key the connector does not publish is refused, the refusal names exactly the
/// keys it could not place, and nothing is stored: no connection, and no secret.
///
/// The rows differ along the connector, whether the request also states a key the connector DOES
/// publish, how many unpublished keys it states, and whether the key is one a NEIGHBOURING
/// connector publishes — the last being the case a client is most likely to send.
#[tokio::test]
async fn a_credential_key_the_connector_does_not_publish_is_refused() {
    let rows: &[RefusedRow] = &[
        RefusedRow {
            case: "apollo, a key no connector publishes",
            connection_type: "APOLLO",
            credentials: || json!({ "token": "a-token" }),
            named: "token",
        },
        RefusedRow {
            case: "apollo, an unpublished key beside the published one",
            connection_type: "APOLLO",
            credentials: || json!({ "apiKey": "a-key", "token": "a-token" }),
            named: "token",
        },
        RefusedRow {
            case: "adyen, the key a neighbouring connector publishes",
            connection_type: "ADYEN",
            credentials: || json!({ "apiKey": "a-key" }),
            named: "apiKey",
        },
        RefusedRow {
            case: "airship, the key another connector publishes",
            connection_type: "AIRSHIP",
            credentials: || json!({ "api_key": "a-key" }),
            named: "api_key",
        },
        RefusedRow {
            case: "datadog, two keys outside the published pair",
            connection_type: "DATADOG",
            credentials: || json!({ "apiKey": "a-key", "token": "a-token" }),
            named: "apiKey, token",
        },
    ];

    for row in rows {
        let case = row.case;
        let router = emulator_with_secrets_manager();
        let name = format!("refused-{}", row.connection_type.to_lowercase());
        let authentication = json!({
            "AuthenticationType": "CUSTOM",
            "CustomAuthenticationCredentials": (row.credentials)(),
        });
        let (status, body) = call(
            &router,
            "CreateConnection",
            &json!({ "ConnectionInput": connection_input(&name, row.connection_type, authentication) }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected the create to be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            format!("[{} are not allowed in the request object.]", row.named),
            "case {case}: the refusal must name the keys the connector has no place for"
        );

        // Nothing was stored: the connection does not exist, and no secret was left behind.
        let (read_status, read_body) = call(&router, "GetConnection", &json!({ "Name": name })).await;
        assert_eq!(
            read_status, 400,
            "case {case}: the refused create must store no connection, got {read_status} with \
             {read_body}"
        );
        let listed = secrets_ok(&router, case, "ListSecrets", &json!({})).await;
        let secrets = listed["SecretList"].as_array().cloned().unwrap_or_default();
        assert!(
            secrets.is_empty(),
            "case {case}: the refused create must leave no secret behind, got {listed}"
        );
    }
}

/// A connection that NAMES a secret of the caller's own reports that secret and leaves it
/// intact: the create writes nothing into it, and deleting the connection leaves it standing.
///
/// The rows differ along the credential kind the named secret holds, which is what a client
/// chooses between when it holds its own secret.
#[tokio::test]
async fn a_connection_naming_the_callers_own_secret_leaves_it_intact() {
    // (case, connection type, the authentication type the connection names)
    let rows: &[(&str, &str, &str)] = &[
        ("apollo, a connector keyed credential", "APOLLO", "CUSTOM"),
        ("amplitude, a user name and password", "AMPLITUDE", "BASIC"),
    ];

    for (case, connection_type, authentication_type) in rows {
        let router = emulator_with_secrets_manager();
        let secret_name = format!("my-own-{}", connection_type.to_lowercase());
        let held = json!({ "apiKey": "the-caller-s-own-key" }).to_string();
        let created = secrets_ok(
            &router,
            case,
            "CreateSecret",
            &json!({
                "Name": secret_name,
                "SecretString": held,
                // "If you generate a raw HTTP request ... you must generate a
                // ClientRequestToken" (`CreateSecretRequest$ClientRequestToken`), inside its
                // modelled 32..64 length.
                "ClientRequestToken": "11111111-2222-4333-8444-555555555555",
            }),
        )
        .await;
        let secret_arn = created["ARN"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: CreateSecret reports the ARN it minted, got {created}"))
            .to_string();

        let name = format!("references-{}", connection_type.to_lowercase());
        ok(
            &router,
            "CreateConnection",
            &json!({
                "ConnectionInput": connection_input(
                    &name,
                    connection_type,
                    json!({
                        "AuthenticationType": authentication_type,
                        "SecretArn": secret_arn,
                    }),
                )
            }),
        )
        .await;

        // The connection reports the caller's own secret, and that secret is untouched: it
        // still holds exactly what the caller put in it, under no owning service of ours.
        assert_eq!(
            reported_secret(&router, case, &name).await,
            secret_arn,
            "case {case}: the connection must report the secret the create named"
        );
        let document = held_document(&router, case, &secret_arn).await;
        assert_eq!(
            document,
            json!({ "apiKey": "the-caller-s-own-key" }),
            "case {case}: the caller's own secret must be left as it was"
        );
        let described = secrets_ok(
            &router,
            case,
            "DescribeSecret",
            &json!({ "SecretId": secret_arn }),
        )
        .await;
        assert!(
            described.get("OwningService").is_none_or(Value::is_null),
            "case {case}: the caller's own secret is owned by no service, got {described}"
        );

        // And it outlives the connection: only a secret Glue owns goes with one.
        ok(&router, "DeleteConnection", &json!({ "ConnectionName": name })).await;
        let after = secrets_ok(
            &router,
            case,
            "DescribeSecret",
            &json!({ "SecretId": secret_arn }),
        )
        .await;
        assert!(
            after.get("DeletedDate").is_none_or(Value::is_null),
            "case {case}: the caller's own secret must stand after the connection is deleted, \
             got {after}"
        );
    }
}

/// An update that restates a connection's inline credentials writes them into the SAME secret
/// Glue owns, so the handle a client read before the update resolves to the credentials after
/// it — and an update stating a key the connector does not publish is refused and changes
/// nothing.
#[tokio::test]
async fn an_update_rewrites_the_credentials_in_the_connection_s_own_secret() {
    let case = "apollo, re-keyed by an update";
    let router = emulator_with_secrets_manager();
    let name = "updated-apollo";
    let input = |key: &str, value: &str| {
        connection_input(
            name,
            "APOLLO",
            json!({
                "AuthenticationType": "CUSTOM",
                "CustomAuthenticationCredentials": { key: value },
            }),
        )
    };
    ok(
        &router,
        "CreateConnection",
        &json!({ "ConnectionInput": input("apiKey", "the-first-key") }),
    )
    .await;
    let secret_arn = reported_secret(&router, case, name).await;

    ok(
        &router,
        "UpdateConnection",
        &json!({ "Name": name, "ConnectionInput": input("apiKey", "the-second-key") }),
    )
    .await;
    assert_eq!(
        reported_secret(&router, case, name).await,
        secret_arn,
        "case {case}: the connection keeps the handle it was created with"
    );
    assert_eq!(
        held_document(&router, case, &secret_arn).await,
        json!({ "apiKey": "the-second-key" }),
        "case {case}: the secret must hold what the update stated"
    );

    // The key space is the same one the create is held to.
    let (status, body) = call(
        &router,
        "UpdateConnection",
        &json!({ "Name": name, "ConnectionInput": input("token", "a-token") }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case}: an update stating an unpublished key is refused, got {status} with {body}"
    );
    assert_eq!(
        error_message(&body),
        "[token are not allowed in the request object.]",
        "case {case}: the update is refused in the same words the create is"
    );
    assert_eq!(
        held_document(&router, case, &secret_arn).await,
        json!({ "apiKey": "the-second-key" }),
        "case {case}: the refused update must leave the credentials as they were"
    );

    // An update that states the definition a READ reports — which carries the connection's own
    // `SecretArn` and, since no read answers credentials, nothing inline — keeps that secret:
    // the connection still reports it and it still holds the credentials.
    let read_back = read_authentication(&router, case, name).await;
    ok(
        &router,
        "UpdateConnection",
        &json!({
            "Name": name,
            "ConnectionInput": {
                "Name": name,
                "ConnectionType": "APOLLO",
                "ConnectionProperties": {},
                "AuthenticationConfiguration": {
                    "AuthenticationType": read_back["AuthenticationType"],
                    "SecretArn": read_back["SecretArn"],
                },
            }
        }),
    )
    .await;
    assert_eq!(
        reported_secret(&router, case, name).await,
        secret_arn,
        "case {case}: replaying the definition a read reports keeps the connection's own secret"
    );
    assert_eq!(
        held_document(&router, case, &secret_arn).await,
        json!({ "apiKey": "the-second-key" }),
        "case {case}: and leaves the credentials it holds alone"
    );
    let described = secrets_ok(
        &router,
        case,
        "DescribeSecret",
        &json!({ "SecretId": secret_arn }),
    )
    .await;
    assert!(
        described.get("DeletedDate").is_none_or(Value::is_null),
        "case {case}: a secret the connection still reports must not be on its way out, got \
         {described}"
    );
}
