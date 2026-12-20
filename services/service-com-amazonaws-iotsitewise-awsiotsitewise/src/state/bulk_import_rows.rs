// SPDX-License-Identifier: CC0-1.0

//! The ROWS a bulk import brings in: what the `csv` files of an accepted job
//! really ingest into the time series they name.
//!
//! A bulk import names "the files in the specified Amazon S3 bucket that contain
//! your data", and a `csv` file's `columnNames` say what each field of a row is
//! (`smithy_query(query="shape", shape="Csv,ColumnName")`). Each row therefore
//! describes ONE sample of ONE data stream: which stream (its alias, or the
//! `(assetId, propertyId)` pair of the asset property that owns it), the data
//! type of the value, the instant it was taken at, the value itself and
//! optionally its quality.
//!
//! The bytes come from the object each file names, read from the emulator's OWN
//! Amazon S3 through the one shared object read every service makes that hop with
//! ([`::service_common::s3_object_read::read_object`]), so a file no object store
//! serves brings in nothing and NO sample is invented. The rows are parsed by the
//! maintained CSV reader this crate depends on rather than by a split written
//! here, so quoting and embedded separators are read as the format defines them.
//!
//! A row the import could not land — one whose fields do not describe a sample,
//! or one naming a stream this account does not hold — is a FAILED row, which is
//! what takes an otherwise complete job to `COMPLETED_WITH_FAILURES`
//! ([`BulkImportJobRecord::status`]). Such a row is kept as the TEXT it had in the
//! source ([`RejectedRow`]), because that text is what the job's error report
//! names it by ([`super::bulk_import_settlement`]).

use super::*;

// The two shapes a bulk import's files are described by, and the `Quality` value
// set a row's quality has to be one of: `crate::state` imports the shapes its own
// records hold, and these are this module's own.
use crate::ops::types::{Csv, QUALITY_VALUES};

/// The `ColumnName` values a row is described by. Source:
/// `smithy_query(query="shape", shape="ColumnName")` — ALIAS, ASSET_ID,
/// PROPERTY_ID, DATA_TYPE, TIMESTAMP_SECONDS, TIMESTAMP_NANO_OFFSET, QUALITY,
/// VALUE — grouped here by the part of a sample each names.
///
/// The IDENTIFIER says which stream the row belongs to, and a stream is named the
/// two ways every data-plane operation of this service names one: by its alias,
/// or by the `(assetId, propertyId)` pair of the property it is associated with.
/// `TIMESTAMP_NANO_OFFSET` and `QUALITY` REFINE a sample the other columns
/// already describe — an offset within the second, and the quality a value
/// carries — so neither is part of what makes a row usable.
pub const COLUMN_ALIAS: &str = "ALIAS";
/// See [`COLUMN_ALIAS`].
pub const COLUMN_ASSET_ID: &str = "ASSET_ID";
/// See [`COLUMN_ALIAS`].
pub const COLUMN_PROPERTY_ID: &str = "PROPERTY_ID";
/// See [`COLUMN_ALIAS`].
pub const COLUMN_DATA_TYPE: &str = "DATA_TYPE";
/// See [`COLUMN_ALIAS`].
pub const COLUMN_TIMESTAMP_SECONDS: &str = "TIMESTAMP_SECONDS";
/// See [`COLUMN_ALIAS`].
pub const COLUMN_TIMESTAMP_NANO_OFFSET: &str = "TIMESTAMP_NANO_OFFSET";
/// See [`COLUMN_ALIAS`].
pub const COLUMN_QUALITY: &str = "QUALITY";
/// See [`COLUMN_ALIAS`].
pub const COLUMN_VALUE: &str = "VALUE";

/// How many `csv` files ONE import reads.
///
/// A memory bound, not an AWS quota: every file read is buffered in this process
/// while its rows are parsed, so without a cap one request could grow the
/// emulator without limit. Together with [`MAX_IMPORT_FILE_BYTES`] and
/// [`MAX_IMPORTED_ROWS`] it bounds what ONE import can bring in at all.
pub const MAX_IMPORTED_ROW_FILES: usize = 8;

