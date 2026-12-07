// SPDX-License-Identifier: CC0-1.0

//! LARGE LOG OBJECTS: the parts of an ingested log event that did not fit the event, what
//! stands in their place, and what a reader fetches them back by.
//!
//! The rule is the one `GetLogObject` documents for the OpenTelemetry ingestion it serves
//! pointers for: "when log events contain fields that would cause the total event size to
//! exceed 1MB […] the excess portions are stored as Large Log Objects (LLOs) and these fields
//! are processed separately and LLO reference system fields (in the format
//! `@ptr.$[path.to.field]`) are added". So an ingested record past that ceiling is neither
//! refused nor stored whole:
//!
//! * the fields that take it past the ceiling KEEP what fits, closed by the marker that says
//!   so ([`TRUNCATION_MARK`], [`split`]), so the stored event is a log event of the size the
//!   service holds and a reader of the stream sees the leading part of each one and that it
//!   is not the whole;
//! * each field's EXCESS portion is stored as one large log object, under a pointer this
//!   service minted ([`Store::put`]);
//! * a reference field named for that field's path ([`reference_field`]) carries that pointer,
//!   which is the `logObjectPointer` `GetLogObject` resolves ([`Store::get`]) — so every part
//!   of the record is still reachable, and a client only ever round-trips a token.
//!
//! EMULATOR POLICY, stated here because it is visible to a client: this store holds at most
//! [`MAX_OBJECTS`] objects and [`MAX_STORED_BYTES`] of their bytes, and the OLDEST objects are
//! dropped to stay inside that ceiling — the same thing a caller observes when a pointer has
//! passed its validity on the real service, where a pointer "past its validity" no longer
//! resolves. Only the dropped objects become unreachable; the events that reference them keep
//! the part that was stored in them.

use std::collections::BTreeMap;

use ::serde_json::{Map, Value};

/// The member a log record carries its own value in, and the path a reference field names it
/// by.
const BODY_PATH: &str = "body";

/// The member a stored record carries its attributes in, as a map of named values
/// ([`super::open_telemetry::stored_record_document`]).
const ATTRIBUTES_MEMBER: &str = "attributes";

/// What the path of ONE ATTRIBUTE of a record opens with: the member they are stored under and
/// a dot, which is also the path its reference field names it by.
const ATTRIBUTE_PATH_PREFIX: &str = "attributes.";

/// What a TRUNCATED field closes with: the marker CloudWatch Logs leaves in place of the
/// portion it moved into a large log object, so a reader of the stored event can tell a field
/// that was cut from one a caller logged whole.
pub const TRUNCATION_MARK: &str = "...[TRUNCATED]";

/// What a reference field's NAME opens with: `@ptr.` and the SELECTOR of the field it stands
/// for, as `GetLogObject` publishes the format — "LLO reference system fields (in the format
/// `@ptr.$[path.to.field]`)", where `$` is the record the path is read from and each segment of
/// that path is named in brackets.
const REFERENCE_FIELD_PREFIX: &str = "@ptr.$";

/// What a large log object's pointer is written as: the pointer's own payload in base64 and
/// nothing else, the form CloudWatch Logs hands one out in — so nothing of this service's
/// internal structure is readable on the wire, a client only ever round-trips the token, and
/// the value a reference field carries decodes as the base64 a reader of one expects.
///
/// What that payload STATES it addresses is [`POINTER_KIND`], so a token minted for something
/// else does not resolve here.
const POINTER_KIND: &str = "logObject";

/// How many bytes a reference field's VALUE is allowed to take, which is what [`split`]
/// reserves for each pointer it does not know the length of yet: `LogObjectPointer` is
/// `@length(min: 1, max: 512)`, so no pointer this service may hand out is longer.
const MAX_POINTER_BYTES: usize = 512;

/// How many large log objects this store holds at once (see the module docs).
pub const MAX_OBJECTS: usize = 1_000;

/// How many bytes of large log objects it holds at once (see the module docs).
pub const MAX_STORED_BYTES: usize = 256 * 1_024 * 1_024;

/// The reference field that carries the pointer to the excess portion of the field at `path`:
/// `@ptr.` and that field's own selector, the format `GetLogObject` publishes — each segment of
/// the path named in brackets, so the field a reference stands for is read off its name whatever
/// the segment itself spells (`body` is `@ptr.$['body']`, and one attribute of a record is
/// `@ptr.$['attributes']['<key>']`).
#[must_use]
pub fn reference_field(path: &str) -> String {
    let selected: String = path
        .split('.')
        .map(|segment| format!("['{segment}']"))
        .collect();
    format!("{REFERENCE_FIELD_PREFIX}{selected}")
}

