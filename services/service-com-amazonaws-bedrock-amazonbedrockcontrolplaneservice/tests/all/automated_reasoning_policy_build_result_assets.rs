// SPDX-License-Identifier: CC0-1.0

//! The RESULT ASSETS of an Automated Reasoning policy build workflow end-to-end:
//! `StartAutomatedReasoningPolicyBuildWorkflow` runs the build and
//! `GetAutomatedReasoningPolicyBuildWorkflowResultAssets` reports one asset of what that build
//! ran on and produced, over the same `MultiServiceRouter` the emulator boots.
//!
//! The rules under test, each asserted over a SET of inputs rather than over one recorded
//! request:
//!
//! 1. **An asset is read off what the build ran on**: over every
//!    `AutomatedReasoningPolicyBuildResultAssetType` the model admits, a completed build answers
//!    the asset it produced under that type — the log of the mutations it made, the policy
//!    definition it ran on, the analysis of that definition's quality, the scenarios a
//!    scenario-generating build generated, each source document it ran on, and the manifest that
//!    catalogues exactly those — and is refused `ResourceNotFoundException` for a type it produced
//!    nothing under.
//! 2. **The published definition is the one the build ran on**: over a definition carried by the
//!    build's own `sourceContent`, one held as the policy's draft, and policies stating one and
//!    three rules, the `POLICY_DEFINITION` asset mirrors the definition that build was started
//!    with rather than whatever the draft holds now, and a build that ran on no definition
//!    publishes none.
//! 3. **One scenario set, two reads**: the `POLICY_SCENARIOS` asset lists exactly the worlds the
//!    policy's rules admit, each as the scenario `GetAutomatedReasoningPolicyNextScenario` walks
//!    one at a time.
//! 4. **Only a COMPLETED build has published anything**: over every status a stored build
//!    workflow can be read in, a build the clock has not yet carried through its progression and
//!    one that wound down without completing refuse every asset type as the status violation they
//!    are, naming the status that refused the read, while the same build left COMPLETED serves
//!    its asset.
//! 5. **An asset is addressed by the policy AND the workflow**: an ARN naming no policy of this
//!    account, an id nothing started, and one policy's workflow id under another policy are each
//!    refused with this service's wording for the half that is missing.
//! 6. **A source document asset mirrors the document the start carried**: over documents of each
//!    `documentContentType` the model admits, with and without a description, and a start
//!    carrying two of them, each document is addressed by its own `assetId` and answered with its
//!    own bytes and the SHA-256 of those bytes.
//!
//! Every expectation is derived from the model, cited per row
//! (`smithy_query(query="operation",operation="GetAutomatedReasoningPolicyBuildWorkflowResultAssets")`
//! / `query="shape"`). The requests go through `crate::support` — the ONE harness every suite in
//! this crate drives the emulator with.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;
use sha2::{Digest, Sha256};

use crate::support::{age_build_workflow, emulator, label, Emulator, Reply, ACCOUNT, REGION};

/// Every `AutomatedReasoningPolicyBuildResultAssetType` the model admits, in the order it
/// declares them
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildResultAssetType")`).
const ASSET_TYPES: &[&str] = &[
    "BUILD_LOG",
    "QUALITY_REPORT",
    "POLICY_DEFINITION",
    "GENERATED_TEST_CASES",
    "POLICY_SCENARIOS",
    "FIDELITY_REPORT",
    "ASSET_MANIFEST",
    "SOURCE_DOCUMENT",
];

/// The `AutomatedReasoningPolicyBuildWorkflowType` whose build generates a policy's test
/// scenarios, which is the asset type those scenarios are published under
/// (`AutomatedReasoningPolicyBuildResultAssetType$POLICY_SCENARIOS`).
const SCENARIO_WORKFLOW_TYPE: &str = "GENERATE_POLICY_SCENARIOS";

/// A workflow type whose build runs on the POLICY'S OWN draft definition: the model names it no
/// content form, and its work is defined over the policy itself rather than over a definition
/// the request carries, so a build of one publishes the draft it found
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyWorkflowTypeContent")`).
const DRAFT_BUILT_WORKFLOW_TYPE: &str = "RESOLVE_POLICY_AMBIGUITIES";

/// The `ResourceNotFoundException` message a read of a result asset a build workflow has
/// published none of is answered with.
const NO_ASSETS_MESSAGE: &str = "Build result asset was not found";

/// The `ValidationException` message a read of a `SOURCE_DOCUMENT` asset that named no `assetId`
/// is refused with, which is the member's own requirement: `assetId` "is required when retrieving
/// SOURCE_DOCUMENT assets".
const ASSET_ID_REQUIRED_MESSAGE: &str =
    "Invalid request. assetId must be specified for SOURCE_DOCUMENT asset type.";

/// The `ValidationException` message a read of a result asset of a build whose own status has
/// published none is refused with: the status the build is in, the `assetType` the request named
/// and the pair the request addressed.
fn status_refusal_message(
    status: &str,
    asset_type: &str,
    policy_arn: &str,
    build_workflow_id: &str,
) -> String {
    format!(
        "Workflow execution status {status} does not allow retrieving asset {asset_type}. \
         Policy: {policy_arn}, execution ID: {build_workflow_id}"
    )
}

