// SPDX-License-Identifier: CC0-1.0

//! How this service states that a PARAMETER its own request code requires is not in the
//! request at all.
//!
//! A fact of the request's own shape rather than of the table and item store, so it lives
//! beside [`super`] rather than inside it; `super` re-exports it, so every caller still
//! names it `crate::state::…`.

/// The sentence a request that carries no value for such a parameter earns.
///
/// Not a clause and not inside the `<N> validation error(s) detected: ` envelope: the
/// absence is found by the service's own request code before any constraint is walked, so
/// the whole message is this one sentence, with the member named as the model spells it on
/// the wire and nothing of the operation that was called.
///
/// Which operations answer an absent member this way, and which keep the validating walk's
/// `Member must not be null` clause, follows the OPERATION served and is recorded in
/// `src/service.rs` beside the other refusal wordings that do.
pub fn missing_parameter_message(member: &str) -> String {
    format!("The parameter '{member}' is required but was not present in the request")
}

/// The member path the key schema of a table declaration is reported under, as the
/// validating walk spells it (lowerCamel).
pub const KEY_SCHEMA_MEMBER_PATH: &str = "keySchema";

/// The same for the attribute definitions a table declaration draws its key schemas'
/// types from.
pub const ATTRIBUTE_DEFINITIONS_MEMBER_PATH: &str = "attributeDefinitions";

/// AWS's fixed text for a position an `AttributeValue` stands in that the request filled
/// with a JSON `null`: no datatype is named and none could be, so the position carries no
/// value at all — which is a different fact from a value naming none of the ten
/// ([`EMPTY_ATTRIBUTE_VALUE_MESSAGE`]), and AWS words it as the null value it is. Fixed
/// text with no variable part.
pub const NULL_ATTRIBUTE_VALUE_MESSAGE: &str = "The supplied Item contains a null AttributeValue";

/// AWS's fixed text for a value held to the EXACTLY-ONE-MEMBER constraint that states none of
/// its members at all.
///
/// The sentence names the `AttributeValue` concept and the datatypes that union declares
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#AttributeValue")` gives ten of
/// them, exactly one of which may be set), and it is the sentence this service is RECORDED
/// stating for every value held to that constraint — the `WriteRequest` of a batched write,
/// whose two operation members are a choice of exactly one, included. Fixed text with no
/// variable part: the member the value stood in is named by the clause around it, where the
/// position that carried it states one.
///
/// Here, beside the other facts of a REQUEST's own shape, rather than among the types rendered
/// from the model: a wording is this emulator's own and a rendered file is rewritten by the
/// next model update. Both readers of the constraint take their text from here — the walk over
/// the body that answers before any handler runs, and the handler of a batched write — so the
/// two cannot drift apart.
pub const EMPTY_ATTRIBUTE_VALUE_MESSAGE: &str =
    "Supplied AttributeValue is empty, must contain exactly one of the supported datatypes";

/// AWS's fixed text for such a value that states MORE THAN ONE of them: the same constraint
/// stated for the other way of breaking it, and worded here for the same reason as its empty
/// twin above.
pub const AMBIGUOUS_ATTRIBUTE_VALUE_MESSAGE: &str =
    "Supplied AttributeValue has more than one datatypes set, must contain exactly one of the \
     supported datatypes";

/// The two members ONE `WriteRequest` of a batched write chooses between, as the model spells
/// them on the wire: "you can only request one of these operations, not both, in a single
/// WriteRequest" (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#WriteRequest")`
/// gives `PutRequest DeleteRequest`, neither of them required).
pub const WRITE_REQUEST_OPERATIONS: [&str; 2] = ["PutRequest", "DeleteRequest"];

/// The sentence a `WriteRequest` that states `stated` of those two earns, or `None` for the
/// one count the choice admits.
///
/// It is the AMBIGUOUS half of the constraint above whichever way the element breaks the
/// choice: the service is observed to state that one sentence for an element that states NONE
/// of the two as well as for one that states both, so the count the element carried selects
/// whether it is refused and not which sentence refuses it.
pub fn write_request_operation_choice(stated: usize) -> Option<&'static str> {
    (stated != 1).then_some(AMBIGUOUS_ATTRIBUTE_VALUE_MESSAGE)
}

