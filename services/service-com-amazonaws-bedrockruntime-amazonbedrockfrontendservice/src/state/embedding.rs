// SPDX-License-Identifier: CC0-1.0

//! The embedding stage every surface of this service that answers a VECTOR answers from:
//! how a text-embedding request is read, what the vector carries, and the response envelope
//! the invoked provider publishes for it.
//!
//! NO TRAINED EMBEDDING MODEL RUNS IN THIS EMULATOR, and nothing here pretends otherwise.
//! The values a vector carries are not a model's semantic embedding of the text and are
//! never presented as one: they are the classical TERM-FREQUENCY vector of the text, the
//! workspace's ONE text vectorization
//! ([`::service_common::text_vector::term_frequency_vector`]) — the text's own terms,
//! counted, projected into the model's published number of values by the hashing trick and
//! scaled to unit length. The hash chooses which coordinate a term occupies and nothing
//! else: what the vector carries is the term distribution of the submitted text, computed
//! from that text rather than invented.
//!
//! It is the SAME vector this emulator's Bedrock knowledge bases index a document by and
//! rank a query against (`…bedrockagent…::state::ingestion::document_vector`), which is what
//! makes the two agree: on AWS a knowledge base builds its index by invoking an embedding
//! model through this very surface, so a vector a client asks for here and the vector the
//! index holds for the same text are one vector rather than two that could drift. What a
//! client can rely on is therefore the geometry a vector store's geometry is for, over the
//! lexical signal rather than a learned one: the same text always answers the same vector,
//! every vector carries the number of values the invoked model publishes, a unit vector's
//! values lie in `-1..=1`, and two texts' vectors are close exactly where the texts share
//! terms — while lexical overlap is a weaker signal than a learned embedding's, which is the
//! limit and is stated wherever this vector is reported.
//!
//! WHAT IS REAL AROUND THE VECTOR, as everywhere else in this service: the model
//! resolution, the request schema each provider publishes ([`request_rules`]), the input
//! tokens the text is counted as with the one tokenizer this service counts with
//! ([`super::count_text_tokens`]), the context window that count is bounded by
//! ([`super::context_window`]), the truncation the request asked for ([`truncated`]) and the
//! response envelope the provider documents ([`served_body`]).
//!
//! ONE stage for every caller: `InvokeModel` answers a synchronous embedding from here, and
//! a record of a batch inference job over an embedding model is invoked through this same
//! function by the Bedrock control plane's run step, so a batch record and a synchronous
//! call carrying the same body are answered by one computation rather than by two that
//! could drift.
//!
//! Sources for the request and response envelopes, both in the Amazon Bedrock User Guide's
//! "Inference request parameters and response fields for foundation models": "Amazon Titan
//! Text Embeddings" (`inputText` in, with the `dimensions` the V2 model publishes and
//! `normalize`; `embedding` and `inputTextTokenCount` out) and "Cohere Embed" (`texts` and
//! `input_type` in, with `truncate`; `embeddings`, `id`, `texts` and `response_type` out).

use serde_json::{json, Value};

use super::{
    context_window, count_text_tokens, input_rule_violation, required, rule, InputConstraint,
    InputRule, ModelEntry, MALFORMED_BODY_MESSAGE,
};

/// Which provider's embedding request and response envelope a model speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddingFamily {
    /// Amazon Titan Text Embeddings: one `inputText` in, one `embedding` out.
    TitanTextEmbeddings,
    /// Cohere Embed: an array of `texts` in, one vector per text out.
    CohereEmbed,
}

/// How one catalogued embedding model is served: the envelope it speaks and the vector it
/// answers.
#[derive(Debug, Clone, Copy)]
pub struct EmbeddingSpec {
    /// The provider's own request and response envelope.
    pub family: EmbeddingFamily,
    /// How many values the model's vector carries when the request asks for no other size.
    pub dimensions: usize,
    /// The vector sizes the request may ASK for, where the model publishes a `dimensions`
    /// parameter — empty for a model whose vector size is fixed, which is what keeps
    /// `dimensions` out of such a model's request schema. Held as the schema reader
    /// compares a submitted number, so the published set is written once.
    pub selectable_dimensions: &'static [i64],
}

