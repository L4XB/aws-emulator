// SPDX-License-Identifier: CC0-1.0

//! What a PARSED statement denotes: the values its literals stand for, and what its clauses
//! address once the table they are read against is known.
//!
//! The grammar and the refusals a statement's own TEXT earns live in [`super`]; this file is
//! the half that needs the TABLE — the one item a `WHERE` clause pins by equality, the key
//! range a read walks, the attributes an order may be taken over, the entries a projection
//! reports — plus the readings of a literal that are facts of the value rather than of the
//! grammar (the set a `<<…>>` bag denotes).
//!
//! A file of its own beside the parser for the reason every other part of this module has
//! one: the parse is about TEXT, and these are about the store the parsed statement is served
//! against. Everything here is re-exported up through [`super`], so a caller still names it
//! `crate::state::…`.

use super::*;

/// The DynamoDB set a `<<…>>` bag denotes: its members decide which of the three set
/// types it is, and a bag whose members are not all of one scalar type is no set.
///
/// A bag with NO member denotes no set at all — a set holds at least one member — and the
/// refusal is the fixed sentence DynamoDB states for that bag, naming the bag the statement
/// spelled rather than the set it would have denoted.
pub(super) fn set_of(members: Vec<AttributeValue>) -> Result<AttributeValue, RequestError> {
    if members.is_empty() {
        return Err(RequestError::Validation(
            EMPTY_BAG_MESSAGE.to_string(),
        ));
    }
    if members
        .iter()
        .all(|member| matches!(member, AttributeValue::S(_)))
    {
        return Ok(AttributeValue::Ss(
            members
                .into_iter()
                .filter_map(|member| match member {
                    AttributeValue::S(text) => Some(text),
                    _ => None,
                })
                .collect(),
        ));
    }
    if members
        .iter()
        .all(|member| matches!(member, AttributeValue::N(_)))
    {
        return Ok(AttributeValue::Ns(
            members
                .into_iter()
                .filter_map(|member| match member {
                    AttributeValue::N(text) => Some(text),
                    _ => None,
                })
                .collect(),
        ));
    }
    if members
        .iter()
        .all(|member| matches!(member, AttributeValue::B(_)))
    {
        return Ok(AttributeValue::Bs(
            members
                .into_iter()
                .filter_map(|member| match member {
                    AttributeValue::B(bytes) => Some(bytes),
                    _ => None,
                })
                .collect(),
        ));
    }
    Err(RequestError::Validation(
        UNSUPPORTED_BAG_MEMBERS_MESSAGE.to_string(),
    ))
}

// ===========================================================================
// Rendering back into the expression grammars the item API already evaluates
// ===========================================================================

/// The statement's `WHERE` predicate as the parsed `ConditionExpression` the item API
/// evaluates, so one implementation decides which comparison holds between which two
/// attribute values.
pub fn parsed_condition(predicate: &Predicate) -> Result<ParsedCondition, RequestError> {
    let mut rendered = Rendered::default();
    let text = rendered.predicate(predicate)?;
    ParsedCondition::parse(
        "Statement",
        &text,
        Substitutions::new(Some(&rendered.names), Some(&rendered.values)),
    )
}

/// The condition a `WHERE` clause states BESIDES the equalities that address the item, or
/// `None` when it states nothing else.
///
/// A statement addressed BY ITS PRIMARY KEY — a single-item `DELETE`, the `EXISTS` check —
/// names the item it is about through the equalities on the key attributes: they say WHICH
/// item, not what must hold of it, so they are not part of the condition the statement is
/// held to. What is left is that condition, and it is held to THE ADDRESSED ITEM — so for a
/// delete it decides the statement only when the key holds one
/// ([`delete_condition_satisfied`]), and for a check it is the further condition such a
/// statement must state at all ([`EXISTS_SINGLE_ITEM_MESSAGE`]).
///
/// Only the equalities the TOP-LEVEL conjunction states are addressing, exactly as
/// [`pinned_equalities`] reads them — a term inside an `OR` requires nothing, so it stays
/// part of the condition.
pub fn parsed_condition_beside_the_key(
    table: &Table,
    predicate: &Predicate,
) -> Result<Option<ParsedCondition>, RequestError> {
    let addressing: Vec<&str> = table
        .key_schema
        .iter()
        .map(|element| element.attribute_name.as_str())
        .collect();
    without_addressing(predicate, &addressing)
        .as_ref()
        .map(parsed_condition)
        .transpose()
}

/// `predicate` with the top-level equalities on the attributes in `addressing` dropped,
/// or `None` when that leaves nothing: those terms ADDRESS the item rather than state a
/// condition on it ([`parsed_condition_beside_the_key`]).
///
/// The walk descends only into the conjunctions the PARSE produced, and the parser has
/// already held the statement's nesting to [`MAX_STATEMENT_DEPTH`], so how deep this
/// recurses is bounded by that ceiling rather than by whatever a caller sent.
pub(super) fn without_addressing(predicate: &Predicate, addressing: &[&str]) -> Option<Predicate> {
    match predicate {
        Predicate::All(branches) => {
            let mut kept: Vec<Predicate> = branches
                .iter()
                .filter_map(|branch| without_addressing(branch, addressing))
                .collect();
            match kept.len() {
                0 => None,
                1 => kept.pop(),
                _ => Some(Predicate::All(kept)),
            }
        }
        Predicate::Compare(left, CompareOp::Equal, right) => {
            match equality(left, right) {
                Some((attribute, _)) if addressing.contains(&attribute.as_str()) => None,
                _ => Some(predicate.clone()),
            }
        }
        other => Some(other.clone()),
    }
}

/// Whether a single-item `DELETE` addressed by primary key proceeds: the condition its
/// `WHERE` clause states BESIDES that key ([`parsed_condition_beside_the_key`]), held to
/// the item
/// the key holds.
///
/// A key that holds NO item decides the statement by itself, whatever the clause states
/// besides it: the statement addresses exactly one item by its complete primary key and
/// the further terms are a condition ON THAT ITEM, so with no item to hold them to there
/// is nothing to remove and nothing that failed, and the delete completes having removed
/// nothing. That is what makes a delete addressed by key idempotent ("Unless you specify
/// conditions, the DeleteItem is an idempotent operation; running it multiple times on the
/// same item or attribute does not result in an error response" — the `DeleteItem` doc),
/// and it is why a guarded retry of an already-removed item is served rather than refused.
/// Only an item that IS stored and does not satisfy the condition is the conditional
/// refusal.
pub fn delete_condition_satisfied(
    condition: Option<&ParsedCondition>,
    before: Option<&Item>,
) -> Result<bool, RequestError> {
    let Some(before) = before else {
        return Ok(true);
    };
    Ok(condition
        .map(|condition| condition.evaluate(Some(before)))
        .transpose()?
        .unwrap_or(true))
}

