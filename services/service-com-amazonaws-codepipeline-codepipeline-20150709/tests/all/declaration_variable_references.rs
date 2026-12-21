// SPDX-License-Identifier: CC0-1.0

//! Which VARIABLES a declared action's configuration may refer to, end to end over the
//! wire the service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test, asserted over a SET of declarations rather than one case, and over
//! BOTH operations that take a whole declaration, because one law may not be worded two
//! ways: **a `#{<namespace>.<key>}` reference an action's configuration carries must name a
//! namespace the declaration brings into existence for that action — the pipeline-level
//! `variables` it declares, the service's own `codepipeline` built-ins, or the namespace an
//! action that runs BEFORE it declares (an earlier stage, or a lower `runOrder` of its own
//! stage) — and a declaration referring to any other namespace is refused
//! `InvalidActionDeclarationException`, naming every offending reference by its stage, its
//! action, its configuration key and its own text, having created nothing.**
//!
//! The rows differ along what the rule generalises over: WHERE the namespace is declared
//! relative to the action that refers to it (an earlier stage, a lower run order, the same
//! run order, a later stage, the action itself, nowhere), WHICH namespace is referred to
//! (an action's, the pipeline's variables, the service's own), and the FORM the reference
//! takes in the value (alone, inside surrounding text, twice, unterminated, with no key at
//! all).
//!
//! The harness comes from `tests/all/pipeline_lifecycle.rs`, so every assertion goes
//! through the same router the production emulator builds.

use serde_json::{json, Value};

use crate::pipeline_lifecycle::{Emulator, ROLE_ARN};

/// The two operations that take a whole `PipelineDeclaration`, so the law is asserted on
/// both.
const DECLARATION_OPERATIONS: [&str; 2] = ["CreatePipeline", "UpdatePipeline"];

/// The pipeline every case drives: `UpdatePipeline` replaces the structure of a pipeline
/// that already exists, so each case creates this one first and a `CreatePipeline` case
/// declares a name of its own.
const FIXTURE: &str = "variables-demo";

/// The name a `CreatePipeline` case declares, which nothing holds before the case runs.
const FRESH: &str = "variables-fresh";

/// The error code a malformed ACTION declaration is refused with.
const BAD_ACTION: &str = "InvalidActionDeclarationException";

/// The sentence such a refusal opens with — written out here so a reword of the service's
/// wording fails this suite. It carries no variable part.
const PREAMBLE: &str = "Valid format for a pipeline execution variable reference is a \
                        namespace and a key separated by a period (.). The following \
                        pipeline execution variables are referencing a namespace that does \
                        not exist.";

/// The configuration key the referring action carries its value under, which the refusal
/// names as the `ActionConfigurationKey`.
const KEY: &str = "Anything";

/// One line of the refusal: where the offending reference was declared, and its own text.
fn line(stage: &str, action: &str, key: &str, reference: &str) -> String {
    format!(
        "\nStageName=[{stage}], ActionName=[{action}], ActionConfigurationKey=[{key}], \
         VariableReferenceText=[{reference}]"
    )
}

/// One `Custom`-owned action: an owner whose catalog is OPEN, so its configuration is held
/// to no parameter table and every case's value reaches the reference rule.
fn action(
    name: &str,
    category: &str,
    provider: &str,
    namespace: Option<&str>,
    run_order: Option<i64>,
    configuration: Value,
) -> Value {
    let mut action = json!({
        "name": name,
        "actionTypeId": {
            "category": category,
            "owner": "Custom",
            "provider": provider,
            "version": "1",
        },
        "configuration": configuration,
    });
    if let Some(namespace) = namespace {
        action["namespace"] = json!(namespace);
    }
    if let Some(run_order) = run_order {
        action["runOrder"] = json!(run_order);
    }
    action
}

/// A declaration named `name` over `stages`, declaring `variables` when a case states some.
fn pipeline(name: &str, stages: Value, variables: Option<Value>) -> Value {
    let mut declaration = json!({
        "name": name,
        "roleArn": ROLE_ARN,
        "artifactStore": {"type": "S3", "location": "my-bucket"},
        "stages": stages,
    });
    if let Some(variables) = variables {
        declaration["variables"] = variables;
    }
    declaration
}

/// Where the namespace a case refers to is declared, relative to the action referring to
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Declares {
    /// By the action of the stage before it.
    EarlierStage,
    /// By an action of its own stage, at a lower `runOrder`.
    LowerRunOrder,
    /// By a sibling of its own stage at the SAME `runOrder` — one that runs beside it.
    SameRunOrder,
    /// By the action of the stage after it.
    LaterStage,
    /// By the referring action itself.
    Itself,
    /// By nothing in the declaration.
    Nowhere,
}

