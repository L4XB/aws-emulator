// SPDX-License-Identifier: CC0-1.0

//! What a WRITE does to a table's rows: the row an insert or update addresses, the cells it
//! sets, the rows a delete removes, and what a lightweight transaction answers when its
//! condition does not hold.
//!
//! Every write addresses rows by their PRIMARY KEY, so the key is built first: a statement that
//! leaves a part of it unnamed addresses no row and is refused before anything is stored
//! ([`key_from`]). A conditional write — `IF NOT EXISTS`, `IF EXISTS`, `IF <condition>` — is
//! answered the way CQL answers one: a row carrying `[applied]`, and, when the condition did
//! not hold, the values that made it fail.

use ::std::collections::BTreeMap;
use ::std::time::{Duration, SystemTime};

use ::cql3_parser::common::{Operand, RelationElement, RelationOperator};
use ::cql3_parser::delete::Delete;
use ::cql3_parser::insert::{Insert, InsertValues};
use ::cql3_parser::update::{AssignmentOperator, Update};

use super::protocol::{ColumnSpec, ResultSet};
use super::read::{materialise, restricted};
use super::rows::{ColumnType, CqlValue, PrimaryKey, StoredRow, TableRows, MAX_ROWS_PER_TABLE};
use super::schema::{spelled, TableSchema};
use super::{literal_value, Answer, Bindings, Refusal};

/// The column a conditional write reports its outcome in, as CQL names it.
const APPLIED_COLUMN: &str = "[applied]";

/// The row key the values in `provided` name, or the refusal naming the parts of the key that
/// are missing.
///
/// Both halves are built in the schema's own key order, so the key a write stores is the key a
/// read of the same row builds.
pub fn key_from(
    schema: &TableSchema,
    provided: &BTreeMap<String, CqlValue>,
) -> Result<PrimaryKey, Refusal> {
    let mut partition = Vec::with_capacity(schema.partition.len());
    let mut missing: Vec<String> = Vec::new();
    for column in &schema.partition {
        match provided.get(&column.name) {
            Some(CqlValue::Null) | None => missing.push(column.name.clone()),
            Some(value) => partition.push(value.clone()),
        }
    }
    if !missing.is_empty() {
        return Err(Refusal::invalid(format!(
            "Some partition key parts are missing: {}",
            missing.join(", ")
        )));
    }
    let mut clustering = Vec::with_capacity(schema.clustering.len());
    for (column, _) in &schema.clustering {
        match provided.get(&column.name) {
            Some(CqlValue::Null) | None => missing.push(column.name.clone()),
            Some(value) => clustering.push(value.clone()),
        }
    }
    if !missing.is_empty() {
        return Err(Refusal::invalid(format!(
            "Some clustering keys are missing: {}",
            missing.join(", ")
        )));
    }
    Ok((partition, clustering))
}

/// Apply an `INSERT`: store the values it names under the row key they make.
///
/// `IF NOT EXISTS` makes it conditional: the row is stored only when that key holds none, and
/// the answer says which happened.
pub fn apply_insert(
    schema: &TableSchema,
    rows: &mut TableRows,
    statement: &Insert,
    bindings: &Bindings,
    now: SystemTime,
) -> Result<Answer, Refusal> {
    let InsertValues::Values(operands) = &statement.values else {
        return Err(Refusal::invalid(
            "INSERT JSON is not served by this data plane",
        ));
    };
    if operands.len() != statement.columns.len() {
        return Err(Refusal::invalid(format!(
            "Unmatched column names/values: {} names for {} values",
            statement.columns.len(),
            operands.len()
        )));
    }
    let mut provided: BTreeMap<String, CqlValue> = BTreeMap::new();
    for (named, operand) in statement.columns.iter().zip(operands.iter()) {
        let column = schema.column(named).ok_or_else(|| {
            Refusal::invalid(format!("Undefined column name {}", spelled(named)))
        })?;
        let value = literal_value(operand, &column.declared, &column.name, bindings)?;
        provided.insert(column.name.clone(), value);
    }
    let key = key_from(schema, &provided)?;
    if rows.at_capacity(&key) {
        return Err(Refusal::overloaded(format!(
            "this emulated table holds at most {MAX_ROWS_PER_TABLE} rows"
        )));
    }
    if statement.if_not_exists && rows.row(&key).is_some() {
        return Ok(not_applied(schema, rows, &key));
    }
    let expires_at = statement
        .using_ttl
        .as_ref()
        .and_then(|using| using.ttl)
        .and_then(|seconds| now.checked_add(Duration::from_secs(seconds)));
    // An INSERT is an UPSERT, exactly as an UPDATE is: the columns the statement names are
    // set, and every other column of the row keeps the value a previous write gave it.
    let row = rows.row_mut(&key);
    for (name, value) in provided {
        match value {
            // A column written NULL holds no cell, which is what writing a CQL null does.
            CqlValue::Null => {
                row.cells.remove(&name);
            }
            value => {
                row.cells.insert(name, value);
            }
        }
    }
    // The retention is the ROW's: a write naming a TTL puts the row's expiry that far ahead,
    // and one naming none leaves the row with no expiry, since the cells it has just written
    // have none. Amazon Keyspaces expires a cell at a time; this store keeps one expiry per
    // row, which is what a reader of the row can observe of it.
    row.expires_at = expires_at;
    Ok(match statement.if_not_exists {
        true => applied(schema),
        false => Answer::Void,
    })
}