/// The large log objects this account holds, each under the pointer it was minted with.
#[derive(Debug, Default)]
pub struct Store {
    /// The objects, keyed by the id the pointer carries. A `BTreeMap` keyed by the minting
    /// sequence, so the OLDEST object is the first entry and eviction is a lookup rather than
    /// a scan.
    objects: BTreeMap<u64, String>,
    /// The bytes `objects` holds, so the byte ceiling is enforced without re-summing it.
    stored_bytes: usize,
    /// Monotonic counter behind the pointers this store mints, so no object ever takes an id
    /// an earlier one used — including after that earlier object has been evicted.
    next_seq: u64,
}

impl Store {
    /// Store `content` as one large log object and mint the pointer that addresses it,
    /// dropping the OLDEST objects to stay inside the store's ceilings (see the module docs).
    pub fn put(&mut self, content: String) -> String {
        let id = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        self.stored_bytes = self.stored_bytes.saturating_add(content.len());
        self.objects.insert(id, content);
        while self.objects.len() > MAX_OBJECTS || self.stored_bytes > MAX_STORED_BYTES {
            let Some(oldest) = self.objects.keys().next().copied() else {
                break;
            };
            // The object just stored is the newest, so it is evicted only when it alone is
            // past the byte ceiling — in which case nothing smaller would fit either.
            if let Some(dropped) = self.objects.remove(&oldest) {
                self.stored_bytes = self.stored_bytes.saturating_sub(dropped.len());
            }
        }
        pointer_for(id)
    }

    /// The object `pointer` addresses, or `None` for a pointer this store did not mint, one
    /// whose object it no longer holds, and one minted for something other than a large log
    /// object.
    #[must_use]
    pub fn get(&self, pointer: &str) -> Option<&str> {
        self.objects.get(&pointer_id(pointer)?).map(String::as_str)
    }
}

/// The pointer addressing the object held under `id`.
fn pointer_for(id: u64) -> String {
    let payload = ::serde_json::json!({ "kind": POINTER_KIND, "id": id });
    ::aws_smithy_types::base64::encode(
        ::serde_json::to_vec(&payload).expect("a log object pointer's payload serialises"),
    )
}

/// The object id `pointer` carries. `None` for anything else — a token that is not base64 at
/// all, and a payload that states another kind of pointer, such as the `@ptr` of a log RECORD
/// ([`super::insights::log_record_pointer`]).
fn pointer_id(pointer: &str) -> Option<u64> {
    let bytes = ::aws_smithy_types::base64::decode(pointer).ok()?;
    let payload: Value = ::serde_json::from_slice(&bytes).ok()?;
    if payload.get("kind")?.as_str()? != POINTER_KIND {
        return None;
    }
    payload.get("id")?.as_u64()
}

/// A record whose oversized fields have been moved out, and the excess portions to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split {
    /// The record as it is STORED: the oversized fields keeping what fits, and one reference
    /// field per moved field carrying an EMPTY pointer for the caller to fill in with the one
    /// it got back from [`Store::put`].
    pub document: Value,
    /// The excess portion of each moved field, with the path of the field it came from — in
    /// the order the reference fields were added, which is the order the caller stores them
    /// in.
    pub excesses: Vec<Excess>,
}

/// One field's excess portion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excess {
    /// The path of the field it came from, as its reference field names it
    /// ([`reference_field`]).
    pub path: String,
    /// The portion of that field's value the stored event does not carry.
    pub content: String,
}