/// The most texts one Cohere Embed request carries: "the maximum number of texts per call
/// is 96" ("Cohere Embed" in the Amazon Bedrock User Guide). A request past it is refused
/// rather than embedded in part, which also bounds how many vectors one call computes.
const MAX_COHERE_TEXTS: usize = 96;

/// The member a Titan Text Embeddings request carries its text under.
const INPUT_TEXT: &str = "inputText";

/// The member a Titan Text Embeddings V2 request asks for a vector size under.
const DIMENSIONS: &str = "dimensions";

/// The member a Titan Text Embeddings V2 request asks for a unit-length vector under
/// ("normalize – flag indicating whether or not to normalize the output embeddings.
/// Defaults to true").
const NORMALIZE: &str = "normalize";

/// The member a Cohere Embed request carries its texts under.
const TEXTS: &str = "texts";

/// The member a Cohere Embed request states what the texts are embedded FOR under, which
/// that provider documents as required.
const INPUT_TYPE: &str = "input_type";

/// The member a Cohere Embed request asks for truncation of an over-long text under.
const TRUNCATE: &str = "truncate";

/// The `input_type` values Cohere publishes.
const INPUT_TYPES: &[&str] = &[
    "search_document",
    "search_query",
    "classification",
    "clustering",
    "image",
];

/// The `truncate` values Cohere publishes: "NONE – returns an error when the input exceeds
/// the maximum input token length. START – discards the start of the input. END – discards
/// the end of the input."
const TRUNCATE_START: &str = "START";
const TRUNCATE_END: &str = "END";
const TRUNCATIONS: &[&str] = &["NONE", TRUNCATE_START, TRUNCATE_END];

/// What a Cohere Embed response reports its vectors' type as: the value that provider
/// documents for an answer of floating-point embeddings.
const EMBEDDINGS_FLOATS: &str = "embeddings_floats";

/// One served embedding: the response body in the provider's own envelope, and the input
/// tokens the submitted text was counted as.
#[derive(Debug, Clone)]
pub struct ServedEmbedding {
    /// The provider's response object, which is what `InvokeModel` answers as its `body`
    /// and what a batch inference record reports as its `modelOutput`.
    pub response: Value,
    /// The tokens the submitted text is, counted with this service's one tokenizer: what
    /// the envelope reports where the provider's response names a count, and what the
    /// invocation is logged and metered under.
    pub input_tokens: u32,
}

/// Serve one embedding request against `model`, or report the sentence the caller refuses
/// it with (the modelled `ValidationException`, HTTP 400, on every surface).
///
/// The order is the order every invoke-surface request is read in: the body is the
/// PROVIDER's own request object, so it is read against that provider's published schema
/// first ([`request_rules`]), and the text it carries is then measured against the model's
/// own context window — an input past it is refused rather than embedded in part
/// ([`context_window`]).
///
/// `request_id` is the identifier the envelope reports where the provider's response
/// carries one; the caller mints it, so it is a value of this service rather than of the
/// request.
pub fn serve_embedding(
    spec: &EmbeddingSpec,
    model: &ModelEntry,
    body: &[u8],
    request_id: &str,
) -> Result<ServedEmbedding, String> {
    let parsed = match serde_json::from_slice::<Value>(body) {
        Ok(value @ Value::Object(_)) => value,
        Ok(_) | Err(_) => return Err(MALFORMED_BODY_MESSAGE.to_string()),
    };
    if let Some(detail) = request_rules(spec)
        .iter()
        .find_map(|rule| input_rule_violation(rule, &parsed))
    {
        return Err(malformed_embedding_request(&detail));
    }
    let submitted = submitted_texts(spec, &parsed)?;
    // "truncate – specifies how the API handles inputs longer than the maximum token
    // length": a request that asked for truncation is served on the text that fits, from the
    // end the member names, and one that asked for none (its default) is refused — never
    // embedded in part silently. The member belongs to the provider that publishes it, so a
    // body of the family whose schema has no `truncate` ([`request_rules`]) truncates
    // nothing, whatever it carries under that name.
    let truncate = match spec.family {
        EmbeddingFamily::CohereEmbed => parsed.get(TRUNCATE).and_then(Value::as_str),
        EmbeddingFamily::TitanTextEmbeddings => None,
    };
    let mut texts: Vec<String> = Vec::with_capacity(submitted.len());
    for text in submitted {
        if context_window::exceeds_context_window(model, count_text_tokens(&text)) {
            match truncated(&text, model.context_window, truncate) {
                Some(shortened) => texts.push(shortened),
                None => return Err(context_window::INPUT_TOKENS_EXCEEDED_MESSAGE.to_string()),
            }
        } else {
            texts.push(text);
        }
    }
    // What the envelope reports as the input's tokens is what was EMBEDDED, counted with
    // this service's one tokenizer.
    let input_tokens = texts
        .iter()
        .map(|text| count_text_tokens(text))
        .fold(0_u32, u32::saturating_add);
    let dimensions = requested_dimensions(spec, &parsed);
    // "normalize – flag indicating whether or not to normalize the output embeddings.
    // Defaults to true": every embedding answered here is a unit vector unless the one
    // model that publishes the parameter was asked for an unscaled one.
    let normalize = parsed
        .get(NORMALIZE)
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let vectors: Vec<Vec<f32>> = texts
        .iter()
        .map(|text| text_vector(text, dimensions, normalize))
        .collect();
    Ok(ServedEmbedding {
        response: served_body(spec, &texts, &vectors, input_tokens, request_id),
        input_tokens,
    })
}

