// SPDX-License-Identifier: CC0-1.0

//! `InvokeModel` over a TEXT-EMBEDDING model, over this service's own wire.
//!
//! RULE: AWS publishes the embedding surface on `InvokeModel`, so a `modelId` naming a
//! text-embedding model the catalogue carries is SERVED there — 200, the provider's own
//! embedding envelope in the body, carrying one vector of the number of values that model
//! publishes (the size the request asked for where the model publishes a choice) computed
//! from the submitted text, with the input's counted tokens where the envelope reports a
//! count. A body outside the provider's published request schema is refused with the
//! modelled `ValidationException` (400), and the action that frames a TURN into increments
//! serves no embedding at all, since a vector is one value rather than a stream.
//!
//! The rows span what the rule generalises over: the provider whose envelope the model
//! speaks, the published vector size, the version-qualified spellings of one model id, the
//! size the request asks for, and how many texts one request submits.
//!
//! What the vector IS — a feature-hashing vectorization of the text, no trained model
//! anywhere — is `state::embedding`, whose own tests pin the vector's properties; this
//! suite pins what a CLIENT sees over the wire.

use serde_json::{json, Value};

use crate::bedrock_runtime_inference::{emulator, encode_path, post_json, send};

/// One row of the served table: the model, the body a client submits and the values its
/// vector must carry.
struct ServedRow {
    case: &'static str,
    model_id: &'static str,
    body: Value,
    /// Where the vectors live in the provider's response envelope.
    envelope: Envelope,
    /// How many values each vector carries.
    dimensions: usize,
    /// How many vectors the answer carries.
    vectors: usize,
}

/// Which provider's response envelope a row reads its vectors out of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Envelope {
    /// Amazon Titan Text Embeddings: one `embedding`, beside `inputTextTokenCount`.
    Titan,
    /// Cohere Embed: one `embeddings` entry per submitted text, beside `texts`, `id` and
    /// `response_type`.
    Cohere,
}

