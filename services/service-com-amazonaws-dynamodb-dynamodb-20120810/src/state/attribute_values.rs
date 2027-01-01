// SPDX-License-Identifier: CC0-1.0

//! The rules ONE attribute value is held to, and the canonical form this store keeps it in.
//!
//! What an `AttributeValue` costs ([`attribute_value_size`], and the item sizes built from
//! it), how deep a document may nest, what a set and a collection may hold, how a number's
//! text is refused and how a stored value is canonicalised — the rules a value is held to
//! wherever one arrives, which every write path and every expression that reads one shares.
//! They live beside [`super`] rather than inside it because they are about one VALUE rather
//! than about the tables and items the store holds; `super` re-exports them, so every caller
//! still names them `crate::state::…`.

use super::*;

/// The `AttributeValue` union member name of a value, for a type-mismatch message.
pub fn attribute_value_type(value: &AttributeValue) -> &'static str {
    match value {
        AttributeValue::S(_) => "S",
        AttributeValue::N(_) => "N",
        AttributeValue::B(_) => "B",
        AttributeValue::Ss(_) => "SS",
        AttributeValue::Ns(_) => "NS",
        AttributeValue::Bs(_) => "BS",
        AttributeValue::M(_) => "M",
        AttributeValue::L(_) => "L",
        AttributeValue::Null(_) => "NULL",
        AttributeValue::Bool(_) => "BOOL",
    }
}

/// The stored size of one attribute value, by the rule the DynamoDB Developer Guide
/// gives under "Item sizes and formats": a string or binary value is its raw byte
/// length, a number is "approximately 1 byte per two significant digits + 1 byte", a
/// boolean or null is 1 byte, and a list or map is "3 bytes of overhead, plus the
/// size of each element or key-value pair" and one byte per element
/// ([`BYTES_PER_DOCUMENT_ELEMENT`]).
///
/// What ADDRESSES an element is charged beside that byte: a map entry's name is the bytes
/// that name it, while a list element's index is carried by the position and is stored
/// nowhere, so it costs nothing HERE — it is charged to the request that names it instead
/// ([`target_index_charge`]), so the address of an element is charged exactly once. A
/// one-entry map keyed by a one-character name is therefore charged one byte more of STORED
/// size than a one-element list, which is the name it carries.
/// The walk is ITERATIVE, over an explicit stack: nesting in a request is chosen by
/// the caller, so recursing on it would make stack use a function of the request.
/// Sizes accumulate saturatingly, so the arithmetic here cannot overflow either.
pub fn attribute_value_size(value: &AttributeValue) -> i64 {
    let mut total: i64 = 0;
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        let own = match value {
            AttributeValue::S(text) => byte_len(text.len()),
            AttributeValue::B(bytes) => byte_len(bytes.len()),
            AttributeValue::N(text) => number_size(text),
            AttributeValue::Bool(_) | AttributeValue::Null(_) => 1,
            AttributeValue::Ss(values) => sum_of(values.iter().map(|text| byte_len(text.len()))),
            AttributeValue::Ns(values) => sum_of(values.iter().map(|text| number_size(text))),
            AttributeValue::Bs(values) => sum_of(values.iter().map(|bytes| byte_len(bytes.len()))),
            AttributeValue::L(values) => {
                // The byte every nested element costs, plus the elements themselves, which
                // the stack picks up rather than a recursive call.
                pending.extend(values.iter());
                3i64.saturating_add(
                    byte_len(values.len()).saturating_mul(BYTES_PER_DOCUMENT_ELEMENT),
                )
            }
            AttributeValue::M(entries) => {
                let names = sum_of(
                    entries
                        .keys()
                        .map(|name| byte_len(name.len()).saturating_add(BYTES_PER_DOCUMENT_ELEMENT)),
                );
                pending.extend(entries.values());
                3i64.saturating_add(names)
            }
        };
        total = total.saturating_add(own);
    }
    total
}