/// The text an over-long input is embedded as, where the request asked for truncation — or
/// `None` where it asked for none, which is the refusal the caller answers with.
///
/// "START – discards the start of the input. END – discards the end of the input" ("Cohere
/// Embed" in the Amazon Bedrock User Guide), so the text kept is the LAST `window` tokens or
/// the FIRST `window` tokens, cut on a token boundary by this service's own tokenizer
/// ([`super::truncate_to_tokens`], [`super::token_ends`]) — the same one the count was taken
/// with. `NONE`, which is the documented default, "returns an error".
fn truncated(text: &str, window: u32, truncate: Option<&str>) -> Option<String> {
    match truncate {
        Some(TRUNCATE_END) => Some(super::truncate_to_tokens(text, window)),
        Some(TRUNCATE_START) => {
            let ends = super::token_ends(text);
            let dropped = ends.len().saturating_sub(window as usize);
            // The offset the kept tail starts at: the end of the last token discarded.
            let from = dropped.checked_sub(1).and_then(|last| ends.get(last).copied());
            Some(from.map_or_else(|| text.to_string(), |from| text[from..].trim_start().to_string()))
        }
        _ => None,
    }
}

/// How an embedding request broke the invoked provider's published request schema, in the
/// sentence the invoke surfaces state a malformed body in.
///
/// The `detail` is the failing member's JSON pointer and the constraint it broke, built by
/// the one reader of a published request schema this service has
/// ([`super::input_rule_violation`]), so a body refused here is refused with the same
/// diagnostic as every other body this service reads.
fn malformed_embedding_request(detail: &str) -> String {
    format!("Malformed input request: {detail}, please reformat your input and try again.")
}

/// The published request schema of an embedding model of `spec`'s family.
fn request_rules(spec: &EmbeddingSpec) -> Vec<InputRule> {
    match spec.family {
        EmbeddingFamily::TitanTextEmbeddings => {
            let mut rules = vec![
                required(&[INPUT_TEXT]),
                rule(
                    &[INPUT_TEXT],
                    InputConstraint::Text {
                        min_length: 1,
                        max_length: usize::MAX,
                    },
                ),
                rule(&[NORMALIZE], InputConstraint::Flag),
            ];
            // The vector size is a member of the schema only of a model that publishes a
            // choice of sizes, and that published choice is what it accepts.
            if !spec.selectable_dimensions.is_empty() {
                rules.push(rule(
                    &[DIMENSIONS],
                    InputConstraint::OneOfNumber(spec.selectable_dimensions),
                ));
            }
            rules
        }
        EmbeddingFamily::CohereEmbed => vec![
            required(&[TEXTS]),
            rule(&[TEXTS], InputConstraint::Items),
            required(&[INPUT_TYPE]),
            rule(&[INPUT_TYPE], InputConstraint::OneOfText(INPUT_TYPES)),
            rule(&[TRUNCATE], InputConstraint::OneOfText(TRUNCATIONS)),
        ],
    }
}