/// How many bytes of ONE `csv` file an import reads. The read is RANGED to it, so
/// a larger object is reported as unreadable rather than buffered whole.
pub const MAX_IMPORT_FILE_BYTES: usize = 1024 * 1024;

/// How many rows ONE import brings in, across every file it names.
pub const MAX_IMPORTED_ROWS: usize = 20_000;

/// What one import's rows did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportedRows {
    /// How many rows landed as a sample of a stream this account holds.
    pub stored: usize,
    /// The rows that could not: the stream they name is not one this account
    /// holds, or it holds no value a row writes. Each is kept as the text it had
    /// in the source, which is what the job's error report names it by.
    pub rejected: Vec<RejectedRow>,
}

/// A row the import could NOT process, as the job's error report names it.
///
/// Both steps of an import reject rows — the reading of a file's text, where a
/// row whose fields describe no sample at all is rejected, and the landing of the
/// rows that do, where a row naming a stream this account does not hold is — and
/// a report lists them in ONE order, so each one records where it stood among the
/// rows the import read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedRow {
    /// Where this row stood among the rows the import read, counted across the
    /// files in the order the request listed them.
    pub at: usize,
    /// The row exactly as it appeared in the source: the text between where the
    /// record started and where the next one did, without the line terminators
    /// around it.
    pub source: String,
}

/// One `csv` file an import read: the column list that says what its fields are,
/// and the text the object carried.
#[derive(Debug, Clone)]
pub struct ImportFile {
    /// The `columnNames` in force for this file, in the order the fields of a row
    /// follow.
    pub columns: Vec<String>,
    /// The object's bytes, as the text the rows are read out of.
    pub text: String,
}

/// Whether `csv`'s column list describes a usable row: an identifier for the
/// stream (an alias, or both halves of the asset-property pair), the data type of
/// the value, the timestamp it was taken at, and the value itself.
#[must_use]
pub fn csv_describes_a_row(csv: &Csv) -> bool {
    let names = |column: &str| csv.column_names.iter().any(|named| named == column);
    let identifier = names(COLUMN_ALIAS) || (names(COLUMN_ASSET_ID) && names(COLUMN_PROPERTY_ID));
    identifier
        && names(COLUMN_DATA_TYPE)
        && names(COLUMN_TIMESTAMP_SECONDS)
        && names(COLUMN_VALUE)
}

/// The `csv` column list in force for `file`: the one the FILE states, or the one
/// the JOB states for every file that states none of its own ("contains the
/// configuration information of a job, such as the file format used to save data
/// in Amazon S3").
#[must_use]
pub fn csv_format_of<'a>(file: &'a File, job_format: Option<&'a FileFormat>) -> Option<&'a Csv> {
    match &file.file_format {
        Some(format) => format.csv.as_ref(),
        None => job_format.and_then(|format| format.csv.as_ref()),
    }
}

/// The `csv` files of `files` the object store really served, in the order the
/// request listed them.
///
/// A file contributes nothing — and is passed over rather than refused, exactly
/// as one naming a stream this store does not hold is — when it states no `csv`
/// format, the object store serves no such object or serves one past
/// [`MAX_IMPORT_FILE_BYTES`], or the bytes are not text. Nothing is ingested for
/// a file that was not really read.
pub async fn read_import_files(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    files: &[File],
    job_format: Option<&FileFormat>,
) -> Vec<ImportFile> {
    let mut read = Vec::new();
    for file in files.iter().take(MAX_IMPORTED_ROW_FILES) {
        let Some(csv) = csv_format_of(file, job_format) else {
            continue;
        };
        // The ONE read of an object a service was pointed at: the AWS SDK over
        // this emulator's in-process transport, ranged to the ceiling above.
        // Every answer other than the bytes themselves establishes no data, so
        // the file brings in none.
        let ::service_common::s3_object_read::ObjectRead::Served(data) =
            ::service_common::s3_object_read::read_object(
                ctx.callback(),
                region,
                &file.bucket,
                &file.key,
                file.version_id.as_deref(),
                MAX_IMPORT_FILE_BYTES,
            )
            .await
        else {
            continue;
        };
        let Ok(text) = String::from_utf8(data) else {
            continue;
        };
        read.push(ImportFile {
            columns: csv.column_names.clone(),
            text,
        });
    }
    read
}

