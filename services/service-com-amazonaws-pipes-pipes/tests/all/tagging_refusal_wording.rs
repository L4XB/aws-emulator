// SPDX-License-Identifier: CC0-1.0

//! How a refused TAG is WORDED on the wire, and which code carries it.
//!
//! The resource-tagging layer that fronts the ARN-addressed tagging operations refuses a
//! tag with its own error code (`BadRequestException`, which no operation of this model
//! declares), and the message it carries is not one shape for every rule. Three rules,
//! each tested here over a table rather than one request:
//!
//! * a value outside a bound the MODEL publishes (`TagKey`'s `@length(min: 1, max: 128)`,
//!   `TagValue`'s `@length(min: 0, max: 256)`) is refused with the request-validation
//!   report — the member the value arrived on, that member's value echoed, and both
//!   published bounds. WHICH LAYER worded that report decides both the member it NAMES and
//!   how it is CARRIED: the resource-tagging layer in front of the ARN-addressed tagging
//!   operations names its own members and passes its report on inside its own one-member
//!   `{"message": …}` document, with the apostrophes it quotes a value and a member name
//!   with escaped, while a report the SERVICE worded names the model's member and is the
//!   prose itself ([`the_tagging_layers_report_is_passed_on_in_its_document`] and
//!   [`the_services_own_report_is_the_sentence_alone`] own that rule);
//! * a rule the model expresses NOWHERE (the prefix AWS reserves for its own tags, the
//!   documented tag character set) has no validation report to pass on: the message is the
//!   fixed documented sentence itself, bare, interpolating nothing from the request;
//! * the two bounds of one `@length` can be owned by different layers, and then they
//!   answer different codes: a key named for removal that is past `TagKey`'s MAXIMUM is the
//!   tagging layer's `BadRequestException` carrying that report, while one that breaks
//!   its MINIMUM is the `ValidationException` the operation models, naming the member alone
//!   — because a `@httpQuery` value that arrived empty never became a parameter at all.
//!
//! The `ValidationException` this service MODELS for its own refusals words its message as a
//! JSON document, its own `ValidationErrorFields` array, which
//! [`the_modelled_validation_exception_keeps_its_document`] holds in place.
//!
//! Which tags a write accepts is `tests/all/tag_key_rules.rs`; the merge semantics are
//! `tests/all/pipe_tagging.rs`; how an unresolvable `resourceArn` is reported is
//! `tests/all/tagging_refusals.rs`. Every assertion here goes through
//! `MultiServiceRouter::dispatch`, and every refused call is checked to have changed
//! nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::pipe_lifecycle::{
    call_raw, create, describe, minimal_body, reply_of, router, Reply, REGION,
};
use crate::pipe_tagging::{
    assert_tags_agree, create_body, pipe_arn, tag, tag_http, tag_map, untag, untag_http,
    TAG_MUTATION_STATUS,
};
use crate::tag_key_rules::{
    elided, one_tag, shown, tags_of, CHARACTER_SET_SENTENCE, RESERVED_PREFIX_SENTENCE,
};

/// `TagKey`'s published bounds and `TagValue`'s. Source: the `TagKey` and `TagValue`
/// shapes of `smithy-model/com-amazonaws-pipes-pipes.json`.
const MAX_TAG_KEY_LEN: usize = 128;
const MIN_TAG_KEY_LEN: usize = 1;
const MAX_TAG_VALUE_LEN: usize = 256;
const MIN_TAG_VALUE_LEN: usize = 0;

/// The code the tagging layer refuses a broken tag rule with, and the code the operations
/// model for the refusals the service itself states.
const TAG_RULE_CODE: &str = "BadRequestException";
const MODELLED_CODE: &str = "ValidationException";

/// The member each write's request validation reports a refused tag at: the tagging layer
/// names the tags a `TagResource` merges `addedTags` and the keys an `UntagResource` removes
/// `removedTagKeys` — neither of them a member this model declares, which is what tells that
/// layer's report from the service's own — and a `CreatePipe` is reported at the member the
/// model does declare. A map VALUE outside its bound is found by the boundary validator,
/// which places a violation by its path alone and so knows the member only as the model
/// names it.
pub(crate) const ADDED_TAGS: &str = "addedTags";
/// See [`ADDED_TAGS`].
pub(crate) const REMOVED_TAG_KEYS: &str = "removedTagKeys";
/// See [`ADDED_TAGS`].
pub(crate) const MODEL_TAGS: &str = "tags";

/// Whether a report named at `member` is one the tagging LAYER worded: that layer reports a
/// refused tag at its own name for the member it arrived on, the service at the model's.
/// Which of them worded a report decides the member it NAMES and how that report is CARRIED
/// ([`the_tagging_layers_report_is_passed_on_in_its_document`]).
pub(crate) fn the_tagging_layer_words(member: &str) -> bool {
    [ADDED_TAGS, REMOVED_TAG_KEYS].contains(&member)
}

/// The member a refused `@httpQuery` value is named by: the model's member name as a
/// validation path spells it (`tagKeys` is `UntagResource`'s `@httpQuery("tagKeys")`),
/// which is not the name its request validation reports a tag's CONTENT at.
const REMOVED_TAG_KEYS_QUERY: &str = "tagKeys";

/// The most BYTES of a refused value a validation sentence echoes before eliding it.
const MAX_ECHOED_BYTES: usize = 256;

/// The one tag every fixture pipe below starts out carrying, so a refused call can be
/// shown to have removed nothing and added nothing.
pub(crate) fn stored() -> Value {
    json!({"keep": "value"})
}

/// Whether `message` is a JSON document a client parses, rather than a sentence: the
/// modelled `ValidationException`'s field list is one, a fixed documented tag sentence is
/// not — which is what this tells apart.
fn is_a_json_document(message: &str) -> bool {
    serde_json::from_str::<Value>(message).is_ok_and(|parsed| parsed.is_object())
}

/// The document the resource-tagging layer PASSES a report of its own ON in: the report as
/// the one `message` member of that layer's document, JSON-encoded, and then with every
/// apostrophe it quotes a value and a member name with escaped on top of that encoding — a
/// quoting JSON does not ask for, so a client undoes it before parsing the document.
///
/// Spelled out here rather than read from the service, so what these suites pin is what a
/// client sees. Source: the recorded refusals of an over-long tag key — the merged map's,
/// reported at [`ADDED_TAGS`], and a removed key's, reported at [`REMOVED_TAG_KEYS`] — and
/// the same layer's recorded document in front of the other services it fronts.
fn the_layers_document(report: &str) -> String {
    let encoded = Value::String(report.to_string()).to_string();
    format!("{{\"message\": {}}}", encoded.replace('\'', "\\'"))
}

/// The whole `message` a refusal whose report is named at `member` carries: the layer's own
/// document when that layer worded the report ([`the_tagging_layer_words`]), the report
/// itself when the service worded it.
pub(crate) fn carried_message(member: &str, report: &str) -> String {
    if the_tagging_layer_words(member) {
        return the_layers_document(report);
    }
    report.to_string()
}

/// The report a client recovers from `message`: for a report the LAYER worded, by undoing
/// that layer's apostrophe quoting and parsing the one document that leaves; for one the
/// service worded, the member itself, which is already the report.
pub(crate) fn report_of(case: &str, member: &str, message: &str) -> String {
    if !the_tagging_layer_words(member) {
        return message.to_string();
    }
    let undone = message.replace("\\'", "'");
    let parsed: Value = serde_json::from_str(&undone).unwrap_or_else(|error| {
        panic!("case {case:?}: the layer's message is its document once its quoting is undone, got {message:?}: {error}")
    });
    parsed
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the layer's document carries the report in its message member, got {message:?}")
        })
        .to_string()
}