/// Apply an `UPDATE`: set the cells it assigns on the row its restrictions name.
///
/// CQL's update is an upsert — a key no row is stored under becomes a row — and a conditional
/// update applies only while its condition holds.
pub fn apply_update(
    schema: &TableSchema,
    rows: &mut TableRows,
    statement: &Update,
    bindings: &Bindings,
    now: SystemTime,
) -> Result<Answer, Refusal> {
    let mut assignments: Vec<(String, ColumnType, CqlValue, Option<bool>)> = Vec::new();
    for assignment in &statement.assignments {
        let column = schema.column(&assignment.name.column).ok_or_else(|| {
            Refusal::invalid(format!(
                "Undefined column name {}",
                spelled(&assignment.name.column)
            ))
        })?;
        let (operand, adding) = match &assignment.operator {
            None => (&assignment.value, None),
            Some(AssignmentOperator::Plus(operand)) => (operand, Some(true)),
            Some(AssignmentOperator::Minus(operand)) => (operand, Some(false)),
        };
        if adding.is_some() && column.declared != ColumnType::Counter {
            return Err(Refusal::invalid(format!(
                "Invalid operation ({assignment}) for non counter column {}",
                column.name
            )));
        }
        let value = literal_value(operand, &column.declared, &column.name, bindings)?;
        assignments.push((column.name.clone(), column.declared.clone(), value, adding));
    }
    let provided = equalities(schema, &statement.where_clause, bindings)?;
    let key = key_from(schema, &provided)?;
    if rows.at_capacity(&key) {
        return Err(Refusal::overloaded(format!(
            "this emulated table holds at most {MAX_ROWS_PER_TABLE} rows"
        )));
    }
    let held = rows.row(&key).cloned();
    if statement.if_exists && held.is_none() {
        return Ok(not_applied(schema, rows, &key));
    }
    if !statement.if_clause.is_empty()
        && !conditions_hold(schema, held.as_ref(), &statement.if_clause, bindings)?
    {
        return Ok(not_applied(schema, rows, &key));
    }
    let conditional = statement.if_exists || !statement.if_clause.is_empty();
    let expires_at = statement
        .using_ttl
        .as_ref()
        .and_then(|using| using.ttl)
        .and_then(|seconds| now.checked_add(Duration::from_secs(seconds)));
    let row = rows.row_mut(&key);
    for (name, value) in provided {
        row.cells.insert(name, value);
    }
    for (name, declared, value, adding) in assignments {
        let stored = match adding {
            // A counter is updated by what the assignment adds to or takes from it, which is
            // what `SET c = c + n` means for one.
            Some(adding) => {
                let held = match row.cells.get(&name) {
                    Some(CqlValue::Integer(held)) => *held,
                    _ => 0,
                };
                let delta = match (&value, &declared) {
                    (CqlValue::Integer(delta), _) => *delta,
                    _ => 0,
                };
                CqlValue::Integer(match adding {
                    true => held.saturating_add(delta),
                    false => held.saturating_sub(delta),
                })
            }
            None => value,
        };
        match stored {
            // Setting a column to null removes the cell, which is what CQL's null assignment
            // does to one.
            CqlValue::Null => {
                row.cells.remove(&name);
            }
            stored => {
                row.cells.insert(name, stored);
            }
        }
    }
    if expires_at.is_some() {
        row.expires_at = expires_at;
    }
    Ok(match conditional {
        true => applied(schema),
        false => Answer::Void,
    })
}

