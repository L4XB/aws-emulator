// SPDX-License-Identifier: CC0-1.0

//! The documents supplied WITH a `RetrieveAndGenerate` request, and what a response
//! generated from them may quote.
//!
//! `RetrieveAndGenerateType` admits two kinds of resource a response is generated from, and
//! `EXTERNAL_SOURCES` is the one whose documents travel with the request rather than being
//! ingested into a knowledge base beforehand
//! (`smithy_query(query="shape",shape="ExternalSourcesRetrieveAndGenerateConfiguration")`):
//! `sources` is a list of one `ExternalSource`, which carries either the S3 object the
//! document lives at (`s3Location`) or the document's own bytes (`byteContent`).
//!
//! Nothing is ranked here: such a request names the document itself, so there is no
//! geometry to order anything by and no filter to narrow it with — the passage a response
//! quotes is the document's own text, read where that document really lives:
//!
//! * a source naming an S3 object is read in the service that OWNS that object, so what is
//!   quoted and cited is the bytes this emulator holds at that URI;
//! * a source carrying bytes is read from those bytes.
//!
//! The text kept per source is bounded exactly as an ingested chunk's is
//! (`agent_state::ingestion_index::leading_chunk`), so a document as large as the object a
//! caller put in a bucket yields a bounded passage.
//!
//! ## What it refuses
//!
//! Two refusals belong to the request itself, in this order:
//!
//! * the `@pattern` the model puts on `S3ObjectDoc$uri` — a URI outside it names no S3
//!   object, and is a constraint violation of the member it travelled in
//!   ([`source_violations`]);
//! * a generation model that does not serve this request type: the API documents that "if
//!   you choose to use `EXTERNAL_SOURCES`, then currently only Anthropic Claude 3 Sonnet
//!   models for knowledge bases are supported"
//!   (`smithy_query(query="doc",shape="RetrieveAndGenerateConfiguration",member="type")`),
//!   so every other model the inference plane publishes earns
//!   [`UNSUPPORTED_MODEL_MESSAGE`] ([`supports_external_sources`]).

use ::aws_smithy_schema_server::constraints::path;
use ::service_com_amazonaws_bedrockagent_amazonbedrockagentbuildtimelambda::state as agent_state;
use ::service_com_amazonaws_s3_amazons3::state as s3_state;
use smithy_server_runtime::{Violation, ViolationKind};

use crate::ops::types::{ExternalSource, RetrievalResultLocation, RetrievalResultS3Location};
use crate::state::knowledge_base_retrieval::{RetrievedChunk, LOCATION_TYPE_S3};

/// The `ExternalSourceType` whose document lives in an S3 object
/// (`smithy_query(query="shape",shape="ExternalSourceType")` -> S3, BYTE_CONTENT).
pub const SOURCE_TYPE_S3: &str = "S3";

/// The `ExternalSourceType` whose document's own bytes travel in the request. See
/// [`SOURCE_TYPE_S3`].
pub const SOURCE_TYPE_BYTE_CONTENT: &str = "BYTE_CONTENT";

/// The expression `S3ObjectDoc$uri` has to satisfy, as the model declares it
/// (`smithy_query(query="shape",shape="S3ObjectDoc")`). The one place this plane states it,
/// so the check and the expression a refusal quotes cannot drift.
pub const S3_OBJECT_URI_PATTERN: &str = "^s3://[a-z0-9][a-z0-9.-]{1,61}[a-z0-9]/.{1,1024}$";

/// The whole `ValidationException` message a generation model that does not serve this
/// request type earns.
///
/// Entirely FIXED text for this error class: it names neither the model submitted nor a
/// member, so nothing of the request fills it.
pub const UNSUPPORTED_MODEL_MESSAGE: &str = "The provided model is not supported for \
     EXTERNAL_SOURCES RetrieveAndGenerateType. Update the model arn then retry your request.";

/// The member a source's S3 location travels in, inside the `sources` list.
const S3_LOCATION_MEMBER: &str = "s3Location";

/// The member that location's URI travels in. See [`S3_LOCATION_MEMBER`].
const URI_MEMBER: &str = "uri";

/// Whether the model `model_id` names generates a response for an `EXTERNAL_SOURCES`
/// request: the Anthropic Claude 3 Sonnet models, which the API documents as the ones this
/// request type is served with (see the module docs).
///
/// Read off the id the inference plane's own catalogue publishes, so the models this plane
/// serves the request type with are models that plane really holds: an Anthropic Claude
/// model of generation 3 whose variant is Sonnet.
pub fn supports_external_sources(model_id: &str) -> bool {
    let Some(variant) = model_id.strip_prefix("anthropic.claude-3") else {
        return false;
    };
    variant.contains("sonnet")
}

/// The constraint violations `sources` carries, at the member path `member` (the path of the
/// list itself, without a trailing dot).
///
/// Only what the MODEL states about a source is checked here — the `@pattern` on the URI an
/// `S3` source names — so a refusal worded from these reads exactly like one the boundary
/// walk wrote for the same expression. The position is the element's own 1-based position,
/// the spelling the framework's walk reports an element at.
pub fn source_violations(member: &str, sources: &[ExternalSource]) -> Vec<Violation> {
    let mut violations = Vec::new();
    for (position, source) in sources.iter().enumerate() {
        let Some(uri) = source
            .s3_location
            .as_ref()
            .map(|location| location.uri.as_str())
        else {
            continue;
        };
        if satisfies_s3_object_uri(uri) {
            continue;
        }
        violations.push(Violation {
            path: path::join(&[
                member.to_string(),
                path::element(position + 1),
                path::member(S3_LOCATION_MEMBER),
                path::member(URI_MEMBER),
            ]),
            kind: ViolationKind::Pattern(S3_OBJECT_URI_PATTERN.to_string()),
            value: Some(uri.to_string()),
            sensitive: false,
        });
    }
    violations
}