/// Assert `message` carries `report` the way the layer that named `member` passes a report
/// on, and that a client gets the report back out of it: a report the layer worded travels
/// inside that layer's document and comes back by undoing its quoting and parsing it, and a
/// report the service worded is the prose itself, with nothing left to parse or un-escape.
pub(crate) fn assert_carries_report(case: &str, member: &str, message: &str, report: &str) {
    let expected = carried_message(member, report);
    assert_eq!(
        message, expected,
        "case {case:?}: expected the report {report:?} carried as {expected:?}, got {message:?}"
    );
    let recovered = report_of(case, member, message);
    assert_eq!(
        recovered, report,
        "case {case:?}: expected {report:?} back out of {message:?}, got {recovered:?}"
    );
    assert!(
        !is_a_json_document(&recovered) && recovered.contains(&format!("at '{member}'")),
        "case {case:?}: the report itself is prose quoting the member name plainly, \
         got {recovered:?}"
    );
}

/// Which published `@length` a row breaks, and the constraint class request validation
/// states it as: a bound on a map's KEYS, on a map's VALUES, or on a list's MEMBERS.
#[derive(Debug, Clone, Copy)]
enum Bound {
    MapKey,
    MapValue,
    ListMember,
}

impl Bound {
    /// The validation sentence for this bound, at `member`, echoing `shown` as the value
    /// of that member. The bounds come from the model, the echo from the request.
    fn sentence(self, member: &str, shown: &str) -> String {
        let (class, max, min) = match self {
            Self::MapKey => ("Map keys must satisfy", MAX_TAG_KEY_LEN, MIN_TAG_KEY_LEN),
            Self::MapValue => (
                "Map value must satisfy",
                MAX_TAG_VALUE_LEN,
                MIN_TAG_VALUE_LEN,
            ),
            Self::ListMember => ("Member must satisfy", MAX_TAG_KEY_LEN, MIN_TAG_KEY_LEN),
        };
        format!(
            "1 validation error detected: Value '{shown}' at '{member}' failed to satisfy \
             constraint: {class} constraint: [Member must have length less than or equal \
             to {max}, Member must have length greater than or equal to {min}]"
        )
    }
}

/// Which call carries one row's tags.
#[derive(Debug, Clone)]
pub(crate) enum Write {
    /// `TagResource` merging a map into a pipe that already exists.
    Merge(Value),
    /// `CreatePipe` carrying the same map as `Tags`.
    Create(Value),
    /// `UntagResource` naming keys for removal.
    Remove(Vec<String>),
}

/// Issue one row's write and read the reply. `Merge` and `Remove` address the pipe `name`,
/// which the caller has already created; `Create` is itself the call that would create it.
/// [`issue_http`] is this without the parse, so one place maps a write to its request path.
pub(crate) async fn issue(router: &MultiServiceRouter, name: &str, write: &Write) -> Reply {
    reply_of(issue_http(router, name, write).await)
}

/// The fixture one row needs: for every write but `Create`, a pipe carrying [`stored`].
pub(crate) async fn fixture(
    router: &MultiServiceRouter,
    name: &str,
    case: &str,
    write: &Write,
) {
    if matches!(write, Write::Create(_)) {
        return;
    }
    let created = create(router, name, create_body(Some(&stored()))).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the fixture pipe must be created, got {created:?}"
    );
}

/// Assert that the row's refused call left the store exactly as it was.
pub(crate) async fn assert_nothing_changed(
    router: &MultiServiceRouter,
    name: &str,
    case: &str,
    write: &Write,
) {
    if matches!(write, Write::Create(_)) {
        let described = describe(router, name).await;
        assert_eq!(
            (described.status, described.error_code.as_str()),
            (404, "NotFoundException"),
            "case {case:?}: a refused CreatePipe must store no pipe, got {described:?}"
        );
        return;
    }
    assert_tags_agree(router, case, name, &tag_map(&stored())).await;
}

/// RULE: a tag value outside a bound the model publishes is refused with 400
/// `BadRequestException` whose message carries the request-validation report — the member
/// the value arrived on, that member's value, and both published bounds — and nothing is
/// stored.
///
/// The rows span what the rule generalises over: which bound was broken (`TagKey`'s
/// maximum and its minimum, `TagValue`'s maximum), by how much (one character past, far
/// past), which collection carries it (a map's keys, a map's values, a list's members),
/// which write carries that collection (`TagResource`, `CreatePipe`, `UntagResource`), how
/// many tags travel beside the broken one, whether the value is ASCII or unicode (the
/// bound counts characters, the echo elides bytes), and whether the echoed value carries
/// characters a JSON string must escape. How the report is CARRIED — the tagging layer's own
/// document or the report alone — follows the member it names, which
/// [`the_tagging_layers_report_is_passed_on_in_its_document`] owns and
/// [`assert_carries_report`] applies to every row here.
#[tokio::test]
async fn a_bound_outside_the_model_is_refused_with_the_validation_sentence() {
    let router = router();

    let past_key = "k".repeat(MAX_TAG_KEY_LEN + 1);
    let far_past_key = "k".repeat(MAX_TAG_KEY_LEN + 72);
    let past_value = "v".repeat(MAX_TAG_VALUE_LEN + 1);
    // 129 characters, 258 bytes: `@length` counts CHARACTERS, so this is past the bound —
    // and past the bytes a list-element echo may carry, so that echo states a prefix cut
    // on a character boundary and the full byte count.
    let unicode_past_key = "é".repeat(MAX_TAG_KEY_LEN + 1);
    let unicode_echo = format!(
        "{}... [{} bytes]",
        "é".repeat(MAX_ECHOED_BYTES / "é".len()),
        unicode_past_key.len(),
    );
    // 130 characters of exactly the two a JSON string cannot hold literally. The length
    // rule is read before the character-set one, so this key is refused for its length and
    // its characters reach the echo — where the error body's own serializer, and nothing in
    // the sentence, is what quotes them.
    let quoting_past_key = "\\\"".repeat(MAX_TAG_KEY_LEN / 2 + 1);

    // (the case, the write, the member the refusal names, the bound it broke, the value
    // that member is echoed as).
    let rows: Vec<(&str, Write, &str, Bound, String)> = vec![
        (
            "merge-a-key-one-character-past-the-maximum",
            Write::Merge(one_tag(&past_key, "irrelevant")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&past_key, "irrelevant")]),
        ),
        (
            "merge-a-key-far-past-the-maximum",
            Write::Merge(one_tag(&far_past_key, "v")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&far_past_key, "v")]),
        ),
        (
            "merge-an-empty-key-breaking-the-minimum",
            Write::Merge(one_tag("", "prod")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[("", "prod")]),
        ),
        (
            // What the sentence echoes is the whole MEMBER, not only the entry that broke
            // the bound.
            "merge-a-broken-key-beside-two-legal-tags",
            Write::Merge(tags_of(vec![
                ("env".to_string(), "prod".to_string()),
                (past_key.clone(), "x".to_string()),
                ("team".to_string(), "core".to_string()),
            ])),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[("env", "prod"), (&past_key, "x"), ("team", "core")]),
        ),
        (
            "merge-a-unicode-key-past-the-maximum",
            Write::Merge(one_tag(&unicode_past_key, "prod")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&unicode_past_key, "prod")]),
        ),
        (
            "merge-a-key-of-characters-the-error-body-must-quote",
            Write::Merge(one_tag(&quoting_past_key, "irrelevant")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&quoting_past_key, "irrelevant")]),
        ),
        (
            "merge-a-value-past-its-maximum",
            Write::Merge(one_tag("env", &past_value)),
            MODEL_TAGS,
            Bound::MapValue,
            shown(&[("env", &elided(&past_value))]),
        ),
        (
            "create-a-key-past-the-maximum",
            Write::Create(one_tag(&past_key, "irrelevant")),
            MODEL_TAGS,
            Bound::MapKey,
            shown(&[(&past_key, "irrelevant")]),
        ),
        (
            "create-a-value-past-its-maximum",
            Write::Create(one_tag("env", &past_value)),
            MODEL_TAGS,
            Bound::MapValue,
            shown(&[("env", &elided(&past_value))]),
        ),
        (
            "remove-a-key-one-character-past-the-maximum",
            Write::Remove(vec![past_key.clone()]),
            REMOVED_TAG_KEYS,
            Bound::ListMember,
            format!("[{past_key}]"),
        ),
        (
            "remove-a-key-far-past-the-maximum",
            Write::Remove(vec![far_past_key.clone()]),
            REMOVED_TAG_KEYS,
            Bound::ListMember,
            format!("[{far_past_key}]"),
        ),
        (
            "remove-a-broken-key-beside-a-stored-one",
            Write::Remove(vec!["keep".to_string(), past_key.clone()]),
            REMOVED_TAG_KEYS,
            Bound::ListMember,
            format!("[{past_key}]"),
        ),
        (
            "remove-a-unicode-key-past-the-maximum",
            Write::Remove(vec![unicode_past_key.clone()]),
            REMOVED_TAG_KEYS,
            Bound::ListMember,
            format!("[{unicode_echo}]"),
        ),
    ];

    for (index, (case, write, member, bound, echoed)) in rows.into_iter().enumerate() {
        let name = format!("tagdoc{index}");
        fixture(&router, &name, case, &write).await;

        let reply = issue(&router, &name, &write).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, TAG_RULE_CODE),
            "case {case:?}: expected 400 {TAG_RULE_CODE}, got {reply:?}"
        );

        // The report is the one request validation states, carried the way the layer that
        // worded it passes a report on.
        assert_carries_report(
            case,
            member,
            &reply.message(),
            &bound.sentence(member, &echoed),
        );

        assert_nothing_changed(&router, &name, case, &write).await;
    }
}