/// One row's fields, addressed by the column each of them is under.
struct Fields<'a> {
    columns: &'a [String],
    fields: &'a ::csv::StringRecord,
}

impl Fields<'_> {
    /// The field the column `column` names, or `None` when the row carries none
    /// under it or carries it empty — an empty field states no value, which is
    /// how a row leaves an optional column unsaid.
    fn field(&self, column: &str) -> Option<&str> {
        let at = self.columns.iter().position(|named| named == column)?;
        self.fields.get(at).map(str::trim).filter(|field| !field.is_empty())
    }

    /// The row these fields describe, or `None` when they describe none.
    ///
    /// `at` and `source` are where the row stood in the import and the text it
    /// had there: the row carries them so a row this step accepts and the
    /// LANDING step then rejects is still named by its own source text in the
    /// job's error report.
    fn row(&self, at: usize, source: &str) -> Option<ImportRow> {
        let data_type = self.field(COLUMN_DATA_TYPE)?;
        let value = typed_variant(data_type, self.field(COLUMN_VALUE)?)?;
        let timestamp = TimeInNanos {
            time_in_seconds: self.field(COLUMN_TIMESTAMP_SECONDS)?.parse().ok()?,
            offset_in_nanos: match self.field(COLUMN_TIMESTAMP_NANO_OFFSET) {
                Some(offset) => Some(offset.parse().ok()?),
                None => None,
            },
        };
        // A row naming no quality carries the one a reading written without one
        // carries ([`DEFAULT_QUALITY`]); a row naming one outside the modelled
        // `Quality` set describes no sample at all.
        let quality = match self.field(COLUMN_QUALITY) {
            Some(quality) if QUALITY_VALUES.contains(&quality) => quality.to_string(),
            Some(_) => return None,
            None => DEFAULT_QUALITY.to_string(),
        };
        // The two identifier forms are alternatives, and a row that names neither
        // says which stream it belongs to in no way at all.
        let alias = self.field(COLUMN_ALIAS).map(str::to_string);
        let pair = self
            .field(COLUMN_ASSET_ID)
            .zip(self.field(COLUMN_PROPERTY_ID))
            .map(|(asset, property)| (asset.to_string(), property.to_string()));
        if alias.is_none() && pair.is_none() {
            return None;
        }
        Some(ImportRow {
            at,
            source: source.to_string(),
            alias,
            pair,
            data_type: data_type.to_string(),
            sample: AssetPropertyValue {
                value,
                timestamp,
                quality: Some(quality),
            },
        })
    }
}

/// One row of an imported file, as its fields describe it: which stream it names
/// and the sample it carries.
#[derive(Debug, Clone)]
pub struct ImportRow {
    /// Where this row stood among the rows the import read ([`RejectedRow::at`]).
    pub at: usize,
    /// The row exactly as it appeared in the source ([`RejectedRow::source`]).
    pub source: String,
    /// The alias the row names, when it names one.
    pub alias: Option<String>,
    /// The `(assetId, propertyId)` pair it names, when it names that instead.
    pub pair: Option<(String, String)>,
    /// The `PropertyDataType` the row stated, which a stream the row CREATES
    /// carries.
    pub data_type: String,
    /// The sample itself, ready for the one write path a time series has.
    pub sample: AssetPropertyValue,
}