/// Whether an attribute value nests deeper than `limit` levels, walked iteratively
/// for the same reason [`attribute_value_size`] is.
pub fn attribute_depth_exceeds(value: &AttributeValue, limit: usize) -> bool {
    let mut pending = vec![(value, 1usize)];
    while let Some((value, depth)) = pending.pop() {
        if depth > limit {
            return true;
        }
        match value {
            AttributeValue::L(values) => {
                pending.extend(values.iter().map(|value| (value, depth + 1)));
            }
            AttributeValue::M(entries) => {
                pending.extend(entries.values().map(|value| (value, depth + 1)));
            }
            _ => {}
        }
    }
    false
}

/// The stored size of ONE attribute of an item: its name plus its value.
///
/// The one term every total over an item's bytes is built from, so a part of an item and the
/// whole of it are weighed identically ([`item_size`], and the part an update leaves
/// untouched, which is SUBTRACTED from that whole
/// ([`UpdateRequestShape::untouched_bytes`])).
pub fn attribute_size(name: &str, value: &AttributeValue) -> i64 {
    byte_len(name.len()).saturating_add(attribute_value_size(value))
}

/// The stored size of one item: every attribute's name plus its value.
pub fn item_size(item: &Item) -> i64 {
    sum_of(item.iter().map(|(name, value)| attribute_size(name, value)))
}

/// The sentence a text that denotes no number at all earns, before the text it names: AWS's
/// own for that class, with no member path and no constraint.
pub(super) const NOT_NUMERIC_MESSAGE: &str = "The parameter cannot be converted to a numeric value";

/// The whole sentence a text that denotes no number earns: [`NOT_NUMERIC_MESSAGE`], then the
/// separator and the text it could not convert.
///
/// The separator introduces the text behind it, so every surface of the item API writes it
/// whatever that text is: a request that carried no characters at all is named behind it
/// as the nothing it is, and the sentence ends with the separator rather than losing it. The
/// statement surface, which names a text only where the statement spelled one, ends the
/// sentence at its fixed half instead ([`naming_only_a_text_the_request_carried`]).
///
/// One writer for the two halves, so every surface that states this class states it alike.
pub(super) fn not_numeric_message(text: &str) -> String {
    format!("{NOT_NUMERIC_MESSAGE}: {text}")
}

/// That same clause as a surface which names the text only where the request carried one states
/// it: the sentence introduces a text, so where there is none the sentence ENDS, with no
/// separator behind it.
///
/// The separator introduces the text it precedes, and the surfaces differ in what they do
/// when there is nothing to introduce: the item API's reads and writes name the
/// nothing behind the separator ([`not_numeric_message`]), the BATCHED write among them, while
/// the statement surface — which echoes a value as the statement would spell it — ends
/// the sentence at its fixed half. A text
/// that spells nothing is one that has no characters to introduce, so a text of none and a text
/// that is only the blank between characters are alike nothing to name; a text that spells
/// something is named behind the separator on every surface.
///
/// The decision is made from the REJECTED TEXT, per value, and recognised through the one writer
/// of that sentence rather than a second spelling of it, so the surfaces cannot drift.
pub(crate) fn naming_only_a_text_the_request_carried(error: RequestError) -> RequestError {
    match error {
        RequestError::Validation(message) => {
            RequestError::Validation(match message.rsplit_once(&not_numeric_message("")) {
                Some((head, named)) if named.trim().is_empty() => {
                    format!("{head}{NOT_NUMERIC_MESSAGE}")
                }
                _ => message,
            })
        }
        error => error,
    }
}

