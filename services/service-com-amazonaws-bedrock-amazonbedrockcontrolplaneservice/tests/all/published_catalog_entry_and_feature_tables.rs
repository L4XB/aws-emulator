// SPDX-License-Identifier: CC0-1.0

//! Every per-model fact of the published catalogue is reported out of the ENTRY the
//! catalogue holds for that model, and out of the FEATURE table that publishes it.
//!
//! The rules under test, each asserted over a SET of rows rather than over one recorded
//! summary:
//!
//! 1. **A Converse member the model's own entry states is reported, whatever it states.**
//!    `converse.additionalRequestFieldsSchema` and `converse.stopSequencesDefault` are read
//!    off their own published per-model tables: an entry that documents no provider-specific
//!    field states the EMPTY schema and an entry that names no halting sequence states the
//!    EMPTY set, and both are published values a client acts on — "this model adds nothing" —
//!    so they are reported. A model whose entry states neither carries neither member: there
//!    is nothing published to report for it. Neither member is read off the other, off the
//!    model's provider or off a sibling of the same line.
//! 2. **A generation figure is published for the model's LINE.** `converse.maxTokensMaximum`
//!    is the largest answer a request may ask of the model and `converse.maxTokensDefault`
//!    the answer size its line generates when a request asks for none; each is reported for
//!    every model of a line that publishes it and for no model of a line that does not.
//! 3. **A feature with a supported-models table of its own is read off that table.**
//!    `featuresSupported.promptOptimization` answers for the models the prompt-optimization
//!    table lists, so two models of one provider — two sizes of one line, two revisions of
//!    one image family — differ, whatever their modalities, features or inference types.
//! 4. **A guardrail decides about the CONTENT a model answers.** It applies to a model whose
//!    answer is a written turn, and beside those to the IMAGE models Amazon Bedrock's own
//!    guardrail table publishes, since a generated image is content a policy decides about
//!    too; a model that answers a vector, a score or a clip carries no guardrail support.
//! 5. **What the model answers decides how it is invoked.** A model published with a VIDEO
//!    answer generates a clip that is written to Amazon S3 rather than answered in the
//!    response body, so an asynchronous invocation is started for it and no synchronous
//!    `InvokeModel` call is offered; and a model published with video UNDERSTANDING carries
//!    the clip formats a turn may attach to it.
//!
//! Every member above is RECORDED behaviour: the on-disk model declares the ten members
//! `FoundationModelSummary` carries and none of these
//! (`smithy_query(query="shape",shape="FoundationModelSummary")` lists modelArn/modelId/
//! modelName/providerName/inputModalities/outputModalities/responseStreamingSupported/
//! customizationsSupported/inferenceTypesSupported/modelLifecycle), so the rules above are
//! the statement, checked against the published tables this crate holds.
//!
//! The rows include models the report these rules were written for does not cite, and each
//! rule is also read back through `GetFoundationModel`, so a listing and a read cannot
//! disagree about one of them.

use serde_json::Value;

use bedrock::state::FOUNDATION_MODELS;
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{emulator, label, Emulator, Reply, REGION};

/// The path `ListFoundationModels` is bound to, and the prefix `GetFoundationModel` reads
/// one model under (`smithy_query(query="operation",operation="ListFoundationModels")`).
const PATH: &str = "/foundation-models";

/// The schema an entry that documents no provider-specific request field states.
const EMPTY_SCHEMA: &str = "{}";

/// The clip formats a turn may carry to a model published with video understanding
/// (`VideoFormat` of the Amazon Bedrock Runtime model), in the published order.
const VIDEO_FORMATS: &[&str] = &[
    "mkv", "mov", "mp4", "webm", "flv", "mpeg", "mpg", "wmv", "three_gp",
];

async fn list(emu: &Emulator) -> Reply {
    emu.call_in_region(REGION, "GET", PATH, None).await
}

async fn read(emu: &Emulator, model_id: &str) -> Reply {
    emu.call_in_region(REGION, "GET", &format!("{PATH}/{}", label(model_id)), None)
        .await
}

