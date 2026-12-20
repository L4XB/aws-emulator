// SPDX-License-Identifier: CC0-1.0

//! What the HIVE DDL engine says about a column declaration whose type its grammar has no
//! production for.
//!
//! The statements Athena serves through that engine — `CREATE EXTERNAL TABLE` and the
//! `ALTER TABLE … ADD`/`REPLACE COLUMNS` forms — declare a column's type in HIVE's own type
//! names ([`super::hive_types::names_a_ddl_type`]). A text outside that vocabulary is no type
//! of the grammar, so the engine never gets as far as the metastore: it stops while it PARSES
//! the statement, the execution ends FAILED, and the catalog holds no record of what the
//! statement would have defined.
//!
//! The general parser this crate reads a submitted statement with reads a wider type
//! vocabulary than Hive's DDL does — it takes the SQL spelling of a type whose DDL name is
//! another — so a declaration the DDL grammar rejects parses here and has to be refused on the
//! declaration itself, which is what this module answers. WHERE the statement wrote that
//! declaration is read off the same lexer every other diagnostic of this crate reads a
//! submitted statement with ([`super::grammar`]), so the position and the tokens a diagnostic
//! names are the submitted statement's own.

use super::grammar::{position_of, significant_tokens};
use super::hive_types;
use super::statement::{CatalogStatement, DeclaredColumn, Position};
use super::Failure;

/// Why the Hive DDL engine will not perform `statement`, or `None` when every column it
/// declares names a type that grammar declares a column with.
///
/// Answered for every statement that DECLARES a column type — a table definition, whose
/// partition columns are declarations too, and a change of a table's column list — and
/// `None` for every other statement, which declares none.
#[must_use]
pub fn refusal(statement: &CatalogStatement, sql: &str) -> Option<Failure> {
    let declared: Vec<&DeclaredColumn> = match statement {
        CatalogStatement::CreateExternalTable(table) => table
            .columns
            .iter()
            .chain(table.partition_columns.iter())
            .collect(),
        CatalogStatement::ChangeTableColumns(change) => change.columns.iter().collect(),
        _ => return None,
    };
    let unreadable = declared
        .iter()
        .find(|column| !hive_types::names_a_ddl_type(&column.data_type))?;
    Some(Failure::hive_column_type_unreadable(&parse_stop(
        sql,
        &unreadable.data_type,
    )))
}

/// Where the parser stopped reading a statement, and the tokens it stopped on: what a parse
/// diagnostic names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseStop {
    /// Where in the submitted text the reading stopped.
    pub at: Position,
    /// The tokens from there on, as the submitted text wrote them, as many of them as a
    /// diagnostic names ([`TOKENS_NAMED`]) — the text having run out is named by
    /// [`END_OF_TEXT`].
    pub near: Vec<String>,
}

/// How many tokens from the stop a parse diagnostic names.
///
/// Source: the parser's own diagnostic for input it cannot recognise, which quotes the token
/// it stopped on and the two after it.
const TOKENS_NAMED: usize = 3;

/// What the diagnostic names where the submitted text ran out before those tokens did.
pub const END_OF_TEXT: &str = "<EOF>";