/// The `ValidationException` a bad `N` value earns, naming the rule its text breaks.
///
/// Every clause is DynamoDB's own for the documented rule it states — the unparsable
/// text, the precision ceiling and the two magnitude bounds — and each is stated
/// inside the validation envelope ([`validation_message`]), which is where this
/// service states a clause about a value a request carried. Only the numeric-text
/// limit is this emulator's, and its message says so.
pub fn number_rejection(text: &str, fault: NumberFault) -> RequestError {
    match fault {
        NumberFault::NotNumeric => {
            // The sentence names the text it could not convert, behind the separator that
            // INTRODUCES it: the sentence AND that separator are the fixed half of the
            // template and the text the request carried is the variable one, so a request
            // that carried NO characters is named behind the separator as the nothing it is.
            // A surface that states its clauses with no envelope takes that envelope back off
            // its own clause (`expressions::check_statement_value`).
            refused(not_numeric_message(&clipped(text)))
        }
        NumberFault::Precision => refused(format!(
            "Attempting to store more than {MAX_SIGNIFICANT_DIGITS} significant digits in a Number"
        )),
        NumberFault::Overflow => refused(
            "Number overflow. Attempting to store a number with magnitude larger than supported \
             range"
                .to_string(),
        ),
        NumberFault::Underflow => refused(
            "Number underflow. Attempting to store a number with magnitude smaller than \
             supported range"
                .to_string(),
        ),
        NumberFault::TextTooLong => RequestError::Validation(format!(
            "One or more parameter values were invalid: A Number may carry at most \
             {MAX_NUMBER_TEXT_DIGITS} digits of text, this emulator's input-size limit"
        )),
    }
}

/// One clause stated ON ITS OWN, out of the `<N> validation error(s) detected: `
/// envelope [`refused`] builds a value refusal with.
///
/// The envelope reports a constraint on a value an input MEMBER carried; a number a
/// statement spelled or an UPDATE computed is not one — the member is the statement or
/// the expression, and the rule the number broke is stated as the sentence it is. The
/// envelope is recognised through the renderer that writes it
/// ([`validation_message`]), so the two cannot drift.
pub(crate) fn unenveloped(error: RequestError) -> RequestError {
    match error {
        RequestError::Validation(message) => RequestError::Validation(
            message
                .strip_prefix(&validation_message([String::new()]).unwrap_or_default())
                .unwrap_or(&message)
                .to_string(),
        ),
        error => error,
    }
}

/// A request value echoed back in a refusal, bounded.
///
/// The text is the caller's, so a message that embedded all of it would grow with the
/// request; the head of it is what identifies the offending value to a human.
pub(super) fn clipped(text: &str) -> String {
    const KEEP: usize = 48;
    clipped_to(text, KEEP)
}

/// [`clipped`] to a stated number of characters, for a message whose own bound differs: an
/// import task's per-row reason carries a whole sentence rather than one echoed value, so it
/// is kept to its own ceiling ([`MAX_LOGGED_REASON_CHARS`]).
///
/// ONE clipping, so no two bounded messages in this service mark what they left out
/// differently.
pub(crate) fn clipped_to(text: &str, keep: usize) -> String {
    if text.chars().count() <= keep {
        return text.to_string();
    }
    let head: String = text.chars().take(keep).collect();
    format!("{head}…")
}

// THE DOCUMENTED VALUE RULES, which the canonicalizing walk below
// ([`canonicalize_attribute_value`]) enforces as it goes. None of them is expressible
// in the Smithy model, so the boundary validator passes a request that breaks them:
//
//   * a number carries at most 38 significant digits inside the documented exponent
//     range ("Number: ... can have up to 38 digits of precision" — "Service, Account,
//     and Table Quotas"), wherever it appears: an `N`, a member of an `NS`, or either
//     nested in an `L` or `M`;
//   * a set is not empty ("Set type attributes cannot be empty. Invalid Requests with
//     empty values will be rejected with a ValidationException exception" — the
//     `PutItem` doc);
//   * a set's members are distinct ("the values within a set must be unique" and "No
//     two elements can be equal" — the `AttributeValue$SS`/`NS`/`BS` docs and the
//     Developer Guide's set rules), compared the way the type compares: `NS` members
//     numerically, so `1` and `1.0` are one member;
//   * a `NULL` states the value `true` ("An attribute of type Null. For example:
//     `"NULL": true`" — `AttributeValue$NULL`), which is the only value that member
//     takes.

/// Which set type a value is, for the refusals whose wording differs between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SetType {
    String,
    Number,
    Binary,
}