/// The `ResourceNotFoundException` message a request addressing an Automated Reasoning policy
/// this account holds none of is answered with.
const POLICY_NOT_FOUND_MESSAGE: &str = "Policy does not exist";

/// The `ResourceNotFoundException` message THIS operation answers when the policy it
/// addressed holds no workflow under the `buildWorkflowId` it carried: the read of a build's
/// RESULT ASSETS names both halves of what it looked under — the policy addressed and the
/// execution id requested — where an operation addressed BY the workflow itself (its read,
/// its cancel, its delete) answers a sentence with no variable part at all
/// (`tests/all/refusal_message_fidelity.rs`).
fn workflow_not_found_message(policy_arn: &str, build_workflow_id: &str) -> String {
    format!(
        "Workflow execution not found for policy {policy_arn} and execution ID \
         {build_workflow_id}"
    )
}

/// A `buildWorkflowId` nothing has minted that is still one the member's pattern admits
/// (`^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$`), so a request
/// carrying it is refused for the resource being absent rather than for the id being malformed.
const UNMINTED_WORKFLOW_ID: &str = "00000000-0000-4000-8000-000000000000";

/// How far a started build workflow must be aged for the clock to owe it every status of its
/// progression, so a build that has RUN is read without waiting for it.
const WHOLE_BUILD: Duration = Duration::from_secs(60);

/// The format version every read of a policy definition states, which is the member's own
/// modelled `@default` (`AutomatedReasoningPolicyDefinition$version`).
const DEFINITION_FORMAT_VERSION: &str = "1";

/// A source document's bytes on the wire: `AutomatedReasoningPolicyBuildDocumentBlob` is a `blob`
/// (`@length(1, 5000000)`), which this protocol carries base64-encoded.
const RETURNS_BYTES: &[u8] = b"policy rules";

/// [`RETURNS_BYTES`] as this protocol carries them.
const RETURNS_BLOB: &str = "cG9saWN5IHJ1bGVz";

/// A second document's bytes, so a start carrying two documents carries two DIFFERENT ones.
const SECOND_BYTES: &[u8] = b"second policy";

/// [`SECOND_BYTES`] as this protocol carries them.
const SECOND_BLOB: &str = "c2Vjb25kIHBvbGljeQ==";

/// The variables every definition in this suite declares, so each rule expression below is
/// formal logic over concepts the definition itself states — which is what this service admits a
/// policy definition as (`AutomatedReasoningPolicyDefinition`).
fn variables() -> Value {
    json!([
        {
            "name": "days_since_receipt",
            "type": "int",
            "description": "how long ago the customer got the order",
        },
        {
            "name": "refund_allowed",
            "type": "bool",
            "description": "whether a refund may be issued",
        },
        {
            "name": "purchase_channel",
            "type": "Channel",
            "description": "where the order was placed",
        },
        {
            "name": "unused_flag",
            "type": "bool",
            "description": "a concept no rule is written over",
        },
    ])
}

/// The one custom type those variables are declared with, as
/// `AutomatedReasoningPolicyDefinitionType` spells one.
fn types() -> Value {
    json!([
        {
            "name": "Channel",
            "description": "where an order may be placed",
            "values": [
                { "value": "web", "description": "placed online" },
                { "value": "store", "description": "placed in a shop" },
            ],
        },
    ])
}

/// One rule of a definition: `id` is an `AutomatedReasoningPolicyDefinitionRuleId`
/// (`^[A-Z][0-9A-Z]{11}$`), and `alternate` is the human-readable form the member admits but does
/// not require.
fn rule(id: &str, expression: &str, alternate: Option<&str>) -> Value {
    match alternate {
        Some(alternate) => json!({
            "id": id,
            "expression": expression,
            "alternateExpression": alternate,
        }),
        None => json!({ "id": id, "expression": expression }),
    }
}

/// A policy definition stating `rules` over [`variables`] and [`types`].
fn definition(rules: Value) -> Value {
    json!({
        "version": DEFINITION_FORMAT_VERSION,
        "types": types(),
        "variables": variables(),
        "rules": rules,
    })
}

/// The rules every row that does not state its own uses: two over one variable each, one over
/// both of those, and one over the custom type's value — so the grouping a quality report reports
/// has something to group and something to leave apart.
fn four_rules() -> Value {
    json!([
        rule(
            "R00000000001",
            "days_since_receipt <= 30",
            Some("returns close thirty days after receipt"),
        ),
        rule("R00000000002", "refund_allowed is true", None),
        rule(
            "R00000000003",
            "purchase_channel == \"web\"",
            Some("the order was placed online"),
        ),
        rule(
            "R00000000004",
            "days_since_receipt <= 30 and refund_allowed is true",
            None,
        ),
    ])
}

