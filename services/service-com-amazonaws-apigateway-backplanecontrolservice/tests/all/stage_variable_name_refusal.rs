// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the refusal a stage variable whose NAME lies outside the character
//! set a name is spelled from earns, and for the NAME that refusal names.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder and the
//! `CreateRestApi` / `CreateDeployment` / `CreateStage` / `GetStage` / PATCH helpers are
//! this crate's existing harness, reused from `rest_api_lifecycle`, `stage_lifecycle`,
//! `patch_updates` and the sibling `stage_variable_value_refusal` suite.
//!
//! The RULE under test, asserted over a TABLE of inputs rather than one recorded call:
//! API Gateway refuses a stage variable whose name carries any character outside the word
//! characters a name is spelled from — the empty name included — with
//! `BadRequestException` (HTTP 400) whose message NAMES THE REJECTED NAME, taken verbatim
//! from the request's own map, and then asks for names of word characters; it stores
//! nothing of the refused call. The rejected name is the only part of the message that
//! comes from the request, and nothing about the variable's VALUE appears in it: a refusal
//! of the variable's value is a DIFFERENT class with its own sentence, which the sibling
//! `stage_variable_value_refusal` suite tables, and which the last test here holds against
//! this one so the two refusals cannot collapse into one shared sentence.
//!
//! Rows differ along what the rule generalises over: WHICH non-word character the name
//! carries (punctuation, whitespace, a symbol, a bracket, a non-ASCII letter), WHERE in the
//! name it sits, how many well-formed variables ride beside it, and WHICH call carried it —
//! `CreateStage`, the stage `CreateDeployment` creates, a `/variables/{name}` patch, and a
//! canary's `stageVariableOverrides` on either create.

use serde_json::{json, Value};

use crate::patch_updates::patch;
use crate::rest_api_lifecycle::{assert_failure, Gateway};
use crate::stage_lifecycle::get_stage;
use crate::stage_variable_value_refusal::{
    api_with_a_deployment, create_stage, invalid_stage_variable_value,
};

/// The sentence a stage variable whose NAME is outside the character set a name is spelled
/// from is refused with: API Gateway names the REJECTED NAME and then states the rule as
/// the characters a name may be spelled from.
///
/// Written out here rather than imported from the implementation — a test that asserts the
/// handler's own constant passes for whatever wording the handler happens to carry, so the
/// FIXED text is pinned literally (the two spaces after the period are API Gateway's own and
/// are served as written) and only the variable part, the rejected name, is taken from the
/// request the row sent.
///
/// "Word characters" is the set the member's own documentation spells out, "Variable names
/// can have alphanumeric and underscore characters"
/// (`smithy_query(query="doc", shape="CreateStageRequest", member="variables")`).
fn invalid_stage_variable_name(name: &str) -> String {
    format!("Invalid stage variable name: {name}.  Please use names with only word characters.")
}

/// The sentence `GetStage` answers for a stage name that resolves to no stage: it is what
/// proves a refused create left no partial stage behind.
const NO_SUCH_STAGE: &str = "Invalid stage identifier specified";

/// One rejected name and the map it rides in: the case name, the whole `variables` map the
/// call carries, and the name the refusal must report.
type Row<'a> = (&'a str, Value, &'a str);

/// The names outside the word-character set, each with a value well inside the value set —
/// so the sentence a row earns can only be the NAME's — and with well-formed variables
/// riding beside some of them, so the name in the message can only have come from the
/// request's own map.
fn rejected_rows() -> Vec<Row<'static>> {
    vec![
        (
            "a hyphen inside the name",
            json!({ "bad-name": "ok" }),
            "bad-name",
        ),
        (
            "a dot inside the name",
            json!({ "stage.name": "ok" }),
            "stage.name",
        ),
        (
            "a space inside the name",
            json!({ "stage name": "ok" }),
            "stage name",
        ),
        (
            "a colon inside the name",
            json!({ "stage:name": "ok" }),
            "stage:name",
        ),
        (
            "a slash inside the name",
            json!({ "stage/name": "ok" }),
            "stage/name",
        ),
        (
            "a dollar sign leading the name",
            json!({ "$default": "ok" }),
            "$default",
        ),
        (
            "brackets around a name",
            json!({ "[name]": "ok" }),
            "[name]",
        ),
        (
            "a trailing non-word character",
            json!({ "backend!": "ok" }),
            "backend!",
        ),
        (
            "a non-ASCII letter in the name",
            json!({ "stadtmünchen": "ok" }),
            "stadtmünchen",
        ),
        (
            // Each published pattern is a `+`, so the empty name is outside the set too.
            "the empty name",
            json!({ "": "ok" }),
            "",
        ),
        (
            "a rejected name among three well-formed variables",
            json!({ "table": "pets", "region": "us-west-2", "bad.key": "ok", "stage": "prod" }),
            "bad.key",
        ),
    ]
}