impl SetType {
    /// The clause DynamoDB refuses an EMPTY set of this type with — including the
    /// double space where the service's template leaves the attribute path empty, and
    /// the different sentence it uses for binary sets.
    pub(super) fn empty_clause(self) -> String {
        match self {
            Self::String => "An string set  may not be empty".to_string(),
            Self::Number => "An number set  may not be empty".to_string(),
            Self::Binary => "Binary sets should not be empty".to_string(),
        }
    }
}

/// Refuse an empty set, inside the same validation envelope ([`validation_message`])
/// every other clause is stated in.
pub(super) fn check_set_not_empty(set_type: SetType, members: usize) -> Result<(), RequestError> {
    if members == 0 {
        return Err(refused(format!(
            "One or more parameter values were invalid: {}",
            set_type.empty_clause()
        )));
    }
    Ok(())
}

/// Refuse a set that lists one member twice.
///
/// The three set types have three wordings, each DynamoDB's own, so the rendered
/// `collection` is the caller's:
///
/// * `SS`: `Input collection ["a", "a"] contains duplicates.` on the surfaces that quote
///   their members, `Input collection [a, a] contains duplicates.` on the batched write
///   ([`DuplicateCollectionForm`]);
/// * `NS`: `Input collection contains duplicates.`
/// * `BS`: `Input collection ["YQ==","YQ=="]of type BS contains duplicates.`
///
/// — down to the comma spacing each uses and the missing space after the bracket in
/// the binary one.
pub(super) fn duplicate_set_member(collection: String) -> RequestError {
    refused(format!(
        "One or more parameter values were invalid: Input collection \
         {collection}contains duplicates."
    ))
}

/// The collection as the `SS` message echoes it, in the form the SURFACE that admitted the
/// value states it ([`DuplicateCollectionForm`]), `, `-separated, over the
/// collection the read had COLLECTED when it met the duplicate
/// ([`members_up_to_the_duplicate`]).
///
/// ONE rendering per surface, wherever the request carried the set: an item's attribute, a
/// key, a condition's operand and a statement's parameter of the SAME surface all name the
/// collection the same way, because the collection a refusal echoes is a fact of the SET and
/// not of the member that carried it. A member of a quoted rendering is echoed as a
/// double-quoted string, so a set of two empty strings is named `["", ""]`, and of a bare one
/// as the member itself.
///
/// Which is the same rule the binary wording follows, over that type's own order: a set
/// orders its members, so the collection a refusal names is the distinct members ahead of
/// the repeat in that order, with the repeat appended — not the order the request listed
/// them in.
pub(super) fn echoed_strings(values: &[String], form: DuplicateCollectionForm) -> String {
    format!(
        "[{}] ",
        joined(
            values.iter().map(|member| match form {
                DuplicateCollectionForm::Quoted => format!("\"{}\"", clipped(member)),
                DuplicateCollectionForm::Bare => clipped(member).to_string(),
            }),
            ", "
        )
    )
}

/// How the surface that admitted a set renders the MEMBERS a duplicate-collection refusal
/// names.
///
/// One rule, two wordings, and which one a refusal carries follows the SURFACE the value
/// arrived on rather than the set: the single-item writes, the keys they address an item by,
/// the values an expression binds and a statement's parameters are all recorded naming each
/// member as a double-quoted string, while the BATCHED write is recorded naming them bare.
/// Nothing about the value tells the two apart — one set, one rule, two sentences — so the
/// surface states which rendering it words the rule in, exactly as it states whether its
/// clause carries the counting envelope ([`unenveloped`]) and which sentence a changed item's
/// size is reported by ([`stated_for_an_update`]).
///
/// Only the `SS` wording has two forms: the `BS` wording renders its base64 members in one
/// form on every surface, and the `NS` wording names no member at all
/// ([`duplicate_set_member`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DuplicateCollectionForm {
    /// Each member as a double-quoted string: what every surface but the batched write
    /// states.
    #[default]
    Quoted,
    /// Each member as itself: what the batched write states.
    Bare,
}

