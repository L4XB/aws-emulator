// SPDX-License-Identifier: CC0-1.0

//! What a COMPLETED Automated Reasoning policy build workflow PUBLISHES, end-to-end over the same
//! `MultiServiceRouter` the emulator boots: the artifacts its kind of build produces, the
//! catalogue that names them, the two forms each published rule states its logic in, and the log
//! of what the build did to the definition it ran on.
//!
//! The rules under test, each asserted over a SET of inputs rather than over one request:
//!
//! 1. **A published rule states its logic twice, two different ways**: over a table of rule
//!    expressions spanning the connectives and comparisons of this service's logic fragment, the
//!    `POLICY_DEFINITION` asset states `expression` as the formal expression laid out over the
//!    lines its nesting has and `alternateExpression` as the sentence that condition reads as —
//!    "the formal logic expression of the rule" and "the human-readable form of the rule
//!    expression, often in natural language or simplified notation"
//!    (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionRule")`). A rule whose
//!    writer spelled its own human-readable form keeps it, and a rule whose text is not formal
//!    logic this service reads is published exactly as written.
//! 2. **The catalogue names exactly what can be retrieved**: over a build that BUILDS the policy
//!    and one whose work is to GENERATE SCENARIOS, every `assetType` the manifest names is
//!    answered with an asset and every other type the model admits is refused, so the catalogue a
//!    client walks and the reads it then makes agree
//!    (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildResultAssets")`).
//! 3. **The build log is the record of what the build DID**: over corrections that add, update and
//!    delete, and one naming an element the definition does not state, the `BUILD_LOG` asset
//!    states one entry per correction processed with the mutation it performed and whether it was
//!    applied (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildLogEntry")`), and
//!    the definition the same build published shows those mutations.
//! 4. **The quality report groups the rules by the variables they are written over**: over a
//!    policy whose rules are all connected and one whose rules fall into two groups,
//!    `disjointRuleSets` states one group per set of rules "all operating on the same set of
//!    variables" (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDisjointRuleSet")`).
//!
//! The requests go through `crate::support` — the ONE harness every suite in this crate drives
//! the emulator with.

use std::time::Duration;

use serde_json::{json, Value};

use crate::support::{age_build_workflow, emulator, label, Emulator, Reply};

/// Every `AutomatedReasoningPolicyBuildResultAssetType` the model admits, in the order it declares
/// them (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildResultAssetType")`).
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

/// How far a started build workflow is aged for the clock to owe it every status of its
/// progression, so a build that has RUN is read without waiting for it.
const WHOLE_BUILD: Duration = Duration::from_secs(60);

/// The format version every read of a policy definition states, which is the member's own modelled
/// `@default` (`AutomatedReasoningPolicyDefinition$version`).
const DEFINITION_FORMAT_VERSION: &str = "1";

/// The `ResourceNotFoundException` message a read of a result asset a build published none of is
/// answered with.
const NO_ASSETS_MESSAGE: &str = "Build result asset was not found";

/// The concepts every definition in this suite is written over, so each rule below is formal logic
/// over concepts the definition itself declares.
fn variables() -> Value {
    json!([
        { "name": "bookedRoom", "type": "RoomSize", "description": "the room the booking holds" },
        { "name": "attendeesOverFour", "type": "bool", "description": "more than four attendees" },
        { "name": "nightsBooked", "type": "int", "description": "how many nights are booked" },
        { "name": "cancelled", "type": "bool", "description": "whether the booking was cancelled" },
        { "name": "isOverdue", "type": "bool", "description": "whether the invoice is overdue" },
        { "name": "lateFeeCharged", "type": "bool", "description": "whether a late fee applies" },
    ])
}

