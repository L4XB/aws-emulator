// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for an EXTERNAL_SOURCES `RetrieveAndGenerate`
//! (`POST /retrieveAndGenerate`).
//!
//! THE RULE UNDER TEST: `EXTERNAL_SOURCES` is a request type this API SERVES — the documents
//! a response is generated from travel with the request rather than being ingested into a
//! knowledge base beforehand — and the model states two rules about such a request, which are
//! applied in this order:
//!
//! 1. every constraint the model puts on a source, which for an `S3` source is the
//!    expression `S3ObjectDoc$uri` declares
//!    (`smithy_query(query="shape",shape="S3ObjectDoc")`): a URI outside it is refused with
//!    the constraint envelope naming the member the URI travelled in and quoting that
//!    expression;
//! 2. whether the generation model serves the request type at all: "if you choose to use
//!    `EXTERNAL_SOURCES`, then currently only Anthropic Claude 3 Sonnet models for knowledge
//!    bases are supported"
//!    (`smithy_query(query="doc",shape="RetrieveAndGenerateConfiguration",member="type")`),
//!    and every other model earns the API's own sentence for that.
//!
//! Past both, the request is SERVED: the response quotes the supplied document's own text
//! and cites it to where that document was read from.
//!
//! The rows below span the rule rather than one URI: the bucket label's published length
//! bounds and one past each of them, each character class the expression admits and one it
//! does not, and both source types.

use base64::Engine as _;
use serde_json::{json, Value};

use crate::knowledge_base_retrieval::{collapsed, Emulator};
use crate::sessions::{call, error_code, is_model_uuid, REGION};

/// A generation model that DOES serve this request type: an Anthropic Claude 3 Sonnet model
/// the Bedrock Runtime plane of this emulator publishes.
const SUPPORTED_MODEL: &str = "anthropic.claude-3-5-sonnet-20240620-v1:0";

/// A text model the same catalogue publishes that does NOT serve this request type.
const UNSUPPORTED_MODEL: &str = "amazon.nova-lite-v1:0";

/// The bucket the supplied documents live in.
const BUCKET: &str = "dock-notices";

/// The object one supplied document is read from.
const KEY: &str = "dock-notice.txt";

/// The text that document holds.
const NOTICE: &str = "Dock 4 closes for resurfacing on the first Monday of each month.";

/// The whole sentence a model that does not serve this request type earns.
const UNSUPPORTED_MODEL_MESSAGE: &str = "The provided model is not supported for \
     EXTERNAL_SOURCES RetrieveAndGenerateType. Update the model arn then retry your request.";

/// The member path a source's URI travels in, as a constraint clause spells one: the
/// configuration, the list, the element's 1-based position, the collection step, and the two
/// members inside it.
const URI_MEMBER: &str = "retrieveAndGenerateConfiguration.externalSourcesConfiguration\
     .sources.1.member.s3Location.uri";

/// The expression `S3ObjectDoc$uri` has to satisfy, as a refusal of this service quotes it:
/// the modelled expression without the `^`/`$` a model writes to demand a whole-string match.
const QUOTED_URI_PATTERN: &str = "s3://[a-z0-9][a-z0-9.-]{1,61}[a-z0-9]/.{1,1024}";

/// One emulator holding the supplied document at [`BUCKET`]/[`KEY`].
fn emulator(index: &str) -> Emulator {
    let emulator = Emulator::new(index);
    emulator.put_object(BUCKET, KEY, NOTICE);
    emulator
}

/// The request body of one EXTERNAL_SOURCES query whose single source is `source`.
fn request(model: &str, source: Value) -> Value {
    json!({
        "input": { "text": "when does dock 4 close" },
        "retrieveAndGenerateConfiguration": {
            "type": "EXTERNAL_SOURCES",
            "externalSourcesConfiguration": {
                "modelArn": format!("arn:aws:bedrock:{REGION}::foundation-model/{model}"),
                "sources": [source],
            },
        },
    })
}

/// One `S3` source naming `uri`.
fn s3_source(uri: &str) -> Value {
    json!({ "sourceType": "S3", "s3Location": { "uri": uri } })
}

/// A URI whose bucket label is `label` characters long, which is the one dimension the
/// expression bounds.
fn label_of(length: usize) -> String {
    format!("s3://{}/{KEY}", "a".repeat(length))
}

/// The clause a value outside the modelled expression earns, in AWS's constraint envelope.
fn pattern_refusal(uri: &str) -> String {
    format!(
        "1 validation error detected: Value '{uri}' at '{URI_MEMBER}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {QUOTED_URI_PATTERN}"
    )
}