/// The sentence an operation that requires a parameter OF ITS OWN states for a request
/// that carries nothing for it.
///
/// Not a clause and not inside the `<N> validation error(s) detected: ` envelope, and it
/// names the OPERATION the requirement belongs to: the parameter is required by that
/// operation's own request code rather than by a bound the walk reports, so the whole
/// message is this one sentence — the member as the validating walk spells it, then the
/// operation that asked for it.
///
/// Which operations require which parameter this way is recorded in `src/service.rs`, beside
/// the other refusal wordings that follow the operation served; the HANDLER of such an
/// operation states the same sentence for a request that reaches it carrying nothing for the
/// parameter, so the two readings of one absence cannot drift apart.
pub fn parameter_required_for_operation_message(member: &str, operation: &str) -> String {
    format!("The {member} parameter is required for {operation}")
}

/// The THIRD way the same absence is stated: the sentence the body READER itself raises
/// for a member it ran out of entries for, which names the member and where in the body
/// the read of the enclosing object stopped.
///
/// The surface whose request reader words it this way states no parameter check and no
/// constraint clause for the absence at all: the read of the body is what fails, so the
/// message is the reader's — the member named as the model spells it on the wire, between
/// backticks, and the ONE-based line and column just past the object the read was building
/// (a read only runs out of members once that object has been consumed whole). Which
/// operations answer an absent member this way is recorded in `src/service.rs` beside the
/// other refusal wordings that follow the operation served.
pub fn missing_field_message(member: &str, line: usize, column: usize) -> String {
    format!("missing field `{member}` at line {line} column {column}")
}

/// The other way the same absence is stated: the validating WALK's own clause for a member
/// the request carries no value for, inside the `<N> validation error(s) detected: `
/// envelope that counts it.
///
/// A member the MODEL marks `@required` earns this clause from that walk, before any handler
/// runs; a member the model leaves optional while the service's own request code requires it
/// is found absent by that code instead, and the ones observed to be stated this way rather
/// than with the sentence above are worded here so the two readings of the same absence
/// cannot drift apart. The clause states `Value null` — the absence itself — and names the
/// member by the path that walk reports, which is the path a client reads out of the message.
pub fn absent_member_message(path: &str) -> String {
    format!("1 validation error detected: {}", absent_member_clause(path))
}

/// That clause on its own, outside the envelope that counts it: what a refusal stating
/// SEVERAL violated members carries for the one the request states no value for, beside
/// the clauses of the other members it is counted with.
///
/// The one wording for the absence, so the two readings of it cannot drift apart.
pub fn absent_member_clause(path: &str) -> String {
    format!(
        "Value null at '{path}' failed to satisfy constraint: Member must not be null"
    )
}

/// The longest an ATTRIBUTE NAME may be, in bytes: the maximum the shape every member that
/// carries one targets declares (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#AttributeName")` gives `@length` 0..65535).
pub const MAX_ATTRIBUTE_NAME_BYTES: usize = 65535;

/// The `ValidationException` message a request carrying an ATTRIBUTE NAME longer than that
/// earns, whichever member carried it.
///
/// DynamoDB's own sentence for the class, not a constraint clause: it states the ceiling as
/// the first size that is too large ([`MAX_ATTRIBUTE_NAME_BYTES`] plus one), with no member
/// path and no constraint.
///
/// `key` is the KEY the request carried the name under, where it carried one under a key a
/// caller would recognise: a substitution entry maps a placeholder to the name, so the
/// placeholder is what tells a caller WHICH entry of its table was refused. Everywhere else
/// the over-long name IS the key or the element the request sent — a bare list of attribute
/// names, a map keyed by one, the key of a nested map — so there is no second name to state
/// and the sentence is the bound alone.
///
/// The names a request can carry one in are the same shape on every member and every
/// operation, so one sentence answers for all of them; `src/service.rs` is where a violation
/// the validating walk reports against such a member reaches it, because that walk refuses
/// the request before any handler could read the name.
pub fn attribute_name_too_large_message(key: Option<&str>) -> String {
    let ceiling = MAX_ATTRIBUTE_NAME_BYTES + 1;
    match key {
        Some(key) => {
            format!("Attribute name is too large, must be less than {ceiling} bytes for key {key}")
        }
        None => format!("Attribute name is too large, must be less than {ceiling} bytes"),
    }
}

/// The `ValidationException` message a request carrying an attribute name of NO BYTES earns,
/// whichever member carried it: DynamoDB's own fixed sentence for that class, with no member
/// path, no constraint and no variable part.
///
/// A name of no bytes names no attribute at all, so nothing can be stored under it, read at
/// it or compared against it — which is why it is refused wherever a name arrives rather than
/// only where one would be written. The model's own bound on the shape every such member
/// targets admits it (`@length` 0..65535), so no validating walk ahead of a handler reports
/// it either.
pub const EMPTY_ATTRIBUTE_NAME_MESSAGE: &str = "Empty attribute name";

