// SPDX-License-Identifier: CC0-1.0

//! What `CreateDocument` ADMITS, and what it refuses before a document is minted.
//!
//! The rules under test, each stated over a table whose rows differ along what the rule
//! generalises over — the name, the document type, the format, the schema version the content
//! declares and the work its steps name:
//!
//! 1. **A reserved name prefix is the exact string a name begins with.** Systems Manager keeps
//!    the prefixes it publishes its own documents under; a customer name that merely OPENS with
//!    one of those families and carries on with other characters is a name a caller may
//!    register.
//! 2. **A format and a type hold together or the body is no document of that type.** A type
//!    whose content is a Systems Manager schema document cannot be written as free text, and
//!    the one type whose content is not a document tree cannot be written as anything else.
//! 3. **A body past the legacy schema states its document type.** The documented default
//!    belongs to the legacy generation; a later generation is a schema several types share.
//! 4. **A step names work Systems Manager publishes.** The agent plugins and the Automation
//!    actions are published, closed vocabularies.
//! 5. **An AppConfig configuration names the document that validates it.**
//! 6. **A schema version holds for the types written in it.**
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — so nothing here reaches into the state struct.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router};

/// A schema 2.2 command body, the generation most of the rows below are written in.
fn command_body(description: &str) -> String {
    format!(
        r#"{{"schemaVersion":"2.2","description":"{description}","mainSteps":[{{"name":"run",
            "action":"aws:runShellScript","inputs":{{"runCommand":["echo hi"]}}}}]}}"#
    )
}

/// A schema 1.2 command body: the LEGACY generation, whose steps are the `runtimeConfig`
/// plugin entries.
fn legacy_body(description: &str) -> String {
    format!(
        r#"{{"schemaVersion":"1.2","description":"{description}",
            "runtimeConfig":{{"aws:runShellScript":{{"properties":[]}}}}}}"#
    )
}

/// An iCalendar body, which is what a Change Calendar document's content is.
const CALENDAR_BODY: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nSUMMARY:window\r\nEND:VCALENDAR";

/// An AppConfig configuration body, which declares no Systems Manager schema at all.
const CONFIGURATION_BODY: &str = r#"{"flags":{"newCheckout":{"enabled":true}}}"#;

/// An AppConfig configuration SCHEMA body.
const CONFIGURATION_SCHEMA_BODY: &str =
    r#"{"$schema":"http://json-schema.org/draft-07/schema#","type":"object"}"#;

/// `CreateDocument` with `body`, returning `(status, body)`.
async fn create(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "CreateDocument", body).await
}

/// RULE 1: the document-name prefixes Systems Manager reserves are the exact strings a name
/// begins with — the `aws-` family with its separator, and the words `amazon` and `amzn` —
/// whatever their case; a name that opens with one of those families and carries on with other
/// characters is registered.
///
/// The rows differ along which family the name opens with, whether the separator follows it,
/// and the case the name is written in.
#[tokio::test]
async fn a_reserved_prefix_is_the_exact_string_a_name_begins_with() {
    let router = router();

    // (case, the name, whether the create is refused)
    let rows: &[(&str, &str, bool)] = &[
        ("the aws family with its separator", "aws-MyDocument", true),
        ("the same name upper case", "AWS-MyDocument", true),
        ("the amazon word", "amazonMyDocument", true),
        ("the amazon word, capitalised", "AmazonMyDocument", true),
        ("the amzn word", "amzn-MyDocument", true),
        ("a service family with its separator", "AWSEC2-MyDocument", true),
        ("another service family", "AWSSupport-MyDocument", true),
        (
            "a third service family",
            "AWSConfigRemediation-MyDocument",
            true,
        ),
        ("a name that only opens with the aws family", "awsx-MyDocument", false),
        (
            "a name that only opens with a service family",
            "AWSEC2x-MyDocument",
            false,
        ),
        (
            "another name that only opens with a service family",
            "AWSSupportx-MyDocument",
            false,
        ),
        ("a name carrying a family later on", "MyDocument-aws", false),
        ("a name resembling one", "Awesome.Document", false),
    ];

    for (case, name, refused) in rows {
        let (status, response) = create(
            &router,
            &json!({
                "Name": name,
                "Content": command_body(case),
                "DocumentType": "Command",
            }),
        )
        .await;
        if *refused {
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ValidationException"),
                "case {case:?} ({name}): a reserved prefix is refused, got {status} {response}"
            );
            assert!(
                error_message(&response).contains(name),
                "case {case:?}: the refusal states the name the request asked for, got {response}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?} ({name}): a customer name is registered, got {status} {response}"
            );
        }
    }
}

