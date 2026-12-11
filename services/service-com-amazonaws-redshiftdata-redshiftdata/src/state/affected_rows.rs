// SPDX-License-Identifier: CC0-1.0

//! How many rows ONE statement's execution AFFECTED — the count `ResultRows`
//! reports for a statement that returned no result set.
//!
//! `ResultRows` is "either the number of rows returned from the SQL statement or
//! the number of rows affected", so the count a statement reports is the rows
//! THAT statement changed: a statement which changes no row of a table — a DDL
//! statement, a transaction-control statement, a grant — affected none, and
//! reports the member's modelled 0.
//!
//! Which is why the count is measured over the statement rather than read off
//! the connection afterwards. The engine answers an `execute` with its
//! CONNECTION's change count: the number of rows the last data-modifying
//! statement on that connection changed, which a statement modifying nothing
//! leaves exactly as it found it. Taking the connection's TOTAL change count
//! before and after makes the figure the statement's own — the difference is the
//! rows this execution changed, and it is zero for a statement that changed
//! none, whatever ran before it on the same connection.

use super::*;

/// Run `statement` — one that returns no rows — and report what it produced: the
/// rows its own execution affected.
pub(super) fn produced(
    connection: &rusqlite::Connection,
    statement: &mut rusqlite::Statement<'_>,
    bound: &[(&str, &dyn rusqlite::ToSql)],
) -> Result<Produced, ExecutionFailure> {
    let before = connection.total_changes();
    statement.execute(bound)?;
    let affected = connection.total_changes().saturating_sub(before);
    Ok(Produced::Affected(i64::try_from(affected).unwrap_or(i64::MAX)))
}
