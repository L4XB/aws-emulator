// SPDX-License-Identifier: CC0-1.0

//! The SQL a task's analytics operator RUNS, and the object a statement that COPIES its result
//! out writes.
//!
//! # The rule this module implements
//!
//! A workflow definition "defines the workflow structure using supported Amazon Web Services
//! operators and tasks" with "operator configurations" in it (`smithy_query(query="doc",
//! shape="CreateWorkflowRequest", member="DefinitionS3Location")`), and a task whose operator
//! runs a QUERY declares the statements it runs as its own configuration — the `sql` parameter
//! every Apache Airflow SQL operator takes. A run executes such a task by RUNNING those
//! statements, so a statement that copies its result into Amazon S3 leaves that object behind
//! and a statement the engine refuses is work the task did not complete.
//!
//! Nothing of the SQL is matched on as text: a statement is PARSED with this workspace's SQL
//! parser ([`::sqlparser`], in the dialect of the engine the statements run on) and RUN on this
//! workspace's in-process SQL engine
//! ([`::service_common::sql_wire_planes::sql_engine::DatabaseEngine`], a bounded, confined,
//! in-memory SQLite database) — so what a statement answers is what an engine computed over the
//! values in it, and what a statement refuses is the engine's own message.
//!
//! A `COPY … TO '<uri>'` whose target is an Amazon S3 address is the one statement this module
//! carries out ITSELF rather than handing to the engine: the engine has no object store, and
//! the object is the task's whole externally visible effect. The result of the query it copies
//! is laid out as the separated values the statement asks for — by the tree's one writer of
//! that format ([`::service_common::catalog_table_rows::object_text`]) — and written through
//! the same door a task's command-line transfer writes through ([`super::run_object_cli`]), as
//! the workflow's execution role, so the object carries the bucket's own default encryption and
//! is read back by Amazon S3's own operations, and a write the permissions in force withhold is
//! a task that failed.
//!
//! A task whose CONNECTION carries no Amazon Web Services credentials
//! ([`super::declared_connections`]) has nothing to sign that write with, so the copy is not
//! made at all and the statement reports what the client reports when it can locate no
//! credential.
//!
//! # Bounds
//!
//! The statements of ONE task are bounded: how many of them are read at all
//! ([`MAX_DECLARED_STATEMENTS`]), how many bytes one copied object may carry
//! ([`super::run_object_cli::MAX_TRANSFERRED_BYTES`], the bound on every object a task writes),
//! and the engine's own ceilings on one statement (its deadline, its row and byte budgets).
//! What EVERY task of every plan one request builds may spend together is the request's own
//! budget ([`super::workflow_execution::WorkBudget`]), which this module spends one statement at
//! a time: a plan past it performs no further statement at all. The engine is in memory and
//! opened per task, so one task's tables never reach another and nothing is written to a host
//! file.

use ::service_common::aws_s3_cli::{self as cli, ObjectAddress};
use ::service_common::catalog_table_rows::{object_text, TextFormat};
use ::service_common::sql_wire_planes::sql_engine::{
    Cell, DatabaseEngine, EngineView, ResultSet,
};

use super::run_object_cli::RunObjectAccess;
use super::workflow_execution::WorkBudget;

/// How many statements of one task's `sql` are read and run.
///
/// THE NUMBER IS THE EMULATOR'S, not a published limit: the statements are caller-supplied and
/// each one is run, so what one task asks of this process is bounded. It is set well past the
/// handful of statements a task's configuration declares.
pub const MAX_DECLARED_STATEMENTS: usize = 32;

/// How the statement addresses an object in Amazon S3: the scheme a DuckDB `COPY … TO` target
/// names a bucket with.
const S3_SCHEME_PREFIX: &str = "s3://";

/// The format name a copy asks for when it writes comma-separated values.
const CSV_FORMAT: &str = "csv";

/// The media type the written document is stored under, which is the one that format is served
/// as.
const CSV_MEDIA_TYPE: Option<&str> = Some("text/csv");

/// What running ONE task's declared statements came to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PerformedStatements {
    /// Whether a statement was RUN and did not complete: the engine refused it, or the object
    /// its copy asked for was not written. `false` for a task whose statements all ran.
    pub failed: bool,
    /// What the failing statement REPORTED: the engine's own message, or the object store's,
    /// in its own words. `None` where nothing failed.
    pub diagnostic: Option<String>,
    /// What running them WROTE, as the lines the task's log stream carries: one line per
    /// statement that copied an object out, naming the object it wrote.
    pub output: Vec<String>,
}