/// Where the DDL grammar stopped on the type text `data_type`, and the tokens it stopped on.
///
/// The stop is at the FIRST word the declaration wrote that type's own first word as: a
/// declaration carries its type after the column's name, and the type is what the grammar had
/// no production for. Text the type's word cannot be found in at all — a statement whose
/// reading made that declaration readable before it was parsed
/// ([`super::hive_column_types`]) — stops where a statement begins, which is where a reading
/// that read no token of it stopped.
fn parse_stop(sql: &str, data_type: &str) -> ParseStop {
    let tokens = significant_tokens(sql);
    let head = data_type
        .trim()
        .split(|character: char| character.is_whitespace() || character == '(' || character == '<')
        .find(|word| !word.is_empty())
        .unwrap_or(data_type);
    let from = tokens
        .iter()
        .position(|token| token.token.to_string().eq_ignore_ascii_case(head));
    let Some(from) = from else {
        return ParseStop {
            at: Position::START,
            near: vec![data_type.to_string()],
        };
    };
    let at = tokens.get(from).map_or(Position::START, position_of);
    let near: Vec<String> = (from..from + TOKENS_NAMED)
        .map(|position| {
            tokens
                .get(position)
                .map_or_else(|| END_OF_TEXT.to_string(), |token| token.token.to_string())
        })
        .collect();
    ParseStop { at, near }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::catalog_sql::statement::{ColumnChange, ExternalTable, Relation};

    /// One declared column.
    fn column(name: &str, data_type: &str) -> DeclaredColumn {
        DeclaredColumn {
            name: name.to_string(),
            data_type: data_type.to_string(),
            comment: None,
        }
    }

    /// The relation every statement below declares.
    fn relation() -> Relation {
        Relation {
            catalog: "awsdatacatalog".to_string(),
            database: "shop".to_string(),
            table: "t".to_string(),
            written: "shop.t".to_string(),
            at: Position::START,
        }
    }

    /// A table definition declaring `columns`, with `partitioned` as its partition keys.
    fn definition(
        columns: Vec<DeclaredColumn>,
        partitioned: Vec<DeclaredColumn>,
    ) -> CatalogStatement {
        CatalogStatement::CreateExternalTable(ExternalTable {
            target: relation(),
            if_not_exists: false,
            columns,
            partition_columns: partitioned,
            location: Some("s3://b/p/".to_string()),
            serde_library: None,
            serde_parameters: Vec::new(),
            table_properties: Vec::new(),
            storage: None,
            comment: None,
        })
    }

    /// RULE: a Hive DDL statement whose column declaration names a type that grammar does not
    /// declare a column with is refused on that declaration, and one whose declarations are
    /// all of that vocabulary is performed.
    ///
    /// The rows differ along which statement declares the type, where in the column list the
    /// declaration sits (a plain column, a partition key), the type itself, and the
    /// declarations the grammar takes.
    #[test]
    fn a_declaration_outside_the_ddl_vocabulary_is_refused_on_the_declaration() {
        // (case, the statement, the submitted text, the message the refusal carries)
        let cases: Vec<(&str, CatalogStatement, &str, Option<&str>)> = vec![
            (
                "every declaration of the DDL's own vocabulary",
                definition(
                    vec![column("v", "float"), column("label", "string")],
                    Vec::new(),
                ),
                "CREATE EXTERNAL TABLE shop.t (v FLOAT, label STRING) LOCATION 's3://b/p/'",
                None,
            ),
            (
                "the SQL spelling of a type whose DDL name is another",
                definition(vec![column("v", "real")], Vec::new()),
                "CREATE EXTERNAL TABLE shop.t (v REAL) LOCATION 's3://b/p/'",
                Some(
                    "FAILED: ParseException line 1:33 cannot recognize input near 'REAL' ')' \
                     'LOCATION' in column type",
                ),
            ),
            (
                "a partition key declared with such a type",
                definition(vec![column("v", "int")], vec![column("rate", "real")]),
                "CREATE EXTERNAL TABLE shop.t (v INT) PARTITIONED BY (rate REAL) LOCATION \
                 's3://b/p/'",
                Some(
                    "FAILED: ParseException line 1:59 cannot recognize input near 'REAL' ')' \
                     'LOCATION' in column type",
                ),
            ),
            (
                "a collection whose element is written in that vocabulary",
                definition(vec![column("rates", "array<real>")], Vec::new()),
                "CREATE EXTERNAL TABLE shop.t (rates ARRAY<REAL>) LOCATION 's3://b/p/'",
                Some(
                    "FAILED: ParseException line 1:37 cannot recognize input near 'ARRAY' '<' \
                     'REAL' in column type",
                ),
            ),
            (
                "a column list change declaring such a type",
                CatalogStatement::ChangeTableColumns(ColumnChange {
                    target: relation(),
                    columns: vec![column("rate", "real")],
                    replaces: false,
                }),
                "ALTER TABLE shop.t ADD COLUMNS (rate REAL)",
                Some(
                    "FAILED: ParseException line 1:38 cannot recognize input near 'REAL' ')' \
                     '<EOF>' in column type",
                ),
            ),
            (
                "a column list change of the DDL's own vocabulary",
                CatalogStatement::ChangeTableColumns(ColumnChange {
                    target: relation(),
                    columns: vec![column("rate", "double")],
                    replaces: false,
                }),
                "ALTER TABLE shop.t ADD COLUMNS (rate DOUBLE)",
                None,
            ),
            (
                "a statement that declares no column type at all",
                CatalogStatement::DropTable {
                    target: relation(),
                    if_exists: false,
                },
                "DROP TABLE shop.t",
                None,
            ),
        ];

        for (case, statement, sql, expected) in &cases {
            let refused = refusal(statement, sql);
            let actual = refused.as_ref().map(|failure| failure.message.as_str());
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