/// RULE, pinned ONCE with nothing shared with the code that builds it: the whole message a
/// refused tag carries, spelled out literally — the layer's document, the count, the echoed
/// value, the member and both bounds, and not one character more — so an error in the
/// wording, in the framing or in the escaping cannot be mirrored in the expectation that
/// checks it.
///
/// Three rows, because the framing is what they pin: the map a `TagResource` merges, the key
/// list an `UntagResource` names (whose clause and member differ), and a key carrying the
/// characters a JSON string cannot hold literally — the one input that tells the error BODY's
/// own escaping apart from the layer's quoting inside the member. The lengths and the
/// filler are these rows' examples; the tables above are what span the class.
#[tokio::test]
async fn the_bytes_of_one_refusal_are_spelled_out_whole() {
    let router = router();
    let name = "tagbytes";
    let created = create(&router, name, create_body(Some(&stored()))).await;
    assert_eq!(
        created.status, 200,
        "the fixture pipe must be created, got {created:?}"
    );

    let key = "k".repeat(MAX_TAG_KEY_LEN + 1);
    let reply = tag(&router, &pipe_arn(name), &one_tag(&key, "irrelevant")).await;
    assert_eq!(
        (reply.status, reply.error_code.as_str()),
        (400, TAG_RULE_CODE),
        "an over-long key must be refused with 400 {TAG_RULE_CODE}, got {reply:?}"
    );
    assert_eq!(
        reply.message(),
        format!(
            "{{\"message\": \"1 validation error detected: Value \\'{{{key}=irrelevant}}\\' \
             at \\'addedTags\\' failed to satisfy constraint: Map keys must satisfy \
             constraint: [Member must have length less than or equal to 128, Member must \
             have length greater than or equal to 1]\"}}"
        ),
        "the refusal's bytes must be the layer's document carrying the validation sentence, \
         got {reply:?}"
    );

    // The removal leg, spelled out the same way: the same document, the list form of the
    // echoed value, the layer's own member for the keys being removed, and the Member clause.
    let removal = untag(&router, &pipe_arn(name), &[key.as_str()]).await;
    assert_eq!(
        (removal.status, removal.error_code.as_str()),
        (400, TAG_RULE_CODE),
        "an over-long key named for removal must be refused with 400 {TAG_RULE_CODE}, \
         got {removal:?}"
    );
    assert_eq!(
        removal.message(),
        format!(
            "{{\"message\": \"1 validation error detected: Value \\'[{key}]\\' at \
             \\'removedTagKeys\\' failed to satisfy constraint: Member must satisfy \
             constraint: [Member must have length less than or equal to 128, Member must \
             have length greater than or equal to 1]\"}}"
        ),
        "the removal refusal's bytes must be the layer's document carrying the validation \
         sentence, got {removal:?}"
    );

    // A key of 129 characters ending in the three characters this wording has to survive: a
    // quote and a backslash, which the error body escapes on its own, and an apostrophe,
    // which is also what the sentence quotes a value and a member name with. The length rule
    // is read before the character-set one, so the key is refused for its length and reaches
    // the echoed value as sent.
    let filler = "k".repeat(MAX_TAG_KEY_LEN - 2);
    let quoting_key = format!("{filler}\"\\'");
    let quoting = tag(&router, &pipe_arn(name), &one_tag(&quoting_key, "v")).await;
    assert_eq!(
        (quoting.status, quoting.error_code.as_str()),
        (400, TAG_RULE_CODE),
        "an over-long key of those characters must be refused with 400 {TAG_RULE_CODE}, \
         got {quoting:?}"
    );
    // The body's own escaping is undone by the one parse a client makes, and the layer's
    // quoting by the undo that precedes parsing its document — so the key comes back exactly
    // as sent.
    assert_carries_report(
        "a-key-of-the-characters-both-escape",
        ADDED_TAGS,
        &quoting.message(),
        &format!(
            "1 validation error detected: Value '{{{quoting_key}=v}}' at 'addedTags' failed \
             to satisfy constraint: Map keys must satisfy constraint: [Member must have \
             length less than or equal to 128, Member must have length greater than or equal \
             to 1]"
        ),
    );

    assert_tags_agree(&router, "nothing-stored", name, &tag_map(&stored())).await;
}

/// RULE: the message of EVERY constraint-validation refusal of the tagging surface carries
/// the validation report — whichever member the value arrived on and whichever collection's
/// bound it broke.
///
/// The rows span each validated tag member of the surface: the map a `TagResource` merges
/// (its keys), the map a `CreatePipe` carries (its values), and the key list an
/// `UntagResource` names (its members). What they add to the table above is that the report
/// is READ clause by clause — its opening, the member and the constraint class it names, and
/// the bounds it ends in — rather than compared to one built the way the service builds it,
/// out of the message the way a client gets the report out of it ([`report_of`]).
#[tokio::test]
async fn every_constraint_validated_tag_member_carries_the_validation_sentence() {
    let router = router();

    let past_key = "k".repeat(MAX_TAG_KEY_LEN + 1);
    let past_value = "v".repeat(MAX_TAG_VALUE_LEN + 1);
    let key_bounds = format!(
        "[Member must have length less than or equal to {MAX_TAG_KEY_LEN}, \
         Member must have length greater than or equal to {MIN_TAG_KEY_LEN}]"
    );

    // (the case, the write, the member the carried sentence must name, the constraint class
    // it must state, the bracketed bounds it must list).
    let rows: Vec<(&str, Write, &str, &str, String)> = vec![
        (
            "merge-a-key-past-its-bound",
            Write::Merge(one_tag(&past_key, "irrelevant")),
            ADDED_TAGS,
            "Map keys must satisfy constraint:",
            key_bounds.clone(),
        ),
        (
            "create-with-a-value-past-its-bound",
            Write::Create(one_tag("env", &past_value)),
            MODEL_TAGS,
            "Map value must satisfy constraint:",
            format!(
                "[Member must have length less than or equal to {MAX_TAG_VALUE_LEN}, \
                 Member must have length greater than or equal to {MIN_TAG_VALUE_LEN}]"
            ),
        ),
        (
            "remove-a-key-past-its-bound",
            Write::Remove(vec![past_key.clone()]),
            REMOVED_TAG_KEYS,
            "Member must satisfy constraint:",
            key_bounds.clone(),
        ),
    ];

    for (index, (case, write, member, class, bounds)) in rows.into_iter().enumerate() {
        let name = format!("tagenvelope{index}");
        fixture(&router, &name, case, &write).await;

        let reply = issue(&router, &name, &write).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, TAG_RULE_CODE),
            "case {case:?}: expected 400 {TAG_RULE_CODE}, got {reply:?}"
        );
        let carried = report_of(case, member, &reply.message());
        assert!(
            carried.starts_with("1 validation error detected: Value '"),
            "case {case:?}: expected the validation sentence, got {carried:?}"
        );
        assert!(
            carried.contains(&format!("' at '{member}' failed to satisfy constraint: {class} ")),
            "case {case:?}: expected the sentence to name {member:?} and state {class:?}, \
             got {carried:?}"
        );
        assert!(
            carried.ends_with(&bounds),
            "case {case:?}: expected the sentence to end in the bounds {bounds:?}, got \
             {carried:?}"
        );

        assert_nothing_changed(&router, &name, case, &write).await;
    }
}