/// One format-pairing row: the case, the document type, the format, the content, and the
/// refusal `(code, message)` the pairing is answered with — `None` for one that is served.
type PairingRow<'a> = (&'a str, &'a str, &'a str, String, Option<(&'a str, String)>);

/// RULE 2: the format and the type decide the body together — a type whose content is a
/// Systems Manager schema document is refused as free text (the request's own members cannot
/// hold together), and the type whose content is an iCalendar body is refused in a format that
/// reads a document tree (the content could never be that calendar).
///
/// The rows differ along the document type, the format and which half of the rule they break.
#[tokio::test]
async fn a_format_the_document_type_cannot_be_written_in_is_refused() {
    let router = router();

    let rows: Vec<PairingRow<'_>> = vec![
        (
            "a command document as free text",
            "Command",
            "TEXT",
            command_body("a command as text"),
            Some((
                "ValidationException",
                "Invalid document format: TEXT".to_string(),
            )),
        ),
        (
            "a runbook as free text",
            "Automation",
            "TEXT",
            "schemaVersion: '0.3'\nmainSteps: []\n".to_string(),
            Some((
                "ValidationException",
                "Invalid document format: TEXT".to_string(),
            )),
        ),
        (
            "a session document as free text",
            "Session",
            "TEXT",
            r#"{"schemaVersion":"1.0","sessionType":"Standard_Stream"}"#.to_string(),
            Some((
                "ValidationException",
                "Invalid document format: TEXT".to_string(),
            )),
        ),
        (
            "a calendar entry as JSON",
            "ChangeCalendar",
            "JSON",
            CALENDAR_BODY.to_string(),
            Some((
                "InvalidDocumentContent",
                "Document format 'JSON' is not supported.".to_string(),
            )),
        ),
        (
            "a calendar entry as YAML",
            "ChangeCalendar",
            "YAML",
            CALENDAR_BODY.to_string(),
            Some((
                "InvalidDocumentContent",
                "Document format 'YAML' is not supported.".to_string(),
            )),
        ),
        (
            "a calendar entry as free text",
            "ChangeCalendar",
            "TEXT",
            CALENDAR_BODY.to_string(),
            None,
        ),
        (
            "a configuration schema as free text",
            "ApplicationConfigurationSchema",
            "TEXT",
            CONFIGURATION_SCHEMA_BODY.to_string(),
            None,
        ),
        (
            "a command document as JSON",
            "Command",
            "JSON",
            command_body("a command as JSON"),
            None,
        ),
    ];

    for (index, (case, document_type, format, content, refusal)) in rows.into_iter().enumerate() {
        let (status, response) = create(
            &router,
            &json!({
                "Name": format!("FormatPairing{index}"),
                "Content": content,
                "DocumentType": document_type,
                "DocumentFormat": format,
            }),
        )
        .await;
        match refusal {
            Some((code, message)) => {
                assert_eq!(
                    (status, error_code(&response), error_message(&response)),
                    (400, code.to_string(), message.clone()),
                    "case {case:?}: expected 400 {code} {message:?}, got {status} {response}"
                );
                assert!(
                    response["DocumentDescription"].is_null(),
                    "case {case:?}: a refused create reports no document, got {response}"
                );
            }
            None => assert_eq!(
                status, 200,
                "case {case:?}: the pairing is served, got {status} {response}"
            ),
        }
    }
}