/// The texts one request submits, in the order it carries them: the one `inputText` of a
/// Titan request, and every entry of a Cohere request's `texts`.
fn submitted_texts(spec: &EmbeddingSpec, parsed: &Value) -> Result<Vec<String>, String> {
    match spec.family {
        EmbeddingFamily::TitanTextEmbeddings => Ok(vec![parsed
            .get(INPUT_TEXT)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()]),
        EmbeddingFamily::CohereEmbed => {
            let entries = parsed
                .get(TEXTS)
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default();
            if entries.len() > MAX_COHERE_TEXTS {
                return Err(malformed_embedding_request(&format!(
                    "#/{TEXTS}: expected maxItems: {MAX_COHERE_TEXTS}, actual: {}",
                    entries.len()
                )));
            }
            if entries.is_empty() {
                return Err(malformed_embedding_request(&format!(
                    "#/{TEXTS}: expected minItems: 1, actual: 0"
                )));
            }
            let mut texts = Vec::with_capacity(entries.len());
            for (index, entry) in entries.iter().enumerate() {
                let Some(text) = entry.as_str() else {
                    return Err(malformed_embedding_request(&format!(
                        "#/{TEXTS}/{index}: {entry} is not of the expected type"
                    )));
                };
                texts.push(text.to_string());
            }
            Ok(texts)
        }
    }
}

/// How many values the vectors of one request carry: the size the request asked for, where
/// the model publishes a choice and the request named one of it, and the model's own
/// otherwise.
fn requested_dimensions(spec: &EmbeddingSpec, parsed: &Value) -> usize {
    parsed
        .get(DIMENSIONS)
        .and_then(Value::as_i64)
        .filter(|size| spec.selectable_dimensions.contains(size))
        .and_then(|size| usize::try_from(size).ok())
        .unwrap_or(spec.dimensions)
}

/// The response body one served embedding request answers with, in the provider's own
/// envelope.
fn served_body(
    spec: &EmbeddingSpec,
    texts: &[String],
    vectors: &[Vec<f32>],
    input_tokens: u32,
    request_id: &str,
) -> Value {
    match spec.family {
        EmbeddingFamily::TitanTextEmbeddings => json!({
            "embedding": vectors.first().cloned().unwrap_or_default(),
            "inputTextTokenCount": input_tokens,
        }),
        EmbeddingFamily::CohereEmbed => json!({
            "id": request_id,
            "embeddings": vectors,
            "texts": texts,
            "response_type": EMBEDDINGS_FLOATS,
        }),
    }
}

/// The vector of `text`: `dimensions` values computed from the text itself, scaled to unit
/// length where the request asked for a normalized vector.
///
/// NO TRAINED MODEL RUNS HERE (see this module's docs): the vector is the workspace's ONE
/// text vectorization — the term-frequency vector of the vector-space model, projected into
/// the model's published number of values by the hashing trick
/// ([`::service_common::text_vector::term_frequency_vector`]) — which is the same vector
/// this emulator's knowledge bases index a text by. Every value is finite, and the work is
/// linear in the text, whose length the invoked model's own context window has already
/// bounded ([`serve_embedding`]).
fn text_vector(text: &str, dimensions: usize, normalize: bool) -> Vec<f32> {
    ::service_common::text_vector::term_frequency_vector(text, dimensions, normalize)
}

impl super::ComAmazonawsBedrockruntimeAmazonbedrockfrontendserviceState {
    /// The id an embedding answer reports where the provider's response envelope carries
    /// one: 32 hex characters, the width that provider's own request identifier reads.
    ///
    /// Derived from the state counter plus the request's own values, exactly as this
    /// service's other minted ids are ([`Self::mint_invocation_id`]), so two requests never
    /// collide and the id is not a guessable sequence. `ordinal` is what the CALLER mixes
    /// in beside the model: the clock for a synchronous call, the record's own position for
    /// a record of a batch inference job.
    pub fn mint_embedding_id(&mut self, model_id: &str, ordinal: i64) -> String {
        use ::sha2::{Digest, Sha256};
        self.next_id += 1;
        let seed = format!("{}:{}:{}", self.next_id, model_id, ordinal);
        let digest = Sha256::digest(seed.as_bytes());
        ::hex::encode(digest)[..32].to_string()
    }
}

#[cfg(test)]
mod tests {
    //! The embedding stage itself, driven on bodies built by hand: what a vector carries,
    //! which requests are refused and what each provider's envelope reports. What the
    //! surfaces ANSWER over their own wire is `tests/all/embedding_inference.rs`.

    use super::*;