/// Run the statements `sql` declares, and answer what that came to.
///
/// `access` is what the copies reach and who makes them ([`super::run_object_cli`]), with the
/// credential the task's connection carries already decided by the caller — `None` for a run
/// planned where this emulator holds no object store at all, whose copies then write nothing.
///
/// `budget` is what every task of every plan THIS REQUEST builds may spend together
/// ([`WorkBudget`]): each statement is charged to it, and a request that has spent it performs
/// no further statement, which states no outcome for the task rather than failing it.
///
/// BLOCKING: the engine runs each statement on the calling thread, inside the engine's own
/// statement deadline; the caller performs a plan build off the async executor
/// ([`crate::ops::start_workflow_run`]).
#[must_use]
pub fn performed_statements(
    sql: &str,
    access: Option<&RunObjectAccess>,
    budget: &WorkBudget,
) -> PerformedStatements {
    let engine = match DatabaseEngine::open() {
        Ok(engine) => engine,
        // The engine this emulator runs a task's statements on did not start, so the task's own
        // work was NOT carried out: it is reported as work that did not complete, in the
        // engine's own words, rather than as a task that ran.
        Err(refused) => {
            return PerformedStatements {
                failed: true,
                diagnostic: Some(refused.message),
                output: Vec::new(),
            }
        }
    };
    let mut view = EngineView::default();
    let mut performed = PerformedStatements::default();
    let Some(statements) = declared_statements(sql) else {
        // A text the parser cannot read at all is handed to the engine AS THE DEFINITION WROTE
        // IT, which is what answers the syntax error the client reads.
        if budget.spend_statement() {
            if let Err(refused) = engine.execute_as(&mut view, sql) {
                performed.failed = true;
                performed.diagnostic = Some(refused.message);
            }
        }
        return performed;
    };
    for statement in statements {
        // What one request's plan builds may spend together: a request that has spent it runs
        // no further statement.
        if !budget.spend_statement() {
            break;
        }
        match performed_statement(&engine, &mut view, &statement, access) {
            Ok(Some(wrote)) => performed.output.push(wrote),
            Ok(None) => {}
            Err(reported) => {
                performed.failed = true;
                performed.diagnostic = Some(reported);
                // A statement that did not complete ends the task: what comes after it was
                // never run, exactly as a client's own script stops at the failing statement.
                break;
            }
        }
    }
    performed
}

/// The statements `sql` declares, as the parser reads them — at most
/// [`MAX_DECLARED_STATEMENTS`], read ONCE and carried as the parser's own reading of them.
///
/// `None` for a text the parser cannot read at all, which is one statement as the definition
/// wrote it.
fn declared_statements(sql: &str) -> Option<Vec<::sqlparser::ast::Statement>> {
    let dialect = ::sqlparser::dialect::DuckDbDialect {};
    let parsed = ::sqlparser::parser::Parser::parse_sql(&dialect, sql).ok()?;
    Some(parsed.into_iter().take(MAX_DECLARED_STATEMENTS).collect())
}

/// Run ONE statement: the copy this module carries out itself, or the statement the engine runs.
///
/// `Ok(Some(line))` is a statement that wrote an object, and the line the task's log carries for
/// it; `Ok(None)` a statement the engine ran; `Err(reported)` one that did not complete, in the
/// words whoever refused it used.
fn performed_statement(
    engine: &DatabaseEngine,
    view: &mut EngineView,
    statement: &::sqlparser::ast::Statement,
    access: Option<&RunObjectAccess>,
) -> Result<Option<String>, String> {
    if let Some(copy) = copied_object(statement) {
        let answered = engine
            .execute_as(view, &copy.query)
            .map_err(|refused| refused.message)?;
        let document = rendered(&answered, &copy)
            .ok_or_else(|| "The copied rows could not be written as separated values.".to_string())?;
        let Some(access) = access else {
            return Err("This emulator serves no object store.".to_string());
        };
        access.write_object(&copy.address, document.as_bytes(), CSV_MEDIA_TYPE)?;
        return Ok(Some(format!(
            "COPY {} rows to {}",
            answered.rows.len(),
            cli::object_shown(&copy.address)
        )));
    }
    engine
        .execute_as(view, &statement.to_string())
        .map(|_answered| None)
        .map_err(|refused| refused.message)
}

/// A `COPY … TO '<s3 uri>'` statement, as this module carries it out: the query whose result is
/// copied, the object it is written as, and how the statement asks for it to be written.
#[derive(Debug, Clone)]
struct CopiedObject {
    /// The statement whose result is copied, as SQL the engine runs.
    query: String,
    /// The object the result is written as.
    address: ObjectAddress,
    /// Whether the written document carries a header row of the column names.
    header: bool,
    /// What goes between two values of one row.
    delimiter: u8,
}