/// Apply a `DELETE`: remove the rows its restrictions name, or clear the columns it names on
/// each of them.
///
/// The partition key has to be restricted by equality: a delete that names no partition
/// addresses the whole table, which CQL does not allow. Which rows of that partition go is
/// then the restrictions' own answer, so a delete restricted to the partition alone removes
/// the partition and one that also restricts the clustering keys removes exactly what it
/// names.
pub fn apply_delete(
    schema: &TableSchema,
    rows: &mut TableRows,
    statement: &Delete,
    bindings: &Bindings,
) -> Result<Answer, Refusal> {
    let missing: Vec<String> = schema
        .partition
        .iter()
        .filter(|column| !restricts(&statement.where_clause, &column.name, schema))
        .map(|column| column.name.clone())
        .collect();
    if !missing.is_empty() {
        return Err(Refusal::invalid(format!(
            "Some partition key parts are missing: {}",
            missing.join(", ")
        )));
    }
    let candidates = materialise(schema, rows);
    let targeted = restricted(schema, candidates, &statement.where_clause, bindings)?;
    let keys: Vec<PrimaryKey> = targeted
        .iter()
        .map(|candidate| (candidate.partition.clone(), candidate.clustering.clone()))
        .collect();
    let conditional = statement.if_exists || !statement.if_clause.is_empty();
    if conditional {
        // A conditional delete addresses exactly one row, as every conditional write does.
        let key = keys.first().cloned();
        let held = key.as_ref().and_then(|key| rows.row(key).cloned());
        if statement.if_exists && held.is_none() {
            return Ok(not_applied_row(schema, held.as_ref()));
        }
        if !statement.if_clause.is_empty()
            && !conditions_hold(schema, held.as_ref(), &statement.if_clause, bindings)?
        {
            return Ok(not_applied_row(schema, held.as_ref()));
        }
        if let Some(key) = key {
            remove(schema, rows, &key, statement)?;
        }
        return Ok(applied(schema));
    }
    for key in &keys {
        remove(schema, rows, key, statement)?;
    }
    Ok(Answer::Void)
}

/// Whether a where clause fixes the column `name` by equality, which is what lets a write
/// address a row by it.
fn restricts(
    where_clause: &[RelationElement],
    name: &str,
    schema: &TableSchema,
) -> bool {
    where_clause.iter().any(|restriction| {
        let Operand::Column(named) = &restriction.obj else {
            return false;
        };
        restriction.oper == RelationOperator::Equal
            && schema
                .column(named)
                .is_some_and(|column| column.name == name)
    })
}

/// Remove one row, or clear the columns the delete named on it.
fn remove(
    schema: &TableSchema,
    rows: &mut TableRows,
    key: &PrimaryKey,
    statement: &Delete,
) -> Result<(), Refusal> {
    if statement.columns.is_empty() {
        rows.remove(key);
        return Ok(());
    }
    let mut cleared: Vec<String> = Vec::new();
    for named in &statement.columns {
        let column = schema.column(&named.column).ok_or_else(|| {
            Refusal::invalid(format!("Undefined column name {}", spelled(&named.column)))
        })?;
        if schema.is_partition_key(&column.name) || schema.is_clustering_key(&column.name) {
            return Err(Refusal::invalid(format!(
                "Invalid identifier {} for deletion (should not be a PRIMARY KEY part)",
                column.name
            )));
        }
        cleared.push(column.name.clone());
    }
    if rows.row(key).is_some() {
        let row = rows.row_mut(key);
        for name in cleared {
            row.cells.remove(&name);
        }
    }
    Ok(())
}