/// The rules a completed build's `POLICY_DEFINITION` asset must state for a definition written
/// with `rules`: a build states each rule's human-readable form, which is the one the rule spelled
/// where it spelled one and the rule's own expression otherwise — the same form the scenarios of
/// that build state one condition in
/// (`AutomatedReasoningPolicyDefinitionRule$alternateExpression`, "the human-readable form of the
/// rule expression").
fn published_rules(rules: &Value) -> Value {
    let stated = rules.as_array().cloned().unwrap_or_default();
    Value::Array(
        stated
            .into_iter()
            .map(|mut rule| {
                if rule.get("alternateExpression").is_none() {
                    let expression = rule.get("expression").cloned().unwrap_or(Value::Null);
                    rule["alternateExpression"] = expression;
                }
                rule
            })
            .collect(),
    )
}

/// `CreateAutomatedReasoningPolicy`, with `policy_definition` as the draft the policy is created
/// with; hands back the `policyArn` it minted.
async fn policy(emu: &Emulator, name: &str, policy_definition: Option<Value>) -> String {
    let mut body = json!({ "name": name });
    if let Some(definition) = policy_definition {
        body["policyDefinition"] = definition;
    }
    let created = emu
        .call("POST", "/automated-reasoning-policies", Some(body))
        .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    created.text("policyArn")
}

/// `StartAutomatedReasoningPolicyBuildWorkflow`: the `sourceContent` is the request's
/// `@httpPayload`, and the policy ARN and the workflow type are path labels.
async fn start(emu: &Emulator, policy_arn: &str, workflow_type: &str, source: Value) -> String {
    let started = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{workflow_type}/start",
                label(policy_arn)
            ),
            Some(source),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "StartAutomatedReasoningPolicyBuildWorkflow must answer 200, got {} {:?}",
        started.status, started.body
    );
    started.text("buildWorkflowId")
}

/// The `sourceContent` a build of `workflow_type` is started from: the form that type is
/// documented as being built from, and the document list every kind of build admits for a type
/// the model names no form for — `sourceContent` is `@required` and carries the content the
/// build runs on, so a start of any kind states some
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyWorkflowTypeContent")`).
fn source_for(workflow_type: &str) -> Value {
    match workflow_type {
        "INGEST_CONTENT" => json!({
            "workflowContent": {
                "documents": [document_json(RETURNS_BLOB, "txt", "returns.txt", None)],
            },
        }),
        "REFINE_POLICY" => json!({
            "workflowContent": { "policyRepairAssets": { "annotations": [] } },
        }),
        "GENERATE_FIDELITY_REPORT" => json!({
            "workflowContent": {
                "generateFidelityReportContent": {
                    "documents": [document_json(RETURNS_BLOB, "pdf", "returns.pdf", None)],
                },
            },
        }),
        "ITERATIVELY_REFINE_POLICY" => json!({
            // A refinement is built FROM the definition the request carries, beside the
            // documents that guide it.
            "policyDefinition": { "version": "1", "types": [], "variables": [], "rules": [] },
            "workflowContent": {
                "iterativeRefinementContent": {
                    "documents": [document_json(RETURNS_BLOB, "txt", "returns.txt", None)],
                    "feedback": "tighten the window",
                },
            },
        }),
        _ => json!({
            "workflowContent": {
                "documents": [document_json(RETURNS_BLOB, "txt", "returns.txt", None)],
            },
        }),
    }
}

/// One source document of a start's `sourceContent`, as
/// `AutomatedReasoningPolicyBuildWorkflowDocument` spells one.
fn document_json(blob: &str, content_type: &str, name: &str, description: Option<&str>) -> Value {
    let mut document = json!({
        "document": blob,
        "documentContentType": content_type,
        "documentName": name,
    });
    if let Some(description) = description {
        document["documentDescription"] = json!(description);
    }
    document
}

/// `GetAutomatedReasoningPolicyBuildWorkflowResultAssets`: the policy ARN and the workflow id are
/// path labels, `assetType` and `assetId` are query parameters, and the request carries no body.
async fn result_assets(
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    asset_type: &str,
    asset_id: Option<&str>,
) -> Reply {
    let mut path = format!(
        "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/result-assets\
         ?assetType={asset_type}",
        label(policy_arn)
    );
    if let Some(asset_id) = asset_id {
        path.push_str(&format!("&assetId={asset_id}"));
    }
    emu.call("GET", &path, None).await
}

/// The asset a 200 reports under the union member `member`, with the policy and the workflow it
/// was read for asserted to be the ones the request addressed.
fn asset_of(
    case: &str,
    reply: &Reply,
    policy_arn: &str,
    build_workflow_id: &str,
    member: &str,
) -> Value {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the read must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.text("policyArn"),
        policy_arn,
        "case {case:?}: the read must report the policy it was asked about, got {:?}",
        reply.get("policyArn")
    );
    assert_eq!(
        reply.text("buildWorkflowId"),
        build_workflow_id,
        "case {case:?}: the read must report the workflow it was asked about, got {:?}",
        reply.get("buildWorkflowId")
    );
    let assets = reply.get("buildWorkflowAssets");
    let asset = assets.get(member).cloned();
    assert!(
        asset.is_some(),
        "case {case:?}: the asset must be reported under {member:?}, got {assets:?}"
    );
    asset.unwrap_or(Value::Null)
}