/// The statement's `SET`/`REMOVE` clauses as the parsed `UpdateExpression` the item
/// API applies, so one implementation decides what each action does to an item.
pub fn parsed_update(clauses: &[UpdateClause]) -> Result<ParsedUpdate, RequestError> {
    let mut rendered = Rendered::default();
    let text = rendered.clauses(clauses)?;
    ParsedUpdate::parse(
        "Statement",
        &text,
        Substitutions::new(Some(&rendered.names), Some(&rendered.values)),
    )
}

// ===========================================================================
// What the predicate pins, and where a page resumes
// ===========================================================================

/// Every `attribute = value` the top level of this predicate requires, which is how a
/// statement addresses one item: "WHERE" equality on each key attribute.
///
/// Only the conjunction at the top level pins anything — an `OR` branch requires none
/// of its terms — and only a whole top-level attribute compared with a value.
pub fn pinned_equalities(predicate: &Predicate) -> HashMap<String, AttributeValue> {
    let mut pinned = HashMap::new();
    let mut pending = vec![predicate];
    while let Some(predicate) = pending.pop() {
        match predicate {
            Predicate::All(branches) => pending.extend(branches.iter()),
            Predicate::Compare(left, CompareOp::Equal, right) => {
                if let Some((name, value)) = equality(left, right) {
                    pinned.insert(name, value);
                }
            }
            _ => {}
        }
    }
    pinned
}

