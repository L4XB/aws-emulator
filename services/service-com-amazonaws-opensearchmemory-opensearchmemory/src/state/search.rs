// SPDX-License-Identifier: CC0-1.0

//! The bounded query language a search of this service runs, and the chunks it runs over.
//!
//! `SearchQuery`'s own doc describes "a query clause in OpenSearch Query DSL (the value of
//! an OpenSearch `query`)" of which "the service accepts a subset of query types whose cost
//! is bounded and rejects anything else with `ValidationException`". This module is that
//! subset: [`parse_query`] turns one request's `query` document into a clause tree or the
//! modelled refusal it earns, [`parse_sort`] does the same for `sort`, and [`Query::score`]
//! answers what the clause tree scores one stored chunk at.
//!
//! Nothing here reads anything but the records the store already holds. BOTH searches of
//! this service run here, over the same clause tree: they differ only in the records they
//! rank and in the names those records' fields go by ([`Plane`]). A search of events ranks
//! CHUNKS — "each result is the matching chunk of an event, not the whole event" — so
//! [`event_chunks`] cuts a stored event into the units the doc names: one per conversation
//! turn, and one for a payload that is a single document. A search of memories ranks whole
//! memories, one [`memory_doc`] each.
//!
//! Every bound a query is held to comes from the model's own text, and each is stated as a
//! constant below, so a query past one is refused with the `reason` the model declares for
//! it rather than evaluated. Those bounds are also what keeps the work of one search
//! bounded whatever a caller sends: the JSON itself is parsed by the framework's
//! deserializer before a handler ever sees it, [`check_query_body_size`] refuses a body
//! past [`MAX_QUERY_BODY_BYTES`] before anything is walked, every recursive step of
//! [`parse_query`] counts one clause against [`MAX_QUERY_CLAUSES`] — so neither parsing nor
//! scoring can recurse deeper than that many levels — and each walk over a document a
//! request or a payload carries stops at [`MAX_NESTING`].

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use ::aws_smithy_types::date_time::Format;
use ::aws_smithy_types::{DateTime, Document, Number};

use crate::ops::types::{
    BlobSource, ConversationalPayload, EventPayload, EventSearchSummary, StructuredDataSource,
    SystemMetadata, UnifiedConversationalSource, ValidationException,
};

use super::memories::StoredMemory;
use super::{epoch_millis_of, invalid_field, StoredEvent};

/// The query types this service accepts, in the order `SearchQuery`'s doc lists them:
/// "Supported: `match`, `match_phrase`, `match_all`, `term`, `terms`, `ids`, `exists`,
/// `range` (on `system_metadata.created_at` and `system_metadata.updated_at` only),
/// `neural`, `hybrid`, `bool`, `constant_score`, `boosting`, and `function_score`".
pub const SUPPORTED_QUERY_TYPES: &[&str] = &[
    "match",
    "match_phrase",
    "match_all",
    "term",
    "terms",
    "ids",
    "exists",
    "range",
    "neural",
    "hybrid",
    "bool",
    "constant_score",
    "boosting",
    "function_score",
];

/// How large `query` and `sort` may be together: `SearchQuery`'s doc, "If `query` and
/// `sort` together are larger than 64 KB, the request fails with `ValidationException`
/// (reason `queryBodyTooLarge`)."
pub const MAX_QUERY_BODY_BYTES: usize = 64 * 1024;

/// How many clauses one query may hold: "The whole query can contain at most 32 clauses,
/// counting `function_score` functions."
pub const MAX_QUERY_CLAUSES: usize = 32;

/// How deeply a `bool` query may nest: "A `bool` query can nest at most 5 levels."
pub const MAX_BOOL_NESTING: usize = 5;

/// How many values a `terms` or an `ids` clause may list: "`terms` and `ids` take at most
/// 100 values".
pub const MAX_TERMS_VALUES: usize = 100;

/// How many event IDs a `terms` clause on `event_ids` may list: `SearchEvents`'s `query`
/// doc, "A `terms` clause on `event_ids` can list up to 10 event IDs."
pub const MAX_EVENT_ID_TERMS: usize = 10;

/// How long a query text may be: "A query text longer than 2,048 characters ... fails with
/// `ValidationException` (reason `fieldValidationFailed`)."
pub const MAX_QUERY_TEXT_CHARS: usize = 2048;

/// The largest `k` a `neural` clause may ask for: "a `neural` `k` over 100[] fails with
/// reason `fieldValidationFailed`".
pub const MAX_NEURAL_K: i64 = 100;

/// How many decay functions a `function_score` clause may hold: "`function_score` takes at
/// most 3 decay functions."
pub const MAX_DECAY_FUNCTIONS: usize = 3;

/// How large a page of results may be before the request is refused: "If the results are
/// larger than 5 MiB, the request fails with `ValidationException` (reason
/// `queryBodyTooLarge`). Lower `maxResults`."
pub const MAX_RESULT_BYTES: usize = 5 * 1024 * 1024;

/// How far a caller may page through one search: "You can page through only a limited
/// number of results. A request past that limit fails with `ValidationException` (reason
/// `invalidNextToken`), and the message gives the limit."
///
/// AWS publishes no number for this service, so this one is CHOSEN — it is the result
/// window an OpenSearch index serves by default, which is the engine the query language
/// comes from.
pub const MAX_RESULT_WINDOW: usize = 10_000;

/// How deeply any walk here descends into a document a request carries, so neither a query
/// nor a stored payload can drive unbounded recursion.
const MAX_NESTING: usize = 32;

/// Which records a query runs over, and so what the fields of one are called.
///
/// `SearchQuery`'s own doc names a different text field per plane: "In `SearchMemories`,
/// query memory text as `memory_text` and embeddings as `memory_vector`. In
/// `SearchEvents`, use `text` and `vector`."
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plane {
    /// A search of a space's events, which ranks the chunks of each one.
    Events,
    /// A search of a space's memories, which ranks whole memories.
    Memories,
}

impl Plane {
    /// What this plane's free-text field is called.
    fn text_field(self) -> &'static str {
        match self {
            Self::Events => "text",
            Self::Memories => "memory_text",
        }
    }

    /// What this plane's embedding field is called.
    fn vector_field(self) -> &'static str {
        match self {
            Self::Events => "vector",
            Self::Memories => "memory_vector",
        }
    }

    /// What this plane's identity field is called where a clause may NAME it, if it has
    /// one: `SearchEvents`'s `query` doc says "To search only the content of particular
    /// events, filter on `event_ids`", and `SearchMemories` names no such field — its
    /// `ids` query reads the memory's own ID.
    fn id_field(self) -> Option<&'static str> {
        match self {
            Self::Events => Some("event_ids"),
            Self::Memories => None,
        }
    }

    /// What this plane's records are called, for the sentence an unknown field earns.
    fn records(self) -> &'static str {
        match self {
            Self::Events => "events",
            Self::Memories => "memories",
        }
    }

    /// How a request narrows this plane's search outside the query, for the sentence a
    /// field that cannot be filtered on earns. `SearchEvents` takes both: "Use the
    /// top-level `actorId` and `sessionIds`"; `SearchMemories` takes only the actor, and
    /// "Searching memories doesn't filter by session".
    fn narrowing(self) -> &'static str {
        match self {
            Self::Events => {
                "Use the top-level actorId and sessionIds to filter by actor and session."
            }
            Self::Memories => {
                "Use the top-level actorId to filter by actor. Searching memories doesn't \
                 filter by session."
            }
        }
    }
}

/// The field a query clause names, resolved against the fields a search can see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Field {
    /// The record's own text: `text` on events, `memory_text` on memories.
    Text,
    /// The record's embedding: `vector` on events, `memory_vector` on memories.
    Vector,
    /// The ID of the record a result came from: the event ID of a chunk, the memory ID of
    /// a memory.
    Ids,
    /// `system_metadata.created_at`.
    CreatedAt,
    /// `system_metadata.updated_at`.
    UpdatedAt,
    /// `metadata.<key>`: one metadata tag. The `metadata` doc, "In a query, filter on a
    /// tag as `metadata.<key>`."
    Metadata(String),
}

