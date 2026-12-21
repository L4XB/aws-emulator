// SPDX-License-Identifier: CC0-1.0

//! The rules a threat model's CONFIGURATION must satisfy are properties of the stored
//! record rather than of one operation, so every operation that writes a threat model
//! enforces them identically, end to end over the wire through the real router
//! (`crate::support`).
//!
//! The rules this suite owns, each asserted on `CreateThreatModel` and on
//! `UpdateThreatModel` with the SAME input and compared answer against answer:
//!
//! * the title rule — a title opens with a letter or a digit, carries only letters,
//!   digits, hyphens, underscores and forward slashes, and is at most the published
//!   ceiling of characters — so a title outside it is refused with HTTP 400
//!   `ValidationException` and the one fixed sentence that states the rule, whichever
//!   operation would have written it;
//! * the analysable-input rule — a stored configuration names at least one of
//!   `scopeDocs`, `assets.sourceCode` or `assets.integratedRepositories` — so a
//!   configuration naming none of those three paths is refused with HTTP 400
//!   `ValidationException` and the one fixed sentence that states exactly those paths,
//!   whichever operation would have written it.
//!
//! And in both cases a refused write writes NOTHING: the stored record a batch read
//! reports is identical, member for member, before and after the refusal.
//!
//! The rows of each table differ along the dimension the rule generalises over: for the
//! title, which character puts it outside the accepted set, where that character sits and
//! its length at and past the ceiling; for the inputs, which asset list the configuration
//! names, how many it names, and whether the lists it names are empty.

use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::MAX_THREAT_MODEL_TITLE_LENGTH;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{call, emulator, member, ok, threat_model_title, Answer};

/// The IAM role the agent space of this suite associates with itself
/// (`AWSResources$iamRoles`), and so the role a threat model created in it may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModel";

/// The sentence the service refuses a title outside its title rule with, written out here
/// rather than taken from the crate: it is the wording a client reads, so a case must fail
/// when the constant behind it changes.
const TITLE_INVALID: &str = "Title must start with a letter or number and can only contain \
                             letters, numbers, hyphens, underscores, and forward slashes. \
                             Maximum 100 characters allowed.";

/// The sentence the service refuses a configuration naming nothing to analyse with,
/// written out here for the same reason.
const INPUTS_REQUIRED: &str = "At least one of scopeDocs, assets.sourceCode, or \
                               assets.integratedRepositories must be provided";

/// One entry for each `Assets` list this suite names, in the form that shape's member
/// declares (`smithy_query(query="shape",shape="Assets,Endpoint,Actor,DocumentInfo,\
/// SourceCodeRepository,IntegratedRepository,ClientCertificate",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/\
/// com-amazonaws-securityagent-securityagent.json")`).
fn asset_entry(list: &str) -> Value {
    match list {
        "endpoints" => json!({"uri": "https://alpha.example.com/api"}),
        "actors" => json!({"identifier": "service-user"}),
        "documents" => json!({"s3Location": "s3://sec-agent/design.pdf"}),
        "sourceCode" => json!({"s3Location": "s3://sec-agent/service.zip"}),
        "integratedRepositories" => {
            json!({"integrationId": "int-1", "providerResourceId": "repo-42"})
        }
        "clientCertificates" => json!({
            "name": "mtls-alpha",
            "secretArn": "arn:aws:secretsmanager:us-east-1:000000000000:secret:mtls",
            "origins": ["https://alpha.example.com"],
        }),
        other => panic!("no entry form is known for the asset list {other:?}"),
    }
}

/// An asset bag naming one list, as a request sends it.
fn one_list(list: &str) -> Value {
    json!({list: [asset_entry(list)]})
}

/// `CreateAgentSpace` listing [`LISTED_ROLE`], as the id of the record it minted.
async fn seed_space(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({"name": name, "awsResources": {"iamRoles": [LISTED_ROLE]}}),
        "seed",
    )
    .await;
    member(&created, "agentSpaceId").expect("CreateAgentSpace returns an agentSpaceId")
}

/// A threat model the rules admit — a title inside the title rule, pointed at source code
/// the analysis reads — as the id its create minted.
async fn seed_threat_model(router: &MultiServiceRouter, agent_space_id: &str) -> String {
    let created = ok(
        router,
        "CreateThreatModel",
        &json!({
            "agentSpaceId": agent_space_id,
            "title": "baseline-threat-model",
            "serviceRole": LISTED_ROLE,
            "assets": one_list("sourceCode"),
        }),
        "seed",
    )
    .await;
    member(&created, "threatModelId").expect("CreateThreatModel returns a threatModelId")
}

/// The stored threat model as a batch read reports it: the record every later read is
/// answered from, so a case comparing it before and after a refusal is comparing the store
/// rather than the answer.
async fn stored_record(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_id: &str,
    case: &str,
) -> Value {
    let payload = ok(
        router,
        "BatchGetThreatModels",
        &json!({"agentSpaceId": agent_space_id, "threatModelIds": [threat_model_id]}),
        case,
    )
    .await;
    let records = payload
        .get("threatModels")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a threatModels list, got {payload}"));
    assert_eq!(
        records.len(),
        1,
        "case {case:?}: expected the threat model to read back, got {payload}"
    );
    records[0].clone()
}

