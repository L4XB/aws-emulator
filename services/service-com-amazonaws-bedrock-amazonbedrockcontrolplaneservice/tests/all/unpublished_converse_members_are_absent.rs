// SPDX-License-Identifier: CC0-1.0

//! A Converse member is reported for a model whose published ENTRY states it, and for no
//! other.
//!
//! # The rule under test
//!
//! The Converse record of a model summary reports what the model's own published entry
//! states about a request — the schema of the provider-specific fields the model accepts and
//! the stop sequences it halts at before a request names any — for every model whose entry
//! states it, WHATEVER that entry states. The empty JSON object and the empty stop-sequence
//! set are published values of their own: they say the entry was written and that the model
//! adds no provider-specific field and halts at no sequence of its own, which is an answer a
//! client can act on. A model whose entry states neither carries neither member at all,
//! because the catalog has nothing to report for it — so each member is read off its own
//! published per-model table and not from the model's provider, its modalities or its
//! siblings in the same line.
//!
//! The members that answer what a turn may ATTACH are reported for every model the API
//! reaches, empty where nothing of that kind reaches the model: "no attachment of this kind"
//! is the published answer there. This suite pins both halves, so neither spreads to the
//! other.
//!
//! The capability members are RECORDED behaviour: the on-disk model declares none of them
//! (`smithy_query(query="shape", shape="com.amazonaws.bedrock#FoundationModelSummary")`
//! lists modelArn/modelId/modelName/providerName/inputModalities/outputModalities/
//! responseStreamingSupported/customizationsSupported/inferenceTypesSupported/
//! modelLifecycle), and the recorded `ListFoundationModels` body is where each member's
//! presence and value come from.
//!
//! # What the tables below generalise over
//!
//! The rows span an entry that states a real field schema, entries that state the EMPTY
//! schema, and entries that state no schema at all; a model whose entry states a halt set
//! without a schema and one whose entry states a schema without a halt set, so neither
//! member is read off the other; lines of seven providers; a model with an image modality
//! and models without; and models offered on demand and with reserved capacity. The second
//! test then holds the rule over EVERY row of the published catalogue, and the third reads
//! one model back through `GetFoundationModel` so the listing and the read cannot disagree.
//!
//! `foundation_model_capability_member_shapes.rs` pins the VALUE each of these members
//! carries; this suite is about which members are there at all.

use serde_json::Value;
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use bedrock::state::FOUNDATION_MODELS;

use crate::support::{emulator, label, Emulator, Reply, REGION};

/// The path `ListFoundationModels` is bound to, and the prefix `GetFoundationModel` reads
/// one model under (`smithy_query(query="operation",operation="ListFoundationModels")`).
const PATH: &str = "/foundation-models";

/// The two members that report what the model's own published ENTRY states about a request.
const ENTRY_MEMBERS: &[&str] = &["additionalRequestFieldsSchema", "stopSequencesDefault"];

/// The members that report what a TURN may attach, whose empty list is the published answer
/// for a model no attachment of that kind reaches.
const ATTACHMENT_MEMBERS: &[&str] = &[
    "userDocumentTypesSupported",
    "userImageTypesSupported",
    "userVideoTypesSupported",
];

/// The schema an entry that documents NO provider-specific request field states.
const NO_REQUEST_FIELD: &str = "{}";

/// One row of the table: a published model, and what its entry states about a request.
struct EntryCase {
    /// The `modelId` the listing carries the summary under.
    model_id: &'static str,
    /// What this row contributes.
    note: &'static str,
    /// The provider-specific field schema the model's entry states, or `None` for an entry
    /// that states none at all.
    schema: Option<&'static str>,
    /// Whether the model's entry states the set of stop sequences it halts at before a
    /// request names any.
    states_a_halt_set: bool,
}