/// Move the excess out of `document` so the record fits `limit` bytes, as the module docs
/// state the rule.
///
/// WHICH fields are moved: the record's own value and its attributes' values, which are the
/// fields a caller fills with content, taken WIDEST first — so the fewest fields are split and
/// a record whose size is one big field keeps every other field whole. A record already inside
/// the limit is returned untouched and owes no object, and so is one that cannot be brought
/// inside it by splitting at most [`MAX_SPLIT_FIELDS`] fields: such a record is a log event
/// larger than the service stores, which the ingestion refuses as one.
///
/// HOW MUCH each moved field keeps: what is left of the limit once the rest of the record, the
/// reference fields and the truncation markers are counted, shared equally between the moved
/// fields, cut at a character boundary. The budget counts [`MAX_POINTER_BYTES`] for every
/// reference field, because the pointers are minted after the split, so the stored record is
/// inside the limit whatever pointer the caller fills in.
///
/// WHAT IT COSTS is bounded by the record and not by what the record carries: the document is
/// serialised ONCE to measure it, the widest fields are selected in one pass holding at most
/// [`MAX_SPLIT_FIELDS`] of them, and the built record is measured again at most
/// [`MAX_BUDGET_PASSES`] times — so a record of many small attributes drives a constant number
/// of serialisations rather than one per attribute.
#[must_use]
pub fn split(document: &Value, limit: usize) -> Split {
    let untouched = Split {
        document: document.clone(),
        excesses: Vec::new(),
    };
    let serialised = document.to_string().len();
    if serialised <= limit {
        return untouched;
    }
    let Some(object) = document.as_object() else {
        return untouched;
    };
    // The fields that carry content, widest first and at most as many as a record is split at.
    let widest = widest_content_fields(object);
    if widest.is_empty() {
        return untouched;
    }
    // How many of them have to move, counted from the ONE measurement above: moving a field
    // frees what its value costs in the serialised record, and costs the reference field and
    // the marker that stand in for it. The reference fields are counted for the whole cap up
    // front, so the test gets easier with every field moved and the search terminates.
    let overhead = reserved(widest.len());
    let mut freed = 0usize;
    let mut moving = 0usize;
    for (_, cost) in &widest {
        freed = freed.saturating_add(*cost);
        moving += 1;
        if serialised.saturating_sub(freed).saturating_add(overhead) <= limit {
            break;
        }
    }
    // What is left of the limit for the values that move, shared between them. A record the
    // cap cannot bring inside the limit is left whole.
    let kept = serialised.saturating_sub(freed).saturating_add(overhead);
    if kept > limit {
        return untouched;
    }
    let mut budget = (limit - kept) / moving;
    // The kept prefix is measured as it is STORED: a character a JSON string escapes costs
    // more serialised than it does in bytes, so the built record is measured and the budget
    // halved until it fits — which it does by the test above once the budget reaches zero.
    for _ in 0..MAX_BUDGET_PASSES {
        let split = stored_record(object, &widest[..moving], budget);
        if split.document.to_string().len() <= limit {
            return split;
        }
        if budget == 0 {
            break;
        }
        budget /= 2;
    }
    // A record even the zero budget leaves over the ceiling — one whose reference fields alone
    // cost more than the limit has left — is left WHOLE, as the rule above states: the
    // ingestion then refuses it as the oversized log event it is, rather than storing a
    // "split" record that is still past the ceiling.
    untouched
}

/// `object` with each field of `moving` truncated to `budget` bytes, closed by the truncation
/// marker and followed by the reference field that stands for its excess — which the caller
/// fills in with the pointer the excess was stored under.
fn stored_record(
    object: &Map<String, Value>,
    moving: &[(String, usize)],
    budget: usize,
) -> Split {
    let kept_bytes = budget.saturating_sub(TRUNCATION_MARK.len());
    let mut stored = object.clone();
    let mut excesses = Vec::new();
    for (path, _) in moving {
        let value = field_at(object, path).unwrap_or_default().to_string();
        let at = floor_boundary(&value, kept_bytes);
        let (keep, excess) = value.split_at(at);
        set_field(&mut stored, path, &format!("{keep}{TRUNCATION_MARK}"));
        stored.insert(reference_field(path), Value::String(String::new()));
        excesses.push(Excess {
            path: path.clone(),
            content: excess.to_string(),
        });
    }
    Split {
        document: Value::Object(stored),
        excesses,
    }
}

/// How many fields one record is split at, at most.
///
/// A record is split at as few fields as it takes ([`split`]), and never at more than this:
/// what one request may drive has to be bounded by the SERVICE rather than by how many
/// attributes a caller wrote, so the work a split costs is bounded by a constant. A record the
/// widest this many fields cannot bring inside the ceiling is a log event larger than the
/// service stores, which the ingestion refuses as one.
pub const MAX_SPLIT_FIELDS: usize = 8;

/// How many times the built record is measured before the budget is taken to zero
/// ([`split`]): each pass halves the budget, so a handful of passes reaches it.
const MAX_BUDGET_PASSES: usize = 8;