/// Whether `uri` satisfies [`S3_OBJECT_URI_PATTERN`]. A Smithy `@pattern` is a FIND, which
/// is what the expression is evaluated as here too — its own anchors are what make the match
/// total.
fn satisfies_s3_object_uri(uri: &str) -> bool {
    static COMPILED: ::std::sync::LazyLock<::regex::Regex> =
        ::std::sync::LazyLock::new(|| {
            ::regex::Regex::new(S3_OBJECT_URI_PATTERN).expect("the modelled expression compiles")
        });
    COMPILED.is_match(uri)
}

/// Why a supplied source's document cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceRefusal {
    /// The store the document lives in is not on this engine, so nothing can be said about
    /// it — answered with a modelled server error, never with an empty response.
    StoreUnavailable,
    /// The source names an S3 object this emulator holds nothing at, so there is no document
    /// to generate a response from. The string is the URI the request carried.
    ObjectMissing(String),
    /// The source names neither of the two places a document's bytes travel, so it supplies
    /// no document at all. The string is the `sourceType` it declared.
    NoDocument(String),
}

/// The passages a response generated from `sources` may quote: one per source, in the order
/// the request lists them, each carrying the document's own text and the location it was
/// read from.
///
/// READ-ONLY: the object store is read and nothing anywhere is written, so a second identical
/// request is answered identically.
pub fn supplied_passages<Eng: Send + Sync + 'static>(
    engine: &Eng,
    sources: &[ExternalSource],
) -> Result<Vec<RetrievedChunk>, SourceRefusal> {
    sources
        .iter()
        .map(|source| supplied_passage(engine, source))
        .collect()
}

/// The passage one source supplies: the document's text, bounded the way an ingested chunk is
/// bounded, beside where that document lives.
fn supplied_passage<Eng: Send + Sync + 'static>(
    engine: &Eng,
    source: &ExternalSource,
) -> Result<RetrievedChunk, SourceRefusal> {
    // The kind is read off the discriminator the model gives the source —
    // `ExternalSource$sourceType`, "choose a `sourceType` and include the field that
    // corresponds to it" — and not off whichever sibling member happens to be set, so a
    // request that names one kind and carries another's member is judged by the kind it
    // named.
    if source.source_type == SOURCE_TYPE_BYTE_CONTENT {
        let content = source
            .byte_content
            .as_ref()
            .ok_or_else(|| SourceRefusal::NoDocument(source.source_type.clone()))?;
        return Ok(passage(
            &String::from_utf8_lossy(&content.data),
            // The bytes travelled in the request, so there is no object of any store to
            // address: the passage is cited with no location rather than with one invented
            // for it.
            None,
        ));
    }
    if source.source_type != SOURCE_TYPE_S3 {
        return Err(SourceRefusal::NoDocument(source.source_type.clone()));
    }
    let uri = source
        .s3_location
        .as_ref()
        .map(|location| location.uri.clone())
        .ok_or_else(|| SourceRefusal::NoDocument(source.source_type.clone()))?;
    let text = object_text(engine, &uri)?;
    Ok(passage(
        &text,
        Some(RetrievalResultLocation {
            r#type: LOCATION_TYPE_S3.to_string(),
            s3_location: Some(RetrievalResultS3Location {
                uri: Some(uri),
            }),
            ..RetrievalResultLocation::default()
        }),
    ))
}

/// One supplied document as the passage a response quotes from it.
///
/// `score` is the relevance of the passage to the query, and nothing ranked this one: the
/// request named the document itself, so it is the whole of what the response was generated
/// from. `metadata` is empty because a supplied document carries no ingested attributes —
/// nothing took it into a knowledge base.
fn passage(text: &str, location: Option<RetrievalResultLocation>) -> RetrievedChunk {
    RetrievedChunk {
        score: 0.0,
        text: agent_state::ingestion_index::leading_chunk(text),
        location,
        metadata: ::std::collections::BTreeMap::new(),
    }
}

/// The text of the object at `uri`, read in the service that OWNS it, as ONE buffer — whose
/// size that store bounds.
fn object_text<Eng: Send + Sync + 'static>(
    engine: &Eng,
    uri: &str,
) -> Result<String, SourceRefusal> {
    let missing = || SourceRefusal::ObjectMissing(uri.to_string());
    let (bucket, key) = uri
        .strip_prefix("s3://")
        .and_then(|rest| rest.split_once('/'))
        .ok_or_else(missing)?;
    let Some(objects) = s3_state::service_state(engine) else {
        return Err(SourceRefusal::StoreUnavailable);
    };
    let store = objects.lock();
    let body = store
        .bucket(bucket)
        .and_then(|held| held.object(key))
        .and_then(|object| object.body.read_whole())
        .ok_or_else(missing)?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// The `DependencyFailedException` message a request whose supplied source cannot be read
/// answers with: the document is the customer's own object, so a source that names one this
/// emulator holds nothing at is a fault in the request's dependency rather than a response
/// generated from nothing.
pub fn unreadable_source_message(resource: &str) -> String {
    format!(
        "The source supplied with the request could not be read: {resource}. Check the \
         source and retry the request."
    )
}