/// RULE: a tag rule the model expresses nowhere — the reserved key prefix, the documented
/// character set — is refused with the FIXED documented sentence itself: no validation
/// envelope and nothing of the request interpolated into it.
///
/// The rows span both unmodelled rules, the reserved prefix in every casing (it is matched
/// case-insensitively) and alone, a broken tag beside a legal one, and both writes that
/// install tags, so neither the casing nor the write nor the key changes the sentence.
#[tokio::test]
async fn an_unmodelled_tag_rule_is_refused_with_its_fixed_sentence() {
    let router = router();

    // (the case, the write, the fixed sentence, the text of the request that must NOT
    // appear in it).
    let rows: Vec<(&str, Write, &str, &str)> = vec![
        (
            "merge-the-reserved-prefix-lower-case",
            Write::Merge(one_tag("aws:cloudformation:stack-name", "demo")),
            RESERVED_PREFIX_SENTENCE,
            "cloudformation",
        ),
        (
            "merge-the-reserved-prefix-upper-case",
            Write::Merge(one_tag("AWS:createdBy", "demo")),
            RESERVED_PREFIX_SENTENCE,
            "createdBy",
        ),
        (
            "merge-the-reserved-prefix-mixed-case",
            Write::Merge(one_tag("Aws:Owner", "demo")),
            RESERVED_PREFIX_SENTENCE,
            "Owner",
        ),
        (
            "merge-the-reserved-prefix-alone",
            Write::Merge(one_tag("aws:", "demo")),
            RESERVED_PREFIX_SENTENCE,
            "demo",
        ),
        (
            "merge-the-reserved-prefix-beside-a-legal-tag",
            Write::Merge(tags_of(vec![
                ("env".to_string(), "prod".to_string()),
                ("aws:owner".to_string(), "demo".to_string()),
            ])),
            RESERVED_PREFIX_SENTENCE,
            "owner",
        ),
        (
            "create-the-reserved-prefix",
            Write::Create(one_tag("aws:owner", "demo")),
            RESERVED_PREFIX_SENTENCE,
            "owner",
        ),
        (
            "merge-a-key-outside-the-character-set",
            Write::Merge(one_tag("env#1", "prod")),
            CHARACTER_SET_SENTENCE,
            "env#1",
        ),
        (
            "merge-a-value-outside-the-character-set",
            Write::Merge(one_tag("sticker", "🚀")),
            CHARACTER_SET_SENTENCE,
            "sticker",
        ),
        (
            "create-a-value-outside-the-character-set",
            Write::Create(one_tag("sticker", "🚀")),
            CHARACTER_SET_SENTENCE,
            "sticker",
        ),
    ];

    for (index, (case, write, sentence, withheld)) in rows.into_iter().enumerate() {
        let name = format!("tagfixed{index}");
        fixture(&router, &name, case, &write).await;

        let reply = issue(&router, &name, &write).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, TAG_RULE_CODE),
            "case {case:?}: expected 400 {TAG_RULE_CODE}, got {reply:?}"
        );
        assert_eq!(
            reply.message(),
            sentence,
            "case {case:?}: expected the fixed documented sentence, got {reply:?}"
        );
        assert!(
            !is_a_json_document(&reply.message()),
            "case {case:?}: an unmodelled rule's sentence is the message itself, got {:?}",
            reply.message()
        );
        assert!(
            !reply.message().contains(withheld),
            "case {case:?}: the sentence must echo nothing of the request, but it carries \
             {withheld:?}: {:?}",
            reply.message()
        );

        assert_nothing_changed(&router, &name, case, &write).await;
    }
}

/// One row of [`the_two_tag_key_bounds_are_answered_by_different_codes_on_removal`]: the
/// case, the keys the call names, and the error code and message it must be answered with
/// — `None` when every key is inside the bound and the call is accepted.
type RemovalRow = (&'static str, Vec<String>, Option<(&'static str, String)>);

/// RULE: the two bounds of `TagKey` are not answered by one layer when a key travels as a
/// `@httpQuery` list: a key past the MAXIMUM is the tagging layer's `BadRequestException`
/// carrying the validation report, while a key breaking the MINIMUM never arrived as a
/// parameter at all and is the `ValidationException` the operation models, naming the
/// member alone — so an SDK branching on the error code is told which it was.
///
/// The rows sit inside the bound, on it, and past it from both ends, with the offending key
/// alone and beside a key the pipe does carry.
#[tokio::test]
async fn the_two_tag_key_bounds_are_answered_by_different_codes_on_removal() {
    let router = router();
    let name = "tagkeybounds";
    let created = create(&router, name, create_body(Some(&stored()))).await;
    assert_eq!(
        created.status, 200,
        "the fixture pipe must be created, got {created:?}"
    );

    let at_maximum = "k".repeat(MAX_TAG_KEY_LEN);
    let past_maximum = "k".repeat(MAX_TAG_KEY_LEN + 1);
    let at_minimum = "k".repeat(MIN_TAG_KEY_LEN);

    // (the case, the keys the call names, what it must be answered with — `None` when the
    // keys are inside the bound and the call is accepted).
    let rows: Vec<RemovalRow> = vec![
        ("a-key-at-the-minimum", vec![at_minimum], None),
        ("a-key-at-the-maximum", vec![at_maximum], None),
        (
            "a-key-one-character-past-the-maximum",
            vec![past_maximum.clone()],
            Some((
                TAG_RULE_CODE,
                carried_message(
                    REMOVED_TAG_KEYS,
                    &Bound::ListMember
                        .sentence(REMOVED_TAG_KEYS, &format!("[{past_maximum}]")),
                ),
            )),
        ),
        (
            "an-empty-key-breaking-the-minimum",
            vec![String::new()],
            Some((MODELLED_CODE, format!("[{REMOVED_TAG_KEYS_QUERY}]"))),
        ),
        (
            "an-empty-key-beside-a-stored-one",
            vec!["keep".to_string(), String::new()],
            Some((MODELLED_CODE, format!("[{REMOVED_TAG_KEYS_QUERY}]"))),
        ),
    ];

    for (case, keys, expected) in rows {
        let borrowed: Vec<&str> = keys.iter().map(String::as_str).collect();
        let reply = untag(&router, &pipe_arn(name), &borrowed).await;
        match &expected {
            None => assert_eq!(
                reply.status, TAG_MUTATION_STATUS,
                "case {case:?}: a key inside the bound must be accepted, got {reply:?}"
            ),
            Some((code, message)) => {
                assert_eq!(
                    (reply.status, reply.error_code.as_str()),
                    (400, *code),
                    "case {case:?}: expected 400 {code}, got {reply:?}"
                );
                assert_eq!(
                    reply.message(),
                    *message,
                    "case {case:?}: expected the message that code carries, got {reply:?}"
                );
            }
        }

        // Accepted or refused, no row names a key the pipe carries — except the row that
        // pairs one with an empty key, which removes nothing because the call is refused.
        assert_tags_agree(&router, case, name, &tag_map(&stored())).await;
    }
}

