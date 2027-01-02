// SPDX-License-Identifier: CC0-1.0

//! How a connection DEFINITION's `ConnectionType` is resolved by the operations that WRITE one
//! — `CreateConnection` and `UpdateConnection` — and what a name the account cannot use is
//! refused with.
//!
//! RULE: a definition's `ConnectionType` is resolved against the connection types the account
//! can use AT THE TIME OF THE CALL — the connectors the service ships plus the custom types this
//! account registered and has not deleted — in the namespace the name belongs to, exactly as a
//! READ of a connection type resolves it: a name carrying the prefix a registration must name
//! its type with (`RegisterConnectionTypeRequest$ConnectionType`: "must be prefixed with "REST-"
//! to indicate it is a REST-based connector") is a record of this account's own registry, so one
//! it holds nothing under — never registered, or removed by `DeleteConnectionType` — is refused
//! with the operation's modelled `InvalidInputException` at HTTP 400 stating that the connection
//! type does not exist, and never as a value outside an enumerated set, because no enumerated
//! type can hold a name a caller writes at runtime. Only a name OUTSIDE that namespace could
//! have come from the value set the model declares, and that one is refused as a value outside
//! it.
//!
//! The connections already created with a custom type are a record of the CONNECTION and not of
//! the type, so they stay exactly as they were once the type is deleted — which is what makes
//! the refusal of the later create the only thing that changes.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: the operation (the create and the
//! update), whether the name was registered and then deleted or never registered at all, how the
//! name is spelled (its case, a space the member's pattern admits, one character past the prefix,
//! the published 255-character ceiling) and which namespace it is in.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::connection_type_namespace_absence::{assert_refused, registration, DOES_NOT_EXIST, PREFIX};
use crate::wire::{call, constraint_message, emulator, error_code, error_message, ok};

/// The published maximum of a connection type's name: "must be between 1 and 255 characters"
/// (`RegisterConnectionTypeRequest$ConnectionType`, which targets `NameString`, length 1..255).
const MAX_CONNECTION_TYPE_LENGTH: usize = 255;

/// Connectors the SERVICE ships, from the modelled `ConnectionType` value set
/// (`smithy_query(query="shape",shape="ConnectionType")`): a create naming one of them is served
/// whatever this account has registered.
const SHIPPED: [&str; 4] = ["JDBC", "SALESFORCE", "MYSQL", "POSTGRESQL"];

/// The whole `CreateConnection`/`UpdateConnection` definition for one name and one type — only
/// those two vary between rows, so what a row asserts is about the type alone.
fn definition(name: &str, connection_type: &str) -> Value {
    json!({
        "Name": name,
        "ConnectionType": connection_type,
        "ConnectionProperties": { "Url": "https://inventory.example.test" },
    })
}

/// The create of a connection named `name` of `connection_type`.
fn create_request(name: &str, connection_type: &str) -> Value {
    json!({ "ConnectionInput": definition(name, connection_type) })
}

/// The update of the connection named `name` to `connection_type`.
fn update_request(name: &str, connection_type: &str) -> Value {
    json!({ "Name": name, "ConnectionInput": definition(name, connection_type) })
}

/// The connection type a read of the connection `name` reports, or `None` where this catalog
/// holds no connection under that name.
async fn stored_connection_type(router: &MultiServiceRouter, name: &str) -> Option<String> {
    let (status, body) = call(router, "GetConnection", &json!({ "Name": name })).await;
    if status != 200 {
        return None;
    }
    body["Connection"]["ConnectionType"]
        .as_str()
        .map(str::to_string)
}

/// Assert that `operation` refuses `request` as a connection type that does not exist: HTTP 400,
/// the modelled `InvalidInputException`, and the sentence in full — which names nothing of the
/// request, so the type the request asked for appears nowhere in it.
async fn assert_does_not_exist(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
    connection_type: &str,
) {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 400,
        "case {case:?} ({connection_type:?}): {operation} must answer 400, got {status} with \
         {body}"
    );
    assert!(
        error_code(&body).ends_with("InvalidInputException"),
        "case {case:?} ({connection_type:?}): {operation} must answer InvalidInputException, got \
         {:?} in {body}",
        error_code(&body)
    );
    assert_eq!(
        error_message(&body),
        DOES_NOT_EXIST,
        "case {case:?} ({connection_type:?}): expected Message {DOES_NOT_EXIST:?}, got {:?}",
        error_message(&body)
    );
    assert!(
        !error_message(&body).contains(connection_type),
        "case {case:?} ({connection_type:?}): the refusal names nothing of the request, got {:?}",
        error_message(&body)
    );
}

/// The names in the CUSTOM namespace this suite writes definitions of, and whether the row
/// registers the type and deletes it again before the write under test.
fn custom_namespace_rows() -> Vec<(&'static str, String, bool)> {
    vec![
        (
            "a type registered and then deleted",
            format!("{PREFIX}ORDERS-SOURCE"),
            true,
        ),
        (
            "a mixed-case type registered and then deleted",
            format!("{PREFIX}Mixed-Case-Source"),
            true,
        ),
        (
            "a name at the published ceiling, registered and then deleted",
            format!(
                "{PREFIX}{}",
                "n".repeat(MAX_CONNECTION_TYPE_LENGTH - PREFIX.len())
            ),
            true,
        ),
        (
            "the shortest name past the prefix, registered and then deleted",
            format!("{PREFIX}a"),
            true,
        ),
        (
            "a name nothing ever registered",
            format!("{PREFIX}NEVER-REGISTERED"),
            false,
        ),
        (
            "a name carrying a space that nothing registered",
            format!("{PREFIX}two words"),
            false,
        ),
    ]
}