/// The rows the files of `read` hold: the ones whose fields describe a sample,
/// and the ones whose fields describe none, each kept as the text it had in the
/// source.
///
/// Parsed away from the store — nothing here looks anything up — so the state
/// lock is held only for the writes the rows make
/// ([`ComAmazonawsIotsitewiseAwsiotsitewiseState::ingest_import_rows`]) and not
/// for the reading of a caller's files. Bounded at [`MAX_IMPORTED_ROWS`] rows
/// across every file, so one import cannot grow this process further than the
/// files it was allowed to read.
#[must_use]
pub fn import_rows(read: &[ImportFile]) -> (Vec<ImportRow>, Vec<RejectedRow>) {
    let mut rows = Vec::new();
    let mut rejected = Vec::new();
    // Where the next row stands among the rows the whole import reads, counted
    // across the files in the order the request listed them.
    let mut at = 0usize;
    for file in read {
        let mut reader = ::csv::ReaderBuilder::new()
            // The column list is the job's, so the file itself carries no header
            // line, and a row short of a column is read as the row it is rather
            // than failing the whole file.
            .has_headers(false)
            .flexible(true)
            .from_reader(file.text.as_bytes());
        let mut record = ::csv::StringRecord::new();
        loop {
            if at >= MAX_IMPORTED_ROWS {
                return (rows, rejected);
            }
            // The reader's position is the byte the NEXT record is read from, so
            // the span between the position before a record is read and the one
            // after it is that record's OWN text — the row "exactly as it
            // appeared in the source", which is what a rejected row is named by.
            // Both ends are record boundaries of text, so both are character
            // boundaries, and the line terminators around the row are not part of
            // it (a span may open on the blank lines the reader passed over).
            let from = usize::try_from(reader.position().byte()).unwrap_or(usize::MAX);
            let read_one = reader.read_record(&mut record);
            let to = usize::try_from(reader.position().byte()).unwrap_or(usize::MAX);
            let source = file
                .text
                .get(from..to)
                .unwrap_or_default()
                .trim_matches(['\n', '\r']);
            match read_one {
                // The file is read to its end.
                Ok(false) => break,
                Ok(true) => {}
                // A line this reader cannot read as a record at all is a row the
                // import could not process. The reader is left standing at it, so
                // this file is read no further.
                Err(_) => {
                    rejected.push(RejectedRow {
                        at,
                        source: source.to_string(),
                    });
                    break;
                }
            }
            // A line holding nothing at all is no row: a trailing newline ends the
            // last row rather than starting an empty one.
            if record.iter().all(|field| field.trim().is_empty()) {
                continue;
            }
            let fields = Fields {
                columns: &file.columns,
                fields: &record,
            };
            match fields.row(at, source) {
                Some(row) => rows.push(row),
                None => rejected.push(RejectedRow {
                    at,
                    source: source.to_string(),
                }),
            }
            at += 1;
        }
    }
    (rows, rejected)
}