/// How many bytes the reference fields of `moved` fields take at most: the member name of each
/// one plus the longest pointer that may fill it, the JSON punctuation around both, and the
/// marker the truncated field closes with.
fn reserved(moved: usize) -> usize {
    /// The quotes, the colon and the comma one member of a JSON object is written with.
    const MEMBER_PUNCTUATION_BYTES: usize = 6;
    /// The longest path a reference field may name, which bounds its member name.
    const MAX_PATH_BYTES: usize = 256;
    moved.saturating_mul(
        REFERENCE_FIELD_PREFIX.len()
            + MAX_PATH_BYTES
            + MAX_POINTER_BYTES
            + MEMBER_PUNCTUATION_BYTES
            + TRUNCATION_MARK.len(),
    )
}

/// The WIDEST fields of a stored record that carry CONTENT, widest first: the record's own
/// value, and the value of each of its attributes that is text, each with what its value costs
/// in the serialised record.
///
/// At most [`MAX_SPLIT_FIELDS`] of them, selected in ONE pass that holds no more than that
/// many, so a record carrying many attributes costs this one walk and nothing per attribute
/// beyond it.
///
/// A field whose value is not text carries no portion to move: the ceiling is reached by the
/// text a caller logs, and a number or a flag is a handful of bytes whatever it states.
fn widest_content_fields(object: &Map<String, Value>) -> Vec<(String, usize)> {
    let attributes = object
        .get(ATTRIBUTES_MEMBER)
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|attributes| {
            attributes
                .iter()
                .map(|(key, value)| (format!("{ATTRIBUTE_PATH_PREFIX}{key}"), value))
        });
    let body = object
        .get(BODY_PATH)
        .map(|value| (BODY_PATH.to_string(), value));
    let mut widest: Vec<(String, usize)> = Vec::with_capacity(MAX_SPLIT_FIELDS);
    for (path, value) in body.into_iter().chain(attributes) {
        let Some(text) = value.as_str() else {
            continue;
        };
        // What the value costs in the serialised record: its own bytes and the quotes around
        // them, which is what moving it frees.
        let cost = text.len().saturating_add(2);
        let at = widest
            .iter()
            .position(|(held, held_cost)| (*held_cost, held) < (cost, &path));
        match at {
            Some(at) => widest.insert(at, (path, cost)),
            None if widest.len() < MAX_SPLIT_FIELDS => widest.push((path, cost)),
            None => continue,
        }
        widest.truncate(MAX_SPLIT_FIELDS);
    }
    widest
}

/// The text the record holds at `path`, for a path [`widest_content_fields`] produced.
fn field_at<'a>(object: &'a Map<String, Value>, path: &str) -> Option<&'a str> {
    match path.strip_prefix(ATTRIBUTE_PATH_PREFIX) {
        Some(key) => object
            .get(ATTRIBUTES_MEMBER)
            .and_then(Value::as_object)
            .and_then(|attributes| attributes.get(key)),
        None => object.get(path),
    }
    .and_then(Value::as_str)
}

/// Set the field at `path` to `value`, for a path [`widest_content_fields`] produced: the
/// record's own value, or the value of one attribute named by its key.
fn set_field(object: &mut Map<String, Value>, path: &str, value: &str) {
    if path == BODY_PATH {
        object.insert(BODY_PATH.to_string(), Value::String(value.to_string()));
        return;
    }
    let Some(key) = path.strip_prefix(ATTRIBUTE_PATH_PREFIX) else {
        return;
    };
    if let Some(attributes) = object
        .get_mut(ATTRIBUTES_MEMBER)
        .and_then(Value::as_object_mut)
    {
        attributes.insert(key.to_string(), Value::String(value.to_string()));
    }
}