/// RULE 3: a body in a generation past the legacy one states the document's type — the
/// documented default is the legacy generation's — and the refusal names the schema version
/// the CONTENT declared.
///
/// The rows differ along the generation the body declares and whether the request states a
/// type.
#[tokio::test]
async fn a_body_past_the_legacy_schema_states_its_document_type() {
    let router = router();

    // (case, the content, the type the request states, the schema version a refusal names)
    let rows: Vec<(&str, String, Option<&str>, Option<&str>)> = vec![
        (
            "a 2.2 body naming no type",
            command_body("no type"),
            None,
            Some("2.2"),
        ),
        (
            "a 2.0 body naming no type",
            r#"{"schemaVersion":"2.0","mainSteps":[]}"#.to_string(),
            None,
            Some("2.0"),
        ),
        (
            "a 0.3 body naming no type",
            r#"{"schemaVersion":"0.3","mainSteps":[]}"#.to_string(),
            None,
            Some("0.3"),
        ),
        (
            "the legacy 1.2 body, which the default belongs to",
            legacy_body("the legacy generation"),
            None,
            None,
        ),
        (
            "a 2.2 body naming its type",
            command_body("a stated type"),
            Some("Command"),
            None,
        ),
        (
            "a body declaring no schema version at all",
            CONFIGURATION_SCHEMA_BODY.to_string(),
            Some("ApplicationConfigurationSchema"),
            None,
        ),
    ];

    for (index, (case, content, document_type, refused_version)) in rows.into_iter().enumerate() {
        let mut body = json!({
            "Name": format!("TypeForSchema{index}"),
            "Content": content,
        });
        if let Some(document_type) = document_type {
            body["DocumentType"] = json!(document_type);
        }
        let (status, response) = create(&router, &body).await;
        match refused_version {
            Some(version) => {
                let expected = format!("Document type is required for schema version {version}");
                assert_eq!(
                    (status, error_code(&response), error_message(&response)),
                    (400, "InvalidDocumentSchemaVersion".to_string(), expected.clone()),
                    "case {case:?}: expected 400 {expected:?}, got {status} {response}"
                );
            }
            None => assert_eq!(
                status, 200,
                "case {case:?}: the create is served, got {status} {response}"
            ),
        }
    }
}

/// RULE 4: a step names the work Systems Manager performs for it — an agent plugin or an
/// Automation action — and a step naming work it publishes nothing for is refused with the
/// name the step declared.
///
/// The rows differ along the generation the steps are declared in (the `mainSteps` of a 2.x or
/// 0.3 body, the `runtimeConfig` plugin entries of a 1.2 one), the vocabulary the step draws
/// on, and whether the name is published.
#[tokio::test]
async fn a_step_naming_unpublished_work_is_refused() {
    let router = router();

    // (case, the document type, the content, the action a refusal names)
    let rows: Vec<(&str, &str, String, Option<&str>)> = vec![
        (
            "a command step naming an unpublished plugin",
            "Command",
            r#"{"schemaVersion":"2.2","mainSteps":[{"name":"run",
                "action":"aws:doesNotExist","inputs":{}}]}"#
                .to_string(),
            Some("aws:doesNotExist"),
        ),
        (
            "a legacy plugin entry naming an unpublished plugin",
            "Command",
            r#"{"schemaVersion":"1.2","runtimeConfig":{"aws:doesNotExist":{"properties":[]}}}"#
                .to_string(),
            Some("aws:doesNotExist"),
        ),
        (
            "a runbook step naming an unpublished action",
            "Automation",
            r#"{"schemaVersion":"0.3","mainSteps":[{"name":"run",
                "action":"aws:somethingNobodyPublishes","inputs":{}}]}"#
                .to_string(),
            Some("aws:somethingNobodyPublishes"),
        ),
        (
            "a command step naming a published plugin",
            "Command",
            command_body("a published plugin"),
            None,
        ),
        (
            "a runbook step naming a published action",
            "Automation",
            r#"{"schemaVersion":"0.3","mainSteps":[{"name":"wait",
                "action":"aws:sleep","inputs":{"Duration":"PT0S"}}]}"#
                .to_string(),
            None,
        ),
        (
            "a legacy plugin entry naming a published plugin",
            "Command",
            legacy_body("a published legacy plugin"),
            None,
        ),
    ];

    for (index, (case, document_type, content, unpublished)) in rows.into_iter().enumerate() {
        let (status, response) = create(
            &router,
            &json!({
                "Name": format!("StepVocabulary{index}"),
                "Content": content,
                "DocumentType": document_type,
            }),
        )
        .await;
        match unpublished {
            Some(action) => {
                let expected = format!("Unknown plugin name: {action}");
                assert_eq!(
                    (status, error_code(&response), error_message(&response)),
                    (400, "InvalidDocumentContent".to_string(), expected.clone()),
                    "case {case:?}: expected 400 {expected:?}, got {status} {response}"
                );
            }
            None => assert_eq!(
                status, 200,
                "case {case:?}: the body is stored, got {status} {response}"
            ),
        }
    }
}