/// The values a where clause fixes by equality, keyed by the column's stored name.
///
/// Every restriction is READ, in the order the statement wrote them — so a value a client
/// bound to a marker is taken for the marker it belongs to — and the ones an equality fixes
/// are the ones a write can address a row by.
fn equalities(
    schema: &TableSchema,
    where_clause: &[RelationElement],
    bindings: &Bindings,
) -> Result<BTreeMap<String, CqlValue>, Refusal> {
    let mut provided: BTreeMap<String, CqlValue> = BTreeMap::new();
    for restriction in where_clause {
        let Operand::Column(named) = &restriction.obj else {
            return Err(Refusal::invalid(format!(
                "Unsupported restriction: {restriction}"
            )));
        };
        let column = schema.column(named).ok_or_else(|| {
            Refusal::invalid(format!("Undefined column name {}", spelled(named)))
        })?;
        let value = literal_value(&restriction.value, &column.declared, &column.name, bindings)?;
        if restriction.oper == RelationOperator::Equal {
            provided.insert(column.name.clone(), value);
        }
    }
    Ok(provided)
}

/// Whether every condition of an `IF` clause holds for the row the write addresses.
fn conditions_hold(
    schema: &TableSchema,
    held: Option<&StoredRow>,
    conditions: &[RelationElement],
    bindings: &Bindings,
) -> Result<bool, Refusal> {
    for condition in conditions {
        let Operand::Column(named) = &condition.obj else {
            return Err(Refusal::invalid(format!(
                "Unsupported condition: {condition}"
            )));
        };
        let column = schema.column(named).ok_or_else(|| {
            Refusal::invalid(format!("Undefined column name {}", spelled(named)))
        })?;
        let value = literal_value(&condition.value, &column.declared, &column.name, bindings)?;
        let stored = held
            .and_then(|row| row.cells.get(&column.name).cloned())
            .unwrap_or(CqlValue::Null);
        let holds = match condition.oper {
            RelationOperator::Equal => stored == value,
            RelationOperator::NotEqual => stored != value,
            RelationOperator::LessThan => stored < value,
            RelationOperator::LessThanOrEqual => stored <= value,
            RelationOperator::GreaterThan => stored > value,
            RelationOperator::GreaterThanOrEqual => stored >= value,
            RelationOperator::In => stored == value,
            _ => {
                return Err(Refusal::invalid(format!(
                    "Unsupported condition: {condition}"
                )));
            }
        };
        if !holds {
            return Ok(false);
        }
    }
    Ok(true)
}

/// What a conditional write that APPLIED answers: one row saying so.
fn applied(schema: &TableSchema) -> Answer {
    Answer::Rows(ResultSet {
        columns: vec![ColumnSpec {
            keyspace: schema.keyspace.clone(),
            table: schema.table.clone(),
            name: APPLIED_COLUMN.to_string(),
            declared: ColumnType::Boolean,
        }],
        rows: vec![vec![CqlValue::Bool(true)]],
    })
}

/// What a conditional write that did NOT apply answers: one row saying so, beside the values
/// of the row that made the condition fail — which is how a caller learns why.
fn not_applied(schema: &TableSchema, rows: &TableRows, key: &PrimaryKey) -> Answer {
    not_applied_row(schema, rows.row(key))
}

/// The same answer for a caller that already holds the row the condition was read against.
fn not_applied_row(schema: &TableSchema, held: Option<&StoredRow>) -> Answer {
    let mut columns = vec![ColumnSpec {
        keyspace: schema.keyspace.clone(),
        table: schema.table.clone(),
        name: APPLIED_COLUMN.to_string(),
        declared: ColumnType::Boolean,
    }];
    let mut values = vec![CqlValue::Bool(false)];
    for column in schema.star() {
        let stored = match held {
            Some(row) => row
                .cells
                .get(&column.name)
                .cloned()
                .unwrap_or(CqlValue::Null),
            None => CqlValue::Null,
        };
        columns.push(ColumnSpec {
            keyspace: schema.keyspace.clone(),
            table: schema.table.clone(),
            name: column.name.clone(),
            declared: column.declared.clone(),
        });
        values.push(stored);
    }
    Answer::Rows(ResultSet {
        columns,
        rows: vec![values],
    })
}