fn summaries(case: &str, reply: &Reply) -> Vec<Value> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: a listing must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("modelSummaries")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: modelSummaries must be a present array, got {:?}",
                reply.body
            )
        })
        .clone()
}

fn summary_of(case: &str, listed: &[Value], model_id: &str) -> Value {
    listed
        .iter()
        .find(|row| row.get("modelId").and_then(Value::as_str) == Some(model_id))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the listing must carry {model_id:?}"))
}

/// The projection `GetFoundationModel` answers for `model_id`, which must be the summary the
/// listing carries for it.
async fn read_projection(emu: &Emulator, case: &str, listed: &Value, model_id: &str) {
    let reply = read(emu, model_id).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: a read of {model_id:?} must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let details = reply.get("modelDetails");
    assert_eq!(
        &details, listed,
        "case {case:?}: expected the read of {model_id:?} to report the listed projection \
         {listed:?}, got {details:?}"
    );
}

// ---------------------------------------------------------------------------------------
// 1 and 2. The Converse members a model's own entry and its line publish.
// ---------------------------------------------------------------------------------------

/// One row: a published model and what its entry and its line state about a request.
struct EntryCase {
    model_id: &'static str,
    /// What this row contributes: the combination of published answers it stands for.
    note: &'static str,
    /// The provider-specific field schema the entry states, or `None` for an entry stating
    /// none.
    schema: Option<&'static str>,
    /// Whether the entry states the set of sequences the model halts at before a request
    /// names any.
    states_a_halt_set: bool,
    /// `converse.maxTokensDefault`, the answer size the line generates without being asked.
    max_tokens_default: Option<i64>,
    /// `converse.maxTokensMaximum`, the largest answer the line may be asked for.
    max_tokens_maximum: Option<i64>,
}

const ENTRY_CASES: &[EntryCase] = &[
    EntryCase {
        model_id: "zai.glm-5.3",
        note: "an entry that states the halt set and no schema, on a line that publishes \
               neither generation figure",
        schema: None,
        states_a_halt_set: true,
        max_tokens_default: None,
        max_tokens_maximum: None,
    },
    EntryCase {
        model_id: "qwen.qwen3-coder-480b-a35b-v1:0",
        note: "an entry that states the empty schema beside the halt set",
        schema: Some(EMPTY_SCHEMA),
        states_a_halt_set: true,
        max_tokens_default: None,
        max_tokens_maximum: None,
    },
    EntryCase {
        model_id: "openai.gpt-5.6-sol",
        note: "an entry that states a real provider-specific field, on a line with a ceiling \
               and no default size",
        schema: Some(
            r#"{"reasoning_config":{"type":"enum","default":"medium","enum":["none","low","medium","high","xhigh","max"]}}"#,
        ),
        states_a_halt_set: true,
        max_tokens_default: None,
        max_tokens_maximum: Some(131_072),
    },
    EntryCase {
        model_id: "anthropic.claude-haiku-4-5-20251001-v1:0",
        note: "an entry that states the empty schema and NO halt set, on the one line that \
               publishes both generation figures",
        schema: Some(EMPTY_SCHEMA),
        states_a_halt_set: false,
        max_tokens_default: Some(8192),
        max_tokens_maximum: Some(65_536),
    },
    EntryCase {
        model_id: "anthropic.claude-opus-4-8",
        note: "a model of that same line whose entry states the halt set and no schema, so \
               the line's figures are the line's and the entry's answers are its own",
        schema: None,
        states_a_halt_set: true,
        max_tokens_default: Some(8192),
        max_tokens_maximum: Some(65_536),
    },
    EntryCase {
        model_id: "amazon.nova-micro-v1:0",
        note: "an entry that states neither member, with a ceiling published for the model \
               itself and no default size",
        schema: None,
        states_a_halt_set: false,
        max_tokens_default: None,
        max_tokens_maximum: Some(5120),
    },
];