/// The source and target every fixture pipe of the test below is created with, neither of
/// which is what any of its rows gets wrong.
const SOURCE: &str = "arn:aws:sqs:us-west-2:000000000000:orders";
const TARGET: &str = "arn:aws:lambda:us-west-2:000000000000:function:handler";

/// RULE, the other side of the one above: the `ValidationException` this service MODELS for
/// its own refusals words its message as this service's `ValidationErrorFields`
/// document, which is its own document and not the one the tagging layer passes a report on
/// in, so a client that parses that document keeps getting one.
///
/// The rows differ along what the refusal is about (a filter pattern the service cannot
/// read, in two forms, and a pipe name outside its modelled pattern) and therefore along
/// which field the document names, so what they pin is the SHAPE of the modelled message
/// rather than one field's wording — which `tests/all/pipe_configuration_rules.rs` and
/// `tests/all/front_door_refusals.rs` pin in full.
#[tokio::test]
async fn the_modelled_validation_exception_keeps_its_document() {
    // (the case, the pipe name the call addresses, the `SourceParameters` it carries, the
    // field the document must name).
    let rows: Vec<(&str, &str, Option<Value>, &str)> = vec![
        (
            "a-pattern-that-is-not-json-at-all",
            "modelleddoc0",
            Some(json!({"FilterCriteria": {"Filters": [{"Pattern": "nope"}]}})),
            "Pattern",
        ),
        (
            "a-pattern-that-is-a-truncated-document",
            "modelleddoc1",
            Some(json!({"FilterCriteria": {"Filters": [{"Pattern": "{\"body\": "}]}})),
            "Pattern",
        ),
        (
            "a-pipe-name-outside-its-pattern",
            "bad@name",
            None,
            "PipeName",
        ),
    ];

    for (case, name, source_parameters, field) in rows {
        let router = router();
        let mut body = minimal_body(SOURCE, TARGET);
        if let Some(parameters) = source_parameters {
            body.as_object_mut()
                .expect("the CreatePipe body is an object")
                .insert("SourceParameters".to_string(), parameters);
        }

        let reply = create(&router, name, body).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, MODELLED_CODE),
            "case {case:?}: expected 400 {MODELLED_CODE}, got {reply:?}"
        );

        let message = reply.message();
        assert!(
            is_a_json_document(&message),
            "case {case:?}: the modelled exception's message stays a JSON document, \
             got {message:?}"
        );
        let reported: Value = serde_json::from_str(&message).unwrap_or(Value::Null);
        assert_eq!(
            reported
                .get("ValidationErrorFields")
                .and_then(Value::as_array)
                .and_then(|entries| entries.first())
                .and_then(|entry| entry.get("Name"))
                .and_then(Value::as_str),
            Some(field),
            "case {case:?}: the document must name the refused field {field}, \
             got {message:?}"
        );
    }
}

/// The WHOLE response one row's write answered with, so the assertions below can read the
/// error BODY the protocol wrote and not only the members a parse recovers.
///
/// Each arm is the request path the suites here already use: `tag_http` and `untag_http` are
/// what `tag` and `untag` parse, and a `CreatePipe` goes through `call_raw` — which `create`
/// is itself built on — so no row builds a second request path of its own.
async fn issue_http(
    router: &MultiServiceRouter,
    name: &str,
    write: &Write,
) -> http::Response<bytes::Bytes> {
    match write {
        Write::Merge(tags) => tag_http(router, &pipe_arn(name), tags).await,
        Write::Create(tags) => {
            call_raw(
                router,
                "POST",
                &format!("/v1/pipes/{name}"),
                Some(create_body(Some(tags))),
                REGION,
            )
            .await
        }
        Write::Remove(keys) => {
            let borrowed: Vec<&str> = keys.iter().map(String::as_str).collect();
            untag_http(router, &pipe_arn(name), &borrowed).await
        }
    }
}

/// RULE: the report is the whole VALUE of the refusal's `message` member, as the layer that
/// worded it hands it on, and the error body the protocol writes frames that member ONCE — so
/// a client that parses the body reads the member whole, and the escaping in the body is the
/// serializer's own.
///
/// Read off the response BYTES, which is where a framing of the PROTOCOL's would show twice:
/// the body is parsed and its `message` member compared to what the layer that worded the
/// report handed on. The rows span which write carries the broken value (`TagResource`,
/// `UntagResource`, `CreatePipe`), which collection's bound it broke (a map's keys, a list's
/// members, a map's values), and whether the echoed value carries characters a JSON string
/// cannot hold literally — which the body escapes on its own, so the member survives the
/// parse.
#[tokio::test]
async fn the_report_is_the_message_member_and_the_body_frames_it_once() {
    let router = router();

    let past_key = "k".repeat(MAX_TAG_KEY_LEN + 1);
    let past_value = "v".repeat(MAX_TAG_VALUE_LEN + 1);
    // 130 characters of exactly the two a JSON string cannot hold literally. The length
    // rule is read before the character-set one, so this key is refused for its length and
    // reaches the echo as sent.
    let quoting_key = "\\\"".repeat(MAX_TAG_KEY_LEN / 2 + 1);

    // (the case, the write, the member the sentence names, the bound it broke, the value
    // that member is echoed as).
    let rows: Vec<(&str, Write, &str, Bound, String)> = vec![
        (
            "merge-a-key-past-its-bound",
            Write::Merge(one_tag(&past_key, "irrelevant")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&past_key, "irrelevant")]),
        ),
        (
            "merge-a-key-of-characters-a-json-string-must-escape",
            Write::Merge(one_tag(&quoting_key, "irrelevant")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&quoting_key, "irrelevant")]),
        ),
        (
            "remove-a-key-past-its-bound",
            Write::Remove(vec![past_key.clone()]),
            REMOVED_TAG_KEYS,
            Bound::ListMember,
            format!("[{past_key}]"),
        ),
        (
            "create-with-a-key-past-its-bound",
            Write::Create(one_tag(&past_key, "irrelevant")),
            MODEL_TAGS,
            Bound::MapKey,
            shown(&[(&past_key, "irrelevant")]),
        ),
        (
            "create-with-a-value-past-its-bound",
            Write::Create(one_tag("env", &past_value)),
            MODEL_TAGS,
            Bound::MapValue,
            shown(&[("env", &elided(&past_value))]),
        ),
    ];

    for (index, (case, write, member, bound, echoed)) in rows.into_iter().enumerate() {
        let name = format!("tagmember{index}");
        fixture(&router, &name, case, &write).await;

        let response = issue_http(&router, &name, &write).await;
        let body = String::from_utf8(response.body().to_vec())
            .unwrap_or_else(|error| panic!("case {case:?}: the error body is text: {error}"));
        let reply = reply_of(response);
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, TAG_RULE_CODE),
            "case {case:?}: expected 400 {TAG_RULE_CODE}, got {reply:?}"
        );

        let report = bound.sentence(member, &echoed);
        let expected = carried_message(member, &report);
        let framed: Value = serde_json::from_str(&body)
            .unwrap_or_else(|error| panic!("case {case:?}: the error body is JSON: {error}"));
        let carried = framed
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the body frames a message member, got {body:?}")
            });
        assert_eq!(
            carried, expected,
            "case {case:?}: expected the body's message member to carry the report \
             {expected:?}, got {body:?}"
        );
        // The protocol's frame is written ONCE around that member: the member carries what
        // the layer that worded the report handed on, so one parse of the body hands a client
        // that whole value.
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected the parsed message to be {expected:?}, got {body:?}"
        );
        // And the report that comes back out of it quotes the member name with plain
        // apostrophes: the escaping the body needed is the serializer's own and the parse has
        // undone it.
        let recovered = report_of(case, member, carried);
        assert!(
            recovered.contains(&format!("'{member}'")) && !recovered.contains("\\'"),
            "case {case:?}: expected plain apostrophes around {member:?}, got {recovered:?}"
        );
        assert_eq!(
            recovered, report,
            "case {case:?}: expected the report {report:?} out of the member, got {body:?}"
        );

        assert_nothing_changed(&router, &name, case, &write).await;
    }
}