impl Field {
    /// Whether this field holds free text, which is what an analysed query type reads.
    fn is_text(&self) -> bool {
        matches!(self, Self::Text | Self::Vector | Self::Metadata(_))
    }

    /// Whether this field holds an instant.
    fn is_time(&self) -> bool {
        matches!(self, Self::CreatedAt | Self::UpdatedAt)
    }
}

/// A validated query: the clause tree one request's `query` document parsed to.
#[derive(Debug, Clone)]
pub struct Query {
    root: Clause,
}

impl Query {
    /// What this query scores `doc` at, or `None` when the record does not match.
    ///
    /// A higher score is more relevant, which is all the `score` members' own docs claim of
    /// it: "Scores aren't normalized to a fixed range and can be greater than 1, so use them
    /// only to order results."
    pub fn score(&self, doc: &SearchDoc) -> Option<f64> {
        score_clause(&self.root, doc)
    }
}

/// One clause of a parsed query.
#[derive(Debug, Clone)]
enum Clause {
    /// `match_all`.
    All { boost: f64 },
    /// `match`, `match_phrase` and `neural`: analysed text, scored by how much of the
    /// field's text the query's terms cover.
    Text {
        field: Field,
        terms: Vec<String>,
        phrase: bool,
        boost: f64,
    },
    /// `term`, `terms` and `ids`: exact values.
    Keyword {
        field: Field,
        values: Vec<String>,
        boost: f64,
    },
    /// `exists`.
    Exists { field: Field },
    /// `range`, on a time field.
    Range { field: Field, bounds: TimeRange },
    /// `bool`.
    Bool(Box<BoolClause>),
    /// `constant_score`.
    ConstantScore { filter: Box<Clause>, boost: f64 },
    /// `boosting`.
    Boosting {
        positive: Box<Clause>,
        negative: Box<Clause>,
        negative_boost: f64,
    },
    /// `function_score`, with the decay functions it applies.
    FunctionScore {
        query: Box<Clause>,
        functions: Vec<Decay>,
        boost: f64,
    },
    /// `hybrid`: the best score any of its queries gives the chunk.
    Hybrid { queries: Vec<Clause> },
}

/// The members of a `bool` clause.
#[derive(Debug, Clone, Default)]
struct BoolClause {
    must: Vec<Clause>,
    filter: Vec<Clause>,
    should: Vec<Clause>,
    must_not: Vec<Clause>,
    minimum_should_match: Option<usize>,
    boost: f64,
}

/// The bounds a `range` clause states, in epoch milliseconds.
#[derive(Debug, Clone, Default)]
struct TimeRange {
    gte: Option<i64>,
    gt: Option<i64>,
    lte: Option<i64>,
    lt: Option<i64>,
}

impl TimeRange {
    fn admits(&self, at: i64) -> bool {
        self.gte.is_none_or(|bound| at >= bound)
            && self.gt.is_none_or(|bound| at > bound)
            && self.lte.is_none_or(|bound| at <= bound)
            && self.lt.is_none_or(|bound| at < bound)
    }
}

/// A decay function of a `function_score` clause, on a time field.
#[derive(Debug, Clone)]
struct Decay {
    kind: DecayKind,
    field: Field,
    origin: i64,
    scale: i64,
    offset: i64,
    decay: f64,
    weight: f64,
}

/// Which curve a decay function follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DecayKind {
    Gauss,
    Exp,
    Linear,
}

/// A field a `sort` clause may order by: `SearchSort`'s doc, "Sorting is supported on
/// `_score`, `system_metadata.created_at`, and `system_metadata.updated_at`."
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortField {
    Score,
    CreatedAt,
    UpdatedAt,
}

/// One ordering a request's `sort` asks for.
#[derive(Debug, Clone, Copy)]
pub struct SortKey {
    pub field: SortField,
    pub descending: bool,
}

/// A searchable record of this service: the unit a search ranks, projected from the record
/// the store holds — one chunk of a stored event, or one stored memory.
#[derive(Debug, Clone)]
pub struct SearchDoc {
    /// The ID of the record this one came from: the `eventId` of a chunk, the `memoryId`
    /// of a memory.
    pub id: String,
    pub actor_id: String,
    pub session_id: String,
    pub created_at_millis: i64,
    /// When the record was last written. `EventSearchSummary.systemMetadata`'s doc: "Event
    /// chunks are never modified, so `updatedAt` always equals `createdAt`", while a memory
    /// carries its own instant, which `UpdateMemory` moves.
    pub updated_at_millis: i64,
    /// The record's position in its space's creation order, which orders two docs that
    /// compare equal on every sort key.
    pub seq: u64,
    /// Where this doc falls in the record it came from: the chunk's position in its event,
    /// and `0` for a memory, which is one doc.
    pub index: usize,
    pub text: String,
    /// `text`, analysed: lowercase alphanumeric terms, in order.
    pub tokens: Vec<String>,
    pub metadata: BTreeMap<String, String>,
}

impl SearchDoc {
    /// The `EventSearchSummary` this chunk of an event renders at `score`.
    pub fn event_summary(&self, score: f64) -> EventSearchSummary {
        EventSearchSummary {
            event_id: self.id.clone(),
            score: Some(score),
            system_metadata: Some(SystemMetadata {
                actor_id: Some(self.actor_id.clone()),
                session_id: Some(self.session_id.clone()),
                created_at: Some(DateTime::from_millis(self.created_at_millis)),
                updated_at: Some(DateTime::from_millis(self.updated_at_millis)),
            }),
            metadata: Some(
                self.metadata
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect(),
            ),
            matched_content: Some(self.text.clone()),
        }
    }

    /// Roughly how many bytes this doc occupies in a response, which is what
    /// [`MAX_RESULT_BYTES`] bounds a page by.
    pub fn response_bytes(&self) -> usize {
        self.text.len()
            + self.id.len()
            + self.actor_id.len()
            + self.session_id.len()
            + self
                .metadata
                .iter()
                .map(|(key, value)| key.len() + value.len())
                .sum::<usize>()
    }

    /// The text of a field of this doc, when it has one.
    fn text_of(&self, field: &Field) -> Option<&str> {
        match field {
            Field::Text | Field::Vector => Some(self.text.as_str()),
            Field::Ids => Some(self.id.as_str()),
            Field::Metadata(key) => self.metadata.get(key).map(String::as_str),
            Field::CreatedAt | Field::UpdatedAt => None,
        }
    }

    /// The analysed terms of a field of this doc.
    fn tokens_of(&self, field: &Field) -> Option<Vec<String>> {
        match field {
            Field::Text | Field::Vector => Some(self.tokens.clone()),
            Field::Ids | Field::Metadata(_) => self.text_of(field).map(tokenize),
            Field::CreatedAt | Field::UpdatedAt => None,
        }
    }

    /// The instant a time field of this doc carries.
    fn time_of(&self, field: &Field) -> Option<i64> {
        match field {
            Field::CreatedAt => Some(self.created_at_millis),
            Field::UpdatedAt => Some(self.updated_at_millis),
            _ => None,
        }
    }
}

/// The chunks of one stored event, in the order the payload lays them out.
///
/// `SearchEvents`'s own doc: "A search covers both conversation turns and chunks of
/// documents submitted as a blob", and "each result is the matching chunk of an event, not
/// the whole event" — so a conversation is cut one turn per chunk, and a payload the
/// service stores as one document is one chunk.
pub fn event_chunks(event: &StoredEvent) -> Vec<SearchDoc> {
    let texts: Vec<String> = match &event.payload {
        EventPayload::Conversational(ConversationalPayload::Unified(unified)) => {
            match &unified.source {
                UnifiedConversationalSource::Object(object) => object
                    .messages
                    .iter()
                    .map(|message| message.content.text.clone())
                    .collect(),
            }
        }
        EventPayload::structuredData(structured) => match &structured.source {
            StructuredDataSource::Json(document) => vec![document_text(document, 0)],
        },
        // The bytes of a blob live in the caller's own S3 object, which this service never
        // reads, so the text the RECORD holds for it is the object's location.
        EventPayload::Blob(blob) => match &blob.source {
            BlobSource::s3Location(location) => vec![location.uri.clone()],
        },
    };
    texts
        .into_iter()
        .enumerate()
        .map(|(index, text)| SearchDoc {
            id: event.event_id.clone(),
            actor_id: event.actor_id.clone(),
            session_id: event.session_id.clone(),
            created_at_millis: event.event_timestamp_millis,
            updated_at_millis: event.event_timestamp_millis,
            seq: event.seq,
            index,
            tokens: tokenize(&text),
            text,
            metadata: event.metadata.clone(),
        })
        .collect()
}