/// Both answers to one input agree: the same status, the same error shape and the same
/// sentence, because the rule behind them is one rule rather than one per operation.
fn assert_same_verdict(created: &Answer, updated: &Answer, case: &str) {
    assert_eq!(
        created.status, updated.status,
        "case {case:?}: expected CreateThreatModel and UpdateThreatModel to agree on the \
         status, got {} with {} and {} with {}",
        created.status, created.body, updated.status, updated.body
    );
    assert_eq!(
        created.error_code, updated.error_code,
        "case {case:?}: expected both operations to answer the same error shape, got {:?} \
         and {:?}",
        created.error_code, updated.error_code
    );
    assert_eq!(
        member(&created.body, "message"),
        member(&updated.body, "message"),
        "case {case:?}: expected both operations to state the same sentence, got {} and {}",
        created.body,
        updated.body
    );
}

/// The refusal states the RULE: HTTP 400, the service's `ValidationException`, the fixed
/// sentence `sentence`, no member path beside it, and no identity minted for a record that
/// was never written.
fn assert_rule_refusal(answer: &Answer, sentence: &str, case: &str, operation: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected {operation} to refuse with 400, got {} ({}) with {}",
        answer.status, answer.error_code, answer.body
    );
    assert_eq!(
        answer.error_code, "ValidationException",
        "case {case:?}: expected {operation} to answer the ValidationException shape, got \
         {:?} with {}",
        answer.error_code, answer.body
    );
    assert_eq!(
        member(&answer.body, "message").as_deref(),
        Some(sentence),
        "case {case:?}: expected {operation} to state {sentence:?}, got {}",
        answer.body
    );
    assert!(
        answer.body.get("fieldList").is_none(),
        "case {case:?}: expected {operation} to state the rule rather than name a member, \
         got {}",
        answer.body
    );
    assert!(
        member(&answer.body, "threatModelId").is_none(),
        "case {case:?}: {operation} minted an identity for a record it refused: {}",
        answer.body
    );
}

/// The titles this suite drives: the rows differ along which character puts a title
/// outside the accepted set, where that character sits, and how long the title is at and
/// past the ceiling.
fn title_rows() -> Vec<(String, String, bool)> {
    vec![
        (
            "a hyphenated name".to_string(),
            "order-intake-service".to_string(),
            true,
        ),
        (
            "a path-like name, forward slashes and all".to_string(),
            "invoice/export-job".to_string(),
            true,
        ),
        (
            "underscores and digits beside upper case".to_string(),
            "Order_Intake_2026".to_string(),
            true,
        ),
        (
            "a name exactly at the ceiling".to_string(),
            "c".repeat(MAX_THREAT_MODEL_TITLE_LENGTH),
            true,
        ),
        (
            "a name carrying a space".to_string(),
            "order intake".to_string(),
            false,
        ),
        (
            "a name carrying a dot".to_string(),
            "order.intake".to_string(),
            false,
        ),
        (
            "a name carrying a percent sign".to_string(),
            "order%intake".to_string(),
            false,
        ),
        (
            "a name opening with a hyphen".to_string(),
            "-order-intake".to_string(),
            false,
        ),
        (
            "a name opening with a forward slash".to_string(),
            "/invoice/export-job".to_string(),
            false,
        ),
        (
            "a name one character past the ceiling".to_string(),
            "c".repeat(MAX_THREAT_MODEL_TITLE_LENGTH + 1),
            false,
        ),
    ]
}

/// RULE: the title rule is the service's, not one operation's, so `CreateThreatModel` and
/// `UpdateThreatModel` admit exactly the same titles and refuse the rest with the one
/// fixed sentence that states the rule — and a refused rename leaves the stored threat
/// model exactly as it found it.
#[tokio::test]
async fn the_title_rule_is_the_same_on_create_and_on_update() {
    let router = emulator();
    let agent_space_id = seed_space(&router, "threat-model-title-parity").await;
    let threat_model_id = seed_threat_model(&router, &agent_space_id).await;

    for (case, title, accepted) in title_rows() {
        let before = stored_record(&router, &agent_space_id, &threat_model_id, &case).await;

        let created = call(
            &router,
            "CreateThreatModel",
            &json!({
                "agentSpaceId": agent_space_id,
                "title": title,
                "serviceRole": LISTED_ROLE,
                "assets": one_list("sourceCode"),
            }),
        )
        .await;
        let updated = call(
            &router,
            "UpdateThreatModel",
            &json!({
                "agentSpaceId": agent_space_id,
                "threatModelId": threat_model_id,
                "title": title,
            }),
        )
        .await;
        assert_same_verdict(&created, &updated, &case);

        if accepted {
            assert_eq!(
                created.status, 200,
                "case {case:?}: expected the title {title:?} to be accepted, got {} ({}) \
                 with {}",
                created.status, created.error_code, created.body
            );
            // Stored, not merely echoed: the record both writes are answered from carries
            // the title each of them wrote.
            let fresh = member(&created.body, "threatModelId")
                .unwrap_or_else(|| panic!("case {case:?}: the create returned no id"));
            for (id, operation) in [
                (&fresh, "CreateThreatModel"),
                (&threat_model_id, "UpdateThreatModel"),
            ] {
                let record = stored_record(&router, &agent_space_id, id, &case).await;
                assert_eq!(
                    member(&record, "title").as_deref(),
                    Some(title.as_str()),
                    "case {case:?}: expected the record {operation} wrote to hold the title \
                     it accepted, got {record}"
                );
            }
            continue;
        }

        assert_rule_refusal(&created, TITLE_INVALID, &case, "CreateThreatModel");
        assert_rule_refusal(&updated, TITLE_INVALID, &case, "UpdateThreatModel");
        let after = stored_record(&router, &agent_space_id, &threat_model_id, &case).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected a refused rename to leave the stored threat model \
             untouched, got {after}"
        );
    }
}