/// RULE: a constraint-validation refusal of the tagging surface reports the whole
/// request-validation report in its `message` member — as the layer that worded it hands it
/// on — and the report that comes back out of it quotes a value and a member name with plain
/// apostrophes, so a client matching or logging it reads the diagnosis.
///
/// The rows span what the rule generalises over: which write carries the broken tag
/// (`TagResource`, `UntagResource`, `CreatePipe`), which collection's bound it broke (a map's
/// keys, a map's values, a list's members), how far past the bound the value is, and whether
/// the echoed value carries characters a JSON string cannot hold literally (a quote, a
/// backslash, a control character) or characters outside ASCII — none of which may change
/// which framing the report arrives in.
#[tokio::test]
async fn a_constraint_refusal_carries_the_report_its_layer_words() {
    let router = router();

    let past_key = "k".repeat(MAX_TAG_KEY_LEN + 1);
    let far_past_key = "k".repeat(MAX_TAG_KEY_LEN * 2);
    let past_value = "v".repeat(MAX_TAG_VALUE_LEN + 1);
    let unicode_past_key = "é".repeat(MAX_TAG_KEY_LEN + 1);
    // 130 characters of exactly the two a JSON string cannot hold literally, and as many of
    // a control character and a quote: the length rule is read before the character-set one,
    // so each key is refused for its length and reaches the echo as sent.
    let quoting_key = "\\\"".repeat(MAX_TAG_KEY_LEN / 2 + 1);
    let control_key = "\n\"".repeat(MAX_TAG_KEY_LEN / 2 + 1);

    // (the case, the write, the member the report names, the bound it broke, the value that
    // member is echoed as).
    let rows: Vec<(&str, Write, &str, Bound, String)> = vec![
        (
            "merge-a-key-one-character-past-the-maximum",
            Write::Merge(one_tag(&past_key, "irrelevant")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&past_key, "irrelevant")]),
        ),
        (
            "merge-a-key-far-past-the-maximum",
            Write::Merge(one_tag(&far_past_key, "v")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&far_past_key, "v")]),
        ),
        (
            "merge-a-key-of-characters-a-json-string-must-escape",
            Write::Merge(one_tag(&quoting_key, "irrelevant")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&quoting_key, "irrelevant")]),
        ),
        (
            "merge-a-key-carrying-a-control-character",
            Write::Merge(one_tag(&control_key, "irrelevant")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&control_key, "irrelevant")]),
        ),
        (
            "merge-a-unicode-key-past-the-maximum",
            Write::Merge(one_tag(&unicode_past_key, "prod")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&unicode_past_key, "prod")]),
        ),
        (
            "merge-a-value-past-its-maximum",
            Write::Merge(one_tag("env", &past_value)),
            MODEL_TAGS,
            Bound::MapValue,
            shown(&[("env", &elided(&past_value))]),
        ),
        (
            "remove-a-key-one-character-past-the-maximum",
            Write::Remove(vec![past_key.clone()]),
            REMOVED_TAG_KEYS,
            Bound::ListMember,
            format!("[{past_key}]"),
        ),
        (
            "remove-a-key-of-characters-a-json-string-must-escape",
            Write::Remove(vec![quoting_key.clone()]),
            REMOVED_TAG_KEYS,
            Bound::ListMember,
            format!("[{quoting_key}]"),
        ),
        (
            "create-with-a-key-past-the-maximum",
            Write::Create(one_tag(&past_key, "irrelevant")),
            MODEL_TAGS,
            Bound::MapKey,
            shown(&[(&past_key, "irrelevant")]),
        ),
        (
            "create-with-a-value-past-its-maximum",
            Write::Create(one_tag("env", &past_value)),
            MODEL_TAGS,
            Bound::MapValue,
            shown(&[("env", &elided(&past_value))]),
        ),
    ];

    for (index, (case, write, member, bound, echoed)) in rows.into_iter().enumerate() {
        let name = format!("tagparse{index}");
        fixture(&router, &name, case, &write).await;

        let reply = issue(&router, &name, &write).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, TAG_RULE_CODE),
            "case {case:?}: expected 400 {TAG_RULE_CODE}, got {reply:?}"
        );

        let message = reply.message();
        let report = bound.sentence(member, &echoed);
        // The whole message is the report as its layer hands it on, whatever characters the
        // echoed value carried, and the report comes back out of it quoting a value and a
        // member name plainly — which is what a client matching or logging it reads.
        assert_carries_report(case, member, &message, &report);
        assert!(
            report.contains(&format!("at '{member}'")),
            "case {case:?}: expected the report to name {member:?}, got {report:?}"
        );

        assert_nothing_changed(&router, &name, case, &write).await;
    }
}

/// RULE: ONE parse of the error body hands a client the whole `message` member — the body is
/// the `{"message": …}` document the protocol writes, and that member carries the report as
/// the layer that worded it handed it on, so nothing of the BODY's own framing is left to
/// un-escape.
///
/// The counterpart of the suites above, read from the CLIENT's side: each row parses the
/// response bytes exactly once, as an SDK does, and judges what that parse produced. The rows
/// span which write carries the refused value (`TagResource`, `UntagResource`, `CreatePipe`),
/// which published `@length` it breaks (`TagKey`'s maximum, `TagValue`'s maximum), which
/// collection carries it (a map's keys, a map's values, a list's members), which member the
/// report names (`addedTags`, `removedTagKeys`, `tags`), and whether the echoed value carries
/// characters a JSON string cannot hold literally — the one input the BODY's framing applied
/// twice would escape twice, so a row carrying them is what tells one framing from two.
#[tokio::test]
async fn one_parse_of_the_error_body_yields_the_whole_report() {
    let router = router();

    let past_key = "k".repeat(MAX_TAG_KEY_LEN + 1);
    let far_past_key = "k".repeat(MAX_TAG_KEY_LEN + 72);
    let past_value = "v".repeat(MAX_TAG_VALUE_LEN + 1);
    // 130 characters of exactly the two a JSON string cannot hold literally: the length rule
    // is read before the character-set one, so this key is refused for its length and its
    // characters reach the echoed value.
    let quoting_key = "\\\"".repeat(MAX_TAG_KEY_LEN / 2 + 1);

    // (the case, the write, the member the report names, the bound it broke, the value that
    // member is echoed as).
    let rows: Vec<(&str, Write, &str, Bound, String)> = vec![
        (
            "merge-a-key-one-character-past-its-maximum",
            Write::Merge(one_tag(&past_key, "irrelevant")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&past_key, "irrelevant")]),
        ),
        (
            "merge-a-key-far-past-its-maximum",
            Write::Merge(one_tag(&far_past_key, "irrelevant")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&far_past_key, "irrelevant")]),
        ),
        (
            "merge-a-key-of-characters-a-json-string-must-escape",
            Write::Merge(one_tag(&quoting_key, "irrelevant")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&quoting_key, "irrelevant")]),
        ),
        (
            "merge-a-value-past-its-maximum",
            Write::Merge(one_tag("env", &past_value)),
            MODEL_TAGS,
            Bound::MapValue,
            shown(&[("env", &elided(&past_value))]),
        ),
        (
            "remove-a-key-past-its-maximum",
            Write::Remove(vec![past_key.clone()]),
            REMOVED_TAG_KEYS,
            Bound::ListMember,
            format!("[{past_key}]"),
        ),
        (
            "create-with-a-key-past-its-maximum",
            Write::Create(one_tag(&past_key, "irrelevant")),
            MODEL_TAGS,
            Bound::MapKey,
            shown(&[(&past_key, "irrelevant")]),
        ),
        (
            "create-with-a-value-past-its-maximum",
            Write::Create(one_tag("env", &past_value)),
            MODEL_TAGS,
            Bound::MapValue,
            shown(&[("env", &elided(&past_value))]),
        ),
    ];

    for (index, (case, write, member, bound, echoed)) in rows.into_iter().enumerate() {
        let name = format!("tagoneparse{index}");
        fixture(&router, &name, case, &write).await;

        let response = issue_http(&router, &name, &write).await;
        let status = response.status().as_u16();
        let body = String::from_utf8(response.body().to_vec())
            .unwrap_or_else(|error| panic!("case {case:?}: the error body is text: {error}"));
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from a refused write, got {status} body {body}"
        );

        // ONE parse, as a client makes: the body is the error document, and the report is the
        // value of its `message` member.
        let parsed: Value = serde_json::from_str(&body)
            .unwrap_or_else(|error| panic!("case {case:?}: the error body is JSON: {error}"));
        let reported = parsed
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a message member, got {body}"));

        assert_carries_report(case, member, reported, &bound.sentence(member, &echoed));

        assert_nothing_changed(&router, &name, case, &write).await;
    }
}