#[tokio::test]
async fn a_converse_member_is_reported_out_of_the_entry_and_the_line_that_publish_it() {
    let emu = emulator();
    let listed = summaries("the whole catalogue", &list(&emu).await);

    for case in ENTRY_CASES {
        let name = case.model_id;
        let note = case.note;
        let summary = summary_of(name, &listed, name);
        let converse = summary.get("converse").cloned().unwrap_or_else(|| {
            panic!("case {name:?} ({note}): a model that answers a written turn carries a Converse record, got {summary:?}")
        });

        assert_eq!(
            converse
                .get("additionalRequestFieldsSchema")
                .and_then(Value::as_str),
            case.schema,
            "case {name:?} ({note}): expected converse.additionalRequestFieldsSchema {:?}, got \
             {converse:?}",
            case.schema
        );
        assert_eq!(
            converse.get("stopSequencesDefault"),
            case.states_a_halt_set
                .then(|| Value::Array(Vec::new()))
                .as_ref(),
            "case {name:?} ({note}): expected converse.stopSequencesDefault to be reported as \
             the empty set the entry states: {:?}, got {converse:?}",
            case.states_a_halt_set
        );
        assert_eq!(
            converse.get("maxTokensDefault").and_then(Value::as_i64),
            case.max_tokens_default,
            "case {name:?} ({note}): expected converse.maxTokensDefault {:?}, got {converse:?}",
            case.max_tokens_default
        );
        assert_eq!(
            converse.get("maxTokensMaximum").and_then(Value::as_i64),
            case.max_tokens_maximum,
            "case {name:?} ({note}): expected converse.maxTokensMaximum {:?}, got {converse:?}",
            case.max_tokens_maximum
        );

        read_projection(&emu, name, &summary, name).await;
    }
}

#[tokio::test]
async fn a_default_answer_size_is_reported_for_every_model_of_a_line_that_publishes_one() {
    let emu = emulator();
    let listed = summaries("the whole catalogue", &list(&emu).await);

    // The figure belongs to the LINE, so it holds of every model of that line and of no
    // model of another — including models no report of this rule cites.
    for model in FOUNDATION_MODELS {
        let name = model.model_id;
        let summary = summary_of(name, &listed, name);
        let Some(converse) = summary.get("converse") else {
            continue;
        };
        let published = bedrock::state::model_max_tokens_default(model).map(i64::from);
        assert_eq!(
            converse.get("maxTokensDefault").and_then(Value::as_i64),
            published,
            "case {name:?}: expected converse.maxTokensDefault {published:?} for the line \
             {:?} publishes its models under, got {converse:?}",
            model.provider_name
        );
    }
}

// ---------------------------------------------------------------------------------------
// 3. A feature with a table of its own is read off that table.
// ---------------------------------------------------------------------------------------

/// One row: a published model and whether the prompt-optimization table lists it. The pairs
/// are siblings — two sizes of one line, two revisions of one image family, two embedding
/// models of one provider — so what differs between them is the table and nothing else.
const PROMPT_OPTIMIZATION_CASES: &[(&str, bool, &str)] = &[
    (
        "amazon.nova-lite-v1:0",
        true,
        "a model the table lists, whose row publishes no feature value for it",
    ),
    (
        "amazon.nova-pro-v1:0",
        false,
        "its sibling of the same line, which the table does not list",
    ),
    (
        "stability.stable-image-core-v1:1",
        true,
        "an IMAGE model the table lists, so the member is no consequence of the turn",
    ),
    (
        "stability.stable-outpaint-v1:0",
        false,
        "a model of that same image family the table does not list",
    ),
    (
        "cohere.embed-english-v3",
        true,
        "an EMBEDDING model the table lists",
    ),
    (
        "cohere.embed-v4:0",
        false,
        "a newer embedding model of the same provider the table does not list",
    ),
];