/// Whether this `WHERE` predicate states EQUALITIES AND NOTHING ELSE: a conjunction of
/// `attribute = value` comparisons, each on a whole top-level attribute.
///
/// What a read that must address ONE item is addressed BY is the equalities on its key
/// attributes ([`pinned_equalities`] reads them), so a term that is no such equality — a
/// boolean function, a comparison that is not `=`, a membership test, a range, a branch of
/// an `OR`, a negation, a comparison of two paths or one against a document path — states a
/// condition that addresses no single item. A clause carrying one asks for a read no
/// single-item plan can serve.
///
/// The walk is ITERATIVE, over an explicit stack, for the reason [`pinned_equalities`] gives:
/// how deeply a predicate nests is the client's choice, so the branches still to visit live on
/// the heap rather than on the call stack.
pub fn states_equalities_only(predicate: &Predicate) -> bool {
    let mut pending = vec![predicate];
    while let Some(predicate) = pending.pop() {
        match predicate {
            Predicate::All(branches) => pending.extend(branches.iter()),
            Predicate::Compare(left, CompareOp::Equal, right) => {
                if equality(left, right).is_none() {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

/// The attribute and value one `=` comparison pins, whichever side the path is on.
pub(super) fn equality(
    left: &PredicateOperand,
    right: &PredicateOperand,
) -> Option<(String, AttributeValue)> {
    match (left, right) {
        (PredicateOperand::Path(path), PredicateOperand::Value(value))
        | (PredicateOperand::Value(value), PredicateOperand::Path(path))
            if path.is_attribute() =>
        {
            Some((path.attribute().to_string(), value.clone()))
        }
        _ => None,
    }
}

/// The `NextToken` a truncated page reports: the statement the page belongs to and the
/// primary key it stopped on, encoded so the next request resumes strictly after it.
///
/// Each key component is its type tag and its bytes in hex — the key's own stored form
/// (a number's canonical text, a string's UTF-8, a blob's bytes) — so the token carries
/// nothing but the key and decodes back to exactly it. It is prefixed by a digest of
/// the STATEMENT, because a `NextToken` continues one statement's result set and means
/// nothing to another: a token presented to a different statement would otherwise
/// resume a result set that was never computed for it.
pub fn encode_cursor(statement: &str, key: &ItemKey) -> String {
    let mut token = statement_fingerprint(statement);
    token.push(':');
    token.push_str(&encode_key_component(&key.partition));
    if let Some(sort) = key.sort.as_ref() {
        token.push('.');
        token.push_str(&encode_key_component(sort));
    }
    token
}

/// How much of the statement's digest the token carries. A prefix of a SHA-256 digest:
/// long enough that two different statements do not share one, short enough that the
/// token stays a token.
pub(super) const FINGERPRINT_HEX_CHARS: usize = 16;

/// The digest that binds a token to its statement.
pub(super) fn statement_fingerprint(statement: &str) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(statement.as_bytes());
    hex::encode(digest)[..FINGERPRINT_HEX_CHARS].to_string()
}

pub(super) fn encode_key_component(component: &AttributeValueKey) -> String {
    match component {
        AttributeValueKey::S(text) => format!("S{}", hex::encode(text.as_bytes())),
        AttributeValueKey::N(number) => {
            format!("N{}", hex::encode(number.canonical_text().as_bytes()))
        }
        AttributeValueKey::B(bytes) => format!("B{}", hex::encode(bytes)),
    }
}

/// The key a `NextToken` stands for, or the refusal for a token this service did not
/// mint FOR THIS STATEMENT — a token of another statement names a position in a result
/// set this statement never computed, so it is as invalid here as one nothing minted.
pub fn decode_cursor(statement: &str, token: &str) -> Result<ItemKey, RequestError> {
    let (fingerprint, key) = token.split_once(':').ok_or_else(invalid_next_token)?;
    if fingerprint != statement_fingerprint(statement) {
        return Err(invalid_next_token());
    }
    let mut components = key.split('.');
    let partition = components
        .next()
        .ok_or_else(invalid_next_token)
        .and_then(decode_key_component)?;
    let sort = match components.next() {
        Some(component) => Some(decode_key_component(component)?),
        None => None,
    };
    if components.next().is_some() {
        return Err(invalid_next_token());
    }
    Ok(ItemKey { partition, sort })
}

pub(super) fn decode_key_component(component: &str) -> Result<AttributeValueKey, RequestError> {
    let mut characters = component.chars();
    let tag = characters.next().ok_or_else(invalid_next_token)?;
    let bytes = hex::decode(characters.as_str()).map_err(|_| invalid_next_token())?;
    match tag {
        'S' => String::from_utf8(bytes)
            .map(AttributeValueKey::S)
            .map_err(|_| invalid_next_token()),
        'N' => String::from_utf8(bytes)
            .ok()
            .and_then(|text| NumberKey::parse(&text))
            .map(AttributeValueKey::N)
            .ok_or_else(invalid_next_token),
        'B' => Ok(AttributeValueKey::B(bytes)),
        _ => Err(invalid_next_token()),
    }
}

/// How a `NextToken` that does not continue THIS request is refused — one this service
/// never minted, and one it minted for another statement, are the same mistake: the
/// token names a position in a result set this request did not ask for.
///
/// The sentence is the one the service states for that refusal, which says what is
/// wrong with the token rather than that it is unreadable: a client resuming a page
/// reads from it that the token belongs to another request.
pub(super) fn invalid_next_token() -> RequestError {
    RequestError::Validation("NextToken does not match request".to_string())
}

// ===========================================================================
// Reading the stored items a SELECT reports
// ===========================================================================

/// The TOP-LEVEL attributes one predicate speaks about, in name order.
///
/// A predicate is judged against the item a source reports, so these are the attributes
/// that source has to carry for the predicate to mean anything — which is what
/// [`unprojected_filter_attributes`] holds an index's projection to. A path that reaches
/// inside an attribute needs that attribute, so only its first step counts.
///
/// The walk is an explicit WORKLIST rather than a recursion, the way
/// [`pinned_equalities`] walks the same tree: how deeply a predicate nests is the
/// client's choice, so the branches still to visit live in a vector on the heap and the
/// walk's own memory is never a function of the statement's shape.
pub fn predicate_attributes(predicate: &Predicate) -> BTreeSet<String> {
    let mut named = BTreeSet::new();
    let operand = |operand: &PredicateOperand, named: &mut BTreeSet<String>| match operand {
        PredicateOperand::Path(path) | PredicateOperand::Size(path) => {
            named.insert(path.attribute().to_string());
        }
        PredicateOperand::Value(_) => {}
    };
    let mut pending = vec![predicate];
    while let Some(predicate) = pending.pop() {
        match predicate {
            Predicate::All(operands) | Predicate::Any(operands) => {
                pending.extend(operands.iter());
            }
            Predicate::Not(nested) => pending.push(nested.as_ref()),
            Predicate::Compare(left, _, right) => {
                operand(left, &mut named);
                operand(right, &mut named);
            }
            Predicate::Between(value, low, high) => {
                operand(value, &mut named);
                operand(low, &mut named);
                operand(high, &mut named);
            }
            Predicate::In(value, candidates) => {
                operand(value, &mut named);
                for candidate in candidates {
                    operand(candidate, &mut named);
                }
            }
            Predicate::IsNull(path, _)
            | Predicate::IsMissing(path, _)
            | Predicate::Exists(path, _) => {
                named.insert(path.attribute().to_string());
            }
            Predicate::BeginsWith(path, operand_value)
            | Predicate::Contains(path, operand_value)
            | Predicate::AttributeType(path, operand_value) => {
                named.insert(path.attribute().to_string());
                operand(operand_value, &mut named);
            }
        }
    }
    named
}

/// The attributes a statement's `WHERE` clause speaks about that the SOURCE it names
/// does not report, when that source is an index.
///
/// An index holds "attributes that are copied (projected) from the table into the
/// index" (`GlobalSecondaryIndex$Projection`), and a predicate is judged against what
/// the source reports — so a filter on an attribute the index does not project could
/// never be decided from the index. The refusal that reports them names the index and the
/// attributes ([`unprojected_filter_refusal`]), and WHICH reads earn it is
/// [`index_filter_refusal`]'s business.
pub fn unprojected_filter_attributes(
    table: &Table,
    index: Option<&str>,
    predicate: Option<&Predicate>,
) -> Vec<String> {
    let (Some(index), Some(predicate)) = (index, predicate) else {
        return Vec::new();
    };
    let Some(projected) = projected_attributes(table, Some(index)) else {
        return Vec::new();
    };
    predicate_attributes(predicate)
        .into_iter()
        .filter(|attribute| !attribute.is_empty() && !projected.contains(attribute))
        .collect()
}

/// The refusal a statement reading `index` earns for a `WHERE` clause that index cannot
/// decide — and `None` for one evaluated against the index's own entries instead.
///
/// A clause that states a condition on the index's PARTITION key constrains that index's
/// key space, which is the query of the index the read is served as, and a query "pointed
/// at a secondary index sees that index's entries", so a predicate on an attribute the
/// index does not project could never be decided from them and the read is refused rather
/// than answered with the page that predicate would match — the rule the classic reader
/// states ([`super::unprojected_read_filter_attributes`]). A clause that names no partition
/// key of the index constrains nothing of it and walks the whole index, and that walk
/// evaluates its predicate against each entry, which simply matches nothing: nothing is
/// refused, exactly as a `Scan` of the same index is not.
///
/// What counts as stating that condition is the attribute being NAMED in the clause, in any
/// form — an inequality, or an equality inside a disjunction, as much as an equality the
/// clause pins outright. That is the scope the recorded behaviour has: the narrower reading
/// (only an equality on the partition key, outside a disjunction) leaves a recorded refusal
/// unanswered, while this one answers it and still serves the clauses the recording serves
/// ([`states_index_key_condition`]).
pub fn index_filter_refusal(
    table: &Table,
    index: &str,
    predicate: Option<&Predicate>,
) -> Option<RequestError> {
    if !states_index_key_condition(table, index, predicate) {
        return None;
    }
    let unprojected = unprojected_filter_attributes(table, Some(index), predicate);
    (!unprojected.is_empty()).then(|| unprojected_filter_refusal(index, &unprojected))
}

/// The refusal a statement reading `index` earns for REPORTING an attribute that index
/// neither projects nor fetches, and `None` where the read reports what it can.
///
/// "If you query or scan a global secondary index, you can only request attributes that
/// are projected into the index. Global secondary index queries cannot fetch attributes
/// from the parent table" (`Query$Select`), so a projection naming an attribute a global
/// index does not hold cannot be served from it at all — the sentence the classic reader
/// states it with ([`super::unprojected_projection_refusal`]). A LOCAL index fetches what
/// it does not project from the table instead ([`statement_source_attributes`]), so it
/// earns no refusal.
pub fn index_projection_refusal(
    table: &Table,
    index: &str,
    projection: Option<&Vec<ProjectionItem>>,
) -> Option<RequestError> {
    let (Some(projection), Some(found)) = (projection, table.secondary_index(index)) else {
        return None;
    };
    if !found.global {
        return None;
    }
    let unprojected = super::unprojected_of(
        &found,
        &table.key_schema,
        &statement_attributes(projection, None),
    );
    (!unprojected.is_empty())
        .then(|| super::unprojected_projection_refusal(index, &unprojected))
}

/// Whether this clause states a condition on the PARTITION key of `index` that the whole
/// read is held to, which is what serves it as a query of that index — the range of its
/// keys the clause constrains — rather than as a walk of the whole index.
///
/// Every row a clause admits satisfies its top-level CONJUNCTION, so a condition on the
/// index's `HASH` key standing anywhere in that conjunction constrains the index's key
/// space for the read: whether the clause pins the key by equality, bounds it by an
/// inequality, or offers a choice of values across an `OR` nested inside one of the
/// conjunction's terms. A clause whose top level is a DISJUNCTION states no condition every
/// row is held to — each branch asks for its own read, and what a branch states holds of
/// some rows and not of others — so no key condition is the READ's own and the statement is
/// served by walking the index and judging each entry. A clause that names the key nowhere
/// asks nothing of that key space either and is walked the same way
/// ([`index_filter_refusal`] is where that distinction is applied).
pub fn states_index_key_condition(
    table: &Table,
    index: &str,
    predicate: Option<&Predicate>,
) -> bool {
    let (Some(predicate), Some((key_schema, _))) = (predicate, index_shape(table, index)) else {
        return false;
    };
    if matches!(predicate, Predicate::Any(_)) {
        return false;
    }
    let named = predicate_attributes(predicate);
    key_schema
        .iter()
        .filter(|element| element.key_type == "HASH")
        .any(|element| named.contains(&element.attribute_name))
}

/// Which attributes of an item the SOURCE one statement reads reports for one row.
///
/// An index reports what it projects ([`projected_attributes`]) — with one exception the
/// index KIND decides: "If any of the requested attributes are not projected into the
/// local secondary index, DynamoDB fetches each of these attributes from the parent
/// table", while a read of a global secondary index "cannot fetch attributes from the
/// parent table" (`Query$Select`). So a statement naming an attribute a LOCAL index does
/// not project is served the stored item, fetched from the table — and charged for it,
/// since the bytes a row costs are the bytes its source held for it — and the same
/// statement through a GLOBAL index is served what that index holds, which reports nothing
/// for an attribute it does not project.
///
/// What a statement NEEDS from the table is what it REPORTS: the attributes its projection
/// names, held to the one projection test the classic reader uses
/// ([`super::unprojected_of`]). A `SELECT *` through an index names no attribute in
/// particular and asks for what that index HOLDS — the `ALL_PROJECTED_ATTRIBUTES` a classic
/// read of an index takes by default, not the `ALL_ATTRIBUTES` that sends a local read to
/// the table — so it needs nothing beyond the entry and fetches nothing.
///
/// Its `WHERE` clause does not pull the table in either, and that is the one place this
/// differs from the classic reader's [`super::needs_unprojected`], deliberately: a classic
/// read holds what it SAW and what it REPORTS apart (`Read::seen()` against
/// `Read::projected()`), so fetching for its filter changes no response, while a statement
/// reports exactly the item its predicate was judged against — so a fetch made for the
/// clause alone would widen the tuple the statement answers. A clause the source cannot
/// decide is instead refused where the read is a query of the index, and judged against the
/// entry — matching nothing — where it walks the whole index ([`index_filter_refusal`]).
pub fn statement_source_attributes(
    table: &Table,
    index: Option<&str>,
    projection: Option<&Vec<ProjectionItem>>,
    filter: Option<&Predicate>,
) -> Option<BTreeSet<String>> {
    let projected = projected_attributes(table, index)?;
    let found = index.and_then(|index| table.secondary_index(index))?;
    let fetches = !found.global
        && projection.is_some_and(|projection| {
            !super::unprojected_of(
                &found,
                &table.key_schema,
                &statement_attributes(projection, filter),
            )
            .is_empty()
        });
    if fetches {
        return None;
    }
    Some(projected)
}

/// The top-level attributes a `SELECT` names: the ones its projection REPORTS, and the
/// ones its clause reads when `filter` is given. A path that reaches inside an attribute
/// names that attribute, which is the top-level name it starts at, and an item that is no
/// path at all names none ([`ProjectionItem`]).
pub(super) fn statement_attributes(
    projection: &[ProjectionItem],
    filter: Option<&Predicate>,
) -> BTreeSet<String> {
    let mut named: BTreeSet<String> = filter.map(predicate_attributes).unwrap_or_default();
    named.extend(
        projection
            .iter()
            .filter_map(ProjectionItem::path)
            .map(|path| path.attribute().to_string()),
    );
    named
}

/// AWS's sentence for that refusal: the index the statement named and the filter
/// attributes it does not project, in name order.
pub fn unprojected_filter_refusal(index: &str, attributes: &[String]) -> RequestError {
    RequestError::Validation(format!(
        "One or more parameter values were invalid: Secondary index {index} does not project one \
         or more filter attributes: [{}]",
        attributes.join(", ")
    ))
}

/// Which attributes of an item a source reports: every one for the table and for an
/// `ALL` index, and the projected ones for any other index.
///
/// Returns `None` when every attribute is reported.
pub fn projected_attributes(table: &Table, index: Option<&str>) -> Option<BTreeSet<String>> {
    let index = index?;
    let (key_schema, projection) = index_shape(table, index)?;
    let projection_type = projection.projection_type.as_deref().unwrap_or("ALL");
    if projection_type == "ALL" {
        return None;
    }
    let mut attributes: BTreeSet<String> = table
        .key_schema
        .iter()
        .chain(key_schema)
        .map(|element| element.attribute_name.clone())
        .collect();
    if projection_type == "INCLUDE" {
        attributes.extend(projection.non_key_attributes.iter().flatten().cloned());
    }
    Some(attributes)
}

/// One index's key schema and projection, whichever kind of index it is.
pub(super) fn index_shape<'t>(
    table: &'t Table,
    index: &str,
) -> Option<(&'t [KeySchemaElement], &'t Projection)> {
    if let Some(found) = table
        .global_secondary_indexes
        .iter()
        .find(|candidate| candidate.name == index)
    {
        return Some((found.key_schema.as_slice(), &found.projection));
    }
    table
        .local_secondary_indexes
        .iter()
        .find(|candidate| candidate.name == index)
        .map(|found| (found.key_schema.as_slice(), &found.projection))
}

/// Whether `index` is one this table declares as a source a statement can READ: a
/// secondary index holds a projection of the table's items, which is what a statement's
/// `FROM` qualifier reads through.
pub fn declares_index(table: &Table, index: &str) -> bool {
    index_shape(table, index).is_some()
}

/// How a statement whose source qualifier names a VECTOR index is refused: a vector index
/// is SEARCHED — `SearchVectors` "performs a vector similarity search on a vector index"
/// and takes its own `IndexName` — and it declares no primary key schema a `WHERE` clause
/// could pin an equality on, so every statement over it asks for a walk of the whole index,
/// which an index of that kind does not serve. The sentence names the read that was asked
/// for and the index TYPE, and nothing of the index itself: what is wrong is the kind of
/// index the name resolved to.
///
/// Its own constant rather than [`super::unsupported_index_type`], which the readers that
/// take the index in an `IndexName` MEMBER state: the two sentences are recorded
/// separately, and the one this surface serves carries no closing full stop while the
/// member-named readers' does. Each is the fixed text AWS answers on the surface it belongs
/// to, so neither is derived from the other.
pub const STATEMENT_UNSUPPORTED_INDEX_TYPE_MESSAGE: &str =
    "Scan operation not supported on this index type";

/// Hold the index a statement's `FROM` qualifier names to the kinds of index a statement
/// can be served from.
///
/// A name the table carries NO index for is a defect of the statement's own text, stated
/// with the sentence for an unresolved source qualifier ([`unknown_index`]); a name the
/// table DOES carry an index for, of a kind no statement reads, is refused as that index
/// type instead ([`STATEMENT_UNSUPPORTED_INDEX_TYPE_MESSAGE`]) — the table has the index,
/// so reporting it absent would send a caller looking for a resource that is there, or
/// creating one that already exists. The same split the member-named readers answer by
/// ([`super::resolve_index`]), stated here for the surface that names its source in the
/// statement.
pub fn check_statement_source_index(table: &Table, index: &str) -> Result<(), RequestError> {
    if declares_index(table, index) {
        return Ok(());
    }
    if table
        .vector_indexes
        .iter()
        .any(|candidate| candidate.name == index)
    {
        return Err(RequestError::Validation(
            STATEMENT_UNSUPPORTED_INDEX_TYPE_MESSAGE.to_string(),
        ));
    }
    Err(unknown_index())
}

/// Whether `index` is one of the table's GLOBAL secondary indexes.
///
/// The two kinds differ in what a read of them can ask for: a global index has its own
/// partitions and is replicated to, so it serves eventually consistent reads only,
/// while a local one shares the table's partitions and can be read consistently.
pub fn is_global_index(table: &Table, index: &str) -> bool {
    table
        .global_secondary_indexes
        .iter()
        .any(|candidate| candidate.name == index)
}

/// Whether an item is projected into `index`: an index holds only the items that
/// carry every attribute its key schema names.
pub fn index_holds(table: &Table, index: &str, item: &Item) -> bool {
    index_shape(table, index)
        .is_some_and(|(key_schema, _)| super::index_covers(key_schema, item))
}

/// The key attributes a source orders by: the KEY SCHEMA of the source the statement
/// reads, and nothing else.
///
/// An order is served over one partition of that source, where the entries stand in the
/// order of ITS key — so what a read can be ordered by is the key schema of the source
/// being read: the named index's own where the `FROM` clause qualifies the table with an
/// index, and the table's own where it does not. A key attribute of the TABLE is no key of
/// an index that does not declare it, so ordering an index read by it would have to be
/// computed over the whole source, which is what the refusal naming the attribute states.
pub fn orderable_attributes(table: &Table, index: Option<&str>) -> BTreeSet<String> {
    let key_schema = match index.and_then(|index| index_shape(table, index)) {
        Some((key_schema, _)) => key_schema,
        None => table.key_schema.as_slice(),
    };
    key_schema
        .iter()
        .map(|element| element.attribute_name.clone())
        .collect()
}

/// Order two items by one attribute, as `ORDER BY` asked: the values compare the way
/// stored attribute values do, and an item the attribute is absent from sorts before
/// one that carries it.
pub fn compare_by_attribute(
    left: &Item,
    right: &Item,
    attribute: &str,
    descending: bool,
) -> Ordering {
    let ordering = match (left.get(attribute), right.get(attribute)) {
        (Some(left), Some(right)) => {
            super::compare_values(left, right).unwrap_or(Ordering::Equal)
        }
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        (None, None) => Ordering::Equal,
    };
    if descending {
        ordering.reverse()
    } else {
        ordering
    }
}

/// The one item a statement addresses: the primary key its `WHERE` clause pins by
/// equality.
///
/// "ExecuteStatement allows you to perform reads and SINGLETON writes" (the
/// operation's doc): a write statement names one item, so a `WHERE` clause that does
/// not pin every key attribute by equality names no item and is refused rather than
/// applied to whatever it matches. A read inside a transaction addresses one item the
/// same way, which is why both reach this.
pub fn singleton_key(table: &Table, predicate: &Predicate) -> Result<ItemKey, RequestError> {
    // The SHAPE of the clause first: a clause that states one key attribute twice addresses
    // no single item whatever the values say, so it is refused before the values it compares
    // against are read ([`check_one_condition_per_key`]).
    check_one_condition_per_key(table, predicate)?;
    // A value of another type than the schema declares for the attribute it pins is stated
    // in the STATEMENT surface's own sentence, naming that attribute: the clause is the
    // member, so what a client is told is which of the attributes it pinned does not match
    // the table. Inside a TRANSACTION the same clause is read as a transactional `Key`
    // member instead ([`transact_singleton_key`]).
    check_pinned_key_types(table, Some(predicate))?;
    table.key_of_key_map(&pinned_key_map(table, predicate)?)
}

/// The one item a statement of a TRANSACTION addresses, with WHICH side decided a refusal of
/// it ([`KeyRefusal`]).
///
/// A statement of a transaction is applied through the transactional write path, so the key
/// its `WHERE` clause pins is read as that path reads a `Key`-shaped member
/// ([`Table::key_of_transact_key_map`]): every way the pinned key differs from the table's key
/// schema — an element of another type than the schema declares among them — is the one
/// mismatch sentence that member earns. The statement SPELLS that key rather than carrying it
/// as a member of its own, so the key is this STATEMENT's and every way the table turns it
/// down is this statement's failure: the transaction is cancelled with that statement's
/// reason. What the clause's own SHAPE decides — one condition per key attribute, an equality
/// on every one of them — is a fact of the request, and refuses the call.
pub fn transact_singleton_key(
    table: &Table,
    predicate: &Predicate,
) -> Result<ItemKey, KeyRefusal> {
    check_one_condition_per_key(table, predicate).map_err(KeyRefusal::Request)?;
    let key = pinned_key_map(table, predicate).map_err(KeyRefusal::Request)?;
    table
        .key_of_transact_key_map(&key)
        .map_err(|refusal| match refusal {
            // Whatever the key-map walk turned the key down for, the key was the statement's
            // own to spell, so it is the statement that is cancelled for it.
            KeyRefusal::Schema(error) | KeyRefusal::Request(error) => KeyRefusal::Schema(error),
        })
}

/// The key map the top-level equalities of `predicate` pin: a value for every key attribute
/// `table`'s schema declares, which is how a statement addresses one item.
pub(super) fn pinned_key_map(table: &Table, predicate: &Predicate) -> Result<Item, RequestError> {
    let pinned = pinned_equalities(predicate);
    let mut key = Item::new();
    for element in &table.key_schema {
        let Some(value) = pinned.get(&element.attribute_name) else {
            // AWS's own sentence for this fact, and the whole of it is fixed: the rule
            // is about the clause as a whole — every key attribute pinned by equality —
            // so the refusal names no one attribute.
            return Err(RequestError::Validation(
                MANDATORY_KEY_EQUALITY_MESSAGE.to_string(),
            ));
        };
        key.insert(element.attribute_name.clone(), value.clone());
    }
    Ok(key)
}

/// How a `WHERE` clause that constrains ONE key attribute more than once is refused: the
/// attribute the clause states twice, and the fixed sentence naming the three single-item
/// writes the rule holds for.
///
/// "ExecuteStatement allows you to perform reads and SINGLETON writes" (the operation's doc):
/// such a write addresses the ONE item its key names, which is the item the equalities on each
/// key attribute pin — so a second condition on one of those attributes asks for an item the
/// key cannot name, whether or not any stored item happens to satisfy both. The statement is
/// refused as the shape it is, rather than evaluated against the addressed item and reported as
/// a condition that did not hold.
pub(super) fn multiple_conditions_on_key(attribute: &str) -> RequestError {
    RequestError::Validation(format!(
        "Multiple conditions on same key {attribute}. Only single item Update/Insert/Delete are \
         supported"
    ))
}

/// Refuse a single-item write whose `WHERE` clause states more than one condition on one of
/// the table's KEY attributes ([`multiple_conditions_on_key`]).
///
/// One TERM of the clause is one condition, however many times it names the attribute (a
/// range on one attribute, a membership test over several values), and the terms of a
/// conjunction are read in the order the clause spells them, so the attribute reported is the
/// first one a second condition is stated on. Only the table's own key attributes are held to
/// it: every other attribute of an item is an ordinary condition a single-item write may
/// state as often as it likes.
pub fn check_one_condition_per_key(
    table: &Table,
    predicate: &Predicate,
) -> Result<(), RequestError> {
    let keys: Vec<&str> = table
        .key_schema
        .iter()
        .map(|element| element.attribute_name.as_str())
        .collect();
    let mut constrained: Vec<String> = Vec::new();
    for term in conjunction_terms(predicate) {
        let mut named: Vec<String> = Vec::new();
        constrained_attributes(term, &mut named);
        named.sort();
        named.dedup();
        for name in named {
            if !keys.contains(&name.as_str()) {
                continue;
            }
            if constrained.contains(&name) {
                return Err(multiple_conditions_on_key(&name));
            }
            constrained.push(name);
        }
    }
    Ok(())
}

/// The TERMS of this predicate's top-level conjunction, in the order the clause spells them:
/// a conjunction contributes its own terms, flattened, and every other predicate is one term.
pub(super) fn conjunction_terms(predicate: &Predicate) -> Vec<&Predicate> {
    let mut terms: Vec<&Predicate> = Vec::new();
    let mut pending: Vec<&Predicate> = vec![predicate];
    while let Some(predicate) = pending.pop() {
        match predicate {
            Predicate::All(branches) => pending.extend(branches.iter().rev()),
            term => terms.push(term),
        }
    }
    terms
}

/// Every TOP-LEVEL attribute one term of a clause constrains, appended to `named`.
///
/// A path into a nested value (`a.b`, `a[0]`) constrains the attribute at its root, which is
/// what a key is; a value the term compares against names none. The walk is ITERATIVE, over an
/// explicit stack, for the reason [`pinned_equalities`]'s is: how deeply a clause nests is the
/// caller's choice, so recursing on it would make stack use a function of the statement.
pub(super) fn constrained_attributes(predicate: &Predicate, named: &mut Vec<String>) {
    let mut pending: Vec<&Predicate> = vec![predicate];
    while let Some(predicate) = pending.pop() {
        let mut operands: Vec<&PredicateOperand> = Vec::new();
        let mut paths: Vec<&StatementPath> = Vec::new();
        match predicate {
            Predicate::All(branches) | Predicate::Any(branches) => {
                pending.extend(branches.iter());
            }
            Predicate::Not(inner) => pending.push(inner),
            Predicate::Compare(left, _, right) => operands.extend([left, right]),
            Predicate::Between(value, low, high) => operands.extend([value, low, high]),
            Predicate::In(value, members) => {
                operands.push(value);
                operands.extend(members.iter());
            }
            Predicate::IsNull(path, _)
            | Predicate::IsMissing(path, _)
            | Predicate::Exists(path, _) => paths.push(path),
            Predicate::BeginsWith(path, value)
            | Predicate::Contains(path, value)
            | Predicate::AttributeType(path, value) => {
                paths.push(path);
                operands.push(value);
            }
        }
        for operand in operands {
            match operand {
                PredicateOperand::Path(path) | PredicateOperand::Size(path) => paths.push(path),
                PredicateOperand::Value(_) => {}
            }
        }
        named.extend(paths.into_iter().map(|path| path.attribute().to_string()));
    }
}

/// The name of the sort key of the SOURCE a statement reads: the index's own, when its
/// `FROM` clause names one, and otherwise the table's.
///
/// An index is keyed by its own schema — that is what a read of it walks — so which
/// attribute is "the range key" of a statement is a fact of the source it names, not of
/// the table alone.
pub fn source_sort_key_name(table: &Table, index: Option<&str>) -> Option<String> {
    match index.and_then(|index| index_shape(table, index)) {
        Some((key_schema, _)) => key_schema
            .iter()
            .find(|element| element.key_type == "RANGE")
            .map(|element| element.attribute_name.clone()),
        None => table.sort_key_name().map(str::to_string),
    }
}

/// The name of the PARTITION key of the source a statement reads: the index's own, when its
/// `FROM` clause names one, and otherwise the table's — the attribute an equality has to pin
/// for the statement to address one partition instead of walking the whole source.
///
/// `None` only for an index whose key schema declares no `HASH` element, which is a source no
/// equality can address a partition of.
pub fn source_partition_key_name(table: &Table, index: Option<&str>) -> Option<String> {
    match index.and_then(|index| index_shape(table, index)) {
        Some((key_schema, _)) => key_schema
            .iter()
            .find(|element| element.key_type == "HASH")
            .map(|element| element.attribute_name.clone()),
        None => Some(table.partition_key_name().to_string()),
    }
}

/// Whether this statement READS EVERY ENTRY of the source it names rather than addressing
/// one partition of it: the question the condition key reporting a full scan answers.
///
/// It is what the `WHERE` clause pins that decides, exactly as it decides which low-level
/// plan serves the statement: an equality on the partition key of the SOURCE — the index's
/// own, where the `FROM` target names one — addresses that partition, and a clause that pins
/// none (or no clause at all) leaves every entry to be read. A statement that stores an item
/// addresses the item it names, so it reads no source at all.
pub fn statement_scans_whole_source(table: &Table, statement: &PartiqlStatement) -> bool {
    let scans = |filter: Option<&Predicate>, index: Option<&str>| {
        let Some(partition) = source_partition_key_name(table, index) else {
            return true;
        };
        !filter.is_some_and(|filter| pinned_equalities(filter).contains_key(&partition))
    };
    match statement {
        PartiqlStatement::Insert(_) => false,
        PartiqlStatement::Select(select) | PartiqlStatement::Exists(select) => {
            scans(select.filter.as_ref(), select.index.as_deref())
        }
        PartiqlStatement::Update(update) => scans(Some(&update.filter), None),
        PartiqlStatement::Delete(delete) => scans(Some(&delete.filter), None),
    }
}

/// How a `WHERE` clause that states a condition on the source's RANGE key inside a
/// disjunction is refused, in the fixed sentence DynamoDB states that rule with.
pub const OVERLAPPING_RANGE_KEY_MESSAGE: &str =
    "Overlapping conditions with range keys are not supported in where clause";

/// Whether this predicate's disjunction asks for more than one RANGE of `sort_key` inside
/// ONE read of the source.
///
/// A disjunction whose every branch states the equality that names a partition of the
/// source — `partition_key`, the source's own `HASH` attribute — asks for one read PER
/// BRANCH: each branch addresses a partition and, inside it, whatever range of the sort key
/// it states, so the statement is served as the UNION of those reads and nothing about them
/// overlaps that one range read would have to reconcile. That is the shape a client writes a
/// union or an exclusion over a sort key in, negated forms included
/// (`pk = <v> AND NOT sk = <a> OR pk = <v> AND sk = <b>`), and it RUNS.
///
/// Every other disjunction has to be served by ONE read, and the branches of that one read
/// each state their own range of the source's keys: a branch that NARROWS the range key
/// covers part of the partition while every branch beside it covers more of it — all of it,
/// where that branch names the range key not at all — so the ranges the clause asks for
/// overlap and no one range read answers it. DynamoDB refuses such a clause
/// ([`OVERLAPPING_RANGE_KEY_MESSAGE`]) rather than planning one of the branches and
/// filtering the rest, which would report rows from a plan the service never ran.
///
/// A union of per-branch reads is only a union while the ranges those reads walk stay apart,
/// and a branch that does not CONSTRAIN the range key at all — one that never names it —
/// walks the whole range of the partition it pins, which covers whatever a branch beside it
/// narrows: that pair of reads overlaps, and the clause is refused just as a disjunction
/// served by one read is. A branch that names the range key states a range of its own in any
/// form it names it — key condition or filter — so a disjunction whose every branch names it
/// is served as their union, negated and non-key-condition forms included
/// (`pk = <v> AND NOT sk = <a> OR pk = <v> AND sk = <b>` RUNS).
///
/// `partition_key` is therefore the key a branch pins to BE a read of its own, and a caller
/// that cannot report a union at all — a batch read, which reports at most one item per
/// statement — names NONE: every branch of its clause has to be served by the one read it
/// gets.
///
/// What NARROWS a range is a KEY CONDITION on the range key — the forms `Query` accepts for
/// a sort key: "sortKeyName = :sortkeyval", "sortKeyName < :sortkeyval", "<=", ">", ">=",
/// "sortKeyName BETWEEN :sortkeyval1 AND :sortkeyval2" and
/// "begins_with ( sortKeyName, :sortkeyval )"
/// (`smithy_query(query="doc",shape="QueryInput",member="KeyConditionExpression")`). A branch
/// whose only mention of the range key is in a form no key condition takes — a negation, an
/// inequality (`<>`), a membership test, `contains`, an existence or type question, a
/// comparison of its SIZE — asks for no range of its own and is a FILTER over whatever the
/// clause reads, so a clause carrying one is served as the union of its branches.
///
/// The walk is a single LINEAR pass over the tree: the nodes are collected into a flat
/// arena in pre-order (children after their parent, so one reverse sweep answers every
/// node after its own children), each node's three facts — whether it pins the partition
/// key, whether it narrows the range key, and whether it constrains that key at all — are
/// computed ONCE, and the disjunctions are then judged from their branches' facts. No subtree is re-walked per enclosing `Any`, and
/// nothing recurses on how deeply a clause nests, so a clause's own shape cannot drive
/// superlinear work here.
pub fn overlapping_range_key_conditions(
    predicate: &Predicate,
    sort_key: &str,
    partition_key: Option<&str>,
) -> bool {
    let names_sort_key = |operand: &PredicateOperand| {
        matches!(operand, PredicateOperand::Path(path) if path.attribute() == sort_key)
    };
    // The same question for a branch's MENTION of the range key, in whichever form it names
    // it: a path into it, or its size.
    let mentions_sort_key = |operand: &PredicateOperand| match operand {
        PredicateOperand::Path(path) | PredicateOperand::Size(path) => {
            path.attribute() == sort_key
        }
        PredicateOperand::Value(_) => false,
    };

    // The tree as a flat arena: each entry is a node with the index of its first child and
    // how many children it has, which are contiguous because they are pushed together.
    let mut nodes: Vec<(&Predicate, usize, usize)> = vec![(predicate, 0, 0)];
    let mut at = 0;
    while at < nodes.len() {
        let children: &[Predicate] = match nodes[at].0 {
            Predicate::All(branches) | Predicate::Any(branches) => branches.as_slice(),
            Predicate::Not(inner) => ::std::slice::from_ref(inner.as_ref()),
            _ => &[],
        };
        let first = nodes.len();
        for child in children {
            nodes.push((child, 0, 0));
        }
        nodes[at].1 = first;
        nodes[at].2 = children.len();
        at += 1;
    }

    // One reverse sweep: a node's children all sit after it, so each node's facts are
    // answered once, from facts already answered.
    //
    // `pins` is what [`pinned_equalities`] would report for that node — an equality on the
    // partition key the top-level conjunction REQUIRES, so it descends through `All` and
    // through nothing else. `narrows` is whether the node states a key condition on the
    // range key, which a disjunction states as much as a conjunction does, and which a
    // negation states not at all.
    //
    // `constrains` is whether the node speaks about the range key AT ALL, which is what tells
    // a branch that states a range of its own from one that walks the whole of its partition.
    let mut pins = vec![false; nodes.len()];
    let mut narrows = vec![false; nodes.len()];
    let mut constrains = vec![false; nodes.len()];
    for index in (0..nodes.len()).rev() {
        let (predicate, first, count) = nodes[index];
        let children = first..first + count;
        pins[index] = match predicate {
            Predicate::All(_) => children.clone().any(|child| pins[child]),
            Predicate::Compare(left, CompareOp::Equal, right) => {
                partition_key.is_some_and(|partition_key| {
                    equality(left, right)
                        .is_some_and(|(attribute, _)| attribute == partition_key)
                })
            }
            _ => false,
        };
        narrows[index] = match predicate {
            Predicate::All(_) | Predicate::Any(_) => {
                children.clone().any(|child| narrows[child])
            }
            // Nothing a negation covers is a range of its own.
            Predicate::Not(_) => false,
            Predicate::Compare(left, op, right) => {
                !matches!(op, CompareOp::NotEqual)
                    && (names_sort_key(left) || names_sort_key(right))
            }
            Predicate::Between(value, _, _) => names_sort_key(value),
            Predicate::BeginsWith(path, _) => path.attribute() == sort_key,
            _ => false,
        };
        constrains[index] = match predicate {
            Predicate::All(_) | Predicate::Any(_) | Predicate::Not(_) => {
                children.clone().any(|child| constrains[child])
            }
            Predicate::Compare(left, _, right) => {
                mentions_sort_key(left) || mentions_sort_key(right)
            }
            Predicate::Between(value, low, high) => {
                mentions_sort_key(value) || mentions_sort_key(low) || mentions_sort_key(high)
            }
            Predicate::In(value, candidates) => {
                mentions_sort_key(value) || candidates.iter().any(mentions_sort_key)
            }
            Predicate::IsNull(path, _)
            | Predicate::IsMissing(path, _)
            | Predicate::Exists(path, _) => path.attribute() == sort_key,
            Predicate::BeginsWith(path, operand)
            | Predicate::Contains(path, operand)
            | Predicate::AttributeType(path, operand) => {
                path.attribute() == sort_key || mentions_sort_key(operand)
            }
        };
    }

    // A disjunction whose every branch pins the partition key is served as the union of
    // those reads — each branch addresses a partition of its own — while every other one has
    // to be served by ONE read, and a branch of it that narrows the range key is what makes
    // the ranges that read would have to walk overlap. A source with no partition key to pin
    // has no such union to be served as either.
    nodes
        .iter()
        .filter(|(predicate, _, _)| matches!(predicate, Predicate::Any(_)))
        .any(|(_, first, count)| {
            let children = *first..*first + *count;
            let branches_are_their_own_reads =
                partition_key.is_some() && children.clone().all(|child| pins[child]);
            let narrowed = children.clone().any(|child| narrows[child]);
            if branches_are_their_own_reads {
                // One read per branch: the narrowed range one branch asks for is covered by
                // the whole range a branch that constrains the range key nowhere walks, so
                // the two reads overlap.
                narrowed && children.clone().any(|child| !constrains[child])
            } else {
                narrowed
            }
        })
}

/// Hold every attribute a statement's `WHERE` clause pins BY EQUALITY to the type the
/// table declared for it, naming the attribute whose value does not match.
///
/// An equality on a key attribute is how a statement addresses items — it is what a
/// plan reads a partition by — so a value of another type addresses nothing the table
/// could hold: the statement is refused rather than served from a scan that answers no
/// rows. Only the attributes the table DECLARES a type for are held to one (those are
/// its key attributes, the table's own and its indexes'); every other attribute of an
/// item is untyped and compares as whatever it holds.
pub fn check_pinned_key_types(
    table: &Table,
    predicate: Option<&Predicate>,
) -> Result<(), RequestError> {
    let Some(predicate) = predicate else {
        return Ok(());
    };
    for (name, value) in pinned_equalities(predicate) {
        let Some(declared) = table.declared_type(&name) else {
            continue;
        };
        if declared != attribute_value_type(&value) {
            return Err(RequestError::Validation(format!(
                "Key attribute's data type should match its data type in table's schema: Key \
                 {name}"
            )));
        }
    }
    Ok(())
}

/// The refusal a `SELECT` whose projection list holds an item that is NO document path
/// earns — `None` for a list of paths.
///
/// The language's grammar reads a call in a projection list and this surface's projection
/// reports paths into the item, so such a statement is refused for that component
/// ([`unexpected_path_component`]) — but only once its SOURCE has been resolved, because a
/// statement addressed at a source this surface cannot serve at all is told that about the
/// source first. Every surface that serves a `SELECT` asks this before it reports
/// anything.
pub fn projection_defect(projection: Option<&Vec<ProjectionItem>>) -> Option<RequestError> {
    projection?.iter().find_map(|item| match item {
        ProjectionItem::NotAPath(at) => Some(unexpected_path_component(*at)),
        ProjectionItem::Path { .. } => None,
    })
}

/// Just what a statement's projection names, in the item that holds it.
///
/// A projection reports one entry per path it names, under the path as the clause spells
/// it (or the alias the statement gave it), and reports nothing at all for a path the
/// item does not hold — so `SELECT a, b.c` over an item carrying neither reports an
/// empty tuple rather than nulls. An item that is NO path names nothing of any stored item
/// and so reports nothing: a statement carrying one is refused before anything is read
/// ([`projection_defect`]).
pub fn project_item(item: &Item, projection: Option<&Vec<ProjectionItem>>) -> Item {
    let Some(projection) = projection else {
        return item.clone();
    };
    projection
        .iter()
        .filter_map(|projected| {
            let identifier = projected.identifier()?;
            projected
                .path()?
                .read(item)
                .map(|value| (identifier, value.clone()))
        })
        .collect()
}