/// The most characters of a refused tag KEY a report of the MERGED map echoes before eliding
/// it, and how the elision is marked. Source: `crate::state`'s own ceiling on an echoed key,
/// which a map's keys reach unbounded because no modelled constraint walks them.
const MAX_ECHOED_KEY: usize = 256;

/// A tag KEY as a report of the merged map echoes it: itself, or its first
/// [`MAX_ECHOED_KEY`] characters marked as elided.
fn echoed_key(key: &str) -> String {
    if key.chars().count() <= MAX_ECHOED_KEY {
        return key.to_string();
    }
    let kept: String = key.chars().take(MAX_ECHOED_KEY).collect();
    format!("{kept}...")
}

/// RULE: a request-validation report the resource-tagging LAYER worded is passed on inside
/// that layer's own one-member `{"message": …}` document — the report JSON-encoded, with the
/// apostrophes it quotes a value and a member name with escaped on top of that encoding — and
/// that document is the whole VALUE of the refusal's `message` member, which the error
/// document the protocol writes then frames once. A client undoes the layer's quoting,
/// parses the document, and has the report.
///
/// Which layer worded a report is what the MEMBER it names tells
/// ([`the_tagging_layer_words`]); the other side of this rule, a report the SERVICE worded,
/// is [`the_services_own_report_is_the_sentence_alone`].
///
/// So the framing is the same for every row, which is what makes it a rule about the REPORT
/// and not about one request: the rows differ along which write carries the tag
/// (`TagResource`, `UntagResource`), which collection's bound it breaks (a map's keys, a
/// list's members), which END of the bound it breaks (the maximum, the minimum), how far past
/// it the key is (one character, far past, past the length a report echoes at all), how many
/// tags travel beside the broken one, whether the key is ASCII or unicode, and whether it
/// carries the characters an error body has to escape — none of which may change the framing.
#[tokio::test]
async fn the_tagging_layers_report_is_passed_on_in_its_document() {
    let router = router();

    let past_maximum = "k".repeat(MAX_TAG_KEY_LEN + 1);
    let far_past_maximum = "k".repeat(MAX_TAG_KEY_LEN + 72);
    let past_the_echo = "k".repeat(MAX_ECHOED_KEY + 44);
    let unicode_past_maximum = "é".repeat(MAX_TAG_KEY_LEN + 1);
    let unicode_echo = format!(
        "{}... [{} bytes]",
        "é".repeat(MAX_ECHOED_BYTES / "é".len()),
        unicode_past_maximum.len(),
    );
    // 132 characters of exactly the three characters this wording has to survive: the two an
    // error body escapes and the apostrophe the report quotes with. The length rule is read
    // before the character-set one, so such a key is refused for its length and reaches the
    // echoed value as sent.
    let quoting = "\\\"'".repeat(MAX_TAG_KEY_LEN / 3 + 1);

    // (the case, the write, the member the report names, the bound it breaks, the value that
    // member is echoed as).
    let rows: Vec<(&str, Write, &str, Bound, String)> = vec![
        (
            "merge-a-key-one-character-past-the-maximum",
            Write::Merge(one_tag(&past_maximum, "irrelevant")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&past_maximum, "irrelevant")]),
        ),
        (
            "merge-a-key-far-past-the-maximum",
            Write::Merge(one_tag(&far_past_maximum, "v")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&far_past_maximum, "v")]),
        ),
        (
            "merge-a-key-past-the-length-a-report-echoes",
            Write::Merge(one_tag(&past_the_echo, "v")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&echoed_key(&past_the_echo), "v")]),
        ),
        (
            "merge-an-empty-key-breaking-the-minimum",
            Write::Merge(one_tag("", "prod")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[("", "prod")]),
        ),
        (
            // The report echoes the whole MEMBER, not only the entry that broke the bound.
            "merge-a-broken-key-beside-two-legal-tags",
            Write::Merge(tags_of(vec![
                ("env".to_string(), "prod".to_string()),
                (past_maximum.clone(), "x".to_string()),
                ("team".to_string(), "core".to_string()),
            ])),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[("env", "prod"), (&past_maximum, "x"), ("team", "core")]),
        ),
        (
            "merge-a-unicode-key-past-the-maximum",
            Write::Merge(one_tag(&unicode_past_maximum, "prod")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&unicode_past_maximum, "prod")]),
        ),
        (
            "merge-a-key-of-the-characters-an-error-body-escapes",
            Write::Merge(one_tag(&quoting, "irrelevant")),
            ADDED_TAGS,
            Bound::MapKey,
            shown(&[(&quoting, "irrelevant")]),
        ),
        (
            "remove-a-key-one-character-past-the-maximum",
            Write::Remove(vec![past_maximum.clone()]),
            REMOVED_TAG_KEYS,
            Bound::ListMember,
            format!("[{past_maximum}]"),
        ),
        (
            "remove-a-key-far-past-the-maximum",
            Write::Remove(vec![far_past_maximum.clone()]),
            REMOVED_TAG_KEYS,
            Bound::ListMember,
            format!("[{far_past_maximum}]"),
        ),
        (
            "remove-a-broken-key-beside-a-stored-one",
            Write::Remove(vec!["keep".to_string(), past_maximum.clone()]),
            REMOVED_TAG_KEYS,
            Bound::ListMember,
            format!("[{past_maximum}]"),
        ),
        (
            "remove-a-unicode-key-past-the-maximum",
            Write::Remove(vec![unicode_past_maximum.clone()]),
            REMOVED_TAG_KEYS,
            Bound::ListMember,
            format!("[{unicode_echo}]"),
        ),
        (
            "remove-a-key-of-the-characters-an-error-body-escapes",
            Write::Remove(vec![quoting.clone()]),
            REMOVED_TAG_KEYS,
            Bound::ListMember,
            format!("[{quoting}]"),
        ),
    ];

    for (index, (case, write, member, bound, echoed)) in rows.into_iter().enumerate() {
        let name = format!("tagframing{index}");
        fixture(&router, &name, case, &write).await;

        let reply = issue(&router, &name, &write).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, TAG_RULE_CODE),
            "case {case:?}: expected 400 {TAG_RULE_CODE}, got {reply:?}"
        );

        let report = bound.sentence(member, &echoed);
        let message = reply.message();
        // The member it names is the one the layer that worded it reports at...
        assert!(
            the_tagging_layer_words(member),
            "case {case:?}: every row of this table is the tagging layer's report, so \
             {member:?} must be one of its members"
        );
        // ...and the message is that layer's document carrying the report, out of which one
        // undo and one parse hand a client the report itself.
        assert_carries_report(case, member, &message, &report);

        assert_nothing_changed(&router, &name, case, &write).await;
    }
}

