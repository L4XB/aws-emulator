// SPDX-License-Identifier: CC0-1.0

//! What a READ of a table answers: which stored rows a statement's restrictions admit, the
//! order they are served in, and the columns the statement selected.
//!
//! The three are separate because CQL decides them separately: the `WHERE` clause chooses rows
//! ([`restricted`]), the table's clustering order — reversed or kept by an `ORDER BY` — decides
//! the order they come back in ([`ordered`]), and the select clause decides which columns of
//! each row travel ([`projected`]). A `LIMIT` is applied last, to the rows that are already in
//! the order the reader asked for.

use ::cql3_parser::common::{Operand, OrderClause, RelationElement, RelationOperator};
use ::cql3_parser::select::SelectElement;

use super::protocol::{ColumnSpec, ResultSet};
use super::rows::{clustering_order, ColumnType, CqlValue, TableRows};
use super::schema::{names, spelled, TableSchema};
use super::{Bindings, Refusal};

/// Whether a read of this table with these restrictions can only be served by scanning rows
/// and filtering them, which is what CQL makes a statement ask for with `ALLOW FILTERING`.
///
/// A restricted read is served from the key: the partition key says which partition to open
/// and the clustering keys order the rows inside it. So a statement needs filtering when it
/// restricts a column that is not part of the key, or when it restricts anything at all
/// without fixing every partition-key column by equality or `IN` — in either case the rows it
/// wants cannot be found by the key alone. A statement that restricts NOTHING is a scan of the
/// whole table and needs no filtering, which is what a full scan is.
#[must_use]
pub fn needs_filtering(schema: &TableSchema, where_clause: &[RelationElement]) -> bool {
    if where_clause.is_empty() {
        return false;
    }
    let mut partition_fixed = 0_usize;
    for restriction in where_clause {
        let Operand::Column(named) = &restriction.obj else {
            return true;
        };
        let Some(column) = schema.column(named) else {
            return true;
        };
        let keyed = schema.is_partition_key(&column.name) || schema.is_clustering_key(&column.name);
        if !keyed {
            return true;
        }
        if schema.is_partition_key(&column.name)
            && matches!(
                restriction.oper,
                RelationOperator::Equal | RelationOperator::In
            )
        {
            partition_fixed += 1;
        }
    }
    partition_fixed < schema.partition.len()
}

/// One row a read is deciding about: its key values, and the value of every column of it.
#[derive(Debug, Clone)]
pub struct Candidate {
    /// The partition-key values, in key order.
    pub partition: Vec<CqlValue>,
    /// The clustering values, in key order.
    pub clustering: Vec<CqlValue>,
    /// The value of every column of the row, keyed by the column's stored name. A column no
    /// write has set holds [`CqlValue::Null`].
    pub values: ::std::collections::BTreeMap<String, CqlValue>,
}

/// Every row the table holds, as a read sees it: the key values spread back over the key
/// columns, and every other column either as stored or as null.
#[must_use]
pub fn materialise(schema: &TableSchema, rows: &TableRows) -> Vec<Candidate> {
    rows.iter()
        .map(|((partition, clustering), stored)| {
            let mut values = ::std::collections::BTreeMap::new();
            for (at, column) in schema.partition.iter().enumerate() {
                values.insert(
                    column.name.clone(),
                    partition.get(at).cloned().unwrap_or(CqlValue::Null),
                );
            }
            for (at, (column, _)) in schema.clustering.iter().enumerate() {
                values.insert(
                    column.name.clone(),
                    clustering.get(at).cloned().unwrap_or(CqlValue::Null),
                );
            }
            for column in &schema.columns {
                let held = stored
                    .cells
                    .get(&column.name)
                    .cloned()
                    .unwrap_or(CqlValue::Null);
                values.entry(column.name.clone()).or_insert(held);
            }
            Candidate {
                partition: partition.clone(),
                clustering: clustering.clone(),
                values,
            }
        })
        .collect()
}

/// The most values an `IN` restriction may compare against.
///
/// PUBLISHED: Amazon Keyspaces serves "a maximum of 100 values" in an `IN` relation (Amazon
/// Keyspaces quotas, `IN` clause), so a longer list is refused rather than walked — which also
/// bounds what one statement's own text can make a read cost.
pub const MAX_IN_VALUES: usize = 100;