    /// The Titan Text Embeddings V2 spec, as the catalogue carries it.
    const TITAN_V2: EmbeddingSpec = EmbeddingSpec {
        family: EmbeddingFamily::TitanTextEmbeddings,
        dimensions: 1024,
        selectable_dimensions: &[256, 512, 1024],
    };

    /// The Cohere Embed spec, as the catalogue carries it.
    const COHERE: EmbeddingSpec = EmbeddingSpec {
        family: EmbeddingFamily::CohereEmbed,
        dimensions: 1024,
        selectable_dimensions: &[],
    };

    /// A model entry of the catalogue's shape, with the context window the published model
    /// reads.
    fn entry(model_id: &str, window: u32) -> ModelEntry {
        ModelEntry {
            model_id: model_id.to_string(),
            family: None,
            modality: super::super::ModelModality::Embedding,
            lifecycle: super::super::ModelLifecycle::Active,
            supports_converse: false,
            supports_count_tokens: false,
            supports_async_invoke: false,
            max_output_tokens: 0,
            max_token_budget: 0,
            context_window: window,
            offers_on_demand: true,
            embedding: None,
        }
    }

    /// The vector of one served Titan answer, as a client reads it out of the envelope.
    fn vector_of(served: &ServedEmbedding, case: &str) -> Vec<f64> {
        served.response["embedding"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected an embedding, got {served:?}"))
            .iter()
            .map(|value| value.as_f64().unwrap_or(f64::NAN))
            .collect()
    }

    /// RULE: a served embedding carries the number of values the invoked model publishes —
    /// the size the request asked for where the model publishes a choice — every value of a
    /// unit vector lies in -1..=1, and the same text always answers the same vector.
    #[test]
    fn a_vector_carries_the_published_number_of_values_for_the_text_submitted() {
        // (case, the body, the values the vector must carry)
        let rows: [(&str, Value, usize); 4] = [
            (
                "the model's own size",
                json!({"inputText": "a cat sat on the mat"}),
                1024,
            ),
            (
                "the smallest published size",
                json!({"inputText": "a cat sat on the mat", "dimensions": 256}),
                256,
            ),
            (
                "a middle published size",
                json!({"inputText": "another text entirely", "dimensions": 512}),
                512,
            ),
            (
                "a text of no tokens to hash",
                json!({"inputText": "!!! ???"}),
                1024,
            ),
        ];
        let model = entry("amazon.titan-embed-text-v2:0", 8192);
        for (case, body, expected) in rows {
            let served = serve_embedding(&TITAN_V2, &model, body.to_string().as_bytes(), "an-id")
                .unwrap_or_else(|message| {
                    panic!("case {case:?}: expected a vector, got {message:?}")
                });
            let vector = vector_of(&served, case);
            assert_eq!(
                vector.len(),
                expected,
                "case {case:?}: expected {expected} values, got {}",
                vector.len()
            );
            for (position, value) in vector.iter().enumerate() {
                assert!(
                    (-1.0..=1.0).contains(value),
                    "case {case:?}: value {position} of a unit vector lies in -1..=1, got {value}"
                );
            }
            // The same text, embedded again: an embedding is a function of the text, so a
            // client that stored a vector and embeds the text again finds the same one.
            let again = serve_embedding(&TITAN_V2, &model, body.to_string().as_bytes(), "another")
                .unwrap_or_else(|message| {
                    panic!("case {case:?}: expected a vector, got {message:?}")
                });
            assert_eq!(
                vector_of(&again, case),
                vector,
                "case {case:?}: the same text must answer the same vector"
            );
        }
    }

    /// RULE: texts that share tokens share coordinates, so their vectors are closer than
    /// those of texts sharing none — the property a vector store searches these vectors by.
    #[test]
    fn vectors_of_texts_sharing_tokens_are_closer_than_vectors_of_texts_sharing_none() {
        let model = entry("amazon.titan-embed-text-v2:0", 8192);
        let embed = |text: &str| -> Vec<f64> {
            let body = json!({ "inputText": text, "dimensions": 256 });
            let served = serve_embedding(&TITAN_V2, &model, body.to_string().as_bytes(), "an-id")
                .expect("the body is a Titan Text Embeddings request");
            vector_of(&served, text)
        };
        let cosine =
            |left: &[f64], right: &[f64]| -> f64 { left.iter().zip(right).map(|(a, b)| a * b).sum() };
        let base = embed("the quick brown fox jumps over the lazy dog");
        let overlapping = embed("the quick brown fox naps");
        let disjoint = embed("entirely unrelated wording about submarines");
        let near = cosine(&base, &overlapping);
        let far = cosine(&base, &disjoint);
        assert!(
            near > far,
            "case \"shared tokens\": expected the overlapping text to score above the disjoint \
             one, got {near} and {far}"
        );
        let itself = cosine(&base, &base);
        assert!(
            itself > 0.99,
            "case \"the same text\": a unit vector's cosine with itself is 1, got {itself}"
        );
    }

    /// RULE: each provider's own response envelope is what a served embedding answers in —
    /// one `embedding` with the input's token count for Titan, one vector per submitted text
    /// with the texts and the response type for Cohere.
    #[test]
    fn the_response_is_the_providers_own_envelope() {
        let titan = serve_embedding(
            &TITAN_V2,
            &entry("amazon.titan-embed-text-v2:0", 8192),
            br#"{"inputText":"a cat sat on the mat"}"#,
            "0123456789abcdef0123456789abcdef",
        )
        .expect("a Titan Text Embeddings request is served");
        assert_eq!(
            titan.response["inputTextTokenCount"].as_u64(),
            Some(u64::from(titan.input_tokens)),
            "case \"titan\": the envelope reports the counted input tokens, got {}",
            titan.response
        );
        assert!(
            titan.input_tokens > 0,
            "case \"titan\": the submitted text counts as tokens, got {}",
            titan.input_tokens
        );

        let cohere = serve_embedding(
            &COHERE,
            &entry("cohere.embed-english-v3", 512),
            br#"{"texts":["one text","another text"],"input_type":"search_document"}"#,
            "0123456789abcdef0123456789abcdef",
        )
        .expect("a Cohere Embed request is served");
        let vectors = cohere.response["embeddings"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case \"cohere\": expected embeddings, got {cohere:?}"));
        assert_eq!(
            vectors.len(),
            2,
            "case \"cohere\": one vector per submitted text, got {}",
            vectors.len()
        );
        assert_eq!(
            cohere.response["response_type"].as_str(),
            Some(EMBEDDINGS_FLOATS),
            "case \"cohere\": the envelope reports its vectors' type, got {}",
            cohere.response
        );
        assert_eq!(
            cohere.response["texts"],
            json!(["one text", "another text"]),
            "case \"cohere\": the envelope reports the texts it embedded, got {}",
            cohere.response
        );
        assert_eq!(
            cohere.response["id"].as_str(),
            Some("0123456789abcdef0123456789abcdef"),
            "case \"cohere\": the envelope reports the id the service minted, got {}",
            cohere.response
        );
        assert_ne!(
            vectors[0], vectors[1],
            "case \"cohere\": two different texts answer two different vectors"
        );
    }

