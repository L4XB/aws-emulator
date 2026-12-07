// SPDX-License-Identifier: CC0-1.0

//! Running ONE statement against this service's own state: which table it addresses, whether
//! that table is there, and what reading or writing it answers.
//!
//! The state is the control plane's own
//! ([`crate::state::ComAmazonawsKeyspacesKeyspacesserviceState`]) — there is no second copy of
//! a keyspace, a table or a schema for the data plane to drift from. A statement therefore sees
//! exactly what `GetKeyspace` and `GetTable` report: a keyspace `CreateKeyspace` created, a
//! table `CreateTable` created with the schema it declared, and nothing a `Delete*` has taken
//! away. Every run begins by materialising the status transitions the clock already owes
//! ([`crate::state::ComAmazonawsKeyspacesKeyspacesserviceState::settle`]), the same way every
//! control-plane handler does, so the table a create has finished making is the table a
//! statement finds.
//!
//! What a statement cannot find it is refused for: a keyspace this Region does not hold, and a
//! table the keyspace does not have — the `unconfigured table <keyspace>.<table>` of an invalid
//! query, answered BEFORE any mutation is applied, so a refused write stores nothing.

use ::std::time::SystemTime;

use ::cql3_parser::cassandra_statement::CassandraStatement;
use ::cql3_parser::select::Select;

use super::protocol::ColumnSpec;
use super::read::{materialise, needs_filtering, ordered, projected, restricted, view_result};
use super::rows::TableRows;
use super::schema::{addressed, names, spelled, Addressed, TableSchema};
use super::system_catalog::{system_view, NodeIdentity};
use super::write::{apply_delete, apply_insert, apply_update};
use super::{Answer, Bindings, Refusal};
use crate::state::{
    is_service_managed_keyspace, ComAmazonawsKeyspacesKeyspacesserviceState, Keyspace,
};

/// The statements this data plane runs, against the state of one Region.
#[derive(Clone)]
pub struct Executor {
    /// This service's own store, in the shared engine: the one the control plane writes.
    pub keyspaces: ::engine::ServiceState<ComAmazonawsKeyspacesKeyspacesserviceState>,
    /// Which node and which Region this plane answers as.
    pub node: NodeIdentity,
}

impl ::std::fmt::Debug for Executor {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("Executor")
            .field("region", &self.node.data_centre)
            .finish_non_exhaustive()
    }
}

impl Executor {
    /// Run `statement` for a connection using `session_keyspace`, with the values the client
    /// bound to it.
    pub fn run(
        &self,
        statement: &CassandraStatement,
        session_keyspace: Option<&str>,
        bindings: &Bindings,
    ) -> Answer {
        let now = SystemTime::now();
        match statement {
            CassandraStatement::Select(select) => self.select(select, session_keyspace, bindings),
            CassandraStatement::Insert(insert) => self.write(
                &insert.table_name,
                session_keyspace,
                |schema, rows| apply_insert(schema, rows, insert, bindings, now),
            ),
            CassandraStatement::Update(update) => self.write(
                &update.table_name,
                session_keyspace,
                |schema, rows| apply_update(schema, rows, update, bindings, now),
            ),
            CassandraStatement::Delete(delete) => self.write(
                &delete.table_name,
                session_keyspace,
                |schema, rows| apply_delete(schema, rows, delete, bindings),
            ),
            CassandraStatement::Use(named) => self.use_keyspace(named),
            // A batch's own statements arrive as statements of their own, each with the batch
            // marker on it, so the batch boundaries themselves apply nothing.
            CassandraStatement::ApplyBatch => Answer::Void,
            CassandraStatement::Unknown(text) => {
                Answer::Refused(Refusal::syntax(format!("line 1:0 no viable alternative at input '{text}'")))
            }
            other => Answer::Refused(Refusal::invalid(format!(
                "{} is not a statement this data plane serves",
                first_words(&other.to_string())
            ))),
        }
    }

