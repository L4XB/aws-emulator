// SPDX-License-Identifier: CC0-1.0

//! The SCHEMA a statement is read against: the columns of one table, which of them make its
//! key, and in which direction each clustering column orders a partition.
//!
//! Projected from the `schemaDefinition` the control plane stored for the table, so the data
//! plane and `GetTable` can never disagree about what a table's columns are: a column
//! `CreateTable` declared is a column a statement may name, one `UpdateTable` added is one too,
//! and a column neither declared is undefined for every statement.

use ::cql3_parser::common::{FQName, Identifier};

use super::rows::ColumnType;
use crate::state::Table;

/// One column of a table, with the type its values are read and written in.
#[derive(Debug, Clone)]
pub struct Column {
    /// The column's name as the schema declared it, which is the name a result reports.
    pub name: String,
    pub declared: ColumnType,
}

/// The schema of one table, in the shape a statement is resolved against.
#[derive(Debug, Clone)]
pub struct TableSchema {
    /// The keyspace the table belongs to, as the control plane holds its name.
    pub keyspace: String,
    /// The table's own name, as the control plane holds it.
    pub table: String,
    /// The partition-key columns, in the order the schema declares them: the columns whose
    /// values say WHICH partition a row belongs to.
    pub partition: Vec<Column>,
    /// The clustering columns, in the order the schema declares them, each with the direction
    /// it declared (`true` for `DESC`).
    pub clustering: Vec<(Column, bool)>,
    /// Every column of the table, in the order the schema declares them.
    pub columns: Vec<Column>,
    /// The names of the columns the schema declared static.
    pub statics: Vec<String>,
}