/// Assert `reply` is the modelled 400 `ValidationException` this service answers with `message`.
fn assert_validation(case: &str, reply: &Reply, message: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: the read must answer 400, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error.as_deref(),
        Some("ValidationException"),
        "case {case:?}: the refusal must be ValidationException, got {:?}",
        reply.error
    );
    assert_eq!(
        reply.text("message"),
        message,
        "case {case:?}: the refusal must carry this service's wording, got {:?}",
        reply.get("message")
    );
}

/// Hold the stored build workflow `(policy_arn, build_workflow_id)` names in `status`, with
/// every transition the clock still owed it dropped
/// ([`bedrock::state::AutomatedReasoningPolicyBuildWorkflowRecord::forget_owed_transitions`]),
/// so the status a row tests is the status every read of it finds however long the run takes —
/// no sleep and no dependence on how fast the host is.
fn hold_in_status(emu: &Emulator, policy_arn: &str, build_workflow_id: &str, status: &'static str) {
    let state = bedrock::state::service_state(&*emu.engine)
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    let record = store
        .automated_reasoning_policy_build_workflows
        .get_mut(&(policy_arn.to_string(), build_workflow_id.to_string()))
        .unwrap_or_else(|| {
            panic!("the store must hold the build workflow {build_workflow_id} of {policy_arn}")
        });
    record.forget_owed_transitions();
    record.status = status;
}

/// Assert `reply` is the `ResourceNotFoundException` this service answers with `message`.
fn assert_not_found(case: &str, reply: &Reply, message: &str) {
    assert_eq!(
        reply.status, 404,
        "case {case:?}: the read must answer 404, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error.as_deref(),
        Some("ResourceNotFoundException"),
        "case {case:?}: the refusal must be ResourceNotFoundException, got {:?}",
        reply.error
    );
    assert_eq!(
        reply.text("message"),
        message,
        "case {case:?}: the refusal must carry this service's wording, got {:?}",
        reply.get("message")
    );
}

/// A policy with `rules` and a build of `workflow_type` over it that the clock has carried all
/// the way through its progression; hands back the policy ARN and the workflow id.
async fn built(emu: &Emulator, name: &str, workflow_type: &str, rules: Value) -> (String, String) {
    let policy_arn = policy(emu, name, Some(definition(rules))).await;
    let id = start(emu, &policy_arn, workflow_type, source_for(workflow_type)).await;
    age_build_workflow(emu, &policy_arn, &id, WHOLE_BUILD);
    (policy_arn, id)
}

/// The `assetId` the manifest states for the source document named `name`.
async fn document_asset_id(
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    name: &str,
) -> String {
    let read = result_assets(emu, policy_arn, build_workflow_id, "ASSET_MANIFEST", None).await;
    let manifest = asset_of(name, &read, policy_arn, build_workflow_id, "assetManifest");
    let entries = manifest
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let entry = entries
        .iter()
        .find(|entry| {
            entry.get("assetType").and_then(Value::as_str) == Some("SOURCE_DOCUMENT")
                && entry.get("assetName").and_then(Value::as_str) == Some(name)
        })
        .unwrap_or_else(|| panic!("case {name:?}: the manifest must name the document, got {entries:?}"));
    entry
        .get("assetId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: the manifest entry must carry an assetId"))
        .to_string()
}