/// The one custom type those concepts are declared with.
fn types() -> Value {
    json!([
        {
            "name": "RoomSize",
            "description": "how large a room is",
            "values": [
                { "value": "LARGE", "description": "a large room" },
                { "value": "SMALL", "description": "a small room" },
            ],
        },
    ])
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

/// One rule of a definition: `id` is an `AutomatedReasoningPolicyDefinitionRuleId`
/// (`^[A-Z][0-9A-Z]{11}$`).
fn rule(id: &str, expression: &str, alternate: Option<&str>) -> Value {
    match alternate {
        Some(alternate) => {
            json!({ "id": id, "expression": expression, "alternateExpression": alternate })
        }
        None => json!({ "id": id, "expression": expression }),
    }
}

/// `CreateAutomatedReasoningPolicy` with `policy_definition` as the policy's draft; hands back the
/// `policyArn` it minted.
async fn policy(emu: &Emulator, name: &str, policy_definition: Value) -> String {
    let created = emu
        .call(
            "POST",
            "/automated-reasoning-policies",
            Some(json!({ "name": name, "policyDefinition": policy_definition })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    created.text("policyArn")
}

/// `StartAutomatedReasoningPolicyBuildWorkflow`, whose `sourceContent` is the request's
/// `@httpPayload`; hands back the `buildWorkflowId` it minted.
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
        "case {workflow_type:?}: the start must answer 200, got {} {:?}",
        started.status, started.body
    );
    started.text("buildWorkflowId")
}

/// A build of `workflow_type` over a policy stating `rules`, carried by the clock all the way
/// through its progression; hands back the policy ARN and the workflow id.
async fn built(
    emu: &Emulator,
    name: &str,
    workflow_type: &str,
    rules: Value,
    source: Value,
) -> (String, String) {
    let policy_arn = policy(emu, name, definition(rules)).await;
    let id = start(emu, &policy_arn, workflow_type, source).await;
    age_build_workflow(emu, &policy_arn, &id, WHOLE_BUILD);
    (policy_arn, id)
}

/// `GetAutomatedReasoningPolicyBuildWorkflowResultAssets`: the policy ARN and the workflow id are
/// path labels and `assetType` is a query parameter.
async fn result_assets(
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    asset_type: &str,
) -> Reply {
    emu.call(
        "GET",
        &format!(
            "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/result-assets\
             ?assetType={asset_type}",
            label(policy_arn)
        ),
        None,
    )
    .await
}

/// The asset a 200 reports under the union member `member`.
fn asset_of(case: &str, reply: &Reply, member: &str) -> Value {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the read must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("buildWorkflowAssets")
        .get(member)
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the asset must be reported under {member:?}, got {:?}",
                reply.body
            )
        })
}

/// One row of the rule that a published rule states its logic both ways.
struct RuleRow {
    /// The rule's `id`, which is also the case this row is named by.
    id: &'static str,
    /// The `expression` the rule is written with.
    written: &'static str,
    /// The `alternateExpression` its writer spelled, where one did.
    authored: Option<&'static str>,
    /// The `expression` the published asset must state.
    laid_out: &'static str,
    /// The `alternateExpression` the published asset must state.
    in_words: &'static str,
}

#[tokio::test]
async fn a_published_rule_states_its_logic_formally_and_in_words() {
    // Each row: one rule, and the two forms the published asset must state it in. The rows span
    // the connectives and the comparisons of this service's logic fragment, a rule whose writer
    // spelled its own human-readable form, and a rule whose text is not formal logic at all.
    let rows = [
        RuleRow {
            id: "RROOMS000001",
            written: "(=> attendeesOverFour (= bookedRoom LARGE))",
            authored: None,
            laid_out: "(=> attendeesOverFour\n    (= bookedRoom LARGE))",
            in_words: "if attendeesOverFour is true, then bookedRoom is equal to LARGE",
        },
        RuleRow {
            id: "RNIGHTS00001",
            written: "(>= nightsBooked 1)",
            authored: None,
            laid_out: "(>= nightsBooked 1)",
            in_words: "nightsBooked is at least 1",
        },
        RuleRow {
            id: "RCANCEL00001",
            written: "(not cancelled)",
            authored: None,
            laid_out: "(not cancelled)",
            in_words: "cancelled is false",
        },
        RuleRow {
            id: "RINVOICE0001",
            written: "(and (= isOverdue false) lateFeeCharged)",
            authored: None,
            laid_out: "(and (= isOverdue false)\n    lateFeeCharged)",
            in_words: "isOverdue is false and lateFeeCharged is true",
        },
        RuleRow {
            id: "RAUTHORED001",
            written: "(=> (>= nightsBooked 7) (not cancelled))",
            authored: Some("a week-long booking is never cancelled"),
            laid_out: "(=> (>= nightsBooked 7)\n    (not cancelled))",
            in_words: "a week-long booking is never cancelled",
        },
        RuleRow {
            id: "RWRITTEN0001",
            // Not an S-expression this service reads, so neither form is rendered from it.
            written: "nightsBooked <= 30 and cancelled is false",
            authored: None,
            laid_out: "nightsBooked <= 30 and cancelled is false",
            in_words: "nightsBooked <= 30 and cancelled is false",
        },
    ];

    let emu = emulator();
    let written: Vec<Value> = rows
        .iter()
        .map(|row| rule(row.id, row.written, row.authored))
        .collect();
    let (policy_arn, id) = built(
        &emu,
        "published rule forms",
        "RESOLVE_POLICY_AMBIGUITIES",
        Value::Array(written),
        json!({ "workflowContent": { "documents": [] } }),
    )
    .await;

    let read = result_assets(&emu, &policy_arn, &id, "POLICY_DEFINITION").await;
    let published = asset_of("published rules", &read, "policyDefinition");
    let stated = published
        .get("rules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        stated.len(),
        rows.len(),
        "the asset must state every rule the definition holds, got {published:?}"
    );
    for (row, rule) in rows.iter().zip(stated.iter()) {
        let case = row.id;
        assert_eq!(
            rule.get("id").and_then(Value::as_str),
            Some(row.id),
            "case {case:?}: the rules must be published in the order the definition states them, \
             got {rule:?}"
        );
        assert_eq!(
            rule.get("expression").and_then(Value::as_str),
            Some(row.laid_out),
            "case {case:?}: expected the formal expression laid out as {:?}, got {rule:?}",
            row.laid_out
        );
        assert_eq!(
            rule.get("alternateExpression").and_then(Value::as_str),
            Some(row.in_words),
            "case {case:?}: expected the human-readable form {:?}, got {rule:?}",
            row.in_words
        );
    }
}