/// The most value comparisons one statement's restrictions may cost.
///
/// CHOSEN: a bound on the PRODUCT a caller can ask for — the rows a table holds times the
/// restrictions a statement writes times the values each compares against — rather than on
/// each factor alone. Far above any read of a table this emulator holds
/// ([`super::rows::MAX_ROWS_PER_TABLE`] rows), and past it the statement is refused as
/// overloaded instead of running on.
pub const MAX_COMPARISONS: usize = 4_000_000;

/// The rows of `candidates` the statement's restrictions admit.
///
/// Every restriction is resolved ONCE — the column it names, that column's type, and the
/// values it compares against — and the rows are then walked a single time, so the cost is the
/// rows times the restrictions and is counted against [`MAX_COMPARISONS`] as it goes. A
/// restriction on a column the table does not have is refused rather than silently admitting
/// every row.
pub fn restricted(
    schema: &TableSchema,
    candidates: Vec<Candidate>,
    where_clause: &[RelationElement],
    bindings: &Bindings,
) -> Result<Vec<Candidate>, Refusal> {
    let mut tests: Vec<(String, RelationOperator, Vec<CqlValue>)> = Vec::new();
    for restriction in where_clause {
        let Operand::Column(named) = &restriction.obj else {
            return Err(Refusal::invalid(format!(
                "Unsupported restriction: {restriction}"
            )));
        };
        let column = schema.column(named).ok_or_else(|| {
            Refusal::invalid(format!("Undefined column name {}", spelled(named)))
        })?;
        let name = column.name.clone();
        let declared = column.declared.clone();
        let bound =
            bound_values(&restriction.value, &restriction.oper, &declared, &name, bindings)?;
        tests.push((name, restriction.oper.clone(), bound));
    }
    let cost: usize = tests.iter().map(|(_, _, bound)| bound.len().max(1)).sum();
    if cost.saturating_mul(candidates.len()) > MAX_COMPARISONS {
        return Err(Refusal::overloaded(format!(
            "this statement would compare more than the {MAX_COMPARISONS} values this data \
             plane reads for one read"
        )));
    }
    let mut admitted = Vec::new();
    for candidate in candidates {
        let kept = tests.iter().all(|(name, operator, bound)| {
            let held = candidate.values.get(name).cloned().unwrap_or(CqlValue::Null);
            admits(&held, operator, bound)
        });
        if kept {
            admitted.push(candidate);
        }
    }
    Ok(admitted)
}

/// The values one restriction compares against: one for a comparison, and the whole list for
/// an `IN` — bounded by [`MAX_IN_VALUES`], which is what the service serves.
fn bound_values(
    value: &Operand,
    operator: &RelationOperator,
    declared: &ColumnType,
    column: &str,
    bindings: &Bindings,
) -> Result<Vec<CqlValue>, Refusal> {
    if matches!(operator, RelationOperator::In) {
        let items: Vec<&Operand> = match value {
            Operand::Tuple(items) => items.iter().collect(),
            single => vec![single],
        };
        let mut bound = Vec::new();
        for item in items {
            match item {
                Operand::Set(values) | Operand::List(values) => {
                    for literal in values {
                        bound.push(super::parse_literal_text(literal, declared, column)?);
                    }
                }
                operand => bound.push(super::literal_value(operand, declared, column, bindings)?),
            }
            if bound.len() > MAX_IN_VALUES {
                return Err(Refusal::invalid(format!(
                    "Select on indexed columns and with IN clause for the PRIMARY KEY are not \
                     supported for more than {MAX_IN_VALUES} values"
                )));
            }
        }
        return Ok(bound);
    }
    Ok(vec![super::literal_value(value, declared, column, bindings)?])
}