/// The one searchable doc a stored memory renders.
///
/// A memory is stored, and reported, as one record — `SearchMemories` "returns one ranked
/// list of memories" rather than parts of them — so it is one doc, whose text is the memory
/// content a query reads as `memory_text`.
pub fn memory_doc(memory: &StoredMemory) -> SearchDoc {
    SearchDoc {
        id: memory.memory_id.clone(),
        actor_id: memory.actor_id.clone(),
        session_id: memory.session_id.clone(),
        created_at_millis: memory.created_at_millis,
        updated_at_millis: memory.updated_at_millis,
        seq: memory.seq,
        index: 0,
        tokens: tokenize(&memory.content),
        text: memory.content.clone(),
        metadata: memory.metadata.clone(),
    }
}

/// One scored doc of a search.
#[derive(Debug, Clone)]
pub struct Hit {
    pub doc: SearchDoc,
    pub score: f64,
}

/// Order `hits` as `sort` asks, most relevant first when it asks for nothing.
///
/// Two hits that compare equal on every requested key are ordered by the record's creation
/// order and then by the doc's position in it, so one search answers the same order every
/// time it runs.
pub fn rank(hits: &mut [Hit], sort: &[SortKey]) {
    hits.sort_by(|left, right| {
        for key in sort {
            let ordering = match key.field {
                SortField::Score => left.score.total_cmp(&right.score),
                SortField::CreatedAt => left
                    .doc
                    .created_at_millis
                    .cmp(&right.doc.created_at_millis),
                SortField::UpdatedAt => left
                    .doc
                    .updated_at_millis
                    .cmp(&right.doc.updated_at_millis),
            };
            let ordering = if key.descending {
                ordering.reverse()
            } else {
                ordering
            };
            if ordering.is_ne() {
                return ordering;
            }
        }
        (left.doc.seq, left.doc.index).cmp(&(right.doc.seq, right.doc.index))
    });
}