#[tokio::test]
async fn a_completed_build_publishes_the_assets_it_produced() {
    let emu = emulator();
    let (policy_arn, id) = built(
        &emu,
        "ingesting policy",
        "INGEST_CONTENT",
        four_rules(),
    )
    .await;
    let asset_id = document_asset_id(&emu, &policy_arn, &id, "returns.txt").await;

    // Which union member each asset type is answered under
    // (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildResultAssets")`), and
    // `None` for an asset type no build of this emulator produces.
    let served: &[(&str, Option<&str>)] = &[
        // A build of the POLICY published the log of the mutations it made.
        ("BUILD_LOG", Some("buildLog")),
        ("QUALITY_REPORT", Some("qualityReport")),
        ("POLICY_DEFINITION", Some("policyDefinition")),
        ("GENERATED_TEST_CASES", None),
        // A build of another kind generated no scenarios, so this one publishes none.
        ("POLICY_SCENARIOS", None),
        ("FIDELITY_REPORT", None),
        ("ASSET_MANIFEST", Some("assetManifest")),
        ("SOURCE_DOCUMENT", Some("document")),
    ];
    assert_eq!(
        served.len(),
        ASSET_TYPES.len(),
        "every asset type the model admits must be a row here, got {served:?} against \
         {ASSET_TYPES:?}"
    );

    for (asset_type, member) in served {
        let selector = (*asset_type == "SOURCE_DOCUMENT").then_some(asset_id.as_str());
        let read = result_assets(&emu, &policy_arn, &id, asset_type, selector).await;
        match member {
            Some(member) => {
                asset_of(asset_type, &read, &policy_arn, &id, member);
            }
            None => assert_not_found(asset_type, &read, NO_ASSETS_MESSAGE),
        }
    }

    // The manifest catalogues exactly the assets this workflow holds, each named by the file its
    // artifact is published as and in `assetName` order, with the `assetId` that addresses the one
    // asset type a workflow may hold several of.
    let read = result_assets(&emu, &policy_arn, &id, "ASSET_MANIFEST", None).await;
    let manifest = asset_of("manifest", &read, &policy_arn, &id, "assetManifest");
    assert_eq!(
        manifest.get("entries"),
        Some(&json!([
            { "assetType": "BUILD_LOG", "assetName": "mutation_log.json" },
            { "assetType": "POLICY_DEFINITION", "assetName": "policy.json" },
            { "assetType": "QUALITY_REPORT", "assetName": "quality_report.json" },
            { "assetType": "SOURCE_DOCUMENT", "assetName": "returns.txt", "assetId": asset_id },
        ])),
        "case \"manifest\": the catalogue must name exactly the assets this build published, \
         got {manifest:?}"
    );

    // A SOURCE_DOCUMENT read says WHICH document it is after, since a workflow may hold several.
    let unaddressed = result_assets(&emu, &policy_arn, &id, "SOURCE_DOCUMENT", None).await;
    assert_eq!(
        unaddressed.status, 400,
        "case \"no assetId\": a SOURCE_DOCUMENT read naming no assetId must answer 400, got {} \
         {:?}",
        unaddressed.status, unaddressed.body
    );
    assert_eq!(
        unaddressed.error.as_deref(),
        Some("ValidationException"),
        "case \"no assetId\": the refusal must be ValidationException, got {:?}",
        unaddressed.error
    );
    assert_eq!(
        unaddressed.text("message"),
        ASSET_ID_REQUIRED_MESSAGE,
        "case \"no assetId\": the refusal must state the member's own requirement, got {:?}",
        unaddressed.get("message")
    );
}

#[tokio::test]
async fn the_quality_report_is_read_off_the_definition_the_build_ran_on() {
    let emu = emulator();
    let (policy_arn, id) = built(&emu, "quality policy", DRAFT_BUILT_WORKFLOW_TYPE, four_rules()).await;

    let read = result_assets(&emu, &policy_arn, &id, "QUALITY_REPORT", None).await;
    let report = asset_of("quality", &read, &policy_arn, &id, "qualityReport");

    // The counts are the sizes of the definition's three lists.
    assert_eq!(
        report.get("typeCount").and_then(Value::as_i64),
        Some(1),
        "case \"quality\": typeCount must count the definition's types, got {report:?}"
    );
    assert_eq!(
        report.get("variableCount").and_then(Value::as_i64),
        Some(4),
        "case \"quality\": variableCount must count the definition's variables, got {report:?}"
    );
    assert_eq!(
        report.get("ruleCount").and_then(Value::as_i64),
        Some(4),
        "case \"quality\": ruleCount must count the definition's rules, got {report:?}"
    );

    // `Channel` is the type a variable is declared with, so it is used; `unused_flag` is written
    // in no rule and `store` is compared against in none.
    assert_eq!(
        report.get("unusedTypes"),
        Some(&json!([])),
        "case \"quality\": a type a variable is declared with is used, got {report:?}"
    );
    assert_eq!(
        report.get("unusedVariables"),
        Some(&json!(["unused_flag"])),
        "case \"quality\": a variable no rule names must be reported unused, got {report:?}"
    );
    assert_eq!(
        report.get("unusedTypeValues"),
        Some(&json!([{ "typeName": "Channel", "valueName": "store" }])),
        "case \"quality\": a type value no rule names must be reported unused, got {report:?}"
    );
    assert_eq!(
        report.get("conflictingRules"),
        Some(&json!([])),
        "case \"quality\": this analysis establishes no rule conflict, got {report:?}"
    );

    // The rules fall into two groups: the one the fourth rule joins together, and the rule over
    // the custom type's own variable.
    assert_eq!(
        report.get("disjointRuleSets"),
        Some(&json!([
            {
                "variables": ["days_since_receipt", "refund_allowed"],
                "rules": ["R00000000001", "R00000000002", "R00000000004"],
            },
            {
                "variables": ["purchase_channel"],
                "rules": ["R00000000003"],
            },
        ])),
        "case \"quality\": rules sharing a variable must be ONE group, got {report:?}"
    );
}

/// One row of the rule that the published definition is the one the build RAN ON.
struct DefinitionRow {
    case: &'static str,
    /// The `rules` the policy's DRAFT states, or `None` for a policy created with no definition
    /// at all.
    draft_rules: Option<Value>,
    /// The `rules` the build's own `sourceContent` carries, where it carries a definition.
    source_rules: Option<Value>,
    /// The rules the published asset must state, member for member, or `None` where the build
    /// published no definition at all.
    published: Option<Value>,
}