#[tokio::test]
async fn prompt_optimization_answers_out_of_the_features_own_published_table() {
    let emu = emulator();
    let listed = summaries("the whole catalogue", &list(&emu).await);

    for (model_id, published, note) in PROMPT_OPTIMIZATION_CASES {
        let summary = summary_of(model_id, &listed, model_id);
        let features = summary.get("featuresSupported").cloned().unwrap_or(Value::Null);
        assert_eq!(
            features.get("promptOptimization").and_then(Value::as_bool),
            Some(*published),
            "case {model_id:?} ({note}): expected featuresSupported.promptOptimization \
             {published:?}, got {features:?}"
        );
        assert_eq!(
            bedrock::state::PROMPT_OPTIMIZATION_MODELS.contains(model_id),
            *published,
            "case {model_id:?} ({note}): the table this row asserts against must list it \
             {published:?}"
        );
        read_projection(&emu, model_id, &summary, model_id).await;
    }
}

// ---------------------------------------------------------------------------------------
// 4. A guardrail decides about the content a model answers.
// ---------------------------------------------------------------------------------------

/// One row: a published model and whether a guardrail may be applied to it.
const GUARDRAIL_CASES: &[(&str, bool, &str)] = &[
    (
        "writer.palmyra-x5-v1:0",
        true,
        "a model whose answer is a written turn",
    ),
    (
        "stability.stable-style-transfer-v1:0",
        true,
        "an image model the guardrail table publishes",
    ),
    (
        "stability.stable-diffusion-xl-v1",
        false,
        "an image model of the same provider the guardrail table does not publish",
    ),
    (
        "amazon.titan-embed-text-v1",
        false,
        "a model whose answer is a vector: no policy has content to decide about",
    ),
    (
        "amazon.nova-2-sonic-v1:0",
        false,
        "a model that answers by SPEAKING, carried by a two-way stream",
    ),
    (
        "luma.ray-v2:0",
        false,
        "a model whose answer is a clip written to Amazon S3",
    ),
];

#[tokio::test]
async fn a_guardrail_applies_to_the_models_whose_answered_content_a_policy_decides_about() {
    let emu = emulator();
    let listed = summaries("the whole catalogue", &list(&emu).await);

    for (model_id, guarded, note) in GUARDRAIL_CASES {
        let summary = summary_of(model_id, &listed, model_id);
        assert_eq!(
            summary.get("guardrailsSupported").and_then(Value::as_bool),
            Some(*guarded),
            "case {model_id:?} ({note}): expected guardrailsSupported {guarded:?}, got {summary:?}"
        );
        read_projection(&emu, model_id, &summary, model_id).await;
    }
}