impl TableSchema {
    /// The schema of `table` in `keyspace`, or `None` for a table the control plane holds no
    /// schema for — which is every table the SERVICE owns, since Amazon Keyspaces publishes no
    /// column list for one.
    #[must_use]
    pub fn of(keyspace: &str, table: &Table) -> Option<Self> {
        let definition = table.schema_definition.as_ref()?;
        let column_of = |name: &str| Column {
            name: name.to_string(),
            declared: definition
                .all_columns
                .iter()
                .find(|column| column.name == name)
                .map_or(ColumnType::Text, |column| ColumnType::parse(&column.r#type)),
        };
        Some(Self {
            keyspace: keyspace.to_string(),
            table: table.table_name.clone(),
            partition: definition
                .partition_keys
                .iter()
                .map(|key| column_of(&key.name))
                .collect(),
            clustering: definition
                .clustering_keys
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|key| (column_of(&key.name), key.order_by.eq_ignore_ascii_case("DESC")))
                .collect(),
            columns: definition
                .all_columns
                .iter()
                .map(|column| Column {
                    name: column.name.clone(),
                    declared: ColumnType::parse(&column.r#type),
                })
                .collect(),
            statics: definition
                .static_columns
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|static_column| static_column.name.clone())
                .collect(),
        })
    }

    /// The column `named` names, or `None` for a column this table does not have.
    #[must_use]
    pub fn column(&self, named: &Identifier) -> Option<&Column> {
        self.columns
            .iter()
            .find(|column| names(named, &column.name))
    }

    /// Whether `named` names one of the partition-key columns.
    #[must_use]
    pub fn is_partition_key(&self, name: &str) -> bool {
        self.partition.iter().any(|column| column.name == name)
    }

    /// Whether `named` names one of the clustering columns.
    #[must_use]
    pub fn is_clustering_key(&self, name: &str) -> bool {
        self.clustering.iter().any(|(column, _)| column.name == name)
    }

    /// The direction every clustering column declared, in key order, which is the order a
    /// partition's rows are stored in.
    #[must_use]
    pub fn clustering_directions(&self) -> Vec<bool> {
        self.clustering
            .iter()
            .map(|(_, descending)| *descending)
            .collect()
    }

    /// The columns `SELECT *` returns, in the order CQL serves them: the partition key in key
    /// order, then the clustering columns in key order, then every other column by name.
    #[must_use]
    pub fn star(&self) -> Vec<Column> {
        let mut selected: Vec<Column> = self.partition.clone();
        selected.extend(self.clustering.iter().map(|(column, _)| column.clone()));
        let mut rest: Vec<Column> = self
            .columns
            .iter()
            .filter(|column| {
                !self.is_partition_key(&column.name) && !self.is_clustering_key(&column.name)
            })
            .cloned()
            .collect();
        rest.sort_by(|left, right| left.name.cmp(&right.name));
        selected.extend(rest);
        selected
    }
}

/// Whether the identifier `named` names the stored name `stored`.
///
/// A QUOTED identifier is the name as written — "quoted identifiers are case sensitive" — and
/// an unquoted one names a stored name whatever case either is written in, since CQL does not
/// distinguish an unquoted identifier by case.
#[must_use]
pub fn names(named: &Identifier, stored: &str) -> bool {
    match named {
        Identifier::Quoted(written) => written == stored,
        Identifier::Unquoted(written) => written.eq_ignore_ascii_case(stored),
    }
}

/// An identifier as the statement SPELLED it, which is what a refusal naming it carries.
#[must_use]
pub fn spelled(named: &Identifier) -> String {
    match named {
        Identifier::Quoted(written) | Identifier::Unquoted(written) => written.clone(),
    }
}

/// The keyspace and the table a statement's table name addresses: the IDENTIFIERS it named,
/// so the quoted/unquoted rule ([`names`]) governs them exactly as it governs a column, and
/// the text it spelled them with, which is what a refusal naming them carries.
///
/// A statement that names no keyspace addresses the one the session is using, which is a
/// STORED name — so it is carried as a quoted identifier, the form that names a stored name
/// exactly as written.
///
/// `None` for a statement that names no keyspace on a connection that is using none, which is
/// a statement addressing no table at all.
#[must_use]
pub fn addressed(name: &FQName, session_keyspace: Option<&str>) -> Option<Addressed> {
    let keyspace = match name.keyspace.as_ref() {
        Some(named) => named.clone(),
        None => Identifier::Quoted(session_keyspace?.to_string()),
    };
    Some(Addressed {
        keyspace_named: spelled(&keyspace),
        table_named: spelled(&name.name),
        keyspace,
        table: name.name.clone(),
    })
}

/// What a statement's table name addresses: the identifiers, and the text they were written
/// with.
#[derive(Debug, Clone)]
pub struct Addressed {
    /// The keyspace the statement named, or the session's own.
    pub keyspace: Identifier,
    /// The table the statement named.
    pub table: Identifier,
    /// The keyspace as the statement spelled it, which a refusal names it by.
    pub keyspace_named: String,
    /// The table as the statement spelled it.
    pub table_named: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an unquoted identifier names a stored name whatever case either is written in; a
    /// quoted one names the name exactly as written.
    #[test]
    fn an_identifier_names_a_stored_name_by_cqls_own_rule() {
        let rows: &[(&str, Identifier, &str, bool)] = &[
            ("the same spelling", Identifier::Unquoted("readings".into()), "readings", true),
            ("another case", Identifier::Unquoted("Readings".into()), "readings", true),
            ("a stored mixed case", Identifier::Unquoted("readings".into()), "Readings", true),
            ("another name", Identifier::Unquoted("sensors".into()), "readings", false),
            ("quoted, as written", Identifier::Quoted("Readings".into()), "Readings", true),
            ("quoted, another case", Identifier::Quoted("readings".into()), "Readings", false),
        ];
        for (case, named, stored, expected) in rows {
            let answered = names(named, stored);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected}, got {answered}"
            );
        }
    }

    /// RULE: a statement addresses the keyspace it named, and the one the session is using
    /// when it named none.
    #[test]
    fn a_table_name_addresses_the_keyspace_it_names_or_the_sessions() {
        /// One table name, the keyspace the session is using, and what the pair addresses.
        type Row<'a> = (&'a str, FQName, Option<&'a str>, Option<(&'a str, &'a str)>);
        let rows: &[Row<'_>] = &[
            (
                "a qualified name",
                FQName::new("shop", "orders"),
                None,
                Some(("shop", "orders")),
            ),
            (
                "a qualified name on a session using another keyspace",
                FQName::new("shop", "orders"),
                Some("other"),
                Some(("shop", "orders")),
            ),
            (
                "a bare name on a session using a keyspace",
                FQName::simple("orders"),
                Some("shop"),
                Some(("shop", "orders")),
            ),
            ("a bare name on a session using none", FQName::simple("orders"), None, None),
        ];
        for (case, name, session, expected) in rows {
            let answered = addressed(name, *session);
            let answered = answered
                .as_ref()
                .map(|addressed| {
                    (
                        addressed.keyspace_named.as_str(),
                        addressed.table_named.as_str(),
                    )
                });
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