/// Analyse text into the terms a query matches against: lowercase runs of letters and
/// digits, in order.
pub fn tokenize(text: &str) -> Vec<String> {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The searchable text of a `structuredData` payload: its keys and its scalar leaves, in
/// document order, so a query over a stored JSON document reads the document's own content.
fn document_text(value: &Document, depth: usize) -> String {
    let mut out = String::new();
    push_document_text(value, depth, &mut out);
    out
}

fn push_document_text(value: &Document, depth: usize, out: &mut String) {
    if depth > MAX_NESTING {
        return;
    }
    let push = |text: &str, out: &mut String| {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(text);
    };
    match value {
        Document::Null => {}
        Document::Bool(flag) => push(if *flag { "true" } else { "false" }, out),
        Document::String(text) => push(text, out),
        Document::Number(number) => push(&number_text(number), out),
        Document::Array(items) => {
            for item in items {
                push_document_text(item, depth + 1, out);
            }
        }
        Document::Object(members) => {
            let ordered: BTreeMap<&String, &Document> = members.iter().collect();
            for (key, member) in ordered {
                push(key, out);
                push_document_text(member, depth + 1, out);
            }
        }
    }
}

/// A document number as text, so it can be matched and indexed like any other value.
fn number_text(number: &Number) -> String {
    match number {
        Number::PosInt(value) => value.to_string(),
        Number::NegInt(value) => value.to_string(),
        Number::Float(value) => value.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------

/// A refusal naming the `query` member, with the `reason` the model declares for it.
fn refuse_query(message: impl Into<String>, reason: &str) -> ValidationException {
    invalid_field("query", message, reason)
}

/// A refusal naming the `sort` member.
fn refuse_sort(message: impl Into<String>, reason: &str) -> ValidationException {
    invalid_field("sort", message, reason)
}

/// The refusal for a query body this subset cannot parse.
fn malformed(message: impl Into<String>) -> ValidationException {
    refuse_query(message, "malformedQueryBody")
}

/// The refusal for a field a search can see but cannot filter on.
fn non_filterable(field: &str, plane: Plane) -> ValidationException {
    refuse_query(
        format!(
            "The field {field} can't be used in a query. {}",
            plane.narrowing()
        ),
        "nonFilterableField",
    )
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

/// What one parse of a query carries across its clauses: the bounds that apply to the
/// query as a WHOLE rather than to one clause.
struct Parse {
    clauses: usize,
    neural_texts: BTreeSet<String>,
    now_millis: i64,
    /// Which records this query will run over, which is what every field name in it is
    /// resolved against.
    plane: Plane,
}

/// Refuse a `query` and `sort` larger together than [`MAX_QUERY_BODY_BYTES`].
pub fn check_query_body_size(
    query: &Document,
    sort: Option<&Document>,
) -> Result<(), ValidationException> {
    let size =
        document_bytes(query, 0) + sort.map_or(0, |sort| document_bytes(sort, 0));
    if size > MAX_QUERY_BODY_BYTES {
        return Err(refuse_query(
            format!(
                "query and sort are {size} bytes together, which is more than the \
                 {MAX_QUERY_BODY_BYTES} bytes this service accepts."
            ),
            "queryBodyTooLarge",
        ));
    }
    Ok(())
}

/// How many bytes a document occupies as the JSON a request carried it as.
fn document_bytes(value: &Document, depth: usize) -> usize {
    if depth > MAX_NESTING {
        return 0;
    }
    match value {
        Document::Null => 4,
        Document::Bool(flag) => {
            if *flag {
                4
            } else {
                5
            }
        }
        Document::String(text) => text.len() + 2,
        Document::Number(number) => number_text(number).len(),
        Document::Array(items) => {
            2 + items
                .iter()
                .map(|item| document_bytes(item, depth + 1) + 1)
                .sum::<usize>()
        }
        Document::Object(members) => {
            2 + members
                .iter()
                .map(|(key, member)| key.len() + 4 + document_bytes(member, depth + 1))
                .sum::<usize>()
        }
    }
}

/// Parse one request's `query` document into the clause tree a search runs, or the modelled
/// refusal it earns.
///
/// `now` is what the date math a `range` or a decay function may carry ("such as `now-30d`")
/// is resolved against, once, so every clause of one request reads the same instant.
pub fn parse_query(
    query: &Document,
    now: SystemTime,
    plane: Plane,
) -> Result<Query, ValidationException> {
    let mut parse = Parse {
        clauses: 0,
        neural_texts: BTreeSet::new(),
        now_millis: epoch_millis_of(now),
        plane,
    };
    let root = parse_clause(query, 0, &mut parse)?;
    Ok(Query { root })
}

/// Parse one clause. `bool_depth` counts the `bool` clauses enclosing it, which is what
/// [`MAX_BOOL_NESTING`] bounds.
fn parse_clause(
    value: &Document,
    bool_depth: usize,
    parse: &mut Parse,
) -> Result<Clause, ValidationException> {
    parse.clauses += 1;
    if parse.clauses > MAX_QUERY_CLAUSES {
        return Err(refuse_query(
            format!("A query holds at most {MAX_QUERY_CLAUSES} clauses."),
            "queryBodyTooLarge",
        ));
    }
    let Document::Object(members) = value else {
        return Err(malformed("A query clause must be a JSON object."));
    };
    if members.len() != 1 {
        return Err(malformed(format!(
            "A query clause names exactly one query type, but this one names {}.",
            members.len()
        )));
    }
    let Some((name, body)) = members.iter().next() else {
        return Err(malformed("A query clause names exactly one query type."));
    };
    match name.as_str() {
        "match_all" => Ok(Clause::All {
            boost: object_boost(body)?,
        }),
        "match" => parse_text(body, "match", false, parse),
        "match_phrase" => parse_text(body, "match_phrase", true, parse),
        "neural" => parse_neural(body, parse),
        "term" => parse_term(body, parse),
        "terms" => parse_terms(body, parse),
        "ids" => parse_ids(body, parse),
        "exists" => parse_exists(body, parse),
        "range" => parse_range(body, parse),
        "bool" => parse_bool(body, bool_depth + 1, parse),
        "constant_score" => parse_constant_score(body, bool_depth, parse),
        "boosting" => parse_boosting(body, bool_depth, parse),
        "function_score" => parse_function_score(body, bool_depth, parse),
        "hybrid" => parse_hybrid(body, bool_depth, parse),
        other => Err(refuse_query(
            format!(
                "Query type {other} isn't supported. Supported query types: {}.",
                SUPPORTED_QUERY_TYPES.join(", ")
            ),
            "disallowedQueryType",
        )),
    }
}

/// The field a clause names, resolved to what a search of this plane's records can see.
fn parse_field(name: &str, plane: Plane) -> Result<Field, ValidationException> {
    if name == plane.text_field() {
        return Ok(Field::Text);
    }
    if name == plane.vector_field() {
        return Ok(Field::Vector);
    }
    if plane.id_field() == Some(name) {
        return Ok(Field::Ids);
    }
    match name {
        "system_metadata.created_at" => Ok(Field::CreatedAt),
        "system_metadata.updated_at" => Ok(Field::UpdatedAt),
        "system_metadata.actor_id" | "system_metadata.session_id" => {
            Err(non_filterable(name, plane))
        }
        other => match other.strip_prefix("metadata.") {
            Some(key) if !key.is_empty() => Ok(Field::Metadata(key.to_string())),
            _ => {
                let mut readable = format!("{}, {}", plane.text_field(), plane.vector_field());
                if let Some(ids) = plane.id_field() {
                    readable.push_str(", ");
                    readable.push_str(ids);
                }
                Err(refuse_query(
                    format!(
                        "The field {other} doesn't exist. A search of {} reads {readable}, \
                         system_metadata.created_at, system_metadata.updated_at and \
                         metadata.<key>.",
                        plane.records()
                    ),
                    "unknownField",
                ))
            }
        },
    }
}

/// Refuse a field this query type cannot read.
fn require_field(
    field: &Field,
    admits: bool,
    name: &str,
    query_type: &str,
) -> Result<(), ValidationException> {
    let _ = field;
    if admits {
        return Ok(());
    }
    Err(refuse_query(
        format!("The field {name} can't be used with a {query_type} query."),
        "fieldIndexMismatch",
    ))
}

/// The `boost` of a clause body that may carry one, defaulting to 1.
fn boost_of(
    members: &::std::collections::HashMap<String, Document>,
) -> Result<f64, ValidationException> {
    let Some(value) = members.get("boost") else {
        return Ok(1.0);
    };
    match number_value(value) {
        Some(boost) if boost >= 0.0 => Ok(boost),
        _ => Err(refuse_query(
            "boost must be a number that is not negative.",
            "fieldValidationFailed",
        )),
    }
}

/// The `boost` of a clause whose whole body is its parameters, such as `match_all`.
fn object_boost(body: &Document) -> Result<f64, ValidationException> {
    match body {
        Document::Object(members) => boost_of(members),
        _ => Err(malformed("A match_all query's body must be a JSON object.")),
    }
}

/// A document number as an `f64`.
fn number_value(value: &Document) -> Option<f64> {
    match value {
        Document::Number(Number::PosInt(number)) => Some(*number as f64),
        Document::Number(Number::NegInt(number)) => Some(*number as f64),
        Document::Number(Number::Float(number)) => Some(*number),
        Document::String(text) => text.parse::<f64>().ok(),
        _ => None,
    }
}

/// A document scalar as the text a keyword comparison uses.
fn scalar_text(value: &Document) -> Option<String> {
    match value {
        Document::String(text) => Some(text.clone()),
        Document::Number(number) => Some(number_text(number)),
        Document::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// The one `{field: body}` member of a leaf clause.
fn single_field<'a>(
    body: &'a Document,
    query_type: &str,
) -> Result<(&'a String, &'a Document), ValidationException> {
    let Document::Object(members) = body else {
        return Err(malformed(format!(
            "A {query_type} query's body must be a JSON object naming one field."
        )));
    };
    let mut named = members.iter().filter(|(key, _)| key.as_str() != "boost");
    let Some(entry) = named.next() else {
        return Err(malformed(format!(
            "A {query_type} query names the field it reads."
        )));
    };
    if named.next().is_some() {
        return Err(malformed(format!(
            "A {query_type} query names exactly one field."
        )));
    }
    Ok(entry)
}

/// Refuse a query text longer than [`MAX_QUERY_TEXT_CHARS`].
fn check_query_text(text: &str) -> Result<(), ValidationException> {
    if text.chars().count() > MAX_QUERY_TEXT_CHARS {
        return Err(refuse_query(
            format!(
                "A query text is at most {MAX_QUERY_TEXT_CHARS} characters, but this one is {}.",
                text.chars().count()
            ),
            "fieldValidationFailed",
        ));
    }
    Ok(())
}

/// `match` and `match_phrase`.
fn parse_text(
    body: &Document,
    query_type: &str,
    phrase: bool,
    parse: &Parse,
) -> Result<Clause, ValidationException> {
    let (name, value) = single_field(body, query_type)?;
    let field = parse_field(name, parse.plane)?;
    require_field(&field, field.is_text(), name, query_type)?;
    let (text, boost) = match value {
        Document::String(text) => (text.clone(), 1.0),
        Document::Object(members) => {
            let Some(Document::String(text)) = members.get("query") else {
                return Err(malformed(format!(
                    "A {query_type} query's object form carries the text to match as query."
                )));
            };
            (text.clone(), boost_of(members)?)
        }
        _ => {
            return Err(malformed(format!(
                "A {query_type} query's text must be a string."
            )))
        }
    };
    check_query_text(&text)?;
    Ok(Clause::Text {
        field,
        terms: tokenize(&text),
        phrase,
        boost,
    })
}

/// `neural`.
///
/// This store holds no embeddings — nothing in the emulator runs an embedding model — so a
/// neural clause is scored over the same analysed text as `match`, from the one query text
/// it carries.
fn parse_neural(body: &Document, parse: &mut Parse) -> Result<Clause, ValidationException> {
    let (name, value) = single_field(body, "neural")?;
    let field = parse_field(name, parse.plane)?;
    require_field(&field, field.is_text(), name, "neural")?;
    let Document::Object(members) = value else {
        return Err(malformed(
            "A neural query's field carries an object with query_text.",
        ));
    };
    let Some(Document::String(text)) = members.get("query_text") else {
        return Err(malformed("A neural query carries its text as query_text."));
    };
    check_query_text(text)?;
    if let Some(k) = members.get("k").and_then(number_value) {
        if k > MAX_NEURAL_K as f64 {
            return Err(refuse_query(
                format!("A neural query's k is at most {MAX_NEURAL_K}."),
                "fieldValidationFailed",
            ));
        }
    }
    parse.neural_texts.insert(text.clone());
    if parse.neural_texts.len() > 1 {
        return Err(refuse_query(
            "A query uses at most one distinct neural query_text.",
            "queryBodyTooLarge",
        ));
    }
    Ok(Clause::Text {
        field,
        terms: tokenize(text),
        phrase: false,
        boost: boost_of(members)?,
    })
}

/// `term`.
fn parse_term(body: &Document, parse: &Parse) -> Result<Clause, ValidationException> {
    let (name, value) = single_field(body, "term")?;
    let field = parse_field(name, parse.plane)?;
    let (text, boost) = match value {
        Document::Object(members) => {
            let Some(carried) = members.get("value").and_then(scalar_text) else {
                return Err(malformed(
                    "A term query's object form carries the value to match as value.",
                ));
            };
            (carried, boost_of(members)?)
        }
        other => match scalar_text(other) {
            Some(text) => (text, 1.0),
            None => {
                return Err(malformed(
                    "A term query's value must be a string, a number or a boolean.",
                ))
            }
        },
    };
    Ok(Clause::Keyword {
        field,
        values: vec![text],
        boost,
    })
}

/// `terms`.
fn parse_terms(body: &Document, parse: &Parse) -> Result<Clause, ValidationException> {
    let (name, value) = single_field(body, "terms")?;
    let field = parse_field(name, parse.plane)?;
    let Document::Array(items) = value else {
        return Err(malformed("A terms query's values must be a JSON array."));
    };
    let boost = match body {
        Document::Object(members) => boost_of(members)?,
        _ => 1.0,
    };
    let values = collect_values(items, &field, "terms", parse.plane)?;
    Ok(Clause::Keyword {
        field,
        values,
        boost,
    })
}

/// `ids`, which names no field of its own: it reads the ID of the record a doc came from.
fn parse_ids(body: &Document, parse: &Parse) -> Result<Clause, ValidationException> {
    let Document::Object(members) = body else {
        return Err(malformed("An ids query's body must be a JSON object."));
    };
    let Some(Document::Array(items)) = members.get("values") else {
        return Err(malformed("An ids query carries its IDs as values."));
    };
    let values = collect_values(items, &Field::Ids, "ids", parse.plane)?;
    Ok(Clause::Keyword {
        field: Field::Ids,
        values,
        boost: boost_of(members)?,
    })
}

/// The values of a `terms` or `ids` clause, inside the bounds the model states for them.
fn collect_values(
    items: &[Document],
    field: &Field,
    query_type: &str,
    plane: Plane,
) -> Result<Vec<String>, ValidationException> {
    if items.len() > MAX_TERMS_VALUES {
        return Err(refuse_query(
            format!(
                "A {query_type} query takes at most {MAX_TERMS_VALUES} values, but this one \
                 carries {}.",
                items.len()
            ),
            "queryBodyTooLarge",
        ));
    }
    // The tighter bound is `SearchEvents`'s own: "A `terms` clause on `event_ids` can list
    // up to 10 event IDs." Nothing bounds a search of memories by ID that way, so only the
    // general values bound above applies there.
    if plane == Plane::Events && *field == Field::Ids && items.len() > MAX_EVENT_ID_TERMS {
        return Err(refuse_query(
            format!(
                "A {query_type} query on event_ids lists at most {MAX_EVENT_ID_TERMS} event \
                 IDs, but this one lists {}.",
                items.len()
            ),
            "queryBodyTooLarge",
        ));
    }
    items
        .iter()
        .map(|item| {
            scalar_text(item).ok_or_else(|| {
                malformed(format!(
                    "A {query_type} query's values must be strings, numbers or booleans."
                ))
            })
        })
        .collect()
}

/// `exists`.
fn parse_exists(body: &Document, parse: &Parse) -> Result<Clause, ValidationException> {
    let Document::Object(members) = body else {
        return Err(malformed("An exists query's body must be a JSON object."));
    };
    let Some(Document::String(name)) = members.get("field") else {
        return Err(malformed("An exists query names its field as field."));
    };
    Ok(Clause::Exists {
        field: parse_field(name, parse.plane)?,
    })
}

/// `range`, which this service accepts "on `system_metadata.created_at` and
/// `system_metadata.updated_at` only".
fn parse_range(body: &Document, parse: &Parse) -> Result<Clause, ValidationException> {
    let (name, value) = single_field(body, "range")?;
    let field = parse_field(name, parse.plane)?;
    require_field(&field, field.is_time(), name, "range")?;
    let Document::Object(members) = value else {
        return Err(malformed("A range query's bounds must be a JSON object."));
    };
    let mut bounds = TimeRange::default();
    for (bound, carried) in members {
        let at = || {
            parse_time(carried, parse.now_millis).ok_or_else(|| {
                refuse_query(
                    format!(
                        "The {bound} bound of a range on {name} must be an ISO 8601 instant, \
                         epoch milliseconds, or date math such as now-30d."
                    ),
                    "fieldValidationFailed",
                )
            })
        };
        match bound.as_str() {
            "gte" | "from" => bounds.gte = Some(at()?),
            "gt" => bounds.gt = Some(at()?),
            "lte" | "to" => bounds.lte = Some(at()?),
            "lt" => bounds.lt = Some(at()?),
            "boost" | "format" => {}
            other => {
                return Err(malformed(format!(
                    "A range query takes the bounds gte, gt, lte and lt, not {other}."
                )))
            }
        }
    }
    Ok(Clause::Range { field, bounds })
}

/// `bool`.
fn parse_bool(
    body: &Document,
    bool_depth: usize,
    parse: &mut Parse,
) -> Result<Clause, ValidationException> {
    if bool_depth > MAX_BOOL_NESTING {
        return Err(refuse_query(
            format!("A bool query nests at most {MAX_BOOL_NESTING} levels."),
            "queryNestingTooDeep",
        ));
    }
    let Document::Object(members) = body else {
        return Err(malformed("A bool query's body must be a JSON object."));
    };
    let mut clause = BoolClause {
        boost: boost_of(members)?,
        ..BoolClause::default()
    };
    for (member, value) in members {
        match member.as_str() {
            "must" => clause.must = parse_clause_list(value, bool_depth, parse)?,
            "filter" => clause.filter = parse_clause_list(value, bool_depth, parse)?,
            "should" => clause.should = parse_clause_list(value, bool_depth, parse)?,
            "must_not" => clause.must_not = parse_clause_list(value, bool_depth, parse)?,
            "minimum_should_match" => {
                let Some(count) = number_value(value).filter(|count| *count >= 0.0) else {
                    return Err(refuse_query(
                        "minimum_should_match must be a number that is not negative.",
                        "fieldValidationFailed",
                    ));
                };
                clause.minimum_should_match = Some(count as usize);
            }
            "boost" => {}
            other => {
                return Err(malformed(format!(
                    "A bool query takes must, filter, should and must_not, not {other}."
                )))
            }
        }
    }
    Ok(Clause::Bool(Box::new(clause)))
}

/// One clause, or an array of them, as a `bool` member carries them.
fn parse_clause_list(
    value: &Document,
    bool_depth: usize,
    parse: &mut Parse,
) -> Result<Vec<Clause>, ValidationException> {
    match value {
        Document::Array(items) => items
            .iter()
            .map(|item| parse_clause(item, bool_depth, parse))
            .collect(),
        single => Ok(vec![parse_clause(single, bool_depth, parse)?]),
    }
}

/// `constant_score`.
fn parse_constant_score(
    body: &Document,
    bool_depth: usize,
    parse: &mut Parse,
) -> Result<Clause, ValidationException> {
    let Document::Object(members) = body else {
        return Err(malformed(
            "A constant_score query's body must be a JSON object.",
        ));
    };
    let Some(filter) = members.get("filter") else {
        return Err(malformed("A constant_score query carries a filter."));
    };
    Ok(Clause::ConstantScore {
        filter: Box::new(parse_clause(filter, bool_depth, parse)?),
        boost: boost_of(members)?,
    })
}

/// `boosting`.
fn parse_boosting(
    body: &Document,
    bool_depth: usize,
    parse: &mut Parse,
) -> Result<Clause, ValidationException> {
    let Document::Object(members) = body else {
        return Err(malformed("A boosting query's body must be a JSON object."));
    };
    let (Some(positive), Some(negative)) = (members.get("positive"), members.get("negative")) else {
        return Err(malformed(
            "A boosting query carries both positive and negative.",
        ));
    };
    let negative_boost = match members.get("negative_boost").map(|value| {
        number_value(value).filter(|boost| (0.0..=1.0).contains(boost))
    }) {
        None => 0.5,
        Some(Some(boost)) => boost,
        Some(None) => {
            return Err(refuse_query(
                "negative_boost must be a number from 0 to 1.",
                "fieldValidationFailed",
            ))
        }
    };
    Ok(Clause::Boosting {
        positive: Box::new(parse_clause(positive, bool_depth, parse)?),
        negative: Box::new(parse_clause(negative, bool_depth, parse)?),
        negative_boost,
    })
}

/// `function_score`, whose decay functions this service accepts "on the time fields only".
fn parse_function_score(
    body: &Document,
    bool_depth: usize,
    parse: &mut Parse,
) -> Result<Clause, ValidationException> {
    let Document::Object(members) = body else {
        return Err(malformed(
            "A function_score query's body must be a JSON object.",
        ));
    };
    let inner = match members.get("query") {
        Some(query) => parse_clause(query, bool_depth, parse)?,
        None => Clause::All { boost: 1.0 },
    };
    let carried: Vec<&Document> = match members.get("functions") {
        None => Vec::new(),
        Some(Document::Array(items)) => items.iter().collect(),
        Some(_) => return Err(malformed("A function_score query's functions are an array.")),
    };
    if carried.len() > MAX_DECAY_FUNCTIONS {
        return Err(refuse_query(
            format!(
                "A function_score query takes at most {MAX_DECAY_FUNCTIONS} decay functions, \
                 but this one carries {}.",
                carried.len()
            ),
            "queryBodyTooLarge",
        ));
    }
    let mut functions = Vec::with_capacity(carried.len());
    for function in carried {
        // Each function counts towards the clause bound: "at most 32 clauses, counting
        // function_score functions".
        parse.clauses += 1;
        if parse.clauses > MAX_QUERY_CLAUSES {
            return Err(refuse_query(
                format!("A query holds at most {MAX_QUERY_CLAUSES} clauses."),
                "queryBodyTooLarge",
            ));
        }
        functions.push(parse_decay(function, parse)?);
    }
    Ok(Clause::FunctionScore {
        query: Box::new(inner),
        functions,
        boost: boost_of(members)?,
    })
}

/// One decay function of a `function_score` clause.
fn parse_decay(function: &Document, parse: &Parse) -> Result<Decay, ValidationException> {
    let Document::Object(members) = function else {
        return Err(malformed(
            "A function_score function must be a JSON object.",
        ));
    };
    let weight = match members.get("weight") {
        None => 1.0,
        Some(value) => match number_value(value).filter(|weight| *weight >= 0.0) {
            Some(weight) => weight,
            None => {
                return Err(refuse_query(
                    "weight must be a number that is not negative.",
                    "fieldValidationFailed",
                ))
            }
        },
    };
    let mut found = None;
    for (name, body) in members {
        let kind = match name.as_str() {
            "gauss" => DecayKind::Gauss,
            "exp" => DecayKind::Exp,
            "linear" => DecayKind::Linear,
            "weight" | "filter" => continue,
            other => {
                return Err(refuse_query(
                    format!(
                        "A function_score function must be a decay function (gauss, exp or \
                         linear), not {other}."
                    ),
                    "disallowedQueryType",
                ))
            }
        };
        if found.is_some() {
            return Err(malformed(
                "A function_score function names exactly one decay function.",
            ));
        }
        found = Some(parse_decay_body(kind, body, parse, weight)?);
    }
    found.ok_or_else(|| malformed("A function_score function names a decay function."))
}

/// The `{field: {origin, scale, offset, decay}}` body of one decay function.
fn parse_decay_body(
    kind: DecayKind,
    body: &Document,
    parse: &Parse,
    weight: f64,
) -> Result<Decay, ValidationException> {
    let (name, parameters) = single_field(body, "decay")?;
    let field = parse_field(name, parse.plane)?;
    require_field(&field, field.is_time(), name, "decay")?;
    let Document::Object(members) = parameters else {
        return Err(malformed(
            "A decay function's parameters must be a JSON object.",
        ));
    };
    let origin = members
        .get("origin")
        .and_then(|value| parse_time(value, parse.now_millis))
        .unwrap_or(parse.now_millis);
    let Some(scale) = members
        .get("scale")
        .and_then(parse_duration_millis)
        .filter(|scale| *scale > 0)
    else {
        return Err(refuse_query(
            "A decay function on a time field carries a scale such as 30d.",
            "fieldValidationFailed",
        ));
    };
    let offset = members
        .get("offset")
        .and_then(parse_duration_millis)
        .unwrap_or_default();
    let decay = match members.get("decay") {
        None => 0.5,
        Some(value) => match number_value(value).filter(|decay| (0.0..1.0).contains(decay)) {
            Some(decay) => decay,
            None => {
                return Err(refuse_query(
                    "A decay function's decay must be a number from 0 up to but not including 1.",
                    "fieldValidationFailed",
                ))
            }
        },
    };
    Ok(Decay {
        kind,
        field,
        origin,
        scale,
        offset,
        decay,
        weight,
    })
}

/// `hybrid`.
fn parse_hybrid(
    body: &Document,
    bool_depth: usize,
    parse: &mut Parse,
) -> Result<Clause, ValidationException> {
    let Document::Object(members) = body else {
        return Err(malformed("A hybrid query's body must be a JSON object."));
    };
    let Some(Document::Array(items)) = members.get("queries") else {
        return Err(malformed("A hybrid query carries its queries as queries."));
    };
    let queries = items
        .iter()
        .map(|item| parse_clause(item, bool_depth, parse))
        .collect::<Result<Vec<Clause>, ValidationException>>()?;
    if queries.is_empty() {
        return Err(malformed("A hybrid query carries at least one query."));
    }
    Ok(Clause::Hybrid { queries })
}

/// The instant a document names: epoch milliseconds, an ISO 8601 instant, or date math.
///
/// `SearchQuery`'s doc: "give `system_metadata.created_at` and `system_metadata.updated_at`
/// values as ISO 8601 strings such as `2026-06-01T00:00:00Z`, as epoch milliseconds, or as
/// date math such as `now-30d`."
fn parse_time(value: &Document, now_millis: i64) -> Option<i64> {
    match value {
        Document::Number(number) => match number {
            Number::PosInt(millis) => i64::try_from(*millis).ok(),
            Number::NegInt(millis) => Some(*millis),
            Number::Float(millis) => Some(*millis as i64),
        },
        Document::String(text) => parse_time_text(text, now_millis),
        _ => None,
    }
}

/// The instant a string names.
fn parse_time_text(text: &str, now_millis: i64) -> Option<i64> {
    let text = text.trim();
    if let Some(math) = text.strip_prefix("now") {
        if math.is_empty() {
            return Some(now_millis);
        }
        // Split on the SIGN rather than on a byte offset: a date math expression is
        // caller text, which may carry a multi-byte character anywhere in it.
        if let Some(span) = math.strip_prefix('-') {
            return Some(now_millis.saturating_sub(parse_duration_text(span)?));
        }
        if let Some(span) = math.strip_prefix('+') {
            return Some(now_millis.saturating_add(parse_duration_text(span)?));
        }
        return None;
    }
    if let Ok(millis) = text.parse::<i64>() {
        return Some(millis);
    }
    DateTime::from_str(text, Format::DateTime)
        .ok()
        .map(|at| super::epoch_millis(&at))
}

/// The milliseconds a duration document names, as a number of milliseconds or a span such
/// as `30d`.
fn parse_duration_millis(value: &Document) -> Option<i64> {
    match value {
        Document::String(text) => parse_duration_text(text),
        Document::Number(number) => match number {
            Number::PosInt(millis) => i64::try_from(*millis).ok(),
            Number::NegInt(millis) => Some(*millis),
            Number::Float(millis) => Some(*millis as i64),
        },
        _ => None,
    }
}

/// The milliseconds a span such as `30d`, `12h` or `500ms` names.
fn parse_duration_text(text: &str) -> Option<i64> {
    let text = text.trim();
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    let count = digits.parse::<i64>().ok()?;
    let unit = text.get(digits.len()..)?.trim();
    let millis = match unit {
        "ms" => 1,
        "s" => 1_000,
        "m" => 60 * 1_000,
        "h" | "H" => 60 * 60 * 1_000,
        "d" => 24 * 60 * 60 * 1_000,
        "w" => 7 * 24 * 60 * 60 * 1_000,
        _ => return None,
    };
    count.checked_mul(millis)
}

/// Parse one request's `sort` document, or the orderings a request that names none gets:
/// "Omit to return the most relevant events first."
pub fn parse_sort(sort: Option<&Document>) -> Result<Vec<SortKey>, ValidationException> {
    let Some(sort) = sort else {
        return Ok(vec![SortKey {
            field: SortField::Score,
            descending: true,
        }]);
    };
    let carried: Vec<&Document> = match sort {
        Document::Array(items) => items.iter().collect(),
        single => vec![single],
    };
    let mut keys = Vec::with_capacity(carried.len());
    for entry in carried {
        keys.push(parse_sort_key(entry)?);
    }
    if keys.is_empty() {
        keys.push(SortKey {
            field: SortField::Score,
            descending: true,
        });
    }
    Ok(keys)
}

/// One `sort` entry: "a field name, `{\"field\": \"asc\"|\"desc\"}`, `{\"field\":
/// {\"order\": \"asc\"|\"desc\"}}`".
fn parse_sort_key(entry: &Document) -> Result<SortKey, ValidationException> {
    match entry {
        Document::String(name) => {
            let field = parse_sort_field(name)?;
            Ok(SortKey {
                // `_score` counts down by default, a value field counts up, as OpenSearch
                // itself orders them.
                descending: field == SortField::Score,
                field,
            })
        }
        Document::Object(members) => {
            if members.len() != 1 {
                return Err(refuse_sort(
                    format!(
                        "A sort entry names exactly one field, but this one names {}.",
                        members.len()
                    ),
                    "malformedQueryBody",
                ));
            }
            let Some((name, order)) = members.iter().next() else {
                return Err(refuse_sort(
                    "A sort entry names exactly one field.",
                    "malformedQueryBody",
                ));
            };
            let field = parse_sort_field(name)?;
            let order = match order {
                Document::String(order) => Some(order.as_str()),
                Document::Object(options) => match options.get("order") {
                    None => None,
                    Some(Document::String(order)) => Some(order.as_str()),
                    Some(_) => {
                        return Err(refuse_sort(
                            "A sort entry's order must be asc or desc.",
                            "malformedQueryBody",
                        ))
                    }
                },
                _ => {
                    return Err(refuse_sort(
                        "A sort entry's value must be an order or an object carrying one.",
                        "malformedQueryBody",
                    ))
                }
            };
            let descending = match order {
                None => field == SortField::Score,
                Some("asc") => false,
                Some("desc") => true,
                Some(other) => {
                    return Err(refuse_sort(
                        format!("A sort order is asc or desc, not {other}."),
                        "fieldValidationFailed",
                    ))
                }
            };
            Ok(SortKey { field, descending })
        }
        _ => Err(refuse_sort(
            "A sort clause is a field name, an object naming one, or an array of these.",
            "malformedQueryBody",
        )),
    }
}

/// The field one `sort` entry orders by.
fn parse_sort_field(name: &str) -> Result<SortField, ValidationException> {
    match name {
        "_score" => Ok(SortField::Score),
        "system_metadata.created_at" => Ok(SortField::CreatedAt),
        "system_metadata.updated_at" => Ok(SortField::UpdatedAt),
        "system_metadata.actor_id" | "system_metadata.session_id" => Err(refuse_sort(
            format!("The field {name} can't be used to sort."),
            "nonFilterableField",
        )),
        other => Err(refuse_sort(
            format!(
                "Sorting is supported on _score, system_metadata.created_at and \
                 system_metadata.updated_at, not on {other}."
            ),
            "unsupportedField",
        )),
    }
}

// ---------------------------------------------------------------------------
// Paging
// ---------------------------------------------------------------------------

/// The search a cursor is issued FOR: a token minted for one space, actor, narrowing,
/// query and sort names a position in THAT ranking and in no other.
///
/// `narrowing` is what the request filtered the records by outside the query: the sessions
/// a search of events names, the strategies a search of memories selects.
///
/// The parts are length-delimited and then digested, so the token the position goes into
/// stays well inside `PaginationToken`'s modelled `length {min: 1, max: 2048}` however long
/// the query a request carried was.
pub fn search_scope(
    space_id: &str,
    actor_id: &str,
    narrowing: &[String],
    query: &Document,
    sort: Option<&Document>,
) -> String {
    let mut scope = String::new();
    push_part(&mut scope, space_id);
    push_part(&mut scope, actor_id);
    for part in narrowing {
        push_part(&mut scope, part);
    }
    let mut rendered = String::new();
    super::canonical_document(query, 0, &mut rendered);
    push_part(&mut scope, &rendered);
    if let Some(sort) = sort {
        let mut rendered = String::new();
        super::canonical_document(sort, 0, &mut rendered);
        push_part(&mut scope, &rendered);
    }
    ::hex::encode(<::sha2::Sha256 as ::sha2::Digest>::digest(scope.as_bytes()))
}

/// Append one length-delimited part of a scope.
fn push_part(out: &mut String, part: &str) {
    out.push_str(&part.len().to_string());
    out.push(':');
    out.push_str(part);
    out.push(';');
}

/// The opaque `nextToken` for a page of `scope` that stopped before `offset`.
pub fn encode_offset_token(scope: &str, offset: usize) -> String {
    ::hex::encode(format!("{scope}|{offset}").as_bytes())
}

/// The position a `nextToken` resumes at in `scope`, or `None` when the token is not one
/// this service issued FOR that search.
///
/// As with the `ListEvents` cursor, only the ONE spelling [`encode_offset_token`] writes
/// for a position names it: the hex decode reads `A-F` as well as the `a-f` the minter
/// emits, so without comparing the re-encoded token a re-cased copy of a cursor — a string
/// no response of this service ever carried — would resume a search.
pub fn decode_offset_token(scope: &str, token: &str) -> Option<usize> {
    if token.len() > super::MAX_PAGE_TOKEN_LEN {
        return None;
    }
    let plaintext = String::from_utf8(::hex::decode(token).ok()?).ok()?;
    let offset = plaintext.rsplit('|').next()?.parse::<usize>().ok()?;
    (encode_offset_token(scope, offset) == token).then_some(offset)
}

// ---------------------------------------------------------------------------
// Scoring
// ---------------------------------------------------------------------------

/// What one clause scores a doc at, or `None` when the doc does not match it.
fn score_clause(clause: &Clause, doc: &SearchDoc) -> Option<f64> {
    match clause {
        Clause::All { boost } => Some(*boost),
        Clause::Text {
            field,
            terms,
            phrase,
            boost,
        } => score_text(doc, field, terms, *phrase).map(|score| score * boost),
        Clause::Keyword {
            field,
            values,
            boost,
        } => matches_keyword(doc, field, values).then_some(*boost),
        Clause::Exists { field } => exists(doc, field).then_some(1.0),
        Clause::Range { field, bounds } => doc
            .time_of(field)
            .filter(|at| bounds.admits(*at))
            .map(|_| 1.0),
        Clause::Bool(clause) => score_bool(clause, doc),
        Clause::ConstantScore { filter, boost } => score_clause(filter, doc).map(|_| *boost),
        Clause::Boosting {
            positive,
            negative,
            negative_boost,
        } => {
            let score = score_clause(positive, doc)?;
            Some(if score_clause(negative, doc).is_some() {
                score * negative_boost
            } else {
                score
            })
        }
        Clause::FunctionScore {
            query,
            functions,
            boost,
        } => {
            let base = score_clause(query, doc)?;
            let multiplier: f64 = functions
                .iter()
                .map(|function| decay_multiplier(function, doc))
                .product();
            Some(base * multiplier * boost)
        }
        Clause::Hybrid { queries } => queries
            .iter()
            .filter_map(|query| score_clause(query, doc))
            .reduce(f64::max),
    }
}

/// How well a doc's text answers the terms of an analysed clause.
///
/// The score is the share of the field's text the query's terms cover, so a doc that
/// carries a term more often, or carries it in less other text, scores higher — and a doc
/// carrying none of the terms does not match at all.
fn score_text(doc: &SearchDoc, field: &Field, terms: &[String], phrase: bool) -> Option<f64> {
    let haystack = doc.tokens_of(field)?;
    if haystack.is_empty() || terms.is_empty() {
        return None;
    }
    let length = haystack.len() as f64;
    if phrase {
        let occurrences = haystack
            .windows(terms.len().max(1))
            .filter(|window| *window == terms)
            .count();
        if occurrences == 0 {
            return None;
        }
        return Some((occurrences * terms.len()) as f64 / length);
    }
    // One pass over the field's terms against the SET the query asks for, so the work is
    // the sum of the two sizes rather than their product however many terms either holds.
    let wanted: BTreeSet<&str> = terms.iter().map(String::as_str).collect();
    let covered = haystack
        .iter()
        .filter(|held| wanted.contains(held.as_str()))
        .count();
    if covered == 0 {
        return None;
    }
    Some(covered as f64 / length)
}

/// Whether a doc's field carries any of a keyword clause's values.
fn matches_keyword(doc: &SearchDoc, field: &Field, values: &[String]) -> bool {
    match field {
        // An analysed field matches a term when one of its terms is that value, which is
        // what a `term` query over text means.
        Field::Text | Field::Vector => values
            .iter()
            .any(|value| doc.tokens.iter().any(|token| *token == value.to_lowercase())),
        Field::Ids => values.contains(&doc.id),
        Field::Metadata(key) => doc
            .metadata
            .get(key)
            .is_some_and(|held| values.iter().any(|value| value == held)),
        Field::CreatedAt | Field::UpdatedAt => {
            let Some(at) = doc.time_of(field) else {
                return false;
            };
            values
                .iter()
                .filter_map(|value| parse_time_text(value, at))
                .any(|named| named == at)
        }
    }
}

/// Whether a doc carries the field an `exists` clause names.
fn exists(doc: &SearchDoc, field: &Field) -> bool {
    match field {
        Field::Text | Field::Vector => !doc.text.is_empty(),
        Field::Ids | Field::CreatedAt | Field::UpdatedAt => true,
        Field::Metadata(key) => doc.metadata.contains_key(key),
    }
}

/// What a `bool` clause scores a doc at.
fn score_bool(clause: &BoolClause, doc: &SearchDoc) -> Option<f64> {
    let mut score = 0.0;
    for inner in &clause.must {
        score += score_clause(inner, doc)?;
    }
    for inner in &clause.filter {
        // A filter decides whether the doc matches and contributes nothing to its score.
        score_clause(inner, doc)?;
    }
    let mut matched = 0;
    for inner in &clause.should {
        if let Some(contribution) = score_clause(inner, doc) {
            matched += 1;
            score += contribution;
        }
    }
    // With nothing else required, one `should` must match; beside a `must` or a `filter`,
    // a `should` only contributes to the score — as OpenSearch itself resolves it.
    let required = clause.minimum_should_match.unwrap_or(usize::from(
        clause.must.is_empty() && clause.filter.is_empty() && !clause.should.is_empty(),
    ));
    if matched < required {
        return None;
    }
    for inner in &clause.must_not {
        if score_clause(inner, doc).is_some() {
            return None;
        }
    }
    Some(score * clause.boost)
}

/// What one decay function multiplies a doc's score by.
fn decay_multiplier(function: &Decay, doc: &SearchDoc) -> f64 {
    let Some(at) = doc.time_of(&function.field) else {
        return function.weight;
    };
    // Saturating throughout: the origin and the offset come from the request, so an
    // absurd instant must yield a far-away distance rather than overflow.
    let distance = at.saturating_sub(function.origin).saturating_abs();
    let beyond = distance.saturating_sub(function.offset).max(0) as f64;
    let scale = function.scale as f64;
    let factor = match function.kind {
        DecayKind::Gauss => {
            let normalized = beyond / scale;
            (function.decay.ln() * normalized * normalized).exp()
        }
        DecayKind::Exp => (function.decay.ln() * beyond / scale).exp(),
        DecayKind::Linear => (1.0 - (1.0 - function.decay) * beyond / scale).max(0.0),
    };
    factor * function.weight
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(text: &str) -> SearchDoc {
        SearchDoc {
            id: "ev-000000000001".to_string(),
            actor_id: "actor".to_string(),
            session_id: "session".to_string(),
            created_at_millis: 1_767_225_600_000,
            updated_at_millis: 1_767_225_600_000,
            seq: 1,
            index: 0,
            tokens: tokenize(text),
            text: text.to_string(),
            metadata: BTreeMap::from([("topic".to_string(), "billing".to_string())]),
        }
    }

    fn query(json: &serde_json::Value) -> Query {
        let document = to_document(json);
        parse_query(&document, SystemTime::UNIX_EPOCH, Plane::Events).expect("the query parses")
    }

    fn to_document(value: &serde_json::Value) -> Document {
        match value {
            serde_json::Value::Null => Document::Null,
            serde_json::Value::Bool(flag) => Document::Bool(*flag),
            serde_json::Value::String(text) => Document::String(text.clone()),
            serde_json::Value::Number(number) => Document::Number(
                number
                    .as_i64()
                    .map(Number::NegInt)
                    .unwrap_or_else(|| Number::Float(number.as_f64().unwrap_or_default())),
            ),
            serde_json::Value::Array(items) => {
                Document::Array(items.iter().map(to_document).collect())
            }
            serde_json::Value::Object(members) => Document::Object(
                members
                    .iter()
                    .map(|(key, member)| (key.clone(), to_document(member)))
                    .collect(),
            ),
        }
    }

    #[test]
    fn a_term_on_an_actor_field_is_refused_as_non_filterable() {
        let document = to_document(&serde_json::json!({"term": {"system_metadata.actor_id": "a"}}));
        for plane in [Plane::Events, Plane::Memories] {
            let refusal = parse_query(&document, SystemTime::UNIX_EPOCH, plane)
                .expect_err("an actor field is not filterable");
            assert_eq!(
                refusal.reason.as_deref(),
                Some("nonFilterableField"),
                "case {plane:?} actor field: expected reason nonFilterableField, got {refusal:?}"
            );
        }
    }

    /// The text field of a query is named for the records it runs over: `text` reads an
    /// event chunk and `memory_text` a memory, and each is unknown on the other plane.
    #[test]
    fn each_plane_names_its_own_text_field() {
        let rows: [(&str, Plane, &str, bool); 4] = [
            ("events read text", Plane::Events, "text", true),
            ("events don't read memory_text", Plane::Events, "memory_text", false),
            ("memories read memory_text", Plane::Memories, "memory_text", true),
            ("memories don't read text", Plane::Memories, "text", false),
        ];
        for (case, plane, field, accepted) in rows {
            let document = to_document(&serde_json::json!({"match": {field: "refund"}}));
            let parsed = parse_query(&document, SystemTime::UNIX_EPOCH, plane);
            assert_eq!(
                parsed.is_ok(),
                accepted,
                "case {case:?}: expected accepted={accepted}, got {parsed:?}"
            );
            if let Err(refusal) = parsed {
                assert_eq!(
                    refusal.reason.as_deref(),
                    Some("unknownField"),
                    "case {case:?}: expected reason unknownField, got {refusal:?}"
                );
            }
        }
    }

    #[test]
    fn a_shorter_chunk_carrying_the_term_scores_higher() {
        let query = query(&serde_json::json!({"match": {"text": "refund"}}));
        let short = query.score(&chunk("refund please")).unwrap_or_default();
        let long = query
            .score(&chunk("refund the order and then tell me about the rest of it"))
            .unwrap_or_default();
        assert!(
            short > long,
            "case text length: expected the shorter chunk to score higher, got {short} and {long}"
        );
    }

    #[test]
    fn a_bool_must_not_excludes_the_chunk_it_names() {
        let query = query(&serde_json::json!({"bool": {
            "must": [{"match": {"text": "refund"}}],
            "must_not": [{"term": {"metadata.topic": "billing"}}],
        }}));
        assert!(
            query.score(&chunk("refund please")).is_none(),
            "case must_not: expected the chunk the must_not names not to match"
        );
    }
}