/// The vectors one answer carries, read out of the provider's envelope.
fn vectors_of(case: &str, envelope: Envelope, body: &Value) -> Vec<Vec<f64>> {
    let read = |value: &Value| -> Vec<f64> {
        value
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a vector, got {body}"))
            .iter()
            .map(|number| {
                number
                    .as_f64()
                    .unwrap_or_else(|| panic!("case {case:?}: expected numbers, got {body}"))
            })
            .collect()
    };
    match envelope {
        Envelope::Titan => vec![read(&body["embedding"])],
        Envelope::Cohere => body["embeddings"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected embeddings, got {body}"))
            .iter()
            .map(read)
            .collect(),
    }
}

fn served_rows() -> Vec<ServedRow> {
    vec![
        ServedRow {
            case: "the current Amazon text-embedding model, at its own vector size",
            model_id: "amazon.titan-embed-text-v2:0",
            body: json!({"inputText": "a cat sat on the mat"}),
            envelope: Envelope::Titan,
            dimensions: 1024,
            vectors: 1,
        },
        ServedRow {
            case: "the same model asked for the smallest vector size it publishes",
            model_id: "amazon.titan-embed-text-v2:0",
            body: json!({"inputText": "a cat sat on the mat", "dimensions": 256}),
            envelope: Envelope::Titan,
            dimensions: 256,
            vectors: 1,
        },
        ServedRow {
            case: "the same model asked for an unscaled vector",
            model_id: "amazon.titan-embed-text-v2:0",
            body: json!({"inputText": "a cat sat on the mat", "normalize": false}),
            envelope: Envelope::Titan,
            dimensions: 1024,
            vectors: 1,
        },
        ServedRow {
            case: "the first-generation Amazon text-embedding model, whose vector is larger",
            model_id: "amazon.titan-embed-text-v1",
            body: json!({"inputText": "a cat sat on the mat"}),
            envelope: Envelope::Titan,
            dimensions: 1536,
            vectors: 1,
        },
        ServedRow {
            case: "that generation under its other published id",
            model_id: "amazon.titan-embed-g1-text-02",
            body: json!({"inputText": "a cat sat on the mat"}),
            envelope: Envelope::Titan,
            dimensions: 1536,
            vectors: 1,
        },
        ServedRow {
            case: "the version-qualified spelling of the first-generation model",
            model_id: "amazon.titan-embed-text-v1:2:8k",
            body: json!({"inputText": "a cat sat on the mat"}),
            envelope: Envelope::Titan,
            dimensions: 1536,
            vectors: 1,
        },
        ServedRow {
            case: "another provider's text-embedding model, in its own envelope",
            model_id: "cohere.embed-english-v3",
            body: json!({"texts": ["a cat sat on the mat"], "input_type": "search_document"}),
            envelope: Envelope::Cohere,
            dimensions: 1024,
            vectors: 1,
        },
        ServedRow {
            case: "that provider asked to embed several texts at once",
            model_id: "cohere.embed-multilingual-v3",
            body: json!({
                "texts": ["a cat sat on the mat", "another text", "a third one"],
                "input_type": "search_query",
                "truncate": "NONE",
            }),
            envelope: Envelope::Cohere,
            dimensions: 1024,
            vectors: 3,
        },
        ServedRow {
            case: "the version-qualified spelling of that provider's model",
            model_id: "cohere.embed-multilingual-v3:0:512",
            body: json!({"texts": ["a cat sat on the mat"], "input_type": "classification"}),
            envelope: Envelope::Cohere,
            dimensions: 1024,
            vectors: 1,
        },
        ServedRow {
            case: "a text past the model's own context window, which the request asked to \
                   truncate",
            model_id: "cohere.embed-english-v3",
            body: json!({
                "texts": ["word ".repeat(1_000)],
                "input_type": "search_document",
                "truncate": "END",
            }),
            envelope: Envelope::Cohere,
            dimensions: 1024,
            vectors: 1,
        },
    ]
}

/// RULE: a text-embedding model is SERVED by `InvokeModel` — the provider's own embedding
/// envelope, carrying as many vectors as the request submitted texts, each of the number of
/// values that model publishes, computed from the text that was submitted.
#[tokio::test]
async fn invoke_model_answers_a_vector_for_every_text_embedding_model_the_catalogue_carries() {
    let router = emulator();
    for row in served_rows() {
        let case = row.case;
        let call = post_json(
            &router,
            &format!("/model/{}/invoke", encode_path(row.model_id)),
            &row.body,
        )
        .await;
        assert_eq!(
            call.status,
            200,
            "case {case:?}: expected the embedding to be served, got {} / {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        assert_eq!(
            call.header("content-type"),
            "application/json",
            "case {case:?}: the answer is JSON, got {:?}",
            call.header("content-type")
        );
        let answered = call.json();
        let vectors = vectors_of(case, row.envelope, &answered);
        assert_eq!(
            vectors.len(),
            row.vectors,
            "case {case:?}: expected {} vector(s), got {}",
            row.vectors,
            vectors.len()
        );
        for (position, vector) in vectors.iter().enumerate() {
            assert_eq!(
                vector.len(),
                row.dimensions,
                "case {case:?}: vector {position} carries {} values, expected {}",
                vector.len(),
                row.dimensions
            );
            assert!(
                vector.iter().any(|value| *value != 0.0),
                "case {case:?}: vector {position} of a text carrying tokens is not the zero \
                 vector"
            );
        }
        match row.envelope {
            Envelope::Titan => {
                assert!(
                    answered["inputTextTokenCount"]
                        .as_u64()
                        .is_some_and(|count| count > 0),
                    "case {case:?}: the envelope reports the input's counted tokens, got \
                     {answered}"
                );
            }
            Envelope::Cohere => {
                assert_eq!(
                    answered["response_type"].as_str(),
                    Some("embeddings_floats"),
                    "case {case:?}: the envelope reports its vectors' type, got {answered}"
                );
                // The texts the answer reports are the texts it EMBEDDED, one per vector —
                // which is what the request submitted unless it asked for an over-long text
                // to be truncated.
                assert_eq!(
                    answered["texts"].as_array().map(Vec::len),
                    Some(row.vectors),
                    "case {case:?}: the envelope reports one text per vector, got {answered}"
                );
                if row.body.get("truncate").is_none() {
                    assert_eq!(
                        answered["texts"], row.body["texts"],
                        "case {case:?}: the envelope reports the texts it embedded, got \
                         {answered}"
                    );
                }
                assert!(
                    answered["id"].as_str().is_some_and(|id| !id.is_empty()),
                    "case {case:?}: the envelope reports the identifier of the call, got \
                     {answered}"
                );
            }
        }

        // The same request, served again: an embedding is a function of the text, so a
        // client that stored a vector and embeds the text again finds the same one.
        let again = post_json(
            &router,
            &format!("/model/{}/invoke", encode_path(row.model_id)),
            &row.body,
        )
        .await;
        assert_eq!(
            vectors_of(case, row.envelope, &again.json()),
            vectors,
            "case {case:?}: the same text must answer the same vector"
        );
    }
}

/// RULE: two different texts answer two different vectors, so a client can tell the
/// embedding of one text from the embedding of another.
#[tokio::test]
async fn two_texts_answer_two_vectors() {
    let router = emulator();
    let model_id = "amazon.titan-embed-text-v2:0";
    let embed = |text: &'static str| {
        let router = &router;
        async move {
            let call = post_json(
                router,
                &format!("/model/{}/invoke", encode_path(model_id)),
                &json!({ "inputText": text, "dimensions": 256 }),
            )
            .await;
            assert_eq!(
                call.status,
                200,
                "case {text:?}: expected the embedding to be served, got {} / {}",
                call.status,
                String::from_utf8_lossy(&call.body)
            );
            vectors_of(text, Envelope::Titan, &call.json())
                .pop()
                .unwrap_or_default()
        }
    };
    let first = embed("the quick brown fox jumps over the lazy dog").await;
    let second = embed("entirely unrelated wording about submarines").await;
    assert_ne!(
        first, second,
        "case \"two texts\": two different texts must answer two different vectors"
    );
}