/// The largest index at or below `at` that is a character boundary of `text`, so a field is
/// never cut through the middle of a character. `text.len()` when `at` is past its end.
fn floor_boundary(text: &str, at: usize) -> usize {
    if at >= text.len() {
        return text.len();
    }
    let mut at = at;
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One stored record: a body, and the attributes stored beside it — the map
    /// [`super::super::open_telemetry::stored_record_document`] stores them as.
    fn record(body: &str, attributes: &[(&str, &str)]) -> Value {
        let mut document = Map::new();
        document.insert("body".to_string(), Value::String(body.to_string()));
        if !attributes.is_empty() {
            document.insert(
                "attributes".to_string(),
                Value::Object(
                    attributes
                        .iter()
                        .map(|(key, value)| {
                            ((*key).to_string(), Value::String((*value).to_string()))
                        })
                        .collect(),
                ),
            );
        }
        Value::Object(document)
    }

    /// RULE: a record inside the limit is stored whole and owes no object; one past it keeps
    /// what fits, owes the excess of the fields that moved, and carries a reference field for
    /// each.
    #[test]
    fn a_record_past_the_limit_keeps_what_fits() {
        let limit = 4_096;
        // (case, the record, how many fields move)
        let rows: Vec<(&str, Value, usize)> = vec![
            ("a small record", record("hello", &[("Host", "i-0")]), 0),
            (
                "a record at the limit",
                record(&"b".repeat(limit - 64), &[]),
                0,
            ),
            ("one oversized body", record(&"b".repeat(limit * 4), &[]), 1),
            (
                "one oversized attribute",
                record("hello", &[("big", &"a".repeat(limit * 4))]),
                1,
            ),
            (
                "two fields that together pass the limit",
                record(
                    &"b".repeat(limit),
                    &[("big", &"a".repeat(limit)), ("Host", "i-0")],
                ),
                2,
            ),
        ];
        for (case, document, moved) in rows {
            let split = split(&document, limit);
            assert_eq!(
                split.excesses.len(),
                moved,
                "case {case:?}: expected {moved} field(s) to move, got {:?}",
                split
                    .excesses
                    .iter()
                    .map(|excess| excess.path.as_str())
                    .collect::<Vec<&str>>()
            );
            let stored = split.document.to_string().len();
            assert!(
                stored <= limit,
                "case {case:?}: the stored record must fit {limit}, got {stored}"
            );
            if moved == 0 {
                assert_eq!(
                    split.document, document,
                    "case {case:?}: a record inside the limit is stored whole"
                );
                continue;
            }
            for excess in &split.excesses {
                let reference = split
                    .document
                    .get(reference_field(&excess.path))
                    .and_then(Value::as_str);
                assert_eq!(
                    reference,
                    Some(""),
                    "case {case:?}: expected a reference field for {:?}, got {reference:?}",
                    excess.path
                );
                assert!(
                    !excess.content.is_empty(),
                    "case {case:?}: the field at {:?} owes an excess portion",
                    excess.path
                );
            }
        }
    }

    /// RULE: the kept part and the excess are the whole field, in order — nothing of what a
    /// caller logged is lost, nothing is repeated, and the stored part says it was cut.
    #[test]
    fn the_kept_part_and_the_excess_are_the_whole_field() {
        let limit = 2_048;
        let body: String = ('a'..='z').cycle().take(limit * 3).collect();
        let split = split(&record(&body, &[]), limit);
        let kept = split
            .document
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let excess = &split
            .excesses
            .first()
            .expect("the body moved")
            .content;
        assert!(
            kept.ends_with(TRUNCATION_MARK),
            "case \"one oversized body\": the stored field says it was cut, got {:?}",
            &kept[kept.len().saturating_sub(32)..]
        );
        let stored = kept.strip_suffix(TRUNCATION_MARK).unwrap_or_default();
        assert_eq!(
            format!("{stored}{excess}"),
            body,
            "case \"one oversized body\": the kept part and the excess are the field"
        );
        assert!(
            !stored.is_empty(),
            "case \"one oversized body\": the stored event keeps the leading part"
        );
    }

    /// RULE: a pointer resolves to the object it was minted for, and nothing else resolves.
    #[test]
    fn a_pointer_resolves_only_to_the_object_it_was_minted_for() {
        let mut store = Store::default();
        let first = store.put("first".to_string());
        let second = store.put("second".to_string());
        for (case, pointer, expected) in [
            ("the first object", first.clone(), Some("first")),
            ("the second object", second.clone(), Some("second")),
            ("a token in no scheme", "not-a-pointer".to_string(), None),
            (
                "a pointer of another kind",
                super::super::insights::log_record_pointer("group", "stream", 1, 2),
                None,
            ),
            (
                "a pointer whose payload is not base64",
                "!!!".to_string(),
                None,
            ),
        ] {
            let resolved = store.get(&pointer);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
        assert_ne!(
            first, second,
            "case \"two objects\": each object takes a pointer of its own"
        );
        // Every pointer fits the member a caller presents it in (`LogObjectPointer`, 1..512).
        for (case, pointer) in [("the first", &first), ("the second", &second)] {
            assert!(
                (1..=MAX_POINTER_BYTES).contains(&pointer.len()),
                "case {case:?}: a pointer must fit the modelled bound, got {} bytes",
                pointer.len()
            );
        }
    }
}