/// RULE, the other side of the one above: a report the SERVICE itself words — the one naming
/// the member the model declares — reaches the caller as the prose it is, framed only by the
/// error document the protocol writes around it: it passes through no tagging layer, so there
/// is no layer document to pass it on in. What decides the framing is therefore the member
/// the report names, not the operation that was called.
///
/// The rows span both ends of `TagKey`'s bound as a `CreatePipe` breaks them and
/// `TagValue`'s maximum as either write breaks it — every report the boundary validator or
/// this service's own create places at the model's member, because neither names the member
/// the tagging layer reports at.
///
/// The last row is why this is a rule about the REPORT and not about the operation: a
/// `TagResource` whose tag VALUE breaks its bound is reported at the model's member too,
/// even though a key of the same request is reported at the tagging layer's. The value is
/// found by the boundary validator, which places its violation by the member's PATH and
/// names no operation (`src/service.rs`, `TAG_CONTENT_MEMBERS`), and the member `tags` is
/// bound by `TagResource` AND by `CreatePipe`, so the refusal seam cannot attribute it to
/// either. No recording of this service covers a value past its bound, so what is pinned
/// here is what the emulator can attribute rather than a wording any recording shows: a
/// recorded value refusal naming the layer's member would make this row the layer's voice,
/// and attributing it needs an operation-aware refusal seam, which is its own change.
#[tokio::test]
async fn the_services_own_report_is_the_sentence_alone() {
    let router = router();

    let past_maximum = "k".repeat(MAX_TAG_KEY_LEN + 1);
    let past_value_maximum = "v".repeat(MAX_TAG_VALUE_LEN + 1);
    let key_bounds = format!(
        "Map keys must satisfy constraint: [Member must have length less than or equal to \
         {MAX_TAG_KEY_LEN}, Member must have length greater than or equal to {MIN_TAG_KEY_LEN}]"
    );
    let value_bounds = format!(
        "Map value must satisfy constraint: [Member must have length less than or equal to \
         {MAX_TAG_VALUE_LEN}, Member must have length greater than or equal to \
         {MIN_TAG_VALUE_LEN}]"
    );

    // (the case, the write, the clause the report must end in).
    let rows: Vec<(&str, Write, String)> = vec![
        (
            "create-with-a-key-past-the-maximum",
            Write::Create(one_tag(&past_maximum, "irrelevant")),
            key_bounds.clone(),
        ),
        (
            "create-with-an-empty-key-breaking-the-minimum",
            Write::Create(one_tag("", "irrelevant")),
            key_bounds.clone(),
        ),
        (
            "create-with-a-value-past-its-maximum",
            Write::Create(one_tag("env", &past_value_maximum)),
            value_bounds.clone(),
        ),
        (
            "merge-a-value-past-its-maximum",
            Write::Merge(one_tag("env", &past_value_maximum)),
            value_bounds.clone(),
        ),
    ];

    for (index, (case, write, clause)) in rows.into_iter().enumerate() {
        let name = format!("tagserviceframing{index}");
        fixture(&router, &name, case, &write).await;

        let reply = issue(&router, &name, &write).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, TAG_RULE_CODE),
            "case {case:?}: expected 400 {TAG_RULE_CODE}, got {reply:?}"
        );

        let message = reply.message();
        assert!(
            message.starts_with("1 validation error detected: Value '")
                && message.ends_with(&clause),
            "case {case:?}: expected the sentence alone, ending in {clause:?}, got {message:?}"
        );
        assert!(
            message.contains(&format!("at '{MODEL_TAGS}'")),
            "case {case:?}: expected the report at the model's own member {MODEL_TAGS:?}, \
             got {message:?}"
        );
        // Nothing frames it a second time: the apostrophes it quotes a value and a member
        // name with stand plain, which is what a client matching or logging it reads.
        assert!(
            !message.contains("\\'"),
            "case {case:?}: expected the sentence alone, got {message:?}"
        );

        assert_nothing_changed(&router, &name, case, &write).await;
    }
}

/// RULE: the ENCODING a refused tag's report reaches the caller in follows no value of the
/// request. The report is worded from the member, the echoed value and the published bounds,
/// and is carried the way the layer that worded it passes a report on, so nothing a caller
/// chose — how far past the bound the key is, the value submitted with it, what the resource
/// already carries, which write carried it — changes the framing it arrives in.
///
/// The rows differ along exactly those: the key's distance past `TagKey`'s maximum (one
/// character, far past, past the length a report echoes at all), the end of the bound it
/// breaks (the maximum, the minimum), the value beside it (a word, one character, empty),
/// and whether the pipe already carries a tag; every row is then read through BOTH writes
/// that name a tag key, which word the same report at their own member. The expectation is
/// the one template filled from each row's own request, so a case fitted to one request's
/// shape fails here.
#[tokio::test]
async fn the_encoding_of_a_tag_refusal_follows_no_value_of_the_request() {
    let router = router();

    // (the case, how many characters the refused key carries, the value submitted with it,
    // whether the pipe already carries a tag).
    let rows: [(&str, usize, &str, bool); 6] = [
        (
            "one-character-past-the-maximum-on-a-tagged-pipe",
            MAX_TAG_KEY_LEN + 1,
            "irrelevant",
            true,
        ),
        (
            "one-character-past-the-maximum-on-an-untagged-pipe",
            MAX_TAG_KEY_LEN + 1,
            "v",
            false,
        ),
        (
            "far-past-the-maximum-on-a-tagged-pipe",
            MAX_TAG_KEY_LEN + 72,
            "v",
            true,
        ),
        (
            "far-past-the-maximum-on-an-untagged-pipe",
            MAX_TAG_KEY_LEN + 72,
            "irrelevant",
            false,
        ),
        (
            "past-the-length-a-report-echoes-on-a-tagged-pipe",
            MAX_ECHOED_KEY + 1,
            "",
            true,
        ),
        (
            "breaking-the-minimum-on-an-untagged-pipe",
            MIN_TAG_KEY_LEN - 1,
            "v",
            false,
        ),
    ];

    for (index, (case, key_length, value, pre_tagged)) in rows.into_iter().enumerate() {
        let name = format!("tagencoding{index}");
        let carried = if pre_tagged { Some(stored()) } else { None };
        let created = create(&router, &name, create_body(carried.as_ref())).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the fixture pipe must be created, got {created:?}"
        );
        let expected_tags = carried.clone().unwrap_or_else(|| json!({}));

        let key = "k".repeat(key_length);
        let merged = tag(&router, &pipe_arn(&name), &one_tag(&key, value)).await;
        assert_eq!(
            (merged.status, merged.error_code.as_str()),
            (400, TAG_RULE_CODE),
            "case {case:?}: expected 400 {TAG_RULE_CODE} from the merge, got {merged:?}"
        );
        let merge_report =
            Bound::MapKey.sentence(ADDED_TAGS, &shown(&[(&echoed_key(&key), value)]));
        assert_carries_report(case, ADDED_TAGS, &merged.message(), &merge_report);

        // The same key through the other write that names one. An EMPTY key is skipped here:
        // it never becomes a `@httpQuery` parameter, so it is answered by the modelled
        // `ValidationException` instead — the rule
        // `the_two_tag_key_bounds_are_answered_by_different_codes_on_removal` owns.
        if key_length > 0 {
            // `elided` marks the elision at the BYTE bound the boundary validator renders a
            // refused list element at, so the choice is made on the key's byte length.
            let echoed = if key.len() <= MAX_ECHOED_BYTES {
                key.clone()
            } else {
                elided(&key)
            };
            let removal = untag(&router, &pipe_arn(&name), &[key.as_str()]).await;
            assert_eq!(
                (removal.status, removal.error_code.as_str()),
                (400, TAG_RULE_CODE),
                "case {case:?}: expected 400 {TAG_RULE_CODE} from the removal, got {removal:?}"
            );
            let removal_report =
                Bound::ListMember.sentence(REMOVED_TAG_KEYS, &format!("[{echoed}]"));
            assert_carries_report(case, REMOVED_TAG_KEYS, &removal.message(), &removal_report);
        }

        assert_tags_agree(&router, case, &name, &tag_map(&expected_tags)).await;
    }
}