// ---------------------------------------------------------------------------------------
// 5. What the model answers decides how it is invoked.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_model_that_answers_a_clip_is_invoked_asynchronously_and_never_in_one_piece() {
    let emu = emulator();
    let listed = summaries("the whole catalogue", &list(&emu).await);

    // Every row whose published answer is a clip, and the rows beside it that answer
    // otherwise: the asynchronous mode holds of the first kind and of no other.
    for model in FOUNDATION_MODELS {
        let name = model.model_id;
        let answers_a_clip = model.output_modalities.contains(&"VIDEO");
        let summary = summary_of(name, &listed, name);
        let apis = summary
            .get("inferenceAPIsSupported")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            apis.get("asyncInvoke").and_then(Value::as_bool),
            Some(answers_a_clip),
            "case {name:?}: an asynchronous invocation is started for a model whose answer is a \
             clip ({answers_a_clip:?}) and for no other, got {apis:?}"
        );
        if answers_a_clip {
            assert_eq!(
                apis["invokeModel"]["sync"].as_bool(),
                Some(false),
                "case {name:?}: a clip is written to Amazon S3 instead of a response body, so \
                 no synchronous InvokeModel call is offered, got {apis:?}"
            );
            assert_eq!(
                summary.get("outputModalities").cloned(),
                Some(Value::Array(vec![Value::String("VIDEO".to_string())])),
                "case {name:?}: the row publishes a clip as what it answers, got {summary:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_model_published_with_video_understanding_carries_the_clip_formats_a_turn_may_attach() {
    let emu = emulator();
    let listed = summaries("the whole catalogue", &list(&emu).await);
    let expected: Vec<Value> = VIDEO_FORMATS
        .iter()
        .map(|format| Value::String((*format).to_string()))
        .collect();

    // The rows differ along the modality set the model takes: text with an image and a clip,
    // text with an image, and text alone.
    let cases = [
        ("amazon.nova-2-lite-v1:0", true, "a model published with video understanding"),
        ("amazon.nova-lite-v1:0", true, "a model of the earlier line, published with it too"),
        (
            "anthropic.claude-sonnet-4-20250514-v1:0",
            false,
            "a model that takes text and an image and no clip",
        ),
        (
            "mistral.devstral-2-123b",
            false,
            "a model that takes text alone",
        ),
    ];

    for (model_id, takes_a_clip, note) in cases {
        let summary = summary_of(model_id, &listed, model_id);
        let converse = summary.get("converse").cloned().unwrap_or(Value::Null);
        let formats = converse.get("userVideoTypesSupported").cloned();
        assert_eq!(
            formats,
            Some(Value::Array(if takes_a_clip {
                expected.clone()
            } else {
                Vec::new()
            })),
            "case {model_id:?} ({note}): converse.userVideoTypesSupported reports the clip \
             formats for a model that takes one and the empty list for every other, got \
             {converse:?}"
        );
        assert_eq!(
            summary
                .get("inputModalities")
                .and_then(Value::as_array)
                .is_some_and(|values| values.contains(&Value::String("VIDEO".to_string()))),
            takes_a_clip,
            "case {model_id:?} ({note}): the formats follow the modality the row publishes, got \
             {summary:?}"
        );
        read_projection(&emu, model_id, &summary, model_id).await;
    }
}

// ---------------------------------------------------------------------------------------
// The one deprecated-line row the report names, read as a whole.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_batch_job_and_a_reasoning_block_answer_what_the_models_entry_publishes() {
    let emu = emulator();
    let listed = summaries("the whole catalogue", &list(&emu).await);

    // The rows differ along the two scopes a batch job is published per and along where the
    // model's reasoning arrives: a model a job accepts in neither scope, one it accepts
    // across regions alone, and one it accepts in both.
    let cases = [
        (
            "anthropic.claude-sonnet-4-20250514-v1:0",
            (false, true),
            Some(true),
            "a model a job accepts from another region alone, whose reasoning arrives in the \
             answer text",
        ),
        (
            "anthropic.claude-sonnet-4-5-20250929-v1:0",
            (true, true),
            Some(false),
            "a model of the same line a job accepts in both scopes, whose reasoning arrives in \
             a block of its own",
        ),
        (
            "writer.palmyra-x5-v1:0",
            (false, false),
            None,
            "a model a job accepts in neither scope, whose line publishes no reasoning",
        ),
    ];

    for (model_id, (in_region, cross_region), embedded, note) in cases {
        let summary = summary_of(model_id, &listed, model_id);
        let batch = summary.get("batchSupported").cloned().unwrap_or(Value::Null);
        assert_eq!(
            (
                batch.get("baseModelSupported").and_then(Value::as_bool),
                batch.get("crossRegionSupported").and_then(Value::as_bool),
            ),
            (Some(in_region), Some(cross_region)),
            "case {model_id:?} ({note}): expected batchSupported to answer {in_region:?} for a \
             job where the model is offered and {cross_region:?} for one from another region, \
             got {batch:?}"
        );
        let converse = summary.get("converse").cloned().unwrap_or(Value::Null);
        let reasoning = converse.get("reasoningSupported").cloned();
        match embedded {
            Some(embedded) => assert_eq!(
                (
                    reasoning
                        .as_ref()
                        .and_then(|block| block.get("isSupported"))
                        .and_then(Value::as_bool),
                    reasoning
                        .as_ref()
                        .and_then(|block| block.get("embedded"))
                        .and_then(Value::as_bool),
                ),
                (Some(true), Some(embedded)),
                "case {model_id:?} ({note}): expected converse.reasoningSupported to report a \
                 reasoning arriving embedded {embedded:?}, got {converse:?}"
            ),
            None => assert!(
                reasoning.is_none(),
                "case {model_id:?} ({note}): a model whose line publishes no reasoning raises no \
                 question about where it would arrive, got {converse:?}"
            ),
        }
        read_projection(&emu, model_id, &summary, model_id).await;
    }
}
