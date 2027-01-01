// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service lists a reranking-model value set in when it refuses a value outside
//! it, end to end over HTTP.
//!
//! THE RULE UNDER TEST: a value outside a modelled enum's value set is refused with AWS's
//! constraint clause, and the bracketed value set in it is listed in the order THIS SERVICE
//! publishes that set — not in the order the on-disk schema happens to present it, and not
//! sorted. For the set the reranking-model types form (`CUSTOM`, `MANAGED`, `NONE`;
//! `smithy_query(query="shape",shape="RerankingModelType")`) the published order ends with the
//! service's own managed model: `[CUSTOM, NONE, MANAGED]`. The order is a property of the value
//! SET, so every member admitting exactly those three values states them alike, whichever
//! operation carried the value and however deep in the request it sat.
//!
//! The rows span what the rule generalises over: which operation carries the member (`Retrieve`
//! carries it at `retrievalConfiguration`, `RetrieveAndGenerate` three members deeper), and
//! which value outside the set was submitted (a value of another vocabulary, a modelled value
//! in the wrong case, an empty one, a modelled value with a suffix).

use serde_json::{json, Value};

use crate::knowledge_base_retrieval::Emulator;
use crate::sessions::{call, error_code, label, REGION};

/// The query every row below carries; none of them is ever run.
const QUERY: &str = "office hours";

/// A text model reference a `RetrieveAndGenerate` request has to carry: the member is required
/// of the request, so the row carries one while the refusal it reads is about another member.
const GENERATION_MODEL: &str = "anthropic.claude-3-5-sonnet-20240620-v1:0";

/// The reranking-model value set as this service publishes it, which is what every clause below
/// has to state.
const STATED_VALUE_SET: &str = "CUSTOM, NONE, MANAGED";

/// The whole message one enum violation earns, in the framework's own envelope.
fn one_enum_error(value: &str, member: &str, values: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must satisfy enum value set: [{values}]"
    )
}

/// `POST /knowledgebases/{knowledgeBaseId}/retrieve` carrying `managed` as its managed search.
fn retrieve_request(knowledge_base_id: &str, managed: Value) -> (String, Value) {
    (
        format!("/knowledgebases/{}/retrieve", label(knowledge_base_id)),
        json!({
            "retrievalQuery": { "text": QUERY },
            "retrievalConfiguration": { "managedSearchConfiguration": managed },
        }),
    )
}

/// `POST /retrieveAndGenerate` carrying the same managed search, three members deeper.
fn generate_request(knowledge_base_id: &str, managed: Value) -> (String, Value) {
    (
        "/retrieveAndGenerate".to_string(),
        json!({
            "input": { "text": QUERY },
            "retrieveAndGenerateConfiguration": {
                "type": "KNOWLEDGE_BASE",
                "knowledgeBaseConfiguration": {
                    "knowledgeBaseId": knowledge_base_id,
                    "modelArn": format!(
                        "arn:aws:bedrock:{REGION}::foundation-model/{GENERATION_MODEL}"
                    ),
                    "retrievalConfiguration": { "managedSearchConfiguration": managed },
                },
            },
        }),
    )
}

/// RULE: a `rerankingModelType` outside the value set earns the constraint clause stating that
/// set in the order this service publishes it, whichever operation carried the member and
/// whatever value was submitted.
#[tokio::test]
async fn the_reranking_model_value_set_is_stated_in_the_order_this_service_publishes() {
    let emulator = Emulator::new("reranking-value-set-index");
    let knowledge_base = emulator.managed_knowledge_base("reranking-value-set-kb").await;

    // The member path each operation reports the offending member at: the leaf is the same
    // member of the same shape, reached through each operation's own request.
    const RETRIEVE_MEMBER: &str =
        "retrievalConfiguration.managedSearchConfiguration.rerankingModelType";
    const GENERATE_MEMBER: &str = "retrieveAndGenerateConfiguration.knowledgeBaseConfiguration\
                                   .retrievalConfiguration.managedSearchConfiguration\
                                   .rerankingModelType";

    // Each value is outside the set: a value of another vocabulary, a modelled value in the
    // wrong case, an empty one, a modelled value carrying a suffix, and a near-miss spelling.
    let values = ["AUTOMATIC", "custom", "", "MANAGED_V2", "NO_RERANK"];

    for value in values {
        let managed = json!({ "rerankingModelType": value });
        let rows: Vec<(&str, (String, Value), &str)> = vec![
            ("Retrieve", retrieve_request(&knowledge_base, managed.clone()), RETRIEVE_MEMBER),
            (
                "RetrieveAndGenerate",
                generate_request(&knowledge_base, managed.clone()),
                GENERATE_MEMBER,
            ),
        ];
        for (operation, (path, body), member) in rows {
            let case = format!("{value:?} on {operation}");
            let case = case.as_str();
            let (status, answer) = call(&emulator.router, "POST", &path, body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the modelled 400, got {status} {answer:?}"
            );
            assert_eq!(
                error_code(&answer),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {answer:?}"
            );
            assert_eq!(
                answer["message"].as_str().unwrap_or_default(),
                one_enum_error(value, member, STATED_VALUE_SET),
                "case {case:?}: expected the value set stated in this service's order, got \
                 {answer:?}"
            );
        }
    }
}

/// RULE (the other side): every value the set DOES hold is accepted by the constraint layer, so
/// the clause above is about membership and not about the order the values are listed in — a
/// request naming one of the three is read by the handler, which answers for the configuration
/// it makes rather than for the value's spelling.
#[tokio::test]
async fn every_value_the_set_holds_passes_the_constraint_layer() {
    let emulator = Emulator::new("reranking-value-set-members-index");
    let knowledge_base = emulator
        .managed_knowledge_base("reranking-value-set-members-kb")
        .await;

    // The three values the set holds, each with the status the request earns once the
    // constraint layer has let it through: the caller's own model with no configuration beside
    // it is the service's own requirement sentence (400), the service's own model is refused as
    // a reranking nothing here runs (400), and asking for none at all is served (200). What
    // matters here is that NONE of them is refused with an enum-membership clause.
    let rows = [
        ("CUSTOM", 400),
        ("MANAGED", 400),
        ("NONE", 200),
    ];

    for (value, status) in rows {
        let (path, body) = retrieve_request(&knowledge_base, json!({ "rerankingModelType": value }));
        let (answered, answer) = call(&emulator.router, "POST", &path, body).await;
        assert_eq!(
            answered, status,
            "case {value:?}: expected {status}, got {answered} {answer:?}"
        );
        let message = answer["message"].as_str().unwrap_or_default();
        assert!(
            !message.contains("enum value set"),
            "case {value:?}: expected a value the set holds to pass the constraint layer, got \
             {answer:?}"
        );
    }
}