    /// Answer a `SELECT`: the rows of the table it names that its restrictions admit, in the
    /// order its clustering keys and `ORDER BY` put them in.
    fn select(
        &self,
        select: &Select,
        session_keyspace: Option<&str>,
        bindings: &Bindings,
    ) -> Answer {
        let Some(addressed) = addressed(&select.table_name, session_keyspace) else {
            return Answer::Refused(Refusal::no_keyspace());
        };
        let (keyspace_named, table_named) =
            (addressed.keyspace_named.clone(), addressed.table_named.clone());
        let mut store = self.keyspaces.lock();
        store.settle(SystemTime::now());
        let resolved = match self.resolve(&store, &addressed) {
            Ok(resolved) => resolved,
            Err(refusal) => return Answer::Refused(refusal),
        };
        // A catalog view is a projection of this service's state rather than stored rows, so
        // it is read without materialising anything.
        if let Some(view) = system_view(&resolved.keyspace, &resolved.table, &store, &self.node) {
            return match view_result(
                &view,
                &select.columns,
                &select.where_clause,
                select.limit,
                bindings,
            ) {
                Ok(result) => Answer::Rows(result),
                Err(refusal) => Answer::Refused(refusal),
            };
        }
        // The schema and the rows this read answers from, taken out of the store before the
        // read itself, which needs no guard: a read changes nothing, so nothing of it has to
        // happen while the store is held.
        let (schema, mut rows) = {
            let Some(keyspace) = store.keyspace(&self.node.data_centre, &resolved.keyspace) else {
                return Answer::Refused(Refusal::keyspace_missing(&keyspace_named));
            };
            let Some(table) = keyspace.tables.get(&resolved.table) else {
                return Answer::Refused(Refusal::unconfigured(&keyspace_named, &table_named));
            };
            // A table the SERVICE owns publishes no column list, so there is no column to
            // project and no row to serve from it: a catalog view this plane holds no
            // projection of is refused rather than answered with an empty success, which a
            // client would read as "nothing stored".
            match TableSchema::of(&resolved.keyspace, table) {
                Some(schema) => (schema, table.rows.clone()),
                None => {
                    return Answer::Refused(Refusal::invalid(format!(
                        "{}.{} is a catalog view this data plane does not serve",
                        resolved.keyspace, resolved.table
                    )));
                }
            }
        };
        drop(store);
        // CQL serves a restricted read from the key alone: a restriction the key cannot answer
        // means scanning and filtering rows, which the statement has to ask for.
        if needs_filtering(&schema, &select.where_clause) && !select.filtering {
            return Answer::Refused(Refusal::invalid(
                "Cannot execute this query as it might involve data filtering and thus may have \
                 unpredictable performance. If you want to execute this query despite the \
                 performance unpredictability, use ALLOW FILTERING",
            ));
        }
        rows.expire(SystemTime::now());
        let candidates = materialise(&schema, &rows);
        let mut admitted = match restricted(&schema, candidates, &select.where_clause, bindings) {
            Ok(admitted) => admitted,
            Err(refusal) => return Answer::Refused(refusal),
        };
        if let Err(refusal) = ordered(&schema, &mut admitted, select.order.as_ref()) {
            return Answer::Refused(refusal);
        }
        match projected(&schema, &admitted, &select.columns, select.limit) {
            Ok(result) => Answer::Rows(result),
            Err(refusal) => Answer::Refused(refusal),
        }
    }

    /// Apply a write to the table `name` addresses, with the store's guard held for the whole
    /// of it: the table is resolved, the write is applied by `apply`, and the rows the clock
    /// owed an expiry are dropped first so a write never reads an expired row as present.
    fn write<F>(
        &self,
        name: &::cql3_parser::common::FQName,
        session_keyspace: Option<&str>,
        apply: F,
    ) -> Answer
    where
        F: FnOnce(&TableSchema, &mut TableRows) -> Result<Answer, Refusal>,
    {
        let Some(addressed) = addressed(name, session_keyspace) else {
            return Answer::Refused(Refusal::no_keyspace());
        };
        let (keyspace_named, table_named) =
            (addressed.keyspace_named.clone(), addressed.table_named.clone());
        let now = SystemTime::now();
        let mut store = self.keyspaces.lock();
        store.settle(now);
        let resolved = match self.resolve(&store, &addressed) {
            Ok(resolved) => resolved,
            Err(refusal) => return Answer::Refused(refusal),
        };
        // The service's own keyspaces take no write at all: they are the catalog, and a
        // caller's statement never changes one.
        if is_service_managed_keyspace(&resolved.keyspace) {
            return Answer::Refused(Refusal::invalid(format!(
                "{} keyspace is not user-modifiable",
                resolved.keyspace
            )));
        }
        let region = self.node.data_centre.clone();
        let Some(keyspace) = store.keyspace_mut(&region, &resolved.keyspace) else {
            return Answer::Refused(Refusal::keyspace_missing(&keyspace_named));
        };
        let Some(table) = keyspace.tables.get_mut(&resolved.table) else {
            return Answer::Refused(Refusal::unconfigured(&keyspace_named, &table_named));
        };
        let Some(schema) = TableSchema::of(&resolved.keyspace, table) else {
            return Answer::Refused(Refusal::unconfigured(&keyspace_named, &table_named));
        };
        table.rows.expire(now);
        match apply(&schema, &mut table.rows) {
            Ok(answer) => answer,
            Err(refusal) => Answer::Refused(refusal),
        }
    }