#[tokio::test]
async fn the_published_definition_is_the_one_the_build_ran_on() {
    let emu = emulator();
    let carried_by_the_start = json!([
        rule(
            "R00000000001",
            "days_since_receipt <= 30",
            Some("returns close thirty days after receipt"),
        ),
        rule("R00000000002", "refund_allowed is true", None),
        rule("R00000000003", "purchase_channel == \"web\"", None),
    ]);
    let held_as_the_draft = json!([rule(
        "R00000000009",
        "refund_allowed is true",
        Some("a refund may be issued"),
    )]);
    let rows = [
        DefinitionRow {
            case: "definition carried by the start",
            draft_rules: Some(held_as_the_draft.clone()),
            source_rules: Some(carried_by_the_start.clone()),
            published: Some(published_rules(&carried_by_the_start)),
        },
        DefinitionRow {
            case: "the policy's own draft",
            draft_rules: Some(held_as_the_draft.clone()),
            source_rules: None,
            published: Some(published_rules(&held_as_the_draft)),
        },
        DefinitionRow {
            case: "a build that ran on no definition",
            draft_rules: None,
            source_rules: None,
            published: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // One policy per row: a policy a workflow is still building admits no second start.
        let policy_arn = policy(
            &emu,
            &format!("definition policy {index}"),
            row.draft_rules.clone().map(definition),
        )
        .await;
        // `sourceContent` is `@required` and carries the content the build runs on, so every
        // row states some: the document list a build of any kind admits, beside the policy
        // definition the row's start carries where it carries one.
        let mut source = json!({
            "workflowContent": {
                "documents": [document_json(RETURNS_BLOB, "txt", "returns.txt", None)],
            },
        });
        if let Some(rules) = row.source_rules.clone() {
            source["policyDefinition"] = definition(rules);
        }
        let id = start(&emu, &policy_arn, DRAFT_BUILT_WORKFLOW_TYPE, source).await;
        age_build_workflow(&emu, &policy_arn, &id, WHOLE_BUILD);

        let read = result_assets(&emu, &policy_arn, &id, "POLICY_DEFINITION", None).await;
        let Some(expected) = row.published.clone() else {
            assert_not_found(case, &read, NO_ASSETS_MESSAGE);
            continue;
        };
        let published = asset_of(case, &read, &policy_arn, &id, "policyDefinition");
        assert_eq!(
            published.get("version").and_then(Value::as_str),
            Some(DEFINITION_FORMAT_VERSION),
            "case {case:?}: the asset must state the format this service publishes definitions \
             in, got {published:?}"
        );
        // Member for member, the human-readable form of each rule included: the asset is the
        // definition the build ran on rather than a rendering of it.
        assert_eq!(
            published.get("rules"),
            Some(&expected),
            "case {case:?}: the asset must mirror the definition the build ran on, got \
             {published:?}"
        );
        assert_eq!(
            published.get("variables"),
            Some(&variables()),
            "case {case:?}: the asset must mirror the definition's variables, got {published:?}"
        );
        assert_eq!(
            published.get("types"),
            Some(&types()),
            "case {case:?}: the asset must mirror the definition's types, got {published:?}"
        );
    }
}

#[tokio::test]
async fn the_scenario_asset_is_the_set_the_next_scenario_read_walks() {
    let emu = emulator();
    // Rules written as the formal logic a scenario is enumerated out of: an implication over a
    // truth value and a value of the custom type admits three worlds (every assignment but the
    // one where its premise holds and its consequent does not), and the equality over that type
    // admits the one world that fixes it to the other value — four scenarios in all.
    let rules = json!([
        rule(
            "R00000000001",
            "(=> refund_allowed (= purchase_channel web))",
            Some("a refund is only allowed on an online order"),
        ),
        rule("R00000000002", "(= purchase_channel store)", None),
    ]);
    let (policy_arn, id) = built(&emu, "scenario asset policy", SCENARIO_WORKFLOW_TYPE, rules).await;

    let read = result_assets(&emu, &policy_arn, &id, "POLICY_SCENARIOS", None).await;
    let asset = asset_of("scenarios", &read, &policy_arn, &id, "policyScenarios");
    let scenarios = asset
        .get("policyScenarios")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        scenarios.len(),
        4,
        "case \"scenarios\": the asset must state one scenario per world the rules admit, got \
         {asset:?}"
    );
    assert_eq!(
        scenarios.first().and_then(|scenario| scenario.get("expression")),
        Some(&json!("(and (= refund_allowed false) (= purchase_channel web))")),
        "case \"scenarios\": the first scenario must state the first world the first rule \
         admits, got {asset:?}"
    );
    assert_eq!(
        scenarios
            .first()
            .and_then(|scenario| scenario.get("alternateExpression")),
        Some(&json!("refund_allowed is false and purchase_channel is web")),
        "case \"scenarios\": the scenario must render that same world in words, got {asset:?}"
    );
    assert_eq!(
        scenarios
            .first()
            .and_then(|scenario| scenario.get("expectedResult")),
        Some(&json!("SATISFIABLE")),
        "case \"scenarios\": a world the policy admits is possible rather than entailed, got \
         {asset:?}"
    );

    // The set the asset lists is the set the interactive loop walks: the next scenario a read
    // reports is the first of it.
    let next = emu
        .call(
            "GET",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{id}/scenarios",
                label(&policy_arn)
            ),
            None,
        )
        .await;
    assert_eq!(
        next.status, 200,
        "case \"scenarios\": GetAutomatedReasoningPolicyNextScenario must answer 200, got {} {:?}",
        next.status, next.body
    );
    assert_eq!(
        next.get("scenario"),
        scenarios.first().cloned().unwrap_or(Value::Null),
        "case \"scenarios\": the next scenario must be the first of the published set, got {:?}",
        next.get("scenario")
    );
}