    /// RULE: a body outside the invoked provider's published request schema, and an input
    /// past the model's own context window, are refused rather than embedded.
    #[test]
    fn a_request_outside_the_published_schema_is_refused() {
        let titan_model = entry("amazon.titan-embed-text-v2:0", 8192);
        let cohere_model = entry("cohere.embed-english-v3", 512);
        // (case, the spec, the model, the body, what the refusal must name)
        let rows: [(&str, &EmbeddingSpec, &ModelEntry, &str, &str); 10] = [
            (
                "bytes that are not JSON",
                &TITAN_V2,
                &titan_model,
                "not json at all",
                "Malformed input request",
            ),
            (
                "JSON that is not an object",
                &TITAN_V2,
                &titan_model,
                r#"["a cat"]"#,
                "Malformed input request",
            ),
            (
                "no text at all",
                &TITAN_V2,
                &titan_model,
                r#"{"dimensions":256}"#,
                INPUT_TEXT,
            ),
            (
                "an empty text",
                &TITAN_V2,
                &titan_model,
                r#"{"inputText":""}"#,
                "minLength",
            ),
            (
                "a text bound to another JSON type",
                &TITAN_V2,
                &titan_model,
                r#"{"inputText":["a cat"]}"#,
                INPUT_TEXT,
            ),
            (
                "a Titan text past the context window, carrying a truncation its provider \
                 does not publish",
                &TITAN_V2,
                &entry("amazon.titan-embed-text-v2:0", 8),
                r#"{"inputText":"one two three four five six seven eight nine ten","truncate":"END"}"#,
                "Input Tokens Exceeded",
            ),
            (
                "a vector size the model does not publish",
                &TITAN_V2,
                &titan_model,
                r#"{"inputText":"a cat","dimensions":768}"#,
                DIMENSIONS,
            ),
            (
                "no texts at all",
                &COHERE,
                &cohere_model,
                r#"{"input_type":"search_document"}"#,
                TEXTS,
            ),
            (
                "no input type",
                &COHERE,
                &cohere_model,
                r#"{"texts":["a cat"]}"#,
                INPUT_TYPE,
            ),
            (
                "an input type the provider does not publish",
                &COHERE,
                &cohere_model,
                r#"{"texts":["a cat"],"input_type":"indexing"}"#,
                INPUT_TYPE,
            ),
        ];
        for (case, spec, model, body, names) in rows {
            let message = match serve_embedding(spec, model, body.as_bytes(), "an-id") {
                Err(message) => message,
                Ok(served) => panic!(
                    "case {case:?}: expected the request to be refused, got {}",
                    served.response
                ),
            };
            assert!(
                message.contains(names),
                "case {case:?}: expected a refusal naming {names:?}, got {message:?}"
            );
        }

        // An input past the model's own context window, which asked for no truncation (the
        // documented default): refused in the service's one sentence for that class, never
        // embedded in part.
        let long = "word ".repeat(1_000);
        let body = json!({ "texts": [long.clone()], "input_type": "search_document" });
        let answered = serve_embedding(&COHERE, &cohere_model, body.to_string().as_bytes(), "an-id");
        assert_eq!(
            answered.err(),
            Some(context_window::INPUT_TOKENS_EXCEEDED_MESSAGE.to_string()),
            "case \"an input past the context window\": expected the input-tokens refusal"
        );
        let body = json!({
            "texts": [long.clone()],
            "input_type": "search_document",
            "truncate": "NONE",
        });
        let answered = serve_embedding(&COHERE, &cohere_model, body.to_string().as_bytes(), "an-id");
        assert_eq!(
            answered.err(),
            Some(context_window::INPUT_TOKENS_EXCEEDED_MESSAGE.to_string()),
            "case \"NONE truncation\": expected the input-tokens refusal"
        );
    }