/// One row of the rule that a build publishes the artifacts its OWN KIND of work produces, and
/// that the manifest names exactly those.
struct ArtifactRow {
    case: &'static str,
    /// The `buildWorkflowType` the build is started as.
    workflow_type: &'static str,
    /// The `sourceContent` that start carries.
    source: fn() -> Value,
    /// The manifest this build must publish: one entry per artifact, in `assetName` order.
    manifest: fn() -> Value,
    /// Which union member each asset type is answered under, and `None` for a type this build
    /// published nothing under.
    served: &'static [(&'static str, Option<&'static str>)],
}

#[tokio::test]
async fn the_catalogue_names_exactly_the_assets_each_build_published() {
    let rows = [
        ArtifactRow {
            case: "a build of the policy",
            workflow_type: "INGEST_CONTENT",
            source: || {
                json!({
                    "workflowContent": {
                        "documents": [{
                            "document": "cG9saWN5IHJ1bGVz",
                            "documentContentType": "txt",
                            "documentName": "rooms.txt",
                        }],
                    },
                })
            },
            manifest: || {
                json!([
                    { "assetType": "BUILD_LOG", "assetName": "mutation_log.json" },
                    { "assetType": "POLICY_DEFINITION", "assetName": "policy.json" },
                    { "assetType": "QUALITY_REPORT", "assetName": "quality_report.json" },
                    { "assetType": "SOURCE_DOCUMENT", "assetName": "rooms.txt" },
                ])
            },
            served: &[
                ("BUILD_LOG", Some("buildLog")),
                ("QUALITY_REPORT", Some("qualityReport")),
                ("POLICY_DEFINITION", Some("policyDefinition")),
                ("GENERATED_TEST_CASES", None),
                ("POLICY_SCENARIOS", None),
                ("FIDELITY_REPORT", None),
                ("ASSET_MANIFEST", Some("assetManifest")),
            ],
        },
        ArtifactRow {
            case: "a build that generates the scenarios",
            workflow_type: "GENERATE_POLICY_SCENARIOS",
            source: || json!({ "policyDefinition": definition(scenario_rules()) }),
            manifest: || {
                json!([
                    { "assetType": "POLICY_DEFINITION", "assetName": "policy.json" },
                    { "assetType": "POLICY_SCENARIOS", "assetName": "scenarios.json" },
                ])
            },
            served: &[
                // It applied no correction and analysed no definition, so it published neither
                // the log of mutations nor the analysis of a policy's quality.
                ("BUILD_LOG", None),
                ("QUALITY_REPORT", None),
                ("POLICY_DEFINITION", Some("policyDefinition")),
                ("GENERATED_TEST_CASES", None),
                ("POLICY_SCENARIOS", Some("policyScenarios")),
                ("FIDELITY_REPORT", None),
                ("ASSET_MANIFEST", Some("assetManifest")),
            ],
        },
    ];

    let emu = emulator();
    for row in &rows {
        let case = row.case;
        let (policy_arn, id) = built(
            &emu,
            case,
            row.workflow_type,
            scenario_rules(),
            (row.source)(),
        )
        .await;

        // The catalogue: one entry per artifact, named by the file it is published as. A source
        // document also states the `assetId` that addresses it, which is minted per run, so the
        // entry is compared without it.
        let read = result_assets(&emu, &policy_arn, &id, "ASSET_MANIFEST").await;
        let manifest = asset_of(case, &read, "assetManifest");
        let entries: Vec<Value> = manifest
            .get("entries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|mut entry| {
                if let Some(entry) = entry.as_object_mut() {
                    entry.remove("assetId");
                }
                entry
            })
            .collect();
        assert_eq!(
            Value::Array(entries),
            (row.manifest)(),
            "case {case:?}: the catalogue must name exactly the artifacts this build published, \
             got {manifest:?}"
        );

        // Every type the catalogue names is answered, and every other type the model admits is
        // refused: what a client discovers is what it can then read.
        assert_eq!(
            row.served.len() + 1,
            ASSET_TYPES.len(),
            "case {case:?}: every asset type the model admits but SOURCE_DOCUMENT must be a row \
             here, got {:?} against {ASSET_TYPES:?}",
            row.served
        );
        for (asset_type, member) in row.served {
            let read = result_assets(&emu, &policy_arn, &id, asset_type).await;
            let named = (row.manifest)()
                .as_array()
                .map(|entries| {
                    entries.iter().any(|entry| {
                        entry.get("assetType").and_then(Value::as_str) == Some(*asset_type)
                    })
                })
                .unwrap_or(false);
            assert_eq!(
                named,
                member.is_some() && *asset_type != "ASSET_MANIFEST",
                "case {case:?}: the catalogue must name {asset_type:?} exactly where a read of it \
                 is answered, got {manifest:?}"
            );
            match member {
                Some(member) => {
                    asset_of(&format!("{case}: {asset_type}"), &read, member);
                }
                None => {
                    assert_eq!(
                        read.status, 404,
                        "case {case:?}: a read of {asset_type:?} must answer 404, got {} {:?}",
                        read.status, read.body
                    );
                    assert_eq!(
                        read.text("message"),
                        NO_ASSETS_MESSAGE,
                        "case {case:?}: a read of {asset_type:?} must carry this service's \
                         wording, got {:?}",
                        read.get("message")
                    );
                }
            }
        }
    }
}