const ENTRY_CASES: &[EntryCase] = &[
    EntryCase {
        model_id: "openai.gpt-6-astra",
        note: "an entry that states a real provider-specific request field",
        schema: Some(
            r#"{"reasoning_config":{"type":"enum","default":"medium","enum":["low","medium","high","xhigh","max"]}}"#,
        ),
        states_a_halt_set: true,
    },
    EntryCase {
        model_id: "openai.gpt-6-sol",
        note: "a second model of that same line, whose entry states another value set",
        schema: Some(
            r#"{"reasoning_config":{"type":"enum","default":"medium","enum":["none","low","medium","high","xhigh","max"]}}"#,
        ),
        states_a_halt_set: true,
    },
    EntryCase {
        model_id: "nvidia.nemotron-nano-12b-v2",
        note: "an entry that states the EMPTY schema: the model adds no field of its own",
        schema: Some(NO_REQUEST_FIELD),
        states_a_halt_set: true,
    },
    EntryCase {
        model_id: "qwen.qwen3-32b-v1:0",
        note: "another such entry, on a line whose provider publishes no generation ceiling",
        schema: Some(NO_REQUEST_FIELD),
        states_a_halt_set: true,
    },
    EntryCase {
        model_id: "amazon.nova-2-lite-v1:0",
        note: "an entry that states the empty schema and NO halt set, so neither member is \
               read off the other",
        schema: Some(NO_REQUEST_FIELD),
        states_a_halt_set: false,
    },
    EntryCase {
        model_id: "anthropic.claude-opus-4-6-v1",
        note: "an entry that states a halt set and NO schema, the other way round",
        schema: None,
        states_a_halt_set: true,
    },
    EntryCase {
        model_id: "anthropic.claude-sonnet-4-20250514-v1:0",
        note: "a model of that same line whose entry states neither, published with document \
               input",
        schema: None,
        states_a_halt_set: false,
    },
    EntryCase {
        model_id: "amazon.nova-pro-v1:0",
        note: "a model AWS publishes itself, offered with reserved capacity, taking an image",
        schema: None,
        states_a_halt_set: false,
    },
    EntryCase {
        model_id: "meta.llama3-1-8b-instruct-v1:0",
        note: "a text-only line of a third party",
        schema: None,
        states_a_halt_set: false,
    },
    EntryCase {
        model_id: "mistral.mistral-7b-instruct-v0:2",
        note: "another third-party line, with a ceiling published per model",
        schema: None,
        states_a_halt_set: false,
    },
];

async fn list(emu: &Emulator) -> Reply {
    emu.call_in_region(REGION, "GET", PATH, None).await
}

async fn read(emu: &Emulator, model_id: &str) -> Reply {
    emu.call_in_region(
        REGION,
        "GET",
        &format!("{PATH}/{}", label(model_id)),
        None,
    )
    .await
}

fn summaries(listing: &Reply) -> Vec<Value> {
    assert_eq!(
        listing.status, 200,
        "ListFoundationModels must answer 200, got {} {:?}",
        listing.status, listing.body
    );
    listing
        .get("modelSummaries")
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "modelSummaries must be a present array, got {:?}",
                listing.body
            )
        })
}

/// The summary of `model_id`, or a panic naming the model that is missing.
fn summary_of<'rows>(rows: &'rows [Value], model_id: &str) -> &'rows Value {
    rows.iter()
        .find(|row| row.get("modelId").and_then(Value::as_str) == Some(model_id))
        .unwrap_or_else(|| panic!("the listing must carry the published model {model_id:?}"))
}

/// The Converse record of `summary`, or `None` for a model the API does not reach.
fn converse_of(summary: &Value) -> Option<&serde_json::Map<String, Value>> {
    summary.get("converse").and_then(Value::as_object)
}