    /// RULE: an over-long input the request asked to TRUNCATE is embedded on the text that
    /// fits — the first tokens for `END`, the last for `START` — and the envelope reports
    /// the tokens that were embedded, so the member the request carried is acted on rather
    /// than ignored.
    #[test]
    fn an_over_long_input_is_truncated_from_the_end_the_request_names() {
        let model = entry("cohere.embed-english-v3", 512);
        let opening = "alpha beta gamma ";
        let closing = " delta epsilon zeta";
        let long = format!("{opening}{}{closing}", "word ".repeat(1_000));
        // (case, the truncation asked for, the words that must survive it)
        let rows: [(&str, &str, &str); 2] = [
            ("the end discarded", TRUNCATE_END, "alpha"),
            ("the start discarded", TRUNCATE_START, "zeta"),
        ];
        for (case, truncate, surviving) in rows {
            let body = json!({
                "texts": [long.clone()],
                "input_type": "search_document",
                "truncate": truncate,
            });
            let served = serve_embedding(&COHERE, &model, body.to_string().as_bytes(), "an-id")
                .unwrap_or_else(|message| {
                    panic!("case {case:?}: expected the input to be truncated, got {message:?}")
                });
            assert!(
                served.input_tokens <= model.context_window,
                "case {case:?}: expected at most {} tokens embedded, got {}",
                model.context_window,
                served.input_tokens
            );
            assert!(
                served.input_tokens > 0,
                "case {case:?}: the text that fits is still embedded, got {}",
                served.input_tokens
            );
            // The kept end is the one the member names: the text that survived carries the
            // words from that end, and a vector of it differs from a vector of the other
            // end's text.
            let kept = truncated(&long, model.context_window, Some(truncate))
                .unwrap_or_else(|| panic!("case {case:?}: the text is truncated"));
            assert!(
                kept.contains(surviving),
                "case {case:?}: expected the text from the kept end ({surviving:?}), got \
                 {kept:?}"
            );
        }
    }
}