impl ComAmazonawsIotsitewiseAwsiotsitewiseState {
    /// Land `rows` in the streams they name, as of `now`, answering how many
    /// landed and which could not.
    ///
    /// Every row goes through the ONE write path a time series of this store has
    /// ([`Self::record_stream_value`]), so an imported sample is stored on exactly
    /// the terms an ingested one is — the quality-aware single-value-per-timestamp
    /// rule and the [`MAX_SAMPLES_PER_SERIES`] bound — and is read back by every
    /// data-plane read of the stream. The stream itself is resolved by the shared
    /// resolvers, so a row names one the way every other operation of this service
    /// names one.
    ///
    /// An ALIAS no stream answers to yet is created exactly as an alias-addressed
    /// ingest creates one ([`Self::create_disassociated_time_series`]), carrying
    /// the data type of the row that created it — so a row and a
    /// `BatchPutAssetPropertyValue` entry naming the same new alias leave the same
    /// stream behind. It is created on the same terms, too: while the account's
    /// configuration does not accept data streams no asset property owns, and past
    /// the bound on how many of them this store holds, nothing is created and the
    /// row is a FAILED row. A row naming an `(assetId, propertyId)` pair this
    /// account holds no property for creates nothing either — there is no property
    /// for a stream to belong to — so it is a failed row as well.
    pub fn ingest_import_rows(&mut self, rows: &[ImportRow], now: SystemTime) -> ImportedRows {
        // The account-wide rule over data streams no asset property is associated
        // with, read through the same helper every other write of this service
        // reads it through: "DISABLED – IoT SiteWise doesn't accept time series
        // (data streams) that aren't associated with asset properties".
        let disassociated_disabled = self
            .storage_configuration(now)
            .selection
            .disassociated_data_storage
            .as_deref()
            == Some(STORAGE_STATE_DISABLED);
        let mut outcome = ImportedRows::default();
        for row in rows {
            let stream = match (row.alias.as_deref(), row.pair.as_ref()) {
                (Some(alias), _) => self.imported_alias_series(
                    alias,
                    &row.data_type,
                    disassociated_disabled,
                    now,
                ),
                (None, Some((asset_label, property_label))) => self
                    .resolve_asset_id(asset_label)
                    .and_then(|asset_id| {
                        let property = self.resolve_asset_property(&asset_id, property_label)?;
                        Some(SeriesKey::Property(asset_id, property.id))
                    }),
                // `import_rows` keeps no row that names neither form.
                (None, None) => None,
            };
            // A `transform` or a `metric` property holds what its expression
            // computes, so it accepts no written data point — the same rule the
            // per-entry ingest gate applies ([`Self::unwritable_property_type`]) —
            // and a row naming one lands nowhere, which makes it a FAILED row.
            // Judged on the RESOLVED stream, so the alias form and the
            // `(assetId, propertyId)` form cannot disagree: an alias an asset
            // property carries resolves to that property's own stream.
            let stream = stream.filter(|stream| self.unwritable_property_type(stream).is_none());
            match stream.filter(|stream| self.record_stream_value(stream, row.sample.clone())) {
                Some(_) => outcome.stored += 1,
                None => outcome.rejected.push(RejectedRow {
                    at: row.at,
                    source: row.source.clone(),
                }),
            }
        }
        outcome
    }