    /// Answer a `USE`: the keyspace the connection addresses from now on, or the refusal for a
    /// keyspace this Region does not hold.
    fn use_keyspace(&self, named: &::cql3_parser::common::Identifier) -> Answer {
        let mut store = self.keyspaces.lock();
        store.settle(SystemTime::now());
        match stored_keyspace(&store, &self.node.data_centre, named) {
            Some(stored) => Answer::SetKeyspace(stored),
            None => Answer::Refused(Refusal::keyspace_missing(&spelled(named))),
        }
    }

    /// The VARIABLES a prepared statement takes: one per `?` it carries, named and typed as
    /// the column it was written for.
    ///
    /// Walked in the SAME order the statement's own run resolves its parameters in — the
    /// assignments of an update before its restrictions, an insert's columns in the order it
    /// names them — so the value a client binds first is the value the first `?` is read as.
    /// A statement naming a table this Region does not hold is refused here, exactly as
    /// running it would be.
    pub fn prepared_variables(
        &self,
        statement: &CassandraStatement,
        session_keyspace: Option<&str>,
    ) -> Result<Vec<ColumnSpec>, Refusal> {
        use ::cql3_parser::common::{Identifier, Operand};
        use ::cql3_parser::insert::InsertValues;
        use ::cql3_parser::update::AssignmentOperator;

        /// The column and the operand of one restriction, for a restriction that names a
        /// column at all.
        fn restricted_operand(
            restriction: &::cql3_parser::common::RelationElement,
        ) -> Option<(Identifier, &Operand)> {
            match &restriction.obj {
                Operand::Column(named) => Some((named.clone(), &restriction.value)),
                _ => None,
            }
        }

        let (name, operands): (&::cql3_parser::common::FQName, Vec<(Identifier, &Operand)>) =
            match statement {
                CassandraStatement::Select(select) => (
                    &select.table_name,
                    select
                        .where_clause
                        .iter()
                        .filter_map(restricted_operand)
                        .collect(),
                ),
                CassandraStatement::Insert(insert) => {
                    let values: Vec<(Identifier, &Operand)> = match &insert.values {
                        InsertValues::Values(operands) => insert
                            .columns
                            .iter()
                            .cloned()
                            .zip(operands.iter())
                            .collect(),
                        InsertValues::Json(_) => Vec::new(),
                    };
                    (&insert.table_name, values)
                }
                CassandraStatement::Update(update) => {
                    let mut operands: Vec<(Identifier, &Operand)> = update
                        .assignments
                        .iter()
                        .map(|assignment| {
                            let operand = match &assignment.operator {
                                None => &assignment.value,
                                Some(AssignmentOperator::Plus(operand))
                                | Some(AssignmentOperator::Minus(operand)) => operand,
                            };
                            (assignment.name.column.clone(), operand)
                        })
                        .collect();
                    operands.extend(update.where_clause.iter().filter_map(restricted_operand));
                    operands.extend(update.if_clause.iter().filter_map(restricted_operand));
                    (&update.table_name, operands)
                }
                CassandraStatement::Delete(delete) => {
                    let mut operands: Vec<(Identifier, &Operand)> = delete
                        .where_clause
                        .iter()
                        .filter_map(restricted_operand)
                        .collect();
                    operands.extend(delete.if_clause.iter().filter_map(restricted_operand));
                    (&delete.table_name, operands)
                }
                // Every other statement takes no bound value.
                _ => return Ok(Vec::new()),
            };
        let Some(addressed) = addressed(name, session_keyspace) else {
            return Err(Refusal::no_keyspace());
        };
        let store = self.keyspaces.lock();
        let resolved = self.resolve(&store, &addressed)?;
        let Some(keyspace) = store.keyspace(&self.node.data_centre, &resolved.keyspace) else {
            return Err(Refusal::keyspace_missing(&addressed.keyspace_named));
        };
        let Some(table) = keyspace.tables.get(&resolved.table) else {
            return Err(Refusal::unconfigured(
                &addressed.keyspace_named,
                &addressed.table_named,
            ));
        };
        let Some(schema) = TableSchema::of(&resolved.keyspace, table) else {
            return Ok(Vec::new());
        };
        let mut variables = Vec::new();
        for (named, operand) in operands {
            let Some(column) = schema.column(&named) else {
                continue;
            };
            for _ in 0..parameters_in(operand) {
                variables.push(ColumnSpec {
                    keyspace: schema.keyspace.clone(),
                    table: schema.table.clone(),
                    name: column.name.clone(),
                    declared: column.declared.clone(),
                });
            }
        }
        Ok(variables)
    }