/// The stages of one case: a source stage, the stage carrying the action under test (named
/// `Use`, whose configuration carries `value`), and — for the namespace a later stage
/// declares — a third stage that declares it.
///
/// `namespace` is the name the case's declaration brings into existence, placed as
/// `declares` says; the action under test refers to whatever its `value` spells, which a
/// case states itself.
fn stages(namespace: &str, declares: Declares, value: &str) -> Value {
    let source_namespace = (declares == Declares::EarlierStage).then_some(namespace);
    let source = json!({
        "name": "Mint",
        "actions": [action(
            "Src",
            "Source",
            "MySource",
            source_namespace,
            None,
            json!({"Anything": "at all"}),
        )],
    });
    let under_test = action(
        "Relay",
        "Build",
        "MyBuilder",
        (declares == Declares::Itself).then_some(namespace),
        Some(2),
        json!({KEY: value}),
    );
    let mut using = json!({"name": "Use", "actions": [under_test]});
    let sibling_run_order = match declares {
        Declares::LowerRunOrder => Some(1),
        Declares::SameRunOrder => Some(2),
        _ => None,
    };
    if let Some(run_order) = sibling_run_order {
        using["actions"].as_array_mut().expect("the actions").push(action(
            "Publish",
            "Build",
            "MyBuilder",
            Some(namespace),
            Some(run_order),
            json!({"Anything": "at all"}),
        ));
    }
    if declares == Declares::LaterStage {
        return json!([
            source,
            using,
            {
                "name": "After",
                "actions": [action(
                    "Late",
                    "Deploy",
                    "MyDeployer",
                    Some(namespace),
                    None,
                    json!({"Anything": "at all"}),
                )],
            },
        ]);
    }
    json!([source, using])
}

/// What the store holds for `name` — its stage count — or `None` when it holds no such
/// pipeline, which is what a refused `CreatePipeline` must leave behind.
async fn stored(emulator: &Emulator, name: &str) -> Option<usize> {
    let (status, read) = emulator.call("GetPipeline", &json!({"name": name})).await;
    (status == 200).then(|| {
        read["pipeline"]["stages"]
            .as_array()
            .map_or(0, Vec::len)
    })
}

/// An emulator holding the fixture pipeline, so a case drives `UpdatePipeline` against a
/// stored structure and can read that structure back.
async fn emulator_with_fixture() -> Emulator {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreatePipeline",
            &json!({"pipeline": pipeline(
                FIXTURE,
                stages("Unused", Declares::Nowhere, "nothing to resolve"),
                None,
            )}),
        )
        .await;
    emulator
}

/// One case of the table below: a declaration built from it, and what the service answers.
struct Row {
    /// What the case is about, named in every assertion.
    case: &'static str,
    /// The namespace this declaration brings into existence.
    namespace: &'static str,
    /// Where that namespace is declared, relative to the action referring to it.
    declares: Declares,
    /// The value the action under test carries under [`KEY`].
    value: &'static str,
    /// The pipeline-level variables the declaration declares, when a case declares some.
    variables: Option<Value>,
    /// The reference the refusal names, or `None` for a declaration that is accepted.
    offender: Option<&'static str>,
}