/// RULE: a create whose `ConnectionType` names a custom type this account holds no registration
/// under is refused as a connection type that does not exist, writes nothing, and leaves the
/// connections created while the type WAS registered exactly as they were.
#[tokio::test]
async fn a_create_naming_an_unheld_custom_connection_type_states_that_it_does_not_exist() {
    let router = emulator();

    for (index, (case, connection_type, registered)) in custom_namespace_rows().iter().enumerate() {
        let live = format!("live-{index}");
        if *registered {
            ok(&router, "RegisterConnectionType", &registration(connection_type)).await;
            // While the registration stands, a create of that very type is SERVED: the set the
            // write resolves against is the account's, not the model's.
            ok(&router, "CreateConnection", &create_request(&live, connection_type)).await;
            assert_eq!(
                stored_connection_type(&router, &live).await.as_deref(),
                Some(connection_type.as_str()),
                "case {case:?}: a connection of a registered custom type must read back with it"
            );
            ok(
                &router,
                "DeleteConnectionType",
                &json!({ "ConnectionType": connection_type }),
            )
            .await;
        }

        // The READ of the type and the WRITE of a definition naming it now agree: both resolve
        // the name in the account's own registry and report the same absence.
        assert_refused(&router, case, connection_type, DOES_NOT_EXIST).await;
        let late = format!("late-{index}");
        assert_does_not_exist(
            &router,
            case,
            "CreateConnection",
            &create_request(&late, connection_type),
            connection_type,
        )
        .await;
        assert_eq!(
            stored_connection_type(&router, &late).await,
            None,
            "case {case:?}: a refused create must write nothing"
        );

        if *registered {
            assert_eq!(
                stored_connection_type(&router, &live).await.as_deref(),
                Some(connection_type.as_str()),
                "case {case:?}: the connection created of that type must be left as it was"
            );
        }
    }
}

/// RULE: the same resolution on the UPDATE of a connection's definition — a type the account no
/// longer holds is refused with that same sentence, and the stored definition is left as it was.
#[tokio::test]
async fn an_update_naming_an_unheld_custom_connection_type_leaves_the_definition_as_it_was() {
    let router = emulator();
    let custom = format!("{PREFIX}UPDATE-TARGET");

    ok(&router, "RegisterConnectionType", &registration(&custom)).await;
    ok(&router, "CreateConnection", &create_request("updated", "JDBC")).await;
    // The update resolves the same set the create does, so while the registration stands it is
    // served and the definition it wrote is what a later read reports.
    ok(&router, "UpdateConnection", &update_request("updated", &custom)).await;
    assert_eq!(
        stored_connection_type(&router, "updated").await.as_deref(),
        Some(custom.as_str()),
        "the update to a registered custom type must be stored"
    );

    ok(
        &router,
        "DeleteConnectionType",
        &json!({ "ConnectionType": &custom }),
    )
    .await;

    for round in 1..=2 {
        assert_does_not_exist(
            &router,
            &format!("the update after the delete, round {round}"),
            "UpdateConnection",
            &update_request("updated", &custom),
            &custom,
        )
        .await;
        assert_eq!(
            stored_connection_type(&router, "updated").await.as_deref(),
            Some(custom.as_str()),
            "round {round}: a refused update must leave the stored definition as it was"
        );
    }
}

/// RULE: a name OUTSIDE the custom namespace could only have come from the value set the model
/// declares, so a create naming one the service publishes no connector under is refused as a
/// value outside that set — at the member Glue's own request model spells — while each connector
/// the service ships is served and reads back.
#[tokio::test]
async fn a_type_outside_the_custom_namespace_is_judged_against_the_modelled_value_set() {
    let router = emulator();

    for connection_type in SHIPPED {
        let name = format!("shipped-{connection_type}");
        ok(
            &router,
            "CreateConnection",
            &create_request(&name, connection_type),
        )
        .await;
        assert_eq!(
            stored_connection_type(&router, &name).await.as_deref(),
            Some(connection_type),
            "case the shipped connector {connection_type:?}: the create must be served and read \
             back"
        );
    }

    // (case, the type the create names) — each outside the custom namespace and named by no
    // connector the service publishes.
    let outside: Vec<(&str, String)> = vec![
        ("a published connector in lower case", "jdbc".to_string()),
        ("a token no connector carries", "NOSUCHTYPE".to_string()),
        ("the prefix without its hyphen", "REST".to_string()),
        (
            "a name at the published ceiling",
            "T".repeat(MAX_CONNECTION_TYPE_LENGTH),
        ),
    ];
    for (index, (case, connection_type)) in outside.iter().enumerate() {
        let name = format!("outside-{index}");
        let (status, body) = call(
            &router,
            "CreateConnection",
            &create_request(&name, connection_type),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("ValidationException"),
            "case {case:?}: expected the constraint refusal's own class, got {:?} in {body}",
            error_code(&body)
        );
        // The clause names the value the caller sent, the member Glue's own request model spells
        // for it, and the set the value had to come from.
        let opening = format!(
            "1 validation error detected: Value '{connection_type}' at \
             'connection.connectionType' failed to satisfy constraint: Member must satisfy enum \
             value set: ["
        );
        let stated = constraint_message(&body);
        assert!(
            stated.starts_with(&opening),
            "case {case:?}: expected a clause opening {opening:?}, got {stated:?}"
        );
        assert!(
            stated.ends_with(']') && stated.contains("JDBC"),
            "case {case:?}: the clause must state the published value set, got {stated:?}"
        );
        assert_eq!(
            stored_connection_type(&router, &name).await,
            None,
            "case {case:?}: a refused create must write nothing"
        );
    }
}