/// RULE 5: an AppConfig configuration is validated against another document, so a create that
/// names none is refused — while the schema document it is validated against, and every other
/// type, is created without naming one.
#[tokio::test]
async fn an_appconfig_configuration_names_the_document_that_validates_it() {
    let router = router();
    let schema = "ValidatingSchema";
    let (status, response) = create(
        &router,
        &json!({
            "Name": schema,
            "Content": CONFIGURATION_SCHEMA_BODY,
            "DocumentType": "ApplicationConfigurationSchema",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the schema a configuration requires is created without requiring one itself, got \
         {status} {response}"
    );

    let (status, response) = create(
        &router,
        &json!({
            "Name": "ConfigurationWithoutRequires",
            "Content": CONFIGURATION_BODY,
            "DocumentType": "ApplicationConfiguration",
        }),
    )
    .await;
    let expected = "DocumentRequires cannot be empty when creating a document of type \
                    ApplicationConfiguration";
    assert_eq!(
        (status, error_code(&response), error_message(&response)),
        (400, "ValidationException".to_string(), expected.to_string()),
        "a configuration naming no required document is refused, got {status} {response}"
    );

    let (status, response) = create(
        &router,
        &json!({
            "Name": "ConfigurationWithRequires",
            "Content": CONFIGURATION_BODY,
            "DocumentType": "ApplicationConfiguration",
            "Requires": [{ "Name": schema }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a configuration naming the document that validates it is created, got {status} \
         {response}"
    );
}

/// RULE 6: a schema version holds for the document types written in it — the 1.0 generation is
/// the command and session schema's, and the 2.x generations are shared.
///
/// The rows differ along the type and the generation the body declares.
#[tokio::test]
async fn a_schema_version_holds_for_the_types_written_in_it() {
    let router = router();

    // (case, the document type, the schema version, the content, whether it is served)
    let rows: Vec<(&str, &str, &str, String, bool)> = vec![
        (
            "the first command generation",
            "Command",
            "1.0",
            r#"{"schemaVersion":"1.0","description":"the first generation"}"#.to_string(),
            true,
        ),
        (
            "the 2.x policy generation",
            "Policy",
            "2.2",
            r#"{"schemaVersion":"2.2","mainSteps":[{"name":"gather",
                "action":"aws:softwareInventory","inputs":{}}]}"#
                .to_string(),
            true,
        ),
        (
            "the 1.0 generation for a policy document",
            "Policy",
            "1.0",
            r#"{"schemaVersion":"1.0","description":"not a policy generation"}"#.to_string(),
            false,
        ),
        (
            "a runbook generation for a command document",
            "Command",
            "0.3",
            r#"{"schemaVersion":"0.3","mainSteps":[]}"#.to_string(),
            false,
        ),
    ];

    for (index, (case, document_type, schema_version, content, served)) in
        rows.into_iter().enumerate()
    {
        let (status, response) = create(
            &router,
            &json!({
                "Name": format!("SchemaForType{index}"),
                "Content": content,
                "DocumentType": document_type,
            }),
        )
        .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: the pairing is served, got {status} {response}"
            );
            assert_eq!(
                response["DocumentDescription"]["SchemaVersion"],
                json!(schema_version),
                "case {case:?}: the create reports the version the content declared, got \
                 {response}"
            );
        } else {
            let expected = format!(
                "{schema_version} is not a valid schema version for {document_type} document type"
            );
            assert_eq!(
                (status, error_code(&response), error_message(&response)),
                (400, "InvalidDocumentSchemaVersion".to_string(), expected.clone()),
                "case {case:?}: expected 400 {expected:?}, got {status} {response}"
            );
        }
    }
}