/// The copy `statement` asks for, and `None` for every other statement — including a copy whose
/// target is not an Amazon S3 address, which is a copy this module carries nothing out for.
fn copied_object(statement: &::sqlparser::ast::Statement) -> Option<CopiedObject> {
    use ::sqlparser::ast::{CopyOption, CopySource, CopyTarget, Statement};

    let Statement::Copy {
        source,
        to: true,
        target,
        options,
        legacy_options,
        ..
    } = statement
    else {
        return None;
    };
    let CopyTarget::File { filename } = target else {
        return None;
    };
    let (bucket, key) = filename
        .strip_prefix(S3_SCHEME_PREFIX)
        .and_then(|address| address.split_once('/'))?;
    if bucket.is_empty() || key.is_empty() {
        return None;
    }
    // What is copied: the query the statement carries, or every row of the table it names.
    let query = match source {
        CopySource::Query(query) => query.to_string(),
        CopySource::Table {
            table_name,
            columns,
        } => {
            let selected = if columns.is_empty() {
                "*".to_string()
            } else {
                columns
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<String>>()
                    .join(", ")
            };
            format!("SELECT {selected} FROM {table_name}")
        }
    };
    // How the statement asks for it to be written. A CSV copy carries the column names unless
    // the statement says otherwise, which is what the engine's own writer does.
    let mut header = true;
    let mut delimiter = b',';
    for option in options {
        match option {
            CopyOption::Header(asked) => header = *asked,
            CopyOption::Delimiter(character) => delimiter = separator(*character)?,
            // A copy of another FORMAT is not one this module writes: the statement asks for a
            // document this service does not render, so nothing is carried out for it.
            CopyOption::Format(format) if !format.value.eq_ignore_ascii_case(CSV_FORMAT) => {
                return None
            }
            _ => {}
        }
    }
    // The same two, written the way the older syntax spells them.
    for option in legacy_options {
        match option {
            ::sqlparser::ast::CopyLegacyOption::Delimiter(character) => {
                delimiter = separator(*character)?;
            }
            ::sqlparser::ast::CopyLegacyOption::Csv(_) => {}
            _ => {}
        }
    }
    Some(CopiedObject {
        query,
        address: ObjectAddress {
            bucket: bucket.to_string(),
            key: key.to_string(),
        },
        header,
        delimiter,
    })
}

/// The byte the separator `character` stands for, and `None` for one outside the characters a
/// separated-values writer puts between two fields — a copy naming such a separator is one this
/// module carries nothing out for.
fn separator(character: char) -> Option<u8> {
    character.is_ascii().then_some(character as u8)
}

/// The document a copy writes: the rows the query answered, as the separated values the
/// statement asked for, laid out by the tree's one writer of that format
/// ([`object_text`]) — so a value carrying the separator, a quote or a line break is written as
/// that writer writes it and reads back as itself.
///
/// `None` for rows that writer cannot lay out, which is a document this service does not write
/// rather than one written wrongly.
fn rendered(answered: &ResultSet, copy: &CopiedObject) -> Option<String> {
    let columns: Vec<String> = answered
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect();
    let rows: Vec<Vec<Option<String>>> = answered
        .rows
        .iter()
        .map(|row| row.iter().map(cell_text).collect())
        .collect();
    object_text(
        &columns,
        &rows,
        &TextFormat {
            delimiter: copy.delimiter,
            // A separated-values document quotes the fields that need it, which is what the
            // engine's own writer does and what makes the round trip hold.
            quote: Some(b'"'),
            // A missing value is written as nothing at all, which is how separated values carry
            // one.
            null_text: String::new(),
            skip_header_lines: usize::from(copy.header),
        },
    )
}

