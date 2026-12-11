// SPDX-License-Identifier: CC0-1.0

//! The size a statement's result is REPORTED as (`ResultSize`), the one
//! definition of the text a result's value carries, and the CSV document a
//! result is returned as when that is the form the submission asked for.
//!
//! `DescribeStatementResponse.ResultSize` is "the size in bytes of the returned
//! results", so it is the size of what the warehouse RETURNED for the statement
//! — the rows it sent back, as it sent them — and not of whatever the engine
//! holding those values happens to spend on them in this process. Those are two
//! different numbers, and the second one is [`super::value_bytes`], which bounds
//! what the retained history may hold.
//!
//! What "as it sent them" means is the FORM the submission asked its result in
//! (`ResultFormat`), because that is the document the rows travel back in, and
//! the two forms are different numbers of bytes for the same rows:
//!
//! * as JSON records, a result travels one RECORD per row: the characters of
//!   that row's values ([`value_text`]), plus the fixed framing the record
//!   itself is carried in ([`RECORD_FRAMING_BYTES`]). That framing is a cost of
//!   the RECORD and not of the values in it — the size reported grows by the
//!   same amount for every row returned, whether a row carries two values or
//!   three, and by the characters of the values themselves — so the size is the
//!   sum over the rows of the bytes of their values and one framing per row
//!   ([`result_size`]). The column names are described once, ahead of the rows
//!   rather than in a record, so they are no part of it, and a result that
//!   returned no row returned no bytes.
//! * in the CSV form, a result travels as ONE CSV document: a header record of
//!   the column names, then one record per row, with the separators, the quoting
//!   and the record terminator that format carries. So its size is that
//!   document's own bytes ([`csv_result_size`]) — the very text
//!   `GetStatementResultV2` serves ([`csv_document`]), which is why both are
//!   written here from one renderer: the size a statement reports and the bytes
//!   a caller reads back cannot then disagree.
//!
//! Which form a result travels in belongs to the SUBMISSION and not to the run,
//! so the figure a CSV result reports is settled by the execution itself
//! ([`Execution::measure_returned_size`]) once it has the rows — on the pool
//! that ran the statement, before any state lock is taken, and without holding a
//! copy of the document it measures.
//!
//! The text of a value is what both are measured over, so it is stated here
//! once.

use super::*;

/// One value as the TEXT it carries: the characters the warehouse prints for it.
///
/// A SQL NULL carries no text at all, which is the empty cell; binary carries its
/// bytes as hexadecimal, the text form Amazon Redshift prints a `VARBYTE` value
/// in. An exact-numeric value already carries the decimal text its column's scale
/// calls for ([`super::field_from`]), so it is reported with exactly the digits
/// that column declares.
pub fn value_text(field: &Field) -> String {
    match field {
        Field::isNull(_) => String::new(),
        Field::booleanValue(value) => value.to_string(),
        Field::longValue(value) => value.to_string(),
        Field::doubleValue(value) => value.to_string(),
        Field::stringValue(value) => value.clone(),
        Field::blobValue(value) => hex::encode(value),
    }
}

/// What ONE record of a result costs beyond the characters of its values when the
/// result travels back as JSON records: the framing the row is returned in, which
/// this API reports as ten bytes a record.
///
/// It is a cost of the RECORD: a record of two values is framed in as many bytes
/// as a record of three, so the figure reported for a result rises by this much
/// per row returned and by nothing per column. A NULL therefore costs nothing of
/// its own — it carries no text — and neither does the number of values a row
/// happens to carry.
const RECORD_FRAMING_BYTES: usize = 10;