/// The members a duplicate-member refusal NAMES, or `None` where the set lists every member
/// once.
///
/// What the message reports is the collection DynamoDB had COLLECTED when it read the
/// duplicate: the distinct members before it, in the order that set type orders its members,
/// and then the member that duplicated one of them. So the collection named is not the
/// request's own listing order, and the duplicate is the one member that appears twice in it.
///
/// One rule for every set type, because the ordering IS the type's own comparison: a binary
/// set orders by ascending unsigned byte value ("For Binary, DynamoDB treats each byte of
/// the binary data as unsigned" — the `AttributeValueList` doc), which is how a `Vec<u8>`
/// compares, and a string set by its members' own order.
pub(super) fn members_up_to_the_duplicate<T: Ord + Clone>(members: &[T]) -> Option<Vec<T>> {
    let mut collected: BTreeSet<&T> = BTreeSet::new();
    for member in members {
        if collected.insert(member) {
            continue;
        }
        let mut named: Vec<T> = collected.iter().map(|member| (*member).clone()).collect();
        named.push(member.clone());
        return Some(named);
    }
    None
}

/// The collection as the `BS` message echoes it: base64 members, `,`-separated, and the
/// type named with no space after the bracket.
pub(super) fn echoed_blobs(values: &[Vec<u8>]) -> String {
    format!(
        "[{}]of type BS ",
        joined(
            values.iter().map(|member| format!(
                "\"{}\"",
                clipped(&::aws_smithy_types::base64::encode(member))
            )),
            ","
        )
    )
}

/// Join at most the first few rendered members, eliding the rest.
///
/// The set's length is the caller's choice, so a message that echoed every member
/// would grow with the request.
pub(super) fn joined(members: impl Iterator<Item = String>, separator: &str) -> String {
    const MAX_ECHOED_MEMBERS: usize = 8;
    let mut rendered: Vec<String> = members.take(MAX_ECHOED_MEMBERS + 1).collect();
    if rendered.len() > MAX_ECHOED_MEMBERS {
        rendered.truncate(MAX_ECHOED_MEMBERS);
        rendered.push("…".to_string());
    }
    rendered.join(separator)
}

/// Hold every value one attribute value carries to the documented rules its TYPE states —
/// a set may not be empty and may not list one member twice, and a `NULL` states the one
/// value that type takes — at every depth.
///
/// The rules and the clauses are the ones the canonicalizing walk states
/// ([`canonicalize_attribute_value`]) and the same renderers word them, so the two
/// cannot drift; what differs is that this only READS the value. The clause is stated in
/// the same FORM every other clause about a value a request carried is stated in — inside
/// the `<N> validation error(s) detected: ` envelope — so the operation that carried the
/// value decides the form, as it does for every other value rule: the operations that
/// WRITE an item state it as it stands and the operations that READ one state it bare
/// ([`unenveloped`] is where each reader does that). The numeric rules are not restated
/// here: a value's own numeric domain is stated where that value is read (a key's by its
/// encoder, [`Table::key_value`]).
///
/// The walk is ITERATIVE, over an explicit stack, for the reason
/// [`canonicalize_attribute_value`]'s is: how deeply a value nests is the caller's
/// choice, so recursing on it would make stack use a function of the request.
pub(crate) fn check_collection_rules(value: &AttributeValue) -> Result<(), RequestError> {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            AttributeValue::Ns(members) => {
                check_set_not_empty(SetType::Number, members.len())?;
                // Distinctness is decided on the NUMBERS and not on their texts, so two
                // spellings of one number are one member — which is why the comparison
                // is made over the canonical texts. A text that is no number at all is
                // not this rule's business, so such a set is left to the numeric rule.
                let numbers: Vec<String> = members
                    .iter()
                    .filter_map(|member| canonical_number_text(member).ok())
                    .collect();
                if numbers.len() == members.len() && has_duplicate(&numbers) {
                    // The number-set wording names no members at all.
                    return Err(duplicate_set_member(String::new()));
                }
            }
            AttributeValue::Ss(members) => {
                check_set_not_empty(SetType::String, members.len())?;
                if let Some(named) = members_up_to_the_duplicate(members) {
                    return Err(duplicate_set_member(echoed_strings(
                        &named,
                        DuplicateCollectionForm::default(),
                    )));
                }
            }
            AttributeValue::Bs(members) => {
                check_set_not_empty(SetType::Binary, members.len())?;
                if let Some(named) = members_up_to_the_duplicate(members) {
                    return Err(duplicate_set_member(echoed_blobs(&named)));
                }
            }
            AttributeValue::L(members) => pending.extend(members.iter()),
            AttributeValue::M(entries) => pending.extend(entries.values()),
            // "An attribute of type Null. For example: `\"NULL\": true`"
            // (`AttributeValue$NULL`): the rule is about the TYPE the value states rather
            // than about where the value sits, so a value a request is READ for is held to
            // it exactly as one it writes is ([`check_null_is_true`], which the write path
            // reaches through [`canonicalize_attribute_value`]).
            AttributeValue::Null(stated) => check_null_is_true(*stated)?,
            AttributeValue::S(_)
            | AttributeValue::N(_)
            | AttributeValue::B(_)
            | AttributeValue::Bool(_) => {}
        }
    }
    Ok(())
}