#[tokio::test]
async fn only_a_completed_build_has_published_an_asset() {
    let emu = emulator();
    // Every status a stored build workflow can be read in other than the one that serves assets
    // (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildWorkflowStatus")`): the
    // one a start leaves, the three a working build passes through, the one a cancel records,
    // and the two a build winds down into. Each row is a build that ran on a definition, so the
    // only thing that keeps it from publishing one is the status it is held in.
    let rows: &[(&str, &'static str)] = &[
        (
            "a build nothing has carried yet",
            bedrock::state::BUILD_WORKFLOW_STATUS_SCHEDULED,
        ),
        (
            "a build reading its sources",
            bedrock::state::BUILD_WORKFLOW_STATUS_PREPROCESSING,
        ),
        (
            "a build generating rules",
            bedrock::state::BUILD_WORKFLOW_STATUS_BUILDING,
        ),
        (
            "a build checking what it built",
            bedrock::state::BUILD_WORKFLOW_STATUS_TESTING,
        ),
        (
            "a cancellation still winding down",
            bedrock::state::BUILD_WORKFLOW_STATUS_CANCEL_REQUESTED,
        ),
        (
            "a build a cancel stopped",
            bedrock::state::BUILD_WORKFLOW_STATUS_CANCELLED,
        ),
        (
            "a build that wound down failed",
            bedrock::state::BUILD_WORKFLOW_STATUS_FAILED,
        ),
    ];

    for (index, (case, status)) in rows.iter().enumerate() {
        // One policy per row: a policy a workflow is still building admits no second start.
        let policy_arn = policy(
            &emu,
            &format!("status policy {index}"),
            Some(definition(four_rules())),
        )
        .await;
        let id = start(
            &emu,
            &policy_arn,
            DRAFT_BUILT_WORKFLOW_TYPE,
            source_for(DRAFT_BUILT_WORKFLOW_TYPE),
        )
        .await;
        hold_in_status(&emu, &policy_arn, &id, status);

        for asset_type in ASSET_TYPES {
            // Every asset type is refused the same way, since it is the build's STATUS rather
            // than the asset asked for that refuses the read. A SOURCE_DOCUMENT read names an
            // `assetId`, so the row is not answered for the member it left out instead.
            let selector = (*asset_type == "SOURCE_DOCUMENT").then_some(UNMINTED_WORKFLOW_ID);
            let read = result_assets(&emu, &policy_arn, &id, asset_type, selector).await;
            assert_validation(
                case,
                &read,
                &status_refusal_message(status, asset_type, &policy_arn, &id),
            );
        }

        // The incomplete request is still answered for the member it left out: a SOURCE_DOCUMENT
        // read naming no `assetId` is refused for that member whatever status the build is in.
        let unaddressed = result_assets(&emu, &policy_arn, &id, "SOURCE_DOCUMENT", None).await;
        assert_validation(case, &unaddressed, ASSET_ID_REQUIRED_MESSAGE);
    }

    // The build that DID run publishes its definition, so the rows above were refused for the
    // status they were held in and not because the operation refuses everything.
    let (built_arn, built_id) = built(&emu, "built policy", DRAFT_BUILT_WORKFLOW_TYPE, four_rules()).await;
    let read = result_assets(&emu, &built_arn, &built_id, "POLICY_DEFINITION", None).await;
    asset_of("a completed build", &read, &built_arn, &built_id, "policyDefinition");
}

#[tokio::test]
async fn an_asset_is_addressed_by_the_policy_and_the_workflow() {
    let emu = emulator();
    let (policy_arn, id) = built(&emu, "addressed policy", DRAFT_BUILT_WORKFLOW_TYPE, four_rules()).await;
    // A second policy, so one policy's workflow id is put to another policy.
    let other_arn = policy(&emu, "other policy", Some(definition(four_rules()))).await;
    // An ARN of the shape the member's pattern admits that names no policy of this account.
    let absent_arn =
        format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/zzzzzzzzzzzz");

    let rows: Vec<(&str, &str, &str, String)> = vec![
        (
            "an ARN naming no policy",
            &absent_arn,
            &id,
            POLICY_NOT_FOUND_MESSAGE.to_string(),
        ),
        (
            "an id nothing started",
            &policy_arn,
            UNMINTED_WORKFLOW_ID,
            workflow_not_found_message(&policy_arn, UNMINTED_WORKFLOW_ID),
        ),
        (
            "another policy's workflow id",
            &other_arn,
            &id,
            workflow_not_found_message(&other_arn, &id),
        ),
    ];
    for (case, addressed_arn, build_workflow_id, message) in rows {
        let read = result_assets(
            &emu,
            addressed_arn,
            build_workflow_id,
            "POLICY_DEFINITION",
            None,
        )
        .await;
        assert_not_found(case, &read, &message);
    }
}

/// One row of the rule that a source document asset mirrors the document the start carried.
struct DocumentRow {
    case: &'static str,
    /// The build type whose `sourceContent` carries the documents.
    workflow_type: &'static str,
    /// The documents that content states.
    documents: Vec<DocumentCase>,
}

/// One source document of a row: what the start carried, and so what the asset must mirror.
struct DocumentCase {
    /// The document's bytes as this protocol carries them.
    blob: &'static str,
    /// Those same bytes, which the `documentHash` is the SHA-256 of.
    bytes: &'static [u8],
    /// `documentContentType`, one of the two the model admits (`pdf` | `txt`).
    content_type: &'static str,
    /// `documentName`.
    name: &'static str,
    /// `documentDescription`, which the member admits but does not require.
    description: Option<&'static str>,
}

#[tokio::test]
async fn a_source_document_asset_mirrors_the_document_the_start_carried() {
    let emu = emulator();
    let rows = [
        DocumentRow {
            case: "a text document with a description",
            workflow_type: "INGEST_CONTENT",
            documents: vec![DocumentCase {
                blob: RETURNS_BLOB,
                bytes: RETURNS_BYTES,
                content_type: "txt",
                name: "returns.txt",
                description: Some("the returns policy as text"),
            }],
        },
        DocumentRow {
            case: "a pdf document with no description",
            workflow_type: "GENERATE_FIDELITY_REPORT",
            documents: vec![DocumentCase {
                blob: RETURNS_BLOB,
                bytes: RETURNS_BYTES,
                content_type: "pdf",
                name: "returns.pdf",
                description: None,
            }],
        },
        DocumentRow {
            case: "two documents in one start",
            workflow_type: "ITERATIVELY_REFINE_POLICY",
            documents: vec![
                DocumentCase {
                    blob: RETURNS_BLOB,
                    bytes: RETURNS_BYTES,
                    content_type: "txt",
                    name: "returns.txt",
                    description: None,
                },
                DocumentCase {
                    blob: SECOND_BLOB,
                    bytes: SECOND_BYTES,
                    content_type: "pdf",
                    name: "exchanges.pdf",
                    description: Some("the exchange rules"),
                },
            ],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let policy_arn = policy(
            &emu,
            &format!("document policy {index}"),
            Some(definition(four_rules())),
        )
        .await;
        let stated: Vec<Value> = row
            .documents
            .iter()
            .map(|document| {
                document_json(
                    document.blob,
                    document.content_type,
                    document.name,
                    document.description,
                )
            })
            .collect();
        let source = match row.workflow_type {
            "INGEST_CONTENT" => json!({ "workflowContent": { "documents": stated } }),
            "GENERATE_FIDELITY_REPORT" => json!({
                "workflowContent": { "generateFidelityReportContent": { "documents": stated } },
            }),
            _ => json!({
                // A refinement is built FROM the definition the request carries, beside the
                // documents that guide it.
                "policyDefinition": definition(four_rules()),
                "workflowContent": {
                    "iterativeRefinementContent": {
                        "documents": stated,
                        "feedback": "tighten the window",
                    },
                },
            }),
        };
        let id = start(&emu, &policy_arn, row.workflow_type, source).await;
        age_build_workflow(&emu, &policy_arn, &id, WHOLE_BUILD);

        for document_case in &row.documents {
            let asset_id = document_asset_id(&emu, &policy_arn, &id, document_case.name).await;
            let read = result_assets(
                &emu,
                &policy_arn,
                &id,
                "SOURCE_DOCUMENT",
                Some(&asset_id),
            )
            .await;
            let document = asset_of(case, &read, &policy_arn, &id, "document");
            assert_eq!(
                document.get("document").and_then(Value::as_str),
                Some(document_case.blob),
                "case {case:?}: the asset must carry the document's own bytes, got {document:?}"
            );
            assert_eq!(
                document.get("documentName").and_then(Value::as_str),
                Some(document_case.name),
                "case {case:?}: the asset must carry the document's name, got {document:?}"
            );
            assert_eq!(
                document.get("documentContentType").and_then(Value::as_str),
                Some(document_case.content_type),
                "case {case:?}: the asset must carry the document's content type, got {document:?}"
            );
            assert_eq!(
                document.get("documentDescription").and_then(Value::as_str),
                document_case.description,
                "case {case:?}: the asset must carry the document's description, got {document:?}"
            );
            assert_eq!(
                document.get("documentHash").and_then(Value::as_str),
                Some(hex::encode(Sha256::digest(document_case.bytes)).as_str()),
                "case {case:?}: the asset must carry the SHA-256 of the document's content, got \
                 {document:?}"
            );
        }

        // An `assetId` no document of this workflow carries names no asset at all.
        let absent = result_assets(
            &emu,
            &policy_arn,
            &id,
            "SOURCE_DOCUMENT",
            Some(UNMINTED_WORKFLOW_ID),
        )
        .await;
        assert_not_found(case, &absent, NO_ASSETS_MESSAGE);
    }
}