/// A source URI the modelled expression does not admit is refused with the constraint
/// envelope naming the member and quoting that expression — before anything about the model
/// is looked at.
#[tokio::test]
async fn a_source_uri_outside_the_modelled_expression_is_refused_with_its_constraint_clause() {
    let emulator = emulator("external-uri-pattern");

    // Every row is a URI the expression does NOT admit, for a reason of its own: the label's
    // published length bounds one past each end, a character class outside the label's, and a
    // URI carrying no key at all.
    let rejected: Vec<(&str, String)> = vec![
        (
            "an upper-case letter in the bucket label",
            format!("s3://Dock-Notices/{KEY}"),
        ),
        (
            "a label one character shorter than the shortest the expression admits",
            label_of(2),
        ),
        (
            "a label one character longer than the longest the expression admits",
            label_of(64),
        ),
        (
            "an underscore, which the label's character class does not admit",
            format!("s3://dock_notices/{KEY}"),
        ),
        (
            "a label opening with a hyphen, which only the inner characters admit",
            format!("s3://-dock-notices/{KEY}"),
        ),
        ("no key at all", "s3://dock-notices".to_string()),
        ("an empty key", "s3://dock-notices/".to_string()),
        (
            "another scheme entirely",
            format!("https://dock-notices/{KEY}"),
        ),
    ];

    for (case, uri) in rejected {
        // The model named here is one that does NOT serve the request type either, so a row
        // answered with the pattern clause proves the order the two rules are applied in.
        let (status, answer) = call(
            &emulator.router,
            "POST",
            "/retrieveAndGenerate",
            request(UNSUPPORTED_MODEL, s3_source(&uri)),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {answer:?}"
        );
        assert!(
            error_code(&answer).ends_with("ValidationException"),
            "case {case:?}: expected ValidationException, got {answer:?}"
        );
        let expected = pattern_refusal(&uri);
        assert_eq!(
            answer["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {answer:?}"
        );
    }

    // And every row the expression DOES admit gets past it, to the next rule: the label at
    // each published bound, and the character classes the label and the key admit.
    let admitted: Vec<(&str, String)> = vec![
        (
            "a label of the shortest length the expression admits",
            label_of(3),
        ),
        (
            "a label of the longest length the expression admits",
            label_of(63),
        ),
        (
            "a label carrying a dot and a hyphen between its ends",
            format!("s3://dock.notices-2/{KEY}"),
        ),
        (
            "a key of one character",
            "s3://dock-notices/k".to_string(),
        ),
        (
            "a key carrying characters no bucket label admits",
            "s3://dock-notices/Notices/2026 Q1.txt".to_string(),
        ),
    ];

    for (case, uri) in admitted {
        let (status, answer) = call(
            &emulator.router,
            "POST",
            "/retrieveAndGenerate",
            request(UNSUPPORTED_MODEL, s3_source(&uri)),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {answer:?}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(UNSUPPORTED_MODEL_MESSAGE),
            "case {case:?}: expected the URI to satisfy the expression and the model rule to \
             be the refusal, got {answer:?}"
        );
    }
}

/// A well-formed request naming a model that does not serve this request type is refused with
/// the API's own sentence for that, and one naming a model that DOES serve it is served.
#[tokio::test]
async fn which_models_serve_the_request_type_decides_whether_it_is_refused_or_served() {
    let emulator = emulator("external-model-support");
    let uri = format!("s3://{BUCKET}/{KEY}");

    let (status, answer) = call(
        &emulator.router,
        "POST",
        "/retrieveAndGenerate",
        request(UNSUPPORTED_MODEL, s3_source(&uri)),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"a model that does not serve the type\": expected 400, got {status} {answer:?}"
    );
    assert!(
        error_code(&answer).ends_with("ValidationException"),
        "case \"a model that does not serve the type\": expected ValidationException, got \
         {answer:?}"
    );
    assert_eq!(
        answer["message"].as_str(),
        Some(UNSUPPORTED_MODEL_MESSAGE),
        "case \"a model that does not serve the type\": expected the API's own sentence, got \
         {answer:?}"
    );

    // The supported model: the response is generated from the document the request supplied,
    // and cites it to the object it was read from.
    let (status, answer) = call(
        &emulator.router,
        "POST",
        "/retrieveAndGenerate",
        request(SUPPORTED_MODEL, s3_source(&uri)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a model that serves the type\": expected 200, got {status} {answer:?}"
    );
    let session = answer["sessionId"].as_str().unwrap_or_default();
    assert!(
        is_model_uuid(session),
        "case \"a model that serves the type\": expected a minted sessionId, got {answer:?}"
    );
    let text = answer["output"]["text"].as_str().unwrap_or_default();
    let passage = collapsed(NOTICE);
    assert!(
        text.contains(&passage),
        "case \"a model that serves the type\": expected the response to quote {passage:?}, \
         got {text:?}"
    );
    let reference = &answer["citations"][0]["retrievedReferences"][0];
    assert_eq!(
        reference["location"]["s3Location"]["uri"].as_str(),
        Some(uri.as_str()),
        "case \"a model that serves the type\": expected the citation to name the supplied \
         object, got {answer:?}"
    );
    assert_eq!(
        reference["content"]["text"].as_str(),
        Some(passage.as_str()),
        "case \"a model that serves the type\": expected the cited content to be the \
         document's own text, got {answer:?}"
    );
    // The span a citation reports indexes the response it is reported beside.
    let span = &answer["citations"][0]["generatedResponsePart"]["textResponsePart"]["span"];
    let (start, end) = (
        span["start"].as_u64().unwrap_or_default() as usize,
        span["end"].as_u64().unwrap_or_default() as usize,
    );
    let cited: String = text.chars().skip(start).take(end - start).collect();
    assert_eq!(
        cited, passage,
        "case \"a model that serves the type\": expected the span to index the quoted \
         passage, got {cited:?}"
    );
}

/// A document whose bytes travel IN the request is quoted exactly as one read from an
/// object, and a source naming an object this emulator holds nothing at is answered the
/// dependency failure it is rather than a response generated from nothing.
#[tokio::test]
async fn a_supplied_document_is_read_where_the_source_says_it_lives() {
    let emulator = emulator("external-source-bytes");

    let rows: Vec<(&str, Value, u16, &str)> = vec![
        (
            "bytes carried in the request",
            json!({
                "sourceType": "BYTE_CONTENT",
                "byteContent": {
                    "identifier": "notice.txt",
                    "contentType": "text/plain",
                    // A `@blob` member travels base64-encoded on the restJson1 wire.
                    "data": base64::engine::general_purpose::STANDARD.encode(NOTICE),
                },
            }),
            200,
            "",
        ),
        (
            "an S3 object this emulator holds nothing at",
            s3_source(&format!("s3://{BUCKET}/no-such-notice.txt")),
            424,
            "DependencyFailedException",
        ),
    ];

    for (case, source, status, code) in rows {
        let (answered, answer) = call(
            &emulator.router,
            "POST",
            "/retrieveAndGenerate",
            request(SUPPORTED_MODEL, source),
        )
        .await;
        assert_eq!(
            answered, status,
            "case {case:?}: expected {status}, got {answered} {answer:?}"
        );
        if code.is_empty() {
            let text = answer["output"]["text"].as_str().unwrap_or_default();
            let passage = collapsed(NOTICE);
            assert!(
                text.contains(&passage),
                "case {case:?}: expected the response to quote {passage:?}, got {text:?}"
            );
            assert_eq!(
                answer["citations"][0]["retrievedReferences"][0]["content"]["text"].as_str(),
                Some(passage.as_str()),
                "case {case:?}: expected the cited content to be the supplied bytes, got \
                 {answer:?}"
            );
            continue;
        }
        assert!(
            error_code(&answer).ends_with(code),
            "case {case:?}: expected {code}, got {answer:?}"
        );
        assert_eq!(
            answer["resourceName"].as_str(),
            Some(format!("s3://{BUCKET}/no-such-notice.txt").as_str()),
            "case {case:?}: expected the refusal to name the source, got {answer:?}"
        );
    }
}

/// A request naming one kind of resource while carrying the configuration of the other names
/// no one resource, and is refused whichever of the two it named.
#[tokio::test]
async fn a_configuration_the_named_type_does_not_own_is_refused() {
    let emulator = emulator("external-type-discriminator");
    let uri = format!("s3://{BUCKET}/{KEY}");

    let mut body = request(SUPPORTED_MODEL, s3_source(&uri));
    body["retrieveAndGenerateConfiguration"]["knowledgeBaseConfiguration"] = json!({
        "knowledgeBaseId": "0000000000",
        "modelArn": format!("arn:aws:bedrock:{REGION}::foundation-model/{SUPPORTED_MODEL}"),
    });
    let (status, answer) = call(&emulator.router, "POST", "/retrieveAndGenerate", body).await;
    assert_eq!(
        status, 400,
        "case \"EXTERNAL_SOURCES carrying a knowledgeBaseConfiguration\": expected 400, got \
         {status} {answer:?}"
    );
    let message = answer["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("knowledgeBaseConfiguration"),
        "case \"EXTERNAL_SOURCES carrying a knowledgeBaseConfiguration\": expected the \
         refusal to name the member, got {message:?}"
    );

    // An EXTERNAL_SOURCES request carrying no configuration of its own names the documents
    // nowhere, which is the same fault from the other side.
    let (status, answer) = call(
        &emulator.router,
        "POST",
        "/retrieveAndGenerate",
        json!({
            "input": { "text": "when does dock 4 close" },
            "retrieveAndGenerateConfiguration": { "type": "EXTERNAL_SOURCES" },
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"EXTERNAL_SOURCES carrying no configuration\": expected 400, got {status} \
         {answer:?}"
    );
    let message = answer["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("externalSourcesConfiguration"),
        "case \"EXTERNAL_SOURCES carrying no configuration\": expected the refusal to name \
         the member, got {message:?}"
    );
}