    /// The stream an imported row's `alias` names, CREATING the disassociated one
    /// it stands for when no stream answers to it yet.
    ///
    /// `None` — so the row is a failed one — when the account's configuration does
    /// not accept a data stream no asset property owns, when this store already
    /// holds as many of them as it may ([`MAX_DISASSOCIATED_TIME_SERIES`]), or
    /// when the row's data type is none a stream can carry.
    fn imported_alias_series(
        &mut self,
        alias: &str,
        data_type: &str,
        disassociated_disabled: bool,
        now: SystemTime,
    ) -> Option<SeriesKey> {
        if let Some(stream) = self.resolve_alias_series(alias) {
            // A stream an asset property owns is unaffected by the account's rule
            // over the ones none does, exactly as an ingest addressed by that
            // property's alias is.
            if disassociated_disabled && matches!(stream, SeriesKey::Disassociated(_)) {
                return None;
            }
            return Some(stream);
        }
        if disassociated_disabled
            || self.disassociated_time_series.len() >= MAX_DISASSOCIATED_TIME_SERIES
        {
            return None;
        }
        self.create_disassociated_time_series(alias, data_type, now)
            .then(|| SeriesKey::Disassociated(alias.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The column list the files below are read under: the pair form of an
    /// identifier, the data type, the timestamp and the value
    /// (`smithy_query(query="shape", shape="ColumnName")`).
    fn columns() -> Vec<String> {
        [
            COLUMN_ASSET_ID,
            COLUMN_PROPERTY_ID,
            COLUMN_DATA_TYPE,
            COLUMN_TIMESTAMP_SECONDS,
            COLUMN_VALUE,
        ]
        .iter()
        .map(|column| (*column).to_string())
        .collect()
    }

    /// RULE: a row whose fields describe no sample is rejected, and a rejected
    /// row is kept as the text it had in the source — the bytes between where its
    /// record started and where the next one did, without the terminator.
    ///
    /// The rows span what the rule generalises over: where in the file the
    /// rejected row stands (first, in the middle, last), what makes it no row (a
    /// line that is not a row of this format at all, one leaving a required
    /// column unsaid, one whose timestamp is not a number), how its line ends
    /// (`\n`, `\r\n`, and no terminator at the end of the file), and a row
    /// carrying a quoted field with a separator inside it, which is one field
    /// rather than two and so is no defect of the row.
    #[test]
    fn a_rejected_row_is_kept_as_the_text_the_source_held() {
        let good = "a1,p1,DOUBLE,1700000000,1.5";
        let not_a_row = "{\"reading\": 1.5, \"at\": \"now\"}";
        let short = "a1,p1";
        let not_a_number = "a1,p1,DOUBLE,yesterday,1.5";
        let quoted = "a1,p1,STRING,1700000000,\"idle, waiting\"";
        let cases: &[(&str, String, Vec<&str>, usize)] = &[
            (
                "a line that is no row of this format, after a good one",
                format!("{good}\n{not_a_row}\n"),
                vec![not_a_row],
                1,
            ),
            (
                "a line that is no row of this format, before a good one",
                format!("{not_a_row}\n{good}\n"),
                vec![not_a_row],
                1,
            ),
            (
                "a row leaving required columns unsaid, in the middle",
                format!("{good}\n{short}\n{good}\n"),
                vec![short],
                2,
            ),
            (
                "a row whose timestamp is no number, with no terminator at all",
                format!("{good}\n{not_a_number}"),
                vec![not_a_number],
                1,
            ),
            (
                "rows ended the way a Windows editor ends them",
                format!("{good}\r\n{short}\r\n"),
                vec![short],
                1,
            ),
            (
                "a quoted field holding the separator is one field, so no row is rejected",
                format!("{good}\n{quoted}\n"),
                vec![],
                2,
            ),
            (
                "every row rejected, in the order the file held them",
                format!("{not_a_row}\n{short}\n{not_a_number}\n"),
                vec![not_a_row, short, not_a_number],
                0,
            ),
            (
                "blank lines are no rows at all",
                format!("\n{good}\n\n{short}\n"),
                vec![short],
                1,
            ),
        ];
        for (case, text, expected, landed) in cases {
            let read = [ImportFile {
                columns: columns(),
                text: text.clone(),
            }];
            let (rows, rejected) = import_rows(&read);
            let sources: Vec<&str> = rejected.iter().map(|row| row.source.as_str()).collect();
            assert_eq!(
                sources, *expected,
                "case {case:?}: expected the rejected rows {expected:?}, got {sources:?}"
            );
            assert_eq!(
                rows.len(),
                *landed,
                "case {case:?}: expected {landed} rows to describe a sample, got {:?}",
                rows.iter().map(|row| row.source.clone()).collect::<Vec<_>>()
            );
            // Every row carries its own place in the import, so a report lists
            // the rows one step rejected and the rows the other did in one order.
            let mut places: Vec<usize> = rows.iter().map(|row| row.at).collect();
            places.extend(rejected.iter().map(|row| row.at));
            places.sort_unstable();
            places.dedup();
            assert_eq!(
                places.len(),
                rows.len() + rejected.len(),
                "case {case:?}: every row stands at a place of its own, got {places:?}"
            );
        }
    }

    /// RULE: the place a row stands at is counted across the FILES of one import,
    /// in the order the request listed them, so two files cannot claim one place.
    #[test]
    fn rows_are_placed_across_every_file_of_one_import() {
        let read = [
            ImportFile {
                columns: columns(),
                text: "first-bad\na1,p1,DOUBLE,1700000000,1.5\n".to_string(),
            },
            ImportFile {
                columns: columns(),
                text: "a1,p1,DOUBLE,1700000060,2.5\nsecond-bad\n".to_string(),
            },
        ];
        let (rows, rejected) = import_rows(&read);
        let placed: Vec<(usize, &str)> = rejected
            .iter()
            .map(|row| (row.at, row.source.as_str()))
            .collect();
        assert_eq!(
            placed,
            vec![(0, "first-bad"), (3, "second-bad")],
            "expected the rejected rows of both files, got {placed:?}"
        );
        let places: Vec<usize> = rows.iter().map(|row| row.at).collect();
        assert_eq!(
            places,
            vec![1, 2],
            "expected the landed rows to stand between them, got {places:?}"
        );
    }
}