/// Add up sizes without overflowing.
pub(crate) fn sum_of(sizes: impl Iterator<Item = i64>) -> i64 {
    sizes.fold(0i64, i64::saturating_add)
}

pub(super) fn byte_len(len: usize) -> i64 {
    i64::try_from(len).unwrap_or(i64::MAX)
}

/// A number's stored size: 1 byte per PAIR of stored digits, the pairs aligned on the
/// decimal point, plus 1 byte for the exponent, plus one byte for a negative number
/// ([`NumberKey::stored_bytes`]). An unparseable value is sized by its text, which is all
/// there is to store.
pub(super) fn number_size(text: &str) -> i64 {
    match NumberKey::parse(text) {
        Some(number) => number.stored_bytes(),
        None => byte_len(text.len()),
    }
}

/// One `N` value's canonical stored text, or the refusal for a text that denotes no
/// number this store can hold — which names the rule the text broke
/// ([`number_rejection`]), the way the service's own refusals do.
///
/// DynamoDB stores the number, so a write normalises the lexeme ONCE here and every
/// later read reports that form ([`NumberKey::canonical_text`]).
///
/// Crate-visible: the write path reaches it through [`canonicalize_item`], and a
/// handler that needs one value canonicalized (an `UpdateItem` attribute, say) is in
/// this crate too, so nothing outside it needs this.
pub(crate) fn canonical_number_text(text: &str) -> Result<String, RequestError> {
    NumberKey::try_parse(text)
        .map(|number| number.canonical_text())
        .map_err(|fault| number_rejection(text, fault))
}

/// Canonicalize every number inside one attribute value, and hold every set to the
/// documented set rules.
///
/// The rules are about the value TYPE, not about where a value sits, so this reaches
/// the `N` of a scalar, every member of an `NS`, and every number or set nested in an
/// `L` or an `M` at any depth: a number is refused unless it is one the documented
/// precision and exponent range can hold ([`canonical_number_text`]), and a set is
/// refused if it is empty ([`check_set_not_empty`]) or lists one value twice
/// ([`duplicate_set_member`]), and a `NULL` is refused unless it states the one value
/// that member takes ([`check_null_is_true`]). Set distinctness is checked AFTER canonicalization, so
/// two spellings of one number are the duplicate member DynamoDB refuses rather than
/// two members of the stored set. The walk is ITERATIVE, over an explicit stack, for
/// the reason [`attribute_value_size`]'s is: how deeply a value nests is the caller's
/// choice, so recursing on it would make stack use a function of the request.
///
/// The collection a duplicate-member refusal names is rendered the same way wherever the
/// request carried the set ([`echoed_strings`]).
pub(crate) fn canonicalize_attribute_value(
    value: &mut AttributeValue,
) -> Result<(), RequestError> {
    canonicalize_attribute_value_as(value, DuplicateCollectionForm::default())
}