/// The rules a policy under test states: one implication over two concepts, which is what gives a
/// scenario-generating build worlds to enumerate and a quality report rules to group.
fn scenario_rules() -> Value {
    json!([rule(
        "RINVOICE0001",
        "(=> isOverdue lateFeeCharged)",
        None,
    )])
}

#[tokio::test]
async fn the_build_log_states_each_correction_the_build_processed() {
    // Each row: one correction a repair carries, the member of `AutomatedReasoningPolicyMutation`
    // it performs, and the `AutomatedReasoningPolicyAnnotationStatus` the log states for it — a
    // correction naming an element the definition does not state changes nothing, so nothing was
    // applied (`smithy_query(query="shape",shape="AutomatedReasoningPolicyAnnotationStatus")`).
    let rows: &[(&str, &str, Option<&str>, &str)] = &[
        (
            "a concept added",
            "addVariable",
            Some("addVariable"),
            "APPLIED",
        ),
        ("a rule added", "addRule", Some("addRule"), "APPLIED"),
        (
            "a rule deleted",
            "deleteRule",
            Some("deleteRule"),
            "APPLIED",
        ),
        ("a rule nothing states", "deleteRule", None, "FAILED"),
    ];
    let annotations = json!([
        {
            "addVariable": {
                "name": "breakfastIncluded",
                "type": "bool",
                "description": "Whether the booking includes breakfast.",
            },
        },
        { "addRule": { "expression": "(=> (>= nightsBooked 7) breakfastIncluded)" } },
        { "deleteRule": { "ruleId": "RINVOICE0001" } },
        { "deleteRule": { "ruleId": "RNOTHING0001" } },
    ]);

    let emu = emulator();
    let (policy_arn, id) = built(
        &emu,
        "a repaired policy",
        "REFINE_POLICY",
        scenario_rules(),
        json!({ "workflowContent": { "policyRepairAssets": { "annotations": annotations } } }),
    )
    .await;

    let read = result_assets(&emu, &policy_arn, &id, "BUILD_LOG").await;
    let log = asset_of("build log", &read, "buildLog");
    let entries = log
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        entries.len(),
        rows.len(),
        "the log must state one entry per correction the build processed, got {log:?}"
    );
    for ((case, annotation, mutation, status), entry) in rows.iter().zip(entries.iter()) {
        assert!(
            entry.get("annotation").and_then(|held| held.get(annotation)).is_some(),
            "case {case:?}: the entry must carry the {annotation:?} correction it processed, got \
             {entry:?}"
        );
        assert_eq!(
            entry.get("status").and_then(Value::as_str),
            Some(*status),
            "case {case:?}: expected the correction to be reported {status:?}, got {entry:?}"
        );
        let steps = entry
            .get("buildSteps")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        match mutation {
            Some(mutation) => {
                assert_eq!(
                    steps.len(),
                    1,
                    "case {case:?}: one mutation is one build step, got {entry:?}"
                );
                assert!(
                    steps[0]
                        .get("context")
                        .and_then(|context| context.get("mutation"))
                        .and_then(|performed| performed.get(mutation))
                        .is_some(),
                    "case {case:?}: the step's context must be the {mutation:?} mutation it \
                     performed, got {entry:?}"
                );
            }
            None => assert!(
                steps.is_empty(),
                "case {case:?}: a correction that changed nothing performed no build step, got \
                 {entry:?}"
            ),
        }
    }

    // The definition the same build published shows those very mutations: the log reports what the
    // definition carries.
    let read = result_assets(&emu, &policy_arn, &id, "POLICY_DEFINITION").await;
    let published = asset_of("repaired definition", &read, "policyDefinition");
    let names: Vec<&str> = published
        .get("variables")
        .and_then(Value::as_array)
        .map(|variables| {
            variables
                .iter()
                .filter_map(|variable| variable.get("name").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        names.contains(&"breakfastIncluded"),
        "the added concept must be declared by the definition the build published, got \
         {published:?}"
    );
    let expressions: Vec<&str> = published
        .get("rules")
        .and_then(Value::as_array)
        .map(|rules| {
            rules
                .iter()
                .filter_map(|rule| rule.get("expression").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        expressions,
        vec!["(=> (>= nightsBooked 7)\n    breakfastIncluded)"],
        "the added rule must stand and the deleted one must be gone, got {published:?}"
    );
}

#[tokio::test]
async fn the_quality_report_groups_the_rules_by_the_concepts_they_share() {
    // Each row: the rules a policy states, and the groups its quality report must state — one
    // group per set of rules operating on the same set of variables, each stating its variables
    // and its rules in the order the definition does.
    let rows: &[(&str, Value, Value)] = &[
        (
            "rules that are all connected",
            json!([
                rule("RROOMS000001", "(=> attendeesOverFour (= bookedRoom LARGE))", None),
                rule("RROOMS000002", "(not cancelled)", None),
                rule("RROOMS000003", "(=> cancelled (not attendeesOverFour))", None),
            ]),
            json!([
                {
                    "variables": ["bookedRoom", "attendeesOverFour", "cancelled"],
                    "rules": ["RROOMS000001", "RROOMS000002", "RROOMS000003"],
                },
            ]),
        ),
        (
            "rules about unrelated concerns",
            json!([
                rule("RROOMS000001", "(=> attendeesOverFour (= bookedRoom LARGE))", None),
                rule("RINVOICE0001", "(=> isOverdue lateFeeCharged)", None),
            ]),
            json!([
                {
                    "variables": ["bookedRoom", "attendeesOverFour"],
                    "rules": ["RROOMS000001"],
                },
                {
                    "variables": ["isOverdue", "lateFeeCharged"],
                    "rules": ["RINVOICE0001"],
                },
            ]),
        ),
    ];

    let emu = emulator();
    for (case, rules, groups) in rows {
        let (policy_arn, id) = built(
            &emu,
            case,
            "RESOLVE_POLICY_AMBIGUITIES",
            rules.clone(),
            json!({ "workflowContent": { "documents": [] } }),
        )
        .await;

        let read = result_assets(&emu, &policy_arn, &id, "QUALITY_REPORT").await;
        let report = asset_of(case, &read, "qualityReport");
        assert_eq!(
            report.get("disjointRuleSets"),
            Some(groups),
            "case {case:?}: the report must group the rules by the concepts they share, got \
             {report:?}"
        );
    }
}