/// One engine value as the written document carries it, and `None` for the missing value.
fn cell_text(cell: &Cell) -> Option<String> {
    match cell {
        Cell::Null => None,
        Cell::Integer(number) => Some(number.to_string()),
        Cell::Real(number) => Some(number.to_string()),
        Cell::Text(text) => Some(text.clone()),
        Cell::Blob(bytes) => Some(String::from_utf8_lossy(bytes).to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::{copied_object, declared_statements, performed_statements};
    use crate::state::workflow_execution::WorkBudget;

    /// One row of the table below: the case, the statement, the `(bucket, key)` of the object it
    /// writes, and whether it carries a header row.
    type CopyRow = (&'static str, &'static str, Option<(&'static str, &'static str)>, bool);

    /// RULE: a `COPY … TO` whose target is an Amazon S3 address is read as the object it writes,
    /// and every other statement is one the engine runs.
    ///
    /// The rows span what the rule generalises over: what is copied (a query, a table), how the
    /// target is written, the options the statement carries, and the statements that are NOT
    /// such a copy (a copy to a local path, a plain select, a statement the parser cannot read).
    #[test]
    fn only_a_copy_to_an_s3_address_names_an_object() {
        // (case, the statement, the (bucket, key) it writes, whether it carries a header).
        let rows: &[CopyRow] = &[
            (
                "a copy of a query, with the format and the header named",
                "COPY (SELECT 'older' AS marker) TO 's3://example/out/older.csv' (FORMAT CSV, \
                 HEADER)",
                Some(("example", "out/older.csv")),
                true,
            ),
            (
                "a copy of a query with no options at all",
                "COPY (SELECT 1 AS n) TO 's3://example/out/plain.csv'",
                Some(("example", "out/plain.csv")),
                true,
            ),
            (
                "a copy that asks for no header",
                "COPY (SELECT 1 AS n) TO 's3://example/out/bare.csv' (FORMAT CSV, HEADER FALSE)",
                Some(("example", "out/bare.csv")),
                false,
            ),
            (
                "a copy of a table",
                "COPY marks TO 's3://example/out/marks.csv' (FORMAT CSV)",
                Some(("example", "out/marks.csv")),
                true,
            ),
            (
                "a key with several segments",
                "COPY (SELECT 1) TO 's3://example/out/nested/deep/file.csv' (FORMAT CSV)",
                Some(("example", "out/nested/deep/file.csv")),
                true,
            ),
            (
                "a copy to a local path, which names no object",
                "COPY (SELECT 1) TO '/tmp/local.csv' (FORMAT CSV)",
                None,
                false,
            ),
            (
                "an address naming no key at all",
                "COPY (SELECT 1) TO 's3://example' (FORMAT CSV)",
                None,
                false,
            ),
            ("a statement that copies nothing", "SELECT 1", None, false),
            (
                "a statement the parser cannot read",
                "COPY COPY COPY",
                None,
                false,
            ),
        ];
        for (case, statement, expected, header) in rows {
            // The rows are whole statements, read by the one reading this module takes of them.
            let answered = declared_statements(statement)
                .as_deref()
                .and_then(<[::sqlparser::ast::Statement]>::first)
                .and_then(copied_object);
            let address = answered
                .as_ref()
                .map(|copy| (copy.address.bucket.clone(), copy.address.key.clone()));
            let expected_address =
                expected.map(|(bucket, key)| (bucket.to_string(), key.to_string()));
            assert_eq!(
                address, expected_address,
                "case {case:?}: expected {expected_address:?}, got {address:?}"
            );
            if let Some(copy) = answered {
                assert_eq!(
                    copy.header, *header,
                    "case {case:?}: expected header = {header}, got {}",
                    copy.header
                );
            }
        }
    }

    /// RULE: the statements of one task are the ones the parser reads out of its `sql`, and a
    /// text it cannot read at all is handed to the engine as the definition wrote it.
    #[test]
    fn the_statements_of_a_task_are_the_ones_the_parser_reads() {
        // (case, the declared sql, how many statements the parser read — `None` for a text it
        //  could not read at all).
        let rows: &[(&str, &str, Option<usize>)] = &[
            ("one statement", "SELECT 1", Some(1)),
            (
                "three statements in one declaration",
                "CREATE TABLE marks (m TEXT); INSERT INTO marks VALUES ('a'); SELECT * FROM marks",
                Some(3),
            ),
            ("a trailing separator", "SELECT 1;", Some(1)),
            ("a text the parser cannot read", "NOT SQL AT ALL", None),
        ];
        for (case, sql, expected) in rows {
            let read = declared_statements(sql).map(|statements| statements.len());
            assert_eq!(
                read, *expected,
                "case {case:?}: expected {expected:?} statement(s), got {read:?}"
            );
        }
    }

    /// RULE: a statement the engine refuses is work the task did not complete, reported in the
    /// engine's own words; statements it runs leave the task complete.
    ///
    /// The copy itself needs an object store, which this test has none of — what it pins is the
    /// engine half: the statements run, and a refusal is the engine's.
    #[test]
    fn a_statement_the_engine_refuses_fails_the_task() {
        // (case, the declared sql, whether the task failed).
        let rows: &[(&str, &str, bool)] = &[
            ("a statement the engine runs", "SELECT 1", false),
            (
                "several statements, all of which run",
                "CREATE TABLE marks (m TEXT); INSERT INTO marks VALUES ('a')",
                false,
            ),
            ("a table the database does not hold", "SELECT * FROM absent", true),
            ("a text that is no statement at all", "NOT SQL AT ALL", true),
        ];
        for (case, sql, expected) in rows {
            let performed = performed_statements(sql, None, &WorkBudget::for_one_request());
            assert_eq!(
                performed.failed, *expected,
                "case {case:?}: expected failed = {expected}, got {performed:?}"
            );
            if *expected {
                assert!(
                    performed
                        .diagnostic
                        .as_ref()
                        .is_some_and(|reported| !reported.is_empty()),
                    "case {case:?}: a task that failed reports what refused it, got {performed:?}"
                );
            }
        }
    }
}