/// The configurations this suite drives, as `(case, assets, scopeDocs, accepted)`: the
/// rows differ along which asset list the configuration names, how many it names, and
/// whether the lists it names carry entries.
fn configuration_rows() -> Vec<(&'static str, Value, Value, bool)> {
    vec![
        ("endpoints alone", one_list("endpoints"), json!([]), false),
        ("documents alone", one_list("documents"), json!([]), false),
        (
            "actors beside client certificates",
            json!({
                "actors": [asset_entry("actors")],
                "clientCertificates": [asset_entry("clientCertificates")],
            }),
            json!([]),
            false,
        ),
        (
            "the analysable lists present but empty",
            json!({"sourceCode": [], "integratedRepositories": []}),
            json!([]),
            false,
        ),
        ("an empty asset bag", json!({}), json!([]), false),
        ("sourceCode alone", one_list("sourceCode"), json!([]), true),
        (
            "integratedRepositories alone",
            one_list("integratedRepositories"),
            json!([]),
            true,
        ),
        (
            "scopeDocs beside a list the analysis does not read",
            one_list("endpoints"),
            json!([{"s3Location": "s3://sec-agent/scope.md"}]),
            true,
        ),
    ]
}

/// RULE: the analysable-input rule is the service's too, so `CreateThreatModel` and
/// `UpdateThreatModel` store exactly the configurations that name at least one of
/// `scopeDocs`, `assets.sourceCode` or `assets.integratedRepositories` and refuse the rest
/// with the one fixed sentence that states those three paths — and a refused update leaves
/// the stored configuration exactly as it found it.
#[tokio::test]
async fn the_analysable_input_rule_is_the_same_on_create_and_on_update() {
    let router = emulator();
    let agent_space_id = seed_space(&router, "threat-model-input-parity").await;
    let threat_model_id = seed_threat_model(&router, &agent_space_id).await;

    for (case, assets, scope_docs, accepted) in configuration_rows() {
        let before = stored_record(&router, &agent_space_id, &threat_model_id, case).await;

        let created = call(
            &router,
            "CreateThreatModel",
            &json!({
                "agentSpaceId": agent_space_id,
                "title": threat_model_title(&format!("inputs {case}")),
                "serviceRole": LISTED_ROLE,
                "assets": assets.clone(),
                "scopeDocs": scope_docs.clone(),
            }),
        )
        .await;
        let updated = call(
            &router,
            "UpdateThreatModel",
            &json!({
                "agentSpaceId": agent_space_id,
                "threatModelId": threat_model_id,
                "assets": assets.clone(),
                "scopeDocs": scope_docs.clone(),
            }),
        )
        .await;
        assert_same_verdict(&created, &updated, case);

        if accepted {
            assert_eq!(
                created.status, 200,
                "case {case:?}: expected the configuration to be stored, got {} ({}) with {}",
                created.status, created.error_code, created.body
            );
            // Stored, not merely echoed: the update's own record reports the asset bag and
            // the scoped documents the request named.
            let after = stored_record(&router, &agent_space_id, &threat_model_id, case).await;
            assert_eq!(
                after.get("assets"),
                Some(&assets),
                "case {case:?}: expected the stored record to hold the assets the update \
                 wrote, got {after}"
            );
            assert_eq!(
                after
                    .get("scopeDocs")
                    .and_then(Value::as_array)
                    .map(Vec::len),
                scope_docs.as_array().map(Vec::len),
                "case {case:?}: expected the stored record to hold the scoped documents the \
                 update wrote, got {after}"
            );
            continue;
        }

        assert_rule_refusal(&created, INPUTS_REQUIRED, case, "CreateThreatModel");
        assert_rule_refusal(&updated, INPUTS_REQUIRED, case, "UpdateThreatModel");
        let after = stored_record(&router, &agent_space_id, &threat_model_id, case).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected a refused update to leave the stored configuration \
             untouched, got {after}"
        );
    }
}