    /// The STORED names of the keyspace and table a statement addressed.
    ///
    /// A statement names a keyspace and a table the way CQL names any identifier — an unquoted
    /// one whatever case either is written in, a quoted one exactly as written — so both are
    /// resolved through the ONE reading of that rule ([`super::schema::names`]), the same one a
    /// column name is resolved through, and everything downstream works on the stored names.
    fn resolve(
        &self,
        store: &ComAmazonawsKeyspacesKeyspacesserviceState,
        addressed: &Addressed,
    ) -> Result<Resolved, Refusal> {
        let keyspace = stored_keyspace(store, &self.node.data_centre, &addressed.keyspace)
            .ok_or_else(|| Refusal::keyspace_missing(&addressed.keyspace_named))?;
        let held = store
            .keyspace(&self.node.data_centre, &keyspace)
            .ok_or_else(|| Refusal::keyspace_missing(&addressed.keyspace_named))?;
        let table = stored_table(&held, &addressed.table).ok_or_else(|| {
            Refusal::unconfigured(&addressed.keyspace_named, &addressed.table_named)
        })?;
        Ok(Resolved { keyspace, table })
    }
}

/// The stored names a statement's identifiers resolved to.
struct Resolved {
    keyspace: String,
    table: String,
}

/// The stored name of the keyspace `named` names in `region`, or `None` for a keyspace that
/// Region does not hold.
fn stored_keyspace(
    store: &ComAmazonawsKeyspacesKeyspacesserviceState,
    region: &str,
    named: &::cql3_parser::common::Identifier,
) -> Option<String> {
    store
        .keyspaces(region)
        .iter()
        .find(|keyspace| names(named, &keyspace.name))
        .map(|keyspace| keyspace.name.clone())
}

/// The stored name of the table `named` names in `keyspace`, or `None` for a table it does not
/// have.
fn stored_table(
    keyspace: &Keyspace,
    named: &::cql3_parser::common::Identifier,
) -> Option<String> {
    keyspace
        .tables
        .keys()
        .find(|table| names(named, table))
        .cloned()
}

/// How many values a client has to bind for one operand: one per `?` or `:name` in it, in the
/// order they appear — a tuple of markers takes one value per marker.
///
/// The walk is bounded by [`MAX_OPERAND_DEPTH`]: a statement may nest tuples as deeply as it
/// likes, and a value this walk cannot reach takes no bound value rather than another frame of
/// stack.
fn parameters_in(operand: &::cql3_parser::common::Operand) -> usize {
    parameters_within(operand, 0)
}

/// How deep the walk over one operand goes before it stops counting.
///
/// CHOSEN: a bound on what CALLER-supplied text can cost, not a property of CQL — no statement
/// a client writes nests markers anywhere near this deep, and the walk is over a tree the
/// client chose the shape of.
const MAX_OPERAND_DEPTH: usize = 32;

fn parameters_within(operand: &::cql3_parser::common::Operand, depth: usize) -> usize {
    use ::cql3_parser::common::Operand;
    if depth >= MAX_OPERAND_DEPTH {
        return 0;
    }
    match operand {
        Operand::Param(_) => 1,
        Operand::Tuple(items) => items
            .iter()
            .map(|item| parameters_within(item, depth + 1))
            .sum(),
        _ => 0,
    }
}

/// The first words of a statement, which is what a refusal names the statement kind by.
fn first_words(statement: &str) -> String {
    statement
        .split_whitespace()
        .take(2)
        .collect::<Vec<&str>>()
        .join(" ")
}