/// `ResultSize` for one result set returned as JSON records: the bytes the
/// warehouse returned for it — per row of the result, the text of every value in
/// that row ([`value_text`]) and the framing of the record that carried it
/// ([`RECORD_FRAMING_BYTES`]).
///
/// A value's own bytes are the characters it carries, so a result's size is a
/// function of the result alone: the same rows are the same number of bytes
/// whatever storage class the engine happened to keep each value in. A result of
/// no rows returned nothing, so it measures 0.
pub fn result_size(rows: &[Vec<Field>]) -> i64 {
    let mut bytes: usize = 0;
    for row in rows {
        bytes = bytes.saturating_add(RECORD_FRAMING_BYTES);
        for field in row {
            bytes = bytes.saturating_add(value_text(field).len());
        }
    }
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

/// Whether a statement's `ResultFormat` is the CSV form, whatever case the
/// request spelled the token in. The one definition, so every reader of a
/// statement's format and the execution that measures its result agree.
pub fn result_format_is_csv(format: &str) -> bool {
    format.eq_ignore_ascii_case("CSV")
}

impl Execution {
    /// Measure what this execution's result REPORTS as its size, now that the
    /// form it will be read in is known: `csv_form` is whether the submission
    /// asked for the CSV form, which is a fact of the submission rather than of
    /// the run, so the figure a CSV result reports is settled here rather than
    /// where the rows were produced.
    ///
    /// Called by the execution itself, on the pool that ran the statement and
    /// BEFORE the state lock is taken, because measuring a CSV result walks
    /// every value of it: the record it is written on then only copies the
    /// number ([`super::Statement::apply_reported`]). Idempotent — the same
    /// result measures the same bytes however often it is asked — so a batch
    /// that reports a statement as it finishes and again as the batch completes
    /// reports one size for it.
    pub fn measure_returned_size(&mut self, csv_form: bool) {
        if !csv_form {
            return;
        }
        if let Some(result) = self.result.as_ref() {
            self.result_size = csv_result_size(&result.column_metadata, &result.rows);
        }
    }
}

/// `ResultSize` for one result set returned in the CSV form: the bytes of the CSV
/// document that result travels back in — its header record of the column names,
/// one record per row, and the separators, quoting and terminators the format
/// itself carries.
///
/// Counted by writing that document through [`write_csv`], the one renderer
/// `GetStatementResultV2` serves its pages from, into a sink that keeps none of
/// it ([`ByteCount`]): the size reported for a CSV result is the bytes of the
/// text a caller reads back, and measuring it holds no copy of the result.
pub fn csv_result_size(column_metadata: &[ColumnMetadata], rows: &[Vec<Field>]) -> i64 {
    let mut counted = ByteCount::default();
    match write_csv(&mut counted, column_metadata, rows, true) {
        Ok(()) => i64::try_from(counted.bytes).unwrap_or(i64::MAX),
        // The sink cannot fail, so there is nothing about the RESULT for the
        // rendering to fail on; a result whose document could not be rendered
        // is measured as the records it holds rather than as no bytes at all.
        Err(_) => result_size(rows),
    }
}

/// A sink that COUNTS the bytes written to it and keeps none of them, so a
/// document can be measured without being held.
#[derive(Debug, Default)]
struct ByteCount {
    /// The bytes written so far.
    bytes: usize,
}

impl std::io::Write for ByteCount {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.bytes = self.bytes.saturating_add(buffer.len());
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The CSV form of a result, or of one page of it, as TEXT: the rows led by the
/// header record of the result's column names when `with_header`.
pub fn csv_document(
    column_metadata: &[ColumnMetadata],
    rows: &[Vec<Field>],
    with_header: bool,
) -> Result<String, String> {
    let mut rendered: Vec<u8> = Vec::new();
    write_csv(&mut rendered, column_metadata, rows, with_header)?;
    String::from_utf8(rendered).map_err(|error| error.to_string())
}

/// Write the CSV form of `rows` to `sink`, led by the header record of the
/// column names when `with_header`.
///
/// The text is written by the `csv` crate, so the separator, the quoting of a
/// value carrying a comma, a quote or a newline, and the line terminator are a
/// CSV writer's and not this service's own rendering; the TEXT of each value is
/// [`value_text`], the one the statement's own `ResultSize` is measured over. The
/// terminator is the CRLF the CSV format itself specifies (RFC 4180 §2: "Each
/// record is located on a separate line, delimited by a line break (CRLF)"), so a
/// record's own embedded newline stays distinguishable from the end of a record.
fn write_csv<W: std::io::Write>(
    sink: W,
    column_metadata: &[ColumnMetadata],
    rows: &[Vec<Field>],
    with_header: bool,
) -> Result<(), String> {
    let mut writer = ::csv::WriterBuilder::new()
        .terminator(::csv::Terminator::CRLF)
        .from_writer(sink);
    if with_header {
        let header: Vec<String> = column_metadata
            .iter()
            .map(|column| column.name.clone().unwrap_or_default())
            .collect();
        writer
            .write_record(&header)
            .map_err(|error| error.to_string())?;
    }
    for row in rows {
        let cells: Vec<String> = row.iter().map(value_text).collect();
        writer
            .write_record(&cells)
            .map_err(|error| error.to_string())?;
    }
    writer.flush().map_err(|error| error.to_string())
}