#[tokio::test]
async fn a_rejected_stage_variable_name_is_refused_by_the_name_it_carries() {
    let gateway = Gateway::new();
    let (api, deployment) = api_with_a_deployment(&gateway, "variable-name-refusal").await;

    for (index, (case, variables, name)) in rejected_rows().into_iter().enumerate() {
        let stage = format!("n{index}");
        let answer = create_stage(
            &gateway,
            &api,
            &stage,
            &deployment,
            json!({ "variables": variables }),
        )
        .await;
        assert_failure(&answer, 400, "BadRequestException", case);
        let expected = invalid_stage_variable_name(name);
        assert_eq!(
            answer.body["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.body["message"]
        );

        // The refused create stored nothing: the stage it named resolves to nothing, with
        // the sentence a stage identifier that names no stage earns.
        let read = get_stage(&gateway, &api, &stage).await;
        assert_failure(
            &read,
            404,
            "NotFoundException",
            &format!("{case} / GetStage after the refusal"),
        );
        assert_eq!(
            read.body["message"].as_str(),
            Some(NO_SUCH_STAGE),
            "case {case:?} / GetStage after the refusal: expected {NO_SUCH_STAGE:?}, got {:?}",
            read.body["message"]
        );
    }
}

#[tokio::test]
async fn every_call_that_sets_a_stage_variable_reports_the_rejected_name_the_same_way() {
    let gateway = Gateway::new();
    // One rejected name, carried by each call that can set a stage variable: the message is
    // the NAME's, not one operation's.
    let name = "bad-name";
    let expected = invalid_stage_variable_name(name);

    let (api, deployment) = api_with_a_deployment(&gateway, "variable-name-paths").await;
    // A stage that already exists, for the patch path to address.
    let live = create_stage(&gateway, &api, "live", &deployment, json!({})).await;
    assert_eq!(
        live.status, 201,
        "case CreateStage(live): expected 201, got {} with {:?}",
        live.status, live.body
    );

    let staged = create_stage(
        &gateway,
        &api,
        "by_create",
        &deployment,
        json!({ "variables": { name: "ok" } }),
    )
    .await;
    let canaried = create_stage(
        &gateway,
        &api,
        "by_canary",
        &deployment,
        json!({
            "canarySettings": {
                "percentTraffic": 10.0,
                "useStageCache": false,
                "stageVariableOverrides": { name: "ok" },
            },
        }),
    )
    .await;
    let deployed = gateway
        .call(
            "POST",
            &format!("/restapis/{api}/deployments"),
            Some(json!({ "stageName": "by_deployment", "variables": { name: "ok" } })),
        )
        .await;
    let deployed_canary = gateway
        .call(
            "POST",
            &format!("/restapis/{api}/deployments"),
            Some(json!({
                "stageName": "by_deployment_canary",
                "canarySettings": {
                    "percentTraffic": 10.0,
                    "useStageCache": false,
                    "stageVariableOverrides": { name: "ok" },
                },
            })),
        )
        .await;
    let patched = patch(
        &gateway,
        &format!("/restapis/{api}/stages/live"),
        vec![json!({ "op": "replace", "path": format!("/variables/{name}"), "value": "ok" })],
    )
    .await;
    let patched_canary = patch(
        &gateway,
        &format!("/restapis/{api}/stages/live"),
        vec![json!({
            "op": "replace",
            "path": format!("/canarySettings/stageVariableOverrides/{name}"),
            "value": "ok",
        })],
    )
    .await;

    for (case, answer) in [
        ("CreateStage variables", &staged),
        ("CreateStage canarySettings.stageVariableOverrides", &canaried),
        ("CreateDeployment variables", &deployed),
        (
            "CreateDeployment canarySettings.stageVariableOverrides",
            &deployed_canary,
        ),
        ("UpdateStage /variables/{name}", &patched),
        (
            "UpdateStage /canarySettings/stageVariableOverrides/{name}",
            &patched_canary,
        ),
    ] {
        assert_failure(answer, 400, "BadRequestException", case);
        assert_eq!(
            answer.body["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.body["message"]
        );
    }

    // None of the refused calls wrote anything: neither the stages they named nor a
    // variable on the stage the patches addressed.
    for stage in ["by_create", "by_canary", "by_deployment", "by_deployment_canary"] {
        assert_failure(
            &get_stage(&gateway, &api, stage).await,
            404,
            "NotFoundException",
            &format!("GetStage({stage}) after the refusal"),
        );
    }
    let read = get_stage(&gateway, &api, "live").await;
    assert_eq!(
        read.status, 200,
        "case GetStage(live): expected 200, got {} with {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.body["variables"][name],
        Value::Null,
        "case GetStage(live): a refused patch wrote {:?}",
        read.body["variables"]
    );
    assert_eq!(
        read.body["canarySettings"]["stageVariableOverrides"][name],
        Value::Null,
        "case GetStage(live): a refused canary patch wrote {:?}",
        read.body["canarySettings"]
    );
}

#[tokio::test]
async fn a_name_of_word_characters_is_stored_and_the_value_rule_is_a_separate_refusal() {
    let gateway = Gateway::new();
    let (api, deployment) = api_with_a_deployment(&gateway, "variable-name-control").await;

    // The positive control of the same rule: a name spelled from the word characters the
    // member documents — "Variable names can have alphanumeric and underscore characters"
    // (`smithy_query(query="doc", shape="CreateStageRequest", member="variables")`) — is
    // stored under that name and read back, whichever word characters it uses and wherever
    // they sit.
    let stored: Vec<(&str, &str)> = vec![
        ("a plain name", "backend"),
        ("underscores and digits", "lambda_arn_2"),
        ("a leading underscore", "_internal"),
        ("a leading digit", "2ndBackend"),
        ("mixed case", "BackendURL"),
        ("a single character", "s"),
        ("digits only", "42"),
        ("a trailing underscore", "backend_"),
    ];
    for (index, (case, name)) in stored.iter().enumerate() {
        let stage = format!("ok{index}");
        let answer = create_stage(
            &gateway,
            &api,
            &stage,
            &deployment,
            json!({ "variables": { *name: "ok" } }),
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "case {case:?}: expected 201 inside the word-character set, got {} with {:?}",
            answer.status, answer.body
        );
        let read = get_stage(&gateway, &api, &stage).await;
        assert_eq!(
            read.body["variables"][*name].as_str(),
            Some("ok"),
            "case {case:?}: GetStage read back variables {:?}",
            read.body["variables"]
        );
    }

    // The NAME rule and the VALUE rule are DISTINCT refusals, not one shared sentence: a
    // name of word characters carrying a value outside the value set earns the sentence
    // that names the KEY its value was set under, and the name sentence is never served for
    // it — and the reverse holds for a rejected name carrying a well-formed value.
    let bad_value = create_stage(
        &gateway,
        &api,
        "value_half",
        &deployment,
        json!({ "variables": { "quoted": "it's" } }),
    )
    .await;
    assert_failure(
        &bad_value,
        400,
        "BadRequestException",
        "a legal name with a rejected value",
    );
    let value_sentence = invalid_stage_variable_value("quoted");
    assert_eq!(
        bad_value.body["message"].as_str(),
        Some(value_sentence.as_str()),
        "case a legal name with a rejected value: expected {value_sentence:?}, got {:?}",
        bad_value.body["message"]
    );

    let bad_name = create_stage(
        &gateway,
        &api,
        "name_half",
        &deployment,
        json!({ "variables": { "quoted-key": "fine" } }),
    )
    .await;
    assert_failure(
        &bad_name,
        400,
        "BadRequestException",
        "a rejected name with a legal value",
    );
    let name_sentence = invalid_stage_variable_name("quoted-key");
    assert_eq!(
        bad_name.body["message"].as_str(),
        Some(name_sentence.as_str()),
        "case a rejected name with a legal value: expected {name_sentence:?}, got {:?}",
        bad_name.body["message"]
    );
    assert_ne!(
        bad_name.body["message"], bad_value.body["message"],
        "case the two halves: one shared sentence serves both refusals, {:?}",
        bad_name.body["message"]
    );
}