#[tokio::test]
async fn an_entry_member_is_reported_only_where_the_entry_states_it() {
    let emu = emulator();
    let listed = summaries(&list(&emu).await);

    for row in ENTRY_CASES {
        let case = row.model_id;
        let note = row.note;
        let summary = summary_of(&listed, case);
        let converse = converse_of(summary).unwrap_or_else(|| {
            panic!("case {case:?} ({note}): a conversational model carries a Converse record, got {summary:?}")
        });

        // The member is PRESENT exactly where the entry states a schema, carrying what the
        // entry states — and it is the key itself that is absent otherwise, not a key
        // carrying a value of its own.
        assert_eq!(
            converse
                .get("additionalRequestFieldsSchema")
                .and_then(Value::as_str),
            row.schema,
            "case {case:?} ({note}): expected converse.additionalRequestFieldsSchema {:?}, got \
             {converse:?}",
            row.schema
        );
        if let Some(schema) = row.schema {
            let parsed: Value = serde_json::from_str(schema).unwrap_or_else(|error| {
                panic!(
                    "case {case:?} ({note}): the schema must be JSON, and {schema:?} does not \
                     parse: {error}"
                )
            });
            assert!(
                parsed.is_object(),
                "case {case:?} ({note}): the published schema is an object of the fields the \
                 entry documents, got {parsed:?}"
            );
        }

        // A halt set the entry states is reported as the empty list it publishes; an entry
        // that states none carries no such member.
        assert_eq!(
            converse.get("stopSequencesDefault"),
            row.states_a_halt_set
                .then(|| Value::Array(Vec::new()))
                .as_ref(),
            "case {case:?} ({note}): expected converse.stopSequencesDefault to be reported: \
             {:?}, got {converse:?}",
            row.states_a_halt_set
        );

        // And what a turn may attach keeps its published answer, empty or not.
        for member in ATTACHMENT_MEMBERS {
            assert!(
                converse.get(*member).is_some_and(Value::is_array),
                "case {case:?} ({note}): converse.{member} reports what a turn may attach, as a \
                 list that is empty where nothing of that kind reaches the model, got \
                 {converse:?}"
            );
        }
    }
}

#[tokio::test]
async fn no_catalogued_model_reports_an_entry_member_its_entry_does_not_state() {
    let emu = emulator();
    let listed = summaries(&list(&emu).await);
    let mut reported_a_schema = 0_usize;
    let mut reported_no_schema = 0_usize;

    for model in FOUNDATION_MODELS {
        let case = model.model_id;
        let summary = summary_of(&listed, case);
        let Some(converse) = converse_of(summary) else {
            // A model the Converse API does not reach carries no Converse record at all,
            // which `foundation_model_capability_member_shapes.rs` is the suite for.
            continue;
        };
        let published = bedrock::state::model_additional_request_fields_schema(model);
        assert_eq!(
            converse
                .get("additionalRequestFieldsSchema")
                .and_then(Value::as_str)
                .map(str::to_string),
            published,
            "case {case:?}: the member reports what the model's published entry states, and \
             nothing where its entry states none, got {converse:?}"
        );
        if published.is_some() {
            reported_a_schema += 1;
        } else {
            reported_no_schema += 1;
        }
        let halts = bedrock::state::model_stop_sequences_default(model);
        assert_eq!(
            converse
                .get("stopSequencesDefault")
                .and_then(Value::as_array)
                .map(|values| values
                    .iter()
                    .filter_map(|value| value.as_str().map(str::to_string))
                    .collect::<Vec<String>>()),
            halts,
            "case {case:?}: the member reports the halt set the model's published entry \
             states, and nothing where its entry states none, got {converse:?}"
        );
    }

    assert!(
        reported_a_schema > 0 && reported_no_schema > 0,
        "the catalogue must hold entries that state a request-field schema and entries that \
         state none, or this suite only pins one side of the rule: {reported_a_schema} with a \
         schema against {reported_no_schema} without"
    );
}

#[tokio::test]
async fn a_read_reports_the_same_members_as_the_listing() {
    let emu = emulator();
    let listed = summaries(&list(&emu).await);

    for row in ENTRY_CASES {
        let case = row.model_id;
        let summary = summary_of(&listed, case);
        let reply = read(&emu, case).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: a read of a published model must answer 200, got {} {:?}",
            reply.status, reply.body
        );
        let details = reply.get("modelDetails");
        let read_converse = details.get("converse").cloned().unwrap_or(Value::Null);
        assert_eq!(
            read_converse,
            summary.get("converse").cloned().unwrap_or(Value::Null),
            "case {case:?}: the read must report the Converse record the listing does, got \
             {read_converse:?}"
        );
        for member in ENTRY_MEMBERS {
            let in_read = read_converse
                .as_object()
                .is_some_and(|record| record.contains_key(*member));
            let in_listing = converse_of(summary).is_some_and(|record| record.contains_key(*member));
            assert_eq!(
                in_read, in_listing,
                "case {case:?} / {member}: a listing and a read agree about whether the member \
                 is reported at all, got {in_read:?} against {in_listing:?}"
            );
        }
    }
}