/// The same walk, over the rendering the admitting SURFACE states a duplicate collection in
/// ([`DuplicateCollectionForm`]).
pub(crate) fn canonicalize_attribute_value_as(
    value: &mut AttributeValue,
    collection: DuplicateCollectionForm,
) -> Result<(), RequestError> {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            AttributeValue::N(text) => *text = canonical_number_text(text)?,
            AttributeValue::Ns(members) => {
                check_set_not_empty(SetType::Number, members.len())?;
                for member in members.iter_mut() {
                    *member = canonical_number_text(member)?;
                }
                if has_duplicate(members) {
                    // The number-set wording names no members at all.
                    return Err(duplicate_set_member(String::new()));
                }
            }
            AttributeValue::Ss(members) => {
                check_set_not_empty(SetType::String, members.len())?;
                if let Some(named) = members_up_to_the_duplicate(members) {
                    return Err(duplicate_set_member(echoed_strings(&named, collection)));
                }
            }
            AttributeValue::Bs(members) => {
                check_set_not_empty(SetType::Binary, members.len())?;
                if let Some(named) = members_up_to_the_duplicate(members) {
                    return Err(duplicate_set_member(echoed_blobs(&named)));
                }
            }
            AttributeValue::L(members) => pending.extend(members.iter_mut()),
            AttributeValue::M(entries) => pending.extend(entries.values_mut()),
            AttributeValue::Null(stated) => check_null_is_true(*stated)?,
            AttributeValue::S(_) | AttributeValue::B(_) | AttributeValue::Bool(_) => {}
        }
    }
    Ok(())
}

/// Refuse a `NULL` attribute value whose boolean is anything but `true`.
///
/// The member is the attribute's own TYPE rather than a value of it: "An attribute of
/// type Null. For example: `\"NULL\": true`" (`AttributeValue$NULL`), so `true` is the
/// only value that states the type and a `false` states no value at all. The clause is
/// fixed and echoes nothing of the request, inside the same validation envelope every
/// other value clause is stated in.
pub(super) fn check_null_is_true(stated: bool) -> Result<(), RequestError> {
    if stated {
        return Ok(());
    }
    Err(refused(
        "One or more parameter values were invalid: Null attribute value types must have the \
         value of true"
            .to_string(),
    ))
}

/// Whether a set lists one value twice: a set holds each of its values once, so a
/// request naming one twice is a `ValidationException` rather than a stored duplicate.
///
/// Members are compared as the values they are — numerically for `NS`, because its
/// members are canonicalized first — and the check sorts BORROWED members, so it costs
/// O(n log n) and copies nothing.
pub(super) fn has_duplicate<T: Ord>(members: &[T]) -> bool {
    let mut sorted: Vec<&T> = members.iter().collect();
    sorted.sort_unstable();
    sorted.windows(2).any(|pair| pair[0] == pair[1])
}

/// Canonicalize every number in one item and hold its values to the documented rules,
/// which is what a write does before the item lands.
///
/// The attributes are walked in NAME order rather than in the hash map's own order,
/// and the walk STOPS at the first refusal: two identical requests are therefore
/// refused with identical messages, and a refused item is left with the attributes
/// after the failing one untouched. The refusal is passed through as the value rule
/// worded it, because that is how the service words these: its messages name the rule
/// the value broke, not the attribute that carried it.
pub fn canonicalize_item(item: &mut Item) -> Result<(), RequestError> {
    canonicalize_item_as(item, DuplicateCollectionForm::default())
}

/// The same walk, over the rendering the admitting SURFACE states a duplicate collection in
/// ([`DuplicateCollectionForm`]).
pub fn canonicalize_item_as(
    item: &mut Item,
    collection: DuplicateCollectionForm,
) -> Result<(), RequestError> {
    let mut names: Vec<String> = item.keys().cloned().collect();
    names.sort_unstable();
    for name in names {
        let Some(value) = item.get_mut(&name) else {
            continue;
        };
        canonicalize_attribute_value_as(value, collection)?;
    }
    Ok(())
}