/// RULE: the vector this surface answers for a text is the vector this emulator holds for
/// the same text everywhere else — the workspace's one text vectorization — so a client that
/// embeds a text here and a knowledge base that indexes it agree about it rather than
/// carrying two vectors that could drift.
#[tokio::test]
async fn the_vector_this_surface_answers_is_the_one_this_emulator_holds_for_the_text() {
    let router = emulator();
    // The published vector size of the model below, which is the dimension the shared
    // vectorization is asked for.
    const WIDTH: usize = 1024;
    let text = "a cat sat on the mat";
    let call = post_json(
        &router,
        &format!("/model/{}/invoke", encode_path("amazon.titan-embed-text-v2:0")),
        &json!({ "inputText": text }),
    )
    .await;
    assert_eq!(
        call.status,
        200,
        "case \"the served vector\": expected the embedding to be served, got {} / {}",
        call.status,
        String::from_utf8_lossy(&call.body)
    );
    let answered = vectors_of("the served vector", Envelope::Titan, &call.json())
        .pop()
        .unwrap_or_default();
    let held: Vec<f64> = service_common::text_vector::term_frequency_vector(text, WIDTH, true)
        .into_iter()
        .map(f64::from)
        .collect();
    assert_eq!(
        answered, held,
        "case \"the served vector\": expected the vector this emulator holds for {text:?}, got a \
         different one"
    );
}

/// RULE: a body outside the invoked provider's published embedding request schema is
/// refused with the modelled `ValidationException` (400), and the action that frames a turn
/// into increments serves no embedding at all.
#[tokio::test]
async fn an_embedding_request_outside_the_published_schema_is_refused() {
    let router = emulator();
    // (case, the model, the body)
    let rows: [(&str, &str, &str); 6] = [
        (
            "no text at all",
            "amazon.titan-embed-text-v2:0",
            r#"{"dimensions":256}"#,
        ),
        (
            "an empty text",
            "amazon.titan-embed-text-v2:0",
            r#"{"inputText":""}"#,
        ),
        (
            "a vector size the model does not publish",
            "amazon.titan-embed-text-v2:0",
            r#"{"inputText":"a cat","dimensions":768}"#,
        ),
        (
            "a body that is not the provider's request object",
            "amazon.titan-embed-text-v2:0",
            r#"["a cat"]"#,
        ),
        (
            "no texts at all",
            "cohere.embed-english-v3",
            r#"{"input_type":"search_document"}"#,
        ),
        (
            "an input type the provider does not publish",
            "cohere.embed-english-v3",
            r#"{"texts":["a cat"],"input_type":"indexing"}"#,
        ),
    ];
    for (case, model_id, body) in rows {
        let call = send(
            &router,
            "POST",
            &format!("/model/{}/invoke", encode_path(model_id)),
            &[("content-type", "application/json")],
            body.as_bytes().to_vec(),
        )
        .await;
        assert_eq!(
            call.status,
            400,
            "case {case:?}: expected the request to be refused, got {} / {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        assert_eq!(
            call.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            call.error_code()
        );
        assert!(
            call.json()["message"]
                .as_str()
                .is_some_and(|message| message.contains("Malformed input request")),
            "case {case:?}: the refusal states what is wrong with the body, got {}",
            call.json()
        );
    }

    // The streaming surface: a vector is one value rather than a turn arriving in
    // increments, so the action that frames increments does not serve an embedding model —
    // refused on the ACTION, before any stream is opened.
    let streamed = send(
        &router,
        "POST",
        &format!(
            "/model/{}/invoke-with-response-stream",
            encode_path("amazon.titan-embed-text-v2:0")
        ),
        &[("content-type", "application/json")],
        br#"{"inputText":"a cat"}"#.to_vec(),
    )
    .await;
    assert_eq!(
        streamed.status,
        400,
        "case \"the streaming surface\": expected the action to refuse the model, got {} / {}",
        streamed.status,
        String::from_utf8_lossy(&streamed.body)
    );
    assert_eq!(
        streamed.error_code(),
        "ValidationException",
        "case \"the streaming surface\": expected ValidationException, got {:?}",
        streamed.error_code()
    );
}