/// RULE: a reference naming a namespace the declaration brings into existence is accepted,
/// and one naming any other namespace is refused as a malformed action declaration —
/// whichever operation took the declaration, and with nothing created or changed.
#[tokio::test]
async fn a_configuration_reference_must_name_a_namespace_the_declaration_declares() {
    let rows: Vec<Row> = vec![
        Row {
            case: "the namespace an action of the stage before it declares",
            namespace: "MintVars",
            declares: Declares::EarlierStage,
            value: "relay:#{MintVars.seen}",
            variables: None,
            offender: None,
        },
        Row {
            case: "the namespace a lower run order of its own stage declares",
            namespace: "BuildVars",
            declares: Declares::LowerRunOrder,
            value: "deploy-#{BuildVars.ImageTag}",
            variables: None,
            offender: None,
        },
        Row {
            case: "the service's own namespace, which every execution carries",
            namespace: "MintVars",
            declares: Declares::Nowhere,
            value: "#{codepipeline.PipelineExecutionId}/out.zip",
            variables: None,
            offender: None,
        },
        Row {
            case: "a key the service's own namespace does not publish: only the namespace is judged",
            namespace: "MintVars",
            declares: Declares::Nowhere,
            value: "#{codepipeline.NotPublished}",
            variables: None,
            offender: None,
        },
        Row {
            case: "the pipeline-level namespace, for a declaration that declares a variable",
            namespace: "MintVars",
            declares: Declares::Nowhere,
            value: "#{variables.Env}",
            variables: Some(json!([{"name": "Env", "defaultValue": "staging"}])),
            offender: None,
        },
        Row {
            case: "a value carrying no reference at all",
            namespace: "MintVars",
            declares: Declares::Nowhere,
            value: "deploy-to-staging",
            variables: None,
            offender: None,
        },
        Row {
            case: "a reference the value never closes names nothing",
            namespace: "MintVars",
            declares: Declares::EarlierStage,
            value: "relay:#{MintVar.seen",
            variables: None,
            offender: None,
        },
        Row {
            case: "a reference with no key at all is left to the action",
            namespace: "MintVars",
            declares: Declares::EarlierStage,
            value: "relay:#{MintVars}",
            variables: None,
            offender: None,
        },
        Row {
            case: "a namespace one character off the declared one",
            namespace: "MintVars",
            declares: Declares::EarlierStage,
            value: "relay:#{MintVar.seen}",
            variables: None,
            offender: Some("MintVar.seen"),
        },
        Row {
            case: "the namespace a LATER stage's action declares",
            namespace: "LateVars",
            declares: Declares::LaterStage,
            value: "relay:#{LateVars.seen}",
            variables: None,
            offender: Some("LateVars.seen"),
        },
        Row {
            case: "the namespace a sibling at the same run order declares",
            namespace: "ParallelVars",
            declares: Declares::SameRunOrder,
            value: "relay:#{ParallelVars.seen}",
            variables: None,
            offender: Some("ParallelVars.seen"),
        },
        Row {
            case: "the namespace the referring action declares itself",
            namespace: "OwnVars",
            declares: Declares::Itself,
            value: "relay:#{OwnVars.seen}",
            variables: None,
            offender: Some("OwnVars.seen"),
        },
        Row {
            case: "the pipeline-level namespace, for a declaration that declares no variable",
            namespace: "MintVars",
            declares: Declares::Nowhere,
            value: "#{variables.Env}",
            variables: None,
            offender: Some("variables.Env"),
        },
    ];

    for row in rows {
        let Row {
            case,
            namespace,
            declares,
            value,
            variables,
            offender,
        } = row;
        for operation in DECLARATION_OPERATIONS {
            let emulator = emulator_with_fixture().await;
            let name = if operation == "CreatePipeline" {
                FRESH
            } else {
                FIXTURE
            };
            let declared = pipeline(name, stages(namespace, declares, value), variables.clone());
            let before = stored(&emulator, name).await;
            let (status, code, message) = match offender {
                None => {
                    let answered = emulator
                        .ok(operation, &json!({"pipeline": declared}))
                        .await;
                    assert_eq!(
                        answered["pipeline"]["name"],
                        json!(name),
                        "case {case:?} via {operation}: the declaration is accepted as \
                         declared, got {answered}"
                    );
                    continue;
                }
                Some(_) => emulator.refusal(operation, &json!({"pipeline": declared})).await,
            };
            let expected = format!("{PREAMBLE}{}", line("Use", "Relay", KEY, offender.unwrap_or_default()));
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, BAD_ACTION, expected.as_str()),
                "case {case:?} via {operation}: unexpected refusal"
            );
            // A refused declaration changed nothing: a refused create minted no pipeline,
            // and a refused update left the stored structure as it was.
            assert_eq!(
                stored(&emulator, name).await,
                before,
                "case {case:?} via {operation}: the refusal left the store as it was"
            );
        }
    }
}

/// RULE: every offending reference of the declaration is named, one line per reference, so
/// a caller reading the refusal can correct them all rather than one per call.
#[tokio::test]
async fn every_offending_reference_is_named_in_the_refusal() {
    let case = "two references into namespaces nothing declares, under two keys";
    let emulator = Emulator::new();
    let under_test = action(
        "Relay",
        "Build",
        "MyBuilder",
        None,
        None,
        json!({"Alpha": "#{FirstVars.one}", "Beta": "twice: #{SecondVars.two} #{SecondVars.two}"}),
    );
    let declared = json!({
        "name": FRESH,
        "roleArn": ROLE_ARN,
        "artifactStore": {"type": "S3", "location": "my-bucket"},
        "stages": [
            {
                "name": "Mint",
                "actions": [action(
                    "Src",
                    "Source",
                    "MySource",
                    Some("MintVars"),
                    None,
                    json!({"Anything": "at all"}),
                )],
            },
            {"name": "Use", "actions": [under_test]},
        ],
    });

    let (status, code, message) = emulator
        .refusal("CreatePipeline", &json!({"pipeline": declared}))
        .await;
    // The keys of one action's configuration are named in SORTED order, and the references
    // of one value in the order the value carries them, so one declaration is refused one
    // way however the map was received.
    let expected = format!(
        "{PREAMBLE}{}{}{}",
        line("Use", "Relay", "Alpha", "FirstVars.one"),
        line("Use", "Relay", "Beta", "SecondVars.two"),
        line("Use", "Relay", "Beta", "SecondVars.two"),
    );
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (400, BAD_ACTION, expected.as_str()),
        "case {case:?}: every offending reference is named"
    );
    assert_eq!(
        stored(&emulator, FRESH).await,
        None,
        "case {case:?}: the refused create minted no pipeline"
    );
}