/// The sentence ONE attribute name earns, or `None` for a name an attribute can be held at.
///
/// The two rules a name a request STORES an attribute under is held to, in one place so every
/// member that carries one — an item's own attribute, a key of a map nested inside a stored
/// value, the name of a legacy per-attribute update, the key of a map a statement binds — is
/// held to both: a name is at most [`MAX_ATTRIBUTE_NAME_BYTES`] bytes long
/// ([`attribute_name_too_large_message`]) and is never empty
/// ([`EMPTY_ATTRIBUTE_NAME_MESSAGE`]). Length is counted in BYTES, the unit the bound is
/// stated in.
///
/// A name the request only COMPARES against keeps the bound and not the non-emptiness
/// ([`compared_attribute_name_refusal`] says why); a name a VALUE carries as a map key is held
/// at by a member of that value, so it keeps both rules wherever the value stands.
///
/// The ENVELOPE the sentence is stated in follows the member the request carried the name in
/// rather than the name itself, so it is the caller's to add: a member a single-item write
/// states its intent through carries the counting envelope, and a member a read narrows its
/// result with (or a statement the PartiQL surface answers for) states the sentence bare.
pub fn attribute_name_refusal(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some(EMPTY_ATTRIBUTE_NAME_MESSAGE.to_string());
    }
    compared_attribute_name_refusal(name)
}

/// The sentence ONE attribute name a request only NAMES — never stores an attribute under —
/// earns, or `None` for a name that member admits.
///
/// Only the BOUND, because only the bound is a rule of the name itself: the model declares
/// `@length` 0..65535 on the shape every member carrying an attribute name targets
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#AttributeName")`), so the name
/// of no bytes is INSIDE that bound. What that name cannot do is hold a stored attribute,
/// which is why a request WRITING at it is refused ([`EMPTY_ATTRIBUTE_NAME_MESSAGE`], stated
/// by [`attribute_name_refusal`]) while a request that merely compares against it is served:
/// no item carries an attribute of that name, so the comparison simply does not match and the
/// read answers the items it found.
///
/// The positions held to this rule are the ones a READ NAMES an attribute in — the key of the
/// legacy filter map, and the token a filter expression binds a value to — where nothing is
/// held at the name at all. A map KEY inside such a value is NOT one of them: that key names a
/// member of the value, an attribute held at it, so it keeps the rule a stored name is held to
/// ([`attribute_name_refusal`]). Length is counted in BYTES, the unit the bound is stated in,
/// exactly as for a stored name.
pub fn compared_attribute_name_refusal(name: &str) -> Option<String> {
    (name.len() > MAX_ATTRIBUTE_NAME_BYTES).then(|| attribute_name_too_large_message(None))
}

/// The longest an attribute name a KEY SCHEMA declares may be, in UTF-8 BYTES.
///
/// A key attribute's name is bounded twice over. The model bounds the CHARACTERS the member
/// may carry (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#KeySchemaAttributeName")` gives `@length` 1..255), which the
/// validating walk reports; the storage layer bounds the BYTES, at the same figure, and a
/// character outside ASCII is more than one byte of them — so a name of 255 multi-byte
/// characters is inside the modelled bound and past this one.
pub const MAX_KEY_SCHEMA_ATTRIBUTE_NAME_BYTES: usize = 255;

/// The sentence an attribute name a key schema declares past that bound earns: DynamoDB's own
/// fixed text for the class, which states the ceiling and the UNIT it is counted in and
/// nothing of the name, the schema or the index it was declared for.
pub fn key_schema_attribute_name_too_large_message() -> String {
    format!(
        "Attribute name size has exceeded the maximum size (in utf-8 bytes) of \
         {MAX_KEY_SCHEMA_ATTRIBUTE_NAME_BYTES}"
    )
}

/// The sentence ONE attribute name a key schema declares earns, or `None` for a name a key
/// schema may be declared on.
///
/// Only the byte bound: the character bound the same name is held to is the model's own, so a
/// name past it is refused before any handler reads the declaration, and a handler that reads
/// one is holding it to the bound no walk over the model can state
/// ([`MAX_KEY_SCHEMA_ATTRIBUTE_NAME_BYTES`]). The rule is the attribute NAME's rather than any
/// one schema's, so every key schema a request declares — a table's own primary key and each
/// secondary index's, whichever operation declares it — is held to it.
pub fn key_schema_attribute_name_refusal(name: &str) -> Option<String> {
    (name.len() > MAX_KEY_SCHEMA_ATTRIBUTE_NAME_BYTES)
        .then(key_schema_attribute_name_too_large_message)
}