/// Whether a held value satisfies one restriction.
fn admits(held: &CqlValue, operator: &RelationOperator, bound: &[CqlValue]) -> bool {
    let first = bound.first();
    match operator {
        RelationOperator::Equal => first.is_some_and(|value| held == value),
        RelationOperator::NotEqual => first.is_some_and(|value| held != value),
        RelationOperator::LessThan => first.is_some_and(|value| held < value),
        RelationOperator::LessThanOrEqual => first.is_some_and(|value| held <= value),
        RelationOperator::GreaterThan => first.is_some_and(|value| held > value),
        RelationOperator::GreaterThanOrEqual => first.is_some_and(|value| held >= value),
        RelationOperator::In => bound.contains(held),
        RelationOperator::Contains => match held {
            CqlValue::Elements(elements) => {
                first.is_some_and(|value| elements.iter().any(|element| element == value))
            }
            CqlValue::Entries(entries) => {
                first.is_some_and(|value| entries.iter().any(|(_, held)| held == value))
            }
            _ => false,
        },
        RelationOperator::ContainsKey => match held {
            CqlValue::Entries(entries) => {
                first.is_some_and(|value| entries.iter().any(|(key, _)| key == value))
            }
            _ => false,
        },
        RelationOperator::IsNot => !matches!(held, CqlValue::Null),
    }
}

/// Put the admitted rows in the order they are served in: partitions in the one total order
/// their key values have, and inside a partition the clustering order the table declared —
/// reversed when the reader asked for the opposite of that column's declared direction.
///
/// `ORDER BY` names a clustering column and a direction: the direction the column declared
/// serves the rows as they are stored, and the other one serves them reversed. A column that
/// is not a clustering column orders nothing, and is refused.
pub fn ordered(
    schema: &TableSchema,
    candidates: &mut [Candidate],
    order: Option<&OrderClause>,
) -> Result<(), Refusal> {
    let mut reversed = false;
    if let Some(order) = order {
        let position = schema
            .clustering
            .iter()
            .position(|(column, _)| names(&order.name, &column.name));
        let Some(position) = position else {
            return Err(Refusal::invalid(format!(
                "Order by is currently only supported on the clustered columns of the PRIMARY \
                 KEY, got {}",
                spelled(&order.name)
            )));
        };
        let declared_descending = schema.clustering[position].1;
        reversed = order.desc != declared_descending;
    }
    let directions = schema.clustering_directions();
    candidates.sort_by(|left, right| {
        left.partition.cmp(&right.partition).then_with(|| {
            clustering_order(&left.clustering, &right.clustering, &directions, reversed)
        })
    });
    Ok(())
}

/// The result the select clause asked for: the columns it named, in the order it named them,
/// with `*` serving every column of the table and `COUNT` serving the number of rows.
pub fn projected(
    schema: &TableSchema,
    candidates: &[Candidate],
    columns: &[SelectElement],
    limit: Option<i32>,
) -> Result<ResultSet, Refusal> {
    let kept: Vec<&Candidate> = match limit {
        Some(limit) if limit >= 0 => candidates
            .iter()
            .take(usize::try_from(limit).unwrap_or(0))
            .collect(),
        _ => candidates.iter().collect(),
    };
    // A count is the whole answer of the statement that asks for one: one row, one column.
    if let Some(counted) = counted_column(schema, columns) {
        return Ok(ResultSet {
            columns: vec![counted],
            rows: vec![vec![CqlValue::Integer(
                i128::try_from(kept.len()).unwrap_or(i128::MAX),
            )]],
        });
    }
    let mut selected: Vec<(ColumnSpec, String)> = Vec::new();
    for element in columns {
        match element {
            SelectElement::Star => {
                for column in schema.star() {
                    selected.push((
                        ColumnSpec {
                            keyspace: schema.keyspace.clone(),
                            table: schema.table.clone(),
                            name: column.name.clone(),
                            declared: column.declared.clone(),
                        },
                        column.name,
                    ));
                }
            }
            SelectElement::Column(named) => {
                let column = schema.column(&named.name).ok_or_else(|| {
                    Refusal::invalid(format!("Undefined column name {}", spelled(&named.name)))
                })?;
                selected.push((
                    ColumnSpec {
                        keyspace: schema.keyspace.clone(),
                        table: schema.table.clone(),
                        // A result reports the alias where the statement gave one, and the
                        // column's own name otherwise.
                        name: named
                            .alias
                            .as_ref()
                            .map_or_else(|| column.name.clone(), spelled),
                        declared: column.declared.clone(),
                    },
                    column.name.clone(),
                ));
            }
            SelectElement::Function(named) => {
                return Err(Refusal::invalid(format!(
                    "Unknown function {}",
                    spelled(&named.name)
                )));
            }
        }
    }
    let rows = kept
        .iter()
        .map(|candidate| {
            selected
                .iter()
                .map(|(_, name)| candidate.values.get(name).cloned().unwrap_or(CqlValue::Null))
                .collect()
        })
        .collect();
    Ok(ResultSet {
        columns: selected.into_iter().map(|(spec, _)| spec).collect(),
        rows,
    })
}

/// The column a `COUNT` select serves its one row in, or `None` for a select that counts
/// nothing.
fn counted_column(schema: &TableSchema, columns: &[SelectElement]) -> Option<ColumnSpec> {
    let [SelectElement::Function(named)] = columns else {
        return None;
    };
    let function = spelled(&named.name).to_ascii_lowercase().replace(' ', "");
    function.starts_with("count(").then(|| ColumnSpec {
        keyspace: schema.keyspace.clone(),
        table: schema.table.clone(),
        name: named.alias.as_ref().map_or_else(
            || "count".to_string(),
            spelled,
        ),
        declared: ColumnType::BigInt,
    })
}

/// The rows of a catalog view the statement's restrictions admit, and the columns it selected.
///
/// A view is a projection of this service's own state rather than stored rows
/// (`super::system_catalog`), so a read of one is answered here: the same comparison per
/// column, by the column's own type, and the same select clause.
pub fn view_result(
    view: &ResultSet,
    columns: &[SelectElement],
    where_clause: &[RelationElement],
    limit: Option<i32>,
    bindings: &Bindings,
) -> Result<ResultSet, Refusal> {
    let mut admitted: Vec<&Vec<CqlValue>> = view.rows.iter().collect();
    for restriction in where_clause {
        let Operand::Column(named) = &restriction.obj else {
            return Err(Refusal::invalid(format!(
                "Unsupported restriction: {restriction}"
            )));
        };
        let at = view
            .columns
            .iter()
            .position(|column| names(named, &column.name))
            .ok_or_else(|| {
                Refusal::invalid(format!("Undefined column name {}", spelled(named)))
            })?;
        let declared = view.columns[at].declared.clone();
        let name = view.columns[at].name.clone();
        let bound = bound_values(&restriction.value, &restriction.oper, &declared, &name, bindings)?;
        admitted.retain(|row| {
            let held = row.get(at).cloned().unwrap_or(CqlValue::Null);
            admits(&held, &restriction.oper, &bound)
        });
    }
    if let Some(limit) = limit.filter(|limit| *limit >= 0) {
        admitted.truncate(usize::try_from(limit).unwrap_or(0));
    }
    // Which columns of the view travel: every one for `*`, and the named ones otherwise.
    let mut selected: Vec<usize> = Vec::new();
    for element in columns {
        match element {
            SelectElement::Star => selected.extend(0..view.columns.len()),
            SelectElement::Column(named) => {
                let at = view
                    .columns
                    .iter()
                    .position(|column| names(&named.name, &column.name))
                    .ok_or_else(|| {
                        Refusal::invalid(format!(
                            "Undefined column name {}",
                            spelled(&named.name)
                        ))
                    })?;
                selected.push(at);
            }
            SelectElement::Function(named) => {
                let function = spelled(&named.name).to_ascii_lowercase().replace(' ', "");
                if !function.starts_with("count(") {
                    return Err(Refusal::invalid(format!(
                        "Unknown function {}",
                        spelled(&named.name)
                    )));
                }
                return Ok(ResultSet {
                    columns: vec![ColumnSpec {
                        keyspace: view.columns.first().map_or_else(String::new, |column| {
                            column.keyspace.clone()
                        }),
                        table: view
                            .columns
                            .first()
                            .map_or_else(String::new, |column| column.table.clone()),
                        name: "count".to_string(),
                        declared: ColumnType::BigInt,
                    }],
                    rows: vec![vec![CqlValue::Integer(
                        i128::try_from(admitted.len()).unwrap_or(i128::MAX),
                    )]],
                });
            }
        }
    }
    Ok(ResultSet {
        columns: selected
            .iter()
            .map(|at| view.columns[*at].clone())
            .collect(),
        rows: admitted
            .iter()
            .map(|row| {
                selected
                    .iter()
                    .map(|at| row.get(*at).cloned().unwrap_or(CqlValue::Null))
                    .collect()
            })
            .collect(),
    })
}
